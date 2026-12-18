-- Defaults and limits of the classes a playing client uses (camera, players, characters, sound, prompts, input
-- bindings), as Roblox's API reference states them (create.roblox.com/docs/reference/engine/classes/<Class>): a case
-- per member, the reference's sentence as its quote.
local Players = game:GetService("Players")
local StarterPlayer = game:GetService("StarterPlayer")
local StarterGui = game:GetService("StarterGui")
local SoundService = game:GetService("SoundService")
local Player = Players.LocalPlayer

-- A case that `Get()` returns `Want`
local function Default(Page, Quote, Get, Want, Options)
	local Opts = table.clone(Options or {})
	Opts.line = debug.info(2, "l")
	Case(Page, Quote, function()
		local Got = Get()
		-- (number properties are 32-bit floats: 7.2 reads back as 7.199999809...)
		if type(Got) == "number" and type(Want) == "number" then
			Near(Got, Want, Page, 1e-6 * math.max(1, math.abs(Want)))
		else
			Eq(Got, Want, Page)
		end
	end, Opts)
end

-- A case that a number property of a new `Class` clamps to [Low, High]
local function Clamped(Page, Quote, Make, Name, Low, High, Options)
	local Opts = table.clone(Options or {})
	Opts.line = debug.info(2, "l")
	Case(Page, Quote, function()
		local A = Make()
		A[Name] = High + 1000
		Eq(A[Name], High, "above")
		A[Name] = Low - 1000
		Eq(A[Name], Low, "below")
	end, Opts)
end

local function New_(Class)
	return function()
		return Instance.new(Class)
	end
end

local function Service(Name)
	return function()
		return game:GetService(Name)
	end
end

-- Camera
Default("Camera.FieldOfView", "defaults at 70", function()
	return Instance.new("Camera").FieldOfView
end, 70)
Clamped("Camera.FieldOfView", "This property is clamped between 1 and 120 degrees", New_("Camera"), "FieldOfView", 1, 120)
Default("Camera.HeadLocked", "When true (default), the engine combines CFrame with the UserCFrame of the user's head", function()
	return Instance.new("Camera").HeadLocked
end, true)
Default("Camera.ProjectionType", "Set to ProjectionType.Perspective (default) to use a perspective camera", function()
	return (Instance.new("Camera") :: any).ProjectionType
end, (Enum :: any).ProjectionType.Perspective)
Case("Camera.NearPlaneZ", "The value of NearPlaneZ varies across different platforms and is currently always between -0.1 and -0.5", function()
	local Z = workspace.CurrentCamera.NearPlaneZ
	Is(Z <= -0.1 and Z >= -0.5, "NearPlaneZ " .. tostring(Z))
end)
Case("Camera.CameraSubject", "CameraSubject cannot be set to nil. Attempting to do so will revert it to its previous value", function()
	local C = workspace.CurrentCamera
	local Part = New("Part", { Anchored = true }, workspace)
	local Before = C.CameraSubject
	C.CameraSubject = Part
	C.CameraSubject = nil
	local Got = C.CameraSubject
	C.CameraSubject = Before
	Part:Destroy()
	Eq(Got, Part)
end)
Case("Camera.ViewportSize", "ViewportSize returns the dimensions of the device safe area on the current screen. This area is a rectangle which includes the Roblox top bar area", function()
	local Whole = New("ScreenGui", { ScreenInsets = Enum.ScreenInsets.DeviceSafeInsets }, PlayerGui)
	Frames()
	local Got, Want = workspace.CurrentCamera.ViewportSize, Whole.AbsoluteSize
	Whole:Destroy()
	Eq(Got, Want)
end)

-- Players and the local player
Default("Players.CharacterAutoLoads", "The default value is true", function()
	return Players.CharacterAutoLoads
end, true)
Default("Players.RespawnTime", "It defaults to 5.0 seconds", function()
	return Players.RespawnTime
end, 5)
Case("Players.UseStrafingAnimations", "Defaults to false", function()
	local Ok, Message = pcall(function()
		return (Players :: any).UseStrafingAnimations
	end)
	Eq(Ok, false, "reading it")
	Is(string.find(tostring(Message), "The current thread cannot read 'UseStrafingAnimations' (lacking capability PluginOrOpenCloud)", 1, true) ~= nil, tostring(Message))
end, { studio = "a script may not read it (lacking capability PluginOrOpenCloud), recording docs_input_play_1" })
Default("Player.CameraMode", "This property sets the player's camera mode, defaulting to third person (CameraMode.Classic)", function()
	return Player.CameraMode
end, Enum.CameraMode.Classic, { covers = { "Enum.CameraMode.Classic" } })
Default("Player.DevCameraOcclusionMode", "The default value is Zoom", function()
	return Player.DevCameraOcclusionMode
end, Enum.DevCameraOcclusionMode.Zoom, { covers = { "Enum.DevCameraOcclusionMode.Zoom" } })
Default("Player.AgeChecked", "The default value is AgeCheckStatus.Unchecked", function()
	return (Player :: any).AgeChecked
end, (Enum :: any).AgeCheckStatus.Unchecked)
for _, Pair in {
	{ "CameraMaxZoomDistance", "CameraMaxZoomDistance" },
	{ "CameraMinZoomDistance", "CameraMinZoomDistance" },
	{ "DevComputerCameraMode", "DevComputerCameraMovementMode" },
	{ "DevComputerMovementMode", "DevComputerMovementMode" },
	{ "DevTouchCameraMode", "DevTouchCameraMovementMode" },
	{ "DevTouchMovementMode", "DevTouchMovementMode" },
	{ "DevEnableMouseLock", "EnableMouseLockOption" },
	{ "HealthDisplayDistance", "HealthDisplayDistance" },
	{ "NameDisplayDistance", "NameDisplayDistance" },
	{ "CanLoadCharacterAppearance", "LoadCharacterAppearance" },
} do
	Default("Player." .. Pair[1], "The default value of this property is set by StarterPlayer." .. Pair[2], function()
		return (Player :: any)[Pair[1]]
	end, (StarterPlayer :: any)[Pair[2]])
end
Default("Player.CharacterAppearanceId", "By default, this property is the UserId", function()
	return Player.CharacterAppearanceId
end, Player.UserId)

-- StarterPlayer
Default("StarterPlayer.CameraMode", "Third person mode (default)", function()
	return StarterPlayer.CameraMode
end, Enum.CameraMode.Classic)
Default("StarterPlayer.CharacterJumpHeight", "with a default of 7.2", function()
	return StarterPlayer.CharacterJumpHeight
end, 7.2)
Default("StarterPlayer.CharacterJumpPower", "with a default of 50", function()
	return StarterPlayer.CharacterJumpPower
end, 50)
Case("StarterPlayer.CharacterJumpPower", "minimum of 0, and maximum of 1000", function()
	local Before = StarterPlayer.CharacterJumpPower
	StarterPlayer.CharacterJumpPower = 2000
	local High = StarterPlayer.CharacterJumpPower
	StarterPlayer.CharacterJumpPower = -5
	local Low = StarterPlayer.CharacterJumpPower
	StarterPlayer.CharacterJumpPower = Before
	Eq(High, 2000, "above")
	Eq(Low, -5, "below")
end, { studio = "any number is kept, not the reference's 0 to 1000: 2000 and -5 read back as written, recording studio_players_defaults" })
Default("StarterPlayer.CharacterMaxSlopeAngle", "It defaults to 89", function()
	return StarterPlayer.CharacterMaxSlopeAngle
end, 89)
Default("StarterPlayer.CharacterUseJumpPower", "Defaults to true", function()
	return StarterPlayer.CharacterUseJumpPower
end, true)
Default("StarterPlayer.CharacterWalkSpeed", "with a default of 16", function()
	return StarterPlayer.CharacterWalkSpeed
end, 16)
Case("StarterPlayer.CreateDefaultPlayerModule", "When set to true (default), the PlayerModule injection point occurs at StarterPlayer", function()
	local Ok, Message = pcall(function()
		return (StarterPlayer :: any).CreateDefaultPlayerModule
	end)
	Eq(Ok, false, "reading it")
	Is(string.find(tostring(Message), "The current thread cannot read 'CreateDefaultPlayerModule' (lacking capability PluginOrOpenCloud)", 1, true) ~= nil, tostring(Message))
end, { studio = "a script may not read it (lacking capability PluginOrOpenCloud), recording docs_input_play_1" })
Default("StarterPlayer.DevCameraOcclusionMode", "The default value is Zoom (0)", function()
	return StarterPlayer.DevCameraOcclusionMode
end, Enum.DevCameraOcclusionMode.Zoom)
Default("StarterPlayer.HealthDisplayDistance", "This property is set to 100 studs by default", function()
	return StarterPlayer.HealthDisplayDistance
end, 100)
Default("StarterPlayer.NameDisplayDistance", "This property is set to 100 studs by default", function()
	return StarterPlayer.NameDisplayDistance
end, 100)
Default("StarterPlayer.LoadCharacterAppearance", "By default, this property is set to true", function()
	return StarterPlayer.LoadCharacterAppearance
end, true)

-- Humanoid
local function Humanoid(Name)
	return function()
		return (Instance.new("Humanoid") :: any)[Name]
	end
end
Default("Humanoid.BreakJointsOnDeath", "Defaults to true", Humanoid("BreakJointsOnDeath"), true)
Default("Humanoid.DisplayName", "By default, a new Humanoid will have the value of an empty string", Humanoid("DisplayName"), "")
Default("Humanoid.HealthDisplayType", "By default, this property is set to DisplayWhenDamaged", Humanoid("HealthDisplayType"), Enum.HumanoidHealthDisplayType.DisplayWhenDamaged)
Default("Humanoid.MaxSlopeAngle", "It defaults to 89", Humanoid("MaxSlopeAngle"), 89)
Default("Humanoid.RequiresNeck", "This property defaults to true", Humanoid("RequiresNeck"), true)
Default("Humanoid.UsesAvatarCollider", "Defaults to false", Humanoid("UsesAvatarCollider"), false)

-- GUI containers
Default("StarterGui.ScreenOrientation", "By default, this property is set to ScreenOrientation.Sensor", function()
	return StarterGui.ScreenOrientation
end, Enum.ScreenOrientation.LandscapeSensor, { studio = "LandscapeSensor, recording docs_input_play_1", covers = { "Enum.ScreenOrientation.LandscapeSensor" } })
Default("StarterGui.VirtualCursorMode", "The default value is VirtualCursorMode.Default", function()
	return select(2, pcall(function()
		return (StarterGui :: any).VirtualCursorMode
	end))
end, "The current thread cannot read 'VirtualCursorMode' (lacking capability PluginOrOpenCloud)", { studio = "a client's script cannot read it (lacking capability PluginOrOpenCloud), recording docs_input_play_5, made with our own automation tool" })

-- Sound
Default("Sound.Volume", "defaults to 0.5", function()
	return Instance.new("Sound").Volume
end, 0.5)
Clamped("Sound.Volume", "Can be set between 0 and 10", New_("Sound"), "Volume", 0, 10)
Default("SoundEffect.Enabled", "True by default", function()
	return Instance.new("EchoSoundEffect").Enabled
end, true)
Default("SoundEffect.Priority", "when Priority equals 0 (which is the default)", function()
	return Instance.new("EchoSoundEffect").Priority
end, 0)
Default("SoundService.DistanceFactor", "By default, this property is 3.33", function()
	return SoundService.DistanceFactor
end, 3.33)
Default("SoundService.DopplerScale", "By default, the value of this property is 1", function()
	return SoundService.DopplerScale
end, 1)
Default("SoundService.RespectFilteringEnabled", "Default is true, meaning filtering is enabled", function()
	return SoundService.RespectFilteringEnabled
end, false, { studio = "false, recording docs_input_play_1" })
Default("SoundService:GetListener", "By default, the listener is set to Workspace.CurrentCamera", function()
	return (SoundService:GetListener())
end, Enum.ListenerType.Camera)

-- Audio API
Default("AudioEmitter.DistanceAttenuationBounds", "Defaults to a NumberRange of [4, 10000]", function()
	return (Instance.new("AudioEmitter") :: any).DistanceAttenuationBounds
end, NumberRange.new(4, 10000))
Default("AudioEmitter.DistanceAttenuationMode", "Defaults to DistanceAttenuationMode.Custom", function()
	return (Instance.new("AudioEmitter") :: any).DistanceAttenuationMode
end, (Enum :: any).DistanceAttenuationMode.Custom)
Default("AudioEmitter.PositionType", "Defaults to EmitterPositionType.Parent", function()
	return (Instance.new("AudioEmitter") :: any).PositionType
end, (Enum :: any).EmitterPositionType.Parent)
Default("AudioListener.PositionType", "Defaults to ListenerPositionType.Parent", function()
	return (Instance.new("AudioListener") :: any).PositionType
end, (Enum :: any).ListenerPositionType.Parent)
for _, Class in { "AudioEmitter", "AudioListener" } do
	for _, Curve in { "Angle", "Distance" } do
		Default(Class .. ":Get" .. Curve .. "Attenuation", "This method returns an empty table if the default " .. Curve:lower() .. " attenuation curve is being used", function()
			local A = Instance.new(Class) :: any
			return next(A["Get" .. Curve .. "Attenuation"](A))
		end, nil)
	end
end
Default("Wire.SourceName", "The default value of this property is Output", function()
	return (Instance.new("Wire") :: any).SourceName
end, "Output")

-- Prompts and drag detectors
Default("ProximityPrompt.GamepadKeyCode", "Default is ButtonX", function()
	return Instance.new("ProximityPrompt").GamepadKeyCode
end, Enum.KeyCode.ButtonX)
Default("ProximityPrompt.KeyboardKeyCode", "Default is E", function()
	return Instance.new("ProximityPrompt").KeyboardKeyCode
end, Enum.KeyCode.E)
Default("ProximityPrompt.MaxIndicatorDistance", "The default is 0, which disables the indicator", function()
	return (Instance.new("ProximityPrompt") :: any).MaxIndicatorDistance
end, 0)
Default("ProximityPromptService.MaxIndicatorsVisible", "This property defaults to 16", function()
	return (game:GetService("ProximityPromptService") :: any).MaxIndicatorsVisible
end, 16)
Clamped("ProximityPromptService.MaxIndicatorsVisible", "and is clamped to the range [0, 64]", Service("ProximityPromptService"), "MaxIndicatorsVisible", 0, 64)
Default("DragDetector.ApplyAtCenterOfMass", "When false (default), constraint force is applied at the point the user clicks on", function()
	return Instance.new("DragDetector").ApplyAtCenterOfMass
end, false)
Default("DragDetector.PermissionPolicy", "Default is DragDetectorPermissionPolicy.Everybody", function()
	return Instance.new("DragDetector").PermissionPolicy
end, Enum.DragDetectorPermissionPolicy.Everybody)
Default("DragDetector.RunLocally", "If false (default), the client sends replicated signals to the server", function()
	return Instance.new("DragDetector").RunLocally
end, false)

-- Input actions
local function Binding(Name)
	return function()
		return (Instance.new("InputBinding") :: any)[Name]
	end
end
Default("InputBinding.ClampMagnitudeToOne", "Default is true", Binding("ClampMagnitudeToOne"), true)
Default("InputBinding.DisplayName", "When empty (the default), no custom name is provided", Binding("DisplayName"), "")
Default("InputBinding.PressedThreshold", "Default is 0.5", Binding("PressedThreshold"), 0.5)
Default("InputBinding.ReleasedThreshold", "Default is 0.2", Binding("ReleasedThreshold"), 0.2)
Default("InputBinding.ResponseCurve", "Default is 1, at which input is returned exactly as received", Binding("ResponseCurve"), 1)
Default("InputBinding.Type", "When set to InputBindingType.Automatic (default)", Binding("Type"), (Enum :: any).InputBindingType.Automatic)

-- Teleport and VR
Default("TeleportOptions.ForcePublicServer", "It defaults to false", function()
	return (Instance.new("TeleportOptions") :: any).ForcePublicServer
end, false)
Default("VRService.ControllerModels", "Defaults to VRControllerModelMode.Transparent", function()
	return (game:GetService("VRService") :: any).ControllerModels
end, (Enum :: any).VRControllerModelMode.Transparent)
Default("VRService.FadeOutViewOnCollision", "The default value is true", function()
	return (game:GetService("VRService") :: any).FadeOutViewOnCollision
end, true)
Default("VRService.LaserPointer", "Defaults to VRLaserPointerMode.Pointer", function()
	return (game:GetService("VRService") :: any).LaserPointer
end, (Enum :: any).VRLaserPointerMode.Pointer)

-- StarterPlayer: what a player who joins takes from it. `Join()` gives the local player what a joining player takes, again; the
-- values are put back after.
local function Joined(Page, Quote, PlayerName, Set, Want, Covers)
	local Name = Page:match("%.(.+)")
	Case(Page, Quote, function()
		local Starter, Me = StarterPlayer :: any, Player :: any
		local Before = {}
		for Property, Value in Set do
			Before[Property] = Starter[Property]
			Starter[Property] = Value
		end
		Join()
		local Got, Kept = Me[PlayerName], Starter[Name]
		for Property, Value in Before do
			Starter[Property] = Value
		end
		Join()
		Eq(Got, Want, `Player.{PlayerName} of a player who joins with StarterPlayer.{Name} {Show(Kept)}`)
		Is(Me[PlayerName] ~= Want, `Player.{PlayerName} differs at the defaults`)
	end, { line = debug.info(2, "l"), covers = Covers })
end
Joined("StarterPlayer.CameraMaxZoomDistance", "This property sets the default value of Player.CameraMaxZoomDistance for each player who joins the game", "CameraMaxZoomDistance", { CameraMaxZoomDistance = 40 }, 40, { "Player.CameraMaxZoomDistance" })
Joined("StarterPlayer.CameraMinZoomDistance", "This property sets the default value of Player.CameraMinZoomDistance for each player who joins the game", "CameraMinZoomDistance", { CameraMinZoomDistance = 12 }, 12, { "Player.CameraMinZoomDistance" })
Joined("StarterPlayer.EnableMouseLockOption", "This property sets the value of Player.DevEnableMouseLock", "DevEnableMouseLock", { EnableMouseLockOption = not StarterPlayer.EnableMouseLockOption }, not StarterPlayer.EnableMouseLockOption, { "Player.DevEnableMouseLock" })
Joined("StarterPlayer.DevComputerCameraMovementMode", "The default value of this property is determined by StarterPlayer.DevComputerCameraMovementMode", "DevComputerCameraMode", { DevComputerCameraMovementMode = Enum.DevComputerCameraMovementMode.Follow }, Enum.DevComputerCameraMovementMode.Follow, { "Player.DevComputerCameraMode", "Enum.DevComputerCameraMovementMode.Follow" })
Joined("StarterPlayer.DevComputerMovementMode", "The default value of this property is determined by StarterPlayer.DevComputerMovementMode", "DevComputerMovementMode", { DevComputerMovementMode = Enum.DevComputerMovementMode.Scriptable }, Enum.DevComputerMovementMode.Scriptable, { "Player.DevComputerMovementMode", "Enum.DevComputerMovementMode.Scriptable" })
Joined("StarterPlayer.DevTouchCameraMovementMode", "The default value of this property is determined by StarterPlayer.DevTouchCameraMovementMode", "DevTouchCameraMode", { DevTouchCameraMovementMode = Enum.DevTouchCameraMovementMode.Orbital }, Enum.DevTouchCameraMovementMode.Orbital, { "Player.DevTouchCameraMode", "Enum.DevTouchCameraMovementMode.Orbital" })
Joined("StarterPlayer.DevTouchMovementMode", "The default value of this property is determined by StarterPlayer.DevTouchMovementMode", "DevTouchMovementMode", { DevTouchMovementMode = Enum.DevTouchMovementMode.DynamicThumbstick }, Enum.DevTouchMovementMode.DynamicThumbstick, { "Player.DevTouchMovementMode", "Enum.DevTouchMovementMode.DynamicThumbstick" })
for _, Row in {
	{ "StarterPlayer.CameraMaxZoomDistance", "If this value is set to a lower value than StarterPlayer.CameraMinZoomDistance it will be increased to CameraMinZoomDistance", "CameraMaxZoomDistance", 3 },
	{ "StarterPlayer.CameraMinZoomDistance", "If this value is set to a higher value than StarterPlayer.CameraMaxZoomDistance it will be decreased to CameraMaxZoomDistance", "CameraMinZoomDistance", 80 },
} do
	local Page, Quote, Name, Value = Row[1], Row[2], Row[3], Row[4]
	Case(Page, Quote, function()
		local Starter = StarterPlayer :: any
		local Min, Max = Starter.CameraMinZoomDistance, Starter.CameraMaxZoomDistance
		Starter.CameraMaxZoomDistance = 60
		Starter.CameraMinZoomDistance = 20
		Starter[Name] = Value
		local Got = Starter[Name]
		Starter.CameraMinZoomDistance, Starter.CameraMaxZoomDistance = 0.5, Max
		Starter.CameraMinZoomDistance = Min
		Near(Got, if Value < 20 then 20 else 60, `{Name} set to {Value} between 20 and 60`)
	end, { line = debug.info(1, "l") })
end
