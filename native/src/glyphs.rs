//! Glyph atlases in process: FreeType 2.14.2 compiled into the crate (build.rs) through
//! glyphs/r_interface_glyph.c, the C port of tools/glyphs/rasterize.py, so no Python is needed for glyphs.
//! The coverage bitmaps, atlas packing and JSON are byte-identical to the Python pipeline's.
//!
//! - [`atlas_entries`]: the glyphs a scene draws
//! - [`Rasterizer`]: one FreeType library with its open faces and a bitmap cache; not shared between
//!   threads (FreeType objects are not thread-safe), each thread can own one
//! - [`Atlas`] / [`write_atlas`]: the shelf-packed RGBA atlas and its glyphs.json

use std::collections::HashMap;
use std::ffi::{c_int, c_long, c_uint, c_void};
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

use anyhow::{Context, Result, bail};
use serde_json::Value;

/// The atlas width and the empty column / row after every glyph
pub const ATLAS_WIDTH: u32 = 2048;
pub const PADDING: u32 = 1;

#[repr(C)]
struct RInterfaceGlyph {
    width: c_int,
    rows: c_int,
    left: c_int,
    top: c_int,
    buffer: *mut u8,
}

unsafe extern "C" {
    fn r_interface_glyph_context_new() -> *mut c_void;
    fn r_interface_glyph_context_free(context: *mut c_void);
    fn r_interface_glyph_version(context: *mut c_void, major: *mut c_int, minor: *mut c_int, patch: *mut c_int);
    fn r_interface_glyph_face_open_borrowed(context: *mut c_void, bytes: *const u8, length: usize) -> *mut c_void;
    fn r_interface_glyph_face_close(face: *mut c_void);
    fn r_interface_glyph_render(
        face: *mut c_void,
        ppem: f64,
        glyph: c_uint,
        stroke_px: f64,
        join: c_int,
        bold: c_long,
        light: c_int,
        shift: c_long,
        out: *mut RInterfaceGlyph,
    ) -> c_int;
    fn r_interface_glyph_free(buffer: *mut u8);
    fn r_interface_glyph_layers(
        face: *mut c_void,
        glyph: c_uint,
        maximum: c_int,
        glyphs: *mut c_uint,
        rgba: *mut u8,
        foreground: *mut c_int,
    ) -> c_int;
    #[cfg(test)]
    fn r_interface_glyph_face_units(face: *mut c_void, real_units: *mut c_long, height_units: *mut c_long);
}

/// `Number.prototype.toString()` of `value` (shortest round-trip digits, JS exponent rules).
pub fn js_number_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    if value < 0.0 {
        return format!("-{}", js_number_string(-value));
    }
    // Rust's `{:e}` prints the shortest round-trip digits: "d[.ddd]e<exp>"
    let formatted = format!("{value:e}");
    let (mantissa, exponent) = formatted.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    let digits: String = mantissa.chars().filter(|c| *c != '.').collect();
    let k = digits.len() as i32;
    let n = exponent + 1;
    if k <= n && n <= 21 {
        format!("{digits}{}", "0".repeat((n - k) as usize))
    } else if 0 < n && n <= 21 {
        format!("{}.{}", &digits[..n as usize], &digits[n as usize..])
    } else if -6 < n && n <= 0 {
        format!("0.{}{digits}", "0".repeat((-n) as usize))
    } else {
        let sign = if n - 1 < 0 { '-' } else { '+' };
        let power = (n - 1).abs();
        if k == 1 { format!("{digits}e{sign}{power}") } else { format!("{}.{}e{sign}{power}", &digits[..1], &digits[1..]) }
    }
}

/// A JSON number as `JSON.stringify` writes it: integral values without a fraction.
pub fn js_json_number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        Value::from(value as i64)
    } else {
        serde_json::Number::from_f64(value).map(Value::Number).unwrap_or(Value::Null)
    }
}

/// A scene field's number: null (a NaN metric, as the export writes it) is 0, anything else that is no number NaN.
fn to_number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Null) => 0.0,
        Some(Value::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// JS truthiness of an optional JSON value.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_f64().is_some_and(|value| value != 0.0 && !value.is_nan()),
        Some(Value::String(text)) => !text.is_empty(),
        Some(_) => true,
    }
}

/// `value[index]` of a JS array with a JSON number index (undefined unless an integral index in range).
fn index<'a>(items: &'a [Value], position: &Value) -> Option<&'a Value> {
    let position = position.as_f64()?;
    if position < 0.0 || position.fract() != 0.0 {
        return None;
    }
    items.get(position as usize)
}

fn as_array(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

/// JS `Math.round`: nearest integer, ties toward +infinity.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// One glyph variant a scene draws
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasEntry {
    pub font_file: String,
    pub ppem: f64,
    pub glyph: u32,
    pub stroke_px: f64,
    pub font_index: u32,
    pub style: Option<String>,
}

impl AtlasEntry {
    /// The atlas JSON key joined with "|": `fontIndex|ppem|glyphId|strokePx[|style]`
    pub fn key(&self) -> String {
        let mut key = format!(
            "{}|{}|{}|{}",
            self.font_index,
            js_number_string(self.ppem),
            self.glyph,
            js_number_string(self.stroke_px)
        );
        if let Some(style) = &self.style {
            key.push('|');
            key.push_str(style);
        }
        key
    }

    /// The atlas JSON key `[fontIndex, ppem, glyphId, strokePx(, style)]`
    pub fn key_json(&self) -> Value {
        let mut key = vec![
            Value::from(self.font_index),
            js_json_number(self.ppem),
            Value::from(self.glyph),
            js_json_number(self.stroke_px),
        ];
        if let Some(style) = &self.style {
            key.push(Value::from(style.clone()));
        }
        Value::Array(key)
    }
}

/// A text UIStroke's reach: floor(10 t) / 10 physical px truncated to 26.6, at most TEXT_STROKE_REACH. The tenths are
/// the thickness's tenths of a GUI px times the device scale, each product in float32: f32(f32(10 x thickness) x
/// scale). The order decides thicknesses whose device tenths are whole in exact arithmetic: ScaledSize 0.07 x 30 is
/// f32 2.0999999, 21 tenths of a GUI px, 63 at 3x (6.3 px) where f32(2.0999999 x 30) gives 62; 0.04 x 30 stays at 35
/// (sim client 0.747, fixtures/stroke-probe-scaledui.luau and -scaledui2.luau: all 84 labels at 1x, 1.5x, 2x and 3x).
pub fn text_stroke_radius(thickness: f64, scale: f64) -> f64 {
    let fround = |value: f64| value as f32 as f64;
    let tenths = fround(fround(fround(thickness) * 10.0) * fround(scale));
    let radius = (tenths.floor() / 10.0 * 64.0).floor() / 64.0;
    if radius > TEXT_STROKE_REACH { TEXT_STROKE_REACH } else { radius }
}

/// The most a text UIStroke reaches past its glyphs, in device px: a client draws Thickness 9, 12 and 13 at 3x
/// (27 to 39 px) and 13 at 2x (26 px) 25.5 px out, at TextSize 48, 72, 96 and 120 alike, and every thickness up to
/// 24 px as given (fixtures/stroke-text-probe-cap.luau, stroke-text-a)
pub const TEXT_STROKE_REACH: f64 = 25.5;

/// "miter" / "bevel", round (None) otherwise
fn text_stroke_join(stroke: &Value) -> Option<&'static str> {
    let joins = stroke.get("joins");
    let text = match joins {
        Some(Value::String(text)) if !text.is_empty() => text.to_lowercase(),
        _ => String::new(),
    };
    match text.as_str() {
        "miter" => Some("miter"),
        "bevel" => Some("bevel"),
        _ => None,
    }
}

/// How much a client thickens a glyph at `ppem` for a weight its family has no file of, both ways, in 1/64 px: what FreeType's
/// FT_GlyphSlot_Embolden (ftsynth.c, 2.13 on) adds, 0x0AAA / 0x10000 of the whole-pixel ppem, a 24th of the em. Measured (sim
/// client 0.751, ui-text/text-synthetic-bold: ten families, TextSize 9 to 40, `<b>`, `<font weight>` and FontFace alike; Antique's
/// letters exact at all nine sizes). Studio 0.747 added S / 32 px.
pub(crate) fn bold_strength(ppem: f64) -> f64 {
    let whole = (((ppem * 64.0).round() + 32.0) / 64.0).floor();
    (whole * 2730.0 / 1024.0).floor().max(0.0)
}

/// `bold_strength` when a weight of 600 or more is asked of a lighter face, else 0
pub(crate) fn text_bold_strength(text: &Value, run: Option<&Value>, font: &Value, ppem: f64) -> f64 {
    let requested = match run {
        Some(run) => match run.get("weight") {
            Some(weight) if !weight.is_null() => to_number(Some(weight)),
            _ => {
                if truthy(run.get("bold")) {
                    700.0
                } else {
                    400.0
                }
            }
        },
        None => to_number(text.get("weight")),
    };
    let face_weight = run
        .filter(|run| truthy(Some(run)))
        .and_then(|run| run.get("face"))
        .filter(|face| truthy(Some(face)))
        .and_then(|face| face.get("weight"))
        .filter(|weight| weight.is_number())
        .map(|weight| to_number(Some(weight)))
        .unwrap_or_else(|| to_number(font.get("weight")));
    if !(requested >= 600.0) || !(face_weight < 600.0) {
        return 0.0;
    }
    bold_strength(ppem)
}

/// The largest glyph the client rasterizes, in logical px (S of the ppem over the device scale). Measured (Roblox
/// 0.747 client, fixtures/text-probe-large.luau and -large2.luau): Arimo, SourceSans and FredokaOne glyphs up to 100
/// logical px (TextSize 100: 150 device px at 1.5x, 200 at 2x, 300 at 3x) are drawn from their own hinted rasters;
/// LegacyArial's (Arimo at 1.5 x the TextSize) from TextSize 68 on (102 logical px) are drawn soft on both axes, a
/// raster of the cap resampled over the glyph's full size.
pub const GLYPH_RASTER_CAP: f64 = 100.0;

/// The ppem a scene glyph at `ppem` is rasterized at, and the factor its quad is scaled by, at device scale `scale`:
/// over `GLYPH_RASTER_CAP` logical px (its whole device px), the cap's ppem and size / cap (about the pen, like a
/// fractional size's quad); else its own and 1. The atlas (`atlas_entries`) and the renderer (render/text.rs
/// placements) both go through it.
pub(crate) fn raster_ppem(font: &Value, ppem: f64, scale: f64) -> (f64, f64) {
    let size_units = match font.get("sizeUnits") {
        Some(units) if units.is_number() => to_number(Some(units)),
        _ => to_number(font.get("ascender")) - to_number(font.get("descender")),
    };
    let units_per_em = to_number(font.get("unitsPerEm"));
    let size = js_round(ppem * size_units / units_per_em) - 1.0;
    let cap = (GLYPH_RASTER_CAP * scale).round();
    if !(size > cap) || !(size_units > 0.0) || !(cap > 0.0) {
        return (ppem, 1.0);
    }
    (((cap + 1.0) * units_per_em / size_units * 1e5).round() / 1e5, size / cap)
}

/// The quarter-pixel phase of a glyph's pen in a text drawn at quarter pixels (`subpixel`: 4), None in
/// a scene saved before (whole-pixel pens, fully hinted glyphs). render/text.rs reads it the same way.
pub(crate) fn text_quarter(text: &Value, x: Option<&Value>, rotated: bool) -> Option<u8> {
    if text.get("subpixel").and_then(Value::as_f64) != Some(4.0) {
        return None;
    }
    if rotated {
        return Some(0);
    }
    let x = x.and_then(Value::as_f64).unwrap_or(0.0);
    Some((((x - x.floor()) * 4.0 + 0.5).floor() as u8) & 3)
}

/// The field a glyph of a BillboardGui's text is drawn from: the ppem of its master (`field_style`), the device px a texel
/// covers, and the factor its strokes are scaled by. None for other text, and for the flat text a billboard draws up to 33 px.
/// `text.field` (engine/export.rs) is the factor TextScaled text is drawn scaled by, its glyphs laid out at TextSize 100, and 1 for
/// text of a fixed size. Measured (Roblox client 0.751 at device scales 1 and 1.5, a white-on-black billboard, sizes 6 to 100 px
/// and 400): text of px 33 and less is a ScreenGui's, pixel for pixel; from 34 it is drawn from the glyph's distance field (`glow_field`), px 34 to 55 from the master of
/// TextSize 34 and px 56 on from the one of 56, each rasterized a size larger. TextScaled text is drawn at the next multiple of 6
/// GUI px and scaled down to its size, its outlines too: that larger size picks the raster or the master (54.2 px, 36.1 GUI px at
/// 1.5, comes from the master of 56, as text of 63 px does).
pub(crate) fn billboard_field(text: &Value, font: &Value, ppem: f64, scale: f64) -> Option<(f64, f64, f64)> {
    let (size, drawn, _) = billboard_size(text, font, ppem, scale)?;
    let master = if drawn < 56.0 { 34.0 } else { 56.0 };
    (drawn >= 34.0).then(|| (size_ppem(font, master), size / master, size / drawn))
}
/// The raster small TextScaled text in a BillboardGui is drawn from, as (its ppem, the factor its quad is scaled by): the glyph at
/// the TextSize that is the next multiple of 6 GUI px, while that is up to 33 device px (`billboard_field` from there on). Its
/// quad is a fractional size's (render/text.rs `placed_quad`), at the exact pen. Measured (Roblox client 0.751): 15.3 GUI px come
/// from 18, 19.8 from 24 and 25.6 from 30, at device scales 1 and 1.5.
pub(crate) fn billboard_raster(text: &Value, font: &Value, ppem: f64, scale: f64) -> Option<(f64, f64)> {
    let (size, drawn, scaled) = billboard_size(text, font, ppem, scale)?;
    (scaled && drawn < 34.0).then(|| (size_ppem(font, drawn), size / drawn))
}
/// The device px a BillboardGui's text is, the size its letters are drawn at before they are scaled to it, and whether they are
fn billboard_size(text: &Value, font: &Value, ppem: f64, scale: f64) -> Option<(f64, f64, bool)> {
    let by = text.get("field").and_then(Value::as_f64).filter(|by| *by > 0.0)?;
    let (upem, units) = (font.get("unitsPerEm").and_then(Value::as_f64).unwrap_or(1.0), crate::render::text::size_units(font));
    // (the ppem of S px spreads over S + 1: render/text.rs font_size)
    let size = ((ppem / by * units / upem).round() - 1.0) * by;
    let scaled = by != 1.0;
    let drawn = if scaled { ((size / scale / 6.0).ceil() * 6.0 * scale).floor() } else { size };
    (size > 0.0).then_some((size, drawn, scaled))
}
/// The ppem of a font at `size` px
fn size_ppem(font: &Value, size: f64) -> f64 {
    (size + 1.0) * font.get("unitsPerEm").and_then(Value::as_f64).unwrap_or(1.0) / crate::render::text::size_units(font)
}

/// The style token of a glyph rasterized without hinting: the glyphs under a text shadow's glow (a
/// UIShadow with Mode = Text and a BlurRadius), which Studio draws from the unhinted outline
pub const UNHINTED: &str = "u";
/// `style` with the unhinted token
pub fn unhinted_style(style: Option<&str>) -> String {
    match style.filter(|style| !style.is_empty()) {
        Some(style) => format!("{style}+{UNHINTED}"),
        None => UNHINTED.to_string(),
    }
}
/// The style token of a glyph's glow field: the 8-bit distance field Studio draws a text shadow's glow from
/// (render/text.rs text_shadow), rasterized at the field's master size (glow_field_ppem)
pub const FIELD: &str = "f";
/// The texels a glow field reaches past the glyph's ink (its bytes saturate 25 texels from the edge)
pub const FIELD_PAD: i32 = 26;
/// `style` with the field token
pub fn field_style(style: Option<&str>) -> String {
    match style.filter(|style| !style.is_empty()) {
        Some(style) => format!("{style}+{FIELD}"),
        None => FIELD.to_string(),
    }
}
/// The texels a text size of the field that a glyph of `size` device pixels glows from. 56 in Studio 0.747
/// (fixtures/shadow-probe-field-l.luau, notes/images.md) and in 0.751 from 56 pixels on; below, the glows of 0.751 end
/// as far out as from a field of 34 (fitted to data/studio/text-glow.json; 54 pixels do, 56 do not)
pub fn glow_field_texels(size: f64) -> f64 {
    if size < 56.0 { 34.0 } else { 56.0 }
}
/// The ppem of the field's master for a glyph of `size` device pixels: the glyph at a TextSize of glow_field_texels (the
/// text size + 1 rule of render/text.rs font_size)
pub fn glow_field_ppem(font: &Value, size: f64) -> f64 {
    let upem = font.get("unitsPerEm").and_then(Value::as_f64).unwrap_or(1.0);
    (glow_field_texels(size) + 1.0) * upem / crate::render::text::size_units(font)
}
/// The neighbours a field's seeds are looked for at, (row, column) steps in this order (a tie keeps the first)
const FIELD_NEIGHBOURS: [(i32, i32); 8] = [(0, 1), (1, 0), (1, 1), (1, -1), (0, -1), (-1, 0), (-1, -1), (-1, 1)];
/// A glow field's bytes from the glyph's unhinted coverage at the master size, Studio 0.747's texture: the texels
/// are the coverage's pixels (the glyph's origin on a texel corner) with FIELD_PAD more on every side. A pixel is
/// inside when its coverage is at least 0.5. Each pixel next to one of the other kind (8 neighbours) is seeded
/// with the nearest point where the coverage, linearly interpolated towards that neighbour, crosses 0.5; the
/// seeds spread by two 8SSEDT sweeps (each pixel keeps the nearest point a neighbour holds); the byte is
/// floor(128 + 5.1 d), d the distance to the pixel's point, positive inside. Read back from Studio's glows
/// (fixtures/shadow-probe-field-l, -o, -a): 882 of 882, 955 of 955 and 1163 of 1169 texels.
pub fn glow_field(coverage: &GlyphBitmap) -> GlyphBitmap {
    if coverage.width == 0 || coverage.rows == 0 {
        return GlyphBitmap { width: 0, rows: 0, left: 0, top: 0, coverage: Box::new([]), layers: Vec::new() };
    }
    let pad = FIELD_PAD as usize;
    let (bw, bh) = (coverage.width as usize, coverage.rows as usize);
    let (w, h) = (bw + 2 * pad, bh + 2 * pad);
    let mut a = vec![0.0f64; w * h];
    for row in 0..bh {
        for column in 0..bw {
            a[(row + pad) * w + column + pad] = coverage.coverage[row * bw + column] as f64 / 255.0;
        }
    }
    let inside: Vec<bool> = a.iter().map(|v| *v >= 0.5).collect();
    let mut point = vec![(f64::NAN, f64::NAN); w * h];
    let mut distance = vec![f64::INFINITY; w * h];
    for i in 0..h {
        for j in 0..w {
            let k = i * w + j;
            for (di, dj) in FIELD_NEIGHBOURS {
                let (ii, jj) = (i as i32 + di, j as i32 + dj);
                if ii < 0 || jj < 0 || ii >= h as i32 || jj >= w as i32 {
                    continue;
                }
                let q = ii as usize * w + jj as usize;
                if inside[k] == inside[q] {
                    continue;
                }
                let t = (0.5 - a[k]) / (a[q] - a[k]);
                let (x, y) = (j as f64 + dj as f64 * t, i as f64 + di as f64 * t);
                let d = (x - j as f64).hypot(y - i as f64);
                if d < distance[k] {
                    distance[k] = d;
                    point[k] = (x, y);
                }
            }
        }
    }
    let relax = |i: usize, j: usize, ni: i64, nj: i64, point: &mut Vec<(f64, f64)>, distance: &mut Vec<f64>| {
        if ni < 0 || nj < 0 || ni >= h as i64 || nj >= w as i64 {
            return;
        }
        let (x, y) = point[ni as usize * w + nj as usize];
        if x.is_nan() {
            return;
        }
        let d = (x - j as f64).hypot(y - i as f64);
        let k = i * w + j;
        if d < distance[k] {
            distance[k] = d;
            point[k] = (x, y);
        }
    };
    for i in 0..h {
        let ii = i as i64;
        for j in 0..w {
            let jj = j as i64;
            relax(i, j, ii, jj - 1, &mut point, &mut distance);
            relax(i, j, ii - 1, jj, &mut point, &mut distance);
            relax(i, j, ii - 1, jj - 1, &mut point, &mut distance);
            relax(i, j, ii - 1, jj + 1, &mut point, &mut distance);
        }
        for j in (0..w).rev() {
            relax(i, j, ii, j as i64 + 1, &mut point, &mut distance);
        }
    }
    for i in (0..h).rev() {
        let ii = i as i64;
        for j in (0..w).rev() {
            let jj = j as i64;
            relax(i, j, ii, jj + 1, &mut point, &mut distance);
            relax(i, j, ii + 1, jj, &mut point, &mut distance);
            relax(i, j, ii + 1, jj + 1, &mut point, &mut distance);
            relax(i, j, ii + 1, jj - 1, &mut point, &mut distance);
        }
        for j in 0..w {
            relax(i, j, ii, j as i64 - 1, &mut point, &mut distance);
        }
    }
    let bytes: Vec<u8> = (0..w * h)
        .map(|k| {
            let d = if inside[k] { distance[k] } else { -distance[k] };
            (128.0 + 5.1 * d).floor().clamp(0.0, 255.0) as u8
        })
        .collect();
    GlyphBitmap {
        width: w as u32,
        rows: h as u32,
        left: coverage.left - FIELD_PAD,
        top: coverage.top + FIELD_PAD,
        coverage: bytes.into(),
        layers: Vec::new(),
    }
}
/// Whether a node draws a text shadow's glow (render/text.rs text_shadow)
pub fn text_glow(node: &Value) -> bool {
    as_array(node.get("shadows")).iter().any(|shadow| {
        shadow.get("mode").and_then(Value::as_str) == Some("Text")
            && shadow.get("blur").and_then(Value::as_f64).is_some_and(|blur| blur > 0.0)
    })
}

pub(crate) fn text_glyph_style(join: Option<&str>, bold: f64, quarter: Option<u8>) -> Option<String> {
    let bold = (bold != 0.0 && !bold.is_nan()).then(|| format!("b{}", js_number_string(bold)));
    let quarter = quarter.map(|quarter| format!("q{quarter}"));
    let parts: Vec<String> = join.map(str::to_string).into_iter().chain(bold).chain(quarter).collect();
    if parts.is_empty() { None } else { Some(parts.join("+")) }
}

/// The glyphs a scene draws, in order (the first insertion of a key keeps its position). Stroked
/// variants: every Contextual UIStroke for the glyphs of runs without a `<stroke>` tag, the run's own
/// `<stroke>` otherwise.
///
/// A stroked glyph in a scene without `viewport` and a null stroke get no stroked variant. Glyph rows whose font index, glyph id or ppem is not a number are
/// skipped (the Python rasterizer rejects them).
pub fn atlas_entries(scene: &Value) -> Vec<AtlasEntry> {
    let fonts = as_array(scene.get("fonts"));
    // (the scale the text was laid out at: `glyphScale` with `--glyph-scale`, else the device scale)
    let viewport = scene.get("viewport");
    let scale = match viewport.and_then(|viewport| viewport.get("glyphScale")).and_then(Value::as_f64) {
        Some(glyph_scale) if glyph_scale.is_finite() && glyph_scale > 0.0 => glyph_scale,
        _ => to_number(viewport.and_then(|viewport| viewport.get("scale"))),
    };
    let mut entries: Vec<AtlasEntry> = Vec::new();
    let mut positions: HashMap<String, usize> = HashMap::new();
    let mut want = |entry: AtlasEntry| {
        let key = entry.key();
        match positions.get(&key) {
            Some(&position) => entries[position] = entry,
            None => {
                positions.insert(key, entries.len());
                entries.push(entry);
            }
        }
    };
    for node in as_array(scene.get("nodes")) {
        let Some(text) = node.get("text").filter(|text| truthy(Some(text))) else {
            continue;
        };
        let strokes: Vec<&Value> = as_array(node.get("strokes"))
            .iter()
            .filter(|stroke| stroke.get("mode").and_then(Value::as_str) == Some("Contextual"))
            .collect();
        let runs = as_array(text.get("runs"));
        let glow = text_glow(node);
        for line in as_array(text.get("lines")) {
            let copies = as_array(line.get("copies"));
            for (row_index, row) in as_array(line.get("glyphs")).iter().enumerate() {
                let Some(row) = row.as_array() else {
                    continue;
                };
                let (Some(font_index), Some(glyph), Some(ppem)) = (row.first(), row.get(1), row.get(3)) else {
                    continue;
                };
                let Some(font) = index(fonts, font_index).filter(|font| font.is_object()) else {
                    continue;
                };
                let Some(file) = font.get("file").and_then(Value::as_str).filter(|file| !file.is_empty()) else {
                    continue;
                };
                let (Some(font_index), Some(glyph), Some(ppem)) = (
                    font_index.as_u64().and_then(|value| u32::try_from(value).ok()),
                    glyph.as_u64().and_then(|value| u32::try_from(value).ok()),
                    ppem.as_f64(),
                ) else {
                    continue;
                };
                let run = row.get(4).and_then(|position| index(runs, position)).filter(|run| truthy(Some(run)));
                let field = billboard_field(text, font, ppem, scale).map(|(master, ..)| master);
                let small = billboard_raster(text, font, ppem, scale).is_some();
                // (a glyph over the raster cap: the cap's raster, `raster_ppem`)
                let (ppem, enlarged) = crate::render::text::drawn_ppem(text, run, font, ppem, scale);
                if let Some(master) = field {
                    want(AtlasEntry {
                        font_file: file.to_string(),
                        ppem: master,
                        glyph,
                        stroke_px: 0.0,
                        font_index,
                        style: Some(field_style(text_glyph_style(None, text_bold_strength(text, run, font, master), None).as_deref())),
                    });
                    if !glow {
                        continue;
                    }
                }
                let bold = text_bold_strength(text, run, font, ppem);
                let quarter = text_quarter(text, row.get(2), small || node.get("matrix").is_some_and(Value::is_array));
                want(AtlasEntry {
                    font_file: file.to_string(),
                    ppem,
                    glyph,
                    stroke_px: 0.0,
                    font_index,
                    style: text_glyph_style(None, bold, quarter),
                });
                if glow {
                    want(AtlasEntry {
                        font_file: file.to_string(),
                        ppem,
                        glyph,
                        stroke_px: 0.0,
                        font_index,
                        style: Some(unhinted_style(text_glyph_style(None, bold, quarter).as_deref())),
                    });
                    // The glow's field, at its master size
                    let master = glow_field_ppem(font, crate::render::text::font_size(font, ppem) * enlarged);
                    want(AtlasEntry {
                        font_file: file.to_string(),
                        ppem: master,
                        glyph,
                        stroke_px: 0.0,
                        font_index,
                        style: Some(field_style(text_glyph_style(None, text_bold_strength(text, run, font, master), None).as_deref())),
                    });
                }
                // The legacy TextStroke copies of a tied pen that round another way (export.rs `tie_step`)
                for copy in copies.iter().filter(|copy| copy.get(0).and_then(Value::as_u64) == Some(row_index as u64)) {
                    for side in 1..=2 {
                        let quarter = text_quarter(text, copy.get(side), false);
                        want(AtlasEntry {
                            font_file: file.to_string(),
                            ppem,
                            glyph,
                            stroke_px: 0.0,
                            font_index,
                            style: text_glyph_style(None, bold, quarter),
                        });
                    }
                }
                let tag = run.and_then(|run| run.get("stroke")).filter(|tag| truthy(Some(tag)));
                let chosen: Vec<&Value> = match tag {
                    Some(tag) => vec![tag],
                    None => strokes.clone(),
                };
                for stroke in chosen {
                    let px = text_stroke_radius(to_number(stroke.get("thickness")), scale);
                    if px > 0.0 {
                        want(AtlasEntry {
                            font_file: file.to_string(),
                            ppem,
                            glyph,
                            stroke_px: px,
                            font_index,
                            style: text_glyph_style(text_stroke_join(stroke), bold, quarter),
                        });
                    }
                }
            }
        }
    }
    entries
}

/// One glyph's coverage (8-bit, `width * rows`, tightly packed) and its bitmap origin. A colour glyph
/// (COLR layers: the emoji fonts) has no coverage of its own but `layers`, bottom first.
#[derive(Debug)]
pub struct GlyphBitmap {
    pub width: u32,
    pub rows: u32,
    pub left: i32,
    pub top: i32,
    pub coverage: Box<[u8]>,
    pub layers: Vec<GlyphLayer>,
}

/// A colour glyph's layer: a plain glyph's coverage drawn in its palette colour (straight RGBA), or in the
/// text colour when `foreground`
#[derive(Debug)]
pub struct GlyphLayer {
    pub bitmap: Arc<GlyphBitmap>,
    pub color: [u8; 4],
    pub foreground: bool,
}

/// A colour glyph's layers: (layer glyph, RGBA, foreground)
type Layers = Arc<[(u32, [u8; 4], bool)]>;

/// (join, bold strength, quarter) of "miter+b108+q2"; join 0 is round
fn parse_style(style: Option<&str>) -> (c_int, i64, Option<u8>) {
    let (mut join, mut bold, mut quarter) = (0, 0i64, None);
    for token in style.unwrap_or("").split('+') {
        match token {
            "miter" => join = 1,
            "bevel" => join = 2,
            "q0" => quarter = Some(0),
            "q1" => quarter = Some(1),
            "q2" => quarter = Some(2),
            "q3" => quarter = Some(3),
            _ => {
                if let Some(digits) = token.strip_prefix('b') {
                    if !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) {
                        bold = digits.parse().unwrap_or(i64::MAX);
                    }
                }
            }
        }
    }
    (join, bold, quarter)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: Option<SystemTime>,
}

fn stamp(path: &str) -> Option<Stamp> {
    let metadata = std::fs::metadata(path).ok()?;
    Some(Stamp { size: metadata.len(), modified: metadata.modified().ok() })
}

/// (ppem bits, glyph, stroke bits, style) within one font file
type BitmapKey = (u64, u32, u64, Option<String>);

/// Owns an open `RInterfaceFace` borrowing a pinned `Arc<[u8]>` font buffer; `Drop` closes the FreeType
/// face strictly before `_bytes` is dropped so the borrowed pointer is always valid.
struct FaceHandle {
    face: *mut c_void,
    _bytes: Arc<[u8]>,
}

impl Drop for FaceHandle {
    fn drop(&mut self) {
        if !self.face.is_null() {
            unsafe { r_interface_glyph_face_close(self.face) };
            self.face = std::ptr::null_mut();
        }
    }
}

struct Font {
    handle: FaceHandle,
    stamp: Option<Stamp>,
    bitmaps: HashMap<BitmapKey, Arc<GlyphBitmap>>,
    layers: HashMap<u32, Layers>,
}

/// Rasterized glyph bitmaps are kept up to this many coverage bytes (then the cache starts over)
const BITMAP_CACHE_BYTES: usize = 256 * 1024 * 1024;

/// FreeType with its open faces and a bitmap cache keyed like the physical atlas key (file, ppem,
/// glyph, strokePx, style). A font's faces and bitmaps are dropped when its file's size or
/// modification time changes. Not `Sync`: FreeType objects belong to one thread at a time.
pub struct Rasterizer {
    context: *mut c_void,
    fonts: HashMap<String, Font>,
    bytes: usize,
    version: String,
}

// The library and its faces are only used through &mut self
unsafe impl Send for Rasterizer {}

impl Rasterizer {
    pub fn new() -> Result<Rasterizer> {
        let context = unsafe { r_interface_glyph_context_new() };
        if context.is_null() {
            bail!("FreeType initialization failed");
        }
        let (mut major, mut minor, mut patch) = (0, 0, 0);
        unsafe { r_interface_glyph_version(context, &mut major, &mut minor, &mut patch) };
        Ok(Rasterizer { context, fonts: HashMap::new(), bytes: 0, version: format!("{major}.{minor}.{patch}") })
    }

    fn close_font(&mut self, file: &str) {
        if let Some(font) = self.fonts.remove(file) {
            self.bytes -= font.bitmaps.values().map(|bitmap| bitmap.coverage.len()).sum::<usize>();
            drop(font);
        }
    }

    /// Drops a font's face and bitmaps when its file changed since it was opened.
    pub fn refresh(&mut self, file: &str) {
        if let Some(font) = self.fonts.get(file) {
            if stamp(file) != font.stamp {
                self.close_font(file);
            }
        }
    }

    fn font(&mut self, file: &str) -> Result<&mut Font> {
        if !self.fonts.contains_key(file) {
            let before = stamp(file);
            let bytes: Arc<[u8]> = std::fs::read(file).with_context(|| format!("cannot open font {file}"))?.into();
            let face = unsafe { r_interface_glyph_face_open_borrowed(self.context, bytes.as_ptr(), bytes.len()) };
            if face.is_null() {
                bail!("FreeType cannot open font {file}");
            }
            self.fonts.insert(
                file.to_string(),
                Font {
                    handle: FaceHandle { face, _bytes: bytes },
                    stamp: before,
                    bitmaps: HashMap::new(),
                    layers: HashMap::new(),
                },
            );
        }
        Ok(self.fonts.get_mut(file).unwrap())
    }

    /// A glyph's COLR layers (empty when it is not a colour glyph)
    fn color_layers(&mut self, file: &str, glyph: u32) -> Result<Layers> {
        let font = self.font(file)?;
        if let Some(layers) = font.layers.get(&glyph) {
            return Ok(layers.clone());
        }
        let count = unsafe { r_interface_glyph_layers(font.handle.face, glyph, 0, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        let count = count.max(0) as usize;
        let mut glyphs = vec![0 as c_uint; count];
        let mut rgba = vec![0u8; count * 4];
        let mut foreground = vec![0 as c_int; count];
        if count > 0 {
            unsafe {
                r_interface_glyph_layers(font.handle.face, glyph, count as c_int, glyphs.as_mut_ptr(), rgba.as_mut_ptr(), foreground.as_mut_ptr())
            };
        }
        let layers: Layers = (0..count)
            .map(|index| (glyphs[index], [rgba[index * 4], rgba[index * 4 + 1], rgba[index * 4 + 2], rgba[index * 4 + 3]], foreground[index] != 0))
            .collect();
        font.layers.insert(glyph, layers.clone());
        Ok(layers)
    }

    /// One glyph's coverage for the request `[file, ppem, glyph, strokePx, style]`. A glyph
    /// FreeType cannot load or stroke is empty; a font that cannot be opened or sized is an error.
    /// A colour glyph's fill is its layers, each rasterized as a plain glyph without the style's synthetic
    /// bold (Studio draws an emoji the same under a bold weight, fixtures/text-probe-emoji.luau
    /// "Bold"); its stroked variants are the base glyph's outline, which a COLR font leaves empty, so a
    /// UIStroke draws nothing around it (as in Studio, "Stroke").
    pub fn glyph(&mut self, file: &str, ppem: f64, glyph: u32, stroke_px: f64, style: Option<&str>) -> Result<Arc<GlyphBitmap>> {
        let key: BitmapKey = (ppem.to_bits(), glyph, stroke_px.to_bits(), style.map(str::to_string));
        if let Some(found) = self.fonts.get(file).and_then(|font| font.bitmaps.get(&key)) {
            return Ok(found.clone());
        }
        if stroke_px == 0.0 {
            let layers = self.color_layers(file, glyph)?;
            if !layers.is_empty() {
                let mut out = Vec::with_capacity(layers.len());
                // A colour glyph's glow field is a field per layer (render/text.rs field_glow draws each in its colour)
                let field = style.is_some_and(|style| style.split('+').any(|token| token == FIELD));
                for &(layer, color, foreground) in layers.iter() {
                    // A layer is an outline (FreeType loads layers without FT_LOAD_COLOR too)
                    let quarter = style.and_then(|style| style.split('+').find(|token| token.starts_with('q') && token.len() == 2));
                    // Studio draws the layers as designed, without the hinting of text: hinted, each layer's edges moved on their
                    // own by part of a pixel (Studio 0.751, the emoji of recording ui-text/text-unicode at 28 and 71 px)
                    let unhinted = unhinted_style(quarter);
                    let layer_style = if field { FIELD } else { unhinted.as_str() };
                    out.push(GlyphLayer { bitmap: self.rasterize(file, ppem, layer, 0.0, Some(layer_style))?, color, foreground });
                }
                let bitmap = Arc::new(GlyphBitmap { width: 0, rows: 0, left: 0, top: 0, coverage: Box::new([]), layers: out });
                self.fonts.get_mut(file).unwrap().bitmaps.insert(key, bitmap.clone());
                return Ok(bitmap);
            }
        }
        self.rasterize(file, ppem, glyph, stroke_px, style)
    }

    /// glyph()'s FreeType rendering of one outline (cached)
    fn rasterize(&mut self, file: &str, ppem: f64, glyph: u32, stroke_px: f64, style: Option<&str>) -> Result<Arc<GlyphBitmap>> {
        let key: BitmapKey = (ppem.to_bits(), glyph, stroke_px.to_bits(), style.map(str::to_string));
        if let Some(found) = self.fonts.get(file).and_then(|font| font.bitmaps.get(&key)) {
            if found.layers.is_empty() {
                return Ok(found.clone());
            }
        }
        let (join, bold, quarter) = parse_style(style);
        if style.is_some_and(|style| style.split('+').any(|token| token == FIELD)) {
            // A glow field: from the unhinted glyph at the field's own ppem (and synthetic bold)
            let plain_bold = (bold > 0).then(|| format!("b{bold}"));
            let coverage = self.rasterize(file, ppem, glyph, 0.0, Some(&unhinted_style(plain_bold.as_deref())))?;
            let bitmap = Arc::new(glow_field(&coverage));
            self.bytes += bitmap.coverage.len();
            self.fonts.get_mut(file).unwrap().bitmaps.insert(key, bitmap.clone());
            return Ok(bitmap);
        }
        let unhinted = style.is_some_and(|style| style.split('+').any(|token| token == UNHINTED));
        let font = self.font(file)?;
        let mut out = RInterfaceGlyph { width: 0, rows: 0, left: 0, top: 0, buffer: std::ptr::null_mut() };
        let status = unsafe {
            r_interface_glyph_render(
                font.handle.face,
                ppem,
                glyph,
                stroke_px,
                join,
                bold.clamp(c_long::MIN as i64, c_long::MAX as i64) as c_long,
                if unhinted { 2 } else { c_int::from(quarter.is_some()) },
                c_long::from(quarter.unwrap_or(0)) * 16,
                &mut out,
            )
        };
        if status != 0 {
            bail!("FreeType cannot size {file} for ppem {} (error {status})", js_number_string(ppem));
        }
        let length = out.width.max(0) as usize * out.rows.max(0) as usize;
        let coverage: Box<[u8]> = if out.buffer.is_null() || length == 0 {
            Box::new([])
        } else {
            let copy = unsafe { std::slice::from_raw_parts(out.buffer, length) }.into();
            unsafe { r_interface_glyph_free(out.buffer) };
            copy
        };
        let bitmap = Arc::new(GlyphBitmap {
            width: if length == 0 { 0 } else { out.width as u32 },
            rows: if length == 0 { 0 } else { out.rows as u32 },
            left: out.left,
            top: out.top,
            coverage,
            layers: Vec::new(),
        });
        if self.bytes + bitmap.coverage.len() > BITMAP_CACHE_BYTES {
            for font in self.fonts.values_mut() {
                font.bitmaps.clear();
            }
            self.bytes = 0;
        }
        self.bytes += bitmap.coverage.len();
        self.fonts.get_mut(file).unwrap().bitmaps.insert(key, bitmap.clone());
        Ok(bitmap)
    }

    /// Every entry's bitmap shelf-packed into one atlas of coverage bytes ([`Atlas::png`] writes an image that is
    /// white with this alpha); a colour glyph's layers are packed after its own (empty) bitmap, in its row's `layers`.
    /// Fonts whose files changed since they were opened are reloaded first.
    pub fn build_atlas(&mut self, entries: &[AtlasEntry]) -> Result<Atlas> {
        let mut checked = std::collections::HashSet::new();
        for entry in entries {
            if checked.insert(entry.font_file.as_str()) {
                self.refresh(&entry.font_file);
            }
        }
        let mut bitmaps = Vec::with_capacity(entries.len());
        for entry in entries {
            bitmaps.push(self.glyph(&entry.font_file, entry.ppem, entry.glyph, entry.stroke_px, entry.style.as_deref())?);
        }
        // Every bitmap to pack, in order: each entry's own, then its layers'
        let packed: Vec<&GlyphBitmap> = bitmaps
            .iter()
            .flat_map(|bitmap| std::iter::once(bitmap.as_ref()).chain(bitmap.layers.iter().map(|layer| layer.bitmap.as_ref())))
            .collect();
        let mut placements = Vec::with_capacity(packed.len());
        let (mut x, mut y, mut shelf) = (0u32, 0u32, 0u32);
        for bitmap in &packed {
            let (w, h) = (bitmap.width, bitmap.rows);
            if x + w + PADDING > ATLAS_WIDTH {
                x = 0;
                y += shelf + PADDING;
                shelf = 0;
            }
            if w > ATLAS_WIDTH {
                bail!("a glyph bitmap ({w} px) is wider than the atlas");
            }
            placements.push((x, y));
            x += w + PADDING;
            shelf = shelf.max(h);
        }
        let height = (y + shelf + PADDING).max(1);
        let stride = ATLAS_WIDTH as usize;
        let mut coverage = vec![0u8; stride * height as usize];
        for (bitmap, &(x, y)) in packed.iter().zip(&placements) {
            let width = bitmap.width as usize;
            for row in 0..bitmap.rows as usize {
                let start = (y as usize + row) * stride + x as usize;
                coverage[start..start + width].copy_from_slice(&bitmap.coverage[row * width..(row + 1) * width]);
            }
        }
        let mut glyphs = Vec::with_capacity(entries.len());
        let mut placed = placements.into_iter();
        for (entry, bitmap) in entries.iter().zip(&bitmaps) {
            let (x, y) = placed.next().unwrap();
            let layers = bitmap
                .layers
                .iter()
                .map(|layer| {
                    let (x, y) = placed.next().unwrap();
                    let b = &layer.bitmap;
                    AtlasLayer { x, y, w: b.width, h: b.rows, left: b.left, top: b.top, color: layer.color, foreground: layer.foreground }
                })
                .collect();
            glyphs.push(AtlasGlyph { key: entry.key_json(), x, y, w: bitmap.width, h: bitmap.rows, left: bitmap.left, top: bitmap.top, layers });
        }
        Ok(Atlas { width: ATLAS_WIDTH, height, coverage, glyphs, freetype: self.version.clone() })
    }

}

impl Drop for Rasterizer {
    fn drop(&mut self) {
        self.fonts.clear();
        unsafe { r_interface_glyph_context_free(self.context) };
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct AtlasGlyph {
    /// `[fontIndex, ppem, glyphId, strokePx(, style)]`
    pub key: Value,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub left: i32,
    pub top: i32,
    /// A colour glyph's layers, bottom first (JSON `layers`, written only for colour glyphs)
    pub layers: Vec<AtlasLayer>,
}

/// One layer of a colour glyph in the atlas: its coverage's placement and bearings, its palette colour
/// (straight RGBA) or the text colour (`foreground`; JSON `"foreground": true` instead of `color`)
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasLayer {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub left: i32,
    pub top: i32,
    pub color: [u8; 4],
    pub foreground: bool,
}

impl AtlasLayer {
    pub fn json(&self) -> Value {
        let mut row = serde_json::Map::new();
        row.insert("x".into(), self.x.into());
        row.insert("y".into(), self.y.into());
        row.insert("w".into(), self.w.into());
        row.insert("h".into(), self.h.into());
        row.insert("left".into(), self.left.into());
        row.insert("top".into(), self.top.into());
        if self.foreground {
            row.insert("foreground".into(), true.into());
        } else {
            row.insert("color".into(), Value::from(self.color.to_vec()));
        }
        Value::Object(row)
    }
}

pub struct Atlas {
    pub width: u32,
    pub height: u32,
    /// One coverage byte a texel, `width * height`: the alpha of an image whose colour is white everywhere
    pub coverage: Vec<u8>,
    pub glyphs: Vec<AtlasGlyph>,
    pub freetype: String,
}

impl Atlas {
    fn glyphs_json(&self) -> Value {
        Value::Array(
            self.glyphs
                .iter()
                .map(|glyph| {
                    let mut row = serde_json::Map::new();
                    row.insert("key".into(), glyph.key.clone());
                    row.insert("x".into(), glyph.x.into());
                    row.insert("y".into(), glyph.y.into());
                    row.insert("w".into(), glyph.w.into());
                    row.insert("h".into(), glyph.h.into());
                    row.insert("left".into(), glyph.left.into());
                    row.insert("top".into(), glyph.top.into());
                    if !glyph.layers.is_empty() {
                        row.insert("layers".into(), Value::Array(glyph.layers.iter().map(AtlasLayer::json).collect()));
                    }
                    Value::Object(row)
                })
                .collect(),
        )
    }

    /// glyphs.json's text: `{"width","height","freetype","glyphs":[{"key","x","y","w","h","left","top"(,"layers")}]}`
    pub fn json_text(&self) -> String {
        let mut out = format!(
            "{{\"width\":{},\"height\":{},\"freetype\":{},\"glyphs\":[",
            self.width,
            self.height,
            Value::from(self.freetype.clone())
        );
        for (position, glyph) in self.glyphs.iter().enumerate() {
            if position > 0 {
                out.push(',');
            }
            out.push_str(&format!(
                "{{\"key\":{},\"x\":{},\"y\":{},\"w\":{},\"h\":{},\"left\":{},\"top\":{}",
                glyph.key, glyph.x, glyph.y, glyph.w, glyph.h, glyph.left, glyph.top
            ));
            if !glyph.layers.is_empty() {
                let layers: Vec<Value> = glyph.layers.iter().map(AtlasLayer::json).collect();
                out.push_str(&format!(",\"layers\":{}", Value::Array(layers)));
            }
            out.push('}');
        }
        out.push_str("]}");
        out
    }

    /// The scene manifest's `atlas` value `{src: "glyphs.png", width, height, glyphs}`
    pub fn manifest(&self) -> Value {
        let mut atlas = serde_json::Map::new();
        atlas.insert("src".into(), "glyphs.png".into());
        atlas.insert("width".into(), self.width.into());
        atlas.insert("height".into(), self.height.into());
        atlas.insert("glyphs".into(), self.glyphs_json());
        Value::Object(atlas)
    }

    /// The atlas as a (fast-compressed) PNG of white with alpha = coverage, stored as grey with alpha (two bytes a
    /// texel)
    pub fn png(&self) -> Result<Vec<u8>> {
        use image::ImageEncoder;
        let mut grey_alpha = vec![255u8; self.coverage.len() * 2];
        for (pixel, coverage) in grey_alpha.chunks_exact_mut(2).zip(&self.coverage) {
            pixel[1] = *coverage;
        }
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new_with_quality(
            &mut bytes,
            image::codecs::png::CompressionType::Fast,
            image::codecs::png::FilterType::Sub,
        )
        .write_image(&grey_alpha, self.width, self.height, image::ExtendedColorType::La8)?;
        Ok(bytes)
    }
}

/// Writes glyphs.png and glyphs.json and returns the manifest's `atlas` value.
pub fn write_atlas(atlas: &Atlas, png_path: &Path, json_path: &Path) -> Result<Value> {
    std::fs::write(png_path, atlas.png()?).with_context(|| format!("writing {}", png_path.display()))?;
    std::fs::write(json_path, atlas.json_text()).with_context(|| format!("writing {}", json_path.display()))?;
    Ok(atlas.manifest())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A quarter-pixel text's glyph takes the bitmap of its pen's quarter, half up; rotated text the
    /// unshifted one at every pen; a scene saved before quarter pens has no phase.
    /// glyphs.png keeps two bytes a texel and decodes to an RGBA image: white, alpha = coverage
    #[test]
    fn the_atlas_file_decodes_to_white_with_the_coverage_as_alpha() {
        let coverage: Vec<u8> = (0..=255).collect();
        let atlas = Atlas { width: 32, height: 8, coverage: coverage.clone(), glyphs: Vec::new(), freetype: String::new() };
        let decoded = image::load_from_memory(&atlas.png().unwrap()).unwrap();
        assert_eq!(decoded.color(), image::ColorType::La8);
        let rgba = decoded.into_rgba8();
        assert_eq!((rgba.width(), rgba.height()), (32, 8));
        let expected: Vec<u8> = coverage.iter().flat_map(|alpha| [255, 255, 255, *alpha]).collect();
        assert_eq!(rgba.into_raw(), expected);
    }

    #[test]
    fn quarter_phase_of_a_pen() {
        let text = json!({ "subpixel": 4 });
        let phase = |x: f64, rotated: bool| text_quarter(&text, Some(&json!(x)), rotated);
        assert_eq!([phase(12.0, false), phase(12.25, false), phase(12.5, false), phase(12.75, false)], [Some(0), Some(1), Some(2), Some(3)]);
        assert_eq!(phase(-0.25, false), Some(3));
        assert_eq!(phase(33.078125, true), Some(0));
        assert_eq!(phase(105.796875, true), Some(0));
        assert_eq!(text_quarter(&json!({}), Some(&json!(12.25)), false), None);
        assert_eq!(text_glyph_style(Some("round"), 0.0, Some(3)).as_deref(), Some("round+q3"));
    }

    /// Source: studio-automation ui-text/text-synthetic-bold (sim client 0.751, 1.5x). FreeType halves the strength, so a letter
    /// shows it to 2: Antique "b" (1049 of 1000 units a line) at TextSize 9 to 40, Bangers (1064) at 16, just under 23.5 ppem.
    #[test]
    fn bold_strength_is_a_24th_of_the_whole_ppem() {
        let halves = [13.0, 19.0, 24.0, 27.0, 30.0, 36.0, 42.0, 49.0, 60.0].map(|size: f64| (bold_strength((size + 1.0) * 1000.0 / 1049.0) / 2.0).floor());
        assert_eq!(halves, [17.0, 25.0, 31.0, 35.0, 39.0, 46.0, 54.0, 63.0, 77.0]);
        assert_eq!(bold_strength(25.0 * 1000.0 / 1064.0), 63.0);
        let font = json!({ "weight": 400 });
        assert_eq!([600, 500].map(|weight| text_bold_strength(&json!({ "weight": weight }), None, &font, 48.0)), [127.0, 0.0]);
    }

    #[test]
    fn js_numbers_format_like_javascript() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (18.0, "18"),
            (1.5, "1.5"),
            (0.1, "0.1"),
            (1e-7, "1e-7"),
            (1.25e-7, "1.25e-7"),
            (0.000001, "0.000001"),
            (1e21, "1e+21"),
            (123456789012345680000.0, "123456789012345680000"),
            (2.015625, "2.015625"),
            (-3.5, "-3.5"),
            (1.0 / 3.0, "0.3333333333333333"),
        ] {
            assert_eq!(js_number_string(value), text, "{value:e}");
        }
    }

    /// A Twemoji glyph is drawn from its COLR layers: the atlas row holds no coverage of its own but each
    /// layer's, with its palette colour; its stroke is empty and a bold style does not change it.
    #[test]
    fn colour_glyphs_rasterize_as_layers() {
        let Some(root) = crate::engine::text::fonts::discover_content_root() else {
            eprintln!("colour glyph checks skipped (no Studio install)");
            return;
        };
        let file = format!("{}/fonts/TwemojiMozilla.ttf", root.trim_end_matches(['/', '\\']));
        if !Path::new(&file).is_file() {
            eprintln!("colour glyph checks skipped ({file} missing)");
            return;
        }
        let mut rasterizer = Rasterizer::new().unwrap();
        let glyph = (1..4000).find(|&glyph| !rasterizer.color_layers(&file, glyph).unwrap().is_empty()).expect("a COLR glyph");
        let entry = |stroke_px: f64, style: Option<&str>| AtlasEntry {
            font_file: file.clone(),
            ppem: 48.0,
            glyph,
            stroke_px,
            font_index: 0,
            style: style.map(str::to_string),
        };
        let atlas = rasterizer.build_atlas(&[entry(0.0, None), entry(3.0, None), entry(0.0, Some("b42"))]).unwrap();
        let [plain, stroked, bold] = &atlas.glyphs[..] else { panic!("three rows") };
        assert_eq!((plain.w, plain.h), (0, 0));
        assert!(!plain.layers.is_empty() && plain.layers.iter().any(|layer| layer.w > 0 && layer.h > 0));
        assert!(plain.layers.iter().all(|layer| !layer.foreground && layer.color[3] == 255));
        assert!(stroked.layers.is_empty() && stroked.w == 0, "a UIStroke draws nothing around an emoji");
        let sizes = |row: &AtlasGlyph| row.layers.iter().map(|layer| (layer.w, layer.h, layer.left, layer.top, layer.color)).collect::<Vec<_>>();
        assert_eq!(sizes(bold), sizes(plain), "no synthetic bold on colour glyphs");
        let drawn = rasterizer.glyph(&file, 28.44444, glyph, 0.0, Some("q0")).unwrap();
        for (layer, (id, ..)) in drawn.layers.iter().zip(rasterizer.color_layers(&file, glyph).unwrap().iter()) {
            let designed = rasterizer.rasterize(&file, 28.44444, *id, 0.0, Some(UNHINTED)).unwrap();
            assert!(layer.bitmap.coverage == designed.coverage, "layer {id} is drawn unhinted");
        }
        let json: Value = serde_json::from_str(&atlas.json_text()).unwrap();
        assert_eq!(json["glyphs"][0]["layers"].as_array().unwrap().len(), plain.layers.len());
        assert!(json["glyphs"][1].get("layers").is_none());
    }

    /// A face is sized from its hhea metrics, as Studio sizes it, also when it sets OS/2 USE_TYPO_METRICS and
    /// FreeType reports its typographic ones: TwemojiMozilla spreads S + 1 px over hhea 475 + 91 + 46 = 612
    /// units, not typo 448 + 64 + 46 = 558 (fixtures/text-probe-gapfaces.luau, notes/text.md).
    #[test]
    fn faces_are_sized_from_hhea() {
        let Some(root) = crate::engine::text::fonts::discover_content_root() else {
            eprintln!("face size checks skipped (no Studio install)");
            return;
        };
        let file = format!("{}/fonts/TwemojiMozilla.ttf", root.trim_end_matches(['/', '\\']));
        if !Path::new(&file).is_file() {
            eprintln!("face size checks skipped ({file} missing)");
            return;
        }
        let mut rasterizer = Rasterizer::new().unwrap();
        let face = rasterizer.font(&file).unwrap().handle.face;
        let (mut real, mut height) = (0 as c_long, 0 as c_long);
        unsafe { r_interface_glyph_face_units(face, &mut real, &mut height) };
        assert_eq!((real, height), (566, 612));
    }

    #[test]
    fn stroke_radius_uses_float32_tenths() {
        assert_eq!(text_stroke_radius(1.0, 1.5), 1.5);
        assert_eq!(text_stroke_radius(2.0, 1.0), 2.0);
        // f32(0.7) * f32(15) rounds just below 10.5 tenths
        assert_eq!(text_stroke_radius(0.7, 1.5), 1.0);
        assert_eq!(text_stroke_radius(0.0, 1.5), 0.0);
        assert!(text_stroke_radius(f64::NAN, 1.5).is_nan());
        // a reach past 25.5 px stops there (fixtures/stroke-text-probe-cap.luau at 2x and 3x)
        assert_eq!(text_stroke_radius(8.0, 3.0), 24.0);
        assert_eq!(text_stroke_radius(9.0, 3.0), 25.5);
        assert_eq!(text_stroke_radius(13.0, 2.0), 25.5);
        assert_eq!(text_stroke_radius(17.0, 1.5), 25.5);
        // ScaledSize 0.07 x TextSize 30 (f32 2.0999999): 21 tenths of a GUI px, 6.3 px at 3x; 0.04 x 30 (f32 1.1999999)
        // stays at 3.5 (fixtures/stroke-probe-scaledui.luau, its capped labels)
        let scaled = |thickness: f64, size: f64| (thickness as f32 * size as f32) as f64;
        assert_eq!(text_stroke_radius(scaled(0.07, 30.0), 3.0), 6.296875);
        assert_eq!(text_stroke_radius(scaled(0.04, 30.0), 3.0), 3.5);
        assert_eq!(text_stroke_radius(scaled(0.04, 35.0), 3.0), 4.1875);
        assert_eq!(text_stroke_radius(scaled(0.07, 30.0), 1.5), 3.09375);
    }

    /// A label under a text shadow with a blur also wants each glyph unhinted (the glow's outlines); a
    /// hard text shadow and a frame shadow want nothing more
    #[test]
    fn a_glow_field_lies_on_whole_texels_from_the_origin() {
        // A 2 x 2 pixel square of full coverage at x 1..3, y 1..3 above the baseline
        let square = GlyphBitmap { width: 2, rows: 2, left: 1, top: 3, coverage: vec![255u8; 4].into(), layers: Vec::new() };
        let field = glow_field(&square);
        assert_eq!((field.left, field.top), (1 - FIELD_PAD, 3 + FIELD_PAD));
        assert_eq!((field.width, field.rows), (2 + 2 * FIELD_PAD as u32, 2 + 2 * FIELD_PAD as u32));
        let at = |x: i32, y: i32| field.coverage[((field.top - 1 - y) * field.width as i32 + x - field.left) as usize];
        // The edge lies halfway between the last inside and the first outside pixel: 0.5 texel from each,
        // floor(128 +/- 5.1 x 0.5); 4.5 texels out, floor(128 - 5.1 x 4.5)
        assert_eq!(at(1, 1), 130);
        assert_eq!((at(2, 1), at(1, 2), at(2, 2)), (130, 130, 130));
        assert_eq!(at(0, 1), 125);
        assert_eq!(at(-4, 1), 105);
        assert_eq!(at(field.left, field.top - 1), 0);
        // Half coverage counts as inside, and a seed lies where the coverage crosses 0.5 towards a neighbour
        let ramp = GlyphBitmap { width: 3, rows: 5, left: 0, top: 5, coverage: [255u8, 153, 51].repeat(5).into(), layers: Vec::new() };
        let field = glow_field(&ramp);
        let row = |x: i32| field.coverage[(FIELD_PAD as usize + 2) * field.width as usize + (x - field.left) as usize];
        // (the middle row of a 5-row ramp) between 0.6 and 0.2 the crossing is 0.25 texel from the 0.6 pixel
        assert_eq!(row(1), (128.0 + 5.1 * 0.25f64).floor() as u8);
        assert_eq!(row(2), (128.0 - 5.1 * 0.75f64).floor() as u8);
    }

    #[test]
    fn a_text_glow_wants_unhinted_glyphs() {
        let scene = |shadow: Value| {
            json!({
                "viewport": {"scale": 1.5},
                "fonts": [{"file": "a.ttf", "weight": 400, "ascender": 900, "descender": -300, "unitsPerEm": 1000}],
                "nodes": [{"text": {"subpixel": 4, "lines": [{"glyphs": [[0, 5, 0.25, 18]]}]}, "shadows": [shadow]}]
            })
        };
        let keys = |shadow: Value| atlas_entries(&scene(shadow)).iter().map(AtlasEntry::key).collect::<Vec<String>>();
        // (and its field at the master size: for a text of 21 px TextSize 34, 35 x 1000 / 1200 ppem for these metrics)
        assert_eq!(keys(json!({"mode": "Text", "blur": 4})), ["0|18|5|0|q1", "0|18|5|0|q1+u", "0|29.166666666666668|5|0|f"]);
        assert_eq!(keys(json!({"mode": "Text", "blur": 0})), ["0|18|5|0|q1"]);
        assert_eq!(keys(json!({"mode": "Shape", "blur": 4})), ["0|18|5|0|q1"]);
        // (from 56 px on, TextSize 56)
        let font = json!({"ascender": 900, "descender": -300, "unitsPerEm": 1000});
        assert_eq!([55.0, 56.0].map(|size| glow_field_ppem(&font, size)), [35.0 / 1.2, 47.5]);
        // (at the size its quad is drawn at: 50 px times a quadScale of 1.2)
        let mut scaled = scene(json!({"mode": "Text", "blur": 4}));
        scaled["nodes"][0]["text"]["quadScale"] = json!(1.2);
        scaled["nodes"][0]["text"]["lines"][0]["glyphs"][0][3] = json!(42.5);
        let entries = atlas_entries(&scaled).iter().map(AtlasEntry::key).collect::<Vec<String>>();
        assert!(entries.contains(&"0|47.5|5|0|f".to_string()), "{entries:?}");
        assert_eq!(unhinted_style(None), "u");
        assert_eq!(unhinted_style(Some("b42+q3")), "b42+q3+u");
        assert_eq!(field_style(Some("b42")), "b42+f");
    }
    /// A BillboardGui's text (`field`): flat glyphs up to 33 px, one field a glyph from 34 (the master of TextSize 34, then 56), its
    /// strokes drawn from the same one; TextScaled text the raster of the next multiple of 6 GUI px, and a field once that is over 33 px.
    #[test]
    fn a_billboards_large_text_wants_fields() {
        // (1000 units an em, 1200 a line: a master of TextSize S is (S + 1) / 1.2 ppem)
        let keys = |field: Value, size: f64, shadow: Value| {
            let by = field.as_f64().unwrap_or(1.0);
            let scene = json!({
                "viewport": {"scale": 1},
                "fonts": [{"file": "a.ttf", "weight": 400, "ascender": 900, "descender": -300, "unitsPerEm": 1000}],
                "nodes": [{"text": {"subpixel": 4, "field": field, "lines": [{"glyphs": [[0, 5, 0.5, (size + 1.0) / 1.2 * by]]}]}, "shadows": [shadow],
                    "strokes": [{"mode": "Contextual", "thickness": 1}]}]
            });
            atlas_entries(&scene).iter().map(|entry| (entry.ppem * 1.2 - 1.0).round().to_string() + entry.style.as_deref().unwrap_or("") + if entry.stroke_px > 0.0 { "s" } else { "" }).collect::<Vec<_>>()
        };
        assert_eq!(keys(Value::Null, 40.0, json!({})), ["40q2", "40q2s"]);
        assert_eq!(keys(json!(1), 33.0, json!({})), ["33q2", "33q2s"]);
        assert_eq!(keys(json!(1), 34.0, json!({})), ["34f"]);
        assert_eq!(keys(json!(1), 55.0, json!({})), ["34f"]);
        assert_eq!(keys(json!(1), 56.0, json!({})), ["56f"]);
        assert_eq!(keys(json!(0.2), 100.0, json!({})), ["24q0", "24q0s"]);
        assert_eq!(keys(json!(0.3), 100.0, json!({})), ["30q0", "30q0s"]);
        assert_eq!(keys(json!(0.31), 100.0, json!({})), ["34f"]);
        assert_eq!(keys(json!(0.539), 100.0, json!({})), ["34f"]);
        assert_eq!(keys(json!(0.5445), 100.0, json!({})), ["56f"]);
        assert_eq!(keys(json!(0.6), 100.0, json!({})), ["56f"]);
        // (under a glow: the glow's glyphs too, its field the same one)
        assert_eq!(keys(json!(1), 40.0, json!({"mode": "Text", "blur": 4})), ["34f", "40q2", "40q2+u", "40q2s"]);
    }
    #[test]
    fn entries_keep_map_order_and_variants() {
        let scene = json!({
            "viewport": {"scale": 1.5},
            "fonts": [{"file": "a.ttf", "weight": 400, "ascender": 900, "descender": -300, "unitsPerEm": 1000}],
            "nodes": [
                {"text": {"weight": 700, "lines": [{"glyphs": [[0, 5, 0, 18], [0, 6, 0, 18]]}]},
                 "strokes": [{"mode": "Contextual", "thickness": 1, "joins": "Miter"}, {"mode": "Border", "thickness": 2}]},
                {"text": {"weight": 400, "runs": [{"stroke": {"thickness": 2, "joins": "bevel"}}, {"bold": true}],
                  "lines": [{"glyphs": [[0, 5, 0, 18, 0], [0, 6, 0, 18, 1], [0, 5, 0, 18]]}]}},
                {"text": {"lines": [{"glyphs": [[1, 5, 0, 18], [0, 7, 0, 18.5]]}]}}
            ]
        });
        let keys: Vec<String> = atlas_entries(&scene).iter().map(AtlasEntry::key).collect();
        // bold: floor(18 * 2730 / 1024) = 47 (`bold_strength`)
        assert_eq!(
            keys,
            [
                "0|18|5|0|b47",
                "0|18|5|1.5|miter+b47",
                "0|18|6|0|b47",
                "0|18|6|1.5|miter+b47",
                "0|18|5|0",
                "0|18|5|3|bevel",
                "0|18.5|7|0",
            ]
        );
    }
}
