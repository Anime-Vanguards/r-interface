-- What kind of input an InputObject is, modifier keys, the preferred input, the KeyCodes of the mouse in input actions, proximity
-- prompts' input types and humanoid states, as the items of those enums are described in Roblox's reference
-- (create.roblox.com/docs/reference/engine/enums/<Enum>): a case per item, its description as the quote. A desktop client;
-- input_types_touch.luau has a touch device's.
local UIS = UserInputService :: any
local ContextActionService = game:GetService("ContextActionService")
local Player = Players.LocalPlayer
local Camera = workspace.CurrentCamera
local Any = Enum :: any

-- The inputs `Event` passes while `Body` runs, as { UserInputType, UserInputState, KeyCode, Position }
local function Heard(Event, Body)
	local Got = {}
	local C = Event:Connect(function(Input)
		table.insert(Got, { Input.UserInputType, Input.UserInputState, Input.KeyCode, Input.Position })
	end)
	local Ok, Message = pcall(Body)
	C:Disconnect()
	if not Ok then
		error(Message, 0)
	end
	return Got
end

local function Key(Name, On)
	Send({ type = "key", key = Name, down = On })
	Frames()
end

local function WithPad(Micro, Body)
	Send({ type = "gamepad", connected = true, gamepad = 1, micro = Micro })
	Frames()
	local Ok, Message = pcall(Body)
	Send({ type = "gamepad", connected = false, gamepad = 1 })
	Frames()
	if not Ok then
		error(Message, 0)
	end
end

-- Enum.UserInputType, Enum.UserInputState
Case("UserInputType.MouseButton3", "The middle mouse button", function()
	Move(300, 300)
	local Began = Heard(UIS.InputBegan, function()
		Down(300, 300, 3)
	end)
	local Held = UIS:IsMouseButtonPressed(Enum.UserInputType.MouseButton3)
	local Ended = Heard(UIS.InputEnded, function()
		Up(300, 300, 3)
	end)
	Eq(#Began, 1, "InputBegan's times")
	Eq(Began[1][1], Enum.UserInputType.MouseButton3, "InputBegan's UserInputType")
	Eq(Held, true, "IsMouseButtonPressed while it is held")
	Eq(#Ended, 1, "InputEnded's times")
	Eq(Ended[1][1], Enum.UserInputType.MouseButton3, "InputEnded's UserInputType")
	Eq(UIS:IsMouseButtonPressed(Enum.UserInputType.MouseButton3), false, "IsMouseButtonPressed once it is up")
end)
Case("UserInputType.MouseWheel", "The mouse wheel", function()
	Move(300, 300)
	local Changed = Heard(UIS.InputChanged, function()
		Send({ type = "wheel", x = 300, y = 300, notches = 1 })
		Frames()
	end)
	Eq(#Changed, 1, "InputChanged's times")
	Eq(Changed[1][1], Enum.UserInputType.MouseWheel, "its UserInputType")
	Eq(Changed[1][4].Z, 1, "its Position's Z for a notch forward")
	Eq(UIS:GetLastInputType(), Enum.UserInputType.MouseWheel, "GetLastInputType after it")
end)
Case("UserInputType.MouseMovement", "Movement of the mouse. Fires changed events each time the player's cursor position changes", function()
	Move(300, 300)
	local Changed = Heard(UIS.InputChanged, function()
		Move(320, 310)
		Move(340, 330)
	end)
	Eq(#Changed, 2, "InputChanged's times for two moves")
	Eq(Changed[1][1], Enum.UserInputType.MouseMovement, "its UserInputType")
	Eq(Changed[2][4].X - Changed[1][4].X, 20, "how far the cursor moved across")
	Eq(Changed[2][4].Y - Changed[1][4].Y, 20, "how far it moved down")
end)
-- https://create.roblox.com/docs/reference/engine/enums/UserInputType
-- https://create.roblox.com/docs/input lists Focus among the values returned by GetLastInputType.
-- https://create.roblox.com/docs/reference/engine/classes/UserInputService#GetLastInputType
Case("UserInputType.Focus", "The client regaining focus of the Roblox window.", function()
	Key("A", true)
	Key("A", false)
	Eq(UIS:GetLastInputType(), Enum.UserInputType.Keyboard, "last input before losing focus")
	Send({ type = "focus", focused = false })
	Frames()
	Is(UIS:GetLastInputType() ~= Enum.UserInputType.Focus, "losing focus is not regaining it")
	local Changes = {}
	local Connection = UIS.LastInputTypeChanged:Connect(function(Kind)
		table.insert(Changes, Kind)
	end)
	Send({ type = "focus", focused = true })
	Frames()
	Connection:Disconnect()
	Eq(UIS:GetLastInputType(), Enum.UserInputType.Focus, "last input after regaining focus")
	Eq(#Changes, 1, "one change on regain")
	Eq(Changes[1], Enum.UserInputType.Focus, "LastInputTypeChanged on regain")
	Key("A", true)
	Key("A", false)
	Eq(UIS:GetLastInputType(), Enum.UserInputType.Keyboard, "next key replaces Focus")
end)
-- The cancellation has no device, but its input must still have a state (Enum.UserInputState.None:
-- "A state that should never be seen in an experience").
Case("UserInputType.None", "When the Cancel state is sent, this object will be KeyCode.Unknown and UserInputType.None", function()
	local Got = {}
	ContextActionService:BindAction("First", function(_, State, Input)
		table.insert(Got, { State, Input.UserInputType, Input.UserInputState, Input.KeyCode })
		return Enum.ContextActionResult.Sink
	end, false, Enum.KeyCode.K)
	Key("K", true)
	ContextActionService:UnbindAction("First")
	Frames()
	local Ended = Heard(UIS.InputEnded, function()
		Key("K", false)
	end)
	Eq(#Got, 2, "press and cancellation")
	Eq(Got[1][1], Enum.UserInputState.Begin, "press")
	Eq(Got[2][1], Enum.UserInputState.Cancel, "the state once the action is unbound with K held")
	Eq(Got[2][2], Enum.UserInputType.None, "its input's UserInputType")
	Eq(Got[2][4], Enum.KeyCode.Unknown, "its input's KeyCode")
	for _, Row in Got do
		Is(Row[3] ~= Enum.UserInputState.None, "the action received an input with a state")
		Eq(Row[3], Row[1], "the input state agrees with the action")
	end
	Eq(#Ended, 1, "the physical release still arrives")
	Eq(Ended[1][3], Enum.KeyCode.K, "released key")
	Eq(Ended[1][2], Enum.UserInputState.End, "release state")
end, { covers = { "Enum.UserInputState.None", "Enum.UserInputState.Cancel" } })
Case("UserInputState.Change", "Occurs each frame an InputObject has already begun interacting with the experience and part of its state is changing. For example, movement of the mouse position, a gamepad thumbstick movement, an analog gamepad trigger button change, or screen touch point change", function()
	Move(300, 300)
	local Mouse = Heard(UIS.InputChanged, function()
		Move(320, 300)
	end)
	Eq(Mouse[1][2], Enum.UserInputState.Change, "the mouse's state as it moves")
	WithPad(false, function()
		local Stick = Heard(UIS.InputChanged, function()
			Send({ type = "stick", x = 0.5, y = 0.5, stick = 2 })
			Frames()
		end)
		Send({ type = "stick", x = 0, y = 0, stick = 2 })
		Frames()
		Eq(Stick[1][3], Enum.KeyCode.Thumbstick2, "the stick's KeyCode")
		Eq(Stick[1][2], Enum.UserInputState.Change, "its state as it moves")
	end)
end)

-- Enum.ModifierKey
for Item, Row in {
	Alt = { "LeftAlt", "RightAlt", "The Alt key (left or right Alt/Option key)" },
	Meta = { "LeftSuper", "RightSuper", "The Meta key (the Windows key on Windows, or the Command key on macOS)" },
	Shift = { "LeftShift", "RightShift", "The Shift key (left or right Shift key)" },
	Ctrl = { "LeftControl", "RightControl", "The Control key (left or right Ctrl key)" },
} do
	Case(`ModifierKey.{Item}`, Row[3], function()
		for _, Name in { Row[1], Row[2] } do
			local Seen = {}
			local C = UIS.InputBegan:Connect(function(Input)
				if Input.KeyCode == Enum.KeyCode.F then
					for _, Modifier in Any.ModifierKey:GetEnumItems() do
						Seen[Modifier.Name] = Input:IsModifierKeyDown(Modifier)
					end
				end
			end)
			Key(Name, true)
			Press("F")
			Key(Name, false)
			local With = Seen
			Seen = {}
			Press("F")
			C:Disconnect()
			for Other, Is_ in With do
				Eq(Is_, Other == Item, `IsModifierKeyDown({Other}) with {Name} held`)
			end
			Eq(Seen[Item], false, `IsModifierKeyDown({Item}) once {Name} is up`)
		end
	end, { covers = { "InputObject:IsModifierKeyDown" } })
end

-- Enum.PreferredInput
Case("PreferredInput.Gamepad", "The player has connected or most recently interacted with a gamepad", function()
	Move(200, 200)
	WithPad(false, function()
		Eq(UIS.PreferredInput, Any.PreferredInput.Gamepad, "once a gamepad is connected")
		Press("Q")
		Press("ButtonX")
		Eq(UIS.PreferredInput, Any.PreferredInput.Gamepad, "after one of its buttons")
	end)
end)
Case("PreferredInput.MicroGamepad", "The player has connected or most recently interacted with a gamepad without a thumbstick (for example, a TV remote or another limited-input gamepad), and no standard gamepad is currently connected", function()
	WithPad(true, function()
		Eq(UIS.PreferredInput, Any.PreferredInput.MicroGamepad, "once one is connected")
		Press("Q")
		Press("ButtonA")
		Eq(UIS.PreferredInput, Any.PreferredInput.MicroGamepad, "after one of its buttons")
		Send({ type = "gamepad", connected = true, gamepad = 2 })
		Frames()
		Press("ButtonA")
		local With = UIS.PreferredInput
		Send({ type = "gamepad", connected = false, gamepad = 2 })
		Frames()
		Eq(With, Any.PreferredInput.Gamepad, "after its button with a standard gamepad connected too")
		Eq(UIS.PreferredInput, Any.PreferredInput.MicroGamepad, "once the standard gamepad is gone")
	end)
end)

-- The mouse's KeyCodes in input actions
local function Action(Type, Code)
	local Context = New("InputContext", {}, PlayerGui)
	local Act = New("InputAction", { Type = Any.InputActionType[Type] }, Context) :: any
	New("InputBinding", { KeyCode = Any.KeyCode[Code] }, Act)
	Frames()
	return Act, Context
end
for Button, Row in {
	{ "MouseLeftButton", "The left mouse button, also commonly referred to as \"button 1\" on a generic mouse. Primarily used in the Input Action System" },
	{ "MouseRightButton", "The right mouse button, also commonly referred to as \"button 2\" on a generic mouse. Primarily used in the Input Action System" },
	{ "MouseMiddleButton", "The middle mouse button, also commonly referred to as \"button 3\" on a generic mouse. Primarily used in the Input Action System" },
} do
	Case(`KeyCode.{Row[1]}`, Row[2], function()
		local Act, Context = Action("Bool", Row[1])
		local States = Log(Act.StateChanged, {})
		Move(300, 300)
		for Other = 1, 3 do
			if Other ~= Button then
				Down(300, 300, Other)
				Up(300, 300, Other)
			end
		end
		local Others = #States
		Down(300, 300, Button)
		local Held = Act:GetState()
		Up(300, 300, Button)
		local After = Act:GetState()
		Context:Destroy()
		Eq(Others, 0, "StateChanged for the other two buttons")
		Eq(Held, true, "the action's state while the button is held")
		Eq(After, false, "its state once the button is up")
		Eq(#States, 2, "StateChanged's times")
	end)
end
Case("KeyCode.MouseWheel", "The scroll delta (change) of a mouse wheel. Primarily used in the Input Action System, returning a velocity in scroll units per second (where one scroll unit is approximately equivalent to a standard mouse wheel notch) under a Direction1D action type", function()
	local Act, Context = Action("Direction1D", "MouseWheel")
	local States = Log(Act.StateChanged, {})
	Move(300, 300)
	Send({ type = "wheel", x = 300, y = 300, notches = 1 })
	Frames(3)
	Send({ type = "wheel", x = 300, y = 300, notches = -2 })
	Frames(3)
	Context:Destroy()
	Is(#States >= 3, "StateChanged fires for each turn (" .. #States .. ")")
	Near(States[1][1], 60, "a notch forward in a 60th of a second", 0.01)
	Near(States[2][1], 0, "once the wheel rests", 0.01)
	Near(States[3][1], -120, "two notches back in a 60th of a second", 0.01)
end)
Case("KeyCode.MousePosition", "The position of a mouse in the viewport. Primarily used in the Input Action System", function()
	local Act, Context = Action("ViewportPosition", "MousePosition")
	Move(321, 234)
	local One = Act:GetState()
	Move(100, 420)
	local Two = Act:GetState()
	Context:Destroy()
	Near(One, Vector2.new(321, 234), "the action's state after a move")
	Near(Two, Vector2.new(100, 420), "its state after the next")
end, { covers = { "Enum.InputActionType.ViewportPosition" } })
Case("KeyCode.MouseDelta", "The movement delta (change) of the mouse cursor. Primarily used in the Input Action System, returning a velocity in pixels per second under a Direction2D action type", function()
	local Act, Context = Action("Direction2D", "MouseDelta")
	Move(300, 300)
	Frames(2)
	local States = Log(Act.StateChanged, {})
	Move(305, 298)
	Frames(2)
	Context:Destroy()
	Is(#States >= 2, "StateChanged fires for a move and once it ends (" .. #States .. ")")
	Near(math.abs(States[1][1].X), 300, "5 px across in a 60th of a second", 0.1)
	Near(math.abs(States[1][1].Y), 120, "2 px up in a 60th of a second", 0.1)
	Near(States[#States][1], Vector2.zero, "once the mouse rests")
end)
for _, Row in {
	{ "Thumbstick1Up", 1, 0, 1, "Up vector on the gamepad primary thumbstick. Primarily used in the Input Action System" },
	{ "Thumbstick1Down", 1, 0, -1, "Down vector on the gamepad primary thumbstick. Primarily used in the Input Action System" },
	{ "Thumbstick1Left", 1, -1, 0, "Left vector on the gamepad primary thumbstick. Primarily used in the Input Action System" },
	{ "Thumbstick1Right", 1, 1, 0, "Right vector on the gamepad primary thumbstick. Primarily used in the Input Action System" },
	{ "Thumbstick2Up", 2, 0, 1, "Up vector on the gamepad secondary thumbstick. Primarily used in the Input Action System" },
	{ "Thumbstick2Down", 2, 0, -1, "Down vector on the gamepad secondary thumbstick. Primarily used in the Input Action System" },
	{ "Thumbstick2Left", 2, -1, 0, "Left vector on the gamepad secondary thumbstick. Primarily used in the Input Action System" },
	{ "Thumbstick2Right", 2, 1, 0, "Right vector on the gamepad secondary thumbstick. Primarily used in the Input Action System" },
} do
	local Code, Stick, X, Y = Row[1], Row[2], Row[3], Row[4]
	Case(`KeyCode.{Code}`, Row[5], function()
		WithPad(false, function()
			local Context = New("InputContext", {}, PlayerGui)
			local Act = New("InputAction", { Type = Any.InputActionType.Direction1D }, Context) :: any
			New("InputBinding", { Up = Any.KeyCode[Code] }, Act)
			Frames()
			local Got = {}
			for _, Push in { { X, Y }, { X * 0.5, Y * 0.5 }, { -X, -Y }, { Y, X }, { 0, 0 } } do
				Send({ type = "stick", x = Push[1], y = Push[2], stick = Stick })
				Frames()
				table.insert(Got, Act:GetState())
			end
			Send({ type = "stick", x = X, y = Y, stick = 3 - Stick })
			Frames()
			local Other = Act:GetState()
			Send({ type = "stick", x = 0, y = 0, stick = 3 - Stick })
			Frames()
			Context:Destroy()
			Near(Got[1], 1, "the action's state with the stick pushed that way")
			Near(Got[2], 0.5, "half that way")
			Near(Got[3], 0, "the other way")
			Near(Got[4], 0, "across it")
			Near(Got[5], 0, "at rest")
			Near(Other, 0, "with the other stick pushed that way")
		end)
	end)
end

-- Enum.ProximityPromptInputType: what PromptShown passes
local function Shown(Body)
	local Before, BeforeType, BeforeFrame = Player.Character, Camera.CameraType, Camera.CFrame
	local Model = New("Model", { Name = "Rig" }, workspace)
	New("Humanoid", { RequiresNeck = false }, Model)
	for _, Name in { "HumanoidRootPart", "Head", "Torso" } do
		New("Part", { Name = Name, Anchored = true, CanCollide = false, Size = Vector3.new(1, 1, 1), Position = Vector3.new(0, 3, 6) }, Model)
	end
	Model.PrimaryPart = Model:FindFirstChild("HumanoidRootPart")
	Player.Character = Model
	Camera.CameraType = Enum.CameraType.Scriptable
	local Wall = New("Part", { Name = "Wall", Anchored = true, Size = Vector3.new(12, 12, 1), Position = Vector3.new(0, 6, 0) }, workspace)
	Camera.CFrame = CFrame.lookAt(Vector3.new(0, 6, 20), Vector3.new(0, 6, 0))
	local Got = {}
	local Ok, Message = pcall(function()
		Body()
		local Prompt = New("ProximityPrompt", { RequiresLineOfSight = false }, Wall) :: any
		Log(Prompt.PromptShown, Got)
		Frames(10)
	end)
	Wall:Destroy()
	Player.Character = Before
	Model:Destroy()
	Camera.CameraType = BeforeType
	Camera.CFrame = BeforeFrame
	Frames()
	if not Ok then
		error(Message, 0)
	end
	Eq(#Got, 1, "PromptShown's times")
	return Got[1][1]
end
Case("ProximityPromptInputType.Keyboard", "The player is using keyboard and mouse input", function()
	Eq(Shown(function()
		Press("Q")
	end), Any.ProximityPromptInputType.Keyboard, "PromptShown's inputType")
end)
Case("ProximityPromptInputType.Gamepad", "The player is using a gamepad controller", function()
	WithPad(false, function()
		Eq(Shown(function()
			Press("ButtonY")
		end), Any.ProximityPromptInputType.Gamepad, "PromptShown's inputType")
		Eq(Shown(function()
			Press("ButtonY")
			Send({ type = "focus", focused = false })
			Frames()
			Send({ type = "focus", focused = true })
			Frames()
			Eq(UIS:GetLastInputType(), Enum.UserInputType.Focus, "regaining focus after a gamepad button")
			Eq(UIS.PreferredInput, Enum.PreferredInput.Gamepad, "preferred device after regaining focus")
		end), Any.ProximityPromptInputType.Gamepad, "prompt device after regaining focus")
	end)
	Press("Q")
end)

-- Enum.HumanoidStateType: a rig that stands free on a floor
local function Standing(At)
	local Model = New("Model", { Name = "Standing" })
	local function Limb(Name, Size, Offset)
		return New("Part", { Name = Name, Size = Size, Position = At + Offset, CanCollide = Name == "Torso" or Name == "Head" }, Model)
	end
	local Root = Limb("HumanoidRootPart", Vector3.new(2, 2, 1), Vector3.new(0, 3, 0))
	Root.Transparency = 1
	for Name, Row in {
		Torso = { Vector3.new(2, 2, 1), Vector3.new(0, 3, 0) },
		Head = { Vector3.new(2, 1, 1), Vector3.new(0, 4.5, 0) },
		["Left Leg"] = { Vector3.new(1, 2, 1), Vector3.new(-0.5, 1, 0) },
		["Right Leg"] = { Vector3.new(1, 2, 1), Vector3.new(0.5, 1, 0) },
	} do
		New("WeldConstraint", { Part0 = Root, Part1 = Limb(Name, Row[1], Row[2]) }, Root)
	end
	Model.PrimaryPart = Root
	New("Part", { Name = "Floor", Anchored = true, Size = Vector3.new(60, 1, 60), Position = At - Vector3.new(0, 0.5, 0) }, Model)
	local Humanoid = New("Humanoid", { RequiresNeck = false }, Model) :: any
	Model.Parent = workspace
	Frames(30)
	return Model, Humanoid, Root
end
local function State(Item, Quote, Body, Known)
	Case(`HumanoidStateType.{Item}`, Quote, function()
		local Model, Humanoid, Root = Standing(Vector3.new(600, 500, 0))
		-- (the local player's character: a client steps the humanoid it moves)
		local Before = Player.Character
		Player.Character = Model
		Frames(5)
		local Ok, Message = pcall(Body, Humanoid, Root, Model)
		Player.Character = Before
		Model:Destroy()
		Frames()
		if not Ok then
			error(Message, 0)
		end
	end, { line = debug.info(2, "l"), known = Known })
end
State("Landed", "The Humanoid touched the ground after a Freefall. This state lasts only briefly", function(Humanoid, Root, Model)
	local States = {}
	Humanoid.StateChanged:Connect(function(_, Now)
		table.insert(States, Now.Name)
	end)
	-- (the root alone: the rig's floor is in its model)
	Root.CFrame += Vector3.new(0, 12, 0)
	Frames(150)
	local Fell, Landed = table.find(States, "Freefall"), table.find(States, "Landed")
	Is(Fell ~= nil and Landed ~= nil and Landed > Fell, "Landed comes after Freefall (" .. table.concat(States, ", ") .. ")")
	Is(Humanoid:GetState() ~= Enum.HumanoidStateType.Landed, "it is left again within the two seconds")
end)
State("Physics", "The Humanoid doesn't apply any force on its own and will not automatically transition to any other state. This state has to be set and unset manually using Humanoid:ChangeState()", function(Humanoid, Root)
	Humanoid:ChangeState(Enum.HumanoidStateType.Physics)
	Humanoid:Move(Vector3.xAxis)
	local From = Root.Position
	Frames(120)
	Eq(Humanoid:GetState(), Enum.HumanoidStateType.Physics, "its state two seconds after ChangeState")
	Near(Root.Position.X, From.X, "where it is after two seconds of Move, which drives it nowhere", 0.5)
	Humanoid:ChangeState(Enum.HumanoidStateType.GettingUp)
	Frames()
	Is(Humanoid:GetState() ~= Enum.HumanoidStateType.Physics, "ChangeState takes it out again")
end)
-- (Flying, None and RunningNoPhysics: what a Roblox Studio 0.751 client our own automation tool ran did with the player's own
-- character standing on a floor, two sessions alike, recording automation/client/humanoid_states/20261218T154603. It stepped about 60
-- frames a second, as these cases do: ChangeState(Flying) entered Flying and left it again before 0.05 s, and the state read Running
-- then and at 2 s; ChangeState(None) and ChangeState(RunningNoPhysics) changed nothing, no StateChanged, Running throughout)
local function Changed(Humanoid, To)
	local States = {}
	local Connection = Humanoid.StateChanged:Connect(function(Old, New)
		table.insert(States, `{Old.Name}>{New.Name}`)
	end)
	Eq(Humanoid:GetState(), Enum.HumanoidStateType.Running, "its state before ChangeState")
	Humanoid:ChangeState(To)
	Frames(3)
	local Soon = Humanoid:GetState()
	Frames(117)
	Connection:Disconnect()
	return table.concat(States, ", "), Soon, Humanoid:GetState()
end
State("Flying", "When set, the Humanoid won't be animated, as with the Humanoid.PlatformStand property. This state lasts as long as the player flies", function(Humanoid)
	local States, Soon, Later = Changed(Humanoid, Enum.HumanoidStateType.Flying)
	Eq(States, "Running>Flying, Flying>Running", "the states StateChanged reports over two seconds")
	Eq(Soon, Enum.HumanoidStateType.Running, "its state 0.05 s after ChangeState")
	Eq(Later, Enum.HumanoidStateType.Running, "its state two seconds after")
end)
for Item, Quote in {
	None = "Unusable placeholder in case an unknown state gets triggered internally",
	RunningNoPhysics = "(Deprecated) Currently running and not near other physical objects",
} do
	State(Item, Quote, function(Humanoid)
		local States, Soon, Later = Changed(Humanoid, Enum.HumanoidStateType[Item])
		Eq(States, "", "the states StateChanged reports over two seconds")
		Eq(Soon, Enum.HumanoidStateType.Running, "its state 0.05 s after ChangeState")
		Eq(Later, Enum.HumanoidStateType.Running, "its state two seconds after")
	end)
end
-- (Swimming: the same client with the character standing on a floor, a 40-stud block of Terrain water filled around its root, two
-- sessions alike, recording automation/client/humanoid_states_water/20261218T163533: StateChanged Running>Swimming, Swimming at 0.25 s
-- and still at 3 s)
State("Swimming", "The Humanoid is currently swimming in Terrain water", function(Humanoid, Root)
	local States = {}
	local Connection = Humanoid.StateChanged:Connect(function(Old, New)
		table.insert(States, `{Old.Name}>{New.Name}`)
	end)
	Eq(Humanoid:GetState(), Enum.HumanoidStateType.Running, "its state before the water")
	local At = Root.Position
	workspace.Terrain:FillBlock(CFrame.new(At), Vector3.new(40, 40, 40), Enum.Material.Water)
	local Ok, Message = pcall(function()
		Frames(15)
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.Swimming, "its state 0.25 s after the water")
		Frames(165)
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.Swimming, "its state 3 s after")
		Eq(table.concat(States, ", "), "Running>Swimming", "the states StateChanged reports")
	end)
	Connection:Disconnect()
	workspace.Terrain:FillBlock(CFrame.new(At), Vector3.new(40, 40, 40), Enum.Material.Air)
	if not Ok then
		error(Message, 0)
	end
end)
State("Seated", "The Humanoid is currently sitting in a Seat or VehicleSeat. Check the Humanoid.Sit property", function(Humanoid)
	local Got = Log(Humanoid.Seated, {})
	Humanoid.Sit = true
	Frames(5)
	Eq(Humanoid:GetState(), Enum.HumanoidStateType.Seated, "its state while Sit is true")
	Is(#Got >= 1 and Got[1][1] == true, "Seated fires as it sits down")
	Humanoid.Sit = false
	Frames(5)
	Is(Humanoid:GetState() ~= Enum.HumanoidStateType.Seated, "its state is another one once Sit is false")
	Is(Got[#Got][1] == false, "Seated fires as it gets up")
end)
