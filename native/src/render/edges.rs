//! How much of a pixel the edge of a rounded shape or a border stroke covers: one function per kind of edge.
//!
//! Everything the CPU rasterizes asks these (coverage.rs, groups.rs, images.rs, scene_draw.rs); uber.frag.glsl has the
//! same `cornerEdge` for what the GPU draws, and the pair must agree. Border strokes are drawn by the CPU alone.
//!
//! `distance` is in device pixels, from the pixel's centre to the nearest point of the edge: below 0 on the painted
//! side, above 0 on the other side. The answer is the covered share of the pixel, 0 to 1.
//!
//! A stroke's edges are a ramp along the distance ([`stroke_edge`]) or cut hard, and its outer one can be a filled shape's
//! (coverage.rs says when). A filled shape's edge is a smoothstep over the distance's slope across the pixels
//! ([`corner_edge`]). Over a curved edge it counts pi/20 + 1/10 px^2 more than the shape's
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

/// How far right of and below its centre a pixel is tested against a hard edge that is no side of a quad (a bevel's cut;
/// geometry.rs grid_inside decides the sides), in device pixels (twice this to the right), so that a centre on a left or
/// top edge is inside the shape and one on a right or bottom edge is not
pub const TIE: f64 = 1.0 / 4096.0;

/// How far past its outer box a border stroke may draw where it draws past it at all, in device pixels for `scale` of them per
/// GUI pixel (UIScale leaves it as it is). At 1.25x the last pixel centre drawn lies 0.1248 px outside and the first one not
/// drawn 0.1271 px (turned square frames, data/studio/stroke-corners.json); at 1.5x every fringe pixel of the two 30 degree
/// squares in ui-draw/stroke-linejoin and rotation-nested fits 0.1505 to 0.1525 px; at 2x turned round frames stop short of 0.202
/// (data/studio/stroke-round-limit.luau)
pub fn stroke_margin(scale: f64) -> f64 {
    0.1005 * scale
}

/// [`stroke_margin`] for a border stroke with a square hole corner and a round outer one, whose radius is `radius` device
/// pixels (around a square frame, the stroke's reach). One of less than 1 + sqrt(1/2) GUI px, whose arc bows out less than
/// half a GUI pixel past its corner cut straight, stops at its box: around turned square frames at 1x, 1.25x and 2x those
/// of 1.690 to 1.706 GUI px do and those of 1.708 to 1.736 do not (data/studio/stroke-square-limit.luau). A stroke whose hole
/// has a round corner there has no such limit
pub fn soft_stroke_margin(radius: f64, scale: f64) -> f64 {
    if radius < (1.0 + std::f64::consts::FRAC_1_SQRT_2) * scale { 0.0 } else { stroke_margin(scale) }
}

/// The outer and the inner edge of a border stroke whose hole has round corners: the box filter's share of a pixel whose
/// centre is `distance` outside a straight edge, and the same ramp on a curve (0 for a distance that is not a number)
pub fn stroke_edge(distance: f64) -> f64 {
    if distance.is_nan() { 0.0 } else { (0.5 - distance).clamp(0.0, 1.0) }
}

/// A stroke's coverage from its outer shape's share of the pixel and its hole's, as Studio multiplies them. `most`: the most
/// of a pixel that the whole hole can fill ([`stroke_hole`]): beside a hole narrower than a pixel the ramp alone would
/// still see half a pixel of it.
pub fn stroke_cover(outer: f64, hole: f64, most: f64) -> f64 {
    outer * (1.0 - hole.min(most))
}

/// The most of one pixel, 0 to 1, that the hole of a border stroke can fill: the stroke reaches `inward` device pixels
/// into a box of half size `half`
pub fn stroke_hole(half: [f64; 2], inward: f64) -> f64 {
    half.iter().map(|h| (2.0 * (h - inward)).clamp(0.0, 1.0)).product()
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
