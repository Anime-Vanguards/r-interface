//! The clouds under a played place's Terrain, as they reach what draws them.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::Options;
use crate::engine::cli::Host;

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

    /// A place whose Terrain holds `clouds` (no Terrain: None) and whose Lighting holds `light`, with a LocalScript of `script`, as a
    /// .rbxl or a .rbxlx
    fn place(&self, name: &str, clouds: Option<&str>, light: &str, script: &str, binary: bool) -> PathBuf {
        let item = |class: &str, inside: &str| format!(r#"<Item class="{class}" referent="{class}"><Properties><string name="Name">{class}</string></Properties>{inside}</Item>"#);
        let script = format!(
            r#"<Item class="LocalScript" referent="Script"><Properties><string name="Name">Change</string><ProtectedString name="Source"><![CDATA[{script}]]></ProtectedString></Properties></Item>"#
        );
        let lighting = format!(
            r#"<Item class="Lighting" referent="Lighting"><Properties><string name="Name">Lighting</string><string name="TimeOfDay">13:00:00</string><float name="Brightness">3</float></Properties>{light}</Item>"#
        );
        let text = format!(
            r#"<roblox version="4">{}{lighting}{}{}</roblox>"#,
            item("Workspace", &clouds.map(|clouds| item("Terrain", clouds)).unwrap_or_default()),
            item("ReplicatedStorage", ""),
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

    /// The place joined, before its first frame
    fn play(&self, place: &Path) -> Host {
        let options = Options::parse(&[place.to_string_lossy().into_owned(), "--offline".to_string()]).unwrap();
        let mut args = crate::engine::cli::parse_command(&crate::engine::cli::with_rojo_project(&options.engine).unwrap()).unwrap();
        args.play = true;
        args.engine.repo = Some(self.0.join("repo").to_string_lossy().into_owned());
        args.engine.client_profiles.push(r#"{"playerScripts":false}"#.into());
        let mut host = Host::start_with(&args, None).unwrap();
        let _ = host.mount(&args).unwrap();
        host
    }
}

fn step(host: &mut Host) {
    host.handle(&json!({"cmd": "frame", "dt": 1.0 / 60.0, "events": []})).unwrap();
}

/// A Clouds' item
fn clouds(name: &str, enabled: bool, cover: f32, density: f32) -> String {
    format!(
        r#"<Item class="Clouds" referent="{name}"><Properties><string name="Name">{name}</string><bool name="Enabled">{enabled}</bool><float name="Cover">{cover}</float><float name="Density">{density}</float></Properties></Item>"#
    )
}

/// The sky drawn behind a GUI shows the clouds that are switched on, whichever of the Terrain's they are: it was given only the first
#[test]
fn a_sky_backdrop_is_given_every_clouds_the_terrain_holds() {
    let places = Places::new("r-interface-sky-clouds");
    let held = [clouds("Storm", false, 0.875, 0.75), clouds("Fair", true, 0.25, 0.375)].concat();
    let mut host = places.play(&places.place("two", Some(&held), "", "", false));
    step(&mut host);
    let descriptor = crate::engine::sky::descriptor(&host.engine);
    let given: Vec<_> = descriptor["instances"].as_array().unwrap().iter().filter(|instance| instance["class"] == "Clouds").map(|instance| (instance["name"].clone(), instance["properties"]["Enabled"].clone())).collect();
    assert_eq!(given, [(json!("Storm"), json!({"Bool": false})), (json!("Fair"), json!({"Bool": true}))]);
}
