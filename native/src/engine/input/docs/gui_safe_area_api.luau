--!nocheck
-- A screen with cutouts, in a playing client: the phone of GuiService:GetInsetArea's docs, whose whole screen is "-59, -58, 792, 334"
-- from the core UI area's corner (851 x 392 with a 59 px camera notch on the left and a 58 px top bar), with 59 px cut on the right and
-- 21 px at the bottom. From create.roblox.com/docs/reference/engine.

local GuiService = game:GetService("GuiService")
local PlayerGui = game:GetService("Players").LocalPlayer:WaitForChild("PlayerGui")
local SCREEN = Vector2.new(851, 392)
local LEFT, RIGHT, BOTTOM, BAR = 59, 59, 21, 58
local SAFE = SCREEN - Vector2.new(LEFT + RIGHT, BOTTOM)
local RED, GREEN, BLUE, BLACK = Color3.new(1, 0, 0), Color3.new(0, 1, 0), Color3.new(0, 0, 1), Color3.new()

-- A frame filling a ScreenGui of the given insets: its top left corner on the screen, its size and itself
local function Full(Gui, Insets, Props)
	Gui.ScreenInsets = Insets
	local A = Gui:FindFirstChild("Full") or New("Frame", { Name = "Full", Size = UDim2.fromScale(1, 1), BackgroundColor3 = RED, BorderSizePixel = 0 }, Gui)
	for Name, Value in Props or {} do
		A[Name] = Value
	end
	Frames()
	return A.AbsolutePosition + (GuiService:GetGuiInset()), A.AbsoluteSize, A
end

-- Whether `Object` is under a point of the screen
local function Under(Object, X, Y)
	local Corner = (GuiService:GetGuiInset())
	return table.find(PlayerGui:GetGuiObjectsAtPosition(X - Corner.X, Y - Corner.Y), Object) ~= nil
end

Case("GuiService:GetInsetArea", "On a mobile device screen, for example, querying GetInsetArea(Enum.ScreenInsets.None) may return a result such as -59, -58, 792, 334, meaning the usable rectangle for None has a top-left corner 59 pixels left and 58 pixels up from the top-left corner of the core UI area", function(Gui)
	Eq(GuiService:GetInsetArea(Enum.ScreenInsets.None), Rect.new(-59, -58, 792, 334), "None")
	for _, Insets in Enum.ScreenInsets:GetEnumItems() do
		local _, Size, A = Full(Gui, Insets)
		local Area = GuiService:GetInsetArea(Insets)
		Near(A.AbsolutePosition, Area.Min, Insets.Name .. " top left")
		Near(Size, Vector2.new(Area.Width, Area.Height), Insets.Name .. " size")
	end
end, { covers = { "ScreenGui.ScreenInsets" } })

Case("GuiService:GetGuiInset", "Returns two Vector2 values representing the inset of user GUIs in pixels, from the top-left corner of the screen and the bottom-right corner of the screen respectively", function()
	local TopLeft, BottomRight = GuiService:GetGuiInset()
	Near(TopLeft, Vector2.new(LEFT, BAR), "top left")
	Near(BottomRight, Vector2.new(RIGHT, BOTTOM), "bottom right")
end)

Case("Enum.ScreenInsets.None", "No insets are added to the fullscreen area. This mode may result in UI that is obscured or completely hidden by device notches and cutouts", function(Gui)
	local Place, Size = Full(Gui, Enum.ScreenInsets.None)
	Near(Place, Vector2.zero, "top left on the screen")
	Near(Size, SCREEN, "size")
end, { covers = { "ScreenGui.ScreenInsets" } })

Case("Enum.ScreenInsets.DeviceSafeInsets", "Device safe area insets are added to the fullscreen area. The resulting area is guaranteed to not be occluded by any device screen cutouts such as the camera notch, although no inset is added for Roblox core UI elements like the top bar buttons", function(Gui)
	local Place, Size = Full(Gui, Enum.ScreenInsets.DeviceSafeInsets)
	Near(Place, Vector2.new(LEFT, 0), "top left on the screen")
	Near(Size, SAFE, "size")
end, { covers = { "ScreenGui.ScreenInsets" } })

Case("Enum.ScreenInsets.CoreUISafeInsets", "Core UI insets are added to the DeviceSafeInsets area, resulting in an area guaranteed to be unobscured by both device screen cutouts and Roblox core UI elements like the top bar buttons", function(Gui)
	local Place, Size = Full(Gui, Enum.ScreenInsets.CoreUISafeInsets)
	Near(Place, Vector2.new(LEFT, BAR), "top left on the screen")
	Near(Size, SAFE - Vector2.new(0, BAR), "size")
end, { covers = { "ScreenGui.ScreenInsets" } })

Case("Enum.ScreenInsets.TopbarSafeInsets", "Top bar safe area insets are added to the DeviceSafeInsets area. Unlike CoreUISafeInsets, this area's position and size is dynamic and is limited to the space available within the top bar area itself, outside of CoreUISafeInsets", function(Gui)
	local Place, Size = Full(Gui, Enum.ScreenInsets.TopbarSafeInsets)
	Is(Place.X > LEFT, "right of the cutout and the controls, from " .. Place.X)
	Near(Place.X + Size.X, SCREEN.X - RIGHT, "to the edge of the device safe area")
	Is(Size.Y > 0 and Place.Y >= 0 and Place.Y + Size.Y <= BAR, "within the top bar")
end, { covers = { "ScreenGui.ScreenInsets" } })

Case("Camera.ViewportSize", "ViewportSize returns the dimensions of the device safe area on the current screen. This area is a rectangle which includes the Roblox top bar area but does not include any device notches or screen cutouts", function()
	Near(workspace.CurrentCamera.ViewportSize, SAFE, "the device safe area")
end)

-- A button that slides out of the safe area over the left cutout: 9 to 109 px from the screen's left edge
local function Overflowing(Gui)
	local Button = New("TextButton", { Text = "", AutoButtonColor = false, BorderSizePixel = 0, BackgroundColor3 = RED, Position = UDim2.fromOffset(-50, 50), Size = UDim2.fromOffset(100, 50) }, Gui)
	Frames(2)
	return Button
end

Case("ScreenGui.ClipToDeviceSafeArea", "If this property is true, all GuiObject descendants of the ScreenGui will be clipped to the device's safe area. If this property is false, GuiObject descendants will not be clipped to the device's safe area", function(Gui)
	local Button = Overflowing(Gui)
	for _, Clip in { true, false, true } do
		Gui.ClipToDeviceSafeArea = Clip
		Frames()
		Eq(Under(Button, 30, 130), not Clip, "under a point over the cutout, clipped " .. tostring(Clip))
		Eq(Under(Button, 80, 130), true, "under a point in the safe area, clipped " .. tostring(Clip))
	end
end)

Case("ScreenGui.ClipToDeviceSafeArea", "all GuiObject descendants of the ScreenGui will be clipped to the device's safe area... If this property is false, GuiObject descendants may be obscured by the camera notch or other screen cutouts", function(Gui)
	local Button = Overflowing(Gui)
	for _, Clip in { true, false } do
		Gui.ClipToDeviceSafeArea = Clip
		Frames()
		local Pixel = Draw(Gui)
		Drawn(Pixel(Button, 48, 25), if Clip then BLACK else RED, "over the cutout, clipped " .. tostring(Clip))
		Drawn(Pixel(Button, 52, 25), RED, "in the safe area, clipped " .. tostring(Clip))
	end
end, { draw = true })

Case("ScreenGui.ClipToDeviceSafeArea", "Note that this property will be ignored if you set ScreenGui.ScreenInsets to None, as doing so implies that you intentionally want to disregard the device's safe insets", function(Gui)
	Gui.ScreenInsets = Enum.ScreenInsets.None
	local Button = New("TextButton", { Text = "", AutoButtonColor = false, BorderSizePixel = 0, BackgroundColor3 = RED, Position = UDim2.fromOffset(9, 100), Size = UDim2.fromOffset(100, 50) }, Gui)
	Frames(2)
	Eq(Gui.ClipToDeviceSafeArea, true, "ClipToDeviceSafeArea")
	Eq(Under(Button, 30, 125), true, "under a point over the cutout")
	Drawn(Draw(Gui)(Button, 21, 25), RED, "over the cutout")
end, { draw = true, covers = { "Enum.ScreenInsets.None" } })

-- The colours at the screen's left and right edges and its bottom, with a frame filling the device safe area
local function Edges(Gui, A)
	Frames()
	local Pixel = Draw(Gui)
	return Pixel(A, -LEFT + 2, 100), Pixel(A, A.AbsoluteSize.X + RIGHT - 2, 100), Pixel(A, 100, A.AbsoluteSize.Y + BOTTOM - 2)
end

local function AllDrawn(Want, What, ...)
	for Index, Got in { ... } do
		Drawn(Got, Want, What .. ", at the " .. ({ "left", "right", "bottom" })[Index])
	end
end

Case("Enum.SafeAreaCompatibility.FullscreenExtension", "If the total area of any descendant GuiObject within the ScreenGui covers the device's safe area both horizontally and vertically, its background area will be expanded to cover the fullscreen area", function(Gui)
	Gui.ClipToDeviceSafeArea = false
	local _, _, A = Full(Gui, Enum.ScreenInsets.DeviceSafeInsets)
	Eq(Gui.SafeAreaCompatibility, Enum.SafeAreaCompatibility.FullscreenExtension, "the default")
	AllDrawn(RED, "covering the safe area", Edges(Gui, A))
	A.Size = UDim2.new(1, 0, 1, -10)
	AllDrawn(BLACK, "covering it horizontally only", Edges(Gui, A))
	A.Size = UDim2.new(1, -10, 1, 0)
	AllDrawn(BLACK, "covering it vertically only", Edges(Gui, A))
end, { draw = true, covers = { "ScreenGui.SafeAreaCompatibility" } })

Case("Enum.SafeAreaCompatibility.FullscreenExtension", "the total area of any descendant GuiObject within the ScreenGui (including any applied border or UIStroke)", function(Gui)
	Gui.ClipToDeviceSafeArea = false
	local _, _, A = Full(Gui, Enum.ScreenInsets.DeviceSafeInsets, { Position = UDim2.fromOffset(5, 5), Size = UDim2.new(1, -10, 1, -10) })
	AllDrawn(BLACK, "5 px short on every side", Edges(Gui, A))
	A.BorderColor3 = RED
	A.BorderSizePixel = 5
	AllDrawn(RED, "with a border of 5 px", Edges(Gui, A))
	A.BorderSizePixel = 0
	New("UIStroke", { Thickness = 5, Color = RED }, A)
	AllDrawn(RED, "with a stroke of 5 px", Edges(Gui, A))
end, { draw = true, covers = { "ScreenGui.SafeAreaCompatibility" } })

Case("Enum.SafeAreaCompatibility.FullscreenExtension", "This expansion does not affect the size or position of the descendant's content", function(Gui)
	Gui.ClipToDeviceSafeArea = false
	local _, _, A = Full(Gui, Enum.ScreenInsets.DeviceSafeInsets)
	local Child = New("Frame", { Size = UDim2.fromScale(0.5, 0.5), BackgroundColor3 = GREEN, BorderSizePixel = 0 }, A)
	Frames()
	Near(A.AbsoluteSize, SAFE, "size")
	Near(Child.AbsoluteSize, SAFE / 2, "the content's size")
	Near(Child.AbsolutePosition, A.AbsolutePosition, "the content's position")
	local Pixel = Draw(Gui)
	Drawn(Pixel(Child, 2, 100), GREEN, "the content")
	Drawn(Pixel(Child, -3, 100), RED, "left of the content")
end, { draw = true })

Case("Enum.SafeAreaCompatibility.FullscreenExtension", "except in the case of ImageLabel, ImageButton, or VideoFrame where the image/video is considered part of the background and will be expanded to fullscreen", function(Gui)
	Gui.ClipToDeviceSafeArea = false
	Gui.ScreenInsets = Enum.ScreenInsets.DeviceSafeInsets
	-- (four columns: red, green, blue and red. On the whole screen the first ends 213 px from its left edge; in the safe area it would
	-- end at 242)
	local Columns = { RED, GREEN, BLUE, RED }
	local Pixels = buffer.create(4 * 4)
	for Index, Colour in Columns do
		buffer.writeu8(Pixels, (Index - 1) * 4, Colour.R * 255)
		buffer.writeu8(Pixels, (Index - 1) * 4 + 1, Colour.G * 255)
		buffer.writeu8(Pixels, (Index - 1) * 4 + 2, Colour.B * 255)
		buffer.writeu8(Pixels, (Index - 1) * 4 + 3, 255)
	end
	local Uri = ImageFile(4, 1, Pixels)
	for _, Class in { "ImageLabel", "ImageButton" } do
		local Picture = New(Class, { Size = UDim2.fromScale(1, 1), BorderSizePixel = 0, BackgroundTransparency = 1, Image = Uri, ResampleMode = Enum.ResamplerMode.Pixelated }, Gui)
		Frames(2)
		local Pixel = Draw(Gui)
		Drawn(Pixel(Picture, 5 - LEFT, 200), RED, Class .. ", the first column over the cutout")
		Drawn(Pixel(Picture, 205 - LEFT, 200), RED, Class .. ", the first column's end")
		Drawn(Pixel(Picture, 225 - LEFT, 200), GREEN, Class .. ", the second column's start")
		Picture:Destroy()
	end
end, { draw = true })

Case("Enum.SafeAreaCompatibility.None", "Do not apply compatibility transformations to any descendants of the ScreenGui", function(Gui)
	Gui.ClipToDeviceSafeArea = false
	local _, _, A = Full(Gui, Enum.ScreenInsets.DeviceSafeInsets)
	AllDrawn(RED, "extended", Edges(Gui, A))
	Gui.SafeAreaCompatibility = Enum.SafeAreaCompatibility.None
	AllDrawn(BLACK, "not extended", Edges(Gui, A))
	Drawn(Draw(Gui)(A, 2, 100), RED, "in the safe area")
end, { draw = true, covers = { "ScreenGui.SafeAreaCompatibility" } })

Case("ScreenGui.SafeAreaCompatibility", "Note that descendant UI objects will continue to be clipped by the device's safe area if ScreenGui.ClipToDeviceSafeArea is set to true", function(Gui)
	local _, _, A = Full(Gui, Enum.ScreenInsets.DeviceSafeInsets)
	Eq(Gui.ClipToDeviceSafeArea, true, "ClipToDeviceSafeArea")
	AllDrawn(BLACK, "clipped", Edges(Gui, A))
	Drawn(Draw(Gui)(A, 2, 100), RED, "in the safe area")
end, { draw = true, covers = { "ScreenGui.ClipToDeviceSafeArea" } })
