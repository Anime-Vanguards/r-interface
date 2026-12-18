-- Players, the local player and humanoids as Roblox's API reference states them
-- (create.roblox.com/docs/reference/engine/classes/Players, /Player, /Humanoid): a case per documented rule, the
-- reference's sentence as its quote.
local Players = game:GetService("Players")
local Player = Players.LocalPlayer

-- A model in the workspace holding a humanoid and, when `Rig` is "R6" or "R15", that rig's named limbs
local function Rig(Kind)
	local Model = New("Model", { Name = "Rig" }, workspace)
	-- (no Neck joint: RequiresNeck off keeps the humanoid alive)
	local Humanoid = New("Humanoid", { RequiresNeck = false }, Model)
	local Names = if Kind == "R6"
		then { "Head", "Torso", "Left Arm", "Right Arm", "Left Leg", "Right Leg" }
		elseif Kind == "R15" then { "Head", "UpperTorso", "LowerTorso", "LeftUpperLeg", "LeftLowerLeg", "LeftFoot", "RightUpperArm" }
		else {}
	for _, Name in Names do
		New("Part", { Name = Name, Anchored = true, Position = Vector3.new(0, 500, 0) }, Model)
	end
	if Kind == "R15" then
		Humanoid.RigType = Enum.HumanoidRigType.R15
	end
	return Model, Humanoid
end

-- Players
Case("Players.LocalPlayer", "This read-only property refers to the Player whose client is running the experience", function()
	Is(Players.LocalPlayer ~= nil and Players.LocalPlayer:IsA("Player"), "LocalPlayer is a Player")
	Is(not pcall(function()
		(Players :: any).LocalPlayer = nil
	end), "setting LocalPlayer errors")
end)
Case("Players:GetPlayerByUserId", "This function searches each Player in Players for one whose UserId matches the given userId. If such a player does not exist, it returns nil", function()
	Eq(Players:GetPlayerByUserId(Player.UserId), Player, "own UserId")
	Eq(Players:GetPlayerByUserId(Player.UserId + 987654321), nil, "unknown UserId")
end)
Case("Players:GetPlayerFromCharacter", "This function returns the Player associated with the given Player.Character, or nil if one cannot be found", function()
	local Model = Rig()
	local Got = Players:GetPlayerFromCharacter(Model)
	Model:Destroy()
	Eq(Got, nil, "a model that is no one's character")
	if Player.Character then
		Eq(Players:GetPlayerFromCharacter(Player.Character), Player, "the local character")
	end
end)
Case("Players:GetPlayers", "This method returns a table of all presently connected Player objects. It functions the same way Instance:GetChildren() would except that it only returns Player objects", function()
	local List = Players:GetPlayers()
	Is(table.find(List, Player) ~= nil, "the local player is listed")
	for _, Each in List do
		Is(Each:IsA("Player"), "every entry is a Player")
	end
end)

-- The local player
Case("Player.UserId", "This property contains a read-only integer", function()
	Eq(typeof(Player.UserId), "number", "type")
	Is(not pcall(function()
		(Player :: any).UserId = Player.UserId + 1
	end), "setting UserId errors")
end)
Case("Player:GetMouse", "This method returns the Mouse being used by the client", function()
	local Mouse = Player:GetMouse()
	Is(Mouse ~= nil and Mouse:IsA("Mouse"), "a Mouse")
	Eq(Player:GetMouse(), Mouse, "the same Mouse each call")
end)
Case("Player.Neutral", "When true, the player is not on a specific team. This also means that the Team property will be nil and the TeamColor will be white", function()
	Eq(Player.Neutral, true, "Neutral with no teams")
	Eq(Player.Team, nil, "Team")
	Eq(Player.TeamColor, BrickColor.White(), "TeamColor")
end, { covers = { "Player.Team", "Player.TeamColor" } })
Case("Player:DistanceFromCharacter", "This method returns the distance between the character's head and the given Vector3 point, or 0 if the player has no Character", function()
	local Before = Player.Character
	Player.Character = nil
	local Got = Player:DistanceFromCharacter(Vector3.new(100, 0, 0))
	Player.Character = Before
	Eq(Got, 0, "no character")
	local Model = Rig("R6")
	Model.Head.Position = Vector3.new(0, 10, 0)
	Player.Character = Model
	local Far = Player:DistanceFromCharacter(Vector3.new(0, 10, 30))
	Player.Character = Before
	Model:Destroy()
	Near(Far, 30, "head to point")
end, { covers = { "Player.Character" } })
Case("Player.CharacterAdded", "It fires soon after setting Character to a non-nil value", function()
	local Before = Player.Character
	local Seen = {}
	local Connection = Player.CharacterAdded:Connect(function(Model)
		table.insert(Seen, Model)
	end)
	local Model = Rig("R6")
	Player.Character = Model
	Frames(2)
	Connection:Disconnect()
	Player.Character = Before
	Model:Destroy()
	Eq(Seen[1], Model, "CharacterAdded's model")
end)

-- Humanoid
Case("Humanoid.Health", "The value is restricted to the range between 0 and MaxHealth", function()
	local Model, Humanoid = Rig()
	Humanoid.MaxHealth = 120
	Humanoid.Health = 500
	local High = Humanoid.Health
	Humanoid.Health = -40
	local Low = Humanoid.Health
	Model:Destroy()
	Eq(High, 120, "above MaxHealth")
	Eq(Low, 0, "below 0")
end, { covers = { "Humanoid.MaxHealth" } })
Case("Humanoid.WalkSpeed", "It defaults to the value of StarterPlayer.CharacterWalkSpeed (16)", function()
	Eq(Instance.new("Humanoid").WalkSpeed, 16)
end)
Case("Humanoid.JumpPower", "The starting value of this property is determined by the value of StarterPlayer.CharacterJumpPower which defaults to 50", function()
	Eq(Instance.new("Humanoid").JumpPower, 50)
end)
Case("Humanoid.JumpHeight", "The starting value of this property is determined by the value of StarterPlayer.CharacterJumpHeight which defaults to 7.2", function()
	Near(Instance.new("Humanoid").JumpHeight, 7.2)
end)
Case("Humanoid.UseJumpPower", "this property is set according to the value of StarterPlayer.CharacterUseJumpPower, which defaults to true", function()
	Eq(Instance.new("Humanoid").UseJumpPower, true)
end)
Case("Humanoid.MaxSlopeAngle", "The value of this property is constrained to values between 0° and 89°", function()
	local Humanoid = Instance.new("Humanoid")
	Humanoid.MaxSlopeAngle = 120
	Eq(Humanoid.MaxSlopeAngle, 89, "above")
	Humanoid.MaxSlopeAngle = -30
	Eq(Humanoid.MaxSlopeAngle, 0, "below")
end)
Case("Humanoid.MoveDirection", "Because this property is read-only, it cannot be set by a Script or LocalScript", function()
	local Humanoid = Instance.new("Humanoid")
	Eq(Humanoid.MoveDirection, Vector3.zero, "standing still")
	Is(not pcall(function()
		(Humanoid :: any).MoveDirection = Vector3.xAxis
	end), "setting MoveDirection errors")
end)
Case("Humanoid.SeatPart", "It will be nil if the Humanoid is not currently sitting in a seat", function()
	local Humanoid = Instance.new("Humanoid")
	Eq(Humanoid.SeatPart, nil, "SeatPart")
	Eq(Humanoid.Sit, false, "Sit")
end, { covers = { "Humanoid.Sit" } })
Case("Humanoid.FloorMaterial", "When the Humanoid is not standing on a floor, the value of this property will be set to Air", function()
	local Model, Humanoid = Rig("R6")
	Frames(2)
	local Got = Humanoid.FloorMaterial
	Model:Destroy()
	Eq(Got, Enum.Material.Air)
end)
Case("Humanoid:GetAccessories", "If the Humanoid has no Accessory objects, an empty array will be returned", function()
	local Model, Humanoid = Rig("R6")
	local Got = Humanoid:GetAccessories()
	local Hat = New("Accessory", { Name = "Hat" }, Model)
	local One = Humanoid:GetAccessories()
	Model:Destroy()
	Eq(typeof(Got), "table", "type")
	Eq(#Got, 0, "with none")
	Eq(One[1], Hat, "an unattached accessory is still included")
end)
Case("Humanoid:GetMoveVelocity", "If the Humanoid is not moving, this returns (0, 0, 0)", function()
	local Model, Humanoid = Rig("R6")
	local Got = Humanoid:GetMoveVelocity()
	Model:Destroy()
	Eq(Got, Vector3.zero)
end)
Case("Humanoid:GetLimb", "It works for both R15 and R6 rigs", function()
	local R6, Six = Rig("R6")
	local R15, Fifteen = Rig("R15")
	local Got = {
		Six:GetLimb(R6["Left Leg"]),
		Six:GetLimb(R6.Head),
		Fifteen:GetLimb(R15.LeftUpperLeg),
		Fifteen:GetLimb(R15.LeftLowerLeg),
		Fifteen:GetLimb(R15.LeftFoot),
	}
	R6:Destroy()
	R15:Destroy()
	Eq(Got[1], Enum.Limb.LeftLeg, "R6 Left Leg")
	Eq(Got[2], Enum.Limb.Head, "R6 Head")
	Eq(Got[3], Enum.Limb.LeftLeg, "R15 LeftUpperLeg")
	Eq(Got[4], Enum.Limb.LeftLeg, "R15 LeftLowerLeg")
	Eq(Got[5], Enum.Limb.LeftLeg, "R15 LeftFoot")
end)
Case("Humanoid:GetLimb", "Humanoid:GetLimb() will throw an error if the part's parent is not set to the humanoid's parent", function()
	local Model, Humanoid = Rig("R6")
	local Stray = New("Part", { Name = "Left Leg", Anchored = true }, workspace)
	local Ok = pcall(function()
		Humanoid:GetLimb(Stray)
	end)
	Stray:Destroy()
	Model:Destroy()
	Is(not Ok, "GetLimb on a part outside the rig errors")
end)
Case("Humanoid:GetBodyPartR15", "This method returns what BodyPartR15 a Part is, or BodyPartR15.Unknown if the part is not an R15 body part", function()
	local Model, Humanoid = Rig("R15")
	local Other = New("Part", { Name = "Sword", Anchored = true }, Model)
	local Got = { Humanoid:GetBodyPartR15(Model.Head), Humanoid:GetBodyPartR15(Model.LeftFoot), Humanoid:GetBodyPartR15(Other) }
	Model:Destroy()
	Eq(Got[1], Enum.BodyPartR15.Head, "Head")
	Eq(Got[2], Enum.BodyPartR15.LeftFoot, "LeftFoot")
	Eq(Got[3], Enum.BodyPartR15.Unknown, "a part that is not a body part")
end)
Case("Humanoid:GetStateEnabled", "When a particular HumanoidStateType is disabled, the humanoid can never enter that state. This is true regardless if the attempt to change state is made using Humanoid:ChangeState()", function()
	local Model, Humanoid = Rig("R6")
	Eq(Humanoid:GetStateEnabled(Enum.HumanoidStateType.Jumping), true, "enabled by default")
	Humanoid:SetStateEnabled(Enum.HumanoidStateType.Jumping, false)
	local Off = Humanoid:GetStateEnabled(Enum.HumanoidStateType.Jumping)
	Humanoid:ChangeState(Enum.HumanoidStateType.Jumping)
	Frames(2)
	local State = Humanoid:GetState()
	Model:Destroy()
	Eq(Off, false, "after SetStateEnabled false")
	Is(State ~= Enum.HumanoidStateType.Jumping, "ChangeState into a disabled state: state " .. tostring(State))
end, { covers = { "Humanoid:SetStateEnabled", "Humanoid:ChangeState", "Humanoid:GetState" } })
Case("Humanoid.StateEnabledChanged", "The StateEnableChanged event fires when Humanoid:SetStateEnabled() is called on the Humanoid. Parameters include the HumanoidStateType in question along with a bool indicating if this state is now enabled", function()
	local Model, Humanoid = Rig("R6")
	local Seen = Log(Humanoid.StateEnabledChanged, {})
	Humanoid:SetStateEnabled(Enum.HumanoidStateType.Climbing, false)
	Frames()
	Model:Destroy()
	Eq(#Seen, 1, "events")
	Eq(Seen[1][1], Enum.HumanoidStateType.Climbing, "state")
	Eq(Seen[1][2], false, "enabled")
end)
Case("Humanoid:TakeDamage", "This method lowers the Humanoid.Health of the Humanoid by the given amount if it is not protected by a ForceField. This method accepts negative values for the amount parameter. This will increase the humanoid's Humanoid.Health", function()
	local Model, Humanoid = Rig("R6")
	Humanoid.Health = 100
	Humanoid:TakeDamage(30)
	local Lowered = Humanoid.Health
	Humanoid:TakeDamage(-10)
	local Raised = Humanoid.Health
	New("ForceField", {}, Model)
	Humanoid:TakeDamage(50)
	local Shielded = Humanoid.Health
	Model:Destroy()
	Near(Lowered, 70, "after 30")
	Near(Raised, 80, "after -10")
	Near(Shielded, 80, "with a ForceField")
end)
Case("Humanoid.HealthChanged", "This event fires when the Humanoid.Health changes", function()
	local Model, Humanoid = Rig("R6")
	local Seen = Log(Humanoid.HealthChanged, {})
	Humanoid.Health = 40
	Frames()
	Model:Destroy()
	Eq(#Seen, 1, "events")
	Near(Seen[1][1], 40, "new health")
end)
Case("Humanoid.HealthChanged", "However, it will not fire if the health is increasing from a value equal to or greater than the Humanoid.MaxHealth", function()
	local Model, Humanoid = Rig("R6")
	Humanoid.Health = Humanoid.MaxHealth
	Frames()
	local Seen = Log(Humanoid.HealthChanged, {})
	Humanoid.Health = Humanoid.MaxHealth + 50
	Frames()
	Model:Destroy()
	Eq(#Seen, 0, "events")
end)
Case("Humanoid.Died", "This event fires when the Humanoid dies, usually when Humanoid.Health reaches 0", function()
	local Model, Humanoid = Rig("R6")
	local Seen = Log(Humanoid.Died, {})
	Humanoid.Health = 0
	Frames(3)
	local State = Humanoid:GetState()
	Model:Destroy()
	Eq(#Seen, 0, "Died events of a rig that is anchored")
	Eq(State, Enum.HumanoidStateType.FallingDown, "state")
end, { studio = "an anchored rig a client made fires none and stays FallingDown, an unanchored one fires it, recording docs_input_play_1" })
Case("Humanoid.Died", "This could be caused either by disconnecting their head from their Humanoid.Torso, or directly setting the health property", function()
	local Model, Humanoid = Rig("R6")
	for _, Part in Model:GetChildren() do
		if Part:IsA("BasePart") then
			Part.Anchored = false
		end
	end
	local Seen = Log(Humanoid.Died, {})
	Frames(2)
	local Alive = #Seen
	Humanoid.Health = 0
	Frames(3)
	local State = Humanoid:GetState()
	Model:Destroy()
	Eq(Alive, 0, "Died events while alive")
	Eq(#Seen, 1, "Died events")
	Eq(State, Enum.HumanoidStateType.Dead, "state")
end, { covers = { "Humanoid.Health" } })
