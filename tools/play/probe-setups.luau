-- What the server does just before a probe of studio-probes.luau runs on the client (probe-cases.json's `setup`), the same in
-- a Studio play test (the server's data model) and in r-interface play (the session's eval on the server). Whoever runs it
-- adds a line that calls one of these. What a probe waits for (a death, a respawn, a teleport) comes 4 s later, once the
-- client listens.
local Players = game:GetService("Players")
local Player = Players:GetPlayers()[1]
local Character = Player.Character
local Root = Character:FindFirstChild("HumanoidRootPart")
local Look = Vector3.new(Root.CFrame.LookVector.X, 0, Root.CFrame.LookVector.Z).Unit
local Base = Vector3.new(Root.Position.X, 0, Root.Position.Z)

local function Block(Name, Class, Size, Center)
	local Made = Instance.new(Class)
	Made.Name = Name
	Made.Anchored = true
	Made.Size = Size
	Made.CFrame = CFrame.lookAt(Center, Center + Look)
	Made.Parent = workspace
	return Made
end

local Setups = {}
Setups["wall behind"] = function()
	Block("ProbeWall", "Part", Vector3.new(12, 12, 1), Base - Look * 6 + Vector3.new(0, 6, 0))
end
Setups["wall ahead"] = function()
	Block("ProbeWall", "Part", Vector3.new(80, 12, 1), Base).CFrame = CFrame.new(Base + Vector3.new(0, 6, -10))
end
Setups["wall near"] = function()
	Block("ProbeWall", "Part", Vector3.new(8, 8, 1), Base + Look * 3.5 + Vector3.new(0, 4, 0))
end
Setups["seat"] = function()
	Block("ProbeSeat", "Seat", Vector3.new(2, 1, 2), Base + Look * 4 + Vector3.new(0, 0.5, 0))
end
Setups["truss"] = function()
	Block("ProbeTruss", "TrussPart", Vector3.new(2, 20, 2), Base + Look * 3 + Vector3.new(0, 10, 0))
end
Setups["speaker"] = function()
	local Sound = Instance.new("Sound")
	Sound.SoundId = "rbxasset://sounds/uuhhh.mp3"
	Sound.Looped = true
	Sound.Parent = Block("ProbeSpeaker", "Part", Vector3.new(2, 2, 2), Base + Look * 50 + Vector3.new(0, 2, 0))
	Sound:Play()
end
Setups["tool"] = function()
	local Tool = Instance.new("Tool")
	Tool.Name = "ProbeTool"
	local Handle = Instance.new("Part")
	Handle.Name = "Handle"
	Handle.Size = Vector3.new(1, 1, 4)
	Handle.Parent = Tool
	Tool.Parent = Player:FindFirstChildOfClass("Backpack")
end
Setups["near the prompt"] = function()
	Character:PivotTo(CFrame.new(-30, 4, -4))
end
Setups["health 0"] = function()
	task.delay(4, function()
		Character:FindFirstChildOfClass("Humanoid").Health = 0
	end)
end
Setups["respawn"] = function()
	task.delay(4, function()
		Player:LoadCharacter()
	end)
end
-- (two clients: the one the probe does not run on)
local function Other()
	for _, Each in Players:GetPlayers() do
		if Each ~= Player then
			return Each
		end
	end
	return nil
end
Setups["the other leaves"] = function()
	task.delay(4, function()
		Other():Kick()
	end)
end
Setups["the other walks"] = function()
	task.delay(4, function()
		local Body = Other().Character
		Body:FindFirstChildOfClass("Humanoid"):MoveTo(Body:FindFirstChild("HumanoidRootPart").Position + Vector3.new(0, 0, 16))
	end)
end
Setups["touch modes"] = function()
	local SetMode = Instance.new("RemoteEvent")
	SetMode.Name = "SetTouchMode"
	SetMode.OnServerEvent:Connect(function(Sender, Mode)
		Sender.DevTouchMovementMode = Enum.DevTouchMovementMode[Mode]
	end)
	SetMode.Parent = game:GetService("ReplicatedStorage")
end
Setups["teleports"] = function()
	local Service = game:GetService("TeleportService")
	local Said = {}
	local function Call(Name, PlaceId, Options)
		local Ok, Why = pcall(function()
			Service:TeleportAsync(PlaceId, { Player }, Options)
		end)
		table.insert(Said, Name .. " " .. (if Ok then "returned" else "error " .. tostring(Why)))
		workspace:SetAttribute("Teleports", table.concat(Said, ", "))
	end
	task.delay(4, function()
		task.spawn(Call, "first", game.PlaceId)
		Call("second", game.PlaceId)
		task.wait(6)
		local Options = Instance.new("TeleportOptions")
		Options.ServerInstanceId = "00000000-0000-0000-0000-000000000000"
		Call("no such server", game.PlaceId, Options)
		task.wait(6)
		Call("no such place", 1)
	end)
end
Setups["teleport"] = function()
	task.delay(4, function()
		pcall(function()
			game:GetService("TeleportService"):TeleportAsync(game.PlaceId, { Player })
		end)
	end)
end
Setups["coin"] = function()
	local Stats = Instance.new("Folder")
	Stats.Name = "leaderstats"
	local Coins = Instance.new("IntValue")
	Coins.Name = "Coins"
	Coins.Parent = Stats
	Stats.Parent = Player
	local Coin = Block("ProbeCoin", "Part", Vector3.new(3, 3, 1), Base + Look * 5 + Vector3.new(0, 2, 0))
	Coin.CanCollide = false
	local Taken = false
	Coin.Touched:Connect(function(Other)
		if not Taken and Other:IsDescendantOf(Character) then
			Taken = true
			Coins.Value += 1
			Coin:Destroy()
		end
	end)
end
Setups["vehicle seat"] = function()
	Block("ProbeSeat", "VehicleSeat", Vector3.new(2, 1, 2), Base + Look * 4 + Vector3.new(0, 0.5, 0))
end
-- (the character stands on the SpawnLocation, 1 stud above the floor)
Setups["ledge"] = function()
	Character:PivotTo(Character:GetPivot() + Vector3.new(0, 5.1, 0))
	Block("ProbeLedge", "Part", Vector3.new(8, 6, 8), Base + Vector3.new(0, 3, 0))
end
Setups["step"] = function()
	Block("ProbeStep", "Part", Vector3.new(8, 2, 20), Base + Look * 12 + Vector3.new(0, 1, 0))
end
