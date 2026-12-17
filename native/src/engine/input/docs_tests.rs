//! What Roblox's public documentation states about layout, text and input (create.roblox.com/docs, creator-docs at
//! 922ac3d7c12ab39fddc98867221b3c7ee9c71b8b), one case per quoted sentence: each `docs/<page>.luau` is a list of
//! `Case(page, quote, function(Gui) ... end, options)`, run in a playing client of 800 x 600 logical px. Nothing here was
//! measured in Roblox: the expected values are the documentation's.
//!
//! Every case goes on the parity page (group `docs-<file>`, native/src/parity_record.rs) by name. A case marked
//! `{ known = "<why>" }` is a difference r-interface still has: it counts as a miss and the test passes while it fails. The
//! test fails on any surprise: a case that fails without a known note, or a known case that now passes.

use std::cell::RefCell;
use std::rc::Rc;

use mlua::prelude::*;

use super::tests::{run_with, start_with};
use crate::parity_record::{Case, record_cases};

const PRELUDE: &str = include_str!("docs/prelude.luau");

/// What one case reported: (page, quote, line in the chunk, passed, message, known note, skipped, the other members it
/// checks, comma-separated)
type Reported = (String, String, u32, bool, Option<String>, Option<String>, bool, Option<String>);

/// Runs the cases of `source` (docs/`file`.luau; `file` None for a file read from disk, which records nothing), records
/// them and panics with every surprise. A text case needs a font: without Studio's and without a test font
/// (R_INTERFACE_TEST_FONT) `HasFont` is false and it is recorded as not run, a miss.
fn docs(file: Option<&str>, source: &str, touch: bool) {
    docs_with(file, source, touch, true);
}

/// [`docs`], with Studio's fonts when `studio` and they are installed, else with the test's own (as CI has no Studio)
fn docs_with(file: Option<&str>, source: &str, touch: bool, studio: bool) {
    let (lua, engine) = start_with(800.0, 600.0, "play", touch.then_some(r_engine::client_profile::DeviceKind::Touch));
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
    let before = format!("local HasFont = {}\n{prelude}\n", font || own);
    let offset = before.matches('\n').count() as u32;
    let reported: Rc<RefCell<Vec<Reported>>> = Rc::default();
    let sink = reported.clone();
    let extra = move |lua: &Lua, env: &LuaTable| {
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
    docs_with(None, include_str!("docs/gui_text_api.luau"), false, false);
}

#[test]
fn gui_drawing_as_documented() {
    docs(Some("gui_draw_api"), include_str!("docs/gui_draw_api.luau"), false);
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
