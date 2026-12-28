-- Strokes, gradients, shadows, 2D paths and text as they look, from Roblox's API reference
-- (create.roblox.com/docs/reference/engine/classes/<Class>, /enums/<Enum>) and its guide to appearance modifiers
-- (create.roblox.com/docs/ui/appearance-modifiers): each case builds an interface, draws it with r-interface's renderer and reads
-- the pixels the quoted sentence is about. Only what the sentence says is checked: where the reference leaves something open
-- (where in the element a scaled-down gradient sits, where a conical one starts), the case holds whichever way it goes.

local White, Black = Color3.new(1, 1, 1), Color3.new(0, 0, 0)
local Red, Green, Blue = Color3.new(1, 0, 0), Color3.new(0, 1, 0), Color3.new(0, 0, 1)

-- A white object at (200, 200) of 100 x 100 px with no border
local function Box(Gui, Props, Class)
	local Object = New(Class or "Frame", { Position = UDim2.fromOffset(200, 200), Size = UDim2.fromOffset(100, 100), BorderSizePixel = 0, BackgroundColor3 = White }, nil)
	for Name, Value in Props or {} do
		Object[Name] = Value
	end
	Object.Parent = Gui
	return Object
end

-- The pixels from `From` to `To` at `Place` that `Test` accepts: the first, the last and how many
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

-- The box of the pixels of an object's area (and `Around` px outside it) that `Test` accepts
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

-- How far along the red to blue sequence a colour is (0 to 1). The docs don't say how two colours mix; Studio mixes the squares of
-- their channels (data/studio/recordings/ui-draw/basic-draw.studio.png, Gradient0: from 255, 60, 60 to 60, 60, 255, its pixel at 0.535
-- of the way is 180, 60, 191), so it is read that way here.
local function Far(Got, What)
	local R, B = (Got[1] / 255) ^ 2, (Got[3] / 255) ^ 2
	Near(R + B, 1, string.format("%s (%d, %d, %d) is between red and blue", What or "the colour", Got[1], Got[2], Got[3]), 0.03)
	return B
end

-- Whether a gradient's pixel is (within 1% of the way to the next colour) `Colour`
local function Reads(Got, Colour, What)
	for Channel, Want in { Colour.R, Colour.G, Colour.B } do
		Near((Got[Channel] / 255) ^ 2, Want ^ 2, string.format("%s, channel %d of %d, %d, %d", What, Channel, Got[1], Got[2], Got[3]), 0.0151)
	end
end

-- UIStroke

-- A red stroke on `Parent`, 10 px thick on its outer border unless `Props` says otherwise
local function Stroke(Parent, Props)
	local Object = New("UIStroke", { Color = Red, Thickness = 10, BorderStrokePosition = Enum.BorderStrokePosition.Outer, LineJoinMode = Enum.LineJoinMode.Miter }, nil)
	for Name, Value in Props or {} do
		Object[Name] = Value
	end
	Object.Parent = Parent
	return Object
end

-- The first and last red pixel of the left side of a box's stroke, from the box's left edge
local function LeftSide(Gui, A, Colour)
	return Along(Draw(Gui), A, -60, A.AbsoluteSize.X // 2, Row(A.AbsoluteSize.Y // 2), Like(Colour or Red))
end

Case("UIStroke.Color", "Determines the UIStroke color", function(Gui)
	local Colour = Color3.fromRGB(0, 95, 225)
	local A = Box(Gui)
	Stroke(A, { Color = Colour })
	local Pixel = Draw(Gui)
	for _, Place in { { -5, 50 }, { 104, 50 }, { 50, -5 }, { 50, 104 } } do
		Drawn(Pixel(A, Place[1], Place[2]), Colour, string.format("the stroke at %d, %d", Place[1], Place[2]))
	end
	Drawn(Pixel(A, 50, 50), White, "the object")
end, { draw = true })

Case("UIStroke.Color", "You can also insert a UIGradient instance as a child to create gradient strokes", function(Gui)
	local A = Box(Gui)
	New("UIGradient", { Color = ColorSequence.new(Red, Blue) }, Stroke(A, { Color = White }))
	local Pixel = Draw(Gui)
	Is(Far(Pixel(A, -5, 50), "the left side") < 0.1, "the left side is red")
	Is(Far(Pixel(A, 104, 50), "the right side") > 0.9, "the right side is blue")
	Near(Far(Pixel(A, 49, -5), "the top side"), 0.5, "the top side's middle", 0.03)
	Drawn(Pixel(A, 50, 50), White, "the fill keeps its own colour")
end, { draw = true })

Case("UIStroke.Enabled", "This property determines whether the UIStroke is visible. When set to false, the stroke will not be rendered", function(Gui)
	local A = Box(Gui)
	local S = Stroke(A)
	Drawn(Draw(Gui)(A, -5, 50), Red, "enabled")
	S.Enabled = false
	Eq(Ink(Draw(Gui), A, Like(Red), 15).Count, 0, "pixels of it once disabled")
end, { draw = true })

Case("UIStroke.Thickness", "This property determines the stroke's thickness, measured in pixels (default) or scaled relative to the parent, depending on StrokeSizingMode", function(Gui)
	local A = Box(Gui)
	local S = Stroke(A)
	for _, Thick in { 1, 4, 12, 30 } do
		S.Thickness = Thick
		local _, _, Count = LeftSide(Gui, A)
		Eq(Count, Thick, "the width of a side at " .. Thick)
	end
	S.StrokeSizingMode = Enum.StrokeSizingMode.ScaledSize
	S.Thickness = 0.2
	local _, _, Count = LeftSide(Gui, A)
	Eq(Count, 20, "the width of a side at a fifth of the parent")
end, { draw = true, covers = { "UIStroke.StrokeSizingMode" } })

Case("Enum.StrokeSizingMode.FixedSize", "Thickness is measured in pixels", function(Gui)
	for _, Size in { Vector2.new(100, 60), Vector2.new(200, 120) } do
		local A = Box(Gui, { Size = UDim2.fromOffset(Size.X, Size.Y) })
		Stroke(A, { Thickness = 6, StrokeSizingMode = Enum.StrokeSizingMode.FixedSize })
		local _, _, Count = LeftSide(Gui, A)
		Eq(Count, 6, "the width of a side on " .. tostring(Size))
		A:Destroy()
	end
end, { draw = true, covers = { "UIStroke.StrokeSizingMode" } })

Case("Enum.StrokeSizingMode.ScaledSize", "Thickness is relative to minimum parent width or height", function(Gui)
	for _, Size in { Vector2.new(100, 60), Vector2.new(60, 100), Vector2.new(200, 120) } do
		local A = Box(Gui, { Size = UDim2.fromOffset(Size.X, Size.Y) })
		Stroke(A, { Thickness = 0.1, StrokeSizingMode = Enum.StrokeSizingMode.ScaledSize })
		local _, _, Count = LeftSide(Gui, A)
		Eq(Count, math.min(Size.X, Size.Y) / 10, "the width of a side on " .. tostring(Size))
		A:Destroy()
	end
end, { draw = true, covers = { "UIStroke.StrokeSizingMode" } })

Case("Enum.StrokeSizingMode.ScaledSize", "If stroke is on text, thickness is relative to font size", function(Gui)
	-- (the stroke around text at 0.1 of a 60 px font is the one 6 px thick)
	local Boxes = {}
	for Mode, Thick in { ScaledSize = 0.1, FixedSize = 6 } do
		local A = Box(Gui, { Size = UDim2.fromOffset(200, 120), BackgroundTransparency = 1, Text = "HI", TextSize = 60, TextColor3 = White }, "TextLabel")
		Stroke(A, { Thickness = Thick, StrokeSizingMode = Enum.StrokeSizingMode[Mode] })
		Boxes[Mode] = Ink(Draw(Gui), A, Unlike(Black, 60))
		A:Destroy()
	end
	local Scaled, Fixed = Boxes.ScaledSize, Boxes.FixedSize
	Is(Fixed.Count > 0, "the fixed stroke is drawn")
	for _, Side in { "Left", "Top", "Right", "Bottom" } do
		Near(Scaled[Side], Fixed[Side], "the outline's " .. Side, 1)
	end
end, { draw = true, font = true, covers = { "UIStroke.StrokeSizingMode" } })

Case("Enum.BorderStrokePosition.Outer", "The stroke renders on the outer border of the parent UI element", function(Gui)
	local A = Box(Gui)
	Stroke(A, { BorderStrokePosition = Enum.BorderStrokePosition.Outer })
	local First, Last, Count = LeftSide(Gui, A)
	Eq(First, -10, "its outer edge")
	Eq(Last, -1, "its inner edge")
	Eq(Count, 10, "its width")
end, { draw = true, covers = { "UIStroke.BorderStrokePosition" } })

Case("Enum.BorderStrokePosition.Center", "The stroke renders on the center border of the parent UI element", function(Gui)
	local A = Box(Gui)
	Stroke(A, { BorderStrokePosition = Enum.BorderStrokePosition.Center })
	local First, Last, Count = LeftSide(Gui, A)
	Eq(First, -5, "its outer edge")
	Eq(Last, 4, "its inner edge")
	Eq(Count, 10, "its width")
end, { draw = true, covers = { "UIStroke.BorderStrokePosition" } })

Case("Enum.BorderStrokePosition.Inner", "The stroke renders on the inner border of the parent UI element", function(Gui)
	local A = Box(Gui)
	Stroke(A, { BorderStrokePosition = Enum.BorderStrokePosition.Inner })
	local First, Last, Count = LeftSide(Gui, A)
	Eq(First, 0, "its outer edge")
	Eq(Last, 9, "its inner edge")
	Eq(Count, 10, "its width")
end, { draw = true, covers = { "UIStroke.BorderStrokePosition" } })

Case("UIStroke.BorderOffset", "This property specifies an additional offset (UDim) to the stroke's position, relative to the parent's minimum height or width", function(Gui)
	local A = Box(Gui, { Size = UDim2.fromOffset(200, 100) })
	local S = Stroke(A, { Thickness = 4 })
	for _, Each in { { UDim.new(0, 0), 0 }, { UDim.new(0, 16), 16 }, { UDim.new(0.15, 0), 15 }, { UDim.new(0, -16), -16 }, { UDim.new(0.1, -4), 6 } } do
		S.BorderOffset = Each[1]
		local First, Last, Count = LeftSide(Gui, A)
		Eq(First, -4 - Each[2], "the outer edge at " .. tostring(Each[1]))
		Eq(Last, -1 - Each[2], "the inner edge at " .. tostring(Each[1]))
		Eq(Count, 4, "the width at " .. tostring(Each[1]))
	end
end, { draw = true })

-- The pixels of a 20 px stroke outside a box's top-left corner: on its diagonal 12 and 18 px out, and 8 px out
local function Join(Gui, Mode)
	local A = Box(Gui)
	Stroke(A, { Thickness = 20, LineJoinMode = Mode })
	local Pixel = Draw(Gui)
	return Pixel(A, -19, -19), Pixel(A, -13, -13), Pixel(A, -8, -8)
end

Case("Enum.LineJoinMode.Miter", "The corners are mitered", function(Gui)
	local Tip, Arc, In = Join(Gui, Enum.LineJoinMode.Miter)
	Drawn(Tip, Red, "the corner's tip")
	Drawn(Arc, Red, "inside it")
	Drawn(In, Red, "by the box")
end, { draw = true, covers = { "UIStroke.LineJoinMode" } })

Case("Enum.LineJoinMode.Round", "The corners are rounded", function(Gui)
	-- (a 20 px arc about the box's corner reaches 14 px out along the diagonal; a cut from side to side 10 px)
	local Tip, Arc, In = Join(Gui, Enum.LineJoinMode.Round)
	Drawn(Tip, Black, "the corner's tip")
	Drawn(Arc, Red, "inside the arc, past a straight cut")
	Drawn(In, Red, "by the box")
end, { draw = true, covers = { "UIStroke.LineJoinMode" } })

Case("Enum.LineJoinMode.Bevel", "The corners are beveled", function(Gui)
	local Tip, Arc, In = Join(Gui, Enum.LineJoinMode.Bevel)
	Drawn(Tip, Black, "the corner's tip")
	Drawn(Arc, Black, "past the straight cut")
	Drawn(In, Red, "by the box")
end, { draw = true, covers = { "UIStroke.LineJoinMode" } })

Case("UIStroke.Transparency", "This property sets the stroke opacity independently of the parent object's BackgroundTransparency or TextTransparency. This allows you to render text and borders that are \"hollow\" (consisting of only an outline)", function(Gui)
	local A = Box(Gui, { BackgroundTransparency = 1 })
	local S = Stroke(A, { Transparency = 0 })
	local Pixel = Draw(Gui, Blue)
	Drawn(Pixel(A, -5, 50), Red, "an opaque stroke on a see-through object")
	Drawn(Pixel(A, 50, 50), Blue, "the see-through object")
	A.BackgroundTransparency = 0
	S.Transparency = 1
	Pixel = Draw(Gui, Blue)
	Drawn(Pixel(A, -5, 50), Blue, "a see-through stroke")
	Drawn(Pixel(A, 50, 50), White, "the opaque object")
	S.Transparency = 0.5
	local Half = Draw(Gui, Blue)(A, -5, 50)
	Is(Half[1] > 100 and Half[1] < 155 and Half[3] > 100 and Half[3] < 155, "in between at 0.5")
end, { draw = true })

Case("UIStroke.Transparency", "This property sets the stroke opacity independently of the parent object's TextTransparency: text that consists of only an outline", function(Gui)
	local A = Box(Gui, { Size = UDim2.fromOffset(200, 120), BackgroundTransparency = 1, Text = "HI", TextSize = 100, TextColor3 = Green, TextTransparency = 1 }, "TextLabel")
	Stroke(A, { Thickness = 3, Transparency = 0 })
	local Pixel = Draw(Gui)
	Is(Ink(Pixel, A, Like(Red)).Count > 100, "the outline is drawn")
	Eq(Ink(Pixel, A, Like(Green)).Count, 0, "pixels of the text")
end, { draw = true, font = true })

Case("UIStroke.ZIndex", "This property determines the order in which the stroke renders relative to sibling UIStroke instances. Those with a lower ZIndex render under (behind) those with a higher ZIndex", function(Gui)
	local A = Box(Gui)
	local Thick = Stroke(A, { Thickness = 20, ZIndex = 1 })
	Stroke(A, { Thickness = 8, Color = Blue, ZIndex = 2 })
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, -4, 50), Blue, "where both are, the higher one")
	Drawn(Pixel(A, -15, 50), Red, "where only the thick one is")
	Thick.ZIndex = 3
	Drawn(Draw(Gui)(A, -4, 50), Red, "where both are, once the thick one is higher")
end, { draw = true })

-- A see-through label with a red stroke of that mode: how many red pixels are around its text and around its bounds
local function Outlined(Gui, Class, Mode)
	local A = Box(Gui, { Size = UDim2.fromOffset(200, 120), BackgroundTransparency = 1, Text = "HI", TextSize = 60, TextColor3 = White }, Class)
	Stroke(A, { Thickness = 4, ApplyStrokeMode = Mode })
	local Pixel = Draw(Gui)
	local Text = Ink(Pixel, A, Like(White))
	Is(Text.Count > 0, "the text is drawn")
	-- (the pixels just left of the text, on its middle row, and the label's own left side)
	local _, _, Near_ = Along(Pixel, A, Text.Left - 4, Text.Left - 1, Row((Text.Top + Text.Bottom) // 2), Like(Red, 40))
	local _, _, Edge = Along(Pixel, A, -4, -1, Row(60), Like(Red, 40))
	A:Destroy()
	return Near_, Edge
end

Case("Enum.ApplyStrokeMode.Contextual", "The stroke is applied to the parent UI element's text", function(Gui)
	for _, Class in { "TextLabel", "TextButton", "TextBox" } do
		local Text, Edge = Outlined(Gui, Class, Enum.ApplyStrokeMode.Contextual)
		Is(Text >= 2, "the stroke is at " .. Class .. "'s text")
		Eq(Edge, 0, "its pixels at the bounds of " .. Class)
	end
end, { draw = true, font = true, covers = { "UIStroke.ApplyStrokeMode" } })

Case("Enum.ApplyStrokeMode.Border", "The stroke is applied to the parent UI element's border", function(Gui)
	for _, Class in { "TextLabel", "TextButton", "TextBox" } do
		local Text, Edge = Outlined(Gui, Class, Enum.ApplyStrokeMode.Border)
		Eq(Text, 0, "its pixels at the text of " .. Class)
		Eq(Edge, 4, "its pixels at the bounds of " .. Class)
	end
end, { draw = true, font = true, covers = { "UIStroke.ApplyStrokeMode" } })

Case("UIStroke.ApplyStrokeMode", "You can even control the text outline and border independently by parenting two UIStroke instances to a text object, one set to Contextual and the other to Border", function(Gui)
	local A = Box(Gui, { Size = UDim2.fromOffset(200, 120), BackgroundTransparency = 1, Text = "HI", TextSize = 60, TextColor3 = White }, "TextLabel")
	Stroke(A, { Thickness = 4, ApplyStrokeMode = Enum.ApplyStrokeMode.Contextual })
	Stroke(A, { Thickness = 6, Color = Blue, ApplyStrokeMode = Enum.ApplyStrokeMode.Border })
	local Pixel = Draw(Gui)
	Is(Ink(Pixel, A, Like(Red)).Count > 50, "the text's outline")
	Drawn(Pixel(A, -3, 60), Blue, "the border")
end, { draw = true, font = true })

-- UIGradient

-- A 200 x 40 white frame with a gradient from red to blue unless `Props` says otherwise
local function Gradient(Gui, Props, Size)
	local A = Box(Gui, { Size = UDim2.fromOffset(Size and Size.X or 200, Size and Size.Y or 40) })
	local G = New("UIGradient", { Color = ColorSequence.new(Red, Blue) }, nil)
	for Name, Value in Props or {} do
		G[Name] = Value
	end
	G.Parent = A
	return A, G
end

-- How much of the blue behind a red pixel shows (0 to 1)
local function Through(Got, What)
	Near(Got[1] + Got[3], 255, (What or "the colour") .. " is between red and blue", 6)
	return Got[3] / 255
end

Case("UIGradient.Color", "This property describes the color to blend with the parent GuiObject along the provided ColorSequence", function(Gui)
	local A, G = Gradient(Gui)
	local Pixel = Draw(Gui)
	for X = 0, 199 do
		Near(Far(Pixel(A, X, 20), "column " .. X), (X + 0.5) / 200, "how far along column " .. X .. " is", 0.015)
	end
	G.Color = ColorSequence.new({ ColorSequenceKeypoint.new(0, Red), ColorSequenceKeypoint.new(0.5, Green), ColorSequenceKeypoint.new(1, Blue) })
	Pixel = Draw(Gui)
	Reads(Pixel(A, 0, 20), Red, "the first keypoint")
	Reads(Pixel(A, 100, 20), Green, "the middle keypoint")
	Reads(Pixel(A, 199, 20), Blue, "the last keypoint")
end, { draw = true })

Case("UIGradient.Enabled", "Whether the gradient is enabled or not", function(Gui)
	local A, G = Gradient(Gui)
	Reads(Draw(Gui)(A, 0, 20), Red, "enabled")
	G.Enabled = false
	Drawn(Draw(Gui)(A, 0, 20), White, "disabled")
end, { draw = true })

Case("UIGradient.Rotation", "This property determines the clockwise rotation in degrees of the UIGradient starting from left to right", function(Gui)
	for Turn, Ends in { [0] = { { 0, 50 }, { 99, 50 } }, [90] = { { 50, 0 }, { 50, 99 } }, [180] = { { 99, 50 }, { 0, 50 } }, [-90] = { { 50, 99 }, { 50, 0 } }, [270] = { { 50, 99 }, { 50, 0 } } } do
		local A = Gradient(Gui, { Rotation = Turn }, Vector2.new(100, 100))
		local Pixel = Draw(Gui)
		Reads(Pixel(A, Ends[1][1], Ends[1][2]), Red, "the start at " .. Turn)
		Reads(Pixel(A, Ends[2][1], Ends[2][2]), Blue, "the end at " .. Turn)
		A:Destroy()
	end
end, { draw = true })

Case("UIGradient.Rotation", "The beginning and end control points snap to the edges of the parent GuiObject, but maintain the provided rotation", function(Gui)
	-- (at 45 degrees on a square they are its corners, and a line across them is one colour)
	local A = Gradient(Gui, { Rotation = 45 }, Vector2.new(100, 100))
	local Pixel = Draw(Gui)
	Reads(Pixel(A, 0, 0), Red, "the top-left corner")
	Reads(Pixel(A, 99, 99), Blue, "the bottom-right corner")
	for At = 0, 99, 9 do
		Near(Far(Pixel(A, At, 99 - At)), 0.5, "the other diagonal at " .. At, 0.02)
	end
end, { draw = true })

Case("UIGradient.Offset", "It is a scalar translation, meaning that the actual pixel offset is determined by the AbsoluteSize of the parent GuiObject. For example, a value of (1, 0) shifts the gradient horizontally to the right by a distance equal to the parent object's size", function(Gui)
	local A, G = Gradient(Gui, { Offset = Vector2.new(0.25, 0) })
	local Pixel = Draw(Gui)
	for X = 50, 199, 10 do
		Near(Far(Pixel(A, X, 20)), (X - 50 + 0.5) / 200, "column " .. X .. " at a quarter", 0.015)
	end
	G.Offset = Vector2.new(-0.5, 0)
	Pixel = Draw(Gui)
	for X = 0, 99, 10 do
		Near(Far(Pixel(A, X, 20)), (X + 100 + 0.5) / 200, "column " .. X .. " at minus a half", 0.015)
	end
	G.Offset = Vector2.new(1, 0)
	Pixel = Draw(Gui)
	Reads(Pixel(A, 0, 20), Red, "the left edge at 1")
	Reads(Pixel(A, 199, 20), Red, "the right edge at 1")
end, { draw = true })

Case("UIGradient.Transparency", "This property describes how opaque the parent UI element will be along the provided NumberSequence", function(Gui)
	local A = Gradient(Gui, { Color = ColorSequence.new(Red), Transparency = NumberSequence.new(0, 1) })
	local Pixel = Draw(Gui, Blue)
	for X = 0, 199, 5 do
		Near(Through(Pixel(A, X, 20)), (X + 0.5) / 200, "how much of the blue behind shows at column " .. X, 0.015)
	end
end, { draw = true })

Case("UIGradient.Transparency", "Note that the envelope values of the NumberSequenceKeypoints are ignored", function(Gui)
	local A = Gradient(Gui, { Color = ColorSequence.new(Red), Transparency = NumberSequence.new({ NumberSequenceKeypoint.new(0, 0.5, 0.5), NumberSequenceKeypoint.new(1, 0.5, 0.5) }) })
	for _ = 1, 3 do
		local Pixel = Draw(Gui, Blue)
		for X = 0, 199, 20 do
			Near(Through(Pixel(A, X, 20)), 0.5, "column " .. X, 0.015)
		end
	end
end, { draw = true })

-- The places of a red to blue gradient's 200 columns (0 to 1 each), at half its length
local function Halved(Gui, Mode)
	local A = Gradient(Gui, { Scale = 0.5, TileMode = Mode })
	local Pixel, Out = Draw(Gui), {}
	for X = 0, 199 do
		Out[X] = Far(Pixel(A, X, 20), "column " .. X)
	end
	A:Destroy()
	return Out
end

Case("Enum.GradientTileMode.Clamp", "Default mode where the color/transparency values at the start and end of the sequence extend infinitely, so the start values fill any area before the gradient and the end values fill any area after it", function(Gui)
	Eq(Instance.new("UIGradient").TileMode, Enum.GradientTileMode.Clamp, "the default")
	local Places = Halved(Gui, Enum.GradientTileMode.Clamp)
	local Start, End, Between = 0, 0, 0
	for X = 0, 199 do
		if X > 0 then
			Is(Places[X] >= Places[X - 1] - 0.005, "it never goes back, at column " .. X)
		end
		if Places[X] < 0.005 then
			Start += 1
		elseif Places[X] > 0.995 then
			End += 1
		else
			Between += 1
		end
	end
	Near(Between, 100, "columns in the sequence", 2)
	Near(Start + End, 100, "columns at its first or last colour", 2)
end, { draw = true, covers = { "UIGradient.TileMode", "UIGradient.Scale" } })

Case("Enum.GradientTileMode.Repeat", "The gradient repeats by wrapping the color/transparency sequence tiles seamlessly from end back to start. This can produce a visible seam if the first and last color/transparency values in the sequence differ", function(Gui)
	local Places = Halved(Gui, Enum.GradientTileMode.Repeat)
	local Seams = 0
	for X = 1, 199 do
		local Step = Places[X] - Places[X - 1]
		if Step < -0.4 then
			Seams += 1
		end
	end
	Is(Seams >= 1, "a seam from blue back to red")
	for X = 0, 99 do
		local By = math.abs(Places[X + 100] - Places[X])
		Is(By < 0.03 or By > 0.9, string.format("column %d is as column %d: %.3f and %.3f", X + 100, X, Places[X + 100], Places[X]))
	end
end, { draw = true, covers = { "UIGradient.TileMode" } })

Case("Enum.GradientTileMode.Mirror", "The gradient reflects at each boundary so the color/transparency sequence ping-pongs. This produces a smooth repetition with no seam, since the direction reverses at each tile edge", function(Gui)
	local Places = Halved(Gui, Enum.GradientTileMode.Mirror)
	local Up, Back = 0, 0
	for X = 1, 199 do
		local Step = Places[X] - Places[X - 1]
		Is(math.abs(Step) < 0.04, "no seam at column " .. X)
		if Step > 0.002 then
			Up += 1
		elseif Step < -0.002 then
			Back += 1
		end
	end
	Is(Up > 60 and Back > 60, string.format("it goes forward (%d columns) and back (%d)", Up, Back))
	for X = 0, 99 do
		Near(Places[X] + Places[X + 100], 1, "a tile on, column " .. X .. " is reversed", 0.03)
	end
end, { draw = true, covers = { "UIGradient.TileMode" } })

Case("UIGradient.TileMode", "This property determines what happens when the gradient Scale is less than 1 or when Offset shifts the gradient so that it does not fully cover the element", function(Gui)
	-- (moved right by half the width, the gradient leaves the left half)
	for Name, Want in { Clamp = 0, Repeat = 0.75, Mirror = 0.25 } do
		local A = Gradient(Gui, { Offset = Vector2.new(0.5, 0), TileMode = Enum.GradientTileMode[Name] })
		Near(Far(Draw(Gui)(A, 50, 20)), Want, Name .. " a quarter of a width before the gradient", 0.02)
		A:Destroy()
	end
end, { draw = true, covers = { "UIGradient.Offset" } })

Case("UIGradient.Scale", "Values greater than 1 stretch the gradient beyond the element bounds so that only a portion of the sequence is visible", function(Gui)
	local A = Gradient(Gui, { Scale = 2 })
	local Pixel = Draw(Gui)
	Near(Far(Pixel(A, 199, 20)) - Far(Pixel(A, 0, 20)), 0.5, "the part of the sequence that shows at 2", 0.02)
end, { draw = true })

Case("UIGradient.Scale", "A value of 1 (default) means the full sequence spans the element exactly once", function(Gui)
	local A = Gradient(Gui, { Scale = 1 })
	local Pixel = Draw(Gui)
	Reads(Pixel(A, 0, 20), Red, "the left edge")
	Reads(Pixel(A, 199, 20), Blue, "the right edge")
end, { draw = true })

Case("Enum.GradientType.Linear", "The color/transparency sequence transitions in a straight line across the element. The direction is controlled by Rotation and the position by Offset", function(Gui)
	local A = Gradient(Gui, { Type = Enum.GradientType.Linear }, Vector2.new(200, 100))
	local Pixel = Draw(Gui)
	for X = 0, 199, 20 do
		Drawn(Pixel(A, X, 5), Pixel(A, X, 95), "a column is one colour, at " .. X)
		Near(Far(Pixel(A, X, 50)), (X + 0.5) / 200, "column " .. X, 0.015)
	end
end, { draw = true, covers = { "UIGradient.Type" } })

Case("Enum.GradientType.Radial", "The color/transparency sequence radiates outward from the element's center... The radius is defined by the average of the element's width and height divided by two, effectively (width+height)/4. Rotation has no effect on a radial gradient", function(Gui)
	-- (200 x 100: a radius of 75 px)
	local A, G = Gradient(Gui, { Type = Enum.GradientType.Radial }, Vector2.new(200, 100))
	for _, Turn in { 0, 60 } do
		G.Rotation = Turn
		local Pixel = Draw(Gui)
		for _, Place in { { 100, 50 }, { 130, 50 }, { 70, 50 }, { 100, 80 }, { 100, 20 }, { 121, 71 }, { 160, 50 }, { 40, 50 }, { 180, 50 }, { 10, 10 } } do
			local Distance = (Vector2.new(Place[1] + 0.5, Place[2] + 0.5) - Vector2.new(100, 50)).Magnitude
			Near(Far(Pixel(A, Place[1], Place[2])), math.min(Distance / 75, 1), string.format("%.0f px from the centre at rotation %d", Distance, Turn), 0.02)
		end
	end
end, { draw = true, covers = { "UIGradient.Type" } })

Case("Enum.GradientType.Elliptical", "The color/transparency sequence radiates outward from the element's center in an ellipse... The ellipse's horizontal and vertical radii are half the element's width and height, respectively, so the ellipse fits the element's bounds", function(Gui)
	local A = Gradient(Gui, { Type = Enum.GradientType.Elliptical }, Vector2.new(200, 100))
	local Pixel = Draw(Gui)
	for _, Place in { { 100, 50 }, { 150, 50 }, { 100, 75 }, { 199, 50 }, { 100, 99 }, { 60, 30 }, { 3, 3 } } do
		local Distance = Vector2.new((Place[1] + 0.5 - 100) / 100, (Place[2] + 0.5 - 50) / 50).Magnitude
		Near(Far(Pixel(A, Place[1], Place[2])), math.min(Distance, 1), string.format("at %d, %d", Place[1], Place[2]), 0.02)
	end
end, { draw = true, covers = { "UIGradient.Type" } })

Case("Enum.GradientType.Conical", "The color/transparency sequence sweeps clockwise around the center of the element... Rotation controls the starting angle of the sweep", function(Gui)
	local A, G = Gradient(Gui, { Type = Enum.GradientType.Conical }, Vector2.new(200, 200))
	-- (how far along the sequence the pixel 60 px from the centre is, `Angle` degrees clockwise from the right)
	local function Around(Pixel, Angle)
		return Far(Pixel(A, 100 + 60 * math.cos(math.rad(Angle)), 100 + 60 * math.sin(math.rad(Angle))))
	end
	local Pixel = Draw(Gui)
	local Before = {}
	for Angle = 5, 355, 10 do
		Before[Angle] = Around(Pixel, Angle)
	end
	for Angle = 5, 345, 10 do
		Near((Before[Angle + 10] - Before[Angle]) % 1, 10 / 360, "10 degrees clockwise of " .. Angle, 0.02)
	end
	G.Rotation = 90
	Pixel = Draw(Gui)
	for Angle = 95, 355, 20 do
		Near(Around(Pixel, Angle), Before[Angle - 90], "turned by 90, at " .. Angle, 0.02)
	end
end, { draw = true, covers = { "UIGradient.Type" } })

-- UIShadow

-- A hard red shadow right behind `Parent` unless `Props` says otherwise
local function Shadow(Parent, Props)
	local Object = New("UIShadow", { Color = Red, BlurRadius = UDim.new(0, 0), Offset = UDim2.new(), Spread = UDim2.new(), Transparency = 0 }, nil)
	for Name, Value in Props or {} do
		Object[Name] = Value
	end
	Object.Parent = Parent
	return Object
end

Case("UIShadow.Offset", "This property moves the shadow relative to the parent's position. The X scale factor is relative to the parent's width, and the Y scale factor is relative to the parent's height", function(Gui)
	local A = Box(Gui, { Size = UDim2.fromOffset(200, 100) })
	local S = Shadow(A)
	for _, Each in { { UDim2.fromOffset(30, 20), 30, 20 }, { UDim2.fromScale(0.2, 0.3), 40, 30 }, { UDim2.new(0.1, 5, 0.1, -2), 25, 8 } } do
		S.Offset = Each[1]
		local Pixel = Draw(Gui)
		Drawn(Pixel(A, 100, 50), White, "the parent, over its shadow")
		local _, Right = Along(Pixel, A, 150, 260, Row(60), Like(Red))
		local _, Bottom = Along(Pixel, A, 50, 160, Column(100), Like(Red))
		Eq(Right, 199 + Each[2], "the shadow's right edge at " .. tostring(Each[1]))
		Eq(Bottom, 99 + Each[3], "its bottom edge")
		Drawn(Pixel(A, 5, 99 + Each[3]), Black, "left of it")
	end
end, { draw = true })

Case("UIShadow.Color", "This property determines the shadow's color", function(Gui)
	local Colour = Color3.fromRGB(90, 30, 200)
	local A = Box(Gui)
	Shadow(A, { Color = Colour, Offset = UDim2.fromOffset(30, 30) })
	Drawn(Draw(Gui)(A, 115, 115), Colour, "the shadow")
end, { draw = true })

Case("UIShadow.Enabled", "This property determines whether the UIShadow is visible", function(Gui)
	local A = Box(Gui)
	local S = Shadow(A, { Offset = UDim2.fromOffset(30, 30) })
	Drawn(Draw(Gui)(A, 115, 115), Red, "enabled")
	S.Enabled = false
	Eq(Ink(Draw(Gui), A, Like(Black), 40).Count, 180 * 180 - 100 * 100, "pixels of background once disabled")
end, { draw = true })

Case("UIShadow.Transparency", "This property sets the shadow's transparency, with 0 being fully opaque and 1 being fully transparent", function(Gui)
	local A = Box(Gui)
	local S = Shadow(A, { Offset = UDim2.fromOffset(30, 30) })
	Drawn(Draw(Gui, Blue)(A, 115, 115), Red, "at 0")
	S.Transparency = 1
	Drawn(Draw(Gui, Blue)(A, 115, 115), Blue, "at 1")
	S.Transparency = 0.5
	local Half = Draw(Gui, Blue)(A, 115, 115)
	Is(Half[1] > 100 and Half[1] < 155 and Half[3] > 100 and Half[3] < 155, "in between at 0.5")
end, { draw = true })

Case("UIShadow.BlurRadius", "This property determines the shadow's blurriness. A larger value makes the shadow's edges appear softer... This property must also be non-negative; a negative value will be treated as 0", function(Gui)
	local A = Box(Gui)
	local S = Shadow(A, { Offset = UDim2.fromOffset(60, 60) })
	-- (how many pixels across the shadow's right edge are between red and the background)
	local function Soft(Radius)
		S.BlurRadius = Radius
		local _, _, Count = Along(Draw(Gui), A, 105, 250, Row(130), function(Got)
			return Got[1] > 8 and Got[1] < 247
		end)
		return Count
	end
	local None, Little, Much = Soft(UDim.new(0, 0)), Soft(UDim.new(0, 8)), Soft(UDim.new(0, 30))
	Is(None <= 1, "a hard edge at 0: " .. None .. " px")
	Is(Little > None and Much > Little, string.format("softer with a larger radius: %d, %d and %d px", None, Little, Much))
	Eq(Soft(UDim.new(0, -10)), None, "a negative radius")
end, { draw = true })

Case("UIShadow.BlurRadius", "Note that the scale factor of this UDim property is relative to the parent's width or height, whichever is shorter", function(Gui)
	for _, Size in { Vector2.new(200, 100), Vector2.new(100, 200) } do
		local A = Box(Gui, { Size = UDim2.fromOffset(Size.X, Size.Y) })
		local S = Shadow(A, { Offset = UDim2.fromOffset(40, 40), BlurRadius = UDim.new(0.2, 0) })
		local Scaled = Draw(Gui)
		S.BlurRadius = UDim.new(0, 20)
		local Fixed = Draw(Gui)
		for X = 0, 90, 3 do
			Drawn(Scaled(A, Size.X + X, Size.Y + 10), Fixed(A, Size.X + X, Size.Y + 10), "0.2 as 20 px on " .. tostring(Size) .. " at " .. X)
		end
		A:Destroy()
	end
end, { draw = true })

Case("UIShadow.Spread", "This property expands or shrinks the shadow relative to the parent's size. The X scale factor is relative to the parent's width, and the Y scale factor is relative to the parent's height", function(Gui)
	local A = Box(Gui, { Size = UDim2.fromOffset(200, 100), BackgroundTransparency = 1 })
	local S = Shadow(A)
	local function Size(Spread)
		S.Spread = Spread
		local Pixel = Draw(Gui)
		local _, _, Wide = Along(Pixel, A, -80, 280, Row(50), Like(Red))
		local _, _, Tall = Along(Pixel, A, -80, 180, Column(100), Like(Red))
		return Wide, Tall
	end
	local Wide, Tall = Size(UDim2.new())
	Eq(Wide, 200, "the width with no spread")
	Eq(Tall, 100, "the height with no spread")
	Wide, Tall = Size(UDim2.fromOffset(20, 10))
	Is(Wide > 200 and Tall > 100 and Wide - 200 == 2 * (Tall - 100), string.format("expanded by (20, 10), to %d x %d", Wide, Tall))
	local ScaledWide, ScaledTall = Size(UDim2.fromScale(0.1, 0.1))
	Eq(ScaledWide, Wide, "0.1 of the width is 20 px")
	Eq(ScaledTall, Tall, "0.1 of the height is 10 px")
	Wide, Tall = Size(UDim2.fromOffset(-20, -10))
	Is(Wide < 200 and Tall < 100, string.format("shrunk by (-20, -10), to %d x %d", Wide, Tall))
end, { draw = true })

Case("UIShadow.Inset", "When true, the shadow appears on top of and inside the parent. When false, the shadow appears behind the parent", function(Gui)
	local A = Box(Gui)
	local S = Shadow(A, { Inset = true, Offset = UDim2.fromOffset(20, 0) })
	local Pixel = Draw(Gui)
	Is(Ink(Pixel, A, Like(Red)).Count > 500, "an inset shadow is drawn over the parent")
	Eq(Ink(Pixel, A, Like(Red), 30).Count, Ink(Pixel, A, Like(Red)).Count, "its pixels with those outside the parent")
	S.Inset = false
	Pixel = Draw(Gui)
	Eq(Ink(Pixel, A, Like(Red)).Count, 0, "pixels of a shadow behind the parent over it")
	Drawn(Pixel(A, 110, 50), Red, "the shadow behind the parent, beside it")
end, { draw = true })

Case("UIShadow.ShowBehindParent", "When true, the entire shadow is rendered. When false, the parent's shape masks the portion of the shadow directly behind it", function(Gui)
	local A = Box(Gui, { BackgroundTransparency = 1 })
	local S = Shadow(A, { ShowBehindParent = true, Offset = UDim2.fromOffset(30, 0) })
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 70, 50), Red, "behind the parent when true")
	Drawn(Pixel(A, 115, 50), Red, "beside it when true")
	S.ShowBehindParent = false
	Pixel = Draw(Gui)
	Drawn(Pixel(A, 70, 50), Black, "behind the parent when false")
	Drawn(Pixel(A, 115, 50), Red, "beside it when false")
end, { draw = true })

Case("UIShadow.ZIndex", "If a UI instance has multiple shadows, they are rendered in order of increasing ZIndex", function(Gui)
	local A = Box(Gui)
	local One = Shadow(A, { Offset = UDim2.fromOffset(30, 30), ZIndex = -1 })
	Shadow(A, { Color = Blue, Offset = UDim2.fromOffset(30, 30), ZIndex = -2 })
	Drawn(Draw(Gui)(A, 115, 115), Red, "-1 over -2")
	One.ZIndex = -3
	Drawn(Draw(Gui)(A, 115, 115), Blue, "-2 over -3")
end, { draw = true })

Case("Enum.ApplyShadowMode.Shape", "The shadow is applied to the parent element's frame", function(Gui)
	local A = Box(Gui, { Text = "", BackgroundTransparency = 1 }, "TextLabel")
	Shadow(A, { Mode = Enum.ApplyShadowMode.Shape })
	Eq(Ink(Draw(Gui), A, Like(Red), 10).Count, 100 * 100, "the frame's pixels")
end, { draw = true, covers = { "UIShadow.Mode" } })

Case("Enum.ApplyShadowMode.Text", "The shadow is applied to the parent element's text; no-op if the parent is not a text element", function(Gui)
	for _, Class in { "TextLabel", "TextButton", "TextBox" } do
		local A = Box(Gui, { Size = UDim2.fromOffset(200, 120), BackgroundTransparency = 1, Text = "HI", TextSize = 60, TextColor3 = White }, Class)
		Shadow(A, { Mode = Enum.ApplyShadowMode.Text, Offset = UDim2.fromOffset(30, 30) })
		local Pixel = Draw(Gui)
		local Text, Under = Ink(Pixel, A, Like(White, 60)), Ink(Pixel, A, Like(Red, 60), 10)
		Is(Under.Count > 50, Class .. "'s text has a shadow")
		Near(Under.Right, Text.Right + 30, Class .. "'s shadow ends 30 px right of its text", 2)
		Near(Under.Bottom, Text.Bottom + 30, "and 30 px below it", 2)
		Drawn(Pixel(A, 5, 5), Black, "no shadow of its frame")
		A:Destroy()
	end
	for _, Class in { "Frame", "ImageLabel" } do
		local A = Box(Gui, nil, Class)
		Shadow(A, { Mode = Enum.ApplyShadowMode.Text, Offset = UDim2.fromOffset(30, 30) })
		Eq(Ink(Draw(Gui), A, Like(Red), 40).Count, 0, "pixels of a text shadow on " .. Class)
		A:Destroy()
	end
end, { draw = true, font = true, covers = { "UIShadow.Mode" } })

Case("UIShadow.Mode", "Shape mode and Text mode shadows can coexist under the same parent", function(Gui)
	local A = Box(Gui, { Size = UDim2.fromOffset(200, 120), BackgroundTransparency = 1, Text = "HI", TextSize = 60, TextColor3 = White }, "TextLabel")
	Shadow(A, { Mode = Enum.ApplyShadowMode.Shape, Color = Blue, ZIndex = -2 })
	Shadow(A, { Mode = Enum.ApplyShadowMode.Text, Offset = UDim2.fromOffset(20, 20), ZIndex = -1 })
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 5, 5), Blue, "the frame's shadow")
	Is(Ink(Pixel, A, Like(Red)).Count > 50, "the text's shadow")
end, { draw = true, font = true })

-- Path2D

-- A 10 px thick path across the middle of `Parent`
local function Path(Parent, Props)
	local Object = New("Path2D", { Thickness = 10, Color3 = Red }, nil)
	for Name, Value in Props or {} do
		Object[Name] = Value
	end
	Object.Parent = Parent
	Object:SetControlPoints({ Path2DControlPoint.new(UDim2.fromScale(0.1, 0.5)), Path2DControlPoint.new(UDim2.fromScale(0.9, 0.5)) })
	return Object
end

Case("Path2D.Color3", "Determines the stroke color used to render the Path2D. Defaults to [0, 0, 0] (black)", function(Gui)
	local A = Box(Gui)
	local P = Path(A)
	Drawn(Draw(Gui)(A, 50, 50), Red, "a red path")
	P.Color3 = Color3.fromRGB(20, 90, 160)
	Drawn(Draw(Gui)(A, 50, 50), Color3.fromRGB(20, 90, 160), "another colour")
	P.Color3 = Instance.new("Path2D").Color3
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 50, 50), Black, "the default")
	Drawn(Pixel(A, 50, 30), White, "beside the path")
end, { draw = true, covers = { "Path2D.Thickness" } })

Case("Path2D.Color3", "A child UIGradient can override the solid color with a gradient fill", function(Gui)
	local A = Box(Gui)
	New("UIGradient", { Color = ColorSequence.new(Green, Blue) }, Path(A))
	local Pixel = Draw(Gui)
	local Left, Right = Pixel(A, 14, 50), Pixel(A, 86, 50)
	Is(Left[2] > 200 and Left[1] < 20, "green at its left end")
	Is(Right[3] > 200 and Right[1] < 20, "blue at its right end")
end, { draw = true })

Case("Path2D.ZIndex", "Determines the order in which a Path2D path renders relative to other GUIs. Works the same as GuiObject.ZIndex", function(Gui)
	local A = Box(Gui)
	local Cover = New("Frame", { Size = UDim2.fromScale(0.5, 1), BackgroundColor3 = Blue, BorderSizePixel = 0, ZIndex = 2 }, A)
	local P = Path(A, { ZIndex = 1 })
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 30, 50), Blue, "under a frame with a higher ZIndex")
	Drawn(Pixel(A, 70, 50), Red, "beside it")
	P.ZIndex = 3
	Drawn(Draw(Gui)(A, 30, 50), Red, "over it once higher")
	Cover.ZIndex = 4
	Drawn(Draw(Gui)(A, 30, 50), Blue, "under it again")
end, { draw = true })

Case("Path2D.Visible", "When false, the path will not render", function(Gui)
	local A = Box(Gui)
	Path(A, { Visible = false })
	Eq(Ink(Draw(Gui), A, Like(Red)).Count, 0, "pixels of a hidden path")
end, { draw = true })

Case("Path2D.Thickness", "Determines the stroke width of the Path2D in pixels", function(Gui)
	local A = Box(Gui)
	local P = Path(A)
	for _, Thick in { 2, 10, 24 } do
		P.Thickness = Thick
		local _, _, Count = Along(Draw(Gui), A, 0, 99, Column(50), Like(Red, 100))
		Near(Count, Thick, "its height at " .. Thick, 1)
	end
end, { draw = true })

-- Text

-- A 300 x 120 see-through text object at (200, 200) saying "HI" in green at 40 px
local function Text(Gui, Class, Props)
	local A = Box(Gui, { Size = UDim2.fromOffset(300, 120), BackgroundTransparency = 1, TextSize = 40, TextColor3 = Green, Text = "HI" }, Class)
	for Name, Value in Props or {} do
		A[Name] = Value
	end
	return A
end

for _, Class in { "TextLabel", "TextButton", "TextBox" } do
	local Colour = Color3.fromRGB(30, 180, 250)

	Case(Class .. ".TextColor3", "This property determines the color of all the text rendered by the element", function(Gui)
		local A = Text(Gui, Class, { TextColor3 = Colour })
		local Pixel = Draw(Gui)
		local Full = Ink(Pixel, A, Like(Colour)).Count
		Is(Full > 50, Full .. " pixels in the text's colour")
		-- (the text's edges are that colour part covered: the same hue, only darker over black)
		Eq(Ink(Pixel, A, function(Got)
			local Cover = Got[3] / 250
			return Apart(Got, { 30 * Cover, 180 * Cover, 250 * Cover }) > 12
		end).Count, 0, "pixels of another hue")
	end, { draw = true, font = true })

	Case(Class .. ".TextTransparency", "This property determines the transparency of all the text rendered by the element", function(Gui)
		local A = Text(Gui, Class, { TextTransparency = 0 })
		Is(Ink(Draw(Gui, Blue), A, Like(Green)).Count > 50, "opaque at 0")
		A.TextTransparency = 1
		Eq(Ink(Draw(Gui, Blue), A, Unlike(Blue)).Count, 0, "pixels of the text at 1")
		A.TextTransparency = 0.5
		local Pixel = Draw(Gui, Blue)
		Is(Ink(Pixel, A, Like({ 0, 127.5, 127.5 }, 8)).Count > 50, "half of both at 0.5")
		Eq(Ink(Pixel, A, Like(Green, 60)).Count, 0, "opaque pixels at 0.5")
	end, { draw = true, font = true })

	Case(Class .. ".TextStrokeColor3", "This property sets the color of the stroke, or outline, of rendered text. Along with TextStrokeTransparency, it determines the final visual appearance of the text stroke", function(Gui)
		local A = Text(Gui, Class, { TextStrokeColor3 = Red, TextStrokeTransparency = 0 })
		local Pixel = Draw(Gui)
		local Fill, Outline = Ink(Pixel, A, Like(Green, 60)), Ink(Pixel, A, Like(Red, 60))
		Is(Fill.Count > 50, "the text in its own colour")
		Is(Outline.Count > 20, "the outline in red")
		Is(Outline.Left < Fill.Left and Outline.Right > Fill.Right and Outline.Top < Fill.Top and Outline.Bottom > Fill.Bottom, "around the text")
		A.TextStrokeColor3 = Blue
		Pixel = Draw(Gui)
		Is(Ink(Pixel, A, Like(Blue, 60)).Count > 20, "the outline in blue")
		Eq(Ink(Pixel, A, Like(Red, 60)).Count, 0, "red pixels once it is blue")
	end, { draw = true, font = true, covers = { Class .. ".TextStrokeTransparency" } })

	Case(Class .. ".TextStrokeTransparency", "This property sets the transparency of the stroke, or outline, of rendered text", function(Gui)
		local A = Text(Gui, Class, { TextStrokeColor3 = Red, TextStrokeTransparency = 1 })
		Eq(Ink(Draw(Gui), A, function(Got)
			return Got[1] > 8
		end).Count, 0, "pixels of the outline at 1")
		local Before = 0
		for _, Clear in { 0.9, 0.6, 0 } do
			A.TextStrokeTransparency = Clear
			local Pixel, Most = Draw(Gui), 0
			for Y = 0, 119 do
				for X = 0, 299 do
					Most = math.max(Most, Pixel(A, X, Y)[1])
				end
			end
			Is(Most > Before + 20, string.format("stronger at %g (%d) than before (%d)", Clear, Most, Before))
			Before = Most
		end
	end, { draw = true, font = true })
end

Case("TextLabel.TextColor3", "It is possible to render emoji... and other symbols which aren't affected by the TextColor3 property", function(Gui)
	local A = Text(Gui, "TextLabel", { Text = "\u{1F512}", TextColor3 = Green, TextSize = 60 })
	local One = Draw(Gui)
	Is(Ink(One, A, Unlike(Black, 20)).Count > 200, "the emoji is drawn")
	local Two = (function()
		A.TextColor3 = Red
		return Draw(Gui)
	end)()
	Eq(Ink(One, A, Like(Green)).Count, 0, "green pixels")
	for Y = 0, 119, 3 do
		for X = 0, 299, 3 do
			Drawn(Two(A, X, Y), One(A, X, Y), "the same under another TextColor3")
		end
	end
end, { draw = true, font = "studio", covers = { "TextLabel.Text" } })

Case("TextBox.PlaceholderText", "Sets the text that gets displayed when no text has been entered into the TextBox", function(Gui)
	local A = Text(Gui, "TextBox", { Text = "", PlaceholderText = "HI", PlaceholderColor3 = Red })
	Is(Ink(Draw(Gui), A, Like(Red)).Count > 50, "the placeholder with no text")
	A.Text = "L"
	local Pixel = Draw(Gui)
	Eq(Ink(Pixel, A, Like(Red)).Count, 0, "pixels of the placeholder with a text")
	Is(Ink(Pixel, A, Like(Green)).Count > 20, "the text instead")
end, { draw = true, font = true, covers = { "TextBox.PlaceholderColor3" } })

Case("TextBox.PlaceholderColor3", "Sets the text color that gets used when no text has been entered into the TextBox", function(Gui)
	local Colour = Color3.fromRGB(250, 90, 10)
	local A = Text(Gui, "TextBox", { Text = "", PlaceholderText = "HI", PlaceholderColor3 = Colour })
	local Pixel = Draw(Gui)
	Is(Ink(Pixel, A, Like(Colour)).Count > 50, "the placeholder's colour")
	Eq(Ink(Pixel, A, Like(Green, 60)).Count, 0, "pixels in TextColor3")
end, { draw = true, font = true })

Case("TextBox.TextColor3", "This property determines the color of non-placeholder text rendered by the TextBox. Text is rendered after the text stroke", function(Gui)
	local A = Text(Gui, "TextBox", { TextColor3 = Green, TextStrokeColor3 = Red, TextStrokeTransparency = 1, PlaceholderColor3 = Blue, PlaceholderText = "HI" })
	local Plain = Ink(Draw(Gui), A, Like(Green)).Count
	Is(Plain > 50, "the text in TextColor3")
	A.TextStrokeTransparency = 0
	Eq(Ink(Draw(Gui), A, Like(Green)).Count, Plain, "its fully covered pixels over its stroke")
end, { draw = true, font = true })

-- Alignment: the text's drawn box in a 300 x 120 label, its line as tall as TextBounds says

local function Placed(Gui, Props)
	local A = Text(Gui, "TextLabel", Props)
	local Found = Ink(Draw(Gui), A, Unlike(Black, 30))
	Is(Found.Count > 0, "the text is drawn")
	local Bounds = A.TextBounds
	A:Destroy()
	return Found, Bounds
end

-- (a glyph's drawn pixels start within a tenth of its size of where the glyph does)
local Bearing = 5

Case("Enum.TextXAlignment.Left", "Alignment starts at the left side of the GUI object", function(Gui)
	local Found, Bounds = Placed(Gui, { TextXAlignment = Enum.TextXAlignment.Left })
	Is(Found.Left >= -1 and Found.Left <= Bearing, "starts at the left side, at " .. Found.Left)
	Is(Found.Right <= Bounds.X + 1, "and is as wide as its bounds")
end, { draw = true, font = true, covers = { "TextLabel.TextXAlignment" } })

Case("Enum.TextXAlignment.Right", "Alignment starts at the right side of the GUI object", function(Gui)
	local Found, Bounds = Placed(Gui, { TextXAlignment = Enum.TextXAlignment.Right })
	Is(Found.Right <= 300 and Found.Right >= 299 - Bearing, "ends at the right side, at " .. Found.Right)
	Is(Found.Left >= 300 - Bounds.X - 1, "and is as wide as its bounds")
end, { draw = true, font = true, covers = { "TextLabel.TextXAlignment" } })

Case("Enum.TextXAlignment.Center", "Aligned starts at the center of the GUI object and spreads equally left and right", function(Gui)
	local Found = Placed(Gui, { TextXAlignment = Enum.TextXAlignment.Center })
	Near((Found.Left + Found.Right + 1) / 2, 150, "the text's middle", 1.5)
end, { draw = true, font = true, covers = { "TextLabel.TextXAlignment" } })

Case("Enum.TextYAlignment.Top", "Alignment starts at the top of the GUI object", function(Gui)
	local Found, Bounds = Placed(Gui, { TextYAlignment = Enum.TextYAlignment.Top })
	Is(Found.Top >= 0 and Found.Bottom <= Bounds.Y, string.format("in the first %g px: %g to %g", Bounds.Y, Found.Top, Found.Bottom))
end, { draw = true, font = true, covers = { "TextLabel.TextYAlignment" } })

Case("Enum.TextYAlignment.Bottom", "Alignment starts at the bottom of the GUI object", function(Gui)
	local Found, Bounds = Placed(Gui, { TextYAlignment = Enum.TextYAlignment.Bottom })
	Is(Found.Top >= 120 - Bounds.Y - 1 and Found.Bottom <= 120, string.format("in the last %g px: %g to %g", Bounds.Y, Found.Top, Found.Bottom))
	-- (and the same distance from the bottom as aligned text at the top is from a line's end)
	local Above, Tall = Placed(Gui, { TextYAlignment = Enum.TextYAlignment.Top })
	Near(Found.Bottom, Above.Bottom + 120 - Tall.Y, "a line moved to the bottom", 1)
end, { draw = true, font = true, covers = { "TextLabel.TextYAlignment" } })

Case("Enum.TextYAlignment.Center", "Aligned starts at the center of the GUI object and spreads equally toward the top and bottom", function(Gui)
	local Found = Placed(Gui, { TextYAlignment = Enum.TextYAlignment.Center })
	local Top, Tall = Placed(Gui, { TextYAlignment = Enum.TextYAlignment.Top })
	Near(Found.Top, Top.Top + (120 - Tall.Y) / 2, "as much room above the line as below", 1)
	Is(Found.Top < 60 and Found.Bottom > 60, "over the middle")
end, { draw = true, font = true, covers = { "TextLabel.TextYAlignment" } })

-- Direction: where the green mark at the end of a text is drawn, against its white letters

local Mark = '<font color="#00FF00">!</font>'

local function MarkSide(Gui, Letters, Direction)
	local A = Text(Gui, "TextLabel", { RichText = true, Text = Letters .. Mark, TextColor3 = White, TextDirection = Direction })
	local Pixel = Draw(Gui)
	local Word, End = Ink(Pixel, A, Like(White, 40)), Ink(Pixel, A, Like(Green, 40))
	Is(Word.Count > 0 and End.Count > 0, "the letters and the mark are drawn")
	A:Destroy()
	return if End.Left > Word.Right then "right" elseif End.Right < Word.Left then "left" else "among them"
end

-- Which end of a text its Latin letter is drawn at, beside Hebrew ones: a "p" reaches below the line, where the Hebrew letters here don't
local function LatinSide(Gui, Letters, Direction, Class)
	local A = Text(Gui, Class or "TextLabel", { Text = Letters, TextColor3 = White, TextDirection = Direction })
	local Pixel = Draw(Gui)
	local All = Ink(Pixel, A, Like(White, 40))
	Is(All.Count > 0, "the letters are drawn")
	local First, Last = Along(Pixel, A, All.Left, All.Right, Row(All.Bottom), Like(White, 40))
	A:Destroy()
	local Middle = (All.Left + All.Right) / 2
	return if Last < Middle then "left" elseif First > Middle then "right" else "both"
end

local LatinFirst, HebrewFirst = "p \u{5D0}\u{5D1}\u{5D2}", "\u{5D0}\u{5D1}\u{5D2} p"

Case("Enum.TextDirection.LeftToRight", "Forces the paragraph base direction to left-to-right regardless of the text content", function(Gui)
	Eq(MarkSide(Gui, "abc", Enum.TextDirection.LeftToRight), "right", "the mark after Latin letters")
	Eq(MarkSide(Gui, "\u{5D0}\u{5D1}\u{5D2}", Enum.TextDirection.LeftToRight), "right", "the mark after Hebrew letters")
	Eq(LatinSide(Gui, LatinFirst, Enum.TextDirection.LeftToRight), "left", "a Latin letter before Hebrew ones")
	Eq(LatinSide(Gui, HebrewFirst, Enum.TextDirection.LeftToRight), "right", "a Latin letter after Hebrew ones")
end, { draw = true, font = true, covers = { "TextLabel.TextDirection" } })

Case("Enum.TextDirection.RightToLeft", "Forces the paragraph base direction to right-to-left regardless of the text content", function(Gui)
	for _, Class in { "TextLabel", "TextButton", "TextBox" } do
		Eq(LatinSide(Gui, LatinFirst, Enum.TextDirection.RightToLeft, Class), "right", Class .. ": a Latin letter before Hebrew ones")
		Eq(LatinSide(Gui, HebrewFirst, Enum.TextDirection.RightToLeft, Class), "left", Class .. ": a Latin letter after Hebrew ones")
	end
end, { draw = true, font = true, covers = { "TextLabel.TextDirection", "TextButton.TextDirection", "TextBox.TextDirection" } })

-- (the reference orders the whole paragraph; Studio orders each stretch between tags alone)
Case("Enum.TextDirection.RightToLeft", "Forces the paragraph base direction to right-to-left regardless of the text content", function(Gui)
	Eq(MarkSide(Gui, "abc", Enum.TextDirection.RightToLeft), "right", "the mark after Latin letters")
	Eq(MarkSide(Gui, "\u{5D0}\u{5D1}\u{5D2}", Enum.TextDirection.RightToLeft), "right", "the mark after Hebrew letters")
end, { draw = true, font = true, covers = { "TextLabel.TextDirection", "TextLabel.RichText" }, studio = "the stretches between a rich text's tags follow each other from left to right in every TextDirection, recording ui-text/text-direction-runs" })

Case("Enum.TextDirection.Auto", "Automatically determines text direction from the first strong directional character using the Unicode Bidirectional Algorithm", function(Gui)
	Eq(MarkSide(Gui, "abc", Enum.TextDirection.Auto), "right", "the mark after Latin letters")
	Eq(MarkSide(Gui, "1 abc", Enum.TextDirection.Auto), "right", "digits are not strong: Latin letters decide")
	Eq(LatinSide(Gui, LatinFirst, Enum.TextDirection.Auto), "left", "a Latin letter first: left to right")
	Eq(LatinSide(Gui, HebrewFirst, Enum.TextDirection.Auto), "left", "a Hebrew letter first: right to left")
end, { draw = true, font = true, covers = { "TextLabel.TextDirection" } })

-- How far right the top of a drawn "I" is of its foot, in px
local function Lean(Gui, Style)
	local A = Text(Gui, "TextLabel", { Text = "I", TextSize = 100, FontFace = Font.new("rbxasset://fonts/families/SourceSansPro.json", Enum.FontWeight.Regular, Style) })
	local Pixel = Draw(Gui)
	local Found = Ink(Pixel, A, Like(Green, 100))
	Is(Found.Count > 0, "the letter is drawn")
	local function Middle(Y)
		local First, Last = Along(Pixel, A, Found.Left, Found.Right, Row(Y), Like(Green, 100))
		return (First + Last) / 2
	end
	local By = Middle(Found.Top + 12) - Middle(Found.Bottom - 12)
	A:Destroy()
	return By
end

Case("Enum.FontStyle.Normal", "The text renders normally with this font", function(Gui)
	Near(Lean(Gui, Enum.FontStyle.Normal), 0, "how far an I leans", 1)
end, { draw = true, font = true })

Case("Enum.FontStyle.Italic", "The text renders italic with this font", function(Gui)
	local By = Lean(Gui, Enum.FontStyle.Italic)
	Is(By > 4, "an I leans right, by " .. By .. " px")
end, { draw = true, font = true })
