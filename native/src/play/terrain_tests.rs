//! A played place's voxel terrain and wind, as they reach what draws them.

use super::clouds_tests::{Places, step, take};
use crate::engine::record::{Recorder, StreamOptions};
use r_object::scene::Scene;

/// What `server`, a server's script, and `script`, a client's, make of an empty place: the world as play draws it after a second, taken
/// frame by frame, and as `r-object` draws a recording of the same moment
fn played(places: &Places, name: &str, server: &str, script: &str) -> (Scene, Scene) {
    let mut host = places.play(&places.served(name, Some(""), "", server, script, true));
    let recorder = Recorder::install(&host.engine, 60.0);
    recorder.stream_with(StreamOptions { skip_screen_gui: true });
    recorder.sample(&host.engine, 0);
    let mut live = r_object::scene::live::Live::new().without_screen();
    take(&recorder, &mut live);
    for frame in 1..=60 {
        step(&mut host);
        recorder.sample(&host.engine, frame);
        take(&recorder, &mut live);
        live.frame().unwrap();
    }
    let recorder = Recorder::install(&host.engine, 60.0);
    recorder.sample(&host.engine, 0);
    let out = places.0.join(format!("{name}-recording"));
    recorder.write(&host.engine, &out, Default::default()).unwrap();
    let recorded = r_object::scene::extract::extract(&r_object::scene::load::read_file(&out.join("scene.rbxm")).unwrap());
    (live.scene().unwrap(), recorded)
}

/// A scene's terrain alone, in the light of `light`
fn terrain(scene: &Scene, light: &Scene) -> Scene {
    Scene {
        parts: scene.parts.iter().filter(|part| part.class == "Terrain").cloned().collect(),
        environment: light.environment.clone(),
        materials: scene.materials.clone(),
        ..Default::default()
    }
}

/// Play draws the cells its server's scripts and its client's fill, before the first frame and after, and follows their edits: the
/// picture of a recording of the same cells. It drew none.
#[test]
fn a_played_places_terrain_is_the_one_its_recording_is_drawn_with() {
    let _slot = crate::test_gpu::slot();
    let places = Places::new("r-interface-play-terrain");
    let assets = super::world_asset_config(places.0.join("state"), true, std::env::var_os("R_OBJECT_ROBLOX_CONTENT"));
    let gpu = std::sync::Arc::new(r_object::render::gpu::Gpu::for_stills().unwrap());
    let renderer = r_object::render::Renderer::new(gpu, crate::download::in_process_assets(assets)).unwrap();
    // (from 40 studs up, 30 degrees below the horizon)
    let (cos, sin) = (0.75f32.sqrt(), 0.5);
    let camera = r_object::render::camera::CameraSpec::CFrame { components: [0., 40., 70., 1., 0., 0., 0., cos, sin, 0., -sin, cos], fov: 70., near: None };
    let view = r_object::render::ViewRequest { width: 320, height: 180, camera, ..Default::default() };
    let picture = |scene: &Scene| renderer.render(scene, std::slice::from_ref(&view)).unwrap().0.remove(0).rgba;
    // the share of the pixels that differ by more than 8 of 255
    let apart = |a: &[u8], b: &[u8]| a.chunks_exact(4).zip(b.chunks_exact(4)).filter(|(a, b)| a.iter().zip(*b).any(|(a, b)| a.abs_diff(*b) > 8)).count() as f32 / (320.0 * 180.0);

    // (still water: the recording is drawn at its first moment, play a second on. The waves and the ripples both run by WaterWaveSpeed)
    let start = "local terrain = workspace.Terrain\nterrain.WaterWaveSpeed = 0\n";
    let ground = "terrain:FillBlock(CFrame.new(0, -4, 0), Vector3.new(120, 8, 120), Enum.Material.Grass)\n";
    let edits = "terrain:FillBall(Vector3.new(0, 0, 10), 14, Enum.Material.Air)\n\
        terrain:FillBlock(CFrame.new(-30, 8, 0), Vector3.new(16, 16, 16), Enum.Material.Rock)\n\
        terrain:FillBlock(CFrame.new(40, 4, 0), Vector3.new(24, 8, 24), Enum.Material.Water)\n";
    for (name, server, script, drawn) in [
        ("first", String::new(), ground.to_string(), true),
        ("later", String::new(), format!("task.wait(0.3)\n{ground}"), true),
        ("edited", String::new(), format!("{ground}task.wait(0.3)\n{edits}"), true),
        ("coloured", String::new(), format!("{ground}task.wait(0.3)\nterrain:SetMaterialColor(Enum.Material.Grass, Color3.fromRGB(200, 40, 40))\n"), true),
        ("cleared", String::new(), format!("{ground}task.wait(0.3)\nterrain:Clear()\n"), false),
        ("none", String::new(), String::new(), false),
        ("served first", ground.to_string(), String::new(), true),
        ("served later", format!("task.wait(0.3)\n{ground}"), String::new(), true),
        ("served and edited", format!("{ground}task.wait(0.3)\n{edits}"), String::new(), true),
        ("served and cleared", format!("{ground}task.wait(0.3)\nterrain:Clear()\n"), String::new(), false),
        ("edited by both", ground.to_string(), format!("task.wait(0.3)\n{edits}"), true),
    ] {
        let (play, recorded) = played(&places, name, &format!("{start}{server}"), &format!("{start}{script}"));
        let (play, recorded) = (terrain(&play, &recorded), terrain(&recorded, &recorded));
        assert_eq!((play.parts.is_empty(), recorded.parts.is_empty()), (!drawn, !drawn), "{name}");
        let empty = picture(&Scene { parts: Vec::new(), ..play.clone() });
        let (play, recorded) = (picture(&play), picture(&recorded));
        assert_eq!(apart(&recorded, &empty) > 0.2, drawn, "{name}: the recording's terrain shows");
        assert!(apart(&play, &recorded) < 0.001, "{name}: {} of the pixels differ", apart(&play, &recorded));
    }
}

/// Workspace.GlobalWind drives the particles of an emitter with WindAffectsDrag, and a change to it while playing too.
#[test]
fn the_wind_reaches_a_played_places_particles() {
    let places = Places::new("r-interface-play-wind");
    let emitter = "local part = Instance.new('Part')\npart.Anchored = true\npart.Parent = workspace\n\
        local emitter = Instance.new('ParticleEmitter')\nemitter.Drag = 2\nemitter.WindAffectsDrag = true\nemitter.Parent = part\n";
    let windy = format!("workspace.GlobalWind = Vector3.new(12, 0, 0)\n{emitter}");
    for (name, script, wind) in [
        ("calm", emitter.to_string(), [0.0, 0.0, 0.0]),
        ("windy", windy.clone(), [12.0, 0.0, 0.0]),
        ("changed", format!("{windy}task.wait(0.3)\nworkspace.GlobalWind = Vector3.new(0, 0, -7)\n"), [0.0, 0.0, -7.0]),
    ] {
        let (play, recorded) = played(&places, name, "", &script);
        for scene in [play, recorded] {
            assert_eq!(scene.particles.iter().map(|emitter| emitter.wind.to_array()).collect::<Vec<_>>(), [wind], "{name}");
        }
    }
}
