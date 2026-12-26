//! UICorner and UIStroke coverage in device space. How an edge covers a pixel is edges.rs's; shadows are shadows.rs's.
use super::edges::{
    TIE, box_distance, box_slope, corner_edge, rounded_box_distance, stroke_cover, stroke_hole, stroke_inner_edge, stroke_margin, stroke_outer_edge,
};
use super::geometry::{Rect, Transform, apply, grid_inside, grid_quad, invert};

/// The UICorner radius of the quadrant holding the rect-centred point (px, py): radii are (tl, tr, br, bl)
pub fn quadrant_radius(px: f64, py: f64, radii: [f64; 4]) -> f64 {
    radii[if py < 0.0 {
        if px < 0.0 { 0 } else { 1 }
    } else if px < 0.0 {
        3
    } else {
        2
    }]
}

/// A `w` x `h` px rounded rect's coverage, a value per pixel
pub fn corner_coverage(w: u32, h: u32, radii: [f64; 4]) -> Vec<f64> {
    corner_coverage_raw(w, h, radii, w as f64, h as f64)
}

/// corner_coverage's values in the `pw` x `ph` pixels from (x0, y0) alone
pub fn corner_coverage_region(w: u32, h: u32, radii: [f64; 4], x0: i32, y0: i32, pw: u32, ph: u32) -> Vec<f64> {
    let limit = (w as f64 / 2.0).min(h as f64 / 2.0);
    corner_coverage_region_limited(w, h, radii, limit, x0, y0, pw, ph)
}

/// corner_coverage_region with the radii clamped to `limit`: half the unsnapped short side of a snapped fill
#[allow(clippy::too_many_arguments)]
pub fn corner_coverage_region_limited(w: u32, h: u32, radii: [f64; 4], limit: f64, x0: i32, y0: i32, pw: u32, ph: u32) -> Vec<f64> {
    corner_coverage_region_on_screen(w, h, radii, limit, x0, y0, pw, ph, None)
}

/// Whether a fill's corners take their slope per 2 x 2 block of screen pixels ([`corner_values_at`]), as Studio's do.
/// Kill switch R_INTERFACE_CORNER_BLOCKS=0: the exact slope of the distance, in the screen's axes.
pub fn corner_blocks_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_CORNER_BLOCKS").as_deref() != Ok("0"))
}

/// The place in a 2 x 2 block of screen pixels of the pixel at (x, y), for [`corner_values_at`]: 0 or 1 across and down.
/// None: the exact slope (corner_blocks_enabled)
pub fn block_place(x: f64, y: f64) -> Option<[i64; 2]> {
    corner_blocks_enabled().then(|| [x, y].map(|v| (v.round() as i64).rem_euclid(2)))
}

/// corner_coverage_region_limited for a fill whose pixel (0, 0) is the screen's pixel `origin`: each pixel's slope is
/// its 2 x 2 block's, as a GPU's coarse derivative takes it ([`corner_values_at`]). None: the exact slope.
#[allow(clippy::too_many_arguments)]
pub fn corner_coverage_region_on_screen(w: u32, h: u32, radii: [f64; 4], limit: f64, x0: i32, y0: i32, pw: u32, ph: u32, origin: Option<[i64; 2]>) -> Vec<f64> {
    let half = [w as f64 / 2.0, h as f64 / 2.0];
    let radii = radii.map(|r| r.max(0.0).min(limit));
    corner_values_at([x0 as i64, y0 as i64], [pw as usize, ph as usize], half, radii, |i, j| [i as f64 + 0.5 - half[0], j as f64 + 0.5 - half[1]], 1.0, origin)
}

/// A rounded rect of `rw` x `rh` px stretched over `w` x `h` pixels: raw extents keep a CanvasGroup's unsnapped size
pub fn corner_coverage_raw(w: u32, h: u32, radii: [f64; 4], rw: f64, rh: f64) -> Vec<f64> {
    corner_coverage_window(w, h, radii, rw, rh, [0, 0, w, h])
}

/// corner_coverage_raw's values over the columns and rows [x0, x1) x [y0, y1) of the w x h field only (a group
/// wider or taller than a texture can be keeps the part it draws)
pub fn corner_coverage_window(w: u32, h: u32, radii: [f64; 4], rw: f64, rh: f64, window: [u32; 4]) -> Vec<f64> {
    let [x0, y0] = [window[0].min(w), window[1].min(h)];
    let [x1, y1] = [window[2].clamp(x0, w), window[3].clamp(y0, h)];
    let half = [rw / 2.0, rh / 2.0];
    let radii = radii.map(|r| r.max(0.0).min(half[0].min(half[1])));
    let step = [rw / w as f64, rh / h as f64];
    corner_values(
        [x0 as i64, y0 as i64],
        [(x1 - x0) as usize, (y1 - y0) as usize],
        half,
        radii,
        |i, j| [(i as f64 + 0.5) * step[0] - half[0], (j as f64 + 0.5) * step[1] - half[1]],
        (step[0] * step[1]).sqrt(),
    )
}

/// The coverage of `size` pixels from `from` of a rounded box (`half` size, `radii`): `place` gives a pixel centre's
/// point from the box's centre, `unit` how many of the box's units a pixel is wide. A pixel far from every side is
/// covered without asking the edge.
pub fn corner_values(from: [i64; 2], size: [usize; 2], half: [f64; 2], radii: [f64; 4], place: impl Fn(i64, i64) -> [f64; 2], unit: f64) -> Vec<f64> {
    corner_values_at(from, size, half, radii, place, unit, None)
}

/// [`corner_values`] for pixels of which (0, 0) is the screen's pixel `origin`. Studio takes a pixel's slope as a GPU's
/// coarse derivative: one for each 2 x 2 block of the screen's pixels, the blocks starting at even pixels, each the
/// differences from the block's top left pixel to the one beside it and the one below. On ui-draw/corner-radius-sweep
/// (radii 1 to 32 at 1.5x) that leaves 12 pixels more than 2/255 off where the exact slope leaves 60, and blocks starting
/// at odd pixels 80 to 152. None: the exact slope ([`box_slope`]).
#[allow(clippy::too_many_arguments)]
pub fn corner_values_at(from: [i64; 2], size: [usize; 2], half: [f64; 2], radii: [f64; 4], place: impl Fn(i64, i64) -> [f64; 2], unit: f64, origin: Option<[i64; 2]>) -> Vec<f64> {
    let deep = radii.iter().fold(0.0, |most: f64, r| most.max(*r)) + 3.0 * unit;
    let distance = |i: i64, j: i64| rounded_box_distance(place(i, j), half, radii) / unit;
    let mut out = Vec::with_capacity(size[0] * size[1]);
    for j in from[1]..from[1] + size[1] as i64 {
        for i in from[0]..from[0] + size[0] as i64 {
            let p = place(i, j);
            out.push(if half[0] - p[0].abs() > deep && half[1] - p[1].abs() > deep {
                1.0
            } else {
                let slope = match origin {
                    // (the block's top left pixel, and the differences to its neighbours across and down)
                    Some(o) => {
                        let (bi, bj) = (i - (i + o[0]).rem_euclid(2), j - (j + o[1]).rem_euclid(2));
                        let corner = distance(bi, bj);
                        (distance(bi + 1, bj) - corner).abs() + (distance(bi, bj + 1) - corner).abs()
                    }
                    // (the slope from where the next pixel across and the next one down land in the box's units)
                    None => {
                        let (right, below) = (place(i + 1, j), place(i, j + 1));
                        box_slope(p, half, radii, [right[0] - p[0], right[1] - p[1]], [below[0] - p[0], below[1] - p[1]], unit)
                    }
                };
                corner_edge(rounded_box_distance(p, half, radii) / unit, slope)
            });
        }
    }
    out
}

/// The coverage of a border UIStroke of width `thickness` around `rect` (both in device px), a value for each of the
/// `size` pixels from `grid`, `to_local` taking a pixel to the rect's space. `position`: Inner, Center or Outer;
/// `joins`: Round, Miter or Bevel; `limit`: what the radii are clamped to; `scale`: device px per GUI px.
/// `grid` is the screen's pixel: a Round stroke around a square frame takes its slope per 2 x 2 block of them.
#[allow(clippy::too_many_arguments)]
pub fn border_stroke_alpha(
    rect: Rect,
    radii: [f64; 4],
    limit: f64,
    thickness: f64,
    position: &str,
    joins: &str,
    grid: [i32; 2],
    size: [u32; 2],
    to_local: Transform,
    scale: f64,
) -> Vec<f32> {
    let radii = radii.map(|r| r.max(0.0).min(limit));
    let half = [rect.w / 2.0, rect.h / 2.0];
    let centre = [rect.x + half[0], rect.y + half[1]];
    // How far the stroke reaches out of the rect and into it
    let (outward, inward) = match position {
        "Inner" => (0.0, thickness),
        "Center" => (thickness / 2.0, thickness / 2.0),
        _ => (thickness, 0.0),
    };
    let (round, bevel, inner) = (joins != "Miter" && joins != "Bevel", joins == "Bevel", position == "Inner");
    // Pixels farther in than this are in the hole whatever the corners do
    let deep = inward + radii.iter().fold(0.0, |most: f64, r| most.max(*r)) + 3.0 + if bevel { inward } else { 0.0 };
    let most = stroke_hole(half, inward, bevel && inner);
    let quads = (radii == [0.0; 4]).then(|| square_stroke_quads(rect, outward, inward, round, invert(to_local)));
    let blocks = corner_blocks_enabled();
    let [w, h] = size.map(|v| v as usize);
    let mut out = vec![0.0; w * h];
    // A row's pixels near the stroke: none of its hole, nor of the empty corners around a turned one. Both runs stay a unit
    // and a pixel on the safe side, and a row is taken whole where a sum could round by more
    let sure = to_local.iter().chain(&centre).chain(&half).chain(&[deep, outward]).all(|v| v.abs() < 1e9) && !whole_rows();
    let near = (0..h).flat_map(|j| {
        let start = apply(to_local, grid[0] as f64 + 0.5, grid[1] as f64 + j as f64 + 0.5);
        let within = |reach: f64| columns_within([start[0] - centre[0], start[1] - centre[1]], [to_local[0], to_local[1]], half.map(|v| v + reach), w);
        let (hole, all) = if sure { (within(-deep - 1.0), within(outward + 4.0)) } else { (0..0, 0..w) };
        let all = all.start.saturating_sub(1)..(all.end + 1).min(w);
        let hole = if hole.len() > 2 { hole.start + 1..hole.end - 1 } else { all.end..all.end };
        (all.start..hole.start).chain(hole.end..all.end).map(move |i| (i, j))
    });
    for (i, j) in near {
        let value = &mut out[j * w + i];
        let [x, y] = apply(to_local, grid[0] as f64 + i as f64 + 0.5, grid[1] as f64 + j as f64 + 0.5);
        let p = [x - centre[0], y - centre[1]];
        // How far inside the rect's sides the pixel is
        let (u, v) = (half[0] - p[0].abs(), half[1] - p[1].abs());
        if u > deep && v > deep {
            continue;
        }
        if let Some([hole, outer]) = &quads {
            let [px, py] = [grid[0] as i64 + i as i64, grid[1] as i64 + j as i64];
            // Whether the quad whose sides lie `reach` outside the rect's holds the pixel: asked of the grid near a side
            // only (its corners move by less than 0.003 px)
            let held = |quad: &[[i64; 2]; 4], reach: f64| {
                let within = u.min(v) + reach;
                if within.abs() > 0.05 { within > 0.0 } else { grid_inside(quad, px, py) }
            };
            let reach = outward + if round { stroke_margin(outward) } else { 0.0 };
            let holds = [held(hole, -inward), held(outer, reach)];
            let screen = [px as f64 + 0.5, py as f64 + 0.5];
            let at = |x: f64, y: f64| {
                let [x, y] = apply(to_local, x, y);
                [x - centre[0], y - centre[1]]
            };
            *value = square_stroke_alpha(half, [outward, inward], (round, bevel, inner), holds, screen, at, blocks) as f32;
            continue;
        }
        let radius = quadrant_radius(p[0], p[1], radii);
        let outer_radius = if round || inner { radius + outward } else { 0.0 };
        let inner_radius = if round || !inner { (radius - inward).max(0.0) } else { 0.0 };
        let mut outside = box_distance(p, [half[0] + outward, half[1] + outward], outer_radius);
        let mut hole = box_distance(p, [half[0] - inward, half[1] - inward], inner_radius);
        if bevel && outward > 0.0 {
            let legs = if radius == 0.0 && position == "Center" { outward } else { thickness };
            let past = legs - u - v - 2.0 * outward;
            if radius > 0.0 {
                // A hard cut that keeps the pixels centred on it, at all four corners (ui-draw/stroke-linejoin)
                if past > TIE {
                    continue;
                }
            } else {
                outside = outside.max(past * std::f64::consts::FRAC_1_SQRT_2);
            }
        }
        if bevel && inner {
            hole = hole.max((3.0 * inward - u - v) * std::f64::consts::FRAC_1_SQRT_2);
        }
        let covered = stroke_outer_edge(outside, outer_radius, thickness, scale);
        if covered > 0.0 {
            *value = stroke_cover(covered, stroke_inner_edge(-hole, inner_radius, thickness, scale), most) as f32;
        }
    }
    out
}

/// Of a row of `count` pixels, the first one's centre at `start` from a box's centre and each next one `step` on: those in
/// the box of `half` size, which are one run. Empty at 0 when there are none.
fn columns_within(start: [f64; 2], step: [f64; 2], half: [f64; 2], count: usize) -> std::ops::Range<usize> {
    let (mut from, mut to) = (0.0, count as f64);
    for axis in 0..2 {
        let (start, step, half) = (start[axis], step[axis], half[axis]);
        if half <= 0.0 || step == 0.0 && start.abs() >= half {
            return 0..0;
        }
        if step != 0.0 {
            let ends = [(-half - start) / step, (half - start) / step];
            from = ends[0].min(ends[1]).max(from);
            to = (ends[0].max(ends[1]) + 1.0).min(to);
        }
    }
    let [from, to] = [from.ceil(), to.floor()];
    if from < to { from as usize..to as usize } else { 0..0 }
}

/// Whether [`border_stroke_alpha`] looks at every pixel of its rows: in the test that compares it with itself
#[cfg(not(test))]
fn whole_rows() -> bool {
    false
}
#[cfg(test)]
thread_local!(static WHOLE_ROWS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
#[cfg(test)]
fn whole_rows() -> bool {
    WHOLE_ROWS.get()
}

/// The hole of a border stroke around the square frame `rect` and the box it is drawn in, each as the rasterizer holds its
/// quad (geometry.rs grid_quad: corners on the 1/256 px grid), `to_screen` taking the rect to the screen. The last 10 pixels of
/// the 30 degree strokes in ui-draw/stroke-linejoin and rotation-nested, 0.0009 to 0.0013 px from a side, fall by these.
pub fn square_stroke_quads(rect: Rect, outward: f64, inward: f64, round: bool, to_screen: Transform) -> [[[i64; 2]; 4]; 2] {
    let grown = |by: f64| {
        let [w, h] = [(rect.w + 2.0 * by).max(0.0), (rect.h + 2.0 * by).max(0.0)];
        // (a stroke that closes its hole leaves a quad without area, which holds no pixel)
        let [w, h] = if w > 0.0 && h > 0.0 { [w, h] } else { [0.0, 0.0] };
        grid_quad(to_screen, Rect::new(rect.x - by, rect.y - by, w, h), [0.0; 2])
    };
    [grown(-inward), grown(outward + if round { stroke_margin(outward) } else { 0.0 })]
}

/// The coverage of a border stroke around a square frame (`half` size) that reaches `[outward, inward]` device px out of
/// it and into it, at the screen pixel centred on `screen`; `at` takes a point of the screen to one from the frame's
/// centre, `joins` is (round, bevel, inner position), `holds` whether the hole's quad and the outer one hold the pixel
/// ([`square_stroke_quads`]) and `blocks` [`corner_blocks_enabled`].
///
/// Studio cuts such a stroke hard: a pixel is in the hole, or past a Miter's or Bevel's outer edge, or not, by its centre,
/// and a centre on an edge counts for a left or top one. Only a Round join's outer edge is soft: a fill's smoothstep over
/// the slope in the pixel's 2 x 2 block (corner_values_at), around a box whose corners have the reach and half a pixel more
/// as their radius, cut [`stroke_margin`] past the box. On ui-draw/stroke-border-thickness, stroke-linejoin,
/// stroke-position-sizing and basic-draw (1.5x) that leaves no pixel more than 2/255 off.
fn square_stroke_alpha(
    half: [f64; 2],
    [outward, inward]: [f64; 2],
    (round, bevel, inner): (bool, bool, bool),
    [in_hole, in_outer]: [bool; 2],
    screen: [f64; 2],
    at: impl Fn(f64, f64) -> [f64; 2],
    blocks: bool,
) -> f64 {
    let p = at(screen[0] + 2.0 * TIE, screen[1] + TIE);
    let (u, v) = (half[0] - p[0].abs(), half[1] - p[1].abs());
    if !in_outer || in_hole && !(bevel && inner && u + v < 3.0 * inward) {
        return 0.0;
    }
    // (a Center bevel's legs are the outer half of the stroke, an Outer one's the whole)
    if bevel && outward > 0.0 && u + v + outward < 0.0 {
        return 0.0;
    }
    if !round || outward <= 0.0 {
        return 1.0;
    }
    let (outer, radius) = ([half[0] + outward, half[1] + outward], outward + 0.5);
    let distance = |x: f64, y: f64| box_distance(at(x, y), outer, radius);
    let [x, y] = screen;
    let slope = if blocks {
        let (bx, by) = (((x - 0.5) / 2.0).floor() * 2.0 + 0.5, ((y - 0.5) / 2.0).floor() * 2.0 + 0.5);
        let corner = distance(bx, by);
        (distance(bx + 1.0, by) - corner).abs() + (distance(bx, by + 1.0) - corner).abs()
    } else {
        let (q, right, below) = (at(x, y), at(x + 1.0, y), at(x, y + 1.0));
        box_slope(q, outer, [radius; 4], [right[0] - q[0], right[1] - q[1]], [below[0] - q[0], below[1] - q[1]], 1.0)
    };
    corner_edge(distance(x, y), slope)
}

/// A border UIStroke's alpha byte of a pixel from its coverage and vertex alpha `a` (0 to 255)
pub fn stroke_alpha_byte(coverage: f64, a: f64) -> u8 {
    (coverage * a).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_region_holds_the_whole_fields_values() {
        for radii in [[0.0; 4], [3.25, 8.5, 12.0, 1.0], [100.0, 2.0, 20.0, 9.5]] {
            let whole = corner_coverage(57, 43, radii);
            for [x, y, w, h] in [[0, 0, 13, 11], [43, 31, 14, 12], [7, 5, 31, 29], [20, 18, 9, 7]] {
                let region = corner_coverage_region(57, 43, radii, x, y, w as u32, h as u32);
                for (k, value) in region.iter().enumerate() {
                    let (i, j) = (k as i32 % w, k as i32 / w);
                    assert_eq!(*value, whole[((y + j) * 57 + x + i) as usize], "{radii:?} crop {x},{y} pixel {i},{j}");
                }
            }
        }
        assert!(corner_coverage_region(57, 43, [3.0; 4], 4, 4, 0, 8).is_empty());
    }
    /// The pixels a stroke's rows leave out are ones without coverage: every pixel looked at gives the same values
    #[test]
    fn a_rows_left_out_pixels_have_no_coverage() {
        let mut painted = 0;
        let mut same = |rect: Rect, radii: [f64; 4], limit: f64, thickness: f64, grid: [i32; 2], size: [u32; 2], to_local: Transform| {
            for (position, joins) in ["Inner", "Center", "Outer"].into_iter().flat_map(|p| ["Round", "Miter", "Bevel"].map(|j| (p, j))) {
                let [rows, whole] = [false, true].map(|whole| {
                    WHOLE_ROWS.set(whole);
                    border_stroke_alpha(rect, radii, limit, thickness, position, joins, grid, size, to_local, 1.25)
                });
                let apart = rows.iter().zip(&whole).position(|(a, b)| a.to_bits() != b.to_bits());
                assert_eq!(apart, None, "{position} {joins} {rect:?} {radii:?} {thickness} {grid:?} {to_local:?}");
                painted += whole.iter().filter(|v| **v > 0.0).count();
            }
        };
        for (turn, scale) in [0.0, 1e-9, 7.0, 45.0, 90.0, 133.0, 180.0, 269.9_f64].into_iter().flat_map(|t| [0.02, 0.4, 1.0, 2.5, 300.0].map(|s| (t, s))) {
            let (sin, cos) = turn.to_radians().sin_cos();
            let to_local = invert([cos * scale, sin * scale, -sin * scale, cos * scale, 41.3, 37.0]);
            for (rect, radii) in [
                (Rect::new(-30.0, -20.0, 60.0, 40.0), [0.0; 4]),
                (Rect::new(-31.7, -22.4, 61.3, 40.9), [9.0, 0.0, 4.5, 20.0]),
                (Rect::new(-1500.0, -900.0, 3000.0, 1800.0), [12.0; 4]),
                (Rect::new(-3.0, -20.0, 0.0, 40.0), [0.0; 4]),
            ] {
                for thickness in [0.3, 1.0, 4.0, 26.0] {
                    same(rect, radii, rect.w.min(rect.h) / 2.0, thickness, [-3, -5], [90, 80], to_local);
                }
            }
        }
        // A pixel exactly on the hole's edge, a translation no sum keeps the places of, and a size past every number
        same(Rect::new(0.0, 0.0, 32.0, 32.0), [0.0; 4], 16.0, 1.0, [0, 26], [1, 1], [32768.0, 0.0, 0.0, 1.0, -16357.0, 0.0]);
        let far = 2.0_f64.powi(56);
        for step in [1.0, 3.0, 8.0] {
            same(Rect::new(far, 0.0, 64.0, 40.0), [0.0; 4], 20.0, 2.0, [-8, -4], [90, 48], [step, 0.0, 0.0, 1.0, far, 0.0]);
        }
        for size in [f64::INFINITY, 1e300] {
            same(Rect::new(0.0, 0.0, size, 40.0), [0.0; 4], 20.0, 2.0, [-8, -4], [40, 48], super::super::geometry::IDENTITY);
        }
        assert!(painted > 100_000, "{painted}");
    }
    #[test]
    fn inner_stroke_has_a_hole() {
        let a = border_stroke_alpha(
            Rect::new(0.0, 0.0, 8.0, 8.0),
            [0.0; 4],
            4.0,
            2.0,
            "Inner",
            "Miter",
            [0, 0],
            [8, 8],
            super::super::geometry::IDENTITY,
            1.0,
        );
        assert_eq!(a[0], 1.0);
        assert_eq!(a[3 * 8 + 3], 0.0);
        assert_eq!(a[7 * 8 + 7], 1.0);
    }
}
