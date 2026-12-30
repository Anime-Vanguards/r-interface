use crate::engine::session_fixture::{full_scene, mount_fixture_on};

/// A live session's retained export rebuilds an emitter's node as its particles move, with no property written: what the
/// client holds after each frame's reply is the scene a whole export gives, and the particles' node changes every frame
#[test]
fn a_session_sends_the_particles_as_they_move() {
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
    let (lua, _engine, mut session) = mount_fixture_on(&fixture, (400.0, 300.0), [0.2, 0.2, 0.2], None);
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
        let full = full_scene(&mut session, &lua);
        let held = store.to_value();
        assert_eq!(held["nodes"], full["nodes"], "frame {frame}");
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
