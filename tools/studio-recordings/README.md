# Studio recordings

The interface scenes recorded in Roblox Studio, and the tool that runs them in r-interface for the parity
page's "Studio recordings" category.

A scene is one Luau file that builds an interface from scratch and reads documented properties back (positions,
sizes, text bounds, and for some scenes the picture). The same file runs in Studio, driven through its documented MCP
server and scripting APIs or by our own automation tool (CONTRIBUTING.md "Sources"), and in r-interface, so both sides measure with the same code. `data/studio/recordings/<area>/`
holds one file per scene:

- `<scene>.json`: the question the scene asks, the r-interface fixture it runs as, and, once recorded, the recording it
  comes from (`recorded.folder`, `recorded.studio`) with Studio's values (`rows`, `[key, value]` in Studio's order).
  A recording maintainers made with our own automation tool also has `recorded.source`, `studio-automation <folder>`;
  the page says how many there are and never calls them an ordinary Studio's. A scene not recorded yet says why (`why`) and has no
  values; `SCENE_REASONS` in `tools/parity-page/collect.mjs` turns that text into the page's reason, and a new text needs a line there.
- `<scene>.studio.png`: for a pixel scene, Studio's capture at the recording's scale (`pixels.scale`), cropped to
  the scene's viewport. Studio's pictures stay in the private repository: where one is missing, the parity page
  counts its picture as our own PC found it while that record is current, else as not measured.

A recording is made of several takes of the scene. Where they disagree:

- Pictures: the takes fall into groups of byte-identical pictures. The largest group's picture is published when it holds at
  least two takes and no other group is as large, with the take it is (`pixels.take`), how many agree
  (`pixels.takes_agreeing`), and for each other take the pixels that differ and the largest channel difference
  (`pixels.outliers`). Otherwise no picture is published.
- Values: only the first take may be left out, and only for a known setup cause (the camera or the character not yet in
  place when it read its values), when the other takes are identical row for row. Its differing rows go into the file with
  that cause (`recorded.values.outliers`). If a later take differs, or the first one differs for no known cause, the scene
  is unsteady and is not published. Nothing is published either when another recording of the scene reads any value
  otherwise (rows a known change explains, such as a different window size, are named in `recorded.values.second_source`).
  The scenes wait for their camera, so this is for older recordings; one published this way is replaced once the scene is
  recorded again.

These files are written by the recording side, never by hand.

## Fonts in CI

CI has no Studio, so `fonts.mjs` downloads the open fonts most scenes use from github.com/google/fonts: Source Sans Pro,
Montserrat (which Gotham draws in), Arimo (which Arial draws in) and Roboto Mono. `fonts.json` pins one revision and each
file's SHA-256. The revision is the last one that had all four families as a file per weight and style, the form
r-interface reads. The fonts and their license texts stay in the runner's temporary folder: none is in this repository or a
release. They are not Studio's files: the open Source Sans Pro measures some strings differently from the copy Studio
installs (glyph-positions matches 369 of 381 values with it and all 381 with Studio's), so a run with them scores no scene
with text. The parity page counts those as our own PC, which has Studio installed, found them
(`tools/parity-page/check-installed.mjs`, groups `studio-<area>`). The open fonts still let anyone run those scenes close to
Studio. Builder Sans has no such source.

Every run keeps r-interface's state, downloads included, in a folder of its own, so a face or asset counts only where that run
has it, never because a cache on the machine kept it from before. A run is offline unless `--online`: then r-interface fetches
what a scene names itself, such as the faces Studio's family files list only by asset id (Builder Sans Light, Source Sans Pro
Bold Italic). Offline, such a face is missing, and the scene isn't compared. The run on our own PC is online.

## Run

```sh
node tools/studio-recordings/run.mjs --engine native/target/release/r-interface.exe --out records/studio-recordings.json [--pixels] [--only ui-layout/flex]
node tools/studio-recordings/fonts.mjs --out <folder>     # then R_INTERFACE_ROBLOX_CONTENT=<folder>, on a machine without Studio
node --test tools/studio-recordings/test.mjs
```

The output is what `tools/parity-page/collect.mjs` reads. How it scores:

- A value matches when it is exactly Studio's at 32-bit float precision (Roblox's Vector2 and UDim2 hold float32).
  A scene's case matches only when every one of its values does.
- A picture matches when no channel of any pixel is more than 2/255 from Studio's.
- A `ui-world` scene's picture is of BillboardGuis and SurfaceGuis in the 3D world: a headless `r-interface play` builds the scene on its
  client and draws the world alone. Every other picture is `r-interface render`'s.
- A picture with text is scored only when Studio drew its text as r-interface does, on whole or at quarter pixels
  (`recorded.text_drawing`, read from a picture at the start of each recording session, and from r-interface's own picture of the
  same label; `text-drawing.mjs`). Drawn the other way, the picture isn't measured until it is recorded again. The same Studio version,
  0.751.630.7511057, drew quarter pixels on 2026-12-16 and whole ones on 2026-12-17; player clients and phones were not checked.
- A scene without a current recording isn't measured: it counts in the total and not as a match. Nothing counts as a match without
  Studio's recorded value.
- A case this machine or copy can't check is recorded with what it lacks (`notRun`), and the page counts it as not measured unless our own PC
  checked it: text needs Studio's own fonts (installed with Studio, or its content folder named by `R_INTERFACE_ROBLOX_CONTENT`;
  `fonts.mjs`'s folder says it holds the open ones), and a scene that uses a family the machine lacks is not run either. A
  picture needs `--pixels`, a renderer and Studio's capture. When the renderer reports that a built-in texture is
  absent on a machine without Studio, the page uses the installed run for the picture alone. The values still run
  here. A missing optional high-resolution variant does not prevent comparison.
