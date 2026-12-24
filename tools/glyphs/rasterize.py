"""Rasterizes glyphs exactly like Roblox (FreeType, grayscale, linear coverage).

The renderer rasterizes with the C port of this file compiled into the native crate
(native/src/glyphs/r_interface_glyph.c through native/src/glyphs.rs, FreeType 2.14.2). This Python model
stays for the analysis scripts in tools/analysis that import FontFace / bitmap_rows / render_stroked; it
needs freetype-py (and fontTools) and uses whatever FreeType that freetype-py loads.

Measured against Studio captures (fixtures/text-raster.luau, tools/analysis/text_modes.py):
  - the size is requested as exact 16.16 scales, FT_DivFix((S + 1) * 64, ascender - descender),
    not as a 26.6 char size (the 1/64 rounding changes auto-hinter decisions)
  - TrueType fonts without bytecode (maxp.maxSizeOfInstructions == 0 or no fpgm, e.g. FredokaOne,
    Montserrat) are auto-hinted; hinted TrueType and CFF fonts use FreeType's native hinting
  - glyphs without a cmap entry (ligatures, alternates, e.g. FredokaOne "l_l") are auto-hinted with the
    fallback style: Studio's FreeType has no HarfBuzz coverage, freetype-py's would give them their
    script's style (fixtures/stroke-text-a.luau FillPlain: 175 px off -> 0)

UIStroke on text (measured, fixtures/stroke-text-*.luau): the FreeType stroker's band on both sides of
the same hinted outline (FT_Glyph_Stroke, round caps), radius = strokePx (the caller quantizes it like
Studio); joins Round -> ROUND, Bevel -> BEVEL, Miter -> MITER_VARIABLE with miter limit 2.

Synthetic bold (C port only; measured, fixtures/text-probe-synth.luau: FredokaOne, Bangers, PermanentMarker asked for
weight 700 / 900 through <b> or FontFace, 12..72 px, 100%): the hinted outline emboldened with
FT_Outline_EmboldenXY(strength, strength), strength = FT_GlyphSlot_Embolden's, a 24th of the whole-pixel ppem (glyphs.rs bold_strength),
before it is rendered or stroked (a UIStroke band follows the emboldened outline).

Synthetic italic (the renderer's skew, native/src/render/text.rs; measured, fixtures/text-probe-synth.luau and text-probe-rich.luau RichBoldFO: <i> and
FontFace Italic on faces without an italic file): FreeType's oblique shear (FT_GlyphSlot_Oblique's
0x0366A, tan 12 degrees) about the baseline, advances unchanged; a Studio row-by-row edge trace gives
slope 0.2167 through the baseline. Applied to the hinted (and emboldened) outline before it is filled or
stroked. Not bit-exact: Studio's slanted edges are irregular in a way no sheared outline, sheared-quad
resample or per-row shift of the upright bitmap reproduces (72 px italic word: 7,843 pixels off by more
than 2 upright, 3,641 sheared, 3,661 resampled, 3,896 row-shifted).
"""

import ctypes

import freetype
from freetype.raw import FT_Request_Size


class FT_Size_RequestRec(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("width", ctypes.c_long),
        ("height", ctypes.c_long),
        ("horiResolution", ctypes.c_uint),
        ("vertResolution", ctypes.c_uint),
    ]


FT_Request_Size.argtypes = [ctypes.c_void_p, ctypes.POINTER(FT_Size_RequestRec)]
FT_SIZE_REQUEST_TYPE_SCALES = 4


class FT_Prop_GlyphToScriptMap(ctypes.Structure):
    _fields_ = [("face", ctypes.c_void_p), ("map", ctypes.POINTER(ctypes.c_ushort))]


FT_Property_Get = freetype.raw._lib.FT_Property_Get
FT_Property_Get.argtypes = [ctypes.c_void_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_void_p]
FT_Property_Get.restype = ctypes.c_int


def unmapped_glyphs_to_fallback_style(face):
    """Gives glyphs the cmap does not reach the auto-hinter's fallback style (the style of .notdef),
    like a FreeType build without HarfBuzz coverage."""
    prop = FT_Prop_GlyphToScriptMap(ctypes.cast(face._FT_Face, ctypes.c_void_p), None)
    library = ctypes.cast(freetype.get_handle(), ctypes.c_void_p)
    if FT_Property_Get(library, b"autofitter", b"glyph-to-script-map", ctypes.byref(prop)) != 0 or not prop.map:
        return
    mapped = set()
    code, index = face.get_first_char()
    while index:
        mapped.add(index)
        code, index = face.get_next_char(code, index)
    fallback = prop.map[0]
    for glyph in range(face.num_glyphs):
        if glyph not in mapped:
            prop.map[glyph] = fallback


def unhinted_truetype(path):
    """True for TrueType fonts that carry no hinting bytecode."""
    try:
        from fontTools.ttLib import TTFont
    except ImportError:
        return False
    font = TTFont(path, lazy=True)
    if "glyf" not in font:
        return False
    max_instructions = getattr(font["maxp"], "maxSizeOfInstructions", 0)
    return max_instructions == 0 or "fpgm" not in font


class FontFace:
    def __init__(self, path):
        self.face = freetype.Face(path)
        self.flags = freetype.FT_LOAD_FORCE_AUTOHINT if unhinted_truetype(path) else freetype.FT_LOAD_DEFAULT
        self.height_units = self.face.ascender - self.face.descender
        self.upm = self.face.units_per_EM
        if self.flags & freetype.FT_LOAD_FORCE_AUTOHINT:
            unmapped_glyphs_to_fallback_style(self.face)

    def set_ppem(self, ppem):
        # ppem = (S + 1) * upm / (ascender - descender); request the line height S + 1 exactly
        line26 = int(round(ppem * self.height_units / self.upm * 64))
        scale = (line26 * 65536 + self.height_units // 2) // self.height_units
        request = FT_Size_RequestRec(FT_SIZE_REQUEST_TYPE_SCALES, scale, scale, 0, 0)
        FT_Request_Size(ctypes.cast(self.face._FT_Face, ctypes.c_void_p), ctypes.byref(request))


def bitmap_rows(bm):
    if bm.width == 0 or bm.rows == 0:
        return []
    data = bm.buffer
    return [list(data[r * bm.pitch: r * bm.pitch + bm.width]) for r in range(bm.rows)]


STROKER_JOINS = {
    "round": (freetype.FT_STROKER_LINEJOIN_ROUND, 0),
    "bevel": (freetype.FT_STROKER_LINEJOIN_BEVEL, 0),
    # FT_STROKER_LINEJOIN_MITER_VARIABLE, miter limit 2.0 (16.16)
    "miter": (2, 2 << 16),
}


def render_stroked(face, glyph_id, stroke_px, flags, join="round"):
    """The FreeType stroker's band of radius stroke_px around the glyph outline (both sides)."""
    face.load_glyph(glyph_id, flags | freetype.FT_LOAD_NO_BITMAP)
    glyph = face.glyph.get_glyph()
    stroker = freetype.Stroker()
    line_join, miter_limit = STROKER_JOINS.get(join, STROKER_JOINS["round"])
    stroker.set(int(round(stroke_px * 64)), freetype.FT_STROKER_LINECAP_ROUND, line_join, miter_limit)
    glyph.stroke(stroker, True)
    blyph = glyph.to_bitmap(freetype.FT_RENDER_MODE_NORMAL, freetype.Vector(0, 0), True)
    return bitmap_rows(blyph.bitmap), blyph.left, blyph.top
