//! Canonical IMAGE / IMAGE_ROTATED packets sample retained source mip textures on the GPU.
use super::{
    geometry::*,
    images::{dims, image_quads, quad_corner_mask_region},
    packet::*,
    sampling::{asset_levels_from, mip_levels, pixelated_level},
    scene_draw::{BuildContext, DrawPreparer, over_texture_limit, visible_part},
};
use crate::assets::{AssetId, TextureAsset};
use serde_json::Value;
use std::{collections::HashMap, sync::Arc};

const BUDGET: usize = 96 * 1024 * 1024;
const MASK_BUDGET: usize = 16 * 1024 * 1024;
#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct MaskKey {
    width: u32,
    height: u32,
    /// The quad's unsnapped size (quad_corner_mask's span)
    span: [u64; 2],
    radii: [u64; 4],
    /// The place of the quad's first pixel in a 2 x 2 block of screen pixels (quad_corner_mask's block)
    block: Option<[i64; 2]>,
    /// The part of the quad the mask holds (x, y, width, height): all of it, unless the quad is wider or taller
    /// than a texture can be
    region: [u32; 4],
}
struct MaskTexture {
    id: TextureId,
    bytes: usize,
    last: u64,
}
struct SourceTexture {
    id: TextureId,
    source: Arc<[u8]>,
    width: u32,
    height: u32,
    levels: usize,
    bytes: usize,
    last: u64,
}
#[derive(Default)]
pub(crate) struct GpuImageCache {
    /// By the image and the mip level its texture starts at (0, but for a drawer that keeps only what it draws)
    entries: HashMap<(AssetId, usize), SourceTexture>,
    ids: rustc_hash::FxHashMap<TextureId, (AssetId, usize)>,
    bytes: usize,
    masks: rustc_hash::FxHashMap<MaskKey, MaskTexture>,
    mask_ids: rustc_hash::FxHashMap<TextureId, MaskKey>,
    mask_bytes: usize,
}
impl GpuImageCache {
    /// Whether `id` is one of this cache's resident textures
    pub(crate) fn contains(&self, id: TextureId) -> bool {
        self.ids.contains_key(&id) || self.mask_ids.contains_key(&id)
    }
    /// Whether evict() would release anything (it keeps the textures touched this frame)
    pub(crate) fn over_budget(&self) -> bool {
        self.bytes > BUDGET || self.mask_bytes > MASK_BUDGET || self.masks.len() > 512
    }
    pub(crate) fn clear(&mut self) -> Vec<TextureId> {
        let ids = self
            .ids
            .keys()
            .chain(self.mask_ids.keys())
            .copied()
            .collect();
        self.entries.clear();
        self.ids.clear();
        self.bytes = 0;
        self.masks.clear();
        self.mask_ids.clear();
        self.mask_bytes = 0;
        ids
    }
    pub(crate) fn bytes(&self) -> usize {
        self.bytes + self.mask_bytes
    }
    pub(crate) fn touch(&mut self, id: TextureId, frame: u64) -> bool {
        if let Some(key) = self.mask_ids.get(&id) {
            if let Some(entry) = self.masks.get_mut(key) {
                entry.last = frame;
                return true;
            }
        }
        let Some(key) = self.ids.get(&id) else {
            return false;
        };
        let Some(entry) = self.entries.get_mut(key) else {
            return false;
        };
        entry.last = frame;
        true
    }
    pub(crate) fn evict(&mut self, frame: u64) -> Vec<TextureId> {
        let mut retired = Vec::new();
        while self.bytes > BUDGET {
            let key = self
                .entries
                .iter()
                .filter(|(_, e)| e.last < frame)
                .min_by_key(|(_, e)| e.last)
                .map(|(k, _)| k.clone());
            let Some(key) = key else { break };
            let e = self.entries.remove(&key).unwrap();
            self.ids.remove(&e.id);
            self.bytes -= e.bytes;
            retired.push(e.id);
        }
        while self.mask_bytes > MASK_BUDGET || self.masks.len() > 512 {
            let oldest = self
                .masks
                .iter()
                .filter(|(_, e)| e.last < frame)
                .min_by_key(|(_, e)| e.last)
                .map(|(key, _)| *key);
            let Some(key) = oldest else { break };
            let entry = self.masks.remove(&key).unwrap();
            self.mask_ids.remove(&entry.id);
            self.mask_bytes -= entry.bytes;
            retired.push(entry.id);
        }
        retired
    }
}
/// A quad with a side past this is recorded as the part of it that shows (snapped_image_records): longer than any screen, so
/// an image that scrolls or sits half off the screen keeps its whole record
const LONG_QUAD: f64 = 4096.;
/// A rounded quad of more pixels than this keeps a corner mask of the part that shows
const LARGE_MASK: f64 = 1048576.;

/// How many levels `asset`'s mip chain has (asset_levels)
fn source_chain(asset: &TextureAsset) -> usize {
    if super::sampling::editable_image(&asset.id.0) { 1 } else { super::sampling::chain_length(asset.width, asset.height) }
}
/// The level a quad of `size` pixels samples and the 8-bit weight of the one below it, of a chain of `levels`
fn quad_level(q: &super::images::ImageQuad, asset: &TextureAsset, levels: usize, pixelated: bool, [width, height]: [f64; 2]) -> (usize, u16) {
    let lod = (asset.width as f64 * (q.u1 - q.u0).abs() / width)
        .max(asset.height as f64 * (q.v1 - q.v0).abs() / height)
        .log2();
    if pixelated { (pixelated_level(levels, lod), 0) } else { mip_levels(levels, lod) }
}
/// The first level any of an unturned image's `quads` samples (the last one of the chain when none has a pixel)
fn first_level(quads: &[super::images::ImageQuad], asset: &TextureAsset, levels: usize, pixelated: bool, scale: f64) -> usize {
    let level = |q: &super::images::ImageQuad| {
        let [x0, y0, x1, y1] = [q.x0, q.y0, q.x1, q.y1].map(|v| snap_device(v, scale));
        let size = [x1 - x0, y1 - y0];
        (size[0] > 0. && size[1] > 0.).then(|| quad_level(q, asset, levels, pixelated, size).0)
    };
    quads.iter().filter_map(level).min().unwrap_or(levels.saturating_sub(1))
}
/// The first level of `asset` that drawing `node`'s image samples at `scale`: the first of all, unless the image is drawn
/// by snapped_image_records
pub(crate) fn node_first_level(node: &Value, asset: &TextureAsset, scale: f64) -> usize {
    let physical = physical_rect(node, scale);
    if !physical.snapped || node["gradient"].is_object() || node["image"]["resample"] == "Pixelated" {
        return 0;
    }
    let ui_scale = number(&node["scale"], 1.);
    let raw = [physical.raw.x, physical.raw.y, physical.raw.w, physical.raw.h];
    let quads = image_quads(&node["image"], [asset.width, asset.height], raw, scale, if ui_scale == 0. { 1. } else { ui_scale });
    first_level(&quads, asset, source_chain(asset), false, scale)
}

impl DrawPreparer {
    /// The corner mask of a `width` x `height` quad, its `region` alone (x, y, width, height in the quad; the shader
    /// reads it at the quad pixel less the region's corner)
    fn image_mask_texture(
        &mut self,
        width: u32,
        height: u32,
        span: [f64; 2],
        radii: [f64; 4],
        region: [u32; 4],
        block: Option<[i64; 2]>,
    ) -> TextureId {
        let key = MaskKey {
            width,
            height,
            span: span.map(f64::to_bits),
            radii: radii.map(f64::to_bits),
            block,
            region,
        };
        if let Some(entry) = self.gpu_image_cache.masks.get_mut(&key) {
            entry.last = self.frame;
            self.stats.upload_cache_hits += 1;
            return entry.id;
        }
        let coverage = quad_corner_mask_region(
            width as usize,
            height as usize,
            span,
            radii,
            region.map(|v| v as usize),
            block,
        );
        let bytes = bytemuck::cast_slice(&coverage).to_vec();
        let size = bytes.len();
        let id = self.texture_id();
        self.packet.textures.push(TextureUpload {
            id,
            revision: 1,
            format: TextureFormat::R32Float,
            class: TextureClass::Mask,
            tiled: None,
            levels: vec![TextureLevel {
                width: region[2],
                height: region[3],
                bytes: bytes.into(),
            }],
        });
        self.stats.pixel_bytes_processed += size as u64;
        self.gpu_image_cache.masks.insert(
            key,
            MaskTexture {
                id,
                bytes: size,
                last: self.frame,
            },
        );
        self.gpu_image_cache.mask_ids.insert(id, key);
        self.gpu_image_cache.mask_bytes += size;
        id
    }

    fn image_source_texture(&mut self, asset: &TextureAsset) -> Option<(TextureId, usize)> {
        self.image_source_texture_from(asset, 0).map(|(id, _, levels)| (id, levels))
    }

    /// The texture of `asset`'s levels from `need` down, or from one above it that is resident already: its id, the level
    /// it starts at and how many it holds
    fn image_source_texture_from(&mut self, asset: &TextureAsset, need: usize) -> Option<(TextureId, usize, usize)> {
        for from in (0..=need).rev() {
            if let Some(entry) = self.gpu_image_cache.entries.get_mut(&(asset.id.clone(), from))
                && entry.width == asset.width
                && entry.height == asset.height
                && Arc::ptr_eq(&entry.source, &asset.rgba)
            {
                entry.last = self.frame;
                self.stats.upload_cache_hits += 1;
                return Some((entry.id, from, entry.levels));
            }
        }
        let levels = asset_levels_from(asset, need);
        if levels.is_empty() {
            return None;
        }
        let bytes = levels.iter().map(|l| l.data.len()).sum();
        let count = levels.len();
        let id = self.texture_id();
        self.packet.textures.push(TextureUpload {
            id,
            revision: 1,
            format: TextureFormat::Rgba8,
            class: TextureClass::Source,
            tiled: None,
            levels: levels
                .into_iter()
                .map(|l| TextureLevel {
                    width: l.width as u32,
                    height: l.height as u32,
                    bytes: l.data.clone().into(),
                })
                .collect(),
        });
        self.stats.pixel_bytes_processed += bytes as u64;
        if let Some(old) = self.gpu_image_cache.entries.insert(
            (asset.id.clone(), need),
            SourceTexture {
                id,
                source: asset.rgba.clone(),
                width: asset.width,
                height: asset.height,
                levels: count,
                bytes,
                last: self.frame,
            },
        ) {
            self.gpu_image_cache.bytes -= old.bytes;
            self.gpu_image_cache.ids.remove(&old.id);
            self.retired.push(old.id);
        }
        self.gpu_image_cache.ids.insert(id, (asset.id.clone(), need));
        self.gpu_image_cache.bytes += bytes;
        Some((id, need, count))
    }
    /// An image that cannot be drawn is left out of the frame, said once for each texture, and the rest is drawn: an error
    /// here ended the whole frame's draw, and the window kept the frame before (owner profile 150646: four frames)
    pub(crate) fn image_left_out(&mut self, node: &Value, error: &anyhow::Error) {
        let uri = node["image"]["uri"].as_str().unwrap_or("an image");
        if self.images_left_out.insert(uri.to_string()) {
            eprintln!("r-interface: {uri} is left out of the GUI (node {}): {error}", node["id"]);
        }
    }
    pub(crate) fn snapped_image_records(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        asset: &TextureAsset,
        p: PhysicalRect,
        radii: [f64; 4],
    ) -> anyhow::Result<()> {
        let image = &node["image"];
        let fade = alpha8(1. - number(&image["transparency"], 0.)) as f64 / 255.;
        if fade <= 0. || p.rect.w <= 0. || p.rect.h <= 0. {
            return Ok(());
        }
        // (only the part that shows is allocated, whatever the image's size: a game's scale tween takes one to 43426 x 1390
        // px for a few frames)
        anyhow::ensure!(
            [p.rect.x, p.rect.y, p.rect.w, p.rect.h, p.raw.x, p.raw.y, p.raw.w, p.raw.h].iter().all(|v| v.is_finite()),
            "its place is not a number: {:?}",
            p.rect
        );
        let parts = super::images::image_parts_enabled();
        anyhow::ensure!(
            parts || dims(p.rect.w, p.rect.h).is_some(),
            "snapped image dimensions {}x{} exceed image allocation limits (32768 per axis, 64 Mi pixels)",
            p.rect.w,
            p.rect.h
        );
        let quads = image_quads(
            image,
            [asset.width, asset.height],
            [p.raw.x, p.raw.y, p.raw.w, p.raw.h],
            self.scale,
            {
                let scale = number(&node["scale"], 1.);
                if scale == 0. { 1. } else { scale }
            },
        );
        if quads.is_empty() {
            return Ok(());
        }
        let pixelated = image["resample"] == "Pixelated";
        let s = self.scale;
        // (the texture starts at the first level a quad below samples)
        let need = if self.drawn_levels_only { first_level(&quads, asset, source_chain(asset), pixelated, s) } else { 0 };
        let Some((texture, base, held)) = self.image_source_texture_from(asset, need) else {
            return Ok(());
        };
        let levels = base + held;
        let m = node_transform(node, ctx.origin, self.scale);
        let [tx, ty] = [m[4], m[5]];
        let clip = clip_rect(node, ctx.origin, self.scale);
        let rounded = radii.iter().any(|r| *r > 0.);
        let tint = color(&image["color"], [1.; 3]).map(|v| quantize(v) as f64 / 255.);
        // What the image may cover: its rect, and a sliced image's far corner drawn out past it at a negative
        // SliceScale (images.rs image_quads)
        let mut area = [p.rect.x, p.rect.y, p.rect.x + p.rect.w, p.rect.y + p.rect.h];
        if image["scaleType"] == "Slice" && number(&image["sliceScale"], 1.) < 0. {
            for q in &quads {
                let [x0, y0, x1, y1] = [q.x0, q.y0, q.x1, q.y1].map(|v| snap_device(v, s));
                if x1 > x0 && y1 > y0 {
                    area = [area[0].min(x0), area[1].min(y0), area[2].max(x1), area[3].max(y1)];
                }
            }
        }
        for q in quads {
            let [x0, y0, x1, y1] = [q.x0, q.y0, q.x1, q.y1].map(|v| snap_device(v, s));
            // 9-slice parts without texels on an axis stay square (ImageQuad::unrounded)
            let rounded = rounded && !q.unrounded;
            let [width, height] = [x1 - x0, y1 - y0];
            if width <= 0. || height <= 0. {
                continue;
            }
            let visible = [x0.max(area[0]), y0.max(area[1]), x1.min(area[2]), y1.min(area[3])];
            if visible[2] <= visible[0] || visible[3] <= visible[1] {
                continue;
            }
            let (l0, fraction) = quad_level(&q, asset, levels, pixelated, [width, height]);
            // A quad far longer than a screen is recorded as the part of it that shows, with that part's taps; a
            // rounded one so large, or past what a texture can be, also keeps a mask of that part alone
            let long = parts && (width > LONG_QUAD || height > LONG_QUAD);
            let masked_part = rounded && (over_texture_limit(Rect::new(x0, y0, width, height)) || (parts && width * height > LARGE_MASK));
            let shown = if long || masked_part {
                let shown = Rect::new(visible[0], visible[1], visible[2] - visible[0], visible[3] - visible[1]);
                let shown = visible_part(ctx, shown, [tx, ty], clip);
                if shown.w <= 0. || shown.h <= 0. {
                    continue;
                }
                Some(shown)
            } else {
                None
            };
            let region = match shown {
                Some(shown) if masked_part => [shown.x - x0, shown.y - y0, shown.w, shown.h].map(|v| v as u32),
                _ => [0, 0, width as u32, height as u32],
            };
            // The first column and row of the quad its record holds, and how many: all, or those that show and one past
            // them on each side
            let window = |start: f64, length: f64, full: f64| {
                let first = (start - 1.).floor().max(0.);
                [first, (start + length + 1.).ceil().min(full.floor()) - first]
            };
            let [[first_x, columns], [first_y, lines]] = match shown {
                Some(shown) if long => [window(shown.x - x0, shown.w, width), window(shown.y - y0, shown.h, height)],
                _ => [[0., width], [0., height]],
            };
            // (the shader counts columns from the quad's left edge as a whole number, cut towards zero)
            let edge = |at: f64, first: f64| if first > 0. { at.trunc() + first } else { at };
            // The mask's rounded rect over the snapped quad (ImageQuad::mask_span)
            let span = q.mask_span([width, height]);
            let block = super::coverage::block_place(x0 + tx, y0 + ty);
            let mask = rounded.then(|| self.image_mask_texture(width as u32, height as u32, span, radii, region, block));
            let start = self.begin(
                [
                    visible[0] + tx,
                    visible[1] + ty,
                    visible[2] + tx,
                    visible[3] + ty,
                ],
                clip,
                6,
            );
            self.push([edge(x0 + tx, first_x), edge(y0 + ty, first_y), columns, lines]);
            self.push([area[0] + tx, area[1] + ty, area[2] + tx, area[3] + ty]);
            self.push([
                0.,
                (l0 - base) as f64,
                fraction as f64,
                (pixelated as u8 | ((rounded as u8) << 2)) as f64,
            ]);
            self.push([0.; 4]);
            self.push([tint[0], tint[1], tint[2], fade]);
            self.push([if rounded { 1. } else { 0. }, region[0] as f64 - first_x, region[1] as f64 - first_y, 0.]);
            self.push([0.; 4]);
            // The draw may be clipped, but sampling still spans the original full quad.
            let mut tap_offsets = [0.; 4];
            for (index, level, horizontal) in [
                (0, l0, true),
                (1, l0, false),
                (2, l0 + 1, true),
                (3, l0 + 1, false),
            ] {
                if index >= 2 && fraction == 0 {
                    break;
                }
                let (count, first, some, from, to, size) = if horizontal {
                    (
                        width,
                        first_x,
                        columns,
                        q.u0,
                        q.u1,
                        (asset.width >> level).max(1) as usize,
                    )
                } else {
                    (
                        height,
                        first_y,
                        lines,
                        q.v0,
                        q.v1,
                        (asset.height >> level).max(1) as usize,
                    )
                };
                tap_offsets[index] = (self.packet.texels.len() - start) as f32;
                if some < count {
                    // (one size of a moving image: not worth keeping)
                    let taps = super::sampling::taps_window(pixelated, first as usize, some as usize, from, to, size, q.wrap, count);
                    self.packet.texels.extend_from_slice(&taps);
                } else {
                    let count = count as usize;
                    let taps = self.image_cache.taps.get(
                        pixelated,
                        count,
                        from,
                        to,
                        size,
                        q.wrap,
                        0.5,
                        count as f64,
                    );
                    self.packet.texels.extend_from_slice(&taps);
                }
            }
            self.packet.texels[start + 6] = tap_offsets;
            // A Pixelated quad is drawn on its own vertices, corners in the strip's order, with the texture
            // coordinate interpolated by the rasterizer and the texel picked by the sampler (uber.vert.glsl
            // vUv): a pixel centre on a texel boundary falls as the hardware rounds it, which no formula of the
            // quad's numbers reproduced (fixtures/image-probe-pixgroup.luau, image-tile, image-probe-mag,
            // image-slice). Under a UICorner Studio's texels are not the interpolated ones: the taps stay.
            if pixelated {
                self.packet.texels[start + 2][1] =
                    (self.packet.texels.len() - start) as f32 + if rounded { 0.5 } else { 0. };
                self.packet.texels[start + 2][2] = q.wrap as u8 as f32;
                self.push([q.u0, q.v0, q.u1, q.v1]);
                self.push([x0 + tx, y0 + ty, x1 + tx, y1 + ty]);
            }
            // Straight colour and alpha, blended like Studio: round((c A + D (255 - A)) / 255), one rounding
            let mut batch = DrawBatch {
                blend: BlendMode::Image,
                ..DrawBatch::default()
            };
            batch.image_slots[0] = Some(texture);
            batch.image_slots[1] = mask;
            self.emit(ctx, start, batch);
        }
        Ok(())
    }
    pub(crate) fn rotated_image_record(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        asset: &TextureAsset,
        p: PhysicalRect,
        radii: [f64; 4],
    ) {
        let image = &node["image"];
        let fade = alpha8(1. - number(&image["transparency"], 0.)) as f64 / 255.;
        if fade <= 0. {
            return;
        }
        let raw = [p.raw.x, p.raw.y, p.raw.w, p.raw.h];
        let quads = image_quads(image, [asset.width, asset.height], raw, self.scale, {
            let scale = number(&node["scale"], 1.);
            if scale == 0. { 1. } else { scale }
        });
        let tint = color(&image["color"], [1.; 3]).map(|v| quantize(v) as f64 / 255.);
        let pixelated = image["resample"] == "Pixelated";
        // Under a UIGradient a turned image's edges are not anti-aliased, as a turned Frame's and a turned
        // CanvasGroup's are not (fixtures/image-probe-rotfit.luau Shine1 to Shine3: no pixel outside the quad)
        self.turned_quads_record(ctx, node, TurnedSource::Asset(asset), quads, tint, fade, pixelated, p, radii);
    }
    /// A turned quad of texture (IMAGE_ROTATED): an image's quads, or a CanvasGroup's texture over its rect
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn turned_quads_record(
        &mut self,
        ctx: &mut BuildContext,
        node: &Value,
        source: TurnedSource,
        quads: Vec<super::images::ImageQuad>,
        tint: [f64; 3],
        fade: f64,
        pixelated: bool,
        p: PhysicalRect,
        radii: [f64; 4],
    ) {
        if quads.is_empty() {
            return;
        }
        let m = node_transform(node, ctx.origin, self.scale);
        let quarter = !self.group_cache.fringe
            && ((m[1].abs() < 1e-6 && m[2].abs() < 1e-6) || (m[0].abs() < 1e-6 && m[3].abs() < 1e-6));
        let inv = invert(m);
        let clip = clip_rect(node, ctx.origin, self.scale);
        let c = clip.unwrap_or(NO_CLIP);
        let rounded = radii.iter().any(|v| *v > 0.);
        let premultiplied = matches!(source, TurnedSource::Layer(..));
        let gradient_node = node.get("gradient").filter(|v| v.is_object());
        // A UICorner of radius 0 takes the soft edge away too, as a turned Frame's (data/studio/turned-corners.json)
        let hard = gradient_node.is_some() || !rounded && !node["corner"].is_null();
        let flags = pixelated as u8
            | ((quarter as u8) << 1)
            | ((rounded as u8) << 2)
            | ((premultiplied as u8) << 3)
            | ((hard as u8) << 4)
            // (flag 64: the round corners' slope exact, not per 2 x 2 block: corner_blocks_enabled; 32 is a gradient's field)
            | (((rounded && !super::coverage::corner_blocks_enabled()) as u8) << 6);
        let origin_grid = ((hard || rounded) && !quarter).then(|| ctx.origin.map(|v| (v * 256.).round() as i64));
        // Which strip owns a pixel centre on a corner's mitre line (uber.frag.glsl ownedLocal): the left or right
        // edge's when it lies to the right of the line on the screen, or straight below it. From the line that
        // strip lies towards (ox, -oy) in local space, (ox, oy) the corner's outward directions
        let corner_bits = (!quarter && !rounded && !hard).then(|| {
            let side = |ox: f64, oy: f64| {
                let v = [m[0] * ox - m[2] * oy, m[1] * ox - m[3] * oy];
                v[0] > 1e-9 || (v[0].abs() <= 1e-9 && v[1] > 0.)
            };
            ((side(-1., -1.) as u32) << 4
                | (side(1., -1.) as u32) << 5
                | (side(1., 1.) as u32) << 6
                | (side(-1., 1.) as u32) << 7) as f32
        });
        let clamped_radii = radii.map(|r| r.max(0.));
        let mut resolved = None;
        // A client draws each part of a turned image (a 9-slice's nine) as a turned quad of its own, with its own
        // corners on the 1/256 px grid and its own anti-aliasing strip, in row order: the strips overlap the parts
        // beside them and stick out past the image's edge at every seam (fixtures/image-probe-turnslice.luau: the
        // gamepad highlight turned 20 degrees, 931 -> 0 px at 1.5x; the parts drawn last to first leave 40). A
        // quarter turn has no strip
        let chunk_size = if !quarter && quads.len() > 1 { 1 } else { quads.len() };
        for group in quads.chunks(chunk_size) {
            let mut bounds = [
                f64::INFINITY,
                f64::INFINITY,
                f64::NEG_INFINITY,
                f64::NEG_INFINITY,
            ];
            for q in group {
                bounds[0] = bounds[0].min(q.x0);
                bounds[1] = bounds[1].min(q.y0);
                bounds[2] = bounds[2].max(q.x1);
                bounds[3] = bounds[3].max(q.y1);
            }
            if bounds[2] <= bounds[0] || bounds[3] <= bounds[1] {
                continue;
            }
            let rect = Rect::new(
                bounds[0],
                bounds[1],
                bounds[2] - bounds[0],
                bounds[3] - bounds[1],
            );
            let screen = transformed_extent(m, rect);
            let raster = transformed_bounds(m, rect, 2.);
            // Reject only disjoint record bounds; edge coverage has the canonical two-pixel pad.
            if raster[2] <= c[0].max(0.)
                || raster[0] >= c[2].min(ctx.width as f64)
                || raster[3] <= c[1].max(0.)
                || raster[1] >= c[3].min(ctx.height as f64)
            {
                continue;
            }
            // Under a UIGradient the record is only the part that shows when it is larger than the target or than a texture can
            // be: the gradient's field below is a texture of its size, made anew at every angle. (Whole pixels; the record's
            // values are all counted from its corner)
            let raster = {
                let whole = Rect::new(raster[0], raster[1], raster[2] - raster[0], raster[3] - raster[1]);
                let large = over_texture_limit(whole) || whole.w * whole.h > ctx.width as f64 * ctx.height as f64;
                if gradient_node.is_some() && large {
                    let shown = visible_part(ctx, whole, [0.; 2], clip);
                    if shown.w <= 0. || shown.h <= 0. {
                        continue;
                    }
                    [shown.x, shown.y, shown.x + shown.w, shown.y + shown.h]
                } else {
                    raster
                }
            };
            // (image slot, the batch's layer, texels, levels)
            let (slot, texture, layer, size, levels) = match resolved {
                Some(r) => r,
                None => {
                    let r = match source {
                        TurnedSource::Asset(asset) => {
                            let Some((texture, levels)) = self.image_source_texture(asset) else {
                                return;
                            };
                            (0., Some(texture), None, [asset.width as f64, asset.height as f64], levels)
                        }
                        TurnedSource::Layer(layer, size) => (8., None, Some(layer), size.map(f64::from), 1),
                    };
                    resolved = Some(r);
                    r
                }
            };
            let (maps, diagonal) = if quarter {
                ([inv, inv], [0., 0., 1.])
            } else {
                snapped_quad_maps(m, bounds, ctx.origin, [raster[0], raster[1]])
            };
            let start = self.begin(raster, clip, 7);
            for v in local_texels(maps[0], [raster[0], raster[1]], [0., 0.]) {
                self.push(v)
            }
            self.push(bounds);
            self.push(screen);
            self.push([slot, group.len() as f64, flags as f64, levels as f64]);
            self.push([tint[0], tint[1], tint[2], fade]);
            self.push(clamped_radii);
            // A CanvasGroup's UIGradient is the gradient's field at each pixel's own place in the group's axes
            // (gradients.rs GradientMesh::at), a texture over the record's pixels in image slot 1: flag 32
            let field = gradient_node.map(|g| {
                let (w, h) = ((raster[2] - raster[0]).max(1.) as u32, (raster[3] - raster[1]).max(1.) as u32);
                let mesh = super::gradients::gradient_mesh(g, [p.raw.x, p.raw.y, p.raw.w, p.raw.h], [255.; 3], 255., bounds);
                let key = format!(
                    "gradient-turned:{w}:{h}:{:?}:{:?}:{:?}",
                    inv.map(f64::to_bits),
                    [raster[0].to_bits(), raster[1].to_bits()],
                    mesh.bits()
                );
                self.group_texture(key, w, h, super::packet::TextureFormat::Rgba32Float, || {
                    let mut bytes = Vec::with_capacity(w as usize * h as usize * 16);
                    for j in 0..h {
                        for i in 0..w {
                            let local = apply(inv, raster[0] + i as f64 + 0.5, raster[1] + j as f64 + 0.5);
                            for v in mesh.at(local) {
                                bytes.extend_from_slice(&((v / 255.) as f32).to_le_bytes());
                            }
                        }
                    }
                    bytes
                })
            });
            if field.is_some() {
                self.packet.texels[start + 7][2] += 32.;
            }
            self.push([0.; 4]);
            // The second triangle's map and the diagonal between the two (geometry.rs snapped_quad_maps); a
            // quarter turn keeps the one exact map
            for v in local_texels(maps[1], [raster[0], raster[1]], [0., 0.]) {
                self.push(v)
            }
            self.push([diagonal[0], diagonal[1], diagonal[2], 0.]);
            debug_assert_eq!(self.packet.texels.len() - start, 14);
            // A hard quad (flag 16) is the pixels whose centres are in it by the edge functions on its grid corners
            // (geometry.rs grid_quad), in texels 6 and 9 (which only a quarter turn and a UICorner read), in 1/256 px
            // of the target, as the fragment stage's pixel coordinate counts
            // A rounded one's corners go after the strips
            let corners = origin_grid.map(|o| {
                let q = grid_quad(m, Rect::new(bounds[0], bounds[1], bounds[2] - bounds[0], bounds[3] - bounds[1]), ctx.origin);
                let rel = q.map(|c| [0, 1].map(|k| c[k].saturating_sub(o[k])));
                // The shader's integer edge function holds 20 bits a difference: flag 128 of a larger quad has it take the
                // pixels by their place in the quad
                if rel.iter().any(|c| (0..2).any(|k| c[k].unsigned_abs() >= 4_000_000 || c[k].abs_diff(rel[0][k]) >= 500_000)) {
                    self.packet.texels[start + 7][2] += 128.;
                }
                let rel = rel.map(|c| c.map(|v| v as f32));
                [[rel[0][0], rel[0][1], rel[1][0], rel[1][1]], [rel[2][0], rel[2][1], rel[3][0], rel[3][1]]]
            });
            if let Some(corners) = corners.filter(|_| !rounded) {
                self.packet.texels[start + 6] = corners[0];
                self.packet.texels[start + 9] = corners[1];
            }
            // The strips' levels, quantized: (top, right) then (bottom, left), each edge's first and second triangle
            // (images.rs strip_lod; uber.frag.glsl fringeLod picks one), from the first quad's texels (a record with a strip
            // holds one quad)
            let density = [
                size[0] * (group[0].u1 - group[0].u0).abs() / (group[0].x1 - group[0].x0),
                size[1] * (group[0].v1 - group[0].v0).abs() / (group[0].y1 - group[0].y0),
            ];
            let strip = |edge: usize, first: bool| {
                super::sampling::quantized_lod(super::images::strip_lod(edge, first, bounds, density, inv))
            };
            let strips = [
                [strip(0, true), strip(0, false), strip(1, true), strip(1, false)],
                [strip(2, true), strip(2, false), strip(3, true), strip(3, false)],
            ];
            let count = group.len();
            for q in group {
                let su = size[0] * (q.u1 - q.u0) / (q.x1 - q.x0);
                let sv = size[1] * (q.v1 - q.v0) / (q.y1 - q.y0);
                let rho = super::sampling::turned_footprint_length(
                    [inv[0] * su, inv[1] * sv],
                    [inv[2] * su, inv[3] * sv],
                );
                self.push([q.x0, q.y0, q.x1, q.y1]);
                self.push([q.u0, q.v0, q.u1, q.v1]);
                self.push([super::sampling::quantized_lod(rho.log2()), q.wrap as u8 as f64, q.unrounded as u8 as f64, 0.]);
            }
            debug_assert_eq!(self.packet.texels.len() - start, 14 + 3 * count);
            self.push(strips[0]);
            self.push(strips[1]);
            if let Some(corners) = corners.filter(|_| rounded) {
                self.packet.texels.extend(corners);
            }
            if let Some(bits) = corner_bits {
                self.packet.texels[start + 13][3] = bits;
            }
            let mut batch = DrawBatch {
                blend: BlendMode::Image,
                layer,
                ..DrawBatch::default()
            };
            batch.image_slots[0] = texture;
            batch.image_slots[1] = field;
            self.emit(ctx, start, batch);
        }
    }
}

/// The texture of a turned quad: an image asset, or a CanvasGroup's render target and its size in texels
#[derive(Clone, Copy)]
pub(crate) enum TurnedSource<'a> {
    Asset(&'a TextureAsset),
    Layer(TextureId, [u32; 2]),
}

#[cfg(test)]
mod tests {
    use super::*;
    /// An image far larger than the screen, sides past every texture, is drawn from what shows of it: few taps, no large mask,
    /// and the same shader inputs a pixel as the whole image's record gives
    #[test]
    fn an_image_far_larger_than_the_screen_records_what_shows_of_it() {
        let asset = TextureAsset {
            id: AssetId("huge-fixture".into()),
            width: 64,
            height: 32,
            rgba: vec![255; 64 * 32 * 4].into(),
            coverage: false,
        };
        for pixelated in [false, true] {
            for radii in [[0.; 4], [40., 0., 12., 300.]] {
                for (x, y, w, h) in [(-21300., -650., 43426., 1390.), (-3., 10., 5000., 400.), (-9000., -9000., 18000., 18000.), (-30., -20000., 60., 40000.)] {
                    let rect = Rect::new(x, y, w, h);
                    let mut draw = DrawPreparer::new();
                    draw.cull_records = false;
                    draw.packet.texels = byte_float_texels();
                    let mut ctx = BuildContext::new(FRAME_TARGET, 300, 200, [0.; 2]);
                    let node = serde_json::json!({
                        "image": {"scaleType": "Stretch", "color": [1, 1, 1], "resample": if pixelated { "Pixelated" } else { "Default" }},
                        "clip": [20, 10, 260, 170]
                    });
                    let before = draw.packet.texels.len();
                    draw.snapped_image_records(&mut ctx, &node, &asset, PhysicalRect { rect, raw: rect, snapped: true }, radii).unwrap();
                    let texels = &draw.packet.texels[before..];
                    assert!(!ctx.batches.is_empty(), "drawn");
                    assert!(texels.len() < 1400, "{} texels for {w}x{h}", texels.len());
                    assert!(draw.gpu_image_cache.masks.keys().all(|key| key.region[2] <= 300 && key.region[3] <= 200), "its mask is what shows");
                    // Every pixel the clip leaves reads the taps and the mask place the whole quad's record would
                    let lod = (64. / w).max(32. / h).log2();
                    let levels = super::super::sampling::asset_levels(&asset).len();
                    let (l0, fraction) = if pixelated { (pixelated_level(levels, lod), 0) } else { mip_levels(levels, lod) };
                    let (quad, taps, corner) = (texels[3], texels[6], texels[8]);
                    for (axis, from, size, count, at) in [(0, 20., 64usize, w, x), (1, 10., 32, h, y)] {
                        for (pair, level) in [(0, l0), (2, l0 + 1)] {
                            if pair == 2 && fraction == 0 {
                                break;
                            }
                            let whole = super::super::sampling::taps(pixelated, count as usize, 0., 1., (size >> level).max(1), false, 0.5, count);
                            let to: f64 = if axis == 0 { 280. } else { 180. };
                            for pixel in from as i64..(to as i64).min((at + count) as i64) {
                                let own = pixel - at.trunc() as i64;
                                let here = pixel - quad[axis].trunc() as i64;
                                if own < 0 || own >= count as i64 {
                                    continue;
                                }
                                let tap = texels[(taps[pair + axis] as i64 + here) as usize];
                                assert_eq!(tap, whole[own as usize], "{w}x{h} axis {axis} level {level} pixel {pixel}");
                                if radii != [0.; 4] {
                                    let region = draw.gpu_image_cache.masks.keys().next().unwrap().region;
                                    assert_eq!(here - corner[1 + axis] as i64, own - region[axis] as i64, "the mask's place");
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// An image whose place is not a number is left out, said once, and allocates nothing
    #[test]
    fn an_image_without_a_place_is_left_out() {
        let asset = TextureAsset { id: AssetId("nowhere".into()), width: 1, height: 1, rgba: vec![255; 4].into(), coverage: false };
        let mut draw = DrawPreparer::new();
        draw.packet.texels = byte_float_texels();
        let mut ctx = BuildContext::new(FRAME_TARGET, 64, 64, [0.; 2]);
        let node = serde_json::json!({"id": 7, "image": {"uri": "rbxassetid://1", "scaleType": "Stretch", "color": [1, 1, 1]}});
        for rect in [Rect::new(0., 0., f64::INFINITY, 10.), Rect::new(f64::NAN, 0., 10., 10.)] {
            let error = draw.snapped_image_records(&mut ctx, &node, &asset, PhysicalRect { rect, raw: rect, snapped: true }, [0.; 4]).unwrap_err();
            draw.image_left_out(&node, &error);
        }
        assert_eq!(draw.images_left_out.len(), 1);
        assert!(draw.packet.textures.is_empty() && ctx.batches.is_empty() && draw.packet.texels.len() == 64);
    }

    /// The source image of a golden record case, from image-math.json
    fn golden_asset(c: &Value, source: &Value, id: String) -> TextureAsset {
        let src = &source["cases"][c["sourceCase"].as_u64().unwrap() as usize];
        TextureAsset {
            id: AssetId(id),
            width: src["width"].as_u64().unwrap() as u32,
            height: src["height"].as_u64().unwrap() as u32,
            rgba: src["data"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap() as u8).collect::<Vec<_>>().into(),
            coverage: false,
        }
    }
    /// A golden case's recorded texels, and a preparer's own after the byte table, as bits
    fn golden_texels(c: &Value) -> Vec<[u32; 4]> {
        c["texelBits"].as_array().unwrap().iter().map(|v| std::array::from_fn(|k| v[k].as_u64().unwrap() as u32)).collect()
    }
    fn record_texels(draw: &DrawPreparer) -> Vec<[u32; 4]> {
        draw.packet.texels[64..].iter().map(|v| v.map(f32::to_bits)).collect()
    }
    /// The file R_INTERFACE_RECORD_GOLDEN_FIELDS names, to append to
    fn golden_list() -> Option<std::fs::File> {
        let out = std::env::var_os("R_INTERFACE_RECORD_GOLDEN_FIELDS")?;
        Some(std::fs::OpenOptions::new().create(true).append(true).open(out).expect("the list"))
    }

    fn snapped_fixture(c: &Value, source: &Value) -> (DrawPreparer, BuildContext) {
        let asset = golden_asset(c, source, "snapped-fixture".into());
        let mut draw = DrawPreparer::new();
        draw.scale = c["scale"].as_f64().unwrap();
        draw.frame = 1;
        // Golden records include ones their clip hides
        draw.cull_records = false;
        draw.packet.width = 64;
        draw.packet.height = 64;
        draw.packet.texels = byte_float_texels();
        let m = values::<6>(&c["matrix"]);
        let mut ctx = BuildContext::new(FRAME_TARGET, 64, 64, [-m[4], -m[5]]);
        let mut node = c["node"].clone();
        if c["clip"].is_array() {
            let clip = values::<4>(&c["clip"]);
            node["clip"] = serde_json::json!([
                (clip[0] - m[4]) / draw.scale,
                (clip[1] - m[5]) / draw.scale,
                (clip[2] - clip[0]) / draw.scale,
                (clip[3] - clip[1]) / draw.scale,
            ]);
        }
        let r = &c["rect"];
        let raw = values::<4>(&r["raw"]);
        draw.snapped_image_records(
            &mut ctx,
            &node,
            &asset,
            PhysicalRect {
                rect: Rect::new(
                    r["x"].as_f64().unwrap(),
                    r["y"].as_f64().unwrap(),
                    r["w"].as_f64().unwrap(),
                    r["h"].as_f64().unwrap(),
                ),
                raw: Rect::new(raw[0], raw[1], raw[2], raw[3]),
                snapped: true,
            },
            values(&c["radius"]),
        )
        .unwrap();
        (draw, ctx)
    }

    #[test]
    fn exact_browser_snapped_image_records_and_masks() {
        let source: Value =
            serde_json::from_str(include_str!("../../tests/goldens/image-math.json")).unwrap();
        let gold: Value = serde_json::from_str(include_str!(
            "../../tests/goldens/snapped-image-records.json"
        ))
        .unwrap();
        for (index, c) in gold["cases"].as_array().unwrap().iter().enumerate() {
            let (draw, ctx) = snapped_fixture(c, &source);
            let (expected, actual) = (golden_texels(c), record_texels(&draw));
            // R_INTERFACE_RECORD_GOLDEN_FIELDS, as for the turned records below
            if let Some(mut file) = golden_list() {
                use std::io::Write;
                writeln!(file, "s{index} {}", serde_json::to_string(&actual).unwrap()).unwrap();
                let starts: Vec<u32> = ctx
                    .batches
                    .iter()
                    .flat_map(|b| b.record_offsets.iter().map(|offset| *offset as u32 - 64))
                    .collect();
                writeln!(file, "i{index} {}", serde_json::to_string(&starts).unwrap()).unwrap();
                continue;
            }
            assert_eq!(actual, expected, "snapped record case {index}");
            let instances: Vec<_> = ctx
                .batches
                .iter()
                .flat_map(|b| b.record_offsets.iter().map(move |offset| (offset, b)))
                .collect();
            assert_eq!(instances.len(), c["instances"].as_array().unwrap().len());
            for ((offset, batch), expected) in
                instances.iter().zip(c["instances"].as_array().unwrap())
            {
                assert_eq!(**offset as u64 - 64, expected["start"].as_u64().unwrap());
                assert_eq!(batch.blend, BlendMode::Image);
                if let Some(mask_index) = expected["images"].as_array().unwrap().get(1) {
                    let mask = &c["masks"][mask_index["texture"].as_u64().unwrap() as usize];
                    let upload = draw
                        .packet
                        .textures
                        .iter()
                        .find(|u| Some(u.id) == batch.image_slots[1])
                        .unwrap();
                    assert_eq!(upload.format, TextureFormat::R32Float);
                    let level = &upload.levels[0];
                    assert_eq!(
                        [level.width, level.height],
                        [
                            mask["width"].as_u64().unwrap() as u32,
                            mask["height"].as_u64().unwrap() as u32
                        ]
                    );
                    assert_eq!(level.bytes.len(), level.width as usize * level.height as usize * 4, "mask case {index}");
                }
            }
        }
    }

    #[test]
    fn native_snapped_image_pixels_match_canonical_canvas() -> anyhow::Result<()> {
        let _slot = crate::test_gpu::slot();
        let source: Value =
            serde_json::from_str(include_str!("../../tests/goldens/image-math.json"))?;
        let gold: Value = serde_json::from_str(include_str!(
            "../../tests/goldens/snapped-image-records.json"
        ))?;
        let mut gpu = pollster::block_on(super::super::gpu::GpuRenderer::headless())?;
        // Local only: the hashes hold this machine's answers at texel-boundary ties, which another GPU or a
        // software rasterizer may round the other way (hardware_sampled_quads_submit_the_measured_geometry checks
        // the rest everywhere)
        let hardware = gpu.adapter_info().is_some_and(|info| {
            matches!(info.device_type, wgpu::DeviceType::DiscreteGpu | wgpu::DeviceType::IntegratedGpu)
        });
        if !hardware && std::env::var_os("R_INTERFACE_RECORD_GOLDEN_FIELDS").is_none() {
            eprintln!("skipped: the snapped-image pixel hashes need a hardware GPU (they record its rasterizer's ties)");
            return Ok(());
        }
        for (index, c) in gold["cases"].as_array().unwrap().iter().enumerate() {
            // Each fixture is a fresh CPU owner; reset GPU IDs so revisions cannot alias.
            gpu.reset_scene_resources();
            let (mut draw, ctx) = snapped_fixture(c, &source);
            draw.finish_pass(ctx);
            gpu.render(&draw.packet)?;
            // Eleven Pixelated cases have a pixel centre on a texel boundary, where the rasterizer picks the
            // texel: their hashes are this GPU's (notes/gpu.md, "The one hardware-sampled path")
            let pixels = hash(&gpu.readback_rgba()?);
            if let Some(mut file) = golden_list() {
                use std::io::Write;
                writeln!(file, "p{index} \"{pixels}\"").unwrap();
                continue;
            }
            // (a rounded image's pixels have no recorded hash)
            if let Some(recorded) = c["pixelHash"].as_str() {
                assert_eq!(pixels, recorded, "snapped GPU pixels {index}");
            }
        }
        Ok(())
    }

    /// Runs all 300 hashed snapped-image pixel goldens through `CpuRenderer` without needing a
    /// hardware GPU. All 225 non-Pixelated cases, all 49 non-tie Pixelated cases, and 16 of the 26
    /// boundary-tie Pixelated cases (calibrated 20-bit fractional wrap, including case 312) match
    /// the recorded hashes byte-for-byte. Only the 10 explicit hardware-IPA exact-boundary tie cases
    /// (subset of the 11 GPU-rasterizer tie cases documented in `notes/images.md` where even WARP or
    /// another GPU picks the opposite adjacent texel) may differ at tie pixels, and every non-tie
    /// pixel in those 10 cases still matches the record's tap tables.
    #[cfg(feature = "native")]
    #[test]
    fn cpu_snapped_image_pixels_match_canonical_canvas() -> anyhow::Result<()> {
        const HARDWARE_IPA_TIE_CASES: [usize; 10] = [40, 64, 112, 184, 200, 224, 280, 440, 472, 592];
        let source: Value =
            serde_json::from_str(include_str!("../../tests/goldens/image-math.json"))?;
        let gold: Value = serde_json::from_str(include_str!(
            "../../tests/goldens/snapped-image-records.json"
        ))?;
        let mut cpu = super::super::cpu::CpuRenderer::new(None);
        let (mut exact_nontie, mut exact_tie, mut ipa_tie_checked) = (0usize, 0usize, 0usize);
        for (index, c) in gold["cases"].as_array().unwrap().iter().enumerate() {
            let Some(recorded) = c["pixelHash"].as_str() else {
                continue;
            };
            cpu.reset_scene_resources();
            let (mut draw, ctx) = snapped_fixture(c, &source);
            let src = &source["cases"][c["sourceCase"].as_u64().unwrap() as usize];
            let tex_wh = [src["width"].as_i64().unwrap(), src["height"].as_i64().unwrap()];
            // Classify onscreen pixels lying within 1/1000 texel of a hardware nearest-sampler boundary
            let mut tie_pixels = vec![false; 64 * 64];
            let mut has_tie = false;
            for batch in &ctx.batches {
                for &offset in &batch.record_offsets {
                    let start = offset as usize;
                    let head = draw.packet.texels[start + 2];
                    if head[0] != 6.0 || head[1] <= 0.0 {
                        continue;
                    }
                    let at = start + head[1] as usize;
                    let uv = draw.packet.texels[at].map(f64::from);
                    let quad = draw.packet.texels[at + 1].map(f64::from);
                    let level = draw.packet.texels[start + 5][1] as i64;
                    let tw = (tex_wh[0] >> level).max(1) as f64;
                    let th = (tex_wh[1] >> level).max(1) as f64;
                    for py in (quad[1].floor() as i64).max(0)..(quad[3].ceil() as i64).min(64) {
                        let fy = py as f64 + 0.5;
                        if fy < quad[1] || fy >= quad[3] {
                            continue;
                        }
                        for px in (quad[0].floor() as i64).max(0)..(quad[2].ceil() as i64).min(64) {
                            let fx = px as f64 + 0.5;
                            if fx < quad[0] || fx >= quad[2] {
                                continue;
                            }
                            let u = uv[0] + ((fx - quad[0]) / (quad[2] - quad[0])) * (uv[2] - uv[0]);
                            let v = uv[1] + ((fy - quad[1]) / (quad[3] - quad[1])) * (uv[3] - uv[1]);
                            if (u * tw - (u * tw).round()).abs() < 1e-3 || (v * th - (v * th).round()).abs() < 1e-3 {
                                tie_pixels[(py * 64 + px) as usize] = true;
                                has_tie = true;
                            }
                        }
                    }
                }
            }
            draw.finish_pass(ctx);
            cpu.render(&draw.packet)?;
            let rgba = cpu.readback_rgba()?;
            let pixels = hash(&rgba);
            if !HARDWARE_IPA_TIE_CASES.contains(&index) {
                assert_eq!(pixels, recorded, "snapped CPU pixels {index}");
                if has_tie {
                    exact_tie += 1;
                } else {
                    exact_nontie += 1;
                }
            } else {
                assert!(has_tie, "case {index} listed as hardware IPA tie must have a boundary tie");
                ipa_tie_checked += 1;
                // Every non-tie pixel must match the tap-table path (head[1] = 0)
                let mut taps_packet = draw.packet.clone();
                for pass in &taps_packet.passes {
                    for batch in &pass.batches {
                        for &offset in &batch.record_offsets {
                            let start = offset as usize;
                            if taps_packet.texels[start + 2][0] == 6.0 {
                                taps_packet.texels[start + 2][1] = 0.0;
                            }
                        }
                    }
                }
                let mut tap_cpu = super::super::cpu::CpuRenderer::new(None);
                tap_cpu.render(&taps_packet)?;
                let tap_rgba = tap_cpu.readback_rgba()?;
                for (px_idx, is_tie) in tie_pixels.iter().enumerate() {
                    if !is_tie {
                        assert_eq!(
                            &rgba[px_idx * 4..px_idx * 4 + 4],
                            &tap_rgba[px_idx * 4..px_idx * 4 + 4],
                            "snapped CPU non-tie pixel mismatch in case {index} at ({}, {})",
                            px_idx % 64,
                            px_idx / 64
                        );
                    }
                }
            }
        }
        assert_eq!(exact_nontie, 274, "all 225 non-Pixelated + 49 non-tie Pixelated cases");
        assert_eq!(exact_tie, 16, "all 16 calibrated 20-bit fractional-wrap boundary cases");
        assert_eq!(ipa_tie_checked, HARDWARE_IPA_TIE_CASES.len());
        Ok(())
    }

    /// The vertex stage of a hardware-sampled Pixelated quad (uber.vert.glsl, the corners buffer in gpu.rs) on the
    /// CPU: the strip's four vertices as (screen position, texture coordinate), in the strip's order. A rounded
    /// image's corners are turned a quarter, which moves the shared diagonal to top left - bottom right.
    fn hardware_strip(texels: &[[f32; 4]], start: usize) -> Option<[([f64; 2], [f64; 2]); 4]> {
        let head = texels[start + 2];
        if head[0] != 6. || head[1] <= 0. {
            return None;
        }
        let at = start + head[1] as usize;
        let (uv, quad) = (texels[at].map(f64::from), texels[at + 1].map(f64::from));
        Some([[0., 0.], [0., 1.], [1., 0.], [1., 1.]].map(|a: [f64; 2]| {
            let c = if head[1].fract() > 0.25 { [1. - a[1], a[0]] } else { a };
            (
                [if c[0] > 0.5 { quad[2] } else { quad[0] }, if c[1] > 0.5 { quad[3] } else { quad[1] }],
                [if c[0] > 0.5 { uv[2] } else { uv[0] }, if c[1] > 0.5 { uv[3] } else { uv[1] }],
            )
        }))
    }

    /// Checkable without a GPU: what a hardware-sampled Pixelated quad submits. The vertex stage source still
    /// turns a rounded quad's corners as hardware_strip does; the strip's triangles share the measured diagonal;
    /// the sampler is nearest with repeat addressing; and at every pixel centre that is not within 1/1000 texel
    /// of a texel boundary the interpolated coordinate picks the texel of the record's tap tables. Only the ties
    /// are the rasterizer's (native_snapped_image_pixels_match_canonical_canvas checks those on a hardware GPU).
    #[test]
    fn hardware_sampled_quads_submit_the_measured_geometry() {
        let vert = include_str!("shaders/uber.vert.glsl");
        assert!(vert.contains("corner = vec2(1.0 - aCorner.y, aCorner.x);"));
        let sampler = super::super::gpu::image_point_sampler();
        assert_eq!([sampler.address_mode_u, sampler.address_mode_v], [wgpu::AddressMode::Repeat; 2]);
        assert_eq!([sampler.mag_filter, sampler.min_filter], [wgpu::FilterMode::Nearest; 2]);
        let source: Value =
            serde_json::from_str(include_str!("../../tests/goldens/image-math.json")).unwrap();
        let gold: Value = serde_json::from_str(include_str!(
            "../../tests/goldens/snapped-image-records.json"
        ))
        .unwrap();
        let (mut quads, mut checked, mut ties) = (0, 0, 0);
        for (index, c) in gold["cases"].as_array().unwrap().iter().enumerate() {
            let (draw, ctx) = snapped_fixture(c, &source);
            let texels = &draw.packet.texels;
            let size = {
                let src = &source["cases"][c["sourceCase"].as_u64().unwrap() as usize];
                [src["width"].as_f64().unwrap(), src["height"].as_f64().unwrap()]
            };
            for batch in &ctx.batches {
                for &offset in &batch.record_offsets {
                    let start = offset as usize;
                    let Some(strip) = hardware_strip(texels, start) else { continue };
                    quads += 1;
                    let rounded = texels[start + 2][1].fract() > 0.25;
                    let (x0, y0) = (strip[0].0[0].min(strip[3].0[0]), strip[0].0[1].min(strip[3].0[1]));
                    let (x1, y1) = (strip[0].0[0].max(strip[3].0[0]), strip[0].0[1].max(strip[3].0[1]));
                    // The diagonal the two triangles (0, 1, 2) and (1, 2, 3) share
                    let shared = (strip[1].0, strip[2].0);
                    let expected = if rounded { ([x0, y0], [x1, y1]) } else { ([x0, y1], [x1, y0]) };
                    assert_eq!(shared, expected, "case {index}");
                    let level = texels[start + 5][1] as i64;
                    let tex = [((size[0] as i64) >> level).max(1) as f64, ((size[1] as i64) >> level).max(1) as f64];
                    let taps = texels[start + 6];
                    let quad = texels[start + 3];
                    for py in (y0.floor() as i64)..(y1.ceil() as i64) {
                        for px in (x0.floor() as i64)..(x1.ceil() as i64) {
                            let p = [px as f64 + 0.5, py as f64 + 0.5];
                            if p[0] < x0 || p[0] >= x1 || p[1] < y0 || p[1] >= y1 {
                                continue;
                            }
                            // Interpolate over the triangle that holds the centre, as the rasterizer does
                            let bary = |t: [usize; 3]| {
                                let [v0, v1, v2] = t.map(|i| strip[i].0);
                                let d = (v1[0] - v0[0]) * (v2[1] - v0[1]) - (v2[0] - v0[0]) * (v1[1] - v0[1]);
                                let l1 = ((p[0] - v0[0]) * (v2[1] - v0[1]) - (v2[0] - v0[0]) * (p[1] - v0[1])) / d;
                                let l2 = ((v1[0] - v0[0]) * (p[1] - v0[1]) - (p[0] - v0[0]) * (v1[1] - v0[1])) / d;
                                (1. - l1 - l2, l1, l2, t)
                            };
                            let (w0, w1, w2, t) = [bary([0, 1, 2]), bary([1, 2, 3])]
                                .into_iter()
                                .find(|b| b.0 >= -1e-9 && b.1 >= -1e-9 && b.2 >= -1e-9)
                                .unwrap();
                            let uv: [f64; 2] =
                                std::array::from_fn(|k| w0 * strip[t[0]].1[k] + w1 * strip[t[1]].1[k] + w2 * strip[t[2]].1[k]);
                            let at = [uv[0] * tex[0], uv[1] * tex[1]];
                            if at.iter().any(|v| (v - v.round()).abs() < 1e-3) {
                                ties += 1;
                                continue;
                            }
                            let ij = [(px - quad[0] as i64) as usize, (py - quad[1] as i64) as usize];
                            let tx = texels[start + taps[0] as usize + ij[0]][0] as i64;
                            let ty = texels[start + taps[1] as usize + ij[1]][0] as i64;
                            // A tile wraps; any other quad clamps to its texture (the shader's clamp before the sampler)
                            let wrap = texels[start + 2][2] > 0.5;
                            let pick = |v: f64, n: f64| if wrap { v.floor().rem_euclid(n) as i64 } else { v.floor().clamp(0., n - 1.) as i64 };
                            let picked = [pick(at[0], tex[0]), pick(at[1], tex[1])];
                            assert_eq!(picked, [tx, ty], "case {index} pixel ({px}, {py})");
                            checked += 1;
                        }
                    }
                }
            }
        }
        assert!(quads > 50 && checked > 1000 && ties > 0, "{quads} quads, {checked} pixels, {ties} ties");
    }

    #[test]
    fn mask_cache_lifetime_is_validated_for_retained_records() {
        let mut draw = DrawPreparer::new();
        draw.frame = 1;
        let first = draw.image_mask_texture(4, 5, [4., 5.], [2.; 4], [0, 0, 4, 5], None);
        assert_eq!(first, draw.image_mask_texture(4, 5, [4., 5.], [2.; 4], [0, 0, 4, 5], None));
        assert_eq!(draw.packet.textures.len(), 1);
        assert!(draw.gpu_image_cache.touch(first, 2));
        let mut masks = Vec::new();
        for index in 0..512 {
            masks.push(draw.image_mask_texture(4, 5, [4., 5.], [index as f64 / 1000.; 4], [0, 0, 4, 5], None));
        }
        assert_eq!(draw.gpu_image_cache.mask_bytes, 513 * 4 * 5 * 4);
        // Eviction preserves a retained node's current-frame reference.
        let evicted = draw.gpu_image_cache.evict(2);
        assert_eq!(evicted.len(), 1);
        assert_ne!(evicted[0], first);
        assert!(!draw.gpu_image_cache.touch(evicted[0], 3));
        assert_eq!(draw.gpu_image_cache.mask_bytes, 512 * 4 * 5 * 4);
        draw.frame = 3;
        let index = masks.iter().position(|id| *id == evicted[0]).unwrap();
        let second = draw.image_mask_texture(4, 5, [4., 5.], [index as f64 / 1000.; 4], [0, 0, 4, 5], None);
        assert_ne!(evicted[0], second);
        draw.reset_resources();
        assert!(draw.retired.contains(&first));
        assert!(draw.retired.contains(&second));
        assert!(!draw.gpu_image_cache.touch(second, 4));
    }
    /// The corner mask of a rounded image (the R32Float upload of one record): a Fit image's mask is its unsnapped
    /// quad's rounded rect stretched over the snapped quad, a Stretch image's its snapped quad's
    #[test]
    fn a_fit_images_corner_mask_is_its_unsnapped_quads() {
        let mask = |scale_type: &str, rect: [f64; 4], texture: [u32; 2], radius: f64| {
            let asset = TextureAsset {
                id: AssetId("white".into()),
                width: texture[0],
                height: texture[1],
                rgba: vec![255; (texture[0] * texture[1] * 4) as usize].into(),
                coverage: false,
            };
            let mut draw = DrawPreparer::new();
            draw.scale = 1.5;
            draw.frame = 1;
            let mut ctx = BuildContext::new(FRAME_TARGET, 1600, 1000, [0., 0.]);
            let node = serde_json::json!({"id":1,"rect":rect,"image":{"uri":"white","scaleType":scale_type}});
            draw.snapped_image_records(&mut ctx, &node, &asset, physical_rect(&node, 1.5), [radius; 4]).unwrap();
            let upload = draw.packet.textures.iter().find(|t| t.format == TextureFormat::R32Float).expect("a mask");
            let level = &upload.levels[0];
            let values: Vec<f32> = bytemuck::cast_slice(&level.bytes).to_vec();
            (level.width as usize, values)
        };
        let (width, fit) = mask("Fit", [10., 280., 150., 150.], [541, 261], 36.);
        assert_eq!(width, 225);
        assert_eq!(fit, super::super::images::quad_corner_mask(225, 109, [225., 261. * 225. / 541.], [36.; 4], Some([1, 0])));
        // A Stretch image of 181.5 x 181.5 px (snapped 182 x 181) keeps its snapped quad's mask
        let (width, stretch) = mask("Stretch", [830., 11., 121., 121.], [8, 8], 90.75);
        assert_eq!(width, 182);
        let snapped = super::super::images::quad_corner_mask(182, 181, [182., 181.], [90.75; 4], Some([1, 1]));
        assert_eq!(stretch, snapped);
    }
    /// A rounded image quad wider than a texture can be (a 9255 x 5 px bar under a UICorner) keeps the corner mask
    /// of the part that shows, which the record reads at its offset; one that fits keeps the whole quad's
    #[test]
    fn a_rounded_image_wider_than_a_texture_keeps_the_mask_of_the_part_that_shows() {
        let asset = TextureAsset { id: AssetId("bar".into()), width: 2, height: 2, rgba: vec![255; 16].into(), coverage: false };
        let record = |w: u32| {
            let mut draw = DrawPreparer::new();
            draw.scale = 1.;
            draw.frame = 1;
            let mut ctx = BuildContext::new(FRAME_TARGET, 400, 200, [0., 0.]);
            let node = serde_json::json!({"id":1,"rect":[-200,100,w,5],"image":{"uri":"bar","scaleType":"Stretch"}});
            draw.snapped_image_records(&mut ctx, &node, &asset, physical_rect(&node, 1.), [2.5; 4]).unwrap();
            let masks: Vec<(u32, u32)> = draw
                .packet
                .textures
                .iter()
                .filter(|t| t.format == TextureFormat::R32Float)
                .map(|t| (t.levels[0].width, t.levels[0].height))
                .collect();
            // The record's quad (its left and top, as recorded) and corner texel (mask slot, the mask's x and y in that
            // quad, 0): where on the screen the mask's first pixel is
            let start = draw.packet.texels.iter().position(|t| *t == [6., 0., 0., 0.]).expect("an IMAGE record") - 2;
            let (quad, corner) = (draw.packet.texels[start + 3], draw.packet.texels[start + 8]);
            (masks, corner[0], [quad[0] + corner[1], quad[1] + corner[2]])
        };
        assert_eq!(record(9255), (vec![(400, 5)], 1., [0., 100.]));
        assert_eq!(record(8000), (vec![(8000, 5)], 1., [-200., 100.]));
        assert_eq!(record(900), (vec![(900, 5)], 1., [-200., 100.]));
    }
    /// An image kept no larger than its node draws it, and its texture, give the record the whole image gives: the same
    /// texels sampled from the same levels, whatever the size and the scale type, with nothing read from its file again
    #[test]
    fn an_image_kept_at_its_drawn_size_draws_the_same_record() {
        let rgba: Vec<u8> = (0..256u32 * 128 * 4).map(|i| (i * 53 % 251) as u8).collect();
        let whole = TextureAsset { id: AssetId("drawn-size".into()), width: 256, height: 128, rgba: rgba.into(), coverage: false };
        let mut smaller = 0;
        for scale in [1., 1.25, 2.] {
            for (w, h) in [(300., 300.), (100., 50.), (33.4, 90.), (20., 20.), (7., 3.), (1., 1.)] {
                for image in [
                    serde_json::json!({"uri":"drawn-size","scaleType":"Stretch"}),
                    serde_json::json!({"uri":"drawn-size","scaleType":"Fit"}),
                    serde_json::json!({"uri":"drawn-size","scaleType":"Crop"}),
                    serde_json::json!({"uri":"drawn-size","scaleType":"Slice","sliceCenter":[40,30,200,90],"sliceScale":0.1}),
                    serde_json::json!({"uri":"drawn-size","scaleType":"Tile","tileSize":[0.5,0,0.5,0]}),
                    serde_json::json!({"uri":"drawn-size","scaleType":"Stretch","resample":"Pixelated"}),
                ] {
                    let node = serde_json::json!({"id":1,"rect":[3.3,4.6,w,h],"image":image});
                    let record = |asset: &TextureAsset, once: bool| {
                        let mut draw = if once { DrawPreparer::new().drawing_once() } else { DrawPreparer::new() };
                        draw.scale = scale;
                        draw.frame = 1;
                        let mut ctx = BuildContext::new(FRAME_TARGET, 800, 800, [0., 0.]);
                        draw.snapped_image_records(&mut ctx, &node, asset, physical_rect(&node, scale), [0.; 4]).unwrap();
                        let textures: Vec<_> = draw.packet.textures.iter().map(|t| t.levels.clone()).collect();
                        (draw.packet.texels.clone(), textures)
                    };
                    let from = node_first_level(&node, &whole, scale);
                    // (a file that isn't there: a level it had to be read again for would be missing from the record)
                    let kept = super::super::sampling::keep_drawn_levels(whole.clone(), std::path::Path::new("no-such-file"), from);
                    let ((texels, textures), (lean, held)) = (record(&whole, false), record(&kept, true));
                    assert_eq!((texels.len(), textures.len()), (lean.len(), held.len()), "{node}");
                    let base = textures.first().map_or(0, |levels| levels.len() - held[0].len());
                    for (levels, held) in textures.iter().zip(&held) {
                        for (level, kept) in levels[base..].iter().zip(held) {
                            assert_eq!((level.width, level.height, &*level.bytes), (kept.width, kept.height, &*kept.bytes), "{node}");
                        }
                    }
                    for (i, (a, b)) in texels.iter().zip(&lean).enumerate() {
                        // (a record's fourth texel after its area names the level)
                        let level = a != b;
                        assert!(!level || (a[0], a[1] - base as f32, a[2], a[3]) == (b[0], b[1], b[2], b[3]), "{node} texel {i}: {a:?} {b:?}");
                    }
                    smaller += usize::from(base > 0 && from > 0);
                }
            }
        }
        assert!(smaller > 40, "{smaller} draws kept less than the whole image");
    }
    /// quad_corner_mask_region's pixels are the whole mask's there
    #[test]
    fn a_mask_region_is_that_part_of_the_whole_mask() {
        let whole = super::super::images::quad_corner_mask(13, 7, [12.6, 7.3], [3.5, 2., 0., 4.], Some([1, 0]));
        let part = quad_corner_mask_region(13, 7, [12.6, 7.3], [3.5, 2., 0., 4.], [3, 2, 9, 4], Some([1, 0]));
        let expected: Vec<f32> = (0..4).flat_map(|j| whole[(2 + j) * 13 + 3..(2 + j) * 13 + 12].to_vec()).collect();
        assert_eq!(part, expected);
    }
    #[test]
    fn source_mips_reuse_replace_and_retire_without_aliasing() {
        let asset = TextureAsset {
            id: AssetId("source".into()),
            width: 2,
            height: 2,
            rgba: vec![255; 16].into(),
            coverage: false,
        };
        let mut draw = DrawPreparer::new();
        draw.frame = 1;
        let (first, count) = draw.image_source_texture(&asset).unwrap();
        assert_eq!(count, 2);
        assert_eq!(draw.packet.textures.len(), 1);
        assert_eq!(draw.image_source_texture(&asset), Some((first, count)));
        assert_eq!(draw.packet.textures.len(), 1);
        assert!(draw.gpu_image_cache.touch(first, 2));
        let changed = TextureAsset {
            rgba: vec![127; 16].into(),
            ..asset
        };
        let (second, _) = draw.image_source_texture(&changed).unwrap();
        assert_ne!(first, second);
        assert!(draw.retired.contains(&first));
        assert!(!draw.gpu_image_cache.touch(first, 3));
        assert!(draw.gpu_image_cache.touch(second, 3));
        draw.reset_resources();
        assert!(draw.retired.contains(&second));
        let (third, _) = draw.image_source_texture(&changed).unwrap();
        assert_ne!(second, third);
    }
    fn values<const N: usize>(v: &Value) -> [f64; N] {
        std::array::from_fn(|i| v[i].as_f64().unwrap())
    }
    fn hash(bytes: &[u8]) -> String {
        let mut n = 0xcbf29ce484222325u64;
        for b in bytes {
            n = (n ^ u64::from(*b)).wrapping_mul(0x100000001b3);
        }
        format!("{n:016x}")
    }
    #[test]
    fn exact_browser_rotated_image_records() {
        let source: Value =
            serde_json::from_str(include_str!("../../tests/goldens/image-math.json")).unwrap();
        let gold: Value = serde_json::from_str(include_str!(
            "../../tests/goldens/rotated-image-records.json"
        ))
        .unwrap();
        for (i, c) in gold["cases"].as_array().unwrap().iter().enumerate() {
            let asset = golden_asset(c, &source, format!("case:{i}"));
            let mut draw = DrawPreparer::new();
            draw.scale = c["scale"].as_f64().unwrap();
            draw.frame = 1;
            draw.packet.texels = byte_float_texels();
            let mut ctx = BuildContext::new(
                FRAME_TARGET,
                c["targetSize"][0].as_u64().unwrap() as u32,
                c["targetSize"][1].as_u64().unwrap() as u32,
                values(&c["origin"]),
            );
            let r = &c["rect"];
            let raw = values::<4>(&r["raw"]);
            let rect = Rect::new(
                r["x"].as_f64().unwrap(),
                r["y"].as_f64().unwrap(),
                r["w"].as_f64().unwrap(),
                r["h"].as_f64().unwrap(),
            );
            draw.rotated_image_record(
                &mut ctx,
                &c["node"],
                &asset,
                PhysicalRect {
                    rect,
                    raw: Rect::new(raw[0], raw[1], raw[2], raw[3]),
                    snapped: false,
                },
                values(&c["radius"]),
            );
            let (expected, actual) = (golden_texels(c), record_texels(&draw));
            // R_INTERFACE_RECORD_GOLDEN_FIELDS=<file> lists the records as they are now (case, then its texels' bits)
            // instead of comparing: for re-recording them after the record's layout or its mip level changed
            if let Some(mut file) = golden_list() {
                use std::io::Write;
                writeln!(file, "{i} {}", serde_json::to_string(&actual).unwrap()).unwrap();
                let mips: Vec<String> = draw.packet.textures[0].levels.iter().map(|l| hash(&l.bytes)).collect();
                writeln!(file, "h{i} {}", serde_json::to_string(&mips).unwrap()).unwrap();
                continue;
            }
            // (R_INTERFACE_CORNER_BLOCKS=0 sets flag 64 on the rounded ones)
            if super::super::coverage::corner_blocks_enabled() {
                assert_eq!(actual, expected, "record case {i}");
            }
            for (level, expected) in draw.packet.textures[0]
                .levels
                .iter()
                .zip(c["mipHashes"].as_array().unwrap())
            {
                assert_eq!(
                    hash(&level.bytes),
                    expected.as_str().unwrap(),
                    "mip case {i}"
                );
            }
        }
    }

    /// A turned image whose parts the drawn texture shows: a 16 x 16 asset and an image node turned `turn` degrees
    /// about (cx, cy), drawn into a fresh preparer at device scale 1
    fn turned_image(node: Value, texels: Vec<u8>, turn: f64, rect: [f64; 4]) -> (DrawPreparer, BuildContext) {
        let asset = TextureAsset {
            id: AssetId("turned".into()),
            width: 16,
            height: 16,
            rgba: texels.into(),
            coverage: false,
        };
        let (s, c) = turn.to_radians().sin_cos();
        let (cx, cy) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
        let mut node = node;
        node["matrix"] = serde_json::json!([c, s, -s, c, cx - c * cx + s * cy, cy - s * cx - c * cy]);
        let mut draw = DrawPreparer::new();
        draw.scale = 1.;
        draw.frame = 1;
        draw.packet.width = 120;
        draw.packet.height = 100;
        draw.packet.texels = byte_float_texels();
        let mut ctx = BuildContext::new(FRAME_TARGET, 120, 100, [0.; 2]);
        let raw = Rect::new(rect[0], rect[1], rect[2], rect[3]);
        draw.rotated_image_record(&mut ctx, &node, &asset, PhysicalRect { rect: raw, raw, snapped: false }, [0.; 4]);
        (draw, ctx)
    }

    /// fixtures/image-probe-turnslice.luau: a client draws each part of a turned 9-slice as a turned quad of its own
    /// with its own anti-aliasing strip, in row order; a quarter turn (no strip) stays one record of nine quads
    #[test]
    fn a_turned_slice_is_a_turned_quad_per_part() {
        let node = serde_json::json!({"image": {"scaleType": "Slice", "sliceCenter": [2, 2, 14, 14], "color": [1, 1, 1]}});
        // Each IMAGE_ROTATED record: its kind in texel 2, its bounds in texel 5, its quad count in texel 7, then 14
        // texels, 3 a quad and the strips' 2
        let records = |draw: &DrawPreparer| -> Vec<([f32; 4], usize)> {
            let t = &draw.packet.texels;
            let mut at = 64;
            let mut out = Vec::new();
            while at < t.len() {
                assert_eq!(t[at + 2][0], 7.);
                let count = t[at + 7][1] as usize;
                out.push((t[at + 5], count));
                at += 16 + 3 * count;
            }
            out
        };
        let (draw, _) = turned_image(node.clone(), vec![255; 1024], 20., [20., 30., 60., 40.]);
        let (xs, ys) = ([20f32, 22., 78., 80.], [30f32, 32., 68., 70.]);
        let parts: Vec<([f32; 4], usize)> =
            (0..9).map(|k| ([xs[k % 3], ys[k / 3], xs[k % 3 + 1], ys[k / 3 + 1]], 1)).collect();
        assert_eq!(records(&draw), parts);
        let (draw, _) = turned_image(node, vec![255; 1024], 90., [20., 30., 60., 40.]);
        assert_eq!(records(&draw), vec![([20., 30., 80., 70.], 9)]);
    }

    /// fixtures/image-probe-turnslice3.luau (PixRect2): a turned Pixelated image's anti-aliasing strip carries its
    /// edge's own texture coordinate, and on a texel boundary (an ImageRect crop's edge) a client's point sampler
    /// takes the texel above it: outside the right and bottom edges the texel past the crop, outside the left and
    /// top ones the crop's own. Columns 1 and 14 and rows 5 and 12 are white, the crop (2, 6) to (14, 12) black
    #[test]
    fn a_turned_pixelated_strip_on_a_texel_boundary_takes_the_texel_above() -> anyhow::Result<()> {
        let _slot = crate::test_gpu::slot();
        let mut gpu = match pollster::block_on(super::super::gpu::GpuRenderer::headless()) {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("skipped: no GPU adapter ({error})");
                return Ok(());
            }
        };
        let texels: Vec<u8> = (0..256)
            .flat_map(|i| {
                let lit = matches!(i % 16, 1 | 14) || matches!(i / 16, 5 | 12);
                [if lit { 255 } else { 0 }, 0, 0, 255]
            })
            .collect();
        let node = serde_json::json!({"image": {"scaleType": "Stretch", "color": [1, 1, 1], "resample": "Pixelated", "rectOffset": [2, 6], "rectSize": [12, 6]}});
        let (x, y, w, h, turn) = (10., 20., 100., 60., -35f64);
        let (mut draw, ctx) = turned_image(node, texels, turn, [x, y, w, h]);
        draw.finish_pass(ctx);
        gpu.render(&draw.packet)?;
        let pixels = gpu.readback_rgba()?;
        let (s, c) = turn.to_radians().sin_cos();
        let (cx, cy) = (x + w / 2., y + h / 2.);
        // [top, right, bottom, left]: strip pixels lit, and all of them
        let mut lit = [[0; 2]; 4];
        for j in 0..100 {
            for i in 0..120 {
                let (dx, dy) = (i as f64 + 0.5 - cx, j as f64 + 0.5 - cy);
                let (lx, ly) = (c * dx + s * dy + w / 2., -s * dx + c * dy + h / 2.);
                // Half a pixel or less outside one edge, away from the corners' mitres
                let edge = if (2.0..h - 2.).contains(&ly) && (w + 0.05..w + 0.5).contains(&lx) {
                    1
                } else if (2.0..h - 2.).contains(&ly) && (-0.5..-0.05).contains(&lx) {
                    3
                } else if (2.0..w - 2.).contains(&lx) && (-0.5..-0.05).contains(&ly) {
                    0
                } else if (2.0..w - 2.).contains(&lx) && (h + 0.05..h + 0.5).contains(&ly) {
                    2
                } else {
                    continue;
                };
                lit[edge][0] += (pixels[(j * 120 + i) * 4] > 60) as usize;
                lit[edge][1] += 1;
            }
        }
        assert!(lit.iter().all(|[_, n]| *n > 10), "{lit:?}");
        assert_eq!(lit.map(|[on, n]| on == n || on == 0).to_vec(), vec![true; 4], "{lit:?}");
        assert_eq!(lit.map(|[on, _]| on > 0), [false, true, true, false], "{lit:?}");
        Ok(())
    }
}
