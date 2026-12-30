# Testing and golden suites

How to run `r-interface`'s unit tests, golden engine checks, text corpus verification, and renderer pixel baselines, and what each suite requires.

```powershell
npm test                                        # Offline selftest (cli/selftest.mjs; needs Studio fonts)
cd native; cargo test --release; cd ..          # Rust unit & integration tests
node tools/engine/golden.mjs --fast             # Engine golden digests (also run by npm test)
node tools/regress/renderer.mjs                 # Renderer frame-hash regression suite (local scenes)
```

In `native/`, run `cargo test --profile iter --locked -p r-interface-test-paths --lib path_contract::` to check the
command-line paths and request fields without building the desktop app. These are the same
`path_contract` tests as in `standalone`. They read the pinned engine and the interface sources and
inspect the real Clap declarations with fixture defaults. Use `--test standalone` to check what the
binary does with paths, including its defaults. The installed tests require a marked build (see
[`tools/release/README.md`](../tools/release/README.md)).

In `native/`, run `cargo test --profile iter --locked -p r-interface-test-render --lib render::` for
geometry, gradients, layer keys, Path2D and trigonometry. This compiles the renderer modules directly
without the desktop app, emulator or GPU. Use `render::gradients::` for just the gradient tests.
The regular library suite still tests these modules in the full renderer.

In `native/`, run `cargo test --profile iter --locked -p r-interface-test-text --lib engine::` for changes to
OpenType parsing, ligatures, Unicode composition or UTF-8 decoding. It runs those source files' tests
without the desktop app, Studio fonts or the emulator. The regular library suite still runs them with
the rest of the text engine, including layout, font selection and measurement.

> Only update goldens (`--write`) or baselines after `r-interface compare` proves the change matches Roblox Studio. Pure refactors must produce 0 differences.

## Test requirements matrix

| Suite | Requirements |
|---|---|
| `cargo test --release` (`native/src`, `image_math.rs`) | Build only, except: `textbox_focus_caret_and_editing` needs Studio fonts; 12 GPU tests (`native_gpu_quad_alpha_texture_groups_and_clipped_glyph`, `partial_redraws_match_whole_frames`, `native_snapped_image_pixels_match_canonical_canvas`, `a_turned_shapes_square_corner_has_hard_edges`, `a_turned_glyph_layer_has_hard_edges`, `a_straight_text_layer_blends_as_a_client_blends_text`, `a_whole_turn_is_drawn_as_a_turned_quad`, `a_turned_pixelated_strip_on_a_texel_boundary_takes_the_texel_above`, `a_turned_shapes_corners_are_studios`, `a_strokes_border_offset_is_studios`, `an_empty_objects_strokes_are_studios`, `an_unturned_groups_corners_are_studios`) need a GPU; glyph tests use `R_INTERFACE_TEST_FONT` or a system font (skip if missing; `a_story_on_a_loopback_client_shows_what_the_server_sent`, `load_and_model_read_an_archive_with_its_values`, `a_tab_is_four_spaces` and `truncated_rich_text_tiny_rich_lines_and_placeholders_measure_as_the_client` fail without one). |
| `native/tests/text_studio.rs`, `text_hinted.rs` | Local Roblox Studio fonts (fails without them). |
| `tools/tests/asset_studio*.mjs`, `native-build-lock.mjs`, `places.mjs`, `web-bundle-directories.mjs` | Node only (Studio bridge is mocked). |
| `tools/tests/native-assets.mjs` | Compiled `r-interface` (runs offline). |
| `tools/engine/golden.mjs --fast` | Compiled `r-interface`, Studio fonts (the installed Studio's, or the content folder `R_INTERFACE_ROBLOX_CONTENT` names, which the runs get), and network access for any cloud fonts used by fixtures. |
| `tools/tests/cli.mjs`, `kept-runs.mjs`, `examples.mjs` | Compiled `r-interface` and Studio fonts (`kept-runs` also needs a GPU for the render service). |
| `tools/tests/viewports.mjs` | `r-object` installed ([viewports.md](viewports.md)). |
| `tools/regress/renderer.mjs` | Local saved scenes in `out/regress/` and a GPU. |
| `r-interface compare`, `tools/interaction/*`, `tools/studio/*` | Windows, running Roblox Studio, and a Studio MCP bridge ([studio.md](studio.md)). |

## Engine golden suite (`tools/engine/golden.mjs`)

Runs fixtures and probes and verifies normalized digests (scene JSON, script output, diagnostics, live-session replies) against `tools/engine/golden.json`:
- `--fast`: runs standalone edit-mode fixtures plus three live sessions.
- `--corpus fixtures,live`: runs against a frozen project snapshot (`R_INTERFACE_PROJECT`, created with `--freeze`). Public users can record their own baselines here.
- **Font version sensitivity:** Text digests match the Studio version recorded in `golden.json` (`fonts.studio`); another Studio build may shift a few text entries.
- Unchanged entries are cached across runs (pass `--rerun` to force all). Use `--write` only after Studio verification, and list moved entries in your PR.
- **One runner process.** Entries run side by side on the threads of one `r-interface engine-batch --threads <jobs>` process. Each entry still gets an engine and a Luau VM of its own; what entries only read (the reflection database, module bytecode, project listings, fonts) is held once. The runner answers a scene entry with the SHA-256 digest of its normalized scene and sends the scene itself only when that is not the recorded digest. For a live session, the runner sends the scene after every frame as a digest too, and the session's last scene in full; a session that does not match the recorded one runs again with every scene sent.
- `--no-threads` runs a worker process per job slot instead, and `--no-batch` a process per entry. `--check-digests` has every scene sent as well and fails when the runner's digest of one differs from the script's.

## Renderer regression suite (`tools/regress/renderer.mjs`)

Renders saved scenes via `r-interface --batch` and compares output frame hashes. Refactors must maintain 0 mismatches, and `--shuffle <seed>` (randomized scene order) must match identically.


## Continuous integration

GitHub Actions Windows runners have neither a GPU nor Roblox Studio. CI compiles `r-interface`, runs the headless Rust unit tests, and executes the Node-only test scripts; font, GPU, and Studio suites run locally on contributor machines. CI then runs the resource budgets (`tools/resources/measure.mjs --suite ci`: the golden check's fast corpus cold and warm and a batch-worker stress, checked for disk writes, disk space, memory and page faults against `tools/resources/baseline.json`; AGENTS.md "Resource budgets"). The tests, the program with its budgets, and the parity page run as three jobs: the tests' build of the engine isn't the program's, and one job for all of it runs out of time when it finds no build cache.
