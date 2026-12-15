//! What a UIShadow paints: the shadow of a rounded box, blurred by BlurRadius. Every shadow the renderer draws asks these
//! functions (scene_draw.rs's layers, also the ones their frame cuts, and text.rs's underlines), and the shadow of a
//! text's glyphs (Mode = Text) asks `glow_share`; the shader draws none.
//!
//! For now a shadow is its shape with a plain hard edge, whatever its blur.
use super::edges::rounded_box_distance;

/// How far past its box's sides a shadow of `blur` (BlurRadius in device pixels) can paint, in device pixels: its layer
/// is this much larger on every side.
pub fn shadow_reach(blur: f64) -> f64 {
    blur
}

/// The share of its full strength, 0 to 1, that a shadow has at the point `p` from its box's centre. `half`: half the
/// box's size; `radii`: its corner radii (top left, top right, bottom right, bottom left); `blur`: BlurRadius. All in
/// device pixels. An inner shadow paints what this leaves: 1 less the share of its hole.
pub fn shadow_share(p: [f64; 2], half: [f64; 2], radii: [f64; 4], blur: f64) -> f64 {
    let _ = blur;
    if rounded_box_distance(p, half, radii) < 0.0 { 1.0 } else { 0.0 }
}

/// How far past a glyph's outline the shadow of a text (Mode = Text) can paint, in device pixels, for a `blur` of
/// BlurRadius in device pixels.
pub fn glow_reach(blur: f64) -> f64 {
    blur
}

/// The share of its full strength, 0 to 1, that the shadow of a glyph has at `distance` device pixels from the glyph's
/// outline (below 0 inside the glyph). `blur`: BlurRadius in device pixels.
pub fn glow_share(distance: f64, blur: f64) -> f64 {
    let _ = blur;
    if distance < 0.0 { 1.0 } else { 0.0 }
}

/// A shadow's alpha byte at a pixel: its share there (cut by its frame's edge if it is) times its opacity
pub fn shadow_byte(share: f64, opacity: f64) -> u8 {
    (share * opacity * 255.0).round().clamp(0.0, 255.0) as u8
}
