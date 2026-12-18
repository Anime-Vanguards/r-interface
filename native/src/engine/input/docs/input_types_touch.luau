-- Touch input, swipe directions, motion sensors and the preferred input of a touch device, as the items of those enums are described in
-- Roblox's reference (create.roblox.com/docs/reference/engine/enums/<Enum>): a case per item, its description as the quote. A touch
-- device (docs_tests.rs runs this file with the touch flag) with an accelerometer and a gyroscope.
local UIS = UserInputService :: any
local Player = Players.LocalPlayer
local Camera = workspace.CurrentCamera
local Any = Enum :: any

local function Finger(Kind, X, Y, Index)
	Send({ type = Kind, x = X, y = Y, button = 1, finger = Index or 0 })
	Frames()
end

local function Swipe(X, Y, ByX, ByY)
	Finger("down", X, Y)
	for Step = 1, 6 do
		Finger("move", X + ByX * Step / 6, Y + ByY * Step / 6)
	end
	Finger("up", X + ByX, Y + ByY)
	Frames(2)
end

Case("UserInputType.Touch", "A tap on the screen from a mobile device", function()
	local Got = {}
	local function Told(Input)
		table.insert(Got, { Input.UserInputType, Input.UserInputState })
	end
	local Began, Ended = UIS.InputBegan:Connect(Told), UIS.InputEnded:Connect(Told)
	Finger("down", 400, 300)
	Finger("up", 400, 300)
	Began:Disconnect()
	Ended:Disconnect()
	Eq(#Got, 2, "InputBegan and InputEnded for a tap")
	Eq(Got[1][1], Enum.UserInputType.Touch, "InputBegan's UserInputType")
	Eq(Got[1][2], Enum.UserInputState.Begin, "its state")
	Eq(Got[2][1], Enum.UserInputType.Touch, "InputEnded's UserInputType")
	Eq(Got[2][2], Enum.UserInputState.End, "its state")
	Eq(UIS:GetLastInputType(), Enum.UserInputType.Touch, "GetLastInputType after it")
end)

for Item, Row in {
	Right = { 300, 0, "The user swiped right" },
	Left = { -300, 0, "The user swiped left" },
	Up = { 0, -260, "The user swiped up" },
	Down = { 0, 260, "The user swiped down" },
} do
	Case(`SwipeDirection.{Item}`, Row[3], function()
		local Swipes = Log(UIS.TouchSwipe, {})
		Swipe(400 - Row[1] / 2, 300 - Row[2] / 2, Row[1], Row[2])
		Eq(#Swipes, 1, "TouchSwipe's times")
		Eq(Swipes[1][1], Enum.SwipeDirection[Item], "its direction")
	end)
end

local function Sensed(Event, Kind, X, Y, Z)
	local Got
	local C = Event:Connect(function(Input)
		Got = { Input.UserInputType, Input.Position }
	end)
	Send({ type = Kind, x = X, y = Y, z = Z })
	Frames()
	C:Disconnect()
	Is(Got, "the event fired")
	return Got
end
Case("UserInputType.Accelerometer", "The accelerometer of a mobile device", function()
	local Got = Sensed(UIS.DeviceAccelerationChanged, "acceleration", 0.5, -0.75, 0.25)
	Eq(Got[1], Enum.UserInputType.Accelerometer, "DeviceAccelerationChanged's UserInputType")
	Eq(Got[2], Vector3.new(0.5, -0.75, 0.25), "its Position")
end)
Case("UserInputType.Gyro", "The Gyroscope of a mobile device", function()
	local Got = Sensed(UIS.DeviceRotationChanged, "rotation", 0.5, 0, 0)
	Eq(Got[1], Enum.UserInputType.Gyro, "DeviceRotationChanged's UserInputType")
	Near(Got[2].X, 0.5, "its Position's X")
end)

Case("PreferredInput.Touch", "The player's device has touch capability and no other input method is available or was recently interacted with", function()
	Finger("down", 400, 300)
	Finger("up", 400, 300)
	Eq(UIS.PreferredInput, Any.PreferredInput.Touch, "after a tap, with no other device")
end)

Case("KeyCode.TouchPosition", "The position of a touch in the viewport. Primarily used in the Input Action System", function()
	local Context = New("InputContext", {}, PlayerGui)
	local Act = New("InputAction", { Type = Any.InputActionType.ViewportPosition }, Context) :: any
	New("InputBinding", { KeyCode = Any.KeyCode.TouchPosition }, Act)
	Frames()
	Finger("down", 321, 234)
	local One = Act:GetState()
	Finger("move", 350, 260)
	local Two = Act:GetState()
	Finger("up", 350, 260)
	Context:Destroy()
	Near(One, Vector2.new(321, 234), "the action's state as the finger comes down")
	Near(Two, Vector2.new(350, 260), "its state as the finger moves")
end)

Case("KeyCode.TouchDelta", "The movement delta (change) of a touch input. Primarily used in the Input Action System, returning a velocity in pixels per second under a Direction2D action type", function()
	local Context = New("InputContext", {}, PlayerGui)
	local Act = New("InputAction", { Type = Any.InputActionType.Direction2D }, Context) :: any
	New("InputBinding", { KeyCode = Any.KeyCode.TouchDelta }, Act)
	Frames()
	local States = Log(Act.StateChanged, {})
	Finger("down", 300, 300)
	Finger("move", 310, 296)
	Frames(2)
	Finger("up", 310, 296)
	Context:Destroy()
	Is(#States >= 2, "StateChanged fires for a move and once it ends (" .. #States .. ")")
	Near(States[1][1].X, 600, "10 px to the right in a 60th of a second", 0.1)
	Near(math.abs(States[1][1].Y), 240, "4 px up in a 60th of a second", 0.1)
	Near(States[#States][1], Vector2.zero, "once the finger rests")
end)

Case("ProximityPromptInputType.Touch", "The player is using a touch screen", function()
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
	Finger("down", 700, 550)
	Finger("up", 700, 550)
	local Prompt = New("ProximityPrompt", { RequiresLineOfSight = false }, Wall) :: any
	local Got = Log(Prompt.PromptShown, {})
	Frames(10)
	Wall:Destroy()
	Player.Character = Before
	Model:Destroy()
	Camera.CameraType = BeforeType
	Camera.CFrame = BeforeFrame
	Eq(#Got, 1, "PromptShown's times")
	Eq(Got[1][1], Any.ProximityPromptInputType.Touch, "its inputType")
end)
