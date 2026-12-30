//! Software CPU rasterizer for headless `RenderPacket`s on software adapters (e.g. Windows WARP).
//! Reproduces shaders/uber.vert.glsl, shaders/uber.frag.glsl, and the hardware UNORM8 output/blend
//! arithmetic directly on the CPU with zero graphics API startup, shader compilation, or GPU memory.

use super::packet::{
    BlendMode, DrawBatch, FRAME_TARGET, LevelBytes, MAX_TEXTURE_SIDE, RenderPacket, TextureFormat,
    TextureId, TextureUpload,
};
use anyhow::{Context, Result, bail};
use rayon::prelude::*;
use std::{sync::Arc, time::Instant};

use super::gpu::{GpuRenderer, GpuStats, HeadlessGpu, PendingReadback, unpremultiply_table};

pub struct HeadlessFrame {
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub stats: GpuStats,
}

/// Offscreen renderer for headless captures, sweeps, sequences and the render service: uses the
/// hardware GPU when available, and [`CpuRenderer`] when forced to software (`R_INTERFACE_SOFTWARE_GPU=1`)
/// or when no hardware graphics adapter exists.
pub enum HeadlessRenderer {
    Gpu(Box<GpuRenderer>),
    Cpu(Box<CpuRenderer>),
}

impl HeadlessRenderer {
    async fn select_hardware_adapter_for(software: bool) -> Option<wgpu::Adapter> {
        if software {
            return None;
        }
        HeadlessGpu::request_hardware_adapter().await
    }

    pub(crate) async fn probe_adapter_info_for(software: bool) -> wgpu::AdapterInfo {
        match Self::select_hardware_adapter_for(software).await {
            Some(adapter) => adapter.get_info(),
            None => CpuRenderer::default_adapter_info(),
        }
    }

    /// Adapter info for what [`Self::headless`] selects without creating a graphics device.
    pub async fn probe_adapter_info() -> wgpu::AdapterInfo {
        let software = std::env::var("R_INTERFACE_SOFTWARE_GPU").is_ok_and(|value| value == "1");
        Self::probe_adapter_info_for(software).await
    }

    pub async fn headless() -> Result<Self> {
        let software = std::env::var("R_INTERFACE_SOFTWARE_GPU").is_ok_and(|value| value == "1");
        match Self::select_hardware_adapter_for(software).await {
            Some(adapter) => {
                let gpu = GpuRenderer::from_adapter(adapter).await?;
                Ok(Self::Gpu(Box::new(gpu)))
            }
            None => Ok(Self::Cpu(Box::new(CpuRenderer::new(None)))),
        }
    }

    pub fn from_gpu(gpu: GpuRenderer) -> Self {
        Self::Gpu(Box::new(gpu))
    }

    /// Draws on the CPU, and hands its frames out as textures of `device` ([`Self::copy_frame_target`]).
    pub fn on_cpu_for(device: Arc<wgpu::Device>, queue: Arc<wgpu::Queue>) -> Self {
        let mut cpu = CpuRenderer::new(None);
        cpu.frames_to = Some((device, queue));
        Self::Cpu(Box::new(cpu))
    }

    pub fn adapter_info(&self) -> Option<&wgpu::AdapterInfo> {
        match self {
            Self::Gpu(gpu) => gpu.adapter_info(),
            Self::Cpu(cpu) => cpu.adapter_info(),
        }
    }

    pub fn wait_idle(&self) -> Result<()> {
        match self {
            Self::Gpu(gpu) => gpu.wait_idle(),
            Self::Cpu(cpu) => cpu.wait_idle(),
        }
    }

    pub fn poll_nonblocking(&self) {
        if let Self::Gpu(gpu) = self {
            let _ = gpu.device().poll(wgpu::PollType::Poll);
        }
    }

    pub fn poll_wait(&self) {
        if let Self::Gpu(gpu) = self {
            let _ = gpu.device().poll(wgpu::PollType::wait_indefinitely());
        }
    }

    pub fn release_readback(&self) {
        match self {
            Self::Gpu(gpu) => gpu.release_readback(),
            Self::Cpu(cpu) => cpu.release_readback(),
        }
    }

    pub fn release_scene_textures(&mut self) {
        match self {
            Self::Gpu(gpu) => gpu.release_scene_textures(),
            Self::Cpu(cpu) => cpu.release_scene_textures(),
        }
    }

    pub fn reset_scene_resources(&mut self) {
        match self {
            Self::Gpu(gpu) => gpu.reset_scene_resources(),
            Self::Cpu(cpu) => cpu.reset_scene_resources(),
        }
    }

    pub fn memory(&self) -> serde_json::Value {
        match self {
            Self::Gpu(gpu) => gpu.memory(),
            Self::Cpu(cpu) => cpu.memory(),
        }
    }

    pub fn render(&mut self, packet: &RenderPacket) -> Result<HeadlessFrame> {
        match self {
            Self::Gpu(gpu) => {
                let frame = gpu.render(packet)?;
                Ok(HeadlessFrame {
                    width: frame.width,
                    height: frame.height,
                    generation: frame.generation,
                    stats: frame.stats,
                })
            }
            Self::Cpu(cpu) => {
                let frame = cpu.render(packet)?;
                Ok(HeadlessFrame {
                    width: frame.width,
                    height: frame.height,
                    generation: frame.generation,
                    stats: frame.stats,
                })
            }
        }
    }

    pub fn readback_png_rgba(&self) -> Result<Vec<u8>> {
        match self {
            Self::Gpu(gpu) => gpu.readback_png_rgba(),
            Self::Cpu(cpu) => cpu.readback_png_rgba(),
        }
    }

    pub fn begin_readback(&self, region: Option<[u32; 4]>) -> Result<PendingReadback> {
        match self {
            Self::Gpu(gpu) => gpu.begin_readback(region),
            Self::Cpu(cpu) => Ok(PendingReadback::from_rgba(cpu.readback_png_rgba_region(region)?)),
        }
    }

    pub fn copy_frame_target(&self) -> Result<wgpu::Texture> {
        match self {
            Self::Gpu(gpu) => gpu.copy_frame_target(),
            Self::Cpu(cpu) => cpu.copy_frame_target(),
        }
    }
}

struct CpuLevel {
    width: u32,
    height: u32,
    bytes: LevelBytes,
}

impl CpuLevel {
    #[inline]
    fn as_slice(&self) -> &[u8] {
        &self.bytes
    }

    fn as_mut_slice(&mut self) -> &mut [u8] {
        let owned = match &self.bytes {
            LevelBytes::Shared(arc) => Some(arc.to_vec()),
            LevelBytes::Owned(_) => None,
        };
        if let Some(vec) = owned {
            self.bytes = LevelBytes::Owned(vec);
        }
        match &mut self.bytes {
            LevelBytes::Owned(vec) => vec.as_mut_slice(),
            LevelBytes::Shared(_) => unreachable!(),
        }
    }
}

struct CpuTexture {
    width: u32,
    height: u32,
    format: TextureFormat,
    levels: Vec<CpuLevel>,
    revision: Option<u64>,
    last_used: u64,
    transient_target: bool,
}

impl CpuTexture {
    fn new_target(width: u32, height: u32) -> Self {
        let len = width as usize * height as usize * 4;
        Self {
            width,
            height,
            format: TextureFormat::Rgba8,
            levels: vec![CpuLevel {
                width,
                height,
                bytes: LevelBytes::Owned(vec![0u8; len]),
            }],
            revision: None,
            last_used: 0,
            transient_target: false,
        }
    }

    #[inline]
    fn level(&self, lod: i32) -> Option<&CpuLevel> {
        if lod < 0 {
            return None;
        }
        self.levels.get(lod as usize)
    }

    #[inline]
    fn size_at(&self, lod: i32) -> [i32; 2] {
        match self.level(lod) {
            Some(l) => [l.width as i32, l.height as i32],
            None => [0, 0],
        }
    }

    #[inline]
    fn fetch_rgba8(&self, x: i32, y: i32, lod: i32) -> [i32; 4] {
        let Some(level) = self.level(lod) else {
            return [0; 4];
        };
        if x < 0 || y < 0 || x >= level.width as i32 || y >= level.height as i32 {
            return [0; 4];
        }
        let idx = (y as usize * level.width as usize + x as usize) * 4;
        let s = level.as_slice();
        match self.format {
            TextureFormat::Rgba8 => [
                i32::from(s[idx]),
                i32::from(s[idx + 1]),
                i32::from(s[idx + 2]),
                i32::from(s[idx + 3]),
            ],
            TextureFormat::R32Float => {
                let v = f32::from_le_bytes([s[idx], s[idx + 1], s[idx + 2], s[idx + 3]]);
                [to_byte(v), 0, 0, 255]
            }
            TextureFormat::Rgba32Float => {
                let b = (y as usize * level.width as usize + x as usize) * 16;
                [
                    to_byte(f32::from_le_bytes([s[b], s[b + 1], s[b + 2], s[b + 3]])),
                    to_byte(f32::from_le_bytes([s[b + 4], s[b + 5], s[b + 6], s[b + 7]])),
                    to_byte(f32::from_le_bytes([s[b + 8], s[b + 9], s[b + 10], s[b + 11]])),
                    to_byte(f32::from_le_bytes([s[b + 12], s[b + 13], s[b + 14], s[b + 15]])),
                ]
            }
        }
    }

    #[inline]
    fn fetch_f32(&self, x: i32, y: i32, lod: i32) -> [f32; 4] {
        let Some(level) = self.level(lod) else {
            return [0.0; 4];
        };
        if x < 0 || y < 0 || x >= level.width as i32 || y >= level.height as i32 {
            return [0.0; 4];
        }
        let s = level.as_slice();
        match self.format {
            TextureFormat::Rgba8 => {
                let idx = (y as usize * level.width as usize + x as usize) * 4;
                [
                    f32::from(s[idx]) / 255.0,
                    f32::from(s[idx + 1]) / 255.0,
                    f32::from(s[idx + 2]) / 255.0,
                    f32::from(s[idx + 3]) / 255.0,
                ]
            }
            TextureFormat::R32Float => {
                let idx = (y as usize * level.width as usize + x as usize) * 4;
                let v = f32::from_le_bytes([s[idx], s[idx + 1], s[idx + 2], s[idx + 3]]);
                [v, 0.0, 0.0, 1.0]
            }
            TextureFormat::Rgba32Float => {
                let b = (y as usize * level.width as usize + x as usize) * 16;
                [
                    f32::from_le_bytes([s[b], s[b + 1], s[b + 2], s[b + 3]]),
                    f32::from_le_bytes([s[b + 4], s[b + 5], s[b + 6], s[b + 7]]),
                    f32::from_le_bytes([s[b + 8], s[b + 9], s[b + 10], s[b + 11]]),
                    f32::from_le_bytes([s[b + 12], s[b + 13], s[b + 14], s[b + 15]]),
                ]
            }
        }
    }
}

pub struct CpuRenderedFrame {
    pub width: u32,
    pub height: u32,
    pub generation: u64,
    pub stats: GpuStats,
}

pub struct CpuRenderer {
    textures: rustc_hash::FxHashMap<TextureId, CpuTexture>,
    dummy: CpuTexture,
    frame_serial: u64,
    generation: u64,
    has_frame: bool,
    frame_size: [u32; 2],
    adapter_info: wgpu::AdapterInfo,
    /// Whose textures its frames are handed out as ([`HeadlessRenderer::on_cpu_for`])
    frames_to: Option<(Arc<wgpu::Device>, Arc<wgpu::Queue>)>,
}

impl CpuRenderer {
    pub fn default_adapter_info() -> wgpu::AdapterInfo {
        wgpu::AdapterInfo {
            name: "r-interface CPU renderer".into(),
            vendor: 0,
            device: 0,
            device_type: wgpu::DeviceType::Cpu,
            driver: String::new(),
            driver_info: String::new(),
            backend: wgpu::Backend::Noop,
        }
    }

    pub fn new(adapter_info: Option<wgpu::AdapterInfo>) -> Self {
        let adapter_info = adapter_info.unwrap_or_else(Self::default_adapter_info);
        Self {
            textures: Default::default(),
            dummy: CpuTexture::new_target(1, 1),
            frame_serial: 0,
            generation: 0,
            has_frame: false,
            frame_size: [0, 0],
            adapter_info,
            frames_to: None,
        }
    }

    pub fn adapter_info(&self) -> Option<&wgpu::AdapterInfo> {
        Some(&self.adapter_info)
    }

    pub fn wait_idle(&self) -> Result<()> {
        Ok(())
    }

    pub fn release_readback(&self) {}

    pub fn release_scene_textures(&mut self) {
        self.textures.clear();
        self.has_frame = false;
        self.frame_size = [0, 0];
    }

    pub fn reset_scene_resources(&mut self) {
        self.has_frame = false;
        self.textures.retain(|id, _| *id == FRAME_TARGET);
    }

    pub fn memory(&self) -> serde_json::Value {
        let textures: u64 = self
            .textures
            .values()
            .map(|t| t.levels.iter().map(|l| l.as_slice().len() as u64).sum::<u64>())
            .sum();
        serde_json::json!({
            "adapter": format!("{:?} {}", self.adapter_info.backend, self.adapter_info.name),
            "textures": self.textures.len(),
            "textureBytes": textures,
            "atlasPages": 0,
            "bindings": 0,
            "readbackBytes": 0,
            "stagingBytes": 0,
            "recordBytes": 0,
        })
    }

    pub fn render(&mut self, packet: &RenderPacket) -> Result<CpuRenderedFrame> {
        let started = Instant::now();
        validate_extent(packet.width, packet.height)?;
        if packet.unchanged {
            if !self.has_frame || self.frame_size != [packet.width, packet.height] {
                bail!("An unchanged packet needs the frame drawn before it");
            }
            for id in &packet.retire_textures {
                if *id != FRAME_TARGET {
                    self.textures.remove(id);
                }
            }
            if !self.textures.contains_key(&FRAME_TARGET) {
                bail!("An unchanged packet needs the frame drawn before it");
            }
            return Ok(CpuRenderedFrame {
                width: packet.width,
                height: packet.height,
                generation: self.generation,
                stats: GpuStats {
                    textures: self.textures.len(),
                    cpu_ms: started.elapsed().as_secs_f64() * 1000.0,
                    ..Default::default()
                },
            });
        }
        let mut target_extents: rustc_hash::FxHashMap<TextureId, [u32; 2]> = Default::default();
        target_extents.insert(FRAME_TARGET, [packet.width, packet.height]);
        for pass in &packet.passes {
            validate_extent(pass.width, pass.height)?;
            match target_extents.entry(pass.target) {
                std::collections::hash_map::Entry::Occupied(entry) => {
                    let expected = *entry.get();
                    if expected != [pass.width, pass.height] {
                        bail!(
                            "Render pass target {} has extent {}x{}, expected {}x{}",
                            pass.target.0,
                            pass.width,
                            pass.height,
                            expected[0],
                            expected[1]
                        );
                    }
                }
                std::collections::hash_map::Entry::Vacant(entry) => {
                    entry.insert([pass.width, pass.height]);
                }
            }
            for batch in &pass.batches {
                for &offset in &batch.record_offsets {
                    validate_record(&packet.texels, offset as usize, pass.width, pass.height)?;
                }
            }
        }
        self.has_frame = false;
        self.frame_serial += 1;
        let mut stats = GpuStats::default();
        for id in &packet.retire_textures {
            if *id != FRAME_TARGET {
                self.textures.remove(id);
            }
        }
        self.ensure_target(FRAME_TARGET, packet.width, packet.height)?;
        for upload in &packet.textures {
            stats.upload_bytes += self.upload_texture(upload)?;
        }
        for pass in &packet.passes {
            self.ensure_target(pass.target, pass.width, pass.height)?;
        }
        for pass in &packet.passes {
            for batch in &pass.batches {
                self.touch_batch(batch, pass.target)?;
            }
        }
        let texels = &packet.texels;
        for pass in &packet.passes {
            let mut target = self
                .textures
                .remove(&pass.target)
                .context("Missing render target")?;
            {
                let dst = target.levels[0].as_mut_slice();
                if let Some(c) = pass.clear {
                    for px in dst.chunks_exact_mut(4) {
                        px.copy_from_slice(&c);
                    }
                }
                for batch in &pass.batches {
                    if batch.record_offsets.is_empty() {
                        continue;
                    }
                    let bound = BoundTextures::resolve(batch, &self.textures, &self.dummy)?;
                    for &offset in &batch.record_offsets {
                        draw_record(
                            dst,
                            pass.width,
                            pass.height,
                            texels,
                            offset as usize,
                            batch.blend,
                            &bound,
                        );
                        stats.instances += 1;
                    }
                    stats.draw_calls += 1;
                }
            }
            if pass.target == FRAME_TARGET {
                stats.redrawn_pixels += u64::from(pass.width) * u64::from(pass.height);
            }
            self.textures.insert(pass.target, target);
        }
        self.textures.retain(|id, texture| {
            *id == FRAME_TARGET || !texture.transient_target || texture.last_used == self.frame_serial
        });
        self.has_frame = true;
        self.frame_size = [packet.width, packet.height];
        stats.passes = packet.passes.len() as u32;
        stats.textures = self.textures.len();
        stats.cpu_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok(CpuRenderedFrame {
            width: packet.width,
            height: packet.height,
            generation: self.generation,
            stats,
        })
    }

    pub fn readback_rgba(&self) -> Result<Vec<u8>> {
        let target = self
            .textures
            .get(&FRAME_TARGET)
            .context("No frame has been rendered")?;
        Ok(target.levels[0].as_slice().to_vec())
    }

    /// The frame in a texture of its own, as gpu.rs `copy_frame_target` makes one: work submitted after this call reads it.
    pub fn copy_frame_target(&self) -> Result<wgpu::Texture> {
        let (device, queue) = self.frames_to.as_ref().context("The CPU renderer has no device to hand its frame to")?;
        let target = self.textures.get(&FRAME_TARGET).context("No frame has been rendered")?;
        let size = wgpu::Extent3d { width: target.width, height: target.height, depth_or_array_layers: 1 };
        let copy = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("r-interface CPU frame"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: super::gpu::OUTPUT_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let rows = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(target.width * 4), rows_per_image: None };
        queue.write_texture(copy.as_image_copy(), target.levels[0].as_slice(), rows, size);
        Ok(copy)
    }

    pub fn readback_png_rgba(&self) -> Result<Vec<u8>> {
        self.readback_png_rgba_region(None)
    }

    pub fn readback_png_rgba_region(&self, region: Option<[u32; 4]>) -> Result<Vec<u8>> {
        let target = self
            .textures
            .get(&FRAME_TARGET)
            .context("No frame has been rendered")?;
        let [x, y, width, height] = region.unwrap_or([0, 0, target.width, target.height]);
        if width == 0
            || height == 0
            || x.checked_add(width).is_none_or(|end| end > target.width)
            || y.checked_add(height).is_none_or(|end| end > target.height)
        {
            bail!(
                "readback region {x},{y} {width}x{height} is not inside the {}x{} frame",
                target.width,
                target.height
            );
        }
        let table = unpremultiply_table();
        let src = target.levels[0].as_slice();
        let src_stride = target.width as usize * 4;
        let row_bytes = width as usize * 4;
        let mut rgba = vec![0u8; row_bytes * height as usize];
        for row in 0..height as usize {
            let src_start = (y as usize + row) * src_stride + x as usize * 4;
            let dst_start = row * row_bytes;
            let out = &mut rgba[dst_start..dst_start + row_bytes];
            out.copy_from_slice(&src[src_start..src_start + row_bytes]);
            for pixel in out.chunks_exact_mut(4) {
                let a = pixel[3];
                if a != 255 && a != 0 {
                    let divide = &table[a as usize];
                    pixel[0] = divide[pixel[0] as usize];
                    pixel[1] = divide[pixel[1] as usize];
                    pixel[2] = divide[pixel[2] as usize];
                }
            }
        }
        Ok(rgba)
    }

    fn ensure_target(&mut self, id: TextureId, width: u32, height: u32) -> Result<()> {
        validate_extent(width, height)?;
        let replace = self.textures.get(&id).is_none_or(|t| {
            t.width != width
                || t.height != height
                || t.format != TextureFormat::Rgba8
                || t.levels.len() != 1
        });
        if replace {
            self.textures.insert(id, CpuTexture::new_target(width, height));
            if id == FRAME_TARGET {
                self.generation += 1;
            }
        }
        let texture = self.textures.get_mut(&id).unwrap();
        texture.last_used = self.frame_serial;
        texture.transient_target = texture.revision.is_none();
        Ok(())
    }

    fn upload_texture(&mut self, upload: &TextureUpload) -> Result<u64> {
        if upload.id == FRAME_TARGET {
            bail!("Texture ID zero is reserved for the final frame");
        }
        let first = upload
            .levels
            .first()
            .context("Texture upload has no mip levels")?;
        validate_extent(first.width, first.height)?;
        let bpp = match upload.format {
            TextureFormat::Rgba8 | TextureFormat::R32Float => 4usize,
            TextureFormat::Rgba32Float => 16usize,
        };
        let levels_count = upload.levels.len() as u32;
        if levels_count > 32 - first.width.max(first.height).leading_zeros() {
            bail!("Texture upload has too many mip levels");
        }
        if let Some(existing) = self.textures.get_mut(&upload.id)
            && existing.width == first.width
            && existing.height == first.height
            && existing.levels.len() == upload.levels.len()
            && existing.format == upload.format
        {
            existing.last_used = self.frame_serial;
            if existing.revision == Some(upload.revision) {
                return Ok(0);
            }
        }
        let mut bytes = 0u64;
        let mut levels = Vec::with_capacity(upload.levels.len());
        for (mip, level) in upload.levels.iter().enumerate() {
            if level.width != (first.width >> mip).max(1)
                || level.height != (first.height >> mip).max(1)
                || level.bytes.len() != level.width as usize * level.height as usize * bpp
            {
                bail!("Texture upload has invalid mip dimensions or pixel byte length");
            }
            bytes += level.bytes.len() as u64;
            levels.push(CpuLevel {
                width: level.width,
                height: level.height,
                bytes: level.bytes.clone(),
            });
        }
        self.textures.insert(
            upload.id,
            CpuTexture {
                width: first.width,
                height: first.height,
                format: upload.format,
                levels,
                revision: Some(upload.revision),
                last_used: self.frame_serial,
                transient_target: false,
            },
        );
        Ok(bytes)
    }

    fn touch_batch(&mut self, batch: &DrawBatch, target: TextureId) -> Result<()> {
        for id in batch
            .image_slots
            .iter()
            .copied()
            .chain([batch.glyphs, batch.layer])
            .flatten()
        {
            if id == target {
                bail!("A draw cannot sample its own render target");
            }
            match self.textures.get_mut(&id) {
                Some(texture) => texture.last_used = self.frame_serial,
                None => bail!("Missing GPU texture {}", id.0),
            }
        }
        Ok(())
    }
}

fn validate_extent(width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 || width > MAX_TEXTURE_SIDE || height > MAX_TEXTURE_SIDE {
        bail!("Invalid texture extent {width}x{height}");
    }
    Ok(())
}

fn require_texels(texels: &[[f32; 4]], r: usize, start: usize, len: usize) -> Result<()> {
    let end = r
        .checked_add(start)
        .and_then(|v| v.checked_add(len))
        .ok_or_else(|| anyhow::anyhow!("Record offset overflow at {r}"))?;
    if end > texels.len() {
        bail!("Record at {r} needs texels [{start}..{}) outside packet length {}", start.saturating_add(len), texels.len());
    }
    Ok(())
}

fn nonneg_index(value: f32, label: &str) -> Result<usize> {
    if !(0.0..=1_073_741_824.0).contains(&value) {
        bail!("Invalid record {label} value {value}");
    }
    Ok(value as usize)
}

fn validate_selection(texels: &[[f32; 4]], r: usize, at: usize) -> Result<()> {
    require_texels(texels, r, at, 1)?;
    let s = texels[r + at];
    if s[0] as i32 != 0 {
        let count = nonneg_index(s[1], "selection count")?;
        require_texels(texels, r, at + 1, count)?;
    }
    Ok(())
}

fn validate_paint(texels: &[[f32; 4]], r: usize, paint_at: usize) -> Result<()> {
    require_texels(texels, r, paint_at, 2)?;
    let vg = texels[r + 2][3];
    if vg > 0.0 {
        let k = nonneg_index(vg, "vertex gradient offset")?;
        require_texels(texels, r, k, 5)?;
    }
    let p0 = texels[r + paint_at];
    if p0[0] < 0.5 {
        return Ok(());
    }
    let g = nonneg_index(p0[1], "gradient offset")?;
    require_texels(texels, r, g, 1)?;
    let h = texels[r + g];
    let gkind = h[0] as i32;
    match gkind {
        0 => {}
        1 => require_texels(texels, r, g, 9)?,
        2 => require_texels(texels, r, g, 12)?,
        _ => {
            if !(4.0..=1024.0).contains(&h[2]) {
                bail!("Invalid gradient interval count {}", h[2]);
            }
            let n = h[2] as usize;
            if (n & 3) != 0 {
                bail!("Invalid gradient interval count {n}");
            }
            let chunks = n >> 2;
            require_texels(texels, r, g, 7 + chunks + 2 * n)?;
        }
    }
    Ok(())
}

fn finite_offset(value: f32, max: usize, label: &str) -> Result<usize> {
    if !(0.0..=(max as f32)).contains(&value) {
        bail!("Invalid record {label} value {value}");
    }
    Ok(value as usize)
}

fn validate_tap_weights(
    texels: &[[f32; 4]],
    r: usize,
    tap_base: i64,
    origin: i32,
    range: std::ops::Range<u32>,
    bounds: Option<[f32; 2]>,
    label: &str,
) -> Result<()> {
    let origin = i64::from(origin);
    for p in range {
        if let Some([lo, hi]) = bounds {
            let f = p as f32 + 0.5;
            if f < lo || f >= hi {
                continue;
            }
        }
        let w = rec_i64(texels, r, tap_base + (i64::from(p) - origin))[2];
        if !(0.0..=256.0).contains(&w) {
            bail!("Invalid {label} tap weight {w}");
        }
    }
    Ok(())
}

fn validate_record(texels: &[[f32; 4]], r: usize, pass_width: u32, pass_height: u32) -> Result<()> {
    require_texels(texels, r, 0, 4)?;
    let head = texels[r + 2];
    let kind = head[0] as i32;
    match kind {
        1 => {
            require_texels(texels, r, 0, 6)?;
            validate_paint(texels, r, 4)?;
        }
        3 => {
            require_texels(texels, r, 0, 11)?;
            validate_paint(texels, r, 9)?;
            let shape = texels[r + 5];
            let flags = shape[3] as i32;
            let outline = (flags & 64) != 0;
            let rounded = (flags & 2) != 0;
            let hard = (flags & 4) != 0;
            if outline {
                let at = texels[r + 6];
                let first = nonneg_index(at[0], "outline offset")?;
                let count = nonneg_index(at[1], "outline edge count")?;
                let needed = (count / 2)
                    .checked_add(1)
                    .ok_or_else(|| anyhow::anyhow!("Outline edge count overflow"))?;
                require_texels(texels, r, first, needed)?;
            }
            let strips = texels[r + 6][0];
            if shape[2] > 0.0 && !rounded && hard && strips > 0.0 {
                let s = nonneg_index(strips, "strip offset")?;
                require_texels(texels, r, s, 8)?;
            }
        }
        6 => {
            require_texels(texels, r, 0, 8)?;
            let quad = texels[r + 3];
            let info = texels[r + 5];
            let taps = texels[r + 6];
            if !quad[0].is_finite() || !quad[1].is_finite() {
                bail!("Invalid image quad origin {:?}", [quad[0], quad[1]]);
            }
            if !(0.0..=30.0).contains(&info[1]) {
                bail!("Invalid image mip level {}", info[1]);
            }
            if !(0.0..=256.0).contains(&info[2]) {
                bail!("Invalid image mip blend fraction {}", info[2]);
            }
            let flags = info[3] as i32;
            let pixelated = (flags & 1) != 0;
            if (flags & 4) != 0 {
                require_texels(texels, r, 0, 9)?;
            }
            if head[1] > 0.0 {
                let at = nonneg_index(head[1].floor(), "image uv offset")?;
                require_texels(texels, r, at, 2)?;
            }
            if !(pixelated && head[1] > 0.0) {
                finite_offset(taps[0], texels.len(), "image x tap offset")?;
                finite_offset(taps[1], texels.len(), "image y tap offset")?;
                let f = info[2] as i32;
                if !pixelated && f > 0 {
                    finite_offset(taps[2], texels.len(), "image mip x tap offset")?;
                    finite_offset(taps[3], texels.len(), "image mip y tap offset")?;
                }
                if !pixelated
                    && let Some((x0, y0, x1, y1, _)) = quad_bounds(texels, r, pass_width, pass_height)
                {
                    let nr = texels[r + 4];
                    let rx = Some([nr[0], nr[2]]);
                    let ry = Some([nr[1], nr[3]]);
                    validate_tap_weights(texels, r, taps[0] as i64, quad[0] as i32, x0..x1, rx, "image x")?;
                    validate_tap_weights(texels, r, taps[1] as i64, quad[1] as i32, y0..y1, ry, "image y")?;
                    if f > 0 {
                        validate_tap_weights(texels, r, taps[2] as i64, quad[0] as i32, x0..x1, rx, "image mip x")?;
                        validate_tap_weights(texels, r, taps[3] as i64, quad[1] as i32, y0..y1, ry, "image mip y")?;
                    }
                }
            }
        }
        7 => {
            require_texels(texels, r, 0, 14)?;
            let bounds = texels[r + 5];
            if !bounds.iter().all(|v| v.is_finite()) || bounds[0] > bounds[2] || bounds[1] > bounds[3] {
                bail!("Invalid rotated image bounds {bounds:?}");
            }
            let levels = texels[r + 7][3];
            if !(1.0..=31.0).contains(&levels) {
                bail!("Invalid rotated image mip count {levels}");
            }
            let count = nonneg_index(texels[r + 7][1], "rotated image quad count")?;
            // (after the strips' levels, the grid corners of a rounded quad that isn't a quarter turn)
            let flags = texels[r + 7][2] as i32;
            let tail = if (flags & 4) != 0 && (flags & 2) == 0 { 18 } else { 16 };
            let extra = count
                .checked_mul(3)
                .and_then(|v| v.checked_add(tail))
                .ok_or_else(|| anyhow::anyhow!("Rotated image quad count overflow"))?;
            require_texels(texels, r, 0, extra)?;
            for i in 0..count {
                let qb = texels[r + 14 + i * 3];
                if !qb.iter().all(|v| v.is_finite()) || qb[0] > qb[2] || qb[1] > qb[3] {
                    bail!("Invalid rotated image quad bounds {qb:?}");
                }
            }
        }
        11 => {
            require_texels(texels, r, 0, 7)?;
            let geo = texels[r + 3];
            let info = texels[r + 4];
            let flags = info[0] as i32;
            let resamp_x = (flags & 8) != 0;
            let resamp_y = (flags & 16) != 0;
            if resamp_x {
                finite_offset(info[2], texels.len(), "group x tap offset")?;
            }
            if resamp_y {
                finite_offset(info[3], texels.len(), "group y tap offset")?;
            }
            if (resamp_x || resamp_y)
                && let Some((x0, y0, x1, y1, _)) = quad_bounds(texels, r, pass_width, pass_height)
            {
                if resamp_x {
                    validate_tap_weights(texels, r, info[2] as i64, geo[0] as i32, x0..x1, None, "group x")?;
                }
                if resamp_y {
                    validate_tap_weights(texels, r, info[3] as i64, geo[1] as i32, y0..y1, None, "group y")?;
                }
            }
        }
        15 => {
            require_texels(texels, r, 0, 6)?;
            validate_selection(texels, r, 5)?;
            let tr_at = nonneg_index(head[2], "text transform offset")?;
            require_texels(texels, r, tr_at, 3)?;
            let m = texels[r + tr_at];
            let t = texels[r + tr_at + 1];
            let size = texels[r + tr_at + 2];
            if !m.iter().all(|v| v.is_finite()) || !t.iter().all(|v| v.is_finite()) {
                bail!("Invalid text quad transform");
            }
            if !(0.0..=1_048_576.0).contains(&size[0]) || !(0.0..=1_048_576.0).contains(&size[1]) {
                bail!("Invalid text quad dimensions {:?}", [size[0], size[1]]);
            }
        }
        17 => {
            require_texels(texels, r, 0, 5)?;
            let h = texels[r + 3];
            if !h.iter().all(|v| (1.0..=1_048_576.0).contains(v)) {
                bail!("Invalid segment dimensions {h:?}");
            }
        }
        18 => {
            require_texels(texels, r, 0, 5)?;
            validate_selection(texels, r, 4)?;
            if head[1] > 0.0
                && (!(1.0..=1_048_576.0).contains(&head[1])
                    || !(1.0..=1_048_576.0).contains(&head[2]))
            {
                bail!("Invalid tiled layer dimensions {:?}", [head[1], head[2]]);
            }
        }
        _ => {}
    }
    Ok(())
}

struct BoundTextures<'a> {
    glyphs: &'a CpuTexture,
    layer: &'a CpuTexture,
    images: [&'a CpuTexture; 8],
}

impl<'a> BoundTextures<'a> {
    fn resolve(
        batch: &DrawBatch,
        textures: &'a rustc_hash::FxHashMap<TextureId, CpuTexture>,
        dummy: &'a CpuTexture,
    ) -> Result<Self> {
        let lookup = |id: Option<TextureId>| -> Result<&'a CpuTexture> {
            match id {
                Some(id) => textures
                    .get(&id)
                    .with_context(|| format!("Missing GPU texture {}", id.0)),
                None => Ok(dummy),
            }
        };
        let glyphs = lookup(batch.glyphs)?;
        let layer = lookup(batch.layer)?;
        let mut images = [dummy; 8];
        for (i, slot) in batch.image_slots.iter().enumerate() {
            images[i] = lookup(*slot)?;
        }
        Ok(Self { glyphs, layer, images })
    }

    #[inline]
    fn image(&self, slot: i32) -> Option<&'a CpuTexture> {
        match slot {
            0..=7 => Some(self.images[slot as usize]),
            8 => Some(self.layer),
            _ => None,
        }
    }

    #[inline]
    fn image_texel_bytes(&self, slot: i32, x: i32, y: i32, lod: i32) -> [i32; 4] {
        match self.image(slot) {
            Some(tex) => tex.fetch_rgba8(x, y, lod),
            None => [0; 4],
        }
    }

    #[inline]
    fn image_texel_f32(&self, slot: i32, x: i32, y: i32, lod: i32) -> [f32; 4] {
        match self.image(slot) {
            Some(tex) => tex.fetch_f32(x, y, lod),
            None => [0.0; 4],
        }
    }

    #[inline]
    fn image_size(&self, slot: i32, lod: i32) -> [i32; 2] {
        match self.image(slot) {
            Some(tex) => tex.size_at(lod),
            None => [1, 1],
        }
    }
}

#[inline]
fn rec(texels: &[[f32; 4]], base: usize, i: i32) -> [f32; 4] {
    let idx = base as isize + i as isize;
    if idx < 0 || idx as usize >= texels.len() {
        [0.0; 4]
    } else {
        texels[idx as usize]
    }
}

#[inline]
fn rec_i64(texels: &[[f32; 4]], base: usize, i: i64) -> [f32; 4] {
    let Ok(base_i) = i64::try_from(base) else {
        return [0.0; 4];
    };
    let Some(idx) = base_i.checked_add(i) else {
        return [0.0; 4];
    };
    if idx < 0 {
        [0.0; 4]
    } else {
        texels.get(idx as usize).copied().unwrap_or([0.0; 4])
    }
}

#[inline]
fn byte_float(texels: &[[f32; 4]], k: i32) -> f32 {
    if !(0..256).contains(&k) {
        return 0.0;
    }
    let idx = (k >> 2) as usize;
    if idx < texels.len() {
        texels[idx][(k & 3) as usize]
    } else {
        k as f32 / 255.0
    }
}

#[inline]
fn mul_div255(a: i32, b: i32) -> i32 {
    (a * b + 127) / 255
}

#[inline]
fn to_byte(v: f32) -> i32 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5).floor() as i32
}

#[inline]
fn conv12(x: f32) -> i32 {
    let t = (x.clamp(0.0, 1.0) * 4096.0).floor() as i32;
    (t * 255 + 2047) >> 12
}

#[inline]
fn conv12_vec4(c: [f32; 4]) -> [i32; 4] {
    [conv12(c[0]), conv12(c[1]), conv12(c[2]), conv12(c[3])]
}

#[inline]
fn gpu8_mul(q: f32, f: f32) -> i32 {
    if q <= 0.0 || q.is_nan() || f <= 0.0 || f.is_nan() {
        return 0;
    }
    if q.is_infinite() || f.is_infinite() {
        return 255;
    }
    let (bq, bf) = (q.to_bits(), f.to_bits());
    let (eq, ef) = ((bq >> 23) as i32 - 127, (bf >> 23) as i32 - 127);
    let (mq, mf) = ((bq & 0x7F_FFFF) | 0x80_0000, (bf & 0x7F_FFFF) | 0x80_0000);
    let (a1, a0, b1, b0) = (mq >> 12, mq & 0xFFF, mf >> 12, mf & 0xFFF);
    let mid = a1 * b0 + a0 * b1;
    let x = a1 * b1 + ((mid + ((a0 * b0) >> 12)) >> 12);
    let shift = 34 - eq - ef - 24;
    let t12 = if shift >= 32 {
        0u32
    } else if shift <= 0 {
        4096u32
    } else {
        (x >> (shift as u32)).min(4096)
    };
    ((t12 * 255 + 2047) >> 12) as i32
}

#[inline]
fn gpu8_tinted(q: f32, t: i32) -> i32 {
    if q <= 0.0 || q.is_nan() || t <= 0 {
        return 0;
    }
    let t = t.min(255) as u32;
    if q.is_infinite() {
        return 255;
    }
    let b = q.to_bits();
    let e = (b >> 23) as i32 - 127;
    let n = ((b & 0x7F_FFFF) | 0x80_0000) * t;
    let shift = 11 - e;
    let t12 = if shift >= 32 {
        0u32
    } else if shift <= 0 {
        4096u32
    } else {
        ((n / 255) >> (shift as u32)).min(4096)
    };
    ((t12 * 255 + 2047) >> 12) as i32
}

#[inline]
fn unpack_rgb(packed: f32) -> [i32; 3] {
    let p = packed as i32;
    [(p >> 16) & 255, (p >> 8) & 255, p & 255]
}

#[inline]
fn div_rn(x: f32, y: f32) -> f32 {
    if x <= 0.0 || x.is_nan() || y <= 0.0 || y.is_nan() {
        return 0.0;
    }
    if !x.is_finite() || !y.is_finite() {
        return if x.is_infinite() && !y.is_infinite() { f32::INFINITY } else { 0.0 };
    }
    let (bx, by) = (x.to_bits(), y.to_bits());
    let mut e = (bx >> 23) as i32 - (by >> 23) as i32;
    let mut mx = (bx & 0x7F_FFFF) | 0x80_0000;
    let my = (by & 0x7F_FFFF) | 0x80_0000;
    if mx < my {
        mx <<= 1;
        e -= 1;
    }
    let mut r = mx - my;
    let mut q = 1u32;
    for _ in 0..3 {
        r <<= 8;
        let digit = r / my;
        r -= digit * my;
        q = (q << 8) | digit;
    }
    let mut mantissa = q >> 1;
    if (q & 1) != 0 && (r != 0 || (mantissa & 1) != 0) {
        mantissa += 1;
        if mantissa == 0x100_0000 {
            mantissa >>= 1;
            e += 1;
        }
    }
    let exp = e + 127;
    if exp <= 0 {
        return 0.0;
    }
    if exp >= 255 {
        return f32::INFINITY;
    }
    f32::from_bits(((exp as u32) << 23) | (mantissa & 0x7F_FFFF))
}

#[inline]
fn level_weights(g: i32, wx: i32, wy: i32) -> [i32; 4] {
    let g = g.clamp(0, 256);
    let wx = wx.clamp(0, 256);
    let wy = wy.clamp(0, 256);
    let right = (g * wx + 128) >> 8;
    let left = g - right;
    let top_left = (left * (256 - wy) + 128) >> 8;
    let bottom_right = (right * wy + 128) >> 8;
    [top_left, right - bottom_right, left - top_left, bottom_right]
}

#[inline]
fn weighed(w: [i32; 4], a: [i32; 4], b: [i32; 4], c: [i32; 4], d: [i32; 4]) -> [i32; 4] {
    [
        a[0] * w[0] + b[0] * w[1] + c[0] * w[2] + d[0] * w[3],
        a[1] * w[0] + b[1] * w[1] + c[1] * w[2] + d[1] * w[3],
        a[2] * w[0] + b[2] * w[1] + c[2] * w[2] + d[2] * w[3],
        a[3] * w[0] + b[3] * w[1] + c[3] * w[2] + d[3] * w[3],
    ]
}

#[inline]
fn level_sum(bound: &BoundTextures<'_>, slot: i32, lod: i32, tx: [f32; 4], ty: [f32; 4], g: i32) -> [i32; 4] {
    let w = level_weights(g, tx[2] as i32, ty[2] as i32);
    let a = if w[0] != 0 { bound.image_texel_bytes(slot, tx[0] as i32, ty[0] as i32, lod) } else { [0; 4] };
    let b = if w[1] != 0 { bound.image_texel_bytes(slot, tx[1] as i32, ty[0] as i32, lod) } else { [0; 4] };
    let c = if w[2] != 0 { bound.image_texel_bytes(slot, tx[0] as i32, ty[1] as i32, lod) } else { [0; 4] };
    let d = if w[3] != 0 { bound.image_texel_bytes(slot, tx[1] as i32, ty[1] as i32, lod) } else { [0; 4] };
    weighed(w, a, b, c, d)
}

#[inline]
fn filtered(sum: [i32; 4]) -> [f32; 4] {
    std::array::from_fn(|i| {
        let k = ((sum[i] * 257 + 128) >> 8) as u32;
        let hi = (k >> 9).min(1);
        let mid = (k >> 8).min(1) - hi;
        let n = (k.wrapping_mul(65537).wrapping_add(k & mid)) | hi;
        (n as f32) * (1.0 / 4294967296.0f32)
    })
}

#[inline]
fn blend_pixel(dst: &mut [u8], src: [u8; 4], mode: BlendMode) {
    let sa = src[3];
    match mode {
        BlendMode::Premultiplied => {
            if sa == 255 {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
                dst[3] = 255;
            } else {
                let inv = 255u32 - u32::from(sa);
                dst[0] = (u32::from(src[0]) + (u32::from(dst[0]) * inv + 127) / 255).min(255) as u8;
                dst[1] = (u32::from(src[1]) + (u32::from(dst[1]) * inv + 127) / 255).min(255) as u8;
                dst[2] = (u32::from(src[2]) + (u32::from(dst[2]) * inv + 127) / 255).min(255) as u8;
                dst[3] = (u32::from(sa) + (u32::from(dst[3]) * inv + 127) / 255).min(255) as u8;
            }
        }
        BlendMode::Image => {
            if sa == 255 {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
                dst[3] = 255;
            } else if sa != 0 {
                let a = u32::from(sa);
                let inv = 255u32 - a;
                dst[0] = ((u32::from(src[0]) * a + u32::from(dst[0]) * inv + 127) / 255) as u8;
                dst[1] = ((u32::from(src[1]) * a + u32::from(dst[1]) * inv + 127) / 255) as u8;
                dst[2] = ((u32::from(src[2]) * a + u32::from(dst[2]) * inv + 127) / 255) as u8;
                dst[3] = (a + (u32::from(dst[3]) * inv + 127) / 255) as u8;
            }
        }
    }
}

#[inline]
fn bayer_dither(x: i32, y: i32) -> f32 {
    let ux = (x & 7) as u32;
    let uy = (y & 7) as u32;
    let m = ((uy & 1) << 5)
        | ((ux & 1) << 4)
        | ((uy & 2) << 2)
        | ((ux & 2) << 1)
        | ((uy & 4) >> 1)
        | ((ux & 4) >> 2);
    let value = ((2 * m + 1) * 255 + 64) / 128;
    value as f32 / 255.0 - 0.5
}

const DITHER_RANGE: f32 = 0.003_921_569;

fn colorizer(texels: &[[f32; 4]], r: usize, g: i32, kind: i32, n: i32, t: f32) -> [f32; 4] {
    if kind == 1 {
        let a = rec(texels, r, g + 7);
        let b = rec(texels, r, g + 8);
        return [
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
            a[3] + (b[3] - a[3]) * t,
        ];
    }
    if kind == 2 {
        let (s, b) = if t < rec(texels, r, g + 11)[0] {
            (rec(texels, r, g + 7), rec(texels, r, g + 9))
        } else {
            (rec(texels, r, g + 8), rec(texels, r, g + 10))
        };
        return [t * s[0] + b[0], t * s[1] + b[1], t * s[2] + b[2], t * s[3] + b[3]];
    }
    let chunks = n >> 2;
    if chunks <= 0 {
        return [0.0; 4];
    }
    let (mut low, mut high, mut chunk) = (0i32, chunks - 1, (chunks - 1) / 2);
    for lp in 0..8 {
        if (1 << lp) >= chunks {
            break;
        }
        if t < rec(texels, r, g + 7 + chunk)[3] {
            high = chunk;
        } else {
            low = chunk + 1;
        }
        chunk = (low + high) / 2;
    }
    let th = rec(texels, r, g + 7 + chunk);
    let pos = if t < th[1] {
        if t < th[0] { 0 } else { 1 }
    } else if t < th[2] {
        2
    } else {
        3
    } + 4 * chunk;
    let s = rec(texels, r, g + 7 + chunks + pos);
    let b = rec(texels, r, g + 7 + chunks + n + pos);
    [t * s[0] + b[0], t * s[1] + b[1], t * s[2] + b[2], t * s[3] + b[3]]
}

fn gradient_color(texels: &[[f32; 4]], r: usize, g: i32, x: [f32; 2], dither_origin: [f32; 2], v_grad_x: f32) -> [f32; 4] {
    let h = rec(texels, r, g);
    let kind = h[0] as i32;
    if kind == 0 {
        return [0.0; 4];
    }
    let flags = h[1] as i32;
    let coord = if (flags & 2) != 0 {
        v_grad_x
    } else {
        let (m, tr, l0, l1) = (rec(texels, r, g + 1), rec(texels, r, g + 2), rec(texels, r, g + 3), rec(texels, r, g + 4));
        let local = [l0[0] * x[0] + l0[2] * x[1] + l1[0], l0[1] * x[0] + l0[3] * x[1] + l1[1]];
        m[0] * local[0] + m[2] * local[1] + tr[0]
    };
    let t = coord + 0.00001;
    let mut color = if t < 0.0 {
        rec(texels, r, g + 5)
    } else if t > 1.0 {
        rec(texels, r, g + 6)
    } else {
        let mut c = colorizer(texels, r, g, kind, h[2] as i32, t);
        if (flags & 1) == 0 {
            c[0] *= c[3];
            c[1] *= c[3];
            c[2] *= c[3];
        }
        c
    };
    let cell_x = (x[0] - dither_origin[0]).floor() as i32;
    let cell_y = (x[1] - dither_origin[1]).floor() as i32;
    let d = bayer_dither(cell_x, cell_y) * DITHER_RANGE;
    let max_a = if color[3].is_finite() { color[3].max(0.0) } else { 0.0 };
    color[0] = (color[0] + d).clamp(0.0, max_a);
    color[1] = (color[1] + d).clamp(0.0, max_a);
    color[2] = (color[2] + d).clamp(0.0, max_a);
    color
}

#[inline]
fn paint_float(texels: &[[f32; 4]], r: usize, p: i32, x: [f32; 2], v_grad_x: f32) -> [f32; 4] {
    let p0 = rec(texels, r, p);
    let p1 = rec(texels, r, p + 1);
    if p0[0] < 0.5 {
        [p0[1] / 255.0, p0[2] / 255.0, p0[3] / 255.0, p1[0] / 255.0]
    } else {
        gradient_color(texels, r, p0[1] as i32, x, [p1[1], p1[2]], v_grad_x)
    }
}

#[inline]
fn corner_edge(d: f32, slope: f32) -> f32 {
    let s = if slope > 0.0 { slope } else { 1.0 };
    let t = (0.5 - d / s).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn quadrant_radius(p: [f32; 2], radii: [f32; 4]) -> f32 {
    if p[1] < 0.0 {
        if p[0] < 0.0 { radii[0] } else { radii[1] }
    } else if p[0] < 0.0 {
        radii[3]
    } else {
        radii[2]
    }
}

#[inline]
fn box_distance(p: [f32; 2], half_size: [f32; 2], r: f32) -> f32 {
    let qx = p[0].abs() - half_size[0] + r;
    let qy = p[1].abs() - half_size[1] + r;
    (if qx > 0.0 && qy > 0.0 { (qx * qx + qy * qy).sqrt() } else { qx.max(qy) }) - r
}

#[inline]
fn box_gradient(p: [f32; 2], half_size: [f32; 2], r: f32) -> [f32; 2] {
    let qx = p[0].abs() - half_size[0] + r;
    let qy = p[1].abs() - half_size[1] + r;
    let g = if qx > 0.0 && qy > 0.0 {
        let len = (qx * qx + qy * qy).sqrt();
        [qx / len, qy / len]
    } else if qx > qy {
        [1.0, 0.0]
    } else {
        [0.0, 1.0]
    };
    [if p[0] < 0.0 { -g[0] } else { g[0] }, if p[1] < 0.0 { -g[1] } else { g[1] }]
}

#[inline]
fn to_local(m: [f32; 4], t: [f32; 4], x: [f32; 2]) -> [f32; 2] {
    let dx = x[0] - t[2];
    let dy = x[1] - t[3];
    // Match SPIR-V -> hardware shader FMA contraction of `((m.x * dx) + (m.z * dy)) + t.x`.
    [m[0].mul_add(dx, m[2] * dy) + t[0], m[1].mul_add(dx, m[3] * dy) + t[1]]
}

/// The shader's ownSide: on which side of a pixel centre, on each of a turned box's axes, the part lies that a centre on the
/// line between two of them belongs to (the one on its right on the screen, or below it if the line is level)
#[inline]
fn own_side(m: [f32; 4]) -> [f32; 2] {
    [0, 1].map(|k| {
        let v = if m[k].abs() > 1e-6 { m[k] } else { m[k + 2] };
        if v == 0.0 { 0.0 } else { v.signum() }
    })
}

/// The radius of the corner in whose quarter of the turned box the pixel lies
#[inline]
fn own_radius(p: [f32; 2], m: [f32; 4], radii: [f32; 4]) -> f32 {
    let side = own_side(m);
    quadrant_radius([p[0] + side[0] * 0.004, p[1] + side[1] * 0.004], radii)
}

/// The quarter of a corner of radius 0: covered whole, the caller cuts it at the quad
#[inline]
fn square_corner(p: [f32; 2], half_size: [f32; 2]) -> f32 {
    if box_distance(p, half_size, 0.0) < 0.5 { 1.0 } else { 0.0 }
}

/// The shader's inBox: whether the turned box holds the point p of its axes
#[inline]
fn in_box(p: [f32; 2], m: [f32; 4], half_size: [f32; 2]) -> bool {
    let (side, step) = (own_side(m), half_size[0].max(half_size[1]) * 2.4e-7);
    (0..2).all(|k| (p[k] + side[k] * step).abs() < half_size[k])
}

#[inline]
fn corner_coverage_block(p: [f32; 2], m: [f32; 4], t: [f32; 4], x: [f32; 2], half_size: [f32; 2], radii: [f32; 4]) -> f32 {
    let r = own_radius(p, m, radii);
    if r <= 0.0 {
        return square_corner(p, half_size);
    }
    let bx = (x[0] * 0.5).floor() * 2.0 + 0.5;
    let by = (x[1] * 0.5).floor() * 2.0 + 0.5;
    let corner = box_distance(to_local(m, t, [bx, by]), half_size, r);
    let across = box_distance(to_local(m, t, [bx + 1.0, by]), half_size, r);
    let down = box_distance(to_local(m, t, [bx, by + 1.0]), half_size, r);
    corner_edge(box_distance(p, half_size, r), (across - corner).abs() + (down - corner).abs())
}

#[inline]
fn corner_coverage_screen(p: [f32; 2], m: [f32; 4], half_size: [f32; 2], radii: [f32; 4]) -> f32 {
    let r = own_radius(p, m, radii);
    if r <= 0.0 {
        return square_corner(p, half_size);
    }
    let g = box_gradient(p, half_size, r);
    corner_edge(
        box_distance(p, half_size, r),
        (g[0] * m[0] + g[1] * m[1]).abs() + (g[0] * m[2] + g[1] * m[3]).abs(),
    )
}

#[inline]
fn turned_quad(p: [f32; 2], half_size: [f32; 2]) -> f32 {
    let qx = p[0].abs() - half_size[0];
    let qy = p[1].abs() - half_size[1];
    (1.0 - qx.max(qy)).clamp(0.0, 1.0)
}

#[inline]
fn grid_corners(top: [f32; 4], bottom: [f32; 4], px: i32, py: i32) -> bool {
    let q = [
        [i64::from(top[0] as i32), i64::from(top[1] as i32)],
        [i64::from(top[2] as i32), i64::from(top[3] as i32)],
        [i64::from(bottom[0] as i32), i64::from(bottom[1] as i32)],
        [i64::from(bottom[2] as i32), i64::from(bottom[3] as i32)],
    ];
    super::geometry::grid_inside(&q, i64::from(px), i64::from(py))
}

#[inline]
fn grid_quad(texels: &[[f32; 4]], r: usize, at: i32, px: i32, py: i32) -> bool {
    grid_corners(rec(texels, r, at), rec(texels, r, at + 1), px, py)
}

#[inline]
fn edge_left_of(a: [i32; 2], b: [i32; 2], c: [i64; 2]) -> bool {
    let (ay, by) = (i64::from(a[1]), i64::from(b[1]));
    if (ay <= c[1]) == (by <= c[1]) {
        return false;
    }
    let (ax, bx) = (i64::from(a[0]), i64::from(b[0]));
    let (ex, ey, dx, dy) = if by < ay {
        (ax - bx, ay - by, c[0] - bx, c[1] - by)
    } else {
        (bx - ax, by - ay, c[0] - ax, c[1] - ay)
    };
    i128::from(dx) * i128::from(ey) - i128::from(dy) * i128::from(ex) >= 0
}

#[inline]
fn outline_side(p: [f32; 2], half_size: [f32; 2], r: f32) -> f32 {
    let qx = p[0].abs() - half_size[0];
    let qy = p[1].abs() - half_size[1];
    let side = qx.max(qy);
    if side > 1.0 {
        return -1.0;
    }
    if side < -1.0 && qx.min(qy) < -r - 1.0 { 1.0 } else { 0.0 }
}

#[inline]
fn in_outline(texels: &[[f32; 4]], r: usize, pixel: [i32; 2], p: [f32; 2], half_size: [f32; 2], at: [f32; 4]) -> bool {
    let side = outline_side(p, half_size, at[2]);
    if side != 0.0 {
        return side > 0.0;
    }
    let first = at[0] as usize;
    let count = at[1] as usize;
    let c = [i64::from(pixel[0]) * 256 + 128, i64::from(pixel[1]) * 256 + 128];
    let mut two = texels[r + first];
    let mut a = [two[0] as i32, two[1] as i32];
    let mut inside = false;
    for i in 1..=count {
        if (i & 1) == 0 {
            two = texels[r + first + (i >> 1)];
        }
        let b = if (i & 1) == 0 { [two[0] as i32, two[1] as i32] } else { [two[2] as i32, two[3] as i32] };
        if edge_left_of(a, b, c) {
            inside = !inside;
        }
        a = b;
    }
    inside
}

#[inline]
fn selection_allows_at(texels: &[[f32; 4]], r: usize, at: i32, x: [f32; 2]) -> bool {
    let s = rec(texels, r, at);
    let mode = s[0] as i32;
    if mode == 0 {
        return true;
    }
    let remaining = texels.len().saturating_sub(r.saturating_add(at.max(0) as usize).saturating_add(1));
    let count = (s[1].max(0.0) as usize).min(remaining) as i32;
    let mut inside = false;
    for i in 0..count {
        let rc = rec(texels, r, at + 1 + i);
        if x[0] >= rc[0] && x[0] < rc[2] && x[1] >= rc[1] && x[1] < rc[3] {
            inside = true;
            break;
        }
    }
    if mode == 1 { !inside } else { inside }
}

#[inline]
fn wrap_index_i64(i: i64, n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    i.rem_euclid(i64::from(n)) as i32
}

#[inline]
fn wrap_index(i: i32, n: i32) -> i32 {
    wrap_index_i64(i64::from(i), n)
}

#[inline]
fn fix_index_i64(i: [i64; 2], n: [i32; 2], wrap: bool) -> [i32; 2] {
    if wrap {
        [wrap_index_i64(i[0], n[0]), wrap_index_i64(i[1], n[1])]
    } else {
        [
            i[0].clamp(0, i64::from((n[0] - 1).max(0))) as i32,
            i[1].clamp(0, i64::from((n[1] - 1).max(0))) as i32,
        ]
    }
}

#[inline]
fn shade_bytes(texels: &[[f32; 4]], r: usize, value: [f32; 4], coverage: f32, tint_at: i32) -> [i32; 4] {
    let tint = rec(texels, r, tint_at);
    let b = [
        to_byte(tint[0]),
        to_byte(tint[1]),
        to_byte(tint[2]),
        to_byte(tint[3]),
    ];
    let a = if coverage >= 1.0 {
        gpu8_tinted(value[3], b[3])
    } else {
        conv12(value[3] * tint[3] * coverage)
    };
    [
        gpu8_tinted(value[0], b[0]),
        gpu8_tinted(value[1], b[1]),
        gpu8_tinted(value[2], b[2]),
        a,
    ]
}

#[derive(Clone, Copy)]
struct SampleFlags {
    wrap: bool,
    pixelated: bool,
    strip: bool,
}

fn sample_at(
    bound: &BoundTextures<'_>,
    slot: i32,
    levels: i32,
    uv: [f32; 2],
    lod: f32,
    flags: SampleFlags,
) -> [f32; 4] {
    if levels <= 0 || !uv[0].is_finite() || !uv[1].is_finite() {
        return [0.0; 4];
    }
    let max_level = levels.saturating_sub(1);
    if flags.pixelated {
        let level = (lod.max(0.0) + 0.5).floor() as i32;
        let level = level.clamp(0, max_level);
        let size = bound.image_size(slot, level);
        let ix = if flags.strip {
            (uv[0] * size[0] as f32).floor() as i64
        } else {
            ((uv[0] * size[0] as f32).ceil() as i64).saturating_sub(1)
        };
        let iy = if flags.strip {
            (uv[1] * size[1] as f32).floor() as i64
        } else {
            ((uv[1] * size[1] as f32).ceil() as i64).saturating_sub(1)
        };
        let p = fix_index_i64([ix, iy], size, flags.wrap);
        return bound.image_texel_f32(slot, p[0], p[1], level);
    }
    let last = max_level as f32;
    let clamped = lod.clamp(0.0, last);
    let mut l0 = clamped.floor() as i32;
    let mut f = ((clamped - l0 as f32) * 256.0).floor() as i32;
    if l0 >= max_level {
        l0 = max_level;
        f = 0;
    }
    let mut sum = [0i32; 4];
    for k in 0..2 {
        let level = l0 + k;
        if k == 1 && f == 0 {
            break;
        }
        let size = bound.image_size(slot, level);
        let sx = uv[0].mul_add(size[0] as f32, -0.5);
        let sy = uv[1].mul_add(size[1] as f32, -0.5);
        let mut bx = sx.floor() as i64;
        let mut by = sy.floor() as i64;
        let mut wx = (sx - sx.floor()).mul_add(256.0, 0.5).floor() as i32;
        let mut wy = (sy - sy.floor()).mul_add(256.0, 0.5).floor() as i32;
        if wx == 256 {
            bx = bx.saturating_add(1);
            wx = 0;
        }
        if wy == 256 {
            by = by.saturating_add(1);
            wy = 0;
        }
        let i0 = fix_index_i64([bx, by], size, flags.wrap);
        let i1 = fix_index_i64([bx.saturating_add(1), by.saturating_add(1)], size, flags.wrap);
        let ls = level_sum(
            bound,
            slot,
            level,
            [i0[0] as f32, i1[0] as f32, wx as f32, 0.0],
            [i0[1] as f32, i1[1] as f32, wy as f32, 0.0],
            if k == 0 { 256 - f } else { f },
        );
        for (s, l) in sum.iter_mut().zip(ls) {
            *s += l;
        }
    }
    filtered(sum)
}

#[inline]
fn fringe_along(t: f32, len: f32, d: f32) -> f32 {
    if len <= 0.0 {
        0.0
    } else if t < len - d * (len + 1.0) {
        (t + d) / len
    } else {
        (t - d + 2.0) / (len + 2.0)
    }
}

#[inline]
fn fringe_sample(l: [f32; 2], b: [f32; 4]) -> [f32; 2] {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (dt, dr, db, dl) = (b[1] - l[1], l[0] - b[2], l[1] - b[3], b[0] - l[0]);
    let d = dt.max(dr).max(db.max(dl));
    if d == dt {
        [b[0] + fringe_along(l[0] - b[0], w, d) * w, b[1]]
    } else if d == dr {
        [b[2], b[1] + fringe_along(l[1] - b[1], h, d) * h]
    } else if d == db {
        [b[2] - fringe_along(b[2] - l[0], w, d) * w, b[3]]
    } else {
        [b[0], b[3] - fringe_along(b[3] - l[1], h, d) * h]
    }
}

#[inline]
fn fringe_lod(l: [f32; 2], b: [f32; 4], top_right: [f32; 4], bottom_left: [f32; 4]) -> f32 {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (dt, dr, db, dl) = (b[1] - l[1], l[0] - b[2], l[1] - b[3], b[0] - l[0]);
    let d = dt.max(dr).max(db.max(dl));
    if d == dt || d == db {
        let t = if d == dt { l[0] - b[0] } else { b[2] - l[0] };
        let first = t < w - d * (w + 1.0);
        if d == dt {
            if first { top_right[0] } else { top_right[1] }
        } else if first {
            bottom_left[0]
        } else {
            bottom_left[1]
        }
    } else {
        let t = if d == dr { l[1] - b[1] } else { b[3] - l[1] };
        let first = t < h - d * (h + 1.0);
        if d == dr {
            if first { top_right[2] } else { top_right[3] }
        } else if first {
            bottom_left[2]
        } else {
            bottom_left[3]
        }
    }
}

#[inline]
fn owned_local(mut l: [f32; 2], b: [f32; 4], bits: i32) -> [f32; 2] {
    let dx = (b[0] - l[0]).max(l[0] - b[2]);
    let dy = (b[1] - l[1]).max(l[1] - b[3]);
    if dx > 0.0 && dy > 0.0 && (dx - dy).abs() < 0.00025 {
        let left = b[0] - l[0] > 0.0;
        let top = b[1] - l[1] > 0.0;
        let bit = if left { if top { 16 } else { 128 } } else if top { 32 } else { 64 };
        if (bits & bit) != 0 {
            l[0] += if left { -0.001 } else { 0.001 };
        } else {
            l[1] += if top { -0.001 } else { 0.001 };
        }
    }
    l
}

#[inline]
fn quad_bounds(texels: &[[f32; 4]], r: usize, width: u32, height: u32) -> Option<(u32, u32, u32, u32, [f32; 4])> {
    let mut b = rec(texels, r, 0);
    let head = rec(texels, r, 2);
    let kind = head[0] as i32;
    let g = head[3];
    let uv_at = if kind == 6 { head[1] } else { 0.0 };
    if uv_at > 0.0 {
        b = rec(texels, r, uv_at as i32 + 1);
    } else if g <= 0.0 || g.is_nan() {
        let c = rec(texels, r, 1);
        b = [
            b[0].max(c[0].floor() - 1.0),
            b[1].max(c[1].floor() - 1.0),
            b[2].min(c[2].ceil() + 1.0),
            b[3].min(c[3].ceil() + 1.0),
        ];
        if b[0] >= b[2] || b[1] >= b[3] {
            return None;
        }
    }
    if b[0] >= b[2] || b[1] >= b[3] || !b.iter().all(|v| v.is_finite()) {
        return None;
    }
    let clip = rec(texels, r, 1);
    // D3D12/Vulkan snap vertex positions to 1/256 px (round-to-nearest-even) and apply top-left fill rule at pixel centres (px + 0.5)
    let snap = |v: f32| (v * 256.0).round_ties_even() / 256.0;
    let min_x = snap(b[0]).max(clip[0]);
    let min_y = snap(b[1]).max(clip[1]);
    let max_x = snap(b[2]).min(clip[2]);
    let max_y = snap(b[3]).min(clip[3]);
    if min_x >= max_x || min_y >= max_y {
        return None;
    }
    let mut x0 = (min_x - 0.5).ceil().clamp(0.0, width as f32) as u32;
    while x0 < width && (x0 as f32 + 0.5) < min_x {
        x0 += 1;
    }
    let mut x1 = (max_x - 0.5).ceil().clamp(0.0, width as f32) as u32;
    while x1 < width && (x1 as f32 + 0.5) < max_x {
        x1 += 1;
    }
    while x1 > x0 && ((x1 - 1) as f32 + 0.5) >= max_x {
        x1 -= 1;
    }
    let mut y0 = (min_y - 0.5).ceil().clamp(0.0, height as f32) as u32;
    while y0 < height && (y0 as f32 + 0.5) < min_y {
        y0 += 1;
    }
    let mut y1 = (max_y - 0.5).ceil().clamp(0.0, height as f32) as u32;
    while y1 < height && (y1 as f32 + 0.5) < max_y {
        y1 += 1;
    }
    while y1 > y0 && ((y1 - 1) as f32 + 0.5) >= max_y {
        y1 -= 1;
    }
    (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1, b))
}

#[inline]
fn interp_gradient_x(texels: &[[f32; 4]], r: usize, b: [f32; 4], x: f32, y: f32) -> f32 {
    let g = rec(texels, r, 2)[3];
    if g <= 0.0 || !g.is_finite() {
        return 0.0;
    }
    let k = g as i64;
    let (m, tr, l0, l1) = (
        rec_i64(texels, r, k + 1),
        rec_i64(texels, r, k + 2),
        rec_i64(texels, r, k + 3),
        rec_i64(texels, r, k + 4),
    );
    let at = |px: f32, py: f32| -> f32 {
        let lx = l0[0] * px + l0[2] * py + l1[0];
        let ly = l0[1] * px + l0[3] * py + l1[1];
        m[0] * lx + m[2] * ly + tr[0]
    };
    let g00 = at(b[0], b[1]);
    let g01 = at(b[0], b[3]);
    let g10 = at(b[2], b[1]);
    let g11 = at(b[2], b[3]);
    let tx = (x - b[0]) / (b[2] - b[0]);
    let ty = (y - b[1]) / (b[3] - b[1]);
    // Strip triangles: (00, 01, 10) for tx + ty <= 1, (01, 10, 11) otherwise
    if tx + ty <= 1.0 {
        g00 + tx * (g10 - g00) + ty * (g01 - g00)
    } else {
        g11 + (1.0 - tx) * (g01 - g11) + (1.0 - ty) * (g10 - g11)
    }
}

#[derive(Clone, Copy)]
struct DrawSpan {
    stride: usize,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    vb: [f32; 4],
    r: usize,
    blend: BlendMode,
}

fn draw_record(
    dst: &mut [u8],
    width: u32,
    height: u32,
    texels: &[[f32; 4]],
    r: usize,
    blend: BlendMode,
    bound: &BoundTextures<'_>,
) {
    let Some((x0, y0, x1, y1, vb)) = quad_bounds(texels, r, width, height) else {
        return;
    };
    let kind = rec(texels, r, 2)[0] as i32;
    let span = DrawSpan { stride: width as usize * 4, x0, y0, x1, y1, vb, r, blend };
    match kind {
        1 => draw_kind_rect(dst, span, texels),
        18 => draw_kind_layer(dst, span, texels, bound),
        6 => draw_kind_image(dst, span, texels, bound),
        11 => draw_kind_group(dst, span, texels, bound),
        17 => draw_kind_segment(dst, span, texels, bound),
        3 => draw_kind_rotated(dst, span, texels),
        7 => draw_kind_image_rotated(dst, span, texels, bound),
        15 => draw_kind_text_quad(dst, span, texels, bound),
        _ => {}
    }
}

fn draw_kind_rect(dst: &mut [u8], span: DrawSpan, texels: &[[f32; 4]]) {
    let DrawSpan { stride, x0, y0, x1, y1, vb, r, blend } = span;
    let h = rec(texels, r, 2);
    let has_hole = h[1] > 0.5;
    let hole = if has_hole { rec(texels, r, 3) } else { [0.0; 4] };
    let p0 = rec(texels, r, 4);
    let p1 = rec(texels, r, 5);
    if p0[0] < 0.5 {
        let src = [
            conv12(p0[1] / 255.0) as u8,
            conv12(p0[2] / 255.0) as u8,
            conv12(p0[3] / 255.0) as u8,
            conv12(p1[0] / 255.0) as u8,
        ];
        if src == [0, 0, 0, 0] {
            return;
        }
        let blend_span = |row: &mut [u8], from: u32, to: u32| {
            let slice = &mut row[from as usize * 4..to as usize * 4];
            if src[3] == 255 {
                for px in slice.chunks_exact_mut(4) {
                    px.copy_from_slice(&src);
                }
            } else {
                for px in slice.chunks_exact_mut(4) {
                    blend_pixel(px, src, blend);
                }
            }
        };
        for py in y0..y1 {
            let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
            if !has_hole {
                blend_span(row, x0, x1);
            } else {
                let fy = py as f32 + 0.5;
                if fy < hole[1] || fy >= hole[3] {
                    blend_span(row, x0, x1);
                } else {
                    for px in x0..x1 {
                        let fx = px as f32 + 0.5;
                        if fx >= hole[0] && fx < hole[2] {
                            continue;
                        }
                        let off = px as usize * 4;
                        blend_pixel(&mut row[off..off + 4], src, blend);
                    }
                }
            }
        }
        return;
    }
    // Mode 1 gradient paint (unreachable in production; kept for shader parity tests)
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            if has_hole && fx >= hole[0] && fx < hole[2] && fy >= hole[1] && fy < hole[3] {
                continue;
            }
            let vg = interp_gradient_x(texels, r, vb, fx, fy);
            let paint = paint_float(texels, r, 4, [fx, fy], vg);
            let c = conv12_vec4(paint);
            let off = px as usize * 4;
            blend_pixel(&mut row[off..off + 4], [c[0] as u8, c[1] as u8, c[2] as u8, c[3] as u8], blend);
        }
    }
}

fn draw_kind_layer(dst: &mut [u8], span: DrawSpan, texels: &[[f32; 4]], bound: &BoundTextures<'_>) {
    let DrawSpan { stride, x0, y0, x1, y1, r, blend, .. } = span;
    let origin = rec(texels, r, 0);
    let ox = origin[0] as i32;
    let oy = origin[1] as i32;
    let head = rec(texels, r, 2);
    let whole_x = head[1] as i32;
    let whole_y = head[2] as i32;
    let h = rec(texels, r, 3);
    let slot = h[1] as i32;
    let at_x = h[2] as i32;
    let at_y = h[3] as i32;
    let sel_mode = rec(texels, r, 4)[0] as i32;
    let Some(tex) = bound.image(slot) else {
        return;
    };
    let Some(level) = tex.level(0) else {
        return;
    };
    // Fast path: untiled Rgba8 layer without selection clip
    if whole_x <= 0 && sel_mode == 0 && tex.format == TextureFormat::Rgba8 {
        let tw = i64::from(level.width);
        let th = i64::from(level.height);
        let src_bytes = level.as_slice();
        let src_stride = level.width as usize * 4;
        // Clamp [x0..x1) and [y0..y1) to valid texels (out-of-bounds reads [0,0,0,0] and discards)
        let dx_off = i64::from(at_x) - i64::from(ox);
        let dy_off = i64::from(at_y) - i64::from(oy);
        let clamped_x0 = i64::from(x0).max(-dx_off);
        let clamped_x1 = i64::from(x1).min(tw - dx_off);
        let clamped_y0 = i64::from(y0).max(-dy_off);
        let clamped_y1 = i64::from(y1).min(th - dy_off);
        if clamped_x0 >= clamped_x1 || clamped_y0 >= clamped_y1 {
            return;
        }
        let (cx0, cx1, cy0, cy1) = (clamped_x0 as u32, clamped_x1 as u32, clamped_y0 as u32, clamped_y1 as u32);
        let sx0 = (clamped_x0 + dx_off) as usize;
        let count = (cx1 - cx0) as usize;
        for py in cy0..cy1 {
            let sy = (i64::from(py) + dy_off) as usize;
            let src_row = &src_bytes[sy * src_stride + sx0 * 4..sy * src_stride + (sx0 + count) * 4];
            let dst_row = &mut dst[py as usize * stride + cx0 as usize * 4..py as usize * stride + cx1 as usize * 4];
            for (spx, dpx) in src_row.chunks_exact(4).zip(dst_row.chunks_exact_mut(4)) {
                if spx == [0, 0, 0, 0] {
                    continue;
                }
                blend_pixel(dpx, [spx[0], spx[1], spx[2], spx[3]], blend);
            }
        }
        return;
    }
    let tile_rows = (i64::from(whole_y) + 15) >> 4;
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
        let qy = i64::from(py) - i64::from(oy);
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            if sel_mode != 0 && !selection_allows_at(texels, r, 4, [fx, fy]) {
                continue;
            }
            let qx = i64::from(px) - i64::from(ox);
            let (sx, sy) = if whole_x > 0 {
                if qx < 0 || qy < 0 || qx >= i64::from(whole_x) || qy >= i64::from(whole_y) {
                    continue;
                }
                let (Ok(tx), Ok(ty)) = (i32::try_from(i64::from(at_x) + (qx >> 4)), i32::try_from(i64::from(at_y) + (qy >> 4))) else {
                    continue;
                };
                let tile = tex.fetch_rgba8(tx, ty, 0);
                (
                    i64::from(at_x) + i64::from(tile[0]) * 16 + (qx & 15),
                    i64::from(at_y) + tile_rows + i64::from(tile[1]) * 16 + (qy & 15),
                )
            } else {
                (qx + i64::from(at_x), qy + i64::from(at_y))
            };
            let (Ok(sx), Ok(sy)) = (i32::try_from(sx), i32::try_from(sy)) else {
                continue;
            };
            let v = tex.fetch_rgba8(sx, sy, 0);
            if v == [0, 0, 0, 0] {
                continue;
            }
            let off = px as usize * 4;
            blend_pixel(&mut row[off..off + 4], [v[0] as u8, v[1] as u8, v[2] as u8, v[3] as u8], blend);
        }
    }
}

// A point sample can distinguish adjacent floats. Approximate the GPU interpolator's
// rounding toward zero by dropping one step when the nearest float overshoots.
fn uv_trunc(value: f64) -> f64 {
    let rounded = value as f32;
    if f64::from(rounded.abs()) > value.abs() {
        f64::from(f32::from_bits(rounded.to_bits() - 1))
    } else {
        f64::from(rounded)
    }
}

// Model the two UV planes of uber.vert.glsl. A float render target with the same
// strip and UVs shows a four-pixel-aligned origin and a slope formed from the
// reciprocal triangle area. Dividing by width and height independently loses ties.
struct PointUv {
    origin: [f64; 2],
    extent: [f64; 2],
    slope: [f64; 2],
    planes: [[f64; 4]; 2],
}

impl PointUv {
    fn new(bounds: [f32; 4], uv: [f32; 4], rotated_strip: bool) -> Self {
        let [left, top, right, bottom] = bounds.map(f64::from);
        let [u0, v0, u1, v1] = uv.map(f64::from);
        let (w, h) = (right - left, bottom - top);
        let inv_area = ((w * h) as f32).recip();
        let du = uv_trunc(uv_trunc(h * f64::from(inv_area)) * (u1 - u0));
        let dv = uv_trunc(uv_trunc(w * f64::from(inv_area)) * (v1 - v0));
        let align = |v: f64| (v * 0.25).floor() * 4.0;
        let x = align(left);
        let y = align(top);
        let first = [x, y, uv_trunc(u0 + (x - left) * du), uv_trunc(v0 + (y - top) * dv)];
        // Both triangles include the top left on a rotated strip. Otherwise the
        // second plane has its origin near the top right, but either endpoint of
        // the diagonal can supply its starting UV. Translating test strips shows
        // the larger exponent boundary wins, then fewer shared mantissa bits.
        let second = if rotated_strip {
            first
        } else {
            let x = align(right);
            let priority = |a: f32, b: f32| {
                let (a, b) = (a.to_bits(), b.to_bits());
                if a >> 23 != b >> 23 {
                    (b >> 23) as i32
                } else {
                    -((a ^ b).leading_zeros() as i32)
                }
            };
            let (ax, ay, u, v) = if priority(bounds[0], bounds[2]) > priority(bounds[1], bounds[3]) {
                (left, bottom, u0, v1)
            } else {
                (right, top, u1, v0)
            };
            [x, y, uv_trunc(u + (x - ax) * du), uv_trunc(v + (y - ay) * dv)]
        };
        Self {
            origin: [left, top],
            extent: [w, h],
            slope: [du, dv],
            planes: [first, second],
        }
    }

    fn at(&self, x: f64, y: f64) -> [f64; 2] {
        let [w, h] = self.extent;
        let second = (x - self.origin[0]) * h >= (self.origin[1] + h - y) * w;
        let [ox, oy, u, v] = self.planes[usize::from(second)];
        [uv_trunc(u + (x - ox) * self.slope[0]), uv_trunc(v + (y - oy) * self.slope[1])]
    }
}

fn draw_kind_image(dst: &mut [u8], span: DrawSpan, texels: &[[f32; 4]], bound: &BoundTextures<'_>) {
    let DrawSpan { stride, x0, y0, x1, y1, r, blend, .. } = span;
    let head = rec(texels, r, 2);
    let quad = rec(texels, r, 3);
    let node_rect = rec(texels, r, 4);
    let info = rec(texels, r, 5);
    let taps = rec(texels, r, 6);
    let slot = info[0] as i32;
    let l0 = info[1] as i32;
    let f = info[2] as i32;
    let flags = info[3] as i32;
    let pixelated = (flags & 1) != 0;
    let has_mask = (flags & 4) != 0;
    let mask_rec = if has_mask { rec(texels, r, 8) } else { [0.0; 4] };
    let mask_slot = mask_rec[0] as i32;
    let mask_ox = mask_rec[1] as i32;
    let mask_oy = mask_rec[2] as i32;
    let qx0 = quad[0] as i32;
    let qy0 = quad[1] as i32;
    let hardware_uv = pixelated && head[1] > 0.0;
    let (uv_rect, uv_quad, is_tile, tex_size) = if hardware_uv {
        let at = head[1] as i32;
        (
            rec(texels, r, at),
            rec(texels, r, at + 1),
            head[2] >= 0.5,
            bound.image_size(slot, l0),
        )
    } else {
        ([0.0; 4], [0.0; 4], false, [1, 1])
    };
    let uv_quad_w = f64::from(uv_quad[2]) - f64::from(uv_quad[0]);
    let uv_quad_h = f64::from(uv_quad[3]) - f64::from(uv_quad[1]);
    let uv_valid = hardware_uv
        && (0..=3).contains(&slot)
        && tex_size[0] > 0
        && tex_size[1] > 0
        && uv_quad_w > 0.0
        && uv_quad_h > 0.0;
    // The strip measurements cover full, unwrapped unit UVs at the base level.
    // The exponent comparison in PointUv assumes nonnegative screen coordinates.
    // Keep the original sampler for other regions and mip levels.
    let point_uv = (uv_valid && l0 == 0 && !is_tile && uv_rect == [0., 0., 1., 1.] && uv_quad[0] >= 0. && uv_quad[1] >= 0.)
        .then(|| PointUv::new(uv_quad, uv_rect, head[1].fract() > 0.25));

    let taps0 = taps[0] as i64;
    let taps1 = taps[1] as i64;
    let taps2 = taps[2] as i64;
    let taps3 = taps[3] as i64;
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        if fy < node_rect[1] || fy >= node_rect[3] {
            continue;
        }
        let ijy = i64::from(py) - i64::from(qy0);
        let ty0 = if !hardware_uv { rec_i64(texels, r, taps1 + ijy) } else { [0.0; 4] };
        let ty1 = if !pixelated && f > 0 { rec_i64(texels, r, taps3 + ijy) } else { [0.0; 4] };
        let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            if fx < node_rect[0] || fx >= node_rect[2] {
                continue;
            }
            let ijx = i64::from(px) - i64::from(qx0);
            let value = if pixelated {
                let k = if hardware_uv {
                    if uv_valid {
                        let tw = f64::from(tex_size[0]);
                        let th = f64::from(tex_size[1]);
                        let [u_raw, v_raw] = if let Some(uv) = &point_uv {
                            uv.at(f64::from(fx), f64::from(fy))
                        } else {
                            let tx_f = (f64::from(fx) - f64::from(uv_quad[0])) / uv_quad_w;
                            let ty_f = (f64::from(fy) - f64::from(uv_quad[1])) / uv_quad_h;
                            [
                                f64::from(uv_rect[0]) + tx_f * (f64::from(uv_rect[2]) - f64::from(uv_rect[0])),
                                f64::from(uv_rect[1]) + ty_f * (f64::from(uv_rect[3]) - f64::from(uv_rect[1])),
                            ]
                        };
                        if u_raw.is_finite() && v_raw.is_finite() {
                            let u = if is_tile { u_raw } else { u_raw.clamp(0.0, 1.0 - 0.5 / tw) };
                            let v = if is_tile { v_raw } else { v_raw.clamp(0.0, 1.0 - 0.5 / th) };
                            // Match the calibrated hardware nearest sampler's 20-bit fractional wrap
                            let uq = ((u - u.floor()) * 1_048_576.0).floor() / 1_048_576.0;
                            let vq = ((v - v.floor()) * 1_048_576.0).floor() / 1_048_576.0;
                            let tx = wrap_index((uq * tw).floor() as i32, tex_size[0]);
                            let ty = wrap_index((vq * th).floor() as i32, tex_size[1]);
                            bound.image_texel_bytes(slot, tx, ty, l0)
                        } else {
                            [0; 4]
                        }
                    } else {
                        [0; 4]
                    }
                } else {
                    let tx = rec_i64(texels, r, taps0 + ijx);
                    bound.image_texel_bytes(slot, tx[0] as i32, ty0[0] as i32, l0)
                };
                [
                    byte_float(texels, k[0]),
                    byte_float(texels, k[1]),
                    byte_float(texels, k[2]),
                    byte_float(texels, k[3]),
                ]
            } else {
                let tx0 = rec_i64(texels, r, taps0 + ijx);
                let mut sum = level_sum(bound, slot, l0, tx0, ty0, 256 - f);
                if f > 0 {
                    let tx1 = rec_i64(texels, r, taps2 + ijx);
                    let s1 = level_sum(bound, slot, l0 + 1, tx1, ty1, f);
                    for (s, l) in sum.iter_mut().zip(s1) {
                        *s += l;
                    }
                }
                filtered(sum)
            };
            let coverage = if has_mask {
                match (i32::try_from(ijx - i64::from(mask_ox)), i32::try_from(ijy - i64::from(mask_oy))) {
                    (Ok(mx), Ok(my)) => bound.image_texel_f32(mask_slot, mx, my, 0)[0],
                    _ => 0.0,
                }
            } else {
                1.0
            };
            let q = shade_bytes(texels, r, value, coverage, 7);
            if q[3] <= 0 {
                continue;
            }
            let off = px as usize * 4;
            blend_pixel(&mut row[off..off + 4], [q[0] as u8, q[1] as u8, q[2] as u8, q[3] as u8], blend);
        }
    }
}

fn draw_kind_group(dst: &mut [u8], span: DrawSpan, texels: &[[f32; 4]], bound: &BoundTextures<'_>) {
    let DrawSpan { stride, x0, y0, x1, y1, r, blend, .. } = span;
    let rec0 = rec(texels, r, 0);
    let geo = rec(texels, r, 3);
    let info = rec(texels, r, 4);
    let tint = rec(texels, r, 5);
    let mask_rec = rec(texels, r, 6);
    let flags = info[0] as i32;
    let opacity_f = byte_float(texels, info[1] as i32);
    let gx0 = geo[0] as i32;
    let gy0 = geo[1] as i32;
    let rec0x = rec0[0] as i32;
    let rec0y = rec0[1] as i32;
    let resamp_x = (flags & 8) != 0;
    let resamp_y = (flags & 16) != 0;
    let has_grad = (flags & 4) != 0;
    let has_tint = (flags & 1) != 0;
    let has_mask = (flags & 2) != 0;
    let layer = bound.layer;

    let info2 = info[2] as i64;
    let info3 = info[3] as i64;
    for py in y0..y1 {
        let gy = i64::from(py) - i64::from(gy0);
        let (ay, by, wy) = if resamp_y {
            let tap = rec_i64(texels, r, info3 + gy);
            (tap[0] as i32, tap[1] as i32, tap[2] as i32)
        } else {
            let g = gy.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
            (g, g, 0)
        };
        let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
        for px in x0..x1 {
            let gx = i64::from(px) - i64::from(gx0);
            let (ax, bx, wx) = if resamp_x {
                let tap = rec_i64(texels, r, info2 + gx);
                (tap[0] as i32, tap[1] as i32, tap[2] as i32)
            } else {
                let g = gx.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32;
                (g, g, 0)
            };
            let t00 = layer.fetch_rgba8(ax, ay, 0);
            let s = if wx == 0 && wy == 0 {
                [
                    byte_float(texels, t00[0]),
                    byte_float(texels, t00[1]),
                    byte_float(texels, t00[2]),
                    byte_float(texels, t00[3]),
                ]
            } else {
                let w = level_weights(256, wx, wy);
                let t10 = if w[1] != 0 { layer.fetch_rgba8(bx, ay, 0) } else { [0; 4] };
                let t01 = if w[2] != 0 { layer.fetch_rgba8(ax, by, 0) } else { [0; 4] };
                let t11 = if w[3] != 0 { layer.fetch_rgba8(bx, by, 0) } else { [0; 4] };
                filtered(weighed(w, t00, t10, t01, t11))
            };
            if s[3] <= 0.0 || s[3].is_nan() {
                continue;
            }
            let mut alpha = s[3] * opacity_f;
            let c = if s[3] == 1.0 {
                [s[0], s[1], s[2]]
            } else {
                [div_rn(s[0], s[3]), div_rn(s[1], s[3]), div_rn(s[2], s[3])]
            };
            let c8 = if has_grad {
                let f = match (i32::try_from(i64::from(px) - i64::from(rec0x)), i32::try_from(i64::from(py) - i64::from(rec0y))) {
                    (Ok(fx), Ok(fy)) => bound.image_texel_f32(tint[3] as i32, fx, fy, 0),
                    _ => [0.0; 4],
                };
                alpha = s[3] * f[3];
                [gpu8_mul(c[0], f[0]), gpu8_mul(c[1], f[1]), gpu8_mul(c[2], f[2])]
            } else if has_tint {
                [gpu8_tinted(c[0], tint[0] as i32), gpu8_tinted(c[1], tint[1] as i32), gpu8_tinted(c[2], tint[2] as i32)]
            } else {
                [conv12(c[0]), conv12(c[1]), conv12(c[2])]
            };
            if has_mask {
                let m = match (
                    i32::try_from(gx - i64::from(mask_rec[1] as i32)),
                    i32::try_from(gy - i64::from(mask_rec[2] as i32)),
                ) {
                    (Ok(mx), Ok(my)) => bound.image_texel_f32(mask_rec[0] as i32, mx, my, 0)[0],
                    _ => 0.0,
                };
                alpha *= m;
            }
            let a = conv12(alpha);
            if a <= 0 {
                continue;
            }
            let off = px as usize * 4;
            blend_pixel(&mut row[off..off + 4], [c8[0] as u8, c8[1] as u8, c8[2] as u8, a as u8], blend);
        }
    }
}

#[inline]
fn segment_floor(num: i64, den: i64) -> i64 {
    if num >= 0 { num / den } else { -((-num + den - 1) / den) }
}

fn draw_kind_segment(dst: &mut [u8], span: DrawSpan, texels: &[[f32; 4]], bound: &BoundTextures<'_>) {
    let DrawSpan { stride, x0, y0, x1, y1, r, blend, .. } = span;
    let h = rec(texels, r, 3);
    let r4 = rec(texels, r, 4);
    let (wx, wy) = (i64::from(h[0] as i32), i64::from(h[1] as i32));
    let (nx, ny) = (i64::from(h[2] as i32), i64::from(h[3] as i32));
    if wx <= 0 || wy <= 0 || nx <= 0 || ny <= 0 {
        return;
    }
    let (ox, oy) = (i64::from(r4[1] as i32), i64::from(r4[2] as i32));
    let smooth = r4[0] > 0.5;
    let layer = bound.layer;

    if smooth {
        let (denx, deny) = (2 * nx, 2 * ny);
        for py in y0..y1 {
            let numy = (2 * i64::from(py) + 1) * wy - ny;
            let mut fy = segment_floor(numy, deny);
            let mut wy8 = (((numy - fy * deny) * 256 + ny) / deny) as i32;
            if wy8 == 256 {
                fy += 1;
                wy8 = 0;
            }
            let ay = (fy.clamp(0, wy - 1) - oy) as i32;
            let by = ((fy + 1).clamp(0, wy - 1) - oy) as i32;
            let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
            for px in x0..x1 {
                let numx = (2 * i64::from(px) + 1) * wx - nx;
                let mut fx = segment_floor(numx, denx);
                let mut wx8 = (((numx - fx * denx) * 256 + nx) / denx) as i32;
                if wx8 == 256 {
                    fx += 1;
                    wx8 = 0;
                }
                let ax = (fx.clamp(0, wx - 1) - ox) as i32;
                let bx = ((fx + 1).clamp(0, wx - 1) - ox) as i32;
                let t00 = layer.fetch_rgba8(ax, ay, 0);
                let t10 = layer.fetch_rgba8(bx, ay, 0);
                let t01 = layer.fetch_rgba8(ax, by, 0);
                let t11 = layer.fetch_rgba8(bx, by, 0);
                let v = std::array::from_fn(|c| {
                    let val = (t00[c] * (256 - wx8) + t10[c] * wx8) * (256 - wy8)
                        + (t01[c] * (256 - wx8) + t11[c] * wx8) * wy8;
                    ((val + 32768) / 65536) as u8
                });
                if v[3] == 0 {
                    continue;
                }
                let off = px as usize * 4;
                blend_pixel(&mut row[off..off + 4], v, blend);
            }
        }
    } else {
        let (denx, deny) = (2 * nx, 2 * ny);
        let (edgex, edgey) = (1024 * nx - 2 * wx, 1024 * ny - 2 * wy);
        for py in y0..y1 {
            let numy = (2 * i64::from(py) + 1) * wy;
            let mut aty = numy / deny;
            let resty = numy - aty * deny;
            if resty * 512 >= edgey {
                aty += 1;
            }
            let sy = (aty.min(wy - 1) - oy) as i32;
            let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
            for px in x0..x1 {
                let numx = (2 * i64::from(px) + 1) * wx;
                let mut atx = numx / denx;
                let restx = numx - atx * denx;
                if restx * 512 >= edgex {
                    atx += 1;
                }
                let sx = (atx.min(wx - 1) - ox) as i32;
                let v = layer.fetch_rgba8(sx, sy, 0);
                if v[3] == 0 {
                    continue;
                }
                let off = px as usize * 4;
                blend_pixel(&mut row[off..off + 4], [v[0] as u8, v[1] as u8, v[2] as u8, v[3] as u8], blend);
            }
        }
    }
}

fn draw_kind_rotated(dst: &mut [u8], span: DrawSpan, texels: &[[f32; 4]]) {
    let DrawSpan { stride, x0, y0, x1, y1, vb, r, blend } = span;
    let m = rec(texels, r, 3);
    let tr = rec(texels, r, 4);
    let shape = rec(texels, r, 5);
    let radii = rec(texels, r, 6);
    let screen = rec(texels, r, 7);
    let inner_screen = rec(texels, r, 8);
    let half_size = [shape[0], shape[1]];
    let hole = shape[2];
    let flags = shape[3] as i32;
    let quarter = (flags & 1) != 0;
    let rounded = (flags & 2) != 0;
    let hard = (flags & 4) != 0;
    let exact = (flags & 8) != 0;
    let screen_slope = (flags & 32) != 0;
    let solid = rec(texels, r, 9)[0] < 0.5;
    let solid_paint = if solid { paint_float(texels, r, 9, [0.0, 0.0], 0.0) } else { [0.0; 4] };
    let solid_layer = if solid { conv12_vec4(solid_paint) } else { [0; 4] };

    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let p = to_local(m, tr, [fx, fy]);
            // (by its grid corners, or by the centre's place where the box is too large for the shader's integers)
            let turned_box = || if exact { grid_quad(texels, r, 7, px as i32, py as i32) } else { in_box(p, m, half_size) };
            let mut a = if (flags & 64) != 0 {
                if in_outline(texels, r, [px as i32, py as i32], p, half_size, radii) { 1.0 } else { 0.0 }
            } else if quarter && !(fx >= screen[0] && fx < screen[2] && fy >= screen[1] && fy < screen[3]) {
                0.0
            } else if quarter && !rounded {
                1.0
            } else if hard {
                if turned_box() { 1.0 } else { 0.0 }
            } else if !rounded {
                turned_quad(p, half_size)
            } else if !quarter && !turned_box() {
                0.0
            } else if screen_slope {
                corner_coverage_screen(p, m, half_size, radii)
            } else {
                corner_coverage_block(p, m, tr, [fx, fy], half_size, radii)
            };

            let (paint, layer) = if solid {
                (solid_paint, solid_layer)
            } else {
                let vg = interp_gradient_x(texels, r, vb, fx, fy);
                let pf = paint_float(texels, r, 9, [fx, fy], vg);
                (pf, conv12_vec4(pf))
            };

            if hole > 0.0 && !rounded && a > 0.0 {
                if quarter {
                    if fx >= inner_screen[0] && fx < inner_screen[2] && fy >= inner_screen[1] && fy < inner_screen[3] {
                        a = 0.0;
                    }
                } else if hard {
                    let strips = radii[0] as i32;
                    if strips > 0 {
                        let hit = grid_quad(texels, r, strips, px as i32, py as i32)
                            || grid_quad(texels, r, strips + 2, px as i32, py as i32)
                            || grid_quad(texels, r, strips + 4, px as i32, py as i32)
                            || grid_quad(texels, r, strips + 6, px as i32, py as i32);
                        a = if hit { 1.0 } else { 0.0 };
                    } else {
                        let ix = half_size[0] - hole;
                        let iy = half_size[1] - hole;
                        if p[0] >= -ix && p[0] < ix && p[1] >= -iy && p[1] < iy {
                            a = 0.0;
                        }
                    }
                } else {
                    let b = hole * 0.5;
                    let across = [half_size[0] - b, b];
                    let along = [b, half_size[1] - b];
                    let top = turned_quad([p[0] - b, p[1] - (b - half_size[1])], across);
                    let bottom = turned_quad([p[0] + b, p[1] - (half_size[1] - b)], across);
                    let left = turned_quad([p[0] - (b - half_size[0]), p[1] + b], along);
                    let right = turned_quad([p[0] - (half_size[0] - b), p[1] - b], along);
                    let opacity = paint[3];
                    if opacity > 0.0 {
                        let through = (1.0 - opacity * top)
                            * (1.0 - opacity * bottom)
                            * (1.0 - opacity * left)
                            * (1.0 - opacity * right);
                        a = (1.0 - through) / opacity;
                    } else {
                        a = 0.0;
                    }
                }
            }
            // Overlapping translucent border strips intentionally push `a` above 1.0 (e.g. 1.5 for two
            // 50%-opacity strips -> 75% opacity), so preserve the wider mask and clamp after scaling.
            let mask = if a.is_finite() { (a.max(0.0) * 255.0 + 0.5).floor().min(65_535.0) as i64 } else { 0 };
            if mask <= 0 {
                continue;
            }
            let scale = |ch: i32| ((i64::from(ch) * mask + 127) / 255).clamp(0, 255) as u8;
            let src = [scale(layer[0]), scale(layer[1]), scale(layer[2]), scale(layer[3])];
            let off = px as usize * 4;
            blend_pixel(&mut row[off..off + 4], src, blend);
        }
    }
}

fn draw_kind_image_rotated(dst: &mut [u8], span: DrawSpan, texels: &[[f32; 4]], bound: &BoundTextures<'_>) {
    let DrawSpan { stride, x0, y0, x1, y1, r, blend, .. } = span;
    let m0 = rec(texels, r, 3);
    let tr0 = rec(texels, r, 4);
    let bounds = rec(texels, r, 5);
    let screen = rec(texels, r, 6);
    let info = rec(texels, r, 7);
    let r9 = rec(texels, r, 9);
    let m1 = rec(texels, r, 11);
    let tr1 = rec(texels, r, 12);
    let diagonal = rec(texels, r, 13);
    let slot = info[0] as i32;
    let max_quads = texels.len().saturating_sub(r.saturating_add(16)) / 3;
    let count = (info[1].max(0.0) as usize).min(max_quads) as i32;
    if count <= 0 || !bounds.iter().all(|v| v.is_finite()) || bounds[0] > bounds[2] || bounds[1] > bounds[3] {
        return;
    }
    let flags = info[2] as i32;
    let levels = info[3] as i32;
    let pixelated = (flags & 1) != 0;
    let quarter = (flags & 2) != 0;
    let rounded = (flags & 4) != 0;
    let premul_tex = (flags & 8) != 0;
    let hard_edges = (flags & 16) != 0;
    let grad_field = (flags & 32) != 0;
    let screen_slope = (flags & 64) != 0;
    let large = (flags & 128) != 0;

    let run_row = |py: u32, row: &mut [u8]| {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            let (m, tr) = if diagonal[0].mul_add(fx - tr0[2], diagonal[1] * (fy - tr0[3])) + diagonal[2] < 0.0 {
                (m1, tr1)
            } else {
                (m0, tr0)
            };
            let mut l = to_local(m, tr, [fx, fy]);
            if diagonal[3] > 0.0 {
                l = owned_local(l, bounds, diagonal[3] as i32);
            }
            // (a centre on the seam of two parts belongs to the one that own_side gives, under a quarter or a half turn)
            let step = if quarter { own_side(m).map(|side| side * 0.004) } else { [0.0; 2] };
            let cl = [(l[0] + step[0]).clamp(bounds[0], bounds[2]), (l[1] + step[1]).clamp(bounds[1], bounds[3])];
            let mut found = -1;
            for i in 0..count {
                let qb = rec(texels, r, 14 + i * 3);
                if cl[0] >= qb[0] && cl[0] <= qb[2] && cl[1] >= qb[1] && cl[1] <= qb[3] {
                    found = i;
                    break;
                }
            }
            if found < 0 {
                continue;
            }
            let mut qb = rec(texels, r, 14 + found * 3);
            let mut uv = rec(texels, r, 15 + found * 3);
            let mut qs = rec(texels, r, 16 + found * 3);
            let on_screen = || fx >= screen[0] && fx < screen[2] && fy >= screen[1] && fy < screen[3];
            let within = || {
                let half_size = [(bounds[2] - bounds[0]) * 0.5, (bounds[3] - bounds[1]) * 0.5];
                in_box([l[0] - (bounds[0] + bounds[2]) * 0.5, l[1] - (bounds[1] + bounds[3]) * 0.5], m, half_size)
            };
            let coverage = if rounded {
                // A UICorner's soft edge is a turned frame's: its slope the screen's, and nothing outside the quad
                let inside = if quarter {
                    on_screen()
                } else if large {
                    within()
                } else {
                    grid_quad(texels, r, 16 + count * 3, px as i32, py as i32)
                };
                if inside {
                    let half_size = [(qb[2] - qb[0]) * 0.5, (qb[3] - qb[1]) * 0.5];
                    let centre = [qb[0] + half_size[0], qb[1] + half_size[1]];
                    let radii = if qs[2] > 0.5 { [0.0; 4] } else { r9 };
                    let p = [l[0] - centre[0], l[1] - centre[1]];
                    if screen_slope {
                        corner_coverage_screen(p, m, half_size, radii)
                    } else {
                        corner_coverage_block(p, m, [tr[0] - centre[0], tr[1] - centre[1], tr[2], tr[3]], [fx, fy], half_size, radii)
                    }
                } else {
                    0.0
                }
            } else if quarter {
                if on_screen() { 1.0 } else { 0.0 }
            } else if hard_edges {
                let inside = if large { within() } else { grid_corners(screen, r9, px as i32, py as i32) };
                if inside { 1.0 } else { 0.0 }
            } else {
                let half_size = [(bounds[2] - bounds[0]) * 0.5, (bounds[3] - bounds[1]) * 0.5];
                turned_quad([l[0] - bounds[0] - half_size[0], l[1] - bounds[1] - half_size[1]], half_size)
            };
            if coverage <= 0.0 || coverage.is_nan() {
                continue;
            }
            let mut sp = l;
            let fringe = !quarter && (l[0] < bounds[0] || l[0] > bounds[2] || l[1] < bounds[1] || l[1] > bounds[3]);
            if fringe {
                sp = fringe_sample(l, bounds);
                for i in 0..count {
                    let qi = rec(texels, r, 14 + i * 3);
                    if sp[0] >= qi[0] && sp[0] <= qi[2] && sp[1] >= qi[1] && sp[1] <= qi[3] {
                        qb = qi;
                        uv = rec(texels, r, 15 + i * 3);
                        qs = rec(texels, r, 16 + i * 3);
                        break;
                    }
                }
            }
            let qw = qb[2] - qb[0];
            let qh = qb[3] - qb[1];
            let mut tx = if qw > 0.0 {
                let inv = 1.0 / qw;
                if inv.is_finite() { (sp[0] - qb[0]) * inv } else { (sp[0] - qb[0]) / qw }
            } else {
                0.0
            };
            let mut ty = if qh > 0.0 {
                let inv = 1.0 / qh;
                if inv.is_finite() { (sp[1] - qb[1]) * inv } else { (sp[1] - qb[1]) / qh }
            } else {
                0.0
            };
            if fringe {
                if sp[0] == qb[0] { tx = 0.0; } else if sp[0] == qb[2] { tx = 1.0; }
                if sp[1] == qb[1] { ty = 0.0; } else if sp[1] == qb[3] { ty = 1.0; }
            }
            let uvp = [tx.mul_add(uv[2] - uv[0], uv[0]), ty.mul_add(uv[3] - uv[1], uv[1])];
            let lod = if fringe {
                fringe_lod(l, bounds, rec(texels, r, 14 + count * 3), rec(texels, r, 15 + count * 3))
            } else {
                qs[0]
            };
            let mut value = sample_at(
                bound,
                slot,
                levels,
                uvp,
                lod,
                SampleFlags { wrap: qs[1] > 0.5, pixelated, strip: fringe },
            );
            if premul_tex && value[3] > 0.0 {
                let inv_a = 1.0 / value[3];
                if inv_a.is_finite() {
                    value[0] = (value[0] * inv_a).min(1.0);
                    value[1] = (value[1] * inv_a).min(1.0);
                    value[2] = (value[2] * inv_a).min(1.0);
                } else {
                    value[0] = (value[0] / value[3]).min(1.0);
                    value[1] = (value[1] / value[3]).min(1.0);
                    value[2] = (value[2] / value[3]).min(1.0);
                }
            }
            if grad_field {
                let f = match (
                    i32::try_from(i64::from(px) - i64::from(tr[2] as i32)),
                    i32::try_from(i64::from(py) - i64::from(tr[3] as i32)),
                ) {
                    (Ok(gx), Ok(gy)) => bound.image_texel_f32(1, gx, gy, 0),
                    _ => [0.0; 4],
                };
                for (v, fv) in value.iter_mut().zip(f) {
                    *v *= fv;
                }
            }
            let q = shade_bytes(texels, r, value, coverage, 8);
            if q[3] <= 0 {
                continue;
            }
            let off = px as usize * 4;
            blend_pixel(&mut row[off..off + 4], [q[0] as u8, q[1] as u8, q[2] as u8, q[3] as u8], blend);
        }
    };

    let area = (x1 - x0) as usize * (y1 - y0) as usize;
    if area >= 65_536 && (y1 - y0) >= 16 {
        dst[y0 as usize * stride..y1 as usize * stride]
            .par_chunks_exact_mut(stride)
            .enumerate()
            .for_each(|(i, row)| run_row(y0 + i as u32, row));
    } else {
        for py in y0..y1 {
            let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
            run_row(py, row);
        }
    }
}

fn draw_kind_text_quad(dst: &mut [u8], span: DrawSpan, texels: &[[f32; 4]], bound: &BoundTextures<'_>) {
    let DrawSpan { stride, x0, y0, x1, y1, r, blend, .. } = span;
    let h = rec(texels, r, 3);
    let r4 = rec(texels, r, 4);
    let mode = (h[0] + 0.5) as i32;
    let tr_at = rec(texels, r, 2)[2] as i32;
    let m = rec(texels, r, tr_at);
    let t = rec(texels, r, tr_at + 1);
    let size = rec(texels, r, tr_at + 2);
    let colour = unpack_rgb(r4[0]);
    let nx = size[0] as i32;
    let ny = size[1] as i32;
    let hard_edges = mode == 4 && r4[2] > 0.5;
    let straight = r4[3] > 0.5;
    let g_alpha = (if mode == 3 { h[1] } else { r4[1] }) / 255.0;
    let denom_u = m[0].abs() + m[2].abs();
    let denom_v = m[1].abs() + m[3].abs();
    let inv_du = if denom_u > 0.0 && denom_u.is_finite() { 1.0 / denom_u } else { 0.0 };
    let inv_dv = if denom_v > 0.0 && denom_v.is_finite() { 1.0 / denom_v } else { 0.0 };
    let sel_mode = rec(texels, r, 5)[0] as i32;
    let h_slot = h[1] as i32;
    let hx = h[2] as i32;
    let hy = h[3] as i32;

    let quad_texel = |ix: i32, iy: i32| -> [i32; 4] {
        if mode == 4 {
            let (Ok(sx), Ok(sy)) = (i32::try_from(i64::from(hx) + i64::from(ix)), i32::try_from(i64::from(hy) + i64::from(iy))) else {
                return [0; 4];
            };
            let px = bound.image_texel_bytes(h_slot, sx, sy, 0);
            if straight {
                [mul_div255(px[0], px[3]), mul_div255(px[1], px[3]), mul_div255(px[2], px[3]), px[3]]
            } else {
                px
            }
        } else {
            if ix < 1 || iy < 1 || i64::from(ix) > i64::from(nx) - 2 || i64::from(iy) > i64::from(ny) - 2 {
                return [0; 4];
            }
            let (Ok(sx), Ok(sy)) = (
                i32::try_from(i64::from(hx) + i64::from(ix) - 1),
                i32::try_from(i64::from(hy) + i64::from(iy) - 1),
            ) else {
                return [0; 4];
            };
            let g = bound.glyphs.fetch_rgba8(sx, sy, 0)[3];
            [mul_div255(colour[0], g), mul_div255(colour[1], g), mul_div255(colour[2], g), g]
        }
    };

    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        let row = &mut dst[py as usize * stride..(py as usize + 1) * stride];
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            if sel_mode != 0 && !selection_allows_at(texels, r, 5, [fx, fy]) {
                continue;
            }
            let l = to_local(m, t, [fx, fy]);
            let coverage = if hard_edges {
                1.0
            } else if denom_u <= 0.0 || denom_v <= 0.0 || !denom_u.is_finite() || !denom_v.is_finite() {
                0.0
            } else {
                let du = if inv_du.is_finite() { l[0].min(size[0] - l[0]) * inv_du } else { l[0].min(size[0] - l[0]) / denom_u };
                let dv = if inv_dv.is_finite() { l[1].min(size[1] - l[1]) * inv_dv } else { l[1].min(size[1] - l[1]) / denom_v };
                (du.min(dv) + 0.5).clamp(0.0, 1.0)
            };
            if coverage <= 0.0 || coverage.is_nan() {
                continue;
            }
            if !l[0].is_finite() || !l[1].is_finite() {
                continue;
            }
            let sx = l[0] - 0.5;
            let sy = l[1] - 0.5;
            let mut bx = sx.floor() as i64;
            let mut by = sy.floor() as i64;
            let mut wx = (sx - sx.floor()).mul_add(256.0, 0.5).floor() as i32;
            let mut wy = (sy - sy.floor()).mul_add(256.0, 0.5).floor() as i32;
            if wx == 256 {
                bx = bx.saturating_add(1);
                wx = 0;
            }
            if wy == 256 {
                by = by.saturating_add(1);
                wy = 0;
            }
            wx = wx.clamp(0, 255);
            wy = wy.clamp(0, 255);
            let (lx, ly) = (i64::from(nx).saturating_sub(1).max(0), i64::from(ny).saturating_sub(1).max(0));
            let (i0x, i0y) = (bx.clamp(0, lx) as i32, by.clamp(0, ly) as i32);
            let (i1x, i1y) = (bx.saturating_add(1).clamp(0, lx) as i32, by.saturating_add(1).clamp(0, ly) as i32);
            let a = quad_texel(i0x, i0y);
            let value = if wx == 0 && wy == 0 {
                [a[0] as f32 / 255.0, a[1] as f32 / 255.0, a[2] as f32 / 255.0, a[3] as f32 / 255.0]
            } else {
                let b = quad_texel(i1x, i0y);
                let c = quad_texel(i0x, i1y);
                let d = quad_texel(i1x, i1y);
                std::array::from_fn(|ch| {
                    let v = (a[ch] * (256 - wx) + b[ch] * wx) * (256 - wy)
                        + (c[ch] * (256 - wx) + d[ch] * wx) * wy;
                    (v / 4080) as f32 / 4096.0
                })
            };
            if value[3] <= 0.0 {
                continue;
            }
            // Match GLSL left-associative `value * G * coverage` and GPU UNORM8 output conversion (conv12)
            let out = [
                conv12(value[0] * g_alpha * coverage) as u8,
                conv12(value[1] * g_alpha * coverage) as u8,
                conv12(value[2] * g_alpha * coverage) as u8,
                conv12(value[3] * g_alpha * coverage) as u8,
            ];
            let off = px as usize * 4;
            blend_pixel(&mut row[off..off + 4], out, blend);
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::packet::{RenderPass, TextureClass, TextureLevel, byte_float_texels};

    // Encode the chosen texel in red and green so that both axes, including the shared
    // edge of the strip, can be checked without a graphics adapter.
    fn point_quad([x, y, w, h]: [u32; 4]) -> Vec<[u8; 2]> {
        let mut texture = CpuTexture::new_target(4, 4);
        for (i, pixel) in texture.levels[0].as_mut_slice().chunks_exact_mut(4).enumerate() {
            pixel.copy_from_slice(&[(i % 4) as u8, (i / 4) as u8, 0, 255]);
        }
        let bound = BoundTextures { glyphs: &texture, layer: &texture, images: [&texture; 8] };
        let bounds = [x, y, x + w, y + h].map(|v| v as f32);
        let mut texels = byte_float_texels();
        let r = texels.len();
        texels.extend_from_slice(&[
            bounds,
            bounds,
            [6.0, 9.0, 0.0, 0.0],
            [x, y, w, h].map(|v| v as f32),
            bounds,
            [0.0, 0.0, 0.0, 1.0],
            [0.0; 4],
            [1.0; 4],
            [0.0; 4],
            [0.0, 0.0, 1.0, 1.0],
            bounds,
        ]);
        let stride = (x + w) as usize * 4;
        let mut dst = vec![0; stride * (y + h) as usize];
        draw_record(&mut dst, x + w, y + h, &texels, r, BlendMode::Image, &bound);
        dst.chunks_exact(stride)
            .skip(y as usize)
            .flat_map(|row| row[x as usize * 4..].chunks_exact(4).map(|p| [p[0], p[1]]))
            .collect()
    }

    #[test]
    fn point_sampling_at_texel_boundaries_follows_the_strip_triangles() {
        let pixels = point_quad([2, 8, 6, 6]);
        for row in pixels.chunks_exact(6) {
            assert_eq!(row.iter().map(|p| p[0]).collect::<Vec<_>>(), [0, 0, 1, 2, 2, 3]);
        }
        assert_eq!(pixels[6..12].iter().map(|p| p[1]).collect::<Vec<_>>(), [0, 0, 0, 0, 1, 1]);
        assert_eq!(pixels[24..30].iter().map(|p| p[1]).collect::<Vec<_>>(), [2, 3, 3, 3, 3, 3]);
    }

    #[test]
    fn point_sampling_on_the_diagonal_uses_the_second_triangle() {
        let pixels = point_quad([39, 56, 19, 19]);
        for (y, row) in pixels.chunks_exact(19).enumerate() {
            assert_eq!(row[9][0], if y < 9 { 1 } else { 2 });
        }
        assert!(pixels[9 * 19..10 * 19].iter().all(|p| p[1] == 1));
    }

    #[test]
    fn point_sampling_on_a_non_square_strip_uses_both_extents() {
        let pixels = point_quad([7, 11, 3, 6]);
        for (y, row) in pixels.chunks_exact(3).enumerate() {
            let v = [0, 0, 1, 2, 2, 3][y];
            assert_eq!(row, [[0, v], [if y < 3 { 1 } else { 2 }, v], [3, v]]);
        }
    }

    fn solid_rect_record(
        texels: &mut Vec<[f32; 4]>,
        bounds: [f32; 4],
        clip: [f32; 4],
        hole: Option<[f32; 4]>,
        rgba: [u8; 4],
    ) -> u32 {
        let base = texels.len() as u32;
        texels.push(bounds);
        texels.push(clip);
        texels.push([1.0, if hole.is_some() { 1.0 } else { 0.0 }, 0.0, 0.0]);
        texels.push(hole.unwrap_or([0.0; 4]));
        texels.push([0.0, f32::from(rgba[0]), f32::from(rgba[1]), f32::from(rgba[2])]);
        texels.push([f32::from(rgba[3]), 0.0, 0.0, 0.0]);
        base
    }

    fn layer_record(
        texels: &mut Vec<[f32; 4]>,
        bounds: [f32; 4],
        clip: [f32; 4],
        slot: u32,
        sel: Option<(i32, [f32; 4])>,
    ) -> u32 {
        let base = texels.len() as u32;
        texels.push(bounds);
        texels.push(clip);
        texels.push([18.0, 0.0, 0.0, 0.0]);
        texels.push([0.0, slot as f32, 0.0, 0.0]);
        match sel {
            Some((mode, rect)) => {
                texels.push([mode as f32, 1.0, 0.0, 0.0]);
                texels.push(rect);
            }
            None => texels.push([0.0; 4]),
        }
        base
    }

    struct RotatedSpec {
        center: [f32; 2],
        angle_rad: f32,
        half_size: [f32; 2],
        radii: [f32; 4],
        hole: f32,
        flags: u32,
        rgba: [u8; 4],
    }

    fn rotated_record(
        texels: &mut Vec<[f32; 4]>,
        bounds: [f32; 4],
        clip: [f32; 4],
        spec: RotatedSpec,
    ) -> u32 {
        let base = texels.len() as u32;
        let (s, c) = spec.angle_rad.sin_cos();
        texels.push(bounds);
        texels.push(clip);
        texels.push([3.0, 0.0, 0.0, 0.0]);
        // inverse rotation matrix
        texels.push([c, -s, s, c]);
        texels.push([0.0, 0.0, spec.center[0], spec.center[1]]);
        texels.push([spec.half_size[0], spec.half_size[1], spec.hole, spec.flags as f32]);
        texels.push(spec.radii);
        texels.push(bounds);
        texels.push([0.0; 4]);
        texels.push([0.0, f32::from(spec.rgba[0]), f32::from(spec.rgba[1]), f32::from(spec.rgba[2])]);
        texels.push([f32::from(spec.rgba[3]), 0.0, 0.0, 0.0]);
        base
    }

    /// Exercises rects (opaque, translucent, holes, clips), layers (Premultiplied, Image, additive,
    /// selection clips), rotated shapes (soft, rounded block/screen slope, bordered pinwheel),
    /// CanvasGroup pass + Segment + Group composite, and compares CpuRenderer byte-for-byte with
    /// GpuRenderer on hardware adapters (and verifies exact self-consistency and region readback).
    #[test]
    fn cpu_renderer_matches_gpu_and_handles_multipass_and_unchanged() {
        let (w, h) = (64u32, 64u32);
        let mut texels = byte_float_texels();

        // Layer texture 1: 16x16 with varying premul/straight/additive pixels
        let mut layer_bytes = vec![0u8; 16 * 16 * 4];
        for y in 0..16 {
            for x in 0..16 {
                let i = (y * 16 + x) * 4;
                if x == 0 && y == 0 {
                    // Additive particle pixel (alpha 0, non-zero RGB)
                    layer_bytes[i..i + 4].copy_from_slice(&[20, 40, 60, 0]);
                } else {
                    let a = ((x * 16 + y) % 256) as u8;
                    let r = ((u32::from(a) * 200 + 127) / 255) as u8;
                    let g = ((u32::from(a) * 120 + 127) / 255) as u8;
                    let b = ((u32::from(a) * 60 + 127) / 255) as u8;
                    layer_bytes[i..i + 4].copy_from_slice(&[r, g, b, a]);
                }
            }
        }
        let tex_layer = TextureId(10);
        let tex_group_scratch = TextureId(20);
        let tex_group = TextureId(21);

        // Pass 1: draw a solid rect into group scratch (32x32)
        let r_scratch = solid_rect_record(&mut texels, [2.0, 2.0, 30.0, 30.0], [0.0, 0.0, 32.0, 32.0], None, [180, 90, 45, 220]);

        // Pass 2: segment (kind 17, smooth=1) from scratch 32x32 into group texture 24x24
        let r_seg = texels.len() as u32;
        texels.push([0.0, 0.0, 24.0, 24.0]);
        texels.push([0.0, 0.0, 24.0, 24.0]);
        texels.push([17.0, 0.0, 0.0, 0.0]);
        texels.push([32.0, 32.0, 24.0, 24.0]);
        texels.push([1.0, 0.0, 0.0, 0.0]);

        // Pass 3 (frame target):
        let r_bg_rect = solid_rect_record(
            &mut texels,
            [4.0, 4.0, 60.0, 60.0],
            [0.0, 0.0, 64.0, 64.0],
            Some([16.0, 16.0, 48.0, 48.0]),
            [30, 60, 120, 200],
        );
        let r_layer_premul = layer_record(&mut texels, [8.0, 8.0, 24.0, 24.0], [6.0, 6.0, 26.0, 26.0], 0, None);
        let r_layer_img = layer_record(
            &mut texels,
            [20.0, 8.0, 36.0, 24.0],
            [0.0, 0.0, 64.0, 64.0],
            0,
            Some((2, [22.0, 10.0, 34.0, 22.0])),
        );
        let r_rot_rounded = rotated_record(
            &mut texels,
            [10.0, 24.0, 54.0, 60.0],
            [0.0, 0.0, 64.0, 64.0],
            RotatedSpec {
                center: [32.0, 42.0],
                angle_rad: 0.35,
                half_size: [14.0, 10.0],
                radii: [4.0, 4.0, 4.0, 4.0],
                hole: 0.0,
                flags: 2,
                rgba: [160, 40, 80, 200],
            },
        );
        let r_rot_border = rotated_record(
            &mut texels,
            [24.0, 24.0, 62.0, 62.0],
            [0.0, 0.0, 64.0, 64.0],
            RotatedSpec {
                center: [43.0, 43.0],
                angle_rad: -0.5,
                half_size: [12.0, 12.0],
                radii: [0.0; 4],
                hole: 3.0,
                flags: 0,
                rgba: [200, 180, 40, 180],
            },
        );
        // Group composite (kind 11, tinted)
        let r_group = texels.len() as u32;
        texels.push([36.0, 4.0, 60.0, 28.0]);
        texels.push([0.0, 0.0, 64.0, 64.0]);
        texels.push([11.0, 0.0, 0.0, 0.0]);
        texels.push([36.0, 4.0, 24.0, 24.0]);
        texels.push([1.0, 200.0, 0.0, 0.0]);
        texels.push([220.0, 240.0, 255.0, 0.0]);
        texels.push([0.0; 4]);

        let mut b_premul = DrawBatch { record_offsets: vec![r_bg_rect, r_layer_premul, r_rot_rounded, r_rot_border], blend: BlendMode::Premultiplied, ..Default::default() };
        b_premul.image_slots[0] = Some(tex_layer);
        let mut b_img = DrawBatch { record_offsets: vec![r_layer_img], blend: BlendMode::Image, ..Default::default() };
        b_img.image_slots[0] = Some(tex_layer);
        let b_group = DrawBatch { record_offsets: vec![r_group], layer: Some(tex_group), blend: BlendMode::Image, ..Default::default() };

        let packet = RenderPacket {
            width: w,
            height: h,
            texels,
            passes: vec![
                RenderPass {
                    target: tex_group_scratch,
                    width: 32,
                    height: 32,
                    clear: Some([0; 4]),
                    batches: vec![DrawBatch { record_offsets: vec![r_scratch], blend: BlendMode::Premultiplied, ..Default::default() }],
                },
                RenderPass {
                    target: tex_group,
                    width: 24,
                    height: 24,
                    clear: Some([0; 4]),
                    batches: vec![DrawBatch { record_offsets: vec![r_seg], layer: Some(tex_group_scratch), blend: BlendMode::Premultiplied, ..Default::default() }],
                },
                RenderPass {
                    target: FRAME_TARGET,
                    width: w,
                    height: h,
                    clear: Some([18, 22, 28, 255]),
                    batches: vec![b_premul, b_img, b_group],
                },
            ],
            textures: vec![TextureUpload {
                id: tex_layer,
                revision: 1,
                format: TextureFormat::Rgba8,
                levels: vec![TextureLevel { width: 16, height: 16, bytes: LevelBytes::Owned(layer_bytes) }],
                class: TextureClass::Layer,
                tiled: None,
            }],
            retire_textures: Vec::new(),
            unchanged: false,
        };

        let mut cpu = CpuRenderer::new(None);
        let frame = cpu.render(&packet).expect("CPU render");
        assert_eq!((frame.width, frame.height), (w, h));
        let cpu_rgba = cpu.readback_png_rgba().expect("CPU readback");

        // Unchanged packet keeps the previous frame and region readback matches a crop of full readback
        let unchanged = RenderPacket { width: w, height: h, unchanged: true, ..Default::default() };
        cpu.render(&unchanged).expect("unchanged packet");
        let crop = cpu.readback_png_rgba_region(Some([8, 12, 24, 20])).expect("region readback");
        for row in 0..20usize {
            let full_start = ((12 + row) * w as usize + 8) * 4;
            assert_eq!(&crop[row * 24 * 4..(row + 1) * 24 * 4], &cpu_rgba[full_start..full_start + 24 * 4]);
        }

        drop(cpu);
        let _slot = crate::test_gpu::slot();
        // Compare byte-for-byte with hardware GpuRenderer when a non-CPU GPU adapter is present
        if let Some(adapter) = pollster::block_on(HeadlessGpu::request_hardware_adapter()) {
            let mut gpu = pollster::block_on(GpuRenderer::from_adapter(adapter)).expect("hardware GPU");
            gpu.render(&packet).expect("GPU render");
            gpu.wait_idle().expect("GPU idle");
            let gpu_rgba = gpu.readback_png_rgba().expect("GPU readback");
            assert_eq!(cpu_rgba, gpu_rgba, "CpuRenderer must match hardware GpuRenderer byte-for-byte");
        }
    }

    /// gpu.rs a_turned_shapes_corners_are_studios without a GPU, so that every machine checks the records' offsets too
    #[test]
    fn a_turned_shapes_corners_are_studios_on_the_cpu() -> Result<()> {
        let mut cpu = CpuRenderer::new(None);
        crate::render::gpu::tests::turned_corners(&mut |packet| {
            cpu.reset_scene_resources();
            cpu.render(packet)?;
            cpu.readback_rgba()
        })
    }

    /// gpu.rs a_strokes_border_offset_is_studios without a GPU
    #[test]
    fn a_strokes_border_offset_is_studios_on_the_cpu() -> Result<()> {
        let mut cpu = CpuRenderer::new(None);
        crate::render::gpu::tests::offset_strokes(&mut |packet| {
            cpu.reset_scene_resources();
            cpu.render(packet)?;
            cpu.readback_rgba()
        })
    }

    /// gpu.rs an_empty_objects_strokes_are_studios without a GPU
    #[test]
    fn an_empty_objects_strokes_are_studios_on_the_cpu() -> Result<()> {
        let mut cpu = CpuRenderer::new(None);
        crate::render::gpu::tests::empty_strokes(&mut |packet| {
            cpu.reset_scene_resources();
            cpu.render(packet)?;
            cpu.readback_rgba()
        })
    }

    /// gpu.rs an_unturned_groups_corners_are_studios without a GPU
    #[test]
    fn an_unturned_groups_corners_are_studios_on_the_cpu() -> Result<()> {
        let mut cpu = CpuRenderer::new(None);
        crate::render::gpu::tests::group_corners(&mut |packet| {
            cpu.reset_scene_resources();
            cpu.render(packet)?;
            cpu.readback_rgba()
        })
    }

    #[test]
    fn cpu_renderer_rejects_conflicting_pass_extents() {
        let mut cpu = CpuRenderer::new(None);
        // A pass targeting FRAME_TARGET must match packet dimensions
        let bad_frame = RenderPacket {
            width: 32,
            height: 32,
            passes: vec![RenderPass {
                target: FRAME_TARGET,
                width: 16,
                height: 16,
                clear: Some([0; 4]),
                batches: Vec::new(),
            }],
            ..Default::default()
        };
        assert!(cpu.render(&bad_frame).is_err());

        // Two passes sharing a target ID cannot declare conflicting extents
        let shared = TextureId(42);
        let bad_shared = RenderPacket {
            width: 32,
            height: 32,
            passes: vec![
                RenderPass { target: shared, width: 32, height: 32, clear: Some([0; 4]), batches: Vec::new() },
                RenderPass { target: shared, width: 16, height: 16, clear: Some([0; 4]), batches: Vec::new() },
            ],
            ..Default::default()
        };
        assert!(cpu.render(&bad_shared).is_err());
    }

    #[test]
    fn cpu_renderer_rejects_malformed_records() {
        let mut cpu = CpuRenderer::new(None);
        let run = |cpu: &mut CpuRenderer, texels: Vec<[f32; 4]>, offset: u32| {
            cpu.render(&RenderPacket {
                width: 16,
                height: 16,
                texels,
                passes: vec![RenderPass {
                    target: FRAME_TARGET,
                    width: 16,
                    height: 16,
                    clear: Some([0; 4]),
                    batches: vec![DrawBatch { record_offsets: vec![offset], ..Default::default() }],
                }],
                ..Default::default()
            })
        };

        // Truncated rect record (only 4 texels instead of 6)
        assert!(run(&mut cpu, vec![[0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [1.0, 0.0, 0.0, 0.0], [0.0; 4]], 0).is_err());

        // Segment with zero destination dimension (would divide by zero)
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [17.0, 0.0, 0.0, 0.0],
            [8.0, 8.0, 0.0, 8.0], [1.0, 0.0, 0.0, 0.0],
        ], 0).is_err());

        // Rotated image with inverted bounds (would panic in clamp)
        let mut bad_rot = vec![[0.0; 4]; 16];
        bad_rot[0] = [0.0, 0.0, 8.0, 8.0];
        bad_rot[1] = [0.0, 0.0, 16.0, 16.0];
        bad_rot[2] = [7.0, 0.0, 0.0, 0.0];
        bad_rot[5] = [10.0, 0.0, 2.0, 8.0];
        assert!(run(&mut cpu, bad_rot, 0).is_err());

        // Rotated image with excessive quad count
        let mut huge_quads = vec![[0.0; 4]; 16];
        huge_quads[0] = [0.0, 0.0, 8.0, 8.0];
        huge_quads[1] = [0.0, 0.0, 16.0, 16.0];
        huge_quads[2] = [7.0, 0.0, 0.0, 0.0];
        huge_quads[5] = [0.0, 0.0, 8.0, 8.0];
        huge_quads[7] = [0.0, 1_000_000.0, 0.0, 1.0];
        assert!(run(&mut cpu, huge_quads, 0).is_err());

        // Layer with selection count past packet end
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [18.0, 0.0, 0.0, 0.0],
            [0.0; 4], [2.0, 999_999.0, 0.0, 0.0],
        ], 0).is_err());

        // Text quad with transform offset outside packet
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [15.0, 0.0, 50.0, 0.0],
            [3.0, 255.0, 0.0, 0.0], [0.0; 4], [0.0; 4],
        ], 0).is_err());

        // Image with overflowing tap offset, negative mip level, or out-of-range mip blend fraction
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [6.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 0.0, 0.0],
            [0.0, f32::MAX, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0],
        ], 0).is_err());
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [6.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 8.0, 8.0], [0.0, -1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0],
        ], 0).is_err());
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [6.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 999.0, 0.0],
            [0.0, 0.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0],
        ], 0).is_err());

        // Tiled layer with overflowing whole_y (whole_y + 15 would overflow i32)
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [18.0, 16.0, f32::MAX, 0.0],
            [0.0; 4], [0.0; 4],
        ], 0).is_err());

        // Group with overflowing resample tap offset
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [11.0, 0.0, 0.0, 0.0],
            [0.0; 4], [8.0, 255.0, f32::MAX, 0.0], [0.0; 4], [0.0; 4],
        ], 0).is_err());

        // Image and group with out-of-range tap weights (would overflow 256 * wx)
        let mut bad_img_w = vec![
            [0.0, 0.0, 2.0, 2.0], [0.0, 0.0, 16.0, 16.0], [6.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 2.0, 2.0], [0.0, 0.0, 2.0, 2.0], [0.0, 0.0, 0.0, 0.0],
            [8.0, 10.0, 0.0, 0.0], [1.0, 1.0, 1.0, 1.0],
        ];
        bad_img_w.extend_from_slice(&[
            [0.0, 0.0, f32::MAX, 0.0], [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0],
        ]);
        assert!(run(&mut cpu, bad_img_w, 0).is_err());
        let mut bad_grp_w = vec![
            [0.0, 0.0, 2.0, 2.0], [0.0, 0.0, 16.0, 16.0], [11.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 2.0, 2.0], [8.0, 255.0, 7.0, 0.0], [0.0; 4], [0.0; 4],
        ];
        bad_grp_w.extend_from_slice(&[[0.0, 0.0, f32::MAX, 0.0], [0.0, 0.0, 0.0, 0.0]]);
        assert!(run(&mut cpu, bad_grp_w, 0).is_err());

        // Rotated image with negative mip count (-f32::MAX -> i32::MIN overflow on levels - 1)
        let mut bad_rot_mips = vec![[0.0; 4]; 16];
        bad_rot_mips[0] = [0.0, 0.0, 8.0, 8.0];
        bad_rot_mips[1] = [0.0, 0.0, 16.0, 16.0];
        bad_rot_mips[2] = [7.0, 0.0, 0.0, 0.0];
        bad_rot_mips[5] = [0.0, 0.0, 8.0, 8.0];
        bad_rot_mips[7] = [0.0, 0.0, 0.0, -f32::MAX];
        assert!(run(&mut cpu, bad_rot_mips, 0).is_err());

        // Text quad with negative dimensions (would overflow nx - 1)
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [15.0, 0.0, 6.0, 0.0],
            [4.0, 0.0, 0.0, 0.0], [0.0, 255.0, 1.0, 0.0], [0.0; 4],
            [1.0, 0.0, 0.0, 1.0], [0.0; 4], [-f32::MAX, 8.0, 0.0, 0.0],
        ], 0).is_err());

        // Hard-edged text quad with extreme positive local coordinate must not overflow bx + 1
        assert!(run(&mut cpu, vec![
            [0.0, 0.0, 4.0, 4.0], [0.0, 0.0, 16.0, 16.0], [15.0, 0.0, 6.0, 0.0],
            [4.0, 0.0, 0.0, 0.0], [0.0, 255.0, 1.0, 0.0], [0.0; 4],
            [1.0, 0.0, 0.0, 1.0], [1e30, 1e30, 0.0, 0.0], [8.0, 8.0, 0.0, 0.0],
        ], 0).is_ok());

        // Gradient record with flags=0 and overflowing vertex-gradient offset head[3] = f32::MAX
        let mut bad_vg = vec![
            [0.0, 0.0, 8.0, 8.0], [0.0, 0.0, 16.0, 16.0], [1.0, 0.0, 0.0, f32::MAX],
            [0.0; 4], [1.0, 6.0, 0.0, 0.0], [0.0; 4],
        ];
        bad_vg.extend_from_slice(&[[0.0; 4]; 1]);
        assert!(run(&mut cpu, bad_vg, 0).is_err());

        // Large 6144 px grid_corners at (0, 0) (full opposite-edge offset), extreme float samples, and large tint values
        let s = (6144 * 256) as f32;
        assert!(grid_corners([0.0, 0.0, s, 0.0], [s, s, 0.0, s], 0, 0));
        assert!(grid_corners([0.0, 0.0, s, 0.0], [s, s, 0.0, s], 3072, 3072));
        assert_eq!(to_byte(f32::MAX), 255);
        assert_eq!(to_byte(-f32::MAX), 0);
        assert_eq!(to_byte(f32::NAN), 0);
        assert_eq!(gpu8_tinted(524_288.0, 255), 255);
        assert_eq!(gpu8_mul(1e20, 1e20), 255);

        // Translucent rotated border strips overlapping at a seam (center 8.5 puts pixel center (8.5, 5.5) on both strips)
        let mut border_texels = byte_float_texels();
        let br = rotated_record(
            &mut border_texels,
            [0.0, 0.0, 16.0, 16.0],
            [0.0, 0.0, 16.0, 16.0],
            RotatedSpec {
                center: [8.5, 8.5],
                angle_rad: 0.0,
                half_size: [6.0, 6.0],
                radii: [0.0; 4],
                hole: 6.0,
                flags: 0,
                rgba: [128, 128, 128, 128],
            },
        );
        run(&mut cpu, border_texels, br).expect("translucent rotated border");
        let border_rgba = cpu.readback_rgba().expect("border readback");
        let seam_alpha = border_rgba[(5 * 16 + 8) * 4 + 3];
        assert!(seam_alpha >= 190, "overlapping 50% rotated border strips must reach ~75% opacity, got alpha {seam_alpha}");

        // Flag 64 outline record with out-of-bounds edge count must be rejected
        let mut bad_outline = byte_float_texels();
        let ooff = bad_outline.len() as u32;
        bad_outline.extend_from_slice(&[
            [0.0, 0.0, 16.0, 16.0], [0.0, 0.0, 16.0, 16.0], [3.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 1.0], [-8.0, -8.0, 0.0, 0.0], [4.0, 4.0, 0.0, 64.0],
            [11.0, 10.0, 0.0, 0.0], [0.0; 4], [0.0; 4],
            [0.0, 255.0, 0.0, 0.0], [255.0, 0.0, 0.0, 0.0],
        ]);
        assert!(run(&mut cpu, bad_outline, ooff).is_err());
    }

    #[test]
    fn rotated_outline_flag_64_matches_grid_span() {
        let mut cpu = CpuRenderer::new(None);
        let center = [16.0f32, 16.0f32];
        let half = [6.0f32, 4.0f32];
        let angle = 0.6f32;
        let (s, c) = angle.sin_cos();
        // Forward: world = center + [c*lx - s*ly, s*lx + c*ly]; inverse: local = [c*dx + s*dy, -s*dx + c*dy]
        let local_corners = [[-half[0], -half[1]], [half[0], -half[1]], [half[0], half[1]], [-half[0], half[1]]];
        let grid_corners_i64: Vec<[i64; 2]> = local_corners
            .iter()
            .map(|&[lx, ly]| {
                let wx = f64::from(center[0]) + f64::from(c) * f64::from(lx) - f64::from(s) * f64::from(ly);
                let wy = f64::from(center[1]) + f64::from(s) * f64::from(lx) + f64::from(c) * f64::from(ly);
                [super::super::geometry::grid_place(wx), super::super::geometry::grid_place(wy)]
            })
            .collect();
        let mut closed = grid_corners_i64.clone();
        closed.push(grid_corners_i64[0]);

        let mut texels = byte_float_texels();
        let start = texels.len() as u32;
        // to_local: [m0*dx + m2*dy + t0, m1*dx + m3*dy + t1], with t2, t3 = center
        texels.extend_from_slice(&[
            [0.0, 0.0, 32.0, 32.0],              // 0: quad
            [0.0, 0.0, 32.0, 32.0],              // 1: clip
            [3.0, 0.0, 0.0, 0.0],                // 2: kind 3
            [c, -s, s, c],                       // 3: inverse matrix m
            [0.0, 0.0, center[0], center[1]],    // 4: tr
            [half[0], half[1], 0.0, 64.0],       // 5: half_size, hole=0, flags=64
            [11.0, 4.0, 0.0, 0.0],               // 6: first=11, edges=4, max_radius=0
            [0.0; 4],                            // 7: screen (unused by flag 64)
            [0.0; 4],                            // 8: inner_screen
            [0.0, 0.0, 0.0, 200.0],              // 9: solid paint (premul rgb=[0,0,200])
            [200.0, 0.0, 0.0, 0.0],              // 10: alpha=200
        ]);
        for pair in closed.chunks(2) {
            let p0 = pair[0];
            let p1 = pair.get(1).copied().unwrap_or([0, 0]);
            texels.push([p0[0] as f32, p0[1] as f32, p1[0] as f32, p1[1] as f32]);
        }
        cpu.render(&RenderPacket {
            width: 32,
            height: 32,
            texels,
            passes: vec![RenderPass {
                target: FRAME_TARGET,
                width: 32,
                height: 32,
                clear: Some([0, 0, 0, 0]),
                batches: vec![DrawBatch { record_offsets: vec![start], blend: BlendMode::Premultiplied, ..Default::default() }],
            }],
            textures: Vec::new(),
            retire_textures: Vec::new(),
            unchanged: false,
        })
        .expect("flag 64 turned outline render");
        let rgba = cpu.readback_rgba().unwrap();
        let mut inside_count = 0usize;
        for py in 0..32i64 {
            let span = super::super::geometry::grid_span(&grid_corners_i64, py);
            for px in 0..32i64 {
                let got_alpha = rgba[(py as usize * 32 + px as usize) * 4 + 3];
                let expected_alpha = if span.contains(&px) { 200 } else { 0 };
                assert_eq!(got_alpha, expected_alpha, "flag 64 mismatch at ({px}, {py})");
                if expected_alpha > 0 {
                    inside_count += 1;
                }
            }
        }
        assert!(inside_count > 40, "expected turned 12x8 outline to cover >40 pixels, got {inside_count}");
    }

    #[test]
    fn cpu_renderer_handles_subnormal_denominators() {
        let sub = f32::MIN_POSITIVE * 0.25;
        assert!(sub > 0.0 && !(1.0 / sub).is_finite());

        // 1. Rotated image (kind 7) with subnormal quad dimensions (qw = qh = sub), premul_tex
        //    with subnormal alpha on an Rgba32Float texture, and grad_field lifting alpha to ~1.0:
        //    unguarded `0.0 * (1.0 / sub)` would produce NaN for `tx`/`ty` or `value[0]`, failing
        //    to paint `[0, 255, 0, 255]` at pixel (0, 0).
        let mut cpu = CpuRenderer::new(None);
        let tex_id = TextureId(77);
        let grad_id = TextureId(79);
        let float_tex = |vals: [f32; 4]| -> Vec<u8> {
            let mut bytes = Vec::with_capacity(16);
            for v in vals {
                bytes.extend_from_slice(&v.to_le_bytes());
            }
            bytes
        };
        let mut texels = byte_float_texels();
        let rot_off = texels.len() as u32;
        texels.extend_from_slice(&[
            [0.0, 0.0, 1.0, 1.0],         // 0: quad (pixel (0,0))
            [0.0, 0.0, 4.0, 4.0],         // 1: clip
            [7.0, 0.0, 0.0, 0.0],         // 2: kind 7
            [1.0, 0.0, 0.0, 1.0],         // 3: m0
            [0.0, 0.0, 0.5, 0.5],         // 4: tr0 (pixel (0,0) center (0.5,0.5) -> local (0,0) == qb.xy)
            [0.0, 0.0, sub, sub],         // 5: bounds (qw = sub, qh = sub)
            [0.0, 0.0, 4.0, 4.0],         // 6: screen
            [0.0, 1.0, 43.0, 1.0],        // 7: slot=0, count=1, flags=pixelated|quarter|premul_tex|grad_field (1|2|8|32), levels=1
            [1.0, 1.0, 1.0, 1.0],         // 8: tint
            [0.0; 4],                     // 9: radii
            [0.0; 4],                     // 10
            [1.0, 0.0, 0.0, 1.0],         // 11: m1
            [0.0, 0.0, 0.5, 0.5],         // 12: tr1
            [0.0; 4],                     // 13: diagonal
            [0.0, 0.0, sub, sub],         // 14: qb (subnormal qw, qh)
            [0.0, 0.0, 1.0, 1.0],         // 15: uv
            [0.0, 0.0, 0.0, 0.0],         // 16: qs (lod=0, wrap=0)
            [0.0; 4],                     // 17: fringe top_right
            [0.0; 4],                     // 18: fringe bottom_left
        ]);
        let mut batch = DrawBatch { record_offsets: vec![rot_off], blend: BlendMode::Image, ..Default::default() };
        batch.image_slots[0] = Some(tex_id);
        batch.image_slots[1] = Some(grad_id);
        cpu.render(&RenderPacket {
            width: 4,
            height: 4,
            texels,
            passes: vec![RenderPass {
                target: FRAME_TARGET,
                width: 4,
                height: 4,
                clear: Some([10, 20, 30, 255]),
                batches: vec![batch],
            }],
            textures: vec![
                TextureUpload {
                    id: tex_id,
                    revision: 1,
                    format: TextureFormat::Rgba32Float,
                    levels: vec![TextureLevel { width: 1, height: 1, bytes: LevelBytes::Owned(float_tex([0.0, sub, 0.0, sub])) }],
                    class: TextureClass::Source,
                    tiled: None,
                },
                TextureUpload {
                    id: grad_id,
                    revision: 1,
                    format: TextureFormat::Rgba32Float,
                    levels: vec![TextureLevel { width: 1, height: 1, bytes: LevelBytes::Owned(float_tex([1.0, 1.0, 1.0, f32::MAX])) }],
                    class: TextureClass::Field,
                    tiled: None,
                },
            ],
            retire_textures: Vec::new(),
            unchanged: false,
        })
        .expect("rotated image with subnormal quad and alpha");
        assert_eq!(&cpu.readback_rgba().unwrap()[0..4], &[0, 255, 0, 255]);

        // 2. Text quad (kind 15) with subnormal transform matrix (denom_u = denom_v = sub):
        //    at pixel (0,0) center (0.5,0.5) with t = [0, 0, 0.5, 0.5], l = [0, 0], so unguarded
        //    `0.0 * (1.0 / sub)` would NaN instead of producing coverage = 0.5.
        let glyph_id = TextureId(78);
        let mut texels = byte_float_texels();
        let text_off = texels.len() as u32;
        texels.extend_from_slice(&[
            [0.0, 0.0, 4.0, 4.0],              // 0: quad
            [0.0, 0.0, 4.0, 4.0],              // 1: clip
            [15.0, 0.0, 6.0, 0.0],             // 2: kind 15, tr_at = 6
            [4.0, 0.0, 0.0, 0.0],              // 3: mode 4 (image slot 0, origin 0,0)
            [0.0, 255.0, 0.0, 0.0],            // 4: colour=0, g_alpha=255, soft edges, premul
            [0.0; 4],                          // 5: selection off
            [sub, 0.0, 0.0, sub],              // 6: m (subnormal denom_u, denom_v)
            [0.0, 0.0, 0.5, 0.5],              // 7: t (pixel (0,0) -> local (0,0))
            [2.0, 2.0, 0.0, 0.0],              // 8: size 2x2
        ]);
        let mut tbatch = DrawBatch { record_offsets: vec![text_off], blend: BlendMode::Premultiplied, ..Default::default() };
        tbatch.image_slots[0] = Some(glyph_id);
        cpu.render(&RenderPacket {
            width: 4,
            height: 4,
            texels,
            passes: vec![RenderPass {
                target: FRAME_TARGET,
                width: 4,
                height: 4,
                clear: Some([0, 0, 0, 255]),
                batches: vec![tbatch],
            }],
            textures: vec![TextureUpload {
                id: glyph_id,
                revision: 1,
                format: TextureFormat::Rgba8,
                levels: vec![TextureLevel { width: 2, height: 2, bytes: LevelBytes::Owned([200, 100, 50, 255].repeat(4)) }],
                class: TextureClass::Layer,
                tiled: None,
            }],
            retire_textures: Vec::new(),
            unchanged: false,
        })
        .expect("text quad with subnormal transform");
        let rgba = cpu.readback_rgba().unwrap();
        // coverage = 0.5 on [200, 100, 50, 255] over [0, 0, 0, 255] -> ~[100, 50, 25, 255]
        assert!((99..=101).contains(&rgba[0]), "expected ~100 red at coverage 0.5, got {:?}", &rgba[0..4]);
    }
}
