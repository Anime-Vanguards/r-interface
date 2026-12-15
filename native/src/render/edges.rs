//! How much of a pixel the edge of a rounded shape or a border stroke covers: one function per kind of edge.
//!
//! Everything the CPU rasterizes asks these (coverage.rs, groups.rs, images.rs, scene_draw.rs); uber.frag.glsl has the
//! same three, `cornerEdge`, `strokeOuterEdge` and `strokeInnerEdge`, for what the GPU draws. A pair must agree.
//!
//! `distance` is in device pixels, from the pixel's centre to the nearest point of the edge: below 0 on the painted
//! side, above 0 on the other side. The answer is the covered share of the pixel, 0 to 1.
//!
//! For now each is a plain hard edge: a pixel whose centre is on the painted side is covered, any other is not.
use super::coverage::quadrant_radius;

/// The edge of a filled rounded shape: a frame, an image, a CanvasGroup, or a shadow cut by its frame. `radius`: the
/// corner radius of the shape's quadrant the pixel is in, in device pixels (0: that corner is square).
pub fn corner_edge(distance: f64, radius: f64) -> f64 {
    let _ = radius;
    hard(distance)
}

/// The outer edge of a border stroke. `radius`: the outer edge's own corner radius in the pixel's quadrant, in device
/// pixels (0: square, mitred or bevelled); `width`: the stroke's width in device pixels; `pixel_scale`: device pixels
/// per GUI pixel.
pub fn stroke_outer_edge(distance: f64, radius: f64, width: f64, pixel_scale: f64) -> f64 {
    let _ = (radius, width, pixel_scale);
    hard(distance)
}

/// The inner edge of a border stroke, arguments as [`stroke_outer_edge`]'s (`radius`: the inner edge's own). The
/// painted side is the stroke's, so `distance` is above 0 in the hole.
pub fn stroke_inner_edge(distance: f64, radius: f64, width: f64, pixel_scale: f64) -> f64 {
    let _ = (radius, width, pixel_scale);
    hard(distance)
}

fn hard(distance: f64) -> f64 {
    if distance < 0.0 { 1.0 } else { 0.0 }
}

/// The signed distance from the point `p` to the outline of a box centred on the origin with half size `half` and
/// corner radii `radii` (top left, top right, bottom right, bottom left): below 0 inside.
pub fn rounded_box_distance(p: [f64; 2], half: [f64; 2], radii: [f64; 4]) -> f64 {
    box_distance(p, half, quadrant_radius(p[0], p[1], radii))
}

/// [`rounded_box_distance`] with the one radius of the quadrant `p` is in
pub fn box_distance(p: [f64; 2], half: [f64; 2], radius: f64) -> f64 {
    let (x, y) = (p[0].abs() - half[0] + radius, p[1].abs() - half[1] + radius);
    if x > 0.0 && y > 0.0 { x.hypot(y) - radius } else { x.max(y) - radius }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rounded_boxs_distance_is_below_zero_inside() {
        let (half, radii) = ([10.0, 6.0], [4.0, 0.0, 2.0, 4.0]);
        assert_eq!(rounded_box_distance([0.0, 0.0], half, radii), -6.0);
        assert_eq!(rounded_box_distance([12.0, 0.0], half, radii), 2.0);
        // the square corner's point, and the rounded one's, which is outside its arc
        assert_eq!(rounded_box_distance([10.0, -6.0], half, radii), 0.0);
        assert!(rounded_box_distance([-10.0, -6.0], half, radii) > 1.0);
    }
}
