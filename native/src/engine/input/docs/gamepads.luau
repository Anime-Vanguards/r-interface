-- Gamepads that connect and disconnect, PreferredInput, the window's focus, and the InputActions a gamepad or a pointer drives, as
-- Roblox's API reference (create.roblox.com/docs/reference/engine/classes/UserInputService, /InputBinding, /InputAction) and its
-- Input Action System guide (create.roblox.com/docs/input/input-action-system) state them: a case per rule, the docs' sentence as
-- its quote. Each case that connects a gamepad disconnects it.
local UIS = UserInputService :: any
local PAD = Enum.UserInputType.Gamepad1

local function Connect(On, Number)
	Send({ type = "gamepad", connected = On, gamepad = Number or 1 })
	Frames()
end

local function WithPad(Body)
	Connect(true)
	local Ok, Message = pcall(Body)
	Connect(false)
	if not Ok then
		error(Message, 0)
	end
end

local function Stick(X, Y, Which)
	Send({ type = "stick", x = X, y = Y, stick = Which or 1 })
	Frames()
end

-- An InputAction in an InputContext of its own, with a binding of `Props`
local function Action(Type, Props)
	local Context = New("InputContext", {}, PlayerGui)
	local Act = New("InputAction", { Type = (Enum :: any).InputActionType[Type] }, Context) :: any
	local Binding = New("InputBinding", Props, Act) :: any
	Frames()
	return Act, Binding, Context
end

Case("UserInputService.GamepadConnected", "This event fires when a gamepad is connected to the client. ... gamepadNum: The Enum.UserInputType of the connected gamepad", function()
	local Got = {}
	local C = UIS.GamepadConnected:Connect(function(Which)
		table.insert(Got, Which)
	end)
	WithPad(function() end)
	C:Disconnect()
	Eq(#Got, 1, "GamepadConnected count")
	Eq(Got[1], PAD, "gamepadNum")
end)
Case("UserInputService.GamepadDisconnected", "This event fires when a gamepad is disconnected from the client. ... gamepadNum: The Enum.UserInputType of the disconnected gamepad", function()
	local Got = {}
	local C = UIS.GamepadDisconnected:Connect(function(Which)
		table.insert(Got, Which)
	end)
	WithPad(function()
		Eq(#Got, 0, "GamepadDisconnected while the gamepad is connected")
	end)
	C:Disconnect()
	Eq(#Got, 1, "GamepadDisconnected count")
	Eq(Got[1], PAD, "gamepadNum")
end)
Case("UserInputService:GetConnectedGamepads", "This method returns an array of Enum.UserInputType gamepads currently connected. If no gamepads are connected, the array will be empty", function()
	Connect(true, 2)
	WithPad(function()
		local Two = UIS:GetConnectedGamepads()
		Eq(#Two, 2, "with two gamepads")
		Is(table.find(Two, PAD) and table.find(Two, Enum.UserInputType.Gamepad2), "Gamepad1 and Gamepad2 are listed")
	end)
	local One = UIS:GetConnectedGamepads()
	Connect(false, 2)
	Eq(#One, 1, "after the first disconnects")
	Eq(One[1], Enum.UserInputType.Gamepad2, "the one left")
	Eq(#UIS:GetConnectedGamepads(), 0, "with none")
end)
Case("UserInputService:GetGamepadConnected", "This method returns whether a gamepad with the given Enum.UserInputType is connected", function()
	WithPad(function()
		Eq(UIS:GetGamepadConnected(PAD), true, "Gamepad1")
		Eq(UIS:GetGamepadConnected(Enum.UserInputType.Gamepad2), false, "Gamepad2")
	end)
	Eq(UIS:GetGamepadConnected(PAD), false, "once disconnected")
end)
Case("UserInputService.GamepadEnabled", "This property describes whether the user's device has an available gamepad", function()
	WithPad(function()
		Eq(UIS.GamepadEnabled, true, "with a gamepad")
	end)
	Eq(UIS.GamepadEnabled, false, "once disconnected")
end)
Case("UserInputService:GetSupportedGamepadKeyCodes", "This method returns an array of KeyCodes that the gamepad associated with the given Enum.UserInputType supports. If called on a non-connected gamepad, returns an empty array", function()
	WithPad(function()
		local Keys = UIS:GetSupportedGamepadKeyCodes(PAD)
		for _, Name in { "ButtonA", "ButtonB", "ButtonX", "ButtonY", "ButtonL1", "ButtonR1", "ButtonL2", "ButtonR2", "DPadUp", "DPadLeft", "Thumbstick1", "Thumbstick2" } do
			Is(table.find(Keys, Enum.KeyCode[Name]), Name .. " is supported")
		end
		Eq(table.find(Keys, Enum.KeyCode.Q), nil, "a keyboard's key")
		Eq(#UIS:GetSupportedGamepadKeyCodes(Enum.UserInputType.Gamepad2), 0, "a gamepad that is not connected")
	end)
	Eq(#UIS:GetSupportedGamepadKeyCodes(PAD), 0, "once disconnected")
end)
Case("UserInputService:GamepadSupports", "This method returns whether the given Enum.UserInputType gamepad supports a button corresponding with the given Enum.KeyCode", function()
	WithPad(function()
		Eq(UIS:GamepadSupports(PAD, Enum.KeyCode.ButtonA), true, "ButtonA")
		Eq(UIS:GamepadSupports(PAD, Enum.KeyCode.Q), false, "Q")
	end)
end)
Case("UserInputService:GetGamepadState", "This method returns an array of InputObjects for all available inputs on the given Enum.UserInputType gamepad, representing each input's last input state", function()
	WithPad(function()
		local function Of(Key)
			for _, Object in UIS:GetGamepadState(PAD) do
				if Object.KeyCode == Key then
					return Object
				end
			end
			return error("no InputObject for " .. Key.Name)
		end
		Eq(#UIS:GetGamepadState(PAD), #UIS:GetSupportedGamepadKeyCodes(PAD), "one InputObject for each supported KeyCode")
		Send({ type = "key", key = "ButtonX", down = true })
		Stick(0.5, -0.25, 2)
		local Button, Thumb = Of(Enum.KeyCode.ButtonX), Of(Enum.KeyCode.Thumbstick2)
		Eq(Button.UserInputState, Enum.UserInputState.Begin, "ButtonX held")
		Eq(Button.UserInputType, PAD, "its UserInputType")
		Near(Thumb.Position.X, 0.5, "Thumbstick2's X")
		Near(Thumb.Position.Y, -0.25, "Thumbstick2's Y")
		Send({ type = "key", key = "ButtonX", down = false })
		Stick(0, 0, 2)
		Eq(Of(Enum.KeyCode.ButtonX).UserInputState, Enum.UserInputState.End, "ButtonX let go")
		Near(Of(Enum.KeyCode.Thumbstick2).Position.X, 0, "Thumbstick2 at rest")
	end)
	-- (a gamepad that is not connected still lists its inputs, ended and at 0, as a desktop client with no gamepad gave them)
	local None = UIS:GetGamepadState(Enum.UserInputType.Gamepad3)
	Eq(#None, 24, "inputs of a gamepad that is not connected")
	for _, Object in None do
		Eq(Object.UserInputType, Enum.UserInputType.Gamepad3, Object.KeyCode.Name .. "'s UserInputType")
		Eq(Object.UserInputState, Enum.UserInputState.End, Object.KeyCode.Name .. "'s state")
		Eq(Object.Position, Vector3.zero, Object.KeyCode.Name .. "'s Position")
	end
end)
Case("UserInputService.PreferredInput", "The value of PreferredInput changes based on built-in device inputs and the player's most recent interaction with a connected gamepad or keyboard/mouse", function()
	local Changes = {}
	local C = UIS:GetPropertyChangedSignal("PreferredInput"):Connect(function()
		table.insert(Changes, UIS.PreferredInput.Name)
	end)
	WithPad(function()
		Press("ButtonX")
		Eq(UIS.PreferredInput, Enum.PreferredInput.Gamepad, "after a gamepad's button")
		Move(200, 200)
		Eq(UIS.PreferredInput, Enum.PreferredInput.KeyboardAndMouse, "after the mouse moved")
		Stick(1, 0)
		Stick(0, 0)
		Eq(UIS.PreferredInput, Enum.PreferredInput.Gamepad, "after a thumbstick")
		Press("Q")
		Eq(UIS.PreferredInput, Enum.PreferredInput.KeyboardAndMouse, "after a key")
	end)
	C:Disconnect()
	Eq(table.concat(Changes, " "), "Gamepad KeyboardAndMouse Gamepad KeyboardAndMouse", "its changes")
end, { covers = { "Enum.PreferredInput.KeyboardAndMouse" } })
Case("UserInputService.WindowFocusReleased", "This event fires when the window of the Roblox client loses focus ... Can be used alongside UserInputService.WindowFocused to track when the client gains focus on a user's screen", function()
	local Seen = {}
	local Lost, Gained = UIS.WindowFocusReleased:Connect(function()
		table.insert(Seen, "lost")
	end), UIS.WindowFocused:Connect(function()
		table.insert(Seen, "gained")
	end)
	Send({ type = "focus", focused = false })
	Frames()
	Eq(table.concat(Seen, " "), "lost", "after the window lost the focus")
	Send({ type = "focus", focused = true })
	Frames()
	Lost:Disconnect()
	Gained:Disconnect()
	Eq(table.concat(Seen, " "), "lost gained", "after it came back")
end, { covers = { "UserInputService.WindowFocused" } })

Case("InputBinding.KeyCode", "Variable input amounts from 2D analog inputs like gamepad thumbsticks (Thumbstick1/Thumbstick2) through the binding's KeyCode property. StateChanged event: Vector2 between (-1, -1) and (1, 1)", function()
	WithPad(function()
		local Act, _, Context = Action("Direction2D", { KeyCode = Enum.KeyCode.Thumbstick2 })
		local Seen = {}
		Act.StateChanged:Connect(function(State)
			table.insert(Seen, State)
		end)
		Stick(0.5, -1, 2)
		local Held = Act:GetState()
		Stick(0, 0, 2)
		local Rest = Act:GetState()
		Context:Destroy()
		Near(Held, Vector2.new(0.5, -1), "the state while the stick is pushed")
		Near(Rest, Vector2.zero, "the state at rest")
		Eq(#Seen, 2, "StateChanged count")
	end)
end, { covers = { "InputAction.StateChanged" } })
Case("InputAction.PreferredBinding", "A read-only reference to the InputBinding child that matches the player's current input device using UserInputService.PreferredInput", function()
	local Act, Keyboard, Context = Action("Bool", { KeyCode = Enum.KeyCode.E })
	local Pad = New("InputBinding", { KeyCode = Enum.KeyCode.ButtonA }, Act)
	Move(200, 210)
	local Before = Act.PreferredBinding
	Connect(true)
	local With = Act.PreferredBinding
	Connect(false)
	local After = Act.PreferredBinding
	Context:Destroy()
	Eq(Before, Keyboard, "with the keyboard and mouse")
	Eq(With, Pad, "with a gamepad")
	Eq(After, Keyboard, "once the gamepad is gone")
end)

Case("HapticService:SetMotor", "Sets the vibration intensity of the specified inputType and vibrationMotor", function()
	local Haptics, Large = game:GetService("HapticService"), Enum.VibrationMotor.Large
	WithPad(function()
		Haptics:SetMotor(PAD, Large, 0.5)
		Eq(Haptics:GetMotor(PAD, Large), 0.5, "the Large motor")
		Eq(Haptics:GetMotor(PAD, Enum.VibrationMotor.Small), nil, "the Small motor, which nothing set")
		Haptics:SetMotor(PAD, Large, 0)
		Eq(Haptics:GetMotor(PAD, Large), 0, "the Large motor, set back")
	end)
end, { covers = { "HapticService:GetMotor" } })
