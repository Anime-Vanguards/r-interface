//! The edges of rounded shapes and border strokes: the edge functions, a corner's shader twin, and the shapes they make.
use super::super::coverage::{
    corner_blocks_enabled, corner_coverage, corner_values, own_side, place_stroke, quadrant_radius, stroke_alpha_byte, stroke_follows_blocks, stroke_reach,
    turned_corner_value,
};
use super::super::geometry::{IDENTITY, Rect, Transform, grid_span, invert};
use super::super::shader_eval::{Shader, Value};
use super::*;

/// The coverage of a stroke at `position` (coverage.rs border_stroke_alpha)
#[allow(clippy::too_many_arguments)]
fn border_stroke_alpha(
    rect: Rect, radii: [f64; 4], limit: f64, width: f64, position: &str, joins: &str, grid: [i32; 2], size: [u32; 2], to_local: Transform, scale: f64,
) -> Vec<f32> {
    super::super::coverage::border_stroke_alpha(rect, radii, limit, width, stroke_reach(position, width), joins, grid, size, to_local, scale)
}

const POSITIONS: [&str; 3] = ["Outer", "Center", "Inner"];
const JOINS: [&str; 3] = ["Round", "Bevel", "Miter"];
const SCALES: [f64; 4] = [1.0, 1.5, 2.0, 3.0];

/// Distances from 4 px inside an edge to 4 px outside it
fn distances() -> impl Iterator<Item = f64> {
    (-1024..=1024).map(|k| k as f64 / 256.0)
}

/// A border stroke's shape in device pixels, and the pixels it is asked for
struct Stroke {
    rect: Rect,
    radii: [f64; 4],
    width: f64,
    position: &'static str,
    joins: &'static str,
    scale: f64,
    grid: [i32; 2],
    size: [u32; 2],
}

impl Stroke {
    /// A 24.5 x 18 stroke at (3.25, 4.5), `scale` times as large, with `radii` and `width` in GUI pixels: at each of
    /// SCALES its straight edges lie on sixteenths of a device pixel. Its pixels reach 2 px past it, as a layer's do
    fn new(radii: [f64; 4], width: f64, position: &'static str, joins: &'static str, scale: f64) -> Self {
        let rect = Rect::new(3.25 * scale, 4.5 * scale, 24.5 * scale, 18.0 * scale);
        let out = width * scale + 2.0;
        let grid = [(rect.x - out).floor() as i32, (rect.y - out).floor() as i32];
        let size = [((rect.x + rect.w + out).ceil() as i32 - grid[0]) as u32, ((rect.y + rect.h + out).ceil() as i32 - grid[1]) as u32];
        Self { rect, radii: radii.map(|r| r * scale), width: width * scale, position, joins, scale, grid, size }
    }
    fn limit(&self) -> f64 {
        self.rect.w.min(self.rect.h) / 2.0
    }
    fn alpha(&self) -> Vec<f32> {
        border_stroke_alpha(
            self.rect, self.radii, self.limit(), self.width, self.position, self.joins, self.grid, self.size, IDENTITY, self.scale,
        )
    }
    /// How far the stroke reaches out of its rect and into it
    fn reach(&self) -> (f64, f64) {
        match self.position {
            "Inner" => (0.0, self.width),
            "Center" => (self.width / 2.0, self.width / 2.0),
            _ => (self.width, 0.0),
        }
    }
    /// The share of each pixel that the shape covers, counted on 16 x 16 points of it: whether a point is in the
    /// stroke is drawn from what Position and LineJoinMode mean, without the code under test
    fn counted(&self) -> Vec<f64> {
        let radii = self.radii.map(|r| r.min(self.limit()));
        let (outward, inward) = self.reach();
        let (hw, hh) = (self.rect.w / 2.0, self.rect.h / 2.0);
        let mut out = Vec::new();
        for j in 0..self.size[1] {
            for i in 0..self.size[0] {
                let mut hits = 0;
                for k in 0..256 {
                    let x = self.grid[0] as f64 + i as f64 + (k % 16) as f64 / 16.0 + 1.0 / 32.0 - self.rect.x - hw;
                    let y = self.grid[1] as f64 + j as f64 + (k / 16) as f64 / 16.0 + 1.0 / 32.0 - self.rect.y - hh;
                    let r = radii[match (y < 0.0, x < 0.0) {
                        (true, true) => 0,
                        (true, false) => 1,
                        (false, false) => 2,
                        (false, true) => 3,
                    }];
                    // How far inside the rect's nearest two sides the point is
                    let (u, v) = (hw - x.abs(), hh - y.abs());
                    // In the box whose sides lie `grow` outside the rect's, with corners of radius `round`
                    let in_box = |grow: f64, round: f64| {
                        let (a, b) = (u + grow, v + grow);
                        a > 0.0 && b > 0.0 && (a >= round || b >= round || (a - round).powi(2) + (b - round).powi(2) < round * round)
                    };
                    let (painted, hole) = match (self.joins, self.position) {
                        ("Round", _) => (in_box(outward, r + outward), in_box(-inward, (r - inward).max(0.0))),
                        // An inner stroke's outside is the frame's own edge, its joins are the hole's
                        ("Miter", "Inner") => (in_box(0.0, r), in_box(-inward, 0.0)),
                        ("Miter", _) => (in_box(outward, 0.0), in_box(-inward, (r - inward).max(0.0))),
                        // (its bevels are as long as the stroke is wide, and beside a round frame at most half the hole's side;
                        // a square corner beside round ones has none)
                        ("Bevel", "Inner") => {
                            let legs = if r > 0.0 || self.is_square() { inward.min(hw - inward).min(hh - inward) } else { 0.0 };
                            (in_box(0.0, r), in_box(-inward, 0.0) && u + v > 2.0 * inward + legs)
                        }
                        // The bevel cuts the stroke's outer corner off
                        _ => {
                            let legs = if r == 0.0 && self.position == "Center" { outward } else { self.width };
                            (in_box(outward, 0.0) && u + v + 2.0 * outward > legs, in_box(-inward, (r - inward).max(0.0)))
                        }
                    };
                    hits += usize::from(painted && !hole);
                }
                out.push(hits as f64 / 256.0);
            }
        }
        out
    }
    /// Whether the stroke goes round a square frame, whose strokes Studio cuts by pixel centres (coverage.rs FrameStroke)
    fn is_square(&self) -> bool {
        self.radii == [0.0; 4]
    }
    fn name(&self) -> String {
        format!("{} {} {} px of {:?} at {}x", self.position, self.joins, self.width, self.radii, self.scale)
    }
}

/// Widths in GUI pixels (under a device pixel at every scale, one, and wider than the radii) with the radii they go round
fn strokes() -> Vec<Stroke> {
    let mut out = Vec::new();
    for scale in SCALES {
        for position in POSITIONS {
            for joins in JOINS {
                for width in [0.25, 1.0, 2.5, 7.0] {
                    for radii in [[0.0; 4], [5.0; 4], [9.0, 0.0, 2.5, 6.0]] {
                        out.push(Stroke::new(radii, width, position, joins, scale));
                    }
                }
            }
        }
    }
    out
}

fn assert_ramp(name: &str, edge: impl Fn(f64) -> f64) {
    let mut last = 1.0;
    for d in distances() {
        let covered = edge(d);
        assert!((0.0..=1.0).contains(&covered), "{name}: {covered} at {d}");
        assert!(covered <= last, "{name}: {covered} at {d} after {last} farther in");
        if d <= -1.0 {
            assert_eq!(covered, 1.0, "{name} well inside, at {d}");
        }
        if d >= 1.0 {
            assert_eq!(covered, 0.0, "{name} well outside, at {d}");
        }
        last = covered;
    }
    assert_eq!(edge(0.0), 0.5, "{name}: an edge through the pixel's centre covers half of it");
}

#[test]
fn an_edge_covers_all_inside_nothing_outside_and_never_less_farther_in() {
    assert_ramp("a stroke's edge", stroke_edge);
    // A filled shape's edge over every slope a distance can have across a pixel: 1 along a row, sqrt 2 at 45 degrees
    for slope in [1.0, 1.1, 1.25, std::f64::consts::SQRT_2] {
        assert_ramp(&format!("corner, slope {slope}"), |d| corner_edge(d, slope));
    }
    assert_eq!(corner_edge(f64::NAN, 1.0), 0.0);
    assert_eq!(corner_edge(-0.25, 0.0), corner_edge(-0.25, 1.0), "a slope of 0 is taken as 1");
}

/// Studio's rounded corner is a smoothstep over the slope of the distance (ui-draw/corner-radius-sweep 2026-12-19 at 1.5x):
/// an edge along a row ramps from 0.5 - d through a smoothstep, one at 45 degrees over sqrt 2 px
#[test]
fn a_corner_edge_is_a_smoothstep_over_its_slope() {
    assert_eq!(corner_edge(0.0, 1.0), 0.5);
    assert_eq!(corner_edge(-0.5, 1.0), 1.0);
    assert_eq!(corner_edge(0.5, 1.0), 0.0);
    assert!((corner_edge(-0.25, 1.0) - 0.84375).abs() < 1e-12, "{}", corner_edge(-0.25, 1.0));
    let diagonal = std::f64::consts::SQRT_2;
    assert!(corner_edge(0.6, diagonal) > 0.0 && corner_edge(0.75, diagonal) == 0.0, "at 45 degrees the edge reaches 0.707 px out");
    // The slope of a round corner's distance: 1 beside its sides, sqrt 2 halfway round
    let (half, radii) = ([20.0, 20.0], [10.0; 4]);
    let side = box_slope([0.0, -20.0], half, radii, [1.0, 0.0], [0.0, 1.0], 1.0);
    let middle = 10.0 + 10.0 * std::f64::consts::FRAC_1_SQRT_2;
    let round = box_slope([-middle, -middle], half, radii, [1.0, 0.0], [0.0, 1.0], 1.0);
    assert!((side - 1.0).abs() < 1e-12 && (round - diagonal).abs() < 1e-12, "{side} {round}");
    // Turned 45 degrees, the side runs diagonally across the pixels
    let (c, sn) = (std::f64::consts::FRAC_1_SQRT_2, std::f64::consts::FRAC_1_SQRT_2);
    let turned = box_slope([0.0, -20.0], half, radii, [c, -sn], [sn, c], 1.0);
    assert!((turned - diagonal).abs() < 1e-12, "{turned}");
}

/// A shader edge and its Rust twin, given the same single-precision numbers, agree to a millionth
#[test]
fn the_shader_has_the_same_edges() {
    let shader = Shader::fragment();
    let mut compared = 0;
    let mut same = |name: &str, args: &[f32], rust: f64| {
        let args: Vec<_> = args.iter().map(|v| (*v).into()).collect();
        let glsl = shader.float(name, &args) as f64;
        assert!((glsl - rust).abs() <= 1e-6, "{name}{args:?}: {glsl} in the shader, {rust} in Rust");
        compared += 1;
    };
    for slope in [0.0f32, 0.3, 1.0, 1.25, 1.4, 6.5] {
        for d in distances().chain([-0.3, -0.1, 0.1, 0.7]).map(|d| d as f32) {
            same("cornerEdge", &[d, slope], corner_edge(d as f64, slope as f64));
        }
    }
    assert!(compared > 10_000, "{compared} answers compared");
    // The whole corner too: the distance and the quarter's radius that the shader works out for itself
    let (half, radii) = ([20.5, 13.25], [0.0, 3.0, 13.25, 7.5]);
    // In the quarter of a corner of radius 0 a turned shape's edge is hard (its caller cuts it at the quad)
    let square = |p: [f64; 2], own: [f64; 2]| {
        let inside = p[0].abs() - half[0] < 0.5 && p[1].abs() - half[1] < 0.5;
        (quadrant_radius(own[0], own[1], radii) <= 0.0).then_some(if inside { 1.0 } else { 0.0 })
    };
    // A turned fill's corner in the shader takes its slope per 2 x 2 block of screen pixels, as a turned gradient's fill does on
    // the CPU (turned_corner_value), centred on (40.25, 30) or on a pixel's centre, where many lie on a line between two quarters
    for turn in [0.0_f64, 8f64.recip().atan().to_degrees(), 30.0, 90.0, -65.0, 180.0] {
        let (s, c) = turn.to_radians().sin_cos();
        let m = [c, -s, s, c];
        let side = own_side([m[0], m[1], m[2], m[3], 0.0, 0.0]);
        let shaders = shader.floats("ownSide", &[m.map(|v| v as f32).into()]);
        assert_eq!(shaders, side.map(|v| v.signum() as f32), "at {turn} degrees");
        // (a line that isn't level has its other side to the right)
        assert!((0..2).all(|k| m[k].abs() < 1e-6 || side[k] * m[k] > 0.0), "at {turn} degrees: {side:?}");
        for centre in [[40.25, 30.0], [40.5, 30.5]] {
            let place = |i: i64, j: i64| {
                let d = [i as f64 + 0.5 - centre[0], j as f64 + 0.5 - centre[1]];
                [m[0] * d[0] + m[2] * d[1], m[1] * d[0] + m[3] * d[1]]
            };
            for k in 0..80 * 60 {
                let at = [k % 80, k / 80];
                let p = place(at[0], at[1]);
                let args = [
                    p.map(|v| v as f32).into(),
                    m.map(|v| v as f32).into(),
                    [0.0f32, 0.0, centre[0] as f32, centre[1] as f32].into(),
                    at.map(|v| v as f32 + 0.5).into(),
                    half.map(|v| v as f32).into(),
                    radii.map(|v| v as f32).into(),
                ];
                let glsl = shader.float("cornerCoverageBlock", &args) as f64;
                let own = [p[0] + side[0], p[1] + side[1]];
                let covered = square(p, own).unwrap_or_else(|| turned_corner_value(at, half, quadrant_radius(own[0], own[1], radii), place, Some([0, 0])));
                assert!((glsl - covered).abs() <= 1e-4, "{glsl} in the shader, {covered} on the CPU at {at:?}, turned {turn}");
            }
        }
    }
    // The exact slope in the screen's axes (R_INTERFACE_CORNER_BLOCKS=0), turned 30 degrees: as box_slope takes it
    let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let m = [c, -sn, sn, c];
    for k in 0..60 * 40 {
        let p = [(k % 60) as f64 - 29.6, (k / 60) as f64 - 19.7];
        let rust = corner_edge(rounded_box_distance(p, half, radii), box_slope(p, half, radii, [m[0], m[1]], [m[2], m[3]], 1.0));
        let args = [p.map(|v| v as f32).into(), m.map(|v| v as f32).into(), half.map(|v| v as f32).into(), radii.map(|v| v as f32).into()];
        let glsl = shader.float("cornerCoverageScreen", &args) as f64;
        let rust = square(p, p).unwrap_or(rust);
        assert!((glsl - rust).abs() <= 1e-5, "{glsl} in the shader, {rust} in Rust at {p:?}");
    }
}

/// `values` of a `w` wide field, its columns the other way round
fn mirrored<T: Copy>(values: &[T], w: usize) -> Vec<T> {
    values.chunks_exact(w).flat_map(|row| row.iter().rev().copied()).collect()
}

/// `values` of a `w` wide field, turned a quarter clockwise
fn turned<T: Copy>(values: &[T], w: usize) -> Vec<T> {
    let h = values.len() / w;
    (0..w).flat_map(|i| (0..h).rev().map(move |j| (i, j))).map(|(i, j)| values[j * w + i]).collect()
}

fn mirrored_radii([tl, tr, br, bl]: [f64; 4]) -> [f64; 4] {
    [tr, tl, bl, br]
}

fn turned_radii([tl, tr, br, bl]: [f64; 4]) -> [f64; 4] {
    [bl, tl, tr, br]
}

#[test]
fn a_mirrored_or_turned_shape_has_the_same_edges() {
    for (w, h) in [(40u32, 29u32), (17, 33), (24, 24)] {
        for radii in [[6.0; 4], [0.0, 3.5, 8.25, 1.0], [8.0, 8.0, 0.0, 0.0]] {
            let (plain, name) = (corner_coverage(w, h, radii), format!("{w}x{h} {radii:?}"));
            assert!(plain.iter().any(|v| *v > 0.0 && *v < 1.0), "{name} has soft pixels");
            assert_eq!(corner_coverage(w, h, mirrored_radii(radii)), mirrored(&plain, w as usize), "{name} mirrored");
            let (mut field, mut radii, mut size) = (plain, radii, [w, h]);
            for quarter in 1..=4 {
                (field, radii, size) = (turned(&field, size[0] as usize), turned_radii(radii), [size[1], size[0]]);
                assert_eq!(corner_coverage(size[0], size[1], radii), field, "{name} after {quarter} quarter turns");
            }
        }
    }
    for position in POSITIONS {
        for joins in JOINS {
            for radii in [[0.0; 4], [7.0, 0.0, 2.5, 4.0], [7.0, 4.0, 5.5, 6.0]] {
                // (a soft outer edge beside a square corner of the hole follows the screen's 2 x 2 blocks, which a mirror does
                // not keep)
                let inward = [0.0, 1.25, 2.5][POSITIONS.iter().position(|p| *p == position).unwrap()];
                if stroke_follows_blocks(radii, 13.0, [2.5 - inward, inward], joins) {
                    continue;
                }
                // (a 50 x 40 field with the rect at (6.1875, 5.375), 31.5 x 25.25: no hard edge, cut or middle goes through a pixel's
                // centre)
                let alpha = |rect: Rect, radii: [f64; 4], size: [u32; 2]| {
                    border_stroke_alpha(rect, radii, 13.0, 2.5, position, joins, [0, 0], size, IDENTITY, 1.0)
                };
                let (x, y, w, h) = (6.1875, 5.375, 31.5, 25.25);
                let plain = alpha(Rect::new(x, y, w, h), radii, [50, 40]);
                let mirror = alpha(Rect::new(50.0 - x - w, y, w, h), mirrored_radii(radii), [50, 40]);
                assert_eq!(mirror, mirrored(&plain, 50), "{position} {joins} {radii:?} mirrored");
                let turn = alpha(Rect::new(40.0 - y - h, x, h, w), turned_radii(radii), [40, 50]);
                assert_eq!(turn, turned(&plain, 50), "{position} {joins} {radii:?} turned");
            }
        }
    }
}

#[test]
fn moving_a_shape_by_whole_pixels_moves_its_edges() {
    let radii = [5.0, 0.0, 9.5, 2.0];
    // (strokes of which moving by one pixel changes the edges, and those it doesn't)
    let mut moved = [0, 0];
    for [fx, fy] in [[0.0, 0.0], [0.375, 0.5], [0.0625, 0.8125]] {
        let half = [17.25, 12.0];
        let at = |move_x: f64, move_y: f64| {
            let centre = [24.0 + fx + move_x, 18.0 + fy + move_y];
            let from = [move_x as i64, move_y as i64];
            corner_values(from, [48, 36], half, radii, |i, j| [i as f64 + 0.5 - centre[0], j as f64 + 0.5 - centre[1]], 1.0)
        };
        let stroke = |radii: [f64; 4], move_x: f64, move_y: f64, position: &str, joins: &str| {
            let rect = Rect::new(8.0 + fx + move_x, 7.0 + fy + move_y, 30.5, 21.0);
            let grid = [move_x as i32, move_y as i32];
            border_stroke_alpha(rect, radii, 10.5, 1.5, position, joins, grid, [48, 36], IDENTITY, 1.5)
        };
        let still = at(0.0, 0.0);
        assert!(still.iter().any(|v| *v > 0.0 && *v < 1.0));
        for [mx, my] in [[1.0, 0.0], [-7.0, 12.0], [1913.0, -1.0], [-300.0, 4096.0]] {
            assert_eq!(at(mx, my), still, "a fill at {fx}, {fy} moved by {mx}, {my}");
            for position in POSITIONS {
                for joins in JOINS {
                    for radii in [radii, [5.0, 3.0, 9.5, 2.0], [0.0; 4]] {
                        let name = format!("{position} {joins} stroke of {radii:?} at {fx}, {fy} moved by {mx}, {my}");
                        let still = stroke(radii, 0.0, 0.0, position, joins);
                        // By whole 2 x 2 blocks of pixels, and by the pixel where it doesn't follow them
                        assert_eq!(stroke(radii, 2.0 * mx, 2.0 * my, position, joins), still, "{name}, twice");
                        let same = stroke(radii, mx, my, position, joins) == still;
                        let inward = [0.0, 0.75, 1.5][POSITIONS.iter().position(|p| *p == position).unwrap()];
                        let follows = stroke_follows_blocks(radii, 10.5, [1.5 - inward, inward], joins);
                        assert!(same || follows, "{name}");
                        moved[usize::from(same)] += 1;
                    }
                }
            }
        }
    }
    assert!((moved[0] > 40 || !corner_blocks_enabled()) && moved[1] > 100, "{moved:?}");
}

/// How far a filled rounded shape's total coverage may be from its area, in square pixels: for each corner of radius r,
/// 0.25 + 0.009 r. Its edge (corner_edge: a smoothstep over the slope) counts pi/80 + 1/40 = 0.064 too much a round corner
/// on average (CORNER_BIAS), and summed at pixel centres a corner's total goes up and down with its place between pixels,
/// by more the longer its arc: over radii 0.5 to 100 px at four places between pixels, the largest is 0.25 + 0.0087 r a
/// corner (0.13 at 4 px, 0.32 at 32, 0.89 at 90.5). The plain ramp's grows with the radius too (0.43 at 50 px).
fn filled_area_tolerance(radii: [f64; 4]) -> f64 {
    radii.iter().map(|r| 0.25 + 0.009 * r).sum()
}

/// What a filled shape's straight sides may add to that between pixels, in square pixels: 0.0962 for each pixel of side,
/// the most the smoothstep's 3t^2 - 2t^3 is ever from t (at t = 0.211). Along a side at a pixel boundary every pixel is whole
/// or empty; one between pixels covers each pixel it crosses by S(t), not t: ui-draw/uiscale-draw and corner-offset-radii,
/// whose frames sit between pixels, match Studio to the pixel this way. Over every place between pixels it evens out
/// (a_rounded_shapes_coverage_is_its_area_on_average).
const SIDE_SAMPLING: f64 = 0.0962;

/// What the edge counts too much on average: for a round corner, and for a square one. A round corner's is
/// pi/80 + 1/40 (the smoothstep's first moment, 1/40 of the slope squared, over a quarter turn of a slope of
/// |cos| + |sin|); a square one's, integrated numerically, 0.05713.
const CORNER_BIAS: [f64; 2] = [std::f64::consts::PI / 80.0 + 1.0 / 40.0, 0.05713];

/// Over every place between pixels the sampling evens out, and what is left is the ramp's own bias: a shape that moves
/// slowly keeps its weight
#[test]
fn a_rounded_shapes_coverage_is_its_area_on_average() {
    let half = [19.0, 12.0];
    for (radii, square) in [([6.0; 4], 0.0), ([12.0, 3.0, 1.0, 7.5], 0.0), ([0.0; 4], 4.0), ([9.0, 0.0, 2.0, 0.0], 2.0)] {
        let mut total = 0.0;
        for k in 0..256 {
            let centre = [(k % 16) as f64 / 16.0, (k / 16) as f64 / 16.0];
            let place = |i: i64, j: i64| [i as f64 + 0.5 - centre[0], j as f64 + 0.5 - centre[1]];
            total += corner_values([-21, -14], [43, 29], half, radii, place, 1.0).iter().sum::<f64>() / 256.0;
        }
        let area = 4.0 * half[0] * half[1] - (1.0 - std::f64::consts::FRAC_PI_4) * radii.iter().map(|r| r * r).sum::<f64>();
        let bias = CORNER_BIAS[0] * (4.0 - square) + CORNER_BIAS[1] * square;
        assert!((total - area - bias).abs() < 0.005, "{radii:?}: {total} px^2 of {area}, {bias} more expected");
    }
}

#[test]
fn a_rounded_shapes_coverage_adds_up_to_its_area() {
    let round = |radii: [f64; 4]| (1.0 - std::f64::consts::FRAC_PI_4) * radii.iter().map(|r| r * r).sum::<f64>();
    let check = |total: f64, area: f64, radii: [f64; 4], name: String| {
        let tolerance = filled_area_tolerance(radii);
        assert!((total - area).abs() <= tolerance, "{name}: {total} px^2 of {area} (tolerance {tolerance})");
    };
    for (w, h) in [(40u32, 30u32), (17, 9), (64, 64), (200, 20), (7, 150), (2, 2)] {
        let pill = w.min(h) as f64 / 2.0;
        for radii in [[pill; 4], [4.0; 4], [0.6; 4], [pill, 0.0, 2.75, 1.0], [0.0, pill, pill, 0.0]] {
            let radii = radii.map(|r| r.min(pill));
            let total = corner_coverage(w, h, radii).iter().sum();
            check(total, w as f64 * h as f64 - round(radii), radii, format!("{w}x{h} {radii:?}"));
        }
    }
    // Between pixels: the whole field, from 2 px outside the box
    for half in [[10.0f64, 10.0], [20.3, 11.85], [33.1, 6.45], [5.5, 5.2]] {
        for centre in [[0.0, 0.0], [0.5, 0.25], [0.37, 0.91], [0.13, 0.46]] {
            for radii in [[half[1]; 4], [3.3; 4], [0.0; 4], [half[1], 0.0, 1.4, 5.0]] {
                let radii = radii.map(|r| r.min(half[1]));
                let from = half.map(|h| -(h.ceil() as i64) - 2);
                let size = from.map(|f| (-2 * f + 1) as usize);
                let place = |i: i64, j: i64| [i as f64 + 0.5 - centre[0], j as f64 + 0.5 - centre[1]];
                let total: f64 = corner_values(from, size, half, radii, place, 1.0).iter().sum();
                let sides = 4.0 * (half[0] + half[1]) - 2.0 * radii.iter().sum::<f64>();
                let area = 4.0 * half[0] * half[1] - round(radii);
                let tolerance = filled_area_tolerance(radii) + SIDE_SAMPLING * sides;
                assert!((total - area).abs() <= tolerance, "half {half:?} at {centre:?} {radii:?}: {total} px^2 of {area} (tolerance {tolerance})");
            }
        }
    }
}

#[test]
fn a_square_corner_beside_round_ones_stays_square() {
    for radius in [0.4, 3.0, 8.0, 12.0] {
        for square in 0..4 {
            let mut radii = [radius; 4];
            radii[square] = 0.0;
            let name = format!("corner {square} among {radius}s");
            // On whole pixels it is whole to its last pixel, and only the round ones are soft
            let (w, h) = (30usize, 24usize);
            let field = corner_coverage(w as u32, h as u32, radii);
            let own = |x: usize, y: usize| {
                let (left, top) = (x < w / 2, y < h / 2);
                square == if top { if left { 0 } else { 1 } } else if left { 3 } else { 2 }
            };
            let mut soft = 0;
            for (k, v) in field.iter().enumerate() {
                if own(k % w, k / w) {
                    assert_eq!(*v, 1.0, "{name}: pixel {}, {}", k % w, k / w);
                } else {
                    soft += usize::from(*v < 1.0);
                }
            }
            // (one of less than half a pixel takes 3 % of its pixel at most, which the ramp leaves whole)
            assert!(soft >= 3 || radius < 0.5, "{name}: the round corners are round");
            // Between pixels its quarter is the plain box's
            let (half, centre) = ([14.3, 12.2], [15.1, 12.75]);
            let place = |i: i64, j: i64| [i as f64 + 0.5 - centre[0], j as f64 + 0.5 - centre[1]];
            let [mixed, plain] = [radii, [0.0; 4]].map(|radii| corner_values([-1, -1], [34, 28], half, radii, place, 1.0));
            for (k, (a, b)) in mixed.iter().zip(&plain).enumerate() {
                let p = place((k % 34) as i64 - 1, (k / 34) as i64 - 1);
                if quadrant_radius(p[0], p[1], radii) == 0.0 {
                    assert_eq!(a, b, "{name} at {p:?}");
                }
            }
        }
    }
}

/// A stroke around a rounded frame is whole where it covers a pixel and all around it, and empty where it reaches none of them
#[test]
fn a_stroke_covers_what_its_shape_does() {
    for stroke in strokes().into_iter().filter(|stroke| !stroke.is_square()) {
        let (name, w, h) = (stroke.name(), stroke.size[0] as usize, stroke.size[1] as usize);
        let (alpha, counted) = (stroke.alpha(), stroke.counted());
        for (k, a) in alpha.iter().enumerate() {
            let (i, j) = (k % w, k / w);
            assert!((0.0..=1.0).contains(a), "{name}: {a}");
            if i == 0 || j == 0 || i + 1 == w || j + 1 == h {
                assert_eq!(*a, 0.0, "{name}: the layer's outermost pixels stay clear");
                continue;
            }
            let around = |share: f64| (0..9).all(|n| counted[(j + n / 3 - 1) * w + i + n % 3 - 1] == share);
            assert!(!around(1.0) || *a == 1.0, "{name}: {a} inside it at {i}, {j}");
            assert!(!around(0.0) || *a == 0.0, "{name}: {a} away from it at {i}, {j}");
        }
        // A straight side between soft edges adds up to the stroke's width, less the pixel past the margin that is cut off it
        let ((outward, inward), radius) = (stroke.reach(), stroke.radii[0]);
        if stroke.joins == "Round" && stroke.radii == [radius; 4] && inward < radius && stroke.width >= 1.0 {
            let row = ((stroke.rect.y + stroke.rect.h / 2.0) as i32 - stroke.grid[1]) as usize * w;
            let across: f64 = alpha[row..row + w / 2].iter().map(|a| *a as f64).sum();
            let side = stroke.rect.x - outward;
            let past = side - ((side - 0.5).floor() + 0.5);
            let cut = if past > stroke_margin(stroke.scale) { (0.5 - past).max(0.0) } else { 0.0 };
            assert!((across - stroke.width + cut).abs() < 1e-5, "{name}: {across} px across its left side");
        }
    }
}

/// Studio's pixels (data/studio/stroke-corners.json): Round, Miter and Bevel strokes around frames with a UICorner, corners alike
/// and not, wider and narrower than their radii, their sides at every kind of place between pixels, and Round ones around turned
/// frames, just below and just above the reach from which they draw past their box
#[test]
fn a_recorded_stroke_is_studios() {
    if !corner_blocks_enabled() {
        return;
    }
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../data/studio/stroke-corners.json");
    let recorded: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    let numbers = |v: &serde_json::Value| v.as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
    let (mut pixels, mut off, mut soft) = (0, 0, 0);
    for stroke in recorded["strokes"].as_array().unwrap() {
        let [rect, radii, grid] = ["rect", "radii", "grid"].map(|key| numbers(&stroke[key]));
        let rows: Vec<&str> = stroke["rows"].as_array().unwrap().iter().map(|row| row.as_str().unwrap()).collect();
        let (w, position, joins) = (rows[0].len() / 2, stroke["position"].as_str().unwrap(), stroke["joins"].as_str().unwrap());
        let rect = Rect::new(rect[0], rect[1], rect[2], rect[3]);
        let turn = stroke["rotation"].as_f64().unwrap_or(0.0);
        let to_local = if turn == 0.0 {
            IDENTITY
        } else {
            let ((s, c), [x, y]) = (turn.to_radians().sin_cos(), [rect.x + rect.w / 2.0, rect.y + rect.h / 2.0]);
            invert([c, s, -s, c, x - c * x + s * y, y - s * x - c * y])
        };
        let alpha = border_stroke_alpha(
            rect, [0, 1, 2, 3].map(|k| radii[k]), f64::INFINITY, stroke["width"].as_f64().unwrap(), position, joins,
            [grid[0] as i32, grid[1] as i32], [w as u32, rows.len() as u32], to_local, stroke["scale"].as_f64().unwrap_or(1.25),
        );
        let mut wrong = 0;
        for (k, a) in alpha.iter().enumerate() {
            let level = u8::from_str_radix(&rows[k / w][k % w * 2..][..2], 16).unwrap();
            wrong += usize::from(stroke_alpha_byte(*a as f64, 255.0).abs_diff(level) > 2);
            soft += usize::from(level > 0 && level < 255);
        }
        // (a bevel's cut, a corner of the box or a turned side may go through a pixel's centre)
        let limit = stroke["name"].as_str().unwrap().starts_with("Limit");
        assert!(wrong <= if joins == "Round" && (turn == 0.0 || limit) { 2 } else { 8 }, "{}: {wrong} pixels off", stroke["name"]);
        (pixels, off) = (pixels + alpha.len(), off + wrong);
    }
    assert!(pixels > 40_000 && soft > 3_000 && off <= 80, "{off} of {pixels} pixels off, {soft} of them soft");
}

/// The hard edges of a stroke around a rounded frame lie on the screen's 1/256 px grid like those around a square one: a Miter
/// stroke that covers the frame's small corners is the same around both, whatever the turn. At a quarter turn its outer side is at
/// 8.501, which the grid takes to the pixels' centres at 8.5
#[test]
fn a_small_corner_keeps_a_strokes_hard_edges() {
    for (turn, at, first) in [(90.0_f64, 10.501, Some(8)), (90.0, 10.503, Some(9)), (30.0, 10.501, None), (137.0, 11.25, None)] {
        let (s, c) = if turn == 90.0 { (1.0, 0.0) } else { turn.to_radians().sin_cos() };
        // (the frame's centre at (21, 21 + at - 10.5), 21 px wide on the screen's vertical axis at a quarter turn)
        let to_local = invert([c, s, -s, c, 21.0, 10.5 + at]);
        for radius in [0.5, 1.0] {
            let [round, square] = [radius, 0.0].map(|r| {
                border_stroke_alpha(Rect::new(-10.5, -8.0, 21.0, 16.0), [r; 4], 8.0, 4.0, "Center", "Miter", [0, 0], [44, 44], to_local, 1.0)
            });
            assert_eq!(round, square, "{radius} px corners turned {turn} at {at}");
            if let Some(first) = first {
                assert_eq!((0..44).find(|j| round[j * 44 + 21] > 0.0), Some(first), "{at}");
            }
        }
    }
}

/// Where the hole is cut hard, a soft edge whose outer corner has a radius under 1 + sqrt(1/2) GUI px stops at the box, but for that
/// of an Inner stroke with Bevel joins
#[test]
fn a_small_corners_inner_stroke_stops_at_the_box() {
    for joins in JOINS {
        for (radius, past) in [(1.0, false), (1.7, false), (1.75, true)] {
            // (the pixels at x = 4 and 20 have their centres 0.0625 px outside the box)
            let alpha = border_stroke_alpha(Rect::new(4.5625, 5.0, 15.875, 14.0), [radius; 4], 7.0, 2.0, "Inner", joins, [0, 0], [25, 24], IDENTITY, 1.0);
            assert_eq!([4, 20].map(|x| alpha[12 * 25 + x] > 0.0), [past || joins == "Bevel"; 2], "{joins} {radius}");
        }
    }
}

/// A BorderOffset moves a stroke's two edges and nothing else: around a square frame they lie at the offset and the stroke's
/// reach, a Round corner of a rounded one keeps its centre, and past it is square
#[test]
fn a_border_offset_moves_a_stroke() {
    for position in POSITIONS {
        for joins in JOINS {
            for offset in [-9.0, -5.0, -3.0, -1.0, 0.0, 1.0, 3.0, 8.0] {
                let reach = offset + stroke_reach(position, 5.0);
                let square = place_stroke([0.0; 4], position, joins, 5.0, offset);
                assert_eq!(square.grow + square.outward, reach, "{position} {joins} {offset}");
                assert!((0.0..=5.0).contains(&square.outward) && square.bars == (reach <= 0.0), "{position} {joins} {offset}: {square:?}");
                let round = place_stroke([12.0, 0.0, 2.0, 6.0], position, joins, 5.0, offset);
                assert_eq!(round.grow + round.outward, reach, "{position} {joins} {offset}");
                assert!(!round.bars, "{position} {joins} {offset}");
                for (radius, placed) in [12.0, 2.0, 6.0].into_iter().zip([0, 2, 3].map(|k| round.radii[k])) {
                    assert_eq!(placed, (radius + round.grow).max(0.0), "{position} {joins} {offset}");
                }
            }
        }
    }
    let placed = place_stroke([3.0; 4], "Outer", "Round", 5.0, -9.0);
    assert!(placed.bars && placed.joins == "Miter", "{placed:?}");
    let endless = place_stroke([0.0; 4], "Outer", "Round", f64::INFINITY, 1.0);
    assert_eq!((endless.grow, endless.outward), (0.0, f64::INFINITY));
    // Without an offset the frame's own box and corners stay
    let plain = place_stroke([6.0; 4], "Center", "Round", 5.0, 0.0);
    assert_eq!((plain.grow, plain.outward, plain.radii), (0.0, 2.5, [6.0; 4]));
}

/// The share of a pixel row that Studio's stroke around a square frame paints beside a straight side, on average over
/// every place between pixels: `width` of it inside a soft outer edge that goes `margin` past the side (soft: a Round
/// stroke outside its frame), whose smoothstep S(t) = 3t^2 - 2t^3 adds up to t^3 - t^4 / 2 from 0 to t
fn square_side(width: f64, margin: f64, soft: bool) -> f64 {
    let sum = |t: f64| t.powi(3) - t.powi(4) / 2.0;
    if soft { sum((0.5 + width).min(1.0)) - sum(0.5 - margin) + (width - 0.5).max(0.0) } else { width }
}

/// A stroke around a square frame is cut by pixel centres: wholly covered pixels are whole, pixels it does not reach are
/// empty, and over every place between pixels its sides add up to their width (Miter, Bevel and Inner) or to what the
/// soft edge and its cut leave of it (a Round one's outer edge)
#[test]
fn a_square_frames_stroke_is_cut_at_pixel_centres() {
    for scale in SCALES {
        for position in POSITIONS {
            for joins in JOINS {
                for width in [0.25, 1.0, 2.5, 7.0] {
                    let stroke = Stroke::new([0.0; 4], width, position, joins, scale);
                    let (name, w) = (stroke.name(), stroke.size[0] as usize);
                    let (alpha, counted) = (stroke.alpha(), stroke.counted());
                    let soft = joins == "Round" && position != "Inner";
                    for (k, a) in alpha.iter().enumerate() {
                        assert!(soft && (0.0..=1.0).contains(a) || *a == 0.0 || *a == 1.0, "{name}: {a}");
                        // Pixels with the same answer all round them
                        let around = |share: f64| {
                            let (i, j) = (k % w, k / w);
                            i > 0 && j > 0 && i + 1 < w && j + 1 < stroke.size[1] as usize
                                && (0..9).all(|n| counted[(j + n / 3 - 1) * w + i + n % 3 - 1] == share)
                        };
                        assert!(!around(1.0) || *a == 1.0, "{name}: {a} inside it at {}, {}", k % w, k / w);
                        assert!(!around(0.0) || *a == 0.0, "{name}: {a} away from it at {}, {}", k % w, k / w);
                    }
                    // The left side at 256 places between pixels, on a row halfway down
                    let (outward, _) = stroke.reach();
                    let mut across = 0.0;
                    for n in 0..256 {
                        let rect = Rect::new(stroke.rect.x + (n as f64 + 0.5) / 256.0, stroke.rect.y, stroke.rect.w, stroke.rect.h);
                        let row = (rect.y + rect.h / 2.0) as i32;
                        let half = (rect.x + rect.w / 2.0) as i32 - stroke.grid[0];
                        let line = border_stroke_alpha(
                            rect, [0.0; 4], stroke.limit(), stroke.width, position, joins, [stroke.grid[0], row], [half as u32, 1], IDENTITY, scale,
                        );
                        across += line.iter().map(|a| *a as f64).sum::<f64>() / 256.0;
                    }
                    let straight = joins != "Bevel" || position != "Inner" || 2.0 * stroke.width + 1.0 < stroke.rect.h / 2.0;
                    // (the soft edge reaches half a pixel in from the outer side, past the frame's own in a thin Center stroke)
                    // (a Center stroke with Bevel joins is drawn past its box as well, there wholly)
                    let past = if joins == "Bevel" && position == "Center" { stroke_margin(scale) } else { 0.0 };
                    let expected = square_side(stroke.width, soft_stroke_margin(outward, scale), soft) + past;
                    assert!(!straight || (across - expected).abs() < 0.01, "{name}: {across} px across its left side, {expected} expected");
                }
            }
        }
    }
}

/// ui-draw/stroke-border-thickness (2026-12-17, 1.5x): strokes of 1, 1.5 and 3 GUI px around square frames whose edges fall
/// on whole pixels. A side that ends on a pixel's centre keeps that pixel on the left and top only, at half, unless it is
/// wide enough for the fringe; one that ends a quarter pixel past a centre is whole up to it
#[test]
fn a_square_frames_round_stroke_is_studios() {
    let row = |thickness: f64| {
        let rect = Rect::new(45.0, 45.0, 150.0, 90.0);
        let line = border_stroke_alpha(rect, [0.0; 4], 45.0, thickness, "Outer", "Round", [38, 90], [166, 1], IDENTITY, 1.5);
        let byte = |k: usize| stroke_alpha_byte(line[k] as f64, 255.0);
        ([byte(2), byte(4), byte(5), byte(6)], [byte(157), byte(158), byte(159), byte(161)])
    };
    assert_eq!(row(1.5), ([0, 0, 128, 255], [255, 0, 0, 0]));
    assert_eq!(row(2.25), ([0, 0, 255, 255], [255, 255, 0, 0]));
    assert_eq!(row(4.5), ([128, 255, 255, 255], [255, 255, 255, 128]));
    // Moved by whole 2 x 2 blocks it is the same
    let at = |x: i32, y: i32| {
        let rect = Rect::new(45.0 + x as f64, 45.0 + y as f64, 61.5, 40.0);
        border_stroke_alpha(rect, [0.0; 4], 20.0, 6.0, "Outer", "Round", [36 + x, 36 + y], [80, 58], IDENTITY, 1.5)
    };
    assert_eq!(at(0, 0), at(-84, 1080));
}

/// A stroke as thick as its frame is deep has no hole. One that leaves a slit narrower than a pixel leaves that slit's share of
/// it where the slit's ends are round, and a whole pixel or none where they are square (cut at pixel centres)
#[test]
fn a_stroke_that_closes_its_hole_is_whole() {
    for (radius, joins) in [(3.0, "Round"), (3.0, "Miter"), (3.0, "Bevel"), (9.5, "Round")] {
        for (width, slit) in [(9.5, 0.0), (9.6, 0.0), (12.0, 0.0), (9.25, 0.5), (9.4, 0.2)] {
            let rect = Rect::new(2.0, 2.0, 60.0, 19.0);
            let alpha = border_stroke_alpha(rect, [radius; 4], 9.5, width, "Inner", joins, [2, 2], [60, 19], IDENTITY, 1.0);
            let column: Vec<f64> = (0..19).map(|j| alpha[j * 60 + 30] as f64).collect();
            let open = if radius == 9.5 { slit } else { f64::from(slit > 0.0) };
            assert!((column.iter().sum::<f64>() - 19.0 + open).abs() < 1e-5, "{joins} {width}: {column:?}");
            assert!((column[9] - 1.0 + open).abs() < 1e-6, "{joins} {width}: {column:?}");
        }
    }
}

#[test]
fn a_strokes_joins_differ_at_its_corner() {
    for scale in SCALES {
        for position in ["Outer", "Center"] {
            // A square rect on whole device pixels: the stroke's outermost corner pixel
            let corner = |joins: &str| {
                let rect = Rect::new(12.0 * scale, 12.0 * scale, 20.0 * scale, 20.0 * scale);
                let width = 8.0 * scale;
                let out = if position == "Outer" { width } else { width / 2.0 };
                let at = [(rect.x - out) as i32, (rect.y - out) as i32];
                border_stroke_alpha(rect, [0.0; 4], 10.0 * scale, width, position, joins, at, [1, 1], IDENTITY, scale)[0]
            };
            assert_eq!([corner("Miter"), corner("Bevel"), corner("Round")], [1.0, 0.0, 0.0], "{position} at {scale}x");
        }
        // Outer and 4 px out along the corner's diagonal, a round join reaches farther than a bevel
        let at = |joins: &str| {
            let rect = Rect::new(20.0, 20.0, 30.0, 30.0);
            border_stroke_alpha(rect, [0.0; 4], 15.0, 8.0, "Outer", joins, [15, 15], [1, 1], IDENTITY, scale)[0]
        };
        assert_eq!([at("Miter"), at("Round"), at("Bevel")], [1.0, 1.0, 0.0]);
    }
}

/// The shader's count of an outline's edges beside a pixel centre holds the same pixels as the spans the CPU fills: up to the
/// largest corners its numbers take, with centres exactly on edges and corners
#[test]
fn the_shader_holds_an_outlines_pixels() {
    let shader = Shader::fragment();
    let turned = |[cx, cy]: [i64; 2], [a, b]: [i64; 2]| vec![[cx - a, cy - b], [cx + b, cy - a], [cx + a, cy + b], [cx - b, cy + a]];
    let mut outlines: Vec<Vec<[i64; 2]>> = vec![turned([2560, 2560], [1280, 1280]), turned([2688, 2688], [640, 1280]), turned([2561, 2700], [700, 1301])];
    outlines.push(turned([128, 128], [7_999_999, 3_000_001]));
    outlines.push(vec![[-7_999_999, -7_999_872], [-7_999_000, -8_000_000], [7_999_999, 7_999_743], [7_998_000, 8_000_000]]);
    outlines.push(super::super::shadows::bare_outline([40.0, 25.0], [12.0, 0.0, 25.0, 3.0], 1.0).iter().map(|p| p.map(|v| (v * 256.0 + 0.5).floor() as i64)).collect());
    for outline in &outlines {
        let ends = |f: fn(i64, i64) -> i64| outline.iter().map(|c| c[1]).reduce(f).unwrap().div_euclid(256);
        let (top, bottom) = (ends(i64::min), ends(i64::max));
        for row in (0..=40).map(|k| top + (bottom - top) * k / 40).chain([top - 1, bottom + 1]) {
            let span = grid_span(outline, row);
            for x in [span.start - 1, span.start, (span.start + span.end) / 2, span.end - 1, span.end] {
                let whole = |v: [i64; 2]| Value::Int(v.into_iter().map(|v| v as i32).collect());
                let edges = (0..outline.len()).map(|i| [outline[i], outline[(i + 1) % outline.len()]]);
                let passed = edges.filter(|[a, b]| shader.call("edgeLeftOf", &[whole(*a), whole(*b), whole([x * 256 + 128, row * 256 + 128])]) == true.into());
                assert_eq!(passed.count() % 2 == 1, span.contains(&x), "{outline:?} at ({x}, {row})");
            }
        }
    }
}
