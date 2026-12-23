-- What GUI looks like as Roblox's API reference states it (create.roblox.com/docs/reference/engine/classes/<Class>,
-- /enums/<Enum>): each case builds an interface, draws it with r-interface's renderer and reads the pixels the quoted sentence is
-- about. Only what the sentence says is checked: where the reference leaves something open (which texel a blend favours,
-- where in the element a scaled-down gradient sits), the case holds whichever way it goes.
local AssetService = game:GetService("AssetService")

local White, Black = Color3.new(1, 1, 1), Color3.new(0, 0, 0)
local Red, Green, Blue = Color3.new(1, 0, 0), Color3.new(0, 1, 0), Color3.new(0, 0, 1)
local Yellow = Color3.new(1, 1, 0)

-- A 100 x 100 white object at (200, 200) with no border
local function Box(Gui, Props, Class)
	local Object = New(Class or "Frame", { Position = UDim2.fromOffset(200, 200), Size = UDim2.fromOffset(100, 100), BorderSizePixel = 0, BackgroundColor3 = White }, nil)
	for Name, Value in Props or {} do
		Object[Name] = Value
	end
	Object.Parent = Gui
	return Object
end

-- The RGBA bytes of an image whose texel at (Column, Row), from 0, is the Color3 and alpha that `Texel` returns
local function Texels(Width, Height, Texel)
	local Bytes = buffer.create(Width * Height * 4)
	for Row = 0, Height - 1 do
		for Column = 0, Width - 1 do
			local Colour, Alpha = Texel(Column, Row)
			local Start = (Row * Width + Column) * 4
			buffer.writeu8(Bytes, Start, math.round(Colour.R * 255))
			buffer.writeu8(Bytes, Start + 1, math.round(Colour.G * 255))
			buffer.writeu8(Bytes, Start + 2, math.round(Colour.B * 255))
			buffer.writeu8(Bytes, Start + 3, math.round((Alpha or 1) * 255))
		end
	end
	return Bytes
end

-- ... as an EditableImage's content
local function Picture(Width, Height, Texel)
	local Image = AssetService:CreateEditableImage({ Size = Vector2.new(Width, Height) })
	Image:WritePixelsBuffer(Vector2.zero, Vector2.new(Width, Height), Texels(Width, Height, Texel))
	return Content.fromObject(Image)
end

-- ... as the URI of an image file
local function File(Width, Height, Texel)
	return ImageFile(Width, Height, Texels(Width, Height, Texel))
end

local function Solid(Colour)
	return function()
		return Colour
	end
end

-- 16 x 16 texels: the top-left quadrant red, the top-right green, the bottom-left blue, the bottom-right yellow
local function Quadrants(Column, Row)
	return if Row < 8 then (if Column < 8 then Red else Green) else (if Column < 8 then Blue else Yellow)
end

-- The pixels of the row `Y` (or of the column `X`) of an object that `Test` accepts: the first, the last and how many
local function Along(Pixel, Object, From, To, Place, Test)
	local First, Last, Count = nil, nil, 0
	for At = From, To do
		if Test(Pixel(Object, Place(At))) then
			First, Last, Count = First or At, At, Count + 1
		end
	end
	return First, Last, Count
end

local function Row(Y)
	return function(At)
		return At, Y
	end
end

local function Column(X)
	return function(At)
		return X, At
	end
end

local function Like(Colour, Slack)
	return function(Got)
		return Apart(Got, Colour) <= (Slack or 2)
	end
end

local function Unlike(Colour, Slack)
	return function(Got)
		return Apart(Got, Colour) > (Slack or 2)
	end
end

-- The box of the pixels of an object's area (and `Around` px outside it) that `Test` accepts: left, top, right, bottom, how many
local function Ink(Pixel, Object, Test, Around)
	local Out = Around or 0
	local Left, Top, Right, Bottom, Count = math.huge, math.huge, -math.huge, -math.huge, 0
	for Y = -Out, math.ceil(Object.AbsoluteSize.Y) - 1 + Out do
		for X = -Out, math.ceil(Object.AbsoluteSize.X) - 1 + Out do
			if Test(Pixel(Object, X, Y)) then
				Left, Right = math.min(Left, X), math.max(Right, X)
				Top, Bottom = math.min(Top, Y), math.max(Bottom, Y)
				Count += 1
			end
		end
	end
	return { Left = Left, Top = Top, Right = Right, Bottom = Bottom, Count = Count }
end

-- Background and border

Case("GuiObject.BackgroundColor3", "This property determines the color of a GuiObject background (the fill color)", function(Gui)
	local Colour = Color3.fromRGB(10, 200, 30)
	for _, Class in { "Frame", "TextLabel", "TextButton", "TextBox", "ImageLabel", "ImageButton", "ScrollingFrame", "CanvasGroup", "ViewportFrame", "VideoFrame" } do
		local A = Box(Gui, { BackgroundColor3 = Colour }, Class)
		if A:IsA("TextLabel") or A:IsA("TextButton") or A:IsA("TextBox") then
			A.Text = ""
		end
		local Pixel = Draw(Gui)
		Drawn(Pixel(A, 50, 50), Colour, Class .. "'s centre")
		Drawn(Pixel(A, 0, 0), Colour, Class .. "'s corner")
		Drawn(Pixel(A, 100, 50), Black, "past " .. Class .. "'s right edge")
		A:Destroy()
	end
end, { draw = true })

Case("GuiObject.BackgroundTransparency", "If this property is set to 1, neither the background nor the border will render and the GUI background will be completely transparent", function(Gui)
	local A = Box(Gui, { BackgroundTransparency = 1, BorderSizePixel = 10, BorderColor3 = Red })
	local Pixel = Draw(Gui, Blue)
	Drawn(Pixel(A, 50, 50), Blue, "the background at 1")
	Drawn(Pixel(A, -5, 50), Blue, "the border at 1")
	A.BackgroundTransparency = 0
	Pixel = Draw(Gui, Blue)
	Drawn(Pixel(A, 50, 50), White, "the background at 0")
	Drawn(Pixel(A, -5, 50), Red, "the border at 0")
end, { draw = true, covers = { "GuiObject.BackgroundColor3" } })

Case("GuiObject.BackgroundTransparency", "This property determines the transparency of the GuiObject background and border", function(Gui)
	local A = Box(Gui, { BackgroundTransparency = 0.5, BorderSizePixel = 10, BorderColor3 = White })
	local Pixel = Draw(Gui)
	local Fill, Border = Pixel(A, 50, 50)[1], Pixel(A, -5, 50)[1]
	Is(Fill > 100 and Fill < 155, "white at 0.5 over black is in between: " .. Fill)
	Is(Border > 100 and Border < 155, "its border too: " .. Border)
end, { draw = true })

Case("GuiObject.BackgroundTransparency", "It does not, however, determine the transparency of text if the GUI is a TextBox, TextButton, or TextLabel", function(Gui)
	for _, Class in { "TextBox", "TextButton", "TextLabel" } do
		local A = Box(Gui, { BackgroundTransparency = 1, Text = "HHH", TextSize = 40, TextColor3 = Green }, Class)
		Is(Ink(Draw(Gui), A, Like(Green)).Count > 100, Class .. "'s text is drawn opaque")
		A:Destroy()
	end
end, { draw = true, font = true })

Case("GuiObject.BorderColor3", "Determines the color of the GuiObject rectangular border... This is separate from the object's BackgroundColor3", function(Gui)
	local Colour = Color3.fromRGB(200, 40, 90)
	local A = Box(Gui, { BorderColor3 = Colour, BorderSizePixel = 8 })
	local Pixel = Draw(Gui)
	for _, Place in { { -4, 50 }, { 103, 50 }, { 50, -4 }, { 50, 103 }, { -4, -4 }, { 103, 103 } } do
		Drawn(Pixel(A, Place[1], Place[2]), Colour, string.format("the border at %d, %d", Place[1], Place[2]))
	end
	Drawn(Pixel(A, 50, 50), White, "the background")
end, { draw = true })

Case("GuiObject.BorderColor3", "You will not be able to see the object's border if its BorderSizePixel property is set to 0", function(Gui)
	local A = Box(Gui, { BorderColor3 = Red, BorderSizePixel = 0 })
	Eq(Ink(Draw(Gui), A, Like(Red), 5).Count, 0, "border pixels")
end, { draw = true, covers = { "GuiObject.BorderSizePixel" } })

Case("GuiObject.BorderSizePixel", "This property determines how wide the GuiObject border renders, in pixels. Setting this to 0 disables the border altogether", function(Gui)
	local A = Box(Gui, { BorderColor3 = Red })
	for _, Wide in { 0, 1, 3, 12 } do
		A.BorderSizePixel = Wide
		local Pixel = Draw(Gui)
		local _, _, Left = Along(Pixel, A, -20, 50, Row(50), Like(Red))
		local _, _, Top = Along(Pixel, A, -20, 50, Column(50), Like(Red))
		Eq(Left, Wide, "the left border's width at " .. Wide)
		Eq(Top, Wide, "the top border's height at " .. Wide)
	end
end, { draw = true })

-- The border's first and last pixel left of a 100 px wide box's middle, and the width of a child that fills the box
local function Bordered(Gui, Mode, Wide)
	local A = Box(Gui, { BorderColor3 = Red, BorderSizePixel = Wide, BorderMode = Mode })
	local Full = New("Frame", { Size = UDim2.fromScale(1, 1), BackgroundTransparency = 1 }, A)
	local First, Last = Along(Draw(Gui), A, -30, 50, Row(50), Like(Red))
	local Width = Full.AbsoluteSize.X
	A:Destroy()
	return First, Last, Width
end

Case("Enum.BorderMode.Outline", "As BorderSizePixel increases, the border grows outward. The dimensions of the GuiObject's contents do not change", function(Gui)
	for _, Wide in { 4, 10 } do
		local First, Last, Width = Bordered(Gui, Enum.BorderMode.Outline, Wide)
		Eq(First, -Wide, "the border's outer edge at " .. Wide)
		Eq(Last, -1, "its inner edge")
		Near(Width, 100, "the contents' width")
	end
end, { draw = true, covers = { "GuiObject.BorderMode" } })

Case("Enum.BorderMode.Middle", "As BorderSizePixel increases, the border grows evenly inward and outward. The dimensions of the GuiObject's contents are reduced at a 1:1 ratio", function(Gui)
	for _, Wide in { 4, 10 } do
		local First, Last, Width = Bordered(Gui, Enum.BorderMode.Middle, Wide)
		Eq(First, -Wide / 2, "the border's outer edge at " .. Wide)
		Eq(Last, Wide / 2 - 1, "its inner edge")
		Near(Width, 100 - Wide, "the contents' width")
	end
end, { draw = true, covers = { "GuiObject.BorderMode" } })

Case("Enum.BorderMode.Inset", "As BorderSizePixel increases, the border grows evenly inward only. The dimensions of the GuiObject's contents are reduced at a 1:2 ratio", function(Gui)
	for _, Wide in { 4, 10 } do
		local First, Last, Width = Bordered(Gui, Enum.BorderMode.Inset, Wide)
		Eq(First, 0, "the border's outer edge at " .. Wide)
		Eq(Last, Wide - 1, "its inner edge")
		Near(Width, 100 - 2 * Wide, "the contents' width")
	end
end, { draw = true, covers = { "GuiObject.BorderMode" } })

Case("GuiObject.Visible", "This property determines whether the GuiObject will render its shape and its descendants", function(Gui)
	local A = Box(Gui)
	local B = New("Frame", { Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(20, 20), BackgroundColor3 = Red, BorderSizePixel = 0 }, A)
	Drawn(Draw(Gui)(B, 5, 5), Red, "the descendant, shown")
	A.Visible = false
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 50, 50), Black, "its shape, hidden")
	Drawn(Pixel(A, 25, 25), Black, "its descendant, hidden")
end, { draw = true })

Case("GuiObject.ClipsDescendants", "This property determines if the GuiObject will clip (make invisible) any portions of descendant GUI elements that would otherwise render outside the bounds of the rectangle", function(Gui)
	local A = Box(Gui)
	New("Frame", { Position = UDim2.fromOffset(50, 50), Size = UDim2.fromOffset(100, 100), BackgroundColor3 = Red, BorderSizePixel = 0 }, A)
	A.ClipsDescendants = false
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 120, 120), Red, "outside, unclipped")
	A.ClipsDescendants = true
	Pixel = Draw(Gui)
	Drawn(Pixel(A, 120, 120), Black, "outside, clipped")
	Drawn(Pixel(A, 75, 75), Red, "inside, clipped")
end, { draw = true })

Case("GuiObject.ZIndex", "Determines the order in which a GuiObject renders relative to others. GuiObjects are rendered in ascending priority order, such that those with lower values are rendered under those with higher values", function(Gui)
	local A = Box(Gui, { BackgroundColor3 = Red, ZIndex = 2 })
	local B = Box(Gui, { BackgroundColor3 = Blue, ZIndex = 1 })
	Drawn(Draw(Gui)(A, 50, 50), Red, "red above blue")
	B.ZIndex = 3
	Drawn(Draw(Gui)(A, 50, 50), Blue, "blue above red")
end, { draw = true })

Case("GuiObject.Rotation", "This property determines the number of degrees by which the GuiObject is rotated. Rotation is relative to the center of its parent", function(Gui)
	-- (a 100 x 20 bar turned a quarter about its own centre stands 100 px tall)
	local A = Box(Gui, { Size = UDim2.fromOffset(100, 20), Rotation = 90 })
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 50, -35), White, "above the bar, inside it once turned")
	Drawn(Pixel(A, 50, 55), White, "below the bar, inside it once turned")
	Drawn(Pixel(A, 5, 10), Black, "its left end, empty once turned")
end, { draw = true })

-- CanvasGroup

Case("CanvasGroup.GroupColor3", "Color tint that applies to the rendered group", function(Gui)
	local A = Box(Gui, { GroupColor3 = Green }, "CanvasGroup")
	local B = New("Frame", { Size = UDim2.fromOffset(30, 30), BackgroundColor3 = Red, BorderSizePixel = 0 }, A)
	local C = New("Frame", { Position = UDim2.fromOffset(50, 50), Size = UDim2.fromOffset(30, 30), BackgroundColor3 = Yellow, BorderSizePixel = 0 }, A)
	local Pixel = Draw(Gui, Blue)
	Drawn(Pixel(A, 40, 10), Green, "its white background")
	Drawn(Pixel(B, 15, 15), Black, "a red child")
	Drawn(Pixel(C, 15, 15), Green, "a yellow child")
	A.GroupColor3 = White
	Drawn(Draw(Gui, Blue)(C, 15, 15), Yellow, "a yellow child under a white tint")
end, { draw = true })

Case("CanvasGroup.GroupTransparency", "Transparency that applies to the rendered group", function(Gui)
	-- (the group is rendered, then made transparent: a child under an opaque one does not show through it)
	local A = Box(Gui, { BackgroundTransparency = 1, GroupTransparency = 0.5 }, "CanvasGroup")
	New("Frame", { Size = UDim2.fromOffset(80, 80), BackgroundColor3 = Red, BorderSizePixel = 0, ZIndex = 1 }, A)
	New("Frame", { Position = UDim2.fromOffset(20, 20), Size = UDim2.fromOffset(80, 80), BackgroundColor3 = Blue, BorderSizePixel = 0, ZIndex = 2 }, A)
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 10, 10), { 127.5, 0, 0 }, "the red child at half", 3)
	Drawn(Pixel(A, 50, 50), { 0, 0, 127.5 }, "where blue covers red: blue at half, no red", 3)
	A.GroupTransparency = 1
	Drawn(Draw(Gui)(A, 50, 50), Black, "at 1")
	A.GroupTransparency = 0
	Drawn(Draw(Gui)(A, 50, 50), Blue, "at 0")
end, { draw = true })

-- Images

for _, Class in { "ImageLabel", "ImageButton" } do
	-- An image of that class with no background, its texels drawn as they are (Pixelated unless given)
	local function Image(Gui, Content, Props)
		local A = Box(Gui, { BackgroundTransparency = 1, ImageContent = Content, ResampleMode = Enum.ResamplerMode.Pixelated }, Class)
		if Class == "ImageButton" then
			A.AutoButtonColor = false
		end
		for Name, Value in Props or {} do
			A[Name] = Value
		end
		Frames()
		return A
	end

	Case(Class .. ".Image", "The image content displayed by the UI element. Reads and writes to ImageContent", function(Gui)
		local One, Two = File(8, 8, Solid(Green)), File(8, 8, Solid(Red))
		local A = Image(Gui, Content.none, { Image = One })
		Eq(A.ImageContent.Uri, One, "ImageContent after Image")
		Drawn(Draw(Gui)(A, 50, 50), Green, "the image")
		A.ImageContent = Content.fromUri(Two)
		Eq(A.Image, Two, "Image after ImageContent")
		Drawn(Draw(Gui)(A, 50, 50), Red, "the other image")
	end, { draw = true, covers = { Class .. ".ImageContent" } })

	Case(Class .. ".ImageContent", "The image content displayed by the UI element. Supports asset URIs and EditableImage objects", function(Gui)
		local A = Image(Gui, Picture(8, 8, Solid(Green)))
		Drawn(Draw(Gui)(A, 50, 50), Green, "an EditableImage")
		A.ImageContent = Content.fromUri(File(8, 8, Solid(Blue)))
		Drawn(Draw(Gui)(A, 50, 50), Blue, "a URI")
	end, { draw = true })

	Case(Class .. ".ImageColor3", "This property determines how an image is colorized. When set to white, no colorization occurs... if the source image is completely white with transparency, you can set the entire color of the image at once with this property", function(Gui)
		local A = Image(Gui, Picture(16, 16, Quadrants), { ImageColor3 = White })
		local Pixel = Draw(Gui)
		Drawn(Pixel(A, 25, 25), Red, "red texels under white")
		Drawn(Pixel(A, 75, 75), Yellow, "yellow texels under white")
		local Colour = Color3.fromRGB(20, 160, 230)
		A.ImageContent = Picture(8, 8, Solid(White))
		A.ImageColor3 = Colour
		Frames()
		Drawn(Draw(Gui)(A, 50, 50), Colour, "a white image")
	end, { draw = true })

	Case(Class .. ".ImageTransparency", "This property determines the alpha of a UI element's rendered image. A value of 0 is completely opaque and a value of 1 is completely transparent (invisible)", function(Gui)
		local A = Image(Gui, Picture(8, 8, Solid(Red)), { ImageTransparency = 0 })
		Drawn(Draw(Gui, Blue)(A, 50, 50), Red, "at 0")
		A.ImageTransparency = 1
		Drawn(Draw(Gui, Blue)(A, 50, 50), Blue, "at 1")
		A.ImageTransparency = 0.5
		local Half = Draw(Gui, Blue)(A, 50, 50)
		Is(Half[1] > 100 and Half[1] < 155 and Half[3] > 100 and Half[3] < 155, "in between at 0.5")
	end, { draw = true })

	Case(Class .. ".ImageRectOffset", "Allows the partial display of an image in conjunction with ImageRectSize. This property determines the pixel offset (from the top-left) of the image area to be displayed", function(Gui)
		local A = Image(Gui, Picture(16, 16, Quadrants), { ImageRectSize = Vector2.new(8, 8) })
		for Place, Colour in { [Vector2.new(0, 0)] = Red, [Vector2.new(8, 0)] = Green, [Vector2.new(0, 8)] = Blue, [Vector2.new(8, 8)] = Yellow } do
			A.ImageRectOffset = Place
			local Pixel = Draw(Gui)
			for _, At in { { 5, 5 }, { 94, 5 }, { 50, 50 }, { 5, 94 }, { 94, 94 } } do
				Drawn(Pixel(A, At[1], At[2]), Colour, string.format("offset %s at %d, %d", tostring(Place), At[1], At[2]))
			end
		end
	end, { draw = true, covers = { Class .. ".ImageRectSize" } })

	Case(Class .. ".ImageRectSize", "This property determines the pixel size of the image area to be displayed. If either dimension is set to 0, the entire image is displayed instead", function(Gui)
		local A = Image(Gui, Picture(16, 16, Quadrants), { ImageRectSize = Vector2.new(16, 8) })
		local Pixel = Draw(Gui)
		Drawn(Pixel(A, 25, 90), Red, "the top half's left, at the bottom")
		Drawn(Pixel(A, 75, 90), Green, "the top half's right, at the bottom")
		A.ImageRectSize = Vector2.zero
		Pixel = Draw(Gui)
		Drawn(Pixel(A, 25, 25), Red, "(0, 0) top left")
		Drawn(Pixel(A, 75, 25), Green, "(0, 0) top right")
		Drawn(Pixel(A, 25, 75), Blue, "(0, 0) bottom left")
		Drawn(Pixel(A, 75, 75), Yellow, "(0, 0) bottom right")
		-- (one zero side: the line of the image the rect lies on, as recorded)
		A.ImageRectSize = Vector2.new(16, 0)
		Pixel = Draw(Gui)
		Drawn(Pixel(A, 25, 75), Red, "(16, 0) bottom left")
		Drawn(Pixel(A, 75, 75), Green, "(16, 0) bottom right")
		A.ImageRectSize = Vector2.new(0, 16)
		Pixel = Draw(Gui)
		Drawn(Pixel(A, 75, 25), Red, "(0, 16) top right")
		Drawn(Pixel(A, 75, 75), Blue, "(0, 16) bottom right")
	end, { draw = true, studio = "one zero side shows the line of the image the rect lies on, not the entire image, recording ui-image/image-zero-rect" })

	-- 12 x 12 texels with 4 px corners (red), edges (green) and centre (blue)
	local function Nine(Column, Row)
		local Side, End = Column < 4 or Column >= 8, Row < 4 or Row >= 8
		return if Side and End then Red elseif Side or End then Green else Blue
	end

	Case(Class .. ".SliceCenter", "This property sets the slice boundaries of a 9-sliced image when ScaleType is set to Enum.ScaleType.Slice", function(Gui)
		local A = Image(Gui, Picture(12, 12, Nine), { ScaleType = Enum.ScaleType.Slice, SliceCenter = Rect.new(4, 4, 8, 8) })
		local _, Last = Along(Draw(Gui), A, 0, 50, Row(1), Like(Red))
		Eq(Last, 3, "a 4 px corner's last pixel")
		-- (boundaries 2 px in: the corner is 2 px of red, then the edge's slice, 2 of its 8 texels red, is stretched)
		A.SliceCenter = Rect.new(2, 2, 10, 10)
		_, Last = Along(Draw(Gui), A, 0, 50, Row(1), Like(Red))
		Is(Last > 10, "boundaries inside the red corner stretch its inner part, to " .. tostring(Last))
	end, { draw = true, covers = { "Enum.ScaleType.Slice" } })

	Case(Class .. ".ScaleType", "For Enum.ScaleType.Slice... when scaling up, the corners will remain the source image size. The edges of the image will stretch to the width/height of the image. Finally, the center of the image will stretch to fill the center area of the image", function(Gui)
		local A = Image(Gui, Picture(12, 12, Nine), { ScaleType = Enum.ScaleType.Slice, SliceCenter = Rect.new(4, 4, 8, 8), Size = UDim2.fromOffset(120, 60) })
		local Pixel = Draw(Gui)
		for _, Corner in { { 0, 0 }, { 116, 0 }, { 0, 56 }, { 116, 56 } } do
			Drawn(Pixel(A, Corner[1], Corner[2]), Red, "a corner's first pixel")
			Drawn(Pixel(A, Corner[1] + 3, Corner[2] + 3), Red, "a corner's last pixel")
		end
		for _, Edge in { { 4, 0 }, { 60, 3 }, { 115, 1 }, { 0, 4 }, { 2, 55 }, { 119, 30 }, { 60, 59 } } do
			Drawn(Pixel(A, Edge[1], Edge[2]), Green, string.format("an edge at %d, %d", Edge[1], Edge[2]))
		end
		for _, Middle in { { 4, 4 }, { 60, 30 }, { 115, 55 } } do
			Drawn(Pixel(A, Middle[1], Middle[2]), Blue, string.format("the centre at %d, %d", Middle[1], Middle[2]))
		end
	end, { draw = true, covers = { "Enum.ScaleType.Slice", Class .. ".SliceCenter" } })

	Case(Class .. ".SliceScale", "Scales the 9-slice edges by the specified ratio. This means that the edges around the 9-slice will grow as if you'd uploaded a new version of the texture upscaled", function(Gui)
		local A = Image(Gui, Picture(12, 12, Nine), { ScaleType = Enum.ScaleType.Slice, SliceCenter = Rect.new(4, 4, 8, 8), SliceScale = 3 })
		local _, Last = Along(Draw(Gui), A, 0, 50, Row(1), Like(Red))
		Eq(Last, 11, "a 4 px corner at 3 times: its last pixel")
	end, { draw = true })

	Case(Class .. ".ScaleType", "By default, this property is Enum.ScaleType.Stretch which will simply stretch/compact the image dimensions so it fits the UI element's space exactly", function(Gui)
		for _, Size in { Vector2.new(120, 60), Vector2.new(40, 160), Vector2.new(8, 8) } do
			local A = Image(Gui, Picture(16, 16, Quadrants), { Size = UDim2.fromOffset(Size.X, Size.Y) })
			local Pixel = Draw(Gui)
			local X, Y = Size.X / 4, Size.Y / 4
			Drawn(Pixel(A, X, Y), Red, tostring(Size) .. " top left")
			Drawn(Pixel(A, 3 * X, Y), Green, tostring(Size) .. " top right")
			Drawn(Pixel(A, X, 3 * Y), Blue, tostring(Size) .. " bottom left")
			Drawn(Pixel(A, 3 * X, 3 * Y), Yellow, tostring(Size) .. " bottom right")
			Drawn(Pixel(A, 0, 0), Red, tostring(Size) .. " first pixel")
			Drawn(Pixel(A, Size.X - 1, Size.Y - 1), Yellow, tostring(Size) .. " last pixel")
			A:Destroy()
		end
	end, { draw = true, covers = { "Enum.ScaleType.Stretch" } })

	Case(Class .. ".TileSize", "For tiled images, where the size of each image tile is determined by the TileSize property. Tiling starts at the top-left corner of the image", function(Gui)
		local A = Image(Gui, Picture(16, 16, Quadrants), { ScaleType = Enum.ScaleType.Tile, TileSize = UDim2.fromOffset(40, 20) })
		local Pixel = Draw(Gui)
		for TileX = 0, 1 do
			for TileY = 0, 4 do
				local What = string.format("tile %d, %d", TileX, TileY)
				Drawn(Pixel(A, TileX * 40 + 10, TileY * 20 + 5), Red, What .. " top left")
				Drawn(Pixel(A, TileX * 40 + 30, TileY * 20 + 5), Green, What .. " top right")
				Drawn(Pixel(A, TileX * 40 + 10, TileY * 20 + 15), Blue, What .. " bottom left")
				Drawn(Pixel(A, TileX * 40 + 30, TileY * 20 + 15), Yellow, What .. " bottom right")
			end
		end
		A.TileSize = UDim2.fromScale(0.5, 1)
		Pixel = Draw(Gui)
		Drawn(Pixel(A, 60, 25), Red, "the second of two tiles half as wide: its left")
		Drawn(Pixel(A, 90, 75), Yellow, "and its bottom right")
	end, { draw = true, covers = { "Enum.ScaleType.Tile" } })

	Case(Class .. ".ResampleMode", "By default, the image smooths out texturing when displayed on the screen larger or smaller than its size in texture memory. When set to Enum.ResamplerMode.Pixelated, the image preserves the sharp edges of pixels", function(Gui)
		local function Halves(Column)
			return if Column == 0 then Black else White
		end
		local A = Image(Gui, Picture(2, 2, Halves), { ResampleMode = Enum.ResamplerMode.Pixelated })
		local Pixel = Draw(Gui, Red)
		local function Between(Got)
			return Got[2] > 10 and Got[2] < 245
		end
		local _, _, Sharp = Along(Pixel, A, 0, 99, Row(50), Between)
		Eq(Sharp, 0, "pixels between black and white when Pixelated")
		Drawn(Pixel(A, 49, 50), Black, "the left texel's last pixel")
		Drawn(Pixel(A, 50, 50), White, "the right texel's first pixel")
		A.ResampleMode = Enum.ResamplerMode.Default
		local _, _, Smooth = Along(Draw(Gui, Red), A, 0, 99, Row(50), Between)
		Is(Smooth > 30, Smooth .. " pixels between black and white by default")
	end, { draw = true, covers = { "Enum.ResamplerMode.Pixelated", "Enum.ResamplerMode.Default" } })
end

-- An ImageLabel of W x H px with no background, showing 16 x 16 texels whose red is their column and green their row
local function Counted(Gui, Width, Height, ScaleType)
	return Box(Gui, {
		Size = UDim2.fromOffset(Width, Height),
		BackgroundTransparency = 1,
		ScaleType = ScaleType,
		ResampleMode = Enum.ResamplerMode.Pixelated,
		ImageContent = Picture(16, 16, function(Column, Row)
			return Color3.fromRGB(Column * 16, Row * 16, 255)
		end),
	}, "ImageLabel")
end

-- How many columns and rows of those texels show, and the box they are drawn in
local function Shown(Gui, A)
	Frames()
	local Pixel = Draw(Gui)
	local function Texel(Got)
		return Got[3] > 250
	end
	local Extent = Ink(Pixel, A, Texel, 20)
	local Columns, Rows = {}, {}
	for X = Extent.Left, Extent.Right do
		Columns[math.round(Pixel(A, X, (Extent.Top + Extent.Bottom) // 2)[1] / 16)] = true
	end
	for Y = Extent.Top, Extent.Bottom do
		Rows[math.round(Pixel(A, (Extent.Left + Extent.Right) // 2, Y)[2] / 16)] = true
	end
	local Wide, Tall = 0, 0
	for _ in Columns do
		Wide += 1
	end
	for _ in Rows do
		Tall += 1
	end
	return Wide, Tall, Extent
end

Case("Enum.ScaleType.Stretch", "The image is stretched to fit within the element", function(Gui)
	local A = Counted(Gui, 160, 48, Enum.ScaleType.Stretch)
	local Wide, Tall, Extent = Shown(Gui, A)
	Eq(Wide, 16, "columns shown")
	Eq(Tall, 16, "rows shown")
	Eq(Extent.Count, 160 * 48, "the element's pixels, all drawn")
end, { draw = true })

Case("Enum.ScaleType.Fit", "The image is scaled fit within the element X or Y dimension (whichever fits first)", function(Gui)
	for _, Size in { Vector2.new(160, 64), Vector2.new(64, 160) } do
		local A = Counted(Gui, Size.X, Size.Y, Enum.ScaleType.Fit)
		local Wide, Tall, Extent = Shown(Gui, A)
		Eq(Wide, 16, "columns shown in " .. tostring(Size))
		Eq(Tall, 16, "rows shown in " .. tostring(Size))
		Eq(Extent.Right - Extent.Left + 1, 64, "the drawn width in " .. tostring(Size))
		Eq(Extent.Bottom - Extent.Top + 1, 64, "the drawn height in " .. tostring(Size))
		Is(Extent.Left >= 0 and Extent.Top >= 0 and Extent.Right < Size.X and Extent.Bottom < Size.Y, "inside the element")
		A:Destroy()
	end
end, { draw = true, covers = { "ImageLabel.ScaleType" } })

Case("Enum.ScaleType.Crop", "The image is cropped to fit within the element", function(Gui)
	-- (scaled evenly to cover the element, 160 x 80 shows every column and half the rows; 80 x 160 the other way round)
	local A = Counted(Gui, 160, 80, Enum.ScaleType.Crop)
	local Wide, Tall, Extent = Shown(Gui, A)
	Eq(Wide, 16, "columns shown in a wide element")
	Is(Tall >= 8 and Tall <= 9, "half the rows shown in a wide element: " .. Tall)
	Eq(Extent.Count, 160 * 80, "the element's pixels, all drawn and no others")
	A:Destroy()
	A = Counted(Gui, 80, 160, Enum.ScaleType.Crop)
	Wide, Tall, Extent = Shown(Gui, A)
	Is(Wide >= 8 and Wide <= 9, "half the columns shown in a tall element: " .. Wide)
	Eq(Tall, 16, "rows shown in a tall element")
	Eq(Extent.Count, 80 * 160, "the tall element's pixels, all drawn and no others")
end, { draw = true, covers = { "ImageLabel.ScaleType" } })

Case("Enum.ScaleType.Tile", "The image is tiled to fit within the element. For example, if the element is twice the X dimension of the image, the image will appear twice (2 tiles)", function(Gui)
	local A = Counted(Gui, 32, 16, Enum.ScaleType.Tile)
	A.TileSize = UDim2.fromOffset(16, 16)
	Frames()
	local Pixel = Draw(Gui)
	for X = 0, 31 do
		Drawn(Pixel(A, X, 3), { (X % 16) * 16, 48, 255 }, "column " .. X)
	end
end, { draw = true })

Case("Enum.ResamplerMode.Default", "Bilinear filtering of the four near pixels in the image", function(Gui)
	-- (a 2 x 2 image at 100 times: the middle of the square between the four texels' centres is their mean, and half way
	-- between two centres is the mean of the two)
	local A = Box(Gui, { Size = UDim2.fromOffset(200, 200), BackgroundTransparency = 1, ImageContent = Picture(2, 2, function(Column, Row)
		return Color3.fromRGB(Column * 200, Row * 200, 100)
	end) }, "ImageLabel")
	Frames()
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 50, 50), { 0, 0, 100 }, "the first texel's centre", 3)
	Drawn(Pixel(A, 149, 50), { 200, 0, 100 }, "the second's", 3)
	Drawn(Pixel(A, 100, 100), { 100, 100, 100 }, "the middle of all four", 3)
	Drawn(Pixel(A, 100, 50), { 100, 0, 100 }, "half way between the first two", 3)
	Drawn(Pixel(A, 75, 50), { 50, 0, 100 }, "a quarter of the way", 3)
end, { draw = true })

Case("Enum.ResamplerMode.Pixelated", "Nearest neighbor filtering of the closest pixel in the image", function(Gui)
	local A = Counted(Gui, 160, 160, Enum.ScaleType.Stretch)
	Frames()
	local Pixel = Draw(Gui)
	for At = 0, 159 do
		Drawn(Pixel(A, At, At), { At // 10 * 16, At // 10 * 16, 255 }, "pixel " .. At)
	end
end, { draw = true })

-- ImageButton states

local function Button(Gui, Props)
	local A = Box(Gui, { BackgroundTransparency = 1, AutoButtonColor = false, ImageContent = Content.fromUri(File(8, 8, Solid(Red))) }, "ImageButton")
	for Name, Value in Props do
		A[Name] = Value
	end
	Move(700, 550)
	return A
end

Case("ImageButton.HoverImage", "A texture ID that will be used when the ImageButton is being hovered", function(Gui)
	local A = Button(Gui, { HoverImage = File(8, 8, Solid(Green)) })
	Drawn(Draw(Gui)(A, 50, 50), Red, "the pointer elsewhere")
	Move(Centre(A))
	Drawn(Draw(Gui)(A, 50, 50), Green, "hovered")
	Move(700, 550)
	Drawn(Draw(Gui)(A, 50, 50), Red, "the pointer gone again")
end, { draw = true })

Case("ImageButton.HoverImageContent", "When the button is hovered, it will render this image. Only asset URIs are supported for this property", function(Gui)
	local Uri = File(8, 8, Solid(Green))
	local A = Button(Gui, { HoverImageContent = Content.fromUri(Uri) })
	Eq(A.HoverImage, Uri, "HoverImage after HoverImageContent")
	Move(Centre(A))
	Drawn(Draw(Gui)(A, 50, 50), Green, "hovered")
end, { draw = true })

Case("ImageButton.PressedImage", "When the button is pressed, it will render this image", function(Gui)
	local A = Button(Gui, { PressedImage = File(8, 8, Solid(Blue)) })
	local X, Y = Centre(A)
	Move(X, Y)
	Drawn(Draw(Gui)(A, 50, 50), Red, "hovered")
	Down(X, Y)
	Drawn(Draw(Gui)(A, 50, 50), Blue, "pressed")
	Up(X, Y)
	Drawn(Draw(Gui)(A, 50, 50), Red, "let go")
end, { draw = true })

Case("ImageButton.PressedImageContent", "When the button is pressed, it will render this image. Only asset URIs are supported for this property", function(Gui)
	local Uri = File(8, 8, Solid(Blue))
	local A = Button(Gui, { HoverImage = File(8, 8, Solid(Green)), PressedImageContent = Content.fromUri(Uri) })
	Eq(A.PressedImage, Uri, "PressedImage after PressedImageContent")
	local X, Y = Centre(A)
	Move(X, Y)
	Down(X, Y)
	Drawn(Draw(Gui)(A, 50, 50), Blue, "pressed, over its hover image")
	Up(X, Y)
end, { draw = true })

-- Scroll bars

-- A 100 x 200 ScrollingFrame with a 20 px bar whose top, middle and bottom images are red, green and blue
local function Scroller(Gui, Props)
	local A = Box(Gui, {
		Size = UDim2.fromOffset(100, 200),
		BackgroundTransparency = 1,
		ScrollBarThickness = 20,
		CanvasSize = UDim2.fromOffset(0, 400),
		ScrollBarImageColor3 = White,
		ScrollBarImageTransparency = 0,
		TopImage = File(20, 20, Solid(Red)),
		MidImage = File(20, 20, Solid(Green)),
		BottomImage = File(20, 20, Solid(Blue)),
	}, "ScrollingFrame")
	for Name, Value in Props or {} do
		A[Name] = Value
	end
	Frames(2)
	return A
end

-- The red, green and blue runs along a scroll bar: { first, last, count } each
local function Parts(Pixel, A, To, Place)
	local Out = {}
	for Name, Colour in { Top = Red, Mid = Green, Bottom = Blue } do
		Out[Name] = { Along(Pixel, A, 0, To, Place, Like(Colour)) }
		Is(Out[Name][3] > 0, Name .. " is drawn")
	end
	return Out
end

Case("ScrollingFrame.TopImage", "Image which displays on the top of a vertical scroll bar, or the left of a horizontal scroll bar (rotated 90° counterclockwise for a horizontal scroll bar)", function(Gui)
	local A = Scroller(Gui)
	local Found = Parts(Draw(Gui), A, 199, Column(90))
	Is(Found.Top[2] < Found.Mid[1], "above the middle of a vertical bar")
	A:Destroy()
	-- (its top half red: turned 90 degrees counterclockwise, the red half is on the left)
	A = Scroller(Gui, { Size = UDim2.fromOffset(200, 100), CanvasSize = UDim2.fromOffset(400, 0), TopImage = File(20, 20, function(_, Row)
		return if Row < 10 then Red else White
	end) })
	local Pixel = Draw(Gui)
	local First, Last = Along(Pixel, A, 0, 199, Row(90), Like(Red, 40))
	local Half = Along(Pixel, A, 0, 199, Row(90), Like(White, 40))
	local Mid = Along(Pixel, A, 0, 199, Row(90), Like(Green, 40))
	Is(First and Half and Mid, "the top image and the middle are on a horizontal bar")
	Is(Last < Half and Half < Mid, "left of the middle of a horizontal bar, its top half to the left")
end, { draw = true, covers = { "ScrollingFrame.MidImage" } })

Case("ScrollingFrame.BottomImage", "Image that displays on the bottom of a vertical scroll bar, or the right of a horizontal scroll bar (rotated 90° counterclockwise for a horizontal scroll bar)", function(Gui)
	local A = Scroller(Gui)
	local Found = Parts(Draw(Gui), A, 199, Column(90))
	Is(Found.Mid[2] < Found.Bottom[1], "below the middle of a vertical bar")
	A:Destroy()
	A = Scroller(Gui, { Size = UDim2.fromOffset(200, 100), CanvasSize = UDim2.fromOffset(400, 0) })
	Found = Parts(Draw(Gui), A, 199, Row(90))
	Is(Found.Mid[2] < Found.Bottom[1], "right of the middle of a horizontal bar")
end, { draw = true })

Case("ScrollingFrame.MidImage", "Image which spans the area between TopImage and BottomImage... This image automatically scales to fill the space between the cap segments", function(Gui)
	local A = Scroller(Gui)
	local Long = Parts(Draw(Gui), A, 199, Column(90))
	Eq(Long.Mid[3], Long.Mid[2] - Long.Mid[1] + 1, "the middle is one run")
	Is(Long.Mid[1] - Long.Top[2] <= 2 and Long.Bottom[1] - Long.Mid[2] <= 2, "from the top image to the bottom one")
	A.CanvasSize = UDim2.fromOffset(0, 800)
	Frames(2)
	local Short = Parts(Draw(Gui), A, 199, Column(90))
	Is(Short.Mid[3] < Long.Mid[3], "a longer canvas makes the bar and its middle shorter")
	Near(Short.Top[3], Long.Top[3], "the top cap keeps its size", 1)
	Near(Short.Bottom[3], Long.Bottom[3], "the bottom cap keeps its size", 1)
end, { draw = true })

for _, Name in { "TopImage", "MidImage", "BottomImage" } do
	Case("ScrollingFrame." .. Name .. "Content", "The scroll bar image as Content: reads and writes to " .. Name, function(Gui)
		local A = Scroller(Gui)
		local Uri = File(20, 20, Solid(Yellow))
		A[Name .. "Content"] = Content.fromUri(Uri)
		Eq(A[Name], Uri, Name .. " after " .. Name .. "Content")
		Frames(2)
		local _, _, Count = Along(Draw(Gui), A, 0, 199, Column(90), Like(Yellow))
		Is(Count > 0, "the image is drawn on the bar")
	end, { draw = true })
end

Case("ScrollingFrame.ScrollBarImageColor3", "Determines how the scroll bar images (TopImage, MidImage, BottomImage) are colorized. When set to white, no colorization occurs... if the source images are completely white with transparency, you can set the color of the entire scroll bar at once", function(Gui)
	local A = Scroller(Gui)
	Parts(Draw(Gui), A, 199, Column(90))
	local Plain = File(20, 20, Solid(White))
	local Colour = Color3.fromRGB(250, 130, 20)
	A.TopImage, A.MidImage, A.BottomImage = Plain, Plain, Plain
	A.ScrollBarImageColor3 = Colour
	Frames(2)
	local Pixel = Draw(Gui)
	local First, Last, Count = Along(Pixel, A, 0, 199, Column(90), Like(Colour))
	Is(First and Count > 60, "the bar is drawn in the colour")
	local _, _, Any = Along(Pixel, A, First + 1, Last - 1, Column(90), Unlike(Colour))
	Eq(Any, 0, "all of it")
end, { draw = true })

Case("ScrollingFrame.ScrollBarImageTransparency", "Determines the opacity of the scroll bar images (TopImage, MidImage, BottomImage). A value of 0 is completely opaque and a value of 1 is completely transparent (invisible)", function(Gui)
	local A = Scroller(Gui)
	Parts(Draw(Gui, Yellow), A, 199, Column(90))
	A.ScrollBarImageTransparency = 1
	local _, _, Count = Along(Draw(Gui, Yellow), A, 0, 199, Column(90), Unlike(Yellow))
	Eq(Count, 0, "pixels of the bar at 1")
	A.ScrollBarImageTransparency = 0.5
	local _, _, Half = Along(Draw(Gui, Yellow), A, 0, 199, Column(90), Like({ 127.5, 255, 0 }, 4))
	Is(Half > 20, "the green middle at half over yellow")
end, { draw = true })

-- ViewportFrame: what is done to the rendered image (a stand-in for the picture r-object renders of its world)

local function Viewport(Gui, Props)
	local A = New("ViewportFrame", { Size = UDim2.fromOffset(40, 40), Position = UDim2.fromOffset(50, 50), BackgroundTransparency = 1 }, nil)
	for Name, Value in Props do
		A[Name] = Value
	end
	local Camera = Instance.new("Camera")
	Camera.Parent = A
	A.CurrentCamera = Camera
	A.Parent = Gui
	Frames()
	return A
end

Case("ViewportFrame.ImageColor3", "This property determines how the rendered viewport image will be colorized, allowing you to change the color without directly modifying the rendered object. The default colorization value is Color3.new(1, 1, 1) (white) at which no color modification occurs", function(Gui)
	local Grey = Color3.fromRGB(200, 100, 50)
	local Rendered = File(8, 8, Solid(Grey))
	local A = Viewport(Gui, {})
	Eq(A.ImageColor3, Color3.new(1, 1, 1), "the default")
	Drawn(Draw(Gui, nil, Rendered)(A, 20, 20), Grey, "white modifies no colour")
	A.ImageColor3 = Color3.new(0, 1, 0)
	Frames()
	Drawn(Draw(Gui, nil, Rendered)(A, 20, 20), Color3.fromRGB(0, 100, 0), "green leaves the green")
	A.ImageColor3 = Color3.new(0.5, 0.5, 0.5)
	Frames()
	Drawn(Draw(Gui, nil, Rendered)(A, 20, 20), Color3.fromRGB(100, 50, 25), "grey darkens it")
end, { draw = true })

Case("ViewportFrame.ImageTransparency", "This property determines the transparency of the rendered viewport image. A value of 0 (default) is completely opaque and a value of 1 is completely transparent (invisible)", function(Gui)
	local Rendered = File(8, 8, Solid(Red))
	local A = Viewport(Gui, {})
	Eq(A.ImageTransparency, 0, "the default")
	Drawn(Draw(Gui, White, Rendered)(A, 20, 20), Red, "0 is opaque")
	A.ImageTransparency = 1
	Frames()
	Drawn(Draw(Gui, White, Rendered)(A, 20, 20), White, "1 is invisible")
	A.ImageTransparency = 0.5
	Frames()
	Drawn(Draw(Gui, White, Rendered)(A, 20, 20), Red:Lerp(White, 0.5), "0.5 is between")
end, { draw = true })
