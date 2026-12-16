//! Rich text markup against Roblox's documentation (creator-docs 922ac3d7, ui/rich-text), one test per sentence.

use super::fonts::{FontPaths, FontRegistry};
use super::richtext::{Stroke, parse};

fn stroke_of(source: &str) -> Stroke {
    let dir = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    let mut fonts = FontRegistry::new(FontPaths { root: dir.clone(), cache: dir, content_root: Some(String::new()), fonts: None });
    let (runs, valid) = parse(&mut fonts, source.as_bytes());
    assert!(valid, "{source}");
    runs.iter().find_map(|run| run.style.stroke.clone()).unwrap_or_else(|| panic!("no stroke in {source}"))
}

/// ui/rich-text, the stroke tag's parameters: "`thickness` or `th`".
/// Source: docs https://create.roblox.com/docs/ui/rich-text
#[test]
fn a_stroke_takes_th_for_its_thickness() {
    assert_eq!(stroke_of("You won <stroke th=\"4\">25 gems</stroke>.").thickness, 4.0);
    assert_eq!(stroke_of("<stroke th=\"0.5\">a</stroke>").thickness, 0.5);
    assert_eq!(stroke_of("<stroke thickness=\"2\">a</stroke>").thickness, 2.0);
}

/// ui/rich-text, the stroke tag's parameters: "`transparency` or `tr`".
/// Source: docs https://create.roblox.com/docs/ui/rich-text
#[test]
fn a_stroke_takes_tr_for_its_transparency() {
    assert_eq!(stroke_of("You won <stroke tr=\"0.25\">25 gems</stroke>.").transparency, 0.25);
    assert_eq!(stroke_of("<stroke transparency=\"0.5\">a</stroke>").transparency, 0.5);
}
