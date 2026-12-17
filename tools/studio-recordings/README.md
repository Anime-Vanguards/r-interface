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
  the scene's viewport. Studio's pictures stay in the private repository: where they are missing, a picture is a miss
  noted "not checked".

These files are written by the recording side, never by hand.

## Run

```sh
node tools/studio-recordings/run.mjs --engine native/target/release/r-interface.exe --out records/studio-recordings.json [--pixels] [--only ui-layout/flex]
node --test tools/studio-recordings/test.mjs
```

The output is what `tools/parity-page/collect.mjs` reads. How it scores:

- A value matches when it is exactly Studio's at 32-bit float precision (Roblox's Vector2 and UDim2 hold float32).
  A scene's case matches only when every one of its values does.
- A picture matches when no channel of any pixel is more than 2/255 from Studio's.
- A scene without a current recording is a miss, noted "not recorded in Studio yet". So is a scene this machine
  can't check: text needs Roblox's fonts (installed with Studio, or `R_INTERFACE_ROBLOX_CONTENT`), and on a machine
  without them every text would measure 0 px wide. A picture needs `--pixels` and a renderer. Nothing counts as a
  match without Studio's recorded value.
