//! The place's MaterialService as r-interface draws by it: which generation of the built-in materials it has
//! (`Use2022Materials`, which no script reads; a file holds it as `Use2022MaterialsXml`) and the MaterialVariant each material
//! draws as. The answer is the service's own value, decided once as the place mounts: r-interface.json's `use2022Materials`,
//! else what the place saves, else the pre-2022 materials, the property's default, which Studio 0.747 drew in a place without
//! it. The ViewportFrames read it here (export/viewport.rs) and the world of a play run takes it through the recorder.

use std::rc::Rc;

use rbx_dom_weak::types::Variant;
use serde_json::Value as Json;

use super::{Engine, InstanceId, Reflection, State, project, services, value::Value};

const GENERATION: &str = "Use2022MaterialsXml";

/// r-interface.json's `use2022Materials` for the project's roots
pub fn setting(roots: &[String]) -> Option<bool> {
    match project::project_setting(roots, "use2022Materials") {
        Some(Json::Bool(on)) => Some(on),
        _ => None,
    }
}

/// Gives the place's MaterialService the generation `on`
pub fn give(engine: &Rc<Engine>, on: bool) {
    let game = engine.world().game;
    if let (Ok(service), Some(name)) = (services::get_service(engine, game, "MaterialService"), engine.reflection.name_id(GENERATION)) {
        super::instance::raw_set_silent(&mut engine.state.borrow_mut(), &engine.reflection, service, name, Value::Bool(on));
    }
}

/// Decides the generation of a loopback server's mounted place and gives it to its MaterialService, where the client that
/// joins takes it from: `setting` ([`setting`]), else the place's own
pub fn settle(engine: &Rc<Engine>, setting: Option<bool>) {
    let own = || {
        let service = services::find_service(engine, engine.world().game, "MaterialService");
        use_2022(&engine.state.borrow(), &engine.reflection, service)
    };
    give(engine, setting.unwrap_or_else(own));
}

fn use_2022(state: &State, reflection: &Reflection, service: Option<InstanceId>) -> bool {
    let stored = service.zip(reflection.name_id(GENERATION)).and_then(|(service, name)| state.dom.at(service).stored(name));
    matches!(stored, Some(Value::Bool(true)))
}

/// What the renderer reads of a place's MaterialService (`service`; none, a place without one), as a place file holds it: the
/// generation, always said, and each material's override that names another than the material itself (`GrassName`)
pub fn service_values(state: &State, reflection: &Reflection, service: Option<InstanceId>) -> Vec<(String, Variant)> {
    let mut values = vec![(GENERATION.to_string(), Variant::Bool(use_2022(state, reflection, service)))];
    if let Some(service) = service {
        for (name, value) in state.dom.at(service).props().iter() {
            let name = reflection.name(name);
            if let (Some(material), Value::String(variant)) = (name.strip_suffix("Name").filter(|material| !material.is_empty()), value) {
                let variant = variant.to_string();
                if !variant.is_empty() && variant != material {
                    values.push((name.to_string(), Variant::String(variant)));
                }
            }
        }
    }
    values
}
