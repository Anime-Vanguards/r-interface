-- TeleportOptions as Roblox's API reference states it (create.roblox.com/docs/reference/engine/classes/TeleportOptions):
-- a case per documented rule, the reference's sentence as its quote. Nothing here teleports.

local function Options()
	return Instance.new("TeleportOptions") :: any
end

Case("TeleportOptions", "Only one of the following private server routing fields may be set at a time. Setting more than one causes an error", function()
	for _, Pair in { { "ReservedServerId", "ServerInstanceId" }, { "ServerInstanceId", "VipServerId" }, { "VipServerId", "ReservedServerId" } } do
		local A = Options()
		for _, Name in Pair do
			A[Name] = "8c9f0b0e-1111-4c1a-9a55-0123456789ab"
		end
		for _, Name in Pair do
			Eq(A[Name], "8c9f0b0e-1111-4c1a-9a55-0123456789ab", Name .. " of " .. table.concat(Pair, " then "))
		end
	end
end, { covers = { "TeleportOptions.ReservedServerId", "TeleportOptions.ServerInstanceId", "TeleportOptions.VipServerId" }, studio = "both fields are set and nothing errors, recording docs_input_play_1" })
Case("TeleportOptions.ForcePublicServer", "Like the routing fields below, this property is mutually exclusive", function()
	local Ok, Message = pcall(function()
		Options().ForcePublicServer = true
	end)
	Is(Ok, "ForcePublicServer alone: " .. tostring(Message))
	local A = Options()
	A.ReservedServerId = "8c9f0b0e-1111-4c1a-9a55-0123456789ab"
	A.ForcePublicServer = true
	Eq(A.ReservedServerId, "8c9f0b0e-1111-4c1a-9a55-0123456789ab", "ReservedServerId, then ForcePublicServer")
	Eq(A.ForcePublicServer, true, "ForcePublicServer after ReservedServerId")
	local B = Options()
	B.ForcePublicServer = true
	B.ReservedServerId = "8c9f0b0e-1111-4c1a-9a55-0123456789ab"
	Eq(B.ForcePublicServer, true, "ForcePublicServer, then ReservedServerId")
end, { studio = "it and ReservedServerId are both set, in either order, recording docs_input_play_1" })
Case("TeleportOptions:GetTeleportData", "This function returns the teleport data stored in the TeleportOptions instance by TeleportOptions:SetTeleportData()", function()
	local A = Options()
	A:SetTeleportData({ placeId = 1818, note = "x", list = { 1, 2, 3 } })
	local Got = A:GetTeleportData()
	Eq(type(Got), "table", "type")
	Eq(Got.placeId, 1818, "placeId")
	Eq(Got.note, "x", "note")
	Eq(#Got.list, 3, "list")
end, { covers = { "TeleportOptions:SetTeleportData" } })

-- TeleportService:PromptExperienceDetailsAsync on a desktop client: the prompt waits for the player, so the call does not come back
-- while it is shown (a Studio play test's client: no result within 300 s, two takes; recording parity/play_probe_115 of 2026-12-19)
Case("TeleportService:PromptExperienceDetailsAsync", "Prompts the specified Player with information of the specified experience. The prompt includes the experience name, creator name, maturity rating, etc. The prompt also includes a Join button which the player can use to be teleported to the target experience", function()
	local TeleportService = game:GetService("TeleportService") :: any
	local Done = false
	task.spawn(function()
		pcall(function()
			return TeleportService:PromptExperienceDetailsAsync(Players.LocalPlayer, 1)
		end)
		Done = true
	end)
	Frames(120)
	Is(not Done, "still waiting on the prompt two seconds later")
end, { known = "r-engine has no prompt: its stand-in answers a PromptExperienceDetailsResult at once, where a client waits for the player" })

-- A client that did not arrive by a teleport, as a playing Roblox Studio 0.747 client answered (r-engine's recording
-- tools/parity/expected/teleport_arriving.txt): GetArrivingTeleportGui gives one value, nil, at once, and its own SetTeleportGui, which
-- it takes, does not make one
Case("TeleportService:GetArrivingTeleportGui", "This function returns the customLoadingScreen the LocalPlayer arrived into the place with", function()
	local TeleportService = game:GetService("TeleportService") :: any
	local Started = os.clock()
	local Got = table.pack(TeleportService:GetArrivingTeleportGui())
	Eq(Got.n, 1, "how many values it gives")
	Eq(Got[1], nil, "what it gives a client that did not arrive by a teleport")
	local Gui = Instance.new("ScreenGui")
	Gui.Name = "Loading"
	local Set = table.pack(pcall(TeleportService.SetTeleportGui, TeleportService, Gui))
	Eq(Set[1], true, "whether a client's SetTeleportGui is taken")
	Eq(TeleportService:GetArrivingTeleportGui(), nil, "what it gives after the client's own SetTeleportGui")
	Is(os.clock() - Started < 0.5, "it does not yield")
end, { covers = { "TeleportService:SetTeleportGui" } })

