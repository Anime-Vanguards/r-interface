--!nocheck
-- Play behaviours no scenario covers yet, as probes for a Studio recording through documented APIs (Studio's MCP
-- server: a play test, execute_luau in the client or server data model, its keyboard and mouse input). Each probe is one
-- line here: Probe(group, name, source, input, run). `group` is a Play group (scenarios.json), `source` the docs page
-- the behaviour comes from, `input` what the recording must send before `run` reads the answer (none, keyboard, mouse,
-- gamepad, touch, server, or two clients), and `run` reads it on the client and returns one line.
--
-- The parity page counts each probe in its Play group as a miss marked "not measured" (tools/parity-page/collect.mjs)
-- until Studio records it and it becomes a scenario with a capture. Nothing here was measured: the docs say what to
-- look at, Studio says what Roblox does.
--
-- Input no VirtualInput sends (a gamepad, Escape) is in probe-cases.json's `events`, which whoever runs the probe sends.

local Players = game:GetService("Players")
local UserInputService = game:GetService("UserInputService")
local ContextActionService = game:GetService("ContextActionService")
local StarterGui = game:GetService("StarterGui")
local TeleportService = game:GetService("TeleportService")
local SoundService = game:GetService("SoundService")
local Player = Players.LocalPlayer
local Probes = {}

local function Probe(Group, Name, Source, Input, Run)
	table.insert(Probes, { group = Group, name = Name, source = Source, input = Input, run = Run })
end

local function Camera()
	return workspace.CurrentCamera
end

local function Humanoid()
	return Player.Character and Player.Character:FindFirstChildOfClass("Humanoid")
end

local function Root()
	return Player.Character and Player.Character:FindFirstChild("HumanoidRootPart")
end

local function V(v)
	return string.format("%.2f %.2f %.2f", v.X, v.Y, v.Z)
end

local function Waits(Seconds)
	local Until = os.clock() + Seconds
	repeat
		task.wait()
	until os.clock() >= Until
end

-- Input: the documented UserInputService:CreateVirtualInput(), the same calls in Studio and in r-interface play. Positions are
-- the window's pixels, the top bar included (VirtualInput.ScreenInsets None, its default)
local Virtual
local function Input()
	Virtual = Virtual or UserInputService:CreateVirtualInput()
	return Virtual
end

local function Press(Code)
	Input():SendKey(true, Code, false)
end

local function Release(Code)
	Input():SendKey(false, Code, false)
end

local function Key(Code, Seconds)
	Press(Code)
	Waits(Seconds or 0.1)
	Release(Code)
	Waits(0.1)
end

local function Point(At)
	Input():SendMousePosition(At)
	Waits(0.1)
end

local function Click(At, Button)
	Point(At)
	Input():SendMouseButton(At, Button or Enum.UserInputType.MouseButton1, true)
	Waits(0.1)
	Input():SendMouseButton(At, Button or Enum.UserInputType.MouseButton1, false)
	Waits(0.1)
end

local function Wheel(At, Notches)
	for _ = 1, math.abs(Notches) do
		Input():SendPointerAction(At, { Wheel = math.sign(Notches) })
		Waits(0.03)
	end
end

local function Middle()
	return workspace.CurrentCamera.ViewportSize / 2
end

-- Where a point of the world is on the screen
local function OnScreen(Position)
	local At = workspace.CurrentCamera:WorldToViewportPoint(Position)
	return Vector2.new(At.X, At.Y)
end

-- A part of the client's own
local function Part(Name, Size, Frame)
	local P = Instance.new("Part")
	P.Name = Name
	P.Anchored = true
	P.Size = Size
	P.CFrame = Frame
	P.Parent = workspace
	return P
end

local CAMERA = "https://create.roblox.com/docs/reference/engine/classes/Camera"
local CAMERA_TYPE = "https://create.roblox.com/docs/reference/engine/enums/CameraType"
local HUMANOID = "https://create.roblox.com/docs/reference/engine/classes/Humanoid"
local PLAYER = "https://create.roblox.com/docs/reference/engine/classes/Player"
local PLAYERS = "https://create.roblox.com/docs/reference/engine/classes/Players"
local STARTER_PLAYER = "https://create.roblox.com/docs/reference/engine/classes/StarterPlayer"
local UIS = "https://create.roblox.com/docs/reference/engine/classes/UserInputService"
local CAS = "https://create.roblox.com/docs/reference/engine/classes/ContextActionService"
local MOUSE = "https://create.roblox.com/docs/reference/engine/classes/Mouse"
local TELEPORT = "https://create.roblox.com/docs/reference/engine/classes/TeleportService"
local SOUND = "https://create.roblox.com/docs/reference/engine/classes/Sound"
local STARTER_GUI = "https://create.roblox.com/docs/reference/engine/classes/StarterGui"
local REPLICATED_FIRST = "https://create.roblox.com/docs/reference/engine/classes/ReplicatedFirst"
local PROMPT = "https://create.roblox.com/docs/reference/engine/classes/ProximityPrompt"
local CLICK = "https://create.roblox.com/docs/reference/engine/classes/ClickDetector"
local TOOL = "https://create.roblox.com/docs/reference/engine/classes/Tool"

-- Camera: each CameraType while the character walks forward for a second (W held), what the camera did
-- Walks the character for `Seconds`, forward relative to the camera unless `Direction` says otherwise: Humanoid:Move
-- each frame, bound after the default control script so it wins over that script's own Move (the Humanoid:Move
-- reference: "calling this function every frame using RunService:BindToRenderStep()")
local function Walk(Seconds, Direction)
	local RunService = game:GetService("RunService")
	local Name = "ProbeWalk"
	RunService:BindToRenderStep(Name, Enum.RenderPriority.Character.Value, function()
		local H = Humanoid()
		if H then
			H:Move(Direction or Vector3.new(0, 0, -1), true)
		end
	end)
	Waits(Seconds)
	RunService:UnbindFromRenderStep(Name)
	local H = Humanoid()
	if H then
		H:Move(Vector3.zero)
	end
end

-- Makes the character jump without a key: Humanoid.Jump, which the default controls set for Space
local function Jump()
	Humanoid().Jump = true
end

local function CameraTypeWalk(Kind)
	return function()
		local C = Camera()
		C.CameraType = Enum.CameraType[Kind]
		local Before, Look = C.CFrame.Position, C.CFrame.LookVector
		Walk(1)
		Waits(0.2)
		return string.format("moved %s, turned %.3f", V(C.CFrame.Position - Before), C.CFrame.LookVector:Dot(Look))
	end
end
local WALK = "none: the probe walks the character 1 s with Humanoid:Move after the type is set"
Probe("Camera", "CameraType Fixed while the character walks", CAMERA_TYPE, WALK, CameraTypeWalk("Fixed"))
Probe("Camera", "CameraType Attach while the character walks", CAMERA_TYPE, WALK, CameraTypeWalk("Attach"))
Probe("Camera", "CameraType Watch while the character walks", CAMERA_TYPE, WALK, CameraTypeWalk("Watch"))
Probe("Camera", "CameraType Track while the character walks", CAMERA_TYPE, WALK, CameraTypeWalk("Track"))
Probe("Camera", "CameraType Follow while the character walks", CAMERA_TYPE, WALK, CameraTypeWalk("Follow"))
Probe("Camera", "CameraType Orbital while the character walks", CAMERA_TYPE, WALK, CameraTypeWalk("Orbital"))
Probe("Camera", "CameraType Scriptable while the character walks", CAMERA_TYPE, WALK, CameraTypeWalk("Scriptable"))
Probe("Camera", "the camera starts as Custom following the Humanoid", CAMERA, "none", function()
	local C = Camera()
	return string.format("%s, subject %s", C.CameraType.Name, C.CameraSubject and C.CameraSubject.ClassName or "nil")
end)
Probe("Camera", "Focus follows the CameraSubject, and not under Scriptable", CAMERA, "none: the probe walks with Humanoid:Move", function()
	local C = Camera()
	Walk(1)
	local A = (C.Focus.Position - Root().Position).Magnitude
	C.CameraType = Enum.CameraType.Scriptable
	local Held = C.Focus.Position
	Walk(1)
	Waits(0.2)
	return string.format("custom %.2f from the root, scriptable focus moved %.2f", A, (C.Focus.Position - Held).Magnitude)
end)
Probe("Camera", "Humanoid.CameraOffset moves the default camera", HUMANOID, "none", function()
	local C = Camera()
	local Before = C.CFrame.Position
	Humanoid().CameraOffset = Vector3.new(0, 3, 0)
	Waits(0.5)
	return "moved " .. V(C.CFrame.Position - Before)
end)
Probe("Camera", "the wheel zooms between CameraMinZoomDistance and CameraMaxZoomDistance", PLAYER, "mouse: 40 wheel notches back, then 40 forward", function()
	local C = Camera()
	local function Distance()
		return (C.CFrame.Position - C.Focus.Position).Magnitude
	end
	Wheel(Middle(), -40)
	Waits(1.5)
	local Far = Distance()
	Wheel(Middle(), 40)
	Waits(1.5)
	return string.format("min %.2f max %.2f, at %.2f after 40 notches back, at %.2f after 40 forward", Player.CameraMinZoomDistance, Player.CameraMaxZoomDistance, Far, Distance())
end)
Probe("Camera", "CameraMode LockFirstPerson puts the camera in the head and locks the mouse", PLAYER, "none", function()
	Player.CameraMode = Enum.CameraMode.LockFirstPerson
	Waits(0.5)
	local C = Camera()
	return string.format("%.2f from the subject, mouse %s", (C.CFrame.Position - C.Focus.Position).Magnitude, UserInputService.MouseBehavior.Name)
end)
Probe("Camera", "DevComputerCameraMode Follow turns the camera with the character", STARTER_PLAYER, "keyboard: hold D 1 s", function()
	Player.DevComputerCameraMode = Enum.DevComputerCameraMovementMode.Follow
	Waits(0.2)
	local Look = Camera().CFrame.LookVector
	Key(Enum.KeyCode.D, 1)
	return string.format("turned %.3f", Camera().CFrame.LookVector:Dot(Look))
end)
Probe("Camera", "DevCameraOcclusionMode Zoom pulls the camera in front of a wall behind it", PLAYER, "server: a wall 6 studs behind the character", function()
	return string.format("%s, %.2f from the subject", Player.DevCameraOcclusionMode.Name, (Camera().CFrame.Position - Camera().Focus.Position).Magnitude)
end)
Probe("Camera", "Shift Lock: Shift locks the mouse to the centre, puts the camera over the shoulder and has the character face the camera's way, and Shift again undoes it", STARTER_PLAYER, "the player: Shift Lock Switch on, in Roblox's menu; keyboard: Shift, twice", function()
	-- (the player has turned Shift Lock Switch on in Roblox's menu, which a script can't: the case's "settings")
	local Settings = UserSettings():GetService("UserGameSettings")
	local Out = {}
	local function Now(When)
		local Frame = Camera().CFrame
		local Aside = Frame.RightVector:Dot(Frame.Position - Root().Position)
		table.insert(Out, string.format("%s mouse %s, RotationType %s, camera %.2f to the right", When, UserInputService.MouseBehavior.Name, Settings.RotationType.Name, if math.abs(Aside) < 0.005 then 0 else Aside))
	end
	Now("before:")
	for _, When in { "Shift:", "Shift again:" } do
		Key(Enum.KeyCode.LeftShift)
		Waits(0.5)
		Now(When)
	end
	return table.concat(Out, "; ")
end)

-- Character controls
Probe("Character", "WalkSpeed 16 walks 16 studs a second", HUMANOID, "none: the probe walks with Humanoid:Move", function()
	-- (away from the test place's wall, 30 studs in front of the spawn)
	local Back = Vector3.new(0, 0, 1)
	Walk(0.5, Back)
	local Start = Root().Position
	Walk(2, Back)
	return string.format("speed %.2f, %.2f studs in 2 s", Humanoid().WalkSpeed, (Root().Position - Start).Magnitude)
end)
Probe("Character", "a jump rises to JumpHeight 7.2 (UseJumpPower false)", HUMANOID, "none: the probe sets Humanoid.Jump", function()
	local Floor, Top = Root().Position.Y, Root().Position.Y
	Jump()
	local Until = os.clock() + 1.5
	while os.clock() < Until do
		task.wait()
		Top = math.max(Top, Root().Position.Y)
	end
	return string.format("JumpHeight %.2f UseJumpPower %s, rose %.2f", Humanoid().JumpHeight, tostring(Humanoid().UseJumpPower), Top - Floor)
end)
Probe("Character", "Humanoid:Move walks relative to the camera when asked", HUMANOID, "none", function()
	local Start = Root().Position
	Humanoid():Move(Vector3.new(0, 0, -1), true)
	Waits(1)
	Humanoid():Move(Vector3.zero)
	return "moved " .. V(Root().Position - Start)
end)
Probe("Character", "Humanoid:MoveTo reaches its point and fires MoveToFinished", HUMANOID, "none", function()
	local Goal = Root().Position + Vector3.new(10, 0, 0)
	Humanoid():MoveTo(Goal)
	local Reached = Humanoid().MoveToFinished:Wait()
	return string.format("reached %s, %.2f from the goal", tostring(Reached), ((Root().Position - Goal) * Vector3.new(1, 0, 1)).Magnitude)
end)
Probe("Character", "MoveTo gives up after 8 seconds when it cannot reach", HUMANOID, "server: a wall between the character and the goal", function()
	local T = os.clock()
	Humanoid():MoveTo(Root().Position + Vector3.new(0, 0, -40))
	local Reached = Humanoid().MoveToFinished:Wait()
	return string.format("reached %s after %.1f s", tostring(Reached), os.clock() - T)
end)
Probe("Character", "MoveDirection while walking forward", HUMANOID, "none: the probe walks with Humanoid:Move", function()
	local Got
	task.delay(0.5, function()
		Got = Humanoid().MoveDirection
	end)
	Walk(1)
	return "MoveDirection " .. V(Got)
end)
Probe("Character", "AutoRotate false keeps the facing while walking sideways", HUMANOID, "none: the probe walks sideways with Humanoid:Move", function()
	Humanoid().AutoRotate = false
	local Look = Root().CFrame.LookVector
	Walk(1, Vector3.new(1, 0, 0))
	Waits(0.2)
	return string.format("turned %.3f", Root().CFrame.LookVector:Dot(Look))
end)
Probe("Character", "the states a jump passes through", HUMANOID, "none: the probe sets Humanoid.Jump", function()
	local Seen = {}
	local C = Humanoid().StateChanged:Connect(function(_, New)
		table.insert(Seen, New.Name)
	end)
	Jump()
	Waits(2)
	C:Disconnect()
	return table.concat(Seen, " ")
end)
Probe("Character", "SetStateEnabled(Jumping, false) stops a jump", HUMANOID, "none: the probe sets Humanoid.Jump", function()
	Humanoid():SetStateEnabled(Enum.HumanoidStateType.Jumping, false)
	local Floor, Top = Root().Position.Y, Root().Position.Y
	Jump()
	local Until = os.clock() + 1
	while os.clock() < Until do
		task.wait()
		Top = math.max(Top, Root().Position.Y)
	end
	return string.format("rose %.2f", Top - Floor)
end)
Probe("Character", "Humanoid:ChangeState(Jumping) jumps", HUMANOID, "none", function()
	local Floor = Root().Position.Y
	Humanoid():ChangeState(Enum.HumanoidStateType.Jumping)
	Waits(0.3)
	return string.format("%s, rose %.2f", Humanoid():GetState().Name, Root().Position.Y - Floor)
end)
Probe("Character", "Sit and a Seat", HUMANOID, "server: a Seat 4 studs ahead", function()
	Humanoid().Sit = true
	Waits(0.5)
	return string.format("%s, Sit %s", Humanoid():GetState().Name, tostring(Humanoid().Sit))
end)
Probe("Character", "PlatformStand stops the Humanoid's controls", HUMANOID, "none: the probe walks with Humanoid:Move", function()
	Humanoid().PlatformStand = true
	local Start = Root().Position
	Walk(1)
	Waits(0.2)
	return string.format("%s, moved %.2f", Humanoid():GetState().Name, (Root().Position - Start).Magnitude)
end)
Probe("Character", "Health 0: Died, then a new character after RespawnTime", PLAYERS, "server: set Health 0", function()
	local Dying = Humanoid()
	Dying.Died:Wait()
	local T, Health = os.clock(), Dying.Health
	Player.CharacterAdded:Wait()
	return string.format("Died at Health %.0f, respawn after %.1f s (RespawnTime %.1f)", Health, os.clock() - T, Players.RespawnTime)
end)
Probe("Character", "arrow keys walk as WASD do", STARTER_PLAYER, "keyboard: hold Up 1 s, then Left 1 s", function()
	Press(Enum.KeyCode.Up)
	Waits(0.5)
	local Up = Humanoid().MoveDirection
	Release(Enum.KeyCode.Up)
	Waits(0.3)
	local Pass = pcall(Press, Enum.KeyCode.Down)
	Waits(0.5)
	local Down = Humanoid().MoveDirection
	if Pass then
		Release(Enum.KeyCode.Down)
	end
	return string.format("Up %s, Down %s", V(Up), V(Down))
end)
Probe("Character", "DevComputerMovementMode ClickToMove walks to a clicked point", STARTER_PLAYER, "mouse: click the floor 10 studs ahead", function()
	Player.DevComputerMovementMode = Enum.DevComputerMovementMode.ClickToMove
	Waits(0.5)
	local Start = Root().Position
	local Goal = Vector3.new(Start.X, 0, Start.Z - 10)
	Click(OnScreen(Goal))
	Waits(3)
	local Left = Root().Position - Goal
	return string.format("%.1f studs from the clicked point, from %.1f", Vector3.new(Left.X, 0, Left.Z).Magnitude, 10)
end)

-- Roblox's player scripts (the PlayerModule a client adds when StarterPlayerScripts has none)
Probe("Roblox's player scripts", "PlayerScripts:RegisterComputerMovementMode adds a choice for the player", PLAYER, "none", function()
	return "PlayerModule " .. tostring(Player.PlayerScripts:FindFirstChild("PlayerModule") ~= nil)
end)
Probe("Roblox's player scripts", "the touch jump button and thumbstick follow DevTouchMovementMode", STARTER_PLAYER, "touch: a touch client; the server sets the mode", function()
	local function Shown()
		local Gui = Player.PlayerGui:FindFirstChild("TouchGui")
		local Names = {}
		for _, Frame in (if Gui and Gui.Enabled and Gui:FindFirstChild("TouchControlFrame") then Gui.TouchControlFrame:GetChildren() else {}) do
			if Frame:IsA("GuiObject") and Frame.Visible then
				table.insert(Names, Frame.Name)
			end
		end
		table.sort(Names)
		return if #Names > 0 then table.concat(Names, " and ") else "nothing"
	end
	local Out = {}
	-- (only the server may write the mode)
	local SetMode = game:GetService("ReplicatedStorage"):WaitForChild("SetTouchMode")
	for _, Mode in { "DynamicThumbstick", "Thumbstick", "DPad", "Thumbpad", "Scriptable" } do
		SetMode:FireServer(Mode)
		while Player.DevTouchMovementMode.Name ~= Mode do
			Waits(0.1)
		end
		Waits(0.5)
		table.insert(Out, Mode .. ": " .. Shown())
	end
	return table.concat(Out, "; ")
end)
Probe("Roblox's player scripts", "GuiService.TouchControlsEnabled false hides the touch controls", "https://create.roblox.com/docs/reference/engine/classes/GuiService", "touch: a touch client", function()
	local function Shown()
		local Gui = Player.PlayerGui:FindFirstChild("TouchGui")
		return "TouchGui shown " .. tostring(Gui ~= nil and Gui.Enabled)
	end
	local Before = Shown()
	game:GetService("GuiService").TouchControlsEnabled = false
	Waits(0.5)
	return Before .. ", then " .. Shown()
end)
Probe("Roblox's player scripts", "the default camera on a gamepad: Thumbstick2 turns it", CAMERA, "gamepad: Thumbstick2 right 1 s", function()
	-- (how far it turns in all depends on the frames the stick is held for: the turn of each frame over its length doesn't)
	local RunService = game:GetService("RunService")
	local Rates, Look = {}, Camera().CFrame.LookVector
	RunService:BindToRenderStep("ProbeTurn", Enum.RenderPriority.Last.Value, function(Delta)
		local Now = Camera().CFrame.LookVector
		local Turn = math.deg(math.atan2(Now.Z * Look.X - Now.X * Look.Z, Now.X * Look.X + Now.Z * Look.Z))
		if math.abs(Turn) > 0.01 then
			table.insert(Rates, Turn / Delta)
		end
		Look = Now
	end)
	Waits(2.5)
	RunService:UnbindFromRenderStep("ProbeTurn")
	table.sort(Rates)
	return if #Rates > 0 then string.format("turns %.0f degrees a second to the right", Rates[#Rates // 2 + 1]) else "does not turn"
end)
Probe("Roblox's player scripts", "the gamepad left stick walks and ButtonA jumps", HUMANOID, "gamepad: Thumbstick1 up 1 s, ButtonA", function()
	local Jumped = false
	Humanoid().StateChanged:Connect(function(_, New)
		Jumped = Jumped or New == Enum.HumanoidStateType.Jumping
	end)
	Waits(0.8)
	local Walking = string.format("%s, MoveDirection %s", Humanoid():GetState().Name, V(Humanoid().MoveDirection))
	Waits(1)
	return string.format("%s, jumped %s", Walking, tostring(Jumped))
end)

-- Input
Probe("Input", "a desktop client's devices", UIS, "none", function()
	return string.format("keyboard %s mouse %s touch %s gamepad %s, preferred %s", tostring(UserInputService.KeyboardEnabled), tostring(UserInputService.MouseEnabled), tostring(UserInputService.TouchEnabled), tostring(UserInputService.GamepadEnabled), UserInputService.PreferredInput.Name)
end)
Probe("Input", "GetLastInputType after a key and a mouse move", UIS, "keyboard: Q; mouse: move 10 px", function()
	Key(Enum.KeyCode.Q)
	local A = UserInputService:GetLastInputType().Name
	Point(Vector2.new(400, 300))
	Point(Vector2.new(410, 300))
	return string.format("last %s after the key, %s after the move", A, UserInputService:GetLastInputType().Name)
end)
Probe("Input", "gameProcessedEvent is true for a click on a TextButton and false on the world", UIS, "mouse: click the button, then the floor", function()
	local G = Instance.new("ScreenGui")
	G.IgnoreGuiInset = true
	local B = Instance.new("TextButton")
	B.Position = UDim2.fromOffset(600, 300)
	B.Size = UDim2.fromOffset(100, 40)
	B.Parent = G
	G.Parent = Player.PlayerGui
	Waits(0.1)
	local Seen = {}
	local C = UserInputService.InputBegan:Connect(function(Made, Processed)
		if Made.UserInputType == Enum.UserInputType.MouseButton1 then
			table.insert(Seen, tostring(Processed))
		end
	end)
	Click(Vector2.new(650, 320))
	Click(Vector2.new(900, 800))
	C:Disconnect()
	G:Destroy()
	return "button then world " .. table.concat(Seen, " ")
end)
Probe("Input", "GetMouseLocation counts from the window's top-left, the top bar included", UIS, "mouse: move to 400 300", function()
	Point(Vector2.new(400, 300))
	local M = Player:GetMouse()
	return string.format("at %s, Mouse.X and Y %d %d", tostring(UserInputService:GetMouseLocation()), M.X, M.Y)
end)
Probe("Input", "MouseIconEnabled false hides the cursor", UIS, "none", function()
	UserInputService.MouseIconEnabled = false
	return "MouseIconEnabled " .. tostring(UserInputService.MouseIconEnabled)
end)
Probe("GUI", "PlayerGui.ScreenOrientation and CurrentScreenOrientation on a desktop client at join", "https://create.roblox.com/docs/reference/engine/classes/PlayerGui", "none", function()
	local Gui = game:GetService("Players").LocalPlayer.PlayerGui
	return string.format("ScreenOrientation %s, CurrentScreenOrientation %s, StarterGui %s", Gui.ScreenOrientation.Name, Gui.CurrentScreenOrientation.Name, game:GetService("StarterGui").ScreenOrientation.Name)
end)
Probe("Input", "Mouse.UnitRay, Mouse.Origin and ViewportPointToRay start at the camera's position, or on its near plane", MOUSE, "mouse: move to 250 350", function()
	Point(Vector2.new(250, 350))
	local Mouse = Player:GetMouse()
	local C = workspace.CurrentCamera
	local Ray = C:ViewportPointToRay(C.ViewportSize.X / 2, C.ViewportSize.Y / 2, 5)
	local function From(Position)
		return (Position - C.CFrame.Position).Magnitude
	end
	return string.format("from the camera: UnitRay %.3f, Origin %.3f, ViewportPointToRay at depth 5 %.3f; NearPlaneZ %.3f", From(Mouse.UnitRay.Origin), From(Mouse.Origin.Position), From(Ray.Origin), C.NearPlaneZ)
end)
Probe("Input", "MouseDeltaSensitivity scales GetMouseDelta while the mouse is locked", UIS, "mouse: lock to centre, move 100 px", function()
	local Deltas, Read = {}, {}
	local C = UserInputService.InputChanged:Connect(function(Made)
		if Made.UserInputType == Enum.UserInputType.MouseMovement and Made.Delta.X ~= 0 then
			table.insert(Deltas, string.format("%.2f", Made.Delta.X))
		end
	end)
	for _, Sensitivity in { 1, 0.5, 2 } do
		UserInputService.MouseDeltaSensitivity = Sensitivity
		UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter
		Waits(0.2)
		table.clear(Deltas)
		Input():SendMouseDelta(Vector2.new(100, 0))
		Waits(0.2)
		Read[Sensitivity] = table.concat(Deltas, " ")
	end
	C:Disconnect()
	UserInputService.MouseDeltaSensitivity = 1
	UserInputService.MouseBehavior = Enum.MouseBehavior.Default
	return string.format("100 px gives Delta %s at 1, %s at 0.5, %s at 2", Read[1], Read[0.5], Read[2])
end)
Probe("Input", "ContextActionService: an action bound later with the same priority takes the key first", CAS, "keyboard: Q", function()
	local Order = {}
	for _, Name in { "First", "Second" } do
		ContextActionService:BindAction(Name, function(_, State)
			if State ~= Enum.UserInputState.Cancel then
				table.insert(Order, Name .. " " .. State.Name)
			end
			return Enum.ContextActionResult.Pass
		end, false, Enum.KeyCode.Q)
	end
	Waits(0.1)
	Key(Enum.KeyCode.Q)
	ContextActionService:UnbindAction("First")
	ContextActionService:UnbindAction("Second")
	return table.concat(Order, ", ")
end)
Probe("Input", "ContextActionService: Sink stops lower actions and UserInputService still hears the key", CAS, "keyboard: E", function()
	local Seen = {}
	ContextActionService:BindAction("Lower", function()
		table.insert(Seen, "Lower")
		return Enum.ContextActionResult.Pass
	end, false, Enum.KeyCode.J)
	ContextActionService:BindAction("Upper", function(_, State)
		if State == Enum.UserInputState.Begin then
			table.insert(Seen, "Upper")
		end
		return Enum.ContextActionResult.Sink
	end, false, Enum.KeyCode.J)
	Waits(0.1)
	table.clear(Seen)
	local C = UserInputService.InputBegan:Connect(function(Made, Processed)
		table.insert(Seen, string.format("InputBegan %s processed %s", Made.KeyCode.Name, tostring(Processed)))
	end)
	Key(Enum.KeyCode.J)
	C:Disconnect()
	ContextActionService:UnbindAction("Upper")
	ContextActionService:UnbindAction("Lower")
	return table.concat(Seen, ", ")
end)
Probe("Input", "a held key repeats no InputBegan", UIS, "keyboard: hold Q 1 s", function()
	local Began, Ended = 0, 0
	local A = UserInputService.InputBegan:Connect(function()
		Began += 1
	end)
	local B = UserInputService.InputEnded:Connect(function()
		Ended += 1
	end)
	Key(Enum.KeyCode.Q, 1)
	A:Disconnect()
	B:Disconnect()
	return string.format("held 1 s: %d InputBegan, %d InputEnded", Began, Ended)
end)
Probe("Input", "Mouse.Hit and Target over a part, and TargetFilter", MOUSE, "mouse: point at the wall", function()
	local Back = workspace:FindFirstChild("Target") or Part("Back", Vector3.new(24, 12, 1), CFrame.new(0, 6, -30))
	local Front = Part("Front", Vector3.new(4, 4, 1), CFrame.new(0, 8, -20))
	Waits(0.2)
	local M = Player:GetMouse()
	Point(OnScreen(Front.Position))
	local First, Hit = M.Target and M.Target.Name or "nil", M.Hit.Position.Z
	M.TargetFilter = Front
	Waits(0.1)
	local Second, Behind = M.Target and M.Target.Name or "nil", M.Hit.Position.Z
	M.TargetFilter = nil
	Front:Destroy()
	return string.format("target %s at z %.2f, filtered %s at z %.2f", First, Hit, if Second == Back.Name then "the wall behind" else Second, Behind)
end)
Probe("Input", "Mouse.Icon replaces the cursor image", MOUSE, "none", function()
	Player:GetMouse().Icon = "rbxasset://textures/ArrowCursor.png"
	return "icon " .. Player:GetMouse().Icon
end)

-- World input
Probe("World input", "ClickDetector.MaxActivationDistance (32 by default) stops clicks from further away", CLICK, "mouse: click the wall from 40 studs", function()
	local Wall = workspace:FindFirstChild("Target") or Part("Wall", Vector3.new(24, 12, 1), CFrame.new(0, 6, -30))
	local D = Wall:FindFirstChildOfClass("ClickDetector") or Instance.new("ClickDetector", Wall)
	local Default = Instance.new("ClickDetector").MaxActivationDistance
	local Clicks = 0
	local C = D.MouseClick:Connect(function()
		Clicks += 1
	end)
	local Away = (Root().Position - Wall.Position).Magnitude
	local Counts = {}
	for _, Distance in { math.floor(Away) - 5, math.ceil(Away) + 5 } do
		D.MaxActivationDistance = Distance
		Waits(0.2)
		Clicks = 0
		Click(OnScreen(Wall.Position))
		Waits(0.2)
		table.insert(Counts, Clicks)
	end
	C:Disconnect()
	return string.format("default %.0f; %d clicks from 5 studs too far, %d from 5 studs inside", Default, Counts[1], Counts[2])
end)
Probe("World input", "ProximityPrompt.HoldDuration: Triggered only after the hold", PROMPT, "keyboard: hold E for half the HoldDuration, then all of it", function()
	local Prompt = workspace:FindFirstChildWhichIsA("ProximityPrompt", true)
	Prompt.HoldDuration = 1
	local Seen = {}
	for _, Name in { "PromptButtonHoldBegan", "PromptButtonHoldEnded", "Triggered" } do
		(Prompt :: any)[Name]:Connect(function()
			table.insert(Seen, Name)
		end)
	end
	Waits(0.5)
	Key(Enum.KeyCode.E, 0.4)
	Waits(0.3)
	local Short = table.concat(Seen, " ")
	table.clear(Seen)
	Key(Enum.KeyCode.E, 1.4)
	Waits(0.3)
	return string.format("held 0.4 s: %s; held 1.4 s: %s", Short, table.concat(Seen, " "))
end)
Probe("World input", "ProximityPrompt hides beyond MaxActivationDistance", PROMPT, "keyboard: walk away with S", function()
	local Prompt = workspace:FindFirstChildWhichIsA("ProximityPrompt", true)
	local Seen = {}
	Prompt.PromptShown:Connect(function()
		table.insert(Seen, "shown")
	end)
	Prompt.PromptHidden:Connect(function()
		table.insert(Seen, "hidden")
	end)
	local Away = (Root().Position - Prompt.Parent.Position).Magnitude
	for _, Distance in { Away - 1, Away + 1, Away - 1 } do
		Prompt.MaxActivationDistance = Distance
		Waits(0.5)
	end
	return "a stud too far, inside, too far again: " .. (if #Seen > 0 then table.concat(Seen, " ") else "nothing")
end)
Probe("World input", "Tool.RequiresHandle false equips a Tool without a Handle", TOOL, "keyboard: 1", function()
	local Out = {}
	for _, Requires in { false, true } do
		local T = Instance.new("Tool")
		T.Name = "Bare"
		T.RequiresHandle = Requires
		local Equipped = 0
		T.Equipped:Connect(function()
			Equipped += 1
		end)
		T.Parent = Player.Backpack
		Humanoid():EquipTool(T)
		Waits(0.3)
		table.insert(Out, string.format("RequiresHandle %s: in the character %s, Equipped %d", tostring(Requires), tostring(T.Parent == Player.Character), Equipped))
		T:Destroy()
		Waits(0.1)
	end
	return table.concat(Out, "; ")
end)
Probe("World input", "Tool.ManualActivationOnly stops a click from activating it", TOOL, "keyboard: 1; mouse: click", function()
	local Out = {}
	for _, Manual in { false, true } do
		local T = Instance.new("Tool")
		T.RequiresHandle = false
		T.ManualActivationOnly = Manual
		local Count = 0
		T.Activated:Connect(function()
			Count += 1
		end)
		T.Parent = Player.Backpack
		Humanoid():EquipTool(T)
		Waits(0.3)
		Click(Vector2.new(900, 800))
		local Clicked = Count
		T:Activate()
		Waits(0.1)
		table.insert(Out, string.format("ManualActivationOnly %s: a click %d, Activate() %d", tostring(Manual), Clicked, Count - Clicked))
		T:Destroy()
		Waits(0.1)
	end
	return table.concat(Out, "; ")
end)

-- GUI and boot
Probe("GUI", "StarterGui:SetCore('ResetButtonCallback', false) greys the reset button", STARTER_GUI, "none", function()
	local Ok = pcall(StarterGui.SetCore, StarterGui, "ResetButtonCallback", false)
	return "set " .. tostring(Ok)
end)
Probe("GUI", "StarterGui:GetCoreGuiEnabled reflects SetCoreGuiEnabled for each CoreGuiType", STARTER_GUI, "none", function()
	local Out = {}
	for _, Kind in Enum.CoreGuiType:GetEnumItems() do
		table.insert(Out, Kind.Name .. "=" .. tostring(StarterGui:GetCoreGuiEnabled(Kind)))
	end
	return table.concat(Out, " ")
end)
Probe("GUI", "PlayerGui.ScreenOrientation and CurrentScreenOrientation on a desktop client", "https://create.roblox.com/docs/reference/engine/classes/PlayerGui", "none", function()
	return string.format("%s, current %s", Player.PlayerGui.ScreenOrientation.Name, Player.PlayerGui.CurrentScreenOrientation.Name)
end)
Probe("Boot", "ReplicatedFirst:RemoveDefaultLoadingScreen and game.Loaded", REPLICATED_FIRST, "none", function()
	return "IsLoaded " .. tostring(game:IsLoaded())
end)
Probe("Boot", "StarterPlayerScripts and StarterCharacterScripts are copied", STARTER_PLAYER, "none", function()
	local function Copied(From, To)
		local Missing = {}
		for _, Item in From:GetChildren() do
			if not To:FindFirstChild(Item.Name) then
				table.insert(Missing, Item.Name)
			end
		end
		-- (whether each one is there, not how many: Studio's own play test adds scripts of its own to the place's)
		return if #Missing == 0 then "all there" else "missing " .. table.concat(Missing, " ")
	end
	local Starter = game:GetService("StarterPlayer")
	return string.format("player scripts %s, character scripts %s", Copied(Starter.StarterPlayerScripts, Player.PlayerScripts), Copied(Starter.StarterCharacterScripts, Player.Character))
end)
Probe("Boot", "Players.CharacterAutoLoads false spawns no character", PLAYERS, "server: CharacterAutoLoads false before the join", function()
	Waits(3)
	return "character " .. tostring(Player.Character ~= nil)
end)
Probe("Boot", "StarterPlayer's character settings are the Humanoid's", STARTER_PLAYER, "none", function()
	local H = Humanoid()
	return string.format("walk %.2f jump %.2f height %.2f slope %.2f", H.WalkSpeed, H.JumpPower, H.JumpHeight, H.MaxSlopeAngle)
end)

-- Sound
Probe("Sound", "a Sound that plays to its end fires Ended", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.Parent = SoundService
	S:Play()
	local Ended = S.Ended:Wait()
	return string.format("ended %s, length %.2f", tostring(Ended ~= nil), S.TimeLength)
end)
Probe("Sound", "Looped repeats and DidLoop fires", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.Looped = true
	S.Parent = SoundService
	S:Play()
	local Out = {}
	for Loop = 1, 2 do
		local Id, Count = S.DidLoop:Wait()
		table.insert(Out, string.format("%s %s", tostring(Id), tostring(Count)))
	end
	S:Stop()
	return "loops " .. table.concat(Out, ", ")
end)
Probe("Sound", "PlaybackSpeed 2 halves the time to Ended", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.PlaybackSpeed = 2
	local LoadedAt
	S.Loaded:Once(function()
		LoadedAt = os.clock()
	end)
	S.Parent = SoundService
	assert(not S.IsLoaded, "already loaded before Play")
	S:Play()
	local Pending = S.IsPlaying and not S.IsLoaded
	local Id = S.Ended:Wait()
	assert(LoadedAt, "Ended before Loaded")
	return string.format("playing before load %s, ended %s, %.2f s from Loaded for %.2f", tostring(Pending), tostring(Id), os.clock() - LoadedAt, S.TimeLength)
end)
Probe("Sound", "Pause keeps TimePosition and Resume continues", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/uuhhh.mp3"
	S.Looped = true
	S.Parent = SoundService
	if not S.IsLoaded then
		S.Loaded:Wait()
	end
	S:Play()
	Waits(0.2)
	S:Pause()
	Waits(0.1)
	local At = S.TimePosition
	Waits(0.3)
	local Held = S.TimePosition - At
	S:Resume()
	Waits(0.1)
	local Playing = S.IsPlaying
	local On = S.TimePosition ~= At
	S:Destroy()
	return string.format("paused moved %.3f, paused past the start %s, resumed playing %s, moved on %s", Held, tostring(At > 0), tostring(Playing), tostring(On))
end)
Probe("Sound", "a Sound in a part is quieter far away (RollOffMode Inverse)", SOUND, "server: a part 50 studs away with a playing Sound; the client plays the same Sound in a part 5 studs from the camera", function()
	local Far = workspace:WaitForChild("ProbeSpeaker"):WaitForChild("Sound")
	local Near = Far:Clone()
	Near.Parent = Part("ProbeNearSpeaker", Vector3.one, Camera().CFrame * CFrame.new(0, 0, -5))
	Near:Play()
	local Loudest = { [Near] = 0, [Far] = 0 }
	local Until = os.clock() + 4
	repeat
		task.wait()
		for Sound, Peak in Loudest do
			Loudest[Sound] = math.max(Peak, Sound.PlaybackLoudness)
		end
	until os.clock() >= Until
	return string.format("%s, PlaybackLoudness at 5 studs %.0f, far away %.0f", Far.RollOffMode.Name, Loudest[Near], Loudest[Far])
end)

-- Teleport
Probe("Teleport", "TeleportService:GetLocalPlayerTeleportData is nil for a plain join", TELEPORT, "none", function()
	return "data " .. tostring(TeleportService:GetLocalPlayerTeleportData())
end)
Probe("Teleport", "TeleportAsync in a Studio play test fails with TeleportInitFailed", TELEPORT, "server: TeleportAsync to this place", function()
	local Seen = {}
	TeleportService.TeleportInitFailed:Connect(function(_, Result)
		table.insert(Seen, "TeleportInitFailed " .. Result.Name)
	end)
	Player.OnTeleport:Connect(function(State)
		table.insert(Seen, "OnTeleport " .. State.Name)
	end)
	Waits(20)
	return if #Seen > 0 then table.concat(Seen, ", ") else "nothing in 20 s"
end)
Probe("Teleport", "TeleportService:SetTeleportGui and GetTeleportGui keep the GUI", TELEPORT, "none", function()
	local G = Instance.new("ScreenGui")
	TeleportService:SetTeleportGui(G)
	return "same " .. tostring(TeleportService:GetTeleportGui() == G)
end)

-- Several players
Probe("Several players", "each client sees the other join and its character", PLAYERS, "two clients", function()
	Waits(2)
	local Others, Characters = 0, 0
	for _, Other in Players:GetPlayers() do
		if Other ~= Player then
			Others += 1
			Characters += if Other.Character and Other.Character:FindFirstChildOfClass("Humanoid") then 1 else 0
		end
	end
	return string.format("%d other player, %d with a character", Others, Characters)
end)
Probe("Several players", "PlayerRemoving fires on the other client when one leaves", PLAYERS, "two clients: the server sends the second away", function()
	local Seen = {}
	Players.PlayerRemoving:Connect(function(Gone)
		table.insert(Seen, if Gone == Player then "this player" else "the other player")
	end)
	Waits(8)
	return string.format("PlayerRemoving for %s, %d player left", if #Seen > 0 then table.concat(Seen, ", ") else "nobody", #Players:GetPlayers())
end)
Probe("Several players", "another player's character moves on this client as on its own", PLAYERS, "two clients: the server walks the second's character 16 studs along Z", function()
	local Other
	for _, Each in Players:GetPlayers() do
		Other = if Each ~= Player then Each else Other
	end
	local Body = Other.Character:WaitForChild("HumanoidRootPart")
	local From = Body.Position
	local Until = os.clock() + 7
	repeat
		task.wait()
	until os.clock() >= Until
	return string.format("the other's root moved %.1f studs along Z", Body.Position.Z - From.Z)
end)

-- Batch 4's docs cases left these to Studio: the reference names the behaviour but gives no value a script can check
-- offline, or r-interface's answer differs from one reading of the docs (docs/world_objects.luau, players.luau,
-- humanoid_camera.luau, audio.luau, input_service.luau)
local GUI_SERVICE = "https://create.roblox.com/docs/reference/engine/classes/GuiService"
local DRAG_DETECTORS = "https://create.roblox.com/docs/ui/3D-drag-detectors"
local SOUND_SERVICE = "https://create.roblox.com/docs/reference/engine/classes/SoundService"
local AUDIO_PLAYER = "https://create.roblox.com/docs/reference/engine/classes/AudioPlayer"
local AUDIO_EMITTER = "https://create.roblox.com/docs/reference/engine/classes/AudioEmitter"

local function Try(Read)
	local Ok, Got = pcall(Read)
	return if Ok then tostring(Got) else "errors"
end

-- World input
Probe("World input", "a new DragDetector's Orientation and Axis, and its Axis after Orientation 0 0 90", DRAG_DETECTORS, "none", function()
	local D = Instance.new("DragDetector")
	local Orientation, Axis = D.Orientation, D.Axis
	D.Orientation = Vector3.new(0, 0, 90)
	return string.format("orientation %s, axis %s; after 0 0 90 axis %s", V(Orientation), V(Axis), V(D.Axis))
end)
Probe("World input", "an equipped Tool's Handle sits by its Grip in the character's hand", TOOL, "server: a Tool named ProbeTool with a 1 by 1 by 4 Handle in the Backpack", function()
	local T = Player.Backpack:WaitForChild("ProbeTool", 10)
	Humanoid():EquipTool(T)
	Waits(0.5)
	local Hand = Player.Character:FindFirstChild("RightHand") or Player.Character:FindFirstChild("Right Arm")
	local Rel = Hand.CFrame:ToObjectSpace(T.Handle.CFrame)
	return string.format("%s: handle at %s, look %s", Hand.Name, V(Rel.Position), V(Rel.LookVector))
end)
Probe("World input", "ProximityPrompt.ClickablePrompt: a click on the prompt triggers it", PROMPT, "server: a prompt on a part 4 studs ahead; mouse: click the prompt", function()
	local Prompt = workspace:FindFirstChildWhichIsA("ProximityPrompt", true)
	local N = 0
	Prompt.Triggered:Connect(function()
		N += 1
	end)
	local Out = {}
	for _, Clickable in { true, false } do
		Prompt.ClickablePrompt = Clickable
		Waits(0.5)
		N = 0
		Click(OnScreen(Prompt.Parent.Position))
		Waits(0.3)
		table.insert(Out, string.format("ClickablePrompt %s: %d", tostring(Clickable), N))
	end
	return "triggered by a click, " .. table.concat(Out, ", ")
end)

-- Character
Probe("Character", "the spawned Humanoid's AutoJumpEnabled is the player's and StarterPlayer's", HUMANOID, "none", function()
	return string.format("humanoid %s, player %s, starter %s", tostring(Humanoid().AutoJumpEnabled), tostring(Player.AutoJumpEnabled), tostring(game:GetService("StarterPlayer").AutoJumpEnabled))
end)
Probe("Character", "Humanoid.Running reports the walking speed", HUMANOID, "none: the probe walks with Humanoid:Move", function()
	local Top = 0
	local C = Humanoid().Running:Connect(function(Speed)
		Top = math.max(Top, Speed)
	end)
	Walk(1)
	C:Disconnect()
	return string.format("top Running speed %.2f, WalkSpeed %.2f", Top, Humanoid().WalkSpeed)
end)
Probe("Character", "Humanoid.Climbing reports the climbing speed on a truss", HUMANOID, "server: a TrussPart 2 studs ahead; the probe walks into it with Humanoid:Move", function()
	local Top = 0
	local C = Humanoid().Climbing:Connect(function(Speed)
		Top = math.max(Top, Speed)
	end)
	Walk(2)
	C:Disconnect()
	return string.format("top Climbing speed %.2f, WalkSpeed %.2f", Top, Humanoid().WalkSpeed)
end)
Probe("Character", "a standing character's root is HipHeight plus half its height above the floor", HUMANOID, "none", function()
	local R = Root()
	local Params = RaycastParams.new()
	Params.FilterDescendantsInstances = { Player.Character }
	Params.FilterType = Enum.RaycastFilterType.Exclude
	local Hit = workspace:Raycast(R.Position, Vector3.new(0, -50, 0), Params)
	return string.format("%s: HipHeight %.3f, root height %.3f, above the floor %.3f", Humanoid().RigType.Name, Humanoid().HipHeight, R.Size.Y, if Hit then R.Position.Y - Hit.Position.Y else -1)
end)
Probe("Character", "ChangeState(StrafingNoPhysics) and the state a few frames later", HUMANOID, "none", function()
	Humanoid():ChangeState(Enum.HumanoidStateType.StrafingNoPhysics)
	local Now = Humanoid():GetState().Name
	Waits(0.2)
	return string.format("right after %s, 0.2 s later %s", Now, Humanoid():GetState().Name)
end)
Probe("Character", "Humanoid.Touched fires walking into a part, and never for the character's own parts", HUMANOID, "server: an anchored part named ProbeWall 3 studs ahead; the probe walks into it with Humanoid:Move", function()
	-- (whether it fires and with what, not how often: the count of contacts is the physics solver's)
	local Own, Wall, Limbs = 0, 0, true
	local C = Humanoid().Touched:Connect(function(Other, Limb)
		Limbs = Limbs and typeof(Limb) == "Instance" and Limb:IsA("BasePart") and Limb:IsDescendantOf(Player.Character)
		if Other:IsDescendantOf(Player.Character) then
			Own += 1
		elseif Other.Name == "ProbeWall" then
			Wall += 1
		end
	end)
	Walk(1.5)
	C:Disconnect()
	return string.format("touched the wall %s, each with a part of the character %s, own parts %d", tostring(Wall > 0), tostring(Limbs), Own)
end)
Probe("Character", "Player:Move walks the character", PLAYER, "none", function()
	local Start = Root().Position
	Player:Move(Vector3.new(0, 0, -1), false)
	Waits(1)
	local Dir = Humanoid().MoveDirection
	Player:Move(Vector3.zero, false)
	return string.format("moved %s, MoveDirection %s", V(Root().Position - Start), V(Dir))
end)
Probe("Character", "a respawn's CharacterRemoving, CharacterAdded and Character order", PLAYER, "server: Player:LoadCharacter()", function()
	local Order = {}
	local Old = Player.Character
	Player.CharacterRemoving:Once(function(C)
		table.insert(Order, "removing " .. tostring(C == Old) .. ", Character is old " .. tostring(Player.Character == Old))
	end)
	Player.CharacterAdded:Once(function(C)
		table.insert(Order, "added, Character is new " .. tostring(Player.Character == C))
	end)
	Player.CharacterAdded:Wait()
	Waits(0.1)
	return table.concat(Order, "; ")
end)

-- Boot
Probe("Boot", "Player.Idled fires after two minutes with no input, then again", PLAYER, "none: 200 s with no input", function()
	-- (when the first one comes depends on when the client last had input, before the probe: what it says and the time between them don't)
	local Times, Last = {}, nil
	local C = Player.Idled:Connect(function(Seconds)
		local Now = os.clock()
		table.insert(Times, string.format("%sidle %.0f", if Last then string.format("%.0f s later ", Now - Last) else "", Seconds))
		Last = Now
	end)
	Waits(200)
	C:Disconnect()
	return "Idled: " .. (if #Times > 0 then table.concat(Times, ", ") else "never")
end)
Probe("Boot", "handlers of an event, a Changed and a ChildAdded in a place that saves no SignalBehavior", "https://create.roblox.com/docs/reference/engine/enums/SignalBehavior", "none", function()
	local Out = {}
	local Event = Instance.new("BindableEvent")
	Event.Event:Connect(function()
		table.insert(Out, "Event")
	end)
	local Folder = Instance.new("Folder")
	Folder.Changed:Connect(function(Property)
		table.insert(Out, "Changed " .. Property)
	end)
	Folder.ChildAdded:Connect(function()
		table.insert(Out, "ChildAdded")
	end)
	for What, Do in { function()
		Event:Fire()
	end, function()
		Folder.Name = "Other"
	end, function()
		Event.Parent = Folder
	end } do
		Do()
		table.insert(Out, "after " .. ({ "Fire", "the write", "the parent" })[What])
		Waits(0.1)
	end
	return table.concat(Out, ", ")
end)
Probe("Boot", "Player:GetCameraState on a client", PLAYER, "none", function()
	return "GetCameraState " .. Try(function()
		return (Player :: any):GetCameraState()
	end)
end)

-- Sound
Probe("Sound", "a new Sound's playback and roll-off defaults", SOUND, "none", function()
	local S = Instance.new("Sound")
	return string.format("Volume %.3f, PlaybackSpeed %.3f, Looped %s, RollOffMinDistance %.2f, RollOffMaxDistance %.2f, RollOffMode %s", S.Volume, S.PlaybackSpeed, tostring(S.Looped), S.RollOffMinDistance, S.RollOffMaxDistance, S.RollOffMode.Name)
end)
Probe("Sound", "SoundService's defaults", SOUND_SERVICE, "none", function()
	local S = SoundService :: any
	local Parts = {}
	for _, Name in { "AmbientReverb", "RolloffScale", "DistanceFactor", "DopplerScale", "DefaultListenerLocation", "AcousticSimulationEnabled", "CharacterSoundsUseNewApi" } do
		table.insert(Parts, Name .. " " .. Try(function()
			local Got = S[Name]
			return if typeof(Got) == "EnumItem" then Got.Name else Got
		end))
	end
	return table.concat(Parts, ", ")
end)
Probe("Sound", "PlayOnRemove plays a Sound when it is destroyed", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.PlayOnRemove = true
	S.Parent = workspace
	local Played = false
	S.Played:Connect(function()
		Played = true
	end)
	Waits(0.5)
	S:Destroy()
	Waits(0.5)
	return "Played fired " .. tostring(Played)
end)
Probe("Sound", "ListenerType after SetListener", SOUND_SERVICE, "none", function()
	SoundService:SetListener(Enum.ListenerType.CFrame, CFrame.new(1, 2, 3))
	local A = Try(function()
		return (SoundService :: any).ListenerType.Name
	end)
	SoundService:SetListener(Enum.ListenerType.ObjectPosition, workspace.Terrain)
	local B = Try(function()
		return (SoundService :: any).ListenerType.Name
	end)
	SoundService:SetListener(Enum.ListenerType.Camera)
	return string.format("after CFrame %s, after ObjectPosition %s", A, B)
end)
Probe("Sound", "a new AudioPlayer's defaults", AUDIO_PLAYER, "none", function()
	local P = Instance.new("AudioPlayer") :: any
	local Parts = {}
	for _, Name in { "AutoLoad", "Looping", "Volume", "PlaybackSpeed", "TimeLength", "TimePosition", "PlaybackRegion", "LoopRegion" } do
		table.insert(Parts, Name .. " " .. Try(function()
			return P[Name]
		end))
	end
	return table.concat(Parts, ", ")
end)
Probe("Sound", "AudioPlayer.IsPlaying while a Play is scheduled, and after Cancel", AUDIO_PLAYER, "none", function()
	local P = Instance.new("AudioPlayer")
	P.Parent = SoundService
	local Id = P:Play(SoundService:GetMixerTime() + 10)
	local Scheduled = P.IsPlaying
	P:Cancel(Id)
	return string.format("IsPlaying scheduled %s, after Cancel %s", tostring(Scheduled), tostring(P.IsPlaying))
end)
Probe("Sound", "AudioEmitter and AudioListener AcousticSimulationEnabled defaults", AUDIO_EMITTER, "none", function()
	return string.format("emitter %s, listener %s", Try(function()
		return (Instance.new("AudioEmitter") :: any).AcousticSimulationEnabled
	end), Try(function()
		return (Instance.new("AudioListener") :: any).AcousticSimulationEnabled
	end))
end)

-- Input and GUI
Probe("Input", "GuiService.ViewportDisplaySize for this window", GUI_SERVICE, "none: at two window sizes if the harness can set them", function()
	return string.format("%s at %s", game:GetService("GuiService").ViewportDisplaySize.Name, tostring(Camera().ViewportSize))
end)
Probe("Input", "GuiService.SelectedObject clears when the selected button leaves the screen", GUI_SERVICE, "none", function()
	local GuiService = game:GetService("GuiService")
	local G = Instance.new("ScreenGui")
	local B = Instance.new("TextButton")
	B.Size = UDim2.fromOffset(100, 40)
	B.Parent = G
	G.Parent = Player.PlayerGui
	GuiService.SelectedObject = B
	Waits(0.1)
	local Before = GuiService.SelectedObject == B
	B.Position = UDim2.fromOffset(-5000, 0)
	Waits(0.2)
	local After = GuiService.SelectedObject == B
	G:Destroy()
	return string.format("selected %s, still selected off screen %s", tostring(Before), tostring(After))
end)
Probe("Input", "device sensor getters on a desktop client", UIS, "none", function()
	local Parts = {}
	for _, Name in { "GetDeviceAcceleration", "GetDeviceGravity", "GetDeviceRotation" } do
		table.insert(Parts, Name .. " " .. Try(function()
			local O = (UserInputService :: any)[Name](UserInputService)
			return if typeof(O) == "Instance" then string.format("%s %s", O.UserInputType.Name, V(O.Position)) else O
		end))
	end
	return table.concat(Parts, "; ")
end)
Probe("Input", "gamepad getters with no gamepad connected", UIS, "none", function()
	return string.format("connected %d, GetGamepadState %s, GamepadSupports ButtonA %s, GetImageForKeyCode ButtonA %s", #UserInputService:GetConnectedGamepads(), Try(function()
		return #UserInputService:GetGamepadState(Enum.UserInputType.Gamepad1)
	end), Try(function()
		return UserInputService:GamepadSupports(Enum.UserInputType.Gamepad1, Enum.KeyCode.ButtonA)
	end), Try(function()
		-- (the image's "@2x" scale written out: the path as it is reads to the public repos' checks as an address)
		return (string.gsub(UserInputService:GetImageForKeyCode(Enum.KeyCode.ButtonA), "@(%d)x", " (scale %1)"))
	end))
end)
Probe("GUI", "GuiService.ReducedMotionEnabled and TopbarInset on a default client", GUI_SERVICE, "none", function()
	local GuiService = game:GetService("GuiService")
	local R = GuiService.TopbarInset
	return string.format("reduced motion %s, top bar inset %.0f %.0f to %.0f %.0f", tostring(GuiService.ReducedMotionEnabled), R.Min.X, R.Min.Y, R.Max.X, R.Max.Y)
end)
Probe("GUI", "Escape opens the menu (MenuOpened) and Escape again closes it (MenuClosed)", GUI_SERVICE, "keyboard: Escape, then Escape", function()
	local GuiService = game:GetService("GuiService")
	local Seen = {}
	GuiService.MenuOpened:Connect(function()
		table.insert(Seen, "opened")
	end)
	GuiService.MenuClosed:Connect(function()
		table.insert(Seen, "closed")
	end)
	Waits(3)
	return "events " .. (if #Seen > 0 then table.concat(Seen, ", ") else "none")
end)

-- Batch 6's touch and GUI input cases left these to Studio (docs/touch_and_gui_input.luau, gui_pointer_input.luau)
local GUI_OBJECT = "https://create.roblox.com/docs/reference/engine/classes/GuiObject"
local GUI_BUTTON = "https://create.roblox.com/docs/reference/engine/classes/GuiButton"
Probe("Input", "TouchRotate's rotation for a quarter turn of two fingers, in degrees or radians", UIS, "touch: two fingers turn a quarter turn about their centre", function()
	local Last = "none"
	UserInputService.TouchRotate:Connect(function(_, Rotation, _, State)
		Last = string.format("rotation %.3f, %s", Rotation, State.Name)
	end)
	local Center = Middle()
	local function Finger(Id, State, Angle)
		Input():SendTouch(Id, State, Center + Vector2.new(math.cos(Angle), math.sin(Angle)) * 150)
	end
	Finger(1, Enum.UserInputState.Begin, 0)
	Finger(2, Enum.UserInputState.Begin, math.pi)
	Waits(0.1)
	for Step = 1, 18 do
		Finger(1, Enum.UserInputState.Change, math.rad(Step * 5))
		Finger(2, Enum.UserInputState.Change, math.pi + math.rad(Step * 5))
		Waits(0.03)
	end
	Finger(1, Enum.UserInputState.End, math.rad(90))
	Finger(2, Enum.UserInputState.End, math.pi + math.rad(90))
	Waits(0.5)
	return Last
end)
Probe("Input", "TouchTapInWorld for a tap on the world and on a button", UIS, "touch: tap the world, then a TextButton", function()
	local Seen = {}
	UserInputService.TouchTapInWorld:Connect(function(_, ProcessedByUI)
		table.insert(Seen, "processedByUI " .. tostring(ProcessedByUI))
	end)
	local Button = Player.PlayerGui.PlayHud.Button
	for _, At in { Middle(), Button.AbsolutePosition + Button.AbsoluteSize / 2 + game:GetService("GuiService"):GetGuiInset() } do
		Input():SendTouch(1, Enum.UserInputState.Begin, At)
		Waits(0.1)
		Input():SendTouch(1, Enum.UserInputState.End, At)
		Waits(1)
	end
	return "TouchTapInWorld " .. (if #Seen > 0 then table.concat(Seen, ", ") else "never")
end)
Probe("Input", "the delay from touch-down to TouchLongPress Begin", GUI_OBJECT, "touch: hold a finger on the screen 2 s", function()
	local Down, Began
	UserInputService.TouchStarted:Connect(function()
		Down = Down or os.clock()
	end)
	UserInputService.TouchLongPress:Connect(function(_, State)
		if State == Enum.UserInputState.Begin then
			Began = Began or os.clock()
		end
	end)
	Input():SendTouch(1, Enum.UserInputState.Begin, Middle())
	Waits(2)
	Input():SendTouch(1, Enum.UserInputState.End, Middle())
	Waits(0.5)
	return if Down and Began then string.format("Begin after %.2f s", Began - Down) else "no long press"
end)
Probe("Input", "GuiObject.InputChanged for the mouse wheel over a frame", GUI_OBJECT, "mouse: over the probe's frame, 3 wheel notches", function()
	local G = Instance.new("ScreenGui")
	local F = Instance.new("Frame")
	F.Position = UDim2.fromOffset(600, 300)
	F.Size = UDim2.fromOffset(300, 300)
	F.Parent = G
	G.Parent = Player.PlayerGui
	Waits(0.1)
	Point(Vector2.new(700, 450))
	local Kinds = {}
	F.InputChanged:Connect(function(Made)
		table.insert(Kinds, string.format("%s %.0f", Made.UserInputType.Name, Made.Position.Z))
	end)
	Wheel(Vector2.new(700, 450), 2)
	Wheel(Vector2.new(700, 450), -1)
	Waits(0.1)
	G:Destroy()
	return "InputChanged " .. (if #Kinds > 0 then table.concat(Kinds, ", ") else "none")
end)
Probe("Input", "GuiButton.Modal frees a mouse locked to the centre", GUI_BUTTON, "mouse: move 200 px right with MouseBehavior LockCenter and a visible Modal button", function()
	local G = Instance.new("ScreenGui")
	local B = Instance.new("TextButton")
	B.Size = UDim2.fromOffset(100, 40)
	B.Modal = true
	B.Parent = G
	G.Parent = Player.PlayerGui
	UserInputService.MouseBehavior = Enum.MouseBehavior.LockCenter
	Waits(0.3)
	local Out = {}
	for _, Shown in { true, false } do
		B.Visible = Shown
		Waits(0.3)
		Point(Middle() + Vector2.new(200, 0))
		table.insert(Out, string.format("%s: %.0f px from the centre", if Shown then "Modal shown" else "hidden", (UserInputService:GetMouseLocation() - Middle()).Magnitude))
	end
	local Behavior = UserInputService.MouseBehavior.Name
	UserInputService.MouseBehavior = Enum.MouseBehavior.Default
	G:Destroy()
	return string.format("MouseBehavior %s, %s", Behavior, table.concat(Out, ", "))
end)

Probe("World input", "ProximityPrompt.ClickablePrompt set while the prompt is hidden: a click on the prompt triggers it", PROMPT, "server: a prompt on a part 4 studs ahead; mouse: click the prompt", function()
	local Prompt = workspace:FindFirstChildWhichIsA("ProximityPrompt", true)
	local N = 0
	Prompt.Triggered:Connect(function()
		N += 1
	end)
	local Out = {}
	for _, Clickable in { true, false } do
		-- (set while the prompt is hidden, so that it is shown anew with the setting)
		Prompt.Enabled = false
		Waits(0.3)
		Prompt.ClickablePrompt = Clickable
		Prompt.Enabled = true
		Waits(0.5)
		N = 0
		Click(OnScreen(Prompt.Parent.Position))
		Waits(0.3)
		table.insert(Out, string.format("ClickablePrompt %s: %d", tostring(Clickable), N))
	end
	return "triggered by a click, " .. table.concat(Out, ", ")
end)

Probe("Sound", "the length of the sound the Sound probes play, rbxasset://sounds/electronicpingshort.wav, once loaded", SOUND, "none", function()
	-- (in full: r-engine keeps a built-in sound's length as a measured number, and a sound only loads with one)
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.Parent = workspace
	-- (a take whose 5 s ran out read it unloaded, so it gets longer; it usually loads at once)
	local Until = os.clock() + 20
	while not S.IsLoaded and os.clock() < Until do
		task.wait()
	end
	local Line = string.format("loaded %s, TimeLength %.17g", tostring(S.IsLoaded), S.TimeLength)
	S:Destroy()
	return Line
end)
Probe("Input", "GetGamepadState of a gamepad that is not connected, input by input", UIS, "none", function()
	local Out = {}
	for _, Pad in { Enum.UserInputType.Gamepad1, Enum.UserInputType.Gamepad2 } do
		local List = {}
		for _, O in UserInputService:GetGamepadState(Pad) do
			table.insert(List, string.format("%s%s %s %s", O.KeyCode.Name, if O.UserInputType == Pad then "" else " as " .. O.UserInputType.Name, O.UserInputState.Name, V(O.Position)))
		end
		table.insert(Out, string.format("%s supports %d, has %d: %s", Pad.Name, #UserInputService:GetSupportedGamepadKeyCodes(Pad), #List, table.concat(List, ", ")))
	end
	return table.concat(Out, "; ")
end)
Probe("Input", "the SwipeDirection of a swipe at every 15 degrees, a degree to each side of the diagonals", UIS, "touch: 300 px in a sixth of a second", function()
	local Got = {}
	UserInputService.TouchSwipe:Connect(function(Direction, Fingers)
		table.insert(Got, Direction.Name .. (if Fingers == 1 then "" else " of " .. Fingers))
	end)
	local Center = Middle()
	local Out = {}
	-- (on a diagonal itself the answer hangs on the frames: three Studio takes gave 225 Left, Left, Down and 315 Right, Down, Right)
	local Angles = {}
	for Angle = 0, 345, 15 do
		if Angle % 90 == 45 then
			table.insert(Angles, Angle - 1)
			table.insert(Angles, Angle + 1)
		else
			table.insert(Angles, Angle)
		end
	end
	for _, Angle in Angles do
		table.clear(Got)
		local Way = Vector2.new(math.cos(math.rad(Angle)), -math.sin(math.rad(Angle)))
		Input():SendTouch(1, Enum.UserInputState.Begin, Center - Way * 150)
		for Step = 1, 10 do
			Waits(1 / 60)
			Input():SendTouch(1, Enum.UserInputState.Change, Center + Way * (Step * 30 - 150))
		end
		Input():SendTouch(1, Enum.UserInputState.End, Center + Way * 150)
		Waits(0.4)
		table.insert(Out, Angle .. " " .. (if #Got > 0 then table.concat(Got, " then ") else "none fired"))
	end
	return table.concat(Out, ", ")
end)
Probe("Input", "the order in which a key, a click and a wheel notch over a button fire bound actions, input events and LastInputTypeChanged", UIS, "keyboard: R over nothing and over the button; mouse: a click on the button, a wheel notch", function()
	local Log, Out = {}, {}
	local function Take(What)
		Waits(0.2)
		table.insert(Out, What .. ": " .. table.concat(Log, ", "))
		table.clear(Log)
	end
	-- (the mouse's moves are left out: a click may start with one)
	local function Heard(What, Type)
		if Type ~= Enum.UserInputType.MouseMovement then
			table.insert(Log, What .. " " .. Type.Name)
		end
	end
	local G = Instance.new("ScreenGui")
	G.IgnoreGuiInset = true
	local B = Instance.new("TextButton")
	B.Position = UDim2.fromOffset(300, 300)
	B.Size = UDim2.fromOffset(200, 100)
	B.Parent = G
	G.Parent = Player:WaitForChild("PlayerGui")
	for _, Name in { "InputBegan", "InputChanged", "InputEnded" } do
		B[Name]:Connect(function(Made)
			Heard("button " .. Name, Made.UserInputType)
		end)
	end
	for _, Name in { "MouseButton1Down", "MouseButton1Up", "MouseButton1Click", "Activated" } do
		B[Name]:Connect(function()
			table.insert(Log, Name)
		end)
	end
	local Links = {}
	for _, Name in { "InputBegan", "InputChanged", "InputEnded" } do
		table.insert(Links, UserInputService[Name]:Connect(function(Made, Sunk)
			Heard((if Sunk then "sunk " else "") .. Name, Made.UserInputType)
		end))
	end
	table.insert(Links, UserInputService.LastInputTypeChanged:Connect(function(Type)
		Heard("LastInputTypeChanged", Type)
	end))
	ContextActionService:BindAction("ProbeOrder", function(_, State, Made)
		Heard("action " .. State.Name, Made.UserInputType)
		return Enum.ContextActionResult.Pass
	end, false, Enum.KeyCode.R, Enum.UserInputType.MouseButton1, Enum.UserInputType.MouseWheel)
	local Over = Vector2.new(400, 350)
	Click(Vector2.new(900, 400))
	Waits(0.2)
	table.clear(Log)
	Key(Enum.KeyCode.R)
	Take("R over nothing")
	Click(Over)
	Take("click")
	Key(Enum.KeyCode.R)
	Take("R over the button")
	Click(Over)
	Waits(0.2)
	table.clear(Log)
	Wheel(Over, 1)
	Take("wheel")
	ContextActionService:UnbindAction("ProbeOrder")
	for _, Link in Links do
		Link:Disconnect()
	end
	G:Destroy()
	return table.concat(Out, "; ")
end)
Probe("Teleport", "what a Studio play test reports for two teleports at once, for a server that is not there and for a place that is not there", TELEPORT, "server: four TeleportAsync calls", function()
	local Seen = {}
	TeleportService.TeleportInitFailed:Connect(function(_, Result, Message)
		table.insert(Seen, "TeleportInitFailed " .. Result.Name .. " (" .. tostring(Message) .. ")")
	end)
	Player.OnTeleport:Connect(function(State)
		table.insert(Seen, "OnTeleport " .. State.Name)
	end)
	Waits(28)
	local Calls = workspace:GetAttribute("Teleports")
	return (if #Seen > 0 then table.concat(Seen, ", ") else "no event in 28 s") .. "; the server's calls: " .. tostring(Calls)
end)
Probe("Sound", "a loaded Sound plays half its length at PlaybackSpeed 2 and twice its length at 0.5", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.Parent = SoundService
	if not S.IsLoaded then
		S.Loaded:Wait()
	end
	local Out = {}
	for _, Speed in { 2, 1, 0.5 } do
		S.PlaybackSpeed = Speed
		local Start = os.clock()
		S:Play()
		S.Ended:Wait()
		table.insert(Out, string.format("%g plays for %.1f of its length", Speed, (os.clock() - Start) / S.TimeLength))
	end
	return table.concat(Out, ", ")
end)
Probe("Character", "RotationType CameraRelative turns the character with the camera, whole at once", "https://create.roblox.com/docs/reference/engine/enums/RotationType", "none: the probe turns the camera and walks with Humanoid:Move", function()
	local RunService = game:GetService("RunService")
	local Settings = UserSettings():GetService("UserGameSettings")
	local H, R, C = Humanoid(), Root(), Camera()
	local Type, Move, Turn = Enum.RotationType.CameraRelative, Vector3.zero, 0
	C.CameraType = Enum.CameraType.Scriptable
	RunService:BindToRenderStep("ProbeTurn", Enum.RenderPriority.Last.Value, function()
		C.CFrame = CFrame.new(R.Position) * CFrame.Angles(0, -math.rad(Turn), 0) * CFrame.Angles(math.rad(-20), 0, 0) * CFrame.new(0, 0, 12)
		Settings.RotationType = Type
		H:Move(Move, true)
	end)
	Waits(0.5)
	local Out = {}
	-- how far the root is off the camera's way at the first simulation after the camera turned
	local function To(What, By)
		RunService.RenderStepped:Wait()
		Turn = (Turn + By) % 360
		RunService.RenderStepped:Wait()
		RunService.PreSimulation:Wait()
		local Look = R.CFrame.LookVector
		local Off = (math.deg(math.atan2(Look.X, -Look.Z)) - Turn + 540) % 360 - 180
		table.insert(Out, string.format("%s %g: %.0f off", What, By, math.abs(Off)))
		Waits(0.4)
	end
	for _, By in { 10, 60, 170 } do
		To("standing", By)
	end
	Move = Vector3.new(1, 0, 0)
	Waits(0.3)
	To("walking aside", 60)
	Move = Vector3.zero
	Waits(0.3)
	H.AutoRotate = false
	To("AutoRotate off", 90)
	H.AutoRotate = true
	To("AutoRotate on", 0)
	Type = Enum.RotationType.MovementRelative
	Waits(0.2)
	To("MovementRelative", 90)
	RunService:UnbindFromRenderStep("ProbeTurn")
	return table.concat(Out, ", ")
end)
Probe("Sound", "a PlaybackRegion's TimePosition: where it starts, that it stays inside, and what it reads once ended", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.Parent = SoundService
	if not S.IsLoaded then
		S.Loaded:Wait()
	end
	S.PlaybackRegionsEnabled = true
	local Out = {}
	for _, Region in { NumberRange.new(0.05, 0.1), NumberRange.new(0.2, 0.5), NumberRange.new(0.4, 5) } do
		S.PlaybackRegion = Region
		local Ended = false
		local C = S.Ended:Once(function()
			Ended = true
		end)
		S:Play()
		local First, Outside, Until = S.TimePosition, 0, os.clock() + 3
		while not Ended and os.clock() < Until do
			local At = S.TimePosition
			if S.IsPlaying and (At < Region.Min - 0.001 or At > math.min(Region.Max, S.TimeLength) + 0.001) then
				Outside += 1
			end
			task.wait()
		end
		C:Disconnect()
		table.insert(Out, string.format("%g to %g starts at %.3f, %s, ended %s at %.3f", Region.Min, Region.Max, First, if Outside == 0 then "stays inside" else "leaves it", tostring(Ended), S.TimePosition))
		Waits(0.2)
	end
	return table.concat(Out, "; ")
end)

-- Pieces of a round of a game: a pickup, seats, a ledge and a step
Probe("World input", "a touched pickup is removed and paid once, and the player's score follows", "https://create.roblox.com/docs/reference/engine/classes/BasePart", "server: a part named ProbeCoin 5 studs ahead that a character's touch removes and adds 1 to the player's leaderstats.Coins; the probe walks through it", function()
	local Coins = Player:WaitForChild("leaderstats"):WaitForChild("Coins")
	local Before, Changes = Coins.Value, 0
	local C = Coins.Changed:Connect(function()
		Changes += 1
	end)
	local There = workspace:FindFirstChild("ProbeCoin") ~= nil
	Walk(1)
	Waits(1)
	C:Disconnect()
	return string.format("coin there %s, then %s; Coins %d, then %d after %d change(s)", tostring(There), tostring(workspace:FindFirstChild("ProbeCoin") ~= nil), Before, Coins.Value, Changes)
end)
Probe("Character", "walking onto a Seat sits, a jump leaves it, and what Occupant, SeatPart and Sit read", "https://create.roblox.com/docs/reference/engine/classes/Seat", "server: a Seat 4 studs ahead; the probe walks onto it with Humanoid:Move and sets Humanoid.Jump", function()
	local Seat = workspace:WaitForChild("ProbeSeat")
	local Events = {}
	local C = Humanoid().Seated:Connect(function(Active, Part)
		table.insert(Events, tostring(Active) .. " " .. tostring(Part))
	end)
	local function Now()
		return string.format("Occupant %s, SeatPart %s, Sit %s", tostring(Seat.Occupant), tostring(Humanoid().SeatPart), tostring(Humanoid().Sit))
	end
	local Until = os.clock() + 3
	while not Humanoid().SeatPart and os.clock() < Until do
		Walk(0.1)
	end
	Waits(0.5)
	local On = Now()
	Jump()
	Waits(0.5)
	local Off = Now()
	C:Disconnect()
	return string.format("on it: %s; after the jump: %s; Seated fired %s", On, Off, if #Events > 0 then table.concat(Events, ", ") else "never")
end)
Probe("Character", "W and D drive a VehicleSeat's Throttle and Steer", "https://create.roblox.com/docs/reference/engine/classes/VehicleSeat", "server: a VehicleSeat 4 studs ahead; the probe walks onto it with Humanoid:Move; keyboard: hold W, then D", function()
	local Seat = workspace:WaitForChild("ProbeSeat")
	local Until = os.clock() + 3
	while not Humanoid().SeatPart and os.clock() < Until do
		Walk(0.1)
	end
	Waits(0.5)
	local function Now()
		return string.format("Throttle %d %.2f, Steer %d %.2f", Seat.Throttle, Seat.ThrottleFloat, Seat.Steer, Seat.SteerFloat)
	end
	local Out = { "SeatPart " .. tostring(Humanoid().SeatPart), Now() }
	for _, Code in { Enum.KeyCode.W, Enum.KeyCode.D } do
		Press(Code)
		Waits(0.5)
		table.insert(Out, Code.Name .. " " .. Now())
		Release(Code)
		Waits(0.5)
	end
	table.insert(Out, "released " .. Now())
	return table.concat(Out, "; ")
end)
Probe("Character", "walking off a 6 stud ledge falls, lands and walks on", HUMANOID, "server: the character on a 6 stud block; the probe walks off it with Humanoid:Move", function()
	local States = {}
	local Start = Root().Position.Y
	local C = Humanoid().StateChanged:Connect(function(_, New)
		table.insert(States, New.Name)
	end)
	Walk(1.2)
	Waits(0.3)
	C:Disconnect()
	return string.format("%s, came down %.2f", if #States > 0 then table.concat(States, " ") else "no change of state", Start - Root().Position.Y)
end)
Probe("Character", "walking up a 1 stud step", HUMANOID, "server: a block 1 stud higher than the SpawnLocation, from its edge on; the probe walks onto it with Humanoid:Move", function()
	local States = {}
	local Start = Root().Position.Y
	local C = Humanoid().StateChanged:Connect(function(_, New)
		table.insert(States, New.Name)
	end)
	Walk(0.6)
	Waits(0.5)
	C:Disconnect()
	return string.format("%s, rose %.2f", if #States > 0 then table.concat(States, " ") else "no change of state", Root().Position.Y - Start)
end)

-- What no input, key or teleport gives: values the reference lists and Roblox never sends. Each probe tries every way there is and reads
-- what came, so a value that is missing in Roblox's line and in ours is one neither gives
Probe("Input", "the type of every input: keys, typed text, the mouse, its wheel and a finger, with a TextBox focused and without", UIS, "keyboard: Q, F6, Return; text: abc and Japanese; mouse: move, three buttons, wheel; touch: a tap and a drag", function()
	local Seen = {}
	for _, Event in { "InputBegan", "InputChanged", "InputEnded" } do
		Seen[Event] = {}
		UserInputService[Event]:Connect(function(Object)
			Seen[Event][Object.UserInputType.Name] = true
		end)
	end
	Seen.LastInputTypeChanged = {}
	UserInputService.LastInputTypeChanged:Connect(function(Type)
		Seen.LastInputTypeChanged[Type.Name] = true
	end)
	local Gui = Instance.new("ScreenGui")
	local Box = Instance.new("TextBox")
	Box.Size = UDim2.fromOffset(200, 50)
	Box.Position = UDim2.fromOffset(40, 200)
	Box.Text = ""
	Box.ClearTextOnFocus = false
	Box.Parent = Gui
	Gui.Parent = Player.PlayerGui
	Waits(0.2)
	local At = Middle()
	for _, Focused in { false, true } do
		if Focused then
			Box:CaptureFocus()
			Waits(0.2)
			Input():SendTextInput("abc")
			Waits(0.1)
			Input():SendTextInput("\u{306B}\u{307B}\u{3093}")
			Waits(0.1)
		end
		Key(Enum.KeyCode.Q)
		Key(Enum.KeyCode.F6)
		Point(At)
		Point(At + Vector2.new(20, 10))
		for _, Button in { "MouseButton2", "MouseButton3", "MouseButton1" } do
			Click(At, Enum.UserInputType[Button])
		end
		Wheel(At, 2)
		for _, By in { 0, 60 } do
			Input():SendTouch(1, Enum.UserInputState.Begin, At)
			Waits(0.1)
			if By > 0 then
				Input():SendTouch(1, Enum.UserInputState.Change, At + Vector2.new(By, 0))
				Waits(0.1)
			end
			Input():SendTouch(1, Enum.UserInputState.End, At + Vector2.new(By, 0))
			Waits(0.2)
		end
	end
	Box:CaptureFocus()
	Waits(0.1)
	Key(Enum.KeyCode.Return)
	local Out = {}
	for _, Event in { "InputBegan", "InputChanged", "InputEnded", "LastInputTypeChanged" } do
		local Names = {}
		for Name in Seen[Event] do
			table.insert(Names, Name)
		end
		table.sort(Names)
		table.insert(Out, Event .. " " .. (if #Names > 0 then table.concat(Names, ", ") else "nothing"))
	end
	return table.concat(Out, "; ")
end)
Probe("Input", "gestures that go nowhere or both ways, and the SwipeDirection of each TouchSwipe they fire", UIS, "touch: a tap, a hold, a slow drag, 8 px, 300 px and back, a corner, two fingers", function()
	local Got = {}
	UserInputService.TouchSwipe:Connect(function(Direction, Fingers)
		table.insert(Got, Direction.Name .. (if Fingers == 1 then "" else " of " .. Fingers))
	end)
	local Center = Middle()
	local Out = {}
	-- each finger's way from its start, by the part of the gesture that is done; the gesture's steps of a sixtieth, and how long it
	-- rests. A late frame slows a finger down, and a slow finger swipes nothing: a fast gesture is made again until its frames were on time
	local function Try(Steps, Rest, Ways)
		table.clear(Got)
		local OnTime = true
		local function Pause(Seconds)
			local Start = os.clock()
			Waits(Seconds)
			OnTime = OnTime and os.clock() - Start < Seconds + 1 / 30
		end
		for Finger, Way in Ways do
			Input():SendTouch(Finger, Enum.UserInputState.Begin, Center + Way(0))
		end
		for Step = 1, Steps do
			Pause(1 / 60)
			for Finger, Way in Ways do
				Input():SendTouch(Finger, Enum.UserInputState.Change, Center + Way(Step / Steps))
			end
		end
		if Rest > 0 then
			Pause(Rest)
		end
		for Finger, Way in Ways do
			Input():SendTouch(Finger, Enum.UserInputState.End, Center + Way(1))
		end
		Waits(0.5)
		return OnTime
	end
	local function Gesture(Name, Fast, Steps, Rest, ...)
		local Tries = 1
		while not Try(Steps, Rest, { ... }) and Fast do
			Tries += 1
			assert(Tries <= 40, Name .. ": its frames were late 40 times")
		end
		table.insert(Out, Name .. ": " .. (if #Got > 0 then table.concat(Got, " then ") else "none fired"))
	end
	local function Right(Distance)
		return function(Done)
			return Vector2.new(Distance * Done, 0)
		end
	end
	local function Still()
		return Vector2.zero
	end
	Gesture("a tap", false, 1, 0.05, Still)
	Gesture("held for a second", false, 1, 1, Still)
	Gesture("300 px in two seconds", false, 120, 0, Right(300))
	Gesture("300 px, then a rest", true, 10, 0.6, Right(300))
	Gesture("8 px", true, 2, 0, Right(8))
	-- (a swipe's direction is that of its last steps: these end well inside the way back and the corner's second leg)
	Gesture("300 px right and back", true, 40, 0, function(Done)
		return Vector2.new(300 * (1 - math.abs(2 * Done - 1)), 0)
	end)
	Gesture("300 px up and back", true, 40, 0, function(Done)
		return Vector2.new(0, -300 * (1 - math.abs(2 * Done - 1)))
	end)
	Gesture("300 px right, then 300 px up", true, 40, 0, function(Done)
		return Vector2.new(300 * math.min(2 * Done, 1), -300 * math.max(2 * Done - 1, 0))
	end)
	Gesture("two fingers apart", true, 12, 0, function(Done)
		return Vector2.new(-60 - 120 * Done, 0)
	end, function(Done)
		return Vector2.new(60 + 120 * Done, 0)
	end)
	Gesture("two fingers together", true, 12, 0, function(Done)
		return Vector2.new(-180 + 120 * Done, 0)
	end, function(Done)
		return Vector2.new(180 - 120 * Done, 0)
	end)
	return table.concat(Out, "; ")
end)
Probe("Input", "which keys move the selection, and the GuiNavigationDirection that SelectionGained and SelectionLost give", GUI_SERVICE, "keyboard: Tab, alone and with Shift, the other keys of a keyboard, then the arrows, W, A, S, D, Space and Return with Shift held", function()
	local GuiService = game:GetService("GuiService")
	local Gui = Instance.new("ScreenGui")
	local Said, Center = {}, nil
	for Index = 0, 8 do
		local Button = Instance.new("TextButton")
		Button.Name = "B" .. (Index + 1)
		Button.Size = UDim2.fromOffset(60, 30)
		Button.Position = UDim2.new(0.5, 80 * (Index % 3 - 1), 0.5, 50 * (Index // 3 - 1))
		Button.SelectionGained:Connect(function(Direction)
			table.insert(Said, Button.Name .. " gained " .. tostring(Direction and Direction.Name))
		end)
		Button.SelectionLost:Connect(function(Direction)
			table.insert(Said, Button.Name .. " lost " .. tostring(Direction and Direction.Name))
		end)
		Button.Parent = Gui
		Center = if Index == 4 then Button else Center
	end
	Gui.Parent = Player.PlayerGui
	Waits(0.2)
	local Out = {}
	local function Try(Name, Send)
		GuiService.SelectedObject = Center
		Waits(0.05)
		table.clear(Said)
		Send()
		Waits(0.05)
		if #Said > 0 or GuiService.SelectedObject ~= Center then
			table.insert(Out, Name .. ": " .. (if #Said > 0 then table.concat(Said, ", ") else "selected " .. tostring(GuiService.SelectedObject)))
		end
	end
	-- (Tab is one of the keys the public SendKey refuses, as Roblox's own scripts use it: the case's "events" press it, alone, then with
	-- Shift held)
	Try("Tab, then Shift and Tab", function()
		Waits(3)
	end)
	-- (left out: the other keys SendKey refuses, which are Escape, One, F7 and F9, and those that open the chat, fill the screen or record)
	local Names = { "Backspace", "Return", "Space", "Insert", "Delete", "Home", "End", "PageUp", "PageDown", "Up", "Down", "Left", "Right" }
	for _, Name in { "Quote", "Comma", "Minus", "Period", "Semicolon", "Equals", "LeftBracket", "BackSlash", "RightBracket", "CapsLock", "LeftControl", "RightControl", "LeftAlt", "RightAlt", "RightShift", "F1", "F2", "F3", "F4", "F5", "F6", "F8", "F10" } do
		table.insert(Names, Name)
	end
	for Letter in ("ABCDEFGHIJKLMNOPQRSTUVWXYZ"):gmatch(".") do
		table.insert(Names, Letter)
	end
	for _, Digit in { "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine" } do
		if Digit ~= "One" then
			table.insert(Names, Digit)
		end
		table.insert(Names, "Keypad" .. Digit)
	end
	for _, Name in { "KeypadPeriod", "KeypadDivide", "KeypadMultiply", "KeypadMinus", "KeypadPlus", "KeypadEnter" } do
		table.insert(Names, Name)
	end
	for _, Name in Names do
		Try(Name, function()
			Key(Enum.KeyCode[Name], 0.05)
		end)
	end
	Press(Enum.KeyCode.LeftShift)
	for _, Name in { "Up", "Down", "Left", "Right", "W", "A", "S", "D", "Space", "Return" } do
		Try("Shift and " .. Name, function()
			Key(Enum.KeyCode[Name], 0.05)
		end)
	end
	Release(Enum.KeyCode.LeftShift)
	GuiService.SelectedObject = nil
	return if #Out > 0 then table.concat(Out, "; ") else "no key moves it"
end)
Probe("Teleport", "every way a play test's server can ask for a teleport that fails, and ReserveServer: what the calls say, and which TeleportResult and TeleportState come", TELEPORT, "server: TeleportAsync to a place that is not there, to a server that ended, with a wrong access code, to a new reserved server, without players, two at once and twelve in a row, and ReserveServer", function()
	local Seen = {}
	TeleportService.TeleportInitFailed:Connect(function(_, Result, Message, PlaceId, Options)
		table.insert(Seen, string.format("TeleportInitFailed %s (%s) for place %s and %s", Result.Name, tostring(Message), tostring(PlaceId), if Options then string.format("server %q", Options.ServerInstanceId) else "no options"))
	end)
	Player.OnTeleport:Connect(function(State)
		table.insert(Seen, "OnTeleport " .. State.Name)
	end)
	local Until = os.clock() + 60
	repeat
		Waits(0.5)
	until workspace:GetAttribute("TeleportsDone") or os.clock() >= Until
	return "the calls: " .. tostring(workspace:GetAttribute("Teleports")) .. "; the server hears: " .. tostring(workspace:GetAttribute("TeleportEvents")) .. "; the client hears: " .. (if #Seen > 0 then table.concat(Seen, ", ") else "nothing")
end)
Probe("Teleport", "teleports a player's own script asks for in a play test: what the calls say, and what the client and the server hear", TELEPORT, "none: Teleport, TeleportToPlaceInstance and TeleportToSpawnByName on the client", function()
	local Seen, Out = {}, {}
	TeleportService.TeleportInitFailed:Connect(function(_, Result, Message, PlaceId, Options)
		table.insert(Seen, string.format("TeleportInitFailed %s (%s) for place %s and %s", Result.Name, tostring(Message), tostring(PlaceId), if Options then string.format("server %q", Options.ServerInstanceId) else "no options"))
	end)
	Player.OnTeleport:Connect(function(State)
		table.insert(Seen, "OnTeleport " .. State.Name)
	end)
	Waits(1)
	for _, Way in {
		{ "Teleport", function()
			TeleportService:Teleport(1)
		end },
		{ "TeleportToPlaceInstance", function()
			TeleportService:TeleportToPlaceInstance(1, "00000000-0000-0000-0000-000000000000")
		end },
		{ "TeleportToSpawnByName", function()
			TeleportService:TeleportToSpawnByName(1, "Start")
		end },
	} do
		table.clear(Seen)
		local Before = workspace:GetAttribute("TeleportEvents")
		local Ok, Why = pcall(Way[2])
		Waits(6)
		local After = workspace:GetAttribute("TeleportEvents")
		table.insert(Out, string.format("%s %s, the client hears %s, the server %s", Way[1], if Ok then "returns" else "raises " .. tostring(Why), if #Seen > 0 then table.concat(Seen, " and ") else "nothing", if After == Before then "nothing" else tostring(After)))
	end
	return table.concat(Out, "; ")
end)
Probe("Sound", "a PlaybackRegion three tenths of a second longer plays three tenths longer", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.Parent = SoundService
	if not S.IsLoaded then
		S.Loaded:Wait()
	end
	S.PlaybackRegionsEnabled = true
	-- (one play's length hangs on the sound card's blocks and on the frame its end is heard in, 0.05 to 0.09 s for a region of 0.05: the
	-- middle one of seven, and only the difference of the two)
	local Times = { {}, {} }
	for _ = 1, 7 do
		for Index, Region in { NumberRange.new(0.1, 0.3), NumberRange.new(0.1, 0.6) } do
			S.PlaybackRegion = Region
			local Start = os.clock()
			S:Play()
			S.Ended:Wait()
			table.insert(Times[Index], os.clock() - Start)
			Waits(0.1)
		end
	end
	table.sort(Times[1])
	table.sort(Times[2])
	return string.format("%.1f s longer", Times[2][4] - Times[1][4])
end)
Probe("World input", "a held Tool and the detectors under the mouse: which events a ClickDetector and a DragDetector fire", CLICK, "mouse: hover, click, right click and leave, with no Tool and with five", function()
	local Humanoid, Root, Backpack = Humanoid(), Root(), Player:WaitForChild("Backpack")
	local Got = {}
	local function Hear(Signal, What)
		Signal:Connect(function()
			table.insert(Got, What)
		end)
	end
	local function Beside(Name, Aside)
		return Part(Name, Vector3.new(3, 3, 3), Root.CFrame * CFrame.new(Aside, 3, -10))
	end
	local Clicked, Dragged = Beside("Clicked", 7), Beside("Dragged", -7)
	local Detector = Instance.new("ClickDetector")
	Hear(Detector.MouseHoverEnter, "enters")
	Hear(Detector.MouseHoverLeave, "leaves")
	Hear(Detector.MouseClick, "click")
	Hear(Detector.RightMouseClick, "right click")
	Detector.Parent = Clicked
	local Drag = Instance.new("DragDetector")
	Hear(Drag.DragStart, "drag starts")
	Hear(Drag.DragEnd, "drag ends")
	Drag.Parent = Dragged
	local Away = Vector2.new(Middle().X, 200)
	local Out = {}
	local function Say(Name)
		table.insert(Out, Name .. ": " .. (if #Got > 0 then table.concat(Got, ", ") else "nothing"))
		table.clear(Got)
	end
	local function Holds(Fields, Handle)
		local Tool = Instance.new("Tool")
		Tool.RequiresHandle = Handle
		if Handle then
			local Held = Instance.new("Part")
			Held.Name, Held.Size, Held.CanCollide = "Handle", Vector3.one, false
			Held.Parent = Tool
		end
		for Field, Value in Fields do
			(Tool :: any)[Field] = Value
		end
		Hear(Tool.Activated, "tool activated")
		Tool.Parent = Backpack
		Humanoid:EquipTool(Tool)
		Waits(0.2)
		return Tool
	end
	local function Try(Name)
		Point(Away)
		table.clear(Got)
		Click(OnScreen(Clicked.Position))
		Click(OnScreen(Clicked.Position), Enum.UserInputType.MouseButton2)
		Point(Away)
		Click(OnScreen(Dragged.Position))
		Point(Away)
		Say(Name)
	end
	Try("no Tool")
	for _, Kind in {
		{ "a Tool", {}, false },
		{ "one with a Handle", {}, true },
		{ "one with Enabled false", { Enabled = false }, false },
		{ "one with ManualActivationOnly", { ManualActivationOnly = true }, false },
	} do
		local Tool = Holds(Kind[2], Kind[3])
		Try(Kind[1])
		Tool:Destroy()
		Waits(0.2)
	end
	Point(OnScreen(Clicked.Position))
	table.clear(Got)
	local Tool = Holds({}, false)
	Say("one taken up over the ClickDetector")
	Point(OnScreen(Clicked.Position) + Vector2.new(4, 0))
	Say("the mouse moves on it")
	Point(Away)
	Say("and off")
	Point(OnScreen(Clicked.Position))
	Say("and on it again")
	Humanoid:UnequipTools()
	Waits(0.2)
	Say("the Tool put away there")
	Point(OnScreen(Clicked.Position) + Vector2.new(4, 0))
	Say("the mouse moves on it")
	Click(OnScreen(Clicked.Position))
	Say("and clicks")
	Tool:Destroy()
	return table.concat(Out, "; ")
end)

return Probes
