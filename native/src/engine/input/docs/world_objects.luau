-- Proximity prompts, click detectors, tools and 3D drag detectors as Roblox's documentation states them
-- (create.roblox.com/docs/reference/engine/classes/ProximityPrompt, /ProximityPromptService, /ClickDetector, /Tool,
-- /BackpackItem, /ContextActionService, /Object, /DragDetector, and the guides /ui/proximity-prompts, /ui/3D-drag-detectors,
-- /players/tools): a case per documented rule, the documentation's sentence as its quote. world_input.luau has the first cases
-- of these classes. The world scenes give the local player a still character and point a scriptable camera at the object.
local Players = game:GetService("Players")
local ProximityPromptService = game:GetService("ProximityPromptService")
local ContextActionService = game:GetService("ContextActionService")
local Player = Players.LocalPlayer
local Camera = workspace.CurrentCamera

-- A still R6 character for the local player standing at `At`; returns it and a function that puts things back
local function Character(At)
	local Before, BeforeType, BeforeFrame = Player.Character, Camera.CameraType, Camera.CFrame
	local Model = New("Model", { Name = "Rig" }, workspace)
	-- (no Neck joint: RequiresNeck off keeps the humanoid alive)
	New("Humanoid", { RequiresNeck = false }, Model)
	for _, Name in { "HumanoidRootPart", "Head", "Torso", "Left Arm", "Right Arm", "Left Leg", "Right Leg" } do
		New("Part", { Name = Name, Anchored = true, CanCollide = false, Size = Vector3.new(1, 1, 1), Position = At }, Model)
	end
	-- (an R6 character's arm hangs on this joint, and a tool with a handle is held in that arm)
	New("Motor6D", { Name = "Right Shoulder", Part0 = Model.Torso, Part1 = Model["Right Arm"] }, Model.Torso)
	Model.PrimaryPart = Model.HumanoidRootPart
	Player.Character = Model
	Camera.CameraType = Enum.CameraType.Scriptable
	return Model, function()
		Player.Character = Before
		Model:Destroy()
		Camera.CameraType = BeforeType
		Camera.CFrame = BeforeFrame
	end
end

-- A wall at the origin, the camera 20 studs in front of it looking at its centre (the middle of the window)
local function Wall(Parent)
	local Part = New("Part", { Name = "Wall", Anchored = true, Size = Vector3.new(12, 12, 1), Position = Vector3.new(0, 6, 0) }, Parent or workspace)
	Camera.CFrame = CFrame.lookAt(Vector3.new(0, 6, 20), Vector3.new(0, 6, 0))
	Frames()
	return Part
end

local function Tool(Props)
	local T = New("Tool", Props or {})
	New("Part", { Name = "Handle", Size = Vector3.new(1, 1, 1), CanCollide = false }, T)
	return T
end

local function V3(Got, Want, What, Slack)
	if not ((Got - Want).Magnitude <= (Slack or 1e-4)) then
		error(string.format("%s: got %s, want %s", What or "value", tostring(Got), tostring(Want)), 2)
	end
end

-- A case that `Get()` returns `Want` (number properties are 32-bit floats, so numbers compare to 1e-6 of their size)
local function Default(Page, Quote, Get, Want, Options)
	local Opts = table.clone(Options or {})
	Opts.line = debug.info(2, "l")
	Case(Page, Quote, function()
		local Got = Get()
		if type(Got) == "number" and type(Want) == "number" then
			Near(Got, Want, Page, 1e-6 * math.max(1, math.abs(Want)))
		else
			Eq(Got, Want, Page)
		end
	end, Opts)
end

-- A prompt scene: the character 6 studs in front of the wall (inside the default MaxActivationDistance), the prompt's
-- events and ProximityPromptService's logged in one list as "<event>" or "service <event>"
local function PromptScene(Props, Parent)
	local Model, Restore = Character(Vector3.new(0, 3, 6))
	local Part = Wall()
	local Prompt = New("ProximityPrompt", Props or {}, Parent and Parent(Part) or Part)
	local Seen = {}
	for _, Name in { "PromptShown", "PromptHidden", "Triggered", "TriggerEnded", "PromptButtonHoldBegan", "PromptButtonHoldEnded", "IndicatorShown", "IndicatorHidden" } do
		Log((Prompt :: any)[Name], Seen, Name)
	end
	local Service = {}
	for _, Name in { "PromptShown", "PromptHidden", "PromptTriggered", "PromptTriggerEnded", "PromptButtonHoldBegan", "PromptButtonHoldEnded", "IndicatorShown", "IndicatorHidden" } do
		table.insert(Service, (ProximityPromptService :: any)[Name]:Connect(function(...)
			table.insert(Seen, "service " .. Name)
			table.insert(Seen, table.pack(...))
		end))
	end
	return Prompt, Seen, function()
		for _, C in Service do
			C:Disconnect()
		end
		Part:Destroy()
		Restore()
	end, Model, Part
end

-- How many times `Name` is in the list
local function Count(Seen, Name)
	local N = 0
	for _, S in Seen do
		if S == Name then
			N += 1
		end
	end
	return N
end

-- The argument tuple logged right after the service event `Name`
local function Args(Seen, Name)
	for I, S in Seen do
		if S == Name then
			return Seen[I + 1]
		end
	end
	return nil
end

local function Names(Seen)
	local Out = {}
	for _, S in Seen do
		if type(S) == "string" and not S:find("^service ") then
			table.insert(Out, S)
		end
	end
	return table.concat(Out, ",")
end

-- ProximityPrompt: defaults
Default("ProximityPrompt.ActionText", "ActionText: An optional action name shown to the player. Default: Interact", function()
	return Instance.new("ProximityPrompt").ActionText
end, "Interact")
Default("ProximityPrompt.ObjectText", "ObjectText: An optional name for the object being interacted with. Default: (blank)", function()
	return Instance.new("ProximityPrompt").ObjectText
end, "")
Default("ProximityPrompt.RequiresLineOfSight", "By default, this property is set to true", function()
	return Instance.new("ProximityPrompt").RequiresLineOfSight
end, true)
Case("ProximityPrompt.RootLocalizationTable", "Developers can set this to reference a LocalizationTable anywhere in the DataModel. It is not required to be a child of LocalizationService", function()
	local Table = New("LocalizationTable", {}, workspace)
	local Prompt = Instance.new("ProximityPrompt")
	Prompt.RootLocalizationTable = Table
	local Got = Prompt.RootLocalizationTable
	Table:Destroy()
	Eq(Got, Table, "RootLocalizationTable")
end)

-- ProximityPrompt: when it shows
Case("ProximityPrompt.MaxActivationDistance", "This property determines the maximum distance a Player's character can be from the ProximityPrompt for the prompt to appear", function()
	local Prompt, Seen, Restore, Model = PromptScene({ MaxActivationDistance = 10, RequiresLineOfSight = false })
	Frames(10)
	local Near_ = Count(Seen, "PromptShown")
	Model:PivotTo(CFrame.new(0, 3, 30))
	Frames(10)
	local Far = Count(Seen, "PromptHidden")
	Restore()
	Eq(Near_, 1, "PromptShown 6.7 studs away, within 10")
	Eq(Far, 1, "PromptHidden after moving 30 studs away")
end, { covers = { "ProximityPrompt.PromptShown", "ProximityPrompt.PromptHidden" } })
Case("ProximityPromptService.PromptShown", "This event triggers client-side in connected local scripts when a prompt becomes visible", function()
	local Prompt, Seen, Restore = PromptScene({ RequiresLineOfSight = false })
	Frames(10)
	local Got = Args(Seen, "service PromptShown")
	Restore()
	Is(Got, "ProximityPromptService.PromptShown fired")
	Eq(Got[1], Prompt, "its prompt")
	Eq(typeof(Got[2]), "EnumItem", "its input type")
	Eq(Got[2].EnumType, Enum.ProximityPromptInputType, "its input type's enum")
end)
Case("ProximityPromptService.PromptHidden", "This event triggers client-side in connected local scripts when a prompt becomes hidden", function()
	local Prompt, Seen, Restore, Model = PromptScene({ RequiresLineOfSight = false })
	Frames(10)
	Model:PivotTo(CFrame.new(0, 3, 40))
	Frames(10)
	local Got = Args(Seen, "service PromptHidden")
	Restore()
	Is(Got, "ProximityPromptService.PromptHidden fired after the character left")
	Eq(Got[1], Prompt, "its prompt")
end)
Case("ProximityPrompt.Enabled", "This property indicates whether or this ProximityPrompt should be shown", function()
	local Prompt, Seen, Restore = PromptScene({ RequiresLineOfSight = false })
	Frames(10)
	local Shown = Count(Seen, "PromptShown")
	Prompt.Enabled = false
	Frames(10)
	local Hidden = Count(Seen, "PromptHidden")
	Restore()
	Eq(Shown, 1, "PromptShown while enabled")
	Eq(Hidden, 1, "PromptHidden after Enabled = false")
end)
Case("ProximityPromptService.Enabled", "This property determines whether ProximityPrompts are enabled, and therefore shown, in-experience. When false, no prompts will be shown", function()
	local Before = ProximityPromptService.Enabled
	ProximityPromptService.Enabled = false
	local _, Seen, Restore = PromptScene({ RequiresLineOfSight = false })
	Frames(10)
	local Off = Count(Seen, "PromptShown")
	ProximityPromptService.Enabled = true
	Frames(10)
	local On = Count(Seen, "PromptShown")
	ProximityPromptService.Enabled = Before
	Restore()
	Eq(Off, 0, "PromptShown with the service disabled")
	Eq(On, 1, "PromptShown once the service is enabled")
end)
Case("ProximityPrompt.RequiresLineOfSight", "If true, this prompt will only be shown if there is a clear path from the camera to the object", function()
	local Model, Restore = Character(Vector3.new(0, 3, 6))
	local Part = Wall()
	local Blocker = New("Part", { Name = "Blocker", Anchored = true, Size = Vector3.new(30, 30, 1), Position = Vector3.new(0, 6, 15) }, workspace)
	local Prompt = New("ProximityPrompt", { RequiresLineOfSight = true }, Part)
	local Seen = Log(Prompt.PromptShown, {})
	Frames(10)
	local Blocked = #Seen
	Blocker:Destroy()
	Frames(10)
	local Clear = #Seen
	Part:Destroy()
	Restore()
	Eq(Blocked, 0, "PromptShown with a part between the camera and the wall")
	Eq(Clear, 1, "PromptShown once the path is clear")
end)
Case("ProximityPrompt.RequiresLineOfSight", "The parent Part or Model of the prompt will be excluded from this check", function()
	local Prompt, Seen, Restore = PromptScene({ RequiresLineOfSight = true })
	Frames(10)
	local Shown = Count(Seen, "PromptShown")
	Restore()
	Eq(Shown, 1, "PromptShown with only the prompt's own part in the way")
end)
Case("ProximityPrompt", "A ProximityPrompt object works when parented to a BasePart, Attachment, or Model (with PrimaryPart set) in the workspace", function()
	local _, Seen, Restore = PromptScene({ RequiresLineOfSight = false }, function(Part)
		return New("Attachment", { Position = Vector3.new(0, 0, 0.5) }, Part)
	end)
	Frames(10)
	local Shown = Count(Seen, "PromptShown")
	Restore()
	Eq(Shown, 1, "PromptShown for a prompt under an Attachment")
end)
Case("ProximityPrompt", "A ProximityPrompt object works when parented to a BasePart, Attachment, or Model (with PrimaryPart set) in the workspace", function()
	local _, Seen, Restore = PromptScene({ RequiresLineOfSight = false }, function(Part)
		local Model = New("Model", { Name = "Door" }, workspace)
		Part.Parent = Model
		Model.PrimaryPart = Part
		return Model
	end)
	Frames(10)
	local Shown = Count(Seen, "PromptShown")
	Restore()
	Eq(Shown, 1, "PromptShown for a prompt under a Model with its PrimaryPart set")
end)
Case("ProximityPrompt.Style", "Then, listen to the PromptShown and PromptHidden events in a LocalScript, where developers should create and tear down the UI", function()
	local _, Seen, Restore, Model = PromptScene({ Style = Enum.ProximityPromptStyle.Custom, RequiresLineOfSight = false })
	Frames(10)
	Model:PivotTo(CFrame.new(0, 3, 40))
	Frames(10)
	local Got = Names(Seen)
	Restore()
	Eq(Got, "PromptShown,PromptHidden", "events of a Custom prompt as the character comes and goes")
end)

-- ProximityPrompt: indicators
Case("ProximityPrompt.IndicatorShown", "which occurs when the player's character is within MaxIndicatorDistance of the prompt but still farther away than MaxActivationDistance", function()
	local Prompt, Seen, Restore, Model = PromptScene({ MaxIndicatorDistance = 30, MaxActivationDistance = 5, RequiresLineOfSight = false })
	Model:PivotTo(CFrame.new(0, 3, 15))
	Frames(10)
	local Got = Names(Seen)
	local Service = Args(Seen, "service IndicatorShown")
	Restore()
	Eq(Got, "IndicatorShown", "events 15 studs away (indicator 30, activation 5)")
	Eq(Service and Service[1], Prompt, "ProximityPromptService.IndicatorShown's prompt")
end, { covers = { "ProximityPromptService.IndicatorShown", "ProximityPrompt.MaxIndicatorDistance" } })
Case("ProximityPrompt.IndicatorShown", "indicators only appear when ProximityPrompt.MaxIndicatorDistance is set to a value greater than 0; it defaults to 0", function()
	local _, Seen, Restore, Model = PromptScene({ MaxActivationDistance = 5, RequiresLineOfSight = false })
	Model:PivotTo(CFrame.new(0, 3, 15))
	Frames(10)
	local Default_ = Count(Seen, "IndicatorShown")
	Restore()
	local Prompt, Seen2, Restore2, Model2 = PromptScene({ MaxActivationDistance = 5, MaxIndicatorDistance = 30, RequiresLineOfSight = false })
	Model2:PivotTo(CFrame.new(0, 3, 15))
	Frames(10)
	local Set = Count(Seen2, "IndicatorShown")
	Restore2()
	Eq(Prompt.MaxIndicatorDistance, 30, "MaxIndicatorDistance")
	Eq(Default_, 0, "IndicatorShown with MaxIndicatorDistance 0")
	Eq(Set, 1, "IndicatorShown with MaxIndicatorDistance 30")
end)
Case("ProximityPrompt.IndicatorHidden", "Fires client-side when a lightweight indicator for this ProximityPrompt is hidden, which occurs when the player's character moves farther than MaxIndicatorDistance from the prompt or the prompt itself becomes active", function()
	local _, Seen, Restore, Model = PromptScene({ MaxIndicatorDistance = 30, MaxActivationDistance = 5, RequiresLineOfSight = false })
	Model:PivotTo(CFrame.new(0, 3, 15))
	Frames(10)
	Model:PivotTo(CFrame.new(0, 3, 60))
	Frames(10)
	local Away = Names(Seen)
	Restore()
	local _, Seen2, Restore2, Model2 = PromptScene({ MaxIndicatorDistance = 30, MaxActivationDistance = 5, RequiresLineOfSight = false })
	Model2:PivotTo(CFrame.new(0, 3, 15))
	Frames(10)
	Model2:PivotTo(CFrame.new(0, 5, 2))
	Frames(10)
	local Active = Count(Seen2, "IndicatorHidden")
	local Shown = Count(Seen2, "PromptShown")
	Restore2()
	Eq(Away, "IndicatorShown,IndicatorHidden", "events walking away past MaxIndicatorDistance")
	Eq(Active, 1, "IndicatorHidden once the prompt becomes active")
	Eq(Shown, 1, "PromptShown once within MaxActivationDistance")
end, { covers = { "ProximityPromptService.IndicatorHidden" } })

-- ProximityPrompt: exclusivity and limits
local function TwoPrompts(A, B)
	local Model, Restore = Character(Vector3.new(0, 3, 6))
	local Part = Wall()
	local Shown = 0
	for _, Props in { A, B } do
		local P = table.clone(Props)
		P.X = nil
		P.RequiresLineOfSight = false
		local Prompt = New("ProximityPrompt", P, New("Attachment", { Position = Vector3.new(Props.X or 0, 0, 0.5) }, Part))
		Prompt.PromptShown:Connect(function()
			Shown += 1
		end)
	end
	Frames(10)
	Part:Destroy()
	Restore()
	return Shown
end
local P = Enum.ProximityPromptExclusivity
Case("ProximityPromptExclusivity.OnePerButton", "One prompt will be shown per input KeyCode", function()
	local Same = TwoPrompts({ Exclusivity = P.OnePerButton, KeyboardKeyCode = Enum.KeyCode.E }, { Exclusivity = P.OnePerButton, KeyboardKeyCode = Enum.KeyCode.E, X = 1 })
	local Apart = TwoPrompts({ Exclusivity = P.OnePerButton, KeyboardKeyCode = Enum.KeyCode.E }, { Exclusivity = P.OnePerButton, KeyboardKeyCode = Enum.KeyCode.F, X = 1 })
	Eq(Same, 1, "prompts shown, both on E")
	Eq(Apart, 2, "prompts shown, one on E and one on F")
end, { covers = { "ProximityPrompt.Exclusivity" } })
Case("ProximityPromptExclusivity.OneGlobally", "Only one prompt will be shown with this setting", function()
	local Shown = TwoPrompts({ Exclusivity = P.OneGlobally, KeyboardKeyCode = Enum.KeyCode.E }, { Exclusivity = P.OneGlobally, KeyboardKeyCode = Enum.KeyCode.F, X = 1 })
	Eq(Shown, 1, "prompts shown, OneGlobally on E and F")
end, { covers = { "ProximityPrompt.Exclusivity" } })
Case("ProximityPromptExclusivity.AlwaysShow", "This prompt will always show when in range and visible", function()
	local Shown = TwoPrompts({ Exclusivity = P.AlwaysShow, KeyboardKeyCode = Enum.KeyCode.E }, { Exclusivity = P.AlwaysShow, KeyboardKeyCode = Enum.KeyCode.E, X = 1 })
	Eq(Shown, 2, "prompts shown, AlwaysShow both on E")
end, { covers = { "ProximityPrompt.Exclusivity" } })
Case("ProximityPromptService.MaxPromptsVisible", "This property indicates the maximum number of ProximityPrompts that will be shown to the player", function()
	local Before = ProximityPromptService.MaxPromptsVisible
	ProximityPromptService.MaxPromptsVisible = 1
	local Limited = TwoPrompts({ KeyboardKeyCode = Enum.KeyCode.E }, { KeyboardKeyCode = Enum.KeyCode.F, X = 1 })
	ProximityPromptService.MaxPromptsVisible = Before
	local Free = TwoPrompts({ KeyboardKeyCode = Enum.KeyCode.E }, { KeyboardKeyCode = Enum.KeyCode.F, X = 1 })
	Eq(Limited, 1, "prompts shown with MaxPromptsVisible 1")
	Eq(Free, 2, "prompts shown with the default limit")
end)

-- ProximityPrompt: triggering
Case("ProximityPrompt.TriggerEnded", "This event is triggered when the key/button is released", function()
	local _, Seen, Restore = PromptScene({ RequiresLineOfSight = false })
	Frames(10)
	Send({ type = "key", key = "E", down = true })
	Frames(3)
	local Held = Names(Seen)
	Send({ type = "key", key = "E", down = false })
	Frames(3)
	local Released = Names(Seen)
	Restore()
	Eq(Held, "PromptShown,Triggered", "events while E is held")
	Eq(Released, "PromptShown,Triggered,TriggerEnded", "events after E is released")
end)
Case("ProximityPromptService.PromptTriggered", "This event triggers when the player completes interaction with a prompt, either when the KeyboardKeyCode key/button is pressed", function()
	local Prompt, Seen, Restore = PromptScene({ RequiresLineOfSight = false })
	Frames(10)
	Press("E")
	Frames(3)
	local Triggered = Args(Seen, "service PromptTriggered")
	local Ended = Args(Seen, "service PromptTriggerEnded")
	Restore()
	Is(Triggered, "ProximityPromptService.PromptTriggered fired")
	Eq(Triggered[1], Prompt, "its prompt")
	Eq(Triggered[2], Player, "the player who triggered it")
	Is(Ended, "ProximityPromptService.PromptTriggerEnded fired")
end, { covers = { "ProximityPromptService.PromptTriggerEnded" } })
Case("ProximityPrompt:InputHoldBegin", "This function triggers a signal indicating that the user began pressing the ProximityPrompt prompt button", function()
	local Prompt, Seen, Restore = PromptScene({ RequiresLineOfSight = false })
	Frames(10)
	table.clear(Seen)
	Prompt:InputHoldBegin()
	Frames(3)
	local Began = Names(Seen)
	Prompt:InputHoldEnd()
	Frames(3)
	local Ended = Names(Seen)
	Restore()
	Eq(Began, "Triggered", "events after InputHoldBegin with HoldDuration 0")
	Eq(Ended, "Triggered,TriggerEnded", "events after InputHoldEnd")
end, { covers = { "ProximityPrompt:InputHoldEnd", "ProximityPrompt.Triggered", "ProximityPrompt.TriggerEnded" } })
Case("ProximityPrompt.HoldDuration", "This property indicates the duration, in seconds, that the player must hold the button/key down to trigger the prompt", function()
	local Prompt, Seen, Restore = PromptScene({ HoldDuration = 0.25, RequiresLineOfSight = false })
	Frames(10)
	table.clear(Seen)
	Prompt:InputHoldBegin()
	Frames(6)
	local Early = Names(Seen)
	Frames(30)
	local Late = Names(Seen)
	Prompt:InputHoldEnd()
	Frames(3)
	local Ended = Names(Seen)
	Restore()
	Eq(Early, "PromptButtonHoldBegan", "events 0.1 s into a 0.25 s hold")
	-- (the hold ends as the prompt triggers, and letting go then fires TriggerEnded alone: a Studio 0.751 play test of a 1 s
	-- prompt held 1.4 s, recording parity/diag_diag-play/2026-12-18-094400-b1ea8a)
	Eq(Late, "PromptButtonHoldBegan,PromptButtonHoldEnded,Triggered", "events 0.6 s into it")
	Eq(Ended, "PromptButtonHoldBegan,PromptButtonHoldEnded,Triggered,TriggerEnded", "events after the hold ends")
end, { covers = { "ProximityPrompt:InputHoldBegin", "ProximityPrompt:InputHoldEnd", "ProximityPrompt.PromptButtonHoldBegan", "ProximityPrompt.PromptButtonHoldEnded", "ProximityPrompt.Triggered", "ProximityPrompt.TriggerEnded" } })
Case("ProximityPromptService.PromptButtonHoldBegan", "This event triggers when the player begins holding down the KeyboardKeyCode key/button on a prompt with a non-zero HoldDuration", function()
	local Prompt, Seen, Restore = PromptScene({ HoldDuration = 1, RequiresLineOfSight = false })
	Frames(10)
	Send({ type = "key", key = "E", down = true })
	Frames(3)
	Send({ type = "key", key = "E", down = false })
	Frames(3)
	local Began = Args(Seen, "service PromptButtonHoldBegan")
	local Ended = Args(Seen, "service PromptButtonHoldEnded")
	local Triggered = Count(Seen, "service PromptTriggered")
	Restore()
	Is(Began, "ProximityPromptService.PromptButtonHoldBegan fired")
	Eq(Began[1], Prompt, "its prompt")
	Eq(Began[2], Player, "its player")
	Is(Ended, "ProximityPromptService.PromptButtonHoldEnded fired")
	Eq(Ended[1], Prompt, "PromptButtonHoldEnded's prompt")
	Eq(Triggered, 0, "PromptTriggered for a hold shorter than HoldDuration")
end, { covers = { "ProximityPromptService.PromptButtonHoldEnded" } })

-- ClickDetector
Case("ClickDetector", "They work when parented to BasePart, Model, or Folder objects", function()
	local _, Restore = Character(Vector3.new(0, 3, 10))
	local Model = New("Model", { Name = "Door" }, workspace)
	Wall(Model)
	local Detector = New("ClickDetector", {}, Model)
	local Seen = Log(Detector.MouseClick, {})
	Click(400, 300)
	Model:Destroy()
	local Folder = New("Folder", { Name = "Doors" }, workspace)
	Wall(Folder)
	local InFolder = New("ClickDetector", {}, Folder)
	local Seen2 = Log(InFolder.MouseClick, {})
	Click(400, 300)
	Folder:Destroy()
	Restore()
	Eq(#Seen, 1, "MouseClick for a detector in a Model")
	Eq(#Seen2, 1, "MouseClick for a detector in a Folder")
end, { covers = { "ClickDetector.MouseClick" } })
Case("ClickDetector", "If multiple ClickDetectors may detect user input, only the deepest will fire events", function()
	local _, Restore = Character(Vector3.new(0, 3, 10))
	local Model = New("Model", { Name = "Door" }, workspace)
	local Part = Wall(Model)
	local Outer = Log(New("ClickDetector", {}, Model).MouseClick, {})
	local Inner = Log(New("ClickDetector", {}, Part).MouseClick, {})
	Click(400, 300)
	Model:Destroy()
	Restore()
	Eq(#Inner, 1, "MouseClick of the part's detector")
	Eq(#Outer, 0, "MouseClick of the model's detector")
end, { covers = { "ClickDetector.MouseClick" } })
Case("ClickDetector", "If two ClickDetectors are siblings, the first will take priority", function()
	local _, Restore = Character(Vector3.new(0, 3, 10))
	local Part = Wall()
	local First = Log(New("ClickDetector", { Name = "First" }, Part).MouseClick, {})
	local Second = Log(New("ClickDetector", { Name = "Second" }, Part).MouseClick, {})
	Click(400, 300)
	Part:Destroy()
	Restore()
	Eq(#First, 1, "MouseClick of the first detector")
	Eq(#Second, 0, "MouseClick of the second")
end, { covers = { "ClickDetector.MouseClick" } })
Case("ClickDetector", "If an action bound with ContextActionService uses the same input as a ClickDetector, the action bound with ContextActionService will take priority over the click detector's events", function()
	local _, Restore = Character(Vector3.new(0, 3, 10))
	local Part = Wall()
	local Clicks = Log(New("ClickDetector", {}, Part).MouseClick, {})
	local Actions = 0
	ContextActionService:BindAction("WorldObjectsBlock", function(_, State)
		if State == Enum.UserInputState.Begin then
			Actions += 1
		end
		return Enum.ContextActionResult.Sink
	end, false, Enum.UserInputType.MouseButton1)
	Click(400, 300)
	ContextActionService:UnbindAction("WorldObjectsBlock")
	local Blocked = #Clicks
	Click(400, 300)
	local Free = #Clicks
	Part:Destroy()
	Restore()
	Eq(Actions, 1, "the bound action's Begin calls")
	Eq(Blocked, 0, "MouseClick while the action is bound")
	Eq(Free, 1, "MouseClick once it is unbound")
end, { covers = { "ClickDetector.MouseClick", "ContextActionService:BindAction" } })
Case("ClickDetector", "UserInputService.InputBegan will fire before ClickDetector events", function()
	local _, Restore = Character(Vector3.new(0, 3, 10))
	local Part = Wall()
	local Seen = {}
	local Detector = New("ClickDetector", {}, Part)
	Log(Detector.MouseClick, Seen, "MouseClick")
	local C = UserInputService.InputBegan:Connect(function(Input)
		if Input.UserInputType == Enum.UserInputType.MouseButton1 then
			table.insert(Seen, "InputBegan")
		end
	end)
	Click(400, 300)
	C:Disconnect()
	Part:Destroy()
	Restore()
	Eq(table.concat(Seen, ","), "InputBegan,MouseClick", "events of a click")
end, { covers = { "ClickDetector.MouseClick", "UserInputService.InputBegan" } })
Case("ClickDetector.MouseClick", "This event fires from either a Script or LocalScript when a player interacts with a ClickDetector or DragDetector via the following inputs: On platforms with a mouse, when the player left mouse clicks", function()
	local _, Restore = Character(Vector3.new(0, 3, 10))
	local Part = Wall()
	local Detector = New("DragDetector", { RunLocally = true }, Part)
	local Seen = Log(Detector.MouseClick, {})
	Click(400, 300)
	Part:Destroy()
	Restore()
	Eq(#Seen, 1, "MouseClick of a DragDetector")
end)

-- Tool
-- Defaults below from Studio 0.751.630.7511057, parity/studio_defaults_character/2026-12-18-043846-750d7b.
-- Studio 0.751.630.7511057, parity/context_action_tools/2026-12-17-203553-5fb00d. With two tools in the character
-- the first supplies the icon. Removing it exposes the second, and the icon follows changes to the equipped tool.
Case("ContextActionService:GetCurrentLocalToolIcon", "Return the BackpackItem.TextureId of a Tool currently equipped by the Player", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local One = New("Tool", { RequiresHandle = false }, Model)
	local DefaultId = One.TextureId
	One.TextureId = "rbxassetid://3"
	local Two = New("Tool", { RequiresHandle = false, TextureId = "rbxassetid://5" }, Model)
	Frames()
	local Both = ContextActionService:GetCurrentLocalToolIcon()
	One.Parent = workspace
	Frames()
	local Second = ContextActionService:GetCurrentLocalToolIcon()
	One.Parent = Model
	Frames()
	local Returned = ContextActionService:GetCurrentLocalToolIcon()
	Two:Destroy()
	Frames()
	local First = ContextActionService:GetCurrentLocalToolIcon()
	One.TextureId = "rbxassetid://77"
	Frames()
	local Changed = ContextActionService:GetCurrentLocalToolIcon()
	One.TextureId = ""
	Frames()
	local Cleared = ContextActionService:GetCurrentLocalToolIcon()
	Restore()
	Eq(DefaultId, "", "default TextureId")
	Eq(Both, "rbxassetid://3", "two tools in the character")
	Eq(Second, "rbxassetid://5", "the first left the character")
	Eq(Returned, "rbxassetid://5", "the first returned after the second")
	Eq(First, "rbxassetid://3", "the second was destroyed")
	Eq(Changed, "rbxassetid://77", "new TextureId while equipped")
	Eq(Cleared, "", "TextureId cleared while equipped")
end, { covers = { "BackpackItem.TextureId" } })

-- Studio 0.751.0.7511587, eng-api-2/studio-untested/parity/studio_untested_client/2026-12-18-075147-2a5741.
-- The client reads these kinds of content back. The recording did not check the backpack picture.
Case("BackpackItem.TextureContent", "Only asset URIs are supported for this property", function()
	local Image = game:GetService("AssetService"):CreateEditableImage({ Size = Vector2.new(4, 4) })
	local Object, File = Instance.new("Tool"), Instance.new("Tool")
	local Original = Object.TextureContent
	Object.TextureContent = Content.fromObject(Image)
	File.TextureContent = Content.fromUri("rbxasset://textures/face.png")
	local ObjectType, FileType = Object.TextureContent.SourceType, File.TextureContent.SourceType
	Object:Destroy()
	File:Destroy()
	Image:Destroy()
	Eq(Original.SourceType, Enum.ContentSourceType.None, "default TextureContent")
	Eq(Original.Uri, nil, "default URI")
	Eq(ObjectType, Enum.ContentSourceType.Object, "an EditableImage")
	Eq(FileType, Enum.ContentSourceType.Uri, "a file URI")
end, { studio = "a Tool keeps an EditableImage as Object and a file URI as Uri, recording studio_untested_client" })

-- Studio 0.751.0.7511587, parity-loopback/character_client_tools/2026-12-20-102439-55d2b2, the client's
-- two sets of property writes. Check the change notifications relative to the other writes and Equipped.
Case("Tool.ToolTip", "Fires immediately after a property of the object changes, with some limitations [Object.Changed for ToolTip in the Backpack and on equip]", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local T = Tool()
	local Original = T.ToolTip
	T.Parent = Player:FindFirstChildOfClass("Backpack")
	Frames()
	local Seen = {}
	T.Changed:Connect(function(Name)
		if Name ~= "Parent" then
			table.insert(Seen, Name)
		end
	end)
	Log(T.Equipped, Seen, "Equipped")
	T.Enabled = false
	T.ToolTip = "tip"
	T.Grip = CFrame.new(0, 1, 0)
	Frames()
	local Writes = table.concat(Seen, ",")
	table.clear(Seen)
	T.ToolTip = "again"
	Model.Humanoid:EquipTool(T)
	T.Enabled = true
	Frames()
	local Equip = table.concat(Seen, ",")
	T:Destroy()
	Restore()
	Eq(Original, "", "default ToolTip")
	Eq(Writes, "Enabled,ToolTip,Grip", "Changed in the backpack")
	Eq(Equip, "ToolTip,Equipped,Enabled", "Changed around Equipped")
end)

Case("Tool", "Equipping a tool moves it from the Backpack and into a Player.Character model in the Workspace", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local Backpack = Player:FindFirstChildOfClass("Backpack")
	local T = Tool()
	T.Parent = Backpack
	Model.Humanoid:EquipTool(T)
	Frames()
	local Equipped = T.Parent
	Model.Humanoid:UnequipTools()
	Frames()
	local Unequipped = T.Parent
	T:Destroy()
	Restore()
	Is(Backpack, "the local player has a Backpack")
	Eq(Equipped, Model, "an equipped tool's parent")
	Eq(Unequipped, Backpack, "its parent after UnequipTools")
end, { covers = { "Humanoid:EquipTool", "Humanoid:UnequipTools" } })
Case("Tool.Unequipped", "This event fires when a player unequips the Tool (puts it in their Backpack)", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local Backpack = Player:FindFirstChildOfClass("Backpack") or New("Backpack", {}, Player)
	local T = Tool()
	T.Parent = Backpack
	Model.Humanoid:EquipTool(T)
	Frames()
	local Seen = Log(T.Unequipped, {})
	T.Parent = Backpack
	Frames()
	T:Destroy()
	Restore()
	Eq(#Seen, 1, "Unequipped events after moving the tool back to the Backpack")
end)
Case("Tool.CanBeDropped", "If true, when the backspace button is pressed, the tool will be parented to Workspace and removed from the player's Backpack. If false, nothing will happen when backspace is pressed, and the tool will remain equipped", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local T = Tool({ CanBeDropped = false })
	T.Parent = workspace
	Model.Humanoid:EquipTool(T)
	Frames()
	Press("Backspace")
	Frames()
	local Kept = T.Parent
	T.CanBeDropped = true
	Press("Backspace")
	Frames()
	local Dropped = T.Parent
	T:Destroy()
	Restore()
	Eq(Kept, Model, "the tool's parent after Backspace with CanBeDropped false")
	Eq(Dropped, workspace, "its parent after Backspace with CanBeDropped true")
end)
Case("Tool.RequiresHandle", "When set to false, the tool will function even without a handle", function()
	local Model, Restore = Character(Vector3.new(0, 3, 10))
	local T = New("Tool", { RequiresHandle = false }, workspace)
	local Seen = Log(T.Equipped, {})
	Model.Humanoid:EquipTool(T)
	Frames()
	T:Destroy()
	Restore()
	Eq(#Seen, 1, "Equipped events for a tool with no handle")
end, { covers = { "Tool.Equipped" } })
Case("Tool.GripPos", "All of these properties are stored in a single CFrame in the Tool.Grip property", function()
	local T = Instance.new("Tool")
	T.GripPos = Vector3.new(1, 2, 3)
	V3(T.Grip.Position, Vector3.new(1, 2, 3), "Grip.Position after setting GripPos")
	T.GripForward = Vector3.new(0, 0, 1)
	V3(T.Grip.LookVector, Vector3.new(0, 0, 1), "Grip.LookVector after GripForward = (0, 0, 1)")
end, { studio = "GripForward is -R02, -R12, -R22 (the look vector), recording docs_input_play_1", covers = { "Tool.Grip", "Tool.GripForward" } })

-- DragDetector: defaults (create.roblox.com/docs/ui/3D-drag-detectors)
local function Drag()
	return Instance.new("DragDetector")
end
Default("DragDetector.DragStyle", "each piece has a child DragDetector with a default DragStyle of TranslatePlane", function()
	return Drag().DragStyle
end, Enum.DragDetectorDragStyle.TranslatePlane)
Default("DragDetector.ReferenceInstance", "ReferenceInstance ... Default: nil", function()
	return Drag().ReferenceInstance
end, nil)
Default("DragDetector.Orientation", "Orientation ... Default: (0, 0, 0)", function()
	return Drag().Orientation
end, Vector3.new(0, 180, 90), { studio = "(0, 180, 90), recording docs_input_play_1" })
Default("DragDetector.Axis", "Axis ... Default: (0, 1, 0)", function()
	return Drag().Axis
end, Vector3.new(0, 1, 0))
Default("DragDetector.MinDragTranslation", "MinDragTranslation, MaxDragTranslation ... Default: (0, 0, 0)", function()
	return Drag().MinDragTranslation
end, Vector3.new(0, 0, 0))
Default("DragDetector.MaxDragTranslation", "MinDragTranslation, MaxDragTranslation ... Default: (0, 0, 0)", function()
	return Drag().MaxDragTranslation
end, Vector3.new(0, 0, 0))
Default("DragDetector.MinDragAngle", "MinDragAngle, MaxDragAngle ... Default: 0", function()
	return Drag().MinDragAngle
end, 0)
Default("DragDetector.MaxDragAngle", "MinDragAngle, MaxDragAngle ... Default: 0", function()
	return Drag().MaxDragAngle
end, 0)
Default("DragDetector.MaxForce", "MaxForce: Maximum force applied for the object to reach its goal. Default: 10000000", function()
	return Drag().MaxForce
end, 10000000)
Default("DragDetector.MaxTorque", "MaxTorque: Maximum torque applied for the object to reach its goal. Default: 10000", function()
	return Drag().MaxTorque
end, 10000)
Default("DragDetector.Responsiveness", "Responsiveness: Higher values cause the object to reach its goal more rapidly. Default: 10", function()
	return Drag().Responsiveness
end, 10)
Default("DragDetector.KeyboardModeSwitchKeyCode", "By default, the modifier is LeftControl on PC, ButtonR1 on gamepad, or ButtonL2 on VR", function()
	return Drag().KeyboardModeSwitchKeyCode
end, Enum.KeyCode.LeftControl)
Default("DragDetector.GamepadModeSwitchKeyCode", "By default, the modifier is LeftControl on PC, ButtonR1 on gamepad, or ButtonL2 on VR", function()
	return Drag().GamepadModeSwitchKeyCode
end, Enum.KeyCode.ButtonR1)
Default("DragDetector.VRSwitchKeyCode", "By default, the modifier is LeftControl on PC, ButtonR1 on gamepad, or ButtonL2 on VR", function()
	return Drag().VRSwitchKeyCode
end, Enum.KeyCode.ButtonL2)
-- A fresh detector in two Studio play tests (parity/studio_defaults_character/2026-12-18-043846-750d7b).
-- Check the two settings independently. This does not measure a drag outside the trackball.
Case("DragDetector.TrackballRadialPullFactor", "This property is a 0 to 1 multiplier for adding that rotation as a contribution to the total. ... TrackballRollFactor: a 0 to 1 multiplier for adding that roll rotation to the total", function()
	local D = Drag()
	Eq(D.TrackballRadialPullFactor, 1, "initial radial pull")
	Eq(D.TrackballRollFactor, 1, "initial roll")
	D.DragStyle = Enum.DragDetectorDragStyle.RotateTrackball
	local Pull = Log(D:GetPropertyChangedSignal("TrackballRadialPullFactor"), {})
	local Roll = Log(D:GetPropertyChangedSignal("TrackballRollFactor"), {})
	D.TrackballRadialPullFactor = 0
	Frames()
	Eq(D.TrackballRadialPullFactor, 0, "radial pull off")
	Eq(D.TrackballRollFactor, 1, "roll unchanged")
	Eq(#Pull, 1, "radial pull changes")
	Eq(#Roll, 0, "roll changes")
	D.TrackballRollFactor = 0.5
	Frames()
	Eq(D.TrackballRollFactor, 0.5, "half roll")
	Eq(D.TrackballRadialPullFactor, 0, "radial pull still off")
	Eq(#Pull, 1, "only roll changed this time")
	Eq(#Roll, 1, "roll changes")
	D:Destroy()
end, { covers = { "DragDetector.TrackballRollFactor" } })
Case("DragDetector", "DragDetector inherits ClickDetector", function()
	Is(Drag():IsA("ClickDetector"), "a DragDetector is a ClickDetector")
end)

-- DragDetector: axes and reference frames
Case("DragDetector.Orientation", "Specifies the YXZ rotation of axes of motion relative to the reference frame ... Linear translation and axial rotation will be on this reoriented Y axis ... Changing this value automatically updates Axis and vice versa", function()
	local D = Drag()
	D.Orientation = Vector3.new(0, 0, 90)
	V3(D.Axis, Vector3.new(0, 1, 0), "Axis after Orientation = (0, 0, 90)")
	D.Orientation = Vector3.new(30, 45, 0)
	V3(D.Axis, Vector3.new(0.70710683, 0, -0.70710683), "Axis after Orientation = (30, 45, 0)")
end, { studio = "Axis is the X axis of Orientation, recording docs_input_play_1", covers = { "DragDetector.Axis" } })
Case("DragDetector.Axis", "Changing this value automatically updates Orientation and vice versa", function()
	local D = Drag()
	D.Axis = Vector3.new(0, 0, 1)
	V3(D.Orientation, Vector3.new(-90, -90, 0), "Orientation after Axis = (0, 0, 1)")
end, { studio = "Orientation is (-90, -90, 0) after Axis = (0, 0, 1), whose X axis is the Axis, recording docs_input_play_1", covers = { "DragDetector.Orientation" } })
Case("DragDetector.WorldAxis", "The Axis expressed in world space", function()
	local Reference = New("Part", { Anchored = true, CFrame = CFrame.new(5, 0, 0) * CFrame.Angles(0, 0, math.rad(90)) }, workspace)
	local Part = New("Part", { Anchored = true, Position = Vector3.new(0, 10, 0) }, workspace)
	local D = New("DragDetector", { ReferenceInstance = Reference, Axis = Vector3.new(0, 1, 0) }, Part)
	local World, Secondary, WorldSecondary = D.WorldAxis, D.SecondaryAxis, D.WorldSecondaryAxis
	Reference:Destroy()
	Part:Destroy()
	V3(World, Vector3.new(-1, 0, 0), "WorldAxis of (0, 1, 0) in a frame turned 90 degrees about Z")
	V3(WorldSecondary, (CFrame.Angles(0, 0, math.rad(90))):VectorToWorldSpace(Secondary), "WorldSecondaryAxis: the SecondaryAxis in world space")
end, { covers = { "DragDetector.ReferenceInstance", "DragDetector.WorldSecondaryAxis", "DragDetector.SecondaryAxis" } })
Case("DragDetector:GetReferenceFrame", "If this instance is a PVInstance, the reference frame will be its pivot; if an Attachment, then its world CFrame. If it is nil or neither of the former, the reference frame will be based on the pivot of the drag detector's parent BasePart or Model", function()
	local Parent = New("Part", { Anchored = true, CFrame = CFrame.new(1, 2, 3) * CFrame.Angles(0, math.rad(30), 0) }, workspace)
	local Reference = New("Part", { Anchored = true, CFrame = CFrame.new(-4, 5, 6) * CFrame.Angles(math.rad(10), 0, 0) }, workspace)
	local Attachment = New("Attachment", { CFrame = CFrame.new(0, 1, 0) * CFrame.Angles(0, 0, math.rad(45)) }, Reference)
	local D = New("DragDetector", {}, Parent)
	local OfNil = D:GetReferenceFrame()
	D.ReferenceInstance = Reference
	local OfPart = D:GetReferenceFrame()
	D.ReferenceInstance = Attachment
	local OfAttachment = D:GetReferenceFrame()
	local WantParent, WantPart, WantAttachment = Parent:GetPivot(), Reference:GetPivot(), Attachment.WorldCFrame
	Parent:Destroy()
	Reference:Destroy()
	local function Same(Got, Want, What)
		V3(Got.Position, Want.Position, What .. ": position")
		V3(Got.LookVector, Want.LookVector, What .. ": look vector")
		V3(Got.UpVector, Want.UpVector, What .. ": up vector")
	end
	Same(OfNil, WantParent, "with no ReferenceInstance, the parent's pivot")
	Same(OfPart, WantPart, "with a Part, its pivot")
	Same(OfAttachment, WantAttachment, "with an Attachment, its WorldCFrame")
end, { covers = { "DragDetector.ReferenceInstance" } })
Case("DragDetector:AddConstraintFunction", "To remove an added constraint function, call Disconnect() on the returned connection object", function()
	local D = Drag()
	local C = D:AddConstraintFunction(1, function(Motion)
		return Motion
	end)
	Eq(typeof(C), "RBXScriptConnection", "AddConstraintFunction's result")
	Eq(C.Connected, true, "Connected before Disconnect")
	C:Disconnect()
	Eq(C.Connected, false, "Connected after Disconnect")
end)

-- DragDetector: dragging. The camera looks down at a 4x1x4 anchored block at the origin from 20 studs up and back; the
-- window's centre is on its top face.
local function DragScene(Props, Block)
	local Model, Restore = Character(Vector3.new(0, 3, 8))
	local Part = New("Part", { Name = "Block", Anchored = true, Size = Vector3.new(4, 1, 4), Position = Vector3.new(0, 0.5, 0) }, workspace)
	Camera.CFrame = CFrame.lookAt(Vector3.new(0, 20, 20), Vector3.new(0, 0.5, 0))
	local P = table.clone(Props or {})
	if P.RunLocally == nil then
		P.RunLocally = true
	end
	local D = New("DragDetector", P, Part)
	if Block then
		Block(D, Part)
	end
	local Seen = {}
	D.DragStart:Connect(function(...)
		table.insert(Seen, "DragStart")
		table.insert(Seen, table.pack(...))
	end)
	D.DragContinue:Connect(function()
		if Seen[#Seen] ~= "DragContinue" then
			table.insert(Seen, "DragContinue")
		end
	end)
	D.DragEnd:Connect(function(...)
		table.insert(Seen, "DragEnd")
		table.insert(Seen, table.pack(...))
	end)
	Frames()
	return D, Part, Seen, function()
		Part:Destroy()
		Restore()
	end
end

-- Press at the window's centre, move to (X, Y) in steps, release; returns where the block went
local function DragTo(Part, X, Y)
	Move(400, 300)
	Down(400, 300)
	for I = 1, 5 do
		Move(400 + (X - 400) * I / 5, 300 + (Y - 300) * I / 5)
	end
	Frames(5)
	Up(X, Y)
	Frames(2)
	return Part.CFrame
end

Case("DragDetector.DragStart", "Fires when a user starts dragging the object", function()
	local _, Part, Seen, Restore = DragScene()
	DragTo(Part, 500, 300)
	local Start = Args(Seen, "DragStart")
	local Order = {}
	for _, S in Seen do
		if type(S) == "string" then
			table.insert(Order, S)
		end
	end
	local End = Args(Seen, "DragEnd")
	Restore()
	Eq(table.concat(Order, ","), "DragStart,DragContinue,DragEnd", "events of a press, a move and a release")
	Eq(Start[1], Player, "DragStart's playerWhoDragged")
	Eq(typeof(Start[2]), "Ray", "DragStart's cursorRay")
	Eq(Start[5], Part, "DragStart's clickedPart")
	Eq(End[1], Player, "DragEnd's playerWhoDragged")
end, { covers = { "DragDetector.DragContinue", "DragDetector.DragEnd" } })
Case("DragDetector:RestartDrag", "May be invoked from a script to restart the drag using new parameters, if parameters such as DragStyle, Axis, or SecondaryAxis change", function()
	local D, Part, _, Restore = DragScene({ DragStyle = Enum.DragDetectorDragStyle.TranslateLine, Axis = Vector3.xAxis })
	Move(400, 300)
	Down(400, 300)
	Move(460, 300)
	Frames(5)
	local First = Part.Position
	D.Axis = Vector3.zAxis
	D:RestartDrag()
	Frames(2)
	Move(460, 360)
	Frames(5)
	local Second = Part.Position
	Up(460, 360)
	Restore()
	Is(First.X > 0.5 and math.abs(First.Z) < 1e-3, "along X first: " .. tostring(First))
	Near(Second.X, First.X, "X after the restart along Z", 0.01)
	Is(Second.Z - First.Z > 0.5, "along Z after the restart: " .. tostring(Second))
end)
Case("DragDetectorDragStyle.TranslatePlane", "2D motion in the plane perpendicular to the detector's Axis, by default the world XZ plane", function()
	local _, Part, _, Restore = DragScene()
	local To = DragTo(Part, 520, 300)
	Restore()
	Near(To.Position.Y, 0.5, "Y after a drag to the right (stays in the XZ plane)", 1e-3)
	Is(To.Position.X > 0.5, "the block moved right (+X): X is " .. To.Position.X)
	Near(To.Position.Z, 0, "Z after a drag straight right", 0.05)
end, { covers = { "DragDetector.DragStyle", "DragDetector.Axis" } })
Case("DragDetectorDragStyle.TranslateLine", "1D motion along the detector's Axis, by default the world Y axis", function()
	local _, Part, _, Restore = DragScene({ DragStyle = Enum.DragDetectorDragStyle.TranslateLine })
	local To = DragTo(Part, 430, 220)
	Restore()
	Is(To.Position.Y > 1, "the block moved up (+Y) for a drag up the screen: Y is " .. To.Position.Y)
	Near(To.Position.X, 0, "X after a TranslateLine drag", 1e-3)
	Near(To.Position.Z, 0, "Z after a TranslateLine drag", 1e-3)
end, { covers = { "DragDetector.DragStyle" } })
Case("DragDetectorDragStyle.RotateAxis", "Rotation about the detector's Axis, by default the world Y axis", function()
	local _, Part, _, Restore = DragScene({ DragStyle = Enum.DragDetectorDragStyle.RotateAxis })
	local To = DragTo(Part, 520, 300)
	Restore()
	V3(To.Position, Vector3.new(0, 0.5, 0), "the block's position after a rotating drag")
	V3(To.UpVector, Vector3.new(0, 1, 0), "its up vector (a rotation about Y keeps it)")
	Is((To.LookVector - Vector3.new(0, 0, -1)).Magnitude > 0.05, "it turned about Y")
end, { covers = { "DragDetector.DragStyle" } })
Case("DragDetector.Enabled", "If true, the DragDetector responds to user input; if false, it does not", function()
	local _, Part, Seen, Restore = DragScene({ Enabled = false })
	local Off = DragTo(Part, 520, 300)
	local OffEvents = #Seen
	Part.DragDetector.Enabled = true
	local On = DragTo(Part, 520, 300)
	local OnEvents = Count(Seen, "DragStart")
	Restore()
	V3(Off.Position, Vector3.new(0, 0.5, 0), "the block after a drag with Enabled false")
	Eq(OffEvents, 0, "events with Enabled false")
	Eq(OnEvents, 1, "DragStart once enabled")
	Is(On.Position.X > 0.5, "the block moved once enabled")
end)
Case("DragDetectorPermissionPolicy.Nobody", "No players can interact with the DragDetector", function()
	local _, Part, Seen, Restore = DragScene({ PermissionPolicy = Enum.DragDetectorPermissionPolicy.Nobody })
	local Off = DragTo(Part, 520, 300)
	local OffEvents = #Seen
	Part.DragDetector.PermissionPolicy = Enum.DragDetectorPermissionPolicy.Everybody
	DragTo(Part, 520, 300)
	local Everybody = Count(Seen, "DragStart")
	Restore()
	V3(Off.Position, Vector3.new(0, 0.5, 0), "the block after a drag with Nobody")
	Eq(OffEvents, 0, "events with Nobody")
	Eq(Everybody, 1, "DragStart with Everybody")
end, { covers = { "DragDetector.PermissionPolicy" } })
Case("DragDetector:SetPermissionPolicyFunction", "The given function accepts a Player parameter for enabling/disabling the detector for a specific player", function()
	local Asked = {}
	local Allow = false
	local _, Part, Seen, Restore = DragScene({ PermissionPolicy = Enum.DragDetectorPermissionPolicy.Scriptable }, function(D)
		D:SetPermissionPolicyFunction(function(Who, Clicked)
			table.insert(Asked, { Who, Clicked })
			return Allow
		end)
	end)
	DragTo(Part, 520, 300)
	local Denied = Count(Seen, "DragStart")
	Allow = true
	DragTo(Part, 520, 300)
	local Allowed = Count(Seen, "DragStart")
	Restore()
	Is(#Asked >= 1, "the policy function was called")
	Eq(Asked[1][1], Player, "its player")
	Eq(Asked[1][2], Part, "its part")
	Eq(Denied, 0, "DragStart while it returns false")
	Eq(Allowed, 1, "DragStart once it returns true")
end, { covers = { "DragDetector.PermissionPolicy" } })
Case("DragDetectorResponseStyle.Custom", "The object will not move at all, but DragFrame will still be updated", function()
	local D, Part, _, Restore = DragScene({ ResponseStyle = Enum.DragDetectorResponseStyle.Custom })
	local Frame = nil
	D.DragContinue:Connect(function()
		Frame = D.DragFrame
	end)
	local To = DragTo(Part, 520, 300)
	Restore()
	V3(To.Position, Vector3.new(0, 0.5, 0), "the block after a Custom drag")
	Is(Frame and Frame.Position.X > 0.5, "DragFrame moved right during the drag")
end, { covers = { "DragDetector.ResponseStyle", "DragDetector.DragFrame" } })
Case("DragDetector.MaxDragTranslation", "In any dimension, if this is greater than MinDragTranslation, translation will be clamped within that range", function()
	local _, Part, _, Restore = DragScene({ MinDragTranslation = Vector3.new(-1, 0, -1), MaxDragTranslation = Vector3.new(1, 0, 1) }, function(D, Part)
		D.ReferenceInstance = New("Part", { Name = "Origin", Anchored = true, CanQuery = false, Transparency = 1, Size = Vector3.new(0.2, 0.2, 0.2), Position = Part.Position }, Part)
	end)
	local To = DragTo(Part, 700, 300)
	Restore()
	Near(To.Position.X, 1, "X after a long drag right, clamped to MaxDragTranslation", 1e-3)
end, { covers = { "DragDetector.MinDragTranslation" } })
Case("DragDetector:SetDragStyleFunction", "it returns a CFrame containing the desired location and orientation of the pivot in world space. If the function returns nil, the object will not be moved", function()
	local Answer = nil
	local Rays = {}
	local _, Part, _, Restore = DragScene({ DragStyle = Enum.DragDetectorDragStyle.Scriptable }, function(D)
		D:SetDragStyleFunction(function(Ray)
			table.insert(Rays, typeof(Ray))
			return Answer
		end)
	end)
	local Stayed = DragTo(Part, 520, 300)
	Answer = CFrame.new(5, 0.5, 5)
	local Went = DragTo(Part, 520, 300)
	Restore()
	Eq(Rays[1], "Ray", "the style function's argument")
	V3(Stayed.Position, Vector3.new(0, 0.5, 0), "the block while the function returns nil")
	V3(Went.Position, Vector3.new(5, 0.5, 5), "the block once it returns CFrame.new(5, 0.5, 5)")
end, { covers = { "DragDetector.DragStyle" } })
Case("DragDetector:AddConstraintFunction", "You can add multiple functions which will be called in order by priority, passing the results along in a chain", function()
	local Order = {}
	local Connections = {}
	local _, Part, _, Restore = DragScene(nil, function(D)
		table.insert(Connections, D:AddConstraintFunction(2, function(Motion)
			table.insert(Order, "2")
			return CFrame.identity
		end))
		table.insert(Connections, D:AddConstraintFunction(1, function(Motion)
			table.insert(Order, "1")
			return Motion
		end))
	end)
	local Held = DragTo(Part, 520, 300)
	for _, C in Connections do
		C:Disconnect()
	end
	local Free = DragTo(Part, 520, 300)
	Restore()
	Eq(Order[1], "1", "the first function called (priority 1)")
	Eq(Order[2], "2", "the second (priority 2)")
	V3(Held.Position, Vector3.new(0, 0.5, 0), "the block while a constraint returns no motion")
	Is(Free.Position.X > 0.5, "the block moved once both are disconnected")
end)
