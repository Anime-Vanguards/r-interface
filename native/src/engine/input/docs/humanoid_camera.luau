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
end, { known = "r-interface's BuildRigFromAttachments makes no Motor6D between two parts whose RootRigAttachments match", covers = { "Humanoid.RootPart" } })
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
end, { known = "r-interface's ReplaceBodyPartR15 returns false for a part named LeftFoot in an R15 rig and replaces nothing" })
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
end, { known = "r-interface has no Humanoid:GetCanCollideOnDeath" })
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
		Is(Weld ~= nil, "a Weld on the Handle (joints in the model: " .. table.concat(Joints, ", ") .. ")")
		Is((Weld.Part0 == Handle and Weld.Part1 == Model.Head) or (Weld.Part1 == Handle and Weld.Part0 == Model.Head), "the weld joins Handle and Head")
		local Own0 = if Weld.Part0 == Handle then Handle.HatAttachment else On
		local Own1 = if Weld.Part1 == Handle then Handle.HatAttachment else On
		NearCF(Weld.C0, Own0.CFrame, "C0, the attachment on Part0")
		NearCF(Weld.C1, Own1.CFrame, "C1, the attachment on Part1")
	end)
end, { known = "r-interface's AddAccessory makes no weld: the model holds no joint after it, though Head and Handle both have a HatAttachment" })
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
		Eq(A.Parent, Model, "an NPC's tool after UnequipTools")
	end)
end, { known = "r-interface's UnequipTools on a humanoid with no player takes the tool out of the model (its parent becomes nil)" })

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
end, { known = "r-interface's PlayEmoteAsync returns without an error for an emote name the description does not have" })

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
	end, { line = debug.info(2, "l"), covers = { "Humanoid.StateChanged", "Humanoid.EvaluateStateMachine", "Humanoid:ChangeState", "Humanoid:GetState" } })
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
	local Model, Humanoid = Rig("R6", { EvaluateStateMachine = false })
	Cleanup(Model, function()
		Humanoid:ChangeState(Enum.HumanoidStateType.PlatformStanding)
		Frames()
		Eq(Humanoid.PlatformStand, true, "PlatformStand in the PlatformStanding state")
	end)
end, { known = "r-interface leaves PlatformStand false in the PlatformStanding state", covers = { "Humanoid.PlatformStand" } })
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
		Frames(150)
		local Early = #Up
		Frames(60)
		Eq(Early, 0, "GettingUp fires before 3 seconds")
		Is(#Down >= 2 and Down[1][1] == true and Down[2][1] == false, "FallingDown fires true, then false (states: " .. table.concat(States, ", ") .. ")")
		Is(#Up >= 1 and Up[1][1] == true, "GettingUp fires true by 3.5 seconds")
	end)
end, { known = "r-interface's humanoid does not move on from ChangeState(FallingDown): no StateChanged, FallingDown or GettingUp event within 3.5 seconds", covers = { "Humanoid.GettingUp" } })
Case("Humanoid.GettingUp", "a transition state that is activated shortly after the Humanoid enters the FallingDown (3 seconds) or Ragdoll (1 second) states", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local Up = Log(Humanoid.GettingUp, {})
		local States = {}
		Humanoid.StateChanged:Connect(function(_, New_)
			table.insert(States, New_.Name)
		end)
		Humanoid:ChangeState(Enum.HumanoidStateType.Ragdoll)
		Frames(45)
		local Early = #Up
		Frames(45)
		Eq(Early, 0, "GettingUp fires before 1 second")
		Is(#Up >= 1 and Up[1][1] == true, "GettingUp fires true by 1.5 seconds (states: " .. table.concat(States, ", ") .. ")")
	end)
end, { known = "r-interface's humanoid does not move on from ChangeState(Ragdoll): no StateChanged or GettingUp event within 1.5 seconds", covers = { "Humanoid.Ragdoll" } })
Case("Humanoid.Died", "This event only fires if the Humanoid is a descendant of the Workspace. If the Dead Enum.HumanoidStateType is disabled it will not fire", function()
	local Fired = {}
	local function Kill(InWorkspace, DeadEnabled)
		local Model, Humanoid = Rig("R6")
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
end, { known = "r-interface does not fire Humanoid.Died when Health is set to 0", covers = { "Humanoid:SetStateEnabled" } })
Case("Humanoid.Seated", "If the character is sitting down, the active parameter will be true and currentSeatPart will be the seat they are currently sitting in", function()
	local Model, Humanoid = Rig("R6")
	Cleanup(Model, function()
		local Seat = New("Seat", { Anchored = true, Position = Vector3.new(0, 497, 0) }, Model)
		local Got = Log(Humanoid.Seated, {})
		Seat:Sit(Humanoid)
		Frames(2)
		Is(#Got >= 1, "Seated fires")
		Eq(Got[1][1], true, "active")
		Eq(Got[1][2], Seat, "currentSeatPart")
		Eq(Humanoid.Sit, true, "Sit")
		Eq(Humanoid.SeatPart, Seat, "SeatPart")
	end)
end, { known = "r-interface's Seat:Sit does not seat the humanoid: Seated does not fire", covers = { "Humanoid.Sit", "Humanoid.SeatPart" } })
Case("StarterPlayer.AutoJumpEnabled", "This property is copied from the StarterPlayer to a Player when they join the game", function()
	Eq(Player.AutoJumpEnabled, StarterPlayer.AutoJumpEnabled, "Player.AutoJumpEnabled")
end, { known = "r-interface's Player.AutoJumpEnabled is false while StarterPlayer.AutoJumpEnabled is true", covers = { "Player.AutoJumpEnabled" } })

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
		WithCamera({ ProjectionType = (Enum :: any).ProjectionType.Orthographic, OrthographicMode = (Enum :: any).OrthographicMode[Mode], OrthographicSize = 20 }, function(Size)
			Near(Screen(Vector3.new(0, 10, 0)), Size / 2, "the view's centre")
			Near(Screen(Edge(Size)), Want(Size), "the point " .. tostring(Edge(Size)))
			-- (orthographic: the same point 50 studs further away lands in the same place)
			Near(Screen(Edge(Size) - Vector3.new(0, 0, 50)), Want(Size), "the same point further away")
		end)
	end, { line = debug.info(2, "l"), covers = { "Camera.OrthographicSize", "Camera.ProjectionType" }, known = "r-interface draws an orthographic camera in perspective: with OrthographicSize 20 a point 10 studs from the centre lands 143 px from it, not on the viewport's edge" })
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
	Is(math.abs(Stretched.X - Plain.X) > 1, "a point off-centre horizontally moves with ViewStretch 1.5")
	Near(Stretched.Y, Plain.Y, "its vertical place")
end, { known = "r-interface ignores ViewStretch: a point off-centre horizontally stays where it was with ViewStretch 1.5", covers = { "Camera.FieldOfViewMode" } })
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
	Near(Got, 0.5, "GetMotor after SetMotor 0.5", 1e-6)
end, { known = "r-interface's GetMotor returns nothing after SetMotor(Gamepad1, Large, 0.5)", covers = { "HapticService:GetMotor" } })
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
end, { known = "r-interface's SetTouchpadMode changes nothing: GetTouchpadMode stays Touch and TouchpadModeChanged does not fire", covers = { "VRService:GetTouchpadMode", "VRService.TouchpadModeChanged" } })
Case("VRService.NavigationRequested", "It fires with a CFrame coordinate and the specified Enum.UserCFrame indicating the device requesting the navigation", function()
	local Got = Log(VRService.NavigationRequested, {})
	local Goal = CFrame.new(5, 0, -10)
	VRService:RequestNavigation(Goal, Enum.UserCFrame.RightHand)
	Frames()
	Is(#Got >= 1, "NavigationRequested fires after RequestNavigation")
	Eq(Got[1][1], Goal, "the CFrame")
	Eq(Got[1][2], Enum.UserCFrame.RightHand, "the UserCFrame")
end, { known = "r-interface's RequestNavigation does not fire NavigationRequested", covers = { "VRService:RequestNavigation" } })
