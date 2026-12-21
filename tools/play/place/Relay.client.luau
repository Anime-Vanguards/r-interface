local Me = game:GetService("Players").LocalPlayer
local Storage = game:GetService("ReplicatedStorage")
local Gui = Me:WaitForChild("PlayerGui")
local Hud = Gui:WaitForChild("PlayHud")
local List = Hud:WaitForChild("List")
local Claim = Storage:WaitForChild("Claim")

-- Only this listener waits for the server. Each step reads the replies so far.
Storage:WaitForChild("PlaySetup").OnClientEvent:Connect(function(Ticket)
	Me:SetAttribute("Tickets", (Me:GetAttribute("Tickets") or 0) + 1)
	Me:SetAttribute("Ticket", Ticket)
	local Accepted, Points = Claim:InvokeServer(Ticket)
	Me:SetAttribute("Claimed", tostring(Accepted) .. " " .. tostring(Points))
	local Again, Extra = Claim:InvokeServer(Ticket)
	Me:SetAttribute("Repeated", tostring(Again) .. " " .. tostring(Extra))
end)

local Context = Instance.new("InputContext")
Context.Name = "RoundControls"
Context.Enabled = true
local Action = Instance.new("InputAction")
Action.Name = "ScorePoint"
Action.Type = Enum.InputActionType.Bool
Action.Parent = Context
local Binding = Instance.new("InputBinding")
Binding.KeyCode = Enum.KeyCode.J
Binding.Parent = Action
Action.Pressed:Connect(function()
	for _, Screen in { Hud, Gui.PlayRound } do
		local Score = Screen.Score
		Score.Text = tostring(tonumber(Score.Text) + 1)
	end
end)
Action.Released:Connect(function()
	Me:SetAttribute("Releases", (Me:GetAttribute("Releases") or 0) + 1)
end)
Context.Parent = Hud

for _, Name in { "First", "Last" } do
	List:WaitForChild(Name).Activated:Connect(function()
		Me:SetAttribute(Name, (Me:GetAttribute(Name) or 0) + 1)
	end)
end
Gui:WaitForChild("PlayRound"):WaitForChild("Score")
Hud:WaitForChild("Score")
local Model = Me.Character or Me.CharacterAdded:Wait()
Model:SetAttribute("FirstLife", true)
Me:SetAttribute("PlayLogReady", true)
