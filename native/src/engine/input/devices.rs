//! The player's devices beside the pointer and the keyboard, from Roblox's reference (UserInputService): gamepads that connect and
//! disconnect, a phone's motion sensors, the window's focus, and PreferredInput, which follows them.
//!
//!   {type:"gamepad", connected, gamepad?: 1 to 8, micro?}    {type:"acceleration"|"gravity"|"rotation", x, y, z}    {type:"focus", focused}
//!
//! - A gamepad counts as connected from its event on (`--device gamepad`: from the start); a button press alone connects none. Its
//!   buttons and sticks (the `key` and `stick` events) say whose they are (`gamepad`, 1 unless given): Gamepad1's, Gamepad2's and so on.
//!   `micro`: it has no thumbstick, and PreferredInput is MicroGamepad for it while "no standard gamepad is currently connected".
//! - PreferredInput changes "based on built-in device inputs and the player's most recent interaction with a connected gamepad or
//!   keyboard/mouse": a gamepad's connection and its input, a key, and the mouse of a device that has one.
//! - A sensor reports only on a device whose profile turns it on (`inputs.accelerometer`, `inputs.gyroscope`); gravity on one with
//!   either: the reference names the gyroscope for GetDeviceGravity and the accelerometer for DeviceGravityChanged.
//!   Not in the reference, r-interface's own: a `rotation` is in radians about X, Y and Z, its CFrame `CFrame.Angles` of them, and a
//!   sensor that has not reported yet reads (0, 0, 0).

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use r_engine::luau::prelude::*;
use rbx_dom_weak::types as dom;
use serde_json::Value as Json;

use super::{
    Cx, Engine, Input, InstanceId, Value, convert, enum_arg, enum_item_value, instance_value, json_number, method, touch_buttons, values,
    vector3,
};

/// What a gamepad's KeyCodes are, the sticks last
pub(super) const GAMEPAD_KEYS: [&str; 18] = [
    "ButtonA", "ButtonB", "ButtonX", "ButtonY", "ButtonL1", "ButtonL2", "ButtonL3", "ButtonR1", "ButtonR2", "ButtonR3", "ButtonStart",
    "ButtonSelect", "DPadUp", "DPadDown", "DPadLeft", "DPadRight", "Thumbstick1", "Thumbstick2",
];

/// The directional buttons of a gamepad without a thumbstick, in place of the D-pad's, and a TV remote's two
pub(super) const MICRO_KEYS: [&str; 6] = ["ButtonUp", "ButtonDown", "ButtonLeft", "ButtonRight", "ButtonCenter", "ButtonBack"];

/// What GetGamepadState lists for a gamepad that is not connected, in its order: a desktop client with no gamepad gives these for
/// Gamepad1 and Gamepad2 alike, each ended and at 0, while GetSupportedGamepadKeyCodes gives none (recording
/// automation/client/play_probe_106/20261220T101129Z)
const UNCONNECTED_KEYS: [&str; 24] = [
    "ButtonStart", "ButtonA", "ButtonSelect", "ButtonB", "ButtonX", "ButtonY", "ButtonL1", "ButtonR1", "ButtonL2", "ButtonR2", "ButtonL3",
    "ButtonUp", "ButtonR3", "ButtonLeft", "DPadUp", "DPadDown", "DPadLeft", "DPadRight", "Thumbstick1", "Thumbstick2", "ButtonCenter",
    "ButtonBack", "ButtonDown", "ButtonRight",
];

/// The KeyCodes of a gamepad's inputs
fn keys_of(micro: bool) -> Vec<&'static str> {
    if !micro {
        return GAMEPAD_KEYS.to_vec();
    }
    let buttons = GAMEPAD_KEYS.into_iter().filter(|key| !key.starts_with("DPad") && !key.starts_with("Thumbstick"));
    buttons.chain(MICRO_KEYS.into_iter().take(4)).collect()
}

const PADS: [&str; 8] = ["Gamepad1", "Gamepad2", "Gamepad3", "Gamepad4", "Gamepad5", "Gamepad6", "Gamepad7", "Gamepad8"];

/// The number of the gamepad a `key`, `stick` or `gamepad` event is of, 1 to 8 (1 unless it says)
pub(super) fn pad_number(event: &Json) -> u8 {
    json_number(event.get("gamepad")).unwrap_or(1.0).clamp(1.0, 8.0) as u8
}

/// The Enum.UserInputType of gamepad `pad`'s input: "Input from the 1st plugged in Gamepad" is Gamepad1's
pub(super) fn pad_type(pad: u8) -> &'static str {
    PADS[usize::from(pad.clamp(1, 8)) - 1]
}

pub(super) struct Devices {
    /// The gamepads connected, by number, in the order they came
    pads: RefCell<Vec<u8>>,
    /// Those of them without a thumbstick
    micro: RefCell<Vec<u8>>,
    /// PreferredInput once an input or a gamepad changed it from the device's own
    preferred: Cell<Option<&'static str>>,
    /// The window has the focus
    focused: Cell<bool>,
    /// The device's last rotation, about X, Y and Z
    rotation: Cell<[f64; 3]>,
}

impl Devices {
    pub(super) fn new() -> Self {
        Self { pads: RefCell::default(), micro: RefCell::default(), preferred: Cell::new(None), focused: Cell::new(true), rotation: Cell::new([0.0; 3]) }
    }

    /// Whether any gamepad is connected
    pub(super) fn any_connected(&self) -> bool {
        !self.pads.borrow().is_empty()
    }

    fn connected(&self, pad: u8) -> bool {
        self.pads.borrow().contains(&pad)
    }

    fn is_micro(&self, pad: u8) -> bool {
        self.micro.borrow().contains(&pad)
    }

    /// The PreferredInput of a player at a gamepad: MicroGamepad when none connected has a thumbstick
    fn pad_preferred(&self) -> &'static str {
        if self.pads.borrow().iter().all(|&pad| self.is_micro(pad)) { "MicroGamepad" } else { "Gamepad" }
    }

    /// PreferredInput as a script reads it
    pub(super) fn preferred(&self, engine: &Engine) -> &'static str {
        self.preferred.get().unwrap_or_else(|| built_in(engine))
    }
}

/// UserInputService.PreferredInput's item for the device (--device), before any input changed it
fn built_in(engine: &Engine) -> &'static str {
    match engine.options.profile.device.preferred_input() {
        Some("Touch") => "Touch",
        Some("Gamepad") => "Gamepad",
        _ => "KeyboardAndMouse",
    }
}

/// The number of an Enum.UserInputType's gamepad (Gamepad1: 1)
fn pad_of(engine: &Engine, value: &LuaValue) -> Option<u8> {
    let item = enum_arg(value)?;
    let info = engine.reflection.enum_item_info(item);
    info.name.strip_prefix("Gamepad")?.parse().ok()
}

impl Cx<'_> {
    /// PreferredInput becomes `item`: its Changed, and the touch buttons, which show for Touch alone
    pub(super) fn prefer(&self, item: &'static str) -> LuaResult<()> {
        let devices = &self.i.devices;
        let before = devices.preferred(self.engine);
        devices.preferred.set(Some(item));
        self.engine.preferred_input.set(Some(item));
        if before == item {
            return Ok(());
        }
        let Some(uis) = self.service("UserInputService") else { return Ok(()) };
        self.set_silent(uis, self.i.n.PreferredInput, self.item("PreferredInput", before));
        self.set(uis, self.i.n.PreferredInput, self.item("PreferredInput", item));
        touch_buttons::show(self.engine, self.i)
    }

    /// Input of `input_type` came in: what PreferredInput makes of it
    pub(super) fn interacted(&self, input_type: &str) -> LuaResult<()> {
        match input_type {
            "Keyboard" => self.prefer("KeyboardAndMouse"),
            "Mouse" if self.engine.options.profile.device.mouse_enabled() => self.prefer("KeyboardAndMouse"),
            pad if PADS.iter().position(|&name| name == pad).is_some_and(|index| self.i.devices.connected(index as u8 + 1)) => self.prefer(self.i.devices.pad_preferred()),
            _ => Ok(()),
        }
    }

    /// The InputObject of gamepad `pad`'s `key` ([`GAMEPAD_KEYS`])
    pub(super) fn pad_object(&self, pad: u8, key: &str) -> InstanceId {
        // (Gamepad1's are those its presses pass: mod.rs `key` and `stick`)
        let own = if pad != 1 {
            format!("Pad{pad}:{key}")
        } else if key.starts_with("Thumbstick") {
            format!("Stick:{key}")
        } else {
            format!("Key:{key}")
        };
        let object = self.input_object(&own, &format!("Gamepad{pad}"));
        self.set_silent(object, self.i.n.KeyCode, self.item("KeyCode", key));
        object
    }

    fn sensor_object(&self, kind: &str) -> InstanceId {
        self.input_object(&format!("Sensor:{kind}"), if kind == "rotation" { "Gyro" } else { "Accelerometer" })
    }
}

/// Whether the device has the sensor of `kind` (an event's type)
fn has_sensor(engine: &Engine, kind: &str) -> bool {
    let inputs = &engine.options.profile.device.inputs;
    let (accelerometer, gyroscope) = (inputs.accelerometer == Some(true), inputs.gyroscope == Some(true));
    match kind {
        "acceleration" => accelerometer,
        "rotation" => gyroscope,
        _ => accelerometer || gyroscope,
    }
}

/// `CFrame.Angles(x, y, z)`
fn rotation_value([x, y, z]: [f64; 3]) -> Value {
    // (the engine's own, in float32 as a script's CFrame.Angles; its columns are the axes)
    let axes = r_engine::animation::curve::euler_matrix(x as f32, y as f32, z as f32, 0).to_cols_array_2d();
    let row = |at: usize| dom::Vector3::new(axes[0][at], axes[1][at], axes[2][at]);
    Value::Dom(Rc::new(dom::Variant::CFrame(dom::CFrame::new(dom::Vector3::new(0.0, 0.0, 0.0), dom::Matrix3::new(row(0), row(1), row(2))))))
}

/// A `gamepad`, sensor or `focus` event; false for any other
pub(super) fn event(cx: &Cx, kind: &str, event: &Json) -> LuaResult<bool> {
    let n = &cx.i.n;
    let devices = &cx.i.devices;
    match kind {
        "gamepad" => {
            let pad = pad_number(event);
            let connected = event.get("connected") != Some(&Json::Bool(false));
            if devices.connected(pad) == connected {
                return Ok(true);
            }
            let first = {
                let mut pads = devices.pads.borrow_mut();
                let had = pads.len();
                if connected {
                    pads.push(pad);
                } else {
                    pads.retain(|&p| p != pad);
                }
                had == 0 || pads.is_empty()
            };
            devices.micro.borrow_mut().retain(|&p| p != pad);
            if connected && event.get("micro") == Some(&Json::Bool(true)) {
                devices.micro.borrow_mut().push(pad);
            }
            if first && let Some(uis) = cx.service("UserInputService") {
                cx.set_silent(uis, n.GamepadEnabled, Value::Bool(!connected));
                cx.set(uis, n.GamepadEnabled, Value::Bool(connected));
            }
            if connected {
                cx.prefer(devices.pad_preferred())?;
            } else if matches!(devices.preferred(cx.engine), "Gamepad" | "MicroGamepad") {
                // (a pad left behind: whether a standard one is still connected decides)
                cx.prefer(match built_in(cx.engine) {
                    _ if !first => devices.pad_preferred(),
                    "Gamepad" => "KeyboardAndMouse",
                    own => own,
                })?;
            }
            let item = cx.item("UserInputType", &format!("Gamepad{pad}"));
            cx.fire_uis(if connected { n.GamepadConnected } else { n.GamepadDisconnected }, vec![item]);
        }
        "acceleration" | "gravity" | "rotation" => {
            if !has_sensor(cx.engine, kind) {
                return Ok(true);
            }
            let at = ["x", "y", "z"].map(|axis| json_number(event.get(axis)).filter(|v| v.is_finite()).unwrap_or(0.0));
            let object = cx.sensor_object(kind);
            let before = match cx.get(object, n.Position) {
                Some(Value::Vector3(v)) => [f64::from(v.x), f64::from(v.y), f64::from(v.z)],
                _ => [0.0; 3],
            };
            cx.set_input(object, "Change", vector3(at[0], at[1], at[2]), Some(vector3(at[0] - before[0], at[1] - before[1], at[2] - before[2])));
            match kind {
                "acceleration" => cx.fire_uis(n.DeviceAccelerationChanged, vec![Value::Instance(object)]),
                "gravity" => cx.fire_uis(n.DeviceGravityChanged, vec![Value::Instance(object)]),
                _ => {
                    devices.rotation.set(at);
                    cx.fire_uis(n.DeviceRotationChanged, vec![Value::Instance(object), rotation_value(at)]);
                }
            }
        }
        "focus" => {
            let focused = event.get("focused") != Some(&Json::Bool(false));
            if devices.focused.replace(focused) != focused {
                if focused {
                    cx.set_last_input_type("Focus");
                }
                cx.fire_uis(if focused { n.WindowFocused } else { n.WindowFocusReleased }, Vec::new());
            }
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// UserInputService's members about the devices, in place of r-engine's, which has none connected
pub(super) fn install(engine: &Rc<Engine>, input: &Rc<Input>) {
    let Some(uis) = input.c.UserInputService else { return };
    let n = &input.n;
    let mut behaviors = engine.behaviors.borrow_mut();
    if engine.options.profile.device.gamepad_enabled() {
        // (a pad of no known make: GetStringForKeyCode names its buttons by their KeyCodes, as a Studio client named a connected
        // gamepad's, recording automation/client/sim_menu_and_glyphs/20261219T091143)
        input.devices.pads.borrow_mut().push(1);
    }
    let i = input.clone();
    behaviors.add_getter(uis, n.PreferredInput, Rc::new(move |lua, engine, _| {
        let item = i.devices.preferred(engine);
        Ok(engine.reflection.enum_item("PreferredInput", item).map_or(Ok(LuaValue::Nil), |item| enum_item_value(lua, engine, item))?)
    }));
    let i = input.clone();
    behaviors.add_getter(uis, n.GamepadEnabled, Rc::new(move |_, _, _| Ok(LuaValue::Boolean(!i.devices.pads.borrow().is_empty()))));
    let i = input.clone();
    behaviors.add_method(uis, n.GetConnectedGamepads, method(move |lua, engine, _, _| {
        let table = lua.create_table()?;
        for pad in i.devices.pads.borrow().iter() {
            if let Some(item) = engine.reflection.enum_item("UserInputType", &format!("Gamepad{pad}")) {
                table.raw_push(enum_item_value(lua, engine, item)?)?;
            }
        }
        Ok(values([LuaValue::Table(table)]))
    }));
    let i = input.clone();
    behaviors.add_method(uis, n.GetGamepadConnected, method(move |_, engine, _, args| {
        Ok(values([LuaValue::Boolean(pad_of(engine, args.get(1)).is_some_and(|pad| i.devices.connected(pad)))]))
    }));
    let i = input.clone();
    behaviors.add_method(uis, n.GamepadSupports, method(move |_, engine, _, args| {
        let pad = pad_of(engine, args.get(1)).filter(|&pad| i.devices.connected(pad));
        let key = enum_arg(args.get(2)).map(|item| engine.reflection.enum_item_info(item).name.to_string()).unwrap_or_default();
        Ok(values([LuaValue::Boolean(pad.is_some_and(|pad| keys_of(i.devices.is_micro(pad)).contains(&key.as_str())))]))
    }));
    let i = input.clone();
    behaviors.add_method(uis, n.GetSupportedGamepadKeyCodes, method(move |lua, engine, _, args| {
        let table = lua.create_table()?;
        if let Some(pad) = pad_of(engine, args.get(1)).filter(|&pad| i.devices.connected(pad)) {
            for key in keys_of(i.devices.is_micro(pad)) {
                if let Some(item) = engine.reflection.enum_item("KeyCode", key) {
                    table.raw_push(enum_item_value(lua, engine, item)?)?;
                }
            }
        }
        Ok(values([LuaValue::Table(table)]))
    }));
    let i = input.clone();
    behaviors.add_method(uis, n.GetGamepadState, method(move |lua, engine, _, args| {
        let table = lua.create_table()?;
        if let Some(pad) = pad_of(engine, args.get(1)) {
            let cx = Cx { lua, engine, i: &i };
            let connected = i.devices.connected(pad);
            for key in if connected { keys_of(i.devices.is_micro(pad)) } else { UNCONNECTED_KEYS.to_vec() } {
                let object = cx.pad_object(pad, key);
                // (an input that has had none yet reads End, as recorded; one that has keeps its last state)
                if !connected && cx.enum_name(object, i.n.UserInputState) == "None" {
                    cx.set_silent(object, i.n.UserInputState, cx.item("UserInputState", "End"));
                }
                table.raw_push(instance_value(lua, engine, object)?)?;
            }
        }
        Ok(values([LuaValue::Table(table)]))
    }));
    for (name, kind) in [(n.GetDeviceAcceleration, "acceleration"), (n.GetDeviceGravity, "gravity"), (n.GetDeviceRotation, "rotation")] {
        if !has_sensor(engine, kind) {
            continue;
        }
        let i = input.clone();
        behaviors.add_method(uis, name, method(move |lua, engine, _, _| {
            let object = instance_value(lua, engine, Cx { lua, engine, i: &i }.sensor_object(kind))?;
            match kind {
                "rotation" => Ok(values([object, convert::to_lua(lua, engine, &rotation_value(i.devices.rotation.get()))?])),
                _ => Ok(values([object])),
            }
        }));
    }
}
