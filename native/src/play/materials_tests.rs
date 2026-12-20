//! Which built-in materials a played place draws: its saved `MaterialService.Use2022Materials`, r-interface.json's
//! `use2022Materials` over it, and the pre-2022 ones where neither says. Read from what the renderers are given, so no
//! texture is needed.

use std::path::{Path, PathBuf};

use serde_json::{Value as Json, json};

use super::Options;
use crate::engine::cli::Host;

/// A LocalScript that shows a Grass part in a ViewportFrame
const FRAME: &str = r#"
local gui = Instance.new("ScreenGui")
local frame = Instance.new("ViewportFrame")
frame.Size = UDim2.fromOffset(200, 100)
local part = Instance.new("Part")
part.Material = Enum.Material.Grass
part.Parent = frame
local camera = Instance.new("Camera")
camera.Parent = frame
frame.CurrentCamera = camera
frame.Parent = gui
gui.Parent = game.Players.LocalPlayer:WaitForChild("PlayerGui")
"#;

/// A folder of places of the test's own, removed with it
struct Places(PathBuf);

impl Drop for Places {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Places {
    fn new(name: &str) -> Places {
        let dir = crate::test_dirs::unique(name);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        Places(dir)
    }

    /// A place of a Grass part, `service` its MaterialService's item, as a .rbxl or a .rbxlx
    fn place(&self, name: &str, service: &str, binary: bool) -> PathBuf {
        let item = |class: &str, inside: &str| format!(r#"<Item class="{class}" referent="{class}"><Properties><string name="Name">{class}</string></Properties>{inside}</Item>"#);
        let script = format!(
            r#"<Item class="LocalScript" referent="Script"><Properties><string name="Name">Frame</string><ProtectedString name="Source"><![CDATA[{FRAME}]]></ProtectedString></Properties></Item>"#
        );
        let part = r#"<Item class="Part" referent="Part"><Properties><string name="Name">Part</string><bool name="Anchored">true</bool><token name="Material">1280</token></Properties></Item>"#;
        let text = format!(
            r#"<roblox version="4">{}{service}{}</roblox>"#,
            item("Workspace", part),
            item("StarterPlayer", &item("StarterPlayerScripts", &script))
        );
        let path = self.0.join(format!("{name}.{}", if binary { "rbxl" } else { "rbxlx" }));
        if binary {
            let (dom, _) = crate::engine::project::decode_model(text.as_bytes()).unwrap();
            rbx_binary::to_writer(std::fs::File::create(&path).unwrap(), &dom, dom.root().children()).unwrap();
        } else {
            std::fs::write(&path, text).unwrap();
        }
        path
    }

    /// The play options of `place` opened in a project whose r-interface.json holds `settings`
    fn in_project(&self, name: &str, settings: &str, place: &Path) -> Vec<String> {
        let project = self.0.join(name);
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("r-interface.json"), settings).unwrap();
        let words = ["--project", &project.to_string_lossy(), "--roots", &project.join("src").to_string_lossy(), "--snapshot", &place.to_string_lossy()].map(str::to_string);
        words.to_vec()
    }

    /// The place played until its ViewportFrame is there
    fn play(&self, words: &[String]) -> Host {
        let options = Options::parse(&[words, &["--offline".to_string()]].concat()).unwrap();
        let mut args = crate::engine::cli::parse_command(&crate::engine::cli::with_rojo_project(&options.engine).unwrap()).unwrap();
        args.play = true;
        args.engine.repo = Some(self.0.join("repo").to_string_lossy().into_owned());
        args.engine.client_profiles.push(r#"{"playerScripts":false}"#.into());
        let mut host = Host::start_with(&args, None).unwrap();
        let _ = host.mount(&args).unwrap();
        for _ in 0..5 {
            host.handle(&json!({"cmd": "frame", "dt": 1.0 / 60.0, "events": []})).unwrap();
        }
        host
    }
}

fn opened(place: &Path) -> Vec<String> {
    vec![place.to_string_lossy().into_owned()]
}

/// A MaterialService's item: the generation it saves, if any, with other properties and children
fn service(generation: Option<bool>, properties: &str, children: &str) -> String {
    let saved = generation.map(|on| format!(r#"<bool name="Use2022MaterialsXml">{on}</bool>"#)).unwrap_or_default();
    format!(r#"<Item class="MaterialService" referent="Materials"><Properties><string name="Name">MaterialService</string>{saved}{properties}</Properties>{children}</Item>"#)
}

/// The MaterialService the played place's ViewportFrame is drawn with
fn frame_service(host: &mut Host) -> Json {
    let scene = host.handle(&json!({"cmd": "scene"})).unwrap();
    let frame = scene["scene"]["nodes"].as_array().unwrap().iter().find_map(|node| node.get("viewport")).expect("the ViewportFrame").clone();
    frame["instances"].as_array().unwrap().iter().find(|instance| instance["class"] == "MaterialService").expect("a MaterialService").clone()
}

fn frame_is_2022(host: &mut Host) -> bool {
    frame_service(host)["properties"]["Use2022MaterialsXml"]["Bool"].as_bool().expect("which materials")
}

/// The places each test plays: (name, MaterialService, whether the place draws the 2022 materials)
fn cases() -> [(&'static str, String, bool); 4] {
    [
        ("off", service(Some(false), "", ""), false),
        ("on", service(Some(true), "", ""), true),
        ("unsaved", service(None, "", ""), false),
        ("none", String::new(), false),
    ]
}

/// A played place's ViewportFrames draw the generation the place saves, and r-interface.json's `use2022Materials` decides over
/// it: a play run's server mounts the project, and the setting only reached a run without one.
#[test]
fn a_played_places_frames_draw_the_materials_it_saves_or_its_project_sets() {
    let places = Places::new("r-interface-play-frame-materials");
    for (name, service, on) in cases() {
        for binary in [false, true] {
            let place = places.place(name, &service, binary);
            assert_eq!(frame_is_2022(&mut places.play(&opened(&place))), on, "{}", place.display());
        }
        let place = places.place(name, &service, true);
        for set in [false, true] {
            let words = places.in_project(&format!("{name}-{set}"), &format!(r#"{{"use2022Materials":{{"src":{set}}}}}"#), &place);
            assert_eq!(frame_is_2022(&mut places.play(&words)), set, "{name}, r-interface.json use2022Materials {set}");
        }
        let words = places.in_project(&format!("{name}-silent"), "{}", &place);
        assert_eq!(frame_is_2022(&mut places.play(&words)), on, "{name}, an r-interface.json without the setting");
    }
}
