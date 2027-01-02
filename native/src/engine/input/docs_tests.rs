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

use r_engine::luau::prelude::*;
use serde_json::{Map, Value as Json, json};

use super::test_hooks::{run_with, start_options};
use crate::engine::{self, Engine, cli::SceneOutput, export};
use crate::parity_record::{Case, record_cases};
use crate::story_render::{Pixels, RenderOptions, StoryRenderer};

const PRELUDE: &str = include_str!("docs/prelude.luau");

/// What one case reported: (page, quote, line in the chunk, passed, message, known note, skipped, the other members it
/// checks, comma-separated, whether it needs a Studio install)
pub(super) type Reported = (String, String, u32, bool, Option<String>, Option<String>, bool, Option<String>, Option<bool>);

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
                let output = SceneOutput { text: String::new(), scene, status: "ok".into(), nodes, lines: 0, dependencies: Vec::new(), frames: 0, seconds: 0.0, fps: 60.0, timeouts: Default::default() };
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
    env.raw_put("CannotDraw", lua.create_scalar(c"CannotDraw", |_, _| Ok(cannot_draw()))?)?;
    env.raw_put(
        "VideoFile",
        lua.create_scalar(c"VideoFile", |_, args| {
            let seconds: f64 = LuaValue::argument(args, 0)?;
            let width: u32 = LuaValue::argument(args, 1)?;
            let height: u32 = LuaValue::argument(args, 2)?;
            let boxed = |kind: &[u8; 4], contents: &[u8]| [&(contents.len() as u32 + 8).to_be_bytes()[..], kind, contents].concat();
            let header = [&[0; 12][..], &1000_u32.to_be_bytes(), &((seconds * 1000.0).round() as u32).to_be_bytes(), &[0; 80]].concat();
            let track = [&[0; 76][..], &(width << 16).to_be_bytes(), &(height << 16).to_be_bytes()].concat();
            let movie = [boxed(b"mvhd", &header), boxed(b"trak", &boxed(b"tkhd", &track))].concat();
            let folder = crate::test_dirs::unique("r-interface-docs-videos");
            std::fs::create_dir_all(&folder).map_err(|error| LuaError::message(error.to_string()))?;
            let file = folder.join("video.mp4");
            std::fs::write(&file, [boxed(b"ftyp", b"isom0000"), boxed(b"moov", &movie)].concat()).map_err(|error| LuaError::message(error.to_string()))?;
            Ok(format!("file:///{}", file.to_string_lossy().replace('\\', "/").trim_start_matches('/')))
        })?,
    )?;
    let (folder, made) = (std::cell::OnceCell::new(), std::cell::Cell::new(0));
    env.raw_put(
        "ImageFile",
        lua.create_scalar(c"ImageFile", move |_, args| {
            let width: u32 = LuaValue::argument(args, 0)?;
            let height: u32 = LuaValue::argument(args, 1)?;
            let rgba: LuaBuffer = LuaValue::argument(args, 2)?;
            let folder = folder.get_or_init(|| crate::test_dirs::unique("r-interface-docs-images"));
            std::fs::create_dir_all(folder).map_err(|error| LuaError::message(error.to_string()))?;
            made.set(made.get() + 1);
            let file = folder.join(format!("{}.png", made.get()));
            crate::story_render::write_png(&file, &rgba.to_bytes()?, width, height).map_err(|error| LuaError::message(error.to_string()))?;
            Ok(format!("file:///{}", file.to_string_lossy().replace('\\', "/").trim_start_matches('/')))
        })?,
    )?;
    let pointing = engine.clone();
    env.raw_put(
        "Pointer",
        lua.create_function(c"Pointer", move |lua, _| {
            let pointer = super::get(&pointing).map(|input| input.pointer_state(&pointing)).filter(|pointer| pointer.visible);
            let (kind, icon) = pointer.map_or((None, None), |pointer| (Some(format!("{:?}", pointer.kind)), pointer.custom_icon));
            use r_engine::luau::Scalar;
            Ok([kind.value(lua)?, icon.value(lua)?].into())
        })?,
    )?;
    let engine = engine.clone();
    env.raw_put(
        "DrawScreen",
        lua.create_function(c"DrawScreen", move |lua, args| {
            let root: LuaValue = LuaValue::argument(args, 0)?;
            let r: f64 = LuaValue::argument(args, 1)?;
            let g: f64 = LuaValue::argument(args, 2)?;
            let b: f64 = LuaValue::argument(args, 3)?;
            let rendered: Option<String> = LuaValue::argument(args, 4)?;
            let root = engine::lua::instance_id(&root).ok_or_else(|| LuaError::message("DrawScreen: instance expected"))?;
            engine::layout::update_all(&engine);
            let mut extra = Map::new();
            extra.insert("background".into(), json!([r, g, b]));
            extra.insert("diagnostics".into(), json!({}));
            let mut scene = export::build(&engine, &[root], extra);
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
            let pixels = draw(scene).map_err(LuaError::message)?;
            Ok([lua.create_buffer(&pixels.rgba)?.into(), pixels.width.into(), pixels.height.into()].into())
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
    let (reported, offset, _) = run_docs(file, source, studio, set, None);
    report(file, &reported, offset);
}

/// [`docs`] with each case in an engine of its own: for cases whose subject keeps what an earlier case did to it (Roblox's camera
/// and control scripts, which a case can't start afresh)
fn docs_each(file: Option<&str>, source: &str, touch: bool) {
    let device = |device: &mut r_engine::client_profile::Device| device.kind = touch.then_some(r_engine::client_profile::DeviceKind::Touch);
    let (mut reported, offset, total) = run_docs(file, source, true, device, Some(1));
    for only in 2..=total {
        reported.extend(run_docs(file, source, true, device, Some(only)).0);
    }
    report(file, &reported, offset);
}

/// Runs the cases of `source` as [`docs_on`] does, or with `only` the one case of that number (from 1): what they reported, the chunk's
/// lines before the file's own, and with `only` how many cases the file has
fn run_docs(file: Option<&str>, source: &str, studio: bool, set: impl FnOnce(&mut r_engine::client_profile::Device), only: Option<u32>) -> (Vec<Reported>, u32, u32) {
    // (as `r-interface play` runs a published place: physics on, its default, and a GameId, without which a client knows no
    // Player.User)
    let mut options = crate::engine::options();
    options.profile.device.topbar_inset = None;
    options.profile.device.kind = None;
    options.profile.device.viewport = Some((800.0, 600.0));
    set(&mut options.profile.device);
    if matches!(options.profile.device.kind, Some(r_engine::client_profile::DeviceKind::Touch)) {
        // ("a component found in most mobile devices": Roblox's reference, UserInputService.AccelerometerEnabled, GyroscopeEnabled)
        options.profile.device.inputs.accelerometer = Some(true);
        options.profile.device.inputs.gyroscope = Some(true);
    }
    options.profile.game.game_id = Some(1.0);
    options.mode = "play".to_string();
    options.physics = true;
    if matches!(file, Some("sound" | "audio")) || std::env::var("R_INTERFACE_DOCS_SOUNDS").is_ok() {
        options.repo = with_sound();
    }
    let (lua, engine) = start_options(options);
    // (a run joins its player once its project is mounted: the fields StarterPlayer sets)
    r_engine::lua::globals::join_local_player(&engine);
    let font = studio && crate::engine::text::fonts::discover_content_root().is_some();
    let own = !font && crate::test_dirs::test_font().is_some();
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
    let total: Rc<std::cell::Cell<u32>> = Rc::default();
    let counted = total.clone();
    let heard = hear_sounds(&engine);
    let (hearing, drawn) = (engine.clone(), engine.clone());
    let extra = move |lua: &Lua, env: &LuaTable| {
        drawing_hooks(lua, &drawn, env)?;
        sound_hooks(lua, env, &hearing, &heard)?;
        screen_hooks(lua, env, &hearing)?;
        #[cfg(feature = "desktop")]
        window_hooks(lua, env)?;
        let sink = sink.clone();
        let heard = heard.clone();
        let f = lua.create_action(c"Record", move |_, args| {
            let r: Reported = (
                LuaValue::argument(args, 0)?, LuaValue::argument(args, 1)?, LuaValue::argument(args, 2)?,
                LuaValue::argument(args, 3)?, LuaValue::argument(args, 4)?, LuaValue::argument(args, 5)?,
                LuaValue::argument(args, 6)?, LuaValue::argument(args, 7)?, LuaValue::argument(args, 8)?,
            );
            // A later case must not resolve mixer events for Sounds that this case destroyed.
            heard.borrow_mut().clear();
            sink.borrow_mut().push(r);
            Ok(())
        })?;
        env.raw_put("Record", f)?;
        // (prelude.luau `Case`: the one case this run is for, and how many the file has)
        env.raw_put("Only", only.map_or(LuaValue::Boolean(false), |only| LuaValue::Number(f64::from(only))))?;
        let counted = counted.clone();
        let total = lua.create_action(c"Total", move |_, args| {
            let count: u32 = LuaValue::argument(args, 0)?;
            counted.set(count);
            Ok(())
        })?;
        env.raw_put("Total", total)
    };
    run_with(&lua, &engine, &format!("{before}{source}\nReport()"), &extra);
    let reported = reported.take();
    (reported, offset, total.get())
}

/// Records the cases of `file` and panics with every surprise ([`docs`]); `offset` the chunk's lines before the file's own
pub(super) fn report(file: Option<&str>, reported: &[Reported], offset: u32) {
    let shown = file.map_or("the file".to_string(), |f| format!("native/src/engine/input/docs/{f}.luau"));
    let mut cases = Vec::new();
    let mut surprises = Vec::new();
    for (page, quote, line, passed, message, known, skipped, covers, needs) in reported.iter() {
        let line = line.saturating_sub(offset);
        let at = format!("{shown}:{line} [{page}] {quote}");
        if *passed && known.is_some() {
            surprises.push(format!("{at}\n    now passes: remove its {{ known = ... }}"));
        } else if !passed && !skipped && known.is_none() {
            surprises.push(format!("{at}\n    {}\n    fix it, or mark it {{ known = \"<why>\" }} if r-interface really differs", message.as_deref().unwrap_or("failed")));
        }
        let note = if *skipped { message.clone() } else if *passed { None } else { known.clone() };
        let covers = covers.as_deref().unwrap_or("").split(',').map(str::trim).filter(|c| !c.is_empty()).map(String::from).collect();
        cases.push(Case { name: format!("{page}: {quote}"), page: page.clone(), covers, path: shown.clone(), line, matched: *passed, note, needs_install: *needs == Some(true), not_run: *skipped });
    }
    if let Some(file) = file {
        record_cases(&format!("docs-{file}"), &cases);
    }
    assert!(!cases.is_empty(), "{shown}: no cases ran");
    assert!(surprises.is_empty(), "{} of {} cases surprise:\n{}", surprises.len(), cases.len(), surprises.join("\n"));
}

/// A folder whose download cache holds the cases' one sound, `rbxassetid://9200000001`: 3 s of silence made here, 125 MPEG-1 Layer III
/// frames of 1152 samples at 48 kHz (32 kb/s mono: 96 bytes a frame, all zero after the header).
fn with_sound() -> std::path::PathBuf {
    let directory = crate::test_dirs::unique("r-interface-docs-sounds");
    let cache = r_engine::state_dir(&directory).join("sounds");
    std::fs::create_dir_all(&cache).unwrap();
    let mut frame = [0u8; 96];
    frame[..4].copy_from_slice(&[0xff, 0xfb, 0x14, 0xc4]);
    std::fs::write(cache.join("9200000001"), frame.repeat(125)).unwrap();
    directory
}

/// What the engine tells a mixer, as it happens: what happened, the Sound, and what plays
type HeardSounds = Rc<RefCell<Vec<(&'static str, r_engine::InstanceId, r_engine::world::sound::Heard)>>>;

/// Listens as a recording or a mixer does ([`r_engine::world::sound::Sounds::observe`]).
fn hear_sounds(engine: &Rc<r_engine::Engine>) -> HeardSounds {
    use r_engine::world::sound::{Change, heard};
    let log: HeardSounds = Rc::default();
    let sink = log.clone();
    engine.state.borrow_mut().sounds.observe(Rc::new(move |state, id, change| {
        let what = match change {
            Change::Play => "play",
            Change::Resume => "resume",
            Change::Pause => "pause",
            Change::Stop => "stop",
            Change::End => "end",
            Change::Set => "set",
            Change::Local => "local",
            Change::Removed { .. } => "removed",
        };
        if let Some(played) = heard(state, id, change) {
            sink.borrow_mut().push((what, id, played));
        }
    }));
    log
}

/// The sound cases' hooks: `TakeHeard()` gives what a mixer was told since the last call, as { What, Sound, SoundId, Volume,
/// GroupVolume, Speed, Position, Looped }; `HeardFrom()` the CFrame the world's Sounds are heard from, nil where nothing is heard;
/// `Attenuation(mode, min, max, scale, distance)` the gain r-object's mixer gives a placed Sound of that RollOffMode, those
/// RollOffMinDistance and RollOffMaxDistance and SoundService's RolloffScale at that distance from the listener (`r-object video`
/// mixes a recording's sound log with it: a Sound in the world is heard nowhere else).
fn sound_hooks(lua: &Lua, env: &LuaTable, engine: &Rc<r_engine::Engine>, heard: &HeardSounds) -> LuaResult<()> {
    #[cfg(feature = "desktop")]
    env.raw_put(
        "Attenuation",
        lua.create_scalar(c"Attenuation", |_, args| {
            let mode: String = LuaValue::argument(args, 0)?;
            let min: f64 = LuaValue::argument(args, 1)?;
            let max: f64 = LuaValue::argument(args, 2)?;
            let scale: f64 = LuaValue::argument(args, 3)?;
            let distance: f64 = LuaValue::argument(args, 4)?;
            use r_object::RollOffMode;
            let mode = match mode.as_str() {
                "Linear" => RollOffMode::Linear,
                "LinearSquare" => RollOffMode::LinearSquare,
                "InverseTapered" => RollOffMode::InverseTapered,
                _ => RollOffMode::Inverse,
            };
            Ok(r_object::attenuation(mode, min, max, scale, distance))
        })?,
    )?;
    let (e, log) = (engine.clone(), heard.clone());
    env.raw_put(
        "TakeHeard",
        lua.create_scalar(c"TakeHeard", move |lua, _| {
            let rows = lua.create_table()?;
            for (what, id, played) in log.take() {
                let row = lua.create_table()?;
                row.raw_put("What", what)?;
                row.raw_put("Sound", r_engine::lua::instance_value(lua, &e, id)?)?;
                row.raw_put("SoundId", lua.create_string(played.sound_id.as_bytes())?)?;
                row.raw_put("Volume", played.volume)?;
                row.raw_put("GroupVolume", played.group_volume)?;
                row.raw_put("Speed", played.speed)?;
                row.raw_put("Position", played.position)?;
                row.raw_put("Looped", played.looped)?;
                rows.raw_push(row)?;
            }
            Ok(rows)
        })?,
    )?;
    let e = engine.clone();
    env.raw_put(
        "HeardFrom",
        lua.create_function_one(c"HeardFrom", move |lua, _| {
            let camera = r_engine::world::camera::current(&e);
            let state = e.state.borrow();
            let camera = camera.and_then(|camera| state.dom.raw_get(camera, r_engine::world::cframe_name(&e)));
            let camera = r_engine::world::frame::affine_of(camera);
            let Some(at) = r_engine::world::sound::listener_cframe(&state, &e, camera) else { return Ok(LuaValue::Nil) };
            let (m, p) = (at.matrix3, at.translation);
            let parts = [p.x, p.y, p.z, m.x_axis.x, m.y_axis.x, m.z_axis.x, m.x_axis.y, m.y_axis.y, m.z_axis.y, m.x_axis.z, m.y_axis.z, m.z_axis.z];
            Ok(LuaValue::Table(lua.sequence(parts)?))
        })?,
    )
}

/// Hooks for what the player sees and for a join: `Join()` gives the local player what a joining player takes from StarterPlayer,
/// again; `PlayerScripts()` starts Roblox's default player scripts from this machine's Studio install, as a play session does, and is
/// false where there is none; `Highlight()` the node drawn over the selected object of the PlayerGui, as the scene has it, nil with none. (The cursor the
/// app draws is [`drawing_hooks`]' `Pointer()`.)
fn screen_hooks(lua: &Lua, env: &LuaTable, engine: &Rc<r_engine::Engine>) -> LuaResult<()> {
    let e = engine.clone();
    env.raw_put(
        "Join",
        lua.create_action(c"Join", move |_, _| {
            r_engine::lua::globals::join_local_player(&e);
            Ok(())
        })?,
    )?;
    // A player's menu choice fires the usual property signals without going through a game script's setter.
    let e = engine.clone();
    env.raw_put(
        "SetUserMode",
        lua.create_action(c"SetUserMode", move |_, args| {
            let settings: LuaValue = LuaValue::argument(args, 0)?;
            let value: LuaValue = LuaValue::argument(args, 1)?;
            let id = r_engine::lua::instance_id(&settings).ok_or_else(|| LuaError::message("UserGameSettings expected"))?;
            if Some(e.state.borrow().dom.at(id).class) != e.reflection.class_id("UserGameSettings") {
                return Err(LuaError::message("UserGameSettings expected"));
            }
            let item = super::enum_arg(&value).ok_or_else(|| LuaError::message("mode expected"))?;
            let mode = e.reflection.enum_item_type_name(item);
            if !matches!(mode, "ComputerMovementMode" | "TouchMovementMode" | "ComputerCameraMovementMode" | "TouchCameraMovementMode") {
                return Err(LuaError::message("camera or movement mode expected"));
            }
            let name = e.reflection.name_id(mode).ok_or_else(|| LuaError::message("unknown mode"))?;
            r_engine::lua::instance::set_property(&e, id, name, r_engine::Value::EnumItem(item));
            Ok(())
        })?,
    )?;
    // (whether this machine has a Studio install, whose files r-engine reads in place: an `install` case's condition)
    env.raw_put("StudioInstall", lua.create_scalar(c"StudioInstall", |_, _| Ok(r_engine::player_scripts::install().is_some()))?)?;
    let e = engine.clone();
    env.raw_put(
        "PlayerScripts",
        lua.create_scalar(c"PlayerScripts", move |lua, _| {
            use r_engine::player_scripts;
            if player_scripts::install().is_none() {
                return Ok(false);
            }
            player_scripts::prepare(&e);
            player_scripts::insert(&e);
            player_scripts::start_on_client(lua, &e)?;
            Ok(true)
        })?,
    )?;
    let e = engine.clone();
    env.raw_put(
        "Highlight",
        lua.create_function_one(c"Highlight", move |lua, args| {
            let root: LuaValue = LuaValue::argument(args, 0)?;
            crate::engine::layout::update_all(&e);
            let root = r_engine::lua::instance_id(&root).ok_or_else(|| LuaError::message("instance expected"))?;
            let scene = crate::engine::export::build(&e, &[root], Default::default());
            // (export.rs SELECTION_NODE)
            let node = scene["nodes"].as_array().and_then(|nodes| nodes.iter().find(|node| node["id"] == u32::MAX));
            node.map_or(Ok(LuaValue::Nil), |node| lua.from_json(node))
        })?,
    )
}

/// The input `r-interface play` makes of its window's own events, as lists of events for `Send`: `WindowKey(name, down)` of a key's (winit's
/// name of the key by its place), `WindowPad(name, down, number, micro)` of a gamepad's button (gilrs' name of it) and
/// `WindowStick(stick, x, y, number)` of a gamepad's stick.
#[cfg(feature = "desktop")]
fn window_hooks(lua: &Lua, env: &LuaTable) -> LuaResult<()> {
    use crate::play::keys;
    use gilrs::Button;
    use winit::keyboard::{KeyCode as Key, PhysicalKey};
    let held = RefCell::new(keys::WindowKeys::default());
    let key = lua.create_function_one(c"WindowKey", move |lua, args| {
        let name: String = LuaValue::argument(args, 0)?;
        let down: bool = LuaValue::argument(args, 1)?;
        const KEYS: &[Key] = &[
            Key::KeyA, Key::KeyB, Key::KeyC, Key::KeyD, Key::KeyE, Key::KeyF, Key::KeyG, Key::KeyH, Key::KeyI, Key::KeyJ, Key::KeyK,
            Key::KeyL, Key::KeyM, Key::KeyN, Key::KeyO, Key::KeyP, Key::KeyQ, Key::KeyR, Key::KeyS, Key::KeyT, Key::KeyU, Key::KeyV,
            Key::KeyW, Key::KeyX, Key::KeyY, Key::KeyZ, Key::Digit0, Key::Digit1, Key::Digit2, Key::Digit3, Key::Digit4, Key::Digit5,
            Key::Digit6, Key::Digit7, Key::Digit8, Key::Digit9, Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8,
            Key::F9, Key::F10, Key::F11, Key::F12, Key::F13, Key::F14, Key::F15, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft,
            Key::ArrowRight, Key::Enter, Key::Escape, Key::Tab, Key::Backspace, Key::Space, Key::Insert, Key::Delete, Key::Home, Key::End,
            Key::PageUp, Key::PageDown, Key::Backquote, Key::Minus, Key::Semicolon, Key::Quote, Key::Comma, Key::Period, Key::Slash,
            Key::Equal, Key::BracketLeft, Key::BracketRight, Key::Backslash, Key::Numpad0, Key::Numpad1, Key::Numpad2, Key::Numpad3,
            Key::Numpad4, Key::Numpad5, Key::Numpad6, Key::Numpad7, Key::Numpad8, Key::Numpad9, Key::NumpadDecimal, Key::NumpadDivide,
            Key::NumpadMultiply, Key::NumpadSubtract, Key::NumpadAdd, Key::NumpadEnter, Key::NumpadEqual, Key::NumLock, Key::CapsLock,
            Key::ScrollLock, Key::ShiftLeft, Key::ShiftRight, Key::ControlLeft, Key::ControlRight, Key::AltLeft, Key::AltRight,
            Key::SuperLeft, Key::SuperRight, Key::ContextMenu,
        ];
        let key = KEYS.iter().find(|key| format!("{key:?}") == name).ok_or_else(|| LuaError::message(format!("the window has no key {name}")))?;
        let mut held = held.borrow_mut();
        held.key(PhysicalKey::Code(*key), down, 0, true);
        lua.from_json(&Json::Array(held.take().into_iter().map(|key| keys::placed_input(key.code, key.down)).collect()))
    })?;
    env.raw_put("WindowKey", key)?;
    let button = lua.create_function_one(c"WindowPad", |lua, args| {
        let name: String = LuaValue::argument(args, 0)?;
        let down: bool = LuaValue::argument(args, 1)?;
        let number: Option<usize> = LuaValue::argument(args, 2)?;
        let micro: Option<bool> = LuaValue::argument(args, 3)?;
        const BUTTONS: &[Button] = &[
            Button::South, Button::East, Button::North, Button::West, Button::LeftTrigger, Button::LeftTrigger2, Button::RightTrigger, Button::RightTrigger2,
            Button::Select, Button::Start, Button::LeftThumb, Button::RightThumb, Button::DPadUp, Button::DPadDown, Button::DPadLeft, Button::DPadRight,
        ];
        let button = BUTTONS.iter().find(|button| format!("{button:?}") == name).ok_or_else(|| LuaError::message(format!("a gamepad has no button {name}")))?;
        let code = keys::gamepad_code(&format!("{button:?}"), micro == Some(true));
        lua.from_json(&Json::Array(code.into_iter().map(|code| keys::button_input(number.unwrap_or(1), code, down)).collect()))
    })?;
    env.raw_put("WindowPad", button)?;
    let sticks = RefCell::new(std::collections::HashMap::<usize, [(f32, f32); 2]>::new());
    let stick = lua.create_function_one(c"WindowStick", move |lua, args| {
        let stick: usize = LuaValue::argument(args, 0)?;
        let x: f32 = LuaValue::argument(args, 1)?;
        let y: f32 = LuaValue::argument(args, 2)?;
        let number: Option<usize> = LuaValue::argument(args, 3)?;
        let number = number.unwrap_or(1);
        let mut sticks = sticks.borrow_mut();
        let held = sticks.entry(number).or_default();
        let mut axes = *held;
        axes[stick - 1] = (x, y);
        lua.from_json(&Json::Array(keys::stick_inputs(number, held, axes)))
    })?;
    env.raw_put("WindowStick", stick)
}

/// Runs one file from disk (R_INTERFACE_DOCS_CASE), to write cases without building again
#[test]
#[ignore]
fn docs_case_from_a_file() {
    let file = std::env::var("R_INTERFACE_DOCS_CASE").expect("R_INTERFACE_DOCS_CASE");
    docs(None, &std::fs::read_to_string(&file).unwrap(), std::env::var("R_INTERFACE_DOCS_TOUCH").is_ok());
}

/// Every docs file with a parity-page marker in the comments at its top (`-- parity-page: category=<id> group="<name>"`,
/// tools/parity-page/README.md "Adding a docs file"), run as the tests below run theirs: on a touch device with `device=touch`,
/// each case in an engine of its own with `cases=apart`. A new docs file needs no test of its own here, so files added at the
/// same time never edit one line. collect.mjs checks the marker's fields; a file both marked and run by its own test below
/// would run twice, and stops this test.
#[test]
fn docs_files_with_a_marker_as_documented() {
    let dir = crate::native_dir().join("src/engine/input/docs");
    let own_tests = include_str!("docs_tests.rs");
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|entry| entry.unwrap().path()).filter(|path| path.extension().is_some_and(|x| x == "luau")).collect();
    files.sort();
    let mut failed = Vec::new();
    for path in files {
        let source = std::fs::read_to_string(&path).unwrap();
        let marker = source
            .lines()
            .take_while(|line| line.trim().is_empty() || line.trim_start().starts_with("--"))
            .find_map(|line| line.trim_start().strip_prefix("--").map(str::trim_start).and_then(|rest| rest.strip_prefix("parity-page")))
            .map(|rest| rest.trim_start().trim_start_matches(':').to_string());
        let Some(marker) = marker else { continue };
        let name = path.file_stem().unwrap().to_str().unwrap().to_string();
        let own = ["include_str!(\"docs/", name.as_str(), ".luau\")"].concat();
        assert!(!own_tests.contains(&own), "docs/{name}.luau has a parity-page marker and a test of its own in docs_tests.rs: keep one");
        let words: Vec<&str> = marker.split_whitespace().collect();
        let touch = words.contains(&"device=touch");
        let apart = words.contains(&"cases=apart");
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            if apart { docs_each(Some(name.as_str()), &source, touch) } else { docs(Some(name.as_str()), &source, touch) }
        }));
        if ran.is_err() {
            failed.push(name);
        }
    }
    assert!(failed.is_empty(), "docs files that failed (their messages are above): {failed:?}");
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
fn gamepads_and_input_actions_as_documented() {
    docs(Some("gamepads"), include_str!("docs/gamepads.luau"), false);
}

#[test]
fn motion_sensors_as_documented() {
    docs(Some("sensors"), include_str!("docs/sensors.luau"), true);
}

#[test]
fn cursor_and_selection_pictures_as_documented() {
    docs(Some("cursor"), include_str!("docs/cursor.luau"), false);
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
fn sound_messages_belong_to_one_docs_case() {
    let source = r#"
local function Play()
	local S = New("Sound", { SoundId = "rbxassetid://9200000001" }, workspace)
	Frames(2)
	S:Play()
	return S
end
local Kept
Case("Mixer", "a case leaves an unread message", function()
	Kept = Play()
	local Rows = TakeHeard()
	Eq(Rows[#Rows].What, "play", "own playback")
	Eq(Rows[#Rows].Sound, Kept, "own sound")
	Kept:Stop()
end)
Case("Mixer", "the next case starts empty", function()
	local Rows = TakeHeard()
	Eq(#Rows, 0, "rows from previous cases")
	Kept:Destroy()
end)
"#;
    let (reported, offset, _) = run_docs(Some("sound"), source, false, |_| {}, None);
    assert_eq!(reported.len(), 2);
    report(None, &reported, offset);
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

/// A phone held on its side, then one held upright: the second run records nothing, the cases being the same
#[test]
fn a_phones_orientation_as_documented() {
    for (file, viewport) in [(Some("orientation"), (844.0, 390.0)), (None, (390.0, 844.0))] {
        docs_on(file, include_str!("docs/orientation.luau"), true, |device| {
            device.kind = Some(r_engine::client_profile::DeviceKind::Phone);
            device.viewport = Some(viewport);
        });
    }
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

#[test]
fn camera_and_movement_modes_as_documented() {
    docs_each(Some("modes"), include_str!("docs/modes.luau"), false);
}

#[test]
fn touch_camera_and_movement_modes_as_documented() {
    docs_each(Some("modes_touch"), include_str!("docs/modes_touch.luau"), true);
}

#[test]
fn input_types_and_modifiers_as_documented() {
    docs(Some("input_types"), include_str!("docs/input_types.luau"), false);
}

#[test]
fn touch_input_types_as_documented() {
    docs(Some("input_types_touch"), include_str!("docs/input_types_touch.luau"), true);
}

#[test]
fn virtual_keys_as_documented() {
    docs(Some("virtual_keys"), include_str!("docs/virtual_keys.luau"), false);
}

#[cfg(feature = "desktop")]
#[test]
fn window_keys_as_documented() {
    docs(Some("keys"), include_str!("docs/keys.luau"), false);
}
