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
end, { known = "r-interface sets CameraSubject to nil instead of keeping the previous subject" })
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
Default("Players.UseStrafingAnimations", "Defaults to false", function()
	return (Players :: any).UseStrafingAnimations
end, false, { known = "r-interface refuses to read UseStrafingAnimations from a script (needs PluginOrOpenCloud); the reference lists its read security as None" })
Default("Player.CameraMode", "This property sets the player's camera mode, defaulting to third person (CameraMode.Classic)", function()
	return Player.CameraMode
end, Enum.CameraMode.Classic)
Default("Player.DevCameraOcclusionMode", "The default value is Zoom", function()
	return Player.DevCameraOcclusionMode
end, Enum.DevCameraOcclusionMode.Zoom)
Default("Player.AgeChecked", "The default value is AgeCheckStatus.Unchecked", function()
	return (Player :: any).AgeChecked
end, (Enum :: any).AgeCheckStatus.Unchecked)
for _, Pair in {
	{ "CameraMaxZoomDistance", "CameraMaxZoomDistance", "r-interface's local player has CameraMaxZoomDistance 0, not StarterPlayer's 400" },
	{ "CameraMinZoomDistance", "CameraMinZoomDistance", "r-interface's local player has CameraMinZoomDistance 0, not StarterPlayer's 0.5" },
	{ "DevComputerCameraMode", "DevComputerCameraMovementMode" },
	{ "DevComputerMovementMode", "DevComputerMovementMode" },
	{ "DevTouchCameraMode", "DevTouchCameraMovementMode" },
	{ "DevTouchMovementMode", "DevTouchMovementMode" },
	{ "DevEnableMouseLock", "EnableMouseLockOption", "r-interface's local player has DevEnableMouseLock false, not StarterPlayer's true" },
	{ "HealthDisplayDistance", "HealthDisplayDistance", "r-interface's local player has HealthDisplayDistance 0, not StarterPlayer's 100" },
	{ "NameDisplayDistance", "NameDisplayDistance", "r-interface's local player has NameDisplayDistance 0, not StarterPlayer's 100" },
	{ "CanLoadCharacterAppearance", "LoadCharacterAppearance" },
} do
	Default("Player." .. Pair[1], "The default value of this property is set by StarterPlayer." .. Pair[2], function()
		return (Player :: any)[Pair[1]]
	end, (StarterPlayer :: any)[Pair[2]], { known = Pair[3] })
end
Default("Player.CharacterAppearanceId", "By default, this property is the UserId", function()
	return Player.CharacterAppearanceId
end, Player.UserId, { known = "r-interface's local player has CharacterAppearanceId 0, not its UserId" })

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
	StarterPlayer.CharacterJumpPower = 5000
	local High = StarterPlayer.CharacterJumpPower
	StarterPlayer.CharacterJumpPower = -5
	local Low = StarterPlayer.CharacterJumpPower
	StarterPlayer.CharacterJumpPower = Before
	Eq(High, 1000, "above")
	Eq(Low, 0, "below")
end, { known = "r-interface does not clamp StarterPlayer.CharacterJumpPower: 5000 stays 5000" })
Default("StarterPlayer.CharacterMaxSlopeAngle", "It defaults to 89", function()
	return StarterPlayer.CharacterMaxSlopeAngle
end, 89)
Default("StarterPlayer.CharacterUseJumpPower", "Defaults to true", function()
	return StarterPlayer.CharacterUseJumpPower
end, true)
Default("StarterPlayer.CharacterWalkSpeed", "with a default of 16", function()
	return StarterPlayer.CharacterWalkSpeed
end, 16)
Default("StarterPlayer.CreateDefaultPlayerModule", "When set to true (default), the PlayerModule injection point occurs at StarterPlayer", function()
	return (StarterPlayer :: any).CreateDefaultPlayerModule
end, true, { known = "r-interface refuses to read CreateDefaultPlayerModule from a script (needs PluginOrOpenCloud); the reference lists its read security as None" })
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
end, Enum.ScreenOrientation.Sensor, { known = "r-interface's StarterGui.ScreenOrientation defaults to LandscapeSensor, not Sensor" })
Default("StarterGui.VirtualCursorMode", "The default value is VirtualCursorMode.Default", function()
	return (StarterGui :: any).VirtualCursorMode
end, (Enum :: any).VirtualCursorMode.Default, { known = "r-interface has no StarterGui.VirtualCursorMode" })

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
end, true, { known = "r-interface's SoundService.RespectFilteringEnabled defaults to false" })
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
Clamped("ProximityPromptService.MaxIndicatorsVisible", "and is clamped to the range [0, 64]", Service("ProximityPromptService"), "MaxIndicatorsVisible", 0, 64, { known = "r-interface does not clamp MaxIndicatorsVisible: 1064 stays 1064" })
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
end, false, { known = "r-interface has no TeleportOptions.ForcePublicServer" })
Default("VRService.ControllerModels", "Defaults to VRControllerModelMode.Transparent", function()
	return (game:GetService("VRService") :: any).ControllerModels
end, (Enum :: any).VRControllerModelMode.Transparent)
Default("VRService.FadeOutViewOnCollision", "The default value is true", function()
	return (game:GetService("VRService") :: any).FadeOutViewOnCollision
end, true)
Default("VRService.LaserPointer", "Defaults to VRLaserPointerMode.Pointer", function()
	return (game:GetService("VRService") :: any).LaserPointer
end, (Enum :: any).VRLaserPointerMode.Pointer)
