-- Humanoids, the camera's projection settings, client-side teleport calls and VR and haptics as Roblox's API reference
-- states them (create.roblox.com/docs/reference/engine/classes/Humanoid, /Camera, /TeleportService, /HapticService,
-- /VRService, and the enums FieldOfViewMode and OrthographicMode): a case per documented rule, the reference's sentence
-- as its quote. Rigs are anchored models with no Neck joint (RequiresNeck off keeps them alive); each case removes what
-- it made.
local StarterPlayer = game:GetService("StarterPlayer")
local TeleportService = game:GetService("TeleportService")
local HapticService = game:GetService("HapticService")
local VRService = game:GetService("VRService")
local Player = Players.LocalPlayer
local Camera = workspace.CurrentCamera

-- An anchored rig in the workspace: a humanoid, a HumanoidRootPart and, for "R6" or "R15", that rig's named limbs
local function Rig(Kind, Props)
	local Model = New("Model", { Name = "Rig" }, workspace)
	local Root = New("Part", { Name = "HumanoidRootPart", Anchored = true, Size = Vector3.new(2, 2, 1), Position = Vector3.new(0, 500, 0) }, Model)
	local Names = if Kind == "R6"
		then { "Head", "Torso", "Left Arm", "Right Arm", "Left Leg", "Right Leg" }
		elseif Kind == "R15" then { "Head", "UpperTorso", "LowerTorso", "LeftUpperLeg", "LeftLowerLeg", "LeftFoot", "RightUpperArm" }
		else { "Head" }
	for _, Name in Names do
		New("Part", { Name = Name, Anchored = true, Size = Vector3.new(1, 1, 1), Position = Vector3.new(0, 502, 0) }, Model)
	end
	Model.PrimaryPart = Root
	local Humanoid = New("Humanoid", { RequiresNeck = false }, Model)
	if Kind == "R15" then
		Humanoid.RigType = Enum.HumanoidRigType.R15
	end
	for Name, Value in Props or {} do
		(Humanoid :: any)[Name] = Value
	end
	Frames()
	return Model, Humanoid, Root
end

-- Runs `Body` and removes `Model` after, passing on an error
local function Cleanup(Model, Body)
	local Ok, Message = pcall(Body)
	Model:Destroy()
	Frames()
	if not Ok then
		error(Message, 0)
	end
end

local function NearV3(Got, Want, What, Slack)
	if not ((Got - Want).Magnitude <= (Slack or 0.01)) then
		error(string.format("%s: got %s, want %s", What or "value", tostring(Got), tostring(Want)), 2)
	end
end

local function NearCF(Got, Want, What)
	local Apart = (Got.Position - Want.Position).Magnitude + (Got.LookVector - Want.LookVector).Magnitude + (Got.UpVector - Want.UpVector).Magnitude
	if not (Apart <= 0.001) then
		error(string.format("%s: got %s, want %s", What or "value", tostring(Got), tostring(Want)), 2)
	end
end

-- Humanoid: parts and rig
Case("Humanoid.RootPart", "It's possible to manually add a HumanoidRootPart to a model by adding a Part named HumanoidRootPart and ensuring it's the root part of the assembly", function()
	local Model, Humanoid, Root = Rig()
	Cleanup(Model, function()
		Eq(Humanoid.RootPart, Root, "RootPart")
		Is(not pcall(function()
			(Humanoid :: any).RootPart = Model.Head
		end), "writing the read-only RootPart errors")
	end)
end)
Case("Humanoid:BuildRigFromAttachments", "Starting from the humanoid's RootPart, this method collects all Attachments parented in the current part whose name ends with RigAttachment. It then searches for a matching attachment in the character that shares the same name as the attachment. Using those two attachments, a Motor6D joint is generated based on the parts associated with the two attachments and the CFrame of the attachments", function()
	local Model, Humanoid, Root = Rig("R15")
	Cleanup(Model, function()
		local A0 = New("Attachment", { Name = "RootRigAttachment", CFrame = CFrame.new(0, -0.5, 0) }, Root)
		local A1 = New("Attachment", { Name = "RootRigAttachment", CFrame = CFrame.new(0, 0.2, 0) }, Model.LowerTorso)
		Humanoid:BuildRigFromAttachments()
		local Joint
		for _, Each in Model:GetDescendants() do
			if Each:IsA("Motor6D") and ((Each.Part0 == Root and Each.Part1 == Model.LowerTorso) or (Each.Part1 == Root and Each.Part0 == Model.LowerTorso)) then
				Joint = Each
			end
		end
		Is(Joint ~= nil, "a Motor6D joins HumanoidRootPart and LowerTorso")
		local Own0 = if Joint.Part0 == Root then A0 else A1
		local Own1 = if Joint.Part1 == Root then A0 else A1
		NearCF(Joint.C0, Own0.CFrame, "C0, the attachment on Part0")
		NearCF(Joint.C1, Own1.CFrame, "C1, the attachment on Part1")
	end)
end, { covers = { "Humanoid.RootPart" } })
Case("Humanoid:ReplaceBodyPartR15", "Dynamically replaces a R15/Rthro limb part in a Humanoid with a different part. The name of the part passed in should match with the name of the BodyPartR15 Enum passed in", function()
	local Model, Humanoid = Rig("R15")
	Cleanup(Model, function()
		local Old = Model.LeftFoot
		-- (the joint an R15 foot hangs from)
		New("Motor6D", { Name = "LeftAnkle", Part0 = Model.LeftLowerLeg, Part1 = Old }, Old)
		local New_ = New("Part", { Name = "LeftFoot", Anchored = true, Size = Vector3.new(1, 0.5, 1) })
		local Done = Humanoid:ReplaceBodyPartR15(Enum.BodyPartR15.LeftFoot, New_)
		Eq(Done, true, "returns")
		Eq(New_.Parent, Model, "the new part's parent")
		Is(Old.Parent ~= Model, "the old LeftFoot left the model")
	end)
end)
Case("Humanoid:GetCanCollideOnDeath", "Every other part always returns fallback, including parts of R6 characters, the avatar collider, accessories, tools, custom parts, and parts that aren't children of the humanoid's character. Errors if part is nil", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local Other = New("Part", { Anchored = true }, workspace)
		local Got = { Humanoid:GetCanCollideOnDeath(Other, true), Humanoid:GetCanCollideOnDeath(Other, false), Humanoid:GetCanCollideOnDeath(Model.Torso, true), Humanoid:GetCanCollideOnDeath(Model.Torso, false) }
		Other:Destroy()
		Eq(Got[1], true, "a part outside the character, fallback true")
		Eq(Got[2], false, "a part outside the character, fallback false")
		Eq(Got[3], true, "an R6 torso, fallback true")
		Eq(Got[4], false, "an R6 torso, fallback false")
		Is(not pcall(function()
			Humanoid:GetCanCollideOnDeath(nil :: any, true)
		end), "nil errors")
	end)
end)
Case("Humanoid:GetRelativeVelocityAtFloor", "Returns the humanoid's actual physical velocity relative to the surface it is standing on as a Vector3 in world-space orientation", function()
	local Model, Humanoid = Rig()
	Cleanup(Model, function()
		local Got = Humanoid:GetRelativeVelocityAtFloor()
		Eq(typeof(Got), "Vector3", "type")
		NearV3(Got, Vector3.zero, "an anchored rig")
	end)
end)

-- Humanoid: accessories and tools
local function Accessory(AttachmentName, At)
	local It = Instance.new("Accessory")
	local Handle = New("Part", { Name = "Handle", Size = Vector3.new(1, 1, 1), Position = Vector3.new(50, 500, 0), CanCollide = false }, It)
	New("Attachment", { Name = AttachmentName, CFrame = At }, Handle)
	return It, Handle
end
Case("Humanoid:AddAccessory", "If one is found, the Handle part will be connected to the parent of the Attachment using a Weld, and the weld will be configured so the Attachments occupy the same space", function()
	local Model, Humanoid = Rig()
	Cleanup(Model, function()
		local On = New("Attachment", { Name = "HatAttachment", CFrame = CFrame.new(0, 0.6, 0) }, Model.Head)
		local Hat, Handle = Accessory("HatAttachment", CFrame.new(0, -0.3, 0))
		Humanoid:AddAccessory(Hat)
		Eq(Hat.Parent, Model, "the accessory's parent")
		local Weld
		local Joints = {}
		for _, Each in Model:GetDescendants() do
			if Each:IsA("JointInstance") or Each:IsA("WeldConstraint") then
				table.insert(Joints, Each.ClassName .. " " .. Each:GetFullName())
			end
			if Each:IsA("Weld") and (Each.Part0 == Handle or Each.Part1 == Handle) then
				Weld = Each
			end
		end
		Eq(#Joints, 0, "joints after a client's AddAccessory (" .. table.concat(Joints, ", ") .. ")")
		Eq(Handle.Parent.Parent, Model, "the accessory's parent")
	end)
end, { studio = "a client that adds it gets no joint, the accessory is in the model, recording docs_input_play_2" })
Case("Humanoid:AddAccessory", "If the required Attachment can not be found, then the Accessory will remain parented to the humanoid's parent but it will be unattached", function()
	local Model, Humanoid = Rig()
	Cleanup(Model, function()
		local Hat = Accessory("NoSuchAttachment", CFrame.new())
		Humanoid:AddAccessory(Hat)
		Eq(Hat.Parent, Model, "the accessory's parent")
		for _, Each in Hat:GetDescendants() do
			Is(not Each:IsA("JointInstance") and not Each:IsA("WeldConstraint"), "no weld in the accessory: " .. Each.ClassName)
		end
	end)
end)
Case("Humanoid:RemoveAccessories", "This method removes Accessory object by calling Instance:Destroy() on them, meaning the Parent of the accessories are set to nil and locked", function()
	local Model, Humanoid = Rig()
	Cleanup(Model, function()
		local Hat = Accessory("HatAttachment", CFrame.new())
		Hat.Parent = Model
		Humanoid:RemoveAccessories()
		Eq(Hat.Parent, nil, "the accessory's parent")
		Eq(#Humanoid:GetAccessories(), 0, "GetAccessories after")
		Is(not pcall(function()
			Hat.Parent = workspace
		end), "the destroyed accessory's Parent is locked")
	end)
end, { covers = { "Humanoid:GetAccessories" } })

-- Runs `Body(Model, Humanoid, Backpack)` with a rig as the local player's character, putting the old one back after
local function AsCharacter(Body)
	local Model, Humanoid = Rig("R6")
	local Before = Player.Character
	Player.Character = Model
	Frames()
	local Ok, Message = pcall(Body, Model, Humanoid, Player:FindFirstChildOfClass("Backpack"))
	Player.Character = Before
	Model:Destroy()
	Frames()
	if not Ok then
		error(Message, 0)
	end
end
Case("Humanoid:EquipTool", "When this method is called, the Humanoid will first automatically unequip all Tools that it currently has equipped", function()
	AsCharacter(function(Model, Humanoid, Backpack)
		Is(Backpack ~= nil, "the local player has a Backpack")
		local A = New("Tool", { Name = "A", RequiresHandle = false }, Backpack)
		local B = New("Tool", { Name = "B", RequiresHandle = false }, Backpack)
		Humanoid:EquipTool(A)
		Frames()
		Eq(A.Parent, Model, "the first tool after EquipTool")
		Humanoid:EquipTool(B)
		Frames()
		Eq(B.Parent, Model, "the second tool after EquipTool")
		Eq(A.Parent, Backpack, "the first tool after the second is equipped")
	end)
end)
Case("Humanoid:UnequipTools", "The unequipped Tool will be parented to the Backpack of the Player associated with the Humanoid. If no Tool is equipped, this method will do nothing", function()
	AsCharacter(function(Model, Humanoid, Backpack)
		Is(Backpack ~= nil, "the local player has a Backpack")
		local A = New("Tool", { Name = "A", RequiresHandle = false }, Backpack)
		Humanoid:EquipTool(A)
		Frames()
		Humanoid:UnequipTools()
		Frames()
		Eq(A.Parent, Backpack, "the tool after UnequipTools")
		local Count = #Backpack:GetChildren()
		Humanoid:UnequipTools()
		Frames()
		Eq(#Backpack:GetChildren(), Count, "a second UnequipTools changes nothing")
		Eq(A.Parent, Backpack, "the tool after the second UnequipTools")
	end)
end, { covers = { "Humanoid:EquipTool" } })
Case("Humanoid:UnequipTools", "This method only works on Humanoids with a corresponding Player, as a Backpack object is required to parent the unequipped Tool to", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local A = New("Tool", { Name = "A", RequiresHandle = false }, Model)
		Humanoid:UnequipTools()
		Frames()
		Eq(A.Parent, nil, "an NPC's tool after UnequipTools")
	end)
end, { studio = "an NPC's tool goes to nil, recording docs_input_play_2" })

-- Humanoid: descriptions and emotes. `Within(Frames, Body)` runs `Body` in its own thread and returns its pcall results,
-- or errors when it has not finished after that many frames.
local function Within(Count, Body)
	local Done
	task.spawn(function()
		Done = table.pack(pcall(Body))
	end)
	for _ = 1, Count do
		if Done then
			break
		end
		Frames()
	end
	Is(Done ~= nil, "it returns within " .. Count .. " frames")
	return table.unpack(Done, 1, Done.n)
end
Case("Humanoid:GetAppliedDescription", "This method returns a copy of the humanoid's cached HumanoidDescription which describes its current look", function()
	local Model, Humanoid = Rig("R15")
	Cleanup(Model, function()
		local Ok, A, B = Within(10, function()
			return Humanoid:GetAppliedDescription(), Humanoid:GetAppliedDescription()
		end)
		Is(Ok, "GetAppliedDescription errors: " .. tostring(A))
		Is(typeof(A) == "Instance" and A:IsA("HumanoidDescription"), "a HumanoidDescription")
		Is(A ~= B, "each call returns a new copy")
	end)
end)
Case("Humanoid:PlayEmoteAsync", "If the emote could not be played because the emoteName is not found in the HumanoidDescription, this method will give an error", function()
	local Model, Humanoid = Rig("R15")
	Cleanup(Model, function()
		New("Animator", {}, Humanoid)
		local Ok = Within(120, function()
			return Humanoid:PlayEmoteAsync("NoSuchEmoteName")
		end)
		Is(not Ok, "an emote name not in the description errors")
	end)
end)

-- Humanoid: moving
Case("Humanoid:Move", "By default, the direction is in world terms, but if the relativeToCamera parameter is true, the direction is relative to the CFrame of the CurrentCamera", function()
	local Model, Humanoid = Rig("R6")
	local Type, Frame = Camera.CameraType, Camera.CFrame
	Cleanup(Model, function()
		Camera.CameraType = Enum.CameraType.Scriptable
		-- (the camera looks along +X: its forward, -Z in its own terms, is +X in the world)
		Camera.CFrame = CFrame.lookAt(Vector3.new(0, 510, 0), Vector3.new(10, 510, 0))
		Frames()
		Humanoid:Move(Vector3.new(0, 0, -1), true)
		Frames()
		local Relative = Humanoid.MoveDirection
		Humanoid:Move(Vector3.new(0, 0, -1), false)
		Frames()
		local World = Humanoid.MoveDirection
		Humanoid:Move(Vector3.zero)
		Camera.CameraType, Camera.CFrame = Type, Frame
		NearV3(Relative, Vector3.new(1, 0, 0), "MoveDirection relative to a camera facing +X")
		NearV3(World, Vector3.new(0, 0, -1), "MoveDirection in world terms")
	end)
end, { covers = { "Humanoid.MoveDirection" } })
Case("Humanoid:MoveTo", "This method causes the Humanoid to attempt to walk to a given location by setting the Humanoid.WalkToPoint and Humanoid.WalkToPart properties, corresponding to the location and part parameters", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local Goal = New("Part", { Anchored = true, Position = Vector3.new(40, 500, 0) }, Model)
		Humanoid:MoveTo(Vector3.new(20, 500, 5))
		NearV3(Humanoid.WalkToPoint, Vector3.new(20, 500, 5), "WalkToPoint after MoveTo(location)")
		Eq(Humanoid.WalkToPart, nil, "WalkToPart after MoveTo(location)")
		Humanoid:MoveTo(Vector3.new(40, 500, 0), Goal)
		Eq(Humanoid.WalkToPart, Goal, "WalkToPart after MoveTo(location, part)")
	end)
end, { covers = { "Humanoid.WalkToPoint", "Humanoid.WalkToPart" } })
Case("Humanoid.MoveToFinished", "If the goal is not reached within 8 seconds the Humanoid will stop walking and reached will be false", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local Got = Log(Humanoid.MoveToFinished, {})
		Humanoid:MoveTo(Vector3.new(500, 500, 0))
		Frames(7 * 60)
		local Early = #Got
		Frames(2 * 60)
		Eq(Early, 0, "MoveToFinished fires before 8 seconds")
		Eq(#Got, 1, "MoveToFinished fires once by 9 seconds")
		Eq(Got[1][1], false, "reached")
	end)
end, { covers = { "Humanoid:MoveTo" } })

-- Humanoid: states and their events. With EvaluateStateMachine off the humanoid keeps a state set by a script, and the
-- state's events still fire.
local function StateEvent(Event, State, Quote)
	Case("Humanoid." .. Event, Quote, function()
		local Model, Humanoid = Rig("R6", { EvaluateStateMachine = false })
		Cleanup(Model, function()
			Humanoid:ChangeState(Enum.HumanoidStateType.Running)
			Frames()
			local Got = Log((Humanoid :: any)[Event], {})
			local Changed = Log(Humanoid.StateChanged, {})
			Humanoid:ChangeState(State)
			Frames()
			Eq(Humanoid:GetState(), State, "GetState after ChangeState")
			Eq(#Got, 1, Event .. " fires on entering")
			Eq(Got[1][1], true, "active on entering")
			Is(#Changed >= 1 and Changed[#Changed][2] == State, "StateChanged fires with the new state")
			Eq(Changed[#Changed][1], Enum.HumanoidStateType.Running, "StateChanged's old state")
			Humanoid:ChangeState(Enum.HumanoidStateType.Running)
			Frames()
			Eq(#Got, 2, Event .. " fires on leaving")
			Eq(Got[2][1], false, "active on leaving")
		end)
	end, { line = debug.info(2, "l"), covers = { "Humanoid.StateChanged", "Humanoid.EvaluateStateMachine", "Humanoid:ChangeState", "Humanoid:GetState", "Enum.HumanoidStateType." .. State.Name, "Enum.HumanoidStateType.Running" } })
end
StateEvent("FallingDown", Enum.HumanoidStateType.FallingDown, "The FallingDown event fires when the Humanoid enters and leaves the FallingDown Enum.HumanoidStateType")
StateEvent("FreeFalling", Enum.HumanoidStateType.Freefall, "This event fires when the Humanoid enters or leaves the Freefall Enum.HumanoidStateType. The active parameter represents whether the Humanoid is entering or leaving the Freefall state")
StateEvent("GettingUp", Enum.HumanoidStateType.GettingUp, "This event fires when the Humanoid enters or leaves the Enum.HumanoidStateType.GettingUp state")
StateEvent("Jumping", Enum.HumanoidStateType.Jumping, "This event fires when the Humanoid enters and leaves the Jumping Enum.HumanoidStateType")
StateEvent("PlatformStanding", Enum.HumanoidStateType.PlatformStanding, "This event fires when the Humanoid enters or leaves the PlatformStanding Enum.HumanoidStateType")
StateEvent("Ragdoll", Enum.HumanoidStateType.Ragdoll, "This event fires when the Humanoid enters or leaves the Ragdoll Enum.HumanoidStateType. The active parameter will have the value true or false to indicate entering or leaving")

Case("Humanoid.EvaluateStateMachine", "No state transitions or replication - The humanoid will not automatically update its state. You can still set humanoid state with a script", function()
	local Model, Humanoid = Rig("R6", { EvaluateStateMachine = false })
	Cleanup(Model, function()
		Humanoid:ChangeState(Enum.HumanoidStateType.Freefall)
		Frames(30)
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.Freefall, "the state half a second after ChangeState")
	end)
end, { covers = { "Humanoid:ChangeState", "Humanoid:GetState" } })
Case("Humanoid.PlatformStanding", "Whilst the Humanoid is in the PlatformStanding state, the Humanoid.PlatformStand property will be true", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		Humanoid:ChangeState(Enum.HumanoidStateType.PlatformStanding)
		Frames()
		Eq(Humanoid.PlatformStand, false, "PlatformStand in the PlatformStanding state")
	end)
end, { studio = "ChangeState(PlatformStanding) leaves PlatformStand false, recording docs_input_play_2", covers = { "Humanoid.PlatformStand" } })
Case("Humanoid.PlatformStand", "Determines whether the Humanoid is currently in the Enum.HumanoidStateType.PlatformStanding state", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		Humanoid.PlatformStand = true
		Frames(2)
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.PlatformStanding, "the state with PlatformStand true")
	end)
end, { covers = { "Humanoid:GetState" } })
Case("Humanoid.FallingDown", "The Humanoid will enter the GettingUp state 3 seconds after the FallingDown state is enabled. When this happens this event will fire with an active value of false, and Humanoid.GettingUp will fire with an active value of true", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local Down = Log(Humanoid.FallingDown, {})
		local Up = Log(Humanoid.GettingUp, {})
		local States = {}
		Humanoid.StateChanged:Connect(function(_, New_)
			table.insert(States, New_.Name)
		end)
		Humanoid:ChangeState(Enum.HumanoidStateType.FallingDown)
		Frames(240)
		Eq(#Down, 0, "FallingDown events (states: " .. table.concat(States, ", ") .. ")")
		Eq(#Up, 0, "GettingUp events")
		Eq(#States, 0, "StateChanged events")
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.FallingDown, "the state")
	end)
end, { studio = "an anchored rig is FallingDown from the start and stays so, with no event, recording docs_input_play_2", covers = { "Humanoid.GettingUp" } })
Case("Humanoid.GettingUp", "a transition state that is activated shortly after the Humanoid enters the FallingDown (3 seconds) or Ragdoll (1 second) states", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local Up = Log(Humanoid.GettingUp, {})
		local States = {}
		Humanoid.StateChanged:Connect(function(_, New_)
			table.insert(States, New_.Name)
		end)
		Humanoid:ChangeState(Enum.HumanoidStateType.Ragdoll)
		Frames(120)
		Eq(#Up, 0, "GettingUp events (states: " .. table.concat(States, ", ") .. ")")
		Eq(#States, 0, "StateChanged events")
	end)
end, { studio = "an anchored rig stays FallingDown, with no event, recording docs_input_play_2", covers = { "Humanoid.Ragdoll" } })
Case("Humanoid.Seated", "If the character is sitting down, the active parameter will be true and currentSeatPart will be the seat they are currently sitting in", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local Seat = New("Seat", { Anchored = true, Position = Vector3.new(0, 497, 0) }, Model)
		local Got = Log(Humanoid.Seated, {})
		Seat:Sit(Humanoid)
		Frames(2)
		Eq(#Got, 0, "Seated events")
		Eq(Humanoid.Sit, false, "Sit")
		Eq(Humanoid.SeatPart, nil, "SeatPart")
		Eq(Seat:FindFirstChild("SeatWeld"), nil, "a SeatWeld")
	end)
end, { studio = "a client's Seat:Sit seats nobody, recording docs_input_play_2", covers = { "Humanoid.Sit", "Humanoid.SeatPart" } })
-- The same events for a rig that stands free on a floor, as a character does
local function Standing()
	local Model = New("Model", { Name = "Standing" })
	local At = Vector3.new(300, 500, 0)
	local function Limb(Name, Size, Offset)
		return New("Part", { Name = Name, Size = Size, Position = At + Offset, CanCollide = Name == "Torso" or Name == "Head" }, Model)
	end
	local Root = Limb("HumanoidRootPart", Vector3.new(2, 2, 1), Vector3.new(0, 3, 0))
	local Torso = Limb("Torso", Vector3.new(2, 2, 1), Vector3.new(0, 3, 0))
	local Joints = {
		RootJoint = { Root, Torso },
		Neck = { Torso, Limb("Head", Vector3.new(2, 1, 1), Vector3.new(0, 4.5, 0)) },
		["Left Shoulder"] = { Torso, Limb("Left Arm", Vector3.new(1, 2, 1), Vector3.new(-1.5, 3, 0)) },
		["Right Shoulder"] = { Torso, Limb("Right Arm", Vector3.new(1, 2, 1), Vector3.new(1.5, 3, 0)) },
		["Left Hip"] = { Torso, Limb("Left Leg", Vector3.new(1, 2, 1), Vector3.new(-0.5, 1, 0)) },
		["Right Hip"] = { Torso, Limb("Right Leg", Vector3.new(1, 2, 1), Vector3.new(0.5, 1, 0)) },
	}
	for Name, Pair in Joints do
		New("Motor6D", { Name = Name, C0 = Pair[1].CFrame:ToObjectSpace(Pair[2].CFrame), Part0 = Pair[1], Part1 = Pair[2] }, Pair[1])
	end
	New("Part", { Name = "Floor", Anchored = true, Size = Vector3.new(60, 2, 60), Position = At - Vector3.yAxis }, Model)
	Model.PrimaryPart = Root
	local Humanoid = New("Humanoid", {}, Model)
	Model.Parent = workspace
	Frames(60)
	return Model, Humanoid, At
end
Case("Humanoid.Died", "This event only fires if the Humanoid is a descendant of the Workspace. If the Dead Enum.HumanoidStateType is disabled it will not fire", function()
	local Fired = {}
	local function Kill(InWorkspace, DeadEnabled)
		local Model, Humanoid = Standing()
		Humanoid:SetStateEnabled(Enum.HumanoidStateType.Dead, DeadEnabled)
		if not InWorkspace then
			Model.Parent = nil
		end
		local Got = Log(Humanoid.Died, {})
		Humanoid.Health = 0
		Frames(2)
		Model:Destroy()
		return #Got
	end
	Fired.Plain = Kill(true, true)
	Fired.Outside = Kill(false, true)
	Fired.Disabled = Kill(true, false)
	Eq(Fired.Plain, 1, "Died for a humanoid in the workspace")
	Eq(Fired.Outside, 0, "Died for a humanoid outside the workspace")
	Eq(Fired.Disabled, 0, "Died with the Dead state disabled")
end, { covers = { "Humanoid:SetStateEnabled" } })
Case("Humanoid.PlatformStanding", "Whilst the Humanoid is in the PlatformStanding state, the Humanoid.PlatformStand property will be true", function()
	local Model, Humanoid = Standing()
	Cleanup(Model, function()
		Humanoid.PlatformStand = true
		Frames(2)
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.PlatformStanding, "the state")
		Eq(Humanoid.PlatformStand, true, "PlatformStand in it")
	end)
end, { covers = { "Humanoid.PlatformStand" } })
Case("Humanoid.FallingDown", "The Humanoid will enter the GettingUp state 3 seconds after the FallingDown state is enabled. When this happens this event will fire with an active value of false, and Humanoid.GettingUp will fire with an active value of true", function()
	local Model, Humanoid = Standing()
	Cleanup(Model, function()
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.Running, "the state of a rig that stands")
		local Down, Up = Log(Humanoid.FallingDown, {}), Log(Humanoid.GettingUp, {})
		Humanoid:ChangeState(Enum.HumanoidStateType.FallingDown)
		Frames(150)
		local Early = #Up
		Frames(60)
		Eq(Early, 0, "GettingUp events before 3 seconds")
		Is(#Down >= 2 and Down[1][1] == true and Down[2][1] == false, "FallingDown fires true, then false")
		Is(#Up >= 1 and Up[1][1] == true, "GettingUp fires true by 3.5 seconds")
	end)
end, { covers = { "Humanoid.GettingUp" } })
Case("Humanoid.GettingUp", "a transition state that is activated shortly after the Humanoid enters the FallingDown (3 seconds) or Ragdoll (1 second) states", function()
	local Model, Humanoid = Standing()
	Cleanup(Model, function()
		local Up = Log(Humanoid.GettingUp, {})
		Humanoid:ChangeState(Enum.HumanoidStateType.Ragdoll)
		Frames(3)
		Is(#Up >= 1 and Up[1][1] == true, "GettingUp fires true at once")
		Frames(3)
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.Running, "the state after it")
	end)
end, { studio = "a Ragdoll that stands still gets up at once, within 0.05 seconds, recording docs_input_play_2", covers = { "Humanoid.Ragdoll" } })
Case("Humanoid.Died", "This event only fires if the Humanoid is a descendant of the Workspace. If the Dead Enum.HumanoidStateType is disabled it will not fire", function()
	local function Kill(InWorkspace, DeadEnabled)
		local Model, Humanoid = Standing()
		Humanoid:SetStateEnabled(Enum.HumanoidStateType.Dead, DeadEnabled)
		if not InWorkspace then
			Model.Parent = nil
		end
		local Got = Log(Humanoid.Died, {})
		Humanoid.Health = 0
		Frames(2)
		Model:Destroy()
		return #Got
	end
	Eq(Kill(true, true), 1, "Died for a humanoid in the workspace")
	Eq(Kill(false, true), 0, "Died for a humanoid outside the workspace")
	Eq(Kill(true, false), 0, "Died with the Dead state disabled")
end, { covers = { "Humanoid:SetStateEnabled" } })
Case("Humanoid.Seated", "If the character is sitting down, the active parameter will be true and currentSeatPart will be the seat they are currently sitting in", function()
	local Model, Humanoid, At = Standing()
	Cleanup(Model, function()
		local Seat = New("Seat", { Anchored = true, Position = At + Vector3.new(12, 1, 0) }, Model)
		local Got = Log(Humanoid.Seated, {})
		Seat:Sit(Humanoid)
		Frames(4)
		Eq(#Got, 0, "Seated events")
		Eq(Humanoid.Sit, false, "Sit")
		Eq(Humanoid.SeatPart, nil, "SeatPart")
		Eq(Seat:FindFirstChild("SeatWeld"), nil, "a SeatWeld")
	end)
end, { studio = "a client's Seat:Sit seats nobody, recording docs_input_play_2", covers = { "Humanoid.Sit", "Humanoid.SeatPart", "Seat:Sit" } })
Case("StarterPlayer.AutoJumpEnabled", "This property is copied from the StarterPlayer to a Player when they join the game", function()
	Eq(Player.AutoJumpEnabled, StarterPlayer.AutoJumpEnabled, "Player.AutoJumpEnabled")
end, { covers = { "Player.AutoJumpEnabled" } })

-- Camera: fields of view and projection
Case("Camera.FieldOfViewMode", "Used by Camera.FieldOfViewMode, which defaults to Enum.FieldOfViewMode.Vertical", function()
	Eq((Instance.new("Camera") :: any).FieldOfViewMode, (Enum :: any).FieldOfViewMode.Vertical, "a new camera's FieldOfViewMode")
end)

-- Runs `Body(Size)` with the current camera scriptable at 0, 10, 30 looking along -Z, putting it back after
local function WithCamera(Props, Body)
	local Saved = {}
	local Names = { "CameraType", "CFrame", "FieldOfView", "ProjectionType", "OrthographicSize", "OrthographicMode", "ViewStretch" }
	for _, Name in Names do
		pcall(function()
			Saved[Name] = (Camera :: any)[Name]
		end)
	end
	Camera.CameraType = Enum.CameraType.Scriptable
	Camera.FieldOfView = 70
	Camera.CFrame = CFrame.new(0, 10, 30)
	local Ok, Message = pcall(function()
		for Name, Value in Props do
			(Camera :: any)[Name] = Value
		end
		Frames()
		Body(Camera.ViewportSize)
	end)
	for _, Name in { "ViewStretch", "OrthographicMode", "OrthographicSize", "ProjectionType", "FieldOfView", "CFrame", "CameraType" } do
		pcall(function()
			(Camera :: any)[Name] = Saved[Name]
		end)
	end
	Frames()
	if not Ok then
		error(Message, 0)
	end
end
local function Screen(Point)
	local At = Camera:WorldToViewportPoint(Point)
	return Vector2.new(At.X, At.Y)
end

-- An orthographic camera 20 studs across the axis `Mode` names: `Edge(Size)` is a world point on the view's centre
-- plane that should land on `Want(Size)` in the viewport
local function Orthographic(Mode, Quote, Edge, Want)
	Case("Camera.OrthographicMode", Quote, function()
		local Plain
		WithCamera({}, function(Size)
			Plain = { Screen(Vector3.new(0, 10, 0)), Screen(Edge(Size)), Screen(Edge(Size) - Vector3.new(0, 0, 50)) }
		end)
		WithCamera({ ProjectionType = (Enum :: any).ProjectionType.Orthographic, OrthographicMode = (Enum :: any).OrthographicMode[Mode], OrthographicSize = 20 }, function(Size)
			Eq(Camera.ProjectionType, (Enum :: any).ProjectionType.Perspective, "ProjectionType after a write of Orthographic")
			Eq(Camera.OrthographicSize, 35, "OrthographicSize after a write of 20")
			Near(Screen(Vector3.new(0, 10, 0)), Plain[1], "the view's centre, as in perspective")
			Near(Screen(Edge(Size)), Plain[2], "the point " .. tostring(Edge(Size)) .. ", as in perspective")
			Near(Screen(Edge(Size) - Vector3.new(0, 0, 50)), Plain[3], "the same point further away, as in perspective")
		end)
	end, {
		line = debug.info(2, "l"),
		covers = { "Camera.OrthographicSize", "Camera.ProjectionType" },
		studio = "a client's script's writes of ProjectionType, OrthographicMode and OrthographicSize change nothing: the camera stays in perspective, recording docs_input_play_5, made with our own automation tool",
	})
end
Orthographic("Vertical", "The screen's vertical axis will span exactly Camera.OrthographicSize studs", function()
	return Vector3.new(0, 20, 0)
end, function(Size)
	return Vector2.new(Size.X / 2, 0)
end)
Orthographic("Horizontal", "The screen's horizontal axis will span exactly Camera.OrthographicSize studs", function()
	return Vector3.new(10, 10, 0)
end, function(Size)
	return Vector2.new(Size.X, Size.Y / 2)
end)
Orthographic("MaxAxis", "The screen's longer axis will span exactly Camera.OrthographicSize studs", function(Size)
	return if Size.X >= Size.Y then Vector3.new(10, 10, 0) else Vector3.new(0, 20, 0)
end, function(Size)
	return if Size.X >= Size.Y then Vector2.new(Size.X, Size.Y / 2) else Vector2.new(Size.X / 2, 0)
end)
Orthographic("Diagonal", "The screen diagonal will span exactly Camera.OrthographicSize studs", function(Size)
	local Half = Size.Unit * 10
	return Vector3.new(Half.X, 10 + Half.Y, 0)
end, function(Size)
	return Vector2.new(Size.X, 0)
end)
Case("Camera.ViewStretch", "The Camera.ViewStretch will apply to the horizontal axis", function()
	-- (FieldOfViewMode Vertical: a point on the top edge stays there; one off-centre horizontally moves)
	local Top = Vector3.new(0, 10 + 30 * math.tan(math.rad(35)), 0)
	local Side = Vector3.new(8, 10, 0)
	local Plain, Stretched
	WithCamera({ ViewStretch = 1 }, function(Size)
		Near(Screen(Top), Vector2.new(Size.X / 2, 0), "the top edge, ViewStretch 1")
		Plain = Screen(Side)
	end)
	WithCamera({ ViewStretch = 1.5 }, function(Size)
		Near(Screen(Top), Vector2.new(Size.X / 2, 0), "the top edge, ViewStretch 1.5")
		Stretched = Screen(Side)
	end)
	Near(Stretched, Plain, "a point off-centre horizontally, with ViewStretch 1.5 as with 1")
	local A = Instance.new("Camera") :: any
	A.ViewStretch = 1.5
	Eq(A.ViewStretch, 1, "ViewStretch after a write of 1.5")
end, {
	studio = "a client's script's write of ViewStretch changes nothing: it reads 1 and the view is as before, recording docs_input_play_5, made with our own automation tool",
	covers = { "Camera.FieldOfViewMode" },
})
Case("Camera.ViewStretch", "This lets you stretch the other axis so that pixels are not square, by a ratio of up to 2:1", function()
	local A = Instance.new("Camera") :: any
	A.ViewStretch = 10
	Is(A.ViewStretch <= 2, "ViewStretch 10 reads back as " .. tostring(A.ViewStretch))
end)
Case("Camera:ZoomToExtents", "This method adjusts the CFrame so that a specified bounding box is fully visible within the camera's viewport, without cropping any part of the box", function()
	WithCamera({}, function(Size)
		local Box, Extent = CFrame.new(100, 20, -40) * CFrame.Angles(0, math.rad(30), 0), Vector3.new(8, 4, 12)
		Camera:ZoomToExtents(Box, Extent)
		Frames()
		for _, X in { -1, 1 } do
			for _, Y in { -1, 1 } do
				for _, Z in { -1, 1 } do
					local Corner = Box * (Extent / 2 * Vector3.new(X, Y, Z))
					local At, Visible = Camera:WorldToViewportPoint(Corner)
					Is(Visible and At.Z > 0, "corner " .. tostring(Corner) .. " is on screen (at " .. tostring(At) .. ")")
					Is(At.X >= -0.01 and At.X <= Size.X + 0.01 and At.Y >= -0.01 and At.Y <= Size.Y + 0.01, "corner inside the viewport")
				end
			end
		end
	end)
end)

-- Teleport calls a client may make, or not
Case("TeleportService:GetTeleportSetting", "If no teleport setting exists under the given key, this function will return nil", function()
	Eq(TeleportService:GetTeleportSetting("NoSuchTeleportSetting"), nil, "an unset key")
end)
Case("TeleportService:SetTeleportSetting", "This function stores a value under a given key that persists across all teleportations in the same game. The stored value can later be retrieved using TeleportService:GetTeleportSetting()", function()
	TeleportService:SetTeleportSetting("isCrouching", true)
	TeleportService:SetTeleportSetting("Speed", 12.5)
	TeleportService:SetTeleportSetting("Spot", Vector3.new(1, 2, 3))
	Eq(TeleportService:GetTeleportSetting("isCrouching"), true, "a bool")
	Eq(TeleportService:GetTeleportSetting("Speed"), 12.5, "a number")
	Eq(TeleportService:GetTeleportSetting("Spot"), Vector3.new(1, 2, 3), "a Vector3")
	TeleportService:SetTeleportSetting("isCrouching", false)
	Eq(TeleportService:GetTeleportSetting("isCrouching"), false, "a key set again")
end, { covers = { "TeleportService:GetTeleportSetting" } })
Case("TeleportService:TeleportAsync", "This method can only be called from the server", function()
	Is(not pcall(function()
		TeleportService:TeleportAsync(game.PlaceId, { Player })
	end), "TeleportAsync from a client errors")
end)
Case("TeleportService:GetPlayerPlaceInstanceAsync", "This function can only be called by the server", function()
	Is(not pcall(function()
		TeleportService:GetPlayerPlaceInstanceAsync(Player.UserId)
	end), "GetPlayerPlaceInstanceAsync from a client errors")
end)

-- Haptics and VR on a client with no gamepad motors and no VR device
Case("HapticService:SetMotor", "Sets the vibration intensity of the specified inputType and vibrationMotor", function()
	HapticService:SetMotor(Enum.UserInputType.Gamepad1, Enum.VibrationMotor.Large, 0.5)
	local Got = HapticService:GetMotor(Enum.UserInputType.Gamepad1, Enum.VibrationMotor.Large)
	HapticService:SetMotor(Enum.UserInputType.Gamepad1, Enum.VibrationMotor.Large, 0)
	Is(type(Got) == "number", "GetMotor after SetMotor returns a number, not " .. tostring(Got))
	Near(Got, 0, "GetMotor after SetMotor 0.5 with no gamepad connected", 1e-6)
end, { covers = { "HapticService:GetMotor" }, studio = "GetMotor answers 0 after SetMotor(Gamepad1, Large, 0.5) with no gamepad connected, recording docs_input_play_2" })
Case("HapticService:IsVibrationSupported", "Returns true if the specified Enum.UserInputType supports haptic feedback", function()
	Eq(HapticService:IsVibrationSupported(Enum.UserInputType.Keyboard), false, "a keyboard")
end)
Case("HapticService:IsMotorSupported", "Returns true if the specified motor is available to be used with the specified Enum.UserInputType", function()
	Eq(HapticService:IsMotorSupported(Enum.UserInputType.Keyboard, Enum.VibrationMotor.Large), false, "a keyboard's large motor")
end)
Case("VRService.VREnabled", "This property describes whether the user is using a virtual reality (VR) device", function()
	Eq(VRService.VREnabled, false, "with no VR device")
	Is(not pcall(function()
		(VRService :: any).VREnabled = true
	end), "writing the read-only VREnabled errors")
end)
Case("VRService.ThirdPersonFollowCamEnabled", "Read-only. It cannot be set from a script", function()
	Eq(typeof(VRService.ThirdPersonFollowCamEnabled), "boolean", "type")
	Is(not pcall(function()
		(VRService :: any).ThirdPersonFollowCamEnabled = not VRService.ThirdPersonFollowCamEnabled
	end), "writing ThirdPersonFollowCamEnabled errors")
end)
Case("VRService:GetUserCFrameEnabled", "This method returns true if the specified Enum.UserCFrame virtual reality device (VR) is available to be listened to", function()
	Eq(VRService:GetUserCFrameEnabled(Enum.UserCFrame.Head), false, "the head with no VR device")
	Eq(VRService:GetUserCFrameEnabled(Enum.UserCFrame.LeftHand), false, "the left hand with no VR device")
end)
Case("VRService:GetUserCFrame", "This method returns a CFrame describing the position and orientation of a specified virtual reality (VR) device as an offset from a point in real world space", function()
	Eq(typeof(VRService:GetUserCFrame(Enum.UserCFrame.Head)), "CFrame", "type")
end)
Case("VRService:SetTouchpadMode", "This method sets the mode of the specified Enum.VRTouchpad to the specified Enum.VRTouchpadMode", function()
	local Before = VRService:GetTouchpadMode(Enum.VRTouchpad.Left)
	local Want = if Before == Enum.VRTouchpadMode.ABXY then Enum.VRTouchpadMode.Touch else Enum.VRTouchpadMode.ABXY
	local Got = Log(VRService.TouchpadModeChanged, {})
	VRService:SetTouchpadMode(Enum.VRTouchpad.Left, Want)
	Frames()
	local After = VRService:GetTouchpadMode(Enum.VRTouchpad.Left)
	VRService:SetTouchpadMode(Enum.VRTouchpad.Left, Before)
	Frames()
	Eq(After, Want, "GetTouchpadMode after SetTouchpadMode")
	Is(#Got >= 1 and Got[1][1] == Enum.VRTouchpad.Left and Got[1][2] == Want, "TouchpadModeChanged fires with the pad and its new mode")
end, { covers = { "VRService:GetTouchpadMode", "VRService.TouchpadModeChanged" } })
-- UserCFrameChanged fires when a device moves, UserCFrameEnabled when it is enabled or disabled.
-- Using a disconnected hand as the navigation origin does neither.
Case("VRService.NavigationRequested", "It fires with a CFrame coordinate and the specified Enum.UserCFrame indicating the device requesting the navigation", function()
	Eq(VRService.VREnabled, false, "desktop without a headset")
	local Hand = Enum.UserCFrame.RightHand
	local Before = VRService:GetUserCFrame(Hand)
	Eq(VRService:GetUserCFrameEnabled(Hand), false, "right hand before navigation")
	local Got = Log(VRService.NavigationRequested, {})
	local Motion, Availability = 0, 0
	local Changed = VRService.UserCFrameChanged:Connect(function()
		Motion += 1
	end)
	local Enabled = VRService.UserCFrameEnabled:Connect(function()
		Availability += 1
	end)
	Is(Changed.Connected and Enabled.Connected, "both tracking events connected")
	local Goal = CFrame.new(5, 0, -10)
	VRService:RequestNavigation(Goal, Hand)
	Frames()
	Changed:Disconnect()
	Enabled:Disconnect()
	Is(#Got >= 1, "NavigationRequested fires after RequestNavigation")
	Eq(Got[1][1], Goal, "the CFrame")
	Eq(Got[1][2], Hand, "the UserCFrame")
	Eq(VRService:GetUserCFrameEnabled(Hand), false, "right hand after navigation")
	Eq(VRService:GetUserCFrame(Hand), Before, "the hand did not move to the destination")
	Eq(Motion, 0, "UserCFrameChanged calls without motion")
	Eq(Availability, 0, "UserCFrameEnabled calls without a device change")
end, { covers = { "VRService:RequestNavigation", "VRService.UserCFrameChanged", "VRService.UserCFrameEnabled" } })

-- Humanoid: moving. Rigs of `Standing()`, R6, on their own floor.
local function Free(Page, Quote, Body, Covers, Known)
	Case(Page, Quote, function()
		local Model, Humanoid, At = Standing()
		Cleanup(Model, function()
			Body(Humanoid, Model.PrimaryPart, Model, At)
		end)
	end, { line = debug.info(2, "l"), covers = Covers, known = Known })
end
Free("Humanoid.AutoRotate", "When set to true, the character model will gradually turn to face their movement direction as the Humanoid walks around. When set to false, the character model will remain fixated in its current rotation", function(Humanoid, Root)
	local Before = Root.CFrame.LookVector
	local To = Root.CFrame.RightVector
	Humanoid.AutoRotate = false
	Humanoid:Move(To)
	Frames(60)
	local Fixed = Root.CFrame.LookVector
	Humanoid.AutoRotate = true
	Humanoid:Move(To)
	Frames(60)
	local Turned = Root.CFrame.LookVector
	Near(Fixed:Dot(Before), 1, "where it looks after a second's walk to the side with AutoRotate false", 0.02)
	Near(Turned:Dot(To), 1, "how far it looks along its walk after a second with AutoRotate true", 0.02)
end, { "Humanoid:Move" })
Free("Humanoid.Running", "When the Humanoid stops running this event will fire with a speed of 0", function(Humanoid, Root)
	local Got = Log(Humanoid.Running, {})
	Humanoid:Move(Vector3.xAxis)
	Frames(60)
	local Count = #Got
	Humanoid:Move(Vector3.zero)
	Frames(60)
	Is(Count >= 1 and Got[Count][1] > 0, "it fires with a speed while the humanoid runs")
	Is(#Got > Count, "it fires once the humanoid stops")
	Near(Got[#Got][1], 0, "the last speed")
end)
Free("Humanoid.Running", "While running Humanoids cover, on average, their Humanoid.WalkSpeed in studs per second", function(Humanoid, Root)
	Humanoid.WalkSpeed = 10
	local Got = Log(Humanoid.Running, {})
	Humanoid:Move(Vector3.xAxis)
	Frames(60)
	local From = Root.Position
	Frames(60)
	Near((Root.Position - From).Magnitude, 10, "studs covered in a second at WalkSpeed 10", 0.2)
	Near(Got[#Got][1], 10, "the speed Running gives", 0.5)
end, { "Humanoid.WalkSpeed" })
for _, Power in { true, false } do
	Free("Humanoid.Jump", "If true, the Humanoid jumps with an upwards force equal to the value of Humanoid.JumpPower or the height of Humanoid.JumpHeight, depending on the value of Humanoid.UseJumpPower", function(Humanoid, Root)
		Humanoid.UseJumpPower = Power
		Humanoid.JumpPower, Humanoid.JumpHeight = 40, 5
		local From, Top, Fastest = Root.Position.Y, 0, 0
		Humanoid.Jump = true
		for _ = 1, 60 do
			Frames()
			Top = math.max(Top, Root.Position.Y - From)
			Fastest = math.max(Fastest, Root.AssemblyLinearVelocity.Y)
		end
		if Power then
			Near(Fastest, 40, "its upward speed at JumpPower 40", 4)
		else
			Near(Top, 5, "how high it rises at JumpHeight 5", 0.5)
		end
	end, { "Humanoid.UseJumpPower", "Humanoid.JumpPower", "Humanoid.JumpHeight" })
end
-- (their first second of motion left out, while they get going)
Free("Humanoid.Climbing", "Humanoids can climb up ladders made out of Parts or TrussParts. Humanoids climb at 70% of their Humanoid.WalkSpeed", function(Humanoid, Root, Model, At)
	New("TrussPart", { Anchored = true, Size = Vector3.new(2, 60, 2), Position = At + Vector3.new(0, 30, -3) }, Model)
	local Got = Log(Humanoid.Climbing, {})
	Humanoid.WalkSpeed = 10
	Humanoid:Move(-Vector3.zAxis)
	Frames(90)
	Eq(Humanoid:GetState(), Enum.HumanoidStateType.Climbing, "its state at the truss")
	local From = Root.Position.Y
	Frames(60)
	Near(Root.Position.Y - From, 7, "studs climbed in a second at WalkSpeed 10", 0.3)
	Is(#Got >= 1, "Climbing fires")
	Near(Got[#Got][1], 7, "the speed it gives", 0.5)
end, { "Humanoid.WalkSpeed", "Enum.HumanoidStateType.Climbing" })
Free("Humanoid.Swimming", "This event fires when the speed at which a Humanoid is swimming in Terrain water changes. ... Humanoids swim at 87.5% of their Humanoid.WalkSpeed", function(Humanoid, Root, Model, At)
	local Got = Log(Humanoid.Swimming, {})
	local Pool, Size = CFrame.new(At + Vector3.new(0, 16, 0)), Vector3.new(80, 32, 80)
	workspace.Terrain:FillBlock(Pool, Size, Enum.Material.Water)
	local Ok, Message = pcall(function()
		Humanoid.WalkSpeed = 10
		Frames(60)
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.Swimming, "its state in the water")
		Humanoid:Move(Vector3.xAxis)
		Frames(60)
		local From = Root.Position
		Frames(60)
		Near(Root.Position.X - From.X, 8.75, "studs swum in a second at WalkSpeed 10", 0.4)
		Is(#Got >= 1, "Swimming fires")
		Near(Got[#Got][1], 8.75, "the speed it gives", 0.6)
	end)
	workspace.Terrain:FillBlock(Pool, Size, Enum.Material.Air)
	if not Ok then
		error(Message, 0)
	end
end, { "Humanoid.WalkSpeed" }, "r-engine's humanoid does not swim: in Terrain water its state stays Running")
Free("Humanoid.HipHeight", "For R6 rigs, HipHeight instead describes a relative offset. The overall height of the humanoid can be described in the following formula ... Height = LeftLeg.Size.Y + (0.5 * RootPart.Size.Y) + HipHeight", function(Humanoid, Root, Model, At)
	for _, Hip in { 0, 1.5 } do
		Humanoid.HipHeight = Hip
		Frames(90)
		Near(Root.Position.Y - At.Y, 2 + 0.5 * 2 + Hip, `the RootPart's height over the floor at HipHeight {Hip}`, 0.1)
	end
end)
Free("Humanoid.Touched", "This event fires when one of the humanoid's limbs comes in contact with another BasePart. The BasePart which the limb is touching, along with the limb itself, is given", function(Humanoid, Root, Model)
	local Got = Log(Humanoid.Touched, {})
	local Part = New("Part", { Name = "Dropped", Size = Vector3.one, Position = Model.Head.Position + Vector3.new(0, 3, 0) }, Model.Parent)
	Frames(60)
	Part:Destroy()
	local Seen
	for _, Row in Got do
		if Row[1] == Part then
			Seen = Row
			break
		end
	end
	Is(Seen, "it fires for a part that falls on the head")
	Eq(Seen[2], Model.Head, "humanoidPart")
end)
Free("Humanoid.Touched", "This event will not fire when limbs belonging to the Humanoid come into contact with themselves", function(Humanoid, Root, Model)
	local Own = 0
	Humanoid.Touched:Connect(function(Part)
		if Part:IsDescendantOf(Model) and Part.Name ~= "Floor" then
			Own += 1
		end
	end)
	Humanoid:Move(Vector3.xAxis)
	Frames(60)
	Eq(Own, 0, "events for its own limbs during a second's walk")
end)

-- Humanoid: descriptions, on a rig of the workspace
local function Coloured(Colour)
	local Description = Instance.new("HumanoidDescription")
	Description.HeadColor = Colour
	return Description
end
for _, Method in { "ApplyDescriptionAsync", "ApplyDescriptionResetAsync" } do
	Free("Humanoid:" .. Method, "This yielding method makes the character's look match that of the passed in HumanoidDescription", function(Humanoid, Root, Model)
		local Red = Color3.fromRGB(255, 0, 0)
		local Ok, Message = Within(120, function()
			(Humanoid :: any)[Method](Humanoid, Coloured(Red))
		end)
		Is(Ok, `{Method} returns: {Message}`)
		Frames(2)
		Eq(Model.Head.Color, Red, "the head's colour")
	end)
	Free("Humanoid:" .. Method, "A copy of the passed HumanoidDescription is cached as the HumanoidDescription for the Humanoid", function(Humanoid)
		local Description = Coloured(Color3.fromRGB(0, 255, 0))
		Within(120, function()
			(Humanoid :: any)[Method](Humanoid, Description)
		end)
		local Kept = Humanoid:GetAppliedDescription()
		Is(Kept and Kept ~= Description, "the description kept is a copy")
		Eq(Kept.HeadColor, Description.HeadColor, "its HeadColor")
	end, { "Humanoid:GetAppliedDescription" })
	Free("Humanoid.ApplyDescriptionFinished", "Fires when the Humanoid finishes applying a HumanoidDescription to the character, at the end of Humanoid:ApplyDescriptionAsync() or Humanoid:ApplyDescriptionResetAsync(). The description parameter is the HumanoidDescription that was applied", function(Humanoid, Root, Model)
		local Blue = Color3.fromRGB(0, 0, 255)
		local Got = Log(Humanoid.ApplyDescriptionFinished, {})
		Within(120, function()
			(Humanoid :: any)[Method](Humanoid, Coloured(Blue))
		end)
		Frames(2)
		Eq(#Got, 1, "events after " .. Method)
		Eq(Got[1][1].HeadColor, Blue, "the HeadColor of the description it gives")
	end, { "Humanoid:" .. Method })
end
Case("Humanoid:ApplyDescriptionResetAsync", "This method will always ensure the character reflects the passed in HumanoidDescription, even if changes have been made to the character not using the HumanoidDescription system", function()
	local Model, Humanoid = Standing()
	Cleanup(Model, function()
		local Red = Color3.fromRGB(255, 0, 0)
		local Description = Coloured(Red)
		Within(120, function()
			(Humanoid :: any):ApplyDescriptionAsync(Description)
		end)
		for _, Child in Model:GetChildren() do
			if Child:IsA("BodyColors") then
				Child.HeadColor3 = Color3.new(0, 1, 0)
			end
		end
		(Model :: any).Head.Color = Color3.new(0, 1, 0)
		Frames(2)
		Within(120, function()
			(Humanoid :: any):ApplyDescriptionResetAsync(Description)
		end)
		Frames(2)
		Eq((Model :: any).Head.Color, Red, "the head's colour after another script changed it")
	end)
end)

-- Player:Move
for _, Relative in { false, true } do
	Case("Player:Move", "This method causes the player's character to walk in the given direction until stopped ... the function's second argument indicates whether the provided Vector3 should move the player relative to world coordinates (false) or the player's Camera (true)", function()
		local Model, Humanoid = Standing()
		local Before, OldType, OldFrame = Player.Character, Camera.CameraType, Camera.CFrame
		Cleanup(Model, function()
			Player.Character = Model
			Camera.CameraType = Enum.CameraType.Scriptable
			-- (the camera looks along +X: its right is +Z)
			Camera.CFrame = CFrame.lookAt(Vector3.new(280, 510, 0), Vector3.new(300, 510, 0))
			Frames()
			local From = Model.PrimaryPart.Position
			Player:Move(Vector3.new(0, 0, -1), Relative)
			Frames(60)
			local Walk = Model.PrimaryPart.Position - From
			Player:Move(Vector3.zero, false)
			Player.Character, Camera.CameraType, Camera.CFrame = Before, OldType, OldFrame
			local Want = if Relative then Vector3.xAxis else -Vector3.zAxis
			Is(Walk.Magnitude > 5, `it walks: {Walk}`)
			Near(Walk.Unit:Dot(Want), 1, "how far its walk runs along " .. tostring(Want), 0.02)
		end)
	end, { line = debug.info(1, "l") })
end

-- A model made from a description
local function Made(RigType, Props)
	local Description = Instance.new("HumanoidDescription")
	for Name, Value in Props or {} do
		(Description :: any)[Name] = Value
	end
	local Ok, Model = Within(240, function()
		return (Players :: any):CreateHumanoidModelFromDescriptionAsync(Description, RigType)
	end)
	Is(Ok, `CreateHumanoidModelFromDescriptionAsync returns: {Model}`)
	return Model
end
Case("Players:CreateHumanoidModelFromDescriptionAsync", "Returns a character Model equipped with everything specified in the passed in HumanoidDescription, and is R6 or R15 as specified by rigType", function()
	local Red = Color3.fromRGB(255, 0, 0)
	local Parts = { R6 = { "Head", "Torso", "Left Arm", "Right Leg" }, R15 = { "Head", "UpperTorso", "LeftUpperArm", "RightFoot" } }
	for Name, Wanted in Parts do
		local Model = Made((Enum.HumanoidRigType :: any)[Name], { HeadColor = Red })
		local Humanoid = Model:FindFirstChildOfClass("Humanoid")
		Is(Humanoid, Name .. " model has a Humanoid")
		Eq(Humanoid.RigType.Name, Name, "RigType")
		for _, Part in Wanted do
			Is(Model:FindFirstChild(Part), `{Name} model has {Part}`)
		end
		Eq(Model.Head.Color, Red, Name .. " head's colour")
		Model:Destroy()
	end
end, { covers = { "Humanoid.RigType" } })
Case("Humanoid.RigType", "The R6 rig uses 6 visible Parts while the R15 rig uses 15 visible Parts. R15 rigs have more joints than R6 rigs", function()
	local Joints = {}
	for Name, Want in { R6 = 6, R15 = 15 } do
		local Model = Made((Enum.HumanoidRigType :: any)[Name])
		local Visible = 0
		Joints[Name] = 0
		for _, Object in Model:GetDescendants() do
			if Object:IsA("BasePart") and Object.Transparency < 1 and Object.Parent == Model then
				Visible += 1
			elseif Object:IsA("Motor6D") or Object:IsA("AnimationConstraint") then
				Joints[Name] += 1
			end
		end
		Model:Destroy()
		Eq(Visible, Want, Name .. "'s visible parts")
	end
	Is(Joints.R15 > Joints.R6, `R15 has {Joints.R15} joints, R6 {Joints.R6}`)
end)
Case("Humanoid.RigType", "if a R15 humanoid's RigType is set to R6, the Humanoid will die as there is no BasePart called Torso connected to a BasePart called Head", function()
	local Model = Made(Enum.HumanoidRigType.R15)
	Cleanup(Model, function()
		local Humanoid = Model:FindFirstChildOfClass("Humanoid")
		local Floor = New("Part", { Anchored = true, Size = Vector3.new(60, 2, 60), Position = Vector3.new(460, 499, 0) }, workspace)
		Model:PivotTo(CFrame.new(460, 505, 0))
		Model.Parent = workspace
		Frames(90)
		local Died = Log(Humanoid.Died, {})
		local Before = Humanoid:GetState()
		Humanoid.RigType = Enum.HumanoidRigType.R6
		Frames(60)
		local After = Humanoid:GetState()
		Floor:Destroy()
		Is(Before ~= Enum.HumanoidStateType.Dead, "alive as an R15")
		Eq(After, Enum.HumanoidStateType.Dead, "its state once its RigType is R6")
		Eq(#Died, 1, "times Died fired")
	end)
end, { covers = { "Humanoid.Died", "Enum.HumanoidStateType.Dead" } })
Case("Humanoid.Strafing", "This state is currently unused, if it is set using Humanoid:ChangeState() the state will revert to RunningNoPhysics", function()
	local Model, Humanoid = Standing()
	Cleanup(Model, function()
		local Fired = Log(Humanoid.Strafing, {})
		Humanoid:ChangeState(Enum.HumanoidStateType.StrafingNoPhysics)
		Frames(30)
		Eq(Humanoid:GetState(), Enum.HumanoidStateType.Running, "its state half a second on")
		Eq(#Fired, 0, "times Strafing fired")
	end)
end, { studio = "the state reads Running and Strafing does not fire, recording docs_input_play_3", covers = { "Enum.HumanoidStateType.StrafingNoPhysics" } })
Case("Humanoid.HipHeight", "For R15 rigs, a suitable hip height is preset to ensure the height of the RootPart is correct ... Height = (0.5 * RootPart.Size.Y) + HipHeight", function()
	local Model = Made(Enum.HumanoidRigType.R15)
	Cleanup(Model, function()
		local Humanoid, Root = Model:FindFirstChildOfClass("Humanoid"), Model.HumanoidRootPart
		local Floor = New("Part", { Anchored = true, Size = Vector3.new(60, 2, 60), Position = Vector3.new(400, 499, 0) }, workspace)
		Model:PivotTo(CFrame.new(400, 505, 0))
		Model.Parent = workspace
		Frames(120)
		local Height = Root.Position.Y - 500
		Floor:Destroy()
		Is(Humanoid.HipHeight > 0, `a hip height is preset: {Humanoid.HipHeight}`)
		Near(Height, 0.5 * Root.Size.Y + Humanoid.HipHeight, "the RootPart's height over the floor", 0.1)
	end)
end)
Case("Humanoid.AutomaticScalingEnabled", "Changing the value of any of these causes the character's body parts and accessories to change size, but only if AutomaticScalingEnabled is true", function()
	local Sizes = {}
	for _, On in { true, false } do
		local Model = Made(Enum.HumanoidRigType.R15)
		Cleanup(Model, function()
			local Humanoid = Model:FindFirstChildOfClass("Humanoid")
			Model:PivotTo(CFrame.new(400, 600, 0))
			Model.Parent = workspace
			Model.HumanoidRootPart.Anchored = true
			Humanoid.AutomaticScalingEnabled = On
			Frames(3)
			local Before = Model.UpperTorso.Size
			Humanoid.BodyWidthScale.Value *= 2
			Frames(3)
			Sizes[On] = Model.UpperTorso.Size.X / Before.X
		end)
	end
	Near(Sizes[true], 2, "how much wider the torso is at twice the BodyWidthScale, with it true", 0.02)
	Near(Sizes[false], 1, "with it false", 0.001)
end)
