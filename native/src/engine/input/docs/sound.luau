-- Sound playback state as Roblox's API reference states it (create.roblox.com/docs/reference/engine/classes/Sound): a
-- case per documented rule, the reference's sentence as its quote. Each checks the properties and events a script sees, or
-- what the engine tells a mixer to play and where from (docs_tests.rs TakeHeard, HeardFrom). TONE is 3 s of silence the
-- harness makes.
local SoundService = game:GetService("SoundService")
local TONE = "rbxassetid://9200000001"

local function Sound()
	return New("Sound", { Name = "Case" }, workspace)
end

Case("Sound.IsPaused", "it can return true if a sound has been paused using Pause(), if it has been stopped using Stop(), or the sound has never been played", function()
	local S = Sound()
	local Never = S.IsPaused
	S:Play()
	S:Pause()
	local Paused = S.IsPaused
	S:Play()
	S:Stop()
	local Stopped = S.IsPaused
	S:Destroy()
	Eq(Never, true, "never played")
	Eq(Paused, true, "paused")
	Eq(Stopped, true, "stopped")
end)
Case("Sound.IsPlaying", "As IsPlaying is read-only, it cannot be used to play the sound", function()
	local S = Sound()
	local Ok = pcall(function()
		(S :: any).IsPlaying = true
	end)
	S:Destroy()
	Is(not Ok, "setting IsPlaying errors")
end, { covers = { "Sound.IsPaused" } })
Case("Sound.TimeLength", "If the Sound is not loaded, this value will be 0", function()
	local S = Sound()
	local Got = S.TimeLength
	S:Destroy()
	Eq(Got, 0)
end)
Case("Sound:Play", "This method plays the Sound and sets TimePosition to the last value set by a script (or 0 if it has not been set), then sets Playing to true", function()
	local S = Sound()
	S:Play()
	local Fresh, FreshPlaying = S.TimePosition, S.Playing
	S:Stop()
	S.TimePosition = 1.5
	S:Play()
	local Set = S.TimePosition
	S:Destroy()
	Eq(FreshPlaying, true, "Playing")
	Eq(Fresh, 0, "TimePosition with none set")
	Near(Set, 1.5, "TimePosition set by a script")
end, { covers = { "Sound.Playing", "Sound.TimePosition" } })
Case("Sound:Stop", "This method stops the Sound and sets Playing to false, then sets TimePosition to 0", function()
	local S = Sound()
	S.TimePosition = 2
	S:Play()
	S:Stop()
	local Playing, Position = S.Playing, S.TimePosition
	S:Destroy()
	Eq(Playing, false, "Playing")
	Eq(Position, 0, "TimePosition")
end)
Case("Sound:Pause", "This method pauses playback of the Sound if it is playing, setting Playing to false. Unlike Stop(), it does not reset TimePosition", function()
	local S = Sound()
	S.TimePosition = 2
	S:Play()
	S:Pause()
	local Playing, Position = S.Playing, S.TimePosition
	S:Destroy()
	Eq(Playing, false, "Playing")
	Near(Position, 2, "TimePosition")
end)
Case("Sound:Resume", "This method resumes the Sound and sets Playing to true. Does not alter TimePosition", function()
	local S = Sound()
	S.TimePosition = 2
	S:Play()
	S:Pause()
	S:Resume()
	local Playing, Position = S.Playing, S.TimePosition
	S:Destroy()
	Eq(Playing, true, "Playing")
	Near(Position, 2, "TimePosition")
end)
Case("Sound.Playing", "when Playing is set to false, the TimePosition property of the sound will not reset", function()
	local S = Sound()
	S.TimePosition = 3
	S.Playing = true
	S.Playing = false
	local Position = S.TimePosition
	S:Destroy()
	Near(Position, 3, "TimePosition")
end)
Case("Sound.Played", "Fires whenever the Sound is played using Play()", function()
	local S = Sound()
	local Seen = Log(S.Played, {}, "Played")
	S:Play()
	Frames()
	S:Destroy()
	Eq(#Seen, 1, "Played events")
end)
Case("Sound.Paused", "Fires whenever the Sound is paused using Pause()", function()
	local S = Sound()
	local Seen = Log(S.Paused, {}, "Paused")
	S:Play()
	S:Pause()
	Frames()
	S:Destroy()
	Eq(#Seen, 1, "Paused events")
end)
Case("Sound.Resumed", "Fires when the Sound is resumed using Resume()", function()
	local S = Sound()
	local Seen = Log(S.Resumed, {}, "Resumed")
	S:Play()
	S:Pause()
	S:Resume()
	Frames()
	S:Destroy()
	Eq(#Seen, 1, "Resumed events")
end)
Case("Sound.Stopped", "Fires when the Sound is stopped through using Stop()", function()
	local S = Sound()
	local Seen = Log(S.Stopped, {}, "Stopped")
	S:Play()
	S:Stop()
	Frames()
	S:Destroy()
	Eq(#Seen, 1, "Stopped events")
end)
Case("Sound.Stopped", "Destroying a sound while it is playing will not cause this event to fire", function()
	local S = Sound()
	local Seen = Log(S.Stopped, {}, "Stopped")
	S:Play()
	S:Destroy()
	Frames()
	Eq(#Seen, 0, "Stopped events")
end)
Case("Sound.Ended", "This event will also not fire when the sound is stopped before playback has completed", function()
	local S = Sound()
	local Seen = Log(S.Ended, {}, "Ended")
	S:Play()
	S:Stop()
	Frames()
	S:Destroy()
	Eq(#Seen, 0, "Ended events")
end)

-- A loaded Sound of the 3 s asset
local function Tone(Props, Parent)
	local S = New("Sound", { SoundId = TONE, Name = "Tone" }) :: any
	for Name, Value in Props or {} do
		S[Name] = Value
	end
	S.Parent = Parent or workspace
	Frames(2)
	return S
end
-- `S` played from `From` (a TimePosition a script wrote) for `Count` frames of 1/60 s: its TimePosition then
local function After(S, From, Count)
	S.TimePosition = From
	S:Play()
	Frames(Count)
	return S.TimePosition
end
-- What a mixer was told of `S` since the last call, of the kind `What`
local function Told(S, What)
	local Rows = {}
	for _, Row in TakeHeard() do
		if Row.Sound == S and Row.What == What then
			table.insert(Rows, Row)
		end
	end
	return Rows
end
local Range = NumberRange.new
-- (two frames: the one a change lands in and the one a read sees)
local SLACK = 0.035

Case("Sound.SoundId", "This property is the content ID of the sound file to associate with the Sound", function()
	local S = Tone()
	local Loaded, Length = S.IsLoaded, S.TimeLength
	S:Destroy()
	Eq(Loaded, true, "IsLoaded")
	Near(Length, 3, "TimeLength of the 3 s file")
end, { covers = { "Sound.IsLoaded", "Sound.TimeLength" } })
Case("Sound.AudioContent", "This property is a reference to an audio asset", function()
	local S = New("Sound", {}, workspace) :: any
	S.AudioContent = (Content :: any).fromUri(TONE)
	Frames(2)
	local Length, Uri = S.TimeLength, S.AudioContent.Uri
	S:Destroy()
	Eq(Uri, TONE, "the content's Uri")
	Near(Length, 3, "TimeLength of the 3 s asset")
end, { covers = { "Sound.TimeLength" } })
Case("Sound.Loaded", "Fires when the Sound is loaded", function()
	local S = New("Sound", { SoundId = TONE }) :: any
	local Seen = Log(S.Loaded, {})
	Frames(2)
	local Before = #Seen
	S.Parent = workspace
	Frames(2)
	S:Destroy()
	Eq(Before, 0, "Loaded events before it is in the DataModel")
	Eq(#Seen, 1, "Loaded events")
	Eq(Seen[1][1], TONE, "soundId")
end, { covers = { "Sound.SoundId" } })
Case("Sound.Looped", "This sets whether or not the Sound repeats once it has finished playing", function()
	local S = Tone({ Looped = true })
	local Looped = After(S, 2.9, 12)
	local LoopedPlaying = S.IsPlaying
	S:Destroy()
	local Once = Tone()
	After(Once, 2.9, 12)
	local OncePlaying = Once.IsPlaying
	Once:Destroy()
	Eq(LoopedPlaying, true, "IsPlaying of a looped sound 0.1 s past its end")
	Near(Looped, 0.1, "its TimePosition", SLACK)
	Eq(OncePlaying, false, "IsPlaying of one that is not looped")
end, { covers = { "Sound.IsPlaying", "Sound.TimePosition" } })
Case("Sound.Ended", "Fires when the Sound has completed playback and stopped ... this event will not fire for sounds with Looped set to true, as they continue playing upon reaching their end", function()
	local S, Looping = Tone(), Tone({ Looped = true })
	local Seen, LoopSeen = Log(S.Ended, {}), Log(Looping.Ended, {})
	After(S, 2.9, 1)
	After(Looping, 2.9, 12)
	S:Destroy()
	Looping:Destroy()
	Eq(#Seen, 1, "Ended events")
	Eq(Seen[1][1], TONE, "soundId")
	Eq(#LoopSeen, 0, "Ended events of a looped sound")
end, { covers = { "Sound.Looped" } })
Case("Sound.DidLoop", "Returns soundId and numOfTimesLooped, giving the content ID of the sound and the number of times looped respectively", function()
	local S = Tone({ Looped = true, PlaybackRegionsEnabled = true, PlaybackRegion = Range(0, 0.1) })
	local Seen = Log(S.DidLoop, {})
	S:Play()
	Frames(15)
	S:Destroy()
	Eq(#Seen, 2, "DidLoop events in 0.25 s of a 0.1 s loop")
	Eq(Seen[1][1], TONE, "soundId")
	Eq(Seen[1][2], 1, "numOfTimesLooped at first")
	Eq(Seen[2][2], 2, "numOfTimesLooped then")
end, { covers = { "Sound.Looped", "Sound.PlaybackRegion" } })
Case("Sound.DidLoop", "When the Sound is stopped through Stop(), the looped counter resets meaning the next DidLoop event will return 1 for numOfTimesLooped", function()
	local S = Tone({ Looped = true, PlaybackRegionsEnabled = true, PlaybackRegion = Range(0, 0.1) })
	local Seen = Log(S.DidLoop, {})
	S:Play()
	Frames(15)
	S:Stop()
	local Before = #Seen
	S:Play()
	Frames(9)
	S:Destroy()
	Is(Before >= 2, "it looped twice before Stop()")
	Eq(Seen[Before + 1][2], 1, "numOfTimesLooped after Stop()")
end, { covers = { "Sound:Stop" } })
Case("Sound.PlaybackSpeed", "Determines the speed at which a Sound will play, with higher values causing the sound to play faster", function()
	local Slow, Fast = Tone({ PlaybackSpeed = 0.5 }), Tone({ PlaybackSpeed = 4 })
	local SlowAt, FastAt = After(Slow, 0, 30), After(Fast, 0, 30)
	Slow:Destroy()
	Fast:Destroy()
	Near(SlowAt, 0.25, "TimePosition after 0.5 s at half speed", SLACK)
	Near(FastAt, 2, "TimePosition after 0.5 s at four times the speed", 4 * SLACK)
end, { covers = { "Sound.TimePosition" } })

-- The parts of a sound played and looped
for _, Row in {
	{ "If PlaybackRegion.Min > 0, the sound begins to play from the PlaybackRegion.Min time", Range(1, 2), 0, 1.1 },
	{ "If PlaybackRegion.Min < 0, the sound begins to play from 0", Range(-1, 2), 0, 0.1 },
	{ "If PlaybackRegion.Min == PlaybackRegion.Max, this property is inactive", Range(1, 1), 0, 0.1 },
} do
	local Quote, Region, From, Want = Row[1], Row[2], Row[3], Row[4]
	Case("Sound.PlaybackRegion", Quote, function()
		local S = Tone({ PlaybackRegionsEnabled = true, PlaybackRegion = Region })
		local Got = After(S, From, 6)
		S:Destroy()
		Near(Got, Want, "TimePosition 0.1 s after Play()", SLACK)
	end, { line = debug.info(1, "l"), covers = { "Sound.PlaybackRegionsEnabled", "Sound.TimePosition" } })
end
for _, Row in {
	{ "If PlaybackRegion.Max > Sound.TimeLength, the sound stops at Sound.TimeLength", Range(0, 10), 3 },
	{ "If PlaybackRegion.Max < Sound.TimeLength, the sound stops at exactly that time", Range(0, 1), 1 },
} do
	local Quote, Region, Stop = Row[1], Row[2], Row[3]
	Case("Sound.PlaybackRegion", Quote, function()
		local S = Tone({ PlaybackRegionsEnabled = true, PlaybackRegion = Region })
		local Seen = Log(S.Ended, {})
		After(S, Stop - 0.1, 4)
		local Before = S.IsPlaying
		Frames(5)
		local Then = S.IsPlaying
		S:Destroy()
		Eq(Before, true, `IsPlaying before {Stop} s`)
		Eq(Then, false, `IsPlaying past {Stop} s`)
		Eq(#Seen, 1, "Ended events")
	end, { line = debug.info(1, "l"), covers = { "Sound.PlaybackRegionsEnabled", "Sound.TimeLength", "Sound.Ended" } })
end
Case("Sound.PlaybackRegionsEnabled", "If true, this property gives your Sound access to the PlaybackRegion and LoopRegion properties which can more-accurately control its playback", function()
	local Off = Tone({ PlaybackRegion = Range(1, 2) })
	local OffAt = After(Off, 0, 6)
	Off:Destroy()
	local On = Tone({ PlaybackRegionsEnabled = true, PlaybackRegion = Range(1, 2) })
	local OnAt = After(On, 0, 6)
	On:Destroy()
	Near(OffAt, 0.1, "TimePosition with it false", SLACK)
	Near(OnAt, 1.1, "TimePosition with it true", SLACK)
end, { covers = { "Sound.PlaybackRegion" } })
for _, Row in {
	{ "If LoopRegion.Min > PlaybackRegion.Min, the loop starts from LoopRegion.Min", Range(0.5, 2), Range(1, 1.5), 1.4, 1.1 },
	{ "If LoopRegion.Min < PlaybackRegion.Min, the loop starts from PlaybackRegion.Min", Range(1, 2), Range(0.5, 1.5), 1.4, 1.1 },
	{ "If LoopRegion.Max > PlaybackRegion.Max, the loop starts at PlaybackRegion.Max", Range(0, 1), Range(0.5, 2), 0.9, 0.6 },
	{ "If LoopRegion.Max < PlaybackRegion.Max, the loop starts at exactly that time", Range(0, 2), Range(0.5, 1), 0.9, 0.6 },
	{ "If LoopRegion.Min == LoopRegion.Max, the Sound uses the PlaybackRegion property instead", Range(0.5, 1), Range(0.7, 0.7), 0.9, 0.6 },
} do
	local Quote, Region, Loop, From, Want = Row[1], Row[2], Row[3], Row[4], Row[5]
	Case("Sound.LoopRegion", Quote, function()
		local S = Tone({ Looped = true, PlaybackRegionsEnabled = true, PlaybackRegion = Region, LoopRegion = Loop })
		local Seen = Log(S.DidLoop, {})
		local Got = After(S, From, 12)
		S:Destroy()
		Eq(#Seen, 1, "DidLoop events")
		Near(Got, Want, `TimePosition 0.2 s after {From}`, SLACK)
	end, { line = debug.info(1, "l"), covers = { "Sound.PlaybackRegion", "Sound.PlaybackRegionsEnabled", "Sound.Looped" } })
end

-- What is heard
Case("Sound.PlayOnRemove", "When true, the Sound will play when it is removed from the experience by parenting the Sound or one if its ancestors to nil ... sound:Destroy() ... sound.Parent = nil ... sound.Parent.Parent = nil", function()
	local Ways = {
		{ "sound:Destroy()", function(S) S:Destroy() end },
		{ "sound.Parent = nil", function(S) S.Parent = nil end },
		{ "sound.Parent.Parent = nil", function(S) S.Parent.Parent = nil end },
	}
	for _, Way in Ways do
		local Holder = New("Folder", {}, workspace)
		local On, Off = Tone({ PlayOnRemove = true }, Holder), Tone({}, Holder)
		TakeHeard()
		Way[2](On)
		if Off.Parent and Off.Parent.Parent then
			Way[2](Off)
		end
		local Rows, OffRows = {}, {}
		for _, Row in TakeHeard() do
			if Row.What == "removed" then
				table.insert(if Row.Sound == On then Rows else OffRows, Row)
			end
		end
		Holder:Destroy()
		Eq(#Rows, 1, Way[1] .. ": plays with PlayOnRemove")
		Eq(Rows[1].SoundId, TONE, Way[1] .. ": the sound played")
		Eq(#OffRows, 0, Way[1] .. ": plays without PlayOnRemove")
	end
end)
Case("Sound.SoundGroup", "The SoundGroup that is linked to this Sound", function()
	local Group = New("SoundGroup", { Volume = 0.25 }, SoundService)
	local S = Tone({ Volume = 2, SoundGroup = Group })
	TakeHeard()
	S:Play()
	local In = Told(S, "play")
	S.SoundGroup = nil
	local Out = Told(S, "set")
	S:Destroy()
	Group:Destroy()
	Eq(#In, 1, "times it is heard to start")
	Near(In[1].GroupVolume, 0.25, "the gain of its group")
	Near(Out[#Out].GroupVolume, 1, "the gain with no group")
	Near(Out[#Out].Volume, 2, "its own Volume")
end, { covers = { "SoundGroup.Volume", "Sound.Volume" } })
Case("SoundService:PlayLocalSound", "Some properties of the Sound will be carried over into the copy. These include its Sound.Volume, Sound.TimePosition, Sound.PlaybackSpeed, and any spatialization and effects that are applied to it, including through SoundGroups", function()
	local Group = New("SoundGroup", { Volume = 0.5 }, SoundService)
	local S = Tone({ Volume = 3, TimePosition = 1.5, PlaybackSpeed = 2, SoundGroup = Group })
	TakeHeard()
	SoundService:PlayLocalSound(S)
	local Rows = Told(S, "local")
	local Playing = S.Playing
	S:Destroy()
	Group:Destroy()
	Eq(#Rows, 1, "copies played")
	local Copy = Rows[1]
	Eq(Copy.SoundId, TONE, "the sound")
	Near(Copy.Volume, 3, "Volume")
	Near(Copy.Position, 1.5, "TimePosition")
	Near(Copy.Speed, 2, "PlaybackSpeed")
	Near(Copy.GroupVolume, 0.5, "its SoundGroup's volume")
	Eq(Playing, false, "Playing of the Sound itself, of which a copy plays")
end, { covers = { "Sound.SoundGroup", "Sound.Volume", "Sound.TimePosition", "Sound.PlaybackSpeed" } })
Case("SoundService:PlayLocalSound", "Properties that do not affect the copy include Sound.Looped", function()
	local S = Tone({ Looped = true })
	TakeHeard()
	SoundService:PlayLocalSound(S)
	local Rows = Told(S, "local")
	S:Destroy()
	Eq(#Rows, 1, "copies played")
	Eq(Rows[1].Looped, false, "whether the copy loops")
end, { covers = { "Sound.Looped" } })

-- Where 3D Sounds are heard from
local function At()
	local Parts = HeardFrom()
	return Parts and CFrame.new(table.unpack(Parts))
end
local function SameCFrame(Got, Want, What)
	Is(Got and Got:FuzzyEq(Want, 1e-3), `{What}: heard from {Got}, want {Want}`)
end
local function Listening(Page, Quote, Body, Covers, Studio)
	Case(Page, Quote, function()
		local Camera = workspace.CurrentCamera
		local Before = Camera.CFrame
		local Part = New("Part", { Anchored = true, CFrame = CFrame.new(10, 20, 30) * CFrame.Angles(0, 1, 0) }, workspace)
		local Ok, Message = pcall(Body, Part, Camera)
		Part:Destroy()
		Camera.CFrame = Before
		local Service = SoundService :: any
		Service.ListenerType = Enum.ListenerType.Camera
		Service.ListenerObject = nil
		Service:SetListener(Enum.ListenerType.Camera)
		if not Ok then
			error(Message, 0)
		end
	end, { line = debug.info(2, "l"), covers = Covers, studio = Studio })
end
Listening("SoundService.ListenerType", "The listener type for any 3D Sounds in the experience ... By default, this listener is set to Workspace.CurrentCamera", function(_, Camera)
	Eq((SoundService :: any).ListenerType, Enum.ListenerType.Camera, "ListenerType at first")
	local Want = CFrame.new(1, 2, 3) * CFrame.Angles(0.2, 0.4, 0)
	Camera.CFrame = Want
	SameCFrame(At(), Want, "the CurrentCamera")
end)
Listening("SoundService:SetListener", "Sets the listener type for any Sounds in the experience, which defines the point from which Sound audio in the experience is heard by the player", function(Part)
	local Service = SoundService :: any
	local Want = CFrame.new(-4, 5, 6)
	Service:SetListener(Enum.ListenerType.CFrame, Want)
	SameCFrame(At(), Want, "after SetListener(CFrame)")
	local Attachment = New("Attachment", { Position = Vector3.new(0, 3, 0) }, Part) :: any
	Service:SetListener(Enum.ListenerType.ObjectCFrame, Attachment)
	SameCFrame(At(), Attachment.WorldCFrame, "after SetListener(ObjectCFrame, an Attachment)")
	local Kind, Object = Service:GetListener()
	Eq(Kind, Enum.ListenerType.ObjectCFrame, "GetListener's type")
	Eq(Object, Attachment, "GetListener's object")
	Service:SetListener(Enum.ListenerType.ObjectPosition, Part)
	Near((At().Position - Part.Position).Magnitude, 0, "from the Part's position after SetListener(ObjectPosition)")
end, { "SoundService:GetListener" })
local ApartFromSetListener = `GetListener answers Camera after the three properties are written, and they read Camera, the identity and nil after a SetListener, recording docs_input_play_3`
Listening("SoundService.ListenerCFrame", "This property is only functional when ListenerType is set to ListenerType.CFrame. In that scenario, this property determines the world space position from which 3D Sounds are heard by the player", function(_, Camera)
	local Service = SoundService :: any
	local Want = CFrame.new(4, 5, 6)
	Service.ListenerType = Enum.ListenerType.CFrame
	Service.ListenerCFrame = Want
	Eq(Service.ListenerType, Enum.ListenerType.CFrame, "ListenerType")
	Eq(Service.ListenerCFrame, Want, "ListenerCFrame")
	local Kind, Value = Service:GetListener()
	Eq(Kind, Enum.ListenerType.Camera, "GetListener's type")
	Eq(Value, nil, "GetListener's value")
	SameCFrame(At(), Camera.CFrame, "where GetListener says")
	Service:SetListener(Enum.ListenerType.CFrame, CFrame.new(1, 2, 3))
	Eq(Service.ListenerCFrame, Want, "ListenerCFrame after a SetListener")
end, { "SoundService.ListenerType", "SoundService:GetListener" }, ApartFromSetListener)
Listening("SoundService.ListenerObject", "This property is only functional when ListenerType is set to ListenerType.ObjectPosition or ListenerType.ObjectCFrame. In that scenario, this property determines which Instance will be used to determine the position from which 3D Sounds are heard by the player", function(Part, Camera)
	local Service = SoundService :: any
	local Attachment = New("Attachment", { Position = Vector3.new(0, 3, 0) }, Part) :: any
	Service.ListenerType = Enum.ListenerType.ObjectCFrame
	Service.ListenerObject = Attachment
	Eq(Service.ListenerType, Enum.ListenerType.ObjectCFrame, "ListenerType")
	Eq(Service.ListenerObject, Attachment, "ListenerObject")
	local Kind, Value = Service:GetListener()
	Eq(Kind, Enum.ListenerType.Camera, "GetListener's type")
	Eq(Value, nil, "GetListener's value")
	SameCFrame(At(), Camera.CFrame, "where GetListener says")
	Service:SetListener(Enum.ListenerType.ObjectPosition, Part)
	Eq(Service.ListenerObject, Attachment, "ListenerObject after a SetListener")
	Eq(Service.ListenerType, Enum.ListenerType.ObjectCFrame, "ListenerType after a SetListener")
end, { "SoundService.ListenerType", "SoundService:GetListener" }, ApartFromSetListener)
Listening("SoundService.ListenerObject", "This property can only be set to Instances with a position, such as a BasePart or an Attachment", function(Part)
	local Service = SoundService :: any
	Service.ListenerObject = Part
	Service.ListenerObject = New("Attachment", {}, Part)
	local Ok, Message = pcall(function()
		Service.ListenerObject = New("Folder", {}, Part)
	end)
	Eq(Ok, false, "whether a Folder is taken")
	-- (the text: the same recording)
	Eq(Message, "SoundService.ListenerObject value given does not have a location", "the error")
end)
Listening("SoundService.ListenerObject", "If it is set to nil, 3D Sounds will not be heard by the player", function(_, Camera)
	local Service = SoundService :: any
	Service.ListenerType = Enum.ListenerType.ObjectCFrame
	Service.ListenerObject = nil
	local Kind = Service:GetListener()
	Eq(Kind, Enum.ListenerType.Camera, "GetListener's type")
	SameCFrame(At(), Camera.CFrame, "where GetListener says")
end, { "SoundService.ListenerType" }, `GetListener answers Camera with ListenerType ObjectCFrame and ListenerObject nil, recording docs_input_play_3`)

-- How loud a Sound placed in the world is heard for its distance from the listener: the gain r-object's mixer applies to it in what a
-- recording's sound log plays (`Attenuation`, the mixer's own function), from what the recorder logs of it: its RollOffMode,
-- RollOffMinDistance and RollOffMaxDistance, SoundService's RolloffScale, and the distance from where it is heard from (HeardFrom)
-- to its part. (The reference's Linear sentence, "This is done through (RollOffMaxDistance/distance)/(RollOffMaxDistance-
-- RollOffMinDistance)", is not linear; the mixer takes the plain reading, 1 at the minimum falling linearly to 0 at the maximum,
-- (max - distance) / (max - min), and so do these cases)
local function Placed(Distance, Mode, Min, Max)
	local Camera = workspace.CurrentCamera
	Camera.CFrame = CFrame.new(0, 300, 0)
	local Part = New("Part", { Anchored = true, Position = Vector3.new(0, 300, -Distance) }, workspace)
	local S = New("Sound", { Name = "Case", SoundId = TONE, RollOffMode = Enum.RollOffMode[Mode], RollOffMinDistance = Min, RollOffMaxDistance = Max }, Part)
	return S, Part
end
local function Gain(S)
	local From = At()
	Is(From ~= nil, "a listener")
	local Distance = (From.Position - S.Parent.Position).Magnitude
	return Attenuation(S.RollOffMode.Name, S.RollOffMinDistance, S.RollOffMaxDistance, (SoundService :: any).RolloffScale, Distance)
end
local function At_(Distance, Mode, Min, Max)
	local S, Part = Placed(Distance, Mode, Min, Max)
	local Got = Gain(S)
	Part:Destroy()
	return Got
end
local function Rolling(Page, Quote, Body, Options)
	Case(Page, Quote, function()
		local Camera = workspace.CurrentCamera
		local Before, Scale = Camera.CFrame, (SoundService :: any).RolloffScale
		local Ok, Message = pcall(Body)
		Camera.CFrame = Before;
		(SoundService :: any).RolloffScale = Scale
		if not Ok then
			error(Message, 0)
		end
	end, { line = debug.info(2, "l"), covers = Options and Options.covers })
end
Rolling("Sound.RollOffMinDistance", "The minimum distance, in studs, at which a Sound which is parented to a BasePart or Attachment will begin to attenuate (decrease in volume)", function()
	Eq(At_(5, "Inverse", 10, 100), 1, "the gain 5 studs away, the minimum 10")
	Eq(At_(10, "Inverse", 10, 100), 1, "the gain at the minimum")
	Is(At_(12, "Inverse", 10, 100) < 1, "the gain 12 studs away is less")
	Is(At_(12, "Inverse", 20, 100) == 1, "and with a minimum of 20, it is not")
end)
Rolling("Sound.RollOffMaxDistance", "The maximum distance, in studs, a client's listener can be from the sound's origin and still hear it", function()
	Is(At_(95, "Linear", 10, 100) > 0, "the gain 95 studs away, the maximum 100")
	Eq(At_(100, "Linear", 10, 100), 0, "the gain at the maximum")
	Eq(At_(150, "Inverse", 10, 100), 0, "the gain past it")
	Is(At_(150, "Inverse", 10, 200) > 0, "and with a maximum of 200, it is heard")
end)
Rolling("Sound.RollOffMode", "Controls how the volume of a Sound which is parented to a BasePart or Attachment attenuates (fades out) as the distance between the listener and parent changes", function()
	-- (40 studs away, the minimum 10, the maximum 100: Inverse 10 / 40; Linear (100 - 40) / (100 - 10); LinearSquare Linear's square;
	-- InverseTapered the lesser of Inverse and LinearSquare)
	Near(At_(40, "Inverse", 10, 100), 10 / 40, "Inverse's gain", 1e-6)
	Near(At_(40, "Linear", 10, 100), 60 / 90, "Linear's gain", 1e-6)
	Near(At_(40, "LinearSquare", 10, 100), (60 / 90) ^ 2, "LinearSquare's gain", 1e-6)
	Near(At_(40, "InverseTapered", 10, 100), math.min(10 / 40, (60 / 90) ^ 2), "InverseTapered's gain", 1e-6)
	Near(At_(80, "InverseTapered", 10, 100), math.min(10 / 80, (20 / 90) ^ 2), "InverseTapered's gain near the maximum", 1e-6)
end, { covers = { "Enum.RollOffMode.Inverse", "Enum.RollOffMode.Linear", "Enum.RollOffMode.LinearSquare", "Enum.RollOffMode.InverseTapered" } })
Rolling("SoundService.RolloffScale", "A higher RolloffScale means the volume of a Sound will attenuate more rapidly as the distance between the listener and the Sound grows ... will still start attenuating at a distance equal to Sound.RollOffMinDistance ... will still be inaudible past the Sound.RollOffMaxDistance regardless of the value", function()
	local Service = SoundService :: any
	local Gains = {}
	for _, Scale in { 1, 2 } do
		Service.RolloffScale = Scale
		Gains[Scale] = { At_(5, "Inverse", 10, 100), At_(40, "Inverse", 10, 100), At_(40, "Linear", 10, 100), At_(100, "Inverse", 10, 100) }
	end
	Is(Gains[2][2] < Gains[1][2], `Inverse 40 studs away: {Gains[2][2]} at scale 2 against {Gains[1][2]} at 1`)
	Is(Gains[2][3] < Gains[1][3], `Linear 40 studs away: {Gains[2][3]} at scale 2 against {Gains[1][3]} at 1`)
	Eq(Gains[2][1], 1, "the gain inside the minimum at scale 2")
	Eq(Gains[2][4], 0, "the gain at the maximum at scale 2")
end)

-- SoundService's reverb, acoustic simulation and character sounds settings, as a client's script reads and writes them (recordings parity/play_probe_107 to play_probe_114 of 2026-12-19 (a Studio play test's client, two takes alike))
Case("SoundService.AmbientReverb", "The ambient sound environment preset applied to all Sounds", function()
	local SoundService = game:GetService("SoundService")
	Eq(SoundService.AmbientReverb, Enum.ReverbType.NoReverb, "default")
	for _, Item in Enum.ReverbType:GetEnumItems() do
		SoundService.AmbientReverb = Item
		Eq(SoundService.AmbientReverb, Item, Item.Name .. " reads back")
	end
	SoundService.AmbientReverb = Enum.ReverbType.NoReverb
end)

Case("SoundService.AcousticSimulationEnabled", "Determines whether acoustic simulation is enabled globally in the advanced audio system", function()
	local SoundService = game:GetService("SoundService")
	Eq(SoundService.AcousticSimulationEnabled, false, "default")
	SoundService.AcousticSimulationEnabled = true
	Eq(SoundService.AcousticSimulationEnabled, true, "written true")
	SoundService.AcousticSimulationEnabled = false
end)

Case("SoundService.CharacterSoundsUseNewApi", "Determines whether the default character sounds will use instances in the advanced audio system vs. Sounds", function()
	local SoundService = game:GetService("SoundService")
	Eq(SoundService.CharacterSoundsUseNewApi, Enum.RolloutState.Default, "default")
	local Ok, Err = pcall(function()
		SoundService.CharacterSoundsUseNewApi = Enum.RolloutState.Enabled
	end)
	Is(not Ok, "a script's write fails")
	Eq(tostring(Err), "The current thread cannot write 'CharacterSoundsUseNewApi' (lacking capability Plugin)", "its error")
	Eq(SoundService.CharacterSoundsUseNewApi, Enum.RolloutState.Default, "unchanged")
end)
