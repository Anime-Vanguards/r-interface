-- TeleportOptions as Roblox's API reference states it (create.roblox.com/docs/reference/engine/classes/TeleportOptions):
-- a case per documented rule, the reference's sentence as its quote. Nothing here teleports.

local function Options()
	return Instance.new("TeleportOptions") :: any
end

Case("TeleportOptions", "Only one of the following private server routing fields may be set at a time. Setting more than one causes an error", function()
	-- (each field alone can be set, so an error below comes from setting two)
	for Name, Value in { ReservedServerId = "8c9f0b0e-1111-4c1a-9a55-0123456789ab", ServerInstanceId = "f0e1d2c3-2222-4b5a-8c6d-0123456789ab", VipServerId = "vip" } do
		local Ok, Message = pcall(function()
			Options()[Name] = Value
		end)
		Is(Ok, Name .. " alone: " .. tostring(Message))
	end
	local A = Options()
	A.ReservedServerId = "8c9f0b0e-1111-4c1a-9a55-0123456789ab"
	Is(not pcall(function()
		A.ServerInstanceId = "f0e1d2c3-2222-4b5a-8c6d-0123456789ab"
	end), "ServerInstanceId after ReservedServerId errors")
	local B = Options()
	B.ServerInstanceId = "f0e1d2c3-2222-4b5a-8c6d-0123456789ab"
	Is(not pcall(function()
		B.VipServerId = "vip"
	end), "VipServerId after ServerInstanceId errors")
end, { covers = { "TeleportOptions.ReservedServerId", "TeleportOptions.ServerInstanceId", "TeleportOptions.VipServerId" }, known = "r-interface lets ReservedServerId and ServerInstanceId both be set" })
Case("TeleportOptions.ForcePublicServer", "Like the routing fields below, this property is mutually exclusive", function()
	local Ok, Message = pcall(function()
		Options().ForcePublicServer = true
	end)
	Is(Ok, "ForcePublicServer alone: " .. tostring(Message))
	local A = Options()
	A.ReservedServerId = "8c9f0b0e-1111-4c1a-9a55-0123456789ab"
	Is(not pcall(function()
		A.ForcePublicServer = true
	end), "ForcePublicServer after ReservedServerId errors")
end, { known = "r-engine lets ForcePublicServer and ReservedServerId both be set, as a Studio 0.751.630 play test does (recording docs_input_play_1), where the reference says it is mutually exclusive" })
Case("TeleportOptions:GetTeleportData", "This function returns the teleport data stored in the TeleportOptions instance by TeleportOptions:SetTeleportData()", function()
	local A = Options()
	A:SetTeleportData({ placeId = 1818, note = "x", list = { 1, 2, 3 } })
	local Got = A:GetTeleportData()
	Eq(type(Got), "table", "type")
	Eq(Got.placeId, 1818, "placeId")
	Eq(Got.note, "x", "note")
	Eq(#Got.list, 3, "list")
end, { covers = { "TeleportOptions:SetTeleportData" } })
