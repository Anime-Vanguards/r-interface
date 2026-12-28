--!nocheck
-- r-interface play's request handler on the server (play/teleport.rs, the emulator's Context.OnRequest): the launcher's `--requests`
-- module answers first; then a teleport the playing player is in, to a place of the project, is let through and followed
-- (Teleported says whether it is). Any other TeleportAsync gets a Studio play test's answer (Studio, engine/cli.rs
-- studio_teleports), and any other request, ReserveServer's too, goes on as with no handler.
local Requests, Teleported, Studio = ...
local HttpService = game:GetService("HttpService")

return function(Request)
	if Requests then
		local Answer = Requests(Request)
		if Answer ~= nil then
			return Answer
		end
	end
	if Request.Service ~= "TeleportService" or Request.Method ~= "TeleportAsync" then
		return nil
	end
	local Ids = {}
	for _, Player in Request.Players do
		table.insert(Ids, Player.UserId)
	end
	-- (what the options say of the server it goes to, and the data the players carry, as JSON as a teleport carries it)
	local Options, Data, Code, Server = Request.Options, nil, "", ""
	if Options then
		local Given = Options:GetTeleportData()
		if Given ~= nil then
			Data = HttpService:JSONEncode(Given)
		end
		Code = Options.ReservedServerAccessCode
		Server = if Options.ShouldReserveServer then "new"
			elseif Options.ReservedServerId ~= "" then Options.ReservedServerId
			elseif Options.VipServerId ~= "" then Options.VipServerId
			else ""
	end
	if Teleported(Request.PlaceId, Ids, Code, Server, Data) then
		return nil
	end
	return Studio(Request)
end
