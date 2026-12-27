//! A world GUI's letters, for a caller that draws the 3D scene the GUI is in: a client draws each letter of a SurfaceGui's or
//! BillboardGui's text as a quad of its own, so r-object places them one by one and takes nothing but their shapes from the
//! GUI's picture. It needs the scene (where each glyph's pen is) and the glyph atlas beside the picture. A picture answered
//! without them can only be drawn as one flat image, so a render that hands back rows of pixels leaves both in its output
//! directory whenever a world GUI shows text, or fails.

use std::path::Path;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::{engine::cli::SceneOutput, glyphs::Atlas};

/// Whether a world GUI of `scene` shows text.
pub fn any(scene: &Value) -> bool {
    layers(scene).iter().any(|(_, drawn)| drawn.iter().any(|node| lettered(node)))
}

/// Whether `scene` has a SurfaceGui that shows text and nothing else: the ones whose letters r-object places, at the commit
/// `play` is built with (its render/guis.rs `letters_apart`). One wrongly named costs the time of its files, one missed is
/// drawn flat.
pub fn alone_on_a_surface(scene: &Value) -> bool {
    layers(scene).iter().any(|(kind, drawn)| *kind == "SurfaceGui" && drawn.iter().any(|node| lettered(node)) && drawn.iter().all(|node| text_or_nothing(node)))
}

/// Writes the scene of `output` and its glyph atlas `page` into `out` as any render does (scene.json, glyphs.json and
/// glyphs.png; a scene without a glyph has no atlas), and nothing else.
pub fn write(output: &SceneOutput, page: Option<&Atlas>, out: &Path) -> Result<()> {
    let failed = || format!("Writing the letters of a world GUI into {}", out.display());
    std::fs::create_dir_all(out).with_context(failed)?;
    let (png, json) = (out.join("glyphs.png"), out.join("glyphs.json"));
    if let Some(page) = page {
        crate::glyphs::write_atlas(page, &png, &json).with_context(failed)?;
    } else {
        // (never an earlier render's)
        let _ = (std::fs::remove_file(png), std::fs::remove_file(json));
    }
    let text = if output.text.is_empty() { serde_json::to_string(&output.scene)? } else { output.text.clone() };
    std::fs::write(out.join("scene.json"), text).with_context(failed)
}

/// Each world GUI's kind and the nodes it draws.
fn layers(scene: &Value) -> Vec<(&str, Vec<&Value>)> {
    fn ids(draw: &Value, found: &mut Vec<i64>) {
        for entry in draw.as_array().into_iter().flatten() {
            match entry.as_i64() {
                Some(id) => found.push(id),
                None => ids(&entry["draw"], found),
            }
        }
    }
    let nodes = scene["nodes"].as_array().map_or(&[][..], Vec::as_slice);
    let worlds = scene["layers"].as_array().into_iter().flatten().filter_map(|layer| Some((layer["world"].as_str()?, &layer["draw"])));
    worlds
        .map(|(kind, draw)| {
            let mut drawn = Vec::new();
            ids(draw, &mut drawn);
            drawn.sort_unstable();
            (kind, nodes.iter().filter(|node| node["id"].as_i64().is_some_and(|id| drawn.binary_search(&id).is_ok())).collect())
        })
        .collect()
}

/// Whether a node's text has a glyph.
fn lettered(node: &Value) -> bool {
    node["text"]["lines"].as_array().into_iter().flatten().any(|line| line["glyphs"].as_array().is_some_and(|glyphs| !glyphs.is_empty()))
}

/// Whether a node draws nothing but text and the outlines of its letters.
fn text_or_nothing(node: &Value) -> bool {
    let clear = node["bg"].is_null() || node["bg"]["transparency"].as_f64().is_some_and(|transparency| transparency >= 1.0);
    let outlines = node["strokes"].as_array().into_iter().flatten().all(|stroke| node["text"].is_object() && stroke["mode"] == "Contextual");
    clear && outlines && node["image"].is_null() && node["path2d"].is_null()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A scene of one layer (`world`: its kind, null for a ScreenGui) that draws a frame and, in a group, a label. A label
    /// with a picture is in it too, which no layer draws.
    fn scene(world: Value, frame: Value, label: Value) -> Value {
        json!({
            "layers": [{ "root": 1, "draw": [2, { "group": 0, "draw": [3] }], "world": world }],
            "nodes": [{ "id": 1 }, { "id": 2, "bg": frame }, label, { "id": 4, "image": {}, "text": { "lines": [{ "glyphs": [[0, 36, 0, 12, 0]] }] } }],
        })
    }

    #[test]
    fn a_world_guis_text_is_found_in_what_it_draws() {
        let clear = json!({ "transparency": 1 });
        let label = |strokes: Value, glyphs: Value| json!({ "id": 3, "bg": { "transparency": 1 }, "strokes": strokes, "text": { "lines": [{ "glyphs": glyphs }] } });
        let glyphs = json!([[0, 36, 0, 12, 0]]);
        let text = label(json!([]), glyphs.clone());
        let found = |scene: Value| (any(&scene), alone_on_a_surface(&scene));
        assert_eq!(found(scene(json!("SurfaceGui"), clear.clone(), text.clone())), (true, true));
        assert_eq!(found(scene(json!("BillboardGui"), clear.clone(), text.clone())), (true, false));
        // (a ScreenGui's text; a text without a glyph)
        assert_eq!(found(scene(Value::Null, clear.clone(), text.clone())), (false, false));
        assert_eq!(found(scene(json!("SurfaceGui"), clear.clone(), label(json!([]), json!([])))), (false, false));
        // (over a background; with outlined letters; in a box with a border)
        assert_eq!(found(scene(json!("SurfaceGui"), json!({ "transparency": 0.5 }), text)), (true, false));
        assert_eq!(found(scene(json!("SurfaceGui"), clear.clone(), label(json!([{ "mode": "Contextual" }]), glyphs.clone()))), (true, true));
        assert_eq!(found(scene(json!("SurfaceGui"), clear, label(json!([{ "mode": "Border" }]), glyphs))), (true, false));
    }
}
