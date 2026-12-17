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
-- Probes that need a gamepad or a touch screen need Studio's Controller Emulator or device emulator, which no script
-- drives; the harness says whether it can record them.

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
	return string.format("min %.2f max %.2f, at %.2f from the subject", Player.CameraMinZoomDistance, Player.CameraMaxZoomDistance, (C.CFrame.Position - C.Focus.Position).Magnitude)
end)
Probe("Camera", "CameraMode LockFirstPerson puts the camera in the head and locks the mouse", PLAYER, "none", function()
	Player.CameraMode = Enum.CameraMode.LockFirstPerson
	Waits(0.5)
	local C = Camera()
	return string.format("%.2f from the subject, mouse %s", (C.CFrame.Position - C.Focus.Position).Magnitude, UserInputService.MouseBehavior.Name)
end)
Probe("Camera", "DevComputerCameraMode Follow turns the camera with the character", STARTER_PLAYER, "keyboard: hold D 1 s", function()
	Player.DevComputerCameraMode = Enum.DevComputerCameraMovementMode.Follow
	local Look = Camera().CFrame.LookVector
	Waits(1.2)
	return string.format("turned %.3f", Camera().CFrame.LookVector:Dot(Look))
end)
Probe("Camera", "DevCameraOcclusionMode Zoom pulls the camera in front of a wall behind it", PLAYER, "server: a wall 6 studs behind the character", function()
	return string.format("%s, %.2f from the subject", Player.DevCameraOcclusionMode.Name, (Camera().CFrame.Position - Camera().Focus.Position).Magnitude)
end)
Probe("Camera", "Shift lock: Shift locks the mouse to the centre and turns the character with the camera", STARTER_PLAYER, "keyboard: Shift, then mouse: move 200 px right", function()
	return string.format("mouse %s, facing %s", UserInputService.MouseBehavior.Name, V(Root().CFrame.LookVector))
end)

-- Character controls
Probe("Character", "WalkSpeed 16 walks 16 studs a second", HUMANOID, "none: the probe walks with Humanoid:Move", function()
	Walk(0.5)
	local Start = Root().Position
	Walk(2)
	return string.format("speed %.2f, %.2f studs in 2 s", Humanoid().WalkSpeed, (Root().Position - Start).Magnitude)
end)
Probe("Character", "a jump rises to JumpHeight 7.2 (UseJumpPower false)", HUMANOID, "none: the probe sets Humanoid.Jump", function()
	local Floor, Top = Root().Position.Y, Root().Position.Y
	Jump()
	for _ = 1, 90 do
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
	for _ = 1, 60 do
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
	local Died = Humanoid().Died:Wait()
	local T = os.clock()
	Player.CharacterAdded:Wait()
	return string.format("died %s, respawn after %.1f s (RespawnTime %.1f)", tostring(Died ~= nil), os.clock() - T, Players.RespawnTime)
end)
Probe("Character", "arrow keys walk as WASD do", STARTER_PLAYER, "keyboard: hold Up 1 s, then Left 1 s", function()
	return "MoveDirection " .. V(Humanoid().MoveDirection)
end)
Probe("Character", "DevComputerMovementMode ClickToMove walks to a clicked point", STARTER_PLAYER, "mouse: click the floor 10 studs ahead", function()
	Player.DevComputerMovementMode = Enum.DevComputerMovementMode.ClickToMove
	local Start = Root().Position
	Waits(2)
	return "moved " .. V(Root().Position - Start)
end)

-- Roblox's player scripts (the PlayerModule a client adds when StarterPlayerScripts has none)
Probe("Roblox's player scripts", "PlayerScripts:RegisterComputerMovementMode adds a choice for the player", PLAYER, "none", function()
	return "PlayerModule " .. tostring(Player.PlayerScripts:FindFirstChild("PlayerModule") ~= nil)
end)
Probe("Roblox's player scripts", "the touch jump button and thumbstick follow DevTouchMovementMode", STARTER_PLAYER, "touch", function()
	Player.DevTouchMovementMode = Enum.DevTouchMovementMode.DPad
	Waits(0.5)
	local Gui = Player.PlayerGui:FindFirstChild("TouchGui")
	return "TouchGui " .. tostring(Gui ~= nil)
end)
Probe("Roblox's player scripts", "GuiService.TouchControlsEnabled false hides the touch controls", "https://create.roblox.com/docs/reference/engine/classes/GuiService", "touch", function()
	game:GetService("GuiService").TouchControlsEnabled = false
	Waits(0.5)
	local Gui = Player.PlayerGui:FindFirstChild("TouchGui")
	return "TouchGui shown " .. tostring(Gui ~= nil and Gui.Enabled)
end)
Probe("Roblox's player scripts", "the default camera on a gamepad: Thumbstick2 turns it", CAMERA, "gamepad: Thumbstick2 right 1 s", function()
	return "look " .. V(Camera().CFrame.LookVector)
end)
Probe("Roblox's player scripts", "the gamepad left stick walks and ButtonA jumps", HUMANOID, "gamepad: Thumbstick1 up 1 s, ButtonA", function()
	return string.format("%s, MoveDirection %s", Humanoid():GetState().Name, V(Humanoid().MoveDirection))
end)

-- Input
Probe("Input", "a desktop client's devices", UIS, "none", function()
	return string.format("keyboard %s mouse %s touch %s gamepad %s, preferred %s", tostring(UserInputService.KeyboardEnabled), tostring(UserInputService.MouseEnabled), tostring(UserInputService.TouchEnabled), tostring(UserInputService.GamepadEnabled), UserInputService.PreferredInput.Name)
end)
Probe("Input", "GetLastInputType after a key and a mouse move", UIS, "keyboard: Q; mouse: move 10 px", function()
	return "last " .. UserInputService:GetLastInputType().Name
end)
Probe("Input", "gameProcessedEvent is true for a click on a TextButton and false on the world", UIS, "mouse: click the button, then the floor", function()
	return "see the PlayLog's InputBegan lines"
end)
Probe("Input", "GetMouseLocation counts from the window's top-left, the top bar included", UIS, "mouse: move to 400 300", function()
	return "at " .. tostring(UserInputService:GetMouseLocation())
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
	local Mouse = game:GetService("Players").LocalPlayer:GetMouse()
	local Camera = workspace.CurrentCamera
	local Viewport = Camera:ViewportPointToRay(Camera.ViewportSize.X / 2, Camera.ViewportSize.Y / 2, 5)
	return string.format("ray origin %s, Origin %s, camera %s, NearPlaneZ %.3f, ViewportPointToRay depth 5 origin %s", tostring(Mouse.UnitRay.Origin), tostring(Mouse.Origin.Position), tostring(Camera.CFrame.Position), Camera.NearPlaneZ, tostring(Viewport.Origin))
end)
Probe("Input", "MouseDeltaSensitivity scales GetMouseDelta while the mouse is locked", UIS, "mouse: lock to centre, move 100 px", function()
	return string.format("sensitivity %.2f, delta %s", UserInputService.MouseDeltaSensitivity, tostring(UserInputService:GetMouseDelta()))
end)
Probe("Input", "ContextActionService: an action bound later with the same priority takes the key first", CAS, "keyboard: Q", function()
	local Order = {}
	ContextActionService:BindAction("First", function()
		table.insert(Order, "First")
		return Enum.ContextActionResult.Pass
	end, false, Enum.KeyCode.Q)
	ContextActionService:BindAction("Second", function()
		table.insert(Order, "Second")
		return Enum.ContextActionResult.Pass
	end, false, Enum.KeyCode.Q)
	Waits(1)
	return table.concat(Order, " ")
end)
Probe("Input", "ContextActionService: Sink stops lower actions and UserInputService still hears the key", CAS, "keyboard: E", function()
	return "see the PlayLog"
end)
Probe("Input", "a held key repeats no InputBegan", UIS, "keyboard: hold Q 1 s", function()
	return "see the PlayLog's InputBegan count"
end)
Probe("Input", "Mouse.Hit and Target over a part, and TargetFilter", MOUSE, "mouse: point at the wall", function()
	local M = Player:GetMouse()
	local Target = M.Target and M.Target.Name or "nil"
	M.TargetFilter = M.Target
	task.wait()
	return string.format("target %s, then %s", Target, M.Target and M.Target.Name or "nil")
end)
Probe("Input", "Mouse.Icon replaces the cursor image", MOUSE, "none", function()
	Player:GetMouse().Icon = "rbxasset://textures/ArrowCursor.png"
	return "icon " .. Player:GetMouse().Icon
end)

-- World input
Probe("World input", "ClickDetector.MaxActivationDistance (32 by default) stops clicks from further away", CLICK, "mouse: click the wall from 40 studs", function()
	return "see the PlayServer log"
end)
Probe("World input", "ProximityPrompt.HoldDuration: Triggered only after the hold", PROMPT, "keyboard: hold E for half the HoldDuration, then all of it", function()
	return "see the PlayLog"
end)
Probe("World input", "ProximityPrompt hides beyond MaxActivationDistance", PROMPT, "keyboard: walk away with S", function()
	return "see the PlayLog's PromptHidden"
end)
Probe("World input", "Tool.RequiresHandle false equips a Tool without a Handle", TOOL, "keyboard: 1", function()
	local Tool = Player.Character:FindFirstChildOfClass("Tool")
	return "equipped " .. (Tool and Tool.Name or "nothing")
end)
Probe("World input", "Tool.ManualActivationOnly stops a click from activating it", TOOL, "keyboard: 1; mouse: click", function()
	return "see the PlayLog"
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
	return string.format("player scripts %d, character scripts %s", #Player.PlayerScripts:GetChildren(), tostring(Player.Character:FindFirstChild("Animate") ~= nil))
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
Probe("Sound", "a playing Sound's TimePosition advances and Ended fires", SOUND, "none", function()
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
	local Count = S.DidLoop:Wait()
	S:Stop()
	return "loops " .. tostring(Count)
end)
Probe("Sound", "PlaybackSpeed 2 halves the time to Ended", SOUND, "none", function()
	local S = Instance.new("Sound")
	S.SoundId = "rbxasset://sounds/electronicpingshort.wav"
	S.PlaybackSpeed = 2
	S.Parent = SoundService
	local T = os.clock()
	S:Play()
	S.Ended:Wait()
	return string.format("%.2f s for %.2f", os.clock() - T, S.TimeLength)
end)
Probe("Sound", "Pause keeps TimePosition and Resume continues", SOUND, "none", function()
	return "see the probe's TimePosition lines"
end)
Probe("Sound", "a Sound in a part is quieter far away (RollOffMode Inverse)", SOUND, "server: a part 50 studs away with a playing Sound", function()
	return "see SoundService's listener"
end)

-- Teleport
Probe("Teleport", "TeleportService:GetLocalPlayerTeleportData is nil for a plain join", TELEPORT, "none", function()
	return "data " .. tostring(TeleportService:GetLocalPlayerTeleportData())
end)
Probe("Teleport", "TeleportAsync in a Studio play test fails with TeleportInitFailed", TELEPORT, "server: TeleportAsync to this place", function()
	local Result = Player.OnTeleport:Wait()
	return "state " .. Result.Name
end)
Probe("Teleport", "TeleportService:SetTeleportGui and GetTeleportGui keep the GUI", TELEPORT, "none", function()
	local G = Instance.new("ScreenGui")
	TeleportService:SetTeleportGui(G)
	return "same " .. tostring(TeleportService:GetTeleportGui() == G)
end)

-- Several players
Probe("Several players", "each client sees the other join and its character", PLAYERS, "two clients", function()
	return string.format("%d players, characters %d", #Players:GetPlayers(), (function()
		local N = 0
		for _, P in Players:GetPlayers() do
			N += if P.Character then 1 else 0
		end
		return N
	end)())
end)
Probe("Several players", "PlayerRemoving fires on the other client when one leaves", PLAYERS, "two clients: the second leaves", function()
	return "removed " .. Players.PlayerRemoving:Wait().Name
end)
Probe("Several players", "another player's character moves on this client as on its own", PLAYERS, "two clients: the second holds W 1 s", function()
	return "see the other character's root"
end)

return Probes
