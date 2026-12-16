//! What Roblox's public documentation states about layout, text and input (create.roblox.com/docs, creator-docs at
//! 922ac3d7c12ab39fddc98867221b3c7ee9c71b8b), one case per quoted sentence: each `docs/<page>.luau` is a list of
//! `Case(page, quote, function(Gui) ... end)`, run in a playing client of 800 x 600 logical px. Nothing here was
//! measured in Roblox.

use super::tests::{run, start_with};

const PRELUDE: &str = include_str!("docs/prelude.luau");

/// Runs the cases of `source` and panics with every one that fails. A text case needs a font: without Studio's and
/// without a test font (R_INTERFACE_TEST_FONT) `HasFont` is false and it leaves itself out.
fn docs(source: &str, touch: bool) {
    let (lua, engine) = start_with(800.0, 600.0, "play", touch.then_some(r_engine::client_profile::DeviceKind::Touch));
    let font = crate::engine::text::fonts::discover_content_root().is_some();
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
    run(&lua, &engine, &format!("local HasFont = {}\n{prelude}\n{source}\nReport()", font || own));
}

/// Runs one file from disk (R_INTERFACE_DOCS_CASE), to write cases without building again
#[test]
#[ignore]
fn docs_case_from_a_file() {
    let file = std::env::var("R_INTERFACE_DOCS_CASE").expect("R_INTERFACE_DOCS_CASE");
    docs(&std::fs::read_to_string(&file).unwrap(), std::env::var("R_INTERFACE_DOCS_TOUCH").is_ok());
}

#[test]
fn layout_as_documented() {
    docs(include_str!("docs/layout.luau"), false);
}

#[test]
fn lists_grids_and_tables_as_documented() {
    docs(include_str!("docs/lists.luau"), false);
}

#[test]
fn pages_and_scrolling_as_documented() {
    docs(include_str!("docs/pages_and_scrolling.luau"), false);
}

#[test]
fn text_as_documented() {
    docs(include_str!("docs/text.luau"), false);
}

#[test]
fn input_focus_and_selection_as_documented() {
    docs(include_str!("docs/input.luau"), false);
}

#[test]
fn drag_detectors_as_documented() {
    docs(include_str!("docs/drag.luau"), false);
}

#[test]
fn touch_as_documented() {
    docs(include_str!("docs/touch.luau"), true);
}
