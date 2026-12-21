-- PlaySetup sends a ticket back to its sender. Only that player can claim it, once.
local Storage = game:GetService("ReplicatedStorage")
local Setup = Storage.PlaySetup
local Tickets = {}

Storage.Claim.OnServerInvoke = function(Player, Ticket)
	if Ticket and Tickets[Player] == Ticket then
		Tickets[Player] = nil
		return true, Ticket * 2
	end
	return false, 0
end

Setup.OnServerEvent:Connect(function(Player, Action, Number)
	if Action == "ticket" and type(Number) == "number" then
		Tickets[Player] = Number + 1
		Setup:FireClient(Player, Tickets[Player])
	elseif Action == "respawn" then
		Player:LoadCharacterAsync()
	end
end)

game:GetService("Players").PlayerRemoving:Connect(function(Player)
	Tickets[Player] = nil
end)
