-- UserInputService, ContextActionService, InputObject, Mouse and GuiService members that docs/user_input.luau and
-- docs/input.luau leave out, in a desktop client (mouse and keyboard, no touch screen, no gamepad, no accelerometer or
-- gyroscope), as Roblox's API reference states them (create.roblox.com/docs/reference/engine/classes/<Class>). A case
-- per documented rule, the reference's sentence as its quote; the 3D cases point a scriptable camera at a wall.
local CAS = game:GetService("ContextActionService")
local UIS = UserInputService
local Player = Players.LocalPlayer
local Mouse = Player:GetMouse()
local Camera = workspace.CurrentCamera

local function Inset()
	return (GuiService:GetGuiInset()).Y
end

-- Whether writing `Value` to `Object[Name]` errors
local function WriteErrors(Object, Name, Value)
	return not pcall(function()
		(Object :: any)[Name] = Value
	end)
end

-- Runs Body, then `After`, whatever happens
local function Try(Body, After)
	local Ok, Message = pcall(Body)
	After()
	if not Ok then
		error(Message, 0)
	end
end

-- A still R6 character for the local player standing at `At` (as docs/world_input.luau); returns it and a function that
-- puts things back
local function Character(At)
	local Before, BeforeType, BeforeFrame = Player.Character, Camera.CameraType, Camera.CFrame
	local Model = New("Model", { Name = "Rig" }, workspace)
	-- (no Neck joint: RequiresNeck off keeps the humanoid alive)
	New("Humanoid", { RequiresNeck = false }, Model)
	for _, Name in { "HumanoidRootPart", "Head", "Torso", "Left Arm", "Right Arm", "Left Leg", "Right Leg" } do
		New("Part", { Name = Name, Anchored = true, CanCollide = false, Size = Vector3.new(1, 1, 1), Position = At }, Model)
	end
	-- (an R6 character's arm hangs on this joint, and a tool with a handle is held in that arm)
	New("Motor6D", { Name = "Right Shoulder", Part0 = Model.Torso, Part1 = Model["Right Arm"] }, Model.Torso)
	Model.PrimaryPart = Model.HumanoidRootPart
	Player.Character = Model
	Camera.CameraType = Enum.CameraType.Scriptable
	return Model, function()
		Player.Character = Before
		Model:Destroy()
		Camera.CameraType = BeforeType
		Camera.CFrame = BeforeFrame
	end
end

-- A 12 x 12 wall at the origin (its front face at z = 0.5), the camera 20 studs in front of it looking at its centre,
-- the middle of the window; returns the wall and a function that puts things back
local function Wall(Parent)
	local BeforeType, BeforeFrame = Camera.CameraType, Camera.CFrame
	Camera.CameraType = Enum.CameraType.Scriptable
	local Part = New("Part", { Name = "Wall", Anchored = true, Size = Vector3.new(12, 12, 1), Position = Vector3.new(0, 6, 0) }, Parent or workspace)
	Camera.CFrame = CFrame.lookAt(Vector3.new(0, 6, 20), Vector3.new(0, 6, 0))
	Frames()
	return Part, function()
		Part:Destroy()
		Camera.CameraType = BeforeType
		Camera.CFrame = BeforeFrame
		Frames()
	end
end

local function Tool()
	local T = New("Tool", { Name = "Tool" })
	New("Part", { Name = "Handle", Size = Vector3.new(1, 1, 1), CanCollide = false }, T)
	return T
end

-- UserInputService: the device
Case("UserInputService.MouseEnabled", "This property describes whether the user's device has a mouse available", function()
	Eq(UIS.MouseEnabled, true, "MouseEnabled on a desktop with a mouse")
end)
Case("UserInputService.KeyboardEnabled", "This property describes whether the user's device has a keyboard available", function()
	Eq(UIS.KeyboardEnabled, true, "KeyboardEnabled on a desktop with a keyboard")
end)
Case("UserInputService.TouchEnabled", "This property describes whether the user's device has a touch screen available", function()
	Eq(UIS.TouchEnabled, false, "TouchEnabled on a desktop with no touch screen")
end)
Case("UserInputService.GamepadEnabled", "This property describes whether the user's device has an available gamepad", function()
	Eq(UIS.GamepadEnabled, false, "GamepadEnabled with no gamepad")
end)
Case("UserInputService.AccelerometerEnabled", "This property describes whether the user's device has an accelerometer, a component found in most mobile devices", function()
	Eq(UIS.AccelerometerEnabled, false, "AccelerometerEnabled on a desktop")
end)
Case("UserInputService.GyroscopeEnabled", "This property describes whether the user's device has a gyroscope, a component found in most mobile devices", function()
	Eq(UIS.GyroscopeEnabled, false, "GyroscopeEnabled on a desktop")
end)
Case("UserInputService.PreferredInput", "Player is using a mobile device with a bluetooth keyboard & mouse connected, but no gamepad is connected: PreferredInput KeyboardAndMouse", function()
	Eq(UIS.PreferredInput, Enum.PreferredInput.KeyboardAndMouse, "PreferredInput with a keyboard and mouse and no gamepad")
end)
Case("UserInputService", "MouseEnabled, KeyboardEnabled, TouchEnabled, GamepadEnabled, AccelerometerEnabled, GyroscopeEnabled and PreferredInput are ReadOnly (their tags)", function()
	local Wrote = {}
	for Name, Value in { MouseEnabled = false, KeyboardEnabled = false, TouchEnabled = true, GamepadEnabled = true, AccelerometerEnabled = true, GyroscopeEnabled = true, PreferredInput = Enum.PreferredInput.Touch } do
		if not WriteErrors(UIS, Name, Value) then
			table.insert(Wrote, Name)
		end
	end
	table.sort(Wrote)
	Eq(table.concat(Wrote, " "), "", "writable")
end, { covers = { "UserInputService.MouseEnabled", "UserInputService.KeyboardEnabled", "UserInputService.TouchEnabled", "UserInputService.GamepadEnabled", "UserInputService.AccelerometerEnabled", "UserInputService.GyroscopeEnabled", "UserInputService.PreferredInput" } })

-- UserInputService: gamepads (none connected)
Case("UserInputService:IsGamepadButtonDown", "This method returns true if a particular button is pressed on a gamepad, otherwise returns false", function()
	Eq(UIS:IsGamepadButtonDown(Enum.UserInputType.Gamepad1, Enum.KeyCode.ButtonA), false, "ButtonA, nothing pressed")
end)
Case("UserInputService:GetNavigationGamepads", "This method returns an array of gamepads that are connected and enabled for GuiObject navigation", function()
	local List = UIS:GetNavigationGamepads()
	Eq(type(List), "table", "type")
	Eq(#List, 0, "gamepads with none connected")
end)

-- UserInputService: mouse movement and the wheel
Case("UserInputService.InputChanged", "This event fires when a user changes how they're interacting with an input device such as a mouse", function()
	Move(100, 100)
	local Seen = {}
	local C = UIS.InputChanged:Connect(function(Input, Processed)
		table.insert(Seen, { Input.UserInputType, Input.UserInputState, Processed })
	end)
	Try(function()
		Move(130, 120)
		Is(#Seen >= 1, "InputChanged fired")
		Eq(Seen[#Seen][1], Enum.UserInputType.MouseMovement, "UserInputType")
		Eq(Seen[#Seen][2], Enum.UserInputState.Change, "UserInputState")
		Eq(type(Seen[#Seen][3]), "boolean", "gameProcessedEvent")
	end, function()
		C:Disconnect()
	end)
end)
Case("InputObject.Position", "For mouse and touch input, this is the screen position of the mouse/touch, described in the X and Y components. The inset applied to GUI elements (such as from the top bar) is accounted for in the position", function()
	Move(100, 100)
	local Last
	local C = UIS.InputChanged:Connect(function(Input)
		if Input.UserInputType == Enum.UserInputType.MouseMovement then
			Last = Input.Position
		end
	end)
	Try(function()
		Move(130, 120)
		Is(Last ~= nil, "InputChanged fired")
		Eq(typeof(Last), "Vector3", "type")
		Near(Vector2.new(Last.X, Last.Y), Vector2.new(130, 120 - Inset()), "position", 0.5)
	end, function()
		C:Disconnect()
	end)
end)
Case("InputObject.Delta", "A Vector3 describing the delta (change) between input movements", function()
	Move(100, 100)
	local Last
	local C = UIS.InputChanged:Connect(function(Input)
		if Input.UserInputType == Enum.UserInputType.MouseMovement then
			Last = Input.Delta
		end
	end)
	Try(function()
		Move(130, 120)
		Is(Last ~= nil, "InputChanged fired")
		Eq(Last, Vector3.zero, "a free mouse's delta")
		for _, Behavior in { Enum.MouseBehavior.LockCurrentPosition, Enum.MouseBehavior.LockCenter } do
			UIS.MouseBehavior = Behavior
			Frames()
			Last = nil
			Send({ type = "move", dx = 30, dy = 20 })
			Frames()
			Is(Last ~= nil, `InputChanged fired, {Behavior.Name}`)
			Near(Vector2.new(Last.X, Last.Y), Vector2.new(30, 20), `delta, {Behavior.Name}`, 0.5)
			Eq(Last.Z, 0, "Z")
		end
	end, function()
		C:Disconnect()
		UIS.MouseBehavior = Enum.MouseBehavior.Default
	end)
end, {
	studio = "a 30, 20 px move has a Delta of 0, 0 while the mouse is free, and of 30, 20 while MouseBehavior locks it, recording docs_input_play_7, made with our own automation tool",
})
Case("InputObject.Position", "For the mouse wheel input, the Z component describes whether the wheel was moved forward (positive number), backwards (negative number)", function()
	Move(500, 300)
	local Z = {}
	local C = UIS.InputChanged:Connect(function(Input)
		if Input.UserInputType == Enum.UserInputType.MouseWheel then
			table.insert(Z, Input.Position.Z)
		end
	end)
	Try(function()
		Send({ type = "wheel", x = 500, y = 300, notches = 1 })
		Frames()
		Send({ type = "wheel", x = 500, y = 300, notches = -1 })
		Frames()
		Eq(#Z, 2, "MouseWheel InputChanged events")
		Is(Z[1] > 0, "forward Z " .. tostring(Z[1]) .. " is positive")
		Is(Z[2] < 0, "backward Z " .. tostring(Z[2]) .. " is negative")
	end, function()
		C:Disconnect()
	end)
end, { covers = { "UserInputService.InputChanged" } })
Case("UserInputService.PointerAction", "wheel: The mouse scroll wheel delta. Positive values indicate scrolling up and negative values indicate scrolling down", function()
	Move(500, 300)
	local Seen = {}
	local C = UIS.PointerAction:Connect(function(Wheel, Pan, Pinch, Processed)
		table.insert(Seen, { Wheel, Pan, Pinch, Processed })
	end)
	Try(function()
		Send({ type = "wheel", x = 500, y = 300, notches = 1 })
		Frames()
		Send({ type = "wheel", x = 500, y = 300, notches = -1 })
		Frames()
		Eq(#Seen, 2, "PointerAction events")
		Is(Seen[1][1] > 0, "scrolling up: wheel " .. tostring(Seen[1][1]) .. " is positive")
		Is(Seen[2][1] < 0, "scrolling down: wheel " .. tostring(Seen[2][1]) .. " is negative")
		Eq(Seen[1][2], Vector2.zero, "pan from a wheel")
		Eq(Seen[1][3], 0, "pinch from a wheel")
		Eq(type(Seen[1][4]), "boolean", "gameProcessedEvent")
	end, function()
		C:Disconnect()
	end)
end)
Case("InputObject.Position", "an InputObject corresponding to MouseButton1 supplied from an InputBegan callback will not have its Delta or Position updated once created, except for when the mouse input ends", function()
	Move(200, 200)
	local Held
	local C = UIS.InputBegan:Connect(function(Input)
		if Input.UserInputType == Enum.UserInputType.MouseButton1 then
			Held = Input
		end
	end)
	Try(function()
		Down(200, 200, 1)
		Is(Held ~= nil, "InputBegan fired for MouseButton1")
		Move(260, 240)
		Frames()
		Near(Vector2.new(Held.Position.X, Held.Position.Y), Vector2.new(200, 200 - Inset()), "position while held", 0.5)
		Up(260, 240, 1)
		Near(Vector2.new(Held.Position.X, Held.Position.Y), Vector2.new(260, 240 - Inset()), "position once the input ends", 0.5)
	end, function()
		C:Disconnect()
		Up(260, 240, 1)
	end)
end)
Case("InputObject.KeyCode", "For types of input like keyboard, this describes what key was pressed. For inputs like the mouse, this provides no additional information", function()
	Move(300, 300)
	local Codes = {}
	local C = UIS.InputBegan:Connect(function(Input)
		table.insert(Codes, { Input.UserInputType, Input.KeyCode })
	end)
	Try(function()
		Down(300, 300, 1)
		Up(300, 300, 1)
		Press("G")
		Eq(#Codes, 2, "InputBegan events")
		Eq(Codes[1][1], Enum.UserInputType.MouseButton1, "first")
		Eq(Codes[1][2], Enum.KeyCode.Unknown, "a mouse button's KeyCode")
		Eq(Codes[2][2], Enum.KeyCode.G, "the G key's KeyCode")
	end, function()
		C:Disconnect()
	end)
end)
Case("UserInputService.MouseDeltaSensitivity", "When sensitivity is 0, events that track the mouse's movement will still fire but all parameters and properties indicating the change in mouse position will return 0", function()
	Move(100, 100)
	local Before = UIS.MouseDeltaSensitivity
	local Deltas = {}
	local C = UIS.InputChanged:Connect(function(Input)
		if Input.UserInputType == Enum.UserInputType.MouseMovement then
			table.insert(Deltas, Input.Delta)
		end
	end)
	Try(function()
		UIS.MouseDeltaSensitivity = 1
		Move(130, 120)
		Is(#Deltas >= 1, "InputChanged fires for a free mouse")
		Eq(Deltas[#Deltas], Vector3.zero, "a free mouse's delta at sensitivity 1")
		UIS.MouseBehavior = Enum.MouseBehavior.LockCenter
		for _, Sensitivity in { 1, 2, 0 } do
			UIS.MouseDeltaSensitivity = Sensitivity
			Frames()
			table.clear(Deltas)
			Send({ type = "move", dx = 30, dy = 20 })
			Frames()
			Is(#Deltas >= 1, `InputChanged still fires at sensitivity {Sensitivity}`)
			local Delta = Deltas[#Deltas]
			Near(Vector2.new(Delta.X, Delta.Y), Vector2.new(30, 20) * Sensitivity, `delta at sensitivity {Sensitivity}`, 0.5)
			Near(UIS:GetMouseDelta(), Vector2.new(30, 20) * Sensitivity, `GetMouseDelta at sensitivity {Sensitivity}`, 0.5)
		end
	end, function()
		C:Disconnect()
		UIS.MouseBehavior = Enum.MouseBehavior.Default
		UIS.MouseDeltaSensitivity = Before
	end)
end, {
	studio = "under LockCenter a 30, 20 px move has a Delta of 30, 20 at sensitivity 1, 60, 40 at 2 and 0, 0 at 0, where InputChanged still fires; a free mouse's is 0, 0 at 1 as at 0, recording docs_input_play_7, made with our own automation tool",
})
Case("UserInputService:CreateVirtualInput", "This method throws a runtime error if VirtualInput is not supported in the current context ... or if target is invalid, unparented, or inaccessible to the calling script", function()
	Is(not pcall(function()
		UIS:CreateVirtualInput(Instance.new("ScreenGui"))
	end), "CreateVirtualInput(an unparented ScreenGui) errors")
end)
-- What a key sent through VirtualInput delivers, measured once for the method itself: an unmodified Studio play test printed
-- these lines for K (recording parity/virtual_input_keys). The single KeyCodes it can send are not covered by it.
Case("UserInputService:CreateVirtualInput", "creates a VirtualInput object for simulating mouse, keyboard, and pointer input as if it were performed by a real user", function()
	local Seen = {}
	local function Hear(Name)
		return UIS[Name]:Connect(function(Input, Processed)
			table.insert(Seen, string.format("%s %s %s %s %s", Name, Input.UserInputType.Name, Input.KeyCode.Name, Input.UserInputState.Name, tostring(Processed)))
		end)
	end
	local Began, Ended = Hear("InputBegan"), Hear("InputEnded")
	Try(function()
		CAS:BindAction("Sent", function(_, State, Input)
			table.insert(Seen, "Action " .. State.Name .. " " .. Input.KeyCode.Name)
			return Enum.ContextActionResult.Pass
		end, false, Enum.KeyCode.K)
		local Virtual = UIS:CreateVirtualInput()
		Frames(2)
		table.clear(Seen)
		Virtual:SendKey(true, Enum.KeyCode.K, false)
		Frames(2)
		Is(UIS:IsKeyDown(Enum.KeyCode.K), "IsKeyDown while it is held")
		local Held = UIS:GetKeysPressed()
		Eq(#Held, 1, "keys pressed")
		Eq(Held[1].KeyCode, Enum.KeyCode.K, "the key pressed")
		Virtual:SendKey(false, Enum.KeyCode.K, false)
		Frames(2)
		Is(not UIS:IsKeyDown(Enum.KeyCode.K), "not down once released")
		Eq(table.concat(Seen, "; "), "Action Begin K; InputBegan Keyboard K Begin false; Action End K; InputEnded Keyboard K End false", "what the key reported")
	end, function()
		CAS:UnbindAction("Sent")
		Began:Disconnect()
		Ended:Disconnect()
	end)
end)
Case("UserInputService:CreateVirtualInput", "It also throws if the requested key is permanently bound to a Roblox core action (for example, the Escape key)", function()
	local Virtual = UIS:CreateVirtualInput()
	for _, Code in { Enum.KeyCode.Escape, Enum.KeyCode.Tab, Enum.KeyCode.F9 } do
		Is(not pcall(Virtual.SendKey, Virtual, true, Code, false), Code.Name .. " errors")
		Is(not UIS:IsKeyDown(Code), Code.Name .. " is not down")
	end
end)
Case("UserInputService:CreateVirtualInput", "Passing true for any other key throws a runtime error", function()
	local Virtual = UIS:CreateVirtualInput()
	Is(not pcall(Virtual.SendKey, Virtual, true, Enum.KeyCode.K, true), "a repeated K errors")
end)
Case("UserInputService:CreateVirtualInput", "It also throws if the specified button is already in the requested state, for example pressing a button that is already pressed", function()
	local Virtual = UIS:CreateVirtualInput()
	local Button, Place = Enum.UserInputType.MouseButton2, Vector2.new(700, 500)
	Is(not pcall(Virtual.SendMouseButton, Virtual, Place, Button, false), "releasing one that is up errors")
	Virtual:SendMouseButton(Place, Button, true)
	Frames()
	Is(UIS:IsMouseButtonPressed(Button), "pressed")
	Is(not pcall(Virtual.SendMouseButton, Virtual, Place, Button, true), "pressing it again errors")
	Virtual:SendMouseButton(Place, Button, false)
	Frames()
end)
Case("UserInputService:CreateVirtualInput", "This method throws a runtime error when the cursor is not locked", function()
	local Virtual = UIS:CreateVirtualInput()
	Is(not pcall(Virtual.SendMouseDelta, Virtual, Vector2.new(5, 5)), "a free cursor errors")
end)

-- ContextActionService
Case("ContextActionService:GetAllBoundActionInfo", "returns a table which maps all actions' names (those originally passed to BindAction) to a table returned by GetBoundActionInfo when called with the action name itself", function()
	Try(function()
		CAS:BindAction("First", function() end, false, Enum.KeyCode.J)
		CAS:BindActionAtPriority("Second", function() end, false, 3000, Enum.KeyCode.K, Enum.KeyCode.L)
		local All = CAS:GetAllBoundActionInfo()
		local Names = {}
		for Name in All do
			table.insert(Names, Name)
		end
		table.sort(Names)
		Eq(table.concat(Names, " "), "First Second", "names")
		for _, Name in Names do
			local One = CAS:GetBoundActionInfo(Name)
			for _, Key in { "stackOrder", "priorityLevel", "createTouchButton" } do
				Eq(All[Name][Key], One[Key], Name .. "." .. Key)
			end
			Eq(#All[Name].inputTypes, #One.inputTypes, Name .. ".inputTypes")
		end
		Eq(All.Second.priorityLevel, 3000, "Second.priorityLevel")
	end, function()
		CAS:UnbindAllActions()
	end)
end)
Case("ContextActionService:GetBoundActionInfo", "description, title, image: Indicates that this field will be nil if the associated method was not called for the given action", function()
	Try(function()
		CAS:BindAction("Plain", function() end, false, Enum.KeyCode.J)
		local Info = CAS:GetBoundActionInfo("Plain")
		Eq(Info.description, nil, "description")
		Eq(Info.title, nil, "title")
		Eq(Info.image, nil, "image")
	end, function()
		CAS:UnbindAllActions()
	end)
end)
Case("ContextActionService:SetDescription", "SetDescription will set the description of an action bound by BindAction; GetBoundActionInfo: description, the description of action set by SetDescription", function()
	Try(function()
		CAS:BindAction("Described", function() end, false, Enum.KeyCode.J)
		CAS:SetDescription("Described", "Opens the map")
		Eq(CAS:GetBoundActionInfo("Described").description, "Opens the map", "description")
	end, function()
		CAS:UnbindAllActions()
	end)
end)
Case("ContextActionService:BindActivate", "When the given key/button is pressed, it fires the Mouse.Button1Down event on the mouse sent to Tool.Equipped. This in turn fires the Tool.Activated event", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local T = Tool()
	local Downs, Activations, Equips = 0, 0, 0
	T.Equipped:Connect(function(ToolMouse)
		Equips += 1
		ToolMouse.Button1Down:Connect(function()
			Downs += 1
		end)
	end)
	T.Activated:Connect(function()
		Activations += 1
	end)
	Try(function()
		T.Parent = Player:FindFirstChildOfClass("Backpack") or workspace
		Model:FindFirstChildOfClass("Humanoid"):EquipTool(T)
		Frames()
		Eq(Equips, 1, "Tool.Equipped after Humanoid:EquipTool")
		CAS:BindActivate(Enum.UserInputType.Keyboard, Enum.KeyCode.F)
		Press("F")
		Frames()
		Is(Downs >= 1, "Button1Down on the tool's mouse fired " .. Downs .. " times")
		Is(Activations >= 1, "Tool.Activated fired " .. Activations .. " times")
	end, function()
		CAS:UnbindActivate(Enum.UserInputType.Keyboard, Enum.KeyCode.F)
		T:Destroy()
		Restore()
	end)
end)
Case("ContextActionService:UnbindActivate", "UnbindActivate unbinds a KeyCode used with a UserInputType for activating a Tool using BindActivate. This function essentially undoes the action performed by that function", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local T = Tool()
	local Activations = 0
	T.Activated:Connect(function()
		Activations += 1
	end)
	Try(function()
		T.Parent = Player:FindFirstChildOfClass("Backpack") or workspace
		Model:FindFirstChildOfClass("Humanoid"):EquipTool(T)
		Frames()
		CAS:BindActivate(Enum.UserInputType.Keyboard, Enum.KeyCode.F)
		Press("F")
		Frames()
		local Bound = Activations
		CAS:UnbindActivate(Enum.UserInputType.Keyboard, Enum.KeyCode.F)
		Press("F")
		Frames()
		Is(Bound >= 1, "F activates the tool while bound")
		Eq(Activations, Bound, "activations after UnbindActivate")
	end, function()
		CAS:UnbindActivate(Enum.UserInputType.Keyboard, Enum.KeyCode.F)
		T:Destroy()
		Restore()
	end)
end, { covers = { "ContextActionService:BindActivate" } })
Case("ContextActionService.LocalToolEquipped", "Fires when a Tool is added as a child of the local player's Character model ... it does not fire for non-Tool children", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local Seen = {}
	local C = CAS.LocalToolEquipped:Connect(function(Equipped)
		table.insert(Seen, Equipped)
	end)
	local T = Tool()
	Try(function()
		New("Part", { Name = "NotATool", Anchored = true, CanCollide = false }, Model)
		Frames()
		Eq(#Seen, 0, "events for a Part")
		T.Parent = Model
		Frames()
		Eq(#Seen, 1, "events for the Tool")
		Eq(Seen[1], T, "toolEquipped")
	end, function()
		C:Disconnect()
		T:Destroy()
		Restore()
	end)
end)
Case("ContextActionService.LocalToolUnequipped", "Fires when a Tool is removed from the local player's Character model ... The toolUnequipped parameter is the Tool instance that was unequipped", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local Seen = {}
	local C = CAS.LocalToolUnequipped:Connect(function(Unequipped)
		table.insert(Seen, Unequipped)
	end)
	local T = Tool()
	Try(function()
		T.Parent = Model
		Frames()
		Eq(#Seen, 0, "events while equipping")
		T.Parent = workspace
		Frames()
		Eq(#Seen, 1, "events for the removed Tool")
		Eq(Seen[1], T, "toolUnequipped")
	end, function()
		C:Disconnect()
		T:Destroy()
		Restore()
	end)
end)

-- Mouse in 3D
Case("Mouse.Target", "The object in 3D space the mouse is pointing to", function()
	local Part, Restore = Wall()
	Try(function()
		Move(400, 300)
		Frames()
		Eq(Mouse.Target, Part, "Target at the middle of the window")
	end, Restore)
end)
Case("Mouse.Hit", "The position of the Hit CFrame is calculated as the point of intersection between the mouse's internal Ray and an object in 3D space. The orientation of the Hit CFrame corresponds with the direction of the UnitRay", function()
	local _, Restore = Wall()
	Try(function()
		Move(400, 300)
		Frames()
		Near((Mouse.Hit.Position - Vector3.new(0, 6, 0.5)).Magnitude, 0, "Hit on the wall's front face", 0.05)
		Near((Mouse.Hit.LookVector - Mouse.UnitRay.Direction).Magnitude, 0, "Hit.LookVector against UnitRay.Direction", 0.01)
	end, Restore)
end)
Case("Mouse.TargetSurface", "This property indicates the NormalId of the BasePart surface at which the mouse is pointing", function()
	local _, Restore = Wall()
	Try(function()
		Move(400, 300)
		Frames()
		-- (the face toward +Z, the camera's side, is NormalId.Back)
		Eq(Mouse.TargetSurface, Enum.NormalId.Back, "TargetSurface")
	end, Restore)
end)
Case("Mouse.Target", "When the mouse is not pointing at a BasePart, for example when it is pointing at the sky, Target will be nil", function()
	local _, Restore = Wall()
	Try(function()
		Move(400, 2)
		Frames()
		Eq(Mouse.Target, nil, "Target pointing above the wall")
	end, Restore)
end)
Case("Mouse.Hit", "The mouse's internal ray extends for 1,000 studs. If the mouse is not pointing at an object in 3D space (for example when pointing at the sky), this property will be 1,000 studs away from the CurrentCamera", function()
	local _, Restore = Wall()
	Try(function()
		Move(400, 2)
		Frames()
		Near((Mouse.Hit.Position - Camera.CFrame.Position).Magnitude, 10000, "distance from the camera", 1)
	end, Restore)
end, {
	studio = "Hit lies 10,000 studs out along the mouse's ray, from its start on the near plane (10,000.154 from the camera at the top-left corner of an 800 x 600 view, 10,000.174 of a 1920 x 1080 one), recording docs_input_play_6, made with our own automation tool",
})
Case("Mouse.TargetSurface", "This property isn't meaningful when the mouse is not pointing at a part, for example when the mouse is pointing at the sky. At the moment, this property is set to 'Right' under these circumstances", function()
	local _, Restore = Wall()
	Try(function()
		Move(400, 2)
		Frames()
		Eq(Mouse.TargetSurface, Enum.NormalId.Right, "TargetSurface at the sky")
	end, Restore)
end)
Case("Mouse.TargetFilter", "This property determines an object to be ignored by the mouse when calculating Hit and Target. The descendants of the object are also ignored", function()
	local Model = New("Model", { Name = "Decor" }, workspace)
	local _, Restore = Wall(Model)
	local Behind = New("Part", { Name = "Behind", Anchored = true, Size = Vector3.new(12, 12, 1), Position = Vector3.new(0, 6, -5) }, workspace)
	Try(function()
		Mouse.TargetFilter = Model
		Move(400, 300)
		Frames()
		Eq(Mouse.Target, Behind, "Target with the wall's model filtered")
		Near(Mouse.Hit.Position.Z, -4.5, "Hit on the part behind", 0.05)
	end, function()
		Mouse.TargetFilter = nil
		Behind:Destroy()
		Restore()
		Model:Destroy()
	end)
end, { covers = { "Mouse.Target", "Mouse.Hit" } })
Case("Mouse.TargetFilter", "Note that the Character of the Players.LocalPlayer is ignored by the mouse automatically", function()
	local Part, Restore = Wall()
	local _, Unrig = Character(Vector3.new(0, 6, 10))
	Try(function()
		Camera.CFrame = CFrame.lookAt(Vector3.new(0, 6, 20), Vector3.new(0, 6, 0))
		Move(400, 300)
		Frames()
		Eq(Mouse.Target, Part, "Target through the local character")
	end, function()
		Unrig()
		Restore()
	end)
end, { covers = { "Mouse.Target" } })
Case("Mouse.Hit", "Note, the roll of the Workspace.CurrentCamera is not used when calculating the orientation of the Hit CFrame", function()
	local _, Restore = Wall()
	Try(function()
		Camera.CFrame = CFrame.lookAt(Vector3.new(0, 6, 20), Vector3.new(0, 6, 0)) * CFrame.Angles(0, 0, math.rad(90))
		Move(400, 300)
		Frames()
		Near((Mouse.Hit.LookVector - Vector3.new(0, 0, -1)).Magnitude, 0, "Hit.LookVector", 0.01)
		Near(Mouse.Hit.UpVector.Y, 1, "Hit.UpVector.Y with the camera rolled 90 degrees", 0.01)
	end, Restore)
end)
Case("Mouse", "Hit, Target and TargetSurface are ReadOnly (their tags)", function()
	local Wrote = {}
	for Name, Value in { Hit = CFrame.new(), Target = workspace, TargetSurface = Enum.NormalId.Top } do
		if not WriteErrors(Mouse, Name, Value) then
			table.insert(Wrote, Name)
		end
	end
	table.sort(Wrote)
	Eq(table.concat(Wrote, " "), "", "writable")
end, { covers = { "Mouse.Hit", "Mouse.Target", "Mouse.TargetSurface" } })
Case("Mouse.Idle", "Fired during every heartbeat that the mouse isn't being passed to another mouse event", function()
	Move(300, 300)
	local Idle = Log(Mouse.Idle, {})
	local Beats = Log(game:GetService("RunService").Heartbeat, {})
	Frames(5)
	Is(#Beats >= 1, "Heartbeat fired over 5 frames")
	Is(#Idle >= 1, "Idle fired " .. #Idle .. " times over 5 still frames")
end)

-- GuiService
Case("GuiService.SelectedObject", "This property is changed by the SelectionGained and SelectionLost events", function(Gui)
	local Button = New("TextButton", { Size = UDim2.fromOffset(100, 40), Position = UDim2.fromOffset(50, 50) }, Gui)
	local Seen = {}
	Log(Button.SelectionGained, Seen, "gained")
	Log(Button.SelectionLost, Seen, "lost")
	GuiService.SelectedObject = Button
	Frames()
	Eq(GuiService.SelectedObject, Button, "SelectedObject")
	GuiService.SelectedObject = nil
	Frames()
	Eq(table.concat(Seen, " "), "gained lost", "events")
end, { covers = { "GuiObject.SelectionGained", "GuiObject.SelectionLost" } })
Case("GuiService.SelectedObject", "If you would like to determine when this property changes without tracking these events for all GUI elements, you can use the Changed event", function(Gui)
	local Button = New("TextButton", { Size = UDim2.fromOffset(100, 40), Position = UDim2.fromOffset(50, 50) }, Gui)
	local Changed = 0
	local C = GuiService.Changed:Connect(function(Name)
		if Name == "SelectedObject" then
			Changed += 1
		end
	end)
	Try(function()
		GuiService.SelectedObject = Button
		Frames()
		GuiService.SelectedObject = nil
		Frames()
		Eq(Changed, 2, "Changed(\"SelectedObject\") events")
	end, function()
		C:Disconnect()
	end)
end)
-- (which DisplaySize an 800 x 600 window is, Small by its physical size or Medium as a monitor, waits for Studio)
Case("GuiService.ViewportDisplaySize", "Read-only property which represents the physical rendering size of the viewport", function()
	Eq(typeof(GuiService.ViewportDisplaySize), "EnumItem", "type")
	Eq(GuiService.ViewportDisplaySize.EnumType, Enum.DisplaySize, "enum")
	Is(WriteErrors(GuiService, "ViewportDisplaySize", Enum.DisplaySize.Large), "writing ViewportDisplaySize errors")
end)
Case("GuiService.TopbarInset", "Returns a Rect object representing the unoccupied area between the Roblox left-most controls and the edge of the device safe area (ReadOnly)", function()
	Eq(typeof(GuiService.TopbarInset), "Rect", "type")
	Is(WriteErrors(GuiService, "TopbarInset", Rect.new(0, 0, 1, 1)), "writing TopbarInset errors")
end)
Case("GuiService.ReducedMotionEnabled", "Returns true if the player has enabled reduced motion (ReadOnly)", function()
	Eq(type(GuiService.ReducedMotionEnabled), "boolean", "type")
	Is(WriteErrors(GuiService, "ReducedMotionEnabled", true), "writing ReducedMotionEnabled errors")
end)
Case("GuiService.CoreGuiNavigationEnabled", "Toggles whether or not objects in the CoreGui can be navigated using a gamepad", function()
	local Before = GuiService.CoreGuiNavigationEnabled
	Try(function()
		Eq(type(Before), "boolean", "type")
		GuiService.CoreGuiNavigationEnabled = not Before
		Eq(Before, true, "before")
		Eq(GuiService.CoreGuiNavigationEnabled, true, "after a write of false")
	end, function()
		GuiService.CoreGuiNavigationEnabled = Before
	end)
end, { studio = "it stays true when a script writes false, recording docs_input_play_2" })

-- The Avatar Inspect Menu is core UI. Both methods have an empty return list in the API reference.
-- The client also checked a repeated user ID and invalid arguments (recordings automation/client/punch_two_distances/20261220T171741
-- and automation/server/contract_server/20261220T170407, two sessions alike each).
Case("GuiService:InspectPlayerFromUserId", "This method allows the Avatar Inspect Menu to appear showing the user that has the given UserId", function()
	for _, Id in { 1, 1, 1.5, 10000000000 } do
		Eq(select("#", GuiService:InspectPlayerFromUserId(Id)), 0, "it returns nothing for " .. Id)
	end
	local Invalid = "GuiService:InspectPlayerFromUserId - Got invalid userId."
	for _, Each in { { -1, Invalid }, { 0, Invalid }, { 2 ^ 53, Invalid }, { "x", "Unable to cast string to User" }, { nil, "Argument 1 missing or nil" } } do
		local Ok, Err = pcall(GuiService.InspectPlayerFromUserId, GuiService, Each[1])
		Is(not Ok, tostring(Each[1]) .. " fails")
		Eq(tostring(Err), Each[2], "its error")
	end
	GuiService:CloseInspectMenu()
end)
Case("GuiService:InspectPlayerFromHumanoidDescription", "This method allows the Avatar Inspect Menu to appear showing the assets listed in a HumanoidDescription object", function()
	local Description = Instance.new("HumanoidDescription")
	Eq(select("#", GuiService:InspectPlayerFromHumanoidDescription(Description, "Probe")), 0, "it returns nothing")
	local Wrong = "GuiService:InspectPlayerFromHumanoidDescription - Expected a HumanoidDescription object."
	local function Error(...)
		local Ok, Err = pcall(GuiService.InspectPlayerFromHumanoidDescription, GuiService, ...)
		return if Ok then "none" else tostring(Err)
	end
	Eq(Error(Instance.new("Part"), "Probe"), Wrong, "another object")
	Eq(Error(nil, "Probe"), Wrong, "nil for the object")
	Eq(Error(Description, nil), "Argument 2 missing or nil", "no name")
	GuiService:CloseInspectMenu()
end)

Case("GuiService:CloseInspectMenu", "This method closes the Avatar Inspect Menu, if open, when run from a LocalScript", function()
	Is(pcall(function()
		GuiService:CloseInspectMenu()
	end), "CloseInspectMenu with no menu open runs without error")
end)
Case("GuiService:DismissNotification", "Returns true when a matching notification is found and dismissed, or false when no active notification has the given notificationId", function()
	Eq(GuiService:DismissNotification("no-such-notification"), false, "an unknown id")
end)
Case("GuiService:SendNotification", "returns a unique identifier string for the notification ... If the notification was created with an OnDismiss callback, that callback is invoked", function()
	local Dismissed = 0
	local First = GuiService:SendNotification({ Title = "One", Text = "First", OnDismiss = function()
		Dismissed += 1
	end })
	local Second = GuiService:SendNotification({ Title = "Two", Text = "Second" })
	Frames()
	Eq(type(First), "string", "type")
	Is(First ~= "", "the first notification was queued")
	Is(First ~= Second, "the two ids differ")
	Eq(GuiService:DismissNotification(First), true, "DismissNotification(first)")
	Frames()
	Eq(Dismissed, 1, "OnDismiss calls")
	Eq(GuiService:DismissNotification(First), false, "DismissNotification(first) again")
	GuiService:DismissNotification(Second)
end, { covers = { "GuiService:DismissNotification" } })

-- Text typed into a focused TextBox through VirtualInput:SendTextInput: an unmodified Studio 0.751 play test printed LastInputType
-- TextInput, then one InputChanged of a TextInput InputObject (KeyCode None, Change), processed, two sessions alike (recording
-- parity/states_and_navigation/2026-12-18-181935-a6ff26)
Case("UserInputType.TextInput", "Input of Text into a text-based GuiObject. Normally this is only a TextBox", function(Gui)
	local Box = New("TextBox", { Size = UDim2.fromOffset(300, 50), Position = UDim2.fromOffset(200, 200), Text = "" }, Gui)
	Frames(3)
	local Seen = {}
	local Connections = {}
	for _, Name in { "InputBegan", "InputChanged", "InputEnded" } do
		table.insert(Connections, UIS[Name]:Connect(function(Input, Processed)
			table.insert(Seen, `{Name} {Input.UserInputType.Name} {Input.KeyCode.Name} {Input.UserInputState.Name} processed={Processed}`)
		end))
	end
	table.insert(Connections, UIS.LastInputTypeChanged:Connect(function(Type)
		table.insert(Seen, `LastInputType {Type.Name}`)
	end))
	Try(function()
		Box:CaptureFocus()
		Frames(3)
		Is(Box:IsFocused(), "the box has the focus")
		UIS:CreateVirtualInput():SendTextInput("ab")
		Frames(5)
		Eq(Box.Text, "ab", "the box's Text")
		Eq(table.concat(Seen, "; "), "LastInputType TextInput; InputChanged TextInput None Change processed=true", "what UserInputService reported")
	end, function()
		for _, Connection in Connections do
			Connection:Disconnect()
		end
		Box:ReleaseFocus()
	end)
end)

-- UserInputService:RecenterUserHeadCFrame on a desktop, with no headset (recordings parity/play_probe_107 to play_probe_114 of 2026-12-19 (a Studio play test's client, two takes alike))
Case("UserInputService:RecenterUserHeadCFrame", "This method recenters the CFrame of the VR headset to the current orientation of the headset worn by the user. This means that the headset's current orientation is set to CFrame.new()", function()
	Eq(UserInputService.VREnabled, false, "no headset")
	Eq(UserInputService:GetUserCFrame(Enum.UserCFrame.Head), CFrame.new(), "the head before")
	Eq(select("#", UserInputService:RecenterUserHeadCFrame()), 0, "it returns nothing")
	Eq(UserInputService:GetUserCFrame(Enum.UserCFrame.Head), CFrame.new(), "the head after")
	Eq(select("#", UserInputService:RecenterUserHeadCFrame()), 0, "a second call returns nothing too")
end)

-- As a Studio 0.751 client our own automation tool ran answered, two sessions alike, the same with no gamepad connected, with gamepad 1
-- connected and after it disconnected: every button, D-pad and thumbstick KeyCode gets the default controller's art under its own name,
-- a thumbstick's directions and a keyboard's keys none (recordings automation/client/glyphs_all_keys_pad/20261220T063602 and
-- sim_menu_and_glyphs/20261219T091143); GetStringForKeyCode names a gamepad's buttons by their KeyCodes, and Space " ", but gives ""
-- for ButtonUp, Down, Left, Right, Center and Back and for a thumbstick's directions (a Studio play test too, two sessions alike,
-- recording parity/glyphs_all_keys/2026-12-20-075513-f6001c for Thumbstick1Up and Thumbstick2Left; the other six
-- directions with no gamepad connected only, recording automation/client/glyphs_directions/20261220T092036)
Case("UserInputService:GetImageForKeyCode", "This method takes the requested Enum.KeyCode and returns the associated image for the currently connected gamepad device (limited to Xbox, PlayStation, and Windows)", function()
	local function Survey(State, Enabled)
		Eq(UIS.GamepadEnabled, Enabled, `GamepadEnabled {State}`)
		for _, Name in {
			"ButtonA", "ButtonB", "ButtonX", "ButtonY", "ButtonL1", "ButtonL2", "ButtonL3", "ButtonR1", "ButtonR2", "ButtonR3", "ButtonStart",
			"ButtonSelect", "DPadUp", "DPadDown", "DPadLeft", "DPadRight", "Thumbstick1", "Thumbstick2",
		} do
			Eq(UIS:GetImageForKeyCode((Enum.KeyCode :: any)[Name]), `rbxasset://textures/ui/Controls/DefaultController/{Name}@2x.png`, `{Name}'s image {State}`)
			Eq(UIS:GetStringForKeyCode((Enum.KeyCode :: any)[Name]), Name, `{Name}'s string {State}`)
		end
		for _, Name in { "ButtonUp", "ButtonDown", "ButtonLeft", "ButtonRight", "ButtonCenter", "ButtonBack" } do
			Eq(UIS:GetImageForKeyCode((Enum.KeyCode :: any)[Name]), `rbxasset://textures/ui/Controls/DefaultController/{Name}@2x.png`, `{Name}'s image {State}`)
			Eq(UIS:GetStringForKeyCode((Enum.KeyCode :: any)[Name]), "", `{Name}'s string {State}`)
		end
		local Directions = { "Thumbstick1Up", "Thumbstick2Left" }
		if State == "with no gamepad" then
			for _, Name in { "Thumbstick1Down", "Thumbstick1Left", "Thumbstick1Right", "Thumbstick2Up", "Thumbstick2Down", "Thumbstick2Right" } do
				table.insert(Directions, Name)
			end
		end
		for _, Name in Directions do
			Eq(UIS:GetImageForKeyCode((Enum.KeyCode :: any)[Name]), "", `{Name}'s image {State}`)
			Eq(UIS:GetStringForKeyCode((Enum.KeyCode :: any)[Name]), "", `{Name}'s string {State}`)
		end
		for _, Name in { "Q", "Space" } do
			Eq(UIS:GetImageForKeyCode((Enum.KeyCode :: any)[Name]), "", `{Name}'s image {State}`)
		end
		Eq(UIS:GetStringForKeyCode(Enum.KeyCode.Q), "Q", `Q's string {State}`)
		Eq(UIS:GetStringForKeyCode(Enum.KeyCode.Space), " ", `Space's string {State}`)
	end
	Survey("with no gamepad", false)
	Send({ type = "gamepad", connected = true, gamepad = 1 })
	Frames(2)
	local Ok, Message = pcall(Survey, "with gamepad 1 connected", true)
	Send({ type = "gamepad", connected = false, gamepad = 1 })
	Frames(2)
	if not Ok then
		error(Message, 0)
	end
	Survey("after it disconnected", false)
end)
