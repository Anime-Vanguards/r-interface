//! The clouds under a played place's Terrain, as they reach what draws them.

use std::path::{Path, PathBuf};

use serde_json::json;

use super::Options;
use crate::engine::cli::Host;

/// A folder of places of the test's own, removed with it
pub(super) struct Places(pub(super) PathBuf);

impl Drop for Places {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Places {
    pub(super) fn new(name: &str) -> Places {
        let dir = crate::test_dirs::unique(name);
        std::fs::create_dir_all(dir.join("repo")).unwrap();
        Places(dir)
    }

    /// A place whose Terrain holds `clouds` (no Terrain: None) and whose Lighting holds `light`, with a LocalScript of `script`, as a
    /// .rbxl or a .rbxlx
    pub(super) fn place(&self, name: &str, clouds: Option<&str>, light: &str, script: &str, binary: bool) -> PathBuf {
        self.served(name, clouds, light, "", script, binary)
    }

    /// [`Places::place`] with a server's Script of `server` too
    pub(super) fn served(&self, name: &str, clouds: Option<&str>, light: &str, server: &str, script: &str, binary: bool) -> PathBuf {
        let item = |class: &str, inside: &str| format!(r#"<Item class="{class}" referent="{class}"><Properties><string name="Name">{class}</string></Properties>{inside}</Item>"#);
        let server = format!(
            r#"<Item class="Script" referent="Server"><Properties><string name="Name">Serve</string><ProtectedString name="Source"><![CDATA[{server}]]></ProtectedString></Properties></Item>"#
        );
        let script = format!(
            r#"<Item class="LocalScript" referent="Script"><Properties><string name="Name">Change</string><ProtectedString name="Source"><![CDATA[{script}]]></ProtectedString></Properties></Item>"#
        );
        let lighting = format!(
            r#"<Item class="Lighting" referent="Lighting"><Properties><string name="Name">Lighting</string><string name="TimeOfDay">13:00:00</string><float name="Brightness">3</float></Properties>{light}</Item>"#
        );
        let text = format!(
            r#"<roblox version="4">{}{lighting}{}{}{}</roblox>"#,
            item("Workspace", &clouds.map(|clouds| item("Terrain", clouds)).unwrap_or_default()),
            item("ReplicatedStorage", ""),
            item("ServerScriptService", &server),
            item("StarterPlayer", &item("StarterPlayerScripts", &script))
        );
        self.write(name, &text, binary)
    }

    /// The place of `text`, as a .rbxl or a .rbxlx
    pub(super) fn write(&self, name: &str, text: &str, binary: bool) -> PathBuf {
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
    pub(super) fn play(&self, place: &Path) -> Host {
        let options = Options::parse(&[place.to_string_lossy().into_owned(), "--offline".to_string()]).unwrap();
        let mut args = crate::engine::cli::parse_command(&crate::engine::cli::with_rojo_project(&options.engine).unwrap()).unwrap();
        args.play = true;
        args.engine.repo = Some(self.0.join("repo").to_string_lossy().into_owned());
        args.engine.client_profiles.push(r#"{"playerScripts":false}"#.into());
        let mut host = Host::start(&args).unwrap();
        let _ = host.mount(&args).unwrap();
        host
    }
}

pub(super) fn step(host: &mut Host) {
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

/// Takes what the frame changed into the live scene, as a window's frame does
pub(super) fn take(recorder: &crate::engine::record::Recorder, live: &mut r_object::scene::live::Live) {
    let mut delta = r_object::scene::typed_delta::TypedDeltaFrame::default();
    super::convert_typed_delta_into(recorder.take_typed().expect("a typed take"), &mut delta);
    live.push_typed(delta).unwrap();
}

/// The world of `place` as play draws it after a second, its recorder there once the client has joined
fn played(places: &Places, place: &Path) -> r_object::scene::Scene {
    let mut host = places.play(place);
    let recorder = crate::engine::record::Recorder::install(&host.engine, 60.0);
    recorder.stream_with(crate::engine::record::StreamOptions { skip_screen_gui: true });
    recorder.sample(&host.engine, 0);
    let mut live = r_object::scene::live::Live::new().without_screen();
    take(&recorder, &mut live);
    for frame in 1..=60 {
        step(&mut host);
        recorder.sample(&host.engine, frame);
        take(&recorder, &mut live);
    }
    live.scene().unwrap()
}

/// What `r-object render` draws of the file
fn saved(place: &Path) -> r_object::scene::Scene {
    r_object::scene::extract::extract(&r_object::scene::load::read_file(place).unwrap())
}

/// Play's picture of the sky is `r-object render`'s of the same place from the same camera: with clouds, without, under the place's
/// own Sky and Atmosphere, and once a script has added, taken out, moved, renamed, switched or changed them. It drew none (public
/// issue 50).
#[test]
fn a_played_places_sky_is_the_one_its_file_is_drawn_with() {
    let _slot = crate::test_gpu::slot();
    let places = Places::new("r-interface-play-clouds");
    let assets = super::world_asset_config(places.0.join("state"), true, std::env::var_os("R_OBJECT_ROBLOX_CONTENT"));
    let gpu = std::sync::Arc::new(r_object::render::gpu::Gpu::for_stills().unwrap());
    let renderer = r_object::render::Renderer::new(gpu, crate::download::in_process_assets(assets)).unwrap();
    // (from 8 studs up, 30 degrees above the horizon)
    let (cos, sin) = (0.75f32.sqrt(), 0.5);
    let camera = r_object::render::camera::CameraSpec::CFrame { components: [0., 8., 40., 1., 0., 0., 0., cos, -sin, 0., sin, cos], fov: 70., near: None };
    let view = r_object::render::ViewRequest { width: 320, height: 180, camera, ..Default::default() };
    let picture = |scene: &r_object::scene::Scene| renderer.render(scene, std::slice::from_ref(&view)).unwrap().0.remove(0).rgba;
    // the share of the pixels that differ by more than 8 of 255
    let apart = |a: &[u8], b: &[u8]| a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 8)).count() as f32 / (320.0 * 180.0);

    let air = r#"<Item class="Atmosphere" referent="Air"><Properties><string name="Name">Air</string><float name="Density">0.4</float><float name="Haze">2</float></Properties></Item>"#;
    let sky = r#"<Item class="Sky" referent="Sky"><Properties><string name="Name">Sky</string><bool name="CelestialBodiesShown">false</bool><int name="StarCount">0</int></Properties></Item>"#;
    let held = clouds("Weather", true, 0.6, 0.5);
    let off = clouds("Weather", false, 0.6, 0.5);
    let two = [clouds("Storm", false, 0.9, 0.9), held.clone()].concat();
    let clear = picture(&saved(&places.place("clear", Some(""), "", "", true)));
    for binary in [false, true] {
        for (name, clouds, light, cloudy) in [
            ("held", Some(held.as_str()), "", true),
            ("two", Some(two.as_str()), "", true),
            ("off", Some(off.as_str()), "", false),
            ("none", Some(""), "", false),
            ("no-terrain", None, "", false),
            ("own-sky", Some(held.as_str()), sky, true),
            ("air", Some(held.as_str()), air, true),
        ] {
            let place = places.place(name, clouds, light, "", binary);
            let (play, file) = (played(&places, &place), saved(&place));
            assert_eq!(play.environment.clouds, file.environment.clouds, "{}", place.display());
            let (play, file) = (picture(&play), picture(&file));
            assert_eq!(apart(&file, &clear) > 0.02, cloudy, "{}: the file's clouds show", place.display());
            assert!(apart(&play, &file) < 0.001, "{}: {} of the pixels differ", place.display(), apart(&play, &file));
        }
    }

    // a run that changes them ends on the picture of a place saved so
    let heavy = clouds("Weather", true, 0.9, 0.25);
    let start = "local terrain = workspace.Terrain\nlocal clouds = terrain:FindFirstChildOfClass(\"Clouds\")\ntask.wait(0.3)\n";
    for (name, before, change, after) in [
        ("added", "", "clouds = Instance.new('Clouds') clouds.Cover = 0.6 clouds.Density = 0.5 clouds.Parent = terrain", held.as_str()),
        ("removed", held.as_str(), "clouds:Destroy()", ""),
        ("moved-out", held.as_str(), "clouds.Parent = game.ReplicatedStorage", ""),
        ("moved-back", held.as_str(), "clouds.Parent = nil task.wait(0.1) clouds.Parent = terrain", held.as_str()),
        ("renamed", held.as_str(), "clouds.Name = 'Other'", held.as_str()),
        ("switched-off", held.as_str(), "clouds.Enabled = false", ""),
        ("switched-on", off.as_str(), "clouds.Enabled = true", held.as_str()),
        ("changed", held.as_str(), "clouds.Cover = 0.9 clouds.Density = 0.25", heavy.as_str()),
    ] {
        let run = played(&places, &places.place(name, Some(before), "", &format!("{start}{change}"), true));
        let ends = saved(&places.place(&format!("{name}-saved"), Some(after), "", "", true));
        assert_eq!(run.environment.clouds, ends.environment.clouds, "{name}");
        let share = apart(&picture(&run), &picture(&ends));
        assert!(share < 0.001, "{name}: {share} of the pixels differ");
    }
}
