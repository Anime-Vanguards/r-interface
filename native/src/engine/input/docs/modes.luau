-- Camera types, camera modes, camera movement modes and movement modes as the items of those enums are described in Roblox's reference
-- (create.roblox.com/docs/reference/engine/enums/<Enum>): a case per item, its description as the quote. Run with Roblox's own player
-- scripts from this machine's Studio install, as `r-interface play` runs them. A desktop client with a keyboard and a mouse;
-- modes_touch.luau has a touch device's.
local UIS = UserInputService :: any
local Player = Players.LocalPlayer :: any
local Any = Enum :: any
local Settings = UserSettings():GetService("UserGameSettings") :: any
local FLOOR = Vector3.new(0, 900, 0)

-- Roblox's own camera and control scripts, which r-engine reads from the user's Studio install as it runs. A machine without one (CI)
-- can't run these cases: each is recorded as not run, a miss. Each case runs in an engine of its own (docs_tests.rs
-- `docs_each`): the camera scripts keep what one case did to them
Install(PlayerScripts())
local RunCase = Case
local function Case(Page, Quote, Body, Options)
	local Opts = table.clone(Options or {})
	Opts.install, Opts.line = true, Opts.line or debug.info(2, "l")
	RunCase(Page, Quote, Body, Opts)
end
Frames(2)

-- What a player's properties take from StarterPlayer as they join (a client can't set the developer's modes on the player itself)
local STARTER = { DevComputerCameraMode = "DevComputerCameraMovementMode", DevTouchCameraMode = "DevTouchCameraMovementMode" }
local StarterPlayer = game:GetService("StarterPlayer") :: any

-- Sets each property in `Set` ("Settings.<name>": the player's own setting) and returns a function that puts them back
local function With(Set)
	local Was = {}
	for Name, Value in Set do
		local Own = string.match(Name, "^Settings%.(.+)$")
		local Target, Property = if Own then Settings else StarterPlayer, Own or STARTER[Name] or Name
		table.insert(Was, { Target, Property, Target[Property] })
		Target[Property] = Value
	end
	Join()
	return function()
		for _, Row in Was do
			Row[1][Row[2]] = Row[3]
		end
		Join()
	end
end

-- The local player as a character that stands on a wide floor, its camera on it; puts everything back after
local function Play(Set, Body)
	local Camera = workspace.CurrentCamera
	local Before = { Player.Character, Camera.CameraType, Camera.CameraSubject, Camera.CFrame }
	local PutBack = With(Set)
	local Model = New("Model", { Name = "Walker" })
	local function Limb(Name, Size, Offset)
		return New("Part", { Name = Name, Size = Size, Position = FLOOR + Offset, CanCollide = Name == "Torso" or Name == "Head" }, Model)
	end
	local Root = Limb("HumanoidRootPart", Vector3.new(2, 2, 1), Vector3.new(0, 3, 0))
	for Name, Row in {
		Torso = { Vector3.new(2, 2, 1), Vector3.new(0, 3, 0) },
		Head = { Vector3.new(2, 1, 1), Vector3.new(0, 4.5, 0) },
		["Left Leg"] = { Vector3.new(1, 2, 1), Vector3.new(-0.5, 1, 0) },
		["Right Leg"] = { Vector3.new(1, 2, 1), Vector3.new(0.5, 1, 0) },
	} do
		New("WeldConstraint", { Part0 = Root, Part1 = Limb(Name, Row[1], Row[2]) }, Root)
	end
	Model.PrimaryPart = Root
	local Humanoid = New("Humanoid", { RequiresNeck = false }, Model) :: any
	local Floor = New("Part", { Name = "Floor", Anchored = true, Size = Vector3.new(400, 1, 400), Position = FLOOR - Vector3.new(0, 0.5, 0) }, workspace)
	Model.Parent = workspace
	Player.Character = Model
	Camera.CameraSubject = Humanoid
	Camera.CameraType = Enum.CameraType.Custom
	Move(400, 300)
	Frames(30)
	local Ok, Message = pcall(Body, { Camera = Camera, Humanoid = Humanoid, Root = Root, Model = Model, Floor = Floor })
	for _, Name in { "W", "A", "S", "D", "Left", "Right" } do
		Send({ type = "key", key = Name, down = false })
	end
	PutBack()
	Camera.CameraType = Enum.CameraType.Scriptable
	Frames(2)
	Player.Character = Before[1]
	Model:Destroy()
	Floor:Destroy()
	Camera.CameraSubject, Camera.CFrame = Before[3], Before[4]
	Camera.CameraType = Before[2]
	UIS.MouseBehavior = Enum.MouseBehavior.Default
	Frames(2)
	if not Ok then
		error(Message, 0)
	end
end

local function Hold(Name, On)
	Send({ type = "key", key = Name, down = On })
end

local function V3(Got, Want, What, Slack)
	if not ((Got - Want).Magnitude <= (Slack or 0.05)) then
		error(string.format("%s: got %s, want %s", What, tostring(Got), tostring(Want)), 2)
	end
end

local function Flat(V)
	return V * Vector3.new(1, 0, 1)
end

-- The degrees `B` is turned about the up axis from `A`
local function TurnedBy(A, B)
	local One, Two = Flat(A.LookVector).Unit, Flat(B.LookVector).Unit
	return math.deg(math.acos(math.clamp(One:Dot(Two), -1, 1)))
end

-- The degrees between where `Camera` looks and the direction of the character's head
local function OffCentre(Scene)
	local Head = Scene.Model.Head.Position
	local Way = (Head - Scene.Camera.CFrame.Position).Unit
	return math.deg(math.acos(math.clamp(Way:Dot(Scene.Camera.CFrame.LookVector), -1, 1)))
end

-- A right-button drag by `X` px across
local function RightDrag(X)
	Down(400, 300, 2)
	Frames()
	for _ = 1, 5 do
		Send({ type = "move", dx = X / 5, dy = 0 })
		Frames()
	end
	Up(400, 300, 2)
	Frames(2)
end

-- The character walks by keyboard to the camera's right for `Seconds` (1 unless given)
local function WalkRight(Seconds)
	Hold("D", true)
	Frames(60 * (Seconds or 1))
	Hold("D", false)
	Frames(2)
end

local STUDIO = "Roblox's own camera script does otherwise here; a Studio recording is asked for (camera_orbital_watch)"

-- Enum.CameraType
Case("CameraType.Custom", "Default mode used by Roblox core scripts", function()
	-- (Camera.CameraType's own default is Fixed: the player's camera is Custom because the scripts make it so)
	Eq(Instance.new("Camera").CameraType, Enum.CameraType.Fixed, "a new Camera's type")
	-- (this case's engine is fresh, its camera untouched by the case before: docs_each. Nothing here writes CameraType: the player gets a
	-- character, and the scripts take the camera up)
	local Model = New("Model", { Name = "Walker" })
	local Root = New("Part", { Name = "HumanoidRootPart", Size = Vector3.new(2, 2, 1), Position = FLOOR + Vector3.new(0, 3, 0) }, Model)
	New("Part", { Name = "Head", Size = Vector3.new(2, 1, 1), Position = FLOOR + Vector3.new(0, 4.5, 0), CanCollide = false }, Model)
	New("WeldConstraint", { Part0 = Root, Part1 = Model.Head }, Root)
	Model.PrimaryPart = Root
	New("Humanoid", { RequiresNeck = false }, Model)
	local Floor = New("Part", { Anchored = true, Size = Vector3.new(40, 1, 40), Position = FLOOR - Vector3.new(0, 0.5, 0) }, workspace)
	Model.Parent = workspace
	Player.Character = Model
	-- (a fixed 2 s for the scripts to take the character up)
	Frames(120)
	local Type = workspace.CurrentCamera.CameraType
	Player.Character = nil
	Model:Destroy()
	Floor:Destroy()
	Eq(Type, Enum.CameraType.Custom, "the player's camera once it has a character, with Roblox's scripts running")
end)
Case("CameraType.Fixed", "Camera is stationary", function()
	Play({}, function(Scene)
		Scene.Camera.CameraType = Enum.CameraType.Fixed
		Frames(2)
		local Before = Scene.Camera.CFrame
		Scene.Humanoid:Move(Vector3.xAxis)
		for _ = 1, 60 do
			Scene.Humanoid:Move(Vector3.xAxis)
			Frames()
		end
		Eq(Scene.Camera.CFrame, Before, "the camera after the character walked for a second")
	end)
end)
local function ByType(Item, Quote, Body, Known)
	local Opts = if type(Known) == "table" then Known else { known = Known }
	Case(`CameraType.{Item}`, Quote, function()
		Play({}, function(Scene)
			Scene.Camera.CameraType = Any.CameraType[Item]
			-- (a fixed 2 s for Roblox's camera script to take the type up, then the case checks: seen with the scripts of Studio 0.751's
			-- install, a type set a moment before does not act yet. The reference gives no time)
			Frames(120)
			Body(Scene)
		end)
	end, { line = debug.info(2, "l"), known = Opts.known, studio = Opts.studio })
end
-- Walks the character 20 studs to a side and turns it a quarter round, without the controls: its model pivoted
local function Carry(Scene)
	local Root = Scene.Root
	Scene.Model:PivotTo(Root.CFrame * CFrame.Angles(0, math.pi / 2, 0) + Vector3.new(20, 0, 5))
	Frames()
end
ByType("Attach", "Camera moves with the subject at a fixed offset and will rotate as the subject rotates", function(Scene)
	local Offset = Scene.Root.CFrame:ToObjectSpace(Scene.Camera.CFrame)
	local Before = Scene.Camera.CFrame
	Carry(Scene)
	local After = Scene.Root.CFrame:ToObjectSpace(Scene.Camera.CFrame)
	V3(After.Position, Offset.Position, "the camera's offset in the subject's space", 0.2)
	V3(After.LookVector, Offset.LookVector, "where it looks in the subject's space")
	Near(TurnedBy(Before, Scene.Camera.CFrame), 90, "degrees the camera turned for the subject's quarter turn", 1)
end)
-- (CameraType.Watch and CameraType.Orbital follow a Studio 0.751 play test of this very rig and these moves, recording
-- parity/camera_types_rig/2026-12-18-102009-a68450: the reference's "stationary" and "fixed Y" are not what its camera script does. That
-- play test's frames came 1/240 s apart: its lifted root fell 0.003, 0.010, 0.020 ... 0.266 studs over its first 12 frames and its camera
-- with it, as r-engine's does in frames of 1/240 s, to 0.001 (recording parity/camera_types_rig_2/2026-12-18-102958-65ca30). So these cases
-- step frames of RECORDED_FRAME after the move, and each number is within 0.01 of both sessions' values)
-- The frame time of the Studio play tests camera_types_rig and camera_types_rig_2 ran at, measured from camera_types_rig_2's falling root
-- (recording parity/camera_types_rig_2/2026-12-18-102958-65ca30). The recordings don't state it; read it from them here once they do.
local RECORDED_FRAME = 1 / 240
local function StepRecorded(Count)
	for _ = 1, Count do
		StepDisplay(RECORDED_FRAME)
	end
	Flush()
	UpdateAll()
end
local function Within(Got, Low, High, What)
	if not (Got >= Low - 0.01 and Got <= High + 0.01) then
		error(string.format("%s: got %.3f, want %.3f to %.3f", What, Got, Low, High), 2)
	end
end
ByType("Watch", "Camera is stationary but will rotate to keep the subject in the center of the screen", function(Scene)
	local Before = Scene.Camera.CFrame
	Scene.Model:PivotTo(Scene.Root.CFrame * CFrame.Angles(0, math.pi / 2, 0) + Vector3.new(20, 0, 5))
	for _, Count in { 1, 4, 55 } do
		StepRecorded(Count)
		local By = Scene.Camera.CFrame.Position - Before.Position
		Within(By.X, 8.304, 8.307, `X the camera moved by, {Count + 1} frames on`)
		Within(By.Y, -1.344, -1.343, "its Y")
		Within(By.Z, -2.938, -2.937, "its Z")
		Within(TurnedBy(Before, Scene.Camera.CFrame), 70.52, 70.52, "degrees it turned")
		Within(OffCentre(Scene), 0, 0.02, "degrees the subject is off the centre of the screen")
	end
end, { studio = "the camera moves partway towards the subject, recording parity/camera_types_rig/2026-12-18-102009-a68450" })
ByType("Track", "Camera moves with the subject but does not rotate automatically", function(Scene)
	local Before, From = Scene.Camera.CFrame, Scene.Root.Position
	Carry(Scene)
	V3(Scene.Camera.CFrame.Position - Before.Position, Scene.Root.Position - From, "how far the camera moved", 0.2)
	V3(Scene.Camera.CFrame.LookVector, Before.LookVector, "where it looks")
end)
ByType("Follow", "Camera moves with the subject and rotates to keep the subject in the center", function(Scene)
	local Before = Scene.Camera.CFrame
	Carry(Scene)
	Is((Scene.Camera.CFrame.Position - Before.Position).Magnitude > 5, "the camera moved")
	Is(TurnedBy(Before, Scene.Camera.CFrame) > 5, "it turned")
	Near(OffCentre(Scene), 0, "degrees the subject is off the centre of the screen", 1)
end)
ByType("Orbital", "The camera has a fixed Y position, but can be rotated around the player", function(Scene)
	local Before = Scene.Camera.CFrame
	Scene.Model:PivotTo(Scene.Root.CFrame + Vector3.new(10, 4, 0))
	for _, Row in { { 1, 3.997, 3.997 }, { 4, 3.928, 3.949 }, { 55, -0.062, -0.054 } } do
		StepRecorded(Row[1])
		local By = Scene.Camera.CFrame.Position - Before.Position
		Within(By.X, 10, 10, "X the camera moved by")
		Within(By.Z, 0, 0, "its Z")
		Within(By.Y, Row[2], Row[3], "its Y")
		Within(TurnedBy(Before, Scene.Camera.CFrame), 0, 0, "degrees it turned")
	end
end, { studio = "the camera's Y follows the subject as it falls, recording parity/camera_types_rig/2026-12-18-102009-a68450" })

-- Enum.CameraMode
Case("CameraMode.LockFirstPerson", "Exclusively first person camera. In first person mode, the player's camera is zoomed all the way in", function()
	Play({ CameraMode = Enum.CameraMode.LockFirstPerson }, function(Scene)
		Frames(2)
		local Head = Scene.Model.Head.Position
		Is((Scene.Camera.CFrame.Position - Head).Magnitude < 1.5, "the camera is at the head")
		Send({ type = "wheel", x = 400, y = 300, notches = -3 })
		Frames(2)
		Is((Scene.Camera.CFrame.Position - Head).Magnitude < 1.5, "it stays there when the wheel turns back")
		local Before = Scene.Camera.CFrame
		Send({ type = "move", dx = 100, dy = 0 })
		Frames(2)
		Is(TurnedBy(Before, Scene.Camera.CFrame) > 10, "moving the mouse turns it")
	end)
end)
Case("GuiButton.Modal", "Unless there is a visible GUI present with the GuiButton.Modal property set to true, the mouse will be locked and the user's camera will turn as the mouse moves", function(Gui)
	Play({ CameraMode = Enum.CameraMode.LockFirstPerson }, function(Scene)
		Frames(5)
		Eq(UIS.MouseBehavior, Enum.MouseBehavior.LockCenter, "MouseBehavior in first person")
		-- (one move of 60 px to the right: the degrees the camera turned about the vertical by it, and how far the pointer went. The
		-- recording has the angle between its two look directions, 27.63 degrees: a turn of 30 with the camera 22.7 degrees down, 15 and the
		-- 7.7 of its first move of 30, 20, whose 16.13 degrees are a turn of 15 and those 7.7)
		local function Moved()
			Frames(30)
			local Before, At = Scene.Camera.CFrame, UIS:GetMouseLocation()
			Send({ type = "move", dx = 60, dy = 0 })
			Frames(5)
			return TurnedBy(Before, Scene.Camera.CFrame), UIS:GetMouseLocation() - At
		end
		local Button = New("TextButton", { Modal = true, Visible = false, Size = UDim2.fromOffset(50, 50) }, Gui)
		local function Check(Name, Free)
			local Turned, Pointer = Moved()
			Near(Turned, if Free then 0 else 30, "degrees the camera turned " .. Name, 0.05)
			Eq(Pointer, if Free then Vector2.new(60, 0) else Vector2.zero, "how far the pointer moved " .. Name)
			Eq(UIS.MouseBehavior, Enum.MouseBehavior.LockCenter, "MouseBehavior " .. Name)
		end
		Check("with it hidden", false)
		Button.Visible = true
		Check("with a visible Modal button", true)
		Down(400, 300, 2)
		Check("with the right button held beside it", false)
		Up(400, 300, 2)
		Check("with the right button let go", true)
		Button.Visible = false
		Check("with it hidden again", false)
	end)
end, {
	studio = "a visible Modal button frees the mouse in first person and the camera stays, but MouseBehavior still reads LockCenter; the right button held beside it locks the mouse again, recordings docs_input_play_11 and docs_input_play_13, made with our own automation tool",
})

-- The camera movement modes on a computer: through the player's setting (with the developer's UserChoice) and through the developer's
-- property, which a server sets and a joining player takes from StarterPlayer
local COMPUTER = {
	Classic = function(Scene)
		local Before = Scene.Camera.CFrame
		local From = Scene.Root.Position
		WalkRight()
		Near(TurnedBy(Before, Scene.Camera.CFrame), 0, "degrees the camera turned while the player walked right", 0.5)
		V3(Flat(Scene.Camera.CFrame.Position - Before.Position), Flat(Scene.Root.Position - From), "how far it moved with the player", 0.5)
		Is((Scene.Root.Position - From).Magnitude > 8, "the player walked")
	end,
	Follow = function(Scene)
		local Before = Scene.Camera.CFrame
		local From = Scene.Root.Position
		-- (a fixed 3 s walk, then the case checks. Seen with the scripts of Studio 0.751's install: a following camera starts to turn about 1.5 s into a walk. The reference gives no time)
		WalkRight(3)
		Is(TurnedBy(Before, Scene.Camera.CFrame) > 10, "the camera turned while the player walked right")
		Is((Scene.Root.Position - From).Magnitude > 5, "the player walked")
		Near(OffCentre(Scene), 0, "degrees the player is off the centre of the screen", 3)
	end,
	Orbital = function(Scene)
		-- (the reference: "The camera has a fixed Y position". A Studio 0.751 play test's camera rises with the jump: Space held for 10
		-- frames, the root rose 7.27 and the camera's Y 7.269 at most in both sessions, recording
		-- parity/camera_orbital_watch_2/2026-12-18-090824-f55c51. The case follows Studio)
		local Before, From = Scene.Camera.CFrame, Scene.Root.Position
		Hold("Space", true)
		local Camera, Root = 0, 0
		for Frame = 1, 90 do
			if Frame == 10 then
				Hold("Space", false)
			end
			Frames()
			Camera = math.max(Camera, Scene.Camera.CFrame.Position.Y - Before.Position.Y)
			Root = math.max(Root, Scene.Root.Position.Y - From.Y)
		end
		Is(Root > 5, `the player jumped (rose {Root})`)
		Near(Camera, Root, "how far the camera's Y rose against how far the root did", 0.01)
		Frames(40)
		RightDrag(100)
		Is(TurnedBy(Before, Scene.Camera.CFrame) > 10, "a right-button drag turns it round the player")
		Near(Scene.Camera.CFrame.Position.Y, Before.Position.Y, "its Y after the drag")
	end,
	CameraToggle = function(Scene)
		local function MouseTurns()
			local Before = Scene.Camera.CFrame
			Send({ type = "move", dx = 80, dy = 0 })
			Frames(2)
			return TurnedBy(Before, Scene.Camera.CFrame) > 10
		end
		local function RightClick()
			Down(400, 300, 2)
			Up(400, 300, 2)
			Frames(2)
		end
		-- (which of the two it starts in is not in the reference)
		local First = MouseTurns()
		RightClick()
		Eq(MouseTurns(), not First, "whether the mouse turns the camera after a right click")
		RightClick()
		Eq(MouseTurns(), First, "whether it does after the next right click")
		RightClick()
		Eq(MouseTurns(), not First, "whether it does after a third")
	end,
}
local QUOTES = {
	Classic = "Camera tracks the player but will not automatically rotate if the player walks left or right",
	Follow = "Camera tracks the player and automatically rotates if the player walks left or right",
	Orbital = "The camera has a fixed Y position, but can be rotated around the player",
	CameraToggle = "The camera toggles between locked and free rotation with the right mouse button",
	Default = "The default camera movement mode is classic",
}
local Dev = Any.DevComputerCameraMovementMode
for _, Name in { "Default", "Classic", "Follow", "Orbital", "CameraToggle" } do
	Case(`ComputerCameraMovementMode.{Name}`, QUOTES[Name], function()
		Play({ DevComputerCameraMode = Dev.UserChoice, ["Settings.ComputerCameraMovementMode"] = Any.ComputerCameraMovementMode[Name] }, COMPUTER[if Name == "Default" then "Classic" else Name])
	end, { studio = if Name == "Orbital" then "the camera's Y rises with the player's jump, recording parity/camera_orbital_watch_2/2026-12-18-090824-f55c51" else nil })
end
for _, Name in { "Classic", "Follow", "Orbital", "CameraToggle" } do
	Case(`DevComputerCameraMovementMode.{Name}`, "Overwrites the player's camera movement mode setting on a computer. " .. QUOTES[Name], function()
		-- (the player's own setting is another one)
		local Own = if Name == "Follow" then "Classic" else "Follow"
		Play({ DevComputerCameraMode = Dev[Name], ["Settings.ComputerCameraMovementMode"] = Any.ComputerCameraMovementMode[Own] }, COMPUTER[Name])
	end, { studio = if Name == "Orbital" then "the camera's Y rises with the player's jump, recording parity/camera_orbital_watch_2/2026-12-18-090824-f55c51" else nil })
end
Case("DevComputerCameraMovementMode.UserChoice", "The camera will move based on the player's settings", function()
	Play({ DevComputerCameraMode = Dev.UserChoice, ["Settings.ComputerCameraMovementMode"] = Any.ComputerCameraMovementMode.Classic }, function(Scene)
		COMPUTER.Classic(Scene)
		-- (the player changes the setting while they play)
		Settings.ComputerCameraMovementMode = Any.ComputerCameraMovementMode.Follow
		Frames(60)
		COMPUTER.Follow(Scene)
	end)
end)

-- Enum.DevCameraOcclusionMode
Case("DevCameraOcclusionMode.Invisicam", "Any objects between the camera and its subject become translucent locally", function()
	Play({ DevCameraOcclusionMode = Any.DevCameraOcclusionMode.Invisicam }, function(Scene)
		local At, Head = Scene.Camera.CFrame.Position, Scene.Model.Head.Position
		local Between = New("Part", { Anchored = true, Size = Vector3.new(6, 6, 0.5), CFrame = CFrame.lookAt(At:Lerp(Head, 0.5), Head) }, workspace)
		local Aside = New("Part", { Anchored = true, Size = Vector3.one, Position = Head + Vector3.new(30, 0, 0) }, workspace)
		Frames(5)
		local Through, Other = Between.LocalTransparencyModifier, Aside.LocalTransparencyModifier
		local Still = Scene.Camera.CFrame.Position
		Between.Position += Vector3.new(40, 0, 0)
		Frames(5)
		local Gone = Between.LocalTransparencyModifier
		Between:Destroy()
		Aside:Destroy()
		Is(Through > 0 and Through < 1, "a part between them is translucent (" .. Through .. ")")
		Eq(Other, 0, "LocalTransparencyModifier of a part beside them")
		V3(Still, At, "where the camera is", 0.2)
		Eq(Gone, 0, "LocalTransparencyModifier once the part is out of the way")
	end)
end)

-- The movement modes on a computer. A click on the floor, `Offset` from the character, with the right button unless `Button` says
-- otherwise: the documentation names no button, and a Studio play test's character walks to a right click and not to a left one
-- (recording docs_input_play_12, 2026-12-20-155636-b448d2, three play tests alike; presses of 0.1 s)
local function ClickFloor(Scene, Offset, Button)
	local Goal = Flat(Scene.Root.Position) + Vector3.new(0, FLOOR.Y, 0) + Offset
	local At, Seen = Scene.Camera:WorldToViewportPoint(Goal)
	Is(Seen, "the goal is on the screen")
	Click(At.X, At.Y, Button or 2)
	return Goal
end
local MOVES = {
	KeyboardMouse = function(Scene)
		local From = Scene.Root.Position
		ClickFloor(Scene, Vector3.new(6, 0, 0))
		Frames(60)
		V3(Flat(Scene.Root.Position), Flat(From), "where the player is a second after a click on the floor", 0.3)
		local Forward = Flat(Scene.Camera.CFrame.LookVector).Unit
		Hold("W", true)
		Frames(60)
		Hold("W", false)
		Frames(10)
		local Way = Flat(Scene.Root.Position - From)
		Is(Way.Magnitude > 8, "W walks the player")
		Near(Way.Unit:Dot(Forward), 1, "how far along the camera's look it walked", 0.02)
		local Before = Scene.Camera.CFrame
		RightDrag(100)
		Is(TurnedBy(Before, Scene.Camera.CFrame) > 10, "the mouse steers the camera")
	end,
	ClickToMove = function(Scene)
		local From = Scene.Root.Position
		ClickFloor(Scene, Vector3.new(8, 0, 0), 1)
		Frames(90)
		V3(Flat(Scene.Root.Position), Flat(From), "where the player is after a left click", 0.2)
		local Goal = ClickFloor(Scene, Vector3.new(8, 0, 0))
		Frames(90)
		V3(Flat(Scene.Root.Position), Flat(Goal), "where the player is after the click", 1.5)
		-- ("will automatically jump when reaching a surmountable obstacle")
		local Wall = New("Part", { Anchored = true, Size = Vector3.new(1, 3, 40), Position = Goal + Vector3.new(5, 1.5, 0) }, workspace)
		Frames(5)
		local Next = ClickFloor(Scene, Vector3.new(10, 0, 0))
		local Top = 0
		for _ = 1, 150 do
			Frames()
			Top = math.max(Top, Scene.Root.Position.Y - FLOOR.Y)
		end
		Wall:Destroy()
		Is(Top > 5, "the player jumps at a 3-stud wall in the way")
		V3(Flat(Scene.Root.Position), Flat(Next), "where the player is after the next click", 1.5)
	end,
}
local DevMove = Any.DevComputerMovementMode
for Name, Row in {
	Default = { "The movement mode has not been explicitly set and behaves identically to KeyboardMouse", "KeyboardMouse" },
	KeyboardMouse = { "The player moves their character using keyboard keys and steers the camera with the mouse", "KeyboardMouse" },
	ClickToMove = { "The player moves their character by clicking a destination in the game world; the character automatically navigates there and jumps over surmountable obstacles", "ClickToMove" },
} do
	Case(`ComputerMovementMode.{Name}`, Row[1], function()
		Play({ DevComputerMovementMode = DevMove.UserChoice, ["Settings.ComputerMovementMode"] = Any.ComputerMovementMode[Name] }, MOVES[Row[2]])
	end)
end
for Name, Quote in {
	KeyboardMouse = "The player's character will be controlled using the keyboard and mouse",
	ClickToMove = "Players can only move through the experience by clicking a target location. The player's character will automatically jump when reaching a surmountable obstacle/gap while moving to the click destination",
} do
	Case(`DevComputerMovementMode.{Name}`, Quote, function()
		local Own = if Name == "KeyboardMouse" then "ClickToMove" else "KeyboardMouse"
		Play({ DevComputerMovementMode = DevMove[Name], ["Settings.ComputerMovementMode"] = Any.ComputerMovementMode[Own] }, MOVES[Name])
	end)
end
-- (a Studio 0.751 play test agrees: W sent through CreateVirtualInput walked its character 0.00 studs in a second in ClickToMove, and 16
-- studs in KeyboardMouse, recordings parity/click_to_move/2026-12-18-082605-b44c41 and 2026-12-18-084720-e1b8a7)
Case("DevComputerMovementMode.ClickToMove", "Players can only move through the experience by clicking a target location", function()
	Play({ DevComputerMovementMode = DevMove.ClickToMove }, function(Scene)
		local From = Scene.Root.Position
		Hold("W", true)
		Frames(60)
		Hold("W", false)
		Frames(5)
		V3(Scene.Root.Position, From, "where the player is after a second of W", 0.2)
	end)
end)
Case("DevComputerMovementMode.UserChoice", "Allows players to choose their desired control scheme from the in-experience menu", function()
	Play({ DevComputerMovementMode = DevMove.UserChoice, ["Settings.ComputerMovementMode"] = Any.ComputerMovementMode.KeyboardMouse }, function(Scene)
		MOVES.KeyboardMouse(Scene)
		-- (the camera back to where it looked from: turned, the click behind the wall would be on the wall)
		RightDrag(-100)
		-- (the player chooses the other scheme while they play)
		Settings.ComputerMovementMode = Any.ComputerMovementMode.ClickToMove
		Frames(60)
		MOVES.ClickToMove(Scene)
	end)
end)
Case("DevComputerMovementMode.Scriptable", "Disables all default controls and allows you to script your own control scheme", function()
	Play({ DevComputerMovementMode = DevMove.Scriptable }, function(Scene)
		local From = Scene.Root.Position
		Hold("W", true)
		Hold("Space", true)
		Frames(60)
		Hold("W", false)
		Hold("Space", false)
		Frames()
		V3(Scene.Root.Position, From, "where the player is after a second of W and Space", 0.2)
		for _ = 1, 60 do
			Scene.Humanoid:Move(Vector3.xAxis)
			Frames()
		end
		Is((Scene.Root.Position - From).Magnitude > 8, "a script's own Move walks the player")
	end)
end)

-- ButtonR3 sent through UserInputService:CreateVirtualInput():SendKey with Roblox's player scripts running, as in a play test: what an
-- unmodified Studio 0.751.630.7511057 play test printed for it on a PC with no gamepad connected (recording
-- parity/virtual_input_keys/2026-12-17-170653-5f63cd, two identical repeats; Input.Position left out, as it follows the mouse)
Case("KeyCode.ButtonR3", "Gamepad `R3` button.", function()
	Play({}, function()
		Frames(30)
		local Log = {}
		local function Show(Name)
			return UIS[Name]:Connect(function(Input, Processed)
				table.insert(Log, `{string.gsub(Name, "^Input", "")} {Input.UserInputType.Name} {Input.KeyCode.Name} {Input.UserInputState.Name} delta={Input.Delta} processed={Processed}`)
			end)
		end
		local Connections = { Show("InputBegan"), Show("InputChanged"), Show("InputEnded") }
		local CAS = game:GetService("ContextActionService")
		CAS:BindAction("Probe", function(_, State, Input)
			table.insert(Log, `Action {State.Name} {Input.KeyCode.Name}`)
			return Enum.ContextActionResult.Pass
		end, false, Enum.KeyCode.ButtonR3)
		local Ok, Message = pcall(function()
			local Virtual = UIS:CreateVirtualInput()
			Virtual:SendKey(true, Enum.KeyCode.ButtonR3, false)
			Frames(2)
			local Held = {}
			for _, Input in UIS:GetKeysPressed() do
				table.insert(Held, Input.KeyCode.Name)
			end
			table.insert(Log, `IsKeyDown {UIS:IsKeyDown(Enum.KeyCode.ButtonR3)} pressed={table.concat(Held, ",")}`)
			Virtual:SendKey(false, Enum.KeyCode.ButtonR3, false)
			Frames(2)
			Eq(table.concat(Log, "; "), "Action Begin ButtonR3; Began Keyboard ButtonR3 Begin delta=0, 0, 0 processed=true; Changed MouseMovement None Change delta=0, 0, 0 processed=false; IsKeyDown true pressed=ButtonR3; Action End ButtonR3; Ended Keyboard ButtonR3 End delta=0, 0, 0 processed=true", "what UserInputService and ContextActionService report")
		end)
		CAS:UnbindAction("Probe")
		for _, Connection in Connections do
			Connection:Disconnect()
		end
		if not Ok then
			error(Message, 0)
		end
	end)
end)

Case("Humanoid.CameraOffset", "The offset is applied in object-space, relative to the orientation of the Humanoid's HumanoidRootPart. For example, an offset Vector3 value of (0, 10, 0) offsets the player's camera to 10 studs above the player's humanoid", function()
	Play({}, function(Scene)
		Frames(60)
		local Before = Scene.Camera.CFrame.Position
		Scene.Humanoid.CameraOffset = Vector3.new(0, 10, 0)
		Frames(30)
		local By = Scene.Camera.CFrame.Position - Before
		Near(By.Y, 10, "how far up the camera went", 0.01)
		Near(Vector3.new(By.X, 0, By.Z).Magnitude, 0, "how far sideways", 0.01)
		-- (object space: the root turned a quarter round, an offset along its X moves the camera along the world's Z)
		Scene.Humanoid.CameraOffset = Vector3.zero
		Scene.Root.CFrame = CFrame.new(Scene.Root.Position) * CFrame.Angles(0, math.pi / 2, 0)
		Frames(60)
		Before = Scene.Camera.CFrame.Position
		Scene.Humanoid.CameraOffset = Vector3.new(5, 0, 0)
		Frames(30)
		By = Scene.Camera.CFrame.Position - Before
		Near((By - Scene.Root.CFrame:VectorToWorldSpace(Vector3.new(5, 0, 0))).Magnitude, 0, "how far the camera is from moving 5 studs along the root's X", 0.05)
	end)
end)

