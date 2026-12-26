//! The edges of rounded shapes and border strokes: each edge function, its shader twin, and the shapes they make.
use super::super::coverage::{
    border_stroke_alpha, corner_coverage, corner_values, corner_values_at, quadrant_radius, square_stroke_quads, stroke_alpha_byte,
};
use super::super::geometry::{IDENTITY, Rect, Transform, grid_inside, grid_span, invert};
use super::super::shader_eval::{Shader, Value};
use super::*;

const POSITIONS: [&str; 3] = ["Outer", "Center", "Inner"];
const JOINS: [&str; 3] = ["Round", "Bevel", "Miter"];
const SCALES: [f64; 4] = [1.0, 1.5, 2.0, 3.0];

/// Distances from 4 px inside an edge to 4 px outside it
fn distances() -> impl Iterator<Item = f64> {
    (-1024..=1024).map(|k| k as f64 / 256.0)
}

/// A radius, a width and a scale that a stroke's edge may be given
fn settings() -> Vec<(f64, f64, f64)> {
    let mut out = Vec::new();
    for radius in [0.0, 0.3, 1.0, 6.5, 40.0] {
        for width in [0.2, 0.75, 1.0, 3.0, 25.0] {
            out.extend(SCALES.map(|scale| (radius, width, scale)));
        }
    }
    out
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
    fn alpha_through(&self, to_local: Transform) -> Vec<f32> {
        border_stroke_alpha(
            self.rect, self.radii, self.limit(), self.width, self.position, self.joins, self.grid, self.size, to_local, self.scale,
        )
    }
    fn alpha(&self) -> Vec<f32> {
        self.alpha_through(IDENTITY)
    }
    /// How far the stroke reaches out of its rect and into it
    fn reach(&self) -> (f64, f64) {
        match self.position {
            "Inner" => (0.0, self.width),
            "Center" => (self.width / 2.0, self.width / 2.0),
            _ => (self.width, 0.0),
        }
    }
    /// The shader's answer at the screen pixel centred on `at`, which `to_local` takes to the rect's space
    fn shader_alpha(&self, shader: &Shader, at: [f64; 2], to_local: Transform) -> f32 {
        let half = [self.rect.w / 2.0, self.rect.h / 2.0];
        let centre = [self.rect.x + half[0], self.rect.y + half[1]];
        let [a, b, c, d, e, f] = to_local.map(|v| v as f32);
        let radii = self.radii.map(|r| r.min(self.limit()) as f32);
        let (outward, inward) = self.reach();
        let flags = match self.joins {
            "Round" => 1.0,
            "Bevel" => 2.0,
            _ => 0.0,
        } + if self.position == "Inner" { 4.0 } else { 0.0 };
        let prm = [outward as f32, inward as f32, self.scale as f32, flags];
        let single = |v: [f64; 2]| v.map(|v| v as f32).into();
        let mut args = vec![single(at), [a, b, c, d].into(), [e, f, 0.0, 0.0].into(), single(centre), single(half)];
        if self.is_square() {
            // (the record holds the quads' corners, the CPU's own)
            let quads = square_stroke_quads(self.rect, outward, inward, self.joins == "Round", invert(to_local));
            let held = quads.map(|quad| Value::from(grid_inside(&quad, at[0].floor() as i64, at[1].floor() as i64)));
            args.push(prm.into());
            args.extend(held);
            return shader.float("squareStroke", &args);
        }
        args.extend([Value::from(radii), Value::from(prm)]);
        shader.float("strokeCoverage", &args)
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
                        ("Bevel", "Inner") => (in_box(0.0, r), in_box(-inward, 0.0) && u + v > 3.0 * inward),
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
    /// Whether the stroke goes round a square frame, whose strokes Studio cuts by pixel centres (square_stroke_alpha)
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
    for (radius, width, scale) in settings() {
        let name = format!("radius {radius} width {width} scale {scale}");
        assert_ramp(&format!("outer, {name}"), |d| stroke_outer_edge(d, radius, width, scale));
        assert_ramp(&format!("inner, {name}"), |d| stroke_inner_edge(d, radius, width, scale));
    }
    for outer in distances() {
        for inner in [-3.0, -0.5, -0.2, 0.0, 0.1, 0.5, 2.0] {
            let covered = stroke_cover(corner_edge(outer, 0.0), corner_edge(inner, 0.0), 1.0);
            assert!((0.0..=1.0).contains(&covered), "{covered} from {outer} and {inner}");
        }
    }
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
    for (radius, width, scale) in settings() {
        let numbers = [radius, width, scale].map(|v| v as f32);
        let [r, w, s] = numbers;
        for d in distances().step_by(5).chain([-0.3, -0.1, 0.1, 0.7]).map(|d| d as f32) {
            same("cornerEdge", &[d, r], corner_edge(d as f64, r as f64));
            same("strokeOuterEdge", &[d, r, w, s], stroke_outer_edge(d as f64, r as f64, w as f64, s as f64));
            same("strokeInnerEdge", &[d, r, w, s], stroke_inner_edge(d as f64, r as f64, w as f64, s as f64));
        }
    }
    for outer in (0..=20).map(|k| k as f32 / 20.0) {
        for inner in (0..=20).map(|k| k as f32 / 20.0) {
            for hole in [0.0f32, 0.3, 1.0] {
                same("strokeCover", &[outer, inner, hole], stroke_cover(outer as f64, inner as f64, hole as f64));
            }
        }
    }
    assert!(compared > 100_000, "{compared} answers compared");
    // The whole corner too: the distance and the quarter's radius that the shader works out for itself
    let (half, radii) = ([20.5, 13.25], [0.0, 3.0, 13.25, 7.5]);
    for k in 0..60 * 40 {
        let p = [(k % 60) as f64 - 29.6, (k / 60) as f64 - 19.7];
        let rust = rounded_box_edge(p, half, radii);
        let args = [p.map(|v| v as f32).into(), half.map(|v| v as f32).into(), radii.map(|v| v as f32).into()];
        let glsl = shader.float("cornerCoverage", &args) as f64;
        assert!((glsl - rust).abs() <= 1e-5, "{glsl} in the shader, {rust} in Rust at {p:?}");
    }
    // A turned fill's corner in the shader takes its slope per 2 x 2 block of screen pixels, as a snapped fill's does on the
    // CPU (corner_values_at): unturned, centred on (40.25, 30), the two agree at every pixel
    let centre = [40.25, 30.0];
    let cpu = corner_values_at([0, 0], [80, 60], half, radii, |i, j| [i as f64 + 0.5 - centre[0], j as f64 + 0.5 - centre[1]], 1.0, Some([0, 0]));
    assert_eq!(cpu.len(), 80 * 60);
    for (k, covered) in cpu.iter().enumerate() {
        let x = [(k % 80) as f64 + 0.5, (k / 80) as f64 + 0.5];
        let p = [x[0] - centre[0], x[1] - centre[1]];
        let args = [
            p.map(|v| v as f32).into(),
            [1.0f32, 0.0, 0.0, 1.0].into(),
            [0.0f32, 0.0, centre[0] as f32, centre[1] as f32].into(),
            x.map(|v| v as f32).into(),
            half.map(|v| v as f32).into(),
            radii.map(|v| v as f32).into(),
        ];
        let glsl = shader.float("cornerCoverageBlock", &args) as f64;
        assert!((glsl - covered).abs() <= 1e-5, "{glsl} in the shader, {covered} on the CPU at {x:?}");
    }
    // The exact slope in the screen's axes (R_INTERFACE_CORNER_BLOCKS=0), turned 30 degrees: as box_slope takes it
    let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let m = [c, -sn, sn, c];
    for k in 0..60 * 40 {
        let p = [(k % 60) as f64 - 29.6, (k / 60) as f64 - 19.7];
        let rust = corner_edge(rounded_box_distance(p, half, radii), box_slope(p, half, radii, [m[0], m[1]], [m[2], m[3]], 1.0));
        let args = [p.map(|v| v as f32).into(), m.map(|v| v as f32).into(), half.map(|v| v as f32).into(), radii.map(|v| v as f32).into()];
        let glsl = shader.float("cornerCoverageScreen", &args) as f64;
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
            for radii in [[0.0; 4], [7.0, 0.0, 2.5, 4.0]] {
                // (a square frame's Round outer edge follows the screen's 2 x 2 blocks, which a mirror does not keep)
                if radii == [0.0; 4] && joins == "Round" && position != "Inner" {
                    continue;
                }
                // (a 50 x 40 field with the rect at (6.25, 5.5), 31.5 x 26.25: every edge on sixteenths; a square frame's at
                // (6.1875, 5.375), where no hard edge or cut goes through a pixel's centre)
                let alpha = |rect: Rect, radii: [f64; 4], size: [u32; 2]| {
                    border_stroke_alpha(rect, radii, 13.0, 2.5, position, joins, [0, 0], size, IDENTITY, 1.0)
                };
                let (x, y, w, h) = if radii == [0.0; 4] { (6.1875, 5.375, 31.5, 26.25) } else { (6.25, 5.5, 31.5, 26.25) };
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
    for [fx, fy] in [[0.0, 0.0], [0.375, 0.5], [0.0625, 0.8125]] {
        let half = [17.25, 12.0];
        let at = |move_x: f64, move_y: f64| {
            let centre = [24.0 + fx + move_x, 18.0 + fy + move_y];
            let from = [move_x as i64, move_y as i64];
            corner_values(from, [48, 36], half, radii, |i, j| [i as f64 + 0.5 - centre[0], j as f64 + 0.5 - centre[1]], 1.0)
        };
        let stroke = |move_x: f64, move_y: f64, position: &str, joins: &str| {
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
                    let name = format!("{position} {joins} stroke at {fx}, {fy} moved by {mx}, {my}");
                    assert_eq!(stroke(mx, my, position, joins), stroke(0.0, 0.0, position, joins), "{name}");
                }
            }
        }
    }
}

/// How far a stroke's total coverage may be from its area, in square pixels: 0.3 for each of its four corners (a stroke's
/// edges are the plain ramp).
///
/// The ramp along the distance is exact beside a straight side. At a corner it is off for two reasons. It counts too
/// much: the outer half of the ramp lies on a longer arc than the inner half, worth pi/48 = 0.065 for a quarter circle of
/// any radius above half a pixel, and 1/24 + pi/96 = 0.074 for a square corner between pixels (CORNER_BIAS; the next test
/// holds the average to it). And it is added up at pixel centres only, so a corner's sum goes up and down with its
/// place between pixels: a square one's is up to 0.25 off (its point on a pixel's centre: half of it by the ramp, a
/// quarter by its area), and a round one's up to 0.29 at a 20 px radius, where a stretch of its arc runs at 45 degrees
/// and the ramp is farthest from a pixel's true share (0.043 of it).
const AREA_TOLERANCE: f64 = 4.0 * 0.3;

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

#[test]
fn a_stroke_covers_what_its_shape_does() {
    for stroke in strokes().into_iter().filter(|stroke| !stroke.is_square()) {
        let name = stroke.name();
        let (alpha, counted) = (stroke.alpha(), stroke.counted());
        let w = stroke.size[0] as usize;
        for (k, (a, b)) in alpha.iter().zip(&counted).enumerate() {
            assert!((0.0..=1.0).contains(a), "{name}: {a}");
            // (a bevel round a round corner is a hard cut: half a pixel more where it goes through a pixel's centre)
            let hard = if stroke.joins == "Bevel" && stroke.position != "Inner" { 0.5 } else { 0.0 };
            // (the ramp is farthest from a pixel's true share at a right-angled point: by 0.25 at a square corner on the
            // pixel's centre, by up to 0.28 at one turned by 45 degrees, where an inner stroke's bevels meet)
            assert!((*a as f64 - b).abs() <= 0.28 + hard, "{name}: {a} of pixel {}, {}, which has {b}", k % w, k / w);
        }
        // Its edge pixels add up to its area, each edge within a fill's tolerance. A bevel's cuts run at 45 degrees,
        // where the ramp at pixel centres is up to 0.061 px^2 off for each pixel of length, and a hard cut that goes through
        // the centre of one pixel every sqrt 2 px half of each of them: 0.354
        let cuts = if stroke.joins == "Bevel" { 4.0 * std::f64::consts::SQRT_2 * stroke.width } else { 0.0 };
        let cuts = cuts * if stroke.position == "Inner" { 0.061 } else { 0.5 * std::f64::consts::FRAC_1_SQRT_2 };
        let (total, area) = (alpha.iter().map(|a| *a as f64).sum::<f64>(), counted.iter().sum::<f64>());
        assert!((total - area).abs() <= 2.0 * AREA_TOLERANCE + cuts, "{name}: {total} px^2 of {area}");
        // Beside a straight side, the pixels across it add up to its width, however thin (an inner bevel starts twice the
        // width from its corner: past the middle of the side, there is no straight side left)
        let straight = stroke.joins != "Bevel" || stroke.position != "Inner" || 2.0 * stroke.width + 1.0 < stroke.rect.h / 2.0;
        let row = ((stroke.rect.y + stroke.rect.h / 2.0) as i32 - stroke.grid[1]) as usize;
        let across: f64 = alpha[row * w..row * w + w / 2].iter().map(|a| *a as f64).sum();
        assert!(!straight || (across - stroke.width).abs() < 1e-5, "{name}: {across} px across its left side");
        // The layer's outermost pixels stay clear
        let h = stroke.size[1] as usize;
        assert!((0..w * h).filter(|k| k % w == 0 || k % w == w - 1 || k / w == 0 || k / w == h - 1).all(|k| alpha[k] == 0.0), "{name}");
    }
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
                    let expected = square_side(stroke.width, stroke_margin(outward), soft);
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

/// A stroke as thick as its frame is deep has no hole, and one that leaves a slit narrower than a pixel leaves that slit
/// (around a rounded frame: a square one's hole is cut at pixel centres)
#[test]
fn a_stroke_that_closes_its_hole_is_whole() {
    for joins in JOINS {
        for (width, slit) in [(9.5, 0.0), (9.6, 0.0), (12.0, 0.0), (9.25, 0.5), (9.4, 0.2)] {
            let rect = Rect::new(2.0, 2.0, 60.0, 19.0);
            let alpha = border_stroke_alpha(rect, [3.0; 4], 9.5, width, "Inner", joins, [2, 2], [60, 19], IDENTITY, 1.0);
            let column: Vec<f64> = (0..19).map(|j| alpha[j * 60 + 30] as f64).collect();
            assert!((column.iter().sum::<f64>() - 19.0 + slit).abs() < 1e-5, "{joins} {width}: {column:?}");
            assert!((column[9] - 1.0 + slit).abs() < 1e-6, "{joins} {width}: {column:?}");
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

/// The CPU's stroke and the shader's, pixel by pixel: the same byte, or the next one where a value lies between two
#[test]
fn a_shader_stroke_looks_like_the_cpus() {
    let shader = Shader::fragment();
    let (mut soft, mut compared, mut cut) = (0, 0, 0);
    for stroke in strokes() {
        let half = [stroke.rect.x + stroke.rect.w / 2.0, stroke.rect.y + stroke.rect.h / 2.0];
        // Unturned, and turned about its middle as the shader's are
        let (sin, cos) = 0.4f64.sin_cos();
        let turn = [cos, -sin, sin, cos, half[0] - cos * half[0] - sin * half[1], half[1] + sin * half[0] - cos * half[1]];
        for to_local in [IDENTITY, turn] {
            let alpha = stroke.alpha_through(to_local);
            let step = (alpha.len() / 400).max(1) | 1;
            for (k, cpu) in alpha.iter().enumerate().step_by(step) {
                let (i, j) = (k % stroke.size[0] as usize, k / stroke.size[0] as usize);
                let at = [stroke.grid[0] as f64 + i as f64 + 0.5, stroke.grid[1] as f64 + j as f64 + 0.5];
                let gpu = stroke.shader_alpha(&shader, at, to_local);
                // A hard cut within single precision of a turned pixel's centre may fall on either side of it
                if to_local != IDENTITY && (gpu - cpu).abs() > 1e-4 {
                    let near = [-1e-3, 1e-3].map(|d| {
                        let moved = [to_local[0], to_local[1], to_local[2], to_local[3], to_local[4] + d, to_local[5] + 2.0 * d];
                        let one = border_stroke_alpha(
                            stroke.rect, stroke.radii, stroke.limit(), stroke.width, stroke.position, stroke.joins,
                            [stroke.grid[0] + i as i32, stroke.grid[1] + j as i32], [1, 1], moved, stroke.scale,
                        );
                        one[0]
                    });
                    assert!((near[0] - near[1]).abs() > 1e-2, "{}: {gpu} in the shader, {cpu} on the CPU at {at:?}", stroke.name());
                    cut += 1;
                    continue;
                }
                assert!((gpu - cpu).abs() <= 1e-4, "{}: {gpu} in the shader, {cpu} on the CPU at {at:?}", stroke.name());
                let bytes = [gpu, *cpu].map(|v| stroke_alpha_byte(v as f64, 255.0));
                assert!(bytes[0].abs_diff(bytes[1]) <= 1, "{}: {bytes:?}", stroke.name());
                compared += 1;
                soft += usize::from(*cpu > 0.0 && *cpu < 1.0);
            }
        }
    }
    assert!(compared > 100_000 && soft > 5_000 && cut < 20, "{compared} pixels compared, {soft} of them soft, {cut} on a cut");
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
