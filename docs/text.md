# Text measurement and rendering

How `r-interface` shapes, measures (`native/src/engine/text/`), rasterizes (`native/src/glyphs.rs`), and composites (`native/src/render/text.rs`) text to match Roblox Studio. Constants are verified against `data/studio/` probes and `text-*` compare fixtures.

## Pens

Glyphs are lightly hinted and stand on whole device pixels. A continuous pen accumulates exact 26.6 advances and rounds once
per glyph position, so a line's width equals `round(pen_end) - round(pen_start)`. Each glyph is drawn at the whole pixel nearest
its exact pen; a pen exactly halfway between two pixels rounds up. Text that moves is drawn the same way, so a slowly
moving line steps a pixel at a time.

Measured in an ordinary Roblox Studio 0.751.630.7511057 on 2026-12-17 and 18 at device scale 1.5, in the edit view and in a play
test: SourceSans and Gotham at `TextSize` 10 to 48, plain and rich text, lines starting 0, 0.25, 0.5 and 0.75 px into a pixel,
every alignment, wrapped and truncated lines, `TextScaled`, `UIScale` 0.7, 1.25 and 1.6, labels turned 5, 90 and 180 degrees.
r-interface's pictures of those scenes have no pixel that differs from Studio's. Labels moving at 2, 20 and 200 px/s, carried
by a frame or tweened, drew each letter with one shape throughout, so moving text stands on whole pixels too.

The same Studio version drew glyphs at quarter pixels on 2026-12-16, which is what r-interface drew until then. Which of the
two it draws is one constant, `PEN_STEPS` in `native/src/engine/export.rs` (1 or 4). The recorded scenes say how Studio drew
their text, and a picture drawn the other way is not scored ([tools/studio-recordings](../tools/studio-recordings/README.md)).

At device scales 1 and 2 the pen and glyph scenes were recorded by our own automation tool running Studio 0.751's client
(studio-automation, 2026-12-18; at scale 1.5 its pictures equal the ordinary Studio's): r-interface's pictures have no
pixel that differs there either (0 of 2,295,000 at scale 1, 0 of 9,180,000 at scale 2, leaving out the pen scene's row
that moves with the clock).

Not measured: phones. Text of a `BillboardGui` that is large or `TextScaled` has a rule of its own ([below](#textscaled-in-a-billboardgui)).

## Fonts and fallback

- Local built-in fonts load from Studio's `content/fonts` (override with `R_INTERFACE_ROBLOX_CONTENT`). Cloud fonts (`rbxassetid://`) download into the asset cache. No font files ship in this repository.
- `Enum.Font` maps to Studio family files (`rbxasset://fonts/families/Arial.json` measures as Arimo, matching Studio).
- A weight or style that a family lacks is drawn with a face it has, picked as a Roblox client picks one: the family's Bold from SemiBold up, else its Regular, in the style asked, else in the other (SourceSansPro ExtraBold is its Bold though the family has Black). CSS's closest weight differs in 74 of the 810 faces of the built-in families.
- Missing glyphs fall back through: Source Sans Pro → Arimo → RobloxEmoji → Twemoji → Noto script fonts (Thai, Arabic, Devanagari, Bengali, Georgian, Khmer, Myanmar, Sinhala) → cached cloud CJK fallback. Source Sans Pro and Arimo are taken in the weight and style the text asks for: Greek in FredokaOne SemiBold is Source Sans Pro SemiBold's. Some of those weights are cloud fonts, downloaded when a text needs one.
- **Without Studio's fonts** (no Studio install, or `R_INTERFACE_ROBLOX_CONTENT` unset or naming a folder without `fonts/`), a built-in family and its Source Sans Pro fallback have no face, so text in it is not drawn. r-interface has no font of its own to stand in; a cloud font still draws once it is downloaded. Such a render says so: `summary.json`'s `missingFonts` lists the family (`scene.json`: `diagnostics.unavailableFonts`, and a `diagnostics.fonts` message), `r-interface inspect` notes each label that drew no text, and `r-interface doctor` warns about the Studio folder.
- **Indic and South-East Asian scripts:** A run with a letter of Devanagari to Malayalam, Sinhala, Thai, Lao, Tibetan, Myanmar or Khmer is shaped by rustybuzz (HarfBuzz's port): vowel signs before their base, half forms, conjuncts, subscripts and marks, as Studio draws them. "हिन्दी" at 22 px is 32 px wide (Studio 0.751, scene `ui-text/text-unicode`), "សួស្តី" at 80 px 110 (scene `ui-text/text-fallback-weights`); the other scripts follow HarfBuzz and are not measured. All other text keeps the shaper in `opentype.rs`.
- **Emoji sequences:** Variation selectors, ZWJ, skin-tone modifiers, keycaps, and tag characters inherit the preceding code point's face so emoji ligatures shape in a single run. Default-ignorable code points have zero advance.
- **Arabic:** A run with an Arabic letter is shaped by rustybuzz too, right to left, so its letters join.
- **`TextDirection`:** It orders the left-to-right and right-to-left runs the text has by its own direction; it does not turn a run round. `ab (cd) ef!` is drawn as written in every `TextDirection`. Text without a letter takes the direction it is given: `12-34 5.6%` is `5.6% 12-34` in `RightToLeft`. `Auto` is the direction of the whole text's first letter, on every line. In rich text each stretch between tags is ordered by itself, and the stretches follow each other from left to right in every direction. The `…` of a truncated line is drawn on the right of the run the text was cut in.
- **Colour emoji:** An emoji is drawn from its font's colour layers, each as designed: text is hinted, a layer is not. It has no stroke of any kind and shows at its text's or run's own transparency (Studio 0.751.0.7511608 at 1.25x and 1.75x, `data/studio/emoji-strokes.json`).
- **Joiners:** A ZWJ or ZWNJ forms one grapheme cluster with the character before it; when that character's face has no joiner glyph, both come from the first fallback face that has them (`A\u{200D}` is drawn with the fallback's `A`). A character after a joiner keeps the label's face unless the face lacks it (an emoji sequence).

## Metrics and shaping

- **Face sizing:** Faces scale so their `hhea` line height including line gap (`ascender - descender + lineGap`) equals `S + 1` pixels for pixel size `S` (faces with non-zero line gaps include Arimo, Ubuntu, Permanent Marker, AccanthisADFStd, Guru, and cloud fonts like Poppins).
  - Without a line gap, FreeType requests `(S + 1) * 64` in 26.6 fixed point.
  - With a line gap, it requests `floor((S + 1) * 64 * (ascender - descender) / (ascender - descender + lineGap))`.
- **Advances:** Advances use 26.6 fixed point (`FT_MulFix(advance, x_scale) + GPOS/kern`). One continuous pen runs across rich-text runs, wrapped lines, and newlines, and rounds half-up at each glyph (Studio 0.746+).
- **Greek and Cyrillic:** Letters of the two scripts take the features their font has for that script, so Greek text at the heaviest weights has the Greek alpha and beta.
- **OpenTypeFeatures:** `calt`, `liga`, `zero` and `ss03` can be turned on and off (`zero` draws the slashed zero, `-liga` the letters of `ffi` apart), in rich text too. A string with an entry Roblox refuses changes nothing: `zero,onum` draws as an empty string does (scene `ui-text/opentype-features-drawn`).
- **First letter:** What stands before a text's first letter (quotes, digits, brackets, spaces) is shaped apart from it, so `"q` at the start of a text does not kern, and after a letter it does.
- **Rich text:** Runs shape independently (no cross-run kerning). Runs next to each other with the same formatting are one run (each character in its own identical `<b>` or `<font color>` tag kerns like untagged text); a tag that only repeats the label's own value is still a run of its own. `<font size=N>` resolves to `floor(f32(f32(N * UIScale) * DPI))`, clamped to a `UITextSizeConstraint`'s range; under `TextScaled` it scales with the size picked ([layout.md](layout.md#text-boxes)). The base rich-text size round-trips through unscaled units in `f32`, which can yield 1 px smaller than plain text at identical `TextSize` (e.g., `30` at `UIScale 0.885` is 44 px rich vs. 45 px plain).
- **Rich text markup a client rejects:** The client reads the markup as XML, and where it rejects it, it shows the whole `Text` as plain text, tags and all (`ContentText` is then the source). Measured in a 0.747 client (`fixtures/text-probe-tags.luau`, 138 cases):
  - Every tag, known or not, needs a closing tag of exactly the same name, case included, or must end in `/>`. An unclosed, stray or crossed tag shows the source (`A<foo>V`, `A</foo>V`, `<b>A<foo>V</b>A</foo>`, `<B>AW</b>`).
  - Only the lowercase names format (`b`, `i`, `u`, `s`, `font`, `stroke`, `mark`, `uc`/`uppercase`, `sc`/`smallcaps`, `br`). Any other well-formed tag is dropped and its text kept (`<foo>`, `<B>`, `<UC>`).
  - `<br/>` breaks the line. `<br>` without its slash is a tag like any other: `A<br>V` shows the source, `A<br>V</br>` breaks once.
  - A name follows `<` or `</` at once and is an XML name (`<_x>`, `<a:b>`, `<foo-bar>` are tags). A `<` that starts no tag (`A < V`, `1<2`, `<1>`, `<>`, a `<` at the end) and an unclosed comment show the source; a lone `>` is text.
  - Attributes are white-space separated `name="value"` or `name='value'`, and a quoted value may hold `>`. A closing tag takes none. Names match exactly (`SIZE` is not `size`). A repeated attribute keeps its first value, and unknown ones are ignored.
  - A known attribute's value must parse, or the source shows: colours `#rrggbb`, `#rgb` or `rgb(r, g, b)` (not `red` or `FF0000`); `size` a whole number, white space and a minus sign allowed (not `22.5`, `+30`, `1e1` or `30px`); `transparency`, `thickness` and `weight` numbers (`.5` too), `weight` also its keywords; stroke `joins` `round`, `bevel` or `miter`; `face` an `Enum.Font` or shipped family. An unknown `family` falls back.
  - Entities `&lt;` `&gt;` `&amp;` `&quot;` `&apos;` and numeric ones (`&#66;`, `&#x42;`, taking the number's low byte: `&#9731;` is control character 3) are decoded. Other `&` text stays.
- **Tabs:** A tab is as wide as four spaces of its run's face and size, each rounded half up to a whole device pixel (so it can come out a pixel or two off four spaces typed one after another, as in Studio 0.751: scene `ui-text/tabs`), and draws nothing; it breaks and hangs like a space. The same holds wherever the tab sits in its line, for any alignment, in `TextBox`es, rich runs (`<font size>`) and `TextScaled` labels, which do not scale it (measured in a 0.747 client: `fixtures/text-probe-tabs.luau`).
- **Truncation ellipsis:** Starts its own pen: total width equals kept whole-pixel width + rounded ellipsis advance. Truncated rich-text lines draw the ellipsis in the label's face matching the last kept glyph's size, color, and weight, while `TextBounds` stays the longest fitting prefix. A rich line cut so short that it keeps no glyph draws its lone ellipsis at `floor(TextSize * UIScale) * UIScale` logical px (the UIScale applied twice, the size its `TextBounds.Y` reports) and aligns it as a line that tall.
- **Combining marks & baselines:** Base + combining marks compose when the font contains the precomposed glyph. Where a character's face lacks one of its marks, the character and its marks all come from the first fallback face that has them (`l\u{335}` is drawn with Arimo's `l`). Text with such a mark is shaped by rustybuzz, and a mark stands where its font's `mark` and `mkmk` tables place it (a line's `rises` in `scene.json`: the glyphs off the baseline, in px). Line baselines come from the label's (or rich-text run's) primary face even when individual glyphs fall back to emoji or other fonts.

## Rasterization

- Uses compiled-in **FreeType 2.14.2** (`native/crates/r-interface-raster/build.rs`, `src/glyphs/r_interface_glyph.c`) producing grayscale bitmaps at whole device pixels.
- **Glyphs over 100 logical px** (150 device px at 1.5x, 200 at 2x, 300 at 3x, 100 at 1x; `LegacyArial` at `TextSize` 68 and up: the face is sized 1.5 times the `TextSize`) are rasterized at 100 logical px and drawn on quads scaled by `size / cap` about the pen, like a fractional size, so they are soft on both axes; the line keeps the glyph's own size.
- **Synthetic bold:** Applied when requested weight >= 600 and the resolved face is < 600 via `FT_Outline_EmboldenXY(2*S, 2*S)` in 26.6 units (advances unchanged).
- **`UIStroke` on text:** FreeType stroker band with radius `floor(10 * t) / 10` px (`10 t = f32(f32(10 * thickness) * DPI)`: the thickness's tenths of a GUI px, then the device scale), at most 25.5 device px, and opacity `alpha8(1 - stroke_transparency)` (independent of `TextTransparency`).
- **Which strokes a text has** (Studio 0.751.0.7511605 at 1.25x and 1.75x, `data/studio/text-strokes.json`):
  - Of its `Contextual` `UIStroke`s only the first in child order is drawn; `ZIndex` doesn't matter, and those of `ApplyStrokeMode.Border` don't count. If the first one is disabled, invisible or 0 thick or less, the others still aren't drawn.
  - A `UIStroke` replaces `TextStroke` on the whole text, and a `<stroke>` tag replaces both on its run, also with a `Transparency` of 1. A `UIStroke` that is disabled or has a `Thickness` of 0 or less leaves `TextStroke`; a tag with a thickness of 0 or less doesn't.
  - A `UIStroke` thicker than 0 whose radius rounds to 0 px, and a tag with a thickness of 0 or less, still draw the letters in their color behind the fill, which shows at the soft edges, or all of it where the text itself is transparent. Not an emoji.
- **Legacy `TextStroke`:** Renders glyph fills four times at diagonal offsets `(±1, ±1)` behind the fill.

### Text on a SurfaceGui

A Roblox client lays a `SurfaceGui` out at one texel per canvas pixel, rasterizes its glyphs at that size and magnifies them bilinearly with the view, while its frames stay sharp geometry. `--glyph-scale 1` ([render.md](render.md#key-options)) draws a GUI that way at any `--scale`: the layout, line breaks, `TextBounds` and glyph rasters are those of device scale 1, and each text's composited layer is magnified to `--scale`. Measured in a 0.747 client at 6, 12 and 15 device pixels a canvas pixel: the rows of `HIl|Ag` at `TextSize` 4 to 12 and of right, centred and left-aligned SourceSans, Arial and SourceSansBold labels match within 0.034 rms of white, where the text drawn at the view's scale is 0.26 to 0.29 off. `BillboardGui`s are not measured.

### TextScaled in a BillboardGui

In a `BillboardGui` (a `ScreenGui` with `RInterfaceWorldGui` = `"BillboardGui"`, [render.md](render.md#world-guis)) a client
sizes `TextScaled` text its own way. Measured in a 0.747 client at device scales 1 and 1.5 on 32 labels of six faces,
beside the same labels in a `ScreenGui`:

- The text is laid out at `TextSize` 100 (whole-pixel advances, as any text at that size) and scaled by the largest
  factor at which it fits the box: wrapped at the box's width over the factor, no word broken, its lines `LineHeight`
  apart as tall as the box. The factor drawn is 0.99 of that, at most 1 (`TextSize` 100). FredokaOne "Larry", 225 px at
  100, in a 60 x 17 box is drawn at 16.83; "The quick brown fox jumps" in 60 x 50 as three lines of 16.5.
- A `UITextSizeConstraint` is ignored (`MaxTextSize` 12 in an 80 x 22 box: 19.36).
- `TextBounds` are the scaled layout's, with the whitespace that ends a paragraph hanging: fractional at device scale 1
  (37.8675 x 16.83), rounded up to whole logical px at others. `TextFits` keeps the `ScreenGui` rule's.
- Each glyph stands at its 100 px pen times the factor. The box's left edge, right edge or centre, whichever the text is
  aligned to, lands on a whole device pixel first, and so does the top of the text.
- Letters come from the raster at the next multiple of 6 logical px (15.3 px from 18), scaled down, while that is up to 33
  device px.

A client draws larger letters, 34 device px and up, from distance fields, so their corners are a little round (client 0.751,
device scales 1 and 1.5):

- A letter comes from its field at `TextSize` 34 up to 55 device px and at 56 above that, stretched over whole device pixels.
- A `UIStroke` is the same field cut further out. `TextStroke` is four copies of the letters, as elsewhere.
- Text of up to 33 device px that isn't `TextScaled` is drawn as in a `ScreenGui`.

A `SurfaceGui`'s `TextScaled` text keeps the whole sizes of a `ScreenGui`.

## Placement and compositing

- **Line start:** Content alignment anchor snaps half-up, and up from 0.001 GUI px below the half (the anchor plus 0.001 in GUI px, scaled back, in float32): `Left = round(x)`, `Right = round(x + w) - width`, `Center = round(x + w/2) - floor(width/2)`. Rich text aligns its width floored to whole logical px (`L = floor(width / DPI) * DPI`: `Right = round(x + w) - floor(L)`, `Center = round(x + w/2) - floor(L/2)`), so at 1.5x a width that is not a multiple of 3 px starts 1 px further right, at 2x an odd right-aligned one, at 3x up to 2 px; a truncated rich line floors its kept text and its ellipsis apart.
- **Line tops:** An unrotated line's top lands on a whole device pixel as a line's start does: half-up, and up from 0.001 GUI px below the half (the top plus 0.001 in GUI px, scaled back, in float32; `fixtures/text-probe-toptie2.luau` at 1x to 3x). At a `LineHeight` other than 1, line `k` starts at the text block's whole pixel plus `floor(k * height * LineHeight)`, the product taken in float32 (rotated text keeps exact tops).
- **Glyph positions:** Placed at `line_pen + prior_advances` along the line baseline (determined by the largest pixel size on the line, shared by fallback glyphs and `<font size>` runs; in rich text a run of only whitespace counts too, such as a tab or spaces in a larger `<font size>`: `fixtures/text-probe-richspace.luau`).
- **Rotated & fractional text:** Rotated text skips pen/line-top rounding and rotates upright bitmaps around the label center with 8-bit bilinear resampling. Each rotated glyph quad has hard edges, as a GPU rasterizer draws a quad: the glyph's 1 px transparent border keeps the outside empty. Text in a rotated `CanvasGroup` is drawn the same way into the group's texture: unrounded pens and line top, glyphs resampled there (once, also in a resampled texture). Fractional text sizes (rich text under certain `UIScale`s) draw floored-size bitmaps scaled by `unfloored / floored` around each glyph's pen point. Rotated synthetic italic draws the upright bitmap under the skew and the rotation (resampled once), leaning by the exact skew rather than whole pixels. A label that clips its own text under a rotated ancestor cuts it by its axis-aligned `AbsolutePosition`/`AbsoluteSize` box and keeps the pixels whose centres lie inside.
- **Draw order:** `<mark>` highlights → `UIStroke` → rich `<stroke>` → legacy `TextStroke` → glyph fills → `<u>` / `<s>` decorations. A `UIShadow` of `Mode = Text` draws between the highlights and the rest.
- **Blending:** Straight alpha per glyph quad: `A = gpu8(g/255 * alpha8(1 - TextTransparency)/255)`, blended with `round((c * A + D * (255 - A)) / 255)` ([images.md](images.md)). An unrotated label's quads are drawn as one layer that keeps each pixel's colour and `A` and blends that way, so a pixel under one glyph is exact; where glyphs overlap (synthetic italic, strokes under fills) Studio blends them one after the other in 8 bits and the layer stays within a level of that.
- **`<u>` and `<s>`:** Whole-pixel rects, `ceil(f32(S * f32(1 / DPI)) / 20)` logical px thick before rounding; an underline ends with the run box, a strikethrough starts at `ceil(S / 2) + 1`, and the other edge is rounded to the nearest pixel, a half down the screen. So at 1.25x a line of 2.5 px is 2 px under a text and 3 px through it, and one of 3.75 px is 4 px in both places. The multiplication by the `float32` reciprocal, not a division, makes the lines of `TextSize` 60 and 100 a logical px thicker at 1.75x: `105 / 1.75` is exactly 60 in `float32` too (Studio 0.751.0.7511605 at 1.25x and 1.75x, `TextSize` 8 to 100, `data/studio/text-lines.json`).
- **`UIGradient` on text:** Evaluates across the label's rect per texel ([images.md](images.md#uigradient)), also tinting strokes that don't have their own gradient.

Fixtures: `text-raster`, `text-probe-blend`, `text-probe-rich`, `text-probe-decor*`, `text-probe-synth`, `text-probe-rotate`, `text-probe-groupturned*`, `text-probe-gradient*`, `text-probe-uiscale`, `layout-textpen*`, `layout-truncate*`, `text-probe-runs`, `text-probe-tie-size`, `text-probe-richtrunc`, `text-probe-richwrap-trunc*`, `text-probe-linepitch`.
