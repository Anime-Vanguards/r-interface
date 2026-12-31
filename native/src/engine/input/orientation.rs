//! A phone's screen turns to the orientation a game asks for, from Roblox's reference (PlayerGui.ScreenOrientation, its
//! CurrentScreenOrientation and Enum.ScreenOrientation): a script's write of PlayerGui.ScreenOrientation "requests that the device lock
//! to, or follow, a particular orientation", and CurrentScreenOrientation "reports the orientation the device is actually displaying".
//!
//! - Portrait shows the screen upright (its longer side vertical), LandscapeLeft and LandscapeRight on its side, each as asked.
//! - LandscapeSensor and Sensor follow how the device is held. No input here turns the device itself, so it is held as its screen
//!   was at the start: a phone started upright is Portrait to Sensor, one started on its side LandscapeLeft. LandscapeSensor is
//!   LandscapeLeft on both.
//!
//! Not in the reference, r-interface's own: the turn happens inside the write (a real device takes a moment), the screen's two sizes swap
//! as they are, and a phone keeps the screen it starts with until a script writes the property, whatever its default says. A phone with
//! safe insets does not turn: nothing says where a cutout goes. Nor does any other device: the property is for "a mobile device".
//! `--device touch` is a touch screen of any kind, its size the run's own.

use std::rc::Rc;

use r_engine::luau::prelude::*;
use r_engine::client_profile::DeviceKind;

use super::{Engine, SetterFn, Value, convert};

/// The orientation a phone `held` upright or on its side shows when `asked` (an Enum.ScreenOrientation item's name)
fn shown(asked: &str, upright: bool) -> &'static str {
    match asked {
        "Portrait" => "Portrait",
        "LandscapeRight" => "LandscapeRight",
        "Sensor" if upright => "Portrait",
        _ => "LandscapeLeft",
    }
}

pub(super) fn install(engine: &Rc<Engine>) {
    let device = &engine.options.profile.device;
    if !matches!(device.kind, Some(DeviceKind::Phone)) || device.safe_insets.is_some() || engine.options.edit_mode() {
        return;
    }
    let r = &engine.reflection;
    let (Some(class), Some(wanted), Some(current)) = (r.class_id("PlayerGui"), r.name_id("ScreenOrientation"), r.name_id("CurrentScreenOrientation")) else { return };
    let (width, height) = device.viewport();
    let upright = height > width;
    let setter: SetterFn = Rc::new(move |lua: &Lua, engine: &Rc<Engine>, id, value| {
        let Some(info) = engine.reflection.class_property(class, wanted).cloned() else { return Ok(()) };
        let value = convert::coerce(lua, engine, &info, &value)?;
        let Value::EnumItem(asked) = value else { return Ok(()) };
        super::super::lua::instance::set_property(engine, id, wanted, value);
        let now = shown(&engine.reflection.enum_item_info(asked).name, upright);
        let (width, height) = engine.profile().device.viewport();
        let (short, long) = (width.min(height), width.max(height));
        let (width, height) = if now == "Portrait" { (short, long) } else { (long, short) };
        super::super::layout::resize_screen(engine, width, height);
        if let Some(item) = engine.reflection.enum_item("ScreenOrientation", now) {
            super::super::lua::instance::set_property(engine, id, current, Value::EnumItem(item));
        }
        Ok(())
    });
    engine.behaviors.borrow_mut().add_setter(class, wanted, setter);
}
