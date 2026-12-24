-- The local player, Players, StarterPlayer, StarterGui and PlayerGui as Roblox's API reference states them
-- (create.roblox.com/docs/reference/engine/classes/Player, /Players, /StarterPlayer, /StarterGui, /PlayerGui): a case
-- per documented rule, the reference's sentence as its quote. Read-only means the reference tags the property ReadOnly
-- or says scripts cannot set it; a write to it errors.
local Players = game:GetService("Players")
local StarterPlayer = game:GetService("StarterPlayer")
local StarterGui = game:GetService("StarterGui")
local Player = Players.LocalPlayer

-- Writing `Value` to `Object[Name]` errors
local function Refuses(Object, Name, Value)
	return not pcall(function()
		(Object :: any)[Name] = Value
	end)
end

-- A case that the property is read-only, holding a value of `Kind` (a typeof name, or the Enum it belongs to)
local function ReadOnly(Page, Quote, Object, Name, Kind, Write, Options)
	local Opts = table.clone(Options or {})
	Opts.line = debug.info(2, "l")
	Case(Page, Quote, function()
		local Value = (Object :: any)[Name]
		if type(Kind) == "string" then
			Eq(typeof(Value), Kind, "type")
		else
			Eq(typeof(Value), "EnumItem", "type")
			Eq(Value.EnumType, Kind, "enum")
		end
		Is(Refuses(Object, Name, Write), "writing " .. Name .. " errors")
		Eq((Object :: any)[Name], Value, "after the write")
	end, Opts)
end

-- A model in the workspace holding a humanoid (no Neck joint: RequiresNeck off keeps it alive)
local function Rig()
	local Model = New("Model", { Name = "Rig" }, workspace)
	New("Humanoid", { RequiresNeck = false }, Model)
	for _, Name in { "Head", "Torso", "HumanoidRootPart" } do
		New("Part", { Name = Name, Anchored = true, Position = Vector3.new(0, 500, 0) }, Model)
	end
	return Model
end

-- Runs `Body(Model)` with a fresh rig as the local player's character, then puts the old character back
local function AsCharacter(Body)
	local Old = Player.Character
	local Model = Rig()
	Player.Character = Model
	Frames()
	local Ok, Err = pcall(Body, Model)
	Player.Character = Old
	Model:Destroy()
	Frames()
	if not Ok then
		error(Err, 0)
	end
end

-- Player
ReadOnly(
	"Player.AccountAge",
	"This property describes how long ago a player's account was registered in days. It is set using the SetAccountAge() method, which cannot be accessed by scripts",
	Player,
	"AccountAge",
	"number",
	12345
)
Case("Player.AccountAge", "It is set using the SetAccountAge() method, which cannot be accessed by scripts", function()
	Is(Player.AccountAge >= 0, "an age in days is not negative")
	Is(not pcall(function()
		(Player :: any):SetAccountAge(12345)
	end), "SetAccountAge from a script errors")
end)
Case("Player.AutoJumpEnabled", "When the player joins the experience, the StarterPlayer.AutoJumpEnabled value determines the initial state of this property", function()
	Eq(Player.AutoJumpEnabled, StarterPlayer.AutoJumpEnabled, "Player.AutoJumpEnabled")
end, { covers = { "StarterPlayer.AutoJumpEnabled" } })
Case("Player.Character", "This property contains a reference to a Model containing a Humanoid, body parts, scripts, and other objects required for simulating the player's avatar in-experience", function()
	AsCharacter(function(Model)
		Eq(Player.Character, Model, "Character after setting it")
		Eq(Players:GetPlayerFromCharacter(Model), Player, "GetPlayerFromCharacter")
	end)
end)
Case("Player:ClearCharacterAppearance", "This method removes all Accessory, Shirt, Pants, CharacterMesh, and BodyColors from the given player's Character", function()
	AsCharacter(function(Model)
		local Accessory = New("Accessory", {}, Model)
		New("Part", { Name = "Handle" }, Accessory)
		local Removed = { Accessory, New("Shirt", {}, Model), New("Pants", {}, Model), New("CharacterMesh", {}, Model), New("BodyColors", {}, Model) }
		local Face = New("Decal", { Name = "face" }, Model.Head)
		Player:ClearCharacterAppearance()
		Frames()
		local Left = {}
		for _, Each in Removed do
			if Each.Parent ~= nil then
				table.insert(Left, Each.ClassName)
			end
		end
		Eq(table.concat(Left, ", "), "", "left in the character")
		Eq(Face.Parent, Model.Head, "the face (it remains unchanged)")
		Eq(Model.Torso.Parent, Model, "a body part")
	end)
end)
Case("Player:ClearCharacterAppearance", "This method does nothing if the player does not have a Character", function()
	local Old = Player.Character
	Player.Character = nil
	local Ok = pcall(function()
		Player:ClearCharacterAppearance()
	end)
	Player.Character = Old
	Is(Ok, "ClearCharacterAppearance with no character does not error")
end)
ReadOnly(
	"Player.DeviceTrustLevel",
	"This read-only property holds the Enum.PlayerDeviceTrustLevel of the player's device",
	Player,
	"DeviceTrustLevel",
	(Enum :: any).PlayerDeviceTrustLevel,
	nil
)
Case("Player.FollowUserId", "This property contains the UserId of the user that a player followed into the experience, or 0 if the player did not follow anyone in", function()
	Eq(Player.FollowUserId, 0, "a player who followed no one in")
	Is(Refuses(Player, "FollowUserId", 1), "writing FollowUserId errors")
end)
Case("Player.GameplayPaused", "This property indicates if the player is currently in a pause state in a place with StreamingEnabled activated", function()
	Eq(workspace.StreamingEnabled, false, "this place streams nothing")
	Eq((Player :: any).GameplayPaused, false, "GameplayPaused without streaming")
end)
ReadOnly(
	"Player.HasRobloxSubscription",
	"This read-only property is true when the player has an active Roblox subscription (the flagship Roblox membership), and false otherwise. It is set by the server and cannot be changed by scripts",
	Player,
	"HasRobloxSubscription",
	"boolean",
	true
)
Case("Player.LocaleId", "It holds a string with the two letter code, for example en-us", function()
	local Id = (Player :: any).LocaleId
	Eq(typeof(Id), "string", "type")
	Is(string.match(Id, "^%a%a") ~= nil, "starts with a two letter code: " .. Id)
	Is(Refuses(Player, "LocaleId", "xx-xx"), "writing LocaleId errors")
end)
Case("Player.PartyId", "If the player is not in a party, this value is an empty string", function()
	Eq((Player :: any).PartyId, "", "PartyId outside a party")
	Is(Refuses(Player, "PartyId", "x"), "writing PartyId errors")
end)
Case("Player.Presence", "It changes to Enum.PlayerPresence.Connected once the player's device has finished loading the experience and nothing else is shown in front of it", function()
	Eq((Player :: any).Presence, (Enum :: any).PlayerPresence.Connected, "Presence of a loaded client")
	Is(Refuses(Player, "Presence", (Enum :: any).PlayerPresence.Loading), "writing Presence errors")
end)
Case("Player:AddReplicationFocus", "This method should only be called on the server. It has no effect when called from a LocalScript", function()
	local Part = New("Part", { Anchored = true }, workspace)
	local Before = Player.ReplicationFocus
	local Ok = pcall(function()
		Player:AddReplicationFocus(Part)
		Player:RemoveReplicationFocus(Part)
	end)
	local After = Player.ReplicationFocus
	Part:Destroy()
	Is(Ok, "AddReplicationFocus and RemoveReplicationFocus on the client do not error")
	Eq(After, Before, "ReplicationFocus")
end, { covers = { "Player:RemoveReplicationFocus", "Player.ReplicationFocus" } })
Case("Player.RespawnLocation", "If set, the player will respawn at the given SpawnLocation", function()
	local Spawn = New("SpawnLocation", { Anchored = true }, workspace)
	local Part = New("Part", { Anchored = true }, workspace)
	local Before = Player.RespawnLocation
	Player.RespawnLocation = Spawn
	local Set = Player.RespawnLocation
	local Refused = Refuses(Player, "RespawnLocation", Part)
	Player.RespawnLocation = Before
	Spawn:Destroy()
	Part:Destroy()
	Eq(Set, Spawn, "RespawnLocation after setting a SpawnLocation")
	Is(Refused, "a Part that is not a SpawnLocation is refused")
end)
Case("Player.User", "Engine APIs that accept user ID parameters also accept User values directly", function()
	local User = (Player :: any).User
	Is(User ~= nil, "the local player has a User")
	Eq(Players:GetPlayerByUserId(User), Player, "GetPlayerByUserId(Player.User)")
	Is(Refuses(Player, "User", nil), "writing User errors")
end)
Case("Player:GetJoinData", "Only present if the player teleports to the current place and a server calls the teleport function", function()
	local Data = Player:GetJoinData()
	Eq(typeof(Data), "table", "GetJoinData's result")
	Eq(Data.SourcePlaceId, nil, "SourcePlaceId of a player who did not teleport")
	Eq(Data.SourceGameId, nil, "SourceGameId of a player who did not teleport")
	Eq(Data.Members, nil, "Members of a player who did not teleport in a group")
end)
Case("Player:GetNetworkPing", "Returns the round-trip, isolated network latency of the player in seconds", function()
	local Ping = Player:GetNetworkPing()
	Eq(typeof(Ping), "number", "type")
	Is(Ping >= 0, "a latency is not negative")
end)
-- (the texts are a play test's client's, recorded with our own automation tool in a place without server authority or streaming:
-- RUI-KEYS's api_calls_client)
Case("Player:GetCameraState", "This method requires Server Authority to be enabled in the game", function()
	local Got, Message = pcall(function()
		return (Player :: any):GetCameraState()
	end)
	Is(not Got, "GetCameraState without Server Authority errors")
	Eq(Message, "GetCameraState requires Server Authority to be enabled", "its error")
end, { studio = "the error text is a play test client's, recording api_calls_client, made with our own automation tool" })
Case("Player:RequestStreamAroundAsync", "For experiences where instance streaming is enabled, requests that the server stream to the player regions (parts and terrain) around the specified X, Y, Z location in the 3D world", function()
	Eq(workspace.StreamingEnabled, false, "this place streams nothing")
	local Got, Message = pcall(function()
		return Player:RequestStreamAroundAsync(Vector3.zero)
	end)
	Is(not Got, "RequestStreamAroundAsync without streaming errors")
	Eq(Message, "Workspace.StreamingEnabled is false, cannot RequestStreamAroundAsync", "its error")
end, { studio = "the error text is a play test client's, recording api_calls_client, made with our own automation tool" })
Case("Player:IsVerified", "Note that the method can only be called on the backend server. Calling it client-side results in an error", function()
	Is(not pcall(function()
		Player:IsVerified()
	end), "IsVerified on the client errors")
end)
for _, Pair in {
	{ "CameraMaxZoomDistance", "CameraMinZoomDistance", "If this value is set to a lower value than CameraMinZoomDistance, it will be increased to CameraMinZoomDistance", 10, 5, 10 },
	{ "CameraMinZoomDistance", "CameraMaxZoomDistance", "If this value is set to a higher value than CameraMaxZoomDistance, it will be decreased to CameraMaxZoomDistance", 20, 30, 20 },
} do
	local Name, Other, Quote, OtherValue, Write, Want = table.unpack(Pair)
	for _, Object in { Player, StarterPlayer } do
		Case(Object.ClassName .. "." .. Name, Quote, function()
			local Before, BeforeOther = (Object :: any)[Name], (Object :: any)[Other]
			-- (set both apart first, so the other one is where the case puts it)
			;(Object :: any).CameraMinZoomDistance = 0.5
			;(Object :: any).CameraMaxZoomDistance = 400
			;(Object :: any)[Other] = OtherValue
			;(Object :: any)[Name] = Write
			local Got = (Object :: any)[Name]
			;(Object :: any).CameraMinZoomDistance = 0.5
			;(Object :: any).CameraMaxZoomDistance = 400
			;(Object :: any)[Other] = BeforeOther
			;(Object :: any)[Name] = Before
			Eq(Got, Want, Name .. " set to " .. Write .. " with " .. Other .. " " .. OtherValue)
		end, { line = debug.info(1, "l") })
	end
end

-- Players
Case("Players.BanningEnabled", "This property cannot be set through developer-facing Luau and must be set in Studio through the Players properties window", function()
	local Read, Message = pcall(function()
		return (Players :: any).BanningEnabled
	end)
	Is(not Read, "reading BanningEnabled errors")
	Eq(Message, "The current thread cannot read 'BanningEnabled' (lacking capability PluginOrOpenCloud)", "the read's error")
	Is(Refuses(Players, "BanningEnabled", true), "writing BanningEnabled errors")
end, { studio = "a client's script cannot read it either (lacking capability PluginOrOpenCloud), where the reference lists its read security as None, recording docs_input_play_6, made with our own automation tool" })
ReadOnly("Players.BubbleChat", "This property indicates whether or not bubble chat is enabled. It is set with the Players:SetChatStyle() method", Players, "BubbleChat", "boolean", true)
ReadOnly("Players.ClassicChat", "Indicates whether or not classic chat is enabled. This property is set by the Players:SetChatStyle() method", Players, "ClassicChat", "boolean", true)
Case("Players:SetChatStyle", "Since this item is protected, attempting to use it in a Script or LocalScript will cause an error", function()
	Is(not pcall(function()
		(Players :: any):SetChatStyle(Enum.ChatStyle.Bubble)
	end), "SetChatStyle errors")
end, { covers = { "Players.BubbleChat", "Players.ClassicChat" } })
Case("Players.MaxPlayers", "This property determines the maximum number of players that can be in a server. This property can only be set through a specific place's settings", function()
	Is(Players.MaxPlayers >= #Players:GetPlayers(), "MaxPlayers holds the players in this server: " .. Players.MaxPlayers)
	Is(Refuses(Players, "MaxPlayers", 3), "writing MaxPlayers errors")
end)
Case("Players.PreferredPlayers", "This number will be less than the maximum number of players (Players.MaxPlayers) supported by the experience", function()
	Is(Players.PreferredPlayers < Players.MaxPlayers, string.format("PreferredPlayers %d below MaxPlayers %d", Players.PreferredPlayers, Players.MaxPlayers))
	Is(Refuses(Players, "PreferredPlayers", 3), "writing PreferredPlayers errors")
end)

-- StarterPlayer
Case("StarterPlayer.AllowCustomAnimations", "As such, this value cannot be changed from within the game", function()
	local Value = (StarterPlayer :: any).AllowCustomAnimations
	Eq(typeof(Value), "boolean", "type")
	Is(Refuses(StarterPlayer, "AllowCustomAnimations", not Value), "writing AllowCustomAnimations errors")
end)

-- StarterGui
Case("StarterGui:SetCoreGuiEnabled", "This function sets whether the CoreGui element associated with the given Enum.CoreGuiType is enabled or disabled", function()
	local Before = StarterGui:GetCoreGuiEnabled(Enum.CoreGuiType.Backpack)
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Backpack, false)
	local Off = StarterGui:GetCoreGuiEnabled(Enum.CoreGuiType.Backpack)
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Backpack, true)
	local On = StarterGui:GetCoreGuiEnabled(Enum.CoreGuiType.Backpack)
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Backpack, Before)
	Eq(Off, false, "Backpack after disabling it")
	Eq(On, true, "Backpack after enabling it")
end, { covers = { "StarterGui:GetCoreGuiEnabled" } })
Case("StarterGui:SetCoreGuiEnabled", "This function sets whether the CoreGui element associated with the given Enum.CoreGuiType is enabled or disabled (each CoreGuiType)", function()
	for _, Name in { "PlayerList", "Health", "Backpack", "Chat", "EmotesMenu", "SelfView", "Captures", "AvatarSwitcher", "ExperienceShop" } do
		local Item = (Enum.CoreGuiType :: any)[Name]
		local Before = StarterGui:GetCoreGuiEnabled(Item)
		StarterGui:SetCoreGuiEnabled(Item, false)
		local Off = StarterGui:GetCoreGuiEnabled(Item)
		StarterGui:SetCoreGuiEnabled(Item, true)
		local On = StarterGui:GetCoreGuiEnabled(Item)
		StarterGui:SetCoreGuiEnabled(Item, Before)
		Eq(Off, false, Name .. " after disabling it")
		Eq(On, true, Name .. " after enabling it")
	end
end, {
	covers = {
		"Enum.CoreGuiType.PlayerList",
		"Enum.CoreGuiType.Health",
		"Enum.CoreGuiType.Backpack",
		"Enum.CoreGuiType.Chat",
		"Enum.CoreGuiType.EmotesMenu",
		"Enum.CoreGuiType.SelfView",
		"Enum.CoreGuiType.Captures",
		"Enum.CoreGuiType.AvatarSwitcher",
		"Enum.CoreGuiType.ExperienceShop",
	},
})
Case("Enum.CoreGuiType.All", "Refers to all available core UI", function()
	local Names = { "PlayerList", "Health", "Backpack", "Chat", "EmotesMenu" }
	local Off, On = {}, {}
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.All, false)
	for _, Name in Names do
		Off[Name] = StarterGui:GetCoreGuiEnabled((Enum.CoreGuiType :: any)[Name])
	end
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.All, true)
	for _, Name in Names do
		On[Name] = StarterGui:GetCoreGuiEnabled((Enum.CoreGuiType :: any)[Name])
	end
	for _, Name in Names do
		Eq(Off[Name], false, Name .. " after SetCoreGuiEnabled(All, false)")
		Eq(On[Name], true, Name .. " after SetCoreGuiEnabled(All, true)")
	end
end)
Case("StarterGui:GetCoreGuiEnabled", "This function returns whether the given Enum.CoreGuiType is enabled, or if it has been disabled using StarterGui:SetCoreGuiEnabled()", function()
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.PlayerList, false)
	local List = StarterGui:GetCoreGuiEnabled(Enum.CoreGuiType.PlayerList)
	local Health = StarterGui:GetCoreGuiEnabled(Enum.CoreGuiType.Health)
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.PlayerList, true)
	Eq(List, false, "PlayerList after disabling it")
	Eq(Health, true, "Health, which was not disabled")
end)
Case("StarterGui:GetCoreGuiEnabled", "Note that setting \"TopbarEnabled\" to false using SetCore() hides all CoreGuiTypes but does not affect the result of this function", function()
	local Ok = pcall(function()
		StarterGui:SetCore("TopbarEnabled", false)
	end)
	local Got = StarterGui:GetCoreGuiEnabled(Enum.CoreGuiType.Backpack)
	pcall(function()
		StarterGui:SetCore("TopbarEnabled", true)
	end)
	Is(Ok, "SetCore(\"TopbarEnabled\", false) works")
	Eq(Got, true, "Backpack with the top bar off")
end, { covers = { "StarterGui:SetCore" } })
Case("StarterGui:GetCore", "Many of these also register an equivalent SetCore() function (these are marked with an asterisk)", function()
	StarterGui:SetCore("BadgesNotificationsActive", false)
	local Off = StarterGui:GetCore("BadgesNotificationsActive")
	StarterGui:SetCore("BadgesNotificationsActive", true)
	local On = StarterGui:GetCore("BadgesNotificationsActive")
	Eq(Off, false, "BadgesNotificationsActive after SetCore false")
	Eq(On, true, "BadgesNotificationsActive after SetCore true")
end, { covers = { "StarterGui:SetCore" } })

-- PlayerGui
ReadOnly(
	"PlayerGui.CurrentScreenOrientation",
	"Unlike the writable PlayerGui.ScreenOrientation property, which requests a preferred orientation mode, PlayerGui.CurrentScreenOrientation is read-only",
	PlayerGui,
	"CurrentScreenOrientation",
	Enum.ScreenOrientation,
	Enum.ScreenOrientation.Portrait
)
Case("PlayerGui.ScreenOrientation", "Changing it requests that the device lock to, or follow, a particular orientation (for example Portrait or LandscapeSensor)", function()
	local Before = PlayerGui.ScreenOrientation
	PlayerGui.ScreenOrientation = Enum.ScreenOrientation.Portrait
	local Got = PlayerGui.ScreenOrientation
	PlayerGui.ScreenOrientation = Before
	Eq(Got, Enum.ScreenOrientation.Portrait, "ScreenOrientation after setting Portrait")
end)

-- Player.Idled: an input, then time without one
Case("Player.Idled", "This event fires approximately two minutes after the engine classifies the player as idle. Time is the number of seconds that have elapsed since that point. The event continues to fire every 30 seconds for as long as the player remains idle", function()
	local Seen = {}
	local Elapsed = 0
	Press("K")
	local Connection = Player.Idled:Connect(function(Time)
		table.insert(Seen, { At = Elapsed, Time = Time })
	end)
	for _ = 1, 155 * 4 do
		StepDisplay(1 / 4)
		Flush()
		Elapsed += 1 / 4
	end
	Connection:Disconnect()
	Eq(#Seen, 2, "Idled events in 155 s")
	Near(Seen[1].At, 120, "seconds without input at the first", 2)
	Near(Seen[2].At - Seen[1].At, 30, "seconds between the first and the second", 1)
	Near(Seen[1].Time, Seen[1].At, "the first's time", 1)
	Near(Seen[2].Time, Seen[2].At, "the second's time", 1)
end)
Case("Player.Idled", "Once the player becomes active again, Idled stops firing and the elapsed idle time resets", function()
	local Count = 0
	Press("K")
	local Connection = Player.Idled:Connect(function()
		Count += 1
	end)
	local function Wait(Seconds)
		for _ = 1, Seconds * 4 do
			StepDisplay(1 / 4)
			Flush()
		end
	end
	Wait(100)
	Press("K")
	Wait(100)
	local Active = Count
	Wait(25)
	Connection:Disconnect()
	Eq(Active, 0, "Idled events with a key pressed every 100 s")
	Eq(Count, 1, "Idled events once 125 s have passed since the last")
end)

-- What a client of Roblox Studio 0.751 our own automation tool ran read or got from these members, two sessions alike (recording
-- automation/client/api_calls_client/20261218T172942)
local StarterPlayer = game:GetService("StarterPlayer") :: any
Case("Player.FrustumStreaming", "Enabled means the player will always stream their camera view ... Default currently behaves the same as Disabled", function()
	local Me = Player :: any
	local Was = Me.FrustumStreaming
	Eq(Was, (Enum :: any).FrustumStreamingMode.Default, "FrustumStreaming at first")
	Me.FrustumStreaming = (Enum :: any).FrustumStreamingMode.Enabled
	Eq(Me.FrustumStreaming, (Enum :: any).FrustumStreamingMode.Enabled, "after a client script sets Enabled")
	Me.FrustumStreaming = Was
end)
Case("StarterPlayer.LuaCharacterController", "Accepts a value from Enum.CharacterControlMode: Default, Legacy, NoCharacterController, or LuaCharacterController", function()
	Eq(StarterPlayer.LuaCharacterController, (Enum :: any).CharacterControlMode.Default, "LuaCharacterController as a client reads it")
end)
Case("StarterPlayer.UserEmotesEnabled", "This property determines if user-owned emotes are loaded when loading avatars. Setting this property to false disables loading", function()
	Eq(StarterPlayer.UserEmotesEnabled, true, "UserEmotesEnabled as a client reads it")
end)
Case("StarterPlayer:SetLoadCharacterLayeredClothing", "Writes StarterPlayer.LoadCharacterLayeredClothing, which isn't scriptable yet", function()
	local Ok, Message = pcall(function()
		StarterPlayer:SetLoadCharacterLayeredClothing(true)
	end)
	Eq(Ok, false, "whether a client script may call it")
	Eq(Message, "The current thread cannot call 'SetLoadCharacterLayeredClothing' (lacking capability PluginOrOpenCloud)", "the error")
end)
Case("StarterGui.ShowDevelopmentGui", "Determines whether the contents of StarterGui is visible in Studio", function()
	Eq((game:GetService("StarterGui") :: any).ShowDevelopmentGui, true, "ShowDevelopmentGui as a client reads it")
end)

-- PlayerScripts' movement mode lists and the default loading screen: their effect is Roblox's own settings menu and loading screen;
-- a client's script sees what these calls return and how they refuse (recordings parity/play_probe_107 to play_probe_114 of 2026-12-19 (a Studio play test's client, two takes alike))
local Kinds = {
	{ "ComputerMovementMode", Enum.ComputerMovementMode.KeyboardMouse },
	{ "ComputerCameraMovementMode", Enum.ComputerCameraMovementMode.Classic },
	{ "TouchMovementMode", Enum.TouchMovementMode.Thumbstick },
	{ "TouchCameraMovementMode", Enum.TouchCameraMovementMode.Follow },
}
for _, Kind in Kinds do
	local Name, Item = Kind[1], Kind[2]
	Case("PlayerScripts:Register" .. Name, "Adds the mode to the set of Enum." .. Name .. " options a player can select in the in-experience settings menu", function()
		local PS = Players.LocalPlayer:WaitForChild("PlayerScripts") :: any
		Eq(select("#", PS["Register" .. Name](PS, Item)), 0, "it returns nothing")
		Eq(select("#", PS["Register" .. Name](PS, Item)), 0, "again")
		local Ok, Err = pcall(PS["Register" .. Name], PS, "x")
		Is(not Ok, "a string fails")
		Eq(tostring(Err), "Unable to cast string to " .. Name, "its error")
		local Read, Why = pcall(PS["GetRegistered" .. Name .. "s"], PS)
		Is(not Read, "a script can't read the list")
		Eq(tostring(Why), "The current thread cannot call 'GetRegistered" .. Name .. "s' (lacking capability RobloxScript)", "the reader's error")
	end, { line = debug.info(1, "l") })
	Case("PlayerScripts:Clear" .. Name .. "s", "Removes every Enum." .. Name .. " currently registered on this PlayerScripts instance", function()
		local PS = Players.LocalPlayer:WaitForChild("PlayerScripts") :: any
		Eq(select("#", PS["Clear" .. Name .. "s"](PS)), 0, "it returns nothing")
		Eq(select("#", PS["Clear" .. Name .. "s"](PS)), 0, "again")
	end, { line = debug.info(1, "l") })
end

Case("ReplicatedFirst:RemoveDefaultLoadingScreen", "Immediately removes the default Roblox loading screen", function()
	local RF = game:GetService("ReplicatedFirst") :: any
	Eq(select("#", RF:RemoveDefaultLoadingScreen()), 0, "it returns nothing")
	Eq(select("#", RF:RemoveDefaultLoadingScreen()), 0, "again")
	local Ok, Err = pcall(function()
		return RF:IsDefaultLoadingGuiRemoved()
	end)
	Is(not Ok, "a script can't ask whether it is gone")
	Eq(tostring(Err), "The current thread cannot call 'IsDefaultLoadingGuiRemoved' (lacking capability RobloxScript)", "its error")
end)

-- What a script sees of two calls whose effect is out of its sight (Roblox's backend's avatar cache, a prompt of the core GUI): each
-- returns nothing and raises nothing, on a Studio 0.751 client our own automation tool ran (recording
-- automation/client/api_calls_client/20261218T172942) and on its server (automation/server/api_calls_server/20261219T074015), and an
-- unmodified Studio play test's client and server the same (recording parity/observable_members/2026-12-19-104514-04c19f)
for Name, Quote in {
	ClearCachedAvatarAppearance = "This method clears the cached avatar appearance for the player",
	PromptAgeCheck = "This method requests that the player be shown the age verification prompt",
} do
	Case(`Player:{Name}`, Quote, function()
		local Got = table.pack(pcall((Player :: any)[Name], Player))
		Eq(Got[1], true, "whether a client's call is taken")
		Eq(Got.n - 1, 0, "how many values it returns")
	end)
end

-- Members whose effect a script can't see (a VR headset, the avatar's scaling): what it observes instead, as an unmodified Studio
-- 0.751 play test's client printed, two sessions alike (recording parity/observable_members/2026-12-19-104514-04c19f): the value, a
-- write's readback and how often Changed fired for it
local function Observed(Object, Name, Default, Written, Fires)
	local Target = Object :: any
	Eq(Target[Name], Default, `{Name} at first`)
	local Fired = 0
	local Connection = Object:GetPropertyChangedSignal(Name):Connect(function()
		Fired += 1
	end)
	Target[Name] = Written
	Frames(1)
	local Read = Target[Name]
	Connection:Disconnect()
	Target[Name] = Default
	Eq(Read, Written, `{Name} after a client script writes it`)
	Eq(Fired, Fires, `times Changed fired for the write`)
end
local VRService = game:GetService("VRService") :: any
Case("VRService.AutomaticScaling", "When set to VRScaling.World, Camera.HeadScale adjusts so that the scale of the world is seen from the avatar's perspective", function()
	Observed(VRService, "AutomaticScaling", Enum.VRScaling.World, Enum.VRScaling.Off, 1)
end)
Case("VRService.AvatarGestures", "When set to true, a VR player will be able to animate their hands and head using their controllers and headset", function()
	Observed(VRService, "AvatarGestures", false, true, 1)
end)
Case("VRService.GuiInputUserCFrame", "This property describes what Enum.UserCFrame is responsible for input in VR", function()
	Observed(VRService, "GuiInputUserCFrame", Enum.UserCFrame.Head, Enum.UserCFrame.LeftHand, 1)
end)
Case("VRService:RecenterUserHeadCFrame", "Recenters the CFrame to the current location of the headset being worn by the user", function()
	local Got = table.pack(pcall(VRService.RecenterUserHeadCFrame, VRService))
	Eq(Got[1], true, "whether a client's call is taken")
	Eq(Got.n - 1, 0, "how many values it returns")
end)
Case("Camera.HeadScale", "HeadScale is the scale of the user's perspective of the world when using VR", function()
	local Camera = workspace.CurrentCamera :: any
	Observed(Camera, "HeadScale", 1, 2, 1)
	Camera.HeadScale = -1
	Eq(Camera.HeadScale, -1, "a negative HeadScale as it reads back")
	Camera.HeadScale = 1
end)
Case("Camera.VRTiltAndRollEnabled", "This property toggles whether to apply tilt and roll from the CFrame property while the player is using a VR device", function()
	Observed(workspace.CurrentCamera, "VRTiltAndRollEnabled", false, true, 1)
end)
local function Rig()
	local Model = New("Model", {}, workspace)
	New("Part", { Name = "HumanoidRootPart", Anchored = true }, Model)
	return New("Humanoid", {}, Model) :: any, Model
end
Case("Humanoid.TargetPoint", "This property describes a 3D position in space where the Player controlling this Humanoid last clicked with a Tool equipped", function()
	local Humanoid, Model = Rig()
	-- (Studio's Changed did not fire for the write)
	Observed(Humanoid, "TargetPoint", Vector3.zero, Vector3.new(1, 2, 3), 0)
	Model:Destroy()
end)
Case("Humanoid.AutomaticScalingEnabled", "Changing the value of any of these causes the character's body parts and accessories to change size, but only if AutomaticScalingEnabled is true", function()
	local Humanoid, Model = Rig()
	Observed(Humanoid, "AutomaticScalingEnabled", true, false, 1)
	Model:Destroy()
end)
Case("Humanoid:ApplyAvatarRulesAsync", "This method raises an error if: avatarRules isn't a valid AvatarRules tree, or the table describing one is invalid", function()
	-- (a table that names no rules category, as the same play test's client raised for its character's Humanoid)
	local Humanoid, Model = Rig()
	local Ok, Message = pcall(Humanoid.ApplyAvatarRulesAsync, Humanoid, {})
	Eq(Ok, false, "whether a table naming no category is taken")
	Eq(tostring(Message), "Humanoid::ApplyAvatarRulesAsync(): avatarRules table expected a table with an 'AvatarRules' key naming at least one rules category", "the error")
	Model:Destroy()
end)

