//! UICorner and UIStroke coverage in device space. How an edge covers a pixel is edges.rs's; shadows are shadows.rs's.
use super::edges::{
    TIE, box_distance, box_slope, corner_edge, soft_stroke_margin, stroke_cover, stroke_edge, stroke_hole, stroke_margin,
};
use super::geometry::{Rect, Transform, apply, grid_inside, grid_quad, invert};

/// The UICorner radius of the quadrant holding the rect-centred point (px, py): radii are (tl, tr, br, bl)
pub fn quadrant_radius(px: f64, py: f64, radii: [f64; 4]) -> f64 {
    radii[quadrant(px, py)]
}

/// The quarter of a box that a point from its centre is in, as an index of its radii
fn quadrant(px: f64, py: f64) -> usize {
    if py < 0.0 {
        if px < 0.0 { 0 } else { 1 }
    } else if px < 0.0 {
        3
    } else {
        2
    }
}

/// A `w` x `h` px rounded rect's coverage, a value per pixel
pub fn corner_coverage(w: u32, h: u32, radii: [f64; 4]) -> Vec<f64> {
    corner_coverage_window(w, h, radii, w as f64, h as f64, [0, 0, w, h], None)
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

/// corner_coverage's values in the `pw` x `ph` pixels from (x0, y0) alone, the radii clamped to `limit` (half the unsnapped
/// short side of a snapped fill), for a fill whose pixel (0, 0) is the screen's pixel `origin`: each pixel's slope is
/// its 2 x 2 block's, as a GPU's coarse derivative takes it ([`corner_values_at`]). None: the exact slope.
#[allow(clippy::too_many_arguments)]
pub fn corner_coverage_region_on_screen(w: u32, h: u32, radii: [f64; 4], limit: f64, x0: i32, y0: i32, pw: u32, ph: u32, origin: Option<[i64; 2]>) -> Vec<f64> {
    let half = [w as f64 / 2.0, h as f64 / 2.0];
    let radii = radii.map(|r| r.max(0.0).min(limit));
    corner_values_at([x0 as i64, y0 as i64], [pw as usize, ph as usize], half, radii, |i, j| [i as f64 + 0.5 - half[0], j as f64 + 0.5 - half[1]], 1.0, origin)
}

/// A rounded rect of `rw` x `rh` px stretched over `w` x `h` pixels (raw extents keep a CanvasGroup's unsnapped size):
/// its values over the columns and rows [x0, x1) x [y0, y1) of the w x h field only (a group
/// wider or taller than a texture can be keeps the part it draws). `origin`: the place of its pixel (0, 0) in a 2 x 2 block of
/// screen pixels ([`block_place`]), whose slope each pixel takes ([`corner_values_at`]). None: the exact slope.
pub fn corner_coverage_window(w: u32, h: u32, radii: [f64; 4], rw: f64, rh: f64, window: [u32; 4], origin: Option<[i64; 2]>) -> Vec<f64> {
    let [x0, y0] = [window[0].min(w), window[1].min(h)];
    let [x1, y1] = [window[2].clamp(x0, w), window[3].clamp(y0, h)];
    let half = [rw / 2.0, rh / 2.0];
    let radii = radii.map(|r| r.max(0.0).min(half[0].min(half[1])));
    let step = [rw / w as f64, rh / h as f64];
    corner_values_at(
        [x0 as i64, y0 as i64],
        [(x1 - x0) as usize, (y1 - y0) as usize],
        half,
        radii,
        |i, j| [(i as f64 + 0.5) * step[0] - half[0], (j as f64 + 0.5) * step[1] - half[1]],
        (step[0] * step[1]).sqrt(),
        origin,
    )
}

/// The coverage of `size` pixels from `from` of a rounded box (`half` size, `radii`): `place` gives a pixel centre's
/// point from the box's centre, `unit` how many of the box's units a pixel is wide. A pixel far from every side is
/// covered without asking the edge.
pub fn corner_values(from: [i64; 2], size: [usize; 2], half: [f64; 2], radii: [f64; 4], place: impl Fn(i64, i64) -> [f64; 2], unit: f64) -> Vec<f64> {
    corner_values_at(from, size, half, radii, place, unit, None)
}

/// How far from a pixel's centre, in the axes of a turned box, a point of the quarter it belongs to is when it lies on the line
/// between two: the one on its right on the screen, or below it if the line is level (data/studio/turned-corners.json,
/// slice-corners.json; uber.frag.glsl ownSide)
pub fn own_side(to_local: Transform) -> [f64; 2] {
    [0, 1].map(|k| 0.004_f64.copysign(if to_local[k].abs() > 1e-6 { to_local[k] } else { to_local[k + 2] }))
}

/// The coverage of the pixel `at`, whose quarter's corner has `radius`: [`corner_values_at`]'s, for a turned box too, as the
/// shader takes it (cornerCoverageBlock)
pub fn corner_value(at: [i64; 2], half: [f64; 2], radius: f64, place: impl Fn(i64, i64) -> [f64; 2], unit: f64, origin: Option<[i64; 2]>) -> f64 {
    let [i, j] = at;
    let distance = |i: i64, j: i64| box_distance(place(i, j), half, radius) / unit;
    let slope = match origin {
        // (the block's top left pixel, and the differences to its neighbours across and down)
        Some(o) => {
            let (bi, bj) = (i - (i + o[0]).rem_euclid(2), j - (j + o[1]).rem_euclid(2));
            let corner = distance(bi, bj);
            (distance(bi + 1, bj) - corner).abs() + (distance(bi, bj + 1) - corner).abs()
        }
        // (the slope from where the next pixel across and the next one down land in the box's units)
        None => {
            let (p, right, below) = (place(i, j), place(i + 1, j), place(i, j + 1));
            box_slope(p, half, [radius; 4], [right[0] - p[0], right[1] - p[1]], [below[0] - p[0], below[1] - p[1]], unit)
        }
    };
    corner_edge(distance(i, j), slope)
}

/// [`corner_values`] for pixels of which (0, 0) is the screen's pixel `origin`. Studio takes a pixel's slope as a GPU's
/// coarse derivative: one for each 2 x 2 block of the screen's pixels, the blocks starting at even pixels, each the
/// differences from the block's top left pixel to the one beside it and the one below. On ui-draw/corner-radius-sweep
/// (radii 1 to 32 at 1.5x) that leaves 12 pixels more than 2/255 off where the exact slope leaves 60, and blocks starting
/// at odd pixels 80 to 152. All three distances are taken with the radius of the quarter that the pixel itself is in, also
/// where its block reaches into another one, and in the quarter of a corner of radius 0 the box's edge is hard
/// (data/studio/slice-corners.json). None: the exact slope ([`box_slope`]).
#[allow(clippy::too_many_arguments)]
pub fn corner_values_at(from: [i64; 2], size: [usize; 2], half: [f64; 2], radii: [f64; 4], place: impl Fn(i64, i64) -> [f64; 2], unit: f64, origin: Option<[i64; 2]>) -> Vec<f64> {
    let deep = radii.iter().fold(0.0, |most: f64, r| most.max(*r)) + 3.0 * unit;
    // (a pixel centre on the line between two corners is the right or lower one's, whichever side a sum's rounding puts it on)
    let [first, right, below] = [[0, 0], [1, 0], [0, 1]].map(|[i, j]| place(i, j));
    let side = own_side([right[0] - first[0], right[1] - first[1], below[0] - first[0], below[1] - first[1], 0.0, 0.0]);
    let mut out = Vec::with_capacity(size[0] * size[1]);
    for j in from[1]..from[1] + size[1] as i64 {
        for i in from[0]..from[0] + size[0] as i64 {
            let p = place(i, j);
            let radius = quadrant_radius(p[0] + side[0], p[1] + side[1], radii);
            out.push(if half[0] - p[0].abs() > deep && half[1] - p[1].abs() > deep {
                1.0
            } else if origin.is_some() && radius <= 0.0 {
                if box_distance(p, half, 0.0) <= 0.0 { 1.0 } else { 0.0 }
            } else {
                corner_value([i, j], half, radius, &place, unit, origin)
            });
        }
    }
    out
}

/// How far out of its frame a border stroke of width `thickness` reaches at `position` (Inner, Center or Outer)
pub fn stroke_reach(position: &str, thickness: f64) -> f64 {
    match position {
        "Inner" => 0.0,
        "Center" => thickness / 2.0,
        _ => thickness,
    }
}

/// The border stroke that Studio draws for a UIStroke: one around the frame's box grown by `grow` on every side, with corners of
/// `radii`, that reaches `outward` out of that box ([`place_stroke`])
#[derive(Debug, PartialEq)]
pub struct PlacedStroke<'a> {
    pub grow: f64,
    pub radii: [f64; 4],
    pub outward: f64,
    pub joins: &'a str,
    /// Inside a square frame: the frame's old border, moved in (four plain bars, whatever the joins), unless a UIGradient
    /// colours it
    pub bars: bool,
}

/// Where a border stroke of width `thickness` lies around a frame with corners of `radii` when its BorderOffset is `offset` (all
/// in device px; data/studio/stroke-border-offset.json).
///
/// The offset moves the stroke's edges alone. A corner of the frame that is round goes on around the same centre, so the
/// stroke's outer radius is the frame's, the offset and the stroke's reach together, and at 0 the corner is square. Beside a
/// square corner a Round or Bevel join is as large as the stroke's reach out of the frame, at most its thickness.
///
/// With Miter or Bevel joins a round corner shows on the hole while the stroke counts as Outer or Center, and on the outer edge
/// once it counts as Inner: a Center one does with a negative offset (recorded from -2 px).
pub fn place_stroke<'a>(radii: [f64; 4], position: &str, joins: &'a str, thickness: f64, offset: f64) -> PlacedStroke<'a> {
    let reach = offset + stroke_reach(position, thickness);
    // (the size of a join at a square corner)
    let join = reach.max(0.0).min(thickness);
    if radii.iter().all(|r| *r <= 0.0) {
        let bars = reach <= 0.0;
        // (reach - join, also for a thickness that is infinite in float32)
        let grow = if reach > thickness { reach - thickness } else { reach.min(0.0) };
        return PlacedStroke { grow, radii, outward: join, joins: if bars { "Miter" } else { joins }, bars };
    }
    if offset == 0.0 {
        return PlacedStroke { grow: 0.0, radii, outward: reach, joins, bars: false };
    }
    if joins != "Miter" && joins != "Bevel" {
        let radii = radii.map(|r| if r > 0.0 { (r + reach).max(0.0) } else { join });
        let bars = radii == [0.0; 4];
        return PlacedStroke { grow: reach, radii, outward: 0.0, joins: if bars { "Miter" } else { joins }, bars };
    }
    let outward = match position {
        "Center" if offset < 0.0 => 0.0,
        "Center" if offset >= thickness / 2.0 => thickness,
        _ => stroke_reach(position, thickness),
    };
    let grow = reach - outward;
    PlacedStroke { grow, radii: radii.map(|r| if r > 0.0 { (r + grow).max(0.0) } else { 0.0 }), outward, joins, bars: false }
}

/// The coverage of a border stroke of width `thickness` around `rect` (both in device px), a value for each of the
/// `size` pixels from `grid`, `to_local` taking a pixel to the rect's space. `outward`: how much of it lies outside the rect
/// ([`stroke_reach`]); `joins`: Round, Miter or Bevel; `limit`: what the radii are clamped to; `scale`: device px per GUI px.
/// `grid` is the screen's pixel: a soft outer edge takes its slope per 2 x 2 block of them.
#[allow(clippy::too_many_arguments)]
pub fn border_stroke_alpha(
    rect: Rect,
    radii: [f64; 4],
    limit: f64,
    thickness: f64,
    outward: f64,
    joins: &str,
    grid: [i32; 2],
    size: [u32; 2],
    to_local: Transform,
    scale: f64,
) -> Vec<f32> {
    border_stroke_rows(rect, radii, limit, thickness, outward, joins, grid, size, to_local, scale, false)
}

/// Farther than this from a hard side the 1/256 px grid can't change which pixels are inside (it moves a quad's corners by less
/// than 0.003 px)
const ON_SIDE: f64 = 0.05;

/// [`border_stroke_alpha`]; `whole`: every pixel of its rows worked out in full, for the test that compares the two
#[allow(clippy::too_many_arguments)]
fn border_stroke_rows(
    rect: Rect,
    radii: [f64; 4],
    limit: f64,
    thickness: f64,
    outward: f64,
    joins: &str,
    grid: [i32; 2],
    size: [u32; 2],
    to_local: Transform,
    scale: f64,
    whole: bool,
) -> Vec<f32> {
    let radii = radii.map(|r| r.max(0.0).min(limit));
    let half = [rect.w / 2.0, rect.h / 2.0];
    let centre = [rect.x + half[0], rect.y + half[1]];
    let inward = thickness - outward;
    let (round, bevel, inner) = (joins != "Miter" && joins != "Bevel", joins == "Bevel", outward <= 0.0);
    // Pixels farther in than this are in the hole whatever the corners do (a round one of the hole ends as deep as the frame's)
    let deep = radii.iter().fold(inward, |most: f64, r| most.max(*r)) + 3.0 + if bevel { inward } else { 0.0 };
    let shape = FrameStroke::new(half, radii, [outward, inward], (round, bevel, inner), scale);
    let (hole, outers) = stroke_quads(rect, outward, inward, shape.margins, invert(to_local));
    let blocks = corner_blocks_enabled();
    let [w, h] = size.map(|v| v as usize);
    let mut out = vec![0.0; w * h];
    // A row's pixels near the stroke: none of its hole, nor of the empty corners around a turned one and its margin. Both runs
    // stay a unit and a pixel on the safe side, and a row is taken whole where a sum could round by more
    let sure = to_local.iter().chain(&centre).chain(&half).chain(&[deep, outward, scale]).all(|v| v.abs() < 1e9) && !whole;
    // Farther than this from an edge no ramp, slope (at most as long as a pixel across and one down) or tie reaches a pixel
    let clear = if sure { 0.55 * (to_local[0].hypot(to_local[1]) + to_local[2].hypot(to_local[3])).max(1.0) } else { f64::INFINITY };
    let open = shape.most >= 1.0 && !(bevel && inner);
    let near = (0..h).flat_map(|j| {
        let start = apply(to_local, grid[0] as f64 + 0.5, grid[1] as f64 + j as f64 + 0.5);
        let within = |reach: f64| columns_within([start[0] - centre[0], start[1] - centre[1]], [to_local[0], to_local[1]], half.map(|v| v + reach), w);
        let (hole, all) = if sure { (within(-deep - 1.0), within(outward + stroke_margin(scale) + 4.0)) } else { (0..0, 0..w) };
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
        if !whole && u > deep && v > deep {
            continue;
        }
        // Most pixels are clear of every edge: outside the stroke, in its hole, or whole
        if sure {
            let [radius, hole] = [radii, shape.holes].map(|radii| quadrant_radius(p[0], p[1], radii));
            // (a square hole's edge is hard: only pixels centred next to it are in doubt)
            let beside = if hole > 0.0 { clear } else { ON_SIDE };
            if u.min(v) < -outward - stroke_margin(scale) - clear || open && box_depth(u - inward, v - inward, hole) > beside {
                continue;
            }
            if u.min(v) < inward - beside && (inner || !bevel) && box_depth(u + outward, v + outward, radius + outward + 0.5) > clear {
                *value = 1.0;
                continue;
            }
        }
        let [px, py] = [grid[0] as i64 + i as i64, grid[1] as i64 + j as i64];
        // Whether the quad whose sides lie `reach` outside the rect's holds the pixel: asked of the grid near a side only
        let held = |quad: &[[i64; 2]; 4], reach: f64| {
            let within = u.min(v) + reach;
            if within.abs() > ON_SIDE { within > 0.0 } else { grid_inside(quad, px, py) }
        };
        let quarter = quadrant(p[0], p[1]);
        let holds = [held(&hole, -inward), held(&outers[quarter], outward + shape.margins[quarter])];
        let screen = [px as f64 + 0.5, py as f64 + 0.5];
        let at = |x: f64, y: f64| {
            let [x, y] = apply(to_local, x, y);
            [x - centre[0], y - centre[1]]
        };
        *value = shape.alpha(holds, screen, at, blocks, clear) as f32;
    }
    out
}

/// How deep a point `u` and `v` inside two sides of a box lies in it, its corner between them rounded by `radius`
fn box_depth(u: f64, v: f64, radius: f64) -> f64 {
    let (x, y) = (radius - u, radius - v);
    if x > 0.0 && y > 0.0 { radius - (x * x + y * y).sqrt() } else { u.min(v) }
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

/// A border stroke around a frame, in device pixels: `half` its half size, `radii` its corner radii, the
/// stroke reaching `outward` out of it and `inward` into it. `scale`: device pixels per GUI pixel.
///
/// Each quarter of the frame is one of two kinds, by whether the hole's own corner in it is round (data/studio/
/// stroke-corners.json, strokes at 1.25x):
/// - Round, the corner's radius larger than `inward`: both edges are the plain ramp ([`stroke_edge`]), multiplied. Beside a
///   quarter of the other kind the hole's straight sides are cut hard on top.
/// - Square, and always for an Inner stroke of Miter or Bevel joins: the hole is cut hard, and the outer edge is that of a
///   stroke around a square frame, a fill's smoothstep over a corner with half a pixel more radius. Around square frames that
///   leaves no pixel of ui-draw/stroke-border-thickness, stroke-linejoin, stroke-position-sizing and basic-draw (1.5x) more
///   than 2/255 off.
///
/// A Miter's or Bevel's outer side is hard in both. A pixel is on one side of a hard edge by its centre ([`stroke_quads`]), one on
/// the edge counting for a left or top one.
struct FrameStroke {
    half: [f64; 2],
    radii: [f64; 4],
    outward: f64,
    inward: f64,
    round: bool,
    bevel: bool,
    inner: bool,
    /// The radii of the hole's own corners, and how far past the stroke's box each quarter goes
    holes: [f64; 4],
    margins: [f64; 4],
    /// Whether a corner of the hole is square
    mixed: bool,
    /// [`stroke_hole`]
    most: f64,
}

impl FrameStroke {
    fn new(half: [f64; 2], radii: [f64; 4], [outward, inward]: [f64; 2], (round, bevel, inner): (bool, bool, bool), scale: f64) -> Self {
        let holes = radii.map(|r| if round || !inner { (r - inward).max(0.0) } else { 0.0 });
        let margin = |radius: f64, soft: bool| {
            // (a small outer corner stops at the box only where the hole's is square. An inner Bevel's round one does not: with a
            // radius of 1 GUI px it still paints the pixels centred on its box's right and bottom sides, which a Miter leaves out:
            // Offset_Bevel and Offset_Miter in data/studio/stroke-corners.json)
            if !soft && (round || inner) && !(bevel && radius > 0.0) {
                soft_stroke_margin(radius + outward, scale)
            } else if soft || bevel && (inner || inward > 0.0 && radius == 0.0) {
                stroke_margin(scale)
            } else {
                0.0
            }
        };
        let margins = [0, 1, 2, 3].map(|k| margin(radii[k], holes[k] > 0.0));
        let mixed = holes.iter().any(|r| *r <= 0.0);
        Self { half, radii, outward, inward, round, bevel, inner, holes, margins, mixed, most: stroke_hole(half, inward) }
    }

    /// The coverage of the screen pixel centred on `screen`; `holds`: whether the hole's quad and the outer one of its quarter
    /// hold it ([`stroke_quads`]), `at` takes a point of the screen to one from the frame's centre, `blocks` is
    /// [`corner_blocks_enabled`] and `clear` [`smooth_outer_edge`]'s
    fn alpha(&self, [in_hole, in_outer]: [bool; 2], screen: [f64; 2], at: impl Fn(f64, f64) -> [f64; 2], blocks: bool, clear: f64) -> f64 {
        let Self { half, outward, inward, round, bevel, inner, .. } = *self;
        let ([x, y], p) = (screen, at(screen[0], screen[1]));
        // (where a bevel's cut is tested)
        let tied = at(x + 2.0 * TIE, y + TIE);
        let (u, v) = (half[0] - tied[0].abs(), half[1] - tied[1].abs());
        let [radius, hole_radius] = [self.radii, self.holes].map(|of| quadrant_radius(p[0], p[1], of));
        let soft = hole_radius > 0.0;
        if !in_outer {
            return 0.0;
        }
        if bevel && !inner {
            // (a Center bevel's legs are the outer half of the stroke at a square corner, else the whole. Beside a round hole the
            // cut keeps the pixels centred on it at all four corners: ui-draw/stroke-linejoin)
            let legs = if radius == 0.0 { outward } else { outward + inward };
            let within = if soft { half[0] - p[0].abs() + half[1] - p[1].abs() + TIE } else { u + v };
            if within + 2.0 * outward < legs {
                return 0.0;
            }
        }
        let outer = [half[0] + outward, half[1] + outward];
        if soft {
            // Straight sides of the hole: outside the square that holds its round corner
            let side = u >= inward + hole_radius || v >= inward + hole_radius;
            if in_hole && side && self.mixed {
                return 0.0;
            }
            let outside = if round { stroke_edge(box_distance(p, outer, radius + outward)) } else { 1.0 };
            let hole = stroke_edge(box_distance(p, [half[0] - inward, half[1] - inward], hole_radius));
            return stroke_cover(outside, hole, self.most);
        }
        if in_hole {
            // An inner Bevel cuts the hole's corner off, as long as the stroke is wide: in a frame with a UICorner at most to the
            // middle of the hole's side, and not at a square corner beside round ones
            let legs = inward.min(half[0] - inward).min(half[1] - inward);
            if !(bevel && inner && (radius > 0.0 || self.radii == [0.0; 4]) && u + v < 2.0 * inward + legs) {
                return 0.0;
            }
        }
        if !(round || inner) || (radius <= 0.0 && outward <= 0.0) {
            return 1.0;
        }
        smooth_outer_edge(screen, at, outer, radius + outward + 0.5, blocks, clear)
    }
}

/// Whether a stroke's coverage depends on where its layer starts in a 2 x 2 block of screen pixels: whether it has a
/// [`smooth_outer_edge`], beside a square corner of its hole. `radii` are clamped to `limit`, as [`border_stroke_alpha`]'s
pub fn stroke_follows_blocks(radii: [f64; 4], limit: f64, [outward, inward]: [f64; 2], joins: &str) -> bool {
    let (round, inner) = (joins != "Miter" && joins != "Bevel", outward <= 0.0);
    let smooth = |r: f64| r + outward > 0.0 && (r <= inward || !round);
    corner_blocks_enabled() && (round || inner) && radii.iter().any(|r| smooth(r.max(0.0).min(limit)))
}

/// The soft outer edge of a stroke whose hole is cut hard: a fill's smoothstep around the box of half size `outer` and
/// corner radius `radius`, over the slope in the pixel's 2 x 2 block (corner_values_at). It ends nearer than `clear` to its line
fn smooth_outer_edge(screen: [f64; 2], at: impl Fn(f64, f64) -> [f64; 2], outer: [f64; 2], radius: f64, blocks: bool, clear: f64) -> f64 {
    let distance = |x: f64, y: f64| box_distance(at(x, y), outer, radius);
    let [x, y] = screen;
    let own = distance(x, y);
    if own.abs() > clear {
        return if own < 0.0 { 1.0 } else { 0.0 };
    }
    let slope = if blocks {
        let (bx, by) = (((x - 0.5) / 2.0).floor() * 2.0 + 0.5, ((y - 0.5) / 2.0).floor() * 2.0 + 0.5);
        let corner = distance(bx, by);
        (distance(bx + 1.0, by) - corner).abs() + (distance(bx, by + 1.0) - corner).abs()
    } else {
        let (q, right, below) = (at(x, y), at(x + 1.0, y), at(x, y + 1.0));
        box_slope(q, outer, [radius; 4], [right[0] - q[0], right[1] - q[1]], [below[0] - q[0], below[1] - q[1]], 1.0)
    };
    corner_edge(own, slope)
}

/// The hole of a border stroke around the frame `rect` and, for each quarter of the frame, the box it is drawn in, `margins` past
/// its own, each as the rasterizer holds its quad (geometry.rs grid_quad: corners on the 1/256 px grid), `to_screen` taking the rect to the screen.
/// The last 10 pixels of the 30 degree strokes in ui-draw/stroke-linejoin and rotation-nested, 0.0009 to 0.0013 px from a side,
/// fall by these.
fn stroke_quads(rect: Rect, outward: f64, inward: f64, margins: [f64; 4], to_screen: Transform) -> ([[i64; 2]; 4], [[[i64; 2]; 4]; 4]) {
    let grown = |by: f64| {
        let [w, h] = [(rect.w + 2.0 * by).max(0.0), (rect.h + 2.0 * by).max(0.0)];
        // (a stroke that closes its hole leaves a quad without area, which holds no pixel)
        let [w, h] = if w > 0.0 && h > 0.0 { [w, h] } else { [0.0, 0.0] };
        grid_quad(to_screen, Rect::new(rect.x - by, rect.y - by, w, h), [0.0; 2])
    };
    (grown(-inward), margins.map(|margin| grown(outward + margin)))
}

/// A border UIStroke's alpha byte of a pixel from its coverage and vertex alpha `a` (0 to 255)
pub fn stroke_alpha_byte(coverage: f64, a: f64) -> u8 {
    (coverage * a).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A fill's own coverage (corner_coverage_region_on_screen, the exact slope) is corner_coverage's, which the edges'
    /// tests hold, in every part of it
    #[test]
    fn a_region_holds_the_whole_fields_values() {
        for radii in [[0.0; 4], [3.25, 8.5, 12.0, 1.0], [100.0, 2.0, 20.0, 9.5]] {
            let whole = corner_coverage(57, 43, radii);
            for [x, y, w, h] in [[0, 0, 13, 11], [43, 31, 14, 12], [7, 5, 31, 29], [20, 18, 9, 7]] {
                let region = corner_coverage_region_on_screen(57, 43, radii, 21.5, x, y, w as u32, h as u32, None);
                assert_eq!(region.len(), (w * h) as usize);
                for (k, value) in region.iter().enumerate() {
                    let (i, j) = (k as i32 % w, k as i32 / w);
                    assert_eq!(*value, whole[((y + j) * 57 + x + i) as usize], "{radii:?} crop {x},{y} pixel {i},{j}");
                }
            }
        }
        assert!(corner_coverage_region_on_screen(57, 43, [3.0; 4], 21.5, 4, 4, 0, 8, None).is_empty());
    }
    /// The pixels a stroke's rows leave out are ones without coverage, and those clear of its edges have what the edges would
    /// give them: every pixel worked out in full gives the same values
    #[test]
    fn a_rows_left_out_pixels_have_no_coverage() {
        let mut painted = 0;
        let mut same = |rect: Rect, radii: [f64; 4], limit: f64, thickness: f64, grid: [i32; 2], size: [u32; 2], to_local: Transform| {
            for (outward, joins) in [0.0, 0.3, 0.5, 1.0].into_iter().flat_map(|share| ["Round", "Miter", "Bevel"].map(|j| (share * thickness, j))) {
                // (at a large scale the margin around the stroke is several pixels wide)
                let scale = if thickness == 4.0 { 64.0 } else { 1.25 };
                let [rows, whole] = [false, true].map(|whole| border_stroke_rows(rect, radii, limit, thickness, outward, joins, grid, size, to_local, scale, whole));
                let apart = rows.iter().zip(&whole).position(|(a, b)| a.to_bits() != b.to_bits());
                assert_eq!(apart, None, "{outward} {joins} {rect:?} {radii:?} {thickness} {grid:?} {to_local:?}");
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
            0.0,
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
