-- The camera movement modes and movement modes of a touch device, as the items of those enums are described in Roblox's reference
-- (create.roblox.com/docs/reference/engine/enums/<Enum>): a case per item, its description as the quote. Run with Roblox's own player
-- scripts from this machine's Studio install, as `r-interface play` runs them.
local Player = Players.LocalPlayer :: any
local Any = Enum :: any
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

local function Finger(Kind, X, Y, Index)
	Send({ type = Kind, x = X, y = Y, button = 1, finger = Index or 0 })
	Frames()
end

-- One finger from X, Y by ByX, ByY, kept down for `Held` frames, then lifted
local function Drag(X, Y, ByX, ByY, Held)
	Finger("down", X, Y)
	for Step = 1, 6 do
		Finger("move", X + ByX * Step / 6, Y + ByY * Step / 6)
	end
	Frames(Held or 1)
	Finger("up", X + ByX, Y + ByY)
	Frames(2)
end

local function Play(Set, Body)
	local Camera = workspace.CurrentCamera
	local Before = { Player.Character, Camera.CameraType, Camera.CameraSubject, Camera.CFrame }
	local PutBack = WithModes(Set)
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
	Frames(30)
	local Ok, Message = pcall(Body, { Camera = Camera, Humanoid = Humanoid, Root = Root, Model = Model })
	Send({ type = "up", x = 400, y = 300, button = 1, finger = 0 })
	PutBack()
	Camera.CameraType = Enum.CameraType.Scriptable
	Frames(2)
	Player.Character = Before[1]
	Model:Destroy()
	Floor:Destroy()
	Camera.CameraSubject, Camera.CFrame = Before[3], Before[4]
	Camera.CameraType = Before[2]
	Frames(2)
	if not Ok then
		error(Message, 0)
	end
end

local function Flat(V)
	return V * Vector3.new(1, 0, 1)
end

local function TurnedBy(A, B)
	local One, Two = Flat(A.LookVector).Unit, Flat(B.LookVector).Unit
	return math.deg(math.acos(math.clamp(One:Dot(Two), -1, 1)))
end

-- The character walks to the camera's right for `Seconds` (1 unless given), as a script moves it (so no finger turns the camera)
local function WalkRight(Scene, Seconds)
	local Way = Flat(Scene.Camera.CFrame.RightVector).Unit
	local PutBack = WithModes({ DevTouchMovementMode = Any.DevTouchMovementMode.Scriptable })
	for _ = 1, 60 * (Seconds or 1) do
		Scene.Humanoid:Move(Way)
		Frames()
	end
	Scene.Humanoid:Move(Vector3.zero)
	PutBack()
	Frames(2)
end

local CAMERAS = {
	Classic = function(Scene, Seconds)
		local Before, From = Scene.Camera.CFrame, Scene.Root.Position
		WalkRight(Scene, Seconds)
		Is((Scene.Root.Position - From).Magnitude > 8, "the player walked")
		Near(TurnedBy(Before, Scene.Camera.CFrame), 0, "degrees the camera turned while the player walked right", 0.5)
		Near((Flat(Scene.Camera.CFrame.Position - Before.Position) - Flat(Scene.Root.Position - From)).Magnitude, 0, "how far it is from moving with the player", 0.5)
	end,
	Follow = function(Scene)
		local Before, From = Scene.Camera.CFrame, Scene.Root.Position
		-- (a fixed 3 s walk, then the case checks. Seen with the scripts of Studio 0.751's install: a following camera starts to turn about 1.5 s into a walk. The reference gives no time)
		WalkRight(Scene, 3)
		Is((Scene.Root.Position - From).Magnitude > 5, "the player walked")
		Is(TurnedBy(Before, Scene.Camera.CFrame) > 10, "the camera turned while the player walked right")
	end,
	Orbital = function(Scene)
		local Before = Scene.Camera.CFrame
		Drag(400, 200, 150, -60)
		Is(TurnedBy(Before, Scene.Camera.CFrame) > 10, "a drag turns the camera round the player")
		Near(Scene.Camera.CFrame.LookVector.Y, Before.LookVector.Y, "its angle to the ground after the drag", 0.02)
		Near(Scene.Camera.CFrame.Position.Y, Before.Position.Y, "its Y after the drag", 0.05)
	end,
}
local Dev = Any.DevTouchCameraMovementMode
-- The touch enum calls both Default and Classic default modes. The camera guide describes Classic under UserChoice
-- (create.roblox.com/docs/workspace/camera, and /reference/engine/enums/DevTouchCameraMovementMode).
Case("TouchCameraMovementMode.Classic", "The camera remains at its zoom distance, tracking the player's character as it moves around the world. Players can also pitch the camera view up/down and orbit it around their character", function()
	Play({ DevTouchCameraMode = Dev.UserChoice, ["Settings.TouchCameraMovementMode"] = Any.TouchCameraMovementMode.Classic }, function(Scene)
		-- Walk as long as in Follow so that a delayed automatic turn would be visible.
		local Zoom = (Scene.Camera.CFrame.Position - Scene.Camera.Focus.Position).Magnitude
		CAMERAS.Classic(Scene, 3)
		Near((Scene.Camera.CFrame.Position - Scene.Camera.Focus.Position).Magnitude, Zoom, "zoom after walking")
		local Before = Scene.Camera.CFrame
		Drag(400, 200, 150, -60)
		Is(TurnedBy(Before, Scene.Camera.CFrame) > 10, "a drag orbits the camera")
		Is(math.abs(Scene.Camera.CFrame.LookVector.Y - Before.LookVector.Y) > 0.02, "the vertical part of the drag changes the pitch")
	end)
end)
Case("TouchCameraMovementMode.Default", "Default mode used by Roblox core scripts", function()
	Play({ DevTouchCameraMode = Dev.UserChoice, ["Settings.TouchCameraMovementMode"] = Any.TouchCameraMovementMode.Default }, function(Scene)
		local Zoom = (Scene.Camera.CFrame.Position - Scene.Camera.Focus.Position).Magnitude
		local From = Scene.Root.Position
		WalkRight(Scene)
		Is((Scene.Root.Position - From).Magnitude > 8, "the player walked")
		Near((Scene.Camera.CFrame.Position - Scene.Camera.Focus.Position).Magnitude, Zoom, "the camera's distance after the walk", 0.1)
		Near((Flat(Scene.Camera.Focus.Position) - Flat(Scene.Root.Position)).Magnitude, 0, "how far from the player it looks", 0.5)
		local Before = Scene.Camera.CFrame
		Drag(400, 200, 150, -60)
		Is(TurnedBy(Before, Scene.Camera.CFrame) > 10, "a drag orbits the camera")
	end)
end)
for Name, Quote in {
	Follow = "Camera moves with the subject and rotates to keep the subject in the center",
	Orbital = "The camera locks at a certain angle. Once it's set, players can rotate the camera, but it will always maintain a consistent angle to the ground",
} do
	Case(`TouchCameraMovementMode.{Name}`, Quote, function()
		Play({ DevTouchCameraMode = Dev.UserChoice, ["Settings.TouchCameraMovementMode"] = Any.TouchCameraMovementMode[Name] }, CAMERAS[Name])
	end)
end
for Name, Quote in {
	Classic = "Camera tracks the player but will not automatically rotate if the player walks left or right",
	Follow = "Camera tracks the player and automatically rotates if the player walks left or right",
	Orbital = "The camera has a fixed Y position, but can be rotated around the player",
} do
	Case(`DevTouchCameraMovementMode.{Name}`, "Overwrites the camera mode if the player is on a touch device. " .. Quote, function()
		local Own = if Name == "Follow" then "Classic" else "Follow"
		Play({ DevTouchCameraMode = Dev[Name], ["Settings.TouchCameraMovementMode"] = Any.TouchCameraMovementMode[Own] }, CAMERAS[Name])
	end)
end
Case("DevTouchCameraMovementMode.UserChoice", "The camera will move based on the player's settings", function()
	Play({ DevTouchCameraMode = Dev.UserChoice, ["Settings.TouchCameraMovementMode"] = Any.TouchCameraMovementMode.Classic }, function(Scene)
		CAMERAS.Classic(Scene)
		-- (the player changes the setting while they play)
		ChooseMode(Any.TouchCameraMovementMode.Follow)
		Frames(60)
		CAMERAS.Follow(Scene)
	end)
end)

-- A tap on the floor, `Offset` from the character
local function TapFloor(Scene, Offset)
	local Goal = Flat(Scene.Root.Position) + Vector3.new(0, FLOOR.Y, 0) + Offset
	local At, Seen = Scene.Camera:WorldToViewportPoint(Goal)
	Is(Seen, "the goal is on the screen")
	Finger("down", At.X, At.Y)
	Finger("up", At.X, At.Y)
	return Goal
end
local MOVES = {
	ClickToMove = function(Scene)
		-- (ahead of it: 8 studs to its right is under the jump button, which takes the tap)
		local Goal = TapFloor(Scene, Vector3.new(0, 0, -8))
		Frames(90)
		Near((Flat(Scene.Root.Position) - Flat(Goal)).Magnitude, 0, "how far the player is from the place tapped", 1.5)
	end,
	DynamicThumbstick = function(Scene)
		local From = Scene.Root.Position
		-- (the upper part of the screen has no thumbstick)
		Drag(150, 150, 0, -60, 30)
		Near(Flat(Scene.Root.Position - From).Magnitude, 0, "how far a drag on the upper part walked the player", 0.3)
		local Forward = Flat(Scene.Camera.CFrame.LookVector).Unit
		-- (wherever the finger comes down on the lower part)
		for _, At in { Vector2.new(120, 480), Vector2.new(300, 420) } do
			local Before = Scene.Root.Position
			Drag(At.X, At.Y, 0, -60, 45)
			local Way = Flat(Scene.Root.Position - Before)
			Is(Way.Magnitude > 5, "a drag up from " .. tostring(At) .. " walks the player")
			Near(Way.Unit:Dot(Forward), 1, "how far along the camera's look", 0.02)
		end
		-- ("Jumping is controlled with a separate button": the ImageButton Roblox's controls name JumpButton, as their GUI reads in the
		-- PlayerGui of Studio 0.751's install. Every button on the screen is pressed: that one, and no other, makes the character jump)
		Frames(20)
		local Jumping = {}
		for _, Button in Player:FindFirstChildOfClass("PlayerGui"):GetDescendants() do
			if Button:IsA("GuiButton") and Button.Visible and Button.AbsoluteSize.X > 0 then
				local Rest, Top = Scene.Root.Position.Y, 0
				local X, Y = Centre(Button)
				Send({ type = "down", x = X, y = Y, button = 1, finger = 0 })
				Frames(3)
				Send({ type = "up", x = X, y = Y, button = 1, finger = 0 })
				for _ = 1, 40 do
					Frames()
					Top = math.max(Top, Scene.Root.Position.Y - Rest)
				end
				if Top > 2 then
					table.insert(Jumping, Button.Name)
				end
			end
		end
		Eq(table.concat(Jumping, ", "), "JumpButton", "the buttons on the screen that make the player jump")
	end,
}
-- The classic thumbstick stays where it is drawn: a drag that starts on it walks the player along the camera's look, and one that starts
-- elsewhere on the lower part of the screen does not, as it would on the dynamic thumbstick
MOVES.Thumbstick = function(Scene)
	Frames(20)
	local Stick
	for _, Object in Player:FindFirstChildOfClass("PlayerGui"):GetDescendants() do
		if Object.Name == "ThumbstickFrame" and Object:IsA("GuiObject") and Object.Visible then
			Stick = Object
		end
	end
	Is(Stick ~= nil, "a thumbstick on the screen")
	local Forward = Flat(Scene.Camera.CFrame.LookVector).Unit
	local X, Y = Centre(Stick)
	local Before = Scene.Root.Position
	Drag(X, Y, 0, -60, 45)
	local Way = Flat(Scene.Root.Position - Before)
	Is(Way.Magnitude > 5, "a drag up from the thumbstick walks the player")
	Near(Way.Unit:Dot(Forward), 1, "how far along the camera's look", 0.02)
	Before = Scene.Root.Position
	Drag(X + 240, Y - 30, 0, -60, 45)
	Near(Flat(Scene.Root.Position - Before).Magnitude, 0, "how far a drag away from the thumbstick walked the player", 0.3)
end
-- (Studio shows the dynamic thumbstick's controls and no pad for the modes of these names: the play recording "the touch jump button and
-- thumbstick follow DevTouchMovementMode". The reference says only that they change the controller)
MOVES.DPad, MOVES.Thumbpad = MOVES.DynamicThumbstick, MOVES.DynamicThumbstick
local DevMove = Any.DevTouchMovementMode
-- (the reference doesn't say which controller the default one is: a drag low on the screen walks the player, and a tap doesn't)
Case("TouchMovementMode.Default", "The default movement controller", function()
	Play({ DevTouchMovementMode = DevMove.UserChoice, ["Settings.TouchMovementMode"] = Any.TouchMovementMode.Default }, function(Scene)
		local Forward, Before = Flat(Scene.Camera.CFrame.LookVector).Unit, Scene.Root.Position
		Drag(120, 480, 0, -60, 45)
		local Way = Flat(Scene.Root.Position - Before)
		Is(Way.Magnitude > 5, "a drag up walks the player")
		Near(Way.Unit:Dot(Forward), 1, "how far along the camera's look", 0.02)
		Frames(20)
		Before = Scene.Root.Position
		TapFloor(Scene, Vector3.new(0, 0, -8))
		Frames(60)
		Near(Flat(Scene.Root.Position - Before).Magnitude, 0, "how far a tap on the floor walked the player", 0.3)
	end)
end)
for Name, Quote in {
	ClickToMove = "Change the movement controller to click to move",
	DynamicThumbstick = "Change the movement controller to the dynamic thumbstick",
	Thumbstick = "Change the movement controller to the classic thumbstick",
	DPad = "Change the movement controller to the DPad",
	Thumbpad = "Change the movement controller to the thumbpad",
} do
	Case(`TouchMovementMode.{Name}`, Quote, function()
		Play({ DevTouchMovementMode = DevMove.UserChoice, ["Settings.TouchMovementMode"] = Any.TouchMovementMode[Name] }, MOVES[Name])
	end)
end
for Name, Quote in {
	ClickToMove = "The player's character will attempt to move to a location in the world when the player taps a location",
	DynamicThumbstick = "The player's character is controlled with a virtual thumbstick that appears when they touch the lower portion of the screen. Jumping is controlled with a separate button",
} do
	Case(`DevTouchMovementMode.{Name}`, Quote, function()
		local Own = if Name == "ClickToMove" then "DynamicThumbstick" else "ClickToMove"
		Play({ DevTouchMovementMode = DevMove[Name], ["Settings.TouchMovementMode"] = Any.TouchMovementMode[Own] }, MOVES[Name])
	end)
end
Case("DevTouchMovementMode.UserChoice", "Allows players to choose their desired control scheme from the in-experience menu", function()
	Play({ DevTouchMovementMode = DevMove.UserChoice, ["Settings.TouchMovementMode"] = Any.TouchMovementMode.DynamicThumbstick }, function(Scene)
		MOVES.DynamicThumbstick(Scene)
		-- (the player chooses the other scheme while they play)
		ChooseMode(Any.TouchMovementMode.ClickToMove)
		Frames(60)
		MOVES.ClickToMove(Scene)
	end)
end)
Case("DevTouchMovementMode.Scriptable", "The player's character will not respond to default controls; any character movement must be defined in custom scripts", function()
	Play({ DevTouchMovementMode = DevMove.Scriptable }, function(Scene)
		local From = Scene.Root.Position
		Drag(120, 480, 0, -60, 45)
		TapFloor(Scene, Vector3.new(6, 0, 0))
		Frames(60)
		Near((Scene.Root.Position - From).Magnitude, 0, "how far a drag and a tap moved the player", 0.2)
		for _ = 1, 60 do
			Scene.Humanoid:Move(Vector3.xAxis)
			Frames()
		end
		Is((Scene.Root.Position - From).Magnitude > 8, "a script's own Move walks the player")
	end)
end)

-- A 3.5-stud block across the way, walked into with the dynamic thumbstick: with AutoJumpEnabled the player jumps it, without it the
-- player stops at it
Case("Humanoid.AutoJumpEnabled", "AutoJumpEnabled sets whether or not the Humanoid will attempt to automatically jump over an obstacle it is walking towards. Currently, this property only works when ... The Player in question is using touch controls", function()
	local Went = {}
	for _, Auto in { true, false } do
		Play({ DevTouchMovementMode = Any.DevTouchMovementMode.DynamicThumbstick }, function(Scene)
			Scene.Humanoid.AutoJumpEnabled = Auto
			local Forward = Flat(Scene.Camera.CFrame.LookVector).Unit
			local At = Scene.Root.Position + Forward * 6
			local Block = New("Part", { Anchored = true, Size = Vector3.new(12, 3.5, 2), CFrame = CFrame.lookAt(At, At + Forward) - Vector3.new(0, At.Y - FLOOR.Y - 1.75, 0) }, workspace)
			local States = {}
			local Connection = Scene.Humanoid.StateChanged:Connect(function(_, New)
				table.insert(States, New.Name)
			end)
			Drag(120, 480, 0, -60, 120)
			Connection:Disconnect()
			Went[Auto] = { (Scene.Root.Position - Block.Position):Dot(Forward), table.find(States, "Jumping") ~= nil }
			Block:Destroy()
		end)
	end
	Is(Went[true][2] and Went[true][1] > 1, `with AutoJumpEnabled the player jumps the block: jumped {Went[true][2]}, {Went[true][1]} studs past it`)
	Is(not Went[false][2] and Went[false][1] < 0, `without it the player stops at the block: jumped {Went[false][2]}, {Went[false][1]} studs past it`)
end)

