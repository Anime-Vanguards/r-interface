-- ViewportFrame, VideoFrame, SurfaceGui and BillboardGui as Roblox's API reference states them
-- (create.roblox.com/docs/reference/engine/classes/<Class>): a case per documented default, method result or layout
-- effect, the reference's sentence as its quote. Cases with a SurfaceGui or BillboardGui build their parts in the
-- workspace, point a scriptable camera at them and remove both at the end. No case plays a video (no video asset here).
-- A case named "<member> (default)" checks only the member's default value: it counts as a documented case but not as
-- a case for the member, whose behaviour it does not show
local Camera = workspace.CurrentCamera

-- (why r-interface misses the cases on parts)
local NoSurface = "r-interface does not size a SurfaceGui from its part's face: AbsoluteSize stays the 800 x 600 screen"
local NoBillboard = "r-interface does not place a BillboardGui at its adornee: AbsolutePosition stays 0, 0 whatever the part, adornee or offsets"
local NoDistance = "r-interface does not measure a BillboardGui's distance from the camera: CurrentDistance stays 0"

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

Case("SurfaceGui.ClipsDescendants", "When set to true (default), portions of GuiObjects that fall outside of the SurfaceGui canvas borders will not be drawn", function()
	Eq(Instance.new("SurfaceGui").ClipsDescendants, true)
end, { known = "r-interface's new SurfaceGui has ClipsDescendants false" })

Case("SurfaceGui.MaxDistance", "A value of 0 means there is no limit and it will render infinitely far away. The default value of 1000 works fine for most cases", function()
	Float(Instance.new("SurfaceGui").MaxDistance, 1000)
end, { known = "r-interface's new SurfaceGui has MaxDistance 0" })

Case("SurfaceGui.SizingMode", "When set to Enum.SurfaceGuiSizingMode.PixelsPerStud (default), the SurfaceGui renders with a variable size based on PixelsPerStud and the surface's size in studs", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Wall = Part(Made, { Size = Vector3.new(4, 2, 1), Position = Vector3.new(0, 5, 0) })
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, PixelsPerStud = 50, Adornee = Wall }, PlayerGui)
		table.insert(Made, Surface)
		Eq(Surface.SizingMode, Enum.SurfaceGuiSizingMode.PixelsPerStud, "default")
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(200, 100), "a 4 x 2 stud face at 50 px per stud")
	end)
end, { covers = { "SurfaceGui.PixelsPerStud" }, known = "r-interface's new SurfaceGui has SizingMode FixedSize, and a PixelsPerStud one is not sized from its face (AbsoluteSize stays 800 x 600)" })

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
end, { known = NoSurface })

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
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, PixelsPerStud = 50, Adornee = Block }, PlayerGui)
		table.insert(Made, Surface)
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(200, 100), "the 4 x 2 stud front face")
		Surface.Face = Enum.NormalId.Right
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(300, 100), "the 6 x 2 stud right face")
	end)
end, { covers = { "SurfaceGui.PixelsPerStud" }, known = NoSurface })

Case("SurfaceGuiBase.Adornee", "BasePart on which to apply the SurfaceGui, overriding the default parent association", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Small = Part(Made, { Size = Vector3.new(4, 2, 1), Position = Vector3.new(-6, 5, 0) })
		local Big = Part(Made, { Size = Vector3.new(8, 4, 1), Position = Vector3.new(6, 5, 0) })
		local Surface = New("SurfaceGui", { Face = Enum.NormalId.Front, PixelsPerStud = 50 }, Small)
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(200, 100), "on its parent")
		Surface.Adornee = Big
		Frames()
		Near(Surface.AbsoluteSize, Vector2.new(400, 200), "on its adornee")
	end)
end, { known = NoSurface })

-- BillboardGui

Case("BillboardGui.AlwaysOnTop (default)", "When set to false (default), the BillboardGui renders like other 3D content and is occluded by other 3D objects", function()
	Eq(Instance.new("BillboardGui").AlwaysOnTop, false)
end)

Case("BillboardGui.Brightness (default)", "By default, this property is 1 and can be set to any number between 0 and 1000", function()
	Float(Instance.new("BillboardGui").Brightness, 1)
end)

Case("BillboardGui.ClipsDescendants", "When set to true (default), portions of GuiObjects that fall outside of the BillboardGui canvas borders will not be drawn", function()
	Eq(Instance.new("BillboardGui").ClipsDescendants, true)
end, { known = "r-interface's new BillboardGui has ClipsDescendants false" })

Case("BillboardGui.MaxDistance (default)", "A value of 0 or inf (default) means there is no limit and it will render infinitely far away", function()
	Eq(Instance.new("BillboardGui").MaxDistance, math.huge)
end)

Case("BillboardGui.DistanceStep (default)", "The property defaults to 0", function()
	Float(Instance.new("BillboardGui").DistanceStep, 0)
end)

Case("BillboardGui.SizeOffset (default)", "0, 0: The default in which UI will be anchored at its center", function()
	Eq(Instance.new("BillboardGui").SizeOffset, Vector2.zero)
end)

-- A billboard of 200 x 100 px in the player's GUI on `Adornee`, kept in `Made`
local function Billboard(Made, Adornee, Props)
	local Board = New("BillboardGui", { Size = UDim2.fromOffset(200, 100), Adornee = Adornee }, nil)
	for Name, Value in Props or {} do
		Board[Name] = Value
	end
	Board.Parent = PlayerGui
	table.insert(Made, Board)
	return Board
end

-- An offset billboard sits somewhere else on screen than the same billboard without the offset
local function Moves(Offset, Base)
	Is((Offset.AbsolutePosition - Base.AbsolutePosition).Magnitude > 10, "the offset moves the billboard: both at " .. tostring(Base.AbsolutePosition))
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
end, { known = NoDistance })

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
end, { covers = { "BillboardGui.DistanceStep" }, known = NoDistance .. ", so no changed event fires" })

Case("BillboardGui.DistanceStep", "Determines the size CurrentDistance increments and decrements in studs as the player's camera moves closer and further from the BillboardGui", function()
	World(Vector3.new(0, 5, 20.4), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Board = Billboard(Made, Block, { DistanceStep = 4 })
		Frames()
		local Got = Board.CurrentDistance
		Near(Got / 4, math.round(Got / 4), "CurrentDistance " .. tostring(Got) .. " in steps of 4", 1e-4)
		Is(math.abs(Got - 20.4) <= 4, "CurrentDistance " .. tostring(Got) .. " within a step of 20.4")
	end)
end, { covers = { "BillboardGui.CurrentDistance" }, known = NoDistance })

Case("BillboardGui.SizeOffset", "A 2D offset in size-relative units that acts like an anchor point. 0.5, 0.5: UI will anchor at the bottom left. 0.5, -0.5: top left. -0.5, 0.5: top right. -0.5, -0.5: bottom right", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Centred = Billboard(Made, Block)
		local Boards = {
			{ Vector2.new(0.5, 0.5), Vector2.new(100, -50), "bottom left" },
			{ Vector2.new(0.5, -0.5), Vector2.new(100, 50), "top left" },
			{ Vector2.new(-0.5, 0.5), Vector2.new(-100, -50), "top right" },
			{ Vector2.new(-0.5, -0.5), Vector2.new(-100, 50), "bottom right" },
		}
		for _, Each in Boards do
			Each[4] = Billboard(Made, Block, { SizeOffset = Each[1] })
		end
		Frames()
		for _, Each in Boards do
			Near(Each[4].AbsolutePosition - Centred.AbsolutePosition, Each[2], "anchored at its " .. Each[3])
		end
	end)
end, { known = NoBillboard })

Case("BillboardGui.StudsOffsetWorldSpace", "This property determines how the BillboardGui is offset from its Adornee in studs, relative to the global axes", function()
	-- (the camera is turned so that camera and global axes differ)
	World(Vector3.new(12, 9, 16), Vector3.new(0, 5, 0), function(Made)
		local Low = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local High = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(1, 8, 0) })
		local Offset = Billboard(Made, Low, { StudsOffsetWorldSpace = Vector3.new(1, 3, 0) })
		local Moved = Billboard(Made, High)
		local Base = Billboard(Made, Low)
		Frames()
		Moves(Offset, Base)
		Near(Offset.AbsolutePosition, Moved.AbsolutePosition, "offset (1, 3, 0) against a part moved by (1, 3, 0)", 0.05)
	end)
end, { known = NoBillboard })

Case("BillboardGui.StudsOffset", "This property determines how the BillboardGui is offset from its Adornee in studs, relative to the Camera orientation", function()
	World(Vector3.new(12, 9, 16), Vector3.new(0, 5, 0), function(Made)
		local Turn = Camera.CFrame
		local Shift = Turn.RightVector * 2 + Turn.UpVector * 1
		local Low = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Away = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) + Shift })
		local Offset = Billboard(Made, Low, { StudsOffset = Vector3.new(2, 1, 0) })
		local Moved = Billboard(Made, Away)
		local Base = Billboard(Made, Low)
		Frames()
		Moves(Offset, Base)
		Near(Offset.AbsolutePosition, Moved.AbsolutePosition, "offset (2, 1, 0) against a part moved 2 studs right and 1 up of the camera", 0.05)
	end)
end, { known = NoBillboard })

Case("BillboardGui.ExtentsOffsetWorldSpace", "This property determines how the BillboardGui is offset from its Adornee, relative to the global axes, in units half the dimensions of the model's axis-aligned bounding box", function()
	World(Vector3.new(12, 9, 16), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(4, 6, 2), Position = Vector3.new(0, 5, 0) })
		local Extents = Billboard(Made, Block, { ExtentsOffsetWorldSpace = Vector3.new(1, 1, 0) })
		local Studs = Billboard(Made, Block, { StudsOffsetWorldSpace = Vector3.new(2, 3, 0) })
		local Base = Billboard(Made, Block)
		Frames()
		Moves(Extents, Base)
		Near(Extents.AbsolutePosition, Studs.AbsolutePosition, "extents (1, 1, 0) of a 4 x 6 x 2 part against studs (2, 3, 0)", 0.05)
	end)
end, { covers = { "BillboardGui.StudsOffsetWorldSpace" }, known = NoBillboard })

Case("BillboardGui.ExtentsOffset", "This property determines how the BillboardGui is offset from its Adornee, relative to the Camera orientation, in units half the dimensions of the model's Camera-aligned bounding box", function()
	-- (the camera looks straight down -Z, so its axes are the global ones and the part's box is camera-aligned)
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(4, 6, 2), Position = Vector3.new(0, 5, 0) })
		local Extents = Billboard(Made, Block, { ExtentsOffset = Vector3.new(1, -1, 0) })
		local Studs = Billboard(Made, Block, { StudsOffset = Vector3.new(2, -3, 0) })
		local Base = Billboard(Made, Block)
		Frames()
		Moves(Extents, Base)
		Near(Extents.AbsolutePosition, Studs.AbsolutePosition, "extents (1, -1, 0) of a 4 x 6 x 2 part against studs (2, -3, 0)", 0.05)
	end)
end, { covers = { "BillboardGui.StudsOffset" }, known = NoBillboard })

Case("BillboardGui.Adornee", "Sets the target BasePart or Attachment that the BillboardGui is positioned relative to, overriding the parent part or attachment", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Left = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(-5, 5, 0) })
		local Right = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(5, 5, 0) })
		local OnParent = New("BillboardGui", { Size = UDim2.fromOffset(200, 100) }, Right)
		local Overridden = New("BillboardGui", { Size = UDim2.fromOffset(200, 100), Adornee = Right }, Left)
		local OnLeft = New("BillboardGui", { Size = UDim2.fromOffset(200, 100) }, Left)
		Frames()
		Near(Overridden.AbsolutePosition, OnParent.AbsolutePosition, "on its adornee, not its parent", 0.05)
		Is((OnLeft.AbsolutePosition - OnParent.AbsolutePosition).Magnitude > 50, "the two parts' billboards are apart")
	end)
end, { known = NoBillboard })

Case("BillboardGui.Active", "If the BillboardGui contains a GuiButton, that button will become clickable only if Active is set to true on both the BillboardGui and the button", function()
	World(Vector3.new(0, 5, 20), Vector3.new(0, 5, 0), function(Made)
		local Block = Part(Made, { Size = Vector3.new(2, 2, 2), Position = Vector3.new(0, 5, 0) })
		local Board = Billboard(Made, Block, { Active = true })
		local Button = New("TextButton", { Text = "", Size = UDim2.fromScale(1, 1) }, Board)
		local Clicks = Log(Button.Activated, {}, "Activated")
		Frames()
		local X, Y = Centre(Button)
		Click(X, Y)
		Eq(#Clicks, 1, "Active on both")
		Board.Active = false
		Frames()
		Click(X, Y)
		Eq(#Clicks, 1, "Active off on the billboard")
	end)
end, { known = "r-interface does not place a BillboardGui at its adornee or hit-test its buttons: a click at the button's centre reaches nothing" })
