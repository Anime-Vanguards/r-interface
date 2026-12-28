-- Joining, spawning, respawning and leaving, as a server and its client see them: Player, Players and StarterPlayer
-- (create.roblox.com/docs/reference/engine/classes/Player, Players and StarterPlayer)

local StarterPlayer = game:GetService("StarterPlayer")

-- How often an event fires, and with what
local function Heard(Event)
	local List = {}
	Event:Connect(function(...)
		table.insert(List, table.pack(...))
	end)
	return List
end

Served("Players.PlayerAdded", "This event fires when a player enters the experience", {
	Server = function()
		local Added = Heard(Players.PlayerAdded)
		Eq(#Players:GetPlayers(), 0, "players before the join")
		task.wait(0.5)
		Eq(#Added, 1, "times fired")
		Eq(Added[1][1], Players:GetPlayers()[1], "the player")
		Eq(Added[1][1].Name, "Ada", "its name")
	end,
})

Served("Players.PlayerRemoving", "This event fires right before a Player leaves the experience, before ChildRemoved fires on Players", {
	Server = function()
		local Player = Joined()
		local Order = {}
		Players.PlayerRemoving:Connect(function(Leaving)
			table.insert(Order, if Leaving == Player then "PlayerRemoving" else "another")
		end)
		Players.ChildRemoved:Connect(function(Child)
			if Child == Player then
				table.insert(Order, "ChildRemoved")
			end
		end)
		Player:Kick()
		Until(function()
			return #Order >= 2
		end, "the leave")
		Eq(table.concat(Order, " "), "PlayerRemoving ChildRemoved", "the order")
	end,
})

Served("PlayerExitReason.CreatorKick", "Creator called Player:Kick()", {
	Server = function()
		local Player = Joined()
		local Removing = Heard(Players.PlayerRemoving)
		Player:Kick("Out")
		Until(function()
			return Removing[1]
		end, "the leave")
		Eq(Removing[1][1], Player, "the player")
		Eq(Removing[1][2], Enum.PlayerExitReason.CreatorKick, "the reason")
	end,
}, { covers = { "Players.PlayerRemoving", "Player:Kick" } })

Served("Player:Kick", "Calling this method on a Player with no arguments disconnects the user from the server", {
	Server = function()
		local Player = Joined()
		Player:Kick()
		Until(function()
			return Player.Parent == nil
		end, "the leave")
		Eq(#Players:GetPlayers(), 0, "players left")
	end,
})

Served("Player:Kick", "When using this method from a LocalScript, only the local user's client can be kicked", {
	Client = function()
		Players.LocalPlayer:Kick()
	end,
	Server = function()
		local Player = Joined()
		Until(function()
			return Player.Parent == nil
		end, "the leave")
	end,
})

Served("Player:LoadCharacterAsync", "This method creates a new character for the player, removing the old one", {
	Server = function()
		Place()
		local Player = Joined()
		local Old = Spawned(Player)
		Player:LoadCharacterAsync()
		local New = Spawned(Player)
		Is(New ~= Old, "a new character")
		Is(not Old:IsDescendantOf(workspace), "the old one gone")
		Is(New:FindFirstChildOfClass("Humanoid"), "its Humanoid")
	end,
})

Served("Player:LoadCharacterAsync", "It also clears the player's Backpack and PlayerGui", {
	Server = function()
		Place()
		local Player = Joined()
		Spawned(Player)
		New("Tool", { Name = "Kept" }, Player:WaitForChild("Backpack"))
		New("ScreenGui", { Name = "Shown", ResetOnSpawn = true }, Player:WaitForChild("PlayerGui"))
		New("ScreenGui", { Name = "Stays", ResetOnSpawn = false }, Player.PlayerGui)
		Player:LoadCharacterAsync()
		Spawned(Player)
		task.wait(0.2)
		Eq(Player.Backpack:FindFirstChild("Kept"), nil, "the tool")
		Eq(Player.PlayerGui:FindFirstChild("Shown"), nil, "the ScreenGui")
		Is(Player.PlayerGui:FindFirstChild("Stays"), "one with ResetOnSpawn off")
	end,
}, { covers = { "LayerCollector.ResetOnSpawn" } })

Served(
	"Player:LoadCharacterAsync",
	"1. Player.Character sets, automatically removing old character. 2. Player.CharacterAdded fires. 3. Object.Changed fires on the Player with a value of `Character`. 4. The character appearance initializes. 5. Player.CharacterAppearanceLoaded fires. 6. The character's Parent sets to the DataModel.",
	{
		Server = function()
			Place()
			local Player = Joined()
			Spawned(Player)
			task.wait(3)
			local Order = {}
			Player.CharacterRemoving:Connect(function()
				table.insert(Order, "CharacterRemoving")
			end)
			Player.CharacterAdded:Connect(function(Character)
				table.insert(Order, if Character.Parent then "CharacterAdded, parented" else "CharacterAdded, no parent")
			end)
			Player.Changed:Connect(function(Name)
				if Name == "Character" and Player.Character then
					table.insert(Order, "Changed")
				end
			end)
			Player.CharacterAppearanceLoaded:Connect(function()
				table.insert(Order, "CharacterAppearanceLoaded")
			end)
			Player:LoadCharacterAsync()
			task.wait(3)
			Eq(table.concat(Order, "; "), "CharacterRemoving; CharacterAdded, parented; Changed; CharacterAppearanceLoaded", "the order")
		end,
	},
	{
		covers = { "Player.CharacterAppearanceLoaded", "Player.CharacterAdded", "Player.CharacterRemoving" },
		studio = "the events come in this order, and CharacterAdded's handler finds the character parented already, recording docs_input_play_4",
	}
)

Served("Players.CharacterAutoLoads", "player characters will not spawn until the Player:LoadCharacterAsync() function is called for each Player", {
	Server = function()
		Players.CharacterAutoLoads = false
		Place()
		local Player = Joined()
		task.wait(4)
		Eq(Player.Character, nil, "the character")
		Player:LoadCharacterAsync()
		Spawned(Player)
	end,
}, { covers = { "Player:LoadCharacterAsync" } })

Served("Player.CharacterRemoving", "This event fires right before a player's Character is removed, such as when the player is respawning", {
	Server = function()
		Place()
		local Player = Joined()
		local Old = Spawned(Player)
		local Given
		Player.CharacterRemoving:Connect(function(Character)
			Given = Character
		end)
		Player:LoadCharacterAsync()
		Until(function()
			return Given
		end, "CharacterRemoving")
		Eq(Given, Old, "the character")
	end,
})

Served("Player.CharacterAppearanceLoaded", "This event fires when the full appearance of a Character has been inserted", {
	Server = function()
		Place()
		local Player = Joined()
		local Given, Dressed
		Player.CharacterAppearanceLoaded:Connect(function(Character)
			Given = Character
			local Colors = Character:FindFirstChildOfClass("BodyColors")
			Dressed = Colors and Colors.HeadColor3
		end)
		Until(function()
			return Given
		end, "CharacterAppearanceLoaded", 15)
		Eq(Given, Player.Character, "the character")
		-- (the avatar the web has: a red head)
		Eq(Dressed, Color3.new(1, 0, 0), "its head's colour")
	end,
})

Served("Player.CharacterAppearanceLoaded", "It only fires on the server", {
	Server = function()
		Place()
		local Player = Joined()
		local Times = Heard(Player.CharacterAppearanceLoaded)
		Until(function()
			return Times[1]
		end, "CharacterAppearanceLoaded", 15)
		task.wait(0.5)
		Tell("loaded", true)
	end,
	Client = function()
		local Times = Heard(Players.LocalPlayer.CharacterAppearanceLoaded)
		Until(function()
			return Told("loaded")
		end, "the server's", 20)
		Eq(#Times, 0, "times fired on the client")
	end,
})

Served("Player:HasAppearanceLoaded", "This method returns whether or not the appearance of the player's Character has loaded", {
	Server = function()
		Place()
		local Player = Joined()
		Eq(Player:HasAppearanceLoaded(), false, "before the character")
		Player.CharacterAppearanceLoaded:Wait()
		Eq(Player:HasAppearanceLoaded(), true, "once it has loaded")
		-- (true as LoadCharacterAsync returns and in each of its events' handlers: Studio 0.751.630, the recording docs_input_play_4)
		Player:LoadCharacterAsync()
		Eq(Player:HasAppearanceLoaded(), true, "as LoadCharacterAsync returns")
	end,
})

Served("Player.DisplayName", "will have their Humanoid.DisplayName property assigned to the Player.DisplayName property", {
	Server = function()
		Place()
		local Player = Joined()
		Eq(Player.DisplayName, "Ada L.", "the player's")
		local Humanoid = Spawned(Player):FindFirstChildOfClass("Humanoid")
		Eq(Humanoid.DisplayName, "Ada L.", "the engine's character's")
		Player:LoadCharacterAsync()
		Eq(Spawned(Player):FindFirstChildOfClass("Humanoid").DisplayName, "Ada L.", "LoadCharacterAsync's")
	end,
}, { covers = { "Humanoid.DisplayName" } })

Served("Player:LoadCharacterWithHumanoidDescriptionAsync", "This method spawns a player character with everything equipped in the passed in HumanoidDescription", {
	Server = function()
		Place()
		local Player = Joined()
		local Old = Spawned(Player)
		local Description = Instance.new("HumanoidDescription")
		Description.HeadColor = Color3.new(0, 1, 0)
		Description.LeftLegColor = Color3.new(0, 0, 1)
		Player:LoadCharacterWithHumanoidDescriptionAsync(Description)
		local Character = Spawned(Player)
		Is(Character ~= Old, "a new character")
		task.wait(0.5)
		Eq(Character.Head.Color, Color3.new(0, 1, 0), "the head")
		Eq(Character.LeftFoot.Color, Color3.new(0, 0, 1), "the left foot")
	end,
})

Served("StarterPlayer.ClassicDeath", "When disabled, characters spawn with Humanoid.BreakJointsOnDeath = `false`", {
	Server = function()
		Eq(StarterPlayer.ClassicDeath, true, "ClassicDeath at first")
		StarterPlayer.ClassicDeath = false
		Place()
		local Player = Joined()
		Eq(Spawned(Player):FindFirstChildOfClass("Humanoid").BreakJointsOnDeath, true, "disabled")
		StarterPlayer.ClassicDeath, StarterPlayer.CharacterBreakJointsOnDeath = true, false
		Player:LoadCharacterAsync()
		Eq(Spawned(Player):FindFirstChildOfClass("Humanoid").BreakJointsOnDeath, false, "enabled, with CharacterBreakJointsOnDeath false")
	end,
}, {
	covers = { "Humanoid.BreakJointsOnDeath", "StarterPlayer.CharacterBreakJointsOnDeath" },
	studio = "BreakJointsOnDeath is CharacterBreakJointsOnDeath's value with ClassicDeath on and off, recording docs_input_play_4",
})

Served("StarterPlayer.ClassicDeath", "When enabled, the character uses the classic death behavior (joints break apart and parts scatter)", {
	Server = function()
		StarterPlayer.ClassicDeath = true
		Place()
		local Player = Joined()
		local Character = Spawned(Player)
		local Humanoid = Character:FindFirstChildOfClass("Humanoid")
		task.wait(0.5)
		local Neck = Character.Head:FindFirstChild("Neck")
		Is(Neck and Neck:IsDescendantOf(workspace), "the neck while it lives")
		local Head, Foot = Character.Head, Character.LeftFoot
		local Apart = (Head.Position - Foot.Position).Magnitude
		Humanoid.Health = 0
		task.wait(1.5)
		Is(not Neck:IsDescendantOf(workspace) or not Neck.Active, "the neck broken")
		Is(math.abs((Head.Position - Foot.Position).Magnitude - Apart) > 0.5, "the parts scattered")
	end,
}, { covers = { "Humanoid.BreakJointsOnDeath" } })

Served("StarterPlayer.CharacterBreakJointsOnDeath", "This property determines the starting value of Humanoid.BreakJointsOnDeath for a player's Player.Character", {
	Server = function()
		Eq(StarterPlayer.CharacterBreakJointsOnDeath, true, "CharacterBreakJointsOnDeath at first")
		StarterPlayer.CharacterBreakJointsOnDeath = false
		Place()
		local Player = Joined()
		Eq(Spawned(Player):FindFirstChildOfClass("Humanoid").BreakJointsOnDeath, false, "with false")
		StarterPlayer.CharacterBreakJointsOnDeath = true
		Player:LoadCharacterAsync()
		Eq(Spawned(Player):FindFirstChildOfClass("Humanoid").BreakJointsOnDeath, true, "with true")
	end,
})

Served("Players:BanAsync", "`DisplayReason` can have a maximum length of 400 characters", {
	Server = function()
		local Config = { UserIds = { 41 }, Duration = 60, DisplayReason = string.rep("a", 401), PrivateReason = "" }
		local Ok, Message = pcall(Players.BanAsync, Players, Config)
		Eq(Ok, false, "whether 401 characters are taken")
		-- (the text: Studio 0.751.630, a play test's server, the recording docs_input_play_4)
		Eq(Message, "DisplayReason exceeded the maximum length of 400", "the error")
	end,
})

Served("Players:BanAsync", "under `PrivateReason` which can be up to 1000 characters", {
	Server = function()
		local Config = { UserIds = { 41 }, Duration = 60, DisplayReason = "", PrivateReason = string.rep("a", 1001) }
		local Ok, Message = pcall(Players.BanAsync, Players, Config)
		Eq(Ok, false, "whether 1001 characters are taken")
		-- (the text: the same recording)
		Eq(Message, "PrivateReason exceeded the maximum length of 1000", "the error")
	end,
})

Served("Players:BanAsync", "this method may only be called on the backend experience server (client-side calls will result in an error)", {
	Client = function()
		local Config = { UserIds = { 41 }, Duration = 60, DisplayReason = "", PrivateReason = "" }
		Is(not pcall(Players.BanAsync, Players, Config), "a client's call refused")
	end,
})

Served("Players:UnbanAsync", "Client side calls will result in an error", {
	Client = function()
		Is(not pcall(Players.UnbanAsync, Players, { UserIds = { 41 } }), "a client's call refused")
	end,
})

Served("Players:GetBanHistoryAsync", "This function call will only succeed on production servers and not on client devices or in Studio", {
	Client = function()
		Is(not pcall(Players.GetBanHistoryAsync, Players, 41), "a client's call refused")
	end,
	Server = function()
		-- (a Studio play test's server: the recording docs_input_play_4)
		local Ok, Message = pcall(Players.GetBanHistoryAsync, Players, 41)
		Eq(Ok, false, "whether a Studio server's call succeeds")
		Eq(Message, "HTTP 403 (Forbidden)", "the error")
	end,
})

Served("StarterPlayer:GetLoadCharacterLayeredClothing", "Reads StarterPlayer.LoadCharacterLayeredClothing, which isn't scriptable yet. ... Errors if it isn't enabled yet", {
	Server = function()
		local Ok, Message = pcall(StarterPlayer.GetLoadCharacterLayeredClothing, StarterPlayer)
		Eq(Ok, false, "whether a game script's call succeeds")
		-- (the text: Studio 0.751.630, a play test's server, the recording docs_input_play_4)
		Eq(Message, "The current thread cannot call 'GetLoadCharacterLayeredClothing' (lacking capability PluginOrOpenCloud)", "the error")
	end,
})

-- LoadCharacterWithAvatarRulesAsync given a table that names no rules category: what a Studio 0.751 server our own automation tool ran
-- raised, two sessions alike (recording automation/server/api_calls_server/20261219T074015)
Served("Player:LoadCharacterWithAvatarRulesAsync", "The method raises an error if avatarRules is nil or isn't a valid tree", {
	Server = function()
		local Player = Joined()
		local Ok, Message = pcall(function()
			return Player:LoadCharacterWithAvatarRulesAsync({})
		end)
		Eq(Ok, false, "whether a table naming no category is taken")
		Eq(Message, "Player::LoadCharacterWithAvatarRulesAsync(): avatarRules table expected a table with an 'AvatarRules' key naming at least one rules category", "the error")
	end,
})

-- The place's default AudioListener (each quote is Enum.ListenerLocation's, which the property's page points to). A Studio 0.751 client
-- our own automation tool ran with Roblox's core scripts made the same, at the spawn and after a respawn, two sessions of each place
-- alike (recordings automation/client/default_listener_core, Camera/20261220T063755, Character/20261220T064022, None/20261220T064054)
local SoundService = game:GetService("SoundService")

-- What a client has of its place's default listener: every AudioListener, AudioDeviceOutput and Wire in the Workspace and SoundService
local function AudioObjects()
	local Found = {}
	for _, Root in { workspace :: Instance, SoundService } do
		for _, Object in Root:GetDescendants() do
			if Object:IsA("AudioListener") or Object:IsA("AudioDeviceOutput") or Object:IsA("Wire") then
				Is(not Found[Object.ClassName], `one {Object.ClassName}`)
				Found[Object.ClassName] = Object
			end
		end
	end
	return Found
end

-- The listener under `Parent`, wired to an AudioDeviceOutput in SoundService
local function Wired(Parent, When)
	local Found = AudioObjects()
	local Listener, Output, Wire = Found.AudioListener, Found.AudioDeviceOutput, Found.Wire
	Is(Listener and Output and Wire, `the three objects {When}`)
	Eq(Listener.Parent, Parent, `the AudioListener's parent {When}`)
	Eq(Listener.AudioInteractionGroup, "", `the AudioListener's group {When}`)
	Eq(Output.Parent, SoundService, `the AudioDeviceOutput's parent {When}`)
	Eq(Output.Player, nil, `the AudioDeviceOutput's Player {When}`)
	Eq(Wire.Parent, Listener, `the Wire's parent {When}`)
	Eq(Wire.SourceInstance, Listener, `the Wire's source {When}`)
	Eq(Wire.TargetInstance, Output, `the Wire's target {When}`)
end

-- A server whose place saves `Location` (none: it does not save the property): its player spawns, and again once the client has looked
local function Listening(Location)
	return function()
		if Location then
			Saved("SoundService", "DefaultListenerLocation", "ListenerLocation", Location)
		end
		Place()
		local Player = Joined()
		Spawned(Player)
		Until(function()
			return Told("looked")
		end, "the client's look")
		Player:LoadCharacter()
	end
end

-- The client's two looks, half a second after each spawn
local function Looks(Look)
	return function()
		local Player = Players.LocalPlayer
		local First = Spawned(Player)
		task.wait(0.5)
		Look(First, "at the spawn")
		Tell("looked", true)
		local Second = Until(function()
			local Character = Player.Character
			return Character ~= First and Character and Character:IsDescendantOf(workspace) and Character
		end, "the respawn", 15)
		task.wait(0.5)
		Look(Second, "after a respawn")
	end
end

Served("SoundService.DefaultListenerLocation", "Camera: An AudioListener will be created and parented to Workspace.CurrentCamera. An AudioDeviceOutput will be created and parented to SoundService. A Wire will be created and parented to the previously-created AudioListener", {
	Server = Listening("Camera"),
	Client = Looks(function(_, When)
		Wired(workspace.CurrentCamera, When)
	end),
})

Served("SoundService.DefaultListenerLocation", "Character: An Attachment will be created and parented to the PrimaryPart of the local player's Character model. An AudioListener will be created and parented to the Attachment. ... The previously-created Attachment will be updated once per frame to face the same direction as Workspace.CurrentCamera", {
	Server = Listening("Character"),
	Client = Looks(function(Character, When)
		local Listener = Character.PrimaryPart:FindFirstChildWhichIsA("AudioListener", true)
		Is(Listener and Listener.Parent:IsA("Attachment"), `an AudioListener in an Attachment {When}`)
		local Attachment = Listener.Parent
		Eq(Attachment.Parent, Character.PrimaryPart, `the Attachment's parent {When}`)
		Wired(Attachment, When)
		local Camera = workspace.CurrentCamera
		Camera.CameraType = Enum.CameraType.Scriptable
		for _, Turn in { 0.4, 2.1 } do
			Camera.CFrame = CFrame.new(20, 30, 40) * CFrame.Angles(-0.3, Turn, 0)
			task.wait(0.1)
			Near(Attachment.WorldCFrame.LookVector, Camera.CFrame.LookVector, `where the Attachment faces {When}`, 0.001)
		end
	end),
})

Served("SoundService.DefaultListenerLocation", "None: No AudioListener will be created by default, but they can be created separately by scripts", {
	Server = Listening("None"),
	Client = Looks(function(_, When)
		Is(next(AudioObjects()) == nil, `no audio object {When}`)
		local Own = New("AudioListener", {}, workspace.CurrentCamera)
		Eq(AudioObjects().AudioListener, Own, `a script's own {When}`)
		Own:Destroy()
	end),
})

-- (a place that does not save the property and has no voice chat: recording automation/client/default_listener_core,
-- Default/20261220T092023, two sessions alike)
Served("SoundService.DefaultListenerLocation", "Default: Behavior depends on the value of VoiceChatService.EnableDefaultVoice and VoiceChatService.UseAudioApi", {
	Server = Listening(nil),
	Client = Looks(function(_, When)
		Is(next(AudioObjects()) == nil, `no audio object {When}`)
	end),
})
