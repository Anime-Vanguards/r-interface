# Compositing and rasterization rules

How `r-interface`'s wgpu renderer (`native/src/render/`, `shaders/uber.*.glsl`) matches Roblox Studio pixel for pixel. All measurements target Studio at 1.5x device scale on D3D11 (`r-interface compare` measures `exactPercent` as the share of pixels within 2/255 on every channel).

## Alpha and blending

- **Transparency to 8-bit alpha:** `alpha8(T) = min(255, floor((1 - T) * 256))` (e.g., `0.1 → 230`, `0.5 → 128`, `0.9 → 25`).
- **Shader quantization:** Outputs quantize to 8 bits before blending via `gpu8(x) = (floor(x * 4096) * 255 + 2047) >> 12`.
- **Blend formula:** Floating-point over-blend with single rounding: `round((c * A + D * (255 - A)) / 255)` for source color `c`, alpha `A`, and destination `D` (applies to solid fills and gradients alike).

Fixtures: `group-blend`, `rects`.

## Edge snapping

Every rect, clip region, border, and image quad snaps to physical device pixels using `render/geometry.rs` (`snap_device`): Studio scales `AbsolutePosition` and `AbsoluteSize` independently by DPI in `f32`, sums them in `f32`, and snaps each edge half-up with a small DPI-scaled tie tolerance.

An element turned a whole turn (`Rotation` 360, -360, 720, or 180 under a parent turned 180) is drawn as a turned one
instead: its edges stay where they are, and a pixel whose centre is on its left or top edge is drawn and one on its right
or bottom edge is not (`fixtures/rotation-probe-whole.luau`). A turn that cancels to an `AbsoluteRotation` of 0 draws
unturned, also a `CanvasGroup`'s (`data/studio/group-turned-back.luau`).

Fixtures: `image-probe-ties`, `snap-probe-ties1x`.

## Images

- **Axis-aligned quads:** Snapped edges sampled bilinearly with 8-bit weights at texel centers, as the GPU filters: each level's texel weights split column by column and then by row with one part of each split rounded, the result a 16-bit value. Minified textures use mipmaps, the fraction of the next level read from the GPU's table of the footprint's float32 mantissa. A level with both sides even averages texel pairs, rounding half up; a level with an odd side is reduced down first, then across, each output texel a 2-tap sample whose place steps `n / m` in 16.16 fixed point (truncated), with an 8-bit floored weight and a floored blend.
- **Scale types:** `Slice` (9-slice), `Tile`, `Fit`, and `Crop` match Studio's quad layout; `ImageRectOffset` / `ImageRectSize` crop the source texture. At `SliceScale` 0 a client draws one quad over the whole image with the bottom-right corner's texels (from `SliceCenter.Max` to the texture's edge); below 0 that corner's quad starts at the element's logical size less its border, times the scale, from the near edge, so it reaches out past the top and left of the element, on the screen and in a `CanvasGroup`'s texture alike. A small positive scale (down to 1e-6 measured) is an ordinary 9-slice.
- **`UICorner` on images:** Each image quad is rounded on its own. A `Stretch` image's rounded rect is its snapped quad; a `Fit`, `Crop` or `Tile` image's and each 9-slice part's is the unsnapped quad stretched over the snapped one. In a `CanvasGroup`'s texture the same mask covers the quad's texels, each texel centre at its place in the quad. A corner whose radius is 0 beside rounded ones stays square: its pixels keep full coverage (as on frames and groups). A corner's edge has the slope of its own radius to its last pixel, also beside another corner, as in a small 9-slice part whose radii pass its middle (`data/studio/slice-corners.json`). Pixel centers on that middle, in a part an odd number of pixels wide or high, belong to the corner on the right or below.
- **Decoding:** PNG (any bit depth and colour type; 16-bit samples keep their high byte), JPEG (within one level of Studio's decoder on a few texels), straight alpha with the colour under transparent texels kept. `SliceCenter` and `ImageRect` of a texture over 1024 px are in the units of the image scaled to 1024 px on its longer side.
- **Rotated images:** Corners snap to the 1/256 px rasterizer grid with UVs interpolated across two triangles. Mip selection considers texel span horizontally, vertically, and along both diagonals; anti-aliased fringes sample along the edge line at their strip's mip level. A turned image or `CanvasGroup` with a `UICorner` is masked like a turned rounded frame: its edge a pixel wide on the screen, its slope taken per 2x2 block of screen pixels, and nothing outside the turned quad (`data/studio/turned-corners.json`). At a quarter or half turn, a pixel center on the seam between two 9-slice parts belongs to the part on its right or below it on the screen. If ancestor/self rotations cancel to 0°, fills and images fall back to axis-aligned edge snapping. A turned image made of several parts (a 9-slice) draws each part as a turned quad of its own, with its own corners on the grid and its own fringe, in row order (top left, top, top right, left, centre, ...), so the fringes overlap the neighbouring parts and stick out past the image's edge at every seam. A fringe carries its edge's own texture coordinate; on a `Pixelated` image, where that edge sits on a texel boundary (an `ImageRect` crop, a tile's end, a slice's seam), it shows the texel above the boundary: past a right or bottom edge, its own on a left or top one.
- **`EditableImage`:** Rendered without mipmaps (aliases on minification, matching Studio).
- **Thumbnails (`rbxthumb://`):** Fetched as WebP matching Studio.

Fixtures: `image-probe-*` (using built-in `rbxasset://` textures).

## CanvasGroup

- **Offscreen allocation:** Allocated in whole logical pixels: `N = ceil(ceil(Q / DPI) * DPI)` device px for snapped quad `Q` (resampled if `N != Q`). Large groups clamp to Studio's area and side limits (`render/geometry.rs` `group_texture_dims`), in device px at every device scale: a group 2,800 logical px wide is 8,400 px at 3x and gets the same 2,049-texel texture as at 1.5x.
- **Rendering & compositing:** Children snap on the screen grid and scale into the premultiplied group texture (child images and text sample in texture space). A child quad's scaled edges lie on the GPU's 1/256 texel grid, and a texel centre on a top or left edge belongs to the quad. Compositing unpremultiplies, applies `GroupColor3`, the group's `UIGradient`, `GroupTransparency`, and `UICorner`, and blends once like any draw, `round((c A + D (255 - A)) / 255)`.
- **Borders:** Drawn over the composite at normal `Frame` border pixels with opacity `(1 - BackgroundTransparency) * (1 - GroupTransparency)`, modulated by `UIGradient` (not `GroupColor3`). The group fill covers the entire rect in all `BorderMode`s.
- **Rotated groups:** Render axis-aligned into their texture, then draw as a rotated quad (preserving child antialiasing unless rotated by a 90° multiple). The group's own background fills the texture over whole texels; text inside is placed by the rotated-text rule (unrounded pens and line top) and resampled there ([text.md](text.md)). If a rotated `CanvasGroup` has a `UIGradient`, the gradient evaluates in group coordinates and outer quad edges are not antialiased (matching rotated `Frame` + `UIGradient`).

- **Texture budget:** A Roblox client keeps its CanvasGroups' textures (width x height x 4 bytes each) within a memory budget set by its graphics quality level. From level 7 up (7 to 10 and 21 measured) every group draws by the rules above while their total stays within the budget, and past it every group is left blank: at level 21 the budget is about 96 MiB (device scale 3: 46 groups of 900 x 600 px and one of 501 x 501, 100.4 MB, draw; with one of 612 x 612 instead, 100.9 MB, all of them are blank). At levels 1 to 6 groups go blank in sets that change from scene to scene, and their textures have a lower resolution. A client's Automatic setting picks the level from the frame rate, so which groups a phone leaves blank depends on the device; Studio draws every group, and so does `r-interface`, as a client at the top level does within the budget.

Fixtures: `group-resample`, `group-misc`, `group-blend`, `canvasgroup*`, `group-probe-*`.

## UIGradient

Evaluated per pixel (measured in Studio 0.747):
- Color interpolates between surrounding keypoints in **squared space** (squared keypoint colors stored at 8-bit precision), opacity interpolates linearly, and an ordered 4x4 Bayer dither runs before 8-bit quantization.
- Where a `Transparency` keypoint lies between two `Color` ones, the color there is interpolated in squared space too, and so
  are the colors at the ends of a gradient that keypoints closer than `1/256` cut to the part shown (measured in Studio
  0.751.0.7511605, `data/studio/gradient-merged-keypoints.json`).
- **Coordinate `t`:**
  - `Linear`: screen-space angle from `Rotation` across the unsnapped rect, shifted by `Offset * size`.
  - `Radial`: distance from shifted center divided by `(width + height) / 4`.
  - `Conical`: normalized angle from `Rotation` in turns.
  - `Elliptical`: distance from the shifted center in the ellipse that touches the rect's edges (`0` at the center,
    `1` at the middle of each edge, so the corners take the last keypoint's value). The ellipse turns with `Rotation`
    (its `width / 2` axis along the rotation's direction); `Offset` moves the center in screen axes.
  - `Scale` scales `t` around its midpoint (the center for `Radial` and `Elliptical`); `TileMode` repeats or mirrors.
- Keypoints spaced closer than `1/256` sample from a 512-entry lookup table over the visible gradient range
  (for `Radial` and `Elliptical`, `t` from 0 to `1 / Scale`; for `Conical`, 0 to `1 / min(Scale, 1)`).

Fixtures: `gradients`, `gradient-edges`, `gradient-probe-*` (`gradient-probe-elliptical` for `Elliptical`), `stroke-gradient`.

## UICorner, borders, and UIStroke

- **Rounded fills:** The corner radius clamps to half of the unsnapped shorter side. A corner of radius 0 beside rounded ones (the per-corner radii) is square. An unturned `CanvasGroup`'s corners are masked like a frame's: the edge's slope is taken per 2x2 block of screen pixels (`data/studio/group-corners.json`). On a turned frame, image or `CanvasGroup` the edges in that corner's quarter are hard and the other quarters' soft; with all four radii 0 every edge is hard, where one without a `UICorner` has soft edges (`data/studio/turned-corners.json`).
- **Borders & strokes:** `Outline`, `Middle`, and `Inset` borders and `UIStroke` (`Center` / `Inner` / `Outer` + joins) follow Studio's per-side geometry. Thickness under `UIScale` and fractional sizes uses Studio's rounding (`render/text.rs` `stroke_radius` for text strokes).
- **Edges of a `UIStroke`** (Studio 0.751.0.7511605 at 1.25x, `data/studio/stroke-corners.json`): each corner's quarter of the frame is drawn in one of two ways.
  - Where the corner's radius is larger than the stroke's reach into the frame, the hole has a round corner: both edges are a ramp a pixel wide, `0.5 - distance`, and multiply. Next to a quarter of the other kind, the hole's straight sides are cut hard as well.
  - Otherwise, around square frames that they reach out of, and for `Inner` strokes with `Miter` or `Bevel` joins, the hole is cut hard at pixel centers. The outer edge is a rounded fill's, around corners half a pixel rounder than the stroke's.
  - The outer edge of `Miter` and `Bevel` joins is hard, except where an `Inner` stroke follows the frame's own corners.
  - A soft edge stops at most 0.1 GUI px past the stroke's box. Where the hole is cut hard, one whose outer corner has a radius below `1 + sqrt(1/2)` = 1.707 GUI px (around a square corner, that is the stroke's reach) stops at the box (the same at 1x, 1.25x and 2x: `data/studio/stroke-square-limit.luau`). `Inner` strokes with `Bevel` joins around round corners don't have this limit. The hard outer edge of an `Outer` or `Center` stroke with `Miter` or `Bevel` joins goes as far past the box wherever the hole's corner is round, and a `Center` stroke's with `Bevel` joins around a square corner too. `UIScale` scales neither number.
- **A `UIStroke` moved by `BorderOffset`, or inside a square frame** (Studio 0.751.0.7511605 at 1.25x, `data/studio/stroke-border-offset.json`): the offset moves both edges of the stroke.
  - A round corner of the frame keeps its center, so the outer radius of a `Round` stroke is the frame's radius, the offset and the stroke's reach added up, and 0 at the least. Beside a square corner, a `Round` or `Bevel` join is as large as the reach out of the frame, at most the thickness.
  - With `Miter` or `Bevel` joins, `Outer` and `Center` strokes have round corners in their hole and `Inner` ones on their outer edge. A `Center` stroke counts as `Inner` with a negative offset, and as `Outer` with one of at least half its thickness.
  - A stroke that nowhere reaches out of a square frame, each `Inner` one included, is drawn as the frame's old border (`BorderSizePixel`), whatever its joins: four bars on whole pixels, half a pixel rounding up. On a turned frame each bar has a soft edge a pixel wide outside it, and the seams of a see-through stroke show. The bars keep their thickness in a frame less than two strokes wide or high: they lap over each other, can leave a gap in the middle, and reach out of a frame narrower than the stroke. In a `CanvasGroup` whose texture is resampled each edge of a bar goes from its whole pixel to the nearest texel. With a `UIGradient` it is a stroke with `Miter` joins.
  - An object without a width, a height or both draws its strokes by the same rules, `CanvasGroup`s included: a round `Outer` stroke of a 0 x 0 frame is a disc, and so is a round `Inner` one with a `BorderOffset` as large as its thickness (`data/studio/stroke-empty.json`, `stroke-empty-offset.json`). Two differences stay: where the two sides of a `Center` stroke lie on each other, Studio blends both, and here they are one (249 and 215 of 255 on the edge's pixels). And of a stroke with less than half of its thickness outside such an object Studio leaves parts out or puts them beside it, where here it is drawn whole.

Fixtures: `corners`, `strokes`, `stroke-*`.

## UIShadow

A shadow is the frame's shape, with its corners, grown by `Spread`, moved by `Offset` and blurred by `BlurRadius`. Sibling shadows composite sequentially. `Inset`, `ShowBehindParent` and `Mode = Text` are drawn:

- **Strength** (measured in Studio 0.751.0.7511605, `data/studio/shadow-shapes.json`): Studio does not blur the shape. With `σ = BlurRadius / 2`:
  - A straight side of a large box fades by the normal distribution's share, as under a Gaussian blur, up to `3σ` out.
  - The outline is the box grown by `3σ`, its corner radii too. Smaller copies of it, down to the middle of the box, are the lines of equal strength. On an axis where the box is deeper than `max(3σ, radius)` they shrink to the line that far inside the side instead. On an axis no deeper than `3σ` the one GUI pixel in the middle stays, unless the radius is above `3σ`. So the shadow jumps where half the box's side passes `3σ`, by up to 67 of 255 levels with a `BlurRadius` of 1, and Studio's does too (`data/studio/shadow-limit.luau`, at device scales of 1.25 and 2).
  - The strength falls by the same distribution from `Φ(depth / σ)` in the middle to `Φ(-3)` at the outline, evenly with the copies' scale; `depth` is half the box's shorter side, at most that `max`.
  - All of it is times `(2Φ(h / σ) - 1) / Φ(h / σ)` per axis, `h` half the box's side there: a small or thin box's shadow is weaker. Below `1.04σ` it is weaker still, by `0.25 (1.04 - h / σ)²` (fitted).
  - A round corner is straight segments, 8 of them, or 32 at all four corners if one has a radius above 50 (GUI pixels, after `UIScale` and `Spread`; measured at a device scale of 1.25, `data/studio/shadow-corners.luau` and `shadow-corner-rules.luau`).
  - An `Inset` shadow is what the hole's own shadow leaves of that strength. Once `Spread` has closed the hole nothing is drawn, or without blur the whole frame (`data/studio/shadow-closing.luau`).
  - With `BlurRadius` 0 the edge is hard: a pixel whose center is in the shape is in the shadow. That holds on a turned frame too (`data/studio/shadow-turned.json`, `shadow-turns.luau`), where an `Inset` shadow also ends at the frame's box. There the corners of both lie on a grid of 1/256 px, and a pixel whose center is on a left or top edge is in the shape, on a right or bottom one not. A half or a whole turn counts as turned; a turn that a parent's cancels does not.
- **`Mode = Text`:** with `BlurRadius` 0, the shadow is the text's own glyphs in the shadow's color. Above 0, each glyph glows from a distance field of it, faded by the shadow's `Transparency` before the glyphs' glows blend. The glow is a smoothstep across the glyph's outline, half its strength on the outline and as wide inside as outside (measured in Studio 0.751.0.7511605 at device scales of 1, 1.25, 2 and 3, `data/studio/text-glow.json`):
  - It ends `3 BlurRadius / scale` device pixels from the outline, so it is narrower at a higher device scale: 3 pixels for a `BlurRadius` of 1 at 1x, 1 pixel at 3x. `UIScale` doesn't change it.
  - It goes no further than the glyph's field allows: `22.5 / 56` of the text size, or `22.5 / 34` for a text smaller than 56 device pixels.
  - Its strength is that of a box in its middle, blurred like a frame's shadow (here `BlurRadius` counts as device pixels; the box's size, 0.3 by 0.6 text sizes, is fitted to the recording): 0.9 at a `BlurRadius` of 0.18 text sizes, 0.35 at half a text size. The text size is `floor(TextSize × UIScale)` times the device scale, and a rich text's is multiplied by `UIScale` once more, so its glow is stronger than a plain text's above a `UIScale` of 1 and weaker below. The glyph, its font and its weight don't matter. A rich text's `<font size>` run glows as wide as its own size makes it, but as strong as the label's `TextSize` does.

  Color emoji glow from one field per color layer, in the layer's own color. A rich-text underline or strikethrough glows as a frame of its size and place casts a shadow, with a `BlurRadius` of `3 / scale` device pixels for each of the text's and the strength of the letters' glow (`data/studio/text-glow-lines.json`, at device scales of 1, 1.5, 2 and 3). A `<mark>` highlight does not glow and lies under the glow, which tints it.

Fixtures: `shadows*`, `shadow-probe-*`.

## Path2D

Measured in Studio 0.747:
- Draws a triangle strip of width `Thickness` in `Color3` with antialiased ramps along the long edges and square caps. Straight segments are single quads; curves subdivide up to 30 times (fewer when flat within 1 px).
- **Corners:** Two-triangle bevel joins between consecutive segments. Closed paths leave the closing corner at control point 1 unjoined (a small notch, as in Studio).
- **Self-overlap:** Partly covered pixels double-blend at sharp inner corners and crossings.
- **`Transparency`:** Stored on the instance, ignored during rendering (always drawn opaque, matching Studio).
- **Ordering & clipping:** Draws above its parent's background, text, and `UIStroke`, below child `GuiObject`s of the same `ZIndex`, and in child order among equal-`ZIndex` paths. Clipped by clipping ancestors and `CanvasGroup`s, not by its parent's `UICorner`.
- **Long paths:** a path longer than a texture is wide (8,192 device px) draws the part on the screen.
- **In a world GUI** (a `ScreenGui` with `RInterfaceWorldGui`, [render.md](render.md#world-guis)): the `Thickness + 1` strip is
  drawn solid, without the ramp, at 4 samples a pixel (the standard 4x MSAA points; a sample inside any of the strip's
  triangles counts once). Measured in a 0.747 client: `Thickness` 1, 2 and 4 are 2.0, 3.0 and 5.0 canvas px wide in a
  `SurfaceGui` seen at 3 to 12 device px a canvas pixel and in pixel- and stud-sized `BillboardGui`s, where a
  `ScreenGui` draws 1.0, 1.5 and 3.8.

Fixtures: `path2d-strokes`, `path2d-edges`, `path2d-curves`, `path2d-thick`, `path2d-order`, `path2d-zindex`, `path2d-zindex-global`, `path2d-layout`, `path2d-probe-wide`.

## ParticleEmitter2D

From Roblox's documentation of 2D particle emitters; not yet compared with Studio. Every frame steps each emitter after the
layout: its particles age, move (Acceleration, then Drag halving the speed every `1 / Drag` seconds) and turn (RotSpeed),
expire at their Lifetime, then its Rate and any `Emit(n)` burst (16 without a count, also while disabled) spawn new ones
from its parent GuiObject; `Clear()` removes them. TimeScale scales the step. A still `render --time t` shows the particles
of the frames up to `t` (60 a second) and `sequence` steps them frame by frame, the same pixels at the same moment: each
emitter's random draws come from a generator seeded by the instance, so a story gives the same particles every run.

- **Emission:** EmissionAngle in degrees, 0 up the screen and clockwise, plus up to SpreadAngle either way, turned with the
  parent. `Point` emits from the parent's centre moved by EmissionOffset; `BoundingBox` from anywhere in the parent's box
  grown by EmissionSpread (pixels, half on each side) and moved by EmissionOffset. With LockedToParent a particle moves
  with its parent.
- **Look over life:** Size (half the drawn size), Squash (the height stretched by `1 + s`, the width narrowed alike),
  Transparency and Color, each NumberSequence's envelope giving each particle its own value; Rotation at birth; the
  flipbook's frame (Grid2x2, Grid4x4, Grid8x8 or Custom, in Loop, OneShot, PingPong or Random, crossfaded with
  FlipbookBlendFrames).
- **Drawing:** each particle is the texture (TextureContent; DDS textures such as the default are decoded) sampled as an
  image over its turned square, a pixel being the particle's where its centre lies inside, times Color and Brightness.
  `Blend` 0 draws it over what is under it, 1 adds its light, a value between mixes the two.
- **Ordering & clipping:** as a `Path2D`: above its parent's background, image, text and strokes, below child
  `GuiObject`s of the same `ZIndex`, ordered among them by the emitter's `ZIndex`; cut by clipping ancestors, not by its
  parent's `UICorner`. Oldest particles are drawn first.
- **Scene:** an emitter's node has `particles2d` (`texture`, `blend`, `brightness`, the flipbook `grid` when it has one,
  `origin`, and `items`, one a particle: `[x, y, halfWidth, halfHeight, rotation, r, g, b, transparency, frame,
  nextFrame, crossfade]`, GUI pixels and degrees) and `rect`, the box its particles cover.
- Not drawn: `LightInfluence` (for GUIs drawn in the 3D world), emitters in a world GUI's canvas, an `EditableImage`
  texture.

## Scroll bars

Rendered as three image quads (top, middle, bottom) tinted by `ScrollBarImageColor3` and `ScrollBarImageTransparency`:
- **Thumb length:** `max(2 * thickness + 1, round(visible * visible / canvas))` logical px. A vertical bar keeps that
  whole length in a window shorter than it, or negative (it runs over the border and the other bar); a horizontal bar's
  thumb is no longer than its window (than a negative window's size).
- **Thumb offset:** `floor(max(0, visible - thumb) * position / (canvas - visible))`: a thumb longer than its window stays
  at its start. A press grabs the thumb there, faded or not ([interaction.md](interaction.md)).
- **Small frames:** a frame not much larger than its bar draws its bars faded, by its longer side `L` and the thickness
  `t`: not at all up to `2t` (nor the border line beside them), then at `min(1, 1.52 (1 - e^(-0.8 u)))` of their opacity,
  `u = (L - 2t) / t` (a 7 px bar on a 16 x 12 frame at 80 / 255, on 20 x 12 at 192 / 255, full from about `3.34 t`).
- **Thickness under `UIScale`:** `ceil(ScrollBarThickness * UIScale)`. Horizontal bars rotate the vertical artwork by 90°.

Fixtures: `scrollbars`, `image-probe-scroll*` (`-tiny` to `-tiny4`: small frames), `image-probe-hscroll`.

## Draw order and layers

- Respects `ZIndex`, sibling order, and both `Sibling` and `Global` `ZIndexBehavior`.
- With `--all-layers`, every enabled `ScreenGui` in `PlayerGui` renders beneath `CoreGui`, sorted by `DisplayOrder` and then by when each came into the `PlayerGui` or was last enabled (`fixtures/screen-layers.luau`, `cargo test --release layer_tests`). A `ScreenGui` inside a `GuiObject` is a layer of its own, drawn over the whole screen.
