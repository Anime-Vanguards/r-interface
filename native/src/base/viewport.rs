//! The screen and ViewportFrame requests shared by export, asset resolution and drawing.
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    /// The device scale the scene's text was laid out and its glyphs rasterized at (`glyphScale`, `--glyph-scale`);
    /// `scale` when the scene has none. Its text is drawn at that scale and magnified to `scale`.
    pub glyph_scale: f64,
    /// The width and height of the screen this is the top left part of (`screen`, `--camera`: a picture that is compared with
    /// a part of Studio's viewport); its own when the scene has none, and never less
    pub screen: [f64; 2],
}

impl Viewport {
    /// A scene header's `viewport` (its defaults where a field is missing or not a positive number)
    pub fn of(v: Option<&Value>) -> Viewport {
        let d = Viewport::default();
        let positive = |key: &str, fallback: f64| {
            v.and_then(|v| v.get(key))
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite() && *n > 0.0)
                .unwrap_or(fallback)
        };
        let scale = positive("scale", d.scale);
        let own = [positive("width", d.width), positive("height", d.height)];
        let screen = v.and_then(|v| v.get("screen"));
        Viewport {
            width: own[0],
            height: own[1],
            scale,
            glyph_scale: positive("glyphScale", scale),
            screen: std::array::from_fn(|i| screen.and_then(|v| v.get(i)).and_then(Value::as_f64).filter(|n| n.is_finite()).map_or(own[i], |n| n.max(own[i]))),
        }
    }
    /// The frame's size in device pixels, as the renderer draws it
    pub fn device_size(&self) -> (u32, u32) {
        ((self.width * self.scale).round().max(1.) as u32, (self.height * self.scale).round().max(1.) as u32)
    }
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            width: 1200.0,
            height: 900.0,
            scale: 1.5,
            glyph_scale: 1.5,
            screen: [1200.0, 900.0],
        }
    }
}

/// A layer's pass: Roblox draws the PlayerGui pass (`playerGui: true`: a play run's story gui, touch buttons,
/// `--all-layers`' layers) under CoreGui's, whatever their DisplayOrders; layers sort by pass, then DisplayOrder.
#[doc(hidden)]
pub fn layer_pass(layer: &Value) -> u8 {
    if layer.get("playerGui").and_then(Value::as_bool) == Some(true) { 0 } else { 1 }
}

#[doc(hidden)]
pub fn viewport_slot(uri: &str) -> Option<&str> {
    uri.strip_prefix("r-interface-viewport://")?.split_once('/').map(|(slot, _)| slot)
}

/// The graphics quality level a ViewportFrame is drawn for unless something says otherwise: the highest, which Studio
/// and a fast client are at.
pub const TOP_QUALITY: u32 = 21;

/// The graphics quality level this run's ViewportFrames are drawn for: `R_INTERFACE_VIEWPORT_QUALITY`, the level that
/// `r-interface compare` read from the Studio it captured (cli/compare.mjs), else [`TOP_QUALITY`].
pub fn viewport_quality() -> u32 {
    quality_level(crate::engine::env::var("R_INTERFACE_VIEWPORT_QUALITY").as_deref())
}

pub fn quality_level(value: Option<&str>) -> u32 {
    value.and_then(|value| value.trim().parse().ok()).filter(|level| (1..=TOP_QUALITY).contains(level)).unwrap_or(TOP_QUALITY)
}

/// The graphics quality level and device scale ViewportFrames are seen at. r-object picks a picture's edge samples by
/// them, as Roblox does (its docs/viewport-worker.md).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportSeen {
    quality: u32,
    device_scale: f64,
}

impl ViewportSeen {
    /// At a render's GUI scale. The worker refuses a scale outside 0..8, and the picture would be lost: one past either
    /// end is sent as that end (every scale from 2 up draws alike), one that is no scale as 1.
    pub fn at(scale: f64, quality: u32) -> Self {
        let device_scale = if scale.is_finite() && scale > 0.0 { scale.clamp(0.01, 8.0) } else { 1.0 };
        Self { quality, device_scale }
    }
}

/// The picture's uri when `node` is a ViewportFrame whose picture is one of `images`
pub fn viewport_request<'a>(node: &'a Value, images: &[String]) -> Option<&'a str> {
    let uri = node["image"]["uri"].as_str()?;
    (uri.starts_with("r-interface-viewport://") && images.iter().any(|image| image == uri) && node["viewport"].is_object()).then_some(uri)
}

/// The snapshots of the ViewportFrames whose images are asked for, by URI, as the 3D worker takes them: what the engine
/// exported (engine/export/viewport.rs), with the quality level and device scale they are seen at. Those two are the
/// render's, not the scene's, so the exported snapshot and the URI made of it stay the same at every level.
pub fn viewport_requests<'a>(nodes: impl Iterator<Item = &'a Value>, images: &[String], seen: ViewportSeen) -> Value {
    let mut requests = serde_json::Map::new();
    for node in nodes {
        if let Some(uri) = viewport_request(node, images) {
            let mut snapshot = node["viewport"].clone();
            snapshot["quality"] = json!(seen.quality);
            snapshot["deviceScale"] = json!(seen.device_scale);
            requests.insert(uri.into(), snapshot);
        }
    }
    Value::Object(requests)
}
