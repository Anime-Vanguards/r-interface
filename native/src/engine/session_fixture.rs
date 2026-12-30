//! Shared fixture host for GUI tests and capture tests that apply deltas to a SceneStore.
use std::{path::Path, rc::Rc};
use mlua::prelude::*;
use super::{Engine, session::Session};

pub fn run(lua: &Lua, engine: &Rc<Engine>, source: &str) {
    super::run_script(lua, engine, source, "test script failed", &|_, _| Ok(()));
}

/// Mounts the fixture at `path` on an 800 x 600 screen without a project and opens a session of it
pub fn mount_fixture(path: &Path, controls: Option<&serde_json::Value>) -> (Lua, Rc<Engine>, Session) {
    mount_fixture_on(path, (800.0, 600.0), [0.2, 0.2, 0.2], controls)
}

/// [`mount_fixture`] on a screen of `size` over `background`
pub fn mount_fixture_on(path: &Path, size: (f64, f64), background: [f64; 3], controls: Option<&serde_json::Value>) -> (Lua, Rc<Engine>, Session) {
    use super::story;
    let engine = super::new_engine(super::options()).expect("engine");
    let lua = Lua::new();
    let project = story::mount_project_for_test(&lua, &engine, &story::ProjectSpec::default());
    let source = story::Source { kind: story::SourceKind::Fixture, entry: None, path: path.to_string_lossy().into_owned() };
    let mounted = story::mount(&lua, &engine, &project, Some(&source), 0.0, size, controls).unwrap();
    assert_eq!(mounted.status, "ok", "{:?}", mounted.failure);
    let session = Session::new(&engine, project, mounted, background, true);
    (lua, engine, session)
}

/// The session's whole scene, its nodes as frame replies carry them: without `order`, which the draw lists hold
pub fn full_scene(session: &mut Session, lua: &Lua) -> serde_json::Value {
    let mut scene = session.scene(lua)["scene"].take();
    for node in scene["nodes"].as_array_mut().into_iter().flatten() {
        if let Some(map) = node.as_object_mut() {
            map.remove("order");
        }
    }
    scene
}

pub fn global(engine: &Engine, name: &str) -> LuaValue {
    let shared = engine.lua.borrow().shared.clone().unwrap();
    shared.get::<LuaTable>("_G").unwrap().get(name).unwrap()
}

pub fn number(engine: &Engine, name: &str) -> f64 {
    match global(engine, name) {
        LuaValue::Number(n) => n,
        LuaValue::Integer(n) => n as f64,
        other => panic!("{name}: {other:?}"),
    }
}
