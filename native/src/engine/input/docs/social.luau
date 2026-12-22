-- Friends, groups, names, avatars and teleports: what a server and its client ask of Roblox's web and what a player arrives with. The
-- web's own answers are the profile's in docs_pairs.rs: Ada (41), with a head of red, whose friends are Bo (42, online in this
-- experience) and Cy (43, offline), rank 9 "Mod" in group 7, who came by a teleport with the data { Wave = 9 }.
-- Bo has played the experience before; Cy's avatar wears a hat and a face accessory; outfit 500 has a head of green.
-- (create.roblox.com/docs/reference/engine/classes/Player, Players, TeleportService and TeleportAsyncResult)

local TeleportService = game:GetService("TeleportService")

-- The profile accepts Premium and one subscription. Get MarketplaceService before the player joins so the
-- client's initial copy of the game includes the service that carries the prompts.
-- The server must see the actual change after the prompt closes (create.roblox.com/docs/reference/engine/classes/Players).
Served("Players.PlayerMembershipChanged", "The server will only attempt to check and update the membership after the Premium modal has been closed", {
	Server = function()
		local Market = game:GetService("MarketplaceService")
		local Player = Joined()
		local Order = {}
		local Who, Membership
		Market.PromptPremiumPurchaseFinished:Connect(function()
			table.insert(Order, "closed")
		end)
		Players.PlayerMembershipChanged:Connect(function(Changed)
			table.insert(Order, "changed")
			Who, Membership = Changed, Changed.MembershipType
		end)
		Eq(Player.MembershipType, Enum.MembershipType.None, "before the prompt")
		Market:PromptPremiumPurchase(Player)
		task.wait()
		Eq(Player.MembershipType, Enum.MembershipType.None, "while the prompt is open")
		Eq(#Order, 0, "events while the prompt is open")
		Until(function()
			return Who
		end, "membership change")
		Eq(table.concat(Order, ", "), "closed, changed", "order on the server")
		Eq(Who, Player, "whose membership changed")
		Eq(Membership, Enum.MembershipType.Premium, "membership in the event handler")
	end,
})

Served("Players.UserSubscriptionStatusChanged", "The server only attempts to check and update the status after the Subscription Purchase modal has been closed. ... Only server scripts receive this event", {
	Server = function()
		local Market = game:GetService("MarketplaceService")
		local Player = Joined()
		local Closed, Changed = {}, {}
		Market.PromptSubscriptionPurchaseFinished:Connect(function(Who, Id, Accepted)
			table.insert(Closed, { Who, Id, Accepted })
		end)
		Players.UserSubscriptionStatusChanged:Connect(function(Who, Id)
			table.insert(Changed, { Who, Id, #Closed })
		end)
		Until(function()
			return Told("listening")
		end, "client listening")
		for Index, Id in { "EXP-900000002", "EXP-900000003" } do
			Market:PromptSubscriptionPurchase(Player, Id)
			Until(function()
				return Closed[Index]
			end, "subscription prompt closing")
			Eq(Closed[Index][1], Player, "prompt recipient")
			Eq(Closed[Index][2], Id, "prompt subscription")
			Eq(Closed[Index][3], Index == 1, "whether the player accepted")
			if Index == 1 then
				Until(function()
					return Changed[1]
				end, "status change")
			end
			task.wait()
			Eq(#Changed, 1, "only the accepted subscription changed")
		end
		Eq(Changed[1][1], Player, "whose subscription changed")
		Eq(Changed[1][2], "EXP-900000002", "which subscription changed")
		Eq(Changed[1][3], 1, "closed prompts at the status change")
		Tell("done", true)
	end,
	Client = function()
		local Heard = 0
		Players.UserSubscriptionStatusChanged:Connect(function()
			Heard += 1
		end)
		Tell("listening", true)
		Until(function()
			return Told("done")
		end, "both prompts closing")
		Eq(Heard, 0, "status changes on the client")
	end,
})

Served("Player:IsFriendsWithAsync", "whether a player is a friend of another user, given the UserId of that user", {
	Server = function()
		local Player = Joined()
		Eq(Player:IsFriendsWithAsync(42), true, "a friend")
		Eq(Player:IsFriendsWithAsync(99), false, "a stranger")
	end,
	Client = function()
		Eq(Players.LocalPlayer:IsFriendsWithAsync(43), true, "a friend, on the client")
	end,
})

Served("Player:GetFriendsInServerAsync", "The player the method is called on is not included", {
	Server = function()
		local Friends = Joined():GetFriendsInServerAsync()
		Eq(#Friends, 0, "friends in a server of one")
	end,
})

Served("Player:GetFriendsOnlineAsync", "This function returns a dictionary array of online friends", {
	Client = function()
		local Friends = Players.LocalPlayer:GetFriendsOnlineAsync()
		Eq(#Friends, 1, "online friends")
		Eq(Friends[1].VisitorId, 42, "VisitorId")
		Eq(Friends[1].UserName, "Bo", "UserName")
		Eq(Friends[1].DisplayName, "Bobo", "DisplayName")
	end,
})

Served("Player:GetFriendsInUniverseAsync", "This function returns a dictionary array of friends currently playing in the same universe", {
	Client = function()
		local Friends = Players.LocalPlayer:GetFriendsInUniverseAsync()
		Eq(#Friends, 1, "friends")
		Eq(Friends[1].PlaceId, 3, "PlaceId")
		Eq(Friends[1].GameId, "job", "GameId")
	end,
})

Served("Player:IsInGroupAsync", "whether a player is a member of a group, given the ID of that group", {
	Server = function()
		local Player = Joined()
		Eq(Player:IsInGroupAsync(7), true, "a member")
		Eq(Player:IsInGroupAsync(8), false, "no member")
	end,
})

Served("Player.HasVerifiedBadge", "This property indicates if the player has a Verified badge", {
	Server = function()
		Eq(Joined().HasVerifiedBadge, true, "on the server")
	end,
	Client = function()
		Eq(Players.LocalPlayer.HasVerifiedBadge, true, "on the client")
	end,
})

Served("Players:GetFriendsAsync", "returns a FriendPages object which contains information for all of the given user's friends", {
	Server = function()
		Joined()
		local Pages = Players:GetFriendsAsync(41)
		local Found = {}
		while true do
			for _, Item in Pages:GetCurrentPage() do
				Found[Item.Id] = Item
			end
			if Pages.IsFinished then
				break
			end
			Pages:AdvanceToNextPageAsync()
		end
		Eq(Found[42] and Found[42].Username, "Bo", "Username")
		Eq(Found[42] and Found[42].DisplayName, "Bobo", "DisplayName")
		Eq(Found[43] and Found[43].Username, "Cy", "the other's Username")
	end,
})

Served("Players:GetNameFromUserIdAsync", "what the username is of the account with the given UserId", {
	Server = function()
		Joined()
		Eq(Players:GetNameFromUserIdAsync(41), "Ada", "the player's")
		Eq(Players:GetNameFromUserIdAsync(43), "Cy", "a friend's")
	end,
})

Served("Players:GetUserIdFromNameAsync", "what the Player.UserId is of the account with the given Player name", {
	Server = function()
		Joined()
		Eq(Players:GetUserIdFromNameAsync("Ada"), 41, "the player's")
		Eq(Players:GetUserIdFromNameAsync("Cy"), 43, "a friend's")
	end,
})

Served("Players:GetHumanoidDescriptionFromUserIdAsync", "Returns a HumanoidDescription which specifies everything equipped for the avatar of the user", {
	Server = function()
		local Description = Players:GetHumanoidDescriptionFromUserIdAsync(41)
		Is(Description:IsA("HumanoidDescription"), "a HumanoidDescription")
		Eq(Description.HeadColor, Color3.new(1, 0, 0), "the head's colour")
		Near(Description.HeightScale, 1.05, "the height", 0.001)
	end,
})

Served("Players:CreateHumanoidModelFromUserIdAsync", "Returns a character Model set-up with everything equipped to match the avatar of the user", {
	Server = function()
		local Model = Players:CreateHumanoidModelFromUserIdAsync(41)
		local Humanoid = Model:FindFirstChildOfClass("Humanoid")
		Is(Humanoid, "its Humanoid")
		Eq(Model.Head.Color, Color3.new(1, 0, 0), "the head's colour")
		Near(Humanoid.BodyHeightScale.Value, 1.05, "the height", 0.001)
	end,
})

Served("Players:GetUserThumbnailAsync", "returns the content URL of an image of a player's avatar given their UserId", {
	Client = function()
		local Content, Ready = Players:GetUserThumbnailAsync(41, Enum.ThumbnailType.HeadShot, Enum.ThumbnailSize.Size100x100)
		Is(type(Content) == "string" and string.find(Content, "41", 1, true), "a URL of the user's")
		Is(string.find(Content, "100", 1, true), "of the size asked for")
		Eq(type(Ready), "boolean", "whether the image is ready")
	end,
})

Served("TeleportService:GetLocalPlayerTeleportData", "This function returns the teleport data the Players.LocalPlayer arrived with", {
	Client = function()
		local Data = TeleportService:GetLocalPlayerTeleportData()
		Eq(type(Data), "table", "the data")
		Eq(Data.Wave, 9, "its Wave")
	end,
})

Served("TeleportService.LocalPlayerArrivedFromTeleport", "This function fires when the Players.LocalPlayer enters the place following a teleport", {
	Client = function()
		local Times, Data = 0, nil
		TeleportService.LocalPlayerArrivedFromTeleport:Connect(function(_, Given)
			Times += 1
			Data = Given
		end)
		task.wait(0.5)
		Eq(Times, 1, "times fired")
		Eq(type(Data) == "table" and Data.Wave, 9, "the data's Wave")
	end,
})

Served("Player:GetJoinData", "Returns a dictionary containing information describing how the player joins the experience", {
	Server = function()
		local Data = Joined():GetJoinData()
		Eq(Data.SourcePlaceId, 11, "SourcePlaceId")
		Eq(Data.TeleportData.Wave, 9, "TeleportData")
	end,
})

local function Reserved(Id)
	local Options = Instance.new("TeleportOptions")
	Options.ReservedServerId = Id
	return Options
end

-- A teleport as a Studio play test's server refuses it (the recording docs_input_play_4), then ones the web lets through
local NO_EXPERIENCE = "Unable to look up the experience of the teleport destination."
Served("TeleportService.TeleportInitFailed", "when a request to teleport from a function such as TeleportService:TeleportAsync() fails and the player does not leave the current server", {
	Server = function()
		OnRequest(function()
			return NO_EXPERIENCE
		end)
		local Player = Joined()
		local Heard = {}
		TeleportService.TeleportInitFailed:Connect(function()
			table.insert(Heard, "TeleportInitFailed")
		end)
		Player.OnTeleport:Connect(function()
			table.insert(Heard, "OnTeleport")
		end)
		for _, Options in { false, Instance.new("TeleportOptions"), Reserved("00000000-0000-4000-8000-000000000001") } do
			local Ok, Message = pcall(TeleportService.TeleportAsync, TeleportService, 7, { Player }, Options or nil)
			Eq(Ok, false, "whether the call returns")
			Eq(Message, NO_EXPERIENCE, "the error")
			task.wait(1.5)
		end
		Eq(table.concat(Heard, " "), "", "the events")
		Eq(Player.Parent, Players, "the player stays")
	end,
}, {
	covers = { "Player.OnTeleport" },
	studio = "a TeleportAsync that fails with 'Unable to look up the experience of the teleport destination.' fires neither it nor OnTeleport, recording docs_input_play_4",
})

Served("TeleportAsyncResult.PrivateServerId", "TeleportOptions.ReservedServerId — The supplied reserved server ID", {
	Server = function()
		OnRequest(function() end)
		local Result = TeleportService:TeleportAsync(7, { Joined() }, Reserved("there"))
		Eq(Result.PrivateServerId, "there", "the id")
		Eq(Result.ReservedServerAccessCode, "", "no access code")
	end,
})

Served("TeleportAsyncResult.ReservedServerAccessCode", "This field is populated only when the teleport was initiated using a legacy TeleportOptions.ReservedServerAccessCode or TeleportOptions.ShouldReserveServer", {
	Server = function()
		OnRequest(function() end)
		local Player = Joined()
		local Options = Instance.new("TeleportOptions")
		Options.ReservedServerAccessCode = "code"
		local Result = TeleportService:TeleportAsync(7, { Player }, Options)
		Eq(Result.ReservedServerAccessCode, "code", "the code supplied")
		Is(Result.PrivateServerId ~= "", "its server's id")
		local Another = Instance.new("TeleportOptions")
		Another.ShouldReserveServer = true
		local New = TeleportService:TeleportAsync(7, { Player }, Another)
		Is(New.ReservedServerAccessCode ~= "", "a new server's code")
	end,
}, { covers = { "TeleportAsyncResult.PrivateServerId" } })

-- The stages of a teleport, on the server and on the player's client
Served("Player.OnTeleport", "Represents each stage of a player teleport as reported by the Player.OnTeleport event. RequestedFromServer: The server has requested that the client teleport. Started: The client has started attempting to teleport. InProgress: The teleport is currently in progress", {
	Server = function()
		OnRequest(function() end)
		local Player = Joined()
		Until(function()
			return Told("listening")
		end, "the client")
		local Heard = {}
		Player.OnTeleport:Connect(function(State, PlaceId)
			table.insert(Heard, State.Name .. " " .. PlaceId)
		end)
		TeleportService:TeleportAsync(7, { Player })
		Until(function()
			return #Heard >= 3
		end, "three states on the server (" .. table.concat(Heard, ", ") .. ")")
		Eq(table.concat(Heard, ", "), "RequestedFromServer 7, Started 7, InProgress 7", "the states on the server")
	end,
	Client = function()
		local Heard = {}
		Players.LocalPlayer.OnTeleport:Connect(function(State, PlaceId)
			table.insert(Heard, State.Name .. " " .. PlaceId)
		end)
		Tell("listening", true)
		Until(function()
			return #Heard >= 3
		end, "three states (" .. table.concat(Heard, ", ") .. ")")
		Eq(table.concat(Heard, ", "), "RequestedFromServer 7, Started 7, InProgress 7", "the states on the client")
	end,
}, { covers = { "Enum.TeleportState.RequestedFromServer", "Enum.TeleportState.Started", "Enum.TeleportState.InProgress" } })
Served("TeleportState.Failed", "The teleport failed. TeleportResult.Failure: The teleport failed for an unknown reason", {
	Server = function()
		OnRequest(function()
			return "something went wrong"
		end)
		local Player = Joined()
		Until(function()
			return Told("listening")
		end, "the client")
		local Results = {}
		TeleportService.TeleportInitFailed:Connect(function(Who, Result, Message, PlaceId)
			table.insert(Results, { Who, Result, Message, PlaceId })
		end)
		local Ok = pcall(TeleportService.TeleportAsync, TeleportService, 7, { Player }, Reserved("00000000-0000-4000-8000-000000000001"))
		Until(function()
			return #Results >= 1
		end, "TeleportInitFailed")
		Eq(Ok, false, "whether the call returns")
		Eq(#Results, 1, "TeleportInitFailed's times")
		Eq(Results[1][1], Player, "its player")
		Eq(Results[1][2], Enum.TeleportResult.Failure, "its result")
		Eq(Results[1][3], "something went wrong", "its message")
		Eq(Results[1][4], 7, "its place")
	end,
	Client = function()
		local State
		Players.LocalPlayer.OnTeleport:Connect(function(Now)
			State = Now
		end)
		Tell("listening", true)
		Until(function()
			return State
		end, "OnTeleport")
		Eq(State, Enum.TeleportState.Failed, "OnTeleport's state on the client")
	end,
}, { covers = { "Enum.TeleportResult.Failure", "TeleportService.TeleportInitFailed" } })

-- TextService:FilterStringAsync in a Studio play test: Roblox's filter is a web service a Studio session doesn't ask, so plain text
-- comes back as it was (recording parity/play_probe_106 of 2026-12-19 (a Studio play test's server and client, two takes alike))
Served("TextService:FilterStringAsync", "This method filters a string being received from a user and returns a TextFilterResult which can be used to distribute the correctly filtered text accordingly", {
	Server = function()
		local Player = Joined()
		local TextService = game:GetService("TextService")
		for _, Plain in { "hello world", "", "Hello, World! 123" } do
			local Result = TextService:FilterStringAsync(Plain, Player.UserId)
			Eq(typeof(Result), "Instance", "a result for " .. Plain)
			Eq(Result.ClassName, "TextFilterResult", "its class")
			Eq(Result:GetNonChatStringForBroadcastAsync(), Plain, "GetNonChatStringForBroadcastAsync")
			Eq(Result:GetNonChatStringForUserAsync(Player.UserId), Plain, "GetNonChatStringForUserAsync")
			Eq(Result:GetChatForUserAsync(Player.UserId), Plain, "GetChatForUserAsync")
		end
		local Chat = TextService:FilterStringAsync("hello world", Player.UserId, Enum.TextFilterContext.PublicChat)
		Eq(Chat:GetNonChatStringForBroadcastAsync(), "hello world", "with the PublicChat context")
	end,
	Client = function()
		local Ok, Err = pcall(function()
			return game:GetService("TextService"):FilterStringAsync("hello world", Players.LocalPlayer.UserId)
		end)
		Is(not Ok, "a client's call fails")
		Is(string.find(tostring(Err), "Must only be called from server scripts", 1, true) ~= nil, "with " .. tostring(Err))
	end,
}, { covers = { "TextFilterResult:GetNonChatStringForBroadcastAsync", "TextFilterResult:GetNonChatStringForUserAsync", "TextFilterResult:GetChatForUserAsync" } })

-- A message sent to a TextChannel, as the chat bar sends one: an unmodified Studio 0.751 play test's server and client each heard
-- Chatted once, with the text and no recipient, three sessions alike (recording
-- parity-loopback/player_chatted/2026-12-19-104933-b7788c, whose place has TextChatService.ChatVersion TextChatService)
local function HeardBy(Player)
	local Heard = {}
	Player.Chatted:Connect(function(...)
		table.insert(Heard, table.pack(...))
	end)
	return function(Whose)
		Until(function()
			return #Heard > 0
		end, `{Whose} Chatted`)
		task.wait(0.5)
		Eq(#Heard, 1, `times {Whose} Chatted fired`)
		Eq(Heard[1][1], "hello there", `{Whose} message`)
		Eq(Heard[1][2], nil, `{Whose} recipient`)
	end
end
Served("Player.Chatted", "This event fires when a Player types a message and presses Enter in Roblox's provided chat bar", {
	Server = function()
		Saved("TextChatService", "ChatVersion", "ChatVersion", "TextChatService")
		local Player = Joined()
		local Check = HeardBy(Player)
		local Channel = New("TextChannel", { Name = "ChattedChannel" }, game:GetService("TextChatService"))
		Channel:AddUserAsync(Player.UserId)
		Tell("channel", true)
		Check("the server's")
	end,
	Client = function()
		local Check = HeardBy(Players.LocalPlayer)
		Until(function()
			return Told("channel")
		end, "the server's channel")
		local Channel = game:GetService("TextChatService"):WaitForChild("ChattedChannel", 10) :: any
		Eq(Channel:SendAsync("hello there").Text, "hello there", "the sent message's text")
		Check("the client's")
	end,
})

-- (an unmodified Studio 0.751 play test's server raised "GetFriendsWhoPlayedAsync request failed", two sessions alike, recording
-- parity-server/api_calls_server/2026-12-19-104515-80d643: its web request failed. The case takes the web's answer as the docs give it)
Served("Player:GetFriendsWhoPlayedAsync", "Returns an array of user IDs of any friends who have previously played this game", {
	Server = function()
		local Played = Joined():GetFriendsWhoPlayedAsync()
		Eq(#Played, 1, "how many friends have played")
		Eq(Played[1], 42, "the friend who has")
	end,
	Client = function()
		local Played = Players.LocalPlayer:GetFriendsWhoPlayedAsync()
		Eq(#Played, 1, "how many friends have played, on the client")
		Eq(Played[1], 42, "the friend who has, on the client")
	end,
})

Served("Players:GetCharacterAppearanceInfoAsync", "This function returns information about a player's avatar on the Roblox website in the form of a dictionary", {
	Server = function()
		local Info = Players:GetCharacterAppearanceInfoAsync(43)
		Eq(Info.playerAvatarType, "R15", "playerAvatarType")
		Eq(type(Info.defaultPantsApplied), "boolean", "defaultPantsApplied's type")
		Eq(type(Info.defaultShirtApplied), "boolean", "defaultShirtApplied's type")
		Eq(type(Info.emotes), "table", "emotes' type")
		for _, Name in { "bodyType", "head", "height", "proportion", "depth", "width" } do
			Eq(type(Info.scales[Name]), "number", `scales.{Name}'s type`)
		end
		Near(Info.scales.height, 1.05, "scales.height", 0.001)
		-- ("each a number corresponding to a BrickColor ID number which can be used with BrickColor.new(id)")
		for _, Name in { "leftArm", "torso", "rightArm", "head", "leftLeg", "rightLeg" } do
			Eq(type(Info.bodyColors[`{Name}ColorId`]), "number", `bodyColors.{Name}ColorId's type`)
		end
		Eq(BrickColor.new(Info.bodyColors.headColorId).Color, Color3.new(1, 0, 0), "the head's colour by its BrickColor number")
		Eq(BrickColor.new(Info.bodyColors.torsoColorId).Color, Color3.new(0, 0, 1), "the torso's colour by its BrickColor number")
		Eq(#Info.assets, 2, "how many assets")
		local Found = {}
		for _, Asset in Info.assets do
			Found[Asset.id] = Asset
		end
		-- (the page's example: a "Hat" is 8 and a "Face Accessory" 42)
		for Id, Want in { [1031492] = { "Striped Hat", "Hat", 8 }, [13062491] = { "Vision", "Face Accessory", 42 } } do
			local Asset = Found[Id]
			Is(Asset, `asset {Id}`)
			Eq(Asset.name, Want[1], `asset {Id}'s name`)
			Eq(Asset.assetType.name, Want[2], `asset {Id}'s assetType.name`)
			Eq(Asset.assetType.id, Want[3], `asset {Id}'s assetType.id`)
		end
	end,
})

Served("Players:GetHumanoidDescriptionFromOutfitIdAsync", "Returns the HumanoidDescription for a specified outfitId, which will be set with the parts/colors/Animations etc of the outfit", {
	Server = function()
		local Description = Players:GetHumanoidDescriptionFromOutfitIdAsync(500)
		Is(Description:IsA("HumanoidDescription"), "a HumanoidDescription")
		Eq(Description.HeadColor, Color3.new(0, 1, 0), "the head's colour")
		Near(Description.WidthScale, 0.9, "the width", 0.001)
	end,
})

Served("Players:GetProfileConfigurationFromUserIdAsync", "The dictionary can include a BackgroundAssetId field ... and a FrameAssetId field ... Can only be called from the server", {
	Server = function()
		local Configuration = Players:GetProfileConfigurationFromUserIdAsync(41)
		Eq(type(Configuration), "table", "what a server's call gives")
		Eq(Configuration.BackgroundAssetId, 1818, "BackgroundAssetId")
		Eq(Configuration.FrameAssetId, nil, "a FrameAssetId the user has none of")
	end,
	Client = function()
		Is(not pcall(Players.GetProfileConfigurationFromUserIdAsync, Players, 41), "a client's call refused")
	end,
})
