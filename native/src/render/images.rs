//! Image geometry and exact CPU raster preparation. The GPU consumes these byte layers without
//! replacing the measured Roblox mip/filter/quantization rules with hardware texture filtering.
use super::{
    geometry::{Rect, Transform, apply, device_span, invert},
    gradients::gradient_mesh,
    sampling::*,
};
use crate::assets::TextureAsset;
use serde_json::Value;
use std::{collections::HashMap, sync::Arc, time::Instant};

/// An image node whose matrix is a pure translation (linear part exactly the identity, a Rotation cancelled
/// by an ancestor's) as the unrotated node at its translated rect. Studio
/// snaps and samples it like any axis-aligned image (measured on a close button's Line_1 / Line_2
/// images, notes/images.md round 4).
pub fn translated_image_node(node: &Value) -> Option<Value> {
    // A node in a turned CanvasGroup's texture holds its matrix in the group's axes (groups.rs localized):
    // on the screen it is turned, and it is drawn as a turned node; so is a whole turn (`turned`, export.rs geometry)
    if node.get("fringe").is_some() || node.get("turned").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let m = node.get("matrix")?.as_array()?;
    let at = |i: usize| m.get(i).and_then(Value::as_f64);
    if at(0)? != 1. || at(1)? != 0. || at(2)? != 0. || at(3)? != 1. {
        return None;
    }
    let (e, f) = (at(4).unwrap_or(0.), at(5).unwrap_or(0.));
    let r = node.get("rect")?.as_array()?;
    let v = |i: usize| r.get(i).and_then(Value::as_f64).unwrap_or(0.);
    let mut moved = node.clone();
    let object = moved.as_object_mut()?;
    object.remove("matrix");
    object.insert("rect".into(), serde_json::json!([v(0) + e, v(1) + f, v(2), v(3)]));
    Some(moved)
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct ImageQuad {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub u0: f64,
    pub v0: f64,
    pub u1: f64,
    pub v1: f64,
    pub wrap: bool,
    /// A 9-slice part without texels on an axis (a degenerate SliceCenter): UICorner leaves it square
    /// (fixtures/image-probe-slicecorner.luau, notes/images.md round 10)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unrounded: bool,
    /// A Fit, Crop, Tile or Slice quad's unsnapped size (its float32 far edges aside, so it does not change as
    /// the quad moves): its UICorner mask is that rect stretched over the snapped quad; None for a Stretch image,
    /// whose mask is the snapped quad's own (mask_span)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mask: Option<[f64; 2]>,
}
impl ImageQuad {
    /// The size of the rounded rect a UICorner masks this quad with, in device px, for its snapped size `snapped`
    /// (quad_corner_mask's span)
    pub fn mask_span(&self, snapped: [f64; 2]) -> [f64; 2] {
        self.mask.unwrap_or(snapped)
    }
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct ImageRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub raw: [f64; 4],
    pub snapped: bool,
}
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct ImageSpace {
    pub l: f64,
    pub t: f64,
    pub sx: f64,
    pub sy: f64,
    pub nw: u32,
    pub nh: u32,
}
#[derive(Clone, Debug)]
pub struct ImageLayer {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    /// False for CanvasGroup source-image blending, true for normal screen layers.
    pub premultiplied: bool,
}

/// A layer whose pixels come from `job` (run later: DrawPreparer queues a frame's jobs and runs
/// them in parallel, then stores each result under `key` exactly as a synchronous miss would).
pub struct PendingLayer {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub premultiplied: bool,
    pub key: String,
    pub source: Arc<[u8]>,
    pub job: Box<dyn FnOnce() -> Vec<u8> + Send>,
    /// Stored on probation (ImageCache::store_with): a layer cheap to make again
    pub probation: bool,
}
impl PendingLayer {
    /// Runs the job now and stores its layer like a synchronous miss.
    pub fn finish(self, cache: &mut ImageCache) -> ImageLayer {
        let started = Instant::now();
        let rgba = (self.job)();
        let layer = ImageLayer {
            x: self.x,
            y: self.y,
            width: self.width,
            height: self.height,
            rgba: rgba.into(),
            premultiplied: self.premultiplied,
        };
        cache.store_with(self.key, layer, self.source, started, self.probation)
    }
}
pub enum PlannedLayer {
    Ready(ImageLayer),
    Pending(PendingLayer),
}

struct MipEntry {
    levels: Arc<[MipLevel]>,
    bytes: usize,
    used: u64,
}
/// A quad's texture samples (sample_quad), kept for images whose UIGradient changes every frame: the
/// samples depend on the texture and the quad's size and UVs alone, the gradient only shades them
struct SampleEntry {
    values: Arc<[f32]>,
    used: u64,
    _source: Arc<[u8]>,
}
struct LayerEntry {
    layer: ImageLayer,
    used: u64,
    bytes: usize,
    _source: Arc<[u8]>,
    /// On probation since this store (its stamp in ImageCache::probation) until its first hit
    probation: Option<u64>,
}
/// Layers on probation at most: a layer stored on probation (one cheap to make again, e.g. a stroke tinted
/// from its cached coverage) and not hit since leaves after this many newer ones, so the one-off layers
/// of an animation (a hover tween's every transparency) never push the cache's reused layers out
const PROBATION: usize = 64;
/// Bytes on probation at most (PROBATION large layers, an animated full-screen gradient's, would fill the budget)
const PROBATION_BYTES: usize = 24 * 1024 * 1024;
/// Keys of layers that left probation unhit, remembered (as hashes) so one stored again is kept outright:
/// it is reused after all, just later than probation allows (a looping animation's frames)
const GHOSTS: usize = 2048;
/// Per-prepare diagnostics. Mip time is included in raster time.
#[derive(Clone, Copy, Debug, Default, serde::Serialize)]
pub struct ImageCacheStats {
    pub screen_hits: u64,
    pub screen_misses: u64,
    pub group_hits: u64,
    pub group_misses: u64,
    pub mip_hits: u64,
    pub mip_misses: u64,
    pub layer_evictions: u64,
    pub mip_evictions: u64,
    pub raster_pixels: u64,
    pub raster_ms: f64,
    pub mip_ms: f64,
    pub layer_entries: usize,
    pub mip_entries: usize,
    pub layer_bytes: usize,
    pub mip_bytes: usize,
}
#[derive(Default)]
pub struct ImageCache {
    pub taps: TapCache,
    mips: HashMap<usize, MipEntry>,
    mip_bytes: usize,
    layers: HashMap<String, LayerEntry>,
    layer_sources: HashMap<usize, usize>,
    layer_bytes: usize,
    clock: u64,
    stats: ImageCacheStats,
    /// Keys stored on probation, oldest first, with their stamps (LayerEntry::probation)
    probation: std::collections::VecDeque<(String, u64)>,
    probation_stamp: u64,
    /// Bytes of the layers on probation
    probation_bytes: usize,
    samples: HashMap<String, SampleEntry>,
    sample_bytes: usize,
    /// Quad samples a deferred image job computes this frame (plan_image), kept once the frame's jobs ran
    /// (ImageCache::keep_pending_samples)
    pending_samples: Vec<PendingSamples>,
    ghosts: std::collections::VecDeque<u64>,
    ghost_set: rustc_hash::FxHashSet<u64>,
    /// The bytes it holds at most in all, besides each kind's own budget ([`ImageCache::limit_to`])
    limit: Option<usize>,
}
impl ImageCache {
    /// Holds the cache to `bytes` in all from now on: what was used least recently (a layer, a mip chain, a quad's
    /// samples) leaves first. A drawer whose scenes change every frame (the play run's world GUIs) keeps its memory
    /// bounded; the taps' own small budget stays outside it.
    pub fn limit_to(&mut self, bytes: usize) {
        self.limit = Some(bytes);
        self.trim();
    }
    /// The limit [`ImageCache::limit_to`] set
    pub fn limit(&self) -> Option<usize> {
        self.limit
    }
    /// Evicts what was used least recently until the cache holds at most its limit
    fn trim(&mut self) {
        let Some(limit) = self.limit else { return };
        while self.bytes() > limit {
            let layer = self.layers.values().map(|entry| entry.used).min();
            let mip = self.mips.values().map(|entry| entry.used).min();
            let sample = self.samples.values().map(|entry| entry.used).min();
            let Some(oldest) = [layer, mip, sample].into_iter().flatten().min() else { break };
            if layer == Some(oldest) {
                let key = self.layers.iter().find(|(_, entry)| entry.used == oldest).map(|(key, _)| key.clone()).expect("found above");
                self.remove_layer(&key);
            } else if mip == Some(oldest) {
                let key = *self.mips.iter().find(|(_, entry)| entry.used == oldest).expect("found above").0;
                self.mip_bytes -= self.mips.remove(&key).expect("found above").bytes;
                self.stats.mip_evictions += 1;
            } else {
                let key = self.samples.iter().find(|(_, entry)| entry.used == oldest).map(|(key, _)| key.clone()).expect("found above");
                self.sample_bytes -= self.samples.remove(&key).expect("found above").values.len() * 4;
            }
        }
    }
    pub fn reset_stats(&mut self) {
        self.stats = ImageCacheStats::default();
    }
    pub fn stats(&self) -> ImageCacheStats {
        ImageCacheStats {
            layer_entries: self.layers.len(),
            mip_entries: self.mips.len(),
            layer_bytes: self.layer_bytes,
            mip_bytes: self.mip_bytes,
            ..self.stats
        }
    }
    pub fn clear(&mut self) {
        self.mips.clear();
        self.layers.clear();
        self.probation.clear();
        self.probation_bytes = 0;
        self.samples.clear();
        self.sample_bytes = 0;
        self.pending_samples.clear();
        self.ghosts.clear();
        self.ghost_set.clear();
        self.layer_sources.clear();
        self.taps.clear();
        self.mip_bytes = 0;
        self.layer_bytes = 0;
    }
    pub fn bytes(&self) -> usize {
        self.mip_bytes + self.layer_bytes + self.sample_bytes + self.taps.bytes()
    }
    /// The samples of `quad` over a `width` x `height` grid of `source`'s `levels`, reused while
    /// resident (kept under a budget of their own, least recently used out first)
    fn quad_samples(
        &mut self,
        source: &TextureAsset,
        levels: &[MipLevel],
        width: usize,
        height: usize,
        quad: SampleQuad,
    ) -> Arc<[f32]> {
        self.clock = self.clock.wrapping_add(1);
        let key = format!(
            "{}:{width}x{height}:{:?}:{:?}:{:?}:{:?}:{:?}:{}:{}",
            source.rgba.as_ptr() as usize,
            quad.u0,
            quad.v0,
            quad.u1,
            quad.v1,
            quad.lod,
            quad.wrap,
            quad.pixelated
        );
        if let Some(entry) = self.samples.get_mut(&key) {
            entry.used = self.clock;
            return entry.values.clone();
        }
        let values: Arc<[f32]> =
            sample_quad(levels, width, height, quad, SamplingGrid::pixels(width, height), &mut self.taps).into();
        self.keep_values(key, values.clone(), source);
        values
    }
    /// The quad's samples (quad_samples) if kept, else what its job needs to sample it (the slot it fills is kept
    /// after the frame's jobs ran: keep_pending_samples)
    fn samples_or_later(&mut self, source: &TextureAsset, levels: Arc<[MipLevel]>, width: usize, height: usize, quad: SampleQuad) -> QuadValues {
        self.clock = self.clock.wrapping_add(1);
        let key = format!(
            "{}:{width}x{height}:{:?}:{:?}:{:?}:{:?}:{:?}:{}:{}",
            source.rgba.as_ptr() as usize,
            quad.u0,
            quad.v0,
            quad.u1,
            quad.v1,
            quad.lod,
            quad.wrap,
            quad.pixelated
        );
        if let Some(entry) = self.samples.get_mut(&key) {
            entry.used = self.clock;
            return QuadValues::Ready(entry.values.clone());
        }
        let slot = Arc::new(std::sync::OnceLock::new());
        self.pending_samples.push((key, source.rgba.clone(), slot.clone()));
        QuadValues::Later { levels, quad, slot }
    }
    /// Keeps the samples this frame's image jobs computed (samples_or_later)
    pub(crate) fn keep_pending_samples(&mut self) {
        for (key, source, slot) in std::mem::take(&mut self.pending_samples) {
            let Some(values) = slot.get() else {
                continue;
            };
            if self.samples.contains_key(&key) {
                continue;
            }
            self.clock = self.clock.wrapping_add(1);
            self.keep_source_values(key, values.clone(), source);
        }
    }
    /// A rounded quad's corner mask (quad_corner_mask),
    /// kept with the samples under their budget: the masks of equal quads are made once. For a deferred job (`later`)
    /// a mask not kept yet is what the job needs to make it: the job makes
    /// it beside the frame's other layers, not the GUI thread, and it is kept after the frame's jobs ran
    /// (keep_pending_samples). An image whose size animates (a UIScale tween) needs a new mask every frame: ~0.3 ms
    /// each on the GUI thread, 9 ms in a menu's opening frames (FREEZE-1). R_INTERFACE_IMAGE_MASK_LATER=0: made here.
    #[allow(clippy::too_many_arguments)]
    fn mask_or_later(
        &mut self,
        source: &TextureAsset,
        w: usize,
        h: usize,
        span: [f64; 2],
        radii: [f64; 4],
        block: Option<[i64; 2]>,
        later: bool,
    ) -> QuadMask {
        if !mask_cache_enabled() {
            return QuadMask::Ready(quad_corner_mask(w, h, span, radii, block).into());
        }
        self.clock = self.clock.wrapping_add(1);
        let key = format!("mask:{w}x{h}:{:?}:{:?}:{block:?}", span.map(f64::to_bits), radii.map(f64::to_bits));
        if let Some(entry) = self.samples.get_mut(&key) {
            entry.used = self.clock;
            return QuadMask::Ready(entry.values.clone());
        }
        if later && mask_later_enabled() {
            let slot = Arc::new(std::sync::OnceLock::new());
            self.pending_samples.push((key, source.rgba.clone(), slot.clone()));
            return QuadMask::Later { w, h, span, radii, block, slot };
        }
        let values: Arc<[f32]> = quad_corner_mask(w, h, span, radii, block).into();
        self.keep_values(key, values.clone(), source);
        QuadMask::Ready(values)
    }
    /// Keeps `values` (a quad's samples or mask) under `key` within the samples' budget, least recently used out first
    fn keep_values(&mut self, key: String, values: Arc<[f32]>, source: &TextureAsset) {
        self.keep_source_values(key, values, source.rgba.clone());
    }
    fn keep_source_values(&mut self, key: String, values: Arc<[f32]>, source: Arc<[u8]>) {
        const BUDGET: usize = 64 * 1024 * 1024;
        let bytes = values.len() * 4;
        if bytes <= BUDGET {
            while self.sample_bytes + bytes > BUDGET {
                let oldest = self.samples.iter().min_by_key(|(_, e)| e.used).unwrap().0.clone();
                self.sample_bytes -= self.samples.remove(&oldest).unwrap().values.len() * 4;
            }
            self.sample_bytes += bytes;
            self.samples.insert(
                key,
                SampleEntry {
                    values,
                    used: self.clock,
                    _source: source,
                },
            );
            self.trim();
        }
    }
    fn levels(&mut self, source: &TextureAsset) -> Arc<[MipLevel]> {
        self.clock = self.clock.wrapping_add(1);
        let key = source.rgba.as_ptr() as usize;
        if let Some(entry) = self.mips.get_mut(&key) {
            self.stats.mip_hits += 1;
            entry.used = self.clock;
            return entry.levels.clone();
        }
        self.stats.mip_misses += 1;
        let started = Instant::now();
        let levels: Arc<[MipLevel]> = super::sampling::asset_levels(source).into();
        let bytes = levels.iter().map(|l| l.data.len()).sum::<usize>();
        const BUDGET: usize = 128 * 1024 * 1024;
        if bytes <= BUDGET {
            while self.mip_bytes + bytes > BUDGET || self.mips.len() >= 128 {
                let oldest = *self.mips.iter().min_by_key(|(_, e)| e.used).unwrap().0;
                self.mip_bytes -= self.mips.remove(&oldest).unwrap().bytes;
                self.stats.mip_evictions += 1;
            }
            self.mip_bytes += bytes;
            self.mips.insert(
                key,
                MipEntry {
                    levels: levels.clone(),
                    bytes,
                    used: self.clock,
                },
            );
            self.trim();
        }
        self.stats.mip_ms += started.elapsed().as_secs_f64() * 1000.;
        levels
    }
    pub(crate) fn cached(&mut self, key: &str) -> Option<ImageLayer> {
        self.clock = self.clock.wrapping_add(1);
        let mut released = 0;
        let result = self.layers.get_mut(key).map(|e| {
            e.used = self.clock;
            // A hit takes the layer off probation
            if e.probation.take().is_some() {
                released = e.bytes;
            }
            e.layer.clone()
        });
        self.probation_bytes -= released;
        match (key.starts_with("texture:"), result.is_some()) {
            (false, true) => self.stats.screen_hits += 1,
            (false, false) => self.stats.screen_misses += 1,
            (true, true) => self.stats.group_hits += 1,
            (true, false) => self.stats.group_misses += 1,
        }
        result
    }
    pub(crate) fn store(
        &mut self,
        key: String,
        layer: ImageLayer,
        source: Arc<[u8]>,
        started: Instant,
    ) -> ImageLayer {
        self.store_with(key, layer, source, started, false)
    }
    /// Removes a stored layer (its bytes and its share of its source allocation)
    fn remove_layer(&mut self, key: &str) {
        let Some(entry) = self.layers.remove(key) else {
            return;
        };
        self.layer_bytes -= entry.bytes;
        if entry.probation.is_some() {
            self.probation_bytes -= entry.bytes;
        }
        let source = entry._source.as_ptr() as usize;
        let count = self.layer_sources.get_mut(&source).unwrap();
        *count -= 1;
        if *count == 0 {
            self.layer_sources.remove(&source);
            self.layer_bytes -= entry._source.len();
        }
        self.stats.layer_evictions += 1;
    }
    /// store(), on probation when `probation`: the layer leaves after PROBATION newer probation layers
    /// (or once those hold PROBATION_BYTES) unless it was hit before
    pub(crate) fn store_with(
        &mut self,
        key: String,
        layer: ImageLayer,
        source: Arc<[u8]>,
        started: Instant,
        probation: bool,
    ) -> ImageLayer {
        self.stats.raster_pixels += u64::from(layer.width) * u64::from(layer.height);
        self.stats.raster_ms += started.elapsed().as_secs_f64() * 1000.;
        const BUDGET: usize = 128 * 1024 * 1024;
        // Layers pin their pointer-keyed source allocation. Charge that shared allocation once,
        // so a moving image's dimension variants do not repeatedly spend the raster budget.
        let bytes = layer.rgba.len() + key.len() + 192;
        let source_key = source.as_ptr() as usize;
        let probation = probation && !self.ghost_set.contains(&ghost_hash(&key));
        if bytes + source.len() <= BUDGET {
            if self.layers.contains_key(&key) {
                self.remove_layer(&key);
            }
            while self.layer_bytes
                + bytes
                + if self.layer_sources.contains_key(&source_key) {
                    0
                } else {
                    source.len()
                }
                > BUDGET
                || self.layers.len() >= 512
            {
                let oldest = self
                    .layers
                    .iter()
                    .min_by_key(|(_, e)| e.used)
                    .unwrap()
                    .0
                    .clone();
                self.remove_layer(&oldest);
            }
            let count = self.layer_sources.entry(source_key).or_default();
            if *count == 0 {
                self.layer_bytes += source.len();
            }
            *count += 1;
            self.layer_bytes += bytes;
            let stamp = probation.then(|| {
                self.probation_bytes += bytes;
                self.probation_stamp += 1;
                self.probation.push_back((key.clone(), self.probation_stamp));
                self.probation_stamp
            });
            self.layers.insert(
                key,
                LayerEntry {
                    layer: layer.clone(),
                    used: self.clock,
                    bytes,
                    _source: source,
                    probation: stamp,
                },
            );
            while !self.probation.is_empty()
                && (self.probation.len() > PROBATION || self.probation_bytes > PROBATION_BYTES)
            {
                let (oldest, stamp) = self.probation.pop_front().unwrap();
                if self.layers.get(&oldest).is_some_and(|entry| entry.probation == Some(stamp)) {
                    self.remove_layer(&oldest);
                    let hash = ghost_hash(&oldest);
                    if self.ghost_set.insert(hash) {
                        self.ghosts.push_back(hash);
                        if self.ghosts.len() > GHOSTS {
                            let forgotten = self.ghosts.pop_front().unwrap();
                            self.ghost_set.remove(&forgotten);
                        }
                    }
                }
            }
            self.trim();
        }
        layer
    }
}

fn ghost_hash(key: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = rustc_hash::FxHasher::default();
    key.hash(&mut hasher);
    hasher.finish()
}
fn n(value: &Value, fallback: f64) -> f64 {
    value.as_f64().unwrap_or(fallback)
}
fn or_number(value: &Value, fallback: f64) -> f64 {
    let x = n(value, fallback);
    if x == 0.0 { fallback } else { x }
}
fn a<const N: usize>(value: &Value, default: [f64; N]) -> [f64; N] {
    std::array::from_fn(|i| n(&value[i], default[i]))
}
fn q(rect: [f64; 4], uv: [f64; 4], wrap: bool) -> ImageQuad {
    ImageQuad {
        x0: rect[0],
        y0: rect[1],
        x1: rect[2],
        y1: rect[3],
        u0: uv[0],
        v0: uv[1],
        u1: uv[2],
        v1: uv[3],
        wrap,
        unrounded: false,
        mask: None,
    }
}

/// Local physical quads, with float32 far edges, flipped rects, density and every ScaleType.
pub fn image_quads(
    image: &Value,
    texture: [u32; 2],
    raw: [f64; 4],
    pixel_scale: f64,
    ui_scale: f64,
) -> Vec<ImageQuad> {
    let density = or_number(&image["density"], 1.0);
    let (tw, th) = (texture[0] as f64 / density, texture[1] as f64 / density);
    let longest = tw.max(th);
    let (iw, ih) = if longest > 1024.0 {
        (tw * 1024.0 / longest, th * 1024.0 / longest)
    } else {
        (tw, th)
    };
    let [x, y, w, h] = raw;
    if !(w > 0.0 && h > 0.0 && iw > 0.0 && ih > 0.0) {
        return Vec::new();
    }
    // ImageRectSize: "If either dimension is set to 0, the entire image is displayed instead" (the docs' ImageLabel)
    let part = a(&image["rectSize"], [0.0; 2]);
    let whole = part.contains(&0.0);
    let offset = if whole { [0.0; 2] } else { a(&image["rectOffset"], [0.0; 2]) };
    let size = if whole { [0.0; 2] } else { part };
    let axis = |start: f64, length: f64, extent: f64| {
        let span = if length == 0.0 { extent } else { length };
        let lo = start.min(start + span).max(0.0).min(extent);
        let hi = lo.max(start.max(start + span).min(extent));
        if span >= 0.0 {
            [lo / extent, hi / extent, hi - lo]
        } else {
            [hi / extent, lo / extent, hi - lo]
        }
    };
    let [u0, u1, rw] = axis(offset[0], size[0], iw);
    let [v0, v1, rh] = axis(offset[1], size[1], ih);
    let (x1, y1) = ((x + w) as f32 as f64, (y + h) as f32 as f64);
    match image["scaleType"].as_str().unwrap_or("Stretch") {
        "Fit" if rw > 0.0 && rh > 0.0 => {
            let ratio = rw / rh;
            let (fw, fh) = if w / h > ratio {
                (h * ratio, h)
            } else {
                (w, w / ratio)
            };
            let (fx, fy) = (x + (w - fw) / 2.0, y + (h - fh) / 2.0);
            let mut quad = q(
                [fx, fy, (fx + fw) as f32 as f64, (fy + fh) as f32 as f64],
                [u0, v0, u1, v1],
                false,
            );
            quad.mask = Some([fw, fh]);
            vec![quad]
        }
        "Crop" if rw > 0.0 && rh > 0.0 => {
            let ratio = rw / rh;
            let mut uv = [u0, v0, u1, v1];
            if w / h > ratio {
                let keep = ratio / (w / h);
                uv[1] += (v1 - v0) * (1.0 - keep) / 2.0;
                uv[3] -= (v1 - v0) * (1.0 - keep) / 2.0;
            } else {
                let keep = (w / h) / ratio;
                uv[0] += (u1 - u0) * (1.0 - keep) / 2.0;
                uv[2] -= (u1 - u0) * (1.0 - keep) / 2.0;
            }
            let mut quad = q([x, y, x1, y1], uv, false);
            quad.mask = Some([w, h]);
            vec![quad]
        }
        "Tile" if size == [0.0; 2] => {
            let ts = a(&image["tileSize"], [1.0, 0.0, 1.0, 0.0]);
            let mut tile_w = ts[0] * w + ts[1] * pixel_scale * ui_scale;
            let mut tile_h = ts[2] * h + ts[3] * pixel_scale * ui_scale;
            if tile_w <= 0.0 {
                tile_w = w;
            }
            if tile_h <= 0.0 {
                tile_h = h;
            }
            let mut quad = q([x, y, x1, y1], [0.0, 0.0, w / tile_w, h / tile_h], true);
            quad.mask = Some([w, h]);
            vec![quad]
        }
        "Slice" => {
            let [cx0, cy0, cx1, cy1] = a(&image["sliceCenter"], [0.0; 4]);
            // Neither the rect nor the SliceCenter is cut, to the texture or to each other: what reaches past the texture
            // repeats its edge texel (the sampler's clamp), and a SliceCenter past the rect shows the texels beside it.
            // Studio 0.751, ui-image/image-rect (a 4 to 12 centre in an 8 x 4 rect; a rect half past the texture) and
            // slice-edge-cases (a centre of -4 to 20 on 16 texels): 37,031 px of 7 labels more than 2/255 off -> 0 in the
            // model. (A rect of negative size, which flips, keeps the cut.)
            // (only a rect that reaches past the texture takes this path: one inside keeps the cut path's numbers to the bit)
            let uncut = |start: f64, length: f64, extent: f64, cut: [f64; 3]| {
                if length > 0.0 && (start < 0.0 || start + length > extent) { [start / extent, (start + length) / extent, length] } else { cut }
            };
            let [u0, u1, rw] = uncut(offset[0], size[0], iw, [u0, u1, rw]);
            let [v0, v1, rh] = uncut(offset[1], size[1], ih, [v0, v1, rh]);
            let (left, top, right, bottom) = (
                cx0.max(0.0),
                cy0.max(0.0),
                (rw - cx1).max(0.0),
                (rh - cy1).max(0.0),
            );
            let k = n(&image["sliceScale"], 1.0) * pixel_scale * ui_scale;
            // The parts' edges, and their unsnapped sizes as the quad moves (their corner masks: ImageQuad::mask)
            let (xs, ys, widths, heights) = if k > 0.0 {
                let mut shrink: f64 = 1.0;
                if (left + right) * k > w {
                    shrink = shrink.min(w / ((left + right) * k));
                }
                if (top + bottom) * k > h {
                    shrink = shrink.min(h / ((top + bottom) * k));
                }
                (
                    [x, x + left * k * shrink, x1 - right * k * shrink, x1],
                    [y, y + top * k * shrink, y1 - bottom * k * shrink, y1],
                    [left * k * shrink, w - (left + right) * k * shrink, right * k * shrink],
                    [top * k * shrink, h - (top + bottom) * k * shrink, bottom * k * shrink],
                )
            } else {
                // SliceScale 0 or below: a client puts the far corner's inner edge at the element's logical size
                // less its border, times the scale, from the near edge (a positive scale measures the border from
                // the far edge), and draws the cells left with a size. At 0 that is the far corner alone, its
                // texels stretched over the whole image; below 0 the far corner too, drawn out past the near edges
                // (fixtures/image-probe-slicescale0.luau, 1.5x and 1x, under UIScale 1 and 0.87)
                let (far_x, far_y) = (x + (w / pixel_scale - right) * k, y + (h / pixel_scale - bottom) * k);
                (
                    [x, x + left * k, far_x, x1],
                    [y, y + top * k, far_y, y1],
                    [left * k, far_x - x - left * k, x + w - far_x],
                    [top * k, far_y - y - top * k, y + h - far_y],
                )
            };
            // At most one texel per logical px of the unsnapped centre; a smaller centre shows only its first
            // texels (1.5x: 19.5 device px show 13 texels, not the snapped 20 px's 13.33;
            // fixtures/image-probe-slicecorner.luau 3712 -> 80 px > 2)
            let center_x = (cx1 - cx0).min((xs[2] - xs[1]).max(0.0) / pixel_scale);
            let center_y = (cy1 - cy0).min((ys[2] - ys[1]).max(0.0) / pixel_scale);
            let du = (u1 - u0) / if rw == 0.0 { 1.0 } else { rw };
            let dv = (v1 - v0) / if rh == 0.0 { 1.0 } else { rh };
            let us = [
                [u0, u0 + left * du],
                [u0 + cx0 * du, u0 + (cx0 + center_x.max(0.0)) * du],
                [u0 + (rw - right) * du, u1],
            ];
            let vs = [
                [v0, v0 + top * dv],
                [v0 + cy0 * dv, v0 + (cy0 + center_y.max(0.0)) * dv],
                [v0 + (rh - bottom) * dv, v1],
            ];
            // UICorner rounds each part on its own, except a part with no texels on an axis (a degenerate
            // SliceCenter, min == max), which Studio leaves square (fixtures/image-probe-slicecorner.luau)
            let mut out = Vec::with_capacity(9);
            for j in 0..3 {
                for i in 0..3 {
                    if xs[i + 1] > xs[i] && ys[j + 1] > ys[j] {
                        let mut part = q(
                            [xs[i], ys[j], xs[i + 1], ys[j + 1]],
                            [us[i][0], vs[j][0], us[i][1], vs[j][1]],
                            false,
                        );
                        part.unrounded = us[i][0] == us[i][1] || vs[j][0] == vs[j][1];
                        part.mask = Some([widths[i], heights[j]]);
                        out.push(part);
                    }
                }
            }
            out
        }
        _ => vec![q([x, y, x1, y1], [u0, v0, u1, v1], false)],
    }
}

/// The UICorner mask of a w x h image quad, the radius not limited to the quad: 9-slice corner parts smaller than the
/// radius vanish, edge parts get lens-shaped ends.
///
/// `span` is the size of the rounded rect in device px (ImageQuad::mask_span): the mask's local coordinate runs
/// from 0 to it across the snapped quad (pixel centre i + 0.5 is local (i + 0.5) span / w). A Stretch image's
/// span is its snapped size; a Fit, Crop, Tile or Slice quad's its unsnapped size.
///
/// `block`: the place of the quad's first pixel in a 2 x 2 block of screen pixels (coverage::block_place). The mask takes
/// its slope per block, as a fill's corners do: ui-image/image-corner-clip's rounded 9-slice (parts 6 px deep under a 30 px
/// radius) 44 pixels more than 2/255 off -> 0, its 8 px corners 8 -> 0.
pub fn quad_corner_mask(w: usize, h: usize, span: [f64; 2], radii: [f64; 4], block: Option<[i64; 2]>) -> Vec<f32> {
    quad_corner_mask_region(w, h, span, radii, [0, 0, w, h], block)
}

/// Where a mask's pixels lie in its rounded rect's local units: pixel (i, j)'s centre is at
/// (first[0] + i step[0], first[1] + j step[1]) in a span[0] x span[1] rect
#[derive(Clone, Copy, Debug)]
pub struct MaskGrid {
    pub span: [f64; 2],
    pub first: [f64; 2],
    pub step: [f64; 2],
}
impl MaskGrid {
    /// A w x h quad on the screen: the rect stretched over its pixels
    pub fn screen(w: usize, h: usize, span: [f64; 2]) -> Self {
        let step = [span[0] / w as f64, span[1] / h as f64];
        Self {
            span,
            first: [0.5 * step[0], 0.5 * step[1]],
            step,
        }
    }
}

/// quad_corner_mask's pixels in `region` (x, y, width, height within the quad) alone: each the same as the whole
/// mask's (a quad wider or taller than a texture can be keeps a mask of the part that shows)
pub fn quad_corner_mask_region(w: usize, h: usize, span: [f64; 2], radii: [f64; 4], region: [usize; 4], block: Option<[i64; 2]>) -> Vec<f32> {
    corner_mask_region(MaskGrid::screen(w, h, span), radii, region, block)
}

/// The corner mask's pixels in `region` (x, y, width, height of the grid's pixels); `block` as quad_corner_mask's, None for
/// the exact slope (a CanvasGroup's texture)
pub fn corner_mask_region(grid: MaskGrid, radii: [f64; 4], region: [usize; 4], block: Option<[i64; 2]>) -> Vec<f32> {
    let half = [grid.span[0] / 2.0, grid.span[1] / 2.0];
    let place = |i: i64, j: i64| [grid.first[0] + i as f64 * grid.step[0] - half[0], grid.first[1] + j as f64 * grid.step[1] - half[1]];
    let unit = (grid.step[0] * grid.step[1]).abs().sqrt();
    super::coverage::corner_values_at([region[0] as i64, region[1] as i64], [region[2], region[3]], half, radii.map(|r| r.max(0.0)), place, unit, block)
        .into_iter()
        .map(|value| value as f32)
        .collect()
}

/// A UIGradient's canvas-style sampling over `raw` (the gradient line and its keypoints read once;
/// `at` evaluates each pixel with the same arithmetic as reading them per pixel).
struct GradientSampler {
    dx: f64,
    dy: f64,
    cx: f64,
    cy: f64,
    span: f64,
    sized: bool,
    color: Option<Vec<[f64; 4]>>,
    transparency: Option<Vec<[f64; 2]>>,
}

impl GradientSampler {
    fn new(gradient: &Value, raw: [f64; 4]) -> Self {
        let [x, y, w, h] = raw;
        let angle = n(&gradient["rotation"], 0.0) * std::f64::consts::PI / 180.0;
        let (dx, dy) = (super::trig::cos(angle), super::trig::sin(angle));
        let offset = a(&gradient["offset"], [0.0; 2]);
        let (cx, cy) = (x + w / 2.0 + offset[0] * w, y + h / 2.0 + offset[1] * h);
        let span = (if dx.abs() > 1e-9 {
            w / dx.abs()
        } else {
            f64::INFINITY
        })
        .min(if dy.abs() > 1e-9 {
            h / dy.abs()
        } else {
            f64::INFINITY
        });
        let keys = |name: &str| gradient[name].as_array().filter(|s| !s.is_empty());
        Self {
            dx,
            dy,
            cx,
            cy,
            span,
            sized: w > 0.0 && h > 0.0,
            color: keys("color").map(|seq| {
                seq.iter()
                    .map(|k| [n(&k[0], 0.0), n(&k[1], 1.0), n(&k[2], 1.0), n(&k[3], 1.0)])
                    .collect()
            }),
            transparency: keys("transparency")
                .map(|seq| seq.iter().map(|k| [n(&k[0], 0.0), n(&k[1], 0.0)]).collect()),
        }
    }

    fn at(&self, px: f64, py: f64) -> [f64; 4] {
        let t = if self.sized {
            (((px - self.cx) * self.dx + (py - self.cy) * self.dy) / self.span + 0.5).clamp(0.0, 1.0)
        } else {
            0.0
        };
        // Keypoint k's time is k[0], its channel c value k[c]
        fn sample<const N: usize>(seq: &[[f64; N]], t: f64, channel: usize) -> f64 {
            if t <= seq[0][0] {
                return seq[0][channel];
            }
            for pair in seq.windows(2) {
                let (ta, tb) = (pair[0][0], pair[1][0]);
                if t <= tb {
                    let f = if tb == ta { 0.0 } else { (t - ta) / (tb - ta) };
                    let va = pair[0][channel];
                    return va + (pair[1][channel] - va) * f;
                }
            }
            seq[seq.len() - 1][channel]
        }
        let colour = |c: usize| self.color.as_deref().map_or(1.0, |s| sample(s, t, c));
        [
            colour(1),
            colour(2),
            colour(3),
            1.0 - self.transparency.as_deref().map_or(0.0, |s| sample(s, t, 1)),
        ]
    }
}

/// The UIGradient of an image that is not shaded by the field of its own pixels: one in a CanvasGroup's texture, or a
/// turned one this module draws (the screen's turned images are records, image_records.rs)
enum ImageGradient {
    /// Type Linear at Scale 1, TileMode Clamp
    Plain(GradientSampler),
    /// Any other Type, Scale or TileMode: the parameter and colours every other element's gradient has
    Mesh(super::gradients::GradientMesh),
}

impl ImageGradient {
    fn new(gradient: &Value, raw: [f64; 4]) -> Self {
        // (the export names these three only when they are not the defaults)
        if ["type", "scale", "tile"].iter().all(|key| gradient.get(*key).is_none()) {
            return Self::Plain(GradientSampler::new(gradient, raw));
        }
        Self::Mesh(gradient_mesh(gradient, raw, [255.0; 3], 1.0, raw))
    }

    /// The colour and opacity factors at `local` (the place in the space of the rect the gradient spans), for the target
    /// pixel (`px`, `py`)
    fn at(&self, local: [f64; 2], px: i64, py: i64) -> [f64; 4] {
        match self {
            Self::Plain(sampler) => sampler.at(local[0], local[1]),
            Self::Mesh(mesh) => {
                let [r, g, b, alpha] = mesh.at_turned(local, px, py).map(f64::from);
                [r / 255.0, g / 255.0, b / 255.0, alpha]
            }
        }
    }
}

fn shade(
    values: [f32; 4],
    tint: [f64; 3],
    fade: f64,
    coverage: f64,
    gradient: Option<[f64; 4]>,
    vertex: Option<&[f32]>,
) -> [f32; 4] {
    let mut out = [0.0; 4];
    if let Some(v) = vertex {
        for c in 0..3 {
            out[c] = (values[c] as f64 * v[c] as f64 / 255.0) as f32;
        }
        out[3] = (values[3] as f64 * v[3] as f64 / 255.0 * coverage) as f32;
    } else {
        for c in 0..3 {
            let base = values[c] as f64 * tint[c];
            out[c] = (if let Some(g) = gradient {
                base * g[c]
            } else {
                base
            }) as f32;
        }
        let alpha = values[3] as f64 * fade * coverage;
        out[3] = (if let Some(g) = gradient {
            alpha * g[3]
        } else {
            alpha
        }) as f32;
    }
    out
}

fn layer(
    x: i32,
    y: i32,
    width: usize,
    height: usize,
    pixels: Vec<f32>,
    premultiplied: bool,
) -> ImageLayer {
    let mut rgba: Vec<u8> = if rayon::current_thread_index().is_none()
        && pixels.len() >= super::sampling::PARALLEL_PIXELS * 4
    {
        use rayon::prelude::*;
        pixels.into_par_iter().map(|v| gpu8(v as f64)).collect()
    } else {
        pixels.into_iter().map(|v| gpu8(v as f64)).collect()
    };
    if premultiplied {
        premultiply_bytes(&mut rgba);
    }
    ImageLayer {
        x,
        y,
        width: width as u32,
        height: height as u32,
        rgba: rgba.into(),
        premultiplied,
    }
}
pub(crate) fn dims(w: f64, h: f64) -> Option<(usize, usize)> {
    if !w.is_finite()
        || !h.is_finite()
        || w <= 0.0
        || h <= 0.0
        || w > 32768.0
        || h > 32768.0
        || w * h > 64.0 * 1024.0 * 1024.0
    {
        None
    } else {
        Some((w as usize, h as usize))
    }
}

pub fn prepare_image(
    node: &Value,
    texture: &TextureAsset,
    rect: ImageRect,
    radius: [f64; 4],
    transform: [f64; 6],
    scale: f64,
    cache: &mut ImageCache,
) -> Option<ImageLayer> {
    Some(match plan_image(node, texture, rect, radius, transform, scale, cache, false)? {
        PlannedLayer::Ready(layer) => layer,
        PlannedLayer::Pending(pending) => pending.finish(cache),
    })
}

/// A deferred job's quad samples: their key, the source they pin and the slot the job fills
type PendingSamples = (String, Arc<[u8]>, Arc<std::sync::OnceLock<Arc<[f32]>>>);

/// A quad's samples (ImageCache::quad_samples), or what a job needs to sample them (ImageCache::samples_or_later)
enum QuadValues {
    Ready(Arc<[f32]>),
    /// The pixels `part` (left, top, right, bottom in the quad) of a quad's samples, which show: taken in the job, not kept
    Part {
        levels: Arc<[MipLevel]>,
        quad: SampleQuad,
        part: [usize; 4],
    },
    Later {
        levels: Arc<[MipLevel]>,
        quad: SampleQuad,
        slot: Arc<std::sync::OnceLock<Arc<[f32]>>>,
    },
}

/// A quad's corner mask (ImageCache::mask_or_later), or what a job needs to make it
enum QuadMask {
    Ready(Arc<[f32]>),
    Later {
        w: usize,
        h: usize,
        span: [f64; 2],
        radii: [f64; 4],
        block: Option<[i64; 2]>,
        slot: Arc<std::sync::OnceLock<Arc<[f32]>>>,
    },
    /// The part (x, y, width, height in the quad) of a `size` quad's mask that shows
    Part {
        size: [usize; 2],
        span: [f64; 2],
        radii: [f64; 4],
        block: Option<[i64; 2]>,
        part: [usize; 4],
    },
}

impl QuadMask {
    /// The mask, made now if it was left for later (and handed to its slot, for the cache to keep)
    fn values(self) -> Arc<[f32]> {
        match self {
            QuadMask::Ready(values) => values,
            QuadMask::Later { w, h, span, radii, block, slot } => {
                let values: Arc<[f32]> = quad_corner_mask(w, h, span, radii, block).into();
                let _ = slot.set(values.clone());
                values
            }
            QuadMask::Part { size, span, radii, block, part } => quad_corner_mask_region(size[0], size[1], span, radii, part, block).into(),
        }
    }
}

/// R_INTERFACE_IMAGE_MASK_LATER=0: a deferred image's corner masks are made where it is drawn, not in its job
fn mask_later_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_IMAGE_MASK_LATER").as_deref() != Ok("0"))
}

/// R_INTERFACE_IMAGE_SAMPLES_LATER=0: a deferred image's quads are sampled where it is drawn, not in its job
fn samples_later_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_IMAGE_SAMPLES_LATER").as_deref() != Ok("0"))
}

/// R_INTERFACE_IMAGE_MASK_CACHE=0: a gradient image's corner mask is made anew for every miss (ImageCache::quad_mask)
fn mask_cache_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_IMAGE_MASK_CACHE").as_deref() != Ok("0"))
}

/// R_INTERFACE_IMAGE_POOL=0: a snapped image's miss is shaded where it is drawn, not with the frame's other layers
pub fn image_pool_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_IMAGE_POOL").as_deref() != Ok("0"))
}

/// prepare_image, with a snapped image's miss left to its job (PendingLayer) when `deferred`: its texture
/// samples are read now (ImageCache::quad_samples), its mask, gradient and shading in the job
#[allow(clippy::too_many_arguments)]
pub fn plan_image(
    node: &Value,
    texture: &TextureAsset,
    rect: ImageRect,
    radius: [f64; 4],
    transform: [f64; 6],
    scale: f64,
    cache: &mut ImageCache,
    deferred: bool,
) -> Option<PlannedLayer> {
    plan_image_part(node, texture, rect, radius, transform, scale, cache, deferred, None)
}

/// R_INTERFACE_IMAGE_PARTS=0: an image is recorded and shaded whole whatever its size, and one past 32768 px a side or 64 Mi
/// pixels is refused
pub(super) fn image_parts_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_IMAGE_PARTS").as_deref() != Ok("0"))
}

/// Pixels past which a gradient image is made of the part that shows (plan_image_part)
pub(super) const LARGE_IMAGE: f64 = 1048576.;

/// The longest side an image shaded in parts may have: its taps are made for all of it
const LONGEST_SHADED: f64 = 1048576.;

/// plan_image(), of the part `shown` alone when given (whole pixels of the rect's own space, inside it): the same pixels, a
/// layer of their size. A snapped image under a UIGradient is shaded on the CPU, all of it: one a game's scale tween makes
/// tens of thousands of pixels wide took a gigabyte, or was not drawn past 32768 px.
#[allow(clippy::too_many_arguments)]
pub(super) fn plan_image_part(
    node: &Value,
    texture: &TextureAsset,
    rect: ImageRect,
    radius: [f64; 4],
    transform: [f64; 6],
    scale: f64,
    cache: &mut ImageCache,
    deferred: bool,
    shown: Option<Rect>,
) -> Option<PlannedLayer> {
    let shown = shown.filter(|shown| rect.snapped && node["gradient"].is_object() && (shown.w < rect.w || shown.h < rect.h));
    if shown.is_some_and(|shown| shown.w <= 0. || shown.h <= 0.) {
        return None;
    }
    let image = &node["image"];
    let alpha = alpha8(1.0 - n(&image["transparency"], 0.0));
    if alpha == 0 {
        return None;
    }
    let quads = image_quads(
        image,
        [texture.width, texture.height],
        rect.raw,
        scale,
        or_number(&node["scale"], 1.0),
    );
    if quads.is_empty() {
        return None;
    }
    let translation_invariant = rect.snapped && !node["gradient"].is_object();
    // The place in a 2 x 2 block of screen pixels of a rounded quad's first pixel (quad_corner_mask)
    let block_of = |x: f64, y: f64| {
        if radius.iter().any(|r| *r > 0.0) { super::coverage::block_place(x + transform[4], y + transform[5]) } else { None }
    };
    let key = if translation_invariant {
        // Raw positions may round differently at another magnitude. Key the actual snapped
        // quad geometry relative to the layer, exactly as the canonical JS image cache does.
        let placed: Vec<_> = quads
            .iter()
            .map(|q| {
                (
                    snap_device(q.x0, scale) - rect.x,
                    snap_device(q.y0, scale) - rect.y,
                    snap_device(q.x1, scale) - rect.x,
                    snap_device(q.y1, scale) - rect.y,
                    q.u0,
                    q.u1,
                    q.v0,
                    q.v1,
                    q.wrap,
                    // The corner mask's rounded rect (ImageQuad::mask_span)
                    q.mask_span([0.0; 2]),
                )
            })
            .collect();
        super::keys::to_string(&(
            "image-local",
            texture.rgba.as_ptr() as usize,
            image,
            placed,
            rect.w,
            rect.h,
            radius,
            block_of(rect.x, rect.y),
        ))
        .ok()?
    } else {
        super::keys::to_string(&(
            "image-positioned",
            texture.rgba.as_ptr() as usize,
            image,
            &node["gradient"],
            rect,
            radius,
            transform,
            scale,
            shown.map(|shown| shown.bounds()),
        ))
        .ok()?
    };
    if let Some(mut hit) = cache.cached(&key) {
        if translation_invariant {
            hit.x = rect.x as i32;
            hit.y = rect.y as i32;
        }
        return Some(PlannedLayer::Ready(hit));
    }
    let started = Instant::now();
    let levels = cache.levels(texture);
    if levels.is_empty() {
        return None;
    }
    let color = a(&image["color"], [1.0; 3]).map(quantize);
    let tint = color.map(|v| v as f64 / 255.0);
    let fade = alpha as f64 / 255.0;
    let pixelated = image["resample"] == "Pixelated";
    let gradient = node.get("gradient").filter(|v| v.is_object());
    let rounded = radius.iter().any(|r| *r > 0.0);
    if !rect.snapped {
        let result = rotated_image(
            texture, &levels, &quads, rect.raw, radius, transform, tint, fade, pixelated, gradient,
        )?;
        return Some(PlannedLayer::Ready(cache.store(key, result, texture.rgba.clone(), started)));
    }
    // The layer: the rect, or its part that shows
    let layer = shown.unwrap_or(Rect::new(rect.x, rect.y, rect.w, rect.h));
    let (w, h) = dims(layer.w, layer.h)?;
    // Each quad's samples (kept by the cache) are read now; the rest of the shading needs no cache
    let mut work = Vec::with_capacity(quads.len());
    for quad in quads {
        let (x0, y0, x1, y1) = (
            snap_device(quad.x0, scale),
            snap_device(quad.y0, scale),
            snap_device(quad.x1, scale),
            snap_device(quad.y1, scale),
        );
        // The quad's pixels the layer holds, in the quad: all of them, or those that show
        let part = match shown {
            None => None,
            Some(shown) => {
                let [l, t] = [shown.x.max(x0) - x0, shown.y.max(y0) - y0];
                let [r, b] = [(shown.x + shown.w).min(x1) - x0, (shown.y + shown.h).min(y1) - y0];
                if r <= l || b <= t || x1 - x0 > LONGEST_SHADED || y1 - y0 > LONGEST_SHADED {
                    continue;
                }
                Some([l, t, r, b].map(|v| v as usize))
            }
        };
        let (qw, qh) = match part {
            Some(_) => ((x1 - x0) as usize, (y1 - y0) as usize),
            None => match dims(x1 - x0, y1 - y0) {
                Some(size) => size,
                None => continue,
            },
        };
        let lod = (texture.width as f64 * (quad.u1 - quad.u0).abs() / qw as f64)
            .max(texture.height as f64 * (quad.v1 - quad.v0).abs() / qh as f64)
            .log2();
        let sample = SampleQuad {
            u0: quad.u0,
            v0: quad.v0,
            u1: quad.u1,
            v1: quad.v1,
            lod,
            wrap: quad.wrap,
            pixelated,
        };
        // A layer is keyed by its gradient, tint and transparency, so an image that animates any of them
        // misses every frame: the texture's samples (which depend on the quad alone) are kept
        // (in a deferred job, a quad not sampled yet is sampled there, with a tap memo of its own: the same taps)
        let values = if let Some(part) = part {
            QuadValues::Part { levels: levels.clone(), quad: sample, part }
        } else if deferred && samples_later_enabled() {
            cache.samples_or_later(texture, levels.clone(), qw, qh, sample)
        } else {
            QuadValues::Ready(cache.quad_samples(texture, &levels, qw, qh, sample))
        };
        // The quad's corner mask at its target position (the layer sits at rect.x, rect.y; transform's translation
        // to the target)
        let mask = (rounded && !quad.unrounded).then(|| {
            if let Some([l, t, r, b]) = part {
                return QuadMask::Part {
                    size: [qw, qh],
                    span: quad.mask_span([qw as f64, qh as f64]),
                    radii: radius,
                    block: block_of(x0, y0),
                    part: [l, t, r - l, b - t],
                };
            }
            cache.mask_or_later(
                texture,
                qw,
                qh,
                quad.mask_span([qw as f64, qh as f64]),
                radius,
                block_of(x0, y0),
                deferred,
            )
        });
        // (the samples and the mask are the part's, from its left column and top row, `stride` wide)
        let [left, up, stride] = part.map_or([0, 0, qw], |[l, t, r, _]| [l, t, r - l]);
        let held = part.map_or(qh, |[_, t, _, b]| b - t);
        work.push(([x0, y0, x1, y1], [qw, qh], values, mask, [left, up, stride, held]));
    }
    let gradient = gradient.cloned();
    let shade_all = move || {
        // Straight bytes (gpu8 of the shaded value, as layer() converts): the draw builder blends them like
        // Studio, round((c A + D (255 - A)) / 255), one rounding
        let mut out = vec![0u8; w * h * 4];
        let gradient = gradient.as_ref();
        for ([x0, y0, x1, y1], [qw, qh], values, mask, [left, up, stride, held]) in work {
            let values: Arc<[f32]> = match values {
                QuadValues::Ready(values) => values,
                QuadValues::Part { levels, quad, part } => {
                    super::sampling::sample_quad_region(&levels, qw, qh, quad, SamplingGrid::pixels(qw, qh), &mut TapCache::default(), part).into()
                }
                QuadValues::Later { levels, quad, slot } => {
                    let values: Arc<[f32]> =
                        sample_quad(&levels, qw, qh, quad, SamplingGrid::pixels(qw, qh), &mut TapCache::default()).into();
                    let _ = slot.set(values.clone());
                    values
                }
            };
            let mask = mask.map(QuadMask::values);
            let mesh = gradient.map(|g| gradient_mesh(g, rect.raw, color.map(|v| v as f64), alpha as f64, [x0, y0, x1, y1]));
            // A transparent sample shades to alpha 0 whatever the gradient (a 9-slice frame's empty centre), and to
            // the gradient's colour alone: with one colour throughout, those pixels skip the field
            let clear = mesh.as_ref().and_then(|mesh| mesh.uniform_colour()).map(|[r, g, b]| [r, g, b, 0.]);
            // The quad's rows of the layer (row ly is the quad's row ly - top), shaded in bands of rows, in
            // parallel when large
            let top = y0 as i64 + up as i64 - layer.y as i64;
            let (first, last) = (top.max(0) as usize, (top + held as i64).min(h as i64).max(0) as usize);
            if first >= last {
                continue;
            }
            let shade_band = |ly0: usize, rows: &mut [u8]| {
                let (j0, n) = ((ly0 as i64 - top) as usize, rows.len() / (w * 4));
                // The band's gradient field (GradientMesh::field rows j0..j0 + n of the quad)
                let vertices = mesh.as_ref().map(|mesh| {
                    let across = x0 + left as f64;
                    let down = y0 + (up + j0) as f64;
                    let right = if stride == qw { x1 } else { across + stride as f64 };
                    mesh.field_where([across, down, right, down + n as f64], |k| clear.is_none() || values[(j0 * stride + k) * 4 + 3] != 0.)
                });
                for (b, row) in rows.chunks_exact_mut(w * 4).enumerate() {
                    let j = j0 + b;
                    for i in 0..stride {
                        let lx = x0 as i64 + left as i64 - layer.x as i64 + i as i64;
                        if lx < 0 || lx >= w as i64 {
                            continue;
                        }
                        let k = (j * stride + i) * 4;
                        let dest = lx as usize * 4;
                        let coverage = mask.as_ref().map_or(1.0, |v| v[j * stride + i] as f64);
                        let vertex = match (&clear, &vertices) {
                            (Some(clear), Some(_)) if values[k + 3] == 0. => Some(&clear[..]),
                            (_, Some(v)) => Some(&v[(b * stride + i) * 4..(b * stride + i) * 4 + 4]),
                            _ => None,
                        };
                        let rgba = shade(values[k..k + 4].try_into().unwrap(), tint, fade, coverage, None, vertex);
                        for c in 0..4 {
                            row[dest + c] = gpu8(rgba[c] as f64);
                        }
                    }
                }
            };
            let rows = &mut out[first * w * 4..last * w * 4];
            // (run as a job beside the frame's other layers, rows are split only when called from outside the pool)
            if super::sampling::parallel_rows(stride * held) && rayon::current_thread_index().is_none() {
                use rayon::prelude::*;
                let band = (super::sampling::PARALLEL_PIXELS / stride).max(1);
                rows.par_chunks_mut(band * w * 4).enumerate().for_each(|(i, band_rows)| shade_band(first + i * band, band_rows));
            } else {
                shade_band(first, rows);
            }
        }
        out
    };
    // Snapped layer coordinates are local; translations are retained for the draw builder. A gradient's
    // layer is on probation: an animated gradient's every frame is a one-off, quick to shade again
    let probation = node.get("gradient").is_some_and(|v| v.is_object());
    let pending = PendingLayer {
        x: layer.x as i32,
        y: layer.y as i32,
        width: w as u32,
        height: h as u32,
        premultiplied: false,
        key,
        source: texture.rgba.clone(),
        job: Box::new(shade_all),
        probation,
    };
    if deferred {
        return Some(PlannedLayer::Pending(pending));
    }
    // (a synchronous miss is timed from the lookup, as always)
    let rgba = (pending.job)();
    let layer = ImageLayer {
        x: pending.x,
        y: pending.y,
        width: pending.width,
        height: pending.height,
        rgba: rgba.into(),
        premultiplied: false,
    };
    Some(PlannedLayer::Ready(cache.store_with(pending.key, layer, pending.source, started, probation)))
}

/// Coverage of a rotated image quad at local point (px, py) from its centre (half size hw x hh): a plain quad gets a
/// 1 px ramp past its edges, a rounded one (`radius`) its corner edge.
fn rotated_coverage(px: f64, py: f64, hw: f64, hh: f64, radius: Option<[f64; 4]>, map: Transform) -> f64 {
    let Some(radii) = radius else {
        let (qx, qy) = (px.abs() - hw, py.abs() - hh);
        // Past a corner the nearer edge's ramp alone: a mitred corner, as a turned frame's
        return (1.0 - qx.max(qy)).clamp(0.0, 1.0);
    };
    let radii = radii.map(|r| r.max(0.0));
    super::edges::corner_edge(
        super::edges::rounded_box_distance([px, py], [hw, hh], radii),
        super::edges::box_slope([px, py], [hw, hh], radii, [map[0], map[1]], [map[2], map[3]], 1.0),
    )
}

/// Measured fringe sampling of rotated images (notes/images.md rounds 6, 11 and "Rotated images at Studio 0.747";
/// fixtures/image-probe-rotstrip.luau, image-probe-rotlod.luau, image-probe-rotchain.luau): Studio's
/// anti-aliasing strip around each edge is two triangles whose outer vertices sit 1 px past the corners (mitred)
/// and carry the corners' UVs, the UV affine per triangle. At distance d outside an edge of length L and t from
/// its start corner the sample lies t + d along it up to t = L - d (L + 1), then (t - d + 2) L / (L + 2). Across
/// the edge it lies on the edge line, whether the edge is the texture's border or an ImageRect crop's. Edges
/// [top, right, bottom, left] run clockwise.
pub fn rotated_fringe_sample(lx: f64, ly: f64, b: [f64; 4]) -> [f64; 2] {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (dt, dr, db, dl) = (b[1] - ly, lx - b[2], ly - b[3], b[0] - lx);
    let d = dt.max(dr).max(db).max(dl);
    // Position along an edge of length l from its start corner, as a fraction of l
    let along = |t: f64, l: f64| {
        if t < l - d * (l + 1.0) {
            (t + d) / l
        } else {
            (t - d + 2.0) / (l + 2.0)
        }
    };
    if d == dt {
        [b[0] + along(lx - b[0], w) * w, b[1]]
    } else if d == dr {
        [b[2], b[1] + along(ly - b[1], h) * h]
    } else if d == db {
        [b[2] - along(b[2] - lx, w) * w, b[3]]
    } else {
        [b[0], b[3] - along(b[3] - ly, h) * h]
    }
}

/// The mip level of a fringe pixel (rotated_fringe_sample), from its strip triangle's own texture coordinates:
/// they do not change across the edge, and along it they run as the triangle lays them (t + d, or t - d
/// squeezed by L / (L + 2)), so a pixel spans the edge's `density` (texels a local px along [x, y]) along one
/// diagonal of the frame, whatever the image's density across the edge. `inv` maps screen to local. A thin
/// image minified across only (16 texels over 9 px, 0.07 texel a px along) keeps level 0 in its long fringes
/// where its inside reads level 0.83; a square one at 1.2 px a texel reads level 0.1 there and 0 inside, which
/// the first model took for a sample 0.7 px inside the edge.
pub fn rotated_fringe_lod(lx: f64, ly: f64, b: [f64; 4], density: [f64; 2], inv: [f64; 6]) -> f64 {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (dt, dr, db, dl) = (b[1] - ly, lx - b[2], ly - b[3], b[0] - lx);
    let d = dt.max(dr).max(db).max(dl);
    if d == dt || d == db {
        let t = if d == dt { lx - b[0] } else { b[2] - lx };
        strip_lod(if d == dt { 0 } else { 2 }, t < w - d * (w + 1.0), b, density, inv)
    } else {
        let t = if d == dr { ly - b[1] } else { b[3] - ly };
        strip_lod(if d == dr { 1 } else { 3 }, t < h - d * (h + 1.0), b, density, inv)
    }
}

/// The level of the strip along `edge` (0 top, 1 right, 2 bottom, 3 left) of a turned quad with bounds `b`, in its
/// first triangle or its second (rotated_fringe_lod): one value per edge and triangle, so a turned image's record
/// carries the eight quantized (image_records.rs turned_quads_record, uber.frag.glsl fringeLod)
pub fn strip_lod(edge: usize, first: bool, b: [f64; 4], density: [f64; 2], inv: [f64; 6]) -> f64 {
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let (gx, gy) = if matches!(edge, 0 | 2) {
        let s = density[0] * if first { 1.0 } else { w / (w + 2.0) };
        (s, if (edge == 0) == first { -s } else { s })
    } else {
        let s = density[1] * if first { 1.0 } else { h / (h + 2.0) };
        (s, if (edge == 1) == first { s } else { -s })
    };
    super::sampling::footprint_length(
        [gx * inv[0] + gy * inv[1], 0.0],
        [gx * inv[2] + gy * inv[3], 0.0],
    )
    .log2()
}

fn rotated_image(
    texture: &TextureAsset,
    levels: &[MipLevel],
    quads: &[ImageQuad],
    raw: [f64; 4],
    radius: [f64; 4],
    transform: [f64; 6],
    tint: [f64; 3],
    fade: f64,
    pixelated: bool,
    gradient: Option<&Value>,
) -> Option<ImageLayer> {
    let sampler = gradient.map(|g| ImageGradient::new(g, raw));
    let inv = invert(transform);
    if !inv.iter().all(|v| v.is_finite()) {
        return None;
    }
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for q in quads {
        bounds[0] = bounds[0].min(q.x0);
        bounds[1] = bounds[1].min(q.y0);
        bounds[2] = bounds[2].max(q.x1);
        bounds[3] = bounds[3].max(q.y1);
    }
    let mut screen = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for p in [
        [bounds[0], bounds[1]],
        [bounds[2], bounds[1]],
        [bounds[0], bounds[3]],
        [bounds[2], bounds[3]],
    ] {
        let p = apply(transform, p[0], p[1]);
        screen[0] = screen[0].min(p[0]);
        screen[1] = screen[1].min(p[1]);
        screen[2] = screen[2].max(p[0]);
        screen[3] = screen[3].max(p[1]);
    }
    let (bx, by) = (screen[0].floor() - 2.0, screen[1].floor() - 2.0);
    let (w, h) = dims(screen[2].ceil() + 2.0 - bx, screen[3].ceil() + 2.0 - by)?;
    let quarter = (transform[1].abs() < 1e-6 && transform[2].abs() < 1e-6)
        || (transform[0].abs() < 1e-6 && transform[3].abs() < 1e-6);
    let rounded = radius.iter().any(|r| *r > 0.0);
    let (hw, hh) = ((bounds[2] - bounds[0]) / 2.0, (bounds[3] - bounds[1]) / 2.0);
    // Texels a local px along each axis, and the mip level inside the quad
    let densities: Vec<[f64; 2]> = quads
        .iter()
        .map(|q| {
            [
                texture.width as f64 * (q.u1 - q.u0).abs() / (q.x1 - q.x0),
                texture.height as f64 * (q.v1 - q.v0).abs() / (q.y1 - q.y0),
            ]
        })
        .collect();
    let lods: Vec<f64> = densities
        .iter()
        .map(|[su, sv]| {
            super::sampling::turned_footprint_length([inv[0] * su, inv[1] * sv], [inv[2] * su, inv[3] * sv])
                .log2()
        })
        .collect();
    // The quad's corners sit on the rasterizer's 1/256 px grid, so each of its two triangles has its own map
    // (geometry.rs snapped_quad_maps)
    let (maps, diagonal) = if quarter {
        ([inv, inv], [0., 0., 1.])
    } else {
        super::geometry::snapped_quad_maps(transform, bounds, [0., 0.], [0., 0.])
    };
    let mut out = vec![0.0; w * h * 4];
    for j in 0..h {
        for i in 0..w {
            let (x, y) = (bx + i as f64 + 0.5, by + j as f64 + 0.5);
            let first = diagonal[0] * x + diagonal[1] * y + diagonal[2] >= 0.;
            let [lx, ly] = apply(maps[if first { 0 } else { 1 }], x, y);
            let (qx, qy) = (
                lx.clamp(bounds[0], bounds[2]),
                ly.clamp(bounds[1], bounds[3]),
            );
            let Some((index, q)) = quads
                .iter()
                .enumerate()
                .find(|(_, q)| qx >= q.x0 && qx <= q.x1 && qy >= q.y0 && qy <= q.y1)
            else {
                continue;
            };
            let coverage = if rounded {
                let (qw, qh) = ((q.x1 - q.x0) / 2.0, (q.y1 - q.y0) / 2.0);
                let radii = if q.unrounded { [0.0; 4] } else { radius };
                rotated_coverage(lx - q.x0 - qw, ly - q.y0 - qh, qw, qh, Some(radii), maps[if first { 0 } else { 1 }])
            } else if quarter {
                if x >= screen[0] && x < screen[2] && y >= screen[1] && y < screen[3] {
                    1.0
                } else {
                    0.0
                }
            } else {
                rotated_coverage(lx - bounds[0] - hw, ly - bounds[1] - hh, hw, hh, None, maps[if first { 0 } else { 1 }])
            };
            if coverage <= 0.0 {
                continue;
            }
            // A fringe pixel outside the quad samples where Studio's anti-aliasing strip puts it
            // (rotated_fringe_sample)
            let (mut sx, mut sy, mut index, mut q) = (lx, ly, index, q);
            let fringe = !quarter && (lx < bounds[0] || lx > bounds[2] || ly < bounds[1] || ly > bounds[3]);
            if fringe {
                [sx, sy] = rotated_fringe_sample(lx, ly, bounds);
                if let Some((k, found)) = quads
                    .iter()
                    .enumerate()
                    .find(|(_, q)| sx >= q.x0 && sx <= q.x1 && sy >= q.y0 && sy <= q.y1)
                {
                    index = k;
                    q = found;
                }
            }
            let u = q.u0 + (sx - q.x0) / (q.x1 - q.x0) * (q.u1 - q.u0);
            let v = q.v0 + (sy - q.y0) / (q.y1 - q.y0) * (q.v1 - q.v0);
            let lod = if fringe {
                rotated_fringe_lod(lx, ly, bounds, densities[index], inv)
            } else {
                lods[index]
            };
            let sample = sample_at(levels, u, v, lod, q.wrap, pixelated);
            out[(j * w + i) * 4..(j * w + i + 1) * 4].copy_from_slice(&shade(
                sample,
                tint,
                fade,
                coverage,
                sampler.as_ref().map(|g| g.at([lx, ly], x.floor() as i64, y.floor() as i64)),
                None,
            ));
        }
    }
    Some(layer(bx as i32, by as i32, w, h, out, false))
}

pub fn plan_texture_image(
    node: &Value,
    texture: &TextureAsset,
    rect: ImageRect,
    radius: [f64; 4],
    space: ImageSpace,
    scale: f64,
    cache: &mut ImageCache,
) -> Option<PlannedLayer> {
    let image = &node["image"];
    let alpha = alpha8(1.0 - n(&image["transparency"], 0.0));
    if alpha == 0 || space.sx <= 0.0 || space.sy <= 0.0 {
        return None;
    }
    let quads = image_quads(
        image,
        [texture.width, texture.height],
        rect.raw,
        scale,
        or_number(&node["scale"], 1.0),
    );
    // A quad's edges on the rasterizer's 1/256 texel grid (geometry.rs texel_edge); a clip, a scissor, in whole texels
    let tx = move |e: f64| super::geometry::texel_edge((e - space.l) * space.sx);
    let ty = move |e: f64| super::geometry::texel_edge((e - space.t) * space.sy);
    // What the image may cover: its rect, and the far corner a negative SliceScale draws out past its top and left,
    // in a group's texture as on the screen (image_records.rs; fixtures/group-probe-slicenegative.luau)
    let mut area = [rect.x, rect.y, rect.x + rect.w, rect.y + rect.h];
    if image["scaleType"] == "Slice" && n(&image["sliceScale"], 1.0) < 0.0 {
        for q in &quads {
            let [qx0, qy0, qx1, qy1] = [q.x0, q.y0, q.x1, q.y1].map(|v| snap_device(v, scale));
            if qx1 > qx0 && qy1 > qy0 {
                area = [area[0].min(qx0), area[1].min(qy0), area[2].max(qx1), area[3].max(qy1)];
            }
        }
    }
    let (mut x0, mut y0, mut x1, mut y1) = (tx(area[0]), ty(area[1]), tx(area[2]), ty(area[3]));
    if node["clip"].is_array() {
        let [cx, cy, cw, ch] = a(&node["clip"], [0.0; 4]);
        let [cl, cr] = device_span(cx, cw, scale);
        let [ct, cb] = device_span(cy, ch, scale);
        let scissor_x = |e: f64| ((e - space.l) * space.sx - 0.5).ceil();
        let scissor_y = |e: f64| ((e - space.t) * space.sy - 0.5).ceil();
        x0 = x0.max(scissor_x(cl));
        y0 = y0.max(scissor_y(ct));
        x1 = x1.min(scissor_x(cr));
        y1 = y1.min(scissor_y(cb));
    }
    x0 = x0.max(0.0);
    y0 = y0.max(0.0);
    x1 = x1.min(space.nw as f64);
    y1 = y1.min(space.nh as f64);
    let (w, h) = dims(x1 - x0, y1 - y0)?;
    let tint = a(&image["color"], [1.0; 3]).map(|v| quantize(v) as f64 / 255.0);
    let fade = alpha as f64 / 255.0;
    let pixelated = image["resample"] == "Pixelated";
    let gradient = node.get("gradient").filter(|v| v.is_object());
    // Everything the raster reads, relative to the layer (its placement aside): the key, so a frame
    // whose snapped geometry only moved in the group texture reuses the layer bit for bit
    let (texture_width, texture_height) = (texture.width as f64, texture.height as f64);
    let jobs: Vec<QuadJob> = quads
        .iter()
        .filter_map(|q| {
            let (qx0, qy0, qx1, qy1) = (
                snap_device(q.x0, scale),
                snap_device(q.y0, scale),
                snap_device(q.x1, scale),
                snap_device(q.y1, scale),
            );
            let (qw, qh) = (qx1 - qx0, qy1 - qy0);
            if qw <= 0.0 || qh <= 0.0 {
                return None;
            }
            let (tx0, ty0) = (tx(qx0), ty(qy0));
            let (cw, ch) = dims(tx(qx1) - tx0, ty(qy1) - ty0)?;
            let grid = [
                tx0 + 0.5 - (qx0 - space.l) * space.sx,
                ty0 + 0.5 - (qy0 - space.t) * space.sy,
                qw * space.sx,
                qh * space.sy,
            ];
            let lod = (texture_width * (q.u1 - q.u0).abs() / grid[2])
                .max(texture_height * (q.v1 - q.v0).abs() / grid[3])
                .log2();
            let ix0 = ((x0 - tx0).max(0.0) as usize).min(cw);
            let iy0 = ((y0 - ty0).max(0.0) as usize).min(ch);
            let ix1 = ((x1 - tx0).max(0.0) as usize).min(cw);
            let iy1 = ((y1 - ty0).max(0.0) as usize).min(ch);
            if ix0 >= ix1 || iy0 >= iy1 {
                return None;
            }
            Some(QuadJob {
                dx: (tx0 - x0) as i64,
                dy: (ty0 - y0) as i64,
                size: [cw, ch],
                region: [ix0, iy0, ix1, iy1],
                grid,
                lod,
                uv: [q.u0, q.v0, q.u1, q.v1],
                wrap: q.wrap,
                unrounded: q.unrounded,
                span: q.mask_span([qw, qh]),
                origin: [tx0, ty0],
                // Only a UIGradient reads group texture positions
                at: gradient.map(|_| [tx0, ty0]),
            })
        })
        .collect();
    let key = format!(
        "texture:{}",
        super::keys::to_string(&(
            texture.rgba.as_ptr() as usize,
            [w, h],
            tint,
            fade,
            pixelated,
            radius,
            [space.sx, space.sy],
            &jobs,
            gradient.map(|g| (g, rect.raw, [space.l, space.t])),
        ))
        .ok()?
    );
    if let Some(mut hit) = cache.cached(&key) {
        hit.x = x0 as i32;
        hit.y = y0 as i32;
        return Some(PlannedLayer::Ready(hit));
    }
    let levels = cache.levels(texture);
    if levels.is_empty() {
        return None;
    }
    let gradient = gradient.map(|g| ImageGradient::new(g, rect.raw));
    let rounded = radius.iter().any(|r| *r > 0.0);
    let raster = move || {
        let mut taps = TapCache::default();
        let mut out = vec![0.0; w * h * 4];
        for job in jobs {
            let [cw, ch] = job.size;
            let [ix0, iy0, ix1, iy1] = job.region;
            // The UICorner mask drawn into the texture as on the screen (quad_corner_mask): its rounded rect
            // (ImageQuad::mask_span, device px) stretched over the quad's place in texels, each texel centre where
            // it lies in it
            let mask = (rounded && !job.unrounded).then(|| {
                let step = [job.span[0] / job.grid[2], job.span[1] / job.grid[3]];
                corner_mask_region(
                    MaskGrid {
                        span: job.span,
                        first: [job.grid[0] * step[0], job.grid[1] * step[1]],
                        step,
                    },
                    radius,
                    [ix0, iy0, ix1 - ix0, iy1 - iy0],
                    None,
                )
            });
            let grid = SamplingGrid {
                off_x: job.grid[0],
                off_y: job.grid[1],
                span_x: job.grid[2],
                span_y: job.grid[3],
            };
            let values = sample_quad_region(
                &levels,
                cw,
                ch,
                SampleQuad {
                    u0: job.uv[0],
                    v0: job.uv[1],
                    u1: job.uv[2],
                    v1: job.uv[3],
                    lod: job.lod,
                    wrap: job.wrap,
                    pixelated,
                },
                grid,
                &mut taps,
                [ix0, iy0, ix1, iy1],
            );
            // Each output row receives exactly one source row of this quad, so rows can be shaded
            // independently; later quads still overwrite earlier ones in order.
            let shade_row = |ly: usize, row: &mut [f32]| {
                let j = ly as i64 - job.dy;
                if j < iy0 as i64 || j >= iy1 as i64 {
                    return;
                }
                let j = j as usize;
                for i in ix0..ix1 {
                    let lx = job.dx + i as i64;
                    if lx < 0 || lx >= w as i64 {
                        continue;
                    }
                    let k = (j - iy0) * (ix1 - ix0) + i - ix0;
                    let coverage = mask.as_ref().map_or(1.0, |m| m[k] as f64);
                    let k = k * 4;
                    let dest = lx as usize * 4;
                    let shaded = shade(
                        values[k..k + 4].try_into().unwrap(),
                        tint,
                        fade,
                        coverage,
                        // The UIGradient at the texel centre's screen point (L + (X + 0.5) / sx,
                        // T + (Y + 0.5) / sy), over the unsnapped rect like any image gradient
                        gradient.as_ref().zip(job.at).map(|(g, [tx0, ty0])| {
                            let place = [
                                space.l + (tx0 + i as f64 + 0.5) / space.sx,
                                space.t + (ty0 + j as f64 + 0.5) / space.sy,
                            ];
                            g.at(place, tx0 as i64 + i as i64, ty0 as i64 + j as i64)
                        }),
                        None,
                    );
                    row[dest..dest + 4].copy_from_slice(&shaded);
                }
            };
            // Jobs already run in parallel with each other (DrawPreparer::run_pending): rows split
            // only when called from outside the worker pool
            if rayon::current_thread_index().is_none()
                && (ix1 - ix0) * (iy1 - iy0) >= super::sampling::PARALLEL_PIXELS
            {
                use rayon::prelude::*;
                out.par_chunks_mut(w * 4)
                    .enumerate()
                    .for_each(|(ly, row)| shade_row(ly, row));
            } else {
                for (ly, row) in out.chunks_mut(w * 4).enumerate() {
                    shade_row(ly, row);
                }
            }
        }
        layer(0, 0, w, h, out, false).rgba.to_vec()
    };
    Some(PlannedLayer::Pending(PendingLayer {
        x: x0 as i32,
        y: y0 as i32,
        width: w as u32,
        height: h as u32,
        premultiplied: false,
        key,
        source: texture.rgba.clone(),
        job: Box::new(raster),
        probation: false,
    }))
}

/// One image quad's share of a group texture layer, relative to the layer (plan_texture_image)
#[derive(serde::Serialize)]
struct QuadJob {
    dx: i64,
    dy: i64,
    size: [usize; 2],
    region: [usize; 4],
    grid: [f64; 4],
    lod: f64,
    uv: [f64; 4],
    wrap: bool,
    unrounded: bool,
    /// The UICorner mask's rounded rect in device px (ImageQuad::mask_span) and the quad's first texel
    span: [f64; 2],
    origin: [f64; 2],
    at: Option<[f64; 2]>,
}

/// prepare_texture_image, with a miss's pixels left to its job (PendingLayer)
pub fn prepare_texture_image(
    node: &Value,
    texture: &TextureAsset,
    rect: ImageRect,
    radius: [f64; 4],
    space: ImageSpace,
    scale: f64,
    cache: &mut ImageCache,
) -> Option<ImageLayer> {
    Some(match plan_texture_image(node, texture, rect, radius, space, scale, cache)? {
        PlannedLayer::Ready(layer) => layer,
        PlannedLayer::Pending(pending) => pending.finish(cache),
    })
}

#[cfg(test)]
mod slice_scale_tests {
    use super::*;
    /// SliceScale 0 and below, measured in a 0.747 client (fixtures/image-probe-slicescale0.luau, 1.5x): one quad from
    /// the far corner's inner edge, put at the element's logical size less the border times the scale from the near
    /// edge, to the far edges, showing the far corner's texels. Edges as the client's (snapped) pixels show them.
    #[test]
    fn a_slice_scale_of_zero_or_below_draws_the_far_corner() {
        let quads = |texture: [u32; 2], raw: [f64; 4], center: [f64; 4], scale: f64, ui_scale: f64| {
            let image = serde_json::json!({"scaleType": "Slice", "sliceCenter": center, "sliceScale": scale});
            let [tw, th] = texture.map(f64::from);
            image_quads(&image, texture, raw, 1.5, ui_scale)
                .iter()
                .map(|q| ([q.x0, q.y0, q.x1, q.y1].map(f64::round), [q.u0 * tw, q.v0 * th, q.u1 * tw, q.v1 * th]))
                .collect::<Vec<_>>()
        };
        // A 16 px texture over 72 px: the client shows texels 14 and 15 on each axis (blocks of 36 px), 7 to 15 by 12
        // to 15 for a centre of (3, 1, 7, 12), and only the last texel for a centre on the texture's edges
        let motor = [480., 375., 72., 72.];
        assert_eq!(quads([16, 16], motor, [2., 2., 14., 14.], 0., 1.), vec![([480., 375., 552., 447.], [14., 14., 16., 16.])]);
        assert_eq!(quads([16, 16], motor, [3., 1., 7., 12.], 0., 1.), vec![([480., 375., 552., 447.], [7., 12., 16., 16.])]);
        assert_eq!(quads([16, 16], motor, [0., 0., 16., 16.], 0., 1.), vec![([480., 375., 552., 447.], [16., 16., 16., 16.])]);
        assert_eq!(quads([16, 16], motor, [2., 2., 14., 14.], -0., 1.), quads([16, 16], motor, [2., 2., 14., 14.], 0., 1.));
        // Below 0 (a 32 px texture, 64 x 64 logical at 1.5x): the client draws 696..876 x 81..261 for a 780..876 x
        // 165..261 image at -1, 1629..1746 x 144..261 for 1650..1746 at -0.25, and 1170..1310 x 830..917 for a 64 x 40
        // image of centre (4, 12, 20, 24) at -1 under UIScale 0.87
        let stone = [8., 8., 24., 24.];
        assert_eq!(quads([32, 32], [780., 165., 96., 96.], stone, -1., 1.), vec![([696., 81., 876., 261.], [24., 24., 32., 32.])]);
        assert_eq!(quads([32, 32], [1650., 165., 96., 96.], stone, -0.25, 1.)[0].0, [1629., 144., 1746., 261.]);
        let scaled = quads([32, 32], [940. * 1.305, (455. + 140. * 0.87) * 1.5, 64. * 1.305, 40. * 1.305], [4., 12., 20., 24.], -1., 0.87);
        assert_eq!(scaled, vec![([1170., 830., 1310., 917.], [20., 24., 32., 32.])]);
        // A small positive scale is an ordinary 9-slice (the client: 0.2 down to 1e-6 draw the middle's texels)
        let tiny = quads([32, 32], [480., 555., 96., 96.], stone, 1e-6, 1.);
        assert_eq!(tiny.len(), 9);
        assert_eq!(tiny[4].1, [8., 8., 24., 24.]);
    }
}

#[cfg(test)]
mod texture_mask_tests {
    use super::*;
    /// A rounded image in a CanvasGroup texture is masked as on the screen
    #[test]
    fn a_group_textures_rounded_image_is_masked_as_on_the_screen() {
        let texture = TextureAsset {
            id: crate::assets::AssetId("white".into()),
            width: 4,
            height: 4,
            rgba: vec![255; 64].into(),
            coverage: false,
        };
        let node = serde_json::json!({"image":{"uri":"white","scaleType":"Stretch"}});
        // A 55 x 42 px image at (31, 17) in a texture on the screen's grid (one texel a pixel), radius 13.5 px
        let rect = ImageRect { x: 31., y: 17., w: 55., h: 42., raw: [31., 17., 55., 42.], snapped: true };
        let space = ImageSpace { l: 0., t: 0., sx: 1., sy: 1., nw: 120, nh: 90 };
        let mut cache = ImageCache::default();
        let layer = prepare_texture_image(&node, &texture, rect, [13.5; 4], space, 1.5, &mut cache).unwrap();
        assert_eq!((layer.x, layer.y, layer.width, layer.height), (31, 17, 55, 42));
        // (with the exact slope: the texture is not the screen)
        let mask = quad_corner_mask(55, 42, [55., 42.], [13.5; 4], None);
        let alpha: Vec<u8> = layer.rgba.chunks_exact(4).map(|p| p[3]).collect();
        let expected: Vec<u8> = mask.iter().map(|v| gpu8(*v as f64)).collect();
        assert_eq!(alpha, expected);
    }

    /// A snapped image's miss planned as a job (plan_image deferred: shaded beside the frame's other layers) shades
    /// the bytes prepare_image shades at once, placed alike: rounded, under gradients, tinted, faded
    #[test]
    fn a_deferred_image_shades_what_a_synchronous_one_does() {
        let rgba: Vec<u8> = (0..16 * 16 * 4).map(|i: u32| (i * 37 % 251) as u8).collect();
        let texture = TextureAsset { id: crate::assets::AssetId("noise".into()), width: 16, height: 16, rgba: rgba.into(), coverage: false };
        let identity = [1., 0., 0., 1., 0., 0.];
        for node in [
            serde_json::json!({"image":{"uri":"noise","scaleType":"Stretch","color":[0.9,0.8,1]},"gradient":{"color":[[0,1,0,0],[1,0,0,1]],"transparency":[[0,0],[1,0.4]]}}),
            serde_json::json!({"image":{"uri":"noise","scaleType":"Stretch","transparency":0.2},"gradient":{"color":[[0,1,1,1],[1,0.2,0.4,0.6]],"rotation":90}}),
            serde_json::json!({"image":{"uri":"noise","scaleType":"Stretch"}}),
        ] {
            for radii in [[13.5; 4], [0.; 4]] {
                let rect = ImageRect { x: 31., y: 17., w: 155., h: 142., raw: [30.6, 17.2, 155.3, 141.8], snapped: true };
                let sync = prepare_image(&node, &texture, rect, radii, identity, 1.5, &mut ImageCache::default()).unwrap();
                let Some(PlannedLayer::Pending(pending)) =
                    plan_image(&node, &texture, rect, radii, identity, 1.5, &mut ImageCache::default(), true)
                else {
                    panic!("a miss is planned as a job")
                };
                assert_eq!((pending.x, pending.y, pending.width, pending.height), (sync.x, sync.y, sync.width, sync.height));
                assert!(!pending.premultiplied && !sync.premultiplied);
                assert!(sync.rgba[..] == (pending.job)()[..], "{node} {radii:?}");
            }
        }
    }

    /// A rounded image's corners depend on where it starts in a 2 x 2 block of screen pixels, and its cached layer and mask
    /// with them: moved by one pixel it is shaded as a fresh cache shades it there, by two it is the same layer
    #[test]
    fn a_rounded_image_follows_the_screens_blocks() {
        let texture = TextureAsset { id: crate::assets::AssetId("white".into()), width: 4, height: 4, rgba: vec![255; 64].into(), coverage: false };
        let node = serde_json::json!({"image":{"uri":"white","scaleType":"Stretch"}});
        let shade = |x: f64, y: f64, moved: f64, cache: &mut ImageCache| {
            let rect = ImageRect { x, y, w: 40., h: 31., raw: [x, y, 40., 31.], snapped: true };
            prepare_image(&node, &texture, rect, [4.5; 4], [1., 0., 0., 1., moved, 0.], 1.5, cache).unwrap().rgba
        };
        let mut cache = ImageCache::default();
        let mut seen = std::collections::HashSet::new();
        for (x, y) in [(30., 18.), (31., 18.), (30., 19.), (31., 19.), (32., 20.), (33., 18.)] {
            let kept = shade(x, y, 0., &mut cache);
            assert!(kept[..] == shade(x, y, 0., &mut ImageCache::default())[..], "at {x}, {y}");
            seen.insert(kept.to_vec());
        }
        assert_eq!(seen.len(), 4, "four places in a block");
        // The transform moves it on the screen as its rect does
        assert!(shade(30., 18., 1., &mut cache)[..] == shade(31., 18., 0., &mut cache)[..]);
    }

    /// A deferred rounded image's corner mask is made in its job, not where it is planned (the GUI thread), and kept
    /// once the frame's jobs ran: the next image of that size reads it (FREEZE-1: a UIScale tween's menu made ~30 masks
    /// a frame on the GUI thread, 9 ms)
    #[test]
    fn a_deferred_images_corner_mask_is_made_in_its_job_and_kept() {
        let rgba: Vec<u8> = (0..16 * 16 * 4).map(|i: u32| (i * 37 % 251) as u8).collect();
        let texture = TextureAsset { id: crate::assets::AssetId("noise".into()), width: 16, height: 16, rgba: rgba.into(), coverage: false };
        let identity = [1., 0., 0., 1., 0., 0.];
        let node = |offset: f64| serde_json::json!({"image":{"uri":"noise","scaleType":"Stretch"},"gradient":{"color":[[0,1,0,0],[1,0,0,1]],"offset":[offset,0]}});
        let rect = ImageRect { x: 31., y: 17., w: 155., h: 142., raw: [30.6, 17.2, 155.3, 141.8], snapped: true };
        let masks = |cache: &ImageCache| cache.samples.keys().filter(|key| key.starts_with("mask:")).count();
        let mut cache = ImageCache::default();
        let Some(PlannedLayer::Pending(pending)) = plan_image(&node(0.), &texture, rect, [13.5; 4], identity, 1.5, &mut cache, true) else {
            panic!("a miss is planned as a job")
        };
        assert_eq!(masks(&cache), 0, "no mask made where the image is planned");
        let shaded = (pending.job)();
        cache.keep_pending_samples();
        assert_eq!(masks(&cache), 1, "the job's mask is kept");
        // The next frame's step of the gradient: its own layer, the mask read from the cache, nothing left for later
        let Some(PlannedLayer::Pending(next)) = plan_image(&node(0.1), &texture, rect, [13.5; 4], identity, 1.5, &mut cache, true) else {
            panic!("a new gradient offset is a new layer")
        };
        assert!(cache.pending_samples.iter().all(|(key, ..)| !key.starts_with("mask:")), "the kept mask is read");
        let sync = prepare_image(&node(0.1), &texture, rect, [13.5; 4], identity, 1.5, &mut ImageCache::default()).unwrap();
        assert!(sync.rgba[..] == (next.job)()[..]);
        assert_eq!(shaded.len(), sync.rgba.len());
    }

    /// An image whose top edge, scaled into a resampled group texture, lies 0.0016 texel past a texel's centre fills
    /// that texel: the edge is on the rasterizer's 1/256 texel grid, on the centre. Measured on a client
    /// (fixtures/group-probe-corner.luau at 3x, Row3.G5.Motor: its snapped top 933 px in a group at 780 px whose 305
    /// px hold 306 texels; texel 153 half covered under the corner mask, 154 px over 2 levels when it was left out)
    #[test]
    fn a_group_textures_image_edge_lies_on_the_rasterizers_grid() {
        let texture = TextureAsset {
            id: crate::assets::AssetId("white".into()),
            width: 4,
            height: 4,
            rgba: vec![255; 64].into(),
            coverage: false,
        };
        let node = serde_json::json!({"image":{"uri":"white","scaleType":"Stretch"}});
        let rect = ImageRect { x: 20., y: 933., w: 139., h: 139., raw: [20., 932.55, 138.99, 138.99], snapped: true };
        let space = ImageSpace { l: 0., t: 780., sx: 1., sy: 306. / 305., nw: 200, nh: 306 };
        let mut cache = ImageCache::default();
        let layer = prepare_texture_image(&node, &texture, rect, [0.; 4], space, 3.0, &mut cache).unwrap();
        assert_eq!((layer.y, layer.height), (153, 140));
    }

    /// A negative SliceScale draws the far corner out past the image's top and left in a CanvasGroup's texture as on
    /// the screen (fixtures/group-probe-slicenegative.luau: a client draws it there, 143,524 px over 2 levels at 1.5x
    /// while it was clipped to the image's rect). A 64 x 64 logical image of a 32 px texture with 8 px borders at -1
    /// covers 696..876 x 81..261 px for its rect at 780..876 x 165..261 (slice_scale_tests)
    #[test]
    fn a_group_textures_negative_slice_reaches_past_the_image() {
        let texture = TextureAsset {
            id: crate::assets::AssetId("white".into()),
            width: 32,
            height: 32,
            rgba: vec![255; 32 * 32 * 4].into(),
            coverage: false,
        };
        let node = serde_json::json!({"image":{"uri":"white","scaleType":"Slice","sliceCenter":[8, 8, 24, 24],"sliceScale":-1}});
        let rect = ImageRect { x: 780., y: 165., w: 96., h: 96., raw: [780., 165., 96., 96.], snapped: true };
        let space = ImageSpace { l: 0., t: 0., sx: 1., sy: 1., nw: 1000, nh: 400 };
        let mut cache = ImageCache::default();
        let layer = prepare_texture_image(&node, &texture, rect, [0.; 4], space, 1.5, &mut cache).unwrap();
        assert_eq!((layer.x, layer.y, layer.width, layer.height), (696, 81, 180, 180));
        assert!(layer.rgba.chunks_exact(4).all(|p| p[3] == 255));
        // A positive scale stays within its rect
        let node = serde_json::json!({"image":{"uri":"white","scaleType":"Slice","sliceCenter":[8, 8, 24, 24],"sliceScale":1}});
        let layer = prepare_texture_image(&node, &texture, rect, [0.; 4], space, 1.5, &mut cache).unwrap();
        assert_eq!((layer.x, layer.y, layer.width, layer.height), (780, 165, 96, 96));
    }
}

#[cfg(test)]
mod cache_tests {
    use super::*;

    #[test]
    fn a_source_image_layers_share_is_charged_once_and_released_after_last_layer() {
        let mut cache = ImageCache::default();
        let source: Arc<[u8]> = vec![0; 1024 * 1024].into();
        let replacement: Arc<[u8]> = vec![1; 1024 * 1024].into();
        let pixel = ImageLayer {
            x: 0,
            y: 0,
            width: 1,
            height: 1,
            rgba: vec![0; 4].into(),
            premultiplied: true,
        };
        for i in 0..512 {
            assert!(cache.cached(&format!("first:{i}")).is_none());
            cache.store(
                format!("first:{i}"),
                pixel.clone(),
                source.clone(),
                Instant::now(),
            );
        }
        assert_eq!(cache.stats().layer_evictions, 0);
        assert_eq!(cache.stats().layer_entries, 512);
        assert!(cache.stats().layer_bytes < source.len() + 128 * 1024);
        assert_eq!(cache.layer_sources.len(), 1);
        for i in 0..512 {
            assert!(cache.cached(&format!("second:{i}")).is_none());
            cache.store(
                format!("second:{i}"),
                pixel.clone(),
                replacement.clone(),
                Instant::now(),
            );
        }
        assert_eq!(cache.stats().layer_evictions, 512);
        assert_eq!(Arc::strong_count(&source), 1);
        assert_eq!(cache.layer_sources.len(), 1);
        assert!(cache.stats().layer_bytes < replacement.len() + 128 * 1024);
        cache.clear();
        assert_eq!(cache.bytes(), 0);
        assert!(cache.layer_sources.is_empty());
        assert_eq!(Arc::strong_count(&replacement), 1);
    }

    #[test]
    fn a_limited_cache_keeps_what_was_used_last_within_its_limit() {
        let mut cache = ImageCache::default();
        cache.limit_to(1024 * 1024);
        let layer = |fill: u8| ImageLayer { x: 0, y: 0, width: 256, height: 256, rgba: vec![fill; 256 * 256 * 4].into(), premultiplied: true };
        let source: Arc<[u8]> = Vec::new().into();
        for i in 0..8u8 {
            cache.store(format!("layer:{i}"), layer(i), source.clone(), Instant::now());
            if i >= 1 {
                // (the first, used again each time, stays; the others leave oldest first)
                assert!(cache.cached("layer:0").is_some());
            }
            assert!(cache.bytes() <= 1024 * 1024, "{} bytes held over the limit", cache.bytes());
        }
        assert!(cache.cached("layer:7").is_some());
        assert!(cache.cached("layer:1").is_none());
        assert!(cache.stats().layer_evictions >= 4);
        assert_eq!(cache.limit(), Some(1024 * 1024));
    }

    #[test]
    fn probation_layers_leave_first_unless_hit() {
        let mut cache = ImageCache::default();
        let source: Arc<[u8]> = Vec::new().into();
        let pixel = ImageLayer { x: 0, y: 0, width: 1, height: 1, rgba: vec![0; 4].into(), premultiplied: true };
        for i in 0..100 {
            cache.store(format!("kept:{i}"), pixel.clone(), source.clone(), Instant::now());
        }
        cache.store_with("tint:hit".into(), pixel.clone(), source.clone(), Instant::now(), true);
        assert!(cache.cached("tint:hit").is_some(), "a hit takes a layer off probation");
        for i in 0..PROBATION * 3 {
            cache.store_with(format!("tint:{i}"), pixel.clone(), source.clone(), Instant::now(), true);
        }
        // The oldest one-off layers left; the regular layers and the one that was hit stayed
        assert!(cache.cached("tint:0").is_none());
        assert!(cache.cached(&format!("tint:{}", PROBATION * 3 - 1)).is_some());
        assert!(cache.cached("tint:hit").is_some());
        assert!((0..100).all(|i| cache.cached(&format!("kept:{i}")).is_some()));
        assert_eq!(cache.stats().layer_entries, 100 + 1 + PROBATION);
    }
    /// Large one-off layers leave probation by bytes (PROBATION_BYTES) before their count fills the budget,
    /// and one stored again after leaving unhit is kept outright (ghosts)
    #[test]
    fn probation_is_bounded_by_bytes_and_returning_layers_stay() {
        let mut cache = ImageCache::default();
        let source: Arc<[u8]> = Vec::new().into();
        let big = |n: u8| ImageLayer { x: 0, y: 0, width: 1024, height: 1024, rgba: vec![n; 1024 * 1024 * 4].into(), premultiplied: true };
        cache.store("kept".into(), big(0), source.clone(), Instant::now());
        for i in 0..20 {
            cache.store_with(format!("frame:{i}"), big(1), source.clone(), Instant::now(), true);
        }
        assert!(cache.probation_bytes <= PROBATION_BYTES);
        assert!(cache.cached("kept").is_some(), "one-offs never push a kept layer out");
        assert!(cache.cached("frame:0").is_none());
        cache.store_with("frame:0".into(), big(1), source.clone(), Instant::now(), true);
        for i in 20..40 {
            cache.store_with(format!("frame:{i}"), big(1), source.clone(), Instant::now(), true);
        }
        assert!(cache.cached("frame:0").is_some(), "a layer that came back is kept");
    }
}

#[cfg(test)]
mod shown_part_tests {
    use super::*;

    /// The part that shows of a gradient image is the same pixels as that part of the whole: turned and plain gradients,
    /// rounded and sliced, a part inside and at the edges
    #[test]
    fn a_gradient_images_shown_part_is_the_wholes_pixels() {
        let rgba: Vec<u8> = (0..24 * 24 * 4).map(|i: u32| (i * 37 % 251) as u8).collect();
        let texture = TextureAsset { id: crate::assets::AssetId("part".into()), width: 24, height: 24, rgba: rgba.into(), coverage: false };
        let identity = [1., 0., 0., 1., 3., -2.];
        let gradients = [
            serde_json::json!({"color":[[0,1,0,0],[1,0,0,1]],"transparency":[[0,0],[1,0.6]]}),
            serde_json::json!({"color":[[0,1,1,1],[0.5,0.2,0.4,0.6],[1,0,0,0]],"rotation":35}),
            serde_json::json!({"color":[[0,1,1,1],[1,0.2,0.4,0.6]],"rotation":90}),
        ];
        for gradient in gradients {
            for image in [serde_json::json!({"uri":"part","scaleType":"Stretch"}), serde_json::json!({"uri":"part","scaleType":"Slice","sliceCenter":[6,6,18,18]}), serde_json::json!({"uri":"part","scaleType":"Tile","tileSize":[0,40,0,30]})] {
                for radii in [[0.; 4], [30., 8., 0., 60.]] {
                    let node = serde_json::json!({"image": image, "gradient": gradient});
                    let rect = ImageRect { x: 11., y: 7., w: 431., h: 190., raw: [10.7, 7.2, 431.4, 189.8], snapped: true };
                    let layer = |shown: Option<Rect>| match plan_image_part(&node, &texture, rect, radii, identity, 1.5, &mut ImageCache::default(), true, shown).unwrap() {
                        PlannedLayer::Pending(pending) => (pending.x, pending.y, pending.width, pending.height, (pending.job)()),
                        PlannedLayer::Ready(_) => panic!("a miss is planned as a job"),
                    };
                    let (x, y, w, h, whole) = layer(None);
                    assert_eq!((x, y, w, h), (11, 7, 431, 190));
                    for shown in [Rect::new(60., 30., 100., 50.), Rect::new(11., 7., 431., 12.), Rect::new(400., 150., 42., 47.), Rect::new(212., 90., 1., 1.)] {
                        let (px, py, pw, ph, part) = layer(Some(shown));
                        assert_eq!((px, py, pw, ph), (shown.x as i32, shown.y as i32, shown.w as u32, shown.h as u32));
                        for row in 0..ph {
                            let from = (((py - y) as u32 + row) * w + (px - x) as u32) as usize * 4;
                            let own = (row * pw) as usize * 4;
                            assert!(part[own..own + pw as usize * 4] == whole[from..from + pw as usize * 4], "row {row} of {shown:?}: {node} {radii:?}");
                        }
                    }
                }
            }
        }
        // one far past every limit: what shows of it is drawn, in a layer of that size
        let node = serde_json::json!({"image": {"uri":"part","scaleType":"Stretch"}, "gradient": {"color":[[0,1,0,0],[1,0,0,1]]}});
        let rect = ImageRect { x: -21300., y: -650., w: 43426., h: 1390., raw: [-21300., -650., 43426., 1390.], snapped: true };
        let planned = plan_image_part(&node, &texture, rect, [0.; 4], identity, 1., &mut ImageCache::default(), true, Some(Rect::new(0., 0., 1600., 740.)));
        assert!(matches!(planned, Some(PlannedLayer::Pending(pending)) if (pending.width, pending.height) == (1600, 740)));
    }
}

/// What Roblox's public documentation states about images (ImageLabel, ImageButton, UIGradient), a test a sentence
#[cfg(test)]
mod docs_tests {
    use super::*;
    use serde_json::json;

    /// The quads of `image` on a 64x32 texture in a 100x80 element at (10, 20): place and texels
    fn quads(image: Value) -> Vec<([f64; 4], [f64; 4])> {
        image_quads(&image, [64, 32], [10., 20., 100., 80.], 1., 1.)
            .iter()
            .map(|q| ([q.x0, q.y0, q.x1, q.y1], [q.u0 * 64., q.v0 * 32., q.u1 * 64., q.v1 * 32.]))
            .collect()
    }

    /// A slice's parts hold the texels its SliceCenter names, also past its ImageRect or the texture, whose edge texels the
    /// sampler repeats (ui-image/image-rect's Strip and Beyond, slice-edge-cases' Outside)
    #[test]
    fn a_slice_is_not_cut_to_its_rect_or_texture() {
        let parts = |image: Value, texture: u32, box_: [f64; 2]| -> Vec<([f64; 4], [f64; 4])> {
            let t = texture as f64;
            image_quads(&image, [texture; 2], [0., 0., box_[0] * 1.5, box_[1] * 1.5], 1.5, 1.)
                .iter()
                .map(|q| ([q.x0, q.y0, q.x1, q.y1], [q.u0 * t, q.v0 * t, q.u1 * t, q.v1 * t]))
                .collect()
        };
        // The centre 4 to 12 of an 8 x 4 rect at (4, 4) of 32 texels: texels 8 to 16, and no right or bottom border
        let strip = parts(json!({"scaleType":"Slice","rectOffset":[4,4],"rectSize":[8,4],"sliceCenter":[4,4,12,12]}), 32, [100., 60.]);
        assert_eq!(strip.len(), 4);
        assert_eq!(strip[3], ([6., 6., 150., 90.], [8., 8., 16., 16.]));
        // A rect from 24 to 40 of 32 texels: the far border is texels 36 to 40
        let beyond = parts(json!({"scaleType":"Slice","rectOffset":[24,24],"rectSize":[16,16],"sliceCenter":[4,4,12,12]}), 32, [100., 60.]);
        assert_eq!(beyond[4], ([6., 6., 144., 84.], [28., 28., 36., 36.]));
        assert_eq!(beyond[8], ([144., 84., 150., 90.], [36., 36., 40., 40.]));
        // A centre past the texture on both sides is the whole box, at most a texel a logical px from its start
        let outside = json!({"scaleType":"Slice","sliceCenter":[-4,-4,20,20]});
        assert_eq!(parts(outside.clone(), 16, [120., 80.]), vec![([0., 0., 180., 120.], [-4., -4., 20., 20.])]);
        assert_eq!(parts(outside, 16, [60., 4.]), vec![([0., 0., 90., 6.], [-4., -4., 20., 0.])]);
        // An ordinary slice, with and without a rect, is what it was
        let plain = parts(json!({"scaleType":"Slice","sliceCenter":[4,4,12,12]}), 16, [100., 60.]);
        assert_eq!(plain[4], ([6., 6., 144., 84.], [4., 4., 12., 12.]));
        let quadrant = parts(json!({"scaleType":"Slice","rectOffset":[16,0],"rectSize":[16,16],"sliceCenter":[4,4,12,12]}), 32, [100., 60.]);
        assert_eq!(quadrant[8], ([144., 84., 150., 90.], [28., 12., 32., 16.]));
    }
    /// ImageRectSize: "If either dimension is set to 0, the entire image is displayed instead."
    #[test]
    fn a_rect_size_with_a_zero_shows_the_entire_image() {
        let whole = vec![([10., 20., 110., 100.], [0., 0., 64., 32.])];
        for size in [[0., 0.], [16., 0.], [0., 8.]] {
            assert_eq!(quads(json!({"rectOffset":[8,4],"rectSize":size})), whole, "{size:?}");
        }
        assert_eq!(quads(json!({"rectOffset":[8,4],"rectSize":[16,8]})), vec![([10., 20., 110., 100.], [8., 4., 24., 12.])]);
        // the entire image also where it is tiled
        let tiled = json!({"scaleType":"Tile","tileSize":[0.5,0,0,40],"rectOffset":[8,4]});
        let mut half = tiled.clone();
        half["rectSize"] = json!([16, 0]);
        assert_eq!(quads(half), quads(tiled));
    }

    /// TileSize: "a scale of 0.5 means the tile will be half the size of the ImageButton in the corresponding axis", "the
    /// offset components are in raw pixels" and "Tiling starts at the top-left corner of the image"
    #[test]
    fn tiles_are_sized_by_scale_and_pixels_from_the_top_left() {
        let image = json!({"scaleType":"Tile","tileSize":[0.5,0,0,20]});
        assert_eq!(quads(image), vec![([10., 20., 110., 100.], [0., 0., 2. * 64., 4. * 32.])]);
    }

    /// SliceScale: "the edges around the 9-slice will grow as if you'd uploaded a new version of the texture upscaled"
    #[test]
    fn a_slice_scale_grows_the_edges() {
        let image = |scale: f64| json!({"scaleType":"Slice","sliceCenter":[8,8,56,24],"sliceScale":scale});
        let corner = |scale: f64| quads(image(scale))[0];
        assert_eq!(corner(1.), ([10., 20., 18., 28.], [0., 0., 8., 8.]));
        assert_eq!(corner(2.), ([10., 20., 26., 36.], [0., 0., 8., 8.]));
    }

    /// UIGradient.Type, Scale and TileMode ("determines how the gradient varies across the parent GuiObject") hold for an
    /// image drawn into a CanvasGroup's texture as they do on the screen: there every image had a linear gradient at
    /// Scale 1, clamped
    #[test]
    fn a_grouped_image_keeps_its_gradients_type_scale_and_tiling() {
        let texture = TextureAsset { id: crate::assets::AssetId("white".into()), width: 4, height: 4, rgba: vec![255; 64].into(), coverage: false };
        let gradients = [
            json!({"type":"Radial","color":[[0,1,0,0],[1,0,0,1]]}),
            json!({"type":"Conical","color":[[0,1,0,0],[1,0,0,1]]}),
            json!({"type":"Elliptical","rotation":20,"color":[[0,1,0,0],[1,0,0,1]]}),
            json!({"scale":0.5,"tile":"Mirror","color":[[0,1,0,0],[1,0,0,1]]}),
            json!({"scale":0.5,"tile":"Repeat","color":[[0,1,0,0],[1,0,0,1]]}),
        ];
        let raw = [0., 0., 80., 60.];
        for gradient in gradients {
            let mesh = gradient_mesh(&gradient, raw, [255.; 3], 1., raw);
            let image = ImageGradient::new(&gradient, raw);
            for (x, y) in [(1.5, 30.5), (40.5, 30.5), (78.5, 2.5), (20.5, 50.5)] {
                let expected = mesh.at([x, y]);
                let found = image.at([x, y], x as i64, y as i64);
                for c in 0..3 {
                    assert!((found[c] * 255. - expected[c]).abs() < 1e-9, "{gradient} at {x}, {y}: {found:?} {expected:?}");
                }
            }
            // and through the group texture's drawing
            let node = json!({"image":{"color":[1,1,1],"transparency":0},"gradient":gradient});
            let rect = ImageRect { x: 0., y: 0., w: 80., h: 60., raw, snapped: true };
            let space = ImageSpace { l: 0., t: 0., sx: 1., sy: 1., nw: 80, nh: 60 };
            let grouped = prepare_texture_image(&node, &texture, rect, [0.; 4], space, 1., &mut ImageCache::default()).unwrap();
            let at = (30 * grouped.width as usize + 40) * 4;
            let centre = mesh.at([40.5, 30.5]);
            assert!((grouped.rgba[at] as f64 - centre[0]).abs() <= 1., "{gradient}: {} for {}", grouped.rgba[at], centre[0]);
        }
    }
}
