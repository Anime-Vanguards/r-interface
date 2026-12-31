//! Exported, FreeType-shaped text. No native font substitution or reshaping occurs here.
//! Arithmetic and draw order follow Studio's measured text pipeline (notes/text.md).
use super::shadows::{Glow, LineGlow};
use crate::assets::{AssetStore, GlyphKey};
use serde_json::Value;
use std::{fmt, sync::Arc};

#[derive(Clone, Debug)]
pub struct TextQuad {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
    /// Applied after filtering, as Canvas globalAlpha.
    pub opacity: f64,
    /// Editing backgrounds/caret use axis-aligned target rectangles.
    pub translation_only: bool,
    /// 0 = unrestricted, 1 = outside all rects, 2 = inside any rect.
    pub selection_mode: u8,
    /// Device-local [left, top, right, bottom]; add node translation only, like buildTextEditing.
    pub selection_rects: Vec<[f64; 4]>,
    /// A synthetic italic glyph under a rotation, [skew, pivot]: the image's local (x, y) is drawn at
    /// (x + skew x (pivot - y), y) before the node's transform, so the glyph is resampled once (`rotated`)
    pub shear: Option<[f64; 2]>,
    /// `rgba` holds straight colour (an unrotated text layer, composite_pixels), blended as Studio blends text:
    /// round((c A + D (255 - A)) / 255); else premultiplied bytes
    pub straight: bool,
}

#[derive(Debug)]
pub struct TextError(pub String);
impl fmt::Display for TextError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for TextError {}

/// The distance field a glyph is drawn from: its master's ppem, the device px a texel covers, the factor its strokes are scaled
/// by, and its synthetic bold strength
#[derive(Clone, Copy)]
struct Field {
    ppem: f64,
    k: f64,
    shrink: f64,
    bold: u32,
}
#[derive(Clone)]
struct Placement {
    font: u32,
    glyph: u32,
    /// The size its bitmap is rasterized at (`glyphs::raster_ppem`)
    ppem: f64,
    /// The size it is laid out at: what its line's decorations measure from
    line_ppem: f64,
    run: Option<usize>,
    bold: u32,
    /// Synthetic italic: italic requested on a face without an italic file (its quads skew, Quad::skew).
    italic: bool,
    scale: f64,
    /// Rotated text: scaled quad corners stay unrounded (fixtures/text-probe-fracsize.luau)
    unsnapped: bool,
    /// Drawn: false for glyphs MaxVisibleGraphemes hides (the line's `shown` / `ellipsis`); they still
    /// place the baseline and are still atlas requirements
    shown: bool,
    /// The pen's quarter-pixel phase (a text with `subpixel`: 4), None for whole-pixel text
    quarter: Option<u8>,
    /// Drawn from its distance field (a BillboardGui's text: glyphs.rs `billboard_field`)
    field: Option<Field>,
    x: f64,
    /// How far right of `x` a synthetic italic glyph's exact pen is (the line's `slants`, export.rs), px
    past: f64,
    /// The glyph's exact pen (the line's `pens`, export.rs), which its glow (`field_glow`) and its field (`field_letter`)
    /// follow
    exact: Option<f64>,
    /// The legacy TextStroke copies left and right of a tied pen that round another way than the glyph
    /// (the line's `copies`, export.rs `tie_step`): the glyph at their x and quarter-pixel phase
    copies: Option<Box<[Placement; 2]>>,
    /// A ligature MaxVisibleGraphemes shows some letters of (the line's `part`): how many, how many it joins, and how far its
    /// exact pen is right of its whole pixel (`cut_ligature`)
    part: Option<[f64; 3]>,
    baseline: f64,
}
struct Line {
    ox: f64,
    baseline: f64,
    runs: Vec<Value>,
    /// Each run's exact end, for its lines' glow (the line's `ends`, export.rs)
    ends: Vec<Value>,
    main: Placement,
    placements: Vec<Placement>,
}
#[derive(Clone)]
struct Quad {
    x: f64,
    y: f64,
    w: usize,
    h: usize,
    coverage: Arc<[u8]>,
    bounds: [f64; 4],
    scaled: bool,
    /// Synthetic italic (TEXT_ITALIC_SKEW): the quad's top slides right by skew x its height,
    /// pivoting on its bottom edge
    skew: f64,
    /// How far below the quad's bottom edge the skew pivots: 0, except on a scaled quad, whose skew pivots on
    /// the bottom edge it had before its corners were rounded to whole px (`placed_quad`)
    pivot: f64,
    color: [f64; 3],
    alpha: f64,
    shade: Option<Shade>,
    /// How far the snapped corners of a scaled quad were from a snapping boundary (snap_device's floor
    /// argument's distance to the nearest integer; infinite when nothing was snapped): a quad moved by
    /// whole px snaps to the moved corners when this is not tiny (TextLayerCache node entries)
    margin: f64,
}
/// Synthetic italic slope, applied to a face without an italic file (fixtures/text-probe-synth.luau
/// FaceItalic18 / 36 and Rich72: 0 px > 2 levels for 0.2197..0.2199, least absolute error at 0.21985).
/// Studio 0.747 shears about the baseline in whole pixels: the quad, still pivoting on its bottom edge,
/// starts round(skew x the px its bottom edge is below the baseline) further left (`italic_lean`). A glyph
/// standing on the baseline is 2 px below it with its padding and stays; "g" at 23 px ppem (7 px) moves 2 px,
/// at 45 px ppem (12 px) 3 px, a 3 px deep "x" 1 px, and a stroke band its radius deeper more
/// (fixtures/text-probe-synth.luau FaceItalic18 217 -> 0 px, FaceItalic36 538 -> 0, RichPermanentMarker
/// 249 -> 0, RichStrokeBold 819 -> 0).
const TEXT_ITALIC_SKEW: f64 = 0.21985;
/// Whole px a synthetic italic quad whose bottom edge is `depth` px below the baseline starts further left than its glyph's whole
/// pixel, which the exact pen is `past` px right of (negative: left). The quad starts at the device pixel the exact pen less the lean
/// lands on, rounded as every edge is (`snap_device`), so a letter on the baseline moves too where its pen was rounded up by little.
/// Measured in Roblox Studio 0.751 at 1.5x: all 38 letters of ui-text/text-fontface-weights-styles (Builder Sans Regular and Bold at
/// 36 px), where the pen and the lean rounded apart put 9 of them a pixel right, and the 957 quads of ui-text/text-synthetic-italic,
/// where a lean in 1/64 px put 6 of the 9 that lie within 0.006 px of halfway on the other side: 0.0046 px below halfway goes down,
/// 0.0011 px below it up.
fn italic_lean(skew: f64, depth: f64, past: f64, dpi: f64) -> f64 {
    let lean = skew * depth;
    if lean == 0.0 { 0.0 } else { -crate::render::geometry::snap_device(past - lean, dpi) }
}
impl Quad {
    /// The coverage box: the quad's box, widened on the right by ceil(skew x height)
    fn cover(&self) -> [f64; 4] {
        let [l, t, r, b] = self.bounds;
        [l, t, r + (self.skew * (b - t + self.pivot)).ceil().max(0.0), b]
    }
    fn resampled(&self) -> bool {
        self.scaled || self.skew != 0.0
    }
}
type Shade = super::gradients::GradientMesh;
fn arr(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn num(v: &Value, default: f64) -> f64 {
    v.as_f64().filter(|n| n.is_finite()).unwrap_or(default)
}
fn n(v: &Value, key: &str, default: f64) -> f64 {
    num(&v[key], default)
}
fn snap(v: f64) -> f64 {
    (v + 0.5).floor()
}
fn byte(v: f64) -> f64 {
    (v * 256.0).floor().clamp(0.0, 255.0)
}
fn gpu8(v: f64) -> f64 {
    (((v * 4096.0).floor() * 255.0 + 2047.0) / 4096.0)
        .floor()
        .clamp(0.0, 255.0)
}
fn alpha(v: &Value) -> f64 {
    byte(1.0 - n(v, "transparency", 0.0))
}
fn color(v: &Value, fallback: [f64; 3]) -> [f64; 3] {
    if v.is_array() {
        std::array::from_fn(|i| byte(num(&v[i], 0.0)))
    } else {
        fallback
    }
}
fn premul(c: f64, a: f64) -> u8 {
    ((c * a + 127.0) / 255.0).floor().clamp(0.0, 255.0) as u8
}
/// The font units a glyph's ppem spreads over S + 1 px: the scene font's `sizeUnits` (a face with a line
/// gap, sized with the gap: engine/text/layout.rs height_units), else ascender - descender (every other
/// face, and scenes saved before faces with a line gap were sized with it).
pub(crate) fn size_units(font: &Value) -> f64 {
    n(font, "sizeUnits", n(font, "ascender", 0.0) - n(font, "descender", 0.0))
}
/// The pixel size S of a glyph's ppem.
pub(crate) fn font_size(font: &Value, ppem: f64) -> f64 {
    snap(ppem * size_units(font) / n(font, "unitsPerEm", 1.0)) - 1.0
}
/// The baseline below the line top: the ascender's share of the S + 1 px line, line gap included
/// (text-baseline).
fn ascent(font: &Value, ppem: f64) -> f64 {
    let span = n(font, "ascender", 0.0) - n(font, "descender", 0.0);
    snap(
        n(font, "ascender", 0.0) * ppem / n(font, "unitsPerEm", 1.0) * size_units(font)
            / (span + n(font, "lineGap", 0.0)),
    )
}

/// The face whose metrics place a glyph's line, and the glyph's ppem in it: the label's own face (`text.face`),
/// a rich run's (`metrics`), whichever face the glyph itself falls back to (export.rs `face_metrics`); the
/// glyph's own in scenes saved before those fields.
fn line_face<'a>(text: &'a Value, run: Option<usize>, font: &'a Value, ppem: f64) -> (&'a Value, f64) {
    let metrics = match run {
        Some(run) => &text["runs"][run]["metrics"],
        None => &text["face"],
    };
    if !metrics.is_object() || size_units(metrics) <= 0.0 {
        return (font, ppem);
    }
    let own = n(metrics, "unitsPerEm", 0.0) == n(font, "unitsPerEm", 1.0)
        && n(metrics, "ascender", 0.0) == n(font, "ascender", 0.0)
        && n(metrics, "descender", 0.0) == n(font, "descender", 0.0)
        && size_units(metrics) == size_units(font);
    if own {
        return (font, ppem);
    }
    let size = font_size(font, ppem);
    let scaled = (size + 1.0) * n(metrics, "unitsPerEm", 1.0) / size_units(metrics);
    (metrics, (scaled * 1e5).round() / 1e5)
}
/// The `quadScale` of a glyph's run or its text
fn quad_scale(text: &Value, run: Option<&Value>) -> f64 {
    let base = n(text, "quadScale", 1.0);
    let base = if base > 0.0 { base } else { 1.0 };
    run.map(|r| n(r, "quadScale", base)).filter(|r| *r > 0.0).unwrap_or(base)
}
/// The ppem a glyph's bitmap is rasterized at and the factor its quad is drawn larger by: `quad_scale`, and what glyphs.rs
/// raster_ppem's cap leaves out or the larger raster of small billboard text (`billboard_raster`) puts in. The atlas (glyphs.rs atlas_entries) and the drawing both take a
/// glyph's size from here, so the glow field one asks for is the one the other looks up.
pub(crate) fn drawn_ppem(text: &Value, run: Option<&Value>, font: &Value, ppem: f64, device_scale: f64) -> (f64, f64) {
    let (raster, factor) = crate::glyphs::billboard_raster(text, font, ppem, device_scale).unwrap_or_else(|| crate::glyphs::raster_ppem(font, ppem, device_scale));
    (raster, quad_scale(text, run) * factor)
}
/// The size a label's text is drawn at, in device pixels, whatever the sizes of its runs (None: a text without one)
fn label_size(text: &Value) -> Option<f64> {
    let size = n(text, "size", 0.0) * n(text, "quadScale", 1.0);
    (size > 0.0).then_some(size)
}
fn placements(text: &Value, fonts: &Value, rotated: bool, device_scale: f64) -> (Vec<Placement>, Vec<Line>) {
    let mut out = Vec::new();
    let mut lines = Vec::new();
    // TextScaled text in a billboard is laid out at TextSize 100 and drawn scaled as a whole (export.rs `world_text_lines`):
    // its lines' tops and that layout's whole-pixel ascents are scaled and land on no whole pixel
    let by = text["field"].as_f64().filter(|by| *by > 0.0 && *by != 1.0);
    let ascent = |font: &Value, ppem: f64| by.map_or_else(|| ascent(font, ppem), |by| ascent(font, ppem / by) * by);
    for line in arr(&text["lines"]) {
        let px = n(line, "px", snap(n(line, "x", 0.0)));
        let ox = if rotated { n(line, "ux", px) } else { px };
        // An unrotated line's top lands on a whole device pixel as an alignment anchor does (`line_top`: up from 0.001
        // GUI px below k + 0.5)
        let top = if rotated || by.is_some() { n(line, "top", 0.0) } else { line_top(n(line, "top", 0.0), device_scale) };
        let mut local = Vec::new();
        let mut largest = f64::NEG_INFINITY;
        let mut asc = 0.0;
        let mut main = None;
        // A rich line's tallest whitespace taller than its glyphs (export.rs tallest_space) places its baseline
        let space = line["space"].as_array().filter(|space| space.len() >= 3).and_then(|space| {
            let font = &fonts[num(&space[0], 0.0) as usize];
            (!font.is_null()).then(|| (font, num(&space[1], 0.0), space[2].as_u64().map(|v| v as usize)))
        });
        let glyphs = arr(&line["glyphs"]);
        // MaxVisibleGraphemes (export.rs reveal_line): the first `shown` entries and the last `ellipsis` are drawn
        let shown = line["shown"].as_u64().map_or(glyphs.len(), |v| v as usize);
        let tail = glyphs.len() - line["ellipsis"].as_u64().map_or(0, |v| v as usize).min(glyphs.len());
        for (index, glyph) in glyphs.iter().enumerate() {
            let fi = num(&glyph[0], 0.0) as usize;
            let font = &fonts[fi];
            if font.is_null() {
                continue;
            }
            let ppem = num(&glyph[3], 0.0);
            let run = glyph.get(4).and_then(Value::as_u64).map(|v| v as usize);
            let info = run.map(|i| &text["runs"][i]);
            let requested = info
                .map(|r| {
                    n(
                        r,
                        "weight",
                        if r["bold"].as_bool() == Some(true) {
                            700.0
                        } else {
                            400.0
                        },
                    )
                })
                .unwrap_or(n(text, "weight", 0.0));
            let face = info
                .map(|r| n(&r["face"], "weight", n(font, "weight", 400.0)))
                .unwrap_or(n(font, "weight", 400.0));
            let italic_requested =
                info.is_some_and(|r| r["italic"] == true) || text["style"] == "italic";
            let face_italic = info
                .and_then(|r| r["face"]["italic"].as_bool())
                .unwrap_or(font["style"] == "italic");
            let size = font_size(font, ppem);
            // A glyph larger than the client rasterizes is drawn from its raster at that size, its quad scaled up
            // (glyphs.rs raster_ppem); its line keeps the glyph's own size
            // (small TextScaled text in a billboard: the raster of a larger size)
            let small = crate::glyphs::billboard_raster(text, font, ppem, device_scale);
            let (raster_ppem, scale) = drawn_ppem(text, info, font, ppem, device_scale);
            let bold = |ppem: f64| if requested >= 600.0 && face < 600.0 { crate::glyphs::bold_strength(ppem) as u32 } else { 0 };
            let field = crate::glyphs::billboard_field(text, font, ppem, device_scale)
                .map(|(master, k, shrink)| Field { ppem: master, k: k * quad_scale(text, info), shrink, bold: bold(master) });
            let p = Placement {
                font: fi as u32,
                glyph: num(&glyph[1], 0.0) as u32,
                ppem: raster_ppem,
                line_ppem: ppem,
                run,
                bold: bold(raster_ppem),
                italic: italic_requested && !face_italic,
                scale,
                unsnapped: rotated,
                shown: index < shown || index >= tail,
                quarter: crate::glyphs::text_quarter(text, glyph.get(2), rotated || small.is_some()),
                field,
                // Quarter-pixel text: the whole pixel under the pen (its bitmap carries the quarter); rotated,
                // the exact pen (the unshifted bitmap, resampled)
                x: ox + match (text["subpixel"] == 4, rotated || small.is_some()) {
                    (true, true) => num(&glyph[2], 0.0),
                    (true, false) => (num(&glyph[2], 0.0) + 0.125).floor(),
                    (false, _) => snap(num(&glyph[2], 0.0)),
                },
                past: arr(&line["slants"]).iter().find(|slant| slant[0].as_u64() == Some(index as u64)).map_or(0.0, |slant| num(&slant[1], 0.0) - snap(num(&glyph[2], 0.0))),
                exact: if rotated {
                    None
                } else {
                    // (TextScaled text in a billboard has exact pens in its rows)
                    line["pens"].get(index).and_then(Value::as_f64).or((field.is_some() || small.is_some()).then(|| num(&glyph[2], 0.0))).map(|pen| ox + pen)
                },
                copies: None,
                part: line["part"].as_array().filter(|part| part[0].as_u64() == Some(index as u64)).map(|part| [num(&part[1], 1.0), num(&part[2], 1.0), num(&part[3], 0.0)]),
                // (the line's baseline is added below; a mark stands above it: export.rs `rises`)
                baseline: -arr(&line["rises"]).iter().find(|rise| rise[0].as_u64() == Some(index as u64)).map_or(0.0, |rise| num(&rise[1], 0.0)),
            };
            let mut p = p;
            if let Some(copy) = arr(&line["copies"]).iter().find(|copy| copy[0].as_u64() == Some(index as u64)) {
                let side = |side: usize| Placement {
                    x: ox + (num(&copy[side], 0.0) + 0.125).floor(),
                    quarter: crate::glyphs::text_quarter(text, copy.get(side), false),
                    ..p.clone()
                };
                p.copies = Some(Box::new([side(1), side(2)]));
            }
            if size > largest {
                largest = size;
                let (face, face_ppem) = line_face(text, run, font, ppem);
                asc = ascent(face, face_ppem);
                main = Some(p.clone());
            }
            local.push(p);
        }
        if let Some((font, ppem, run)) = space {
            if font_size(font, ppem) > largest {
                let (face, face_ppem) = line_face(text, run, font, ppem);
                asc = ascent(face, face_ppem);
            }
        }
        // A rich line of several faces names its baseline (engine/text/layout.rs `stack_runs`)
        let asc = line["ascent"].as_f64().unwrap_or(asc);
        for p in &mut local {
            p.baseline += top + asc;
            for copy in p.copies.iter_mut().flat_map(|copies| copies.iter_mut()) {
                copy.baseline += top + asc;
            }
        }
        if let Some(main) = main.filter(|_| !arr(&line["runs"]).is_empty()) {
            lines.push(Line {
                ox,
                baseline: top + asc,
                runs: arr(&line["runs"]).to_vec(),
                ends: arr(&line["ends"]).to_vec(),
                main,
                placements: local.clone(),
            });
        }
        out.extend(local);
    }
    (out, lines)
}

fn shading(q: &Quad, x: f64, y: f64, coverage: f64) -> [f64; 4] {
    if let Some(shade) = &q.shade {
        // The gradient at the place the texel is drawn, dithered by that place's pixel
        let c = shade.at([x, y]);
        return [c[0], c[1], c[2], gpu8(coverage / 255.0 * (c[3] / 255.0))];
    }
    [
        q.color[0],
        q.color[1],
        q.color[2],
        gpu8(coverage / 255.0 * (q.alpha / 255.0)),
    ]
}

/// UIStroke radius: tenths of a device px as floor(f32(thickness x f32(DPI x 10))), then truncated to 1/64:
/// thickness 1.8 at 1.5x is 2.7 px, not the 2.6 of f32(f32(thickness x DPI) x 10) (a "Play" button
/// 224 -> 0 px > 2, notes/text.md).
fn stroke_radius(stroke: &Value, scale: f64) -> f64 {
    crate::glyphs::text_stroke_radius(n(stroke, "thickness", 0.0), scale)
}
/// The atlas keys a glyph is drawn from: its raster's, or its field's, which its strokes come from too
fn glyph_keys(p: &Placement, stroke: f64, join: Option<&str>) -> Vec<GlyphKey> {
    let Some(field) = p.field else { return raster_keys(p, stroke, join) };
    let style = crate::glyphs::field_style(crate::glyphs::text_glyph_style(None, f64::from(field.bold), None).as_deref());
    vec![GlyphKey::new(p.font, field.ppem, p.glyph, 0.0, Some(&style))]
}
fn raster_keys(p: &Placement, stroke: f64, join: Option<&str>) -> Vec<GlyphKey> {
    let mut style = join.unwrap_or("").to_string();
    if p.bold > 0 {
        if !style.is_empty() {
            style.push('+');
        }
        style.push_str(&format!("b{}", p.bold));
    }
    let quarter = p.quarter.map(|quarter| format!("q{quarter}"));
    let with_quarter = |style: &str| {
        match &quarter {
            Some(quarter) if style.is_empty() => quarter.clone(),
            Some(quarter) => format!("{style}+{quarter}"),
            None => style.to_string(),
        }
    };
    let style = with_quarter(&style);
    let mut keys = vec![GlyphKey::new(
        p.font,
        p.ppem,
        p.glyph,
        stroke,
        if style.is_empty() { None } else { Some(&style) },
    )];
    if p.bold > 0 {
        let plain = with_quarter(join.unwrap_or(""));
        keys.push(GlyphKey::new(p.font, p.ppem, p.glyph, stroke, if plain.is_empty() { None } else { Some(&plain) }));
    }
    if p.italic {
        // Atlases built when italic was an atlas variant ("…+i", already slanted: drawn without the skew)
        let legacy = if style.is_empty() { "i".to_string() } else { format!("{style}+i") };
        keys.push(GlyphKey::new(p.font, p.ppem, p.glyph, stroke, Some(&legacy)));
    }
    keys
}
/// Whether `key` is the legacy slanted italic variant of glyph_keys
fn legacy_italic(key: &GlyphKey) -> bool {
    key.0.ends_with("|i") || key.0.ends_with("+i")
}

struct GlyphDraw<'a> {
    placement: &'a Placement,
    stroke: f64,
    join: Option<&'static str>,
    offset: [f64; 2],
    /// A stroke, which is drawn behind the fill: a color glyph has none
    behind: bool,
    color: [f64; 3],
    alpha: f64,
    gradient: &'a Value,
}

/// Shared draw planning keeps manifest readiness and actual glyph lookup in lockstep.
fn glyph_draws<'a>(
    node: &'a Value,
    placements: &'a [Placement],
    scale: f64,
    intrinsic: bool,
) -> Vec<GlyphDraw<'a>> {
    let text = &node["text"];
    let gradient = &node["gradient"];
    let mut draws = Vec::new();
    // Glyphs MaxVisibleGraphemes hides draw nothing (fill, strokes, legacy stroke), but stay requirements
    let placements: Vec<&'a Placement> = placements.iter().filter(|p| intrinsic || p.shown).collect();
    let tag = |p: &Placement| {
        p.run
            .map(|i| &text["runs"][i]["stroke"])
            .filter(|v| v.is_object())
    };
    let join = |s: &Value| match s["joins"]
        .as_str()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "miter" => Some("miter"),
        "bevel" => Some("bevel"),
        _ => None,
    };
    let contextual = || arr(&node["strokes"]).iter().filter(|s| s["mode"].as_str() == Some("Contextual") && n(s, "thickness", 0.0) > 0.0);
    // The radius and joins a stroke is drawn with. A radius of 0 px still draws the letters in the stroke's color behind the
    // fill, from the fill's own glyphs (required already, and without joins): their edges show it. A tag of a negative
    // thickness draws as one of 0 does (data/studio/text-strokes.json)
    let drawn = |stroke: &Value| {
        let radius = stroke_radius(stroke, scale).max(0.0);
        let draws = if intrinsic { radius > 0.0 } else { alpha(stroke) > 0.0 };
        draws.then(|| (radius, join(stroke).filter(|_| radius > 0.0)))
    };
    for stroke in contextual() {
        let Some((radius, joins)) = drawn(stroke) else { continue };
        let grad = if stroke["gradient"].is_object() {
            &stroke["gradient"]
        } else {
            gradient
        };
        for &p in &placements {
            if tag(p).is_some() {
                continue;
            }
            draws.push(GlyphDraw {
                placement: p,
                stroke: radius,
                join: joins,
                offset: [0.0; 2],
                behind: true,
                color: color(&stroke["color"], [0.0; 3]),
                alpha: alpha(stroke),
                gradient: grad,
            });
        }
    }
    for &p in &placements {
        if let Some(stroke) = tag(p) && let Some((radius, joins)) = drawn(stroke) {
            draws.push(GlyphDraw {
                placement: p,
                stroke: radius,
                join: joins,
                offset: [0.0; 2],
                behind: true,
                color: color(&stroke["color"], [0.0; 3]),
                alpha: alpha(stroke),
                gradient,
            });
        }
    }
    // A UIStroke takes TextStroke's place on the whole text and a <stroke> tag on its run, seen or not
    // (data/studio/text-strokes.json)
    if text["stroke"].is_object() && contextual().next().is_none() {
        let a = byte(
            (1.0 - n(&text["stroke"], "transparency", 0.0)) * (1.0 - n(text, "transparency", 0.0)),
        );
        if a > 0.0 && !intrinsic {
            for offset in [[-1.0, -1.0], [1.0, -1.0], [-1.0, 1.0], [1.0, 1.0]] {
                for &p in placements.iter().filter(|p| tag(p).is_none()) {
                    let p: &Placement = match &p.copies {
                        Some(copies) => &copies[if offset[0] < 0.0 { 0 } else { 1 }],
                        None => p,
                    };
                    draws.push(GlyphDraw {
                        placement: p,
                        stroke: 0.0,
                        join: None,
                        offset,
                        behind: true,
                        color: color(&text["stroke"]["color"], [0.0; 3]),
                        alpha: a,
                        gradient,
                    });
                }
            }
        }
    }
    for &p in &placements {
        let (c, a) = run_paint(text, p.run.map(|i| &text["runs"][i]));
        if intrinsic || a > 0.0 {
            draws.push(GlyphDraw {
                placement: p,
                stroke: 0.0,
                join: None,
                offset: [0.0; 2],
                behind: false,
                color: c,
                alpha: a,
                gradient,
            });
        }
    }
    draws
}

r_interface_base::with_test_support! {
    /// The colors of the strokes a text draws around the letters of its `run`
    #[doc(hidden)]
    pub fn stroke_colors(node: &Value, run: usize) -> Vec<[f64; 3]> {
        let fonts = serde_json::json!([{"ascender":900,"descender":-300,"unitsPerEm":1000,"weight":400}]);
        let mut node = node.clone();
        node["text"]["lines"] = serde_json::json!([{"x":0,"top":0,"glyphs":[[0,7,0,20,run]]}]);
        let (placements, _) = placements(&node["text"], &fonts, false, 1.0);
        let mut colors: Vec<_> = glyph_draws(&node, &placements, 1.0, false).iter().map(|draw| draw.color).collect();
        // (the fill comes last)
        colors.pop();
        colors.dedup();
        colors
    }

    /// The colors a text over `under` shows in the middle of a letter and of a color glyph, one plain yellow layer; with `field`, as in a
    /// BillboardGui. Each quad covers the whole middle.
    #[doc(hidden)]
    pub fn seen_colors(node: &Value, scale: f64, field: bool, under: [f64; 3]) -> [[f64; 3]; 2] {
        let fonts = serde_json::json!([{"ascender":900,"descender":-300,"unitsPerEm":1000,"weight":400}]);
        [7, 8].map(|glyph| {
            let mut node = node.clone();
            let mut placed = serde_json::json!([0, glyph, 0, 60]);
            if node["text"]["runs"][0].is_object() {
                placed.as_array_mut().unwrap().push(0.into());
            }
            node["text"]["lines"] = serde_json::json!([{"x":0,"top":0,"glyphs":[placed]}]);
            if field {
                node["text"]["field"] = 1.into();
            }
            let (placements, _) = placements(&node["text"], &fonts, false, scale);
            assert_eq!(placements[0].field.is_some(), field);
            let row = |key: GlyphKey| {
                let mut row = serde_json::json!({"key":key.0.split('|').collect::<Vec<_>>(),"x":0,"y":0,"w":64,"h":64,"left":0,"top":64});
                if glyph == 8 {
                    let mut layer = row.clone();
                    layer["color"] = serde_json::json!([255, 204, 77, 255]);
                    (row["w"], row["h"], row["layers"]) = (0.into(), 0.into(), serde_json::json!([layer]));
                }
                row
            };
            let keys = glyph_draws(&node, &placements, scale, false).into_iter().flat_map(|draw| glyph_keys(draw.placement, draw.stroke, draw.join));
            let mut assets = AssetStore::new(std::env::temp_dir().join("r-interface-text-seen"), true);
            assets.deliver_coverage_page("glyph-page:0:1", keys.map(row).collect(), 64, &[255; 64 * 64]);
            quads(&node, &fonts, &assets, scale).unwrap().iter().fold(under, |seen, quad| {
                let a = gpu8(quad.alpha / 255.0);
                std::array::from_fn(|i| ((quad.color[i] * a + seen[i] * (255.0 - a)) / 255.0).round())
            })
        })
    }
}

/// Each row is one required glyph variant: its own atlas key, then the keys the renderer draws it from while that one is
/// missing. Those cover it only in a saved atlas (made before the variant was): the glyph worker makes every glyph's own
/// ([`crate::assets::AssetStore`]'s `glyph_page`).
/// This examines exported layout only; it never copies coverage or rasterizes a glyph.
/// Intrinsic requirements ignore opacity and visibility.
pub fn glyph_requirements(node: &Value, fonts: &Value, scale: f64) -> Vec<Vec<GlyphKey>> {
    let (placements, _) = placements(&node["text"], fonts, node["matrix"].is_array(), scale);
    let mut seen = std::collections::HashSet::new();
    let mut requirements = Vec::new();
    for draw in glyph_draws(node, &placements, scale, true) {
        let keys = glyph_keys(draw.placement, draw.stroke, draw.join);
        if seen.insert(keys.clone()) {
            requirements.push(keys);
        }
    }
    if crate::glyphs::text_glow(node) {
        for p in &placements {
            let keys = unhinted_keys(p);
            if seen.insert(keys.clone()) {
                requirements.push(keys.clone());
            }
            // The glow's field; a scene saved before the fields has the coverage glow, from the unhinted glyph
            let (field, _) = glow_field_key(p, &node["text"], fonts);
            let keys: Vec<GlyphKey> = std::iter::once(field).chain(keys).collect();
            if seen.insert(keys.clone()) {
                requirements.push(keys);
            }
        }
    }
    requirements
}
/// The atlas key of a glyph's glow field, at its master size (glyphs.rs atlas_entries asks for the same), and the size
/// the glyph is drawn at
fn glow_field_key(p: &Placement, text: &Value, fonts: &Value) -> (GlyphKey, f64) {
    let font = &fonts[p.font as usize];
    let size = font_size(font, p.ppem) * p.scale;
    let master = crate::glyphs::glow_field_ppem(font, size);
    let run = p.run.and_then(|index| arr(&text["runs"]).get(index)).filter(|run| run.is_object());
    let bold = crate::glyphs::text_bold_strength(text, run, font, master);
    let style = crate::glyphs::field_style(crate::glyphs::text_glyph_style(None, bold, None).as_deref());
    (GlyphKey::new(p.font, master, p.glyph, 0.0, Some(&style)), size)
}
/// A glyph's atlas bitmap as glyph_quad uses it: coverage bytes (alpha of the atlas rows), size,
/// bearings and whether it came from the legacy slanted italic variant
#[derive(Clone)]
struct GlyphBitmap {
    coverage: Arc<[u8]>,
    w: u32,
    h: u32,
    left: i32,
    top: i32,
    slanted: bool,
    /// A colour glyph's layers (the atlas row's `layers`), bottom first; its own coverage is empty
    layers: Vec<GlyphLayer>,
}
/// A colour glyph's layer: a coverage bitmap and its palette colour (straight RGBA), or the text colour
#[derive(Clone)]
struct GlyphLayer {
    bitmap: GlyphBitmap,
    color: [u8; 4],
    foreground: bool,
}
/// The pixels of a bitmap of a text, counted before it is allocated: `of` refuses more than a text may have, and every
/// pixel buffer of this file is made by `filled`, so none is made without that check.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pixels(usize);
impl Pixels {
    const MOST: usize = 64 * 1024 * 1024;
    pub fn of(w: usize, h: usize) -> Result<Self, TextError> {
        w.checked_mul(h)
            .filter(|pixels| *pixels <= Self::MOST)
            .map(Self)
            .ok_or_else(|| TextError("text layer exceeds allocation limit".into()))
    }
    /// A buffer of them, `channels` values a pixel
    fn filled<T: Clone>(self, channels: usize, value: T) -> Vec<T> {
        vec![value; self.0 * channels]
    }
}
/// The coverage (alpha) of a page's w x h texels at (x, y)
fn page_coverage(page: &crate::assets::TextureAsset, x: u32, y: u32, w: u32, h: u32) -> Result<Arc<[u8]>, TextError> {
    if x + w > page.width || y + h > page.height {
        return Err(TextError("glyph lies outside atlas page".into()));
    }
    let mut coverage = Pixels::of(w as usize, h as usize)?.filled(1, 0u8);
    let rows = coverage.chunks_exact_mut((w as usize).max(1)).zip(y..);
    if page.coverage {
        // (a page rasterized here: its bytes are the coverage)
        for (row, y) in rows {
            let start = (y * page.width + x) as usize;
            row.copy_from_slice(&page.rgba[start..start + w as usize]);
        }
        return Ok(coverage.into());
    }
    for (row, y) in rows {
        for (value, x) in row.iter_mut().zip(x..) {
            *value = page.rgba[((y * page.width + x) * 4 + 3) as usize];
        }
    }
    Ok(coverage.into())
}
/// A glyph lookup's inputs: font, ppem bits, glyph, stroke bits, bold, italic, join, quarter
type GlyphLookup = (u32, u64, u32, u64, u32, bool, u8, Option<u8>);
/// Glyph bitmaps by their lookup inputs, valid while the glyph atlases are (TextLayerCache::begin_frame
/// clears it when they change): a glyph is looked up and copied out of its page once. Each bitmap notes whether a
/// fallback key gave it (a later glyph may then give another); `fallback` notes that one was used since it was reset.
#[derive(Default)]
struct GlyphMemo {
    bitmaps: rustc_hash::FxHashMap<GlyphLookup, (Option<GlyphBitmap>, bool)>,
    fallback: bool,
}
impl GlyphMemo {
    fn clear(&mut self) {
        self.bitmaps.clear();
    }
    /// Glyphs arrived: the bitmaps a fallback key gave may now come from their own key
    fn drop_fallbacks(&mut self) {
        self.bitmaps.retain(|_, (_, fallback)| !*fallback);
    }
}
fn glyph_bitmap(
    p: &Placement,
    stroke: f64,
    join: Option<&str>,
    assets: &AssetStore,
) -> Result<Option<GlyphBitmap>, TextError> {
    glyph_bitmap_of(&glyph_keys(p, stroke, join), assets)
}
/// The unhinted variant of each of a fill glyph's keys (glyphs.rs UNHINTED)
fn unhinted_keys(p: &Placement) -> Vec<GlyphKey> {
    raster_keys(p, 0.0, None)
        .into_iter()
        .map(|key| {
            let style = key.0.splitn(5, '|').nth(4).map(str::to_string);
            let base: Vec<&str> = key.0.splitn(5, '|').take(4).collect();
            GlyphKey(format!("{}|{}", base.join("|"), crate::glyphs::unhinted_style(style.as_deref())))
        })
        .collect()
}
fn glyph_bitmap_of(keys: &[GlyphKey], assets: &AssetStore) -> Result<Option<GlyphBitmap>, TextError> {
    glyph_bitmap_found(keys, assets).map(|(bitmap, _)| bitmap)
}
/// glyph_bitmap_of, and whether a fallback key (not the first) gave it
fn glyph_bitmap_found(keys: &[GlyphKey], assets: &AssetStore) -> Result<(Option<GlyphBitmap>, bool), TextError> {
    let found = keys.iter().enumerate().find_map(|(i, key)| assets.glyph(key).map(|entry| (entry, legacy_italic(key), i > 0)));
    let (entry, slanted, fallback) = found.ok_or_else(|| TextError(format!("missing shaped glyph {}", keys[0].0)))?;
    let drawn = |w: u32, h: u32| w > 0 && h > 0;
    if !drawn(entry.w, entry.h) && !entry.layers.iter().any(|layer| drawn(layer.w, layer.h)) {
        return Ok((None, fallback));
    }
    let page = assets
        .texture(&entry.page)
        .ok_or_else(|| TextError(format!("missing glyph atlas page {:?}", entry.page)))?;
    let mut layers = Vec::with_capacity(entry.layers.len());
    for layer in entry.layers.iter().filter(|layer| drawn(layer.w, layer.h)) {
        layers.push(GlyphLayer {
            bitmap: GlyphBitmap {
                coverage: page_coverage(page, layer.x, layer.y, layer.w, layer.h)?,
                w: layer.w,
                h: layer.h,
                left: layer.left,
                top: layer.top,
                slanted,
                layers: Vec::new(),
            },
            color: layer.color,
            foreground: layer.foreground,
        });
    }
    Ok((
        Some(GlyphBitmap {
            coverage: page_coverage(page, entry.x, entry.y, entry.w, entry.h)?,
            w: entry.w,
            h: entry.h,
            left: entry.left,
            top: entry.top,
            slanted,
            layers,
        }),
        fallback,
    ))
}
fn glyph_quad(draw: &GlyphDraw, rect: [f64; 4], assets: &AssetStore, dpi: f64, memo: Option<&mut GlyphMemo>, out: &mut Vec<Quad>) -> Result<(), TextError> {
    let &GlyphDraw { placement: p, stroke, join, offset, behind, color, alpha, gradient } = draw;
    let bitmap = match memo {
        Some(memo) => {
            // (GlyphDraw::join: miter, bevel or none)
            let join_code = match join {
                None => 0,
                Some("miter") => 1,
                Some(_) => 2,
            };
            let key = match p.field {
                // (a field has no stroke radius: every stroke is drawn from the one field)
                Some(field) => (p.font, field.ppem.to_bits(), p.glyph, (-1.0f64).to_bits(), field.bold, false, 0, None),
                None => (p.font, p.ppem.to_bits(), p.glyph, stroke.to_bits(), p.bold, p.italic, join_code, p.quarter),
            };
            let (bitmap, fallback) = match memo.bitmaps.get(&key) {
                Some(found) => found.clone(),
                None => {
                    let found = glyph_bitmap_found(&glyph_keys(p, stroke, join), assets)?;
                    memo.bitmaps.insert(key, found.clone());
                    found
                }
            };
            memo.fallback |= fallback;
            bitmap
        }
        None => glyph_bitmap(p, stroke, join, assets)?,
    };
    let Some(bitmap) = bitmap else {
        return Ok(());
    };
    if let Some(field) = p.field {
        let mut letter = |bitmap: &GlyphBitmap, color: [f64; 3], alpha: f64| out.extend(field_letter(p, field, bitmap, stroke * field.shrink, offset, color, alpha, gradient, rect, dpi));
        if bitmap.layers.is_empty() {
            letter(&bitmap, color, alpha);
        } else if !behind {
            for layer in &bitmap.layers {
                let [r, g, b, a] = layer.color.map(f64::from);
                if layer.foreground { letter(&layer.bitmap, color, alpha) } else { letter(&layer.bitmap, [r, g, b], alpha * a / 255.0) }
            }
        }
        return Ok(());
    }
    let bitmap = match p.part {
        Some(part) => cut_ligature(bitmap, part, p.x + offset[0]),
        None => bitmap,
    };
    if bitmap.layers.is_empty() {
        out.push(placed_quad(p, bitmap, offset, color, alpha, gradient, rect, dpi));
        return Ok(());
    }
    // A colour glyph (emoji): each COLR layer is a glyph quad of its own in its palette colour, blended on
    // its own (as Studio draws them: the "Half" eye at TextTransparency 0.5). TextColor3 and a rich-text
    // colour tint only `foreground` layers; transparency (label, run) and the UIGradient apply to every
    // layer; no stroke is drawn around it or behind it, a UIStroke or <stroke> tag of 0 px neither. Measured:
    // fixtures/text-probe-emoji.luau (Red, Black, Rich, Legacy, Gradient, GradientFade, Half),
    // notes/text.md "Colour emoji"; data/studio/emoji-strokes.json.
    if behind {
        return Ok(());
    }
    for layer in bitmap.layers {
        let (layer_color, layer_alpha) = if layer.foreground {
            (color, alpha)
        } else {
            (
                [layer.color[0] as f64, layer.color[1] as f64, layer.color[2] as f64],
                alpha * layer.color[3] as f64 / 255.0,
            )
        };
        out.push(placed_quad(p, layer.bitmap, offset, layer_color, layer_alpha, gradient, rect, dpi));
    }
    Ok(())
}
/// A distance field read between its texels as the GPU reads it (sampling.rs `level_weights`, `filtered`), 0 to 1: `texels` are the
/// bytes at the upper left, upper right, lower left and lower right, `a` and `b` how far right and down the read is, in 256ths
/// of a texel. Where a field is almost flat a letter's edge shows the read's rounding: of the 5,514 edge bytes of a client's
/// "Ha1" at 600 px (0.4 to 0.7 of a level a pixel) an exact read has 2,749 off, 60 of them by more than 2, this one 337, all by 1.
fn field_read(texels: [i32; 4], a: i32, b: i32) -> f64 {
    let weights = super::sampling::level_weights(256, a, b);
    super::sampling::filtered(texels.iter().zip(weights).map(|(texel, weight)| texel * weight).sum()) as f64
}
/// A letter of a BillboardGui's text drawn from its distance field (glyphs.rs `glow_field`): the field over its `field_quad` at the
/// exact pen, sampled bilinearly at each pixel's centre (v, 0 to 1, 0.5 on the outline), and a smoothstep over 0.65 of how much v
/// changes across the pixel, taken as a GPU does in blocks of 2 x 2 pixels, on either side of the outline. A UIStroke of
/// `stroke` device px is the same with the outline that much further out, less the letter itself. Measured (Roblox client 0.751
/// at device scales 1 and 1.5, SourceSans at TextSize 23 to 100 and 400): the opacity of whole lines to 0.004 to 0.02 rms; the 0.65
/// read 0.642 to 0.649 on three letters of 400; strokes of Thickness 1, 2, 3 and 6 reach 1.498, 2.999, 4.498 and 9.000 px at 1.5.
#[allow(clippy::too_many_arguments)]
fn field_letter(p: &Placement, field: Field, bitmap: &GlyphBitmap, stroke: f64, offset: [f64; 2], color: [f64; 3], alpha: f64, gradient: &Value, rect: [f64; 4], dpi: f64) -> Option<Quad> {
    let k = field.k;
    let pen = p.exact.unwrap_or_else(|| p.x + p.quarter.map_or(0.0, |quarter| quarter as f64 / 4.0)) + offset[0];
    let baseline = p.baseline + offset[1];
    // (its corners rounded as an anchor is: ui-world/billboard-text-aligned-large has one 0.0012 px below a half, drawn above it)
    let quad = field_quad(pen, baseline, bitmap, k, None);
    let [x0, y0, x1, y1] = if p.unsnapped { quad } else { quad.map(|at| line_top(at, dpi)) };
    let (w, h) = (bitmap.w as usize, bitmap.h as usize);
    if x1 <= x0 || y1 <= y0 || w == 0 || h == 0 {
        return None;
    }
    let skew = if p.italic { TEXT_ITALIC_SKEW } else { 0.0 };
    // The pixels that can show something: the ink, the stroke and a pixel for the ramp, from an even one on
    let spare = ((crate::glyphs::FIELD_PAD as f64 - 1.0) * k - stroke - 2.0).max(0.0);
    let even = |v: f64| (v / 2.0).floor() * 2.0;
    let (left, top) = (even(x0 + spare - skew * (y1 - baseline).max(0.0)), even(y0 + spare));
    // A ligature some letters of which are hidden ends at their share of its ink, 1 px wider on each side (`cut_ligature`)
    let ink = bitmap.w as f64 - 2.0 * crate::glyphs::FIELD_PAD as f64;
    let end = p.part.map_or(f64::INFINITY, |[visible, joined, _]| snap(pen + (bitmap.left as f64 + crate::glyphs::FIELD_PAD as f64) * k - 1.0 + (ink * k + 2.0) * visible / joined));
    let right = (x1 - spare + skew * (baseline - y0).max(0.0)).min(end);
    let (qw, qh) = ((right - left).ceil().max(0.0) as usize, (y1 - spare - top).ceil().max(0.0) as usize);
    if qw == 0 || qh == 0 {
        return None;
    }
    let texel = |i: usize, j: usize| bitmap.coverage[j.min(h - 1) * w + i.min(w - 1)] as i32;
    let (kx, ky) = ((x1 - x0) / w as f64, (y1 - y0) / h as f64);
    // (whole blocks, so the last pixel has its neighbour)
    let (gw, gh) = (qw + qw % 2, qh + qh % 2);
    let mut values = Vec::with_capacity(gw * gh);
    for j in 0..gh {
        let y = top + j as f64 + 0.5;
        let v = ((y - y0) / ky - 0.5).clamp(0.0, (h - 1) as f64);
        let (row, sv) = (v.floor() as usize, ((v - v.floor()) * 256.0 + 0.5) as i32);
        for i in 0..gw {
            let x = left + i as f64 + 0.5 - skew * (baseline - y);
            let u = ((x - x0) / kx - 0.5).clamp(0.0, (w - 1) as f64);
            let (column, su) = (u.floor() as usize, ((u - u.floor()) * 256.0 + 0.5) as i32);
            let texels = [texel(column, row), texel(column + 1, row), texel(column, row + 1), texel(column + 1, row + 1)];
            values.push(field_read(texels, su, sv));
        }
    }
    let further = stroke / k * 5.1 / 255.0;
    let mut coverage = Vec::with_capacity(qw * qh);
    for j in 0..qh {
        for i in 0..qw {
            let at = |i: usize, j: usize| values[j * gw + i];
            let v = at(i, j);
            // (one change for the block's four pixels, taken from its upper left one)
            let (column, row) = (i & !1, j & !1);
            let change = (at(column | 1, row) - at(column, row)).abs() + (at(column, row | 1) - at(column, row)).abs();
            let shown = |v: f64| {
                let t = if change > 0.0 { ((v - 0.5) / (1.3 * change) + 0.5).clamp(0.0, 1.0) } else { f64::from(v >= 0.5) };
                t * t * (3.0 - 2.0 * t)
            };
            let share = if stroke > 0.0 { shown(v + further) - shown(v) } else { shown(v) };
            coverage.push(snap(share * 255.0) as u8);
        }
    }
    let bounds = [left, top, left + qw as f64, top + qh as f64];
    Some(Quad {
        x: left,
        y: top,
        w: qw,
        h: qh,
        coverage: coverage.into(),
        bounds,
        scaled: false,
        skew: 0.0,
        pivot: 0.0,
        color,
        alpha,
        shade: gradient.is_object().then(|| super::gradients::gradient_mesh(gradient, rect, color, alpha, bounds)),
        // (a move by whole px may change which pixels share a block)
        margin: 0.0,
    })
}
/// A ligature with `visible` of the letters it joins shown, its pen at `pen`: the quad, 1 px wider than the glyph on each side, is
/// cut at that share of its width. The cut is the whole device pixel nearest to its place from the exact pen (`past` right of
/// `pen`), up from halfway, and the texture ends at the exact share, so the part is stretched a little. Measured (Studio 0.751,
/// 1.5x): 180 of 180 cuts of recording ui-text/text-visible-ligature-cuts (SourceSans' "ff" and Roboto's "ffi" at TextSize 14 to
/// 33; from the rounded pen 168), their columns to 0.3/255.
fn cut_ligature(bitmap: GlyphBitmap, [visible, joined, past]: [f64; 3], pen: f64) -> GlyphBitmap {
    let (w, h) = (bitmap.w as usize, bitmap.h as usize);
    let share = (w as f64 + 2.0) * visible / joined;
    let start = pen + f64::from(bitmap.left) - 1.0;
    let width = ((start + share + past + 0.5).floor() - start).max(1.0) as usize;
    let texel = |x: i64, y: usize| if x < 1 || x > w as i64 { 0.0 } else { f64::from(bitmap.coverage[y * w + x as usize - 1]) };
    let mut coverage = Vec::with_capacity(width * h);
    for y in 0..h {
        for x in 0..width {
            let u = (x as f64 + 0.5) * share / width as f64 - 0.5;
            let a = snap((u - u.floor()) * 256.0) / 256.0;
            coverage.push(snap(texel(u.floor() as i64, y) * (1.0 - a) + texel(u.floor() as i64 + 1, y) * a) as u8);
        }
    }
    GlyphBitmap { coverage: coverage.into(), w: width as u32, left: bitmap.left - 1, ..bitmap }
}
/// A glyph bitmap's quad at the placement's pen
fn placed_quad(
    p: &Placement,
    bitmap: GlyphBitmap,
    offset: [f64; 2],
    color: [f64; 3],
    alpha: f64,
    gradient: &Value,
    rect: [f64; 4],
    dpi: f64,
) -> Quad {
    let GlyphBitmap { coverage, w, h, left, top, slanted, .. } = bitmap;
    let x = p.x + left as f64 + offset[0];
    let y = p.baseline - top as f64 + offset[1];
    let w = w as usize;
    let h = h as usize;
    let s = p.scale;
    // Scaled quads (text.quadScale): corners rounded to whole px, except under a rotation, where Studio keeps
    // them unrounded (fixtures/text-probe-fracsize.luau RotPlain51 / RotFPlain37: 0 px > 2 unrounded, 1461-1676
    // rounded; a rotated "Mythic" label 2218 -> 0 px in the glyph quads). Rounded like frame edges (snap_device: up to
    // 1/960 logical px below k + 0.5 still lands on k + 1; button "Review & craft" "v" right edge 796.4994 ->
    // 797 at 1.5x, fixtures/text-probe-quadties.luau, notes/text.md Round 8)
    let mut margin = f64::INFINITY;
    let mut corner = |v: f64| {
        if p.unsnapped {
            return v;
        }
        let t = v * 256. + dpi * 4. / 15.;
        margin = margin.min(t - t.floor()).min(t.floor() + 1. - t);
        crate::render::geometry::snap_device(v, dpi)
    };
    let skew = if p.italic && !slanted { TEXT_ITALIC_SKEW } else { 0.0 };
    let bounds = if s == 1.0 {
        [x - 1.0, y - 1.0, x + w as f64 + 1.0, y + h as f64 + 1.0]
    } else {
        [
            corner(p.x + offset[0] + (left as f64 - 1.0) * s),
            corner(p.baseline + offset[1] - (top as f64 + 1.0) * s),
            corner(p.x + offset[0] + (left as f64 + w as f64 + 1.0) * s),
            corner(p.baseline + offset[1] + (h as f64 - top as f64 + 1.0) * s),
        ]
    };
    // Synthetic italic: the quad starts whole pixels further left the deeper it reaches below the baseline.
    // A scaled quad is skewed about the baseline before its corners are rounded: its left and right edges are
    // the rounded places of the skewed bottom corners, and the skew still pivots on the unrounded bottom edge
    // (fixtures/text-probe-synthscaled.luau, whole-pixel text: 16,808 -> 0 px; with whole lean on the rounded
    // box the descenders were up to 1 px narrower or wider and 0.02 px off).
    let mut pivot = 0.0;
    let (x, bounds) = if s != 1.0 && skew != 0.0 {
        let depth = (h as f64 - top as f64 + 1.0) * s;
        let lean = skew * depth;
        pivot = p.baseline + offset[1] + depth - bounds[3];
        let l = corner(p.x + offset[0] + (left as f64 - 1.0) * s - lean);
        let r = corner(p.x + offset[0] + (left as f64 + w as f64 + 1.0) * s - lean);
        (l, [l, bounds[1], r, bounds[3]])
    } else {
        // Rotated text leans by the exact skew (fixtures/text-probe-synth-rotated.luau, whole-pixel TextSize 36 and 30 at
        // -13 to 45 degrees: every glyph's centroid within 0.05 px of the client's, where the whole lean put them 0.2 to
        // 0.5 px off by their depth)
        let depth = bounds[3] - (p.baseline + offset[1]);
        let lean = if p.unsnapped { skew * depth } else { italic_lean(skew, depth, p.past, dpi) };
        (x - lean, [bounds[0] - lean, bounds[1], bounds[2] - lean, bounds[3]])
    };
    Quad {
        x,
        y,
        w,
        h,
        coverage,
        bounds,
        scaled: s != 1.0,
        skew,
        pivot,
        color,
        alpha,
        shade: if gradient.is_object() {
            Some(super::gradients::gradient_mesh(gradient, rect, color, alpha, bounds))
        } else {
            None
        },
        margin,
    }
}
fn rect_quad(
    bounds: [f64; 4],
    color: [f64; 3],
    alpha: f64,
    gradient: &Value,
    rect: [f64; 4],
) -> Result<Quad, TextError> {
    let w = (bounds[2] - bounds[0]).max(0.0) as usize;
    let h = (bounds[3] - bounds[1]).max(0.0) as usize;
    Ok(Quad {
        x: bounds[0],
        y: bounds[1],
        w,
        h,
        coverage: Pixels::of(w, h)?.filled(1, 255u8).into(),
        bounds,
        scaled: false,
        skew: 0.0,
        pivot: 0.0,
        color,
        alpha,
        shade: if gradient.is_object() {
            Some(super::gradients::gradient_mesh(gradient, rect, color, alpha, bounds))
        } else {
            None
        },
        margin: f64::INFINITY,
    })
}
fn run_paint(text: &Value, run: Option<&Value>) -> ([f64; 3], f64) {
    let c = color(&text["color"], [255.0; 3]);
    let a = alpha(text);
    if let Some(r) = run {
        (
            color(&r["color"], c),
            if r["transparency"].is_number() {
                byte((1.0 - n(r, "transparency", 0.0)) * (1.0 - n(text, "transparency", 0.0)))
            } else {
                a
            },
        )
    } else {
        (c, a)
    }
}
/// A rich text run's mark (highlight), underline or strikethrough
#[derive(Clone, Copy, PartialEq, Debug)]
enum Decoration {
    Mark,
    Underline,
    Strike,
}
/// A decoration's rect (device px, in the text's own space), the same with the line's exact thickness and end (a text
/// shadow's glow surrounds that one), its run and the device px a glyph-field texel of its run's text size spans
/// (field_glow's k)
struct DecorationRect {
    kind: Decoration,
    rect: [f64; 4],
    exact: [f64; 4],
    run: usize,
    k: f64,
}
/// An underline's or a strikethrough's thickness, a part of a px at most device scales: a GUI px for every 20 of the text's size,
/// begun ones too. An underline ends and a strikethrough starts on a whole px, and the other edge is rounded, halves down
/// the screen. Measured in Studio 0.751 on the sizes 8 to 100 at 1.25x and 1.75x (data/studio/text-lines.json); the size is
/// multiplied by the scale's float32 reciprocal, which makes 60 and 100 a little more at 1.75x, and their lines a GUI px
/// thicker (a division gives exactly 60 and 100, in float32 too).
fn line_thickness(size: f64, scale: f64) -> f64 {
    f64::from((size as f32 * (1.0 / scale as f32) / 20.0).ceil()) * scale
}
/// Every line's rich-text marks, underlines and strikethroughs, run by run (a mark before the run's lines):
/// quads_memo draws them (marks under the glyphs, the lines over them), field_glow glows around them
fn decorations(text: &Value, fonts: &Value, lines: &[Line], scale: f64) -> Vec<DecorationRect> {
    let mut out = Vec::new();
    for line in lines {
        for (index, segment) in line.runs.iter().enumerate() {
            let ri = num(&segment[0], 0.0) as usize;
            let run = &text["runs"][ri];
            let rx0 = num(&segment[1], 0.0);
            let rx1 = num(&segment[2], 0.0);
            if rx1 <= rx0 || run.is_null() {
                continue;
            }
            let p = line
                .placements
                .iter()
                .find(|p| p.run == Some(ri))
                .unwrap_or(&line.main);
            let font = &fonts[p.font as usize];
            // Text larger than the client rasterizes (100 px) keeps its own size here: a mark behind TextScaled text 180 px high is
            // 180 px high (Studio 0.751, r-object's world-text/fuzz-11)
            let size = font_size(font, p.line_ppem);
            let (face, face_ppem) = line_face(text, Some(ri), font, p.line_ppem);
            let top = line.baseline - ascent(face, face_ppem);
            let t = line_thickness(size, scale);
            let l = line.ox + rx0;
            let r = line.ox + rx1;
            let end = line.ox + line.ends.get(index).map_or(rx1, |end| num(end, rx1));
            let k = font_size(font, p.ppem) * p.scale / 56.0;
            let mut push = |kind, rect, exact| out.push(DecorationRect { kind, rect, exact, run: ri, k });
            if run["mark"].is_object() && alpha(&run["mark"]) > 0.0 {
                // (`height`: of a size whose letters are drawn a part of a px smaller, export.rs `export_runs`)
                let bottom = top + n(&run["mark"], "height", size);
                push(Decoration::Mark, [l, top, r, bottom], [l, top, r, bottom]);
            }
            if run["underline"].as_bool() == Some(true) {
                push(Decoration::Underline, [l, top + size - (t - 0.5).ceil().max(1.0), r, top + size], [l, top + size - t, end, top + size]);
            }
            if run["strike"].as_bool() == Some(true) {
                let y = top + (size / 2.0).ceil() + 1.0;
                push(Decoration::Strike, [l, y, r, y + (t + 0.5).floor().max(1.0)], [l, y, end, y + t]);
            }
        }
    }
    out
}
/// Moves a text shadow's letters by its Offset, `[dx, dy]` device px, at the device scale `scale`. Measured in Studio 0.751 at
/// 1x, 1.5x and 3x (recording ui-draw/text-shadow-offsets: sixteenths of a px on both axes, both ways): a letter's exact pen and
/// the whole Offset are added up before the pen is rounded, so the letters of a word can step at different Offsets. The pen is
/// rounded as every edge is, snap_device (ui-draw/text-shadow-ties-1x, -15x and -3x: Offsets 1/4096 px apart). A glow's letters
/// (`glowing`) keep the fraction: the edges of its quads are what is rounded (field_quad), each by itself.
fn move_letters(placed: &mut [Placement], [dx, dy]: [f64; 2], scale: f64, glowing: bool) {
    let device = |edge| super::geometry::snap_device(edge, scale);
    for p in placed {
        let pen = p.exact.unwrap_or_else(|| p.x + p.quarter.map_or(0.0, |quarter| quarter as f64 / 4.0));
        let step = device(pen + dx) - snap(pen);
        p.x += step;
        p.past += dx - step;
        if let Some([_, _, past]) = &mut p.part {
            *past += dx - step;
        }
        p.exact = Some(pen + dx);
        p.baseline += if glowing || p.field.is_some() { dy } else { device(dy) };
    }
}
/// Moves a text shadow's underlines and strikethroughs by its Offset: each edge is rounded where it comes to lie (recording
/// ui-draw/text-shadow-offsets-2)
fn move_lines(lines: &mut [DecorationRect], [dx, dy]: [f64; 2], scale: f64) {
    for line in lines {
        for (i, by) in [dx, dy, dx, dy].into_iter().enumerate() {
            line.rect[i] += super::geometry::snap_device(line.exact[i] + by, scale) - snap(line.exact[i]);
            line.exact[i] += by;
        }
    }
}
fn quads(
    node: &Value,
    fonts: &Value,
    assets: &AssetStore,
    scale: f64,
) -> Result<Vec<Quad>, TextError> {
    quads_memo(node, fonts, assets, scale, None)
}
fn quads_memo(
    node: &Value,
    fonts: &Value,
    assets: &AssetStore,
    scale: f64,
    mut memo: Option<&mut GlyphMemo>,
) -> Result<Vec<Quad>, TextError> {
    let text = &node["text"];
    let (mut placements, lines) = placements(text, fonts, node["matrix"].is_array(), scale);
    // (a text shadow's Offset: text_shadow)
    let shift = text["shift"].is_array().then(|| [num(&text["shift"][0], 0.0), num(&text["shift"][1], 0.0)]);
    if let Some(shift) = shift {
        move_letters(&mut placements, shift, scale, false);
    }
    let gradient = &node["gradient"];
    let rect =
        std::array::from_fn(|i| ((num(&node["rect"][i], 0.0) as f32) * (scale as f32)) as f64);
    let mut marks = Vec::new();
    let mut decor = Vec::new();
    let mut rules = decorations(text, fonts, &lines, scale);
    if let Some(shift) = shift {
        move_lines(&mut rules, shift, scale);
    }
    for d in rules {
        let run = &text["runs"][d.run];
        if d.kind == Decoration::Mark {
            marks.push(rect_quad(d.rect, color(&run["mark"]["color"], [0.0; 3]), alpha(&run["mark"]), gradient, rect)?);
            continue;
        }
        let (c, a) = run_paint(text, Some(run));
        if a > 0.0 {
            decor.push(rect_quad(d.rect, c, a, gradient, rect)?);
        }
    }
    let mut out = marks;
    for draw in glyph_draws(node, &placements, scale, false) {
        glyph_quad(&draw, rect, assets, scale, memo.as_deref_mut(), &mut out)?;
    }
    out.extend(decor);
    Ok(out)
}

/// A quad's coverage at pixel (i, j) of its cover box: the bitmap itself, or (scaled / skewed) the padded
/// bitmap resampled over the box of `width` x `height` (bilinear, 8-bit weights; text-probe-uiscale Rich885 99.2%)
fn coverage_at(q: &Quad, i: usize, j: usize, width: usize, height: usize) -> f64 {
    if !q.resampled() {
        return q.coverage[j * q.w + i] as f64;
    }
    let texel = |x: i64, y: i64| {
        if x < 1 || y < 1 || x > q.w as i64 || y > q.h as i64 {
            0.0
        } else {
            q.coverage[(y as usize - 1) * q.w + x as usize - 1] as f64
        }
    };
    let shift = q.skew * (height as f64 - (j as f64 + 0.5) + q.pivot);
    let u = (i as f64 + 0.5 - shift) * ((q.w + 2) as f64 / width as f64) - 0.5;
    let v = (j as f64 + 0.5) * ((q.h + 2) as f64 / height as f64) - 0.5;
    let x = u.floor() as i64;
    let y = v.floor() as i64;
    let a = snap((u - x as f64) * 256.0) / 256.0;
    let b = snap((v - y as f64) * 256.0) / 256.0;
    (texel(x, y) * (1.0 - a) + texel(x + 1, y) * a) * (1.0 - b)
        + (texel(x, y + 1) * (1.0 - a) + texel(x + 1, y + 1) * a) * b
}
fn image(
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    width: usize,
    height: usize,
    rgba: Vec<u8>,
    opacity: f64,
) -> TextQuad {
    TextQuad {
        x,
        y,
        w,
        h,
        width: width as u32,
        height: height as u32,
        rgba: rgba.into(),
        opacity,
        translation_only: false,
        selection_mode: 0,
        selection_rects: Vec::new(),
        shear: None,
        straight: false,
    }
}
fn composite(quads: &[Quad]) -> Result<Vec<TextQuad>, TextError> {
    let Some(layout) = composite_layout(quads)? else {
        return Ok(Vec::new());
    };
    Ok(vec![layer_quad(layout, composite_pixels(quads, layout).into())])
}
/// composite()'s layer box: the quads' covers' union; None when empty
fn composite_layout(quads: &[Quad]) -> Result<Option<TextLayout>, TextError> {
    if quads.is_empty() {
        return Ok(None);
    }
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for q in quads {
        let cover = q.cover();
        bounds[0] = bounds[0].min(cover[0]);
        bounds[1] = bounds[1].min(cover[1]);
        bounds[2] = bounds[2].max(cover[2]);
        bounds[3] = bounds[3].max(cover[3]);
    }
    let [x, y, r, b] = bounds;
    let w = (r - x) as usize;
    let h = (b - y) as usize;
    if w == 0 || h == 0 {
        return Ok(None);
    }
    let pixels = Pixels::of(w, h)?;
    Ok(Some(TextLayout {
        x,
        y,
        w: r - x,
        h: b - y,
        width: w as u32,
        height: h as u32,
        pixels,
    }))
}
/// composite()'s straight pixels over `layout` (composite_layout).
/// The quads blend in order into a double-precision layer, straight alpha per quad (colour c A / 255 +
/// layer (1 - A / 255), alpha A + layer alpha (1 - A / 255)); the layer is stored straight, alpha round(La) and
/// colour round(Lc x 255 / La), and drawn with Studio's text blend, round((c A + D (255 - A)) / 255)
/// (TextQuad::straight): a glyph's pixel then holds its colour and its A exactly, as the client draws it. Measured
/// (sim client 0.747, 1.5x, u08 italic probes: synthetic italic, upright, 245 on (28, 30, 44) and (90, 200, 130) on
/// (180, 60, 40), A from the same glyphs white on black): that blend fits 100 % of single-glyph pixels, a
/// premultiplied layer 38 to 58 %. Where glyphs overlap the client blends them one after the other in 8 bits; one
/// layer stays within a level of that (285 of 285 overlap pixels).
fn composite_pixels(quads: &[Quad], layout: TextLayout) -> Vec<u8> {
    let layer = composite_layer(quads, layout);
    let mut rgba = layout.pixels.filled(4, 0u8);
    for k in (0..rgba.len()).step_by(4) {
        let a = snap(layer[k + 3]).clamp(0.0, 255.0);
        rgba[k + 3] = a as u8;
        if a > 0.0 {
            for c in 0..3 {
                rgba[k + c] = snap(layer[k + c] * 255.0 / layer[k + 3]).clamp(0.0, 255.0) as u8;
            }
        }
    }
    rgba
}
/// composite_pixels()'s double-precision layer over `layout`: premultiplied colour and alpha (0..255) per pixel
fn composite_layer(quads: &[Quad], layout: TextLayout) -> Vec<f64> {
    let (x, y) = (layout.x, layout.y);
    let (w, h) = (layout.width as usize, layout.height as usize);
    let mut layer = layout.pixels.filled(4, 0.0);
    for q in quads {
        let box_w = (q.bounds[2] - q.bounds[0]) as usize;
        let (qx, qy, qw, qh) = if q.resampled() {
            let cover = q.cover();
            (
                cover[0],
                cover[1],
                (cover[2] - cover[0]) as usize,
                (cover[3] - cover[1]) as usize,
            )
        } else {
            (q.x, q.y, q.w, q.h)
        };
        for j in 0..qh {
            for i in 0..qw {
                let c = coverage_at(q, i, j, box_w, qh);
                if c <= 0.0 {
                    continue;
                }
                let sx = (qx + i as f64 - x) as usize;
                let sy = (qy + j as f64 - y) as usize;
                if sx >= w || sy >= h {
                    continue;
                }
                let p = shading(q, qx + i as f64 + 0.5, qy + j as f64 + 0.5, c);
                let k = (sy * w + sx) * 4;
                let a = p[3] / 255.0;
                for channel in 0..3 {
                    layer[k + channel] = p[channel] * a + layer[k + channel] * (1.0 - a);
                }
                layer[k + 3] = p[3] + layer[k + 3] * (1.0 - a);
            }
        }
    }
    layer
}
/// A gradient quad under the node's rotation `m` (device <- node-local device px),
/// shaded per device pixel: the padded bitmap sampled bilinearly (8-bit weights) where the pixel centre maps into the
/// quad, and the vertex colour and alpha interpolated there. Baking the colour per texel and resampling the image
/// mixed neighbouring texels' colours by their coverage (a rotated "Mythic" label: 39 px off by 3-4 levels, notes/text.md
/// Round 8). A translation-only layer: x, y are device px minus m's translation.
fn rotated_shaded(q: &Quad, m: [f64; 6]) -> Result<Option<TextQuad>, TextError> {
    let [bl, bt, br, bb] = q.bounds;
    let (bw, bh) = (br - bl, bb - bt);
    if q.shade.is_none() || !(bw > 0.0 && bh > 0.0) {
        return Ok(None);
    }
    let cover = q.cover();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for [px, py] in [[cover[0], cover[1]], [cover[2], cover[1]], [cover[0], cover[3]], [cover[2], cover[3]]] {
        let dx = m[0] * px + m[2] * py + m[4];
        let dy = m[1] * px + m[3] * py + m[5];
        x0 = x0.min(dx);
        y0 = y0.min(dy);
        x1 = x1.max(dx);
        y1 = y1.max(dy);
    }
    let (x0, y0) = (x0.floor(), y0.floor());
    let (w, h) = (x1.ceil() - x0, y1.ceil() - y0);
    if !(w > 0.0 && h > 0.0) {
        return Ok(None);
    }
    let det = m[0] * m[3] - m[1] * m[2];
    if det == 0.0 {
        return Ok(None);
    }
    let (ia, ib, ic, id) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    let ie = -(ia * m[4] + ic * m[5]);
    let jf = -(ib * m[4] + id * m[5]);
    let texel = |x: i64, y: i64| {
        if x < 1 || y < 1 || x > q.w as i64 || y > q.h as i64 {
            0.0
        } else {
            q.coverage[(y as usize - 1) * q.w + x as usize - 1] as f64
        }
    };
    let su = (q.w + 2) as f64 / bw;
    let sv = (q.h + 2) as f64 / bh;
    let (width, height) = (w as usize, h as usize);
    let mut rgba = Pixels::of(width, height)?.filled(4, 0u8);
    let mut any = false;
    for j in 0..height {
        for i in 0..width {
            let px = x0 + i as f64 + 0.5;
            let py = y0 + j as f64 + 0.5;
            let x = ia * px + ic * py + ie;
            let y = ib * px + id * py + jf;
            let by = y - bt;
            let bx = x - bl - q.skew * (bh - by + q.pivot);
            if by < 0.0 || by >= bh || bx < 0.0 || bx >= bw {
                continue;
            }
            let u = bx * su - 0.5;
            let v = by * sv - 0.5;
            let (tx, ty) = (u.floor(), v.floor());
            let wa = snap((u - tx) * 256.0) / 256.0;
            let wb = snap((v - ty) * 256.0) / 256.0;
            let (tx, ty) = (tx as i64, ty as i64);
            let c = (texel(tx, ty) * (1.0 - wa) + texel(tx + 1, ty) * wa) * (1.0 - wb)
                + (texel(tx, ty + 1) * (1.0 - wa) + texel(tx + 1, ty + 1) * wa) * wb;
            if c <= 0.0 {
                continue;
            }
            let p = shading(q, x, y, c);
            if p[3] <= 0.0 {
                continue;
            }
            let k = (j * width + i) * 4;
            rgba[k + 3] = p[3] as u8;
            for e in 0..3 {
                rgba[k + e] = premul(p[e], p[3]);
            }
            any = true;
        }
    }
    if !any {
        return Ok(None);
    }
    let mut out = image(x0 - m[4], y0 - m[5], w, h, width, height, rgba, 1.0);
    out.translation_only = true;
    Ok(Some(out))
}
/// Rotated text's quads as images drawn under the node's transform; gradient quads become device-space
/// layers shaded per pixel under the node's device matrix `m` (rotated_shaded).
fn rotated(quads: &[Quad], m: [f64; 6]) -> Result<Vec<TextQuad>, TextError> {
    quads
        .iter()
        .filter(|q| q.w > 0 && q.h > 0)
        .filter_map(|q| {
            if q.shade.is_some() {
                return rotated_shaded(q, m).transpose();
            }
            let width = q.w + 2;
            let height = q.h + 2;
            let mut rgba = match Pixels::of(width, height) {
                Ok(pixels) => pixels.filled(4, 0u8),
                Err(error) => return Some(Err(error)),
            };
            for j in 0..q.h {
                for i in 0..q.w {
                    let coverage = q.coverage[j * q.w + i];
                    let k = ((j + 1) * width + i + 1) * 4;
                    rgba[k + 3] = coverage;
                    for c in 0..3 {
                        rgba[k + c] = premul(q.color[c], coverage as f64);
                    }
                }
            }
            let [x, y, r, b] = if q.scaled {
                q.bounds
            } else {
                [
                    q.x - 1.0,
                    q.y - 1.0,
                    q.x + q.w as f64 + 1.0,
                    q.y + q.h as f64 + 1.0,
                ]
            };
            let mut quad = image(
                x,
                y,
                r - x,
                b - y,
                width,
                height,
                rgba,
                q.alpha / 255.0,
            );
            // Synthetic italic under a rotation: the upright bitmap drawn under the skew and the rotation, resampled
            // once. Measured (sim client 0.747, 1.5x, fixtures/text-probe-synth-rotated.luau at -13 to 45 degrees):
            // the client's stems lean as the skew says (an "I" at -13 degrees within 0.3 degrees of upright on the
            // screen) and stay as sharp as a rotated upright glyph, where resampling the skewed coverage again
            // widened every glyph until neighbours touched (49,594 px)
            if q.skew != 0.0 {
                quad.shear = Some([q.skew, q.bounds[3] + q.pivot]);
            }
            Some(Ok(quad))
        })
        .collect()
}
/// A text quad's layer in a resampled CanvasGroup texture: straight RGBA over texels [x, x + w) x [y, y + h).
pub struct TextureTextLayer {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// An unrotated text node's glyph quads (or a turned group's child under the identity, at the rotated rule's pens)
/// drawn straight into a resampled CanvasGroup
/// texture (`l`, `t`: the group's device origin, `n`: texture size, `s`: texels per device px), one layer per quad
/// in draw order: the quad's screen box scaled into the texture covers the texels whose centre is inside, and the
/// padded glyph bitmap is sampled once, bilinearly with 8-bit weights, at the texel centre mapped back over the box
/// (the gradient evaluated there). Measured: a list's hint "Select an emote to play..." (16 px glyphs at quad
/// scale 1.03125 in a 244 -> 245 texel group) 174 -> 0 px > 2, fixtures/text-probe-grouptext.luau (notes/text.md
/// Round 8). `clip`: the node's text clip in device px. None: the node needs the screen path (selection, caret,
/// border strokes).
pub fn texture_text_layers(
    node: &Value,
    fonts: &Value,
    assets: &AssetStore,
    scale: f64,
    origin: [f64; 2],
    n: [u32; 2],
    s: [f64; 2],
    clip: Option<[f64; 4]>,
) -> Result<Option<Vec<TextureTextLayer>>, TextError> {
    let turned = node["matrix"]
        .as_array()
        .is_some_and(|m| m.iter().zip([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]).any(|(v, i)| v.as_f64() != Some(i)));
    if turned
        || node["selection"].is_object()
        || node["caret"].is_object()
        || arr(&node["strokes"]).iter().any(|st| st["mode"].as_str() != Some("Contextual"))
    {
        return Ok(None);
    }
    let [l, t] = origin;
    let [sx, sy] = s;
    let [cx0, cy0, cx1, cy1] = clip.unwrap_or([f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY]);
    let texel_x = |e: f64| ((e - l) * sx - 0.5).ceil();
    let texel_y = |e: f64| ((e - t) * sy - 0.5).ceil();
    let mut out = Vec::new();
    for q in quads(node, fonts, assets, scale)? {
        let [bl, bt, br, bb] = q.bounds;
        let (bw, bh) = (br - bl, bb - bt);
        if !(bw > 0.0 && bh > 0.0) || q.w == 0 || q.h == 0 {
            continue;
        }
        let cover = q.cover();
        let x0 = texel_x(cover[0].max(cx0)).max(0.0);
        let x1 = texel_x(cover[2].min(cx1)).min(n[0] as f64);
        let y0 = texel_y(cover[1].max(cy0)).max(0.0);
        let y1 = texel_y(cover[3].min(cy1)).min(n[1] as f64);
        if x1 <= x0 || y1 <= y0 {
            continue;
        }
        let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
        // Decoration rects fill their box; glyph bitmaps carry a transparent 1 px border
        let pad: i64 = if !q.scaled && q.bounds[0] == q.x && q.bounds[1] == q.y { 0 } else { 1 };
        let texel = |x: i64, y: i64| {
            if x < pad || y < pad || x >= q.w as i64 + pad || y >= q.h as i64 + pad {
                0.0
            } else {
                q.coverage[(y - pad) as usize * q.w + (x - pad) as usize] as f64
            }
        };
        let su = (q.w as f64 + 2.0 * pad as f64) / bw;
        let sv = (q.h as f64 + 2.0 * pad as f64) / bh;
        let mut rgba = Pixels::of(w, h)?.filled(4, 0u8);
        let mut any = false;
        for j in 0..h {
            let y = t + (y0 + j as f64 + 0.5) / sy;
            let by = y - bt;
            let v = by * sv - 0.5;
            let ty = v.floor();
            let wb = snap((v - ty) * 256.0) / 256.0;
            let shift = q.skew * (bh - by + q.pivot);
            for i in 0..w {
                let x = l + (x0 + i as f64 + 0.5) / sx;
                let bx = x - bl - shift;
                if by < 0.0 || by >= bh || bx < 0.0 || bx >= bw {
                    continue;
                }
                let u = bx * su - 0.5;
                let tx = u.floor();
                let wa = snap((u - tx) * 256.0) / 256.0;
                let (tx, tyi) = (tx as i64, ty as i64);
                let c = (texel(tx, tyi) * (1.0 - wa) + texel(tx + 1, tyi) * wa) * (1.0 - wb)
                    + (texel(tx, tyi + 1) * (1.0 - wa) + texel(tx + 1, tyi + 1) * wa) * wb;
                if c <= 0.0 {
                    continue;
                }
                let p = shading(&q, x, y, c);
                if p[3] <= 0.0 {
                    continue;
                }
                let k = (j * w + i) * 4;
                rgba[k] = p[0] as u8;
                rgba[k + 1] = p[1] as u8;
                rgba[k + 2] = p[2] as u8;
                rgba[k + 3] = p[3] as u8;
                any = true;
            }
        }
        if any {
            out.push(TextureTextLayer { x: x0 as u32, y: y0 as u32, w: w as u32, h: h as u32, rgba });
        }
    }
    Ok(Some(out))
}

fn solid(bounds: [f64; 4], c: [u8; 4]) -> Option<TextQuad> {
    let [x, y, r, b] = bounds;
    let w = (r - x).max(0.0) as usize;
    let h = (b - y).max(0.0) as usize;
    if w == 0 || h == 0 {
        return None;
    }
    let rgba = c.repeat(w * h);
    let mut quad = image(x, y, r - x, b - y, w, h, rgba, 1.0);
    quad.translation_only = true;
    Some(quad)
}
fn snapped_rect(v: &Value) -> [f64; 4] {
    let x = num(&v[0], 0.0);
    let y = num(&v[1], 0.0);
    [
        snap(x),
        snap(y),
        snap(x + num(&v[2], 0.0)),
        snap(y + num(&v[3], 0.0)),
    ]
}

/// Composited text layers kept for reuse, on two levels:
/// - by the exact description of their quads (what composite() reads), so a text node prepared again
///   (re-exported, or equal to another) reuses its layer instead of blending it again. Quads whose
///   positions and boxes are all whole device px and that have no gradient blend the same wherever they
///   are (composite() reads only integer offsets from the layer origin, and shading() then ignores the
///   position): those are keyed relative to the layer origin. Any other layer is keyed absolutely.
/// - by the node's text itself with its line pens relative to the first line's (node_key), for text
///   laid out on whole px without gradients, whose quads then only translate with the pens (scaled
///   quads' corners too, unless one sat on a snapping boundary): a moved label (a scrolled row) skips
///   building its quads too. A node entry made while its layer was not drawn (clipped out) keeps the
///   quads, and is composited when it is drawn.
/// Keys are compared in full, never by hash only. Layers missing from both are composited with the
/// frame's other deferred rasters (TextPlan::Composite) and stored once done (store()). Glyph bitmaps
/// are looked up once per atlas state (GlyphMemo).
#[derive(Default)]
pub struct TextLayerCache {
    layers: rustc_hash::FxHashMap<u64, Vec<LayerEntry>>,
    nodes: rustc_hash::FxHashMap<u64, Vec<NodeEntry>>,
    glyphs: GlyphMemo,
    /// The fonts, text revision and glyph arrivals (AssetStore::text_revision, glyph_arrivals) node entries and glyph
    /// bitmaps were made under
    inputs: Option<(Value, u64, u64)>,
    bytes: usize,
    clock: u64,
    serial: u64,
    pub hits: u64,
    /// Node entries found (by node_key or by the exact key)
    pub node_hits: u64,
    /// Of node_hits, found by the exact key
    pub exact_hits: u64,
    pub misses: u64,
}
/// A composited layer's placement: device box (x, y, w, h) and pixel size
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextLayout {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub width: u32,
    pub height: u32,
    /// width x height, checked (Pixels)
    pub pixels: Pixels,
}
struct LayerEntry {
    key: Vec<u64>,
    /// The layout relative to the quads' least cover corner (absolute for absolute keys)
    layout: TextLayout,
    rgba: Arc<[u8]>,
    used: u64,
}
enum NodeLayer {
    /// The text draws nothing
    Empty,
    Pixels(TextLayout, Arc<[u8]>),
    /// Not composited yet
    Quads(TextLayout, TextPixels),
}
struct NodeEntry {
    serial: u64,
    scale_bits: u64,
    text: Value,
    strokes: Value,
    /// An exact entry's other inputs (the node's gradient and rect); None for an entry keyed by node_key
    exact: Option<Box<ExactInputs>>,
    /// The first line's pen (x, top) the entry was made at ([0, 0] for exact entries: their layouts are absolute)
    anchor: [f64; 2],
    /// Layouts relative to the anchor
    layer: NodeLayer,
    used: u64,
}
struct PendingNode {
    hash: u64,
    scale_bits: u64,
    anchor: [f64; 2],
    text: Value,
    strokes: Value,
    exact: Option<Box<ExactInputs>>,
}
/// What quads_memo reads of a node besides its text and strokes (an exact entry compares these too)
struct ExactInputs {
    gradient: Value,
    rect: Value,
}
/// A layer's quads and the layout they composite over (as placed where they were built: composite()
/// reads positions relative to the layout only)
#[derive(Clone)]
pub struct TextPixels {
    quads: Arc<Vec<Quad>>,
    layout: TextLayout,
}
impl TextPixels {
    /// composite()'s pixels, for the deferred raster queue
    pub fn job(&self) -> Box<dyn FnOnce() -> Vec<u8> + Send> {
        let (quads, layout) = (self.quads.clone(), self.layout);
        Box::new(move || composite_pixels(&quads, layout))
    }
}
/// Where a deferred composite's pixels go once rasterized (store()) or when it is not drawn (defer())
pub struct TextStore {
    /// Layer key: hash, key, least cover corner (computed from the quads when first needed)
    layer: Option<(u64, Vec<u64>, [f64; 2])>,
    /// A node entry to make: hash, scale, anchor, text, strokes
    node: Option<PendingNode>,
    /// A node entry to complete: hash, serial
    existing: Option<(u64, u64)>,
    /// The layer's layout where it is drawn this time
    layout: TextLayout,
}
pub enum TextPlan {
    /// Ready layers (cache hits, or text drawn as prep_text draws it)
    Layers(Vec<TextQuad>),
    /// One layer to composite: its placement now, its pixels from `pixels`
    Composite {
        layout: TextLayout,
        pixels: TextPixels,
        store: TextStore,
    },
}
const TEXT_CACHE_BYTES: usize = 64 << 20;
/// A composite text layer (composite_pixels: straight bytes) over `layout`
pub(crate) fn layer_quad(layout: TextLayout, rgba: Arc<[u8]>) -> TextQuad {
    TextQuad {
        x: layout.x,
        y: layout.y,
        w: layout.w,
        h: layout.h,
        width: layout.width,
        height: layout.height,
        rgba,
        opacity: 1.0,
        translation_only: false,
        selection_mode: 0,
        selection_rects: Vec::new(),
        shear: None,
        straight: true,
    }
}
fn moved(layout: TextLayout, by: [f64; 2]) -> TextLayout {
    TextLayout {
        x: layout.x + by[0],
        y: layout.y + by[1],
        ..layout
    }
}

/// A line's pen as placements() computes it for unrotated text: x = px (or snap(x)), top snapped by `line_top`
fn line_pen(line: &Value, scale: f64) -> [f64; 2] {
    [n(line, "px", snap(n(line, "x", 0.0))), line_top(n(line, "top", 0.0), scale)]
}

/// The whole device pixel an unrotated line's top (device px at device scale `scale`) lands on: rounded as an alignment
/// anchor is (engine/text/layout.rs `snap_anchor`), up from 0.001 GUI px below k + 0.5, the sum and its scaling in float32.
/// Measured (sim client 0.747, U09's line-top probe: 480 labels whose top lies 0.00090 .. 0.00113 GUI px below a half
/// device px at 1x, 1.5x, 2x and 3x, Top / Center / Bottom; every label): a frame edge's margin (render/geometry.rs
/// snap_device, 4/15/256 = 0.00104 GUI px) moved the tops 0.00102 .. 0.00104 GUI px below up, where the client keeps them.
pub(crate) fn line_top(top: f64, scale: f64) -> f64 {
    crate::engine::text::layout::snap_anchor(top, scale)
}
fn hash_value(value: &Value, hasher: &mut rustc_hash::FxHasher) {
    use std::hash::{Hash, Hasher};
    match value {
        Value::Null => hasher.write_u8(0),
        Value::Bool(b) => {
            hasher.write_u8(1);
            b.hash(hasher);
        }
        Value::Number(number) => {
            hasher.write_u8(2);
            hasher.write_u64(number.as_f64().map_or(0, f64::to_bits));
        }
        Value::String(s) => {
            hasher.write_u8(3);
            s.hash(hasher);
        }
        Value::Array(items) => {
            hasher.write_u8(4);
            hasher.write_usize(items.len());
            for item in items {
                hash_value(item, hasher);
            }
        }
        Value::Object(map) => {
            hasher.write_u8(5);
            hasher.write_usize(map.len());
            for (key, item) in map {
                key.hash(hasher);
                hash_value(item, hasher);
            }
        }
    }
}
/// Keys of a text object / line whose values move with the text (compared as relative pens instead)
fn moving_text_key(key: &str) -> bool {
    key == "content" || key == "lines"
}
fn moving_line_key(key: &str) -> bool {
    matches!(key, "x" | "px" | "ux" | "top")
}
/// The node-level key: hash and anchor (the first pen's whole px), for text whose quads only translate with its pens
/// (unrotated, no gradient on the node or its strokes, no selection or caret, pens on a 1/256 px grid; entries are
/// only made when the quads also came out on whole px, away from snapping boundaries); None otherwise
fn node_key(node: &Value, scale: f64) -> Option<(u64, [f64; 2])> {
    use std::hash::Hasher;
    let text = &node["text"];
    if node["matrix"].is_array()
        || node["gradient"].is_object()
        || !arr(&node["selection"]["rects"]).is_empty()
        || node["caret"]["visible"].as_bool() == Some(true)
        || arr(&node["strokes"]).iter().any(|s| s["gradient"].is_object())
        || !text.is_object()
    {
        return None;
    }
    let lines = arr(&text["lines"]);
    // A pen on a 1/256 px grid (quarter px pens) is keyed by its place relative to the first pen's whole px: two texts
    // whose pens differ by whole px lay out the same quads moved by those px (every sum exact on that grid).
    // R_INTERFACE_TEXT_PEN_PHASE=0: whole px pens only.
    let phased = pen_phase_enabled();
    let first = line_pen(lines.first()?, scale);
    let anchor = if phased { first.map(f64::floor) } else { first };
    let whole = |v: f64| if phased { (v * 256.0).fract() == 0.0 && v.abs() < 1e9 } else { v.fract() == 0.0 && v.abs() < 1e9 };
    let mut hasher = rustc_hash::FxHasher::default();
    hasher.write_u64(scale.to_bits());
    hash_value(&node["strokes"], &mut hasher);
    for (key, value) in text.as_object()? {
        if !moving_text_key(key) {
            std::hash::Hash::hash(key, &mut hasher);
            hash_value(value, &mut hasher);
        }
    }
    hasher.write_usize(lines.len());
    for line in lines {
        let pen = line_pen(line, scale);
        if !pen.iter().all(|v| whole(*v)) {
            return None;
        }
        hasher.write_u64((pen[0] - anchor[0]).to_bits());
        hasher.write_u64((pen[1] - anchor[1]).to_bits());
        for (key, value) in line.as_object()? {
            if !moving_line_key(key) {
                std::hash::Hash::hash(key, &mut hasher);
                hash_value(value, &mut hasher);
            }
        }
    }
    Some((hasher.finish(), anchor))
}
fn pen_phase_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_TEXT_PEN_PHASE").as_deref() != Ok("0"))
}
/// Whether two objects are equal apart from their `moving` keys
fn same_fixed(a: &Value, b: &Value, moving: fn(&str) -> bool) -> bool {
    let (Some(a), Some(b)) = (a.as_object(), b.as_object()) else {
        return false;
    };
    let mut a = a.iter().filter(|(key, _)| !moving(key));
    let mut b = b.iter().filter(|(key, _)| !moving(key));
    loop {
        match (a.next(), b.next()) {
            (None, None) => return true,
            (Some((ka, va)), Some((kb, vb))) if ka == kb && va == vb => {}
            _ => return false,
        }
    }
}
/// Whether two texts lay out the same quads up to the translation between their anchors
fn same_text(a: &Value, a_anchor: [f64; 2], b: &Value, b_anchor: [f64; 2], scale: f64) -> bool {
    if !same_fixed(a, b, moving_text_key) {
        return false;
    }
    let (a_lines, b_lines) = (arr(&a["lines"]), arr(&b["lines"]));
    a_lines.len() == b_lines.len()
        && a_lines.iter().zip(b_lines).all(|(x, y)| {
            let (px, py) = (line_pen(x, scale), line_pen(y, scale));
            px[0] - a_anchor[0] == py[0] - b_anchor[0]
                && px[1] - a_anchor[1] == py[1] - b_anchor[1]
                && same_fixed(x, y, moving_line_key)
        })
}
/// The exact node key: a hash of everything quads_memo reads of an unrotated node (its text, strokes, gradient and
/// rect) with the device scale. The fonts and glyph atlases it also reads are the frame's, and node entries are
/// dropped when they change (begin_frame). An entry under this key holds the node's layer as laid out, absolutely:
/// a text that keeps all of these (a still label, a gradient text) is a lookup, wherever its pens or quads lie.
fn exact_key(node: &Value, scale: f64) -> u64 {
    use std::hash::Hasher;
    let mut hasher = rustc_hash::FxHasher::default();
    hasher.write_u64(0x6578_6163_745f_6b65);
    hasher.write_u64(scale.to_bits());
    for key in ["text", "strokes", "gradient", "rect"] {
        hash_value(&node[key], &mut hasher);
    }
    hasher.finish()
}
/// Whether two values are equal with numbers compared by their bits (as exact_key hashes them: -0 and 0 differ)
fn same_bits(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x == y && x.as_f64().map(f64::to_bits) == y.as_f64().map(f64::to_bits),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_bits(x, y)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|((kx, vx), (ky, vy))| kx == ky && same_bits(vx, vy))
        }
        _ => a == b,
    }
}
/// How the text cache's inputs changed for a frame (TextLayerCache::inputs_changed)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TextInputs {
    Same,
    /// Glyphs arrived (AssetStore::glyph_arrivals), nothing else changed
    Arrived,
    /// Fonts, glyph bindings or pages changed
    Full,
}
/// Glyph arrivals keep text cache entries (`R_INTERFACE_TEXT_GLYPH_ARRIVALS=0`: they drop them)
fn glyph_arrivals_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_TEXT_GLYPH_ARRIVALS").as_deref() != Ok("0"))
}
/// The text cache follows AssetStore::text_revision, not every asset change (`R_INTERFACE_TEXT_GLYPH_REVISION=0`: every)
pub(crate) fn glyph_revision_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_TEXT_GLYPH_REVISION").as_deref() != Ok("0"))
}
fn exact_memo_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("R_INTERFACE_TEXT_EXACT_MEMO").as_deref() != Ok("0"))
}
/// The plan a node entry gives at `anchor` (a hit)
fn entry_plan(entry: &NodeEntry, hash: u64, anchor: [f64; 2]) -> TextPlan {
    match &entry.layer {
        NodeLayer::Empty => TextPlan::Layers(Vec::new()),
        NodeLayer::Pixels(layout, rgba) => TextPlan::Layers(vec![layer_quad(moved(*layout, anchor), rgba.clone())]),
        NodeLayer::Quads(layout, pixels) => {
            let layout = moved(*layout, anchor);
            TextPlan::Composite {
                layout,
                pixels: pixels.clone(),
                store: TextStore {
                    layer: None,
                    node: None,
                    existing: Some((hash, entry.serial)),
                    layout,
                },
            }
        }
    }
}
/// The quads' description for the layer key, relative to their least cover corner when they blend the
/// same anywhere; with that corner and whether the key is relative
fn quads_key(quads: &[Quad]) -> (u64, Vec<u64>, [f64; 2], bool) {
    use std::hash::Hasher;
    let mut origin = [f64::INFINITY; 2];
    for q in quads {
        let cover = q.cover();
        origin[0] = origin[0].min(cover[0]);
        origin[1] = origin[1].min(cover[1]);
    }
    // Quads on a 1/256 px grid (quarter px pens) blend the same moved by whole px: composite_layer reads them relative to
    // the layer's corner, every difference exact on that grid. They are keyed relative to their corner's whole px.
    // R_INTERFACE_TEXT_PEN_PHASE=0: whole px quads only.
    let phased = pen_phase_enabled();
    let whole = |v: f64| if phased { (v * 256.0).fract() == 0.0 && v.abs() < 1e9 } else { v.fract() == 0.0 && v.abs() < 1e9 };
    let relative = quads.iter().all(|q| {
        q.shade.is_none() && whole(q.x) && whole(q.y) && q.bounds.iter().all(|v| whole(*v))
    }) && origin.iter().all(|v| whole(*v));
    let origin = if phased { origin.map(f64::floor) } else { origin };
    let [ox, oy] = if relative { origin } else { [0.0; 2] };
    let mut key: Vec<u64> = Vec::with_capacity(quads.len() * 24);
    key.push(relative as u64);
    for q in quads {
        key.extend([
            (q.x - ox).to_bits(),
            (q.y - oy).to_bits(),
            q.w as u64,
            q.h as u64,
            (q.bounds[0] - ox).to_bits(),
            (q.bounds[1] - oy).to_bits(),
            (q.bounds[2] - ox).to_bits(),
            (q.bounds[3] - oy).to_bits(),
            q.scaled as u64,
            q.skew.to_bits(),
            q.pivot.to_bits(),
            q.color[0].to_bits(),
            q.color[1].to_bits(),
            q.color[2].to_bits(),
            q.alpha.to_bits(),
        ]);
        match &q.shade {
            None => key.push(u64::MAX),
            Some(shade) => {
                let bits = shade.bits();
                key.push(bits.len() as u64);
                key.extend(bits);
            }
        }
        key.push(q.coverage.len() as u64);
        key.extend(q.coverage.chunks(8).map(|c| {
            let mut word = [0u8; 8];
            word[..c.len()].copy_from_slice(c);
            u64::from_le_bytes(word)
        }));
    }
    let mut hasher = rustc_hash::FxHasher::default();
    for word in &key {
        hasher.write_u64(*word);
    }
    (hasher.finish(), key, [ox, oy], relative)
}

impl TextLayerCache {
    pub fn clear(&mut self) {
        self.layers.clear();
        self.nodes.clear();
        self.glyphs.clear();
        self.bytes = 0;
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
    fn drop_nodes(&mut self) {
        let dropped: usize = self.nodes.values().flatten().map(Self::node_bytes).sum();
        self.bytes -= dropped;
        self.nodes.clear();
    }
    /// How the fonts and glyphs changed since the last call (the first call: Full)
    pub fn inputs_changed(&mut self, fonts: &Value, text_revision: u64, glyph_arrivals: u64) -> TextInputs {
        let change = match &self.inputs {
            Some((f, r, a)) if *r == text_revision && f == fonts => {
                if *a == glyph_arrivals {
                    return TextInputs::Same;
                }
                if glyph_arrivals_enabled() { TextInputs::Arrived } else { TextInputs::Full }
            }
            _ => TextInputs::Full,
        };
        self.inputs = Some((fonts.clone(), text_revision, glyph_arrivals));
        change
    }
    /// Node entries and glyph bitmaps describe pixels only under the fonts and glyph atlases they were
    /// made with. Glyphs that only arrived leave them (no entry holds a text drawn from a fallback key)
    pub fn begin_frame(&mut self, inputs: TextInputs) {
        match inputs {
            TextInputs::Same => {}
            TextInputs::Arrived => self.glyphs.drop_fallbacks(),
            TextInputs::Full => {
                self.drop_nodes();
                self.glyphs.clear();
            }
        }
    }
    fn node_bytes(entry: &NodeEntry) -> usize {
        512 + match &entry.layer {
            NodeLayer::Empty => 0,
            NodeLayer::Pixels(_, rgba) => rgba.len(),
            NodeLayer::Quads(_, pixels) => pixels.quads.iter().map(|q| q.coverage.len() + 128).sum(),
        }
    }
    fn layer_bytes(entry: &LayerEntry) -> usize {
        entry.rgba.len() + entry.key.len() * 8 + 128
    }
    /// Drops the least recently used entries until `extra` more bytes fit
    fn make_room(&mut self, extra: usize) {
        if self.bytes + extra <= TEXT_CACHE_BYTES {
            return;
        }
        let mut order: Vec<(u64, bool, u64)> = self
            .layers
            .iter()
            .flat_map(|(h, list)| list.iter().map(move |e| (e.used, true, *h)))
            .chain(
                self.nodes
                    .iter()
                    .flat_map(|(h, list)| list.iter().map(move |e| (e.used, false, *h))),
            )
            .collect();
        order.sort_unstable();
        for (used, layer, hash) in order {
            if self.bytes + extra <= TEXT_CACHE_BYTES / 8 * 7 {
                break;
            }
            if layer {
                let list = self.layers.get_mut(&hash).unwrap();
                if let Some(i) = list.iter().position(|e| e.used == used) {
                    let removed = list.swap_remove(i);
                    self.bytes -= Self::layer_bytes(&removed);
                }
                if list.is_empty() {
                    self.layers.remove(&hash);
                }
            } else {
                let list = self.nodes.get_mut(&hash).unwrap();
                if let Some(i) = list.iter().position(|e| e.used == used) {
                    let removed = list.swap_remove(i);
                    self.bytes -= Self::node_bytes(&removed);
                }
                if list.is_empty() {
                    self.nodes.remove(&hash);
                }
            }
        }
    }
    /// Makes a node entry (`layer` at this node's placement) or completes an existing one
    fn store_node(&mut self, store: &mut TextStore, layer: NodeLayer) {
        self.clock += 1;
        let used = self.clock;
        let relative = |layer: NodeLayer, anchor: [f64; 2]| {
            let by = [-anchor[0], -anchor[1]];
            match layer {
                NodeLayer::Empty => NodeLayer::Empty,
                NodeLayer::Pixels(layout, rgba) => NodeLayer::Pixels(moved(layout, by), rgba),
                NodeLayer::Quads(layout, pixels) => NodeLayer::Quads(moved(layout, by), pixels),
            }
        };
        if let Some((hash, serial)) = store.existing.take() {
            // A deferred entry composited now: its pixels replace its quads (its layout stays)
            let Some(entry) = self
                .nodes
                .get_mut(&hash)
                .and_then(|list| list.iter_mut().find(|e| e.serial == serial))
            else {
                return;
            };
            if let (NodeLayer::Quads(layout, _), NodeLayer::Pixels(_, rgba)) = (&entry.layer, layer) {
                let before = Self::node_bytes(entry);
                entry.layer = NodeLayer::Pixels(*layout, rgba);
                entry.used = used;
                let after = Self::node_bytes(entry);
                self.bytes = self.bytes + after - before;
            }
            return;
        }
        let Some(pending) = store.node.take() else {
            return;
        };
        self.serial += 1;
        let entry = NodeEntry {
            serial: self.serial,
            scale_bits: pending.scale_bits,
            text: pending.text,
            strokes: pending.strokes,
            exact: pending.exact,
            anchor: pending.anchor,
            layer: relative(layer, pending.anchor),
            used,
        };
        let bytes = Self::node_bytes(&entry);
        self.make_room(bytes);
        self.bytes += bytes;
        self.nodes.entry(pending.hash).or_default().push(entry);
    }
    /// Plans an unrotated text node's layers (the others as prep_text draws them)
    pub fn plan(
        &mut self,
        node: &Value,
        fonts: &Value,
        assets: &AssetStore,
        scale: f64,
    ) -> Result<TextPlan, TextError> {
        self.plan_with(node, fonts, assets, scale, exact_memo_enabled())
    }
    /// plan(); `exact`: the exact node memo (exact_key)
    fn plan_with(
        &mut self,
        node: &Value,
        fonts: &Value,
        assets: &AssetStore,
        scale: f64,
        exact: bool,
    ) -> Result<TextPlan, TextError> {
        if !scale.is_finite() || scale <= 0.0 {
            return Err(TextError("invalid text device scale".into()));
        }
        // (prep_text's glyph lookups do not say whether a fallback key gave one: taken as if one did)
        self.glyphs.fallback = false;
        if node["matrix"].is_array()
            || !arr(&node["selection"]["rects"]).is_empty()
            || node["caret"]["visible"].as_bool() == Some(true)
        {
            self.glyphs.fallback = true;
            return Ok(TextPlan::Layers(prep_text(node, fonts, assets, scale)?));
        }
        let scale_bits = scale.to_bits();
        self.clock += 1;
        let clock = self.clock;
        let node_key = node_key(node, scale);
        if let Some((hash, anchor)) = node_key {
            let text = &node["text"];
            let strokes = &node["strokes"];
            if let Some(entry) = self.nodes.get_mut(&hash).and_then(|list| {
                list.iter_mut().find(|e| {
                    e.exact.is_none()
                        && e.scale_bits == scale_bits
                        && e.strokes == *strokes
                        && same_text(&e.text, e.anchor, text, anchor, scale)
                })
            }) {
                entry.used = clock;
                self.node_hits += 1;
                return Ok(entry_plan(entry, hash, anchor));
            }
        }
        // The exact memo (R_INTERFACE_TEXT_EXACT_MEMO=0: off): a node whose inputs all equal an entry's
        let exact_hash = exact.then(|| exact_key(node, scale));
        if let Some(hash) = exact_hash
            && let Some(entry) = self.nodes.get_mut(&hash).and_then(|list| {
                list.iter_mut().find(|e| {
                    e.scale_bits == scale_bits
                        && e.exact.as_ref().is_some_and(|x| {
                            same_bits(&x.rect, &node["rect"]) && same_bits(&x.gradient, &node["gradient"])
                        })
                        && same_bits(&e.strokes, &node["strokes"])
                        && same_bits(&e.text, &node["text"])
                })
            })
        {
            entry.used = clock;
            self.node_hits += 1;
            self.exact_hits += 1;
            return Ok(entry_plan(entry, hash, [0.0; 2]));
        }
        self.glyphs.fallback = false;
        let quads = quads_memo(node, fonts, assets, scale, Some(&mut self.glyphs))?;
        // A text drawn from a fallback key gets no node entry: a glyph arriving may draw it otherwise
        let lasting = !self.glyphs.fallback;
        // Scaled quads' corners snap the same moved by whole px unless one sat on a snapping boundary
        let settled = quads.iter().all(|q| q.margin > 1e-6);
        // A node entry keyed by node_key where its quads translate with its pens, else an exact one
        let node_entry = |relative: bool| match node_key.filter(|_| relative && settled && lasting) {
            Some((hash, anchor)) => Some(PendingNode {
                hash,
                scale_bits,
                anchor,
                text: node["text"].clone(),
                strokes: node["strokes"].clone(),
                exact: None,
            }),
            None => exact_hash.filter(|_| lasting).map(|hash| PendingNode {
                hash,
                scale_bits,
                anchor: [0.0; 2],
                text: node["text"].clone(),
                strokes: node["strokes"].clone(),
                exact: Some(Box::new(ExactInputs { gradient: node["gradient"].clone(), rect: node["rect"].clone() })),
            }),
        };
        let empty_layout = TextLayout { x: 0.0, y: 0.0, w: 0.0, h: 0.0, width: 0, height: 0, pixels: Pixels(0) };
        if quads.is_empty() {
            let mut store = TextStore { layer: None, node: node_entry(true), existing: None, layout: empty_layout };
            self.store_node(&mut store, NodeLayer::Empty);
            return Ok(TextPlan::Layers(Vec::new()));
        }
        let (hash, key, origin, relative) = quads_key(&quads);
        if let Some(entry) = self
            .layers
            .get_mut(&hash)
            .and_then(|list| list.iter_mut().find(|e| e.key == key))
        {
            entry.used = clock;
            self.hits += 1;
            let layout = moved(entry.layout, origin);
            let rgba = entry.rgba.clone();
            let mut store = TextStore { layer: None, node: node_entry(relative), existing: None, layout };
            self.store_node(&mut store, NodeLayer::Pixels(layout, rgba.clone()));
            return Ok(TextPlan::Layers(vec![layer_quad(layout, rgba)]));
        }
        self.misses += 1;
        let Some(layout) = composite_layout(&quads)? else {
            let mut store = TextStore { layer: None, node: node_entry(relative), existing: None, layout: empty_layout };
            self.store_node(&mut store, NodeLayer::Empty);
            return Ok(TextPlan::Layers(Vec::new()));
        };
        Ok(TextPlan::Composite {
            layout,
            pixels: TextPixels {
                quads: Arc::new(quads),
                layout,
            },
            store: TextStore {
                layer: Some((hash, key, origin)),
                node: node_entry(relative),
                existing: None,
                layout,
            },
        })
    }
    /// Whether the last plan drew a glyph from a fallback key (a glyph arriving may draw that text otherwise)
    pub fn drew_from_fallback(&self) -> bool {
        self.glyphs.fallback
    }
    /// A deferred composite's pixels are identified by its quads key (same key, same pixels)
    pub fn pending_key<'a>(store: &'a mut TextStore, pixels: &TextPixels) -> (u64, &'a [u64]) {
        let layer = store.layer.get_or_insert_with(|| {
            let (hash, key, origin, _) = quads_key(&pixels.quads);
            // Placed at the stored quads' corner: the key and layout below are relative to it
            (hash, key, origin)
        });
        (layer.0, &layer.1)
    }
    /// The layer key of a queued composite (pending_key computed it)
    pub fn queued_key(store: &TextStore) -> Option<(u64, &[u64])> {
        store.layer.as_ref().map(|layer| (layer.0, layer.1.as_slice()))
    }
    /// A composite that is not drawn this time (clipped out): its node entry keeps the quads
    pub fn defer(&mut self, mut store: TextStore, pixels: TextPixels) {
        if store.node.is_some() {
            let layout = store.layout;
            self.store_node(&mut store, NodeLayer::Quads(layout, pixels));
        }
    }
    /// Keeps a deferred composite's pixels (TextPlan::Composite) under its keys
    pub fn store(&mut self, mut store: TextStore, pixels: &TextPixels, rgba: Arc<[u8]>) {
        let layout = store.layout;
        self.store_node(&mut store, NodeLayer::Pixels(layout, rgba.clone()));
        let Some((hash, key, origin)) = store.layer.take() else {
            return;
        };
        if self.layers.get(&hash).is_some_and(|list| list.iter().any(|e| e.key == key)) {
            return;
        }
        self.clock += 1;
        // Relative to the quads' own corner, as the pixels were composited over pixels.layout
        let entry = LayerEntry {
            key,
            layout: moved(pixels.layout, [-origin[0], -origin[1]]),
            rgba,
            used: self.clock,
        };
        let bytes = Self::layer_bytes(&entry);
        if bytes > TEXT_CACHE_BYTES / 4 {
            return;
        }
        self.make_room(bytes);
        self.bytes += bytes;
        self.layers.entry(hash).or_default().push(entry);
    }
}

/// A glyph field's quad (device px, [x0, y0, x1, y1]): the field bitmap at pen `x` and `baseline`, `k` device px a
/// texel. Its corners are rounded to whole device pixels as every edge is at the device scale `whole` (snap_device) and the field
/// is stretched over that quad. Measured in Studio 0.751 at 1x, 1.5x and 3x (recordings ui-draw/text-shadow-ties-1x, -15x and -3x):
/// an edge moved across k + 0.5 in steps of 1/4096 px goes up as far below it as a frame's does, on all 24 edges within one step.
/// A rotated label's stays exact (None), as its glyphs' do.
fn field_quad(x: f64, baseline: f64, bitmap: &GlyphBitmap, k: f64, whole: Option<f64>) -> [f64; 4] {
    let (x0, y0) = (x + bitmap.left as f64 * k, baseline - bitmap.top as f64 * k);
    let quad = [x0, y0, x0 + bitmap.w as f64 * k, y0 + bitmap.h as f64 * k];
    whole.map_or(quad, |scale| quad.map(|edge| super::geometry::snap_device(edge, scale)))
}
/// The part of a glyph field's `quad` that its glow can light: the glyph's ink, which lies FIELD_PAD texels inside the
/// bitmap, grown by the glow's reach (half a pixel more for an edge that isn't blurred) and a texel for the sampling
fn lit_quad([x0, y0, x1, y1]: [f64; 4], bitmap: &GlyphBitmap, k: f64, reach: f64) -> [f64; 4] {
    let cut = crate::glyphs::FIELD_PAD as f64 - (reach + 0.5) / k - 1.0;
    let (cx, cy) = (cut * (x1 - x0) / bitmap.w as f64, cut * (y1 - y0) / bitmap.h as f64);
    // (f64::max passes over a NaN: a glyph without a size keeps its quad)
    [x0.max(x0 + cx), y0.max(y0 + cy), x1.min(x1 - cx), y1.min(y1 - cy)]
}
/// An underline's or a strikethrough's glow under a text shadow: the share `glow` gives about the line's exact rect
/// (shadows.rs LineGlow), at `alpha` (0 to 255). The alpha bytes over the rect and the glow's reach on
/// whole pixels, as (x, y, w, h, bytes). None for a line that is nowhere (a font without metrics).
fn decoration_glow(exact: [f64; 4], glow: LineGlow, alpha: u32) -> Result<(i64, i64, usize, usize, Vec<u8>), TextError> {
    let ([l, t, r, b], reach) = (exact, glow.reach());
    if r <= l || b <= t || alpha == 0 || reach <= 0.0 || exact.iter().any(|v| !v.is_finite()) {
        return Ok((0, 0, 0, 0, Vec::new()));
    }
    let (cx, cy) = ((l + r) / 2.0, (t + b) / 2.0);
    let (x0, y0) = ((l - reach).floor() as i64, (t - reach).floor() as i64);
    let (w, h) = (((r + reach).ceil() as i64 - x0) as usize, ((b + reach).ceil() as i64 - y0) as usize);
    let mut bytes = Pixels::of(w, h)?.filled(1, 0u8);
    for (i, byte) in bytes.iter_mut().enumerate() {
        let (px, py) = (x0 + (i % w) as i64, y0 + (i / w) as i64);
        let p = [px as f64 + 0.5 - cx, py as f64 + 0.5 - cy];
        let share = glow.share(p, [(r - l) / 2.0, (b - t) / 2.0]);
        *byte = super::shadows::shadow_byte(share, alpha as f64 / 255.0);
    }
    Ok((x0, y0, w, h, bytes))
}
/// A text shadow's glow from each glyph's distance field (glyphs.rs glow_field): the field drawn as a quad at the
/// glyph's pen, the text size / glow_field_texels device px a texel, sampled bilinearly. A field's value (0 to 255) is the
/// distance from the outline over 50 texels, 127.5 on it and more inside; shadows.rs Glow turns the distance into the glow.
/// Each quad lies on whole device pixels (field_quad) and is drawn as far as its glow goes (lit_quad). Glyphs over each other blend. A colour glyph glows from a
/// field per layer, each in its layer's colour (the shadow's for a foreground layer), bottom first. Underlines and
/// strikethroughs glow over the glyphs' glows (decoration_glow). None when a glyph has no field in the atlas (the
/// coverage glow of text_shadow draws the label then).
fn field_glow(
    placed: &[Placement],
    text: &Value,
    fonts: &Value,
    assets: &AssetStore,
    (rgb, opacity, width, scale, label): ([f64; 3], f64, f64, f64, Option<f64>),
    decor: &[DecorationRect],
    matrix: Option<[f64; 6]>,
) -> Result<Option<Vec<TextQuad>>, TextError> {
    struct Field {
        bitmap: GlyphBitmap,
        /// The quad's corners, on whole device pixels (exact under a rotation)
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        /// The part of it that is drawn (lit_quad)
        lit: [f64; 4],
        /// Device px a texel
        k: f64,
        glow: Glow,
        /// The glow's colour and opacity (a colour glyph's layer: its palette colour)
        rgb: [f64; 3],
        alpha: f64,
    }
    let mut fields = Vec::new();
    for p in placed.iter().filter(|p| p.shown) {
        let (key, size) = glow_field_key(p, text, fonts);
        let Ok(bitmap) = glyph_bitmap_of(&[key], assets) else {
            return Ok(None);
        };
        let Some(bitmap) = bitmap else { continue };
        let layers: Vec<(GlyphBitmap, [f64; 3], f64)> = if bitmap.layers.is_empty() {
            vec![(bitmap, rgb, 1.0)]
        } else {
            bitmap
                .layers
                .into_iter()
                .map(|layer| {
                    let [r, g, b, a] = layer.color.map(f64::from);
                    if layer.foreground { (layer.bitmap, rgb, 1.0) } else { (layer.bitmap, [r, g, b], a / 255.0) }
                })
                .collect()
        };
        let k = size / crate::glyphs::glow_field_texels(size);
        let glow = Glow::new(width / scale, scale, size, label.unwrap_or(size));
        // The pen: a quarter-pixel text's glow lies at the line's whole pixel plus the glyph's exact pen, not at its
        // quarter (shadow-probe-glow-pens with quarter-pixel text); a scene without `pens` (saved
        // before them, or a line MaxVisibleGraphemes cuts) has the quarter, within 1/8 px of it
        let pen = p.exact.unwrap_or_else(|| p.x + p.quarter.map_or(0.0, |quarter| quarter as f64 / 4.0));
        for (bitmap, rgb, alpha) in layers {
            let [x0, y0, x1, y1] = field_quad(pen, p.baseline, &bitmap, k, (!p.unsnapped).then_some(scale));
            let lit = lit_quad([x0, y0, x1, y1], &bitmap, k, glow.reach);
            fields.push(Field { x0, y0, x1, y1, lit, k, glow, rgb, alpha, bitmap });
        }
    }
    // Underlines and strikethroughs glow (decoration_glow); a mark (highlight) does not, and Studio draws it under
    // the glow (here it stays over it: notes/images.md)
    let decor: Vec<&DecorationRect> = decor.iter().filter(|d| d.kind != Decoration::Mark).collect();
    if fields.is_empty() && decor.is_empty() {
        return Ok(Some(Vec::new()));
    }
    // A turned label's glow (`matrix`: the node's device matrix) is made in device space: each glyph's field quad
    // under the turn, the pixels whose centres lie in it sampling the field once. Underlines and strikethroughs glow in
    // the label's space, so a turned label with lines keeps that path.
    let turned = matrix.filter(|m| decor.is_empty() && m[0] * m[3] - m[1] * m[2] != 0.0);
    let corners = |f: &Field| -> [[f64; 2]; 4] {
        let [x0, y0, x1, y1] = f.lit;
        let points = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]];
        match turned {
            Some(m) => points.map(|[x, y]| [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]),
            None => points,
        }
    };
    // (each line's glow is as strong as the letters', whatever its own run's text size, `k` 56ths of it; all reach as far)
    let line = |d: &DecorationRect| LineGlow::new(width / scale, scale, label.unwrap_or(d.k * 56.0));
    let bounds = fields.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, f| {
        corners(f).iter().fold(b, |b, [x, y]| [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)])
    });
    let bounds = decor.iter().fold(bounds, |b, d| {
        let reach = line(d).reach();
        [b[0].min(d.exact[0] - reach), b[1].min(d.exact[1] - reach), b[2].max(d.exact[2] + reach), b[3].max(d.exact[3] + reach)]
    });
    let (lx, ly) = (bounds[0].floor(), bounds[1].floor());
    let (lw, lh) = ((bounds[2].ceil() - lx) as usize, (bounds[3].ceil() - ly) as usize);
    if lw == 0 || lh == 0 {
        return Ok(Some(Vec::new()));
    }
    let pixels = Pixels::of(lw, lh)?;
    let mut layer = pixels.filled(4, 0.0f64);
    fn blend(layer: &mut [f64], lw: usize, lh: usize, x: i64, y: i64, rgb: [f64; 3], a: f64) {
        if a <= 0.0 || x < 0 || y < 0 || x >= lw as i64 || y >= lh as i64 {
            return;
        }
        let k = (y as usize * lw + x as usize) * 4;
        for c in 0..3 {
            layer[k + c] = rgb[c] * a + layer[k + c] * (1.0 - a);
        }
        layer[k + 3] = a + layer[k + 3] * (1.0 - a);
    }
    let line_glow = |layer: &mut [f64], d: &DecorationRect| -> Result<(), TextError> {
        let va = (255.0 * opacity).round().max(0.0) as u32;
        let (x0, y0, w, _, bytes) = decoration_glow(d.exact, line(d), va)?;
        for (i, a) in bytes.iter().enumerate() {
            let (x, y) = (x0 + (i % w) as i64, y0 + (i / w) as i64);
            blend(layer, lw, lh, x - lx as i64, y - ly as i64, rgb, *a as f64 / 255.0);
        }
        Ok(())
    };
    for f in &fields {
        let (w, h) = (f.bitmap.w as usize, f.bitmap.h as usize);
        let texel = |i: usize, j: usize| f.bitmap.coverage[j.min(h - 1) * w + i.min(w - 1)] as f64;
        // The texture stretched over the whole-pixel quad: device px a texel on each axis
        let (kx, ky) = ((f.x1 - f.x0) / w as f64, (f.y1 - f.y0) / h as f64);
        // The glow at a point (x, y) of the label's space
        let glow = |x: f64, y: f64| {
            let u = ((x - f.x0) / kx - 0.5).clamp(0.0, (w - 1) as f64);
            let v = ((y - f.y0) / ky - 0.5).clamp(0.0, (h - 1) as f64);
            let (i, j) = (u.floor() as usize, v.floor() as usize);
            // (a GPU's filter weights have 8 bits)
            let (su, sv) = (((u - i as f64) * 256.0 + 0.5).floor() / 256.0, ((v - j as f64) * 256.0 + 0.5).floor() / 256.0);
            let top = texel(i, j) + (texel(i + 1, j) - texel(i, j)) * su;
            let bottom = texel(i, j + 1) + (texel(i + 1, j + 1) - texel(i, j + 1)) * su;
            let distance = (0.5 - (top + (bottom - top) * sv) / 255.0) * super::shadows::GLOW_FIELD_RANGE * f.k;
            // (each glyph's glow is faded by the shadow's Transparency before they blend)
            f.glow.share(distance) * opacity * f.alpha
        };
        if let Some(m) = turned {
            turned_pixels(f.lit, m, |px, py, x, y| {
                blend(&mut layer, lw, lh, px - lx as i64, py - ly as i64, f.rgb, glow(x, y));
            });
            continue;
        }
        // The lit part's pixels: centres inside it
        let [first_x, first_y, last_x, last_y] = f.lit.map(|edge| (edge - 0.5).ceil() as i64);
        for py in first_y..last_y {
            for px in first_x..last_x {
                blend(&mut layer, lw, lh, px - lx as i64, py - ly as i64, f.rgb, glow(px as f64 + 0.5, py as f64 + 0.5));
            }
        }
    }
    // (over the glyphs' glows, as quads_memo draws the lines over the glyphs)
    for d in decor.iter().copied() {
        line_glow(&mut layer, d)?;
    }
    let mut rgba = pixels.filled(4, 0u8);
    for k in (0..rgba.len()).step_by(4) {
        let a = snap(layer[k + 3] * 255.0).clamp(0.0, 255.0);
        if a > 0.0 {
            for c in 0..3 {
                rgba[k + c] = premul(snap(layer[k + c] / layer[k + 3]).min(255.0), a);
            }
            rgba[k + 3] = a as u8;
        }
    }
    if let Some(m) = turned {
        // (device px less the node's translation, drawn unturned: TextQuad::translation_only)
        let mut out = image(lx - m[4], ly - m[5], lw as f64, lh as f64, lw, lh, rgba, 1.0);
        out.translation_only = true;
        return Ok(Some(vec![out]));
    }
    Ok(Some(vec![image(lx, ly, lw as f64, lh as f64, lw, lh, rgba, 1.0)]))
}
/// The device pixels a quad [x0, y0, x1, y1] of a label's space covers under the label's device matrix `m` (an
/// invertible affine map): those whose centre maps into the quad, x0 <= x < x1 and y0 <= y < y1, as a rasterizer
/// draws a turned quad; `each(px, py, x, y)` gets the pixel and its centre in the label's space
fn turned_pixels(quad: [f64; 4], m: [f64; 6], mut each: impl FnMut(i64, i64, f64, f64)) {
    let det = m[0] * m[3] - m[1] * m[2];
    let (ia, ib, ic, id) = (m[3] / det, -m[1] / det, -m[2] / det, m[0] / det);
    let (ie, jf) = (-(ia * m[4] + ic * m[5]), -(ib * m[4] + id * m[5]));
    let [x0, y0, x1, y1] = quad;
    let corners = [[x0, y0], [x1, y0], [x0, y1], [x1, y1]].map(|[x, y]| [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]]);
    let b = corners.iter().fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, [x, y]| {
        [b[0].min(*x), b[1].min(*y), b[2].max(*x), b[3].max(*y)]
    });
    for py in b[1].floor() as i64..b[3].ceil() as i64 {
        for px in b[0].floor() as i64..b[2].ceil() as i64 {
            let (cx, cy) = (px as f64 + 0.5, py as f64 + 0.5);
            let (x, y) = (ia * cx + ic * cy + ie, ib * cx + id * cy + jf);
            if x >= x0 && x < x1 && y >= y0 && y < y1 {
                each(px, py, x, y);
            }
        }
    }
}
/// Signed distances (px, outside positive) to the edge of a coverage bitmap (0..255, `w` x `h`), over
/// the bitmap padded by `pad` px on every side. An edge pixel's coverage places the edge within it.
fn coverage_distances(coverage: &[f64], w: usize, h: usize, pad: usize) -> Result<Vec<f64>, TextError> {
    let (gw, gh) = (w.saturating_add(2 * pad), h.saturating_add(2 * pad));
    let pixels = Pixels::of(gw, gh)?;
    let at = |x: i64, y: i64| -> f64 {
        let (x, y) = (x - pad as i64, y - pad as i64);
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            0.0
        } else {
            coverage[y as usize * w + x as usize] / 255.0
        }
    };
    // Seeds: every pixel on the edge, with the edge's signed offset from its centre
    let mut offset = pixels.filled(1, f64::NAN);
    for y in 0..gh as i64 {
        for x in 0..gw as i64 {
            let c = at(x, y);
            let i = y as usize * gw + x as usize;
            if c > 0.0 && c < 1.0 {
                offset[i] = 0.5 - c;
            } else {
                // (a full pixel beside an empty one: the edge runs between them)
                let other = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|(dx, dy)| {
                    let beside = at(x + dx, y + dy);
                    (beside <= 0.0 || beside >= 1.0) && (beside >= 0.5) != (c >= 0.5)
                });
                if other {
                    offset[i] = if c >= 0.5 { -0.5 } else { 0.5 };
                }
            }
        }
    }
    let mut out = pixels.filled(1, 0.0);
    for inside in [false, true] {
        let sign = if inside { -1.0 } else { 1.0 };
        let mut seed: Vec<u32> = pixels.filled(1, u32::MAX);
        for (i, o) in offset.iter().enumerate() {
            if !o.is_nan() {
                seed[i] = i as u32;
            }
        }
        let cost = |x: usize, y: usize, s: u32| -> f64 {
            if s == u32::MAX {
                return f64::INFINITY;
            }
            let (sx, sy) = ((s as usize % gw) as f64, (s as usize / gw) as f64);
            (x as f64 - sx).hypot(y as f64 - sy) + sign * offset[s as usize]
        };
        for _ in 0..2 {
            for y in 0..gh {
                for x in 0..gw {
                    let i = y * gw + x;
                    let mut best = cost(x, y, seed[i]);
                    for (dx, dy) in [(-1i64, 0i64), (0, -1), (-1, -1), (1, -1)] {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if nx < 0 || ny < 0 || nx >= gw as i64 {
                            continue;
                        }
                        let s = seed[ny as usize * gw + nx as usize];
                        let c = cost(x, y, s);
                        if c < best {
                            best = c;
                            seed[i] = s;
                        }
                    }
                }
            }
            for y in (0..gh).rev() {
                for x in (0..gw).rev() {
                    let i = y * gw + x;
                    let mut best = cost(x, y, seed[i]);
                    for (dx, dy) in [(1i64, 0i64), (0, 1), (1, 1), (-1, 1)] {
                        let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                        if nx < 0 || nx >= gw as i64 || ny >= gh as i64 {
                            continue;
                        }
                        let s = seed[ny as usize * gw + nx as usize];
                        let c = cost(x, y, s);
                        if c < best {
                            best = c;
                            seed[i] = s;
                        }
                    }
                }
            }
        }
        for y in 0..gh {
            for x in 0..gw {
                let i = y * gw + x;
                let covered = at(x as i64, y as i64) >= 0.5;
                if covered == inside {
                    let c = cost(x, y, seed[i]);
                    out[i] = if c.is_finite() { sign * c } else { sign * 1e9 };
                }
            }
        }
    }
    Ok(out)
}
/// Where a turned node's matrix takes `offset`, device px along the node's own axes
pub fn turned_offset(node: &Value, [x, y]: [f64; 2]) -> [f64; 2] {
    let m = |i: usize, or: f64| num(&node["matrix"][i], or);
    [m(0, 1.0) * x + m(2, 0.0) * y, m(1, 0.0) * x + m(3, 1.0) * y]
}
/// A UIShadow with Mode = Text (Studio 0.747, fixtures/shadow-probe-text.luau and -text2): the label's
/// glyphs in the shadow's colour and transparency, whatever the text's own colour, transparency, gradient
/// and strokes. `width` 0 (BlurRadius 0) is the text's own raster; above 0 each glyph glows from its distance
/// field texture and each underline and strikethrough from its rect (field_glow), or, while a glyph's field is
/// not in the atlas, from the glyphs' coverage, through shadows.rs Glow alike. The quads are placed like prep_text's; a glow
/// is one unrotated layer. `offset` is the shadow's Offset in device px (a UIScale scales it, the device scale does not): an
/// upright label's letters are rounded with it (move_letters); a turned label's shadow moves along the label's own axes by all of
/// it (recording ui-draw/text-shadow-offsets-2), and the caller draws the quads by turned_offset further.
/// `strength_size` is the text size the glow is as strong as (export.rs `glow_size`); without it, the one the text is drawn at.
#[allow(clippy::too_many_arguments)]
pub fn text_shadow(
    node: &Value,
    fonts: &Value,
    assets: &AssetStore,
    scale: f64,
    rgb: [f64; 3],
    opacity: f64,
    width: f64,
    offset: [f64; 2],
    strength_size: Option<f64>,
) -> Result<Vec<TextQuad>, TextError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(TextError("invalid text device scale".into()));
    }
    let mut plain = node.clone();
    let turned = node["matrix"].is_array();
    if turned {
        let by = turned_offset(node, offset);
        for (at, by) in [(4, by[0]), (5, by[1])] {
            plain["matrix"][at] = serde_json::json!(num(&node["matrix"][at], 0.0) + by / scale);
        }
    }
    let shift = (!turned && offset != [0.0; 2]).then_some(offset);
    plain["gradient"] = Value::Null;
    plain["strokes"] = Value::Null;
    plain["selection"] = Value::Null;
    plain["caret"] = Value::Null;
    let straight: Vec<Value> = rgb.iter().map(|c| serde_json::json!(c / 255.0)).collect();
    if let Some(text) = plain["text"].as_object_mut() {
        text.insert("color".into(), Value::Array(straight));
        text.insert("transparency".into(), serde_json::json!(0.0));
        if let Some(shift) = shift {
            text.insert("shift".into(), serde_json::json!(shift));
        }
        text.remove("stroke");
        if let Some(runs) = text.get_mut("runs").and_then(Value::as_array_mut) {
            for run in runs {
                if let Some(run) = run.as_object_mut() {
                    for key in ["color", "transparency", "stroke", "mark"] {
                        run.remove(key);
                    }
                }
            }
        }
    }
    let fade = |quads: Vec<TextQuad>| -> Vec<TextQuad> {
        if opacity >= 1.0 {
            return quads;
        }
        quads
            .into_iter()
            .map(|mut q| {
                // (a straight layer keeps its colour; premultiplied bytes fade with their alpha)
                let rgba: Vec<u8> = q
                    .rgba
                    .iter()
                    .enumerate()
                    .map(|(i, v)| if q.straight && i % 4 != 3 { *v } else { snap(*v as f64 * opacity) as u8 })
                    .collect();
                q.rgba = rgba.into();
                q
            })
            .collect()
    };
    if width <= 0.0 {
        return Ok(fade(prep_text(&plain, fonts, assets, scale)?));
    }
    // The glow's glyphs: the unhinted outlines at the text's pens (an atlas built before they were
    // wanted: the text's own bitmaps)
    let (mut placed, lines) = placements(&plain["text"], fonts, turned, scale);
    // (the decorations from the label's own runs: the shadow's copy has no marks)
    let mut decor = decorations(&node["text"], fonts, &lines, scale);
    if let Some(shift) = shift {
        move_letters(&mut placed, shift, scale, true);
        move_lines(&mut decor, shift, scale);
    }
    // (a turned label's device matrix, as prep_text draws its glyphs under)
    let matrix = turned.then(|| super::geometry::node_transform(&plain, [0.0; 2], scale));
    let label = strength_size.or_else(|| label_size(&plain["text"]));
    if let Some(quads) = field_glow(&placed, &plain["text"], fonts, assets, (rgb, opacity, width, scale, label), &decor, matrix)? {
        return Ok(quads);
    }
    let mut glyphs = Vec::new();
    // (each glyph's glow is as wide as its own size makes it)
    let mut glows = Vec::new();
    for p in placed.iter().filter(|p| p.shown) {
        let bitmap = match glyph_bitmap_of(&unhinted_keys(p), assets) {
            Ok(bitmap) => bitmap,
            Err(_) => glyph_bitmap(p, 0.0, None, assets)?,
        };
        let Some(bitmap) = bitmap else { continue };
        let bitmap = match p.part {
            Some(part) => cut_ligature(bitmap, part, p.x),
            None => bitmap,
        };
        if bitmap.layers.is_empty() {
            glyphs.push(placed_quad(p, bitmap, [0.0; 2], rgb, 255.0, &Value::Null, [0.0; 4], scale));
        } else {
            // A colour glyph glows in its own colours, layer by layer (shadow-probe-text: the emoji's
            // halo is yellow under a red shadow)
            for layer in bitmap.layers {
                let own = if layer.foreground { rgb } else { [layer.color[0] as f64, layer.color[1] as f64, layer.color[2] as f64] };
                glyphs.push(placed_quad(p, layer.bitmap, [0.0; 2], own, 255.0, &Value::Null, [0.0; 4], scale));
            }
        }
        // (a font without metrics can put a glyph nowhere)
        if glyphs[glows.len()..].iter().any(|q: &Quad| q.cover().iter().any(|v| !v.is_finite())) {
            glyphs.truncate(glows.len());
        }
        let size = font_size(&fonts[p.font as usize], p.ppem) * p.scale;
        glows.resize(glyphs.len(), Glow::new(width / scale, scale, size, label.unwrap_or(size)));
    }
    if composite_layout(&glyphs)?.is_none() {
        return Ok(Vec::new());
    }
    // Each glyph's cover, grown by as far as its own glow goes (past the limit below at the most)
    let pads: Vec<usize> = glows.iter().map(|glow| glow.reach.ceil().min(65536.0) as usize + 1).collect();
    let [left, top, right, bottom] =
        glyphs.iter().zip(&pads).fold([f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], |b, (q, pad)| {
            let ([l, t, r, e], pad) = (q.cover(), *pad as f64);
            [b[0].min(l - pad), b[1].min(t - pad), b[2].max(r + pad), b[3].max(e + pad)]
        });
    let (lw, lh) = ((right - left) as usize, (bottom - top) as usize);
    let pixels = Pixels::of(lw, lh)?;
    let mut layer = pixels.filled(4, 0.0f64);
    for ((q, glow), pad) in glyphs.iter().zip(glows).zip(pads) {
        let box_w = (q.bounds[2] - q.bounds[0]) as usize;
        let (qx, qy, qw, qh) = if q.resampled() {
            let cover = q.cover();
            (cover[0], cover[1], (cover[2] - cover[0]) as usize, (cover[3] - cover[1]) as usize)
        } else {
            (q.x, q.y, q.w, q.h)
        };
        if qw == 0 || qh == 0 {
            continue;
        }
        let mut coverage = Pixels::of(qw, qh)?.filled(1, 0.0);
        for j in 0..qh {
            for i in 0..qw {
                coverage[j * qw + i] = coverage_at(q, i, j, box_w, qh);
            }
        }
        let field = coverage_distances(&coverage, qw, qh, pad)?;
        let gw = qw + 2 * pad;
        let (ox, oy) = ((qx - left) as i64 - pad as i64, (qy - top) as i64 - pad as i64);
        for j in 0..qh + 2 * pad {
            for i in 0..gw {
                let a = glow.share(field[j * gw + i]);
                if a <= 0.0 {
                    continue;
                }
                let (x, y) = (ox + i as i64, oy + j as i64);
                if x < 0 || y < 0 || x >= lw as i64 || y >= lh as i64 {
                    continue;
                }
                let k = (y as usize * lw + x as usize) * 4;
                for c in 0..3 {
                    layer[k + c] = q.color[c] * a + layer[k + c] * (1.0 - a);
                }
                layer[k + 3] = a + layer[k + 3] * (1.0 - a);
            }
        }
    }
    let mut rgba = pixels.filled(4, 0u8);
    for k in (0..rgba.len()).step_by(4) {
        let a = snap(layer[k + 3] * opacity * 255.0).clamp(0.0, 255.0);
        if a > 0.0 {
            for c in 0..3 {
                rgba[k + c] = premul(snap(layer[k + c] / layer[k + 3]).min(255.0), a);
            }
            rgba[k + 3] = a as u8;
        }
    }
    Ok(vec![image(
        left,
        top,
        lw as f64,
        lh as f64,
        lw,
        lh,
        rgba,
        1.0,
    )])
}
/// Glyph atlas misses are explicit errors; callers can retry after loading the requested atlas.
pub fn prep_text(
    node: &Value,
    fonts: &Value,
    assets: &AssetStore,
    scale: f64,
) -> Result<Vec<TextQuad>, TextError> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(TextError("invalid text device scale".into()));
    }
    let prepare = |node: &Value| -> Result<Vec<TextQuad>, TextError> {
        let q = quads(node, fonts, assets, scale)?;
        if node["matrix"].is_array() {
            rotated(&q, super::geometry::node_transform(node, [0.0; 2], scale))
        } else {
            composite(&q)
        }
    };
    let rects: Vec<_> = arr(&node["selection"]["rects"])
        .iter()
        .map(snapped_rect)
        .collect();
    let mut out = Vec::new();
    if !rects.is_empty() {
        let c = std::array::from_fn(|i| {
            if i == 3 {
                255
            } else {
                num(&node["selection"]["color"][i], 0.0).clamp(0.0, 255.0) as u8
            }
        });
        for r in &rects {
            if let Some(q) = solid(*r, c) {
                out.push(q);
            }
        }
        let mut normal = prepare(node)?;
        for q in &mut normal {
            q.selection_mode = 1;
            q.selection_rects = rects.clone();
        }
        out.extend(normal);
        let mut selected = node.clone();
        selected["gradient"] = Value::Null;
        selected["text"]["color"] = node["selection"]
            .get("textColor")
            .cloned()
            .unwrap_or_else(|| serde_json::json!([1, 1, 1]));
        let mut highlighted = prepare(&selected)?;
        for q in &mut highlighted {
            q.selection_mode = 2;
            q.selection_rects = rects.clone();
        }
        out.extend(highlighted);
    } else {
        out.extend(prepare(node)?);
    }
    if node["caret"]["visible"].as_bool() == Some(true) {
        let caret = &node["caret"];
        let x = snap(n(caret, "x", 0.0));
        let y = snap(n(caret, "y", 0.0));
        let r = snap(n(caret, "x", 0.0) + n(caret, "w", 0.0)).max(x + 1.0);
        let b = snap(n(caret, "y", 0.0) + n(caret, "h", 0.0));
        let c = color(&caret["color"], [0.0; 3]);
        if let Some(q) = solid([x, y, r, b], [c[0] as u8, c[1] as u8, c[2] as u8, 255]) {
            out.push(q);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    /// The lower right pixel of a block on an "8" at 49 px (ui-world/billboard-text-sizes, 199, 1067): the client's byte is 103.
    /// The field changes by 0.25 of a level across the block, and an exact read draws 107.
    #[test]
    fn a_field_is_read_as_the_gpu_reads_it() {
        let read = |texels, a, b| super::field_read(texels, a, b) * 65535.0;
        let block = [
            read([125, 130, 130, 130], 239, 26),
            read([130, 130, 130, 125], 161, 26),
            read([125, 130, 130, 130], 239, 205),
            read([130, 130, 130, 125], 161, 205),
        ];
        assert_eq!(block.map(f64::round), [33335.0, 33330.0, 33395.0, 32762.0]);
        let change = (block[1] - block[0]).abs() + (block[2] - block[0]).abs();
        let t = (block[3] - 32767.5) / (1.3 * change) + 0.5;
        assert_eq!((t * t * (3.0 - 2.0 * t) * 255.0).round(), 103.0);
    }
    #[test]
    fn synthetic_italic_leans_left_by_its_depth_below_the_baseline() {
        // A glyph on the baseline (its padded quad 2 px below it) stays; deeper ones start whole px left
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 2.0, 0.0, 1.5), 0.0);
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 3.0, 0.0, 1.5), 1.0);
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 7.0, 0.0, 1.5), 2.0);
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 12.0, 0.0, 1.5), 3.0);
        // a glyph that ends above the baseline (a quote, "^") leans right
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, -2.0, 0.0, 1.5), 0.0);
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, -20.0, 0.0, 1.5), -4.0);
        assert_eq!(super::italic_lean(0.0, 12.0, 0.0, 1.5), 0.0);
        // the lean comes off the exact pen: 2 px deep (0.44 px) at a pen 0.1 px left of its whole pixel moves, at one 0.1 px right
        // stays; 7 px deep (1.54 px) at a pen 0.1 px right moves 1 px, not 2
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 2.0, -0.1, 1.5), 1.0);
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 2.0, 0.1, 1.5), 0.0);
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 7.0, 0.1, 1.5), 1.0);
        // and an upright glyph stays at its whole pixel, a pen halfway too
        assert_eq!(super::italic_lean(0.0, 12.0, 0.5, 1.5), 0.0);
        assert_eq!(super::italic_lean(0.0, 12.0, -0.5, 1.5), 0.0);
        // halfway between two pixels, with the exact lean (recording ui-text/text-synthetic-italic): Left15's "y", 5 px deep at a
        // pen 0.40625 left, is 0.0055 px short of its pixel and starts one further left; Left20's "2", 0.0011 px short, does not
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 5.0, -0.40625, 1.5), 2.0);
        assert_eq!(super::italic_lean(super::TEXT_ITALIC_SKEW, 1.0, -0.28125, 1.5), 0.0);
    }

    /// A scaled quad (whole-pixel text at a size that is not whole pixels) is skewed about the baseline before
    /// its corners are rounded (fixtures/text-probe-synthscaled.luau).
    #[test]
    fn a_scaled_synthetic_italic_quad_is_skewed_before_its_corners_are_rounded() {
        let placement = |x: f64, baseline: f64, scale: f64| super::Placement {
            font: 0,
            glyph: 0,
            ppem: 22.0,
            line_ppem: 22.0,
            run: None,
            bold: 0,
            italic: true,
            scale,
            unsnapped: false,
            shown: true,
            quarter: None,
            field: None,
            x,
            past: 0.0,
            exact: None,
            copies: None,
            part: None,
            baseline,
        };
        let bitmap = |w: u32, h: u32, left: i32, top: i32| super::GlyphBitmap { coverage: vec![255; (w * h) as usize].into(), w, h, left, top, slanted: false, layers: Vec::new() };
        let quad = |p: &super::Placement, b: super::GlyphBitmap| super::placed_quad(p, b, [0.0, 0.0], [255.0; 3], 255.0, &serde_json::Value::Null, [0.0; 4], 1.5);
        // a descender: 9 padded px below the baseline, 9.2 px scaled, so 2.02 px left before rounding
        let q = quad(&placement(100.0, 50.0, 22.5 / 22.0), bitmap(10, 18, 1, 10));
        assert_eq!(q.bounds, [98.0, 39.0, 110.0, 59.0]);
        assert!((q.pivot - (9.0 * 22.5 / 22.0 - 9.0)).abs() < 1e-9, "{}", q.pivot);
        // LuckiestGuy "O" at 73.5 px ends 3 px above the baseline: its right edge 570.33 + 0.44 rounds to 571
        let q = quad(&placement(522.0, 754.0, 73.5 / 73.0), bitmap(47, 48, 0, 51));
        assert_eq!(q.bounds, [521.0, 702.0, 571.0, 752.0]);
        // unscaled: whole px, pivoting on the bottom edge
        let q = quad(&placement(100.0, 50.0, 1.0), bitmap(10, 18, 1, 10));
        assert_eq!((q.bounds, q.pivot), ([98.0, 39.0, 110.0, 59.0], 0.0));
    }

    /// The part of a ligature MaxVisibleGraphemes shows (recording ui-text/text-visible-ligature-cuts, Studio 0.751 at 1.5x): the
    /// padded quad cut at the visible letters' share, on a whole pixel, the texture up to the exact share.
    #[test]
    fn a_ligature_shown_in_part_is_cut_at_its_letters_share() {
        let bitmap = |w: u32| super::GlyphBitmap { coverage: (0..w).map(|x| if x % 2 == 0 { 255 } else { 0 }).collect(), w, h: 1, left: 0, top: 0, slanted: false, layers: Vec::new() };
        // Roboto's "ffi", 25 px wide: whole texels, cut 8 and 17 px in
        let part = super::cut_ligature(bitmap(25), [1.0, 3.0, 0.0], 836.0);
        assert_eq!((part.left, part.w), (-1, 9));
        assert_eq!(part.coverage[..], [0, 255, 0, 255, 0, 255, 0, 255, 0]);
        assert_eq!(super::cut_ligature(bitmap(25), [2.0, 3.0, 0.0], 836.0).w, 18);
        // SourceSans' "ff", 21 px wide, whose half ends halfway between two pixels: up at its line's start (label Sans29), down
        // where the exact pen after an "a" is left of the pixel the glyph stands on (SansAfter29)
        assert_eq!(super::cut_ligature(bitmap(21), [1.0, 2.0, 0.0], 1675.0).w, 12);
        assert_eq!(super::cut_ligature(bitmap(21), [1.0, 2.0, -0.358], 1695.0).w, 11);
        // Roboto Bold's "ffi" after an "a" (RobotoBold18 and 20): 478.67 - 0.19 lands on 478, 698.33 + 0.18 on 699
        assert_eq!(super::cut_ligature(bitmap(21), [1.0, 3.0, -0.19], 472.0).w, 7);
        assert_eq!(super::cut_ligature(bitmap(23), [1.0, 3.0, 0.1825], 691.0).w, 9);
        // 11.5 px of texture over 12 px: the first column is sampled 0.02 px left of its texel, the last 0.02 px right
        assert_eq!(super::cut_ligature(bitmap(21), [1.0, 2.0, 0.0], 515.0).coverage[1], 239);
    }

    /// A rotated synthetic italic glyph is its upright padded bitmap drawn under the skew and the rotation (resampled
    /// once, TextQuad::shear), leaning by the exact skew x its depth below the baseline; an unrotated one leans by whole
    /// px (fixtures/text-probe-synth-rotated.luau, text-probe-synth.luau)
    #[test]
    fn a_rotated_synthetic_italic_glyph_is_skewed_by_its_draw_transform() {
        let placement = |unsnapped: bool| super::Placement {
            font: 0,
            glyph: 0,
            ppem: 22.0,
            line_ppem: 22.0,
            run: None,
            bold: 0,
            italic: true,
            scale: 1.0,
            unsnapped,
            shown: true,
            quarter: None,
            field: None,
            x: 100.0,
            past: 0.0,
            exact: None,
            copies: None,
            part: None,
            baseline: 50.0,
        };
        let bitmap = || super::GlyphBitmap { coverage: vec![255; 10 * 18].into(), w: 10, h: 18, left: 1, top: 10, slanted: false, layers: Vec::new() };
        let quad = |p: &super::Placement| super::placed_quad(p, bitmap(), [0.0, 0.0], [255.0; 3], 255.0, &serde_json::Value::Null, [0.0; 4], 1.5);
        // a descender 9 padded px below the baseline: 1.98 px of lean, 2 whole px unrotated
        let upright = quad(&placement(false));
        assert_eq!(upright.bounds, [98.0, 39.0, 110.0, 59.0]);
        let turned = quad(&placement(true));
        let lean = super::TEXT_ITALIC_SKEW * 9.0;
        assert!((turned.bounds[0] - (100.0 - lean)).abs() < 1e-9 && (turned.x - (101.0 - lean)).abs() < 1e-9, "{:?}", turned.bounds);
        let m = [0.9, 0.4, -0.4, 0.9, 3.0, 7.0];
        let images = super::rotated(std::slice::from_ref(&turned), m).unwrap();
        assert_eq!((images[0].width, images[0].height), (12, 20), "the padded bitmap, not a skewed cover box");
        assert_eq!(images[0].shear, Some([super::TEXT_ITALIC_SKEW, turned.bounds[3]]));
    }

    /// An unrotated line's top lands on a whole device pixel as an alignment anchor does: up from 0.001 GUI px below
    /// k + 0.5, in float32 (fixtures/text-probe-toptie.luau, -toptie2.luau, text-probe-richscaled.luau at 3x)
    #[test]
    fn a_line_top_just_below_a_half_pixel_rounds_like_an_alignment_anchor() {
        let fonts = serde_json::json!([{"file":"Arimo-Regular.ttf","ascender":1854,"descender":-434,"lineGap":67,"sizeUnits":2355,"unitsPerEm":2048,"weight":400}]);
        let baseline = |top: f64, scale: f64| {
            let text = serde_json::json!({"size": 30, "lines": [{"x": 0, "px": 0, "top": top, "glyphs": [[0, 43, 0, 26.95074]]}]});
            super::placements(&text, &fonts, false, scale).0[0].baseline
        };
        let top_at = |top: f64, scale: f64| baseline(top, scale) - baseline(0.0, scale);
        assert_eq!(top_at(31.4975, 3.0), 32.0, "0.0025 px below at 3x");
        assert_eq!(top_at(31.4965, 3.0), 31.0, "0.0035 px below at 3x");
        assert_eq!(top_at(31.4986, 1.5), 32.0);
        assert_eq!(top_at(31.4983, 1.5), 31.0);
        assert_eq!(top_at(31.5, 1.0), 32.0);
        // a client keeps these down, where a frame edge's margin (0.00104 GUI px) goes up
        assert_eq!(top_at(31.49695, 3.0), 31.0, "0.00305 px below at 3x");
        assert_eq!(top_at(194.4989776611328, 1.0), 194.0, "0.00102 px below at 1x");
        assert_eq!(top_at(583.4969329833984, 3.0), 583.0, "the same label at 3x");
    }

    /// A rich line's tallest whitespace (`space`, export.rs tallest_space) places the line's baseline when it is taller
    /// than every glyph drawn on it, as a client places it by the tallest run (fixtures/text-probe-tabs.luau B*_richsize,
    /// text-probe-richspace.luau)
    #[test]
    fn a_rich_lines_tallest_whitespace_places_its_baseline() {
        let fonts = serde_json::json!([{"file":"Arimo-Regular.ttf","ascender":1854,"descender":-434,"lineGap":67,"sizeUnits":2355,"unitsPerEm":2048,"weight":400}]);
        let baseline = |space: serde_json::Value| {
            let text = serde_json::json!({"size": 24, "runs": [{}, {}], "lines": [{"x": 0, "px": 0, "top": 0, "glyphs": [[0, 43, 0, 21.56059, 0]], "space": space}]});
            super::placements(&text, &fonts, false, 1.0).0[0].baseline
        };
        let own = baseline(serde_json::Value::Null);
        assert_eq!(own, super::ascent(&fonts[0], 21.56059));
        assert_eq!(baseline(serde_json::json!([0, 35.93432, 1])), super::ascent(&fonts[0], 35.93432));
        assert!(baseline(serde_json::json!([0, 35.93432, 1])) > own);
        // whitespace no taller than the glyphs leaves the baseline
        assert_eq!(baseline(serde_json::json!([0, 10.78029, 1])), own);
    }

    #[test]
    fn a_line_stands_on_the_baseline_of_the_label_face() {
        let own = serde_json::json!({"unitsPerEm": 1000, "ascender": 974, "descender": -236, "lineGap": 0});
        let emoji = serde_json::json!({"unitsPerEm": 2048, "ascender": 1900, "descender": -500, "lineGap": 0});
        let text = serde_json::json!({"face": own, "runs": [{"metrics": emoji}, {}]});
        // A fallback glyph of a plain line: the label face's metrics at the glyph's pixel size
        let ppem = 49.0 * 2048.0 / 2400.0;
        let (face, face_ppem) = super::line_face(&text, None, &emoji, ppem);
        assert_eq!(face, &text["face"]);
        assert_eq!(super::font_size(face, face_ppem), super::font_size(&emoji, ppem));
        assert_eq!(super::ascent(face, face_ppem), 39.0);
        assert_eq!(super::ascent(&emoji, ppem), 39.0);
        let tall = serde_json::json!({"unitsPerEm": 1000, "ascender": 700, "descender": -500, "lineGap": 0});
        let text_tall = serde_json::json!({"face": tall});
        let (face, face_ppem) = super::line_face(&text_tall, None, &emoji, ppem);
        assert_eq!(super::ascent(face, face_ppem), 29.0);
        // The face's own glyphs keep their ppem; a rich run uses its `metrics`; old scenes the glyph's face
        assert_eq!(super::line_face(&text, None, &own, 40.0), (&own, 40.0));
        assert_eq!(super::line_face(&text, Some(0), &own, 40.0).0, &text["runs"][0]["metrics"]);
        assert_eq!(super::line_face(&text, Some(1), &own, 40.0), (&own, 40.0));
        assert_eq!(super::line_face(&serde_json::json!({}), None, &emoji, ppem), (&emoji, ppem));
    }

    use super::*;
    use super::super::gradients::gradient_mesh;

    /// A glyph over 100 logical px is rasterized at 100 logical px and drawn on a quad scaled up to its size
    /// (glyphs.rs raster_ppem; LegacyArial, Arimo at 1.5 x the TextSize, at TextSize 68: 102 logical px), its line
    /// placed by its own size; the atlas asks for the same capped glyph. The cap is in logical px: 150 device px at
    /// 1.5x, 200 at 2x, 300 at 3x, 100 at 1x.
    #[test]
    fn large_glyphs_draw_from_a_capped_raster() {
        let fonts = serde_json::json!([{"file":"Arimo-Regular.ttf","ascender":1854,"descender":-434,"lineGap":67,"sizeUnits":2355,"unitsPerEm":2048,"weight":400}]);
        let ppem = |size: f64| ((size + 1.0) * 2048.0 / 2355.0 * 1e5).round() / 1e5;
        for scale in [1.0_f64, 1.5, 2.0, 3.0] {
            // TextSize 68 and 66 in LegacyArial: 102 and 99 logical px
            let (over, under) = ((102.0 * scale).round(), (99.0 * scale).round());
            let cap = 100.0 * scale;
            let text = serde_json::json!({"size":over,"lines":[{"x":0,"px":10,"top":0,"glyphs":[[0,43,0,ppem(over)],[0,44,100,ppem(under)]]}]});
            let (placed, _) = placements(&text, &fonts, false, scale);
            assert_eq!((placed[0].ppem, placed[0].scale), (ppem(cap), over / cap), "{scale}x");
            assert_eq!((placed[1].ppem, placed[1].scale), (ppem(under), 1.0), "{scale}x");
            let node = serde_json::json!({"text": text});
            let scene = serde_json::json!({"fonts": fonts, "nodes": [node], "viewport": {"scale": scale}});
            let wanted: Vec<f64> = crate::glyphs::atlas_entries(&scene).iter().map(|entry| entry.ppem).collect();
            assert_eq!(wanted, vec![ppem(cap), ppem(under)], "{scale}x");
        }
        // The 1.5x cap a471a83 took for every scale drew a phone's 200 and 300 px glyphs soft: they are their own
        let text = serde_json::json!({"size":300,"lines":[{"x":0,"px":10,"top":0,"glyphs":[[0,43,0,ppem(300.0)]]}]});
        assert_eq!(placements(&text, &fonts, false, 3.0).0[0].ppem, ppem(300.0));
    }

    /// A quarter-pixel glyph under a text glow takes its line's exact pen (`pens`, export.rs) for its glow, from the
    /// line's whole pixel; rotated text has none (it draws at its exact pens anyway).
    #[test]
    fn glows_follow_the_exact_pens_of_quarter_pixel_lines() {
        let fonts = serde_json::json!([{"file":"Arimo-Regular.ttf","ascender":1854,"descender":-434,"lineGap":67,"sizeUnits":2355,"unitsPerEm":2048,"weight":400}]);
        let ppem = |size: f64| ((size + 1.0) * 2048.0 / 2355.0 * 1e5).round() / 1e5;
        let quarter = serde_json::json!({"size":30,"subpixel":4,"lines":[{"x":0,"px":10,"top":0,"glyphs":[[0,43,0.25,ppem(30.0)],[0,44,14.5,ppem(30.0)]],"pens":[0.296875,14.453125]}]});
        let (placed, _) = placements(&quarter, &fonts, false, 1.5);
        assert_eq!(placed.iter().map(|p| p.exact).collect::<Vec<_>>(), vec![Some(10.296875), Some(24.453125)]);
        let (placed, _) = placements(&quarter, &fonts, true, 1.5);
        assert!(placed.iter().all(|p| p.exact.is_none()), "rotated text keeps its exact pens in x");
    }

    #[test]
    fn intrinsic_requirements_detect_partial_atlases_even_while_transparent() {
        let fonts = serde_json::json!([{"file":"font.ttf","ascender":900,"descender":-300,"unitsPerEm":1000,"weight":400}]);
        let mut node = serde_json::json!({"culled":true,"strokes":[{"mode":"Contextual","thickness":1.25,"joins":"Miter","transparency":1},{"mode":"Border","thickness":7}],"text":{"weight":700,"transparency":1,"stroke":{"transparency":1},"runs":[{"weight":700,"transparency":1,"stroke":{"thickness":2,"joins":"Bevel","transparency":1}}],"lines":[{"x":0,"top":0,"glyphs":[[0,7,0,20],[0,8,12,20,0],[0,7,25,20]]}]}});
        let requirements = glyph_requirements(&node, &fonts, 1.5);
        let strings: Vec<Vec<_>> = requirements
            .iter()
            .map(|keys| keys.iter().map(|k| k.0.as_str()).collect())
            .collect();
        assert_eq!(
            strings,
            vec![
                vec!["0|20|7|1.796875|miter+b53", "0|20|7|1.796875|miter"],
                vec!["0|20|8|3|bevel+b53", "0|20|8|3|bevel"],
                vec!["0|20|7|0|b53", "0|20|7|0"],
                vec!["0|20|8|0|b53", "0|20|8|0"]
            ]
        );
        let ready = |present: &std::collections::HashSet<GlyphKey>| {
            requirements
                .iter()
                .all(|alternatives| alternatives.iter().any(|key| present.contains(key)))
        };
        let mut present: std::collections::HashSet<_> = requirements
            .iter()
            .map(|keys| keys.last().unwrap().clone())
            .collect();
        assert!(ready(&present));
        present.remove(requirements[0].last().unwrap());
        assert!(!ready(&present));
        present.insert(GlyphKey::new(0, 20.0, 999, 0.0, None));
        assert!(!ready(&present));
        node["text"]["transparency"] = serde_json::json!(0);
        node["strokes"][0]["transparency"] = serde_json::json!(0);
        node["text"]["runs"][0]["stroke"]["transparency"] = serde_json::json!(0);
        assert_eq!(glyph_requirements(&node, &fonts, 1.5), requirements);
    }
    /// Every glyph a stroke is drawn from is in the atlas, those of a stroke 0 px thick or less too, whatever its joins
    #[test]
    fn a_stroke_of_no_thickness_is_drawn_from_the_atlas() {
        let fonts = serde_json::json!([{"file":"font.ttf","ascender":900,"descender":-300,"unitsPerEm":1000,"weight":400}]);
        for joins in ["Round", "Miter", "Bevel"] {
            for thickness in [2.0, 0.001, 0.0, -0.04, -4.0] {
                for tag in [false, true] {
                    let stroke = serde_json::json!({"mode":"Contextual","thickness":thickness,"joins":joins});
                    let mut node = serde_json::json!({"text":{"weight":400,"runs":[{}],"lines":[{"x":0,"top":0,"glyphs":[[0,7,0,20,0]]}]}});
                    if tag {
                        node["text"]["runs"][0]["stroke"] = stroke;
                    } else {
                        node["strokes"] = serde_json::json!([stroke]);
                    }
                    let scene = serde_json::json!({"viewport":{"scale":1.25},"fonts":fonts,"nodes":[node]});
                    let made: Vec<String> = crate::glyphs::atlas_entries(&scene).iter().map(|entry| entry.key()).collect();
                    let (placed, _) = placements(&node["text"], &fonts, false, 1.25);
                    let draws = glyph_draws(&node, &placed, 1.25, false);
                    // (the fill, and the stroke: a UIStroke of no thickness is none)
                    assert_eq!(draws.len(), if tag || thickness > 0.0 { 2 } else { 1 }, "{joins} {thickness} {tag}");
                    for draw in &draws {
                        let keys = glyph_keys(draw.placement, draw.stroke, draw.join);
                        assert!(keys.iter().any(|key| made.contains(&key.0)), "{joins} {thickness}: {keys:?} is not in {made:?}");
                    }
                }
            }
        }
    }
    /// A text with a glow requires each glyph's field too, the key the glyph worker makes it under: the unhinted glyph it
    /// is drawn from without one covers it only in a saved atlas
    #[test]
    fn a_glow_requires_each_glyphs_field() {
        let fonts = serde_json::json!([{"file":"font.ttf","ascender":900,"descender":-300,"unitsPerEm":1000,"weight":400}]);
        let node = serde_json::json!({"shadows":[{"mode":"Text","blur":4}],"text":{"weight":700,"lines":[{"x":0,"top":0,"glyphs":[[0,7,0,20]]}]}});
        let requirements = glyph_requirements(&node, &fonts, 1.5);
        let scene = serde_json::json!({"viewport":{"scale":1.5},"fonts":fonts,"nodes":[node]});
        let made: Vec<String> = crate::glyphs::atlas_entries(&scene).iter().map(|entry| entry.key()).collect();
        assert_eq!(made.len(), 3, "{made:?}");
        for key in &made {
            assert!(requirements.iter().any(|keys| keys[0].0 == *key), "{key} is not required: {requirements:?}");
        }
        assert_eq!(requirements.len(), 3, "{requirements:?}");
    }
    /// Arimo's metrics at S = 54: a scene of today sizes the face with its line gap and says so
    /// (`sizeUnits`); a scene saved before sized it over ascender - descender. Both are 54 px text whose
    /// baseline is the ascender's share of the 55 px line, 1854 * 55 / 2355 = 43.3.
    #[test]
    fn line_gap_faces_keep_their_size_and_baseline() {
        let sized = serde_json::json!({"ascender":1854,"descender":-434,"unitsPerEm":2048,"lineGap":67,"sizeUnits":2355});
        let saved = serde_json::json!({"ascender":1854,"descender":-434,"unitsPerEm":2048,"lineGap":67});
        for (font, units) in [(&sized, 2355.0), (&saved, 2288.0)] {
            let ppem = 55.0 * 2048.0 / units;
            assert_eq!(font_size(font, ppem), 54.0);
            assert_eq!(ascent(font, ppem), 43.0);
        }
        let plain = serde_json::json!({"ascender":984,"descender":-273,"unitsPerEm":1000,"lineGap":0});
        assert_eq!(font_size(&plain, 55.0 * 1000.0 / 1257.0), 54.0);
        assert_eq!(ascent(&plain, 55.0 * 1000.0 / 1257.0), 43.0);
    }
    #[test]
    fn shaped_positions_share_largest_run_baseline() {
        let fonts = serde_json::json!([{"ascender":900,"descender":-300,"unitsPerEm":1000,"lineGap":120,"weight":400},{"ascender":1100,"descender":-100,"unitsPerEm":1000,"lineGap":0,"weight":700}]);
        let text = serde_json::json!({"weight":700,"quadScale":1.025,"runs":[{"weight":400},{"weight":700,"quadScale":1.125}],"lines":[{"x":10.5,"top":20.5,"glyphs":[[0,2,-0.5,20],[1,3,12.6,20,0],[0,4,28.4,21,1]],"runs":[[0,12,27],[1,27,40]]}]});
        for rotated in [false, true] {
            let (p, lines) = placements(&text, &fonts, rotated, 1.5);
            assert_eq!(
                p.iter().map(|p| p.x).collect::<Vec<_>>(),
                [11.0, 24.0, 39.0]
            );
            assert_eq!(p.iter().map(|p| p.bold).collect::<Vec<_>>(), [53, 0, 55]);
            assert_eq!(
                p.iter().map(|p| p.scale).collect::<Vec<_>>(),
                [1.025, 1.025, 1.125]
            );
            assert!(
                p.iter()
                    .all(|p| p.baseline == if rotated { 37.5 } else { 38.0 })
            );
            assert_eq!(lines.len(), 1);
        }
    }
    #[test]
    fn layers_match_javascript_reference_bytes() {
        // The renderer's own composited text layers (straight bytes): overlapping alpha,
        // gradients, and rounded scaled glyph boxes. Re-recorded when the colours at inserted keypoints were
        // mixed in squared space (data/studio/gradient-merged-keypoints.json).
        let expected = [
            2662026509u32,
            3055033453,
            71357829,
            2581579167,
            714099482,
            1610642379,
            3602191052,
            2711954548,
            800183236,
            1694144684,
            642439523,
            3195317902,
            148771211,
            814565329,
            1703440201,
            959622731,
            325914979,
            1306191961,
            3289907091,
            3335622145,
            298326437,
            1698803551,
            2292235431,
            3110273364,
            3284643491,
            348910164,
            3381121946,
            2617896211,
            1161989590,
            223079788,
            3173408142,
            4048249557,
        ];
        let rotated_expected = [
            1671117313u32,
            1320291715,
            2840080190,
            4221556593,
            354281374,
            24627940,
            3851352901,
            2574320196,
            2602682535,
            1768721184,
            1742406586,
            2734577665,
            3184852310,
            2288137896,
            3428783455,
            565701593,
            180701099,
            2019494605,
            3508295478,
            1537056121,
            998832505,
            1180096446,
            270639166,
            2263122573,
            3377668034,
            2345265526,
            3554614404,
            3878634937,
            1984883363,
            707951648,
            4252896473,
            729767932,
        ];
        for seed in 0..32usize {
            let gradient = serde_json::json!({"rotation":(seed*29)%360,"offset":[(seed as i32%3-1) as f64*0.13,(seed as i32%5-2) as f64*0.07],"color":[[0,0.1000,0.5020,1],[0.35,1,0.25,0],[0.8,0,0.7,1],[1,0.8,0,0.3]],"transparency":[[0,0.1],[0.6,0.7],[1,0]]});
            let mut quads = Vec::new();
            for z in 0..3usize {
                let w = 3 + z;
                let h = 2 + z;
                let x = (1 + z * 2) as f64;
                let y = (2 + z) as f64;
                let scaled = (seed + z) % 3 == 0;
                let bounds = if scaled {
                    [x - 1.0, y - 1.0, x + w as f64 + 3.0, y + h as f64 + 2.0]
                } else {
                    [x - 1.0, y - 1.0, x + w as f64 + 1.0, y + h as f64 + 1.0]
                };
                let color = [
                    ((seed * 17 + z * 31) % 256) as f64,
                    ((seed * 23 + z * 7) % 256) as f64,
                    ((seed * 11 + z * 47) % 256) as f64,
                ];
                let alpha = ((seed * 19 + z * 59) % 256) as f64;
                let shade = if (seed + z) % 2 == 0 {
                    Some(gradient_mesh(
                        &gradient,
                        [0.3, 0.7, 12.25, 9.5],
                        color,
                        alpha,
                        bounds,
                    ))
                } else {
                    None
                };
                quads.push(Quad {
                    x,
                    y,
                    w,
                    h,
                    coverage: (0..w * h)
                        .map(|i| ((i * 37 + seed * 13 + z * 51) % 256) as u8)
                        .collect::<Vec<_>>()
                        .into(),
                    bounds,
                    scaled,
                    skew: 0.0,
                    pivot: 0.0,
                    color,
                    alpha,
                    shade,
                    margin: f64::INFINITY,
                });
            }
            let straight = composite(&quads).unwrap();
            assert!(straight[0].straight);
            let hash = straight[0].rgba.iter().fold(2166136261u32, |hash, b| {
                (hash ^ (*b as u32)).wrapping_mul(16777619)
            });
            assert_eq!(hash, expected[seed], "composited layer mismatch, case {seed}");
            // (a shaded quad is rotated_shaded's: rotated_gradient_quads_match_javascript_pixels)
            quads.retain(|q| q.shade.is_none());
            let images = rotated(&quads, [0.9, 0.4, -0.4, 0.9, 3.0, 7.0]).unwrap();
            assert_eq!(images.len(), quads.len());
            let hash = images
                .iter()
                .flat_map(|q| q.rgba.iter())
                .fold(2166136261u32, |hash, b| {
                    (hash ^ (*b as u32)).wrapping_mul(16777619)
                });
            assert_eq!(
                hash, rotated_expected[seed],
                "rotated quad mismatch, case {seed}"
            );
            for (q, image) in quads.iter().zip(images.iter()) {
                assert_eq!(image.opacity, q.alpha / 255.0);
            }
        }
    }
    #[test]
    fn rotated_gradient_quads_match_javascript_pixels() {
        // The renderer's own pixels (straight bytes premultiplied like premul, with the layer's device
        // x, y, w, h), rotation 0.3 rad plus a translation; scaled and skewed quads included.
        let expected: [u32; 32] = [1495076995, 287449467, 2517430059, 3870669258, 3233274853, 1851102066, 3924506131, 2819865301, 1853638147, 3216162636, 319506298, 2786865192, 4189465821, 3463865246, 6873130, 2792295857, 4056852564, 311600991, 1737478797, 4003476319, 587745187, 1956892858, 3682233374, 620606242, 3938794243, 3828374017, 481967131, 2178985366, 2936691607, 1344311495, 3443464211, 96518515];
        let (cos, sin) = (0.3f64.cos(), 0.3f64.sin());
        let m = [cos, sin, -sin, cos, 7.25, -3.5];
        for seed in 0..32usize {
            let gradient = serde_json::json!({"rotation":(seed*29)%360,"offset":[(seed as i32%3-1) as f64*0.13,(seed as i32%5-2) as f64*0.07],"color":[[0,0.1,0.502,1],[0.35,1,0.25,0],[0.8,0,0.7,1],[1,0.8,0,0.3]],"transparency":[[0,0.1],[0.6,0.7],[1,0]]});
            let mut hash = 2166136261u32;
            let mut mix = |v: u32| hash = (hash ^ v).wrapping_mul(16777619);
            for z in 0..3usize {
                if (seed + z) % 2 != 0 {
                    continue;
                }
                let (w, h) = (3 + z, 2 + z);
                let (x, y) = ((1 + z * 2) as f64, (2 + z) as f64);
                let scaled = (seed + z) % 3 == 0;
                let bounds = if scaled {
                    [x - 1.0, y - 1.0, x + w as f64 + 3.0, y + h as f64 + 2.0]
                } else {
                    [x - 1.0, y - 1.0, x + w as f64 + 1.0, y + h as f64 + 1.0]
                };
                let color = [
                    ((seed * 17 + z * 31) % 256) as f64,
                    ((seed * 23 + z * 7) % 256) as f64,
                    ((seed * 11 + z * 47) % 256) as f64,
                ];
                let alpha = ((seed * 19 + z * 59) % 256) as f64;
                let q = Quad {
                    x,
                    y,
                    w,
                    h,
                    coverage: (0..w * h).map(|i| ((i * 37 + seed * 13 + z * 51) % 256) as u8).collect::<Vec<_>>().into(),
                    bounds,
                    scaled,
                    skew: if z == 2 { TEXT_ITALIC_SKEW } else { 0.0 },
                    pivot: 0.0,
                    color,
                    alpha,
                    shade: Some(gradient_mesh(&gradient, [0.3, 0.7, 12.25, 9.5], color, alpha, bounds)),
                    margin: f64::INFINITY,
                };
                let Some(layer) = rotated_shaded(&q, m).unwrap() else { continue };
                assert!(layer.translation_only);
                for v in [layer.x + m[4], layer.y + m[5], layer.w, layer.h] {
                    mix((v as i64 as u32) & 0xff);
                }
                for px in layer.rgba.chunks(4) {
                    for c in px {
                        mix(*c as u32);
                    }
                }
            }
            assert_eq!(hash, expected[seed], "JS rotatedShadedPixels mismatch, case {seed}");
        }
    }

    #[test]
    fn alpha_follows_gpu_twelve_bit_conversion() {
        assert_eq!(gpu8(128.0 / 255.0 * 128.0 / 255.0), 64.0);
        assert_eq!(byte(0.5), 128.0);
        assert_eq!(snap(-0.5), 0.0);
    }
    #[test]
    fn overlapping_glyphs_round_once() {
        let q = Quad {
            x: 1.0,
            y: 1.0,
            w: 1,
            h: 1,
            coverage: vec![255].into(),
            bounds: [0.0, 0.0, 3.0, 3.0],
            scaled: false,
            skew: 0.0,
            pivot: 0.0,
            color: [100.0, 200.0, 50.0],
            alpha: 128.0,
            shade: None,
            margin: f64::INFINITY,
        };
        let layer = composite(&[q.clone(), q.clone()]).unwrap();
        // (straight: the colour stays, alpha 128 + 128 x 127 / 255 = 191.75)
        assert_eq!(&layer[0].rgba[16..20], &[100, 200, 50, 192]);
        assert!(layer[0].straight);
        // One quad: its own colour and A = gpu8(coverage x alpha) exactly, the bytes Studio's straight blend reads
        let one = composite(&[Quad { coverage: vec![77].into(), ..q }]).unwrap();
        assert_eq!(&one[0].rgba[16..20], &[100, 200, 50, gpu8(77.0 / 255.0 * 128.0 / 255.0) as u8]);
    }
    /// A glyph's glow quad lies on whole device pixels with its field stretched over it; a rotated label's stays
    /// exact (fixtures/shadow-probe-glow-pens.luau: SourceSans "I", whose field is 56 x 82 texels from (-22, 56))
    #[test]
    fn a_glow_field_quad_lies_on_whole_pixels() {
        let field = GlyphBitmap { coverage: Arc::from(vec![0u8; 56 * 82]), w: 56, h: 82, left: -22, top: 56, slanted: false, layers: Vec::new() };
        // TextSize 40 at 1.5x (60 px, 15 / 14 px a texel): 0.43 px left of the exact place, 0.14 px taller
        let k = 60.0 / 56.0;
        assert_eq!(field_quad(15.0, 236.0, &field, k, Some(1.5)), [-9.0, 176.0, 51.0, 264.0]);
        let exact = field_quad(15.0, 236.0, &field, k, None);
        assert!((exact[0] - (15.0 - 22.0 * k)).abs() < 1e-12 && (exact[3] - (176.0 + 82.0 * k)).abs() < 1e-12);
        // TextSize 56 at 1.5x: 1.5 px a texel puts every corner on a whole pixel already
        assert_eq!(field_quad(15.0, 236.0, &field, 1.5, Some(1.5)), field_quad(15.0, 236.0, &field, 1.5, None));
        // The last "I" of the same probe's TextSize 27 row: its left edge, 0.0009 px short of halfway, goes up as it does in Studio
        let small = GlyphBitmap { coverage: Arc::from(vec![0u8; 55 * 71]), w: 55, h: 71, left: -24, top: 45, slanted: false, layers: Vec::new() };
        assert_eq!(field_quad(25.734375, 0.0, &small, 40.0 / 34.0, Some(1.5))[0], -2.0);
    }
    /// The step of 1/4096 px at which a text shadow's letter reaches the next pixel, in Studio 0.751: "H" with its Offset at
    /// 1.5 px + (step - 16) / 4096, to the right and down (recordings ui-draw/text-shadow-ties-1x, -15x and -3x)
    #[test]
    fn a_text_shadows_offset_is_rounded_as_an_edge_is() {
        let fonts = serde_json::json!([{"file":"Arimo-Regular.ttf","ascender":1854,"descender":-434,"lineGap":67,"sizeUnits":2355,"unitsPerEm":2048,"weight":400}]);
        // (the letters' pens and their whole pixels)
        let text = serde_json::json!({"size":24,"lines":[{"x":0,"px":0,"top":0,"glyphs":[[0,43,0,20.0],[0,44,10,20.0]],"pens":[0,10.4]}]});
        let at = |scale: f64, offset: [f64; 2]| {
            let (mut placed, _) = placements(&text, &fonts, false, scale);
            let before = (placed[0].x, placed[0].baseline);
            move_letters(&mut placed, offset, scale, false);
            ([placed[0].x - before.0, placed[0].baseline - before.1], placed[1].x)
        };
        for (scale, first) in [(1.0, 12), (1.5, 10), (3.0, 4)] {
            for step in 0..=32 {
                let (offset, whole) = (1.5 + (step - 16) as f64 / 4096.0, if step < first { 1.0 } else { 2.0 });
                assert_eq!((at(scale, [offset, 0.0]).0, at(scale, [0.0, offset]).0), ([whole, 0.0], [0.0, whole]), "step {step} at {scale}x");
            }
        }
        // Each letter by its own pen: 0.25 px moves the one at 10.4 and leaves the one at 0
        assert_eq!(at(1.5, [0.25, 0.0]), ([0.0, 0.0], 11.0));
        assert_eq!(at(1.5, [-0.5, -0.5]), ([0.0, 0.0], 10.0));
        assert_eq!(at(1.5, [-0.625, -0.625]), ([-1.0, -1.0], 10.0));
    }
    /// The part of a field's quad that is drawn (lit_quad) leaves out dark pixels only: every texel past it, and the one the
    /// sampling mixes in at its edge, is past the glow's reach
    #[test]
    fn a_glow_field_is_dark_outside_its_lit_quad() {
        let ink = crate::glyphs::GlyphBitmap { width: 9, rows: 21, left: 0, top: 21, coverage: vec![255; 9 * 21].into(), layers: Vec::new() };
        let made = crate::glyphs::glow_field(&ink);
        let (w, h) = (made.width as usize, made.rows as usize);
        let field = GlyphBitmap { coverage: Arc::from(&made.coverage[..]), w: made.width, h: made.rows, left: made.left, top: made.top, slanted: false, layers: Vec::new() };
        for size in [14.0, 54.0, 56.0, 180.0] {
            for blur in [0.5, 4.0, 16.0, 200.0] {
                let (k, glow) = (size / crate::glyphs::glow_field_texels(size), Glow::new(blur, 1.0, size, size));
                // (the quad in texels, so a pixel is a texel)
                let [x0, y0, x1, y1] = lit_quad([0.0, 0.0, w as f64, h as f64], &field, k, glow.reach);
                assert!(x0 > 0.0 && y0 > 0.0 && x0 < 26.0 && x1 > w as f64 - 26.0 && (x0 - y0).abs() < 1e-9, "size {size}, blur {blur}: {x0}");
                let mut lit = 0;
                for (i, byte) in field.coverage.iter().enumerate() {
                    let (x, y) = ((i % w) as f64 + 0.5, (i / w) as f64 + 0.5);
                    let share = glow.share((0.5 - *byte as f64 / 255.0) * super::super::shadows::GLOW_FIELD_RANGE * k);
                    if x < x0 + 1.0 || y < y0 + 1.0 || x > x1 - 1.0 || y > y1 - 1.0 {
                        assert_eq!(share, 0.0, "size {size}, blur {blur}, texel {x}, {y}");
                    }
                    lit += (share > 0.0) as usize;
                }
                assert!(lit > 0);
            }
        }
    }
    /// A turned label's glow quads are drawn in device space (field_glow): each pixel whose centre lies in the turned
    /// quad samples the field once at that centre (shadow-probe-text's turned label, sim client 0.747: 14 px > 2
    /// levels -> 0 at 1.5x, 7 -> 0 at 1x, where the glow was made unturned and resampled under the turn)
    #[test]
    fn a_turned_glow_quad_covers_the_pixels_whose_centres_it_holds() {
        // A quarter turn about (10, 0): the 4 x 2 quad covers device x 8..10, y 0..4, each centre a texel centre
        let mut hits = Vec::new();
        turned_pixels([0.0, 0.0, 4.0, 2.0], [0.0, 1.0, -1.0, 0.0, 10.0, 0.0], |px, py, x, y| hits.push((px, py, x, y)));
        assert_eq!(hits.len(), 8);
        for (px, py, x, y) in &hits {
            assert!((8..10).contains(px) && (0..4).contains(py));
            assert_eq!((*x, *y), (*py as f64 + 0.5, 10.0 - (*px as f64 + 0.5)));
        }
        // 20 degrees off the grid: exactly the centres inside, each once
        let (c, s) = (20f64.to_radians().cos(), 20f64.to_radians().sin());
        let m = [c, s, -s, c, 31.3, 7.7];
        let quad = [2.25, -3.5, 40.75, 18.0];
        let mut seen = std::collections::HashSet::new();
        turned_pixels(quad, m, |px, py, x, y| {
            assert!(seen.insert((px, py)));
            let (cx, cy) = (px as f64 + 0.5, py as f64 + 0.5);
            assert!(((m[0] * x + m[2] * y + m[4]) - cx).abs() < 1e-9 && ((m[1] * x + m[3] * y + m[5]) - cy).abs() < 1e-9);
        });
        let inside = |cx: f64, cy: f64| {
            let (dx, dy) = (cx - m[4], cy - m[5]);
            let (x, y) = (c * dx + s * dy, -s * dx + c * dy);
            x >= quad[0] && x < quad[2] && y >= quad[1] && y < quad[3]
        };
        let brute = (-40..80).flat_map(|py| (-40..80).map(move |px| (px, py))).filter(|(px, py)| inside(*px as f64 + 0.5, *py as f64 + 0.5)).count();
        assert_eq!(seen.len(), brute);
    }
    /// What a white glow draws: by the edge of a glyph's ink it is lit, past the end of the glyph's field it is dark. From
    /// the field (data/studio/text-glow.json has the strength), and while there is none from the coverage of glyphs of two
    /// sizes, each with its own field's end
    #[test]
    fn a_glow_ends_where_its_glyphs_field_does() {
        let fonts = serde_json::json!([{"file":"Arimo-Regular.ttf","ascender":1854,"descender":-434,"lineGap":67,"sizeUnits":2355,"unitsPerEm":2048,"weight":400}]);
        let ppem = |size: f64| (size + 1.0) * 2048.0 / 2355.0;
        let glow = |size: f64, glyphs: Value, assets: &AssetStore, blur: f64, scale: f64| {
            let node = serde_json::json!({"text":{"size":size,"lines":[{"x":0,"px":10,"top":0,"glyphs":glyphs}]}});
            let quads = text_shadow(&node, &fonts, assets, scale, [255.0; 3], 1.0, blur, [0.0; 2], None).unwrap();
            assert_eq!(quads.len(), 1);
            quads.into_iter().next().unwrap()
        };
        // The level of the pixel at `x` in the layer's middle row, or in the row the glyphs share
        let level = |quad: &TextQuad, x: usize, row: usize| {
            let k = (row * quad.width as usize + (x as f64 - quad.x) as usize) * 4;
            assert_eq!(quad.rgba[k], quad.rgba[k + 3], "white, premultiplied");
            quad.rgba[k] as f64
        };
        // A field of a straight edge: ink left of texel 28, at 112 px 2 px a texel. The glow ends 45 px from the edge
        let mut assets = AssetStore::new(std::env::temp_dir(), true);
        let field: Vec<u8> = (0..56 * 16).map(|k| (128.0 + 5.1 * (27.5 - (k % 56) as f64)).floor().clamp(0.0, 255.0) as u8).collect();
        let key = GlyphKey::new(0, crate::glyphs::glow_field_ppem(&fonts[0], 112.0), 43, 0.0, Some(&crate::glyphs::field_style(None)));
        assets.deliver_coverage_page("glyph-page:0:1", serde_json::json!([{"key":[key.0],"x":0,"y":0,"w":56,"h":16,"left":0,"top":16}]), 56, &field);
        // (a text's size is in device pixels at every device scale, its glow's strength too)
        let [_, quad] = [1.5, 1.0].map(|scale| {
            let quad = glow(112.0, serde_json::json!([[0, 43, 0, ppem(112.0)]]), &assets, 40.0 * scale, scale);
            for x in [60, 70, 90, 110] {
                let expected = 255.0 * Glow::new(40.0, scale, 112.0, 112.0).share(x as f64 + 0.5 - 66.0);
                assert!((level(&quad, x, 16) - expected).abs() <= 3.0, "{x} at {scale}: {} for {expected}", level(&quad, x, 16));
            }
            quad
        });
        assert!(level(&quad, 66, 16) > 60.0 && level(&quad, 112, 16) == 0.0);
        // Solid glyphs 4 px wide of texts of 7 and 64 px, whose glows can go 4.6 and 25.7 px far
        let mut assets = AssetStore::new(std::env::temp_dir(), true);
        let glyphs = serde_json::json!([[0, 43, 0, ppem(7.0)], [0, 44, 100, ppem(64.0)]]);
        let (placed, _) = placements(&serde_json::json!({"size":64,"lines":[{"x":0,"px":10,"top":0,"glyphs":glyphs}]}), &fonts, false, 1.0);
        let rows: Vec<Value> = placed.iter().map(|p| serde_json::json!({"key":[unhinted_keys(p)[0].0],"x":0,"y":0,"w":4,"h":4,"left":0,"top":4})).collect();
        assets.deliver_glyph_page("glyph-page:0:1", Value::Array(rows));
        let quad = glow(64.0, glyphs, &assets, 12.0, 1.0);
        let row = quad.height as usize / 2;
        assert!(level(&quad, 14, row) > 0.0 && level(&quad, 20, row) == 0.0, "the small glyph");
        assert!(quad.x > 0.0, "the layer starts where the small glyph's glow ends, not the large one's: {}", quad.x);
        assert!(level(&quad, 104, row) > 0.0, "the large glyph");
    }
    /// An underline's glow is as strong as the letters', by the label's text size and not by its own run's: the peaks of the
    /// glow of a run of 40 and one of 14 in labels of 12, 20 and 30, BlurRadius 4 at a device scale of 1 (Studio 0.751,
    /// recording ui-draw/text-glow-lines-uiscale)
    #[test]
    fn a_lines_glow_is_as_strong_as_its_labels_size() {
        let fonts = serde_json::json!([{"ascender":900,"descender":-300,"unitsPerEm":1000,"lineGap":0,"weight":700}]);
        let assets = AssetStore::new(std::env::temp_dir(), true);
        for (run, peaks) in [(40.0, [85, 124, 140]), (14.0, [80, 117, 132])] {
            let node = serde_json::json!({"text":{"size":run,"runs":[{"underline":true}],"lines":[{
                "x":0,"px":0,"top":0,"shown":0,"glyphs":[[0,2,0,(run + 1.0) / 1.2,0]],"runs":[[0,0,90]],"ends":[90]
            }]}});
            for (label, peak) in [12.0, 20.0, 30.0].into_iter().zip(peaks) {
                let quads = text_shadow(&node, &fonts, &assets, 1.0, [255.0; 3], 1.0, 4.0, [0.0; 2], Some(label)).unwrap();
                let drawn = quads[0].rgba.iter().skip(3).step_by(4).max().unwrap();
                assert!(drawn.abs_diff(peak) <= 1, "a run of {run} in a label of {label}: {drawn}, Studio {peak}");
            }
        }
    }
    /// A font row without metrics puts its glyphs nowhere and makes them huge: under a blur past any limit they are left out,
    /// and the text's other glyph glows as it does alone. A glyph of a font that is only huge is an error
    #[test]
    fn a_glyph_that_is_nowhere_has_no_glow() {
        let fonts = serde_json::json!([
            {"file":"Arimo-Regular.ttf","ascender":1854,"descender":-434,"lineGap":67,"sizeUnits":2355,"unitsPerEm":2048,"weight":400},
            {"file":"Broken.ttf","ascender":0,"descender":0,"lineGap":0,"sizeUnits":2355,"weight":400},
            {"file":"Huge.ttf","ascender":1,"descender":0,"lineGap":0,"sizeUnits":2355,"weight":400}
        ]);
        let glow = |glyphs: &[[u32; 3]]| {
            let lines: Vec<Value> = glyphs.iter().map(|[font, glyph, top]| serde_json::json!({"x":0,"px":10,"top":top,"glyphs":[[font, glyph, 0, 20.0]]})).collect();
            let node = serde_json::json!({"text":{"size":20,"lines":lines}});
            let (placed, _) = placements(&node["text"], &fonts, false, 1.0);
            let rows: Vec<Value> = placed.iter().map(|p| serde_json::json!({"key":[unhinted_keys(p)[0].0],"x":0,"y":0,"w":4,"h":4,"left":0,"top":4})).collect();
            let mut assets = AssetStore::new(std::env::temp_dir(), true);
            assets.deliver_glyph_page("glyph-page:0:1", Value::Array(rows));
            text_shadow(&node, &fonts, &assets, 1.0, [255.0; 3], 1.0, 100_000.0, [0.0; 2], None).map(|quads| quads.iter().map(|q| (q.x, q.y, q.width, q.height, q.rgba.to_vec())).collect::<Vec<_>>())
        };
        let alone = glow(&[[0, 43, 0]]).unwrap();
        assert_eq!(alone.len(), 1);
        assert_eq!(glow(&[[0, 43, 0], [1, 44, 40]]).unwrap(), alone);
        assert_eq!(glow(&[[1, 44, 40]]).unwrap(), []);
        assert_eq!(glow(&[[2, 45, 0]]).unwrap_err().0, "text layer exceeds allocation limit");
    }
    /// No glow for an empty line or a clear shadow
    #[test]
    fn an_empty_line_or_a_clear_shadow_has_no_glow() {
        assert!(decoration_glow([0.0, 0.0, 0.0, 3.0], LineGlow::new(4.0, 1.0, 20.0), 255).unwrap().4.is_empty());
        assert!(decoration_glow([0.0, 0.0, 30.0, 3.0], LineGlow::new(4.0, 1.0, 20.0), 0).unwrap().4.is_empty());
    }
    /// A line with an end that is nowhere has no glow, and one past what a text may have is an error
    #[test]
    fn a_line_that_is_nowhere_has_no_glow() {
        for (side, value) in [(1, f64::NAN), (3, f64::NEG_INFINITY), (3, f64::INFINITY), (0, f64::NEG_INFINITY), (2, f64::NAN)] {
            let mut rect = [0.0, 0.0, 31.0, 3.0];
            rect[side] = value;
            assert!(decoration_glow(rect, LineGlow::new(4.0, 1.0, 20.0), 255).unwrap().4.is_empty(), "{side}: {value}");
        }
        assert!(decoration_glow([0.0, 0.0, 1e12, 1e12], LineGlow::new(4.0, 1.0, 20.0), 255).is_err());
    }
    /// No bitmap larger than a text may have is allocated: not a buffer's, and not a mark's, an underline's or a
    /// strikethrough's of a font so large that its lines alone are past it
    #[test]
    fn a_bitmap_past_the_limit_is_an_error() {
        assert_eq!(Pixels::of(1 << 13, 1 << 13).unwrap().filled(1, 1u8).len(), 1 << 26);
        for (w, h) in [((1 << 13) + 1, 1 << 13), (usize::MAX, 2), (1 << 40, 1 << 40)] {
            assert_eq!(Pixels::of(w, h).unwrap_err().0, "text layer exceeds allocation limit");
        }
        let fonts = serde_json::json!([{"ascender":900,"descender":-300,"unitsPerEm":1000,"lineGap":0,"weight":400}]);
        for run in [serde_json::json!({"mark":{"color":[0,1,0]}}), serde_json::json!({"underline":true}), serde_json::json!({"strike":true})] {
            let node = serde_json::json!({"rect":[0,0,10,10],"text":{"runs":[run],"lines":[{"x":0,"top":0,"glyphs":[[0,2,0,1e9,0]],"runs":[[0,0,1e9]]}]}});
            let error = quads(&node, &fonts, &AssetStore::new(std::env::temp_dir(), true), 1.0).map(|quads| quads.len()).unwrap_err();
            assert_eq!(error.0, "text layer exceeds allocation limit");
        }
    }
    /// A line's glow takes its exact thickness: at 1.5x a 30 px text's lines are 1.5 px, the underline drawn 1 px
    /// thick and the strikethrough 2 (fixtures/shadow-probe-glow-marks.luau, TextSize 20 and 50)
    #[test]
    fn a_line_glows_from_its_exact_thickness() {
        let fonts = serde_json::json!([{"ascender":900,"descender":-300,"unitsPerEm":1000,"lineGap":0,"weight":400}]);
        let ppem = 31.0 * 1000.0 / 1200.0;
        let text = serde_json::json!({"runs":[{"underline":true,"strike":true,"mark":{"color":[0,1,0]}}],"lines":[{"x":10,"top":20,"glyphs":[[0,2,0,ppem,0]],"runs":[[0,0,40]]}]});
        let (_, lines) = placements(&text, &fonts, false, 1.5);
        let found = decorations(&text, &fonts, &lines, 1.5);
        let kinds: Vec<Decoration> = found.iter().map(|d| d.kind).collect();
        assert_eq!(kinds, [Decoration::Mark, Decoration::Underline, Decoration::Strike]);
        let (mark, under, strike) = (&found[0], &found[1], &found[2]);
        assert_eq!(mark.rect, mark.exact);
        assert_eq!((under.rect[3] - under.rect[1], under.exact[3] - under.exact[1]), (1.0, 1.5));
        assert_eq!(under.rect[3], under.exact[3]);
        assert_eq!((strike.rect[3] - strike.rect[1], strike.exact[3] - strike.exact[1]), (2.0, 1.5));
        assert_eq!(strike.rect[1], strike.exact[1]);
        assert!(found.iter().all(|d| d.run == 0 && (d.k - 30.0 / 56.0).abs() < 1e-12));
        // and its exact end, where the line itself ends on a whole pixel
        let mut ended = text.clone();
        ended["lines"][0]["ends"] = serde_json::json!([39.625]);
        let (_, lines) = placements(&ended, &fonts, false, 1.5);
        for (ended, d) in decorations(&ended, &fonts, &lines, 1.5).iter().zip(&found).skip(1) {
            assert_eq!((ended.rect, ended.exact[0], ended.exact[2]), (d.rect, d.exact[0], d.exact[2] - 0.375));
        }
    }
    /// The pixel rows of underlines and strikethroughs in Studio (data/studio/text-lines.json): TextSize 8 to 100, at device
    /// scales where their thickness is a part of a pixel
    #[test]
    fn a_line_is_as_thick_as_in_studio() {
        let file = crate::native_dir().join("../data/studio/text-lines.json");
        let recorded: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let fonts = serde_json::json!([{"ascender":900,"descender":-300,"unitsPerEm":1000,"lineGap":0,"weight":400}]);
        let mut wrong = Vec::new();
        for take in recorded["takes"].as_array().unwrap() {
            let scale = take["scale"].as_f64().unwrap();
            for kind in ["underline", "strike"] {
                let rows = take[kind].as_array().unwrap();
                assert_eq!(rows.len(), 93);
                for (text_size, row) in (8..).zip(rows) {
                    let size = (f64::from(text_size) * scale).floor();
                    let text = serde_json::json!({"runs":[{kind:true}],"lines":[{"x":0,"top":0,"glyphs":[[0,2,0,(size + 1.0) / 1.2,0]],"runs":[[0,0,10]]}]});
                    let (_, lines) = placements(&text, &fonts, false, scale);
                    let line = decorations(&text, &fonts, &lines, scale).remove(0).rect;
                    if [line[1], line[3]] != [0, 1].map(|i| row[i].as_f64().unwrap()) {
                        wrong.push(format!("{kind} {text_size} at {scale}: {} to {}, not {row}", line[1], line[3]));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} lines: {wrong:?}", wrong.len());
    }
    /// Studio's pixels in the glow of underlines and strikethroughs that no letter is near (data/studio/text-glow-lines.json),
    /// white on black: across the middle and past the ends and corners of long and short lines, at device scales of 1, 1.5,
    /// 2 and 3
    #[test]
    fn a_lines_glow_has_studios_pixels() {
        let file = crate::native_dir().join("../data/studio/text-glow-lines.json");
        let recorded: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
        let fonts = serde_json::json!([{"ascender":900,"descender":-300,"unitsPerEm":1000,"lineGap":0,"weight":700}]);
        let assets = AssetStore::new(std::env::temp_dir(), true);
        let mut wrong = std::collections::BTreeMap::new();
        for line in recorded["lines"].as_array().unwrap() {
            let [scale, text_size, blur, width] = ["scale", "textSize", "blur", "width"].map(|key| line[key].as_f64().unwrap());
            let strike = line["strike"] == true;
            let size = (text_size * scale).floor();
            // (a letter the line doesn't show holds its place)
            let node = serde_json::json!({"text":{"size":size,"runs":[{"underline":!strike,"strike":strike}],"lines":[{
                "x":0,"px":0,"top":0,"shown":0,"glyphs":[[0,2,0,(size + 1.0) / 1.2,0]],"runs":[[0,0,(width + 0.5).floor()]],"ends":[width]
            }]}});
            let quads = text_shadow(&node, &fonts, &assets, scale, [255.0; 3], 1.0, blur * scale, [0.0; 2], None).unwrap();
            assert_eq!(quads.len(), 1);
            let (quad, thick) = (&quads[0], (text_size / 20.0).ceil() * scale);
            let middle = if strike { (size / 2.0).ceil() + 1.0 + thick / 2.0 } else { size - thick / 2.0 };
            let count = wrong.entry((scale * 100.0) as u32).or_insert((0, 0));
            for pixel in line["pixels"].as_array().unwrap() {
                let [x, y, level] = [0, 1, 2].map(|i| pixel[i].as_f64().unwrap());
                let (i, j) = (x - 0.5 - quad.x, y + middle - 0.5 - quad.y);
                assert_eq!((i.fract(), j.fract()), (0.0, 0.0), "{line}");
                let inside = i >= 0.0 && j >= 0.0 && i < f64::from(quad.width) && j < f64::from(quad.height);
                let drawn = if inside { quad.rgba[(j as usize * quad.width as usize + i as usize) * 4 + 3] } else { 0 };
                let off = (f64::from(drawn) - level).abs();
                (count.0, count.1) = (count.0 + usize::from(off > 1.0), count.1 + 1);
            }
        }
        assert_eq!(wrong.keys().copied().collect::<Vec<_>>(), [100, 150, 200, 300]);
        assert!(wrong.values().all(|(off, _)| *off == 0), "pixels more than a level off, and of how many, by scale: {wrong:?}");
    }
    #[test]
    fn coverage_distances_place_the_edge_within_a_pixel() {
        let d = coverage_distances(&[255.0; 16], 4, 4, 3).unwrap();
        let at = |x: usize, y: usize| d[y * 10 + x];
        assert_eq!(at(0, 4), 2.5);
        assert_eq!(at(3, 4), -0.5);
        assert_eq!(at(4, 4), -1.5);
        assert!((at(0, 0) - (18.0f64.sqrt() - 0.5)).abs() < 1e-9);
        // The left column a quarter covered: the edge is a quarter pixel into it
        let mut soft = [255.0; 16];
        for row in 0..4 {
            soft[row * 4] = 63.75;
        }
        let d = coverage_distances(&soft, 4, 4, 3).unwrap();
        assert!((d[4 * 10 + 3] - 0.25).abs() < 1e-9);
        assert!((d[4 * 10 + 1] - 2.25).abs() < 1e-9);
        assert!((d[4 * 10 + 4] + 0.75).abs() < 1e-9);
    }
    #[test]
    fn text_takes_the_gradient_at_its_pixel() {
        let g = serde_json::json!({"color":[[0,1,0,0],[0.5,0,1,0],[1,0,0,1]],"transparency":[[0,0],[1,0]]});
        let shade = gradient_mesh(
            &g,
            [0.0, 0.0, 10.0, 10.0],
            [255.0; 3],
            255.0,
            [0.0, 0.0, 10.0, 10.0],
        );
        let q = Quad {
            x: 0.0,
            y: 0.0,
            w: 1,
            h: 1,
            coverage: vec![255].into(),
            bounds: [0.0, 0.0, 10.0, 10.0],
            scaled: false,
            skew: 0.0,
            pivot: 0.0,
            color: [255.0; 3],
            alpha: 255.0,
            shade: Some(shade),
            margin: f64::INFINITY,
        };
        assert_eq!(shading(&q, 5.0, 5.0, 255.0), [0.0, 255.0, 0.0, 255.0]);
    }
    /// A plan's layers as a frame draws them, a composite's pixels made and stored
    fn drawn_layers(cache: &mut TextLayerCache, plan: TextPlan) -> Vec<TextQuad> {
        match plan {
            TextPlan::Layers(layers) => layers,
            TextPlan::Composite { layout, pixels, store } => {
                let rgba: Arc<[u8]> = (pixels.job())().into();
                cache.store(store, &pixels, rgba.clone());
                vec![layer_quad(layout, rgba)]
            }
        }
    }
    fn layer_bits(layers: &[TextQuad]) -> Vec<(u64, u64, u32, u32, Vec<u8>)> {
        layers.iter().map(|l| (l.x.to_bits(), l.y.to_bits(), l.width, l.height, l.rgba.to_vec())).collect()
    }
    /// A text whose pens lie between whole px (quarter px pens) is laid out once: moved by whole px it comes from the node
    /// cache, its layer moved; at another fraction of a px it is laid out anew. Each equals a fresh layout.
    #[test]
    fn text_between_whole_pixels_reuses_its_layout_moved_by_whole_pixels() {
        let assets = AssetStore::new(std::env::temp_dir().join("r-interface-text-pen-phase"), true);
        let fonts = serde_json::json!([{"ascender": 900, "descender": -300, "unitsPerEm": 1000, "lineGap": 0, "weight": 400}]);
        let ppem = 31.0 * 1000.0 / 1200.0;
        let node_at = |x: f64| {
            serde_json::json!({
                "rect": [x, 20.0, 100.0, 60.0],
                "strokes": [],
                "text": {
                    "color": [1.0, 1.0, 1.0],
                    "transparency": 1.0,
                    "runs": [{"mark": {"color": [0.2, 0.8, 0.4], "transparency": 0.3}}],
                    "lines": [
                        {"x": x, "px": x, "top": 20.0, "glyphs": [[0, 2, 0.0, ppem, 0.0]], "runs": [[0, 0, 40]]},
                        {"x": x + 3.5, "px": x + 3.5, "top": 52.0, "glyphs": [[0, 2, 0.0, ppem, 0.0]], "runs": [[0, 0, 27]]}
                    ]
                }
            })
        };
        let render = |cache: &mut TextLayerCache, node: &serde_json::Value| {
            let plan = cache.plan_with(node, &fonts, &assets, 1.0, true).unwrap();
            layer_bits(&drawn_layers(cache, plan))
        };
        let mut cache = TextLayerCache::default();
        let first = render(&mut cache, &node_at(10.25));
        assert!(!first.is_empty() && first[0].4.iter().any(|v| *v != 0));
        assert_eq!(first, render(&mut TextLayerCache::default(), &node_at(10.25)));
        let moved = render(&mut cache, &node_at(37.25));
        assert_eq!(cache.node_hits, 1, "moved by whole px: from the node cache");
        assert_eq!(moved, render(&mut TextLayerCache::default(), &node_at(37.25)));
        let other = render(&mut cache, &node_at(37.5));
        assert_eq!(cache.node_hits, 1, "another fraction of a px is laid out anew");
        assert_eq!(other, render(&mut TextLayerCache::default(), &node_at(37.5)));
    }
    /// A text node_key refuses (a gradient) or whose quads do not translate with its pens (off the 1/256 px grid) is
    /// laid out once and then found by the exact key, equal to a fresh layout; a change to any input lays it out anew.
    #[test]
    fn unchanged_gradient_and_off_grid_texts_come_from_the_exact_memo() {
        let assets = AssetStore::new(std::env::temp_dir().join("r-interface-text-exact-memo"), true);
        let fonts = serde_json::json!([{"ascender": 900, "descender": -300, "unitsPerEm": 1000, "lineGap": 0, "weight": 400}]);
        let ppem = 31.0 * 1000.0 / 1200.0;
        let node_at = |x: f64, gradient: serde_json::Value| {
            serde_json::json!({
                "rect": [x, 20.0, 100.0, 60.0],
                "strokes": [],
                "gradient": gradient,
                "text": {
                    "color": [1.0, 1.0, 1.0],
                    "transparency": 1.0,
                    "runs": [{"mark": {"color": [0.2, 0.8, 0.4], "transparency": 0.3}}],
                    "lines": [
                        {"x": x, "px": x, "top": 20.0, "glyphs": [[0, 2, 0.0, ppem, 0.0]], "runs": [[0, 0, 40]]},
                        {"x": x + 3.5, "px": x + 3.5, "top": 52.0, "glyphs": [[0, 2, 0.0, ppem, 0.0]], "runs": [[0, 0, 27]]}
                    ]
                }
            })
        };
        let render = |cache: &mut TextLayerCache, node: &serde_json::Value, exact: bool| {
            let plan = cache.plan_with(node, &fonts, &assets, 1.5, exact).unwrap();
            layer_bits(&drawn_layers(cache, plan))
        };
        let gradient = serde_json::json!({"color": [[0, 1, 0, 0], [1, 0, 0, 1]], "transparency": [[0, 0], [1, 0]], "rotation": 0, "offset": [0, 0]});
        let cases = [node_at(10.0, gradient.clone()), node_at(10.3, serde_json::Value::Null)];
        assert!(node_key(&cases[0], 1.5).is_none(), "node_key refuses a gradient");
        assert!(node_key(&cases[1], 1.5).is_none(), "node_key refuses pens off the 1/256 px grid");
        let mut cache = TextLayerCache::default();
        for (i, node) in cases.iter().enumerate() {
            let first = render(&mut cache, node, true);
            assert!(!first.is_empty() && first[0].4.iter().any(|v| *v != 0));
            let again = render(&mut cache, node, true);
            assert_eq!((cache.node_hits, cache.exact_hits), (i as u64 + 1, i as u64 + 1), "case {i}: found by the exact key");
            assert_eq!(again, first);
            assert_eq!(again, render(&mut TextLayerCache::default(), node, false), "case {i}: equal to a fresh layout");
        }
        // Any input changed: laid out anew (and equal to a fresh layout)
        let hits = cache.node_hits;
        let mut changed = Vec::new();
        let mut rect = cases[0].clone();
        rect["rect"][1] = serde_json::json!(21.0);
        changed.push(rect);
        let mut shaded = cases[0].clone();
        shaded["gradient"]["rotation"] = serde_json::json!(90);
        changed.push(shaded);
        let mut colored = cases[1].clone();
        colored["text"]["runs"][0]["mark"]["color"][0] = serde_json::json!(0.3);
        changed.push(colored);
        let mut moved_line = cases[1].clone();
        moved_line["text"]["lines"][1]["px"] = serde_json::json!(13.9);
        changed.push(moved_line);
        let mut stroked = cases[1].clone();
        stroked["strokes"] = serde_json::json!([{"mode": "Border", "thickness": 1}]);
        changed.push(stroked);
        for node in &changed {
            let out = render(&mut cache, node, true);
            assert_eq!(cache.node_hits, hits, "a changed input misses");
            assert_eq!(out, render(&mut TextLayerCache::default(), node, false));
        }
        assert!(changed.iter().all(|node| exact_key(node, 1.5) != exact_key(&cases[0], 1.5)));
        // Another device scale misses; the switch off (`exact = false`) finds nothing
        let _ = render(&mut cache, &cases[1], true);
        assert_eq!(cache.node_hits, hits + 1);
        let _ = cache.plan_with(&cases[1], &fonts, &assets, 2.0, true).unwrap();
        assert_eq!(cache.node_hits, hits + 1, "another device scale misses");
        let mut off = TextLayerCache::default();
        let _ = render(&mut off, &cases[0], false);
        let _ = render(&mut off, &cases[0], false);
        assert_eq!(off.node_hits, 0);
    }
    /// A bold text drawn from its plain glyph (the fallback key) keeps no node entry: when its bold glyph arrives it is
    /// drawn from that, as a fresh layout is; a text drawn from its own keys keeps its entry through the arrival
    #[test]
    fn a_text_drawn_from_a_fallback_glyph_is_laid_out_again_when_its_glyph_arrives() {
        let fonts = serde_json::json!([{"ascender": 900, "descender": -300, "unitsPerEm": 1000, "lineGap": 0, "weight": 400}]);
        let node = |weight: f64, glyph: u32| {
            serde_json::json!({
                "rect": [10.0, 20.0, 100.0, 60.0],
                "strokes": [],
                "text": {
                    "color": [1.0, 1.0, 1.0],
                    "weight": weight,
                    "lines": [{"x": 10.0, "px": 10.0, "top": 20.0, "glyphs": [[0, glyph, 0.0, 18.0]]}]
                }
            })
        };
        let (bold, plain) = (node(700.0, 41), node(400.0, 42));
        let keys = |n: &serde_json::Value| {
            let (placements, _) = placements(&n["text"], &fonts, false, 1.0);
            glyph_keys(&placements[0], 0.0, None)
        };
        let bold_keys = keys(&bold);
        assert_eq!(bold_keys.len(), 2, "a synthetic bold glyph and its plain fallback");
        let row = |key: &GlyphKey, w: u32| serde_json::json!({"key": key.0.split('|').collect::<Vec<_>>(), "x": 0, "y": 0, "w": w, "h": 2, "left": 0, "top": 2});
        let mut assets = AssetStore::new(std::env::temp_dir().join("r-interface-text-fallback"), true);
        assets.deliver_glyph_page("glyph-page:0:1", serde_json::json!([row(&bold_keys[1], 2), row(&keys(&plain)[0], 3)]));
        let render = |cache: &mut TextLayerCache, assets: &AssetStore, n: &serde_json::Value| {
            let plan = cache.plan_with(n, &fonts, assets, 1.0, true).unwrap();
            layer_bits(&drawn_layers(cache, plan))
        };
        let mut cache = TextLayerCache::default();
        let frame = |cache: &mut TextLayerCache, assets: &AssetStore| {
            let inputs = cache.inputs_changed(&fonts, assets.text_revision(), assets.glyph_arrivals());
            cache.begin_frame(inputs);
            inputs
        };
        frame(&mut cache, &assets);
        let before = render(&mut cache, &assets, &bold);
        let _ = render(&mut cache, &assets, &plain);
        assert_eq!(cache.nodes.values().flatten().count(), 1, "the plain text's entry alone");
        assets.deliver_glyph_page("glyph-page:0:2", serde_json::json!([row(&bold_keys[0], 1)]));
        assert_eq!(frame(&mut cache, &assets), TextInputs::Arrived);
        let hits = cache.node_hits;
        let after = render(&mut cache, &assets, &bold);
        assert_eq!(after, render(&mut TextLayerCache::default(), &assets, &bold), "equal to a fresh layout");
        assert_ne!(after, before, "drawn from the bold glyph that arrived");
        let _ = render(&mut cache, &assets, &plain);
        assert_eq!(cache.node_hits, hits + 1, "the plain text's entry outlived the arrival");
    }
    #[test]
    fn text_layer_cache_keeps_node_entries_across_device_scales() {
        let assets = AssetStore::new(std::env::temp_dir().join("r-interface-text-multi-scale"), true);
        let fonts = serde_json::json!([{
            "ascender": 900,
            "descender": -300,
            "unitsPerEm": 1000,
            "lineGap": 0,
            "weight": 400
        }]);
        let ppem = 31.0 * 1000.0 / 1200.0;
        let node = serde_json::json!({
            "rect": [10.0, 20.0, 100.0, 30.0],
            "strokes": [],
            "text": {
                "color": [1.0, 1.0, 1.0],
                "transparency": 1.0,
                "runs": [{"mark": {"color": [0.2, 0.8, 0.4], "transparency": 0.0}}],
                "lines": [{
                    "x": 10.0,
                    "px": 10.0,
                    "top": 20.0,
                    "glyphs": [[0, 2, 0.0, ppem, 0.0]],
                    "runs": [[0, 0, 40]]
                }]
            }
        });
        let render = |cache: &mut TextLayerCache, scale: f64| {
            let plan = cache.plan_with(&node, &fonts, &assets, scale, true).unwrap();
            drawn_layers(cache, plan)
        };
        // Alternating between two device scales keeps distinct node cache entries for both scales
        let mut multi = TextLayerCache::default();
        let a1 = render(&mut multi, 1.5);
        let b1 = render(&mut multi, 1.4511719);
        assert!(!a1.is_empty() && !b1.is_empty());
        assert_eq!(multi.node_hits, 0);
        assert_eq!(multi.nodes.values().flatten().count(), 2);
        let a2 = render(&mut multi, 1.5);
        let b2 = render(&mut multi, 1.4511719);
        assert_eq!(multi.node_hits, 2);
        assert_eq!(
            (a1[0].x, a1[0].y, a1[0].width, a1[0].height, &*a1[0].rgba),
            (a2[0].x, a2[0].y, a2[0].width, a2[0].height, &*a2[0].rgba)
        );
        assert_eq!(
            (b1[0].x, b1[0].y, b1[0].width, b1[0].height, &*b1[0].rgba),
            (b2[0].x, b2[0].y, b2[0].width, b2[0].height, &*b2[0].rgba)
        );
    }
}
