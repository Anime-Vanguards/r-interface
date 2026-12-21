-- ViewportFrame, VideoFrame, SurfaceGui and BillboardGui as Roblox's API reference states them
-- (create.roblox.com/docs/reference/engine/classes/<Class>): a case per documented default, method result or layout
-- effect, the reference's sentence as its quote. Cases with a SurfaceGui or BillboardGui build their parts in the
-- workspace, point a scriptable camera at them and remove both at the end. No case plays a video (no video asset here).
-- A case named "<member> (default)" checks only the member's default value: it counts as a documented case but not as
-- a case for the member, whose behaviour it does not show
local Camera = workspace.CurrentCamera

-- A number property, read back as a 32-bit float
local function Float(Got, Want, What)
	Near(Got, Want, What, 1e-6 * math.max(1, math.abs(Want)))
end

-- Writing a read-only property fails
local function ReadOnly(Object, Name, Value)
	local Ok = pcall(function()
		Object[Name] = Value
	end)
	Is(not Ok, Name .. " refuses a write")
end

-- Runs `Body(Made)` in a world: a scriptable camera at `Eye` looking at `Target`; everything `Body` puts in `Made`
-- is destroyed afterwards and the camera put back, also when the body fails
local function World(Eye, Target, Body)
	local BeforeType, BeforeFrame = Camera.CameraType, Camera.CFrame
	Camera.CameraType = Enum.CameraType.Scriptable
	Camera.CFrame = CFrame.lookAt(Eye, Target)
	local Made = {}
	local Ok, Message = pcall(Body, Made)
	for _, Object in Made do
		Object:Destroy()
	end
	Camera.CameraType = BeforeType
	Camera.CFrame = BeforeFrame
	if not Ok then
		error(Message, 0)
	end
end

-- An anchored part in the workspace, kept in `Made`
local function Part(Made, Props)
	local P = New("Part", { Anchored = true, CanCollide = false }, nil)
	for Name, Value in Props do
		P[Name] = Value
	end
	P.Parent = workspace
	table.insert(Made, P)
	return P
end

-- ViewportFrame

Case("ViewportFrame.Ambient (default)", "Defaults to Color3.fromRGB(200, 200, 200) (ghost grey)", function()
	Eq(Instance.new("ViewportFrame").Ambient, Color3.fromRGB(200, 200, 200))
end)

Case("ViewportFrame.CurrentCamera", "Camera instance that is used to render children objects. Defaults to nil", function(Gui)
	local View = New("ViewportFrame", { Size = UDim2.fromOffset(100, 100) }, Gui)
	Eq(View.CurrentCamera, nil, "default")
	local Eye = New("Camera", {}, View)
	View.CurrentCamera = Eye
	Eq(View.CurrentCamera, Eye, "set")
end)

Case("ViewportFrame.ImageColor3 (default)", "The default colorization value is Color3.new(1, 1, 1) (white) at which no color modification occurs", function()
	Eq(Instance.new("ViewportFrame").ImageColor3, Color3.new(1, 1, 1))
end)

Case("ViewportFrame.ImageTransparency (default)", "A value of 0 (default) is completely opaque and a value of 1 is completely transparent (invisible)", function()
	Float(Instance.new("ViewportFrame").ImageTransparency, 0)
end)

Case("ViewportFrame.LightColor (default)", "Defaults to Color3.fromRGB(140, 140, 140) (silver)", function()
	Eq(Instance.new("ViewportFrame").LightColor, Color3.fromRGB(140, 140, 140))
end)

Case("ViewportFrame.LightDirection (default)", "Defaults to Vector3.new(-1, -1, -1)", function()
	Eq(Instance.new("ViewportFrame").LightDirection, Vector3.new(-1, -1, -1))
end)

-- VideoFrame

Case("VideoFrame.IsLoaded", "This property will be true when the Video has loaded from Roblox servers and is ready to play (ReadOnly)", function(Gui)
	local Video = New("VideoFrame", { Size = UDim2.fromOffset(160, 90) }, Gui)
	Frames()
	Eq(Video.IsLoaded, false, "with no video")
	ReadOnly(Video, "IsLoaded", true)
end)

Case("VideoFrame.TimeLength", "This property indicates the length of the Video in seconds. If the video is not loaded, this value will be 0 (ReadOnly)", function(Gui)
	local Video = New("VideoFrame", { Size = UDim2.fromOffset(160, 90) }, Gui)
	Frames()
	Eq(Video.TimeLength, 0, "with no video")
	ReadOnly(Video, "TimeLength", 5)
end)

Case("VideoFrame.Resolution", "This property gets the original source resolution of the Video file (ReadOnly)", function()
	local Video = Instance.new("VideoFrame")
	Eq(typeof(Video.Resolution), "Vector2", "type")
	ReadOnly(Video, "Resolution", Vector2.new(640, 360))
end)

-- A VideoFrame in `Gui` with a `Seconds` s video of 640 x 360, loaded
local function Film(Gui, Seconds, Props)
	local File = VideoFile(Seconds, 640, 360)
	local Video = New("VideoFrame", { Size = UDim2.fromOffset(160, 90), Video = File }, nil)
	for Name, Value in Props or {} do
		Video[Name] = Value
	end
	Video.Parent = Gui
	Frames(3)
	return Video, File
end

Case("VideoFrame.Loaded", "This event fires when the VideoFrame.Video is loaded", function(Gui)
	local File = VideoFile(2, 640, 360)
	local Video = New("VideoFrame", { Size = UDim2.fromOffset(160, 90) }, Gui)
	local Seen = Log(Video.Loaded, {})
	Frames(3)
	Eq(#Seen, 0, "with no video")
	Video.Video = File
	Frames(3)
	Eq(#Seen, 1, "once the video is loaded")
	Eq(Seen[1][1], File, "with the video's content ID")
	Eq(Video.IsLoaded, true, "IsLoaded is true then")
	Eq(Video.TimeLength, 2, "the length of the video in seconds")
	Eq(Video.Resolution, Vector2.new(640, 360), "the original source resolution of the video file")
	Video.Video = ""
	Frames(3)
	Eq(Video.IsLoaded, false, "IsLoaded with the video taken out")
	Eq(Video.TimeLength, 0, "TimeLength of a video that is not loaded")
end, { covers = { "VideoFrame.IsLoaded", "VideoFrame.TimeLength", "VideoFrame.Resolution" } })

Case("VideoFrame.TimePosition", "This property indicates the progress in seconds of the VideoFrame.Video. It can be changed to move the playback position of the video both before and during playback", function(Gui)
	local Video = Film(Gui, 10)
	Eq(Video.TimePosition, 0, "before it plays")
	Video:Play()
	Frames(60)
	Near(Video.TimePosition, 1, "after a second", 0.06)
	Video.TimePosition = 5
	Frames(60)
	Near(Video.TimePosition, 6, "a second after it was moved to 5 during playback", 0.06)
	Video:Pause()
	Frames(30)
	Near(Video.TimePosition, 6, "paused", 0.06)
	Video.TimePosition = 3
	Video:Play()
	Frames(60)
	Near(Video.TimePosition, 4, "a second after a start from 3", 0.06)
end)

Case("VideoFrame.Ended", "This event fires when the VideoFrame.Video has completed playback and stopped", function(Gui)
	local Video, File = Film(Gui, 0.5)
	local Seen = Log(Video.Ended, {})
	Video:Play()
	Frames(20)
	Eq(#Seen, 0, "a third of a second into half a second")
	Frames(20)
	Eq(#Seen, 1, "past its length")
	Eq(Seen[1][1], File, "with the video's content ID")
	Eq(Video.Playing, false, "stopped")
	Frames(60)
	Eq(#Seen, 1, "once")
end)

Case("VideoFrame.Looped", "This property sets whether or not the VideoFrame.Video repeats once it has finished when it is playing", function(Gui)
	local Once, Again = Film(Gui, 0.5), Film(Gui, 0.5, { Looped = true })
	local Ended = { Log(Once.Ended, {}), Log(Again.Ended, {}) }
	Once:Play()
	Again:Play()
	Frames(45)
	Eq(Once.Playing, false, "Looped false has finished")
	Eq(#Ended[1], 1, "Looped false: Ended")
	Eq(Again.Playing, true, "Looped true plays on")
	Eq(#Ended[2], 0, "Looped true: no Ended")
	Near(Again.TimePosition, 0.25, "a quarter of a second into its second round", 0.06)
end)

Case("VideoFrame.DidLoop", "An event that fires whenever the VideoFrame.Video loops. Returns the content ID of the video", function(Gui)
	local Video, File = Film(Gui, 0.5, { Looped = true })
	local Seen = Log(Video.DidLoop, {})
	Video:Play()
	Frames(20)
	Eq(#Seen, 0, "in its first round")
	Frames(80)
	Eq(#Seen, 3, "after 100 frames of 1/60 s")
	Eq(Seen[3][1], File, "the content ID")
end)

Case("VideoFrame.RollOffMaxDistance (default)", "Defaults to 10000", function()
	Float(Instance.new("VideoFrame").RollOffMaxDistance, 10000)
end)

Case("VideoFrame.RollOffMinDistance (default)", "Defaults to 1", function()
	Float(Instance.new("VideoFrame").RollOffMinDistance, 1)
end)

Case("VideoFrame.RollOffMode (default)", "Defaults to Enum.RollOffMode.Inverse", function()
	Eq(Instance.new("VideoFrame").RollOffMode, Enum.RollOffMode.Inverse)
end)

Case("VideoFrame.VideoContent", "Setting this property is equivalent to setting Video, and reading it returns a content ID equal to Video", function()
	local Video = Instance.new("VideoFrame")
	Video.VideoContent = Content.fromUri("rbxassetid://1234")
	Eq(Video.Video, "rbxassetid://1234", "Video after VideoContent")
	Video.Video = "rbxassetid://5678"
	Eq(Video.VideoContent.Uri, "rbxassetid://5678", "VideoContent after Video")
end, { covers = { "VideoFrame.Video" } })

Case("VideoFrame:Play", "Sets VideoFrame.Playing to true", function(Gui)
	local Video = New("VideoFrame", { Size = UDim2.fromOffset(160, 90) }, Gui)
	Video:Play()
	Eq(Video.Playing, true, "after Play")
end, { covers = { "VideoFrame.Playing" } })

Case("VideoFrame:Pause", "Sets VideoFrame.Playing to false, pausing playback if the Video is playing", function(Gui)
	local Video = New("VideoFrame", { Size = UDim2.fromOffset(160, 90) }, Gui)
	Video.Playing = true
	Video:Pause()
	Eq(Video.Playing, false, "after Pause")
end, { covers = { "VideoFrame.Playing" } })

Case("VideoFrame.Played", "This event fires whenever the Video is played using the Play() function or by setting Playing to true", function(Gui)
	local Video = New("VideoFrame", { Size = UDim2.fromOffset(160, 90) }, Gui)
	local Seen = Log(Video.Played, {}, "Played")
	Video:Play()
	Frames()
	Eq(#Seen, 1, "after Play")
	Video.Playing = false
	Frames()
	Video.Playing = true
	Frames()
	Eq(#Seen, 2, "after setting Playing to true")
end)

Case("VideoFrame.Paused", "This event fires whenever the Video is paused using Pause() or by setting Playing to false", function(Gui)
	local Video = New("VideoFrame", { Size = UDim2.fromOffset(160, 90) }, Gui)
	local Seen = Log(Video.Paused, {}, "Paused")
	Video.Playing = true
	Frames()
	Video:Pause()
	Frames()
	Eq(#Seen, 1, "after Pause")
	Video.Playing = true
	Frames()
	Video.Playing = false
	Frames()
	Eq(#Seen, 2, "after setting Playing to false")
end)

-- SurfaceGui

Case("SurfaceGui.AlwaysOnTop (default)", "When set to false (default), the SurfaceGui renders like other 3D content and is occluded by other 3D objects", function()
	Eq(Instance.new("SurfaceGui").AlwaysOnTop, false)
end)

Case("SurfaceGui.Brightness (default)", "By default, this property is 1 and can be set to any number between 0 and 1000", function()
	Float(Instance.new("SurfaceGui").Brightness, 1)
end)

Case("SurfaceGui.ClipsDescendants (default)", "When set to true (default), portions of GuiObjects that fall outside of the SurfaceGui canvas borders will not be drawn", function()
	Eq(Instance.new("SurfaceGui").ClipsDescendants, false)
end, { studio = "a SurfaceGui made with Instance.new reads false, recording ui-world/defaults" })

Case("SurfaceGui.MaxDistance (default)", "A value of 0 means there is no limit and it will render infinitely far away. The default value of 1000 works fine for most cases", function()
	Float(Instance.new("SurfaceGui").MaxDistance, 0)
end, { studio = "a SurfaceGui made with Instance.new reads 0, recording ui-world/defaults" })

Case("SurfaceGui.SizingMode", "When set to Enum.SurfaceGuiSizingMode.PixelsPerStud (default), the SurfaceGui renders with a variable size based on PixelsPerStud and the surface's size in studs", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Wall = Part(Made, { Size = Vector3.new(4, 2, 1), Position = Vector3.new(0, 5, 0) })
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, PixelsPerStud = 50, CanvasSize = Vector2.new(320, 240), Adornee = Wall }, PlayerGui)
		table.insert(Made, Surface)
		Eq(Surface.SizingMode, Enum.SurfaceGuiSizingMode.FixedSize, "a new one's")
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(320, 240), "FixedSize: its CanvasSize")
		Surface.SizingMode = Enum.SurfaceGuiSizingMode.PixelsPerStud
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(200, 100), "PixelsPerStud: a 4 x 2 stud face at 50 px per stud")
	end)
end, { covers = { "SurfaceGui.PixelsPerStud" }, studio = "a SurfaceGui made with Instance.new is FixedSize, recording ui-world/defaults; under FixedSize it is its CanvasSize, under PixelsPerStud a 4 x 2 stud face at 50 px per stud is 200 x 100, recording ui-world/surface-billboard-values" })

Case("SurfaceGui.PixelsPerStud", "This property determines the density of pixels used for each world-space stud to render the contents of the SurfaceGui", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Wall = Part(Made, { Size = Vector3.new(4, 2, 1), Position = Vector3.new(0, 5, 0) })
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, SizingMode = Enum.SurfaceGuiSizingMode.PixelsPerStud, PixelsPerStud = 25, Adornee = Wall }, PlayerGui)
		table.insert(Made, Surface)
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(100, 50), "25 px per stud")
		Surface.PixelsPerStud = 80
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(320, 160), "80 px per stud")
	end)
end)

Case("SurfaceGui.CanvasSize", "When set to FixedSize, the SurfaceGui renders with a fixed size set through CanvasSize: the size of a \"virtual screen\" in \"virtual pixels\" which makes SurfaceGuis pixel-to-pixel compatible with ScreenGuis", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Wall = Part(Made, { Size = Vector3.new(4, 2, 1), Position = Vector3.new(0, 5, 0) })
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, SizingMode = Enum.SurfaceGuiSizingMode.FixedSize, CanvasSize = Vector2.new(320, 240), Adornee = Wall }, PlayerGui)
		table.insert(Made, Surface)
		local Fixed = New("Frame", { Position = UDim2.fromOffset(10, 20), Size = UDim2.fromOffset(160, 120) }, Surface)
		local Half = New("Frame", { Size = UDim2.fromScale(0.5, 0.25) }, Surface)
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(320, 240), "the canvas")
		Near(Fixed.AbsoluteSize, Vector2.new(160, 120), "an offset-sized child")
		Near(Fixed.AbsolutePosition - Surface.AbsolutePosition, Vector2.new(10, 20), "an offset-placed child")
		Near(Half.AbsoluteSize, Vector2.new(160, 60), "a scale-sized child")
	end)
end, { covers = { "SurfaceGui.SizingMode" } })

Case("SurfaceGuiBase.Face", "NormalId face of the SurfaceGui parent (or its Adornee) upon which to apply the SurfaceGui", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(4, 2, 6), Position = Vector3.new(0, 5, 0) })
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, SizingMode = Enum.SurfaceGuiSizingMode.PixelsPerStud, PixelsPerStud = 50, Adornee = Block }, PlayerGui)
		table.insert(Made, Surface)
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(200, 100), "the 4 x 2 stud front face")
		Surface.Face = Enum.NormalId.Right
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(300, 100), "the 6 x 2 stud right face")
		Block.Size = Vector3.new(4, 3, 2)
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(100, 150), "the same face of a resized part")
	end)
end, { covers = { "SurfaceGui.PixelsPerStud", "SurfaceGui.SizingMode" } })

Case("SurfaceGuiBase.Adornee", "BasePart on which to apply the SurfaceGui, overriding the default parent association", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Small = Part(Made, { Size = Vector3.new(4, 2, 1), Position = Vector3.new(-6, 5, 0) })
		local Big = Part(Made, { Size = Vector3.new(8, 4, 1), Position = Vector3.new(6, 5, 0) })
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, SizingMode = Enum.SurfaceGuiSizingMode.PixelsPerStud, PixelsPerStud = 50 }, Small)
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(200, 100), "on its parent")
		Surface.Adornee = Big
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(400, 200), "on its adornee")
	end)
end)

-- SurfaceGuis and the pointer. Recordings parity/play_probe_105 (Active) and play_probe_106 (ToolPunchThroughDistance), two
-- sessions each, alike (Studio 0.751.630, a play test's client: a click with UserInputService's virtual input on an 8 x 6 wall that
-- holds a ClickDetector, the character about 11 studs from it)
local ActiveClicks = "parity/play_probe_105/2026-12-18-210038-1be713 and 2026-12-18-210448-159554"
local ToolClicks = "parity/play_probe_106/2026-12-18-210152-91d06d and 2026-12-18-210510-5916ba"

-- A still character at (8, 6, 6), a scriptable camera 20 studs before the origin and an 8 x 6 wall at (6 up) facing it, its
-- middle at the window's (400, 300), with a ClickDetector, while `Body(Wall, Clicks, Character)` runs; Clicks logs MouseClick
local function Clicked(Body)
	local Player = game:GetService("Players").LocalPlayer
	local Before, BeforeType, BeforeFrame = Player.Character, Camera.CameraType, Camera.CFrame
	local Made = New("Folder", {}, workspace)
	local Character = New("Model", { Name = "Rig" }, Made)
	New("Humanoid", { RequiresNeck = false }, Character)
	for _, Name in { "HumanoidRootPart", "Head", "Torso" } do
		New("Part", { Name = Name, Anchored = true, CanCollide = false, Size = Vector3.one, Position = Vector3.new(8, 6, 6) }, Character)
	end
	Character.PrimaryPart = Character.HumanoidRootPart
	Player.Character = Character
	Camera.CameraType = Enum.CameraType.Scriptable
	Camera.CFrame = CFrame.lookAt(Vector3.new(0, 6, 20), Vector3.new(0, 6, 0))
	local Wall = New("Part", { Anchored = true, Size = Vector3.new(8, 6, 1), CFrame = CFrame.lookAt(Vector3.new(0, 6, 0), Vector3.new(0, 6, 20)) }, Made)
	local Clicks = Log(New("ClickDetector", {}, Wall).MouseClick, {})
	local Ok, Message = pcall(Body, Wall, Clicks, Character)
	Player.Character = Before
	Made:Destroy()
	Camera.CameraType, Camera.CFrame = BeforeType, BeforeFrame
	Frames(2)
	if not Ok then
		error(Message, 0)
	end
end

Case("SurfaceGuiBase.Active (default)", "Determines whether the SurfaceGui sinks user input; true by default", function()
	Eq(Instance.new("SurfaceGui").Active, true)
end)

Case("SurfaceGuiBase.Active", "This property determines whether the SurfaceGui will sink input, for example if the parent or Adornee part contains a ClickDetector", function()
	Clicked(function(Wall, Clicks)
		-- (how many clicks the wall's ClickDetector gets with a SurfaceGui on its facing side, holding `Content` over the whole canvas)
		local function Through(Active, Content, InPart)
			local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, Active = Active, Adornee = if InPart then nil else Wall }, nil)
			if Content then
				New(Content, { Size = UDim2.fromScale(1, 1) }, Surface)
			end
			Surface.Parent = if InPart then Wall else PlayerGui
			Frames(2)
			table.clear(Clicks)
			Click(400, 300)
			Frames()
			Surface:Destroy()
			return #Clicks
		end
		Eq(Through(true, "TextButton"), 0, "Active, in the PlayerGui on the wall, a button under the click: it takes the click")
		Eq(Through(false, "TextButton"), 1, "the same, Active false: the ClickDetector gets it")
		Eq(Through(true, "Frame"), 1, "Active with a Frame there: the ClickDetector gets it")
		Eq(Through(true, nil), 1, "Active and empty: the ClickDetector gets it")
		Eq(Through(true, "TextButton", true), 1, "Active with a button, inside the part: no input, the ClickDetector gets it")
	end)
end, { studio = "only an Active SurfaceGui in the PlayerGui with a button under the click takes it; empty, with a Frame, inactive or inside the part, the ClickDetector still gets it, recordings " .. ActiveClicks })

Case("SurfaceGui.ToolPunchThroughDistance", "Sets the distance in which left clicking starts acting on the SurfaceGui instead of for the held Tool. If a character is within this distance of the SurfaceGui, the Tool will not activate on click", function()
	Clicked(function(Wall, _, Character)
		local Tool = New("Tool", { RequiresHandle = false }, nil)
		local Used = Log(Tool.Activated, {})
		Tool.Parent = Character
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, Adornee = Wall }, PlayerGui)
		local Pressed = Log(New("TextButton", { Size = UDim2.fromScale(1, 1) }, Surface).Activated, {})
		Eq(Surface.ToolPunchThroughDistance, 0, "the default")
		local function Check(Limit, Tools, Buttons, Where)
			Surface.ToolPunchThroughDistance = Limit
			Frames(2)
			table.clear(Used)
			table.clear(Pressed)
			Click(400, 300)
			Frames()
			local What = Where .. " at " .. Limit
			Eq(#Used, Tools, What .. ", the Tool's Activated")
			Eq(#Pressed, Buttons, What .. ", the button's Activated")
		end
		Check(5, 1, 0, "outside the limit")
		Check(20, 0, 1, "within the limit")
		Check(1000, 0, 1, "within the limit")
		Check(0, 0, 1, "default")

		-- Studio 0.752.400 --headless, user_mouse_input, three plays alike:
		-- parity-loopback/surface_tool_distance_controls/2026-12-21-075820-8e3edc. The last Tool and first button
		-- limits from ten bisections of [0.5, 40] were each clicked again in Studio.
		local Root = Character.PrimaryPart.Position
		local function Boundary(Where, LastTool, FirstButton)
			Check(LastTool, 1, 0, Where)
			Check(FirstButton, 0, 1, Where)
		end
		local Centre = Root + Vector3.new(0, 4, -10)
		local Eye = Root + Vector3.new(4, 6, 4)
		Wall.CFrame = CFrame.lookAt(Centre, Eye)
		Camera.CFrame = CFrame.lookAt(Eye, Centre)
		Boundary("wall facing the camera", 10.33642578125, 10.375)

		-- On the wide wall the clicked point can be near the character while the centre is far away, and vice versa.
		Wall.Size = Vector3.new(30, 8, 1)
		local function Aim(CentreX, HitX, EyeZ, Face)
			local Middle = Root + Vector3.new(CentreX, 4, -6.5)
			Wall.CFrame = if Face == Enum.NormalId.Back then CFrame.new(Middle) else CFrame.lookAt(Middle, Middle + Vector3.zAxis)
			Surface.Face = Face
			Camera.CFrame = CFrame.lookAt(Root + Vector3.new(HitX, 4, EyeZ), Root + Vector3.new(HitX, 4, -6))
		end
		local NearLow, NearHigh = 7.79052734375, 7.8291015625
		Aim(14, 3, 8, Enum.NormalId.Front)
		Check(11, 0, 1, "near point, far centre")
		Boundary("near point", NearLow, NearHigh)
		Aim(3, 14, 3, Enum.NormalId.Front)
		Check(11, 1, 0, "far point, near centre")
		Boundary("far point", 15.73681640625, 15.775390625)
		Aim(14, 3, 21, Enum.NormalId.Front)
		Boundary("near point, camera farther away", NearLow, NearHigh)
		Aim(14, 3, 8, Enum.NormalId.Back)
		Boundary("near point on the back face", NearLow, NearHigh)
		Surface:Destroy()
	end)
end, { studio = "with the character about 11 studs away, 5 left the click to the Tool, and 20, 1000 and 0 (the default) gave it to the button, recordings " .. ToolClicks })

-- BillboardGui

Case("BillboardGui.AlwaysOnTop (default)", "When set to false (default), the BillboardGui renders like other 3D content and is occluded by other 3D objects", function()
	Eq(Instance.new("BillboardGui").AlwaysOnTop, false)
end)

Case("BillboardGui.Brightness (default)", "By default, this property is 1 and can be set to any number between 0 and 1000", function()
	Float(Instance.new("BillboardGui").Brightness, 1)
end)

Case("BillboardGui.ClipsDescendants (default)", "When set to true (default), portions of GuiObjects that fall outside of the BillboardGui canvas borders will not be drawn", function()
	Eq(Instance.new("BillboardGui").ClipsDescendants, false)
end, { studio = "a BillboardGui made with Instance.new reads false, recording ui-world/defaults" })

Case("BillboardGui.MaxDistance (default)", "A value of 0 or inf (default) means there is no limit and it will render infinitely far away", function()
	Eq(Instance.new("BillboardGui").MaxDistance, math.huge)
end)

Case("BillboardGui.DistanceStep (default)", "The property defaults to 0", function()
	Float(Instance.new("BillboardGui").DistanceStep, 0)
end)

Case("BillboardGui.SizeOffset (default)", "0, 0: The default in which UI will be anchored at its center", function()
	Eq(Instance.new("BillboardGui").SizeOffset, Vector2.zero)
end)

-- The first and last screen px of the row and of the column through an object's middle that it occupies, by
-- PlayerGui:GetGuiObjectsAtPosition ("returns a list of all the GuiObject instances which are occupying that screen position"):
-- its top-left corner and its size. A BillboardGui's own AbsolutePosition doesn't say where it is on the screen: posts on the
-- Developer Forum read 0, 0 for every billboard (devforum.roblox.com/t/billboardguiabsoluteposition-to-display-the-on-screen-position/16052)
local function OnScreen(Object)
	local function Holds(X, Y)
		return table.find(PlayerGui:GetGuiObjectsAtPosition(X, Y), Object) ~= nil
	end
	local function Reach(X, Y, AlongX, AlongY)
		while Holds(X + AlongX, Y + AlongY) do
			X, Y = X + AlongX, Y + AlongY
		end
		return X, Y
	end
	for Y = 5, 560, 15 do
		for X = 5, 795, 15 do
			if Holds(X, Y) then
				local Left, Right = Reach(X, Y, -1, 0), Reach(X, Y, 1, 0)
				local _, Top = Reach(X, Y, 0, -1)
				local _, Bottom = Reach(X, Y, 0, 1)
				return Vector2.new(Left, Top), Vector2.new(Right - Left, Bottom - Top)
			end
		end
	end
	error(Object:GetFullName() .. " is nowhere on the screen", 2)
end

-- A billboard of 200 x 100 px in the player's GUI on `Adornee`, kept in `Made`, and a frame that fills it
local function Billboard(Made, Adornee, Props)
	local Board = New("BillboardGui", { Size = UDim2.fromOffset(200, 100), Adornee = Adornee }, nil)
	for Name, Value in Props or {} do
		Board[Name] = Value
	end
	Board.Parent = PlayerGui
	table.insert(Made, Board)
	return Board, New("Frame", { Size = UDim2.fromScale(1, 1) }, Board)
end

-- Where the frame that fills a billboard is on the screen: its corner
local function Place(Fill)
	return (OnScreen(Fill))
end

-- An offset billboard (its frame) sits somewhere else on screen than the same billboard without the offset
local function Moves(Offset, Base)
	Is((Place(Offset) - Place(Base)).Magnitude > 10, "the offset moves the billboard: both at " .. tostring(Place(Base)))
end

Case("BillboardGui.Size", "Controls the size that the BillboardGui will have on screen. While the offset components work the same, the scale components are used as stud sizes in 3D space", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Board = Billboard(Made, Block)
		local Child = New("Frame", { Size = UDim2.fromScale(0.5, 0.5) }, Board)
		Frames()
		Near(Board.AbsoluteSize, Vector2.new(200, 100), "an offset size")
		Near(Child.AbsoluteSize, Vector2.new(100, 50), "a child at half scale")
	end)
end)

Case("BillboardGui.Size", "While the offset components work the same, the scale components are used as stud sizes in 3D space: a billboard 4 x 2 studs is as large on screen as a part's 4 x 2 stud face there", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local _, Fill = Billboard(Made, Block, { Size = UDim2.fromScale(4, 2) })
		for _, Depth in { 20, 10 } do
			Camera.CFrame = CFrame.lookAt(Vector3.new(0, 5, Depth), Vector3.new(0, 5, 0))
			Frames()
			local Corner, Size = OnScreen(Fill)
			local TopLeft, BottomRight = Camera:WorldToScreenPoint(Vector3.new(-2, 6, 0)), Camera:WorldToScreenPoint(Vector3.new(2, 4, 0))
			Near(Corner, Vector2.new(TopLeft.X, TopLeft.Y), "its corner, " .. Depth .. " studs away", 2)
			Near(Size, Vector2.new(BottomRight.X - TopLeft.X, BottomRight.Y - TopLeft.Y), "its size, " .. Depth .. " studs away", 2)
		end
	end)
end)

Case("BillboardGui.MaxDistance", "Controls how far away the BillboardGui can be displayed before it stops rendering", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local _, Fill = Billboard(Made, Block, { MaxDistance = 30 })
		Frames()
		OnScreen(Fill)
		Camera.CFrame = CFrame.lookAt(Vector3.new(0, 5, 40), Vector3.new(0, 5, 0))
		Frames()
		Is(not pcall(OnScreen, Fill), "nowhere on the screen from 40 studs away")
	end)
end)

Case("BillboardGui.CurrentDistance", "The current distance in studs that the BillboardGui is from the player's camera (ReadOnly)", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Board = Billboard(Made, Block)
		Frames()
		Near(Board.CurrentDistance, 20, "20 studs away", 0.01)
		Camera.CFrame = CFrame.lookAt(Vector3.new(0, 5, 35), Vector3.new(0, 5, 0))
		Frames()
		Near(Board.CurrentDistance, 35, "35 studs away", 0.01)
		ReadOnly(Board, "CurrentDistance", 3)
	end)
end)

Case("BillboardGui.CurrentDistance", "A changed event does not fire for this property unless DistanceStep is more than 0", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Still = Billboard(Made, Block)
		local Stepped = Billboard(Made, Block, { DistanceStep = 1 })
		Frames()
		local StillSeen = Log(Still:GetPropertyChangedSignal("CurrentDistance"), {}, "changed")
		local SteppedSeen = Log(Stepped:GetPropertyChangedSignal("CurrentDistance"), {}, "changed")
		Camera.CFrame = CFrame.lookAt(Vector3.new(0, 5, 30), Vector3.new(0, 5, 0))
		Frames(2)
		Eq(#StillSeen, 0, "DistanceStep 0")
		Is(#SteppedSeen > 0, "DistanceStep 1 fires a changed event")
	end)
end, { covers = { "BillboardGui.DistanceStep" } })

Case("BillboardGui.DistanceStep", "Determines the size CurrentDistance increments and decrements in studs as the player's camera moves closer and further from the BillboardGui", function()
	World(Vector3.new(0, 5, 20.4), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Board = Billboard(Made, Block, { DistanceStep = 4 })
		Frames()
		local Got = Board.CurrentDistance
		Near(Got / 4, math.round(Got / 4), "CurrentDistance " .. tostring(Got) .. " in steps of 4", 1e-4)
		Is(math.abs(Got - 20.4) <= 4, "CurrentDistance " .. tostring(Got) .. " within a step of 20.4")
	end)
end, { covers = { "BillboardGui.CurrentDistance" } })

Case("BillboardGui.SizeOffset", "A 2D offset in size-relative units that acts like an anchor point. 0.5, 0.5: UI will anchor at the bottom left. 0.5, -0.5: top left. -0.5, 0.5: top right. -0.5, -0.5: bottom right", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local _, Centred = Billboard(Made, Block)
		local Boards = {
			{ Vector2.new(0.5, 0.5), Vector2.new(100, -50), "bottom left" },
			{ Vector2.new(0.5, -0.5), Vector2.new(100, 50), "top left" },
			{ Vector2.new(-0.5, 0.5), Vector2.new(-100, -50), "top right" },
			{ Vector2.new(-0.5, -0.5), Vector2.new(-100, 50), "bottom right" },
		}
		for _, Each in Boards do
			_, Each[4] = Billboard(Made, Block, { SizeOffset = Each[1] })
		end
		Frames()
		local Anchor = Camera:WorldToScreenPoint(Block.Position)
		Near(Place(Centred) + Vector2.new(100, 50), Vector2.new(Anchor.X, Anchor.Y), "0, 0: its centre on the part", 1.5)
		for _, Each in Boards do
			Near(Place(Each[4]) - Place(Centred), Each[2], "anchored at its " .. Each[3], 1.5)
		end
	end)
end)

Case("BillboardGui.StudsOffsetWorldSpace", "This property determines how the BillboardGui is offset from its Adornee in studs, relative to the global axes", function()
	-- (the camera is turned so that camera and global axes differ)
	World(Vector3.new(12, 9, 16), Vector3.new(0, 5, 0), function(Made)
		local Low = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local High = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(1, 8, 0) })
		local _, Offset = Billboard(Made, Low, { StudsOffsetWorldSpace = Vector3.new(1, 3, 0) })
		local _, Moved = Billboard(Made, High)
		local _, Base = Billboard(Made, Low)
		Frames()
		Moves(Offset, Base)
		Near(Place(Offset), Place(Moved), "offset (1, 3, 0) against a part moved by (1, 3, 0)", 1.5)
	end)
end)

Case("BillboardGui.StudsOffset", "This property determines how the BillboardGui is offset from its Adornee in studs, relative to the Camera orientation", function()
	World(Vector3.new(12, 9, 16), Vector3.new(0, 5, 0), function(Made)
		local Turn = Camera.CFrame
		local Shift = Turn.RightVector * 2 + Turn.UpVector * 1
		local Low = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Away = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) + Shift })
		local _, Offset = Billboard(Made, Low, { StudsOffset = Vector3.new(2, 1, 0) })
		local _, Moved = Billboard(Made, Away)
		local _, Base = Billboard(Made, Low)
		Frames()
		Moves(Offset, Base)
		Near(Place(Offset), Place(Moved), "offset (2, 1, 0) against a part moved 2 studs right and 1 up of the camera", 1.5)
	end)
end)

Case("BillboardGui.ExtentsOffsetWorldSpace", "This property determines how the BillboardGui is offset from its Adornee, relative to the global axes, in units half the dimensions of the model's axis-aligned bounding box", function()
	World(Vector3.new(12, 9, 16), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(4, 6, 2), Position = Vector3.new(0, 5, 0) })
		local _, Extents = Billboard(Made, Block, { ExtentsOffsetWorldSpace = Vector3.new(1, 1, 0) })
		local _, Studs = Billboard(Made, Block, { StudsOffsetWorldSpace = Vector3.new(2, 3, 0) })
		local _, Base = Billboard(Made, Block)
		Frames()
		Moves(Extents, Base)
		Near(Place(Extents), Place(Studs), "extents (1, 1, 0) of a 4 x 6 x 2 part against studs (2, 3, 0)", 1.5)
	end)
end, { covers = { "BillboardGui.StudsOffsetWorldSpace" } })

Case("BillboardGui.ExtentsOffset", "This property determines how the BillboardGui is offset from its Adornee, relative to the Camera orientation, in units half the dimensions of the model's Camera-aligned bounding box", function()
	-- (the camera looks straight down -Z, so its axes are the global ones and the part's box is camera-aligned)
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(4, 6, 2), Position = Vector3.new(0, 5, 0) })
		local _, Extents = Billboard(Made, Block, { ExtentsOffset = Vector3.new(1, -1, 0) })
		local _, Studs = Billboard(Made, Block, { StudsOffset = Vector3.new(2, -3, 0) })
		local _, Base = Billboard(Made, Block)
		Frames()
		Moves(Extents, Base)
		Near(Place(Extents), Place(Studs), "extents (1, -1, 0) of a 4 x 6 x 2 part against studs (2, -3, 0)", 1.5)
	end)
end, { covers = { "BillboardGui.StudsOffset" } })

Case("BillboardGui.Adornee", "Sets the target part or attachment that the BillboardGui is positioned relative to", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Left = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(-5, 5, 0) })
		local Right = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(5, 5, 0) })
		local Board, Fill = Billboard(Made, Left)
		local Mark = New("Attachment", { Position = Vector3.new(0, 4, 0) }, Right)
		for What, On in { ["a part"] = Left, ["another part"] = Right, ["an attachment"] = Mark } do
			Board.Adornee = On
			Frames()
			local Corner, Size = OnScreen(Fill)
			local Point = Camera:WorldToScreenPoint(if On == Mark then Mark.WorldPosition else On.Position)
			Near(Corner + Size / 2, Vector2.new(Point.X, Point.Y), "centred on " .. What, 1.5)
		end
	end)
end)

Case("BillboardGui.Adornee", "Sets the target BasePart or Attachment that the BillboardGui is positioned relative to, overriding the parent part or attachment", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		-- (a billboard in a part: its parent's place until it has an adornee. GetGuiObjectsAtPosition lists what the PlayerGui
		-- holds, so its distance tells which part it is on)
		local Far = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, -10) })
		local Near_ = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 10) })
		local Held = New("BillboardGui", { Size = UDim2.fromOffset(200, 100) }, Near_)
		Frames()
		Near(Held.CurrentDistance, 10, "on its parent")
		Held.Adornee = Far
		Frames()
		Near(Held.CurrentDistance, 30, "on its adornee, not its parent")
	end)
end)

Case("BillboardGui.Active", "If the BillboardGui contains a GuiButton, that button will become clickable only if Active is set to true on both the BillboardGui and the button", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Board = Billboard(Made, Block, { Active = true })
		local Button = New("TextButton", { Text = "", Size = UDim2.fromScale(1, 1), ZIndex = 2 }, Board)
		local Clicks = Log(Button.Activated, {}, "Activated")
		Frames()
		local Corner, Size = OnScreen(Button)
		local Middle = Corner + Size / 2 + (GuiService:GetGuiInset())
		Click(Middle.X, Middle.Y)
		Eq(#Clicks, 1, "Active on both")
		Board.Active = false
		Frames()
		Click(Middle.X, Middle.Y)
		Eq(#Clicks, 1, "Active off on the billboard")
		Board.Active, Button.Active = true, false
		Frames()
		Click(Middle.X, Middle.Y)
		Eq(#Clicks, 1, "Active off on the button")
	end)
end)

-- A BillboardGui's or SurfaceGui's canvas with ClipsDescendants off, as r-object hands it to r-interface to draw: a Frame marked
-- RInterfaceWorldCanvas in a ScreenGui marked RInterfaceWorldGui (docs/render.md "World GUIs"). Of three frames, one inside the
-- canvas, one over its edge and one wholly outside, the third is not drawn and the second is drawn whole.
for _, Kind in { "BillboardGui", "SurfaceGui" } do
	Case(Kind .. ".ClipsDescendants", "Even when this property is false, GuiObjects that are completely outside of the canvas will not render", function()
		local Root = New("ScreenGui", { Name = "WorldCanvas" }, PlayerGui)
		Root:SetAttribute("RInterfaceWorldGui", Kind)
		local Canvas = New("Frame", { Position = UDim2.fromOffset(200, 150), Size = UDim2.fromOffset(100, 100), BackgroundTransparency = 1 }, Root)
		Canvas:SetAttribute("RInterfaceWorldCanvas", true)
		local function Square(X, Y, W, H, Colour)
			return New("Frame", { Position = UDim2.fromOffset(X, Y), Size = UDim2.fromOffset(W, H), BorderSizePixel = 0, BackgroundColor3 = Colour }, Canvas)
		end
		local Red, Green, Blue = Color3.fromRGB(255, 0, 0), Color3.fromRGB(0, 255, 0), Color3.fromRGB(0, 0, 255)
		local Inside, Over, Out = Square(10, 10, 40, 40, Red), Square(60, 60, 80, 30, Green), Square(120, 10, 30, 30, Blue)
		local Pixel = Draw(Root)
		Drawn(Pixel(Inside, 20, 20), Red, "the frame inside the canvas")
		Drawn(Pixel(Over, 10, 15), Green, "the frame over the edge, inside")
		Drawn(Pixel(Over, 70, 15), Green, "the frame over the edge, past the canvas")
		Drawn(Pixel(Out, 15, 15), Color3.new(), "the frame wholly outside: not drawn")
		Root:Destroy()
	end, { line = debug.info(1, "l"), draw = true })
end

-- VideoFrame.RollOffMode as a script reads and writes it (sim recording rui-gui-2/video-values/20261219T173650, two sessions alike); how the video's sound fades is heard, not drawn
Case("VideoFrame.RollOffMode", "Controls how the video's audio volume attenuates with distance", function()
	local V = Instance.new("VideoFrame") :: any
	Eq(V.RollOffMode, Enum.RollOffMode.Inverse, "default")
	for _, Item in Enum.RollOffMode:GetEnumItems() do
		V.RollOffMode = Item
		Eq(V.RollOffMode, Item, Item.Name .. " reads back")
	end
end)

-- VideoFrame's sound and stream settings as a script reads and writes them (sim recording rui-gui-2/video-values/20261219T173650, two sessions alike);
-- the sound is heard, not drawn, and no video streams here
Case("VideoFrame.Volume", "This property determines how loud the VideoFrame.Video plays back. It can be set to a number between 0 and 100", function()
	local V = Instance.new("VideoFrame") :: any
	Eq(V.Volume, 1, "default")
	for _, Each in { { 0, 0 }, { 0.5, 0.5 }, { 2, 2 }, { 10, 10 }, { 50, 10 }, { 100, 10 }, { 1000, 10 }, { -1, 0 } } do
		V.Volume = Each[1]
		Eq(V.Volume, Each[2], "written " .. Each[1])
	end
end, { studio = "a write above 10 reads 10 and one below 0 reads 0, recording rui-gui-2/video-values/20261219T173650" })

Case("VideoFrame.RollOffMinDistance", "The minimum distance, in studs, at which the VideoFrame's audio begins to attenuate (decrease in volume)", function()
	for _, Each in { { 5, 5 }, { 0, 0 }, { -5, 0 }, { 9999, 9999 }, { 20000, 20000 } } do
		local V = Instance.new("VideoFrame") :: any
		V.RollOffMinDistance = Each[1]
		Eq(V.RollOffMinDistance, Each[2], "written " .. Each[1] .. ": 0 or more")
		Eq(V.RollOffMaxDistance, 10000, "the maximum stays")
	end
end)

Case("VideoFrame.RollOffMaxDistance", "The maximum distance, in studs, a client's listener can be from the VideoFrame's part and still hear its audio", function()
	for _, Each in { { 50, 50 }, { 1, 1 }, { 0.5, 0.5 }, { 0, 0 }, { -5, 0 } } do
		local V = Instance.new("VideoFrame") :: any
		V.RollOffMaxDistance = Each[1]
		Eq(V.RollOffMaxDistance, Each[2], "written " .. Each[1] .. ": 0 or more")
		Eq(V.RollOffMinDistance, 1, "the minimum stays")
	end
	for _, Order in { { "RollOffMinDistance", "RollOffMaxDistance" }, { "RollOffMaxDistance", "RollOffMinDistance" } } do
		local V = Instance.new("VideoFrame") :: any
		local Values = { RollOffMinDistance = 50, RollOffMaxDistance = 20 }
		V[Order[1]] = Values[Order[1]]
		V[Order[2]] = Values[Order[2]]
		Eq(V.RollOffMinDistance, 50, "a minimum above the maximum is kept, " .. Order[1] .. " first")
		Eq(V.RollOffMaxDistance, 20, "and the maximum below it")
	end
end)

Case("VideoFrame.MaximumResolution", "Internal-only. Caps the resolution the video is allowed to stream at, as an Enum.VideoSampleSize rather than exact pixel dimensions", function()
	local V = Instance.new("VideoFrame") :: any
	local Ok, Err = pcall(function()
		return V.MaximumResolution
	end)
	Is(not Ok, "a game script can't read it")
	Eq(tostring(Err), "The current thread cannot read 'MaximumResolution' (lacking capability InternalTest)", "its error")
	for _, Item in Enum.VideoSampleSize:GetEnumItems() do
		local Wrote, Why = pcall(function()
			V.MaximumResolution = Item
		end)
		Is(not Wrote, "nor write " .. Item.Name)
		Eq(tostring(Why), "The current thread cannot write 'MaximumResolution' (lacking capability InternalTest)", "its error")
	end
end)
