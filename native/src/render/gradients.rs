//! UIGradient: the gradient's parameter at a pixel, its colours between the keypoints and the dither
//! (notes/gradients.md).
use super::geometry::{array, component, f32_round as f, gpu8, number, Rect};
use serde::Serialize;
use serde_json::Value;

/// The value of a sequence just past t: where keypoints share t (a hard stop), the last of them's, which [`sequence`]
/// (the value arriving at t, the first's) leaves out
fn sequence_after(keys: &[Vec<f64>], t: f64, n: usize, default: f64) -> Vec<f64> {
    match keys.iter().rposition(|k| k[0] == t) {
        Some(last) if keys.iter().filter(|k| k[0] == t).count() > 1 => sequence(&keys[last..], t, n, default),
        _ => sequence(keys, t, n, default),
    }
}

fn sequence(keys: &[Vec<f64>], t: f64, n: usize, default: f64) -> Vec<f64> {
    if keys.is_empty() {
        return vec![default; n];
    }
    let val = |k: &Vec<f64>, i: usize| f(*k.get(i + 1).unwrap_or(&default));
    if t <= keys[0][0] {
        return (0..n).map(|i| val(&keys[0], i)).collect();
    }
    for pair in keys.windows(2) {
        let a = &pair[0];
        let b = &pair[1];
        if t <= b[0] {
            let s = if b[0] == a[0] {
                0.
            } else {
                f(f(f(t) - f(a[0])) / f(f(b[0]) - f(a[0])))
            };
            return (0..n)
                .map(|i| f(val(a, i) + f(f(val(b, i) - val(a, i)) * s)))
                .collect();
        }
    }
    (0..n).map(|i| val(keys.last().unwrap(), i)).collect()
}
pub fn gradient_vertex_field(
    g: &Value,
    raw: [f64; 4],
    bounds: [f64; 4],
    colour: [f64; 3],
    alpha: f64,
) -> Vec<f32> {
    gradient_vertex_field_quad(g, raw, bounds, colour, alpha, bounds)
}
/// The UIGradient field at the pixels `bounds` (device px). A crop (a clip, rows scrolled out) only limits
/// which pixels are evaluated, never how they are shaded.
pub fn gradient_vertex_field_quad(
    g: &Value,
    raw: [f64; 4],
    bounds: [f64; 4],
    colour: [f64; 3],
    alpha: f64,
    quad: [f64; 4],
) -> Vec<f32> {
    gradient_mesh(g, raw, colour, alpha, quad).field(bounds)
}

/// How the gradient's parameter runs over its rect (UIGradient.Type)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
enum Kind {
    Linear,
    Radial,
    Conical,
    Elliptical,
}

/// What lies beyond the gradient's ends (UIGradient.TileMode)
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
enum Tile {
    Clamp,
    Repeat,
    Mirror,
}

/// Keypoints closer together than this are drawn from a table over the part of the gradient the rect shows
const CLOSE: f64 = 1. / 256.;
/// The entries of the table an unevenly spaced list is drawn from, read with linear interpolation: entry i
/// holds the colour at i / 511 of the gradient (of the part shown, for close keypoints)
const TABLE: usize = 512;
/// How far right of and below a pixel's centre a conical gradient takes its angle (device px)
const CONICAL_NUDGE: f64 = 0.003;
/// The steps between two keypoints of an evenly spaced list: the colour is that of the nearest step
const STEPS: f64 = 256.;
/// How far past 1 the last keypoint of an unevenly spaced list sits
const LAST: f64 = 1. / 2048.;
/// The ordered dither added before a colour is cut to 8 bits, by device pixel (row y mod 4, column x mod 4)
const DITHER: [[f64; 4]; 4] = [
    [0. / 16., 8. / 16., 2. / 16., 10. / 16.],
    [12. / 16., 4. / 16., 14. / 16., 6. / 16.],
    [3. / 16., 11. / 16., 1. / 16., 9. / 16.],
    [15. / 16., 7. / 16., 13. / 16., 5. / 16.],
];

/// A UIGradient over a rect as Studio 0.747 draws it (notes/gradients.md): the parameter t of a pixel from
/// its place relative to the rect, the colours between the keypoints interpolated in squared space, and the
/// dither. [`GradientMesh::field`] shades pixels from these alone, through differences of rect and pixel
/// coordinates.
#[derive(Clone, Debug)]
pub struct GradientMesh {
    /// The rect's origin (device px); everything else is relative to it
    origin: [f64; 2],
    form: Form,
}

/// A gradient without its place: equal forms shade equal pixels at equal places relative to their origins
/// and to the dither's 4 px grid
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Form {
    kind: Kind,
    tile: Tile,
    /// The centre relative to the rect's origin, None when the rect has no area
    centre: Option<[f64; 2]>,
    /// A rect without area: the x of its middle, relative to its origin. t is 0 left of it and 1 from it on,
    /// whatever the rotation (fixtures/text-gradient-degenerate.luau: text in a box 0 px high or wide)
    middle: f64,
    /// Linear: the unit direction over the device px t spans from 0 to 1; radial: 1 / that radius
    slope: [f64; 2],
    /// The position carried across a whole-pixel quad for a stepped, oblique linear gradient.
    projection: Option<LinearProjection>,
    /// Conical: the rotation in turns and 1 / min(Scale, 1)
    turn: [f64; 2],
    /// Elliptical: the map from p - c to the ellipse's unit circle, by rows: the first axis (along the
    /// rotation) over half the rect's width times Scale, the second over half its height times Scale
    ellipse: [f64; 4],
    /// The keypoints of colour and transparency merged: t, the squared colour (0-1) and the opacity (0-1)
    knots: Vec<[f64; 5]>,
    /// The table of an unevenly spaced list: the t of its first and last entry and the entries
    table: Option<(f64, f64, Vec<[f64; 4]>)>,
    /// Whether the keypoints are cut to the part of the gradient the rect shows (close keypoints)
    cut: bool,
    /// The colour the keypoints multiply (0-255) and the opacity's scale
    colour: [f64; 3],
    alpha: f64,
}

/// `v - origin` when it is exact (TwoSum: no rounding error), else None
pub fn exact_difference(v: f64, origin: f64) -> Option<f64> {
    let s = v - origin;
    let b = s - v;
    let error = (v - (s - b)) + (-origin - b);
    (s.is_finite() && error == 0.0).then_some(s)
}

/// The gradient relative to a whole-pixel origin (GradientMesh::local)
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LocalMesh<'a> {
    origin: [f64; 2],
    dither: [i64; 2],
    form: &'a Form,
}

/// Approximate a screen position interpolated over the two triangles of a rect.
/// The barycentric derivative along x is h / (w * h), then the attribute changes
/// by w across that edge. Rounding those products separately matters near a step.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct LinearProjection {
    origin: [f64; 2],
    gain: [f64; 2],
    direction: [f32; 2],
    span: f32,
}

/// Round down to f32, as in the quad interpolation measurements.
fn round_down(v: f64) -> f64 {
    let rounded = v as f32;
    if f64::from(rounded) > v {
        f64::from(rounded.next_down())
    } else {
        f64::from(rounded)
    }
}

impl LinearProjection {
    fn new([x, y, w, h]: [f64; 4], direction: [f64; 2], span: f64) -> Option<Self> {
        // The size is in whole device pixels. Keep the fractional origin from layout.
        // At 2^23 and beyond, half-pixel centres are no longer representable in f32.
        if [x, y].iter().any(|&v| v < 0. || f(v) != v)
            || w.fract() != 0. || h.fract() != 0.
            || (x + w).max(y + h) > (1 << 23) as f64
            || !(span as f32).is_normal()
        {
            return None;
        }
        let inv_area = f(1. / (w * h));
        let gain = [round_down(round_down(h * inv_area) * w), round_down(round_down(w * inv_area) * h)];
        // Within one power-of-two interval f32 spacing stays constant. Translating
        // the origin to its start keeps the same rounding and lets moved layers share a key.
        let base = |start: f64, size: f64| {
            let power = (start as u32).checked_ilog2().map_or(0., |bit| (1 << bit) as f64);
            if start + size <= 2. * power { power + start.fract() } else { start }
        };
        Some(Self {
            origin: [base(x, w), base(y, h)],
            gain,
            direction: direction.map(|d| d as f32),
            span: span as f32,
        })
    }

    fn parameter(&self, p: [f64; 2], centre: [f64; 2]) -> f64 {
        let project = |i: usize| {
            let position = round_down(self.origin[i] + p[i] * self.gain[i]) - self.origin[i];
            (position - centre[i]) as f32 * self.direction[i]
        };
        f64::from((project(0) + project(1)) / self.span + 0.5)
    }
}

impl Form {
    /// t at the pixel centre `p`, relative to the rect's origin
    fn parameter(&self, p: [f64; 2]) -> f64 {
        let Some(centre) = self.centre else {
            return if p[0] >= self.middle { 1. } else { 0. };
        };
        let (x, y) = (p[0] - centre[0], p[1] - centre[1]);
        match self.kind {
            Kind::Linear => x * self.slope[0] + y * self.slope[1] + 0.5,
            Kind::Radial => (x * x + y * y).sqrt() * self.slope[0],
            // The angle is taken a little right of and below the pixel's centre: the pixel centred on the
            // gradient's centre is an eighth of a turn along, and a pixel whose centre lies on a step's
            // boundary (0.5 px below the centre's row, 81.5 px beside it, at Scale 0.5) falls on the far side.
            // Measured between 0.0025 and 0.0035 px (fixtures/gradient-probe-types.luau, the conical tiles)
            Kind::Conical => {
                let angle = (y + CONICAL_NUDGE).atan2(x + CONICAL_NUDGE);
                (angle / std::f64::consts::TAU - self.turn[0]).rem_euclid(1.) * self.turn[1]
            }
            Kind::Elliptical => {
                let u = x * self.ellipse[0] + y * self.ellipse[1];
                let v = x * self.ellipse[2] + y * self.ellipse[3];
                (u * u + v * v).sqrt()
            }
        }
    }
    /// t where the tile puts it on the list
    fn tiled(&self, t: f64) -> f64 {
        match self.tile {
            // (a list cut to the part shown is read where the pixel lies, also before 0 and past 1: its
            // entries there hold the end colours)
            Tile::Clamp if self.cut => t,
            Tile::Clamp => t.clamp(0., 1.),
            // (a pixel centred on a seam takes the end's colour, not the start's:
            // fixtures/gradient-probe-ends2.luau strip 6, both seams)
            Tile::Repeat => t - t.ceil() + 1.,
            Tile::Mirror => {
                let m = t.rem_euclid(2.);
                if m > 1. {
                    2. - m
                } else {
                    m
                }
            }
        }
    }
    /// The squared colour and the opacity at t
    fn value(&self, t: f64) -> [f64; 4] {
        let t = self.tiled(t);
        if let Some((lo, hi, entries)) = &self.table {
            let u = ((t - lo) / (hi - lo) * (entries.len() - 1) as f64).clamp(0., (entries.len() - 1) as f64);
            let i = (u.floor() as usize).min(entries.len() - 2);
            // (the weight between two entries has 8 bits: a pixel 0.0018 of an entry past a black first
            // entry is black, fixtures/gradient-probe-table.luau strip 18)
            let s = ((u - i as f64) * 256. + 0.5).floor() / 256.;
            let (a, b) = (entries[i], entries[i + 1]);
            return std::array::from_fn(|c| a[c] + (b[c] - a[c]) * s);
        }
        knot_value(&self.knots, t, STEPS)
    }
    /// The very small X slope of a vertical gradient can put the two ends of a
    /// row on different sides of a rounding boundary. Within one interpolation
    /// interval each component is monotone, so equal ends prove the whole row.
    fn constant_row(&self, left: [f64; 2], right: [f64; 2]) -> bool {
        let (a, b) = (self.pixel_parameter(left), self.pixel_parameter(right));
        if a == b {
            return true;
        }
        let same_interval = if let Some((lo, hi, entries)) = &self.table {
            let at = |t: f64| ((t - lo) / (hi - lo) * (entries.len() - 1) as f64).floor();
            at(a) == at(b)
        } else {
            let at = |t: f64| self.knots.partition_point(|knot| knot[0] < t);
            at(a) == at(b)
        };
        same_interval && self.value(a).map(f64::to_bits) == self.value(b).map(f64::to_bits)
    }

    fn pixel_parameter(&self, p: [f64; 2]) -> f64 {
        match (&self.projection, self.centre) {
            (Some(plane), Some(centre)) => plane.parameter(p, centre),
            _ => self.parameter(p),
        }
    }

    /// The field's RGBA at the device pixel (`px`, `py`), whose centre is `p` relative to the rect's origin
    fn shade(&self, p: [f64; 2], px: i64, py: i64) -> [f32; 4] {
        self.shade_at(self.pixel_parameter(p), px, py)
    }

    fn shade_at(&self, t: f64, px: i64, py: i64) -> [f32; 4] {
        let value = self.value(t);
        let dither = DITHER[py.rem_euclid(4) as usize][px.rem_euclid(4) as usize];
        let channel = |c: usize| (value[c].max(0.).sqrt() * self.colour[c] + dither).floor().clamp(0., 255.) as f32;
        [channel(0), channel(1), channel(2), (value[3] * self.alpha) as f32]
    }
}

/// The piecewise-linear value of `knots` (t, then four values) at t, held beyond its ends; with `steps`
/// above 0 the place between two knots is rounded to that many steps
fn knot_value(knots: &[[f64; 5]], t: f64, steps: f64) -> [f64; 4] {
    let tail = |k: &[f64; 5]| [k[1], k[2], k[3], k[4]];
    let (Some(first), Some(last)) = (knots.first(), knots.last()) else {
        return [1.; 4];
    };
    if t <= first[0] {
        return tail(first);
    }
    for pair in knots.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if t <= b[0] {
            let s = if b[0] > a[0] { (t - a[0]) / (b[0] - a[0]) } else { 1. };
            let s = if steps > 0. { (s * steps + 0.5).floor() / steps } else { s };
            return std::array::from_fn(|c| a[c + 1] + (b[c + 1] - a[c + 1]) * s);
        }
    }
    tail(last)
}

fn repeated_rows_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_GRADIENT_ROWS").as_deref() != Ok("0"))
}

impl GradientMesh {
    /// The gradient relative to the whole-pixel `origin`: its rect's origin minus `origin` (exact), the
    /// origin's place on the dither's grid and the gradient's form. Two gradients with equal local forms
    /// shade equal pixels at the same place relative to their origins (field() computes only differences of
    /// coordinates, each exact, so each operation rounds the same real number): a layer rasterized from one
    /// is the other's, moved by whole pixels. None when a coordinate minus the origin is inexact (or the
    /// origin is not whole).
    pub fn local(&self, origin: [f64; 2]) -> Option<LocalMesh<'_>> {
        if origin.iter().any(|v| v.fract() != 0.0 || !v.is_finite()) {
            return None;
        }
        Some(LocalMesh {
            origin: [exact_difference(self.origin[0], origin[0])?, exact_difference(self.origin[1], origin[1])?],
            dither: [(origin[0] as i64).rem_euclid(4), (origin[1] as i64).rem_euclid(4)],
            form: &self.form,
        })
    }
    /// The field's RGBA at the device position `p` (a pixel centre, or the place a resampled texel is drawn),
    /// dithered by the pixel `p` is in
    pub fn at(&self, p: [f64; 2]) -> [f64; 4] {
        let local = [p[0] - self.origin[0], p[1] - self.origin[1]];
        self.form.shade(local, p[0].floor() as i64, p[1].floor() as i64).map(f64::from)
    }
    /// The field's RGBA where a turned element draws the device pixel (`px`, `py`): `local` is that pixel's
    /// centre in the element's own axes (the space of the rect the gradient spans). The gradient turns with
    /// its element and keeps its steps, its table and the screen's dither (fixtures/gradient-probe-turned.luau)
    pub fn at_turned(&self, local: [f64; 2], px: i64, py: i64) -> [f32; 4] {
        // The inverse transform already located the sample. It did not travel across an axis-aligned quad.
        let t = self.form.parameter([local[0] - self.origin[0], local[1] - self.origin[1]]);
        self.form.shade_at(t, px, py)
    }
    /// Everything the field depends on, as bits (a cache key)
    pub fn bits(&self) -> Vec<u64> {
        let form = &self.form;
        let mut bits = vec![form.kind as u64, form.tile as u64, form.centre.is_some() as u64, form.middle.to_bits()];
        let numbers = self.origin.iter().chain(form.centre.iter().flatten()).chain(&form.slope).chain(&form.turn).chain(&form.ellipse).chain(&form.colour);
        bits.extend(numbers.chain([&form.alpha]).chain(form.knots.iter().flatten()).map(|v| v.to_bits()));
        if let Some(plane) = &form.projection {
            bits.extend(plane.origin.map(f64::to_bits));
            bits.extend(plane.gain.map(f64::to_bits));
            bits.extend(plane.direction.map(|d| u64::from(d.to_bits())));
            bits.push(u64::from(plane.span.to_bits()));
        }
        if let Some((lo, hi, entries)) = &form.table {
            bits.extend([lo.to_bits(), hi.to_bits()]);
            bits.extend(entries.iter().flatten().map(|v| v.to_bits()));
        }
        bits
    }
    /// The field (RGBA per pixel, row-major: the colour as whole levels 0-255 after the dither, the opacity
    /// 0-alpha) at the pixels `bounds` (whole device px)
    pub fn field(&self, bounds: [f64; 4]) -> Vec<f32> {
        self.field_where(bounds, |_| true)
    }
    /// field() at the pixels `keep` (by row-major index in `bounds`) takes, 0 at the rest: for pixels whose
    /// shading ignores the field (no coverage, a transparent sample)
    pub fn field_where(&self, bounds: [f64; 4], keep: impl Fn(usize) -> bool + Sync) -> Vec<f32> {
        let [x0, y0, x1, y1] = bounds;
        let w = (x1 - x0).max(0.) as usize;
        let h = (y1 - y0).max(0.) as usize;
        let mut field = vec![0.; w * h * 4];
        if w == 0 || h == 0 {
            return field;
        }
        // A horizontal field repeats every four rows, including its dither.
        // Keep the four source rows unmasked: a later row has its own mask.
        if let Some(strip) = self.repeated_rows(bounds) {
            for (i, pixel) in field.chunks_exact_mut(4).enumerate() {
                if keep(i) {
                    let j = (i % (4 * w)) * 4;
                    pixel.copy_from_slice(&strip[j..j + 4]);
                }
            }
            return field;
        }
        if self.vertical_rows(bounds) {
            for (y, row) in field.chunks_exact_mut(w * 4).enumerate() {
                let Some(strip) = self.row_period(bounds, y) else {
                    self.field_rows(row, [x0, y0 + y as f64], w, y * w, &keep);
                    continue;
                };
                for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                    if keep(y * w + x) {
                        let j = (x % 4) * 4;
                        pixel.copy_from_slice(&strip[j..j + 4]);
                    }
                }
            }
            return field;
        }
        let palette = (w * h >= PALETTE_PIXELS && palette_enabled()).then(|| Palette::new(&self.form)).flatten();
        let shade_rows = |rows: &mut [f32], top: usize| match &palette {
            Some(palette) => self.palette_rows(palette, rows, [x0, y0 + top as f64], w, top * w, &keep),
            None => self.field_rows(rows, [x0, y0 + top as f64], w, top * w, &keep),
        };
        // Rows are independent: a large field shades bands of rows in parallel
        if super::sampling::parallel_rows(w * h) {
            use rayon::prelude::*;
            let band = (super::sampling::PARALLEL_PIXELS / w).max(1);
            field.par_chunks_mut(band * w * 4).enumerate().for_each(|(i, rows)| shade_rows(rows, i * band));
        } else {
            shade_rows(&mut field, 0);
        }
        field
    }
    /// The four rows field(`bounds`) repeats when it is a horizontal field (row j of the field is row j % 4 of
    /// these, bit for bit: field_where copies them), else None
    pub fn repeated_rows(&self, bounds: [f64; 4]) -> Option<Vec<f32>> {
        let [x0, y0, x1, y1] = bounds;
        let w = (x1 - x0).max(0.) as usize;
        let h = (y1 - y0).max(0.) as usize;
        let horizontal = repeated_rows_enabled()
            && self.form.kind == Kind::Linear
            && self.form.centre.is_some()
            && bounds.iter().all(|v| v.fract() == 0. && v.abs() < i32::MAX as f64)
            && self.form.slope[1] == 0.
            && h >= 8
            && w > 0;
        if !horizontal {
            return None;
        }
        let mut strip = vec![0.; w * 4 * 4];
        self.field_rows(&mut strip, [x0, y0], w, 0, &|_| true);
        Some(strip)
    }
    /// Whether field_where shades `bounds` row by row from each row's four-pixel period (a vertical, clamped field:
    /// row_period), when it is not a horizontal field (repeated_rows)
    fn vertical_rows(&self, bounds: [f64; 4]) -> bool {
        let w = (bounds[2] - bounds[0]).max(0.) as usize;
        repeated_rows_enabled()
            && self.form.kind == Kind::Linear
            && self.form.centre.is_some()
            && bounds.iter().all(|v| v.fract() == 0. && v.abs() < i32::MAX as f64)
            && self.form.tile == Tile::Clamp
            && w >= 16
            && self.form.slope[0].abs() < 1e-9
    }
    /// Row y of a vertical field (vertical_rows) as its four-pixel period (pixel x of the row is period pixel x % 4),
    /// when its parameter is the same along the row (Form::constant_row), else None (the row is shaded per pixel)
    fn row_period(&self, bounds: [f64; 4], y: usize) -> Option<[f32; 16]> {
        let [x0, y0, x1, _] = bounds;
        let left = x0 + 0.5 - self.origin[0];
        let right = x1 - 0.5 - self.origin[0];
        let top = y0 + y as f64;
        let py = top + 0.5 - self.origin[1];
        if !self.form.constant_row([left, py], [right, py]) {
            return None;
        }
        let mut strip = [0.; 16];
        self.field_rows(&mut strip, [x0, top], 4, 0, &|_| true);
        Some(strip)
    }
    /// field(`bounds`) row by row, when field_where makes it from repeated parts: a horizontal field's four rows, or a
    /// vertical field's rows each as its four-pixel period (or whole). The values are field()'s, bit for bit.
    pub fn field_by_rows(&self, bounds: [f64; 4]) -> Option<FieldRows> {
        let h = (bounds[3] - bounds[1]).max(0.) as usize;
        if h == 0 {
            return None;
        }
        if let Some(strip) = self.repeated_rows(bounds) {
            return Some(FieldRows::Strip(strip));
        }
        if !self.vertical_rows(bounds) {
            return None;
        }
        let w = (bounds[2] - bounds[0]).max(0.) as usize;
        let rows = (0..h)
            .map(|y| match self.row_period(bounds, y) {
                Some(period) => RowValues::Period(period),
                None => {
                    let mut row = vec![0.; w * 4];
                    self.field_rows(&mut row, [bounds[0], bounds[1] + y as f64], w, y * w, &|_| true);
                    RowValues::Whole(row)
                }
            })
            .collect();
        Some(FieldRows::Rows(rows))
    }
    /// The colour (RGB) every pixel of field() takes when it is one whole colour throughout (a gradient of
    /// transparency alone over a whole colour: the dither leaves whole levels alone)
    pub fn uniform_colour(&self) -> Option<[f32; 3]> {
        let form = &self.form;
        let first = form.table.as_ref().map_or_else(|| form.knots.first().map(|k| [k[1], k[2], k[3]]), |t| t.2.first().map(|e| [e[0], e[1], e[2]]))?;
        let same = |v: [f64; 3]| v == first;
        let all = match &form.table {
            Some((.., entries)) => entries.iter().all(|e| same([e[0], e[1], e[2]])),
            None => form.knots.iter().all(|k| same([k[1], k[2], k[3]])),
        };
        let levels: [f64; 3] = std::array::from_fn(|c| first[c].max(0.).sqrt() * form.colour[c]);
        (all && levels.iter().all(|v| v.fract() < 1. / 16. && (0. ..=255.).contains(v))).then(|| levels.map(|v| v.floor() as f32))
    }
    /// field_where() over rows from the pixel `start` into `field` (`w` pixels a row, the first `offset` in
    /// the whole)
    fn field_rows(&self, field: &mut [f32], start: [f64; 2], w: usize, offset: usize, keep: &(impl Fn(usize) -> bool + Sync)) {
        for (k, pixel) in field.chunks_exact_mut(4).enumerate() {
            if !keep(offset + k) {
                continue;
            }
            let (px, py) = (start[0] + (k % w) as f64, start[1] + (k / w) as f64);
            let p = [px + 0.5 - self.origin[0], py + 0.5 - self.origin[1]];
            pixel.copy_from_slice(&self.form.shade(p, px as i64, py as i64));
        }
    }
    /// field_rows() with the colours read from the form's palette
    fn palette_rows(&self, palette: &Palette, field: &mut [f32], start: [f64; 2], w: usize, offset: usize, keep: &(impl Fn(usize) -> bool + Sync)) {
        let form = &self.form;
        match (form.kind, form.tile, form.cut, form.centre, &form.projection) {
            (Kind::Linear, Tile::Clamp, false, Some(centre), Some(plane)) => {
                self.palette_rows_at(palette, field, (start, w, offset), keep, |p| plane.parameter(p, centre).clamp(0., 1.));
            }
            // (the usual gradient: Form::parameter's and Form::tiled's arithmetic, the row's part of it once a row)
            (Kind::Linear, Tile::Clamp, false, Some(centre), None) => {
                let [across, down] = form.slope;
                self.palette_rows_at(palette, field, (start, w, offset), keep, |[x, y]| ((x - centre[0]) * across + (y - centre[1]) * down + 0.5).clamp(0., 1.));
            }
            _ => self.palette_rows_at(palette, field, (start, w, offset), keep, |p| form.tiled(form.parameter(p))),
        }
    }
    /// palette_rows() with the list's t at a pixel centre (relative to the rect's origin) from `t`
    fn palette_rows_at(&self, palette: &Palette, field: &mut [f32], (start, w, offset): ([f64; 2], usize, usize), keep: &(impl Fn(usize) -> bool + Sync), t: impl Fn([f64; 2]) -> f64) {
        for (y, row) in field.chunks_exact_mut(w * 4).enumerate() {
            let py = start[1] + y as f64;
            let dither = &DITHER[(py as i64).rem_euclid(4) as usize];
            let ly = py + 0.5 - self.origin[1];
            for (x, pixel) in row.chunks_exact_mut(4).enumerate() {
                if !keep(offset + y * w + x) {
                    continue;
                }
                let px = start[0] + x as f64;
                let lit = palette.at(t([px + 0.5 - self.origin[0], ly]));
                let dither = dither[(px as i64).rem_euclid(4) as usize];
                for (channel, colour) in pixel.iter_mut().zip(lit.colour) {
                    // (Form::shade's floor().clamp(0., 255.): the whole part of a colour between the two, no libm call)
                    *channel = (colour + dither).clamp(0., 255.) as i32 as f32;
                }
                pixel[3] = lit.alpha;
            }
        }
    }
}

/// The smallest field, in pixels, that takes its colours from a palette
const PALETTE_PIXELS: usize = 4096;

/// R_INTERFACE_GRADIENT_PALETTE=0: every pixel of a field interpolates its keypoints
fn palette_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_GRADIENT_PALETTE").as_deref() != Ok("0"))
}

/// Every colour a form's keypoints give: between two keypoints the place is rounded to STEPS steps (knot_value), so a
/// pixel's colour before the dither is one of STEPS + 1 a pair, or the list's first or last. A turned panel of half a
/// million pixels took three square roots a pixel, 4 to 6 ms of a menu's opening frames (FREEZE-1).
struct Palette {
    /// The keypoints' t
    times: Vec<f64>,
    /// The first keypoint's colour, STEPS + 1 for each pair, the last's
    colours: Vec<Lit>,
}

/// A colour of 0 to 255 before the dither, and the opacity, as Form::shade makes them
#[derive(Clone, Copy)]
struct Lit {
    colour: [f64; 3],
    alpha: f32,
}

impl Palette {
    /// None for a form read from a table (as many colours as a panel has pixels) or with no keypoint
    fn new(form: &Form) -> Option<Palette> {
        if form.table.is_some() || form.knots.is_empty() || form.knots.len() > 24 {
            return None;
        }
        let lit = |value: [f64; 4]| Lit { colour: std::array::from_fn(|c| value[c].max(0.).sqrt() * form.colour[c]), alpha: (value[3] * form.alpha) as f32 };
        let tail = |k: &[f64; 5]| lit([k[1], k[2], k[3], k[4]]);
        let mut colours = vec![tail(&form.knots[0])];
        for pair in form.knots.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            colours.extend((0..=STEPS as usize).map(|step| {
                let s = step as f64 / STEPS;
                lit(std::array::from_fn(|c| a[c + 1] + (b[c + 1] - a[c + 1]) * s))
            }));
        }
        colours.push(tail(&form.knots[form.knots.len() - 1]));
        Some(Palette { times: form.knots.iter().map(|k| k[0]).collect(), colours })
    }
    /// The colour at t (knot_value of the same keypoints, then Form::shade's square root and scale)
    fn at(&self, t: f64) -> &Lit {
        if t <= self.times[0] {
            return &self.colours[0];
        }
        for (i, pair) in self.times.windows(2).enumerate() {
            if t <= pair[1] {
                // (t is past pair[0]: the pair has a width, and the step is 0 to STEPS)
                let step = ((t - pair[0]) / (pair[1] - pair[0]) * STEPS + 0.5) as usize;
                return &self.colours[1 + i * (STEPS as usize + 1) + step];
            }
        }
        &self.colours[self.colours.len() - 1]
    }
}

/// gpu8(v / 255.) of every whole level v: a field's colours are whole levels, dithered
pub(super) struct LevelBytes([u8; 256]);

impl LevelBytes {
    /// gpu8(v as f64 / 255.)
    pub(super) fn byte(&self, v: f32) -> u8 {
        let level = v as u8;
        if level as f32 == v { self.0[level as usize] } else { super::geometry::gpu8(v as f64 / 255.) }
    }
}

pub(super) fn level_bytes() -> &'static LevelBytes {
    static BYTES: std::sync::OnceLock<LevelBytes> = std::sync::OnceLock::new();
    BYTES.get_or_init(|| LevelBytes(std::array::from_fn(|v| super::geometry::gpu8(v as f64 / 255.))))
}

/// field() of a whole-pixel box made from repeated parts (GradientMesh::field_by_rows)
pub enum FieldRows {
    /// A horizontal field: four rows, row j of the field is row j % 4 (`width` pixels each)
    Strip(Vec<f32>),
    /// A vertical field: each row
    Rows(Vec<RowValues>),
}
/// One row of a vertical field
pub enum RowValues {
    /// Four pixels, pixel x of the row being pixel x % 4
    Period([f32; 16]),
    Whole(Vec<f32>),
}
impl FieldRows {
    /// The field's RGBA at pixel (x, y) of the box, `width` pixels wide
    pub fn at(&self, x: usize, y: usize, width: usize) -> &[f32] {
        let at = match self {
            FieldRows::Strip(strip) => return &strip[(y % 4 * width + x) * 4..][..4],
            FieldRows::Rows(rows) => &rows[y],
        };
        match at {
            RowValues::Period(period) => &period[x % 4 * 4..][..4],
            RowValues::Whole(row) => &row[x * 4..][..4],
        }
    }
}

/// The UIGradient `g` over `raw` (the unsnapped rect it spans), multiplying `colour` (0-255) and `alpha`
/// (the opacity's scale). `_quad` (the pixels it is drawn over) does not change how a pixel is shaded.
pub fn gradient_mesh(
    g: &Value,
    raw: [f64; 4],
    colour: [f64; 3],
    alpha: f64,
    _quad: [f64; 4],
) -> GradientMesh {
    // Scenes exported with 4-decimal keypoints put fromRGB colours a hair off k / 255 (0.2510 for 64 / 255):
    // colour values within 0.0128 levels of k / 255 (|v * 255 - k| < 0.0128; 4 decimals move v * 255 by at
    // most 0.01275) snap back to k / 255; exact exports are unaffected.
    let colours: Vec<Vec<f64>> = array(&g["color"])
        .iter()
        .map(|k| {
            array(k)
                .iter()
                .enumerate()
                .map(|(i, v)| {
                    let v = number(v, 0.);
                    let n = (v * 255. + 0.5).floor();
                    if i > 0 && (v * 255. - n).abs() < 0.0128 {
                        n / 255.
                    } else {
                        v
                    }
                })
                .collect()
        })
        // (each followed by its squares, which the colours between two keypoints are mixed from)
        .map(|mut key: Vec<f64>| {
            if !key.is_empty() {
                key.resize(4, 1.);
                key.extend_from_within(1..);
                key[4..].iter_mut().for_each(|v| *v *= *v);
            }
            key
        })
        .filter(|v: &Vec<f64>| !v.is_empty())
        .collect();
    let transparency: Vec<Vec<f64>> = array(&g["transparency"])
        .iter()
        .map(|k| array(k).iter().map(|v| number(v, 0.)).collect())
        .filter(|v: &Vec<f64>| !v.is_empty())
        .collect();
    let kind = match g["type"].as_str() {
        Some("Radial") => Kind::Radial,
        Some("Conical") => Kind::Conical,
        Some("Elliptical") => Kind::Elliptical,
        _ => Kind::Linear,
    };
    let tile = match g["tile"].as_str() {
        Some("Repeat") => Tile::Repeat,
        Some("Mirror") => Tile::Mirror,
        _ => Tile::Clamp,
    };
    // UIGradient.Scale: "clamped to a minimum of 0.001 to avoid degenerate gradients" (the docs' UIGradient)
    let scale = number(&g["scale"], 1.).max(0.001);
    let angle = number(&g["rotation"], 0.) * std::f64::consts::PI / 180.;
    let (dx, dy) = (super::trig::cos(angle), super::trig::sin(angle));
    let (w, h) = (raw[2], raw[3]);
    let centre = (w > 0. && h > 0.).then(|| {
        [
            w / 2. + f(component(&g["offset"], 0, 0.)) * w,
            h / 2. + f(component(&g["offset"], 1, 0.)) * h,
        ]
    });
    let mut linear_span = 0.;
    let slope = match kind {
        Kind::Linear => {
            let along = |d: f64, size: f64| if d.abs() > 1e-9 { size / d.abs() } else { f64::INFINITY };
            linear_span = along(dx, w).min(along(dy, h)) * scale;
            [dx / linear_span, dy / linear_span]
        }
        Kind::Radial => [1. / ((w + h) / 4. * scale), 0.],
        Kind::Conical | Kind::Elliptical => [0., 0.],
    };
    let turn = [angle / std::f64::consts::TAU, 1. / scale.min(1.)];
    // Elliptical: t is the distance from the centre in an ellipse that touches the rect's edges, w / 2 along
    // Rotation's direction and h / 2 across it (the rect's own axes at Rotation 0), both times Scale: the
    // centre's t is 0, the edges' middles 1, the corners sqrt(2). The ellipse turns with Rotation (clockwise on
    // the screen, as a linear gradient's direction) and is clipped by the rect, so at 90 degrees on a wide rect
    // it runs off its top and bottom; Offset moves the centre along the screen's axes. Measured in Studio
    // 0.747 on 18 tiles of a white frame under a transparency of 0 to 1 (fixtures/gradient-probe-elliptical.luau:
    // 100x100, 150x60, 60x100, 150x30 and a fractional tile, Rotation 30, 45 and 90, Offset, Scale 0.5 and 2):
    // a conic fitted to t^2 has its centre within 0.02 px of c and semi-axes within 0.2 px of these, and this
    // t is within 1 level (rms 0.41) of every pixel's
    let ellipse = {
        let (a, b) = (w / 2. * scale, h / 2. * scale);
        [dx / a, dy / a, -dy / b, dx / b]
    };
    let mut form = Form {
        kind,
        tile,
        centre,
        middle: w.max(0.) / 2.,
        slope,
        projection: None,
        turn,
        ellipse,
        knots: Vec::new(),
        table: None,
        cut: false,
        colour,
        alpha,
    };

    // The keypoints of the two sequences merged; a keypoint of one takes the other's value there. A colour
    // there is interpolated in squared space like any other between two keypoints (Studio 0.751.0.7511605,
    // data/studio/gradient-merged-keypoints.json)
    let mut times: Vec<f64> = colours.iter().chain(transparency.iter()).map(|v| v[0]).filter(|t| (0. ..=1.).contains(t)).collect();
    times.extend([0., 1.]);
    times.sort_by(f64::total_cmp);
    times.dedup();
    let close = times.windows(2).any(|pair| pair[1] - pair[0] < CLOSE);
    // Close keypoints: the list is cut to the part of the gradient the rect shows (t at the rect's corners,
    // also where that lies before 0 or past 1), whose two ends become keypoints with the colours there,
    // and the cut list is drawn like any other: in steps when it is evenly spaced (a strip showing -1/8 to
    // 1/8 of a gradient whose first keypoint is black: keypoints at -1/8, 0 and 1/8), else from the table
    // over that part (fixtures/gradient-probe-lut.luau strips 2 and 3, gradient-probe-ends2.luau strip 7)
    let mut window = [0., 1.];
    if close && tile == Tile::Clamp && centre.is_some() {
        let corners = [[0., 0.], [w, 0.], [0., h], [w, h]].map(|p| form.parameter(p));
        let (low, high) = corners.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), t| (low.min(*t), high.max(*t)));
        let shown = match kind {
            Kind::Linear => [low, high],
            // A radial or elliptical list is cut at 0 and 1 / Scale, whatever the rect's shape, Offset and
            // Rotation, not at the corners' t. Above Scale 1 Studio holds the colour of t = 1 / Scale beyond it
            // (fixtures/gradient-probe-cut.luau, radial at Scale 1.1, 1.25, 2 and 4: the hold starts at 0.909,
            // 0.8, 0.5 and 0.25, also with the centre beyond the rect's edge; gradient-probe-elliptical.luau row 6
            // and tile 22). Below Scale 1 the list runs on to 1 / Scale, past its last keypoint: the table's
            // entries spread over 0 to 2 at Scale 0.5, so the ramp across a step between close keypoints is
            // twice as wide (gradient-probe-cut tiles 6 and 15, radial and elliptical at Scale 0.5)
            Kind::Radial | Kind::Elliptical => [0., 1. / scale],
            // A conical list's t runs from 0 to 1 / min(Scale, 1), and the list is cut there: at 0 and 1 above
            // Scale 1, which draws as Scale 1 (gradient-probe-cut tiles 7 to 10, Scale 1.25, 2 and 4), at 0 and
            // 1 / Scale below it (tiles 11 and 17, Scale 0.5 and 0.75)
            Kind::Conical => [0., 1. / scale.min(1.)],
        };
        if shown[1] > shown[0] {
            window = shown;
            form.cut = true;
            times.retain(|t| *t > window[0] && *t < window[1]);
            times.extend(window);
            times.sort_by(f64::total_cmp);
            times.dedup();
        }
    }
    let knot = |t: f64, after: bool| {
        let at = if after { sequence_after } else { sequence };
        let place = t.clamp(0., 1.);
        let c = at(&colours, place, 6, 1.);
        let tr = at(&transparency, place, 1, 0.);
        let between = colours.windows(2).any(|pair| pair[0][0] < place && place < pair[1][0]);
        // The squared colour is held in 8 bits
        let squared = |i: usize| {
            let square = if between { c[i + 3] } else { c[i] * c[i] };
            (square * 255. + 0.5).floor() / 255.
        };
        [t, squared(0), squared(1), squared(2), 1. - tr[0]]
    };
    // Keypoints that share a time are a hard stop: the colour arriving there and the colour leaving, two knots at that t
    // (Studio 0.751.630, ui-draw/gradient-keypoints 2026-12-18: red, red at 0.5, blue at 0.5, blue draws red then blue)
    form.knots = times
        .iter()
        .flat_map(|t| {
            let (arriving, leaving) = (knot(*t, false), knot(*t, true));
            if arriving == leaving { vec![arriving] } else { vec![arriving, leaving] }
        })
        .collect();
    let gaps: Vec<f64> = times.windows(2).map(|pair| pair[1] - pair[0]).collect();
    // A list with a hard stop is drawn from the table even when its keypoints are evenly spaced, so the stop ramps over
    // one entry: 1.17 px on a 600 px bar, red then 246 0 70, 69 0 245, blue (ui-draw/gradient-keypoints and
    // gradient-transparency 2026-12-18, the SameTime and HardStep bars)
    let stop = form.knots.windows(2).any(|pair| pair[0][0] == pair[1][0]);
    let even = !stop && gaps.iter().all(|gap| (gap - gaps[0]).abs() < 1e-6 * (window[1] - window[0]));
    // An evenly spaced list is drawn from its keypoints, in 256 steps between two of them (the colour 5 px
    // into a 21 px step of a strip that shows 1 / 16 of black to white is the step's, not the place's). Any
    // other list is drawn from the table: a dark keypoint between two bright ones is as bright as the two
    // entries around it (white, black at 0.3, white: 11 of 255 across one entry, never 0)
    // (fixtures/gradient-probe-table.luau, gradient-probe-valley.luau)
    if !even {
        // A radial or elliptical list with close keypoints cut at exactly 0 and 1 (Scale 1) also has its last
        // keypoint 1 / 2048 past 1, as a list without close keypoints does: black past t = 1 (a corner) reads 3,
        // not 0 (fixtures/gradient-probe-cut.luau tile 13, radial at Scale 1, 8,106 px up to 4 levels off without
        // it, and 300x160 radial and elliptical tiles of a scratch probe, 32,492 and 23,210 px: all 0 with it). A
        // window ending before 1 (Scale above 1) holds the colour of its exact end, and one past 1 (below Scale 1)
        // ends on the last keypoint's colour either way
        let radial = matches!(kind, Kind::Radial | Kind::Elliptical) && form.cut && window == [0., 1.];
        if (!close || radial) && let Some(last) = form.knots.last_mut() {
            last[0] += LAST;
        }
        let entries = (0..TABLE)
            .map(|i| knot_value(&form.knots, window[0] + (window[1] - window[0]) * i as f64 / (TABLE - 1) as f64, 0.))
            .collect();
        form.table = Some((window[0], window[1], entries));
    } else if kind == Kind::Linear && tile == Tile::Clamp && !form.cut && centre.is_some() && dx.abs() > 1e-9 && dy.abs() > 1e-9 {
        form.projection = LinearProjection::new(raw, [dx, dy], linear_span);
    }
    GradientMesh { origin: [raw[0], raw[1]], form }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Studio 0.751.630.7511057, ui-draw/gradient-rotation. These are near step boundaries
    /// on the tall and wide swatches, including both sides of the green keypoint.
    #[test]
    fn oblique_linear_steps_use_the_interpolated_pixel_position() {
        for (rotation, raw, samples) in [
            (30, [352.5, 30., 270., 135.], [(408, 131, [158., 201., 0.]), (529, 164, [0., 177., 183.])]),
            (30, [270., 345., 135., 270.], [(365, 424, [55., 249., 0.]), (331, 545, [0., 205., 151.])]),
            (390, [975., 390., 270., 135.], [(1138, 405, [28., 254., 0.]), (1101, 506, [0., 238., 92.])]),
        ] {
            let g = json!({"rotation":rotation,"color":[[0,1,0,0],[0.5,0,1,0],[1,0,0,1]]});
            let [x, y, w, h]: [f64; 4] = raw;
            let bounds = [x.round(), y.round(), x.round() + w, y.round() + h];
            let mesh = gradient_mesh(&g, raw, [255.; 3], 255., bounds);
            let field = mesh.field(bounds);
            for (px, py, rgb) in samples {
                let i = ((py - bounds[1] as usize) * w as usize + px - bounds[0] as usize) * 4;
                assert_eq!(field[i..i + 3], rgb, "pixel {px},{py}");
                assert_eq!(mesh.at([px as f64 + 0.5, py as f64 + 0.5])[..3], rgb.map(f64::from));
            }
        }
    }

    #[test]
    fn oblique_layers_share_only_with_the_same_position_precision() {
        let g = json!({"rotation":30,"color":[[0,1,0,0],[0.5,0,1,0],[1,0,0,1]]});
        let mesh = |x| gradient_mesh(&g, [x, 390., 270., 135.], [255.; 3], 255., [x, 390., x + 270., 525.]);
        let (a, b, c) = (mesh(512.), mesh(516.), mesh(1024.));
        assert_eq!(a.local([512., 390.]), b.local([516., 390.]));
        assert_eq!(a.field([512., 390., 782., 525.]), b.field([516., 390., 786., 525.]));
        assert_ne!(a.local([512., 390.]), c.local([1024., 390.]));
        assert_ne!(a.at([675.5, 405.5]), c.at([1187.5, 405.5]));
    }

    #[test]
    fn nearly_vertical_rows_check_the_projected_step_before_repeating() {
        let g = json!({"rotation":89.999_99,"transparency":[[0,0],[1,1]]});
        let bounds = [137., 64., 270., 65.];
        let mesh = gradient_mesh(&g, [0., 0., 270., 256.], [255.; 3], 255., bounds);
        let row = mesh.field(bounds);
        for (i, pixel) in row.chunks_exact(4).enumerate() {
            assert_eq!(f64::from(pixel[3]), mesh.at([137.5 + i as f64, 64.5])[3]);
        }
    }

    /// Keypoints that share a time are a hard stop: red up to 0.5, blue from it (Studio 0.751.630, ui-draw/gradient-keypoints
    /// 2026-12-18, the RedBlueStep and HardStop bars)
    #[test]
    fn keypoints_at_one_time_are_a_hard_stop() {
        let g = json!({"color":[[0,1,0,0],[0.5,1,0,0],[0.5,0,0,1],[1,0,0,1]]});
        let field = gradient_vertex_field(&g, [0., 0., 100., 1.], [0., 0., 100., 1.], [255.; 3], 255.);
        let pixel = |x: usize| &field[x * 4..x * 4 + 4];
        assert_eq!(pixel(49), &[255., 0., 0., 255.], "the last pixel before the stop is red");
        assert_eq!(pixel(50), &[0., 0., 255., 255.], "the first pixel past it is blue");
        assert_eq!(pixel(75), &[0., 0., 255., 255.], "blue on to the end, not red blending into blue");
        // On a 600 px bar the stop ramps over one of the table's 511 gaps, 1.17 px: Studio draws 246 0 70 then 69 0 245
        let wide = gradient_vertex_field(&g, [0., 0., 600., 1.], [0., 0., 600., 1.], [255.; 3], 255.);
        let at = |x: usize| [wide[x * 4], wide[x * 4 + 2]];
        assert_eq!(at(298), [255., 0.], "red before the ramp");
        assert!((at(299)[0] - 246.).abs() <= 1. && (at(299)[1] - 70.).abs() <= 1., "mostly red at the stop: {:?}", at(299));
        assert!((at(300)[0] - 69.).abs() <= 1. && (at(300)[1] - 245.).abs() <= 1., "mostly blue past it: {:?}", at(300));
        assert_eq!(at(301), [0., 255.], "blue after the ramp");
    }
    #[test]
    fn constant_field() {
        let g = json!({});
        let field = gradient_vertex_field(&g, [0., 0., 4., 4.], [0., 0., 4., 4.], [23., 51., 209.], 127.);
        for p in field.chunks_exact(4) {
            assert_eq!(p, &[23., 51., 209., 127.]);
        }
    }
    /// A rect without area takes the first colour left of its middle and the last from it on
    #[test]
    fn rect_without_area_steps_at_its_middle() {
        let g = json!({"rotation":90,"color":[[0,1,0,0],[1,0,0,1]]});
        let field = gradient_vertex_field(&g, [10., 5., 6., 0.], [10., 3., 16., 5.], [255.; 3], 255.);
        assert_eq!(&field[..4], &[255., 0., 0., 255.]);
        assert_eq!(&field[2 * 4..3 * 4], &[255., 0., 0., 255.]);
        assert_eq!(&field[3 * 4..4 * 4], &[0., 0., 255., 255.]);
    }
    #[test]
    fn exact_difference_rejects_rounded_results() {
        assert_eq!(exact_difference(1000.375, 1000.), Some(0.375));
        assert_eq!(exact_difference(0.1, 1000.), None);
        assert_eq!(exact_difference(f64::INFINITY, 0.), None);
    }
    /// Colours run between two keypoints in squared space: halfway from white to black is 180, not 128
    /// (fixtures/gradient-probe-keys.luau), and the squared keypoint colour is held in 8 bits (20 of 255
    /// is 2 / 255 squared: 22.6, fixtures/gradient-probe-types.luau)
    #[test]
    fn colours_interpolate_in_squared_space() {
        let g = json!({"color":[[0,1,1,1],[1,0,0,0]]});
        let field = gradient_vertex_field(&g, [0., 0., 101., 4.], [0., 0., 101., 4.], [255.; 3], 255.);
        let middle = field[50 * 4];
        assert!((middle - 180.).abs() <= 1., "{middle}");
        assert_eq!(&field[..4], &[254., 254., 254., 255.]);
        let dark = json!({"color":[[0,20.0 / 255.0,0,0],[1,20.0 / 255.0,0,0]]});
        let field = gradient_vertex_field(&dark, [0., 0., 8., 8.], [0., 0., 8., 8.], [255.; 3], 255.);
        assert!(field.chunks_exact(4).all(|p| p[0] == 22. || p[0] == 23.));
        assert!(field.chunks_exact(4).any(|p| p[0] == 23.));
    }
    /// A keypoint of the transparency alone, and the ends of a list cut to the part shown, take the colour of
    /// their place in squared space: every pixel recorded in Studio 0.751.0.7511605 of twelve strips on black
    /// (data/studio/gradient-merged-keypoints.luau) within 1 of 255, 2 where the strip also fades
    #[test]
    fn inserted_keypoints_keep_the_gradients_colours() {
        let data: Value = serde_json::from_str(include_str!("../../../data/studio/gradient-merged-keypoints.json")).expect("the recorded strips");
        let mut compared = 0;
        for (index, strip) in array(&data["strips"]).iter().enumerate() {
            let rect: [f64; 4] = std::array::from_fn(|i| number(&strip["rect"][i], 0.));
            let mesh = gradient_mesh(&strip["gradient"], rect, [255.; 3], 255., [0.; 4]);
            let row = number(&strip["row"], 0.);
            let fades = array(&strip["gradient"]["transparency"]).iter().any(|key| number(&key[1], 0.) > 0.);
            for pixel in array(&strip["pixels"]) {
                let x = number(&pixel[0], 0.);
                let [r, g, b, alpha] = mesh.at([x + 0.5, row + 0.5]);
                for (channel, value) in [r, g, b].into_iter().enumerate() {
                    let (drawn, studio) = (value * alpha / 255., number(&pixel[channel + 1], 0.));
                    let near = if fades { 2. } else { 1. };
                    assert!((drawn - studio).abs() <= near, "strip {}, x {x}, channel {channel}: {drawn}, Studio {studio}", index + 1);
                    compared += 1;
                }
            }
        }
        assert_eq!(compared, 12 * 25 * 3);
    }
    /// A Color keypoint's own colour is squared as it is: the square of this red is 15.5 / 255 but for the last bits,
    /// and a mix of squares would round it up
    #[test]
    fn a_colour_keypoint_is_its_own_square() {
        let red = 0.246544748544693;
        for transparency in [json!([[0, 0], [1, 0]]), json!([[0, 0], [0.3, 0], [1, 0]])] {
            let mesh = gradient_mesh(&json!({"color":[[0,red,0,0],[1,red,0,0]],"transparency":transparency}), [0., 0., 100., 1.], [255.; 3], 255., [0.; 4]);
            for end in [mesh.form.knots[0], mesh.form.knots[mesh.form.knots.len() - 1]] {
                assert_eq!(end[1], 15. / 255.);
            }
        }
    }
    /// Radial: t is the distance from the centre over a quarter of the rect's width plus height; conical:
    /// the angle from the rotation, clockwise, in turns; Scale divides t about the middle, and TileMode
    /// repeats or mirrors it beyond 0 and 1 (fixtures/gradient-probe-types.luau)
    #[test]
    fn types_scale_and_tiling_set_the_parameter() {
        let raw = [10., 20., 180., 120.];
        let form = |g: Value| gradient_mesh(&g, raw, [255.; 3], 255., [0.; 4]).form;
        let radial = form(json!({"type":"Radial"}));
        assert!((radial.parameter([90. + 37.5, 60.]) - 0.5).abs() < 1e-12);
        assert!((radial.parameter([90., 60. - 75.]) - 1.).abs() < 1e-12);
        let conical = form(json!({"type":"Conical","rotation":90}));
        assert!((conical.parameter([90., 60. + 10.]) - (1. - CONICAL_NUDGE / 10. / std::f64::consts::TAU)).abs() < 1e-7);
        assert!((conical.parameter([90. - 10., 60.]) - 0.25).abs() < 1e-4);
        // The pixel centred on the centre is an eighth of a turn along
        assert_eq!(form(json!({"type":"Conical"})).parameter([90., 60.]), 0.125);
        let scaled = form(json!({"scale":0.5,"tile":"Mirror","color":[[0,0,0,0],[1,1,1,1]]}));
        assert!((scaled.parameter([0., 0.]) + 0.5).abs() < 1e-12);
        assert_eq!(scaled.value(-0.25)[0], scaled.value(0.25)[0]);
        let repeated = form(json!({"scale":0.5,"tile":"Repeat","color":[[0,0,0,0],[1,1,1,1]]}));
        assert_eq!(repeated.value(-0.25)[0], repeated.value(0.75)[0]);
        // A pixel centred on a seam takes the end's colour
        assert_eq!((repeated.value(0.)[0], repeated.value(1.)[0], repeated.value(2.)[0]), (1., 1., 1.));
    }
    /// UIGradient.Scale: "Scale is clamped to a minimum of 0.001 to avoid degenerate gradients" (the docs' UIGradient)
    #[test]
    fn a_scale_is_at_least_a_thousandth() {
        let form = |scale: f64| gradient_mesh(&json!({"scale":scale}), [0., 0., 100., 50.], [255.; 3], 255., [0.; 4]).form;
        for scale in [0.0001, 0., -2.] {
            assert_eq!(form(scale), form(0.001), "{scale}");
        }
        assert_ne!(form(0.002), form(0.001));
    }
    /// Elliptical: t is the distance from the centre in the ellipse that touches the rect's edges (0 at the
    /// centre, 1 at the edges' middles), turned by Rotation, its axes times Scale, Offset moving the centre
    /// along the screen's axes; a list with close keypoints is cut at 0 and 1 / Scale and holds the colour of
    /// 1 / Scale beyond it (fixtures/gradient-probe-elliptical.luau)
    #[test]
    fn elliptical_fills_the_rect_and_turns_with_rotation() {
        let raw = [10., 20., 180., 120.];
        let form = |g: Value| gradient_mesh(&g, raw, [255.; 3], 255., [0.; 4]).form;
        let near = |form: &Form, p: [f64; 2], t: f64| {
            let at = form.parameter(p);
            assert!((at - t).abs() < 1e-9, "t at {p:?} is {at}, not {t}");
        };
        let plain = form(json!({"type":"Elliptical"}));
        near(&plain, [90., 60.], 0.);
        for p in [[0., 60.], [180., 60.], [90., 0.], [90., 120.]] {
            near(&plain, p, 1.);
        }
        near(&plain, [180., 120.], 2f64.sqrt());
        near(&plain, [135., 90.], 0.5f64.sqrt());
        // Rotation 90: the axis half the rect's width long runs down the screen, the other across it
        let down = form(json!({"type":"Elliptical","rotation":90}));
        near(&down, [90., 150.], 1.);
        near(&down, [150., 60.], 1.);
        near(&down, [180., 60.], 1.5);
        let (cos, sin) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let turned = form(json!({"type":"Elliptical","rotation":30}));
        near(&turned, [90. + 90. * cos, 60. + 90. * sin], 1.);
        near(&turned, [90. - 60. * sin, 60. + 60. * cos], 1.);
        // Offset moves the centre by a quarter of the width to the right, whatever the rotation
        let moved = form(json!({"type":"Elliptical","rotation":30,"offset":[0.25,0],"scale":2}));
        near(&moved, [135., 60.], 0.);
        near(&moved, [135. + 180. * cos, 60. + 180. * sin], 1.);
        near(&moved, [135. - 120. * sin, 60. + 120. * cos], 1.);
        // Close keypoints under Scale 2: the table spans t 0 to 0.5 (the corners lie at 0.71), and the grey
        // at 0.5, interpolated in squared space from 0.5 at 0.3001 to 0 at 1, holds beyond
        let close = form(json!({"type":"Elliptical","scale":2,"color":[[0,0,0,0],[0.3,1,1,1],[0.3001,0.5,0.5,0.5],[1,0,0,0]]}));
        let (lo, hi, _) = close.table.as_ref().expect("a table");
        assert_eq!((*lo, *hi), (0., 0.5));
        let grey: f64 = 0.25 * (1. - (0.5 - 0.3001) / (1. - 0.3001));
        assert!((close.value(0.5)[0] - (grey * 255.).round() / 255.).abs() < 1e-9);
        assert_eq!(close.value(0.7), close.value(0.5));
    }
    /// A radial or elliptical list with keypoints closer than 1 / 256 is cut at 0 and 1 / Scale, not at the
    /// corners' t, and holds the colour of 1 / Scale beyond it; a conical one at 0 and 1 / min(Scale, 1), where
    /// its t ends. Below Scale 1 the cut list runs on past its last keypoint, its table over 0 to 1 / Scale
    /// (fixtures/gradient-probe-cut.luau)
    #[test]
    fn close_lists_of_centred_types_are_cut_at_one_over_scale() {
        let keys = json!([[0, 0, 0, 0], [0.3, 1, 1, 1], [0.3001, 0.5, 0.5, 0.5], [1, 0, 0, 0]]);
        // A 225 x 120 rect: a radial gradient's corners lie at t 1.48 / Scale (0.74 at Scale 2, 1.18 at 1.25)
        let form = |kind: &str, scale: f64| gradient_mesh(&json!({"type":kind,"scale":scale,"color":keys}), [10., 20., 225., 120.], [255.; 3], 255., [0.; 4]).form;
        // (the cut list's first and last keypoints: the window's ends; at Scale 4 they are all that is left)
        let cut = |kind: &str, scale: f64| {
            let form = form(kind, scale);
            form.cut.then(|| (form.knots[0][0], form.knots[form.knots.len() - 1][0]))
        };
        for (kind, scale, end) in [
            ("Radial", 2., 0.5),
            ("Radial", 1.25, 0.8),
            ("Radial", 4., 0.25),
            ("Radial", 0.5, 2.),
            ("Elliptical", 2., 0.5),
            ("Elliptical", 0.5, 2.),
            ("Conical", 2., 1.),
            ("Conical", 0.5, 2.),
            ("Conical", 0.75, 1. / 0.75),
        ] {
            assert_eq!(cut(kind, scale), Some((0., end)), "{kind} at Scale {scale}");
        }
        // Radial at Scale 2: the grey of t = 0.5 (interpolated in squared space from 0.5 at 0.3001 to 0 at 1) holds beyond
        let radial = form("Radial", 2.);
        let grey: f64 = 0.25 * (1. - (0.5 - 0.3001) / (1. - 0.3001));
        assert!((radial.value(0.5)[0] - (grey * 255.).round() / 255.).abs() < 1e-9);
        assert_eq!(radial.value(0.74), radial.value(0.5));
        // Below Scale 1 t past 1 reads the last keypoint's black
        assert_eq!(form("Radial", 0.5).value(1.5)[0], 0.);
    }
    /// At Scale 1 a radial or elliptical list with close keypoints, cut at exactly 0 and 1, has its last keypoint
    /// 1 / 2048 past 1 as a list without close keypoints does, so black past t = 1 reads 3.4, the grey-to-black
    /// segment's colour 1 / 2048 before its end; a conical list cut at 0 and 1 ends on the exact black
    /// (fixtures/gradient-probe-cut.luau tile 13)
    #[test]
    fn centred_lists_cut_at_one_keep_the_last_keypoint_past_one() {
        let keys = json!([[0, 0, 0, 0], [0.3, 1, 1, 1], [0.3001, 0.5, 0.5, 0.5], [1, 0, 0, 0]]);
        let form = |kind: &str| gradient_mesh(&json!({"type":kind,"color":keys}), [10., 20., 225., 120.], [255.; 3], 255., [0.; 4]).form;
        // The grey keypoint's squared colour, held in 8 bits (64 / 255), 1 / 2048 of the way to black's
        let grey = (0.5f64 * 0.5 * 255.).round() / 255.;
        let tail = grey * LAST / (1. - 0.3001 + LAST);
        assert!((tail.sqrt() * 255. - 3.37).abs() < 0.01);
        for kind in ["Radial", "Elliptical"] {
            let form = form(kind);
            assert!(form.cut, "{kind}");
            for t in [1., 1.3] {
                let at = form.value(t)[0];
                assert!((at - tail).abs() < 1e-9, "{kind} at t {t}: {at}, not {tail}");
            }
        }
        assert_eq!(form("Conical").value(1.)[0], 0.);
    }
    /// An evenly spaced list is drawn in 256 steps between two keypoints, the colour of the nearest step
    /// (fixtures/gradient-probe-table.luau strips 7 to 14)
    #[test]
    fn even_lists_run_in_steps() {
        let form = |g: Value| gradient_mesh(&g, [0., 0., 1350., 24.], [255.; 3], 255., [0.; 4]).form;
        let two = form(json!({"color":[[0,0,0,0],[1,1,1,1]]}));
        assert!(two.table.is_none());
        assert_eq!(two.value(0.4 / 256.)[0], 0.);
        assert_eq!(two.value(0.6 / 256.)[0], 1. / 256.);
        assert_eq!(two.value(1.4 / 256.)[0], 1. / 256.);
        let three = form(json!({"color":[[0,0,0,0],[0.5,1,1,1],[1,0,0,0]]}));
        assert_eq!(three.value(0.6 / 512.)[0], 1. / 256.);
        assert_eq!(three.value(1.)[0], 0.);
    }
    /// An unevenly spaced list is drawn from a table of 512 entries at i / 511, read with 8-bit weights: a
    /// black keypoint between two white ones is as bright as the entries around it, and a pixel under
    /// 1 / 512 of an entry past an entry has the entry's colour (fixtures/gradient-probe-valley.luau,
    /// gradient-probe-table.luau strip 18)
    #[test]
    fn uneven_lists_are_read_from_a_table() {
        let form = |g: Value| gradient_mesh(&g, [0., 0., 1350., 24.], [255.; 3], 255., [0.; 4]).form;
        let valley = form(json!({"color":[[0,1,1,1],[0.3,0,0,0],[1,1,1,1]]}));
        let (lo, hi, entries) = valley.table.as_ref().expect("a table");
        assert_eq!((*lo, *hi, entries.len()), (0., 1., 512));
        // Entries 153 and 154 lie 0.3 / 511 before and 0.7 / 511 past the keypoint: both 1 / 511 bright
        for t in [153. / 511., 0.3, 154. / 511.] {
            assert!((valley.value(t)[0] - 1. / 511.).abs() < 1e-5, "{t}: {}", valley.value(t)[0]);
        }
        assert!((valley.value(0.29)[0] - (0.3 - 0.29) / 0.3).abs() < 1e-3);
        let start = form(json!({"color":[[0,0,0,0],[0.01,1,1,1],[1,0,0,0]]}));
        assert_eq!(start.value(0.4 / 256. / 511.)[0], 0.);
        assert!(start.value(0.6 / 256. / 511.)[0] > 0.);
    }
    /// A list with keypoints under 1 / 256 apart is cut to the part of the gradient the rect shows (also
    /// before 0 and past 1), with the colours at that part's ends interpolated in squared space, and
    /// drawn like any list: in steps when what is left is evenly spaced, else from the table over that part;
    /// an unevenly spaced list's last keypoint sits 1 / 2048 past 1 (fixtures/gradient-probe-close.luau,
    /// gradient-probe-ends.luau, gradient-probe-ends2.luau strip 7, gradient-probe-lut.luau strip 3)
    #[test]
    fn close_keypoints_and_uneven_ends() {
        let raw = [0., 0., 1350., 24.];
        let form = |g: Value| gradient_mesh(&g, raw, [255.; 3], 255., [0.; 4]).form;
        let far = form(json!({"scale":4,"color":[[0,0,0,0],[0.3,1,1,1],[0.8,0,0,0],[0.85,1,1,1],[1,0,0,0]]}));
        assert!(!far.cut);
        assert!((far.value(0.375)[0] - 0.85).abs() < 3e-3);
        let close = form(json!({"scale":4,"color":[[0,0,0,0],[0.3,1,1,1],[0.8,0,0,0],[0.801,1,1,1],[1,0,0,0]]}));
        // (what is left of this list is its two ends: evenly spaced, so drawn in steps)
        assert!(close.cut && close.table.is_none());
        assert_eq!((close.knots[0][0], close.knots[1][0], close.knots.len()), (0.375, 0.625, 2));
        assert!((close.value(0.375)[0] - 0.85).abs() < 3e-3);
        // Half as wide as its rect, the list is cut at -0.5 and 1.5 and read from the table there
        let wide = form(json!({"scale":0.5,"color":[[0,0,0,0],[0.3,1,1,1],[0.3001,0.5,0.5,0.5],[1,0,0,0]]}));
        let (lo, hi, entries) = wide.table.as_ref().expect("a table");
        assert_eq!((*lo, *hi, entries.len()), (-0.5, 1.5, 512));
        assert_eq!(wide.value(-0.1)[0], 0.);
        assert!(wide.value(-0.001)[0] > 0.);
        let uneven = form(json!({"color":[[0,0,0,0],[0.3,1,1,1],[1,0,0,0]]}));
        assert!((uneven.value(1.)[0] - LAST / (0.7 + LAST)).abs() < 1e-12);
        let even = form(json!({"color":[[0,0,0,0],[0.5,1,1,1],[1,0,0,0]]}));
        assert_eq!(even.value(1.)[0], 0.);
    }
    /// A gradient with the same local form at another whole-pixel place shades the same pixels (the layer
    /// cache reuses one for the other: scene_draw's fill-straight-local / stroke-local keys)
    #[test]
    fn equal_local_meshes_shade_equal_fields() {
        let g = json!({"rotation":90,"color":[[0,1,0,0],[0.37,0,1,0],[1,0,0,1]],"transparency":[[0,0],[0.6,0.4],[1,0.1]]});
        let raw = |dy: f64| [612.3374f32 as f64, (401.2256 + dy) as f32 as f64, 180.75, 57.3f32 as f64];
        let mut compared = 0;
        for dy in [0., 3., 64., 516., 1024.] {
            let (a, b) = (raw(0.), raw(dy));
            let quad = |r: [f64; 4]| [r[0].floor(), r[1].floor(), (r[0] + r[2]).ceil(), (r[1] + r[3]).ceil()];
            let (qa, qb) = (quad(a), quad(b));
            let ma = gradient_mesh(&g, a, [255., 200., 100.], 230., qa);
            let mb = gradient_mesh(&g, b, [255., 200., 100.], 230., qb);
            let (Some(la), Some(lb)) = (ma.local([qa[0], qa[1]]), mb.local([qb[0], qb[1]])) else {
                continue;
            };
            if la == lb {
                compared += 1;
                assert_eq!(ma.field(qa), mb.field(qb), "dy {dy}");
            } else {
                assert!(dy % 4. != 0. || la.origin != lb.origin, "dy {dy}");
            }
        }
        assert!(compared > 1);
    }
    #[test]
    fn dither_strips_match_the_scalar_field_including_crops_and_masked_pixels() {
        for rotation in [0., 90., -90., 89.999_999, 270., 37.] {
            for middle in [0.5, 0.37, 0.001] {
                let g = json!({"rotation":rotation,"color":[[0,1,0,0],[middle,0,1,0],[1,0,0,1]],"transparency":[[0,0],[1,1]]});
                for bounds in [[-13., -27., 122., 71.], [3., 11., 506., 267.], [3.25, 4.5, 93.25, 21.5]] {
                    let mesh = gradient_mesh(&g, [0.25, -2.5, 257.5, 160.], [255., 231., 17.], 219., bounds);
                    let width = (bounds[2] - bounds[0]) as usize;
                    let keep = |k: usize| k % 7 != 3;
                    let observed = mesh.field_where(bounds, keep);
                    let mut expected = vec![0.; observed.len()];
                    mesh.field_rows(&mut expected, [bounds[0], bounds[1]], width, 0, &keep);
                    assert!(observed == expected, "rotation {rotation}, midpoint {middle}, bounds {bounds:?}");
                }
            }
        }
    }

    /// On a raster worker these 256 rows split into bands of 15 and one last row.
    /// Each band must keep the mask and dither positions of the whole field.
    #[test]
    fn a_workers_gradient_bands_match_the_scalar_field() {
        let g = json!({"rotation":37,"color":[[0,1,0,0],[0.37,0,1,0],[1,0,0,1]]});
        let bounds = [3., -7., 516., 249.];
        let mesh = gradient_mesh(&g, [3., -7., 513., 256.], [255., 231., 17.], 219., bounds);
        let keep = |k: usize| k % 7 != 3;
        let field = rayon::scope(|_| mesh.field_where(bounds, keep));
        let mut expected = vec![0.; 513 * 256 * 4];
        mesh.field_rows(&mut expected, [3., -7.], 513, 0, &keep);
        assert!(field == expected);
    }

    /// field_where leaves the pixels it is not asked for at 0, and shades the rest as field does
    #[test]
    fn field_where_shades_the_pixels_kept() {
        for rotation in [0., 90., 37.] {
            let g = json!({"rotation":rotation,"color":[[0,1,0,0],[0.37,0,1,0],[1,0,0,1]],"transparency":[[0,0],[0.6,0.4],[1,0.1]]});
            let quad = [100., 40., 435., 138.];
            let mesh = gradient_mesh(&g, [100.25, 40.5, 333.75, 97.3], [255., 200., 100.], 230., quad);
            let each = mesh.field(quad);
            let some = mesh.field_where(quad, |k| k % 3 == 0);
            for (k, (a, b)) in some.chunks_exact(4).zip(each.chunks_exact(4)).enumerate() {
                assert_eq!(a, if k % 3 == 0 { b } else { &[0.; 4][..] });
            }
        }
    }
    /// A gradient of transparency alone gives every pixel the colour it multiplies
    #[test]
    fn uniform_colour_is_the_fields_colour() {
        let g = json!({"rotation":23,"transparency":[[0,1],[0.55,1],[1,0.2]]});
        let quad = [3., 5., 290., 77.];
        let mesh = gradient_mesh(&g, [3.4, 5.1, 286.2, 71.7], [200., 120., 33.], 255., quad);
        let colour = mesh.uniform_colour().expect("one colour");
        assert_eq!(colour, [200., 120., 33.]);
        for pixel in mesh.field(quad).chunks_exact(4) {
            assert_eq!(pixel[..3], colour);
        }
        let coloured = json!({"rotation":23,"color":[[0,1,0,0],[1,0,0,1]]});
        assert!(gradient_mesh(&coloured, [3.4, 5.1, 286.2, 71.7], [200., 120., 33.], 255., quad).uniform_colour().is_none());
    }
    #[test]
    fn crop_preserves_original_quad() {
        let g = json!({"rotation":37,"color":[[0,1,0,0],[0.4,0,1,0],[1,0,0,1]]});
        let full = gradient_vertex_field(&g, [0., 0., 10., 8.], [0., 0., 10., 8.], [255.; 3], 255.);
        let crop = gradient_vertex_field_quad(&g, [0., 0., 10., 8.], [2., 3., 7., 6.], [255.; 3], 255., [0., 0., 10., 8.]);
        for y in 0..3 {
            assert_eq!(&crop[y * 20..y * 20 + 20], &full[((y + 3) * 10 + 2) * 4..((y + 3) * 10 + 7) * 4]);
        }
    }
}

/// A bordered frame's UIGradient per vertex on each quad (top / bottom border strips across the outer rect,
/// left / right strips between them, then the fill), straight RGBA bytes over `outer` (colour gpu8(field / 255),
/// alpha gpu8(field alpha / 255)). fixtures/gradient-edges.luau 99.66% bit-exact (outer quad under the fill
/// 99.49%, full-height side strips 99.31%, mitred ring 99.41%).
pub fn border_gradient_pixels(
    g: &Value,
    raw: [f64; 4],
    outer: Rect,
    fill: Rect,
    border_colour: [f64; 3],
    fill_colour: [f64; 3],
    alpha: f64,
) -> Vec<u8> {
    border_gradient_mesh_pixels(&border_gradient_meshes(g, raw, outer, fill, border_colour, fill_colour, alpha), outer)
}

/// border_gradient_pixels' quads (pixel bounds, clipped to `outer`) with their gradient meshes
pub fn border_gradient_meshes(
    g: &Value,
    raw: [f64; 4],
    outer: Rect,
    fill: Rect,
    border_colour: [f64; 3],
    fill_colour: [f64; 3],
    alpha: f64,
) -> Vec<([f64; 4], GradientMesh)> {
    let mut parts = Vec::new();
    let mut put = |q: Rect, colour: [f64; 3]| {
        let x0 = q.x.max(outer.x);
        let y0 = q.y.max(outer.y);
        let x1 = (q.x + q.w).min(outer.x + outer.w);
        let y1 = (q.y + q.h).min(outer.y + outer.h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let bounds = [x0, y0, x1, y1];
        parts.push((bounds, gradient_mesh(g, raw, colour, alpha, bounds)));
    };
    if fill.w > 0. && fill.h > 0. {
        put(Rect::new(outer.x, outer.y, outer.w, fill.y - outer.y), border_colour);
        put(
            Rect::new(outer.x, fill.y + fill.h, outer.w, outer.y + outer.h - fill.y - fill.h),
            border_colour,
        );
        put(Rect::new(outer.x, fill.y, fill.x - outer.x, fill.h), border_colour);
        put(
            Rect::new(fill.x + fill.w, fill.y, outer.x + outer.w - fill.x - fill.w, fill.h),
            border_colour,
        );
        put(fill, fill_colour);
    } else {
        put(outer, border_colour);
    }
    parts
}

/// Straight RGBA bytes over `outer` (the border's outer rect, or the part of it that shows: whole pixels) from
/// border_gradient_meshes' quads
pub fn border_gradient_mesh_pixels(parts: &[([f64; 4], GradientMesh)], outer: Rect) -> Vec<u8> {
    let ow = outer.w.max(0.) as usize;
    let oh = outer.h.max(0.) as usize;
    let mut out = vec![0u8; ow * oh * 4];
    for (bounds, mesh) in parts {
        // (each pixel of a field is its own: the field of a part's piece is that piece of the part's field)
        let [x0, y0, x1, y1] = [
            bounds[0].max(outer.x),
            bounds[1].max(outer.y),
            bounds[2].min(outer.x + outer.w),
            bounds[3].min(outer.y + outer.h),
        ];
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let field = mesh.field([x0, y0, x1, y1]);
        let w = (x1 - x0) as usize;
        let h = (y1 - y0) as usize;
        for j in 0..h {
            for i in 0..w {
                let s = (j * w + i) * 4;
                let d = ((j + (y0 - outer.y) as usize) * ow + i + (x0 - outer.x) as usize) * 4;
                out[d + 3] = gpu8(field[s + 3] as f64 / 255.);
                for c in 0..3 {
                    out[d + c] = gpu8(field[s + c] as f64 / 255.);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod palette_tests {
    use super::*;

    /// Gradients of every kind and tile: turned, moved, scaled, with two to six keypoints (some close enough for the
    /// table, some lists cut to the part shown) and opacity ramps, on whole and fractional rects of 4096 px and more
    fn meshes() -> Vec<(GradientMesh, [f64; 4])> {
        let mut state = 0xD1B5_4A32_D192_ED03u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let unit = |v: u64| (v >> 11) as f64 / (1u64 << 53) as f64;
        let mut meshes = Vec::new();
        for _ in 0..1500 {
            // (evenly spaced, as menus' are, but for one list in six, which is drawn from a table)
            let pairs = 1 + next() % 5;
            let mut times: Vec<f64> = (1..pairs).map(|i| i as f64 / pairs as f64).collect();
            if next() % 6 == 0 {
                times.push(0.4 + unit(next()) * 0.003);
            }
            times.extend([0., 1.]);
            times.sort_by(f64::total_cmp);
            let colour: Vec<Vec<f64>> = times.iter().map(|t| vec![*t, unit(next()), unit(next()), unit(next())]).collect();
            let mut g = serde_json::json!({"color": colour});
            if next() % 2 == 0 {
                g["transparency"] = serde_json::json!([[0., unit(next())], [unit(next()), unit(next())], [1., unit(next())]]);
            }
            g["type"] = serde_json::json!(["Linear", "Linear", "Linear", "Radial", "Conical", "Elliptical"][(next() % 6) as usize]);
            g["tile"] = serde_json::json!(["Clamp", "Clamp", "Repeat", "Mirror"][(next() % 4) as usize]);
            g["rotation"] = serde_json::json!([0., 30., 45., 90., 180., unit(next()) * 720. - 360.][(next() % 6) as usize]);
            g["offset"] = serde_json::json!([[0., 0.], [unit(next()) - 0.5, unit(next()) - 0.5]][(next() % 2) as usize]);
            g["scale"] = serde_json::json!([1., 0.5, 2., 0.1 + unit(next()) * 3.][(next() % 4) as usize]);
            let (w, h) = ([70., 131.5, 300.][(next() % 3) as usize], [64., 60.25, 90.][(next() % 3) as usize]);
            let raw = [(next() % 50) as f64 + unit(next()), (next() % 50) as f64 - 20., w, h];
            let bounds = [raw[0].floor() - 2., raw[1].floor() - 2., (raw[0] + w).ceil() + 2., (raw[1] + h).ceil() + 2.];
            let colour = [unit(next()) * 255., 255., (next() % 256) as f64];
            let alpha = [255., unit(next()) * 255., 0.][(next() % 3) as usize];
            meshes.push((gradient_mesh(&g, raw, colour, alpha, bounds), bounds));
        }
        meshes
    }

    /// A field with its palette is every pixel's own shade (Form::shade, which interpolates and takes the roots), bit for
    /// bit, and most fields have one
    #[test]
    fn a_palette_field_is_every_pixels_own_shade() {
        let (mut pixels, mut palettes) = (0, 0);
        for (case, (mesh, [x0, y0, x1, y1])) in meshes().into_iter().enumerate() {
            let w = (x1 - x0) as usize;
            let mut rows = vec![0.; w * (y1 - y0) as usize * 4];
            let Some(palette) = Palette::new(&mesh.form) else { continue };
            palettes += 1;
            mesh.palette_rows(&palette, &mut rows, [x0, y0], w, 0, &|_| true);
            for (k, pixel) in rows.chunks_exact(4).enumerate() {
                let (px, py) = (x0 + (k % w) as f64, y0 + (k / w) as f64);
                let own = mesh.form.shade([px + 0.5 - mesh.origin[0], py + 0.5 - mesh.origin[1]], px as i64, py as i64);
                assert!(pixel.iter().zip(&own).all(|(a, b)| a.to_bits() == b.to_bits()), "case {case} pixel {px},{py}: {pixel:?} is not {own:?} ({:?})", mesh.form);
            }
            let field = mesh.field([x0, y0, x1, y1]);
            assert!(field.iter().zip(&rows).all(|(a, b)| a.to_bits() == b.to_bits()), "field(), case {case}");
            pixels += rows.len() / 4;
        }
        assert!(palettes > 300 && pixels > 3_000_000, "{palettes} palettes, {pixels} pixels");
    }

    /// The table gives gpu8(v / 255.) for whole levels and for anything else a field or an opacity can hold
    #[test]
    fn level_bytes_are_gpu8s() {
        let levels = level_bytes();
        for v in (0..=255).map(|v| v as f32).chain([0.5, 12.25, 254.999, 255.5, -1., -0., 300., f32::NAN]) {
            assert_eq!(levels.byte(v), super::super::geometry::gpu8(v as f64 / 255.), "{v}");
        }
    }
}
