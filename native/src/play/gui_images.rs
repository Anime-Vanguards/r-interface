//! The GUI images that failed to load, said where an asset the world drew without is said (left_out.rs): once per image
//! and reason, with the instance that shows it. An image still on its way is no failure, and has none of its words here.
//!
//! The screen's GUIs tell it through their asset store. The world's (SurfaceGuis, BillboardGuis) are drawn in atlases on a
//! thread of their own (guis.rs), whose instances are copies: those failures wait in [`note_world`]'s list, and the instance
//! is looked up in the place.

use std::sync::Mutex;

use super::{Play, left_out::LeftOut};
use crate::{
    engine::{
        Engine, K, NameId,
        value::{ContentValue, Value},
    },
    scene::SceneStore,
};

/// The images the world GUIs' atlases drew without since a frame last took them: the content id and why, each once
static WORLD: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Notes the images an atlas drew without, from its summary's `missingImages` (`<uri>: <why>`).
pub(super) fn note_world(summary: &serde_json::Value) {
    let missing = summary["missingImages"].as_array().map(Vec::as_slice).unwrap_or_default();
    if !missing.is_empty() {
        add(&mut WORLD.lock().unwrap_or_else(|poisoned| poisoned.into_inner()), missing);
    }
}

fn add(world: &mut Vec<(String, String)>, missing: &[serde_json::Value]) {
    for (uri, why) in missing.iter().filter_map(|entry| entry.as_str()?.split_once(": ")) {
        if !world.iter().any(|(held, reason)| held == uri && reason == why) {
            world.push((uri.to_string(), why.to_string()));
        }
    }
}

impl Play {
    /// Says which GUI images failed, the new ones only (module docs): after the GUI's draw.
    pub(super) fn note_gui_images(&mut self) {
        let mut lines = Vec::new();
        if let Some(gui) = self.gui.as_ref() {
            lines.extend(screen(&mut self.left_out, gui.assets.failed_images(), &self.scene));
        }
        let failed = std::mem::take(&mut *WORLD.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
        lines.extend(world(&mut self.left_out, &failed, &self.host.engine));
        for line in lines {
            eprintln!("{line}");
        }
    }
}

/// The lines for the screen GUI's failed images (`failed`: each content id and why).
fn screen<'a>(left: &mut LeftOut, failed: impl Iterator<Item = (&'a str, &'a str)>, scene: &SceneStore) -> Vec<String> {
    failed.filter_map(|(uri, why)| left.note_image(uri, why, || named(screen_paths(scene, uri), "the GUI"), clean)).collect()
}

/// The lines for the world GUIs' failed images.
fn world(left: &mut LeftOut, failed: &[(String, String)], engine: &Engine) -> Vec<String> {
    failed.iter().filter_map(|(uri, why)| left.note_image(uri, why, || named(world_paths(engine, uri), "a world GUI"), clean)).collect()
}

/// The paths of the scene's nodes that draw `uri`
fn screen_paths(scene: &SceneStore, uri: &str) -> Vec<String> {
    let shows = |node: &&serde_json::Value| node["image"]["uri"] == uri || ["topImage", "midImage", "bottomImage"].iter().any(|key| node["scroll"][key] == uri);
    scene.ordered_nodes().filter(shows).filter_map(|node| node["path"].as_str().map(str::to_string)).collect()
}

/// The paths of the instances of the place's SurfaceGuis and BillboardGuis whose image is `uri`
fn world_paths(engine: &Engine, uri: &str) -> Vec<String> {
    let state = engine.state.borrow();
    let (dom, reflection) = (&state.dom, &engine.reflection);
    let is = |value: Option<&Value>| match value {
        Some(Value::String(text)) => text.to_string() == uri,
        Some(Value::Content(content)) => matches!(&**content, ContentValue::Uri(content) if content.to_string() == uri),
        _ => false,
    };
    let in_the_world = |id| {
        let mut above = dom.at(id).parent;
        while let Some(parent) = above {
            if matches!(&*reflection.class(dom.at(parent).class).name, "SurfaceGui" | "BillboardGui") {
                return true;
            }
            above = dom.at(parent).parent;
        }
        false
    };
    let shows = dom.descendants_where(engine.world().game, |instance| {
        matches!(&*reflection.class(instance.class).name, "ImageLabel" | "ImageButton")
            && (is(dom.raw_get_of(instance, K::ImageContent as NameId)) || is(dom.raw_get_of(instance, K::Image as NameId)))
    });
    shows.into_iter().filter(|id| in_the_world(*id)).map(|id| dom.full_name(reflection, id)).collect()
}

/// The first of `paths` and how many more there are; `else_` when none is there any more.
fn named(paths: Vec<String>, else_: &str) -> String {
    match paths.as_slice() {
        [] => else_.to_string(),
        [one] => one.clone(),
        [first, more @ ..] => format!("{first} (and {} more)", more.len()),
    }
}

/// `text` as the log may show it: a web address without its user, its query and its fragment, which can hold a key or a
/// signature (a Roblox asset's `?id=<number>` stays), on one line, and no longer than a line should be.
fn clean(text: &str) -> String {
    const LONGEST: usize = 400;
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = web_address(rest) {
        let (before, address) = rest.split_at(at);
        let end = address.find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>')).unwrap_or(address.len());
        let (whole, after) = address.split_at(end);
        // (a sentence's own mark after the address)
        let address = whole.trim_end_matches([':', ',', ')', '.', ';']);
        out.push_str(before);
        out.push_str(&bare_address(address));
        out.push_str(&whole[address.len()..]);
        rest = after;
    }
    out.push_str(rest);
    let mut line: String = out.chars().map(|c| if c.is_control() { ' ' } else { c }).take(LONGEST).collect();
    if out.chars().nth(LONGEST).is_some() {
        line.push('…');
    }
    line
}

/// Where the next `http://` or `https://` (any case) in `text` starts
fn web_address(text: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    [lower.find("http://"), lower.find("https://")].into_iter().flatten().min()
}

fn bare_address(address: &str) -> String {
    let (scheme, rest) = address.split_once("://").unwrap_or(("", address));
    let (host, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let (path, query) = path.split_at(path.find(['?', '#']).unwrap_or(path.len()));
    let mut bare = format!("{scheme}://{host}{path}");
    let lower = host.to_ascii_lowercase();
    if lower == "roblox.com" || lower.ends_with(".roblox.com") {
        let id = query.trim_start_matches('?').split(['&', '#']).find_map(|pair| {
            let (key, value) = pair.split_once('=')?;
            (key.eq_ignore_ascii_case("id") && !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())).then_some(value)
        });
        if let Some(id) = id {
            bare.push_str("?id=");
            bare.push_str(id);
        }
    }
    bare
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::play::Options;

    #[test]
    fn an_address_is_shown_without_what_could_be_a_key() {
        assert_eq!(clean("asset 12 unavailable from asset delivery (HTTP 403)"), "asset 12 unavailable from asset delivery (HTTP 403)");
        assert_eq!(clean(&["https://user:pass", "cdn.example.com/a/b.png?Signature=abc&Expires=9: HTTP 403"].join("@")), "https://cdn.example.com/a/b.png: HTTP 403");
        assert_eq!(clean("at HTTPS://cdn.example.com?token=abc, then http://x.example.com/#key"), "at HTTPS://cdn.example.com, then http://x.example.com/");
        assert_eq!(clean("http://www.roblox.com/asset/?id=123&token=abc"), "http://www.roblox.com/asset/?id=123");
        assert_eq!(clean("https://notroblox.com/asset/?id=123"), "https://notroblox.com/asset/");
        assert_eq!(clean("rbxassetid://5\nr-interface play: forged"), "rbxassetid://5 r-interface play: forged");
        assert!(clean(&"x".repeat(5000)).chars().count() < 500);
    }

    /// A screen GUI's image that cannot be had is said once, with the instance, the asset and the reason, two ids that differ
    /// only in their digits apart; one that loads is not. A world GUI's is named by its instance in the place (its own draw
    /// is tested separately in guis.rs).
    #[test]
    fn a_gui_image_that_fails_is_reported_once_with_its_instance() {
        if !crate::play::test_process::play("play::gui_images::tests::a_gui_image_that_fails_is_reported_once_with_its_instance") {
            return;
        }
        let dir = crate::test_dirs::unique("play-gui-images");
        let client = dir.join("client");
        std::fs::create_dir_all(&client).unwrap();
        std::fs::write(dir.join("good.png"), crate::download::fixtures::png()).unwrap();
        std::fs::write(
            dir.join("default.project.json"),
            r#"{"name":"GuiImages","tree":{"$className":"DataModel","StarterPlayer":{"$className":"StarterPlayer","StarterPlayerScripts":{"$className":"StarterPlayerScripts","$path":"client"}}}}"#,
        )
        .unwrap();
        let good = format!("file:///{}", dir.join("good.png").to_string_lossy().replace('\\', "/").trim_start_matches('/'));
        let source = r#"
local function Image(Name, Uri, Parent)
	local Label = Instance.new("ImageLabel")
	Label.Name = Name
	Label.Size = UDim2.fromOffset(20, 20)
	Label.Image = Uri
	Label.Parent = Parent
end
local Screen = Instance.new("ScreenGui")
Screen.Name = "Hud"
Image("First", "rbxassetid://987654321987654321", Screen)
Image("Again", "rbxassetid://987654321987654321", Screen)
Image("Second", "rbxassetid://987654321987654322", Screen)
Image("Good", "GOOD", Screen)
Screen.Parent = game:GetService("Players").LocalPlayer:WaitForChild("PlayerGui")
local Sign = Instance.new("Part")
Sign.Name = "Sign"
local Surface = Instance.new("SurfaceGui")
Surface.Name = "Face"
Surface.Enabled = false
Image("Poster", "rbxassetid://987654321987654323", Surface)
Surface.Parent = Sign
Sign.Parent = workspace
"#;
        std::fs::write(client.join("Guis.client.luau"), source.replace("GOOD", &good)).unwrap();
        let argv = [dir.to_string_lossy().into_owned(), "--viewport".into(), "160x120".into(), "--offline".into(), "--headless".into()];
        let mut play = Play::open_parallel(&Options::parse(&argv).unwrap()).expect("the place opens");
        // (only the images this test made: Roblox's own top bar draws Studio's textures too, which a machine without Studio
        // lacks and reports as it should)
        let images = |play: &Play| -> Vec<(u64, String)> {
            let summary = play.left_out().summary().unwrap();
            let reasons = summary["reasons"].as_array().unwrap().iter().filter(|reason| reason["kind"] == "guiImage" && reason["reason"].as_str().unwrap().contains(".PlayerGui.Hud."));
            let mut images: Vec<_> = reasons.map(|reason| (reason["count"].as_u64().unwrap(), reason["reason"].as_str().unwrap().to_string())).collect();
            images.sort();
            images
        };
        for _ in 0..20 {
            play.step(1.0 / 60.0, false).unwrap();
        }
        assert!(images(&play).is_empty(), "nothing asked for yet, so nothing failed");
        for _ in 0..3 {
            play.screenshot().unwrap();
            play.step(1.0 / 60.0, false).unwrap();
            play.draw().unwrap();
        }
        let found = images(&play);
        let poster = [("rbxassetid://987654321987654323".to_string(), "HTTP 403".to_string())];
        let said = [(); 2].map(|()| world(&mut play.left_out, &poster, &play.host.engine));
        drop(play);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(found.len(), 2, "{found:#?}");
        assert!(found.iter().all(|(count, line)| *count == 1 && line.contains("offline and not cached")), "{found:#?}");
        let has = |path: &str, uri: &str| found.iter().any(|(_, line)| line.contains(path) && line.contains(uri));
        assert!(has(".PlayerGui.Hud.First (and 1 more): ", "rbxassetid://987654321987654321: "), "{found:#?}");
        assert!(has(".PlayerGui.Hud.Second: ", "rbxassetid://987654321987654322: "), "{found:#?}");
        assert_eq!(said, [vec!["r-interface play: image left out of the GUI: Workspace.Sign.Face.Poster: rbxassetid://987654321987654323: HTTP 403".to_string()], vec![]]);
    }

    #[test]
    fn an_atlas_names_its_missing_images_once() {
        let mut world = Vec::new();
        let missing = [json!("rbxassetid://42: offline and not cached"), json!("rbxassetid://42: asset 42: HTTP 403")];
        add(&mut world, &missing);
        add(&mut world, &missing);
        let of = |why: &str| ("rbxassetid://42".to_string(), why.to_string());
        assert_eq!(world, [of("offline and not cached"), of("asset 42: HTTP 403")]);
    }
}
