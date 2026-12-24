-- Keys sent through UserInputService:CreateVirtualInput():SendKey: function keys, keys no window reports, and gamepad buttons
-- delivered as keyboard input with no gamepad connected. Each case compares
-- what UserInputService and ContextActionService report with what an unmodified Studio 0.751.630.7511057 play test printed for the same key
-- sent the same way (recording parity/virtual_input_keys/2026-12-17-170653-5f63cd: every KeyCode pressed and released in value order, two
-- repeats, identical). Its lines leave out Input.Position, which follows wherever the mouse was. The table quotes the enum items in
-- Roblox's reference (create.roblox.com/docs/reference/engine/enums/KeyCode).
local UIS = game:GetService("UserInputService")
local CAS = game:GetService("ContextActionService")

-- The KeyCode, what its page says of it, the lines the play test printed for it, and whether Roblox's player scripts, which ran in the
-- play test, take the key first: only ButtonR3, the camera's, whose lines need them to run here too
local KEYS = {
	{ "None", "", { "Began Keyboard None Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=None", "Ended Keyboard None End delta=0, 0, 0 processed=false" } },
	{ "Clear", "Only present on certain keyboards.", { "Action Begin Clear", "Began Keyboard Clear Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Clear", "Action End Clear", "Ended Keyboard Clear End delta=0, 0, 0 processed=false" } },
	{ "Pause", "Only present on certain keyboards.", { "Action Begin Pause", "Began Keyboard Pause Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Pause", "Action End Pause", "Ended Keyboard Pause End delta=0, 0, 0 processed=false" } },
	{ "QuotedDouble", "The `\"` key.", { "Action Begin QuotedDouble", "Began Keyboard QuotedDouble Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=QuotedDouble", "Action End QuotedDouble", "Ended Keyboard QuotedDouble End delta=0, 0, 0 processed=false" } },
	{ "Hash", "The `#` key.", { "Action Begin Hash", "Began Keyboard Hash Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Hash", "Action End Hash", "Ended Keyboard Hash End delta=0, 0, 0 processed=false" } },
	{ "Dollar", "The `$` key.", { "Action Begin Dollar", "Began Keyboard Dollar Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Dollar", "Action End Dollar", "Ended Keyboard Dollar End delta=0, 0, 0 processed=false" } },
	{ "Percent", "The `%` key.", { "Action Begin Percent", "Began Keyboard Percent Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Percent", "Action End Percent", "Ended Keyboard Percent End delta=0, 0, 0 processed=false" } },
	{ "Ampersand", "The `&` key.", { "Action Begin Ampersand", "Began Keyboard Ampersand Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Ampersand", "Action End Ampersand", "Ended Keyboard Ampersand End delta=0, 0, 0 processed=false" } },
	{ "LeftParenthesis", "The `(` key.", { "Action Begin LeftParenthesis", "Began Keyboard LeftParenthesis Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=LeftParenthesis", "Action End LeftParenthesis", "Ended Keyboard LeftParenthesis End delta=0, 0, 0 processed=false" } },
	{ "RightParenthesis", "The `)` key.", { "Action Begin RightParenthesis", "Began Keyboard RightParenthesis Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=RightParenthesis", "Action End RightParenthesis", "Ended Keyboard RightParenthesis End delta=0, 0, 0 processed=false" } },
	{ "Asterisk", "The `*` key.", { "Action Begin Asterisk", "Began Keyboard Asterisk Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Asterisk", "Action End Asterisk", "Ended Keyboard Asterisk End delta=0, 0, 0 processed=false" } },
	{ "Plus", "The `+` key.", { "Action Begin Plus", "Began Keyboard Plus Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Plus", "Action End Plus", "Ended Keyboard Plus End delta=0, 0, 0 processed=false" } },
	{ "Colon", "The `:` key.", { "Action Begin Colon", "Began Keyboard Colon Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Colon", "Action End Colon", "Ended Keyboard Colon End delta=0, 0, 0 processed=false" } },
	{ "LessThan", "The `<` key.", { "Action Begin LessThan", "Began Keyboard LessThan Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=LessThan", "Action End LessThan", "Ended Keyboard LessThan End delta=0, 0, 0 processed=false" } },
	{ "GreaterThan", "The `>` key.", { "Action Begin GreaterThan", "Began Keyboard GreaterThan Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=GreaterThan", "Action End GreaterThan", "Ended Keyboard GreaterThan End delta=0, 0, 0 processed=false" } },
	{ "Question", "The `?` key.", { "Action Begin Question", "Began Keyboard Question Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Question", "Action End Question", "Ended Keyboard Question End delta=0, 0, 0 processed=false" } },
	{ "At", "The `@` key.", { "Action Begin At", "Began Keyboard At Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=At", "Action End At", "Ended Keyboard At End delta=0, 0, 0 processed=false" } },
	{ "Caret", "The `^` key.", { "Action Begin Caret", "Began Keyboard Caret Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Caret", "Action End Caret", "Ended Keyboard Caret End delta=0, 0, 0 processed=false" } },
	{ "Underscore", "The `_` key.", { "Action Begin Underscore", "Began Keyboard Underscore Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Underscore", "Action End Underscore", "Ended Keyboard Underscore End delta=0, 0, 0 processed=false" } },
	{ "LeftCurly", "The `{` key.", { "Action Begin LeftCurly", "Began Keyboard LeftCurly Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=LeftCurly", "Action End LeftCurly", "Ended Keyboard LeftCurly End delta=0, 0, 0 processed=false" } },
	{ "Pipe", "The `|` key.", { "Action Begin Pipe", "Began Keyboard Pipe Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Pipe", "Action End Pipe", "Ended Keyboard Pipe End delta=0, 0, 0 processed=false" } },
	{ "RightCurly", "The `}` key.", { "Action Begin RightCurly", "Began Keyboard RightCurly Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=RightCurly", "Action End RightCurly", "Ended Keyboard RightCurly End delta=0, 0, 0 processed=false" } },
	{ "Tilde", "The `~` key.", { "Action Begin Tilde", "Began Keyboard Tilde Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Tilde", "Action End Tilde", "Ended Keyboard Tilde End delta=0, 0, 0 processed=false" } },
	{ "F11", "The `F11` key.", { "Action Begin F11", "Began Keyboard F11 Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=F11", "Action End F11", "Ended Keyboard F11 End delta=0, 0, 0 processed=false" } },
	{ "RightMeta", "The right side `Meta` key.", { "Action Begin RightMeta", "Began Keyboard RightMeta Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=RightMeta", "Action End RightMeta", "Ended Keyboard RightMeta End delta=0, 0, 0 processed=false" } },
	{ "LeftMeta", "The left side `Meta` key.", { "Action Begin LeftMeta", "Began Keyboard LeftMeta Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=LeftMeta", "Action End LeftMeta", "Ended Keyboard LeftMeta End delta=0, 0, 0 processed=false" } },
	{ "Mode", "Only present on certain keyboards.", { "Action Begin Mode", "Began Keyboard Mode Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Mode", "Action End Mode", "Ended Keyboard Mode End delta=0, 0, 0 processed=false" } },
	{ "Compose", "Only present on certain keyboards.", { "Action Begin Compose", "Began Keyboard Compose Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Compose", "Action End Compose", "Ended Keyboard Compose End delta=0, 0, 0 processed=false" } },
	{ "Help", "Only present on certain keyboards.", { "Action Begin Help", "Began Keyboard Help Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Help", "Action End Help", "Ended Keyboard Help End delta=0, 0, 0 processed=false" } },
	{ "Print", "Only present on certain keyboards.", { "Action Begin Print", "Began Keyboard Print Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Print", "Action End Print", "Ended Keyboard Print End delta=0, 0, 0 processed=false" } },
	{ "SysReq", "Only present on certain keyboards.", { "Action Begin SysReq", "Began Keyboard SysReq Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=SysReq", "Action End SysReq", "Ended Keyboard SysReq End delta=0, 0, 0 processed=false" } },
	{ "Break", "Only present on certain keyboards.", { "Action Begin Break", "Began Keyboard Break Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Break", "Action End Break", "Ended Keyboard Break End delta=0, 0, 0 processed=false" } },
	{ "Power", "Only present on certain keyboards.", { "Action Begin Power", "Began Keyboard Power Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Power", "Action End Power", "Ended Keyboard Power End delta=0, 0, 0 processed=false" } },
	{ "Euro", "The `€` key. Only present on certain keyboards.", { "Action Begin Euro", "Began Keyboard Euro Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Euro", "Action End Euro", "Ended Keyboard Euro End delta=0, 0, 0 processed=false" } },
	{ "Undo", "Only present on certain keyboards.", { "Action Begin Undo", "Began Keyboard Undo Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Undo", "Action End Undo", "Ended Keyboard Undo End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick1Up", "Up vector on the gamepad primary thumbstick. Primarily used in the Input Action System.", { "Action Begin Thumbstick1Up", "Began Keyboard Thumbstick1Up Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick1Up", "Action End Thumbstick1Up", "Ended Keyboard Thumbstick1Up End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick1Down", "Down vector on the gamepad primary thumbstick. Primarily used in the Input Action System.", { "Action Begin Thumbstick1Down", "Began Keyboard Thumbstick1Down Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick1Down", "Action End Thumbstick1Down", "Ended Keyboard Thumbstick1Down End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick1Left", "Left vector on the gamepad primary thumbstick. Primarily used in the Input Action System.", { "Action Begin Thumbstick1Left", "Began Keyboard Thumbstick1Left Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick1Left", "Action End Thumbstick1Left", "Ended Keyboard Thumbstick1Left End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick1Right", "Right vector on the gamepad primary thumbstick. Primarily used in the Input Action System.", { "Action Begin Thumbstick1Right", "Began Keyboard Thumbstick1Right Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick1Right", "Action End Thumbstick1Right", "Ended Keyboard Thumbstick1Right End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick2Up", "Up vector on the gamepad secondary thumbstick. Primarily used in the Input Action System.", { "Action Begin Thumbstick2Up", "Began Keyboard Thumbstick2Up Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick2Up", "Action End Thumbstick2Up", "Ended Keyboard Thumbstick2Up End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick2Down", "Down vector on the gamepad secondary thumbstick. Primarily used in the Input Action System.", { "Action Begin Thumbstick2Down", "Began Keyboard Thumbstick2Down Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick2Down", "Action End Thumbstick2Down", "Ended Keyboard Thumbstick2Down End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick2Left", "Left vector on the gamepad secondary thumbstick. Primarily used in the Input Action System.", { "Action Begin Thumbstick2Left", "Began Keyboard Thumbstick2Left Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick2Left", "Action End Thumbstick2Left", "Ended Keyboard Thumbstick2Left End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick2Right", "Right vector on the gamepad secondary thumbstick. Primarily used in the Input Action System.", { "Action Begin Thumbstick2Right", "Began Keyboard Thumbstick2Right Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick2Right", "Action End Thumbstick2Right", "Ended Keyboard Thumbstick2Right End delta=0, 0, 0 processed=false" } },
	{ "TrackpadPan", "The pan delta (change) from a trackpad two-finger pan gesture. Primarily used in the Input Action System, returning a velocity in pixels per second under a Direction2D action type.", { "Action Begin TrackpadPan", "Began Keyboard TrackpadPan Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=TrackpadPan", "Action End TrackpadPan", "Ended Keyboard TrackpadPan End delta=0, 0, 0 processed=false" } },
	{ "TrackpadPinch", "The scale delta (change) from a trackpad two-finger pinch gesture. Primarily used in the Input Action System, returning a velocity in scroll units per second (where one scroll unit is approximately equivalent to a standard mouse wheel notch) under a Direction1D action type.", { "Action Begin TrackpadPinch", "Began Keyboard TrackpadPinch Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=TrackpadPinch", "Action End TrackpadPinch", "Ended Keyboard TrackpadPinch End delta=0, 0, 0 processed=false" } },
	{ "MouseDelta", "The movement delta (change) of the mouse cursor. Primarily used in the Input Action System, returning a velocity in pixels per second under a Direction2D action type.", { "Action Begin MouseDelta", "Began Keyboard MouseDelta Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=MouseDelta", "Action End MouseDelta", "Ended Keyboard MouseDelta End delta=0, 0, 0 processed=false" } },
	{ "TouchDelta", "The movement delta (change) of a touch input. Primarily used in the Input Action System, returning a velocity in pixels per second under a Direction2D action type.", { "Action Begin TouchDelta", "Began Keyboard TouchDelta Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=TouchDelta", "Action End TouchDelta", "Ended Keyboard TouchDelta End delta=0, 0, 0 processed=false" } },
	{ "TouchPinch", "The scale delta (change) from a touch two-finger pinch gesture. Primarily used in the Input Action System, returning a velocity in pixels per second under a Direction1D action type.", { "Action Begin TouchPinch", "Began Keyboard TouchPinch Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=TouchPinch", "Action End TouchPinch", "Ended Keyboard TouchPinch End delta=0, 0, 0 processed=false" } },
	{ "ButtonCenter", "TV remote `Center` button.", { "Action Begin ButtonCenter", "Began Keyboard ButtonCenter Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonCenter", "Action End ButtonCenter", "Ended Keyboard ButtonCenter End delta=0, 0, 0 processed=false" } },
	{ "ButtonBack", "TV remote `Back` button.", { "Action Begin ButtonBack", "Began Keyboard ButtonBack Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonBack", "Action End ButtonBack", "Ended Keyboard ButtonBack End delta=0, 0, 0 processed=false" } },
	{ "ButtonA", "Gamepad `A` button.", { "Action Begin ButtonA", "Began Keyboard ButtonA Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonA", "Action End ButtonA", "Ended Keyboard ButtonA End delta=0, 0, 0 processed=false" } },
	{ "ButtonX", "Gamepad `X` button.", { "Action Begin ButtonX", "Began Keyboard ButtonX Begin delta=0, 0, 0 processed=true", "IsKeyDown true pressed=ButtonX", "Action End ButtonX", "Ended Keyboard ButtonX End delta=0, 0, 0 processed=true" } },
	{ "ButtonY", "Gamepad `Y` button.", { "Action Begin ButtonY", "Began Keyboard ButtonY Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonY", "Action End ButtonY", "Ended Keyboard ButtonY End delta=0, 0, 0 processed=false" } },
	{ "ButtonL1", "Gamepad `L1` button.", { "Action Begin ButtonL1", "Began Keyboard ButtonL1 Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonL1", "Action End ButtonL1", "Ended Keyboard ButtonL1 End delta=0, 0, 0 processed=false" } },
	{ "ButtonL2", "Gamepad `L2` button.", { "Action Begin ButtonL2", "Began Keyboard ButtonL2 Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonL2", "Action End ButtonL2", "Ended Keyboard ButtonL2 End delta=0, 0, 0 processed=false" } },
	{ "ButtonL3", "Gamepad `L3` button.", { "Action Begin ButtonL3", "Began Keyboard ButtonL3 Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonL3", "Action End ButtonL3", "Ended Keyboard ButtonL3 End delta=0, 0, 0 processed=false" } },
	{ "ButtonR1", "Gamepad `R1` button.", { "Action Begin ButtonR1", "Began Keyboard ButtonR1 Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonR1", "Action End ButtonR1", "Ended Keyboard ButtonR1 End delta=0, 0, 0 processed=false" } },
	{ "ButtonR2", "Gamepad `R2` button.", { "Action Begin ButtonR2", "Began Keyboard ButtonR2 Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonR2", "Action End ButtonR2", "Ended Keyboard ButtonR2 End delta=0, 0, 0 processed=false" } },
	{ "ButtonR3", "Gamepad `R3` button.", { "Action Begin ButtonR3", "Began Keyboard ButtonR3 Begin delta=0, 0, 0 processed=true", "Changed MouseMovement None Change delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonR3", "Action End ButtonR3", "Ended Keyboard ButtonR3 End delta=0, 0, 0 processed=true" }, true },
	{ "ButtonSelect", "Gamepad `Select` button.", { "Action Begin ButtonSelect", "Began Keyboard ButtonSelect Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonSelect", "Action End ButtonSelect", "Ended Keyboard ButtonSelect End delta=0, 0, 0 processed=false" } },
	{ "DPadDown", "Down arrow on a gamepad D-pad.", { "Action Begin DPadDown", "Began Keyboard DPadDown Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=DPadDown", "Action End DPadDown", "Ended Keyboard DPadDown End delta=0, 0, 0 processed=false" } },
	{ "DPadLeft", "Left arrow on a gamepad D-pad.", { "Action Begin DPadLeft", "Began Keyboard DPadLeft Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=DPadLeft", "Action End DPadLeft", "Ended Keyboard DPadLeft End delta=0, 0, 0 processed=false" } },
	{ "DPadRight", "Right arrow on a gamepad D-pad.", { "Action Begin DPadRight", "Began Keyboard DPadRight Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=DPadRight", "Action End DPadRight", "Ended Keyboard DPadRight End delta=0, 0, 0 processed=false" } },
	{ "Thumbstick2", "Gamepad secondary thumbstick.", { "Action Begin Thumbstick2", "Began Keyboard Thumbstick2 Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=Thumbstick2", "Action End Thumbstick2", "Ended Keyboard Thumbstick2 End delta=0, 0, 0 processed=false" } },
	{ "ButtonUp", "MicroGamepad (including TV remotes) `Up` directional button.", { "Action Begin ButtonUp", "Began Keyboard ButtonUp Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonUp", "Action End ButtonUp", "Ended Keyboard ButtonUp End delta=0, 0, 0 processed=false" } },
	{ "ButtonDown", "MicroGamepad (including TV remotes) `Down` directional button.", { "Action Begin ButtonDown", "Began Keyboard ButtonDown Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonDown", "Action End ButtonDown", "Ended Keyboard ButtonDown End delta=0, 0, 0 processed=false" } },
	{ "ButtonLeft", "MicroGamepad (including TV remotes) `Left` directional button.", { "Action Begin ButtonLeft", "Began Keyboard ButtonLeft Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonLeft", "Action End ButtonLeft", "Ended Keyboard ButtonLeft End delta=0, 0, 0 processed=false" } },
	{ "ButtonRight", "MicroGamepad (including TV remotes) `Right` directional button.", { "Action Begin ButtonRight", "Began Keyboard ButtonRight Begin delta=0, 0, 0 processed=false", "IsKeyDown true pressed=ButtonRight", "Action End ButtonRight", "Ended Keyboard ButtonRight End delta=0, 0, 0 processed=false" } },
}

-- What the recording's play test did for each key, printing the same lines
local function Sent(Virtual, Code)
	local Log = {}
	local function Show(Name)
		return UIS[Name]:Connect(function(Input, Processed)
			table.insert(Log, `{string.gsub(Name, "^Input", "")} {Input.UserInputType.Name} {Input.KeyCode.Name} {Input.UserInputState.Name} delta={Input.Delta} processed={Processed}`)
		end)
	end
	local Connections = { Show("InputBegan"), Show("InputChanged"), Show("InputEnded") }
	local Bound = pcall(function()
		CAS:BindAction("Probe", function(_, State, Input)
			table.insert(Log, `Action {State.Name} {Input.KeyCode.Name}`)
			return Enum.ContextActionResult.Pass
		end, false, Code)
	end)
	local Ok, Message = pcall(function()
		-- Call directly so an error carries no caller's file and line.
		local Down, Why = pcall(Virtual.SendKey, Virtual, true, Code, false)
		Frames(2)
		if Down then
			local Held = {}
			for _, Input in UIS:GetKeysPressed() do
				table.insert(Held, Input.KeyCode.Name)
			end
			table.sort(Held)
			table.insert(Log, `IsKeyDown {UIS:IsKeyDown(Code)} pressed={table.concat(Held, ",")}`)
			local Up, WhyUp = pcall(function()
				Virtual:SendKey(false, Code, false)
			end)
			if not Up then
				table.insert(Log, `up error {WhyUp}`)
			end
		else
			table.insert(Log, `down error {Why}`)
		end
		Frames(2)
	end)
	-- (as the play test did: its lines are read before the action is unbound)
	local Seen = table.clone(Log)
	if Bound then
		CAS:UnbindAction("Probe")
	end
	for _, Connection in Connections do
		Connection:Disconnect()
	end
	if not Ok then
		error(Message, 0)
	end
	return Seen, Bound
end

local function KeyCase(Row, Options)
	local Code, Quote, Expected = Enum.KeyCode[Row[1]], Row[2], Row[3]
	Case(`KeyCode.{Row[1]}`, Quote, function()
		Eq(table.concat(Sent(UIS:CreateVirtualInput(), Code), "; "), table.concat(Expected, "; "), "what UserInputService and ContextActionService report")
		-- The probe logged held keys during the press. Check both device lists after release too.
		Eq(#UIS:GetKeysPressed(), 0, "held keys after release")
		Eq(#UIS:GetConnectedGamepads(), 0, "no gamepad connected by SendKey")
	end, Options)
end
for _, Row in KEYS do
	if not Row[4] then
		KeyCase(Row, nil)
	end
end

-- VirtualInput:SendKey (create.roblox.com/docs/reference/engine/classes/VirtualInput#SendKey).
-- Both takes above, lines 524-540: the action binds even for F7 and F9, but neither the action nor an input event
-- reaches the script. Check the neighbours on the same VirtualInput so a dead keyboard cannot pass.
Case("VirtualInput:SendKey", "It also throws if the requested key is permanently bound to a Roblox core action", function()
	local Virtual = UIS:CreateVirtualInput()
	local function Check(Code, Expected)
		local Seen, Bound = Sent(Virtual, Code)
		Is(Bound, `BindAction for {Code.Name}`)
		Eq(table.concat(Seen, "; "), Expected, Code.Name)
		Eq(UIS:IsKeyDown(Code), false, `IsKeyDown after {Code.Name}`)
		Eq(UIS:GetLastInputType(), Enum.UserInputType.Keyboard, `last input after {Code.Name}`)
		Eq(#UIS:GetKeysPressed(), 0, `held keys after {Code.Name}`)
	end
	local function Delivered(Code)
		local Name = Code.Name
		Check(Code, table.concat({
			`Action Begin {Name}`,
			`Began Keyboard {Name} Begin delta=0, 0, 0 processed=false`,
			`IsKeyDown true pressed={Name}`,
			`Action End {Name}`,
			`Ended Keyboard {Name} End delta=0, 0, 0 processed=false`,
		}, "; "))
	end
	local Reserved = "down error VirtualInput::SendKey: key is permanently bound to a CoreGUI core action. VirtualInput cannot process this key."
	Delivered(Enum.KeyCode.F6)
	Check(Enum.KeyCode.F7, Reserved)
	Delivered(Enum.KeyCode.F8)
	Check(Enum.KeyCode.F9, Reserved)
	Delivered(Enum.KeyCode.F10)
end, { covers = { "KeyCode.F7", "KeyCode.F9" } })

-- Last, as the player scripts stay once they run: they come from the machine's Studio install, as in modes.luau
Install(PlayerScripts())
Frames(30)
for _, Row in KEYS do
	if Row[4] then
		KeyCase(Row, { install = true })
	end
end
