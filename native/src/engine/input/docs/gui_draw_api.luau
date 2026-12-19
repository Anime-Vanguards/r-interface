-- Frames, canvas groups, images, corners, strokes, gradients, shadows and 2D paths as Roblox's API reference states them
-- (create.roblox.com/docs/reference/engine/classes/<Class>, /enums/<Enum>): a case per documented value, default,
-- clamp or method result, the reference's sentence as its quote. What the reference only shows as a picture has no
-- case here.
-- A case named "<member> (default)" checks only the member's default value: it counts as a documented case but not as
-- a case for the member, whose behaviour it does not show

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

-- Frame

Case("Frame.Style", "Custom: It has no padding; elements with the position UDim2.new(0, 0, 0, 0) will appear at the frame's top-left corner. ChatBlue, ChatGreen, ChatRed: a padding of fifteen pixels on all sides. RobloxSquare, RobloxRound: five pixels. DropShadow: eight pixels", function(Gui)
	for _, Style in {
		{ Enum.FrameStyle.Custom, 0 },
		{ Enum.FrameStyle.ChatBlue, 17 },
		{ Enum.FrameStyle.ChatGreen, 17 },
		{ Enum.FrameStyle.ChatRed, 17 },
		{ Enum.FrameStyle.RobloxSquare, 8 },
		{ Enum.FrameStyle.RobloxRound, 8 },
		{ Enum.FrameStyle.DropShadow, 8 },
	} do
		local Box = New("Frame", { Style = Style[1], Position = UDim2.fromOffset(50, 50), Size = UDim2.fromOffset(200, 200) }, Gui)
		local Child = New("Frame", { Size = UDim2.fromOffset(20, 20) }, Box)
		Frames()
		At(Child, Style[2], Style[2], nil, nil, tostring(Style[1]))
		Box:Destroy()
	end
end, { studio = "a frame this size is padded 17 px for the Chat styles and 8 for RobloxSquare, RobloxRound and DropShadow, not the reference's 15, 5 and 8, and a frame whose smaller side is under 60 or 21 px a share of it, recordings ui-layout/frame-style-padding, frame-style-heights and frame-style-sizes" })

-- Images

for _, Class in { "ImageLabel", "ImageButton" } do
	Case(Class .. ".ScaleType", "By default, this property is Enum.ScaleType.Stretch", function()
		Eq(Instance.new(Class).ScaleType, Enum.ScaleType.Stretch)
	end)
	Case(Class .. ".SliceScale", "Scales the 9-slice edges by the specified ratio. Defaults to 1.0", function()
		Float(Instance.new(Class).SliceScale, 1)
	end)
	Case(Class .. ".TileSize", "This property sets the tiling size with a default of UDim2.new(1, 0, 1, 0)", function()
		Eq(Instance.new(Class).TileSize, UDim2.new(1, 0, 1, 0))
	end)
	Case(Class .. ".ResampleMode", "By default, the image smooths out texturing (Enum.ResamplerMode.Default: bilinear filtering)", function()
		Eq(Instance.new(Class).ResampleMode, Enum.ResamplerMode.Default)
	end)
	Case(Class .. ".IsLoaded", "This property indicates if the Image property has finished loading from Roblox (ReadOnly)", function()
		local Image = Instance.new(Class)
		Eq(typeof(Image.IsLoaded), "boolean", "type")
		ReadOnly(Image, "IsLoaded", true)
	end)
end

-- UICorner

Case("UICorner.CornerRadius", "Writing to this property sets TopLeftRadius, TopRightRadius, BottomRightRadius, and BottomLeftRadius to the same value. Reading this property returns the value of TopLeftRadius", function()
	local Corner = Instance.new("UICorner")
	Corner.CornerRadius = UDim.new(0.25, 6)
	for _, Name in { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" } do
		Eq(Corner[Name], UDim.new(0.25, 6), Name)
	end
	Corner.TopLeftRadius = UDim.new(0, 3)
	Eq(Corner.CornerRadius, UDim.new(0, 3), "CornerRadius after TopLeftRadius")
	Corner.BottomRightRadius = UDim.new(0, 9)
	Eq(Corner.CornerRadius, UDim.new(0, 3), "CornerRadius after BottomRightRadius")
end, { covers = { "UICorner.TopLeftRadius", "UICorner.TopRightRadius", "UICorner.BottomRightRadius", "UICorner.BottomLeftRadius" } })

for _, Name in { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" } do
	Case("UICorner." .. Name, "A UDim property that determines the radius of this corner independently. Setting CornerRadius overwrites all four individual corner radii to the same value", function()
		local Corner = Instance.new("UICorner")
		Corner[Name] = UDim.new(0, 17)
		Eq(Corner[Name], UDim.new(0, 17), "set alone")
		for _, Other in { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" } do
			if Other ~= Name then
				Is(Corner[Other] ~= UDim.new(0, 17), Other .. " stays apart")
			end
		end
		Corner.CornerRadius = UDim.new(0, 4)
		Eq(Corner[Name], UDim.new(0, 4), "after CornerRadius")
	end)
end

-- A point `X`, `Y` px from a button's top-left corner, in window px
local function Inside(Button, X, Y)
	local Origin = Button.AbsolutePosition + (GuiService:GetGuiInset())
	return Origin.X + X, Origin.Y + Y
end

Case("UICorner.CornerRadius", "Input, but not descendants, will be clipped to the round corner area", function(Gui)
	local A = New("TextButton", { Text = "", Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(100, 100) }, Gui)
	New("UICorner", { CornerRadius = UDim.new(0, 50) }, A)
	Frames()
	Is(table.find(HitAt(Inside(A, 50, 50)), A), "the centre takes input")
	Is(table.find(HitAt(Inside(A, 50, 2)), A), "the middle of the top edge takes input")
	Is(not table.find(HitAt(Inside(A, 3, 3)), A), "the top-left corner is clipped")
	Is(not table.find(HitAt(Inside(A, 97, 97)), A), "the bottom-right corner is clipped")
end)

Case("UICorner.CornerRadius", "Rounded rectangles will always be in a \"pill\" shape if CornerRadius is set to a value that leads to a calculated result greater than half of the rectangle's minimum width or height", function(Gui)
	local A = New("TextButton", { Text = "", Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(200, 50) }, Gui)
	New("UICorner", { CornerRadius = UDim.new(0, 1000) }, A)
	Frames()
	Is(table.find(HitAt(Inside(A, 25, 2)), A), "the top of the left end's circle takes input")
	Is(table.find(HitAt(Inside(A, 100, 1)), A), "the straight top edge takes input")
	Is(not table.find(HitAt(Inside(A, 5, 5)), A), "outside the left end's circle (radius 25) is clipped")
end)

Case("UICorner.CornerRadius", "Scale rounding will always apply to the minimum width or height. The radius of the X axis is always the same as the radius of Y axis", function(Gui)
	local A = New("TextButton", { Text = "", Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(200, 50) }, Gui)
	New("UICorner", { CornerRadius = UDim.new(0.2, 0) }, A)
	Frames()
	-- (radius 0.2 x 50 = 10 px: the corner circle is centred 10 px in from both edges)
	Is(table.find(HitAt(Inside(A, 5, 3)), A), "inside a 10 px corner circle")
	Is(not table.find(HitAt(Inside(A, 2, 2)), A), "outside a 10 px corner circle")
end)

-- UIStroke

Case("UIStroke.Enabled (default)", "Defaults to true", function()
	Eq(Instance.new("UIStroke").Enabled, true)
end)

Case("UIStroke.LineJoinMode (default)", "It accepts an Enum.LineJoinMode value of either Round (default), Bevel, or Miter", function()
	Eq(Instance.new("UIStroke").LineJoinMode, Enum.LineJoinMode.Round)
end)

Case("UIStroke.StrokeSizingMode (default)", "This property determines the stroke's thickness, measured in pixels (default) or scaled relative to the parent, depending on StrokeSizingMode", function()
	Eq(Instance.new("UIStroke").StrokeSizingMode, Enum.StrokeSizingMode.FixedSize)
end)

-- UIGradient

Case("UIGradient.Scale (default)", "A value of 1 (default) means the full sequence spans the element exactly once", function()
	Float(Instance.new("UIGradient").Scale, 1)
end)

Case("UIGradient.Scale", "Note that Scale is clamped to a minimum of 0.001 to avoid degenerate gradients", function()
	local Gradient = Instance.new("UIGradient")
	for _, Written in { 0, -2, 0.0005, 0.5 } do
		Gradient.Scale = Written
		Float(Gradient.Scale, Written, tostring(Written))
	end
end, { studio = "a script's write of 0, -2 or 0.0005 reads back as written, recording ui-world/defaults" })

-- UIShadow

Case("UIShadow.Enabled (default)", "Default is true", function()
	Eq(Instance.new("UIShadow").Enabled, true)
end)

Case("UIShadow.Inset (default)", "Defaults to false", function()
	Eq(Instance.new("UIShadow").Inset, false)
end)

Case("UIShadow.Mode (default)", "Defaults to Enum.ApplyShadowMode.Shape, which renders a shadow for the parent's rectangular area", function()
	Eq(Instance.new("UIShadow").Mode, Enum.ApplyShadowMode.Shape)
end)

Case("UIShadow.ShowBehindParent (default)", "Defaults to true", function()
	Eq(Instance.new("UIShadow").ShowBehindParent, true)
end)

Case("UIShadow.ZIndex", "Since all shadows are rendered below the parent instance, ZIndex can only be negative", function(Gui)
	-- (as the recording draws them: a grey 90 x 60 frame over white, a hard red shadow 25 px right and down, and a blue one at -2 in
	-- the same place)
	local Grey, Red, Blue = Color3.fromRGB(128, 128, 128), Color3.new(1, 0, 0), Color3.new(0, 0, 1)
	local function Hard(Card, Colour)
		return New("UIShadow", { BlurRadius = UDim.new(0, 0), Color = Colour, Transparency = 0, Offset = UDim2.fromOffset(25, 25) }, Card)
	end
	Eq(Instance.new("UIShadow").ZIndex, -1, "a new one's")
	for _, Value in { 3, 1, 0, -1, -5 } do
		local Card = New("Frame", { Position = UDim2.fromOffset(30, 30), Size = UDim2.fromOffset(90, 60), BackgroundColor3 = Grey, BorderSizePixel = 0 }, Gui)
		Hard(Card, Blue).ZIndex = -2
		local First = Hard(Card, Red)
		First.ZIndex = Value
		Eq(First.ZIndex, Value, "written " .. Value)
		local Pixel = Draw(Gui, Color3.new(1, 1, 1))
		Drawn(Pixel(Card, 70, 45), Grey, "the frame over its shadows, one at " .. Value)
		Drawn(Pixel(Card, 100, 75), if Value > -2 then Red else Blue, "the shadow at " .. Value .. " against the one at -2")
		Card:Destroy()
	end
end, { draw = true, studio = "a written 0 or more is kept, and the shadow is still drawn below its frame, over one at -2 and under it at -5, recording ui-draw/shadow-zindex" })

-- Path2D

-- A control point at `X`, `Y` px with no tangents (so the curve between two of them is a straight line)
local function Point(X, Y)
	return Path2DControlPoint.new(UDim2.fromOffset(X, Y), UDim2.new(), UDim2.new())
end

-- A path in a 400 x 400 frame through the given points
local function Path(Gui, Points, Props)
	local Box = New("Frame", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(400, 400) }, Gui)
	local P = New("Path2D", Props or {}, Box)
	if Points then
		P:SetControlPoints(Points)
	end
	-- (a frame passes before the case edits the points, as in a script that sets them up first)
	Frames()
	return P
end

-- A UDim2 on a path in the 400 x 400 frame, in px
local function Px(Place)
	return Vector2.new(Place.X.Scale * 400 + Place.X.Offset, Place.Y.Scale * 400 + Place.Y.Offset)
end

local function SamePoint(Got, Want, What)
	Eq(Got.Position, Want.Position, (What or "point") .. " position")
	Eq(Got.LeftTangent, Want.LeftTangent, (What or "point") .. " left tangent")
	Eq(Got.RightTangent, Want.RightTangent, (What or "point") .. " right tangent")
end

local function SamePoints(Got, Want)
	Eq(#Got, #Want, "control points")
	for Index, Each in Want do
		SamePoint(Got[Index], Each, "point " .. Index)
	end
end

Case("Path2D.Closed (default)", "Defaults to false", function()
	Eq(Instance.new("Path2D").Closed, false)
end)

Case("Path2D.Closed", "When set to true, the path forms a closed loop by connecting the last control point back to the first. The closure only takes effect when the path has at least 3 control points", function(Gui)
	local Three = Path(Gui, { Point(0, 0), Point(30, 40), Point(30, 100) })
	Near(Three:GetLength(), 110, "open, 3 points", 0.5)
	Three.Closed = true
	Near(Three:GetLength(), 110 + math.sqrt(30 ^ 2 + 100 ^ 2), "closed, 3 points", 0.5)
	local Two = Path(Gui, { Point(0, 0), Point(30, 40) })
	Two.Closed = true
	Near(Two:GetLength(), 50, "closed, 2 points", 0.5)
end, { covers = { "Path2D:GetLength" } })

Case("Path2D.Color3 (default)", "Defaults to [0, 0, 0] (black)", function()
	Eq(Instance.new("Path2D").Color3, Color3.new(0, 0, 0))
end)

Case("Path2D.Thickness", "Determines the stroke width of the Path2D in pixels. Defaults to 1 and is clamped to the range [0, 100]", function()
	local P = Instance.new("Path2D")
	Float(P.Thickness, 1, "default")
	P.Thickness = 150
	Float(P.Thickness, 100, "150")
	P.Thickness = -5
	Float(P.Thickness, 0, "-5")
end)

Case("Path2D.Visible", "When false, the path will not render. However, any modifications to the control points will update correctly, ensuring that querying data will have the correct info", function(Gui)
	local P = Path(Gui, nil, { Visible = false })
	local Points = { Point(0, 0), Point(30, 40), Point(30, 100) }
	P:SetControlPoints(Points)
	SamePoints(P:GetControlPoints(), Points)
	Near(P:GetLength(), 110, "length", 0.5)
	P:UpdateControlPoint(3, Point(30, 160))
	Near(P:GetLength(), 170, "length after an update", 0.5)
end)

Case("Path2D:GetBoundingRect", "Returns the Rect bounding size for the Path2D: the bounding box that encloses the path, expanded by its rendered thickness", function(Gui)
	local P = Path(Gui, { Point(10, 20), Point(110, 20), Point(110, 80) }, { Thickness = 2 })
	local Thin = P:GetBoundingRect()
	Is(Thin.Width >= 100 and Thin.Height >= 60, "encloses the 100 x 60 path: " .. tostring(Thin))
	P.Thickness = 10
	local Thick = P:GetBoundingRect()
	Is(Thick.Width > Thin.Width and Thick.Height > Thin.Height, "a thicker stroke expands it: " .. tostring(Thin) .. " to " .. tostring(Thick))
end)

Case("Path2D:GetControlPoint", "Returns the Path2DControlPoint for a given index. If the index is out of bounds, this method will throw an error", function(Gui)
	local Points = { Point(0, 0), Point(30, 40), Point(30, 100) }
	local P = Path(Gui, Points)
	SamePoint(P:GetControlPoint(1), Points[1], "1")
	SamePoint(P:GetControlPoint(3), Points[3], "3")
	Is(not pcall(P.GetControlPoint, P, 4), "index 4 of 3 throws")
	Is(not pcall(P.GetControlPoint, P, 0), "index 0 throws")
end)

Case("Path2D:GetControlPoints", "Returns a table of all the Path2DControlPoints for the Path2D", function(Gui)
	local Points = { Path2DControlPoint.new(UDim2.fromOffset(5, 6), UDim2.fromOffset(-10, 0), UDim2.fromOffset(10, 0)), Point(30, 40), Point(30, 100) }
	local P = Path(Gui, Points)
	SamePoints(P:GetControlPoints(), Points)
	Eq(#Instance.new("Path2D"):GetControlPoints(), 0, "a new path")
end)

Case("Path2D:GetLength", "Returns the length of the Path2D", function(Gui)
	Near(Path(Gui, { Point(0, 0), Point(30, 40), Point(30, 100) }):GetLength(), 110, "two straight segments", 0.5)
end)

Case("Path2D:GetMaxControlPoints", "Returns 100, the hard upper limit on the number of control points a Path2D can contain. Attempting to add points beyond this limit via InsertControlPoint() or SetControlPoints() throws an error", function(Gui)
	local P = Path(Gui)
	Eq(P:GetMaxControlPoints(), 100, "limit")
	local Many = {}
	for Index = 1, 100 do
		Many[Index] = Point(Index, 0)
	end
	P:SetControlPoints(Many)
	Eq(#P:GetControlPoints(), 100, "100 points")
	Is(not pcall(P.InsertControlPoint, P, 101, Point(0, 5)), "inserting a 101st point throws")
	table.insert(Many, Point(0, 5))
	Is(not pcall(P.SetControlPoints, P, Many), "setting 101 points throws")
end, { covers = { "Path2D:InsertControlPoint", "Path2D:SetControlPoints" } })

Case("Path2D:GetPositionOnCurve", "Returns the 2D UDim2 position at a given t value between 0 and 1 (inclusive). Throws an error if the Path2D has less than two control points", function(Gui)
	local P = Path(Gui, { Point(10, 20), Point(60, 20), Point(60, 170) })
	Near(Px(P:GetPositionOnCurve(0)), Vector2.new(10, 20), "t = 0", 0.01)
	Near(Px(P:GetPositionOnCurve(1)), Vector2.new(60, 170), "t = 1", 0.01)
	local One = Path(Gui, { Point(10, 20) })
	Is(not pcall(One.GetPositionOnCurve, One, 0.5), "one control point throws")
end)

Case("Path2D:GetPositionOnCurveArcLength", "Returns the 2D UDim2 position at a given t value, representing the arc length space result of querying the spline. The values will be evenly spaced along the spline. Throws an error if the Path2D has less than two control points", function(Gui)
	-- (two straight segments, 50 and 150 px long)
	local P = Path(Gui, { Point(0, 0), Point(50, 0), Point(50, 150) })
	Near(Px(P:GetPositionOnCurveArcLength(0)), Vector2.new(0, 0), "t = 0", 0.01)
	Near(Px(P:GetPositionOnCurveArcLength(0.125)), Vector2.new(25, 0), "t = 0.125: 25 px along", 1)
	Near(Px(P:GetPositionOnCurveArcLength(0.5)), Vector2.new(50, 50), "t = 0.5: 100 px along", 1)
	Near(Px(P:GetPositionOnCurveArcLength(1)), Vector2.new(50, 150), "t = 1", 0.01)
	local One = Path(Gui, { Point(0, 0) })
	Is(not pcall(One.GetPositionOnCurveArcLength, One, 0.5), "one control point throws")
end)

-- The direction of a tangent
local function Direction(Tangent, Want, What)
	Is(Tangent.Magnitude > 0, What .. ": a tangent of length " .. tostring(Tangent.Magnitude))
	Near(Tangent.Unit, Want, What, 0.01)
end

Case("Path2D:GetTangentOnCurve", "Returns the tangent at a given t value in parameter space where t is a value between 0 and 1 (inclusive). Throws an error if the Path2D has less than two control points", function(Gui)
	local P = Path(Gui, { Point(0, 0), Point(100, 0), Point(100, 100) })
	Direction(P:GetTangentOnCurve(0.25), Vector2.new(1, 0), "on the first, rightward segment")
	Direction(P:GetTangentOnCurve(0.75), Vector2.new(0, 1), "on the second, downward segment")
	local One = Path(Gui, { Point(0, 0) })
	Is(not pcall(One.GetTangentOnCurve, One, 0.5), "one control point throws")
end)

Case("Path2D:GetTangentOnCurveArcLength", "Returns the tangent at a given t value in arc length space where t is a value between 0 and 1 (inclusive). Throws an error if the Path2D has less than two control points", function(Gui)
	-- (two straight segments, 50 and 150 px long: t = 0.125 is on the first, 0.5 on the second)
	local P = Path(Gui, { Point(0, 0), Point(50, 0), Point(50, 150) })
	Direction(P:GetTangentOnCurveArcLength(0.125), Vector2.new(1, 0), "25 px along, on the rightward segment")
	Direction(P:GetTangentOnCurveArcLength(0.5), Vector2.new(0, 1), "100 px along, on the downward segment")
	local One = Path(Gui, { Point(0, 0) })
	Is(not pcall(One.GetTangentOnCurveArcLength, One, 0.5), "one control point throws")
end)

Case("Path2D:InsertControlPoint", "Inserts a new Path2DControlPoint at a given index", function(Gui)
	local A, B, C = Point(0, 0), Point(30, 40), Point(30, 100)
	local P = Path(Gui, { A, C })
	P:InsertControlPoint(2, B)
	SamePoints(P:GetControlPoints(), { A, B, C })
	local D = Point(70, 100)
	P:InsertControlPoint(4, D)
	SamePoints(P:GetControlPoints(), { A, B, C, D })
end)

Case("Path2D:RemoveControlPoint", "Removes a control point at the given index", function(Gui)
	local A, B, C = Point(0, 0), Point(30, 40), Point(30, 100)
	local P = Path(Gui, { A, B, C })
	P:RemoveControlPoint(2)
	SamePoints(P:GetControlPoints(), { A, C })
end)

Case("Path2D:SetControlPoints", "Sets all the control points to the specified array, replacing all existing points with new ones", function(Gui)
	local P = Path(Gui, { Point(0, 0), Point(30, 40), Point(30, 100) })
	local New_ = { Point(5, 5), Point(80, 5) }
	P:SetControlPoints(New_)
	SamePoints(P:GetControlPoints(), New_)
end)

Case("Path2D:UpdateControlPoint", "Updates the control point at the given index", function(Gui)
	local A, B, C = Point(0, 0), Point(30, 40), Point(30, 100)
	local P = Path(Gui, { A, B, C })
	local D = Path2DControlPoint.new(UDim2.fromOffset(60, 40), UDim2.fromOffset(0, -10), UDim2.fromOffset(0, 10))
	P:UpdateControlPoint(2, D)
	SamePoints(P:GetControlPoints(), { A, D, C })
end)

Case("Path2D.ControlPointChanged", "Fires whenever the path's control-point data is mutated. This includes calls to SetControlPoints(), InsertControlPoint(), UpdateControlPoint(), and RemoveControlPoint(). Does not fire for changes to visual properties such as Color3 or Thickness", function(Gui)
	local P = Path(Gui)
	local Seen = Log(P.ControlPointChanged, {})
	local Count = 0
	local function Fired(What)
		Frames()
		Eq(#Seen, Count + 1, What)
		Count = #Seen
	end
	P:SetControlPoints({ Point(0, 0), Point(30, 100) })
	Fired("SetControlPoints")
	P:InsertControlPoint(2, Point(30, 40))
	Fired("InsertControlPoint")
	P:UpdateControlPoint(2, Point(35, 40))
	Fired("UpdateControlPoint")
	P:RemoveControlPoint(2)
	Fired("RemoveControlPoint")
	P.Color3 = Color3.new(1, 0, 0)
	P.Thickness = 6
	Frames()
	Eq(#Seen, Count, "Color3 and Thickness")
end)
