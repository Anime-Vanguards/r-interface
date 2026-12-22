-- ClickDetectors and ProximityPrompts as Roblox's documentation states them (create.roblox.com/docs/reference/engine/classes/
-- ClickDetector, /ProximityPrompt and /ProximityPromptService, /enums/ProximityPromptExclusivity, /enums/ProximityPromptStyle and the guide
-- create.roblox.com/docs/ui/proximity-prompts): a case per documented rule, the page's sentence as its quote. The single events
-- are in world_input.luau; here are the rules between several of them.
local Players = game:GetService("Players")
local PromptService = game:GetService("ProximityPromptService")
local CAS = game:GetService("ContextActionService")
local Player = Players.LocalPlayer
local Camera = workspace.CurrentCamera

-- The local player's still character at `At` and a scriptable camera 20 studs in front of the origin, looking at it (the middle of
-- the window), while `Body(World, Model)` runs: what it makes goes in the folder `World`
local function Scene(At, Body)
	local Before, BeforeType, BeforeFrame = Player.Character, Camera.CameraType, Camera.CFrame
	local World = New("Folder", {}, workspace)
	local Model = New("Model", { Name = "Rig" }, World)
	New("Humanoid", { RequiresNeck = false }, Model)
	for _, Name in { "HumanoidRootPart", "Head", "Torso" } do
		New("Part", { Name = Name, Anchored = true, CanCollide = false, Size = Vector3.one, Position = At }, Model)
	end
	Model.PrimaryPart = Model.HumanoidRootPart
	Player.Character = Model
	Camera.CameraType = Enum.CameraType.Scriptable
	Camera.CFrame = CFrame.lookAt(Vector3.new(0, 6, 20), Vector3.new(0, 6, 0))
	local Ok, Message = pcall(Body, World, Model)
	Player.Character = Before
	World:Destroy()
	Camera.CameraType, Camera.CFrame = BeforeType, BeforeFrame
	Frames(2)
	Is(Ok, Message)
end

local function Block(Parent, X, Size)
	return New("Part", { Anchored = true, Size = Size or Vector3.new(4, 4, 1), Position = Vector3.new(X or 0, 6, 0) }, Parent)
end

local function Prompt(Parent, Props)
	local P = New("ProximityPrompt", { RequiresLineOfSight = false, MaxActivationDistance = 30 })
	for Name, Value in Props or {} do
		P[Name] = Value
	end
	P.Parent = Parent
	return P
end

-- Keeps which of the prompts `Named` are shown, by name
local function Shown(Named)
	local On = {}
	for Name, P in Named do
		P.PromptShown:Connect(function()
			On[Name] = true
		end)
		P.PromptHidden:Connect(function()
			On[Name] = nil
		end)
	end
	return function()
		local Names = {}
		for Name in On do
			table.insert(Names, Name)
		end
		table.sort(Names)
		return table.concat(Names, " ")
	end
end

local Aside = Vector3.new(8, 6, 6)

-- ClickDetector
Case("ClickDetector", "They work when parented to BasePart, Model, or Folder objects", function()
	for _, Class in { "Model", "Folder" } do
		Scene(Aside, function(World)
			local Holder = New(Class, {}, World)
			Block(Holder)
			local Seen = Log(New("ClickDetector", {}, Holder).MouseClick, {})
			Frames()
			Click(400, 300)
			Eq(#Seen, 1, "MouseClick in a " .. Class)
		end)
	end
end, { covers = { "ClickDetector.MouseClick" } })
Case("ClickDetector", "If multiple ClickDetectors may detect user input, only the deepest will fire events", function()
	Scene(Aside, function(World)
		local Holder = New("Model", {}, World)
		local Part = Block(Holder)
		local Seen = {}
		Log(New("ClickDetector", {}, Holder).MouseClick, Seen, "model")
		Log(New("ClickDetector", {}, Part).MouseClick, Seen, "part")
		Frames()
		Click(400, 300)
		Eq(table.concat(Seen, " "), "part")
	end)
end, { covers = { "ClickDetector.MouseClick" } })
Case("ClickDetector", "If two ClickDetectors are siblings, the first will take priority", function()
	Scene(Aside, function(World)
		local Part = Block(World)
		local Seen = {}
		Log(New("ClickDetector", {}, Part).MouseClick, Seen, "first")
		Log(New("ClickDetector", {}, Part).MouseClick, Seen, "second")
		Frames()
		Click(400, 300)
		Eq(table.concat(Seen, " "), "first")
	end)
end, { covers = { "ClickDetector.MouseClick" } })
Case("ClickDetector", "the action bound with ContextActionService will take priority over the click detector's events", function()
	Scene(Aside, function(World)
		local Seen = {}
		Log(New("ClickDetector", {}, Block(World)).MouseClick, Seen, "click")
		CAS:BindAction("Over", function()
			return Enum.ContextActionResult.Sink
		end, false, Enum.UserInputType.MouseButton1)
		Frames()
		Click(400, 300)
		CAS:UnbindAction("Over")
		Eq(#Seen, 0, "MouseClick while the action is bound")
		Click(400, 300)
		Eq(#Seen, 1, "MouseClick once it is unbound")
	end)
end, { covers = { "ClickDetector.MouseClick", "ContextActionService:BindAction" } })
Case("ClickDetector", "UserInputService.InputBegan will fire before ClickDetector events", function()
	Scene(Aside, function(World)
		local Seen = {}
		Log(New("ClickDetector", {}, Block(World)).MouseClick, Seen, "click")
		local Began = UserInputService.InputBegan:Connect(function(Input)
			if Input.UserInputType == Enum.UserInputType.MouseButton1 then
				table.insert(Seen, "began")
			end
		end)
		Frames()
		Click(400, 300)
		Began:Disconnect()
		Eq(table.concat(Seen, " "), "began click")
	end)
end, { covers = { "ClickDetector.MouseClick", "UserInputService.InputBegan" } })
Case("ClickDetector.RightMouseClick", "Note that the player's Character must be within the MaxActivationDistance of the detector", function()
	Scene(Aside, function(World)
		local Detector = New("ClickDetector", { MaxActivationDistance = 5 }, Block(World))
		local Seen = Log(Detector.RightMouseClick, {})
		Frames()
		Click(400, 300, 2)
		Eq(#Seen, 0, "out of range")
		Detector.MaxActivationDistance = 32
		Click(400, 300, 2)
		Eq(#Seen, 1, "in range")
		Eq(Seen[1][1], Player, "the player")
	end)
end, { covers = { "ClickDetector.MaxActivationDistance" } })

-- ProximityPrompt
Case("ProximityPrompt", "A ProximityPrompt object works when parented to a BasePart, Attachment, or Model (with PrimaryPart set) in the workspace", function()
	Scene(Aside, function(World)
		local Holder = New("Model", {}, World)
		local Body = Block(Holder, 0)
		local Always = { Exclusivity = Enum.ProximityPromptExclusivity.AlwaysShow }
		local On = Shown({
			Part = Prompt(Block(World, -3), Always),
			Attachment = Prompt(New("Attachment", {}, Block(World, 3)), Always),
			Model = Prompt(Holder, Always),
			Folder = Prompt(New("Folder", {}, World), Always),
		})
		Frames(5)
		Eq(On(), "Attachment Part", "a model with no PrimaryPart")
		Holder.PrimaryPart = Body
		Frames(5)
		Eq(On(), "Attachment Model Part", "with its PrimaryPart")
	end)
end, { covers = { "ProximityPrompt.PromptShown" } })
Case("ProximityPrompt.PromptHidden", "This event triggers when the prompt becomes hidden", function()
	Scene(Aside, function(World, Model)
		local P = Prompt(Block(World), { MaxActivationDistance = 12 })
		local Hidden = Log(P.PromptHidden, {})
		Frames(5)
		Eq(#Hidden, 0, "in range")
		Model:PivotTo(CFrame.new(60, 6, 0))
		Frames(5)
		Eq(#Hidden, 1, "once the character has left")
	end)
end, { covers = { "ProximityPrompt.MaxActivationDistance" } })
Case("ProximityPrompt.RequiresLineOfSight", "If true, this prompt will only be shown if there is a clear path from the camera to the object", function()
	Scene(Aside, function(World)
		local On = Shown({ P = Prompt(Block(World), { RequiresLineOfSight = true }) })
		local Screen = New("Part", { Anchored = true, Size = Vector3.new(6, 6, 1), Position = Vector3.new(0, 6, 10) }, World)
		Frames(5)
		Eq(On(), "", "a wall in between")
		Screen:Destroy()
		Frames(5)
		Eq(On(), "P", "a clear path: the prompt's own part does not obstruct it")
	end)
end, { covers = { "ProximityPrompt.PromptShown" } })
Case("ProximityPrompt.Exclusivity", "Only one proximity prompt is visible per input keycode. If multiple in-range proximity prompts use different keycodes, they are all visible", function()
	Scene(Aside, function(World)
		local Props = { Exclusivity = Enum.ProximityPromptExclusivity.OnePerButton }
		local Other = Prompt(Block(World, 5), Props)
		Other.KeyboardKeyCode = Enum.KeyCode.F
		local On = Shown({ Middle = Prompt(Block(World, 0), Props), Left = Prompt(Block(World, -5), Props), Other = Other })
		Frames(5)
		Eq(On(), "Middle Other", "the one the camera looks at, and the other key's")
	end)
end, { covers = { "Enum.ProximityPromptExclusivity.OnePerButton", "ProximityPrompt.KeyboardKeyCode" } })
Case("ProximityPrompt.Exclusivity", "If multiple proximity prompts are set to this exclusivity, only one prompt is visible at any given time, regardless of the character's proximity or the prompt's keycode. The camera's view direction determines which proximity prompt is visible", function()
	Scene(Aside, function(World)
		local Props = { Exclusivity = Enum.ProximityPromptExclusivity.OneGlobally }
		local Right = Prompt(Block(World, 5), Props)
		Right.KeyboardKeyCode = Enum.KeyCode.F
		local On = Shown({ Middle = Prompt(Block(World, 0), Props), Right = Right })
		Frames(5)
		Eq(On(), "Middle", "looking at the middle")
		Camera.CFrame = CFrame.lookAt(Vector3.new(0, 6, 20), Vector3.new(5, 6, 0))
		Frames(5)
		Eq(On(), "Right", "looking right")
	end)
end, { covers = { "Enum.ProximityPromptExclusivity.OneGlobally" } })
Case("ProximityPrompt.Exclusivity", "Be cautious when using this setup, as all visible prompts using the same keycode will trigger on a player's input of that keycode", function()
	Scene(Aside, function(World)
		local Props = { Exclusivity = Enum.ProximityPromptExclusivity.AlwaysShow }
		local A, B = Prompt(Block(World, 0), Props), Prompt(Block(World, 5), Props)
		local Seen = {}
		Log(A.Triggered, Seen, "A")
		Log(B.Triggered, Seen, "B")
		Frames(5)
		Press("E")
		Frames(2)
		table.sort(Seen)
		Eq(table.concat(Seen, " "), "A B")
	end)
end, { covers = { "Enum.ProximityPromptExclusivity.AlwaysShow", "ProximityPrompt.Triggered" } })
Case("ProximityPrompt.Triggered", "or after a specified amount of time holding the button, if HoldDuration is used", function()
	Scene(Aside, function(World)
		local P = Prompt(Block(World), { HoldDuration = 0.5 })
		local Seen = Log(P.Triggered, {})
		Frames(5)
		Send({ type = "key", key = "E", down = true })
		Frames(20)
		local Early = #Seen
		Frames(20)
		local Late = #Seen
		Send({ type = "key", key = "E", down = false })
		Frames(2)
		Eq(Early, 0, "after 0.33 s")
		Eq(Late, 1, "after 0.67 s")
		Eq(#Seen, 1, "after the release")
	end)
end, { covers = { "ProximityPrompt.HoldDuration" } })
Case("ProximityPrompt.TriggerEnded", "This event is triggered when the key/button is released, for longer events where the user is required to hold down the button", function()
	Scene(Aside, function(World)
		local P = Prompt(Block(World))
		local Seen = {}
		Log(P.Triggered, Seen, "triggered")
		Log(P.TriggerEnded, Seen, "ended")
		Frames(5)
		Send({ type = "key", key = "E", down = true })
		Frames(3)
		Eq(table.concat(Seen, " "), "triggered", "while held")
		Send({ type = "key", key = "E", down = false })
		Frames(3)
		Eq(table.concat(Seen, " "), "triggered ended", "once let go")
	end)
end, { covers = { "ProximityPrompt.Triggered" } })
Case("ProximityPrompt:InputHoldBegin", "It should be used by developers who wish to customize the prompt and trigger it from a prompt GUI button press", function()
	Scene(Aside, function(World)
		local P = Prompt(Block(World), { Style = Enum.ProximityPromptStyle.Custom })
		local Seen = {}
		Log(P.Triggered, Seen, "triggered")
		Log(P.TriggerEnded, Seen, "ended")
		Frames(5)
		P:InputHoldBegin()
		Frames(2)
		P:InputHoldEnd()
		Frames(2)
		Eq(table.concat(Seen, " "), "triggered ended")
	end)
end, { covers = { "ProximityPrompt:InputHoldEnd", "ProximityPrompt.Style", "Enum.ProximityPromptStyle.Custom" } })
Case("ProximityPrompt.IndicatorShown", "which occurs when the player's character is within MaxIndicatorDistance of the prompt but still farther away than MaxActivationDistance", function()
	Scene(Vector3.new(15, 6, 0), function(World, Model)
		local P = Prompt(Block(World), { MaxActivationDistance = 10 }) :: any
		local Seen = {}
		Log(P.IndicatorShown, Seen, "indicator")
		Log(P.IndicatorHidden, Seen, "hidden")
		Log(P.PromptShown, Seen, "prompt")
		Frames(5)
		Eq(#Seen, 0, "MaxIndicatorDistance 0 disables it")
		P.MaxIndicatorDistance = 20
		Frames(5)
		Eq(table.concat(Seen, " "), "indicator", "between the two distances")
		Model:PivotTo(CFrame.new(5, 6, 0))
		Frames(5)
		table.sort(Seen)
		Eq(table.concat(Seen, " "), "hidden indicator prompt", "once the prompt itself becomes active")
	end)
end, { covers = { "ProximityPrompt.IndicatorHidden", "ProximityPrompt.MaxIndicatorDistance" } })

-- ProximityPromptService
Case("ProximityPromptService.Enabled", "When false, no prompts will be shown", function()
	Scene(Aside, function(World)
		local On = Shown({ P = Prompt(Block(World)) })
		Frames(5)
		Eq(On(), "P", "enabled")
		PromptService.Enabled = false
		Frames(5)
		local Off = On()
		PromptService.Enabled = true
		Eq(Off, "", "disabled")
	end)
end, { covers = { "ProximityPrompt.PromptHidden" } })
Case("ProximityPromptService.MaxPromptsVisible", "This property indicates the maximum number of ProximityPrompts that will be shown to the player", function()
	Scene(Aside, function(World)
		local Named = {}
		for At = 1, 4 do
			Named["P" .. At] = Prompt(Block(World, At * 2 - 5), { Exclusivity = Enum.ProximityPromptExclusivity.AlwaysShow })
		end
		local On = Shown(Named)
		local Before = PromptService.MaxPromptsVisible
		PromptService.MaxPromptsVisible = 2
		Frames(5)
		local Two = #string.split(On(), " ")
		PromptService.MaxPromptsVisible = Before
		Eq(Two, 2, "prompts shown of 4")
	end)
end)
Case("ProximityPromptService.PromptTriggered", "This event triggers when the player completes interaction with a prompt", function()
	Scene(Aside, function(World)
		local P = Prompt(Block(World), { HoldDuration = 0.2 })
		local Seen, Connections = {}, {}
		for _, Name in { "PromptShown", "PromptButtonHoldBegan", "PromptTriggered", "PromptButtonHoldEnded", "PromptTriggerEnded", "PromptHidden" } do
			table.insert(Connections, (PromptService :: any)[Name]:Connect(function(Which, Second)
				table.insert(Seen, { Name = Name, Prompt = Which, Second = Second })
			end))
		end
		local Ok, Message = pcall(function()
			Frames(5)
			Send({ type = "key", key = "E", down = true })
			Frames(20)
			Send({ type = "key", key = "E", down = false })
			Frames(2)
			P.Enabled = false
			Frames(5)
			local Count = {}
			for _, Each in Seen do
				Count[Each.Name] = (Count[Each.Name] or 0) + 1
				Eq(Each.Prompt, P, Each.Name .. "'s prompt")
				if Each.Name ~= "PromptShown" and Each.Name ~= "PromptHidden" then
					Eq(Each.Second, Player, Each.Name .. "'s player")
				end
			end
			for _, Name in { "PromptShown", "PromptButtonHoldBegan", "PromptTriggered", "PromptButtonHoldEnded", "PromptTriggerEnded", "PromptHidden" } do
				Eq(Count[Name], 1, Name)
			end
		end)
		for _, Connection in Connections do
			Connection:Disconnect()
		end
		Is(Ok, Message)
	end)
end, { covers = { "ProximityPromptService.PromptShown", "ProximityPromptService.PromptHidden", "ProximityPromptService.PromptButtonHoldBegan", "ProximityPromptService.PromptButtonHoldEnded", "ProximityPromptService.PromptTriggerEnded" } })

-- ProximityPrompt's UI: r-interface draws Roblox's prompt UI on the client's screen (engine/prompts.rs), a panel centred on the
-- prompt's point on the screen, which a click presses where the prompt is clickable
local function Screen(Part)
	local At = Camera:WorldToViewportPoint(Part.Position)
	return math.floor(At.X + 0.5), math.floor(At.Y + 0.5)
end
Case("ProximityPrompt.Style", "When set to Custom, no default UI will be provided", function()
	for _, Style in { Enum.ProximityPromptStyle.Default, Enum.ProximityPromptStyle.Custom } do
		Scene(Aside, function(World)
			local Part = Block(World)
			local P = Prompt(Part, { Style = Style, ClickablePrompt = true })
			local Visible, Seen = Log(P.PromptShown, {}), Log(P.Triggered, {})
			Frames(10)
			Eq(#Visible, 1, Style.Name .. " prompt shown")
			local X, Y = Screen(Part)
			Click(X, Y)
			Frames(5)
			Eq(#Seen, if Style == Enum.ProximityPromptStyle.Default then 1 else 0, Style.Name .. " prompt clicked")
		end)
	end
end, { covers = { "Enum.ProximityPromptStyle.Default", "Enum.ProximityPromptStyle.Custom" } })

-- The default UI is outside the DataModel. HitAt sees the same button a click presses, with the two labels beside it.
Case("ProximityPrompt.AutoLocalize", "Whether the prompt's ActionText and ObjectText will be localized according to the ProximityPrompt.RootLocalizationTable", function()
	Scene(Aside, function(World)
		local Locale = Player.LocaleId
		local Source = if Locale == "fr-fr" then "de-de" else "fr-fr"
		local Outer = New("LocalizationTable", { SourceLocaleId = Source }, World)
		local Inner = New("LocalizationTable", { SourceLocaleId = Source }, Outer)
		Outer:SetEntries({ { Source = "Door", Values = { [Locale] = "Gate" } } })
		Inner:SetEntries({ { Source = "Open", Values = { [Locale] = "Unlock" } } })
		local Part = Block(World)
		local P = Prompt(Part, { ActionText = "Open", ObjectText = "Door", ClickablePrompt = true, RootLocalizationTable = Inner })
		local X, Y = Screen(Part)
		local function Check(Action, Object)
			Frames(15)
			Move(X, Y)
			for _, Hit in HitAt(X, Y) do
				if Hit:IsA("ImageButton") and Hit.Parent:FindFirstChild("ActionText") then
					Eq(Hit.Parent.ActionText.Text, Action, "action on the panel")
					Eq(Hit.Parent.ObjectText.Text, Object, "object on the panel")
					return
				end
			end
			error("no prompt button at the part")
		end
		P.AutoLocalize = false
		Check("Open", "Door")
		P.AutoLocalize = true
		Check("Unlock", "Gate")
		Inner:SetEntries({ { Source = "Open", Values = { [Locale] = "Enter" } } })
		Check("Enter", "Gate")
		P.RootLocalizationTable = Outer
		Check("Open", "Gate")
		P.AutoLocalize = false
		Check("Open", "Door")
		Eq(P.ActionText, "Open", "original action")
		Eq(P.ObjectText, "Door", "original object")
	end)
end, { covers = { "ProximityPrompt.RootLocalizationTable" } })

-- (a play test's client agrees: a click on the prompt triggered it with ClickablePrompt true and not with it false, the property
-- set before the prompt showed; RUI-FAST's play probe "ClickablePrompt set while the prompt is hidden", data/studio/play/probes.json)
Case("ProximityPrompt.ClickablePrompt", "When set to false, the prompt cannot be activated by click/tap except on mobile", function()
	local Count = {}
	for _, Clickable in { true, false } do
		Scene(Aside, function(World)
			local Part = Block(World)
			local P = Prompt(Part, { ClickablePrompt = Clickable })
			local Seen = Log(P.Triggered, {})
			Frames(10)
			local X, Y = Screen(Part)
			Click(X, Y)
			Frames(5)
			Count[Clickable] = #Seen
		end)
	end
	Eq(Count[true], 1, "Triggered by a click with ClickablePrompt true")
	Eq(Count[false], 0, "Triggered by a click with ClickablePrompt false")
end)
-- (which way: X to the right and Y up on the screen, as pictures of a play test's client taken with our own automation tool show;
-- engine/prompts.rs)
Case("ProximityPrompt.UIOffset", "This property indicates the pixel offset applied to the prompt's UI", function()
	for _, Row in { { Vector2.new(200, 0), 200, 0 }, { Vector2.new(0, 120), 0, -120 } } do
		Scene(Aside, function(World)
			local Part = Block(World)
			local P = Prompt(Part, { ClickablePrompt = true, UIOffset = Row[1] })
			local Seen = Log(P.Triggered, {})
			Frames(10)
			local X, Y = Screen(Part)
			Click(X, Y)
			Frames(5)
			local Where = #Seen
			Click(X + Row[2], Y + Row[3])
			Frames(5)
			Eq(Where, 0, "Triggered by a click on the point itself, UIOffset " .. tostring(Row[1]))
			Eq(#Seen, 1, "Triggered by a click moved by the offset, UIOffset " .. tostring(Row[1]))
		end)
	end
end, { covers = { "ProximityPrompt.ClickablePrompt" } })
