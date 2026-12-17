-- The audio API as Roblox's API reference states it (create.roblox.com/docs/reference/engine/classes/AudioPlayer,
-- /AudioEmitter, /AudioListener, /AudioDeviceOutput, /Wire, /SoundService, /SoundGroup, /Sound and
-- /docs/reference/engine/enums/DistanceAttenuationMode): a case per documented rule, the reference's sentence as its
-- quote. No case needs an audio asset: each checks pins, wires, curves, audibility and the properties a script sees.
local SoundService = game:GetService("SoundService")

-- A folder in the workspace for one case's instances
local function Stage()
	return New("Folder", { Name = "Audio" }, workspace)
end

local function Part(Parent, Position)
	return New("Part", { Anchored = true, Position = Position or Vector3.zero }, Parent)
end

-- A wire from `Source` to `Target`, in `Parent`
local function Wire(Parent, Source, Target, TargetName)
	local W = Instance.new("Wire") :: any
	W.SourceName = "Output"
	W.TargetName = TargetName or "Input"
	W.SourceInstance = Source
	W.TargetInstance = Target
	W.Parent = Parent
	return W
end

-- An emitter on a part at the origin and a listener on a part `Distance` studs along `Direction` (default -Z, the
-- emitter part's LookVector)
local function Pair(Distance, Direction)
	local S = Stage()
	local E = New("AudioEmitter", {}, Part(S)) :: any
	local L = New("AudioListener", {}, Part(S, (Direction or Vector3.new(0, 0, -1)) * Distance)) :: any
	return S, E, L
end

-- `Got` is the list `Want` (in any order)
local function SameList(Got, Want, What)
	Eq(#Got, #Want, (What or "list") .. " length")
	for _, Item in Want do
		Is(table.find(Got, Item) ~= nil, string.format("%s has %s", What or "list", tostring(Item)))
	end
end

-- `Got` maps the same keys to the same volumes as `Want`
local function SameCurve(Got, Want, What)
	local Count = 0
	for Key, Volume in Got do
		Count += 1
		Is(Want[Key] ~= nil, string.format("%s: unexpected key %s", What, tostring(Key)))
		Near(Volume, Want[Key], What .. " at " .. tostring(Key), 1e-4)
	end
	local Wanted = 0
	for _ in Want do
		Wanted += 1
	end
	Eq(Count, Wanted, What .. " keys")
end

-- Pins
for _, Row in {
	{ "AudioPlayer", {}, { "Output" }, "For AudioPlayer, there are none", "For AudioPlayer, this is Output only" },
	{ "AudioDeviceOutput", { "Input" }, {}, "For AudioDeviceOutput, this is Input only", "For AudioDeviceOutput, there are none" },
	{ "AudioEmitter", { "Input" }, {}, "For AudioEmitter, this is Input only", "For AudioEmitter, there are none" },
	{ "AudioListener", {}, { "Output" }, "For AudioListener, there are none", "For AudioListener, this is Output only" },
} do
	local Class, Inputs, Outputs, InQuote, OutQuote = Row[1], Row[2], Row[3], Row[4], Row[5]
	Case(Class .. ":GetInputPins", "Gets the list of pins that Wire can use in Wire.TargetName to connect to this instance. " .. InQuote, function()
		local A = Instance.new(Class) :: any
		SameList(A:GetInputPins(), Inputs, "input pins")
	end, { line = debug.info(1, "l") })
	Case(Class .. ":GetOutputPins", "Gets the list of pins that Wire can use in Wire.SourceName to connect to this instance. " .. OutQuote, function()
		local A = Instance.new(Class) :: any
		SameList(A:GetOutputPins(), Outputs, "output pins")
	end, { line = debug.info(1, "l") })
end

-- Wires
Case("AudioPlayer:GetConnectedWires", "Returns an array of Wires that are connected to the specified pin. AudioPlayer has one \"Output\" pin", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local O = New("AudioDeviceOutput", {}, S) :: any
	local Before = P:GetConnectedWires("Output")
	local W = Wire(S, P, O)
	Frames()
	local After = P:GetConnectedWires("Output")
	S:Destroy()
	SameList(Before, {}, "wires before")
	SameList(After, { W }, "wires after")
end)
Case("AudioDeviceOutput:GetConnectedWires", "Returns an array of Wires that are connected to the specified pin. AudioDeviceOutput has one \"Input\" pin", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local O = New("AudioDeviceOutput", {}, S) :: any
	local Before = O:GetConnectedWires("Input")
	local W = Wire(S, P, O)
	Frames()
	local After = O:GetConnectedWires("Input")
	S:Destroy()
	SameList(Before, {}, "wires before")
	SameList(After, { W }, "wires after")
end)
Case("AudioEmitter:GetConnectedWires", "Returns an array of Wires that are connected to the specified pin. AudioEmitter has one \"Input\" pin", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local E = New("AudioEmitter", {}, Part(S)) :: any
	local W = Wire(S, P, E)
	Frames()
	local After = E:GetConnectedWires("Input")
	S:Destroy()
	SameList(After, { W }, "wires")
end)
Case("AudioListener:GetConnectedWires", "Returns an array of Wires that are connected to the specified pin. AudioListener has one \"Output\" pin", function()
	local S = Stage()
	local L = New("AudioListener", {}, Part(S)) :: any
	local O = New("AudioDeviceOutput", {}, S) :: any
	local W = Wire(S, L, O)
	Frames()
	local After = L:GetConnectedWires("Output")
	S:Destroy()
	SameList(After, { W }, "wires")
end)
Case("Wire.Connected", "Denotes whether the Wire is connected, meaning its SourceInstance, TargetInstance, SourceName, and TargetName properties are all assigned, the corresponding pins exist", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local O = New("AudioDeviceOutput", {}, S) :: any
	local Fresh = (New("Wire", {}, S) :: any).Connected
	local W = Wire(S, P, O)
	Frames()
	local Joined = W.Connected
	S:Destroy()
	Eq(Fresh, false, "a new wire")
	Eq(Joined, true, "a wire from an AudioPlayer's Output to an AudioDeviceOutput's Input")
end, { covers = { "Wire.SourceInstance", "Wire.TargetInstance", "Wire.TargetName" } })
Case("Wire.Connected", "the corresponding SourceName and TargetName pins exist on SourceInstance and TargetInstance respectively", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local O = New("AudioDeviceOutput", {}, S) :: any
	local NoPin = Wire(S, P, O, "Sidechain")
	local Backwards = Wire(S, O, P)
	Frames()
	local A, B = NoPin.Connected, Backwards.Connected
	S:Destroy()
	Eq(A, false, "TargetName Sidechain, which AudioDeviceOutput has not")
	Eq(B, false, "from an AudioDeviceOutput (no Output pin) to an AudioPlayer (no Input pin)")
end, { covers = { "Wire.TargetName", "Wire.SourceInstance", "Wire.TargetInstance" } })
Case("Wire.Connected", "its SourceInstance, TargetInstance, SourceName, and TargetName properties are all assigned", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local O = New("AudioDeviceOutput", {}, S) :: any
	local W = Wire(S, P, O)
	Frames()
	W.SourceInstance = nil
	Frames()
	local Cut = W.Connected
	S:Destroy()
	Eq(Cut, false, "after SourceInstance is set to nil")
end, { covers = { "Wire.SourceInstance" } })
Case("Wire.Connected", "and the connection does not result in a cyclic processing graph", function()
	local S = Stage()
	local A = New("AudioFader", {}, S) :: any
	local B = New("AudioFader", {}, S) :: any
	local AB = Wire(S, A, B)
	local BA = Wire(S, B, A)
	Frames()
	local Both = AB.Connected and BA.Connected
	S:Destroy()
	Eq(Both, false, "two faders wired into each other both connected")
end)

-- WiringChanged: (connected, pin, wire, instance)
for _, Row in {
	{ "AudioPlayer", "Output", "source" },
	{ "AudioDeviceOutput", "Input", "target" },
	{ "AudioEmitter", "Input", "target" },
	{ "AudioListener", "Output", "source" },
} do
	local Class, Pin, Side = Row[1], Row[2], Row[3]
	Case(Class .. ".WiringChanged", "Event that fires after a Wire becomes connected or disconnected, and that Wire is now or was previously connected to a pin on the " .. Class .. " and to some other wirable instance", function()
		local S = Stage()
		local A = New(Class, {}, if Class == "AudioEmitter" or Class == "AudioListener" then Part(S) else S) :: any
		local Other = New(if Side == "source" then "AudioDeviceOutput" else "AudioPlayer", {}, S) :: any
		local Seen = Log(A.WiringChanged, {})
		local W = if Side == "source" then Wire(S, A, Other) else Wire(S, Other, A)
		Frames()
		W.Parent = nil
		W.SourceInstance = nil
		Frames()
		S:Destroy()
		Eq(#Seen, 2, "WiringChanged events")
		Eq(Seen[1][1], true, "the first event's connected")
		Eq(Seen[1][2], Pin, "the first event's pin")
		Eq(Seen[1][3], W, "the first event's wire")
		Eq(Seen[1][4], Other, "the first event's instance")
		Eq(Seen[2][1], false, "the second event's connected")
	end, { line = debug.info(1, "l") })
end

-- Attenuation curves
for _, Class in { "AudioEmitter", "AudioListener" } do
	for _, Row in { { "Distance", { [0] = 1, [10] = 0.5, [20] = 0 } }, { "Angle", { [0] = 1, [90] = 0.25, [180] = 0 } } } do
		local Curve, Points = Row[1], Row[2]
		Case(Class .. ":Set" .. Curve .. "Attenuation", "Sets a volume-over-" .. Curve:lower() .. " curve ... The curve is represented by a table mapping " .. Curve:lower() .. " keys to volume values", function()
			local A = Instance.new(Class) :: any
			A["Set" .. Curve .. "Attenuation"](A, Points)
			SameCurve(A["Get" .. Curve .. "Attenuation"](A), Points, "Get" .. Curve .. "Attenuation")
		end, { line = debug.info(1, "l"), covers = { Class .. ":Get" .. Curve .. "Attenuation" } })
		Case(Class .. ":Set" .. Curve .. "Attenuation", "If the table is empty or nil, the " .. Class .. " defaults to using", function()
			local A = Instance.new(Class) :: any
			A["Set" .. Curve .. "Attenuation"](A, Points)
			A["Set" .. Curve .. "Attenuation"](A, {})
			local Empty = next(A["Get" .. Curve .. "Attenuation"](A))
			A["Set" .. Curve .. "Attenuation"](A, Points)
			A["Set" .. Curve .. "Attenuation"](A, nil)
			local Nil = next(A["Get" .. Curve .. "Attenuation"](A))
			Eq(Empty, nil, "a key after setting {}")
			Eq(Nil, nil, "a key after setting nil")
		end, { line = debug.info(1, "l"), covers = { Class .. ":Get" .. Curve .. "Attenuation" } })
	end
end

-- Audibility: the emitter's distance curve, angle curve and the listener's curves multiplied
local function Audibility(Distance, Direction, Setup)
	local S, E, L = Pair(Distance, Direction)
	Setup(E, L)
	Frames()
	local Got = E:GetAudibilityFor(L)
	S:Destroy()
	return Got
end
local function Heard(Page, Quote, Distance, Want, Setup, Options)
	local Opts = table.clone(Options or {})
	Opts.line = debug.info(2, "l")
	Case(Page, Quote, function()
		Near(Audibility(Distance, nil, Setup), Want, string.format("audibility at %g studs", Distance))
	end, Opts)
end
Heard("AudioEmitter:SetDistanceAttenuation", "determined by linearly interpolating between the volume levels for the points on the curve whose distance values are directly above and below d", 5, 0.5, function(E)
	E:SetDistanceAttenuation({ [0] = 1, [10] = 0 })
end, { covers = { "AudioEmitter:GetAudibilityFor" } })
Heard("AudioEmitter:SetDistanceAttenuation", "If there is either no point below d or no point above d, the volume level of the other point is chosen", 1, 0.8, function(E)
	E:SetDistanceAttenuation({ [2] = 0.8, [4] = 0.4 })
end, { covers = { "AudioEmitter:GetAudibilityFor" } })
Heard("AudioEmitter:SetDistanceAttenuation", "beyond its left and right endpoints the curve extends outward infinitely at their respective volume levels", 50, 0.4, function(E)
	E:SetDistanceAttenuation({ [2] = 0.8, [4] = 0.4 })
end, { covers = { "AudioEmitter:GetAudibilityFor" } })
Heard("AudioEmitter.DistanceAttenuationMode", "When set to any value other than Custom, DistanceAttenuationBounds defines the minimum and maximum distances for the rolloff, and the custom curve set by SetDistanceAttenuation() is ignored", 2, 1, function(E)
	E:SetDistanceAttenuation({ [0] = 0 })
	E.DistanceAttenuationMode = Enum.DistanceAttenuationMode.Linear
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter:SetDistanceAttenuation" } })
Heard("AudioEmitter.DistanceAttenuationBounds", "The emitter is at full volume when a AudioListener is within the minimum distance", 2, 1, function(E)
	E.DistanceAttenuationMode = Enum.DistanceAttenuationMode.Inverse
	E.DistanceAttenuationBounds = NumberRange.new(4, 24)
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter.DistanceAttenuationMode" } })
Heard("AudioEmitter.DistanceAttenuationBounds", "and fully attenuated at or beyond the maximum distance", 30, 0, function(E)
	E.DistanceAttenuationMode = Enum.DistanceAttenuationMode.Linear
	E.DistanceAttenuationBounds = NumberRange.new(4, 24)
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter.DistanceAttenuationMode" } })
Heard("AudioEmitter.DistanceAttenuationMode", "Linear: This is done by computing (maxDistance - distance) / (maxDistance - minDistance)", 14, 0.5, function(E)
	E.DistanceAttenuationMode = Enum.DistanceAttenuationMode.Linear
	E.DistanceAttenuationBounds = NumberRange.new(4, 24)
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter.DistanceAttenuationBounds" } })
Heard("AudioEmitter.DistanceAttenuationMode", "LinearSquared: This is done by squaring the formula used to determine the volume when using Linear", 14, 0.25, function(E)
	E.DistanceAttenuationMode = Enum.DistanceAttenuationMode.LinearSquared
	E.DistanceAttenuationBounds = NumberRange.new(4, 24)
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter.DistanceAttenuationBounds" } })
Heard("AudioEmitter.DistanceAttenuationMode", "Inverse: This is done by computing (minDistance/distance)", 8, 0.5, function(E)
	E.DistanceAttenuationMode = Enum.DistanceAttenuationMode.Inverse
	E.DistanceAttenuationBounds = NumberRange.new(4, 10000)
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter.DistanceAttenuationBounds" } })
Heard("AudioEmitter.DistanceAttenuationMode", "InverseTapered: This is done by taking the lesser of these two curves (near the lower bound, Inverse)", 8, 0.5, function(E)
	E.DistanceAttenuationMode = Enum.DistanceAttenuationMode.InverseTapered
	E.DistanceAttenuationBounds = NumberRange.new(4, 24)
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter.DistanceAttenuationBounds" } })
Heard("AudioEmitter.DistanceAttenuationMode", "InverseTapered: This is done by taking the lesser of these two curves, such that the curve tapers to silence at the maximum distance", 20, 0.04, function(E)
	E.DistanceAttenuationMode = Enum.DistanceAttenuationMode.InverseTapered
	E.DistanceAttenuationBounds = NumberRange.new(4, 24)
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter.DistanceAttenuationBounds" } })
Case("AudioEmitter:SetAngleAttenuation", "based on the angle between them and the LookVector associated with the AudioEmitter ... determined by linearly interpolating", function()
	local function Set(E)
		E:SetDistanceAttenuation({ [0] = 1 })
		E:SetAngleAttenuation({ [0] = 1, [180] = 0 })
	end
	Near(Audibility(5, Vector3.new(0, 0, -1), Set), 1, "a listener along the LookVector")
	Near(Audibility(5, Vector3.new(1, 0, 0), Set), 0.5, "a listener at 90 degrees")
	Near(Audibility(5, Vector3.new(0, 0, 1), Set), 0, "a listener behind")
end, { covers = { "AudioEmitter:GetAudibilityFor" } })
Heard("AudioListener:SetAngleAttenuation", "This volume will be multiplied with the volumes from all other attenuation curves (including the ones on the sending AudioEmitter) to obtain the final audibility", 5, 0.25, function(E, L)
	E:SetDistanceAttenuation({ [0] = 1 })
	E:SetAngleAttenuation({ [0] = 0.5 })
	L:SetAngleAttenuation({ [0] = 0.5 })
end, { covers = { "AudioEmitter:GetAudibilityFor", "AudioEmitter:SetAngleAttenuation" } })
Case("AudioListener:SetDistanceAttenuation", "Sets a volume-over-distance curve that affects how loudly the AudioListener will hear any AudioEmitters, based on the distance between them", function()
	local S, E, L = Pair(5)
	E:SetDistanceAttenuation({ [0] = 1 })
	L:SetDistanceAttenuation({ [0] = 1, [10] = 0 })
	Frames()
	local Got = L:GetAudibilityFor(E)
	S:Destroy()
	Near(Got, 0.5, "audibility at 5 studs")
end, { covers = { "AudioListener:GetAudibilityFor" } })
Case("AudioEmitter:GetAudibilityFor", "The resulting volume, ranging from 0 to 1, accounts for distance and angle attenuation on both the emitter and listener", function()
	local S, E, L = Pair(3)
	Frames()
	local A, B = E:GetAudibilityFor(L), L:GetAudibilityFor(E)
	S:Destroy()
	Is(type(A) == "number" and A >= 0 and A <= 1, "AudioEmitter:GetAudibilityFor is in [0, 1]: " .. tostring(A))
	Is(type(B) == "number" and B >= 0 and B <= 1, "AudioListener:GetAudibilityFor is in [0, 1]: " .. tostring(B))
end, { covers = { "AudioListener:GetAudibilityFor" } })

-- Positions
Case("AudioEmitter.PositionInstance", "this property determines which Instance will be used to determine the position of spatial audio emitted by the AudioEmitter", function()
	local S, E, L = Pair(0)
	E:SetDistanceAttenuation({ [0] = 1, [10] = 0 })
	E.PositionType = Enum.EmitterPositionType.Instance
	E.PositionInstance = Part(S, Vector3.new(0, 0, -5))
	Frames()
	local Got = E:GetAudibilityFor(L)
	S:Destroy()
	Near(Got, 0.5, "audibility with the emitter placed 5 studs from the listener")
end, { known = "r-interface's AudioEmitter ignores PositionType Instance: GetAudibilityFor measures from its parent part, not PositionInstance", covers = { "AudioEmitter.PositionType", "AudioEmitter:GetAudibilityFor" } })
Case("AudioEmitter.PositionInstance", "If set to an instance without a position or nil, the AudioEmitter will not be heard", function()
	local S, E, L = Pair(1)
	E.PositionType = Enum.EmitterPositionType.Instance
	E.PositionInstance = nil
	Frames()
	local Nil = E:GetAudibilityFor(L)
	E.PositionInstance = New("Folder", {}, S)
	Frames()
	local Folder = E:GetAudibilityFor(L)
	S:Destroy()
	Eq(Nil, 0, "audibility with PositionInstance nil")
	Eq(Folder, 0, "audibility with PositionInstance a Folder")
end, { known = "r-interface's AudioEmitter with PositionType Instance and no PositionInstance is still heard at full volume from its parent part", covers = { "AudioEmitter.PositionType", "AudioEmitter:GetAudibilityFor" } })
Case("AudioListener.PositionInstance", "If set to an instance without a position or nil, the AudioListener will not hear anything", function()
	local S, E, L = Pair(1)
	L.PositionType = Enum.ListenerPositionType.Instance
	L.PositionInstance = nil
	Frames()
	local Got = L:GetAudibilityFor(E)
	S:Destroy()
	Eq(Got, 0, "audibility with PositionInstance nil")
end, { known = "r-interface's AudioListener with PositionType Instance and no PositionInstance still hears at full volume from its parent part", covers = { "AudioListener.PositionType", "AudioListener:GetAudibilityFor" } })
Case("AudioListener.PositionInstance", "this property determines which Instance will be used to determine the position of the AudioListener", function()
	local S, E, L = Pair(0)
	E:SetDistanceAttenuation({ [0] = 1, [10] = 0 })
	L.PositionType = Enum.ListenerPositionType.Instance
	L.PositionInstance = Part(S, Vector3.new(0, 0, -5))
	Frames()
	local Got = L:GetAudibilityFor(E)
	S:Destroy()
	Near(Got, 0.5, "audibility with the listener placed 5 studs from the emitter")
end, { known = "r-interface's AudioListener ignores PositionType Instance: GetAudibilityFor measures from its parent part, not PositionInstance", covers = { "AudioListener.PositionType", "AudioListener:GetAudibilityFor" } })
Case("AudioEmitter:GetAudibilityFor", "If the parent is not one of these classes, the AudioEmitter is effectively silent", function()
	local S = Stage()
	local E = New("AudioEmitter", {}, New("Folder", {}, S)) :: any
	local L = New("AudioListener", {}, Part(S, Vector3.new(0, 0, -1))) :: any
	Frames()
	local Got = E:GetAudibilityFor(L)
	S:Destroy()
	Eq(Got, 0, "audibility of an emitter in a Folder")
end)
Case("AudioListener:GetAudibilityFor", "If the parent is not one of these classes, the AudioListener effectively hears nothing", function()
	local S = Stage()
	local E = New("AudioEmitter", {}, Part(S)) :: any
	local L = New("AudioListener", {}, New("Folder", {}, S)) :: any
	Frames()
	local Got = L:GetAudibilityFor(E)
	S:Destroy()
	Eq(Got, 0, "audibility for a listener in a Folder")
end)

-- Interaction groups
Case("AudioEmitter:GetInteractingListeners", "Returns an array of AudioListeners that share an AudioInteractionGroup with the emitter", function()
	local S, E, L = Pair(1)
	local Other = New("AudioListener", {}, Part(S)) :: any
	E.AudioInteractionGroup = "Room"
	L.AudioInteractionGroup = "Room"
	Other.AudioInteractionGroup = "Hall"
	Frames()
	local Got = E:GetInteractingListeners()
	S:Destroy()
	SameList(Got, { L }, "interacting listeners")
end, { covers = { "AudioEmitter.AudioInteractionGroup", "AudioListener.AudioInteractionGroup" } })
Case("AudioListener:GetInteractingEmitters", "Returns an array of AudioEmitters that share an AudioInteractionGroup with the listener", function()
	local S, E, L = Pair(1)
	local Other = New("AudioEmitter", {}, Part(S)) :: any
	E.AudioInteractionGroup = "Room"
	L.AudioInteractionGroup = "Room"
	Other.AudioInteractionGroup = "Hall"
	Frames()
	local Got = L:GetInteractingEmitters()
	S:Destroy()
	SameList(Got, { E }, "interacting emitters")
end, { covers = { "AudioEmitter.AudioInteractionGroup", "AudioListener.AudioInteractionGroup" } })

-- AudioPlayer
for _, Row in { { "Volume", 0, 10, "Ranges from 0 to 10" }, { "PlaybackSpeed", 0, 20, "Ranges from 0 to 20" } } do
	local Name, Low, High, Quote = Row[1], Row[2], Row[3], Row[4]
	Case("AudioPlayer." .. Name, Quote, function()
		local P = Instance.new("AudioPlayer") :: any
		P[Name] = High + 1000
		Eq(P[Name], High, "above")
		P[Name] = Low - 1000
		Eq(P[Name], Low, "below")
	end, { line = debug.info(1, "l") })
end
Case("SoundGroup.Volume", "The volume multiplier applied to Sounds which belong to the SoundGroup. Value can range from 0 to 10", function()
	local G = Instance.new("SoundGroup")
	G.Volume = 1010
	Eq(G.Volume, 10, "above")
	G.Volume = -1000
	Eq(G.Volume, 0, "below")
end)
Case("AudioPlayer.IsPlaying", "This property is read-only, but replicates. To play and stop an AudioPlayer at runtime, use the Play() and Stop() methods", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local Ok = pcall(function()
		P.IsPlaying = true
	end)
	P:Play()
	local Playing = P.IsPlaying
	P:Stop()
	local Stopped = P.IsPlaying
	S:Destroy()
	Is(not Ok, "setting IsPlaying errors")
	Eq(Playing, true, "IsPlaying after Play()")
	Eq(Stopped, false, "IsPlaying after Stop()")
end, { covers = { "AudioPlayer:Play", "AudioPlayer:Stop" } })
Case("AudioPlayer.IsReady", "Denotes whether this AudioPlayer is loaded, buffered, and ready to play", function()
	local P = Instance.new("AudioPlayer") :: any
	Eq(P.IsReady, false, "IsReady with no asset")
end)
Case("AudioPlayer:Cancel", "Returns false if the action has already occurred, was never scheduled, or the supplied actionId does not correspond to a pending action", function()
	local P = Instance.new("AudioPlayer") :: any
	Eq(P:Cancel(123456789), false, "Cancel of an id never scheduled")
end)
Case("AudioPlayer:Cancel", "Passing that actionId to this method prevents the scheduled action from taking effect. Returns true if the pending action was found and successfully cancelled", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local Id = P:Play(SoundService:GetMixerTime() + 1000)
	local First = P:Cancel(Id)
	local Second = P:Cancel(Id)
	S:Destroy()
	Is(Id ~= nil, "Play(atTime) returns an id")
	Eq(First, true, "the first Cancel")
	Eq(Second, false, "a second Cancel of the same id")
end, { covers = { "AudioPlayer:Play", "SoundService:GetMixerTime" } })
Case("AudioPlayer:Stop", "When atTime is provided, the action is scheduled against GetMixerTime() ... a unique ID, which can be passed to Cancel()", function()
	local S = Stage()
	local P = New("AudioPlayer", {}, S) :: any
	local Id = P:Stop(SoundService:GetMixerTime() + 1000)
	local Cancelled = P:Cancel(Id)
	S:Destroy()
	Is(Id ~= nil, "Stop(atTime) returns an id")
	Eq(Cancelled, true, "Cancel of the scheduled Stop")
end, { covers = { "AudioPlayer:Cancel", "SoundService:GetMixerTime" } })
Case("AudioDeviceOutput.Player", "An optional Player who is intended to hear the connected audio streams. If left unspecified, the streams are heard by everyone", function()
	Eq((Instance.new("AudioDeviceOutput") :: any).Player, nil, "Player of a new AudioDeviceOutput")
end)

-- SoundService and Sound
Case("SoundService:GetMixerTime", "Returns a number in seconds that increases as the audio engine produces output ... it is stable, sample-accurate, and monotonically increasing", function()
	local A = SoundService:GetMixerTime()
	Frames(10)
	local B = SoundService:GetMixerTime()
	Is(type(A) == "number", "GetMixerTime returns a number")
	Is(B >= A, string.format("GetMixerTime does not go back: %s then %s", tostring(A), tostring(B)))
end)
for _, Row in {
	{ Enum.ListenerType.CFrame, "Returns the CFrame used in SetListener()" },
	{ Enum.ListenerType.ObjectPosition, "Returns the BasePart used in SetListener()" },
	{ Enum.ListenerType.ObjectCFrame, "Returns the BasePart used in SetListener()" },
} do
	local Type, Quote = Row[1], Row[2]
	Case("SoundService:SetListener", "GetListener: the first result is the listener's ListenerType and the second result is dependent on that type. " .. Type.Name .. ": " .. Quote, function()
		local S = Stage()
		local Object = if Type == Enum.ListenerType.CFrame then CFrame.new(1, 2, 3) else Part(S, Vector3.new(1, 2, 3))
		SoundService:SetListener(Type, Object)
		local GotType, GotObject = SoundService:GetListener()
		SoundService:SetListener(Enum.ListenerType.Camera)
		S:Destroy()
		Eq(GotType, Type, "the listener type")
		Eq(GotObject, Object, "the listener object")
	end, { line = debug.info(1, "l"), covers = { "SoundService:GetListener" } })
end
Case("Sound.IsLoaded", "This property is true when the Sound has loaded from Roblox servers and is ready to play", function()
	local S = New("Sound", {}, workspace)
	local Loaded = S.IsLoaded
	S:Destroy()
	Eq(Loaded, false, "IsLoaded of a Sound with no SoundId")
end)
Case("Sound.PlaybackLoudness", "A number between 0 and 1000 indicating how loud the Sound is currently playing back", function()
	local S = New("Sound", {}, workspace)
	S:Play()
	Frames()
	local Got = S.PlaybackLoudness
	S:Destroy()
	Is(type(Got) == "number" and Got >= 0 and Got <= 1000, "PlaybackLoudness is in [0, 1000]: " .. tostring(Got))
end)
