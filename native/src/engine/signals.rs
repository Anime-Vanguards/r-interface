//! When the handlers of a fired event run in the place a run mounts: `Workspace.SignalBehavior`, which no script reads or
//! writes. The engine runs a place as it saves it, and one that saves nothing as the enum's `Default`, which is Immediate
//! today. A project of source folders has no place to ask: Studio shows its stories in the place the project syncs into,
//! and Studio's templates save Deferred. So an edit run without a place file gets Deferred, unless the project says
//! otherwise (r-interface.json's `signalBehavior`, or a Rojo project's `$properties`).

use std::rc::Rc;

use serde_json::Value as Json;

use super::{Engine, project, value::Value};

const PROPERTY: &str = "SignalBehavior";
/// What Studio's place templates save
const TEMPLATE: &str = "Deferred";

/// r-interface.json's `signalBehavior` for the project's roots
pub fn setting(roots: &[String]) -> Option<String> {
    match project::project_setting(roots, "signalBehavior") {
        Some(Json::String(mode)) => Some(mode),
        _ => None,
    }
}

/// Whether `snapshot` is a place file, which has a SignalBehavior of its own, saved or not
pub fn is_place_file(snapshot: &str) -> bool {
    let extension = std::path::Path::new(snapshot).extension().and_then(|extension| extension.to_str());
    extension.is_some_and(|extension| ["rbxl", "rbxlx"].iter().any(|place| extension.eq_ignore_ascii_case(place)))
}

/// Gives the mounted Workspace the SignalBehavior the run has, before its first script: `setting` ([`setting`]), else what
/// the project gave it, else a template's when `template` says the run stands for a place Studio made
pub fn settle(engine: &Rc<Engine>, setting: Option<&str>, template: bool) {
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
    let made = || if template && !stated { engine.reflection.enum_item(PROPERTY, TEMPLATE) } else { None };
    if let Some(item) = asked.or_else(made) {
        super::instance::raw_set_silent(&mut engine.state.borrow_mut(), &engine.reflection, workspace, name, Value::EnumItem(item));
    }
}
