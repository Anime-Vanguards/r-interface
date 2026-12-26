//! How much of a pixel the edge of a rounded shape or a border stroke covers: one function per kind of edge.
//!
//! Everything the CPU rasterizes asks these (coverage.rs, groups.rs, images.rs, scene_draw.rs); uber.frag.glsl has the
//! same, `cornerEdge`, `strokeOuterEdge`, `strokeInnerEdge`, `strokeCover` and `strokeHole`, for what the GPU draws. A
//! pair must agree.
//!
//! `distance` is in device pixels, from the pixel's centre to the nearest point of the edge: below 0 on the painted
//! side, above 0 on the other side. The answer is the covered share of the pixel, 0 to 1.
//!
//! A stroke's edges are a unit square seen through a box filter: the share of it on the painted side of a straight edge
//! along a pixel row or column is exactly `0.5 - distance`, clamped to 0 to 1, and the same ramp along the distance is
//! the estimate at any other angle or on a curve. A filled shape's edge is Studio's: a smoothstep over the distance's
//! slope across the pixels ([`corner_edge`]). Over a curved edge it counts pi/20 + 1/10 px^2 more than the shape's
//! area per full turn of the outline: the outer half of the ramp lies on a longer arc than the inner half.
use super::coverage::quadrant_radius;

/// The edge of a filled rounded shape: a frame, an image, a CanvasGroup, or a shadow cut by its frame. `slope`: how much
/// the distance changes over one pixel across plus one pixel down, |dd/dx| + |dd/dy| (a GPU's fwidth): 1 beside a side
/// along a row or column, up to sqrt 2 where the outline runs at 45 degrees ([`box_slope`]). Studio's corner is a
/// smoothstep from 1 to 0 over that slope, centred on the outline: on ui-draw/corner-radius-sweep (radii 8 to 256 at
/// 1.5x, a blue fill on black) it is within 2/255 of 99.7% of 2385 edge pixels, mean error 0.0004, where the plain ramp
/// is within 2/255 of 62% (mean 0.013) and a box filter's true share of 63%. The 10-90% width is the same at every
/// radius: the outline's distance, not a texture of the corner.
pub fn corner_edge(distance: f64, slope: f64) -> f64 {
    if distance.is_nan() {
        return 0.0;
    }
    let slope = if slope.is_finite() && slope > 0.0 { slope } else { 1.0 };
    let t = (0.5 - distance / slope).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The unit direction in which [`box_distance`] grows at `p`, in the box's axes: away from the corner's centre in a
/// round corner (or from a square corner's point, past it), else straight out of the nearer side
pub fn box_gradient(p: [f64; 2], half: [f64; 2], radius: f64) -> [f64; 2] {
    let (x, y) = (p[0].abs() - half[0] + radius, p[1].abs() - half[1] + radius);
    let g = if x > 0.0 && y > 0.0 {
        let length = x.hypot(y);
        [x / length, y / length]
    } else if x > y {
        [1.0, 0.0]
    } else {
        [0.0, 1.0]
    };
    [g[0].copysign(p[0]), g[1].copysign(p[1])]
}

/// [`corner_edge`]'s slope for the rounded box (`half`, `radii`) at `p`, a point in the box's units: `across` and `down`
/// are how far that point moves, in the box's units, for one device pixel across and one down, and `unit` how many of
/// the box's units a device pixel's distance is
pub fn box_slope(p: [f64; 2], half: [f64; 2], radii: [f64; 4], across: [f64; 2], down: [f64; 2], unit: f64) -> f64 {
    let g = box_gradient(p, half, quadrant_radius(p[0], p[1], radii));
    ((g[0] * across[0] + g[1] * across[1]).abs() + (g[0] * down[0] + g[1] * down[1]).abs()) / unit
}

/// The coverage of the rounded box (`half`, `radii`) at `p`, the pixel centre in the box's units, unturned and unscaled
/// (one unit a device pixel)
#[cfg(test)]
pub fn rounded_box_edge(p: [f64; 2], half: [f64; 2], radii: [f64; 4]) -> f64 {
    corner_edge(rounded_box_distance(p, half, radii), box_slope(p, half, radii, [1.0, 0.0], [0.0, 1.0], 1.0))
}


/// The outer edge of a border stroke. `radius`: the outer edge's own corner radius in the pixel's quadrant, in device
/// pixels (0: square, mitred or bevelled); `width`: the stroke's width in device pixels; `pixel_scale`: device pixels
/// per GUI pixel. Each edge of a stroke is the plain ramp: a stroke thinner than a pixel keeps its true area through
/// [`stroke_cover`], which takes the hole away from the outer shape.
pub fn stroke_outer_edge(distance: f64, radius: f64, width: f64, pixel_scale: f64) -> f64 {
    let _ = (radius, width, pixel_scale);
    ramp(distance)
}

/// How far right of and below its centre a pixel is tested against a hard edge that is no side of a quad (a bevel's cut;
/// geometry.rs grid_inside decides the sides), in device pixels (twice this to the right), so that a centre on a left or
/// top edge is inside the shape and one on a right or bottom edge is not
pub const TIE: f64 = 1.0 / 4096.0;

/// How far past its outer box a Round border stroke around a square frame may draw, in device pixels, when it reaches
/// `outward` of them out of the frame. Measured at 1.5x: a reach of 0.75 to 2.25 px stops at the box, one of 4.5 px or
/// more goes past it, and one of 3 px fits both. With the box's corners on the 1/256 px grid, every fringe pixel of the two
/// 30 degree squares in ui-draw/stroke-linejoin and rotation-nested fits 0.1505 to 0.1525 px: this is the middle
pub fn stroke_margin(outward: f64) -> f64 {
    if outward < 2.625 { 0.0 } else { 0.1515 }
}

/// The inner edge of a border stroke, arguments as [`stroke_outer_edge`]'s (`radius`: the inner edge's own). The
/// painted side is the stroke's, so `distance` is above 0 in the hole.
pub fn stroke_inner_edge(distance: f64, radius: f64, width: f64, pixel_scale: f64) -> f64 {
    let _ = (radius, width, pixel_scale);
    ramp(distance)
}

/// A stroke's coverage from its outer edge's answer and its inner edge's: the outer shape's share of the pixel less
/// the hole's (`1 - inner`). Where the two edges run side by side this is the band's exact share however thin it is
/// (their product, which it replaces, gave a quarter-pixel line centred on a pixel 0.39 of it); where the hole reaches
/// past the outer shape (a square hole in a round corner) it stops at 0. `hole`: the most of a pixel that the whole hole
/// can fill ([`stroke_hole`]): beside a hole narrower than a pixel, or one that the stroke has closed, the ramp alone
/// would still see half a pixel of it.
pub fn stroke_cover(outer: f64, inner: f64, hole: f64) -> f64 {
    (outer - (1.0 - inner).min(hole)).max(0.0)
}

/// The most of one pixel, 0 to 1, that the hole of a border stroke can fill: the stroke reaches `inward` device pixels
/// into a box of half size `half`, and with `cut` its inner corners are bevelled (a hole that the cuts have made a
/// diamond is as wide as the gap between two of them)
pub fn stroke_hole(half: [f64; 2], inward: f64, cut: bool) -> f64 {
    let side = |h: f64| (2.0 * (h - inward)).clamp(0.0, 1.0);
    let most = side(half[0]) * side(half[1]);
    let gap = ((half[0] + half[1] - 3.0 * inward) * std::f64::consts::SQRT_2).clamp(0.0, 1.0);
    if cut { most.min(gap * gap) } else { most }
}

/// The box filter's share of a pixel whose centre is `distance` from a straight edge (0 for a distance that is not a
/// number)
fn ramp(distance: f64) -> f64 {
    if distance.is_nan() { 0.0 } else { (0.5 - distance).clamp(0.0, 1.0) }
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

#[cfg(test)]
#[path = "edges_tests.rs"]
mod shape_tests;
