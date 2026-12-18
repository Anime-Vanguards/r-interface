-- UserInputService, ContextActionService and InputObject in a desktop client, as Roblox's API reference states them
-- (create.roblox.com/docs/reference/engine/classes/<Class>, enums/<Enum>). The keyboard and mouse come through the test
-- hook (Send); no gamepad is connected until a case says so.
local CAS = game:GetService("ContextActionService")
local UIS = UserInputService

local function Hold(Key)
	Send({ type = "key", key = Key, down = true })
	Frames()
end

local function Release(Key)
	Send({ type = "key", key = Key, down = false })
	Frames()
end

-- Binds an action that logs (state, keycode) and returns `Result`
local function Bind(Name, Log_, Result, ...)
	CAS:BindAction(Name, function(_, State, Input)
		table.insert(Log_, { Name, State, Input.KeyCode })
		return Result
	end, false, ...)
end

-- Runs Body and unbinds every action after, whatever happens
local function WithActions(Body)
	local Ok, Message = pcall(Body)
	CAS:UnbindAllActions()
	if not Ok then
		error(Message, 0)
	end
end

-- No gamepad yet: these come first
Case("UserInputService:GetConnectedGamepads", "If no gamepads are connected, the array will be empty", function()
	Eq(#UIS:GetConnectedGamepads(), 0)
end)

Case("UserInputService:GetSupportedGamepadKeyCodes", "If called on a non-connected gamepad, returns an empty array", function()
	Eq(#UIS:GetSupportedGamepadKeyCodes(Enum.UserInputType.Gamepad1), 0)
end)

Case("UserInputService:GetGamepadConnected", "returns whether a gamepad with the given UserInputType is connected", function()
	Eq(UIS:GetGamepadConnected(Enum.UserInputType.Gamepad1), false)
end)

Case("UserInputService.OnScreenKeyboardPosition", "The keyboard's position is Vector2.new(0, 0) when it is not visible", function()
	Eq(UIS.OnScreenKeyboardVisible, false, "visible")
	Eq(UIS.OnScreenKeyboardPosition, Vector2.zero)
end, { covers = { "UserInputService.OnScreenKeyboardVisible" } })

Case("UserInputService.OnScreenKeyboardSize", "The keyboard's size is Vector2.new(0, 0) when it is not visible", function()
	Eq(UIS.OnScreenKeyboardSize, Vector2.zero)
end)

Case("UserInputService.MouseDeltaSensitivity", "This property has a maximum value of 10 and a minimum value of 0", function()
	local Before = UIS.MouseDeltaSensitivity
	UIS.MouseDeltaSensitivity = 50
	local High = UIS.MouseDeltaSensitivity
	UIS.MouseDeltaSensitivity = -5
	local Low = UIS.MouseDeltaSensitivity
	UIS.MouseDeltaSensitivity = Before
	Eq(High, 10, "maximum")
	Eq(Low, 0, "minimum")
end)

Case("UserInputService:GetMouseDelta", "returns the change ... only if the mouse has been locked using the MouseBehavior property; otherwise the returned Vector2 values will be 0", function()
	Move(100, 100)
	Move(300, 250)
	Eq(UIS:GetMouseDelta(), Vector2.zero)
end)

Case("UserInputService:GetMouseLocation", "returns a Vector2 representing the current screen location of the player's Mouse in pixels relative to the top-left corner. This does not account for the ScreenInsets", function()
	Move(400, 300)
	Eq(UIS:GetMouseLocation(), Vector2.new(400, 300))
	Move(13, 7)
	Eq(UIS:GetMouseLocation(), Vector2.new(13, 7))
end)

Case("UserInputService.MouseBehavior", "LockCenter: The mouse is locked and cannot move from the center of the user's screen", function()
	UIS.MouseBehavior = Enum.MouseBehavior.LockCenter
	local Ok, Message = pcall(function()
		Move(100, 100)
		Frames(2)
		Near(UIS:GetMouseLocation(), Vector2.new(400, 300), "location", 1)
	end)
	UIS.MouseBehavior = Enum.MouseBehavior.Default
	Is(Ok, Message)
end, { covers = { "Enum.MouseBehavior.LockCenter" } })

Case("UserInputService.MouseBehavior", "LockCurrentPosition: The mouse is locked and cannot move from its current position on the user's screen at the time of locking", function()
	Move(250, 200)
	UIS.MouseBehavior = Enum.MouseBehavior.LockCurrentPosition
	local Ok, Message = pcall(function()
		Move(500, 400)
		Frames(2)
		Near(UIS:GetMouseLocation(), Vector2.new(250, 200), "location", 1)
	end)
	UIS.MouseBehavior = Enum.MouseBehavior.Default
	Is(Ok, Message)
end, { covers = { "Enum.MouseBehavior.LockCurrentPosition" } })

Case("UserInputService.MouseBehavior", "if the mouse is locked, InputChanged will still fire when the player moves the mouse and will pass in the delta that the mouse attempted to move by", function()
	Move(400, 300)
	UIS.MouseBehavior = Enum.MouseBehavior.LockCenter
	local Deltas = {}
	local C = UIS.InputChanged:Connect(function(Input)
		if Input.UserInputType == Enum.UserInputType.MouseMovement then
			table.insert(Deltas, Input.Delta)
		end
	end)
	local Ok, Message = pcall(function()
		Frames()
		-- (a locked mouse has no position to send: the window reports its motion)
		Send({ type = "move", dx = 30, dy = 20 })
		Frames()
		Is(#Deltas >= 1, "InputChanged fired")
		local Delta = Deltas[#Deltas]
		Near(Vector2.new(Delta.X, Delta.Y), Vector2.new(30, 20), "delta", 0.5)
	end)
	C:Disconnect()
	UIS.MouseBehavior = Enum.MouseBehavior.Default
	Is(Ok, Message)
end, { covers = { "UserInputService.InputChanged", "InputObject.Delta" } })

Case("UserInputService.MouseDeltaSensitivity", "When sensitivity is 0, events that track the mouse's movement will still fire but all parameters and properties indicating the change in mouse position will return 0 (a locked mouse)", function()
	Move(400, 300)
	local Before = UIS.MouseDeltaSensitivity
	UIS.MouseBehavior = Enum.MouseBehavior.LockCenter
	local Deltas, Reads = {}, {}
	local C = UIS.InputChanged:Connect(function(Input)
		if Input.UserInputType == Enum.UserInputType.MouseMovement then
			table.insert(Deltas, Input.Delta)
			table.insert(Reads, UIS:GetMouseDelta())
		end
	end)
	local Ok, Message = pcall(function()
		Frames()
		UIS.MouseDeltaSensitivity = 1
		Send({ type = "move", dx = 30, dy = 20 })
		Frames()
		local Delta, Read = Deltas[#Deltas], Reads[#Reads]
		table.clear(Deltas)
		table.clear(Reads)
		UIS.MouseDeltaSensitivity = 0
		Send({ type = "move", dx = 30, dy = 20 })
		Frames()
		Is(Delta ~= nil and Delta.Magnitude > 1, "a Delta at sensitivity 1")
		Is(Read ~= nil and Read.Magnitude > 1, "GetMouseDelta at sensitivity 1")
		Is(#Deltas >= 1, "InputChanged still fires at sensitivity 0")
		Eq(Deltas[#Deltas], Vector3.zero, "Delta at sensitivity 0")
		Eq(Reads[#Reads], Vector2.zero, "GetMouseDelta at sensitivity 0")
	end)
	C:Disconnect()
	UIS.MouseBehavior = Enum.MouseBehavior.Default
	UIS.MouseDeltaSensitivity = Before
	Is(Ok, Message)
end, { covers = { "UserInputService:GetMouseDelta" } })

Case("UserInputService:IsKeyDown", "returns true if a particular key is pressed on a keyboard, otherwise returns false", function()
	Eq(UIS:IsKeyDown(Enum.KeyCode.Q), false, "before")
	Hold("Q")
	Eq(UIS:IsKeyDown(Enum.KeyCode.Q), true, "held")
	Release("Q")
	Eq(UIS:IsKeyDown(Enum.KeyCode.Q), false, "after")
end)

Case("UserInputService:GetKeysPressed", "returns an array of InputObjects associated with the keys currently being pressed down", function()
	Hold("Q")
	Hold("E")
	local Codes = {}
	for _, Input in UIS:GetKeysPressed() do
		Codes[Input.KeyCode] = true
	end
	Release("Q")
	Release("E")
	Is(Codes[Enum.KeyCode.Q] and Codes[Enum.KeyCode.E], "Q and E")
	Eq(#UIS:GetKeysPressed(), 0, "after")
end)

Case("UserInputService:GetMouseButtonsPressed", "If the user is not pressing any mouse button down when the method is called, it will return an empty array", function()
	Eq(#UIS:GetMouseButtonsPressed(), 0, "none")
	Move(500, 500)
	Send({ type = "down", x = 500, y = 500, button = 1 })
	Frames()
	local Held = UIS:GetMouseButtonsPressed()
	local Pressed = UIS:IsMouseButtonPressed(Enum.UserInputType.MouseButton1)
	Send({ type = "up", x = 500, y = 500, button = 1 })
	Frames()
	Eq(#Held, 1, "one held")
	Eq(Held[1].UserInputType, Enum.UserInputType.MouseButton1, "MouseButton1")
	Eq(Pressed, true, "IsMouseButtonPressed")
	Eq(UIS:IsMouseButtonPressed(Enum.UserInputType.MouseButton1), false, "after")
end, { covers = { "UserInputService:IsMouseButtonPressed" } })

Case("UserInputService:GetLastInputType", "if the user's previous input had been pressing the A key, the returned UserInputType value would be Keyboard", function()
	Move(200, 200)
	local Changes = Log(UIS.LastInputTypeChanged, {})
	Press("A")
	Eq(UIS:GetLastInputType(), Enum.UserInputType.Keyboard)
	Is(#Changes >= 1 and Changes[#Changes][1] == Enum.UserInputType.Keyboard, "LastInputTypeChanged to Keyboard")
end, { covers = { "UserInputService.LastInputTypeChanged" } })

Case("UserInputService.InputBegan", "fires when a user begins interacting with an input device ... although it does not capture mouse wheel movements", function()
	local Began, Changed = Log(UIS.InputBegan, {}), Log(UIS.InputChanged, {})
	Move(600, 500)
	local Before = #Began
	Send({ type = "wheel", x = 600, y = 500, notches = 1 })
	Frames()
	Eq(#Began, Before, "no InputBegan for the wheel")
	local Wheel
	for _, Args in Changed do
		if Args[1].UserInputType == Enum.UserInputType.MouseWheel then
			Wheel = Args[1]
		end
	end
	Is(Wheel ~= nil, "InputChanged has the wheel")
end)

Case("UserInputService.InputEnded", "fires when a user stops interacting with an input device", function()
	-- (a key's Began and Ended can pass the same InputObject: each records the key and state when it fires)
	local Began, Ended = {}, {}
	UIS.InputBegan:Connect(function(Input)
		table.insert(Began, { Input.KeyCode, Input.UserInputState })
	end)
	UIS.InputEnded:Connect(function(Input)
		table.insert(Ended, { Input.KeyCode, Input.UserInputState })
	end)
	Press("R")
	Eq(#Began, 1, "began")
	Eq(Began[1][1], Enum.KeyCode.R, "began key")
	Eq(Began[1][2], Enum.UserInputState.Begin, "began state")
	Eq(#Ended, 1, "ended")
	Eq(Ended[1][1], Enum.KeyCode.R, "ended key")
	Eq(Ended[1][2], Enum.UserInputState.End, "ended state")
end, { covers = { "UserInputService.InputBegan", "InputObject.KeyCode", "InputObject.UserInputState", "Enum.UserInputState.Begin", "Enum.UserInputState.End" } })

Case("InputObject.UserInputType", "This property describes the kind of input this InputObject represents, such as mouse, keyboard, touch, or gamepad input", function()
	local Began = Log(UIS.InputBegan, {})
	Press("T")
	Move(300, 300)
	Down(300, 300, 1)
	Up(300, 300, 1)
	Down(300, 300, 2)
	Up(300, 300, 2)
	local Kinds = {}
	for _, Args in Began do
		table.insert(Kinds, Args[1].UserInputType.Name)
	end
	Eq(table.concat(Kinds, " "), "Keyboard MouseButton1 MouseButton2")
end, { covers = { "Enum.UserInputType.Keyboard", "Enum.UserInputType.MouseButton1", "Enum.UserInputType.MouseButton2" } })

Case("InputObject:IsModifierKeyDown", "Returns true if the passed in modifierKey such as Shift is being held down", function()
	local Seen = {}
	local C = UIS.InputBegan:Connect(function(Input)
		if Input.KeyCode == Enum.KeyCode.F then
			Seen.shift = Input:IsModifierKeyDown(Enum.ModifierKey.Shift)
			Seen.ctrl = Input:IsModifierKeyDown(Enum.ModifierKey.Ctrl)
		end
	end)
	Hold("LeftShift")
	Press("F")
	Release("LeftShift")
	C:Disconnect()
	Eq(Seen.shift, true, "Shift")
	Eq(Seen.ctrl, false, "Ctrl")
end, { covers = { "Enum.ModifierKey.Shift", "Enum.ModifierKey.Ctrl" } })

Case("UserInputService.TextBoxFocused", "Also fires if the TextBox is focused using TextBox:CaptureFocus()", function(Gui)
	local Box = New("TextBox", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(200, 40) }, Gui)
	Frames()
	local Focused, Released = Log(UIS.TextBoxFocused, {}), Log(UIS.TextBoxFocusReleased, {})
	Box:CaptureFocus()
	Frames()
	Eq(#Focused, 1, "focused")
	Eq(Focused[1][1], Box, "the box")
	Box:ReleaseFocus()
	Frames()
	Eq(#Released, 1, "released")
	Eq(Released[1][1], Box, "the box released")
end, { covers = { "UserInputService.TextBoxFocusReleased" } })

Case("UserInputService.JumpRequest", "This event does not fire if Player.Character is set to nil", function()
	local Requests = Log(UIS.JumpRequest, {})
	local Character = Players.LocalPlayer.Character
	Players.LocalPlayer.Character = nil
	Press("Space")
	Players.LocalPlayer.Character = Character
	Eq(#Requests, 0)
end)

Case("UserInputService:SetNavigationGamepad", "sets whether the specified gamepad can move the GuiObject navigator. Use IsNavigationGamepad() to check", function()
	UIS:SetNavigationGamepad(Enum.UserInputType.Gamepad2, true)
	local On = UIS:IsNavigationGamepad(Enum.UserInputType.Gamepad2)
	local Listed = table.find(UIS:GetNavigationGamepads(), Enum.UserInputType.Gamepad2) ~= nil
	UIS:SetNavigationGamepad(Enum.UserInputType.Gamepad2, false)
	Eq(On, true, "set")
	Eq(Listed, true, "listed")
	Eq(UIS:IsNavigationGamepad(Enum.UserInputType.Gamepad2), false, "cleared")
end, { covers = { "UserInputService:IsNavigationGamepad", "UserInputService:GetNavigationGamepads" } })
Case("UserInputService:GetNavigationGamepads", "This method returns an array of gamepads that are connected and enabled for GuiObject navigation", function()
	local Connected = UIS:GetConnectedGamepads()
	UIS:SetNavigationGamepad(Enum.UserInputType.Gamepad3, true)
	local On = UIS:IsNavigationGamepad(Enum.UserInputType.Gamepad3)
	local List = UIS:GetNavigationGamepads()
	UIS:SetNavigationGamepad(Enum.UserInputType.Gamepad3, false)
	Eq(table.find(Connected, Enum.UserInputType.Gamepad3), nil, "Gamepad3 is not connected")
	Eq(On, true, "allowed to navigate")
	Is(table.find(List, Enum.UserInputType.Gamepad3) ~= nil, "enabled but not connected, and listed")
	Eq(UIS:IsNavigationGamepad(Enum.UserInputType.Gamepad3), false, "cleared")
end, { studio = "a gamepad a script enables is listed though it is not connected, recording docs_input_play_1", covers = { "UserInputService:SetNavigationGamepad", "UserInputService:IsNavigationGamepad" } })

Case("UserInputService:GetStringForKeyCode", "KeyCode Q: QWERTY return Q; W: W", function()
	Eq(UIS:GetStringForKeyCode(Enum.KeyCode.Q), "Q", "Q")
	Eq(UIS:GetStringForKeyCode(Enum.KeyCode.W), "W", "W")
end)
Case("UserInputService:GetStringForKeyCode", "KeyCode Equals: QWERTY return =", function()
	Eq(UIS:GetStringForKeyCode(Enum.KeyCode.Equals), "=")
end)
Case("UserInputService:GetStringForKeyCode", "KeyCode At: QWERTY return 2 because @ is typed with Shift 2", function()
	Eq(UIS:GetStringForKeyCode(Enum.KeyCode.At), "2")
end)
Case("UserInputService:GetStringForKeyCode", "When format is set to KeyCodeStringFormat.Abbreviated, the method returns shortened key names suitable for compact UI elements, for example \"LCtrl\" instead of \"LeftControl\", \"Bksp\" instead of \"Backspace\", or \"Esc\" instead of \"Escape\"", function()
	local Short = (Enum :: any).KeyCodeStringFormat.Abbreviated
	Eq((UIS :: any):GetStringForKeyCode(Enum.KeyCode.LeftControl, Short), "LCtrl", "LeftControl")
	Eq((UIS :: any):GetStringForKeyCode(Enum.KeyCode.Backspace, Short), "Bksp", "Backspace")
	Eq((UIS :: any):GetStringForKeyCode(Enum.KeyCode.Escape, Short), "Esc", "Escape")
end, { covers = { "Enum.KeyCodeStringFormat.Abbreviated" } })

-- ContextActionService
Case("ContextActionService", "If two actions are bound to the same input, the most recently bound will take priority. When the most recent action is unbound, the one bound before that takes control again", function()
	WithActions(function()
		local Seen = {}
		Bind("First", Seen, nil, Enum.KeyCode.G)
		Bind("Second", Seen, nil, Enum.KeyCode.G)
		Press("G")
		CAS:UnbindAction("Second")
		Press("G")
		local Names = {}
		for _, Call in Seen do
			if Call[2] == Enum.UserInputState.Begin then
				table.insert(Names, Call[1])
			end
		end
		Eq(table.concat(Names, " "), "Second First")
	end)
end, { covers = { "ContextActionService:BindAction", "ContextActionService:UnbindAction" } })

Case("ContextActionService:BindAction", "If an action handler returns ContextActionResult.Pass, the next most recently bound action handler will be called ... until a handler sinks the input (by returning nil or ContextActionResult.Sink)", function()
	WithActions(function()
		local Seen = {}
		Bind("Bottom", Seen, nil, Enum.KeyCode.H)
		Bind("Sinks", Seen, Enum.ContextActionResult.Sink, Enum.KeyCode.H)
		Bind("Passes", Seen, Enum.ContextActionResult.Pass, Enum.KeyCode.H)
		Hold("H")
		Release("H")
		local Began = {}
		for _, Call in Seen do
			if Call[2] == Enum.UserInputState.Begin then
				table.insert(Began, Call[1])
			end
		end
		Eq(table.concat(Began, " "), "Passes Sinks")
	end)
end, { covers = { "Enum.ContextActionResult.Pass", "Enum.ContextActionResult.Sink" } })

Case("ContextActionService:BindActionAtPriority", "If multiple actions are bound to the same input, the higher priority function is called regardless of the order in which the actions were bound", function()
	WithActions(function()
		local Seen = {}
		CAS:BindActionAtPriority("High", function(Name, State)
			table.insert(Seen, Name .. State.Name)
		end, false, Enum.ContextActionPriority.High.Value, Enum.KeyCode.J)
		CAS:BindActionAtPriority("Low", function(Name, State)
			table.insert(Seen, Name .. State.Name)
		end, false, Enum.ContextActionPriority.Low.Value, Enum.KeyCode.J)
		Hold("J")
		Release("J")
		Eq(table.concat(Seen, " "), "HighCancel HighBegin HighEnd")
	end)
end, { studio = "High hears Cancel as Low is bound to its key, with no key down, recording docs_input_play_1" })

Case("ContextActionPriority", "The three named levels map to the integer values Low = 1000, Medium = 2000, and High = 3000", function()
	Eq(Enum.ContextActionPriority.Low.Value, 1000, "Low")
	Eq(Enum.ContextActionPriority.Medium.Value, 2000, "Medium")
	Eq(Enum.ContextActionPriority.High.Value, 3000, "High")
end, { covers = { "Enum.ContextActionPriority.Low", "Enum.ContextActionPriority.Medium", "Enum.ContextActionPriority.High" } })

Case("ContextActionService:GetBoundActionInfo", "Medium is the default priority used by BindAction; stackOrder, priorityLevel, createTouchButton, inputTypes", function()
	WithActions(function()
		CAS:BindAction("Info", function() end, false, Enum.KeyCode.K, Enum.KeyCode.L)
		local Info = CAS:GetBoundActionInfo("Info")
		Eq(Info.priorityLevel, Enum.ContextActionPriority.Medium.Value, "priorityLevel")
		Eq(type(Info.stackOrder), "number", "stackOrder")
		Eq(Info.createTouchButton, nil, "createTouchButton of an action bound without a button")
		Eq(#Info.inputTypes, 2, "inputTypes")
		Is(CAS:GetAllBoundActionInfo().Info ~= nil, "GetAllBoundActionInfo maps the name")
		CAS:BindAction("WithButton", function() end, true, Enum.KeyCode.M)
		Eq(CAS:GetBoundActionInfo("WithButton").createTouchButton, true, "createTouchButton of one bound with a button")
	end)
end, {
	covers = { "ContextActionService:GetAllBoundActionInfo" },
	studio = "the table of an action bound without a touch button has no createTouchButton key, recording docs_input_play_1",
})

Case("ContextActionService:GetBoundActionInfo", "stackOrder: Describes the index of the action on the stack (increasing)", function()
	WithActions(function()
		CAS:BindAction("A1", function() end, false, Enum.KeyCode.K)
		CAS:BindAction("A2", function() end, false, Enum.KeyCode.K)
		Is(CAS:GetBoundActionInfo("A2").stackOrder > CAS:GetBoundActionInfo("A1").stackOrder, "the later one is higher")
	end)
end)

Case("ContextActionService:SetTitle", "If no such bound action exists (e.g. nothing is returned by GetButton), this function does nothing and throws no error", function()
	CAS:SetTitle("Nothing bound", "x")
	CAS:SetImage("Nothing bound", "rbxasset://textures/ui/Settings/MenuBarIcons/GameSettingsTab.png")
	CAS:SetPosition("Nothing bound", UDim2.new())
	CAS:SetDescription("Nothing bound", "x")
end, { covers = { "ContextActionService:SetImage", "ContextActionService:SetPosition" } })

Case("ContextActionService:GetButton", "If no such action was bound or if a button was not created, this function returns nil", function()
	WithActions(function()
		Eq(CAS:GetButton("Nothing bound"), nil, "not bound")
		CAS:BindAction("NoButton", function() end, false, Enum.KeyCode.K)
		Eq(CAS:GetButton("NoButton"), nil, "no button asked")
		CAS:BindAction("Desktop", function() end, true, Enum.KeyCode.K)
		Eq(CAS:GetButton("Desktop"), nil, "not TouchEnabled")
	end)
end)

Case("ContextActionService:UnbindAction", "This function will not throw an error if there is no such action bound with the given string", function()
	CAS:UnbindAction("Never bound")
end)

Case("ContextActionService:UnbindAllActions", "Removes all functions bound. No actionNames will remain", function()
	CAS:BindAction("U1", function() end, false, Enum.KeyCode.K)
	CAS:BindAction("U2", function() end, false, Enum.KeyCode.L)
	CAS:UnbindAllActions()
	Eq(next(CAS:GetAllBoundActionInfo()), nil)
end)

Case("ContextActionService:GetCurrentLocalToolIcon", "or nil if there is no such Tool or if the player lacks a Character", function()
	Eq(CAS:GetCurrentLocalToolIcon(), "")
end, { studio = "an empty string with no tool, recording docs_input_play_1" })

Case("ContextActionService:BindAction", "Cancel is sent if ... the in-progress bound action was unbound through UnbindAction(). When the Cancel state is sent, this object will be KeyCode.Unknown and UserInputType.None", function()
	WithActions(function()
		local Seen = {}
		CAS:BindAction("Held", function(_, State, Input)
			table.insert(Seen, { State, Input.KeyCode, Input.UserInputType })
		end, false, Enum.KeyCode.N)
		Hold("N")
		CAS:UnbindAction("Held")
		Frames()
		Release("N")
		local Last = Seen[#Seen]
		Eq(Last[1], Enum.UserInputState.Cancel, "state")
		Eq(Last[2], Enum.KeyCode.Unknown, "keycode")
		Eq(Last[3], Enum.UserInputType.None, "input type")
	end)
end, { covers = { "Enum.UserInputState.Cancel" } })

-- Mouse (Player:GetMouse())
local Mouse = Players.LocalPlayer:GetMouse()

Case("Mouse.X", "The position is measured in pixels relative to the top left corner, under the topbar", function()
	Move(400, 300)
	local Inset = GuiService:GetGuiInset()
	Eq(Mouse.X, 400, "X")
	Eq(Mouse.Y, 300 - Inset.Y, "Y")
end, { covers = { "Mouse.Y" } })

Case("Mouse.ViewSizeX", "the game window's size in pixels; ViewSizeY includes the space used by the topbar", function()
	Eq(Mouse.ViewSizeX, 800, "X")
	Eq(Mouse.ViewSizeY, 600, "Y")
end, { covers = { "Mouse.ViewSizeY" } })

-- (where the ray starts, at the camera or on its near plane, waits for a Studio recording: tools/play/studio-probes.luau)
Case("Mouse.UnitRay", "Like all unit rays, it has a distance of 1", function()
	Move(250, 350)
	Near(Mouse.UnitRay.Direction.Magnitude, 1, "length", 1e-4)
end)

Case("Mouse.Origin", "oriented toward the mouse's 3D position. UnitRay starts at the same position as Origin", function()
	Move(250, 350)
	Near((Mouse.Origin.Position - Mouse.UnitRay.Origin).Magnitude, 0, "position", 1e-3)
	Near((Mouse.Origin.LookVector - Mouse.UnitRay.Direction).Magnitude, 0, "direction", 1e-3)
end)

Case("Mouse.Button1Down", "fires when the player presses their left mouse button; Button1Up when they release it; Button2Down and Button2Up for the right", function()
	local Seen = {}
	for _, Name in { "Button1Down", "Button1Up", "Button2Down", "Button2Up" } do
		Log((Mouse :: any)[Name], Seen, Name)
	end
	Move(600, 450)
	Down(600, 450, 1)
	Up(600, 450, 1)
	Down(600, 450, 2)
	Up(600, 450, 2)
	Eq(table.concat(Seen, " "), "Button1Down Button1Up Button2Down Button2Up")
end, { covers = { "Mouse.Button1Up", "Mouse.Button2Down", "Mouse.Button2Up" } })

Case("Mouse.Move", "Fired when the mouse is moved", function()
	local Moves = Log(Mouse.Move, {})
	Move(100, 120)
	Move(140, 160)
	Is(#Moves >= 2, "fired " .. #Moves)
end)

Case("Mouse.WheelForward", "fires when the mouse wheel is scrolled forwards; WheelBackward when it is scrolled backwards", function()
	local Seen = {}
	Log(Mouse.WheelForward, Seen, "forward")
	Log(Mouse.WheelBackward, Seen, "backward")
	Move(500, 300)
	Send({ type = "wheel", x = 500, y = 300, notches = 1 })
	Frames()
	Send({ type = "wheel", x = 500, y = 300, notches = -1 })
	Frames()
	Eq(table.concat(Seen, " "), "forward backward")
end, { covers = { "Mouse.WheelBackward" } })
