//! What a UIShadow paints: the shadow of a rounded box, blurred by BlurRadius. Every shadow the renderer draws asks these
//! functions (scene_draw.rs's layers, also the ones their frame cuts), and the shadow of a text (Mode = Text) asks
//! [`Glow`] for its glyphs and `line_glow_share` for its underlines; the shader draws only a turned frame's shadow without
//! blur, from [`bare_outline`].
//!
//! Measured in Studio 0.751 (data/studio/shadow-shapes.json): a straight side of a large box fades as if blurred by a
//! Gaussian whose standard deviation is half of BlurRadius (what CSS's box-shadow does with its blur radius), cut off at
//! 3 standard deviations, taken at each pixel's centre. A whole box is not blurred: Studio scales one outline and gives
//! each of its copies the strength of a straight side as far out ([`shadow_parts`]). So a shadow is stronger beside a
//! corner than a blur would make it, a small or thin box's has creases along its middle lines, and a long thin box's is
//! fainter towards its ends. The glow of a text's underlines is still a blur, through each pixel's box as well ([`Filter`]).
use super::coverage::quadrant_radius;
use super::edges::{TIE, corner_edge};

/// How many standard deviations the Gaussian reaches before it is cut off: what lies past them on one side is 0.13 %
/// of it, a third of a level of an 8-bit alpha
const CUT: f64 = 3.0;
/// The normal distribution's share below -CUT, and what the cut keeps of it
const TAIL: f64 = 0.001_349_898_031_630_094_6;
const KEPT: f64 = 1.0 - 2.0 * TAIL;

/// How far past its box's sides a shadow of `blur` (BlurRadius in device pixels) can paint, in device pixels: its layer
/// is this much larger on every side. The cut Gaussian's reach; without blur nothing (the bare shape's layer holds the
/// pixels its edges touch).
pub fn shadow_reach(blur: f64) -> f64 {
    if blur > 0.0 { CUT * blur / 2.0 } else { 0.0 }
}

/// The share of its full strength, 0 to 1, that a shadow has at the point `p` from its box's centre. `half`: half the
/// box's size; `radii`: its corner radii (top left, top right, bottom right, bottom left), at most half its short side
/// (a larger one is a pill's, as UICorner's are); `blur`: BlurRadius. All in device pixels, `scale` of them a GUI one.
pub fn shadow_share(p: [f64; 2], half: [f64; 2], radii: [f64; 4], blur: f64, scale: f64) -> f64 {
    let (strength, share) = shadow_parts(p, half, radii, blur, scale);
    strength * share
}

/// The share of its full strength that an inner shadow has at `p`, its hole the box that [`shadow_share`] takes: what
/// the hole's own shadow leaves of the strength it has in all, so in a small hole it is weaker everywhere. A hole that
/// Spread has closed has no such strength; without blur nothing is left out (data/studio/shadow-closing.luau)
pub fn hole_share(p: [f64; 2], half: [f64; 2], radii: [f64; 4], blur: f64, scale: f64) -> f64 {
    if half[0] <= 0.0 || half[1] <= 0.0 {
        return if blur > 0.0 { 0.0 } else { 1.0 };
    }
    let (strength, share) = shadow_parts(p, half, radii, blur, scale);
    strength * (1.0 - share)
}

/// How strong the shadow of a box is in all, and its share of that at `p`.
///
/// The outline is the box grown by the shadow's reach, its corners rounded by that much more. Its copies shrink towards
/// the middle of the box, or on an axis where the box is deeper than `deep` (the reach, or the corner's radius if
/// larger) towards the line that far inside the side; on an axis no deeper than the reach the GUI pixel in the middle
/// stays. So the shadow jumps where a side passes twice the reach, as Studio's does: data/studio/shadow-limit.luau.
/// A copy scaled by `size` is as strong as the point that lies `depth - size * (depth + reach)` inside a straight side,
/// `depth` the smaller of the two axes' depths: 0 where the copy touches that axis's side, the reach outside it at the
/// outline.
fn shadow_parts(p: [f64; 2], half: [f64; 2], radii: [f64; 4], blur: f64, scale: f64) -> (f64, f64) {
    let radii = radii.map(|r| r.max(0.0).min(half[0].min(half[1])));
    let segments = corner_segments(radii, scale);
    if blur.is_nan() || blur <= 0.0 {
        // The bare shape without soft edges: the pixels whose centres lie in it, one on its left or top edge as well
        return (1.0, f64::from(in_bare_shape(p.map(|v| v + TIE), half, radii, segments)));
    }
    let (filter, reach) = (Filter::new(blur), shadow_reach(blur));
    let strength = filter.strength(half[0]) * filter.strength(half[1]);
    let radius = quadrant_radius(p[0], p[1], radii);
    let deep = reach.max(radius);
    let depth = deep.min(half[0]).min(half[1]);
    // Half the middle that the copies shrink to. (A box thinner than that pixel: no more than keeps an outline around it.
    // No recording settles its 0.6 and 0.4: they only matter for a box about a pixel thin with a very small blur)
    let middle = half.map(|h| if h > deep || radius > reach { h - deep } else { (h + 0.6 * reach - 0.4 * radius).min(0.5 * scale) });
    let [x, y] = [0, 1].map(|axis| (p[axis].abs() - middle[axis]).max(0.0));
    let [a, b] = [0, 1].map(|axis| half[axis] - middle[axis] + reach);
    let size = outline_scale([x, y], [a, b], radius + reach, segments);
    (strength, filter.gaussian_below(depth - size * (depth + reach)))
}

/// The directions that the straight segments of a round corner face, from one side to the next: Studio draws a shadow's
/// corners with 8 each, or all four with 32 if one has a radius above 50 GUI pixels (of what is drawn: after UIScale and
/// Spread). By data/studio/shadow-corners.luau, radii of 4 to 200 at a device scale of 1.25
fn corner_segments(radii: [f64; 4], scale: f64) -> &'static [[f64; 2]] {
    static FACING: std::sync::OnceLock<[Vec<[f64; 2]>; 2]> = std::sync::OnceLock::new();
    let facing = FACING.get_or_init(|| {
        [8, 32].map(|count| {
            let step = std::f64::consts::FRAC_PI_2 / f64::from(count);
            (0..count).map(|k| ((f64::from(k) + 0.5) * step).sin_cos()).map(|(sin, cos)| [cos, sin]).collect()
        })
    });
    // (the slack: a radius of 50 may come out of a UIScale a little larger)
    &facing[usize::from(radii.into_iter().any(|r| r > 50.0 * scale + 1e-3))]
}

/// How far from its corner's middle a segment lies, of the radius: its ends are on the arc
fn segment_depth(segments: &[[f64; 2]]) -> f64 {
    (std::f64::consts::FRAC_PI_4 / segments.len() as f64).cos()
}

/// Whether `p` lies in the shape that a shadow without blur draws: the box, each round corner of it straight segments from
/// side to side (data/studio/shadow-hard.luau: 1969 of the 1972 pixels within 1 px of the corners of 9 shadows, the other
/// three with their centres on the edge; 64 are wrong by the arc itself)
fn in_bare_shape(p: [f64; 2], half: [f64; 2], radii: [f64; 4], segments: &[[f64; 2]]) -> bool {
    let radius = quadrant_radius(p[0], p[1], radii);
    let [u, v] = [0, 1].map(|axis| p[axis].abs() - half[axis] + radius);
    if u <= 0.0 || v <= 0.0 {
        return u.max(v) < radius;
    }
    let depth = radius * segment_depth(segments);
    segments.iter().all(|[cos, sin]| u * cos + v * sin < depth)
}

/// The outline of that shape, about its middle, clockwise from its top left corner: what the rasterizer gets for a turned
/// one (data/studio/shadow-turned.json, shadow-turns.luau: every pixel of 66 shadows, but beside their frames' soft edges)
pub fn bare_outline(half: [f64; 2], radii: [f64; 4], scale: f64) -> Vec<[f64; 2]> {
    if half[0] <= 0.0 || half[1] <= 0.0 {
        return Vec::new();
    }
    let radii = radii.map(|r| r.max(0.0).min(half[0].min(half[1])));
    let segments = corner_segments(radii, scale).len();
    let mut outline = Vec::new();
    for (corner, [right, down]) in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].into_iter().enumerate() {
        let radius = radii[corner];
        let steps = if radius > 0.0 { segments } else { 0 };
        for step in 0..=steps {
            let quarters = (corner + 2) as f64 + step as f64 / steps.max(1) as f64;
            let (sin, cos) = (quarters * std::f64::consts::FRAC_PI_2).sin_cos();
            outline.push([right * (half[0] - radius) + radius * cos, down * (half[1] - radius) + radius * sin]);
        }
    }
    outline
}

/// How much the quarter outline of half size `size` and corner radius `radius`, its corner made of `segments`, is scaled
/// about the origin for `p` (x and y not below 0) to lie on it. The corner's middle may lie up to 0.6 of the radius
/// beyond the origin
fn outline_scale(p: [f64; 2], size: [f64; 2], radius: f64, segments: &[[f64; 2]]) -> f64 {
    let ([x, y], [a, b]) = (p, [size[0] - radius, size[1] - radius]);
    let side = (x / size[0]).max(y / size[1]);
    if x <= side * a || y <= side * b {
        return side;
    }
    let depth = radius * segment_depth(segments);
    segments.iter().map(|[cos, sin]| (x * cos + y * sin) / (a * cos + b * sin + depth)).fold(side, f64::max)
}

/// How wide the glow of a text's glyph is and how strong (Mode = Text), as Studio draws it from a distance field of the
/// glyph: half its strength on the outline, all of it `reach` device pixels inside and none as far outside.
///
/// Measured at device scales of 1, 1.25, 2 and 3 (data/studio/text-glow.json): the reach is 3 BlurRadius divided by the
/// scale in device pixels, so a glow is narrower at a higher scale, or 0.45 of the distances its field holds if that is
/// less. The strength is that of a box in its middle, blurred as a frame's shadow is (a standard deviation of half of
/// BlurRadius), whatever the glyph; there Studio takes BlurRadius for device pixels. The box's size, 0.3 by 0.6 text sizes,
/// is fitted to the recording.
#[derive(Clone, Copy)]
pub struct Glow {
    /// How far past the glyph's outline it can paint, in device pixels
    pub reach: f64,
    strength: f64,
}

impl Glow {
    /// `blur`: BlurRadius in GUI pixels, `scale` device pixels each; `size`: the text size in device pixels
    pub fn new(blur: f64, scale: f64, size: f64) -> Self {
        if blur.is_nan() || blur <= 0.0 {
            return Self { reach: 0.0, strength: 1.0 };
        }
        // (a font without metrics can give any size)
        if !size.is_finite() || size <= 0.0 {
            return Self { reach: 0.0, strength: 0.0 };
        }
        let field = 0.45 * GLOW_FIELD_RANGE / crate::glyphs::glow_field_texels(size) * size;
        let middle = |side: f64| 2.0 * normal_below((side * size / blur).min(6.0)) - 1.0;
        Self { reach: (3.0 * blur / scale).min(field), strength: middle(0.3) * middle(0.6) }
    }

    /// The share of the shadow's full strength, 0 to 1, that the glow has at `distance` device pixels from the glyph's
    /// outline (below 0 inside the glyph)
    pub fn share(&self, distance: f64) -> f64 {
        if distance.is_nan() {
            return 0.0;
        }
        if self.reach <= 0.0 {
            return self.strength * corner_edge(distance, 1.0);
        }
        let t = ((self.reach - distance) / (2.0 * self.reach)).clamp(0.0, 1.0);
        self.strength * t * t * (3.0 - 2.0 * t)
    }
}

/// The distances a glyph's field holds, in its texels: from 25 outside the outline to 25 inside
pub const GLOW_FIELD_RANGE: f64 = 50.0;

/// How far past an underline's or a strikethrough's rect its glow can paint, in device pixels: the cut Gaussian's reach and
/// half the pixel.
pub fn line_glow_reach(blur: f64) -> f64 {
    if blur > 0.0 { Filter::new(blur).reach } else { 0.0 }
}

/// The share of its full strength, 0 to 1, that the glow of an underline or a strikethrough has at `p` from the middle of
/// the line's rect, `half` its size: the rect blurred. (Studio's is another one: neither this nor a frame's shadow fits it)
pub fn line_glow_share(p: [f64; 2], half: [f64; 2], blur: f64) -> f64 {
    let filter = Filter::new(blur);
    filter.span(p[0].abs(), half[0]) * filter.span(p[1].abs(), half[1])
}

/// A shadow's alpha byte at a pixel: its share there (cut by its frame's edge if it is) times its opacity
pub fn shadow_byte(share: f64, opacity: f64) -> u8 {
    (share * opacity * 255.0).round().clamp(0.0, 255.0) as u8
}

/// The filter an underline's glow is blurred with along one axis: a Gaussian of `sigma` cut off at CUT of them and scaled back
/// to a whole, then a pixel wide box. A frame's shadow takes its strengths from the Gaussian alone
struct Filter {
    sigma: f64,
    /// How far from its middle the filter reaches
    reach: f64,
    normal: &'static [Normal],
}

impl Filter {
    fn new(blur: f64) -> Self {
        let sigma = blur / 2.0;
        Self { sigma, reach: CUT * sigma + 0.5, normal: normal_table() }
    }

    /// The cut Gaussian's share at or below `t`
    fn gaussian_below(&self, t: f64) -> f64 {
        let u = t / self.sigma;
        if u <= -CUT {
            0.0
        } else if u >= CUT {
            1.0
        } else {
            (self.normal_at(u, |n| (n.below, n.density)) - TAIL) / KEPT
        }
    }

    /// The integral of `gaussian_below` up to `t`
    fn gaussian_sum(&self, t: f64) -> f64 {
        let u = t / self.sigma;
        if u <= -CUT {
            0.0
        } else if u >= CUT {
            t
        } else {
            self.sigma * (self.normal_at(u, |n| (n.sum, n.below)) - self.normal[0].sum - TAIL * (u + CUT)) / KEPT
        }
    }

    /// The table's value at `u`, -CUT to CUT, by the cubic through the two entries beside it: `of` gives an entry's
    /// value and its slope
    fn normal_at(&self, u: f64, of: impl Fn(&Normal) -> (f64, f64)) -> f64 {
        let at = (u + CUT) / STEP;
        let k = (at as usize).min(self.normal.len() - 2);
        let t = at - k as f64;
        let ((a, da), (b, db)) = (of(&self.normal[k]), of(&self.normal[k + 1]));
        let s = 1.0 - t;
        a * s * s * (1.0 + 2.0 * t) + b * t * t * (1.0 + 2.0 * s) + STEP * s * t * (da * s - db * t)
    }

    /// The share of the filter about a point `t` inside a straight edge (below 0: outside it) that the edge's side
    /// takes: 0.5 on the edge, and what is missing on one side of it is there on the other
    fn inside(&self, t: f64) -> f64 {
        if t > 0.0 {
            1.0 - self.inside(-t)
        } else if t <= -self.reach {
            0.0
        } else {
            self.gaussian_sum(t + 0.5) - self.gaussian_sum(t - 0.5)
        }
    }

    /// The share of the filter about `t` that lies between -`half` and `half`
    fn span(&self, t: f64, half: f64) -> f64 {
        (self.inside(half - t) + self.inside(half + t) - 1.0).max(0.0)
    }

    /// How strong the shadow of a box is that is `half` deep on one of its axes: such that a long bar of that half height
    /// is in its middle as strong as the blurred one. Below 1.04 standard deviations Studio's is up to a quarter weaker
    /// than that: fitted to 18 square boxes of 0.05 to 1.2 of them, within 1 level of 255. data/studio/shadow-shapes.json
    /// holds 16 boxes thinner than 1.04, 7 of them square or nearly
    fn strength(&self, half: f64) -> f64 {
        let inside = self.gaussian_below(half);
        let thin = (1.04 - half / self.sigma).max(0.0);
        (2.0 * inside - 1.0) / inside * (1.0 - 0.25 * thin * thin)
    }
}

/// The normal distribution at one place: its share below it, its density, and the integral of the share up to it
struct Normal {
    below: f64,
    density: f64,
    sum: f64,
}

/// How far apart the table's entries are, in standard deviations: its cubics are exact to about 1e-12
const STEP: f64 = 1.0 / 128.0;

/// The normal distribution from -CUT to CUT: a shadow asks for it up to three times a pixel, a line's glow eight
fn normal_table() -> &'static [Normal] {
    static TABLE: std::sync::OnceLock<Vec<Normal>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=(2.0 * CUT / STEP) as usize)
            .map(|k| {
                let u = k as f64 * STEP - CUT;
                let (below, density) = (normal_below(u), normal_density(u));
                Normal { below, density, sum: u * below + density }
            })
            .collect()
    })
}

/// The normal distribution's density at `u`
fn normal_density(u: f64) -> f64 {
    (-u * u / 2.0).exp() / (2.0 * std::f64::consts::PI).sqrt()
}

/// The normal distribution's share below `u`, for a `u` of a few standard deviations at most. The series
/// 1/2 + density(u) (u + u^3/3 + u^5/(3*5) + ...), whose terms all have one sign: exact to the last bits, and never
/// less for a larger `u`
fn normal_below(u: f64) -> f64 {
    let (mut term, mut sum, mut n) = (u, u, 1.0);
    while term.abs() > sum.abs() * 1e-17 && n < 400.0 {
        n += 2.0;
        term *= u * u / n;
        sum += term;
    }
    0.5 + normal_density(u) * sum
}

#[cfg(test)]
#[path = "shadows_tests.rs"]
mod tests;
