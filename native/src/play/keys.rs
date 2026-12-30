//! A window's keys and gamepad buttons as the `Enum.KeyCode` names r-interface's input layer takes (`{"type": "key", "key": ...}`).

/// The KeyCode of a key by its place on the keyboard (winit's name for it, the one it has on a standard QWERTY keyboard): "keyboard
/// values refer to the physical position of buttons on a standard QWERTY keyboard" (Roblox's reference, Enum.KeyCode). None for a
/// key whose KeyCode the reference does not describe.
pub fn placed_code(key: winit::keyboard::KeyCode) -> Option<&'static str> {
    use winit::keyboard::KeyCode as Key;
    Some(match key {
        Key::KeyA => "A",
        Key::KeyB => "B",
        Key::KeyC => "C",
        Key::KeyD => "D",
        Key::KeyE => "E",
        Key::KeyF => "F",
        Key::KeyG => "G",
        Key::KeyH => "H",
        Key::KeyI => "I",
        Key::KeyJ => "J",
        Key::KeyK => "K",
        Key::KeyL => "L",
        Key::KeyM => "M",
        Key::KeyN => "N",
        Key::KeyO => "O",
        Key::KeyP => "P",
        Key::KeyQ => "Q",
        Key::KeyR => "R",
        Key::KeyS => "S",
        Key::KeyT => "T",
        Key::KeyU => "U",
        Key::KeyV => "V",
        Key::KeyW => "W",
        Key::KeyX => "X",
        Key::KeyY => "Y",
        Key::KeyZ => "Z",
        Key::Digit0 => "Zero",
        Key::Digit1 => "One",
        Key::Digit2 => "Two",
        Key::Digit3 => "Three",
        Key::Digit4 => "Four",
        Key::Digit5 => "Five",
        Key::Digit6 => "Six",
        Key::Digit7 => "Seven",
        Key::Digit8 => "Eight",
        Key::Digit9 => "Nine",
        Key::F1 => "F1",
        Key::F2 => "F2",
        Key::F3 => "F3",
        Key::F4 => "F4",
        Key::F5 => "F5",
        Key::F6 => "F6",
        Key::F7 => "F7",
        Key::F8 => "F8",
        Key::F9 => "F9",
        Key::F10 => "F10",
        Key::F11 => "F11",
        Key::F12 => "F12",
        Key::F13 => "F13",
        Key::F14 => "F14",
        Key::F15 => "F15",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::Enter => "Return",
        Key::Escape => "Escape",
        Key::Tab => "Tab",
        Key::Backspace => "Backspace",
        Key::Space => "Space",
        Key::Insert => "Insert",
        Key::Delete => "Delete",
        Key::Home => "Home",
        Key::End => "End",
        Key::PageUp => "PageUp",
        Key::PageDown => "PageDown",
        Key::Backquote => "Backquote",
        Key::Minus => "Minus",
        Key::Semicolon => "Semicolon",
        Key::Quote => "Quote",
        Key::Comma => "Comma",
        Key::Period => "Period",
        Key::Slash => "Slash",
        Key::Equal => "Equals",
        Key::BracketLeft => "LeftBracket",
        Key::BracketRight => "RightBracket",
        Key::Backslash => "BackSlash",
        Key::Numpad0 => "KeypadZero",
        Key::Numpad1 => "KeypadOne",
        Key::Numpad2 => "KeypadTwo",
        Key::Numpad3 => "KeypadThree",
        Key::Numpad4 => "KeypadFour",
        Key::Numpad5 => "KeypadFive",
        Key::Numpad6 => "KeypadSix",
        Key::Numpad7 => "KeypadSeven",
        Key::Numpad8 => "KeypadEight",
        Key::Numpad9 => "KeypadNine",
        Key::NumpadDecimal => "KeypadPeriod",
        Key::NumpadDivide => "KeypadDivide",
        Key::NumpadMultiply => "KeypadMultiply",
        Key::NumpadSubtract => "KeypadMinus",
        Key::NumpadAdd => "KeypadPlus",
        Key::NumpadEnter => "KeypadEnter",
        Key::NumpadEqual => "KeypadEquals",
        Key::NumLock => "NumLock",
        Key::CapsLock => "CapsLock",
        Key::ScrollLock => "ScrollLock",
        Key::ShiftLeft => "LeftShift",
        Key::ShiftRight => "RightShift",
        Key::ControlLeft => "LeftControl",
        Key::ControlRight => "RightControl",
        Key::AltLeft => "LeftAlt",
        Key::AltRight => "RightAlt",
        // ("Better known as the Windows key or Cmd key")
        Key::SuperLeft => "LeftSuper",
        Key::SuperRight => "RightSuper",
        Key::ContextMenu => "Menu",
        _ => return None,
    })
}

/// A key of the keyboard that went down or up in the window, by its KeyCode ([`placed_code`])
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowKey {
    pub code: &'static str,
    pub down: bool,
    /// How many of the window's other events since the last frame came before it
    pub at: usize,
    /// The first of those that came after it is egui's event for this key (egui has none for a modifier or a lock key)
    pub shown: bool,
}

/// The window's keys since the last frame, from winit's own key events: egui's leave out the keys it has no name for (the locks, the
/// Windows and Menu keys), give the keypad's digits as the row's, and the modifiers without their side.
#[derive(Default)]
pub struct WindowKeys {
    held: Vec<winit::keyboard::KeyCode>,
    events: Vec<WindowKey>,
}

impl WindowKeys {
    /// A key event at `at`, [`WindowKey::shown`] when egui took one for it. A key held down already goes down no second time (its
    /// repeats), and one the window did not see go down does not come up.
    pub fn key(&mut self, key: winit::keyboard::PhysicalKey, down: bool, at: usize, shown: bool) {
        let winit::keyboard::PhysicalKey::Code(key) = key else { return };
        let held = self.held.iter().position(|&other| other == key);
        match (down, held) {
            (true, None) => self.held.push(key),
            (false, Some(index)) => {
                self.held.remove(index);
            }
            _ => return,
        }
        if let Some(code) = placed_code(key) {
            self.events.push(WindowKey { code, down, at, shown });
        }
    }

    /// The window lost the focus: what is held comes up, as its release goes to another window
    pub fn let_go(&mut self, at: usize) {
        for key in std::mem::take(&mut self.held) {
            if let Some(code) = placed_code(key) {
                self.events.push(WindowKey { code, down: false, at, shown: false });
            }
        }
    }

    /// The events since the last call
    pub fn take(&mut self) -> Vec<WindowKey> {
        std::mem::take(&mut self.events)
    }
}

/// What the client's input takes for a key of the window's. The V of Ctrl+V says Ctrl is up: the text it pastes comes as the window's
/// own paste event, and a TextBox would paste a second time for the key.
pub fn placed_input(code: &str, down: bool) -> serde_json::Value {
    if code == "V" {
        return serde_json::json!({"type": "key", "key": code, "down": down, "ctrl": false});
    }
    serde_json::json!({"type": "key", "key": code, "down": down})
}

/// The modifier keys that went down or up since `was` ([`MODIFIERS`]), as the client's input events; `was` is `now` after.
pub fn modifier_inputs(was: &mut [bool; 3], now: egui::Modifiers) -> Vec<serde_json::Value> {
    let held = [now.shift, now.ctrl, now.alt];
    let changed: Vec<_> = (0..3).filter(|&index| held[index] != was[index]).map(|index| serde_json::json!({"type": "key", "key": MODIFIERS[index], "down": held[index]})).collect();
    *was = held;
    changed
}

/// The modifier keys a window reports as a state rather than as keys (egui's), by the KeyCode a client reports for them:
/// the left one's (a window cannot tell the sides apart).
pub const MODIFIERS: [&str; 3] = ["LeftShift", "LeftControl", "LeftAlt"];

/// A gamepad button's KeyCode, by gilrs' name for it (`format!("{:?}", button)`); `micro`: one of a gamepad without a thumbstick, whose
/// directional buttons have KeyCodes of their own ("MicroGamepad (including TV remotes) Up directional button": ButtonUp).
pub fn gamepad_code(name: &str, micro: bool) -> Option<&'static str> {
    Some(match name {
        "DPadUp" if micro => "ButtonUp",
        "DPadDown" if micro => "ButtonDown",
        "DPadLeft" if micro => "ButtonLeft",
        "DPadRight" if micro => "ButtonRight",
        "South" => "ButtonA",
        "East" => "ButtonB",
        "West" => "ButtonX",
        "North" => "ButtonY",
        "LeftTrigger" => "ButtonL1",
        "LeftTrigger2" => "ButtonL2",
        "RightTrigger" => "ButtonR1",
        "RightTrigger2" => "ButtonR2",
        "LeftThumb" => "ButtonL3",
        "RightThumb" => "ButtonR3",
        "Start" => "ButtonStart",
        "Select" => "ButtonSelect",
        "DPadUp" => "DPadUp",
        "DPadDown" => "DPadDown",
        "DPadLeft" => "DPadLeft",
        "DPadRight" => "DPadRight",
        _ => return None,
    })
}

/// A locked mouse's motion (winit's raw device motion, which goes on while the system cursor is held still) as the client
/// takes it: a relative move, `scale` GUI pixels a unit. While UserInputService.MouseBehavior locks the mouse a client turns
/// only relative motion into InputChanged's Delta and GetMouseDelta, and an absolute move into none (engine/input's
/// `locked_motion`, measured on a 0.747 client), so a move to the held point moved by the motion turned no camera: a
/// right-drag, which Roblox's camera locks with LockCurrentPosition, never orbited it in the window.
pub fn locked_motion(delta: egui::Vec2, scale: f64) -> serde_json::Value {
    serde_json::json!({"type": "move", "dx": f64::from(delta.x) * scale, "dy": f64::from(delta.y) * scale})
}

/// The client's input for gamepad `number`'s button of KeyCode `code`
pub fn button_input(number: usize, code: &str, down: bool) -> serde_json::Value {
    serde_json::json!({"type": "key", "key": code, "down": down, "gamepad": number})
}

/// The client's input for gamepad `number`'s sticks now at `axes` (left, right), `held` before and `axes` after: one event for each that
/// moved
pub fn stick_inputs(number: usize, held: &mut [(f32, f32); 2], axes: [(f32, f32); 2]) -> Vec<serde_json::Value> {
    let moved: Vec<usize> = (0..2).filter(|&stick| axes[stick] != held[stick]).collect();
    *held = axes;
    moved.into_iter().map(|stick| serde_json::json!({"type": "stick", "x": axes[stick].0, "y": axes[stick].1, "stick": stick + 1, "gamepad": number})).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_take_roblox_key_code_names() {
        assert_eq!(gamepad_code("South", false), Some("ButtonA"));
        assert_eq!(gamepad_code("DPadUp", false), Some("DPadUp"));
        assert_eq!(gamepad_code("DPadUp", true), Some("ButtonUp"));
        assert_eq!(gamepad_code("Mode", false), None);
    }

    #[test]
    fn the_windows_keys_come_once_down_and_once_up() {
        use winit::keyboard::{KeyCode, PhysicalKey};
        let mut keys = WindowKeys::default();
        let place = PhysicalKey::Code;
        keys.key(place(KeyCode::Numpad8), true, 0, true);
        keys.key(place(KeyCode::Numpad8), true, 1, true);
        keys.key(place(KeyCode::ShiftRight), true, 2, false);
        keys.key(place(KeyCode::Numpad8), false, 2, true);
        keys.key(place(KeyCode::KeyA), false, 3, true);
        let event = |code, down, at, shown| WindowKey { code, down, at, shown };
        assert_eq!(keys.take(), [event("KeypadEight", true, 0, true), event("RightShift", true, 2, false), event("KeypadEight", false, 2, true)]);
        keys.let_go(4);
        keys.key(place(KeyCode::ShiftRight), false, 5, false);
        assert_eq!(keys.take(), [event("RightShift", false, 4, false)]);
    }
}
