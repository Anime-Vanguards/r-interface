//! When the handlers of a fired event run in the place a run mounts: `Workspace.SignalBehavior`, which no script reads or
//! writes. A run takes what its place file saves, and a file that saves nothing is the enum's `Default`, which is Immediate
//! today, played or edited (tools/play's default-signals place, a 0.751 client). A project of source folders has no place to ask: Studio shows its stories in the place the project syncs into,
//! and Studio's templates save Deferred. So an edit run without a place file gets Deferred, unless the project says
//! otherwise (r-interface.json's `signalBehavior`, or a Rojo project's `$properties`).

use std::rc::Rc;

use serde_json::Value as Json;

use super::{Engine, project, value::Value};

const PROPERTY: &str = "SignalBehavior";

/// What a run's place has where neither the project nor the place says
#[derive(Clone, Copy)]
pub enum Unsaved {
    /// A place file saved without the property: the enum's Default
    PlaceFile,
    /// No place file: what Studio's place templates save
    Template,
    /// The engine's own
    Engine,
}

impl Unsaved {
    pub fn of(snapshots: &[String], edit: bool) -> Unsaved {
        if snapshots.iter().any(|snapshot| is_place_file(snapshot)) {
            Unsaved::PlaceFile
        } else if edit {
            Unsaved::Template
        } else {
            Unsaved::Engine
        }
    }
}

/// r-interface.json's `signalBehavior` for the project's roots
pub fn setting(roots: &[String]) -> Option<String> {
    match project::project_setting(roots, "signalBehavior") {
        Some(Json::String(mode)) => Some(mode),
        _ => None,
    }
}

/// Whether `snapshot` is a place file, which has a SignalBehavior of its own, saved or not
fn is_place_file(snapshot: &str) -> bool {
    let extension = std::path::Path::new(snapshot).extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| ["rbxl", "rbxlx"].iter().any(|place| extension.eq_ignore_ascii_case(place)))
}

/// Gives the mounted Workspace the SignalBehavior the run has, before its first script: `setting` ([`setting`]), else what
/// the project or the place gave it, else what `unsaved` says
pub fn settle(engine: &Rc<Engine>, setting: Option<&str>, unsaved: Unsaved) {
    let Some(name) = engine.reflection.name_id(PROPERTY) else { return };
    let workspace = engine.world().workspace;
    let stated = engine.state.borrow().dom.at(workspace).stored(name).is_some();
    let asked = setting.and_then(|mode| {
        let item = engine.reflection.enum_item(PROPERTY, mode);
        if item.is_none() {
            engine.warn(format!("r-interface.json signalBehavior: Enum.SignalBehavior has no {mode}"));
        }
        item
    });
    let made = || match unsaved {
        _ if stated => None,
        Unsaved::PlaceFile => engine.reflection.enum_item(PROPERTY, "Default"),
        Unsaved::Template => engine.reflection.enum_item(PROPERTY, "Deferred"),
        Unsaved::Engine => None,
    };
    if let Some(item) = asked.or_else(made) {
        super::instance::raw_set_silent(&mut engine.state.borrow_mut(), &engine.reflection, workspace, name, Value::EnumItem(item));
    }
}
