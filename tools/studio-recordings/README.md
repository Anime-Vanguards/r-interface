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
  the page counts those apart and never calls them an ordinary Studio. A scene not recorded yet says why (`why`) and has no values.
- `<scene>.studio.png`: for a pixel scene, Studio's capture at the recording's scale (`pixels.scale`), cropped to
  the scene's viewport. Studio's pictures stay in the private repository: where one is missing, its picture is "not run
  here", listed apart from the misses and not matching in the share, and the parity page counts it from the maintainers' run while that is current.

These files are written by the recording side, never by hand.

## Fonts in CI

CI has no Studio, so `fonts.mjs` downloads the open fonts most scenes use from github.com/google/fonts: Source Sans Pro,
Montserrat (which Gotham draws in), Arimo (which Arial draws in) and Roboto Mono. `fonts.json` pins one revision and each
file's SHA-256. The revision is the last one that had all four families as a file per weight and style, the form
r-interface reads. The fonts and their license texts stay in the runner's temporary folder: none is in this repository or a
release. They are not Studio's files: the open Source Sans Pro measures some strings differently from the copy Studio
installs (glyph-positions matches 369 of 381 values with it and all 381 with Studio's), so a run with them scores no scene
with text. Each is "not run here", and the parity page counts it from the maintainers' run on a PC with Studio installed
(`tools/parity-page/check-installed.mjs`, groups `studio-<area>`). The open fonts still let anyone run those scenes close to
Studio. Builder Sans has no such source.

Every run keeps r-interface's state, downloads included, in a folder of its own, so a face or asset counts only where that run
has it, never because a cache on the machine kept it from before. A run is offline unless `--online`: then r-interface fetches
what a scene names itself, such as the faces Studio's family files list only by asset id (Builder Sans Light, Source Sans Pro
Bold Italic). Offline, such a face is missing, and the scene is not run here. The maintainers' run is online.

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
- A picture with text is scored only when Studio drew its text as r-interface does, on whole or at quarter pixels
  (`recorded.text_drawing`, read from a picture at the start of each recording session, and from r-interface's own picture of the
  same label; `text-drawing.mjs`). Drawn the other way, it is listed as not scored, to be recorded again. The same Studio version,
  0.751.630.7511057, drew quarter pixels on 2026-12-16 and whole ones on 2026-12-17; player clients and phones were not checked.
- A scene without a current recording is a miss, noted "not recorded in Studio yet". Nothing counts as a match without
  Studio's recorded value.
- A case this machine or copy can't check is recorded as not run here (`notRun`, with the reason), apart from the misses and not matching in the page's shares: text needs Studio's own fonts (installed with Studio, or its content folder named by `R_INTERFACE_ROBLOX_CONTENT`;
  `fonts.mjs`'s folder says it holds the open ones), and a scene that uses a family the machine lacks is not run either. A
  picture needs `--pixels`, a renderer and Studio's capture.
