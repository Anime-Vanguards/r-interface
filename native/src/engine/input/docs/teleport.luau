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
