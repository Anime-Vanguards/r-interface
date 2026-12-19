//! What a UIShadow paints: the shadow of a rounded box, blurred by BlurRadius. Every shadow the renderer draws asks these
//! functions (scene_draw.rs's layers, also the ones their frame cuts, and text.rs's underlines), and the shadow of a
//! text's glyphs (Mode = Text) asks `glow_share`; the shader draws none.
//!
//! A shadow is its shape blurred by a Gaussian whose standard deviation is half of BlurRadius (what CSS's box-shadow
//! does with its blur radius), cut off at 3 standard deviations, and seen through each pixel's box filter. Both
//! filters work along x and along y apart, so a box's share is a closed product of the two axes' shares. A round
//! corner takes away from that: the rows it shortens are integrated over the corner, each row's share along x still
//! closed (E. Wallace, "Fast Rounded Rectangle Shadows"). Past the cut a shadow is exactly 0, and a box larger than the
//! filter on every side is exactly 1 in its middle.
use super::edges::{corner_edge, rounded_box_edge};

/// How many standard deviations the Gaussian reaches before it is cut off: what lies past them on one side is 0.13 %
/// of it, a third of a level of an 8-bit alpha
const CUT: f64 = 3.0;
/// The normal distribution's share below -CUT, and what the cut keeps of it
const TAIL: f64 = 0.001_349_898_031_630_094_6;
const KEPT: f64 = 1.0 - 2.0 * TAIL;

/// How far past its box's sides a shadow of `blur` (BlurRadius in device pixels) can paint, in device pixels: its layer
/// is this much larger on every side. The cut Gaussian's reach and half the pixel; without blur nothing (the bare
/// shape's layer holds the pixels its edges touch).
pub fn shadow_reach(blur: f64) -> f64 {
    if blur > 0.0 { Filter::new(blur).reach } else { 0.0 }
}

/// The share of its full strength, 0 to 1, that a shadow has at the point `p` from its box's centre. `half`: half the
/// box's size; `radii`: its corner radii (top left, top right, bottom right, bottom left), at most half its short side
/// (a larger one is a pill's, as UICorner's are); `blur`: BlurRadius. All in device pixels. An inner shadow paints what
/// this leaves: 1 less the share of its hole.
pub fn shadow_share(p: [f64; 2], half: [f64; 2], radii: [f64; 4], blur: f64) -> f64 {
    let radii = radii.map(|r| r.max(0.0).min(half[0].min(half[1])));
    if blur.is_nan() || blur <= 0.0 {
        // The bare shape, as its frame's own edge paints it
        return rounded_box_edge(p, half, radii);
    }
    let filter = Filter::new(blur);
    let (x, y) = (p[0].abs(), p[1].abs());
    if x >= half[0] + filter.reach || y >= half[1] + filter.reach {
        return 0.0;
    }
    let mut share = filter.span(x, half[0]) * filter.span(y, half[1]);
    // What each round corner takes away, as the corner in the box's quarter of x > 0 and y > 0. In order of size, so a
    // mirrored shape's shadow sums to the same bits
    let mut cut = [
        filter.corner([-p[0], -p[1]], half, radii[0]),
        filter.corner([p[0], -p[1]], half, radii[1]),
        filter.corner([p[0], p[1]], half, radii[2]),
        filter.corner([-p[0], p[1]], half, radii[3]),
    ];
    cut.sort_by(f64::total_cmp);
    share += cut.iter().sum::<f64>();
    share.clamp(0.0, 1.0)
}

/// How far past a glyph's outline the shadow of a text (Mode = Text) can paint, in device pixels, for a `blur` of
/// BlurRadius in device pixels.
pub fn glow_reach(blur: f64) -> f64 {
    shadow_reach(blur)
}

/// The share of its full strength, 0 to 1, that the shadow of a glyph has at `distance` device pixels from the glyph's
/// outline (below 0 inside the glyph): the blurred shadow of a straight edge, as a glyph's outline is taken to be near
/// any one point. `blur`: BlurRadius in device pixels.
pub fn glow_share(distance: f64, blur: f64) -> f64 {
    if distance.is_nan() {
        return 0.0;
    }
    if blur.is_nan() || blur <= 0.0 {
        // (as a straight side of a box: the same edge, its slope 1, so a glow is the shadow of a straight edge)
        return corner_edge(distance, 1.0);
    }
    Filter::new(blur).inside(-distance)
}

/// A shadow's alpha byte at a pixel: its share there (cut by its frame's edge if it is) times its opacity
pub fn shadow_byte(share: f64, opacity: f64) -> u8 {
    (share * opacity * 255.0).round().clamp(0.0, 255.0) as u8
}

/// The filter a shadow is blurred with along one axis: a Gaussian of `sigma` cut off at CUT of them and scaled back to
/// a whole, then a pixel wide box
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

    /// The filter's weight at `t` from its middle (the same on both sides)
    fn weight(&self, t: f64) -> f64 {
        let t = t.abs();
        if t >= self.reach { 0.0 } else { self.gaussian_below(t + 0.5) - self.gaussian_below(t - 0.5) }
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

    /// What the round corner of radius `r` of the quarter x > 0, y > 0 of a box takes from the share of its square one
    /// at `p`, 0 or less: over the corner's rows, the weight of each times what its shorter end leaves out along x
    fn corner(&self, p: [f64; 2], half: [f64; 2], r: f64) -> f64 {
        // The corner's circle has its centre at `centre`
        let centre = [half[0] - r, half[1] - r];
        let d = [p[0] - centre[0], p[1] - centre[1]];
        if r <= 0.0 || d[0] <= -self.reach || d[1] <= -self.reach || d[0] >= r + self.reach || d[1] >= r + self.reach {
            return 0.0;
        }
        // A row is an angle of the circle, from 0 at its side to a quarter turn at the box's edge: then the rows near
        // the edge, where the ends move fastest, are as smooth as the others
        let at = |row: f64| (row / r).clamp(0.0, 1.0).asin();
        let (from, to) = (at(d[1] - self.reach), at(d[1] + self.reach));
        // Where the filter along y or along x bends, so each piece between two of them is smooth
        let mut bends = [from; 14];
        let bend = [0.5 - CUT * self.sigma, 0.5 + CUT * self.sigma, 0.5];
        for (k, b) in bend.into_iter().flat_map(|b| [b, -b]).enumerate() {
            bends[1 + k] = at(d[1] + b);
            bends[7 + k] = ((d[0] + b) / r).clamp(0.0, 1.0).acos();
        }
        bends[13] = to;
        bends.iter_mut().for_each(|b| *b = b.clamp(from, to));
        bends.sort_by(f64::total_cmp);
        let square = self.inside(half[0] - p[0]);
        let mut out = 0.0;
        for pair in bends.windows(2) {
            let (middle, reach) = ((pair[0] + pair[1]) / 2.0, (pair[1] - pair[0]) / 2.0);
            if reach <= 0.0 {
                continue;
            }
            for (x, weight) in GAUSS {
                for angle in [middle - x * reach, middle + x * reach] {
                    let (sin, cos) = angle.sin_cos();
                    let row = self.weight(d[1] - r * sin);
                    if row > 0.0 {
                        out += weight * reach * r * cos * row * (self.inside(r * cos - d[0]) - square);
                    }
                }
            }
        }
        out.min(0.0)
    }
}

/// Gauss-Legendre's 8 points and weights over -1 to 1, the half above 0
const GAUSS: [(f64, f64); 4] = [
    (0.183_434_642_495_649_8, 0.362_683_783_378_362),
    (0.525_532_409_916_329, 0.313_706_645_877_887_3),
    (0.796_666_477_413_626_7, 0.222_381_034_453_374_5),
    (0.960_289_856_497_536_3, 0.101_228_536_290_376_3),
];

/// The normal distribution at one place: its share below it, its density, and the integral of the share up to it
struct Normal {
    below: f64,
    density: f64,
    sum: f64,
}

/// How far apart the table's entries are, in standard deviations: its cubics are exact to about 1e-12
const STEP: f64 = 1.0 / 128.0;

/// The normal distribution from -CUT to CUT: a shadow asks for it some hundred times a pixel at a round corner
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
