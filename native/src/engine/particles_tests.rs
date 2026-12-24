//! The ParticleEmitter2D simulation (particles.rs) frame by frame: a fresh engine with the GUI layer, a ScreenGui with a
//! Frame and its emitter, stepped at the scheduler's frames.

use std::rc::Rc;

use mlua::prelude::*;

use super::Particle;
use crate::engine::{
    Engine, GuiEngine, InstanceId,
    lua::{self as engine_lua, globals::CallOutcome},
    scheduler,
};

fn start() -> (Lua, Rc<Engine>) {
    let engine = crate::engine::new_engine(crate::engine::options()).expect("engine");
    let lua = Lua::new();
    crate::engine::start_for_test(&lua, &engine).expect("start");
    (lua, engine)
}

/// Runs `source` as a script; what it returns is the emitter
fn run(lua: &Lua, engine: &Rc<Engine>, source: &str) -> InstanceId {
    let script = {
        let mut state = engine.state.borrow_mut();
        let class = engine.reflection.class_id("ModuleScript").unwrap();
        crate::engine::instance::create_named(&mut state, &engine.reflection, class, "Test")
    };
    let env = engine_lua::modules::environment(lua, engine, script).expect("environment");
    let function = lua.load(source).set_name("=Test").set_environment(env).into_function().expect("compile");
    let call = engine_lua::globals::call(lua, engine, function, LuaMultiValue::new()).expect("call");
    let values = match call.outcome().unwrap() {
        CallOutcome::Failed(message, _) => panic!("test script failed: {message}"),
        CallOutcome::Finished(values) => values,
        CallOutcome::Pending => panic!("test script did not finish"),
    };
    engine_lua::raw::instance_id(values.iter().next().expect("an emitter")).expect("an instance")
}

/// A Frame 200 x 100 at (100, 50) of a displayed ScreenGui with a ParticleEmitter2D set up by `setup` (Luau statements on
/// `Emitter`); the script returns the emitter
fn scene(setup: &str) -> String {
    format!(
        r#"
        local Gui = Instance.new("ScreenGui")
        Gui.Parent = game:GetService("CoreGui")
        local Holder = Instance.new("Frame")
        Holder.Position = UDim2.fromOffset(100, 50)
        Holder.Size = UDim2.fromOffset(200, 100)
        Holder.Parent = Gui
        local Emitter = Instance.new("ParticleEmitter2D")
        Emitter.Parent = Holder
        shared.Holder, shared.Emitter = Holder, Emitter
        {setup}
        return Emitter
        "#
    )
}

fn frames(lua: &Lua, engine: &Rc<Engine>, count: usize) {
    for _ in 0..count {
        scheduler::step(lua, engine, None).unwrap();
    }
}

fn particles(engine: &Engine, emitter: InstanceId) -> Vec<Particle> {
    engine.gui().particles.of(emitter)
}

/// Rate 30 a second spawns one particle every other frame at 60 frames a second; Lifetime 10 keeps them all
#[test]
fn a_rate_spawns_its_particles_over_time() {
    let (lua, engine) = start();
    let emitter = run(&lua, &engine, &scene("Emitter.Rate = 30 Emitter.Lifetime = NumberRange.new(10)"));
    frames(&lua, &engine, 60);
    let count = particles(&engine, emitter).len();
    assert!((29..=31).contains(&count), "{count}");
    frames(&lua, &engine, 60);
    let count = particles(&engine, emitter).len();
    assert!((59..=61).contains(&count), "{count}");
}

/// Emit(n) makes n at the next frame, also while disabled; Emit() makes 16; Clear() removes them all at once
#[test]
fn a_burst_comes_while_disabled_and_clear_removes_it() {
    let (lua, engine) = start();
    let emitter = run(&lua, &engine, &scene("Emitter.Enabled = false Emitter:Emit(5) Emitter:Emit()"));
    frames(&lua, &engine, 1);
    assert_eq!(particles(&engine, emitter).len(), 21);
    frames(&lua, &engine, 30);
    assert_eq!(particles(&engine, emitter).len(), 21, "a disabled emitter makes no more");
    run(&lua, &engine, "shared.Emitter:Clear() return shared.Emitter");
    assert!(particles(&engine, emitter).is_empty());
    frames(&lua, &engine, 5);
    assert!(particles(&engine, emitter).is_empty());
}

/// A particle lives its Lifetime: one of Lifetime 0.5 born at a frame is there 29 frames later and gone 31 frames later
#[test]
fn a_particle_expires_at_its_lifetime() {
    let (lua, engine) = start();
    let emitter = run(&lua, &engine, &scene("Emitter.Rate = 0 Emitter.Lifetime = NumberRange.new(0.5) Emitter:Emit(3)"));
    frames(&lua, &engine, 30);
    assert_eq!(particles(&engine, emitter).len(), 3);
    frames(&lua, &engine, 2);
    assert!(particles(&engine, emitter).is_empty());
}

/// Point mode emits from the parent's centre moved by EmissionOffset, at EmissionAngle 90 (to the right) and Speed 60: a
/// second later the particle is 60 px right of where it started
#[test]
fn a_point_emitter_sends_its_particles_along_the_emission_angle() {
    let (lua, engine) = start();
    let emitter = run(
        &lua,
        &engine,
        &scene(
            "Emitter.Rate = 0 Emitter.EmissionMode = Enum.ParticleEmitter2DEmissionMode.Point Emitter.EmissionOffset = Vector2.new(10, -20)
            Emitter.EmissionAngle = 90 Emitter.Speed = NumberRange.new(60) Emitter.Lifetime = NumberRange.new(5) Emitter:Emit(1)",
        ),
    );
    frames(&lua, &engine, 1);
    let born = particles(&engine, emitter)[0];
    assert_eq!(born.age, 0.0);
    assert!((born.position[0] - 210.0).abs() < 1e-6 && (born.position[1] - 80.0).abs() < 1e-6, "{born:?}");
    frames(&lua, &engine, 60);
    let later = particles(&engine, emitter)[0];
    assert!((later.age - 1.0).abs() < 1e-3, "{later:?}");
    assert!((later.position[0] - born.position[0] - 60.0 * later.age).abs() < 1e-6, "{later:?}");
    assert!((later.position[1] - born.position[1]).abs() < 1e-6, "{later:?}");
}

/// BoundingBox mode emits within the parent's box grown by EmissionSpread
#[test]
fn a_bounding_box_emitter_spawns_inside_the_parent_grown_by_the_spread() {
    let (lua, engine) = start();
    let emitter = run(
        &lua,
        &engine,
        &scene("Emitter.Rate = 0 Emitter.Speed = NumberRange.new(0) Emitter.EmissionSpread = Vector2.new(40, 20) Emitter:Emit(200)"),
    );
    frames(&lua, &engine, 1);
    let spawned = particles(&engine, emitter);
    assert_eq!(spawned.len(), 200);
    let inside = |p: &Particle| (80.0..=320.0).contains(&p.position[0]) && (40.0..=160.0).contains(&p.position[1]);
    assert!(spawned.iter().all(inside));
    assert!(spawned.iter().any(|p| p.position[0] < 100.0) && spawned.iter().any(|p| p.position[0] > 300.0), "the spread reaches past the box");
}

/// Acceleration adds to the velocity each frame and Drag halves the speed every 1 / Drag seconds
#[test]
fn acceleration_and_drag_move_a_particle_frame_by_frame() {
    let (lua, engine) = start();
    let fall = run(
        &lua,
        &engine,
        &scene(
            "Emitter.Rate = 0 Emitter.Speed = NumberRange.new(0) Emitter.Lifetime = NumberRange.new(5) Emitter.Acceleration = Vector2.new(0, 100)
            Emitter.EmissionMode = Enum.ParticleEmitter2DEmissionMode.Point Emitter:Emit(1)",
        ),
    );
    let slow = run(
        &lua,
        &engine,
        &scene(
            "Emitter.Rate = 0 Emitter.Speed = NumberRange.new(80) Emitter.Lifetime = NumberRange.new(5) Emitter.Drag = 2
            Emitter.EmissionMode = Enum.ParticleEmitter2DEmissionMode.Point Emitter:Emit(1)",
        ),
    );
    frames(&lua, &engine, 1);
    frames(&lua, &engine, 30);
    let falling = particles(&engine, fall)[0];
    assert!((falling.velocity[1] - 100.0 * falling.age).abs() < 1e-6, "{falling:?}");
    let slowed = particles(&engine, slow)[0];
    let speed = slowed.velocity[0].hypot(slowed.velocity[1]);
    assert!((speed - 80.0 * (-2.0 * slowed.age).exp2()).abs() < 1e-6, "{slowed:?}");
}

/// The same story gives the same particles: the generator is seeded by the emitter's serial
#[test]
fn the_same_story_gives_the_same_particles() {
    let setup = "Emitter.Rate = 20 Emitter.SpreadAngle = 180 Emitter.Speed = NumberRange.new(10, 90) Emitter.Rotation = NumberRange.new(0, 360) Emitter:Emit(8)";
    let make = || {
        let (lua, engine) = start();
        let emitter = run(&lua, &engine, &scene(setup));
        frames(&lua, &engine, 45);
        particles(&engine, emitter)
    };
    let (first, second) = (make(), make());
    assert!(first.len() > 8);
    assert_eq!(first, second);
}

/// TimeScale 0 stops the emitter's clock: its particles neither age nor move, and Rate spawns none
#[test]
fn time_scale_zero_freezes_the_emitter() {
    let (lua, engine) = start();
    let emitter = run(&lua, &engine, &scene("Emitter.Rate = 30 Emitter.TimeScale = 0 Emitter:Emit(2)"));
    frames(&lua, &engine, 1);
    let born = particles(&engine, emitter);
    frames(&lua, &engine, 30);
    assert_eq!(particles(&engine, emitter), born);
    assert_eq!(born.len(), 2);
}

/// A particle locked to its parent keeps its place in the parent's frame: moving the parent moves it
#[test]
fn a_locked_particle_follows_its_parent() {
    let (lua, engine) = start();
    let emitter = run(
        &lua,
        &engine,
        &scene(
            "Emitter.Rate = 0 Emitter.LockedToParent = true Emitter.Speed = NumberRange.new(0)
            Emitter.EmissionMode = Enum.ParticleEmitter2DEmissionMode.Point Emitter:Emit(1)",
        ),
    );
    frames(&lua, &engine, 1);
    let particle = particles(&engine, emitter)[0];
    assert!(particle.locked && particle.position == [0.0, 0.0], "{particle:?}");
    let place = || {
        let state = engine.state.borrow();
        let layout = engine.layout().borrow();
        let frame = super::parent_frame(&engine, &state, layout.as_ref().unwrap(), emitter).unwrap();
        frame.locked(particle.position)
    };
    assert_eq!(place(), [200.0, 100.0]);
    run(&lua, &engine, "shared.Holder.Position = UDim2.fromOffset(150, 70) return shared.Emitter");
    frames(&lua, &engine, 1);
    assert_eq!(place(), [250.0, 120.0]);
}

/// Size, Transparency and Squash over a particle's life, each keypoint moved within its envelope by the particle's share
#[test]
fn sequences_are_read_over_the_life() {
    use rbx_dom_weak::types::{NumberSequence, NumberSequenceKeypoint};
    let sequence = NumberSequence {
        keypoints: vec![NumberSequenceKeypoint::new(0.0, 10.0, 2.0), NumberSequenceKeypoint::new(0.5, 30.0, 0.0), NumberSequenceKeypoint::new(1.0, 0.0, 0.0)],
    };
    assert_eq!(super::number_at(Some(&sequence), 0.0, 0.5, 1.0), 10.0);
    assert_eq!(super::number_at(Some(&sequence), 0.0, 1.0, 1.0), 12.0);
    assert_eq!(super::number_at(Some(&sequence), 0.25, 0.5, 1.0), 20.0);
    assert_eq!(super::number_at(Some(&sequence), 0.75, 0.0, 1.0), 15.0);
    assert_eq!(super::number_at(None, 0.75, 0.0, 1.0), 1.0);
    assert_eq!(super::squash_stretch(1.0), 2.0);
    assert_eq!(super::squash_stretch(-1.0), 0.5);
}

/// The flipbook's frames: Loop at its framerate, OneShot over the life, PingPong back and forth
#[test]
fn flipbook_frames_follow_the_mode() {
    let particle = |age: f64| Particle {
        position: [0.0; 2],
        velocity: [0.0; 2],
        age,
        life: 2.0,
        rotation: 0.0,
        spin: 0.0,
        shares: [0.5; 3],
        framerate: 4.0,
        start: 0.0,
        index: 0,
        locked: false,
    };
    assert_eq!(super::flipbook_frame(&particle(1.1), 4, "Loop", false), (0, 1, 0.0));
    assert_eq!(super::flipbook_frame(&particle(0.6), 4, "Loop", false), (2, 3, 0.0));
    assert_eq!(super::flipbook_frame(&particle(1.0), 4, "OneShot", false), (2, 3, 0.0));
    assert_eq!(super::flipbook_frame(&particle(1.3), 4, "PingPong", false), (1, 0, 0.0));
    let (frame, next, fade) = super::flipbook_frame(&particle(0.6), 4, "Loop", true);
    assert_eq!((frame, next), (2, 3));
    assert!((fade - 0.4).abs() < 1e-9);
}

/// A live session's retained export rebuilds an emitter's node as its particles move, with no property written: what the
/// client holds after each frame's reply is the scene a whole export gives, and the particles' node changes every frame
#[test]
fn a_session_sends_the_particles_as_they_move() {
    use crate::engine::story;
    let fixture = std::env::temp_dir().join(format!("r-interface-particles2d-test-{}.luau", std::process::id()));
    std::fs::write(
        &fixture,
        r#"
        return function(Target)
            local Holder = Instance.new("Frame")
            Holder.Position = UDim2.fromOffset(40, 40)
            Holder.Size = UDim2.fromOffset(120, 80)
            Holder.Parent = Target
            local Emitter = Instance.new("ParticleEmitter2D")
            Emitter.Rate = 20
            Emitter.Lifetime = NumberRange.new(0.3)
            Emitter.Parent = Holder
            Emitter:Emit(4)
        end
        "#,
    )
    .unwrap();
    let engine = crate::engine::new_engine(crate::engine::options()).expect("engine");
    let lua = Lua::new();
    let project = story::mount_project(&lua, &engine, &story::ProjectSpec::default(), std::time::Instant::now()).unwrap();
    let source = story::Source {
        kind: story::SourceKind::Fixture,
        entry: None,
        path: fixture.to_string_lossy().into_owned(),
    };
    let mounted = story::mount(&lua, &engine, &project, Some(&source), 0.0, (400.0, 300.0), None).unwrap();
    let mut session = crate::engine::session::Session::new(&engine, project, mounted, [0.2, 0.2, 0.2], true);
    let mut store = crate::scene::SceneStore::default();
    let mut ready = session.ready(&lua).unwrap();
    store.apply_owned(&mut ready).unwrap();
    let emitter_node = |scene: &serde_json::Value| {
        scene["nodes"].as_array().and_then(|nodes| nodes.iter().find(|node| node["class"] == "ParticleEmitter2D").cloned())
    };
    let mut sent = 0;
    let mut last = None;
    for frame in 0..30 {
        let mut reply = session.frame(&lua, 1.0 / 60.0, Some("display"), &[]);
        assert_eq!(reply["type"], "frame", "{reply}");
        let nodes = reply.pointer("/delta/nodes").and_then(|n| n.as_array()).cloned().unwrap_or_default();
        if nodes.iter().any(|node| node["class"] == "ParticleEmitter2D") {
            sent += 1;
        }
        store.apply_owned(&mut reply).unwrap();
        let mut full = session.scene(&lua);
        if let Some(nodes) = full.pointer_mut("/scene/nodes").and_then(|n| n.as_array_mut()) {
            for node in nodes {
                if let Some(map) = node.as_object_mut() {
                    map.remove("order");
                }
            }
        }
        let held = store.to_value();
        assert_eq!(held["nodes"], full["scene"]["nodes"], "frame {frame}");
        let node = emitter_node(&held).expect("the emitter's node");
        assert!(node["particles2d"]["items"].as_array().is_some_and(|items| !items.is_empty()), "frame {frame}: {node}");
        assert_ne!(Some(&node), last.as_ref(), "frame {frame}: the particles moved");
        last = Some(node);
    }
    assert_eq!(sent, 30, "the emitter's node is sent every frame its particles move");
    drop(session);
    drop(lua);
    let _ = std::fs::remove_file(fixture);
}

/// The Studio probes (tools/studio/particles2d-probe-*.luau) mount and export their particles: one node per emitter with its
/// particle, and in the look probe's order cell the emitters drawn before their parent's child Frames of the same ZIndex
#[test]
fn the_studio_probes_export_their_particles() {
    use crate::engine::story;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().join("tools/studio");
    for (name, emitters) in [("particles2d-probe-emission.luau", 13), ("particles2d-probe-look.luau", 12)] {
        let engine = crate::engine::new_engine(crate::engine::options()).expect("engine");
        let lua = Lua::new();
        let project = story::mount_project(&lua, &engine, &story::ProjectSpec::default(), std::time::Instant::now()).unwrap();
        let source = story::Source {
            kind: story::SourceKind::Fixture,
            entry: None,
            path: root.join(name).to_string_lossy().into_owned(),
        };
        let mounted = story::mount(&lua, &engine, &project, Some(&source), 0.0, (820.0, 300.0), None).unwrap();
        let mut session = crate::engine::session::Session::new(&engine, project, mounted, [0.0, 0.0, 0.0], true);
        session.ready(&lua).unwrap();
        for _ in 0..12 {
            session.frame(&lua, 1.0 / 60.0, Some("display"), &[]);
        }
        let full = session.scene(&lua);
        let nodes = full["scene"]["nodes"].as_array().unwrap();
        let particles: Vec<&serde_json::Value> = nodes.iter().filter(|node| node["class"] == "ParticleEmitter2D").collect();
        assert_eq!(particles.len(), emitters, "{name}");
        assert!(particles.iter().all(|node| !node["particles2d"]["items"].as_array().unwrap().is_empty()), "{name}");
        if name.contains("look") {
            let draw: Vec<u64> = full["scene"]["layers"][0]["draw"].as_array().unwrap().iter().filter_map(|id| id.as_u64()).collect();
            let place = |id: &serde_json::Value| draw.iter().position(|&drawn| Some(drawn) == id.as_u64()).unwrap();
            let red = nodes.iter().find(|node| node["bg"]["color"] == serde_json::json!([1, 0, 0])).unwrap();
            let ordered: Vec<&&serde_json::Value> = particles.iter().filter(|node| node["parent"] == red["parent"]).collect();
            assert_eq!(ordered.len(), 2);
            assert!(ordered.iter().all(|node| place(&node["id"]) < place(&red["id"])), "the emitters are under the child Frame of their ZIndex");
        }
    }
}
