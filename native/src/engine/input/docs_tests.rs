//! What Roblox's public documentation states about layout, text and input (create.roblox.com/docs, creator-docs at
//! 922ac3d7c12ab39fddc98867221b3c7ee9c71b8b), one case per quoted sentence: each `docs/<page>.luau` is a list of
//! `Case(page, quote, function(Gui) ... end, options)`, run in a playing client of 800 x 600 logical px. Nothing here was
//! measured in Roblox: the expected values are the documentation's.
//!
//! Every case goes on the parity page (group `docs-<file>`, native/src/parity_record.rs) by name. A case marked
//! `{ known = "<why>" }` is a difference r-interface still has: it counts as a miss and the test passes while it fails. The
//! test fails on any surprise: a case that fails without a known note, or a known case that now passes.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock, mpsc};

use mlua::prelude::*;
use serde_json::{Map, Value as Json, json};

use super::tests::{run_with, start_on};
use crate::engine::{self, Engine, cli::SceneOutput, export};
use crate::parity_record::{Case, record_cases};
use crate::story_render::{Pixels, RenderOptions, StoryRenderer};

const PRELUDE: &str = include_str!("docs/prelude.luau");

/// What one case reported: (page, quote, line in the chunk, passed, message, known note, skipped, the other members it
/// checks, comma-separated)
type Reported = (String, String, u32, bool, Option<String>, Option<String>, bool, Option<String>);

/// A scene to draw, and where its picture goes
type Drawing = (Json, mpsc::Sender<Result<Pixels, String>>);

/// Draws a case's screen as `r-interface render` draws a story: one renderer on a thread of its own for the whole test
/// process (its device and pipelines take seconds to make, tens of seconds on a machine without a GPU, where Windows'
/// software adapter draws; several devices made at once there have crashed the process).
fn draw(scene: Json) -> Result<Pixels, String> {
    static DRAWER: OnceLock<Mutex<mpsc::Sender<Drawing>>> = OnceLock::new();
    let drawer = DRAWER.get_or_init(|| {
        let (jobs, taken) = mpsc::channel::<Drawing>();
        std::thread::spawn(move || {
            let repo = engine::default_repo();
            let args = engine::cli::parse(&["--repo".to_string(), repo.to_string_lossy().into_owned()]).expect("arguments");
            let mut renderer = StoryRenderer::new(repo);
            let options = RenderOptions { png: true, offline: true, pixels: true, no_files: true, ..Default::default() };
            for (scene, answer) in taken {
                let nodes = scene["nodes"].as_array().map_or(0, Vec::len);
                let output = SceneOutput { text: String::new(), scene, status: "ok".into(), nodes, lines: 0, dependencies: Vec::new(), frames: 0, seconds: 0.0, fps: 60.0 };
                let drawn = renderer.render(&args, Path::new(""), options, move |_| Ok(output), || {});
                let _ = answer.send(match drawn {
                    Ok((_, Some(pixels))) => Ok(pixels),
                    Ok((result, None)) => Err(result["renderErrors"].to_string()),
                    Err(error) => Err(format!("{error:#}")),
                });
            }
        });
        Mutex::new(jobs)
    });
    let (answer, answered) = mpsc::channel();
    drawer.lock().unwrap().send((scene, answer)).map_err(|_| "the drawer stopped".to_string())?;
    answered.recv().map_err(|_| "the drawer stopped".to_string())?
}

/// Why this machine can't draw a scene (None: it can), tried once for the test process
fn cannot_draw() -> Option<&'static str> {
    static WHY: OnceLock<Option<String>> = OnceLock::new();
    let empty = || json!({ "version": 1, "viewport": { "width": 8, "height": 8, "scale": 1 }, "nodes": [], "layers": [], "fonts": [], "images": [], "background": [0, 0, 0], "diagnostics": {} });
    WHY.get_or_init(|| draw(empty()).err()).as_deref()
}

/// The globals of the cases that look at pixels: `CannotDraw` (why this machine can't draw, or nil),
/// `DrawScreen(root, r, g, b, rendered)`, the screen with the ScreenGui `root` over that background (0 to 1) as its RGBA
/// bytes, its width and its height (`rendered`, the URI of a picture, stands for the one r-object renders of each
/// ViewportFrame), and `ImageFile(width, height, rgba)`, the URI of a PNG file of those RGBA bytes (the members that
/// take an asset's URI and no EditableImage); `VideoFile(seconds, width, height)`, the URI of an MP4 file that holds the headers
/// of such a video and no frames; and `Pointer()`, the mouse cursor `r-interface sequence --cursor` draws: the
/// name of its kind (`Default`, `Hover`, `Text`, `DragHover`, `DragActive`) and the image a script set in its place, if any
fn drawing_hooks(lua: &Lua, engine: &Rc<Engine>, env: &LuaTable) -> LuaResult<()> {
    env.raw_set("CannotDraw", lua.create_function(|_, ()| Ok(cannot_draw()))?)?;
    env.raw_set(
        "VideoFile",
        lua.create_function(|_, (seconds, width, height): (f64, u32, u32)| {
            let boxed = |kind: &[u8; 4], contents: &[u8]| [&(contents.len() as u32 + 8).to_be_bytes()[..], kind, contents].concat();
            let header = [&[0; 12][..], &1000_u32.to_be_bytes(), &((seconds * 1000.0).round() as u32).to_be_bytes(), &[0; 80]].concat();
            let track = [&[0; 76][..], &(width << 16).to_be_bytes(), &(height << 16).to_be_bytes()].concat();
            let movie = [boxed(b"mvhd", &header), boxed(b"trak", &boxed(b"tkhd", &track))].concat();
            let folder = crate::test_dirs::unique("r-interface-docs-videos");
            std::fs::create_dir_all(&folder)?;
            let file = folder.join("video.mp4");
            std::fs::write(&file, [boxed(b"ftyp", b"isom0000"), boxed(b"moov", &movie)].concat())?;
            Ok(format!("file:///{}", file.to_string_lossy().replace('\\', "/").trim_start_matches('/')))
        })?,
    )?;
    let (folder, made) = (std::cell::OnceCell::new(), std::cell::Cell::new(0));
    env.raw_set(
        "ImageFile",
        lua.create_function(move |_, (width, height, rgba): (u32, u32, LuaBuffer)| {
            let folder = folder.get_or_init(|| crate::test_dirs::unique("r-interface-docs-images"));
            std::fs::create_dir_all(folder)?;
            made.set(made.get() + 1);
            let file = folder.join(format!("{}.png", made.get()));
            crate::story_render::write_png(&file, &rgba.to_vec(), width, height).map_err(LuaError::external)?;
            Ok(format!("file:///{}", file.to_string_lossy().replace('\\', "/").trim_start_matches('/')))
        })?,
    )?;
    let pointing = engine.clone();
    env.raw_set(
        "Pointer",
        lua.create_function(move |_, ()| {
            let pointer = super::get(&pointing).map(|input| input.pointer_state(&pointing)).filter(|pointer| pointer.visible);
            Ok(pointer.map_or((None, None), |pointer| (Some(format!("{:?}", pointer.kind)), pointer.custom_icon)))
        })?,
    )?;
    let engine = engine.clone();
    env.raw_set(
        "DrawScreen",
        lua.create_function(move |lua, (root, r, g, b, rendered): (LuaValue, f64, f64, f64, Option<String>)| {
            let root = engine::lua::instance_id(&root).ok_or_else(|| LuaError::runtime("DrawScreen: instance expected"))?;
            engine::layout::update_all(&engine);
            let mut extra = Map::new();
            extra.insert("background".into(), json!([r, g, b]));
            extra.insert("diagnostics".into(), json!({}));
            let mut scene = export::build(&engine, &[root], &export::Records::default(), extra);
            if let (Some(picture), Some(nodes)) = (rendered, scene["nodes"].as_array_mut()) {
                for node in nodes {
                    if node["image"]["uri"].as_str().is_some_and(|uri| crate::assets::viewport_slot(uri).is_some()) {
                        node["image"]["uri"] = json!(picture);
                        node.as_object_mut().unwrap().remove("viewport");
                    }
                }
                if let Some(images) = scene["images"].as_array_mut() {
                    images.retain(|uri| uri.as_str().and_then(crate::assets::viewport_slot).is_none());
                    images.push(json!(picture));
                }
            }
            let pixels = draw(scene).map_err(LuaError::runtime)?;
            Ok((lua.create_buffer(&pixels.rgba)?, pixels.width, pixels.height))
        })?,
    )
}

/// Runs the cases of `source` (docs/`file`.luau; `file` None for a file read from disk, which records nothing), records
/// them and panics with every surprise. A text case needs a font: without Studio's and without a test font
/// (R_INTERFACE_TEST_FONT) `HasFont` is false and it is recorded as not run, a miss. So is a case that needs the fonts
/// Roblox's font names stand for, without Studio's (`HasStudioFonts`).
fn docs(file: Option<&str>, source: &str, touch: bool) {
    docs_on(file, source, true, |device| device.kind = touch.then_some(r_engine::client_profile::DeviceKind::Touch));
}

/// [`docs`] on the device `set` makes of one with an 800 x 600 screen and no top bar, with Studio's fonts when `studio` and
/// they are installed, else with the test's own (as CI has no Studio)
fn docs_on(file: Option<&str>, source: &str, studio: bool, set: impl FnOnce(&mut r_engine::client_profile::Device)) {
    let (lua, engine) = start_on("play", |device| {
        device.viewport = Some((800.0, 600.0));
        set(device);
    });
    // (a run joins its player once its project is mounted: the fields StarterPlayer sets)
    r_engine::lua::globals::join_local_player(&engine);
    let font = studio && crate::engine::text::fonts::discover_content_root().is_some();
    let own = !font && crate::assets::tests::test_font().is_some();
    if own {
        use crate::engine::{GuiEngine, text::TextEngine};
        let directory = crate::test_dirs::unique("r-interface-docs-fonts");
        std::fs::create_dir_all(&directory).unwrap();
        let fonts = crate::engine::cli::own_fonts(&directory, &crate::engine::default_repo());
        *engine.text().borrow_mut() = Some(TextEngine::new(fonts));
    }
    let prelude = match std::env::var("R_INTERFACE_DOCS_PRELUDE") {
        Ok(file) => std::fs::read_to_string(file).unwrap(),
        Err(_) => PRELUDE.to_string(),
    };
    let before = format!("local HasFont, HasStudioFonts = {}, {font}\n{prelude}\n", font || own);
    let offset = before.matches('\n').count() as u32;
    let reported: Rc<RefCell<Vec<Reported>>> = Rc::default();
    let sink = reported.clone();
    let drawn = engine.clone();
    let extra = move |lua: &Lua, env: &LuaTable| {
        drawing_hooks(lua, &drawn, env)?;
        let sink = sink.clone();
        let f = lua.create_function(move |_, r: Reported| {
            sink.borrow_mut().push(r);
            Ok(())
        })?;
        env.raw_set("Record", f)
    };
    run_with(&lua, &engine, &format!("{before}{source}\nReport()"), &extra);
    let shown = file.map_or("the file".to_string(), |f| format!("native/src/engine/input/docs/{f}.luau"));
    let mut cases = Vec::new();
    let mut surprises = Vec::new();
    for (page, quote, line, passed, message, known, skipped, covers) in reported.borrow().iter() {
        let line = line.saturating_sub(offset);
        let at = format!("{shown}:{line} [{page}] {quote}");
        if *passed && known.is_some() {
            surprises.push(format!("{at}\n    now passes: remove its {{ known = ... }}"));
        } else if !passed && !skipped && known.is_none() {
            surprises.push(format!("{at}\n    {}\n    fix it, or mark it {{ known = \"<why>\" }} if r-interface really differs", message.as_deref().unwrap_or("failed")));
        }
        let note = if *skipped { message.clone() } else if *passed { None } else { known.clone() };
        let covers = covers.as_deref().unwrap_or("").split(',').map(str::trim).filter(|c| !c.is_empty()).map(String::from).collect();
        cases.push(Case { name: format!("{page}: {quote}"), page: page.clone(), covers, path: shown.clone(), line, matched: *passed, note });
    }
    if let Some(file) = file {
        record_cases(&format!("docs-{file}"), &cases);
    }
    assert!(!cases.is_empty(), "{shown}: no cases ran");
    assert!(surprises.is_empty(), "{} of {} cases surprise:\n{}", surprises.len(), cases.len(), surprises.join("\n"));
}

/// Runs one file from disk (R_INTERFACE_DOCS_CASE), to write cases without building again
#[test]
#[ignore]
fn docs_case_from_a_file() {
    let file = std::env::var("R_INTERFACE_DOCS_CASE").expect("R_INTERFACE_DOCS_CASE");
    docs(None, &std::fs::read_to_string(&file).unwrap(), std::env::var("R_INTERFACE_DOCS_TOUCH").is_ok());
}

#[test]
fn layout_as_documented() {
    docs(Some("layout"), include_str!("docs/layout.luau"), false);
}

#[test]
fn lists_grids_and_tables_as_documented() {
    docs(Some("lists"), include_str!("docs/lists.luau"), false);
}

#[test]
fn pages_and_scrolling_as_documented() {
    docs(Some("pages_and_scrolling"), include_str!("docs/pages_and_scrolling.luau"), false);
}

#[test]
fn text_as_documented() {
    docs(Some("text"), include_str!("docs/text.luau"), false);
}

#[test]
fn input_focus_and_selection_as_documented() {
    docs(Some("input"), include_str!("docs/input.luau"), false);
}

#[test]
fn drag_detectors_as_documented() {
    docs(Some("drag"), include_str!("docs/drag.luau"), false);
}

#[test]
fn touch_as_documented() {
    docs(Some("touch"), include_str!("docs/touch.luau"), true);
}

#[test]
fn gamepad_navigation_as_documented() {
    docs(Some("navigation"), include_str!("docs/navigation.luau"), false);
}

#[test]
fn play_defaults_as_documented() {
    docs(Some("play_defaults"), include_str!("docs/play_defaults.luau"), false);
}

#[test]
fn user_input_as_documented() {
    docs(Some("user_input"), include_str!("docs/user_input.luau"), false);
}

#[test]
fn players_and_humanoids_as_documented() {
    docs(Some("characters"), include_str!("docs/characters.luau"), false);
}

#[test]
fn sound_playback_as_documented() {
    docs(Some("sound"), include_str!("docs/sound.luau"), false);
}

#[test]
fn world_input_as_documented() {
    docs(Some("world_input"), include_str!("docs/world_input.luau"), false);
}

#[test]
fn detectors_and_prompts_as_documented() {
    docs(Some("detectors_and_prompts"), include_str!("docs/detectors_and_prompts.luau"), false);
}

#[test]
fn camera_as_documented() {
    docs(Some("camera"), include_str!("docs/camera.luau"), false);
}

#[test]
fn input_actions_as_documented() {
    docs(Some("input_actions"), include_str!("docs/input_actions.luau"), false);
}

#[test]
fn gamepad_cursor_and_haptics_as_documented() {
    docs(Some("devices"), include_str!("docs/devices.luau"), false);
}

#[test]
fn teleport_options_as_documented() {
    docs(Some("teleport"), include_str!("docs/teleport.luau"), false);
}

#[test]
fn gui_base_properties_as_documented() {
    docs(Some("gui_layout_api"), include_str!("docs/gui_layout_api.luau"), false);
}

#[test]
fn scrolling_frame_properties_as_documented() {
    docs(Some("gui_scroll_api"), include_str!("docs/gui_scroll_api.luau"), true);
}

#[test]
fn text_properties_and_fonts_as_documented() {
    docs(Some("gui_text_api"), include_str!("docs/gui_text_api.luau"), false);
}

/// The same cases with the test's own fonts, as a runner without Studio has them (they record nothing): Font.Code is
/// monospace there too
#[test]
fn text_properties_and_fonts_as_documented_without_studio() {
    docs_on(None, include_str!("docs/gui_text_api.luau"), false, |_| {});
}

#[test]
fn top_bar_insets_as_documented() {
    docs_on(Some("gui_topbar_api"), include_str!("docs/gui_topbar_api.luau"), true, |device| device.topbar_inset = Some(58.0));
}

#[test]
fn screens_with_cutouts_as_documented() {
    docs_on(Some("gui_safe_area_api"), include_str!("docs/gui_safe_area_api.luau"), true, |device| {
        device.kind = Some(r_engine::client_profile::DeviceKind::Phone);
        device.viewport = Some((851.0, 392.0));
        device.topbar_inset = Some(58.0);
        device.safe_insets = Some([59.0, 0.0, 59.0, 21.0]);
    });
}

#[test]
fn gui_drawing_as_documented() {
    docs(Some("gui_draw_api"), include_str!("docs/gui_draw_api.luau"), false);
}

#[test]
fn drawn_objects_and_images_as_documented() {
    docs(Some("gui_render_api"), include_str!("docs/gui_render_api.luau"), false);
}

#[test]
fn drawn_effects_and_text_as_documented() {
    docs(Some("gui_effects_api"), include_str!("docs/gui_effects_api.luau"), false);
}

#[test]
fn gui_containers_as_documented() {
    docs(Some("gui_containers_api"), include_str!("docs/gui_containers_api.luau"), false);
}

#[test]
fn style_sheets_as_documented() {
    docs(Some("gui_styles_api"), include_str!("docs/gui_styles_api.luau"), false);
}

#[test]
fn drag_detector_properties_as_documented() {
    docs(Some("gui_drag_api"), include_str!("docs/gui_drag_api.luau"), false);
}

#[test]
fn enum_items_as_documented() {
    docs(Some("enums"), include_str!("docs/enums.luau"), false);
}

#[test]
fn prompts_detectors_and_tools_as_documented() {
    docs(Some("world_objects"), include_str!("docs/world_objects.luau"), false);
}

#[test]
fn input_services_as_documented() {
    docs(Some("input_service"), include_str!("docs/input_service.luau"), false);
}

#[test]
fn players_and_starter_containers_as_documented() {
    docs(Some("players"), include_str!("docs/players.luau"), false);
}

#[test]
fn humanoid_camera_teleport_and_vr_as_documented() {
    docs(Some("humanoid_camera"), include_str!("docs/humanoid_camera.luau"), false);
}

#[test]
fn audio_api_as_documented() {
    docs(Some("audio"), include_str!("docs/audio.luau"), false);
}

#[test]
fn gui_pointer_input_as_documented() {
    docs(Some("gui_pointer_input"), include_str!("docs/gui_pointer_input.luau"), false);
}

#[test]
fn touches_and_gestures_as_documented() {
    docs(Some("touch_and_gui_input"), include_str!("docs/touch_and_gui_input.luau"), true);
}
