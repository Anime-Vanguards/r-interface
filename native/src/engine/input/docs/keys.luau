-- Keys and gamepad buttons of `r-interface play`'s window: each case starts from the window's own event (the window library's name of a
-- key by its place, the gamepad library's name of a button) and reads the KeyCode the client gives, each description its enum item's
-- in Roblox's reference (create.roblox.com/docs/reference/engine/enums/KeyCode: "keyboard values refer to the physical position of buttons
-- on a standard QWERTY keyboard"). F7, F9 and F11 are the window's own, and have no case.
local ContextActionService = game:GetService("ContextActionService")

-- The window library's key, the KeyCode, and what its page calls the key
local KEYS = {
	{ "KeyA", "A", "The `A` key." },
	{ "KeyB", "B", "The `B` key." },
	{ "KeyC", "C", "The `C` key." },
	{ "KeyD", "D", "The `D` key." },
	{ "KeyE", "E", "The `E` key." },
	{ "KeyF", "F", "The `F` key." },
	{ "KeyG", "G", "The `G` key." },
	{ "KeyH", "H", "The `H` key." },
	{ "KeyI", "I", "The `I` key." },
	{ "KeyJ", "J", "The `J` key." },
	{ "KeyK", "K", "The `K` key." },
	{ "KeyL", "L", "The `L` key." },
	{ "KeyM", "M", "The `M` key." },
	{ "KeyN", "N", "The `N` key." },
	{ "KeyO", "O", "The `O` key." },
	{ "KeyP", "P", "The `P` key." },
	{ "KeyQ", "Q", "The `Q` key." },
	{ "KeyR", "R", "The `R` key." },
	{ "KeyS", "S", "The `S` key." },
	{ "KeyT", "T", "The `T` key." },
	{ "KeyU", "U", "The `U` key." },
	{ "KeyV", "V", "The `V` key." },
	{ "KeyW", "W", "The `W` key." },
	{ "KeyX", "X", "The `X` key." },
	{ "KeyY", "Y", "The `Y` key." },
	{ "KeyZ", "Z", "The `Z` key." },
	{ "Digit0", "Zero", "The `0` key." },
	{ "Digit1", "One", "The `1` key." },
	{ "Digit2", "Two", "The `2` key." },
	{ "Digit3", "Three", "The `3` key." },
	{ "Digit4", "Four", "The `4` key." },
	{ "Digit5", "Five", "The `5` key." },
	{ "Digit6", "Six", "The `6` key." },
	{ "Digit7", "Seven", "The `7` key." },
	{ "Digit8", "Eight", "The `8` key." },
	{ "Digit9", "Nine", "The `9` key." },
	{ "F1", "F1", "The `F1` key." },
	{ "F2", "F2", "The `F2` key." },
	{ "F3", "F3", "The `F3` key." },
	{ "F4", "F4", "The `F4` key." },
	{ "F5", "F5", "The `F5` key." },
	{ "F6", "F6", "The `F6` key." },
	{ "F8", "F8", "The `F8` key." },
	{ "F10", "F10", "The `F10` key." },
	{ "F12", "F12", "The `F12` key." },
	{ "F13", "F13", "The `F13` key. Only present on certain keyboards." },
	{ "F14", "F14", "The `F14` key. Only present on certain keyboards." },
	{ "F15", "F15", "The `F15` key. Only present on certain keyboards." },
	{ "ArrowUp", "Up", "The `↑` arrow key." },
	{ "ArrowDown", "Down", "The `↓` arrow key." },
	{ "ArrowLeft", "Left", "The `←` arrow key." },
	{ "ArrowRight", "Right", "The `→` arrow key." },
	{ "Enter", "Return", "Frequently known as Enter." },
	{ "Escape", "Escape", "The `Escape` key." },
	{ "Tab", "Tab", "The `Tab` key." },
	{ "Backspace", "Backspace", "The `Backspace` key." },
	{ "Space", "Space", "The `Space` key." },
	{ "Insert", "Insert", "The `Insert` key." },
	{ "Delete", "Delete", "The `Del` key." },
	{ "Home", "Home", "The `Home` key." },
	{ "End", "End", "The `End` key." },
	{ "PageUp", "PageUp", "The `PgUp` key." },
	{ "PageDown", "PageDown", "The `PgDown` key." },
	{ "Backquote", "Backquote", "The `` ` `` key." },
	{ "Minus", "Minus", "The `-` key." },
	{ "Semicolon", "Semicolon", "The `;` key." },
	{ "Quote", "Quote", "The `'` key." },
	{ "Comma", "Comma", "The `,` key." },
	{ "Period", "Period", "The `.` key." },
	{ "Slash", "Slash", "The `/` key." },
	{ "Equal", "Equals", "The `=` key." },
	{ "BracketLeft", "LeftBracket", "The `[` key." },
	{ "BracketRight", "RightBracket", "The `]` key." },
	{ "Backslash", "BackSlash", "The `\\` key." },
	{ "Numpad0", "KeypadZero", "The `0` key on the keypad cluster." },
	{ "Numpad1", "KeypadOne", "The `1` key on the keypad cluster." },
	{ "Numpad2", "KeypadTwo", "The `2` key on the keypad cluster." },
	{ "Numpad3", "KeypadThree", "The `3` key on the keypad cluster." },
	{ "Numpad4", "KeypadFour", "The `4` key on the keypad cluster." },
	{ "Numpad5", "KeypadFive", "The `5` key on the keypad cluster." },
	{ "Numpad6", "KeypadSix", "The `6` key on the keypad cluster." },
	{ "Numpad7", "KeypadSeven", "The `7` key on the keypad cluster." },
	{ "Numpad8", "KeypadEight", "The `8` key on the keypad cluster." },
	{ "Numpad9", "KeypadNine", "The `9` key on the keypad cluster." },
	{ "NumpadDecimal", "KeypadPeriod", "The `.` key on the keypad cluster." },
	{ "NumpadDivide", "KeypadDivide", "The `/` key on the keypad cluster." },
	{ "NumpadMultiply", "KeypadMultiply", "The `*` key on the keypad cluster." },
	{ "NumpadSubtract", "KeypadMinus", "The `-` key on the keypad cluster." },
	{ "NumpadAdd", "KeypadPlus", "The `+` key on the keypad cluster." },
	{ "NumpadEnter", "KeypadEnter", "The `Enter` key on the keypad cluster." },
	{ "NumpadEqual", "KeypadEquals", "The `=` key on the keypad cluster." },
	{ "NumLock", "NumLock", "The `Num Lock` key on the keypad cluster." },
	{ "CapsLock", "CapsLock", "The `Caps Lock` key." },
	{ "ScrollLock", "ScrollLock", "The `Scr Lock` key." },
	{ "ShiftLeft", "LeftShift", "The left side `Shift` key." },
	{ "ShiftRight", "RightShift", "The right side `Shift` key." },
	{ "ControlLeft", "LeftControl", "The left side `Ctrl` key." },
	{ "ControlRight", "RightControl", "The right side `Ctrl` key." },
	{ "AltLeft", "LeftAlt", "The left side `Alt` key." },
	{ "AltRight", "RightAlt", "The right side `Alt` key." },
	{ "SuperLeft", "LeftSuper", "The left side `Super` key. Better known as the Windows key or Cmd key." },
	{ "SuperRight", "RightSuper", "The right side `Super` key. Better known as the Windows key or Cmd key." },
	{ "ContextMenu", "Menu", "The `Menu` key." },
}

-- Sends what the window makes of an event
local function SendAll(Events, What)
	Eq(#Events, 1, `events the window makes of {What}`)
	for _, Event in Events do
		Send(Event)
	end
	Frames()
end

-- Presses and releases through `Make(down)` and checks what UserInputService and a bound action are told
local function Pressed(Make, KeyCode, Type, What)
	local Began, Ended, Acted = {}, {}, {}
	local Connections = {
		UserInputService.InputBegan:Connect(function(Input)
			table.insert(Began, { Input.KeyCode, Input.UserInputType, Input.UserInputState })
		end),
		UserInputService.InputEnded:Connect(function(Input)
			table.insert(Ended, { Input.KeyCode, Input.UserInputType, Input.UserInputState })
		end),
	}
	ContextActionService:BindAction("Probe", function(_, State, Input)
		table.insert(Acted, { State, Input.KeyCode })
		return Enum.ContextActionResult.Pass
	end, false, KeyCode)
	local Ok, Message = pcall(function()
		SendAll(Make(true), What)
		Eq(#Began, 1, "InputBegan's times")
		Eq(Began[1][1], KeyCode, "InputBegan's KeyCode")
		Eq(Began[1][2], Type, "its UserInputType")
		Eq(Began[1][3], Enum.UserInputState.Begin, "its UserInputState")
		if Type == Enum.UserInputType.Keyboard then
			Is(UserInputService:IsKeyDown(KeyCode), "IsKeyDown while it is held")
			local Held = UserInputService:GetKeysPressed()
			Eq(#Held, 1, "GetKeysPressed's count while it is held")
			Eq(Held[1].KeyCode, KeyCode, "GetKeysPressed's KeyCode")
		else
			Is(UserInputService:IsGamepadButtonDown(Type, KeyCode), "IsGamepadButtonDown while it is held")
		end
		SendAll(Make(false), What)
		Eq(#Ended, 1, "InputEnded's times")
		Eq(Ended[1][1], KeyCode, "InputEnded's KeyCode")
		Eq(Ended[1][2], Type, "its UserInputType")
		Eq(Ended[1][3], Enum.UserInputState.End, "its UserInputState")
		if Type == Enum.UserInputType.Keyboard then
			Is(not UserInputService:IsKeyDown(KeyCode), "IsKeyDown once it is up")
			Eq(#UserInputService:GetKeysPressed(), 0, "GetKeysPressed's count once it is up")
		else
			Is(not UserInputService:IsGamepadButtonDown(Type, KeyCode), "IsGamepadButtonDown once it is up")
		end
		Is(#Acted >= 2, "the bound action is called going down and coming up")
		Eq(Acted[1][1] ~= Enum.UserInputState.End and Acted[1][2], KeyCode, "the bound action's first KeyCode")
		Eq(Acted[#Acted][1], Enum.UserInputState.End, "the bound action's last state")
		Eq(Acted[#Acted][2], KeyCode, "its KeyCode")
	end)
	ContextActionService:UnbindAction("Probe")
	for _, Connection in Connections do
		Connection:Disconnect()
	end
	if not Ok then
		error(Message, 0)
	end
end

for _, Row in KEYS do
	local Key, Code, Quote = Row[1], Row[2], Row[3]
	Case(`KeyCode.{Code}`, Quote, function()
		Pressed(function(Down)
			return WindowKey(Key, Down)
		end, Enum.KeyCode[Code], Enum.UserInputType.Keyboard, Key)
	end)
end

-- Runs `Body` with gamepad `Number` connected; `Micro`: one without a thumbstick
local function WithPad(Number, Micro, Body)
	Send({ type = "gamepad", connected = true, gamepad = Number, micro = Micro })
	Frames()
	local Ok, Message = pcall(Body)
	Send({ type = "gamepad", connected = false, gamepad = Number })
	Frames()
	if not Ok then
		error(Message, 0)
	end
end

-- The gamepad library's button, the KeyCode, and what its page calls the button
local BUTTONS = {
	{ "South", "ButtonA", "Gamepad `A` button." },
	{ "East", "ButtonB", "Gamepad `B` button." },
	{ "West", "ButtonX", "Gamepad `X` button." },
	{ "North", "ButtonY", "Gamepad `Y` button." },
	{ "LeftTrigger", "ButtonL1", "Gamepad `L1` button." },
	{ "RightTrigger", "ButtonR1", "Gamepad `R1` button." },
	{ "LeftTrigger2", "ButtonL2", "Gamepad `L2` button." },
	{ "RightTrigger2", "ButtonR2", "Gamepad `R2` button." },
	{ "LeftThumb", "ButtonL3", "Gamepad `L3` button." },
	{ "RightThumb", "ButtonR3", "Gamepad `R3` button." },
	{ "Start", "ButtonStart", "Gamepad `Start` button." },
	{ "Select", "ButtonSelect", "Gamepad `Select` button." },
	{ "DPadLeft", "DPadLeft", "Left arrow on a gamepad D-pad." },
	{ "DPadRight", "DPadRight", "Right arrow on a gamepad D-pad." },
	{ "DPadUp", "DPadUp", "Up arrow on a gamepad D-pad." },
	{ "DPadDown", "DPadDown", "Down arrow on a gamepad D-pad." },
}
for _, Row in BUTTONS do
	local Button, Code, Quote = Row[1], Row[2], Row[3]
	Case(`KeyCode.{Code}`, Quote, function()
		WithPad(1, false, function()
			Pressed(function(Down)
				return WindowPad(Button, Down)
			end, Enum.KeyCode[Code], Enum.UserInputType.Gamepad1, Button)
		end)
	end)
end

-- A gamepad without a thumbstick, whose directional buttons have KeyCodes of their own
local MICRO = {
	{ "DPadUp", "ButtonUp", "MicroGamepad (including TV remotes) `Up` directional button." },
	{ "DPadDown", "ButtonDown", "MicroGamepad (including TV remotes) `Down` directional button." },
	{ "DPadLeft", "ButtonLeft", "MicroGamepad (including TV remotes) `Left` directional button." },
	{ "DPadRight", "ButtonRight", "MicroGamepad (including TV remotes) `Right` directional button." },
}
for _, Row in MICRO do
	local Button, Code, Quote = Row[1], Row[2], Row[3]
	Case(`KeyCode.{Code}`, Quote, function()
		WithPad(1, true, function()
			Pressed(function(Down)
				return WindowPad(Button, Down, 1, true)
			end, Enum.KeyCode[Code], Enum.UserInputType.Gamepad1, Button)
		end)
	end)
end

-- A stick pushed and let go: the KeyCode its InputChanged and InputEnded carry, and where it is
for Stick, Row in {
	{ "Thumbstick1", "Gamepad primary thumbstick." },
	{ "Thumbstick2", "Gamepad secondary thumbstick." },
} do
	local Code, Quote = Row[1], Row[2]
	Case(`KeyCode.{Code}`, Quote, function()
		WithPad(1, false, function()
			local Seen = {}
			local function Told(Input)
				if Input.KeyCode == Enum.KeyCode[Code] then
					table.insert(Seen, { Input.UserInputType, Input.Position })
				end
			end
			local Changed, Ended = UserInputService.InputChanged:Connect(Told), UserInputService.InputEnded:Connect(Told)
			local Ok, Message = pcall(function()
				SendAll(WindowStick(Stick, 0.5, -0.25), "a push")
				SendAll(WindowStick(Stick, 0, 0), "the stick let go")
			end)
			Changed:Disconnect()
			Ended:Disconnect()
			Is(Ok, Message)
			Eq(#Seen, 2, "events of the stick")
			Eq(Seen[1][1], Enum.UserInputType.Gamepad1, "UserInputType")
			Eq(Seen[1][2], Vector3.new(0.5, -0.25, 0), "Position while it is pushed")
			Eq(Seen[2][2], Vector3.zero, "Position at rest")
		end)
	end)
end

-- The gamepad an input comes from
local PLUGGED = {
	"Input from the 1st plugged in Gamepad.",
	"Input from the 2nd plugged in Gamepad.",
	"Input from the 3rd plugged in Gamepad.",
	"Input from the 4th plugged in Gamepad.",
	"Input from the 5th plugged in Gamepad.",
	"Input from the 6th plugged in Gamepad.",
	"Input from the 7th plugged in Gamepad.",
	"Input from the 8th plugged in Gamepad.",
}
for Number, Quote in PLUGGED do
	local Type = (Enum.UserInputType :: any)[`Gamepad{Number}`]
	Case(`UserInputType.Gamepad{Number}`, Quote, function()
		WithPad(Number, false, function()
			Pressed(function(Down)
				return WindowPad("West", Down, Number)
			end, Enum.KeyCode.ButtonX, Type, `gamepad {Number}'s X`)
			Eq(UserInputService:GetLastInputType(), Type, "GetLastInputType after it")
		end)
	end)
end
Case("UserInputType", "Input from the 1st plugged in Gamepad. Input from the 2nd plugged in Gamepad", function()
	WithPad(1, false, function()
		WithPad(2, false, function()
			SendAll(WindowPad("West", true, 1), "gamepad 1's X")
			SendAll(WindowPad("West", true, 2), "gamepad 2's X")
			SendAll(WindowPad("West", false, 1), "gamepad 1's X let go")
			local One = UserInputService:IsGamepadButtonDown(Enum.UserInputType.Gamepad1, Enum.KeyCode.ButtonX)
			local Two = UserInputService:IsGamepadButtonDown(Enum.UserInputType.Gamepad2, Enum.KeyCode.ButtonX)
			SendAll(WindowPad("West", false, 2), "gamepad 2's X let go")
			Eq(One, false, "gamepad 1's X, let go")
			Eq(Two, true, "gamepad 2's X, still held")
		end)
	end)
end)
