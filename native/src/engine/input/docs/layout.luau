local Position, Modifiers = "ui/position-and-size", "ui/size-modifiers"

Case(Position, "UDim.Scale values represent a percentage of the container's size along the corresponding axis, additive of any UDim.Offset values", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	local A = New("Frame", { Position = UDim2.new(0.25, 10, 0.5, -20), Size = UDim2.new(0.5, 8, 0.25, 4) }, Box)
	Frames()
	At(A, 110, 80, 208, 54)
end, { covers = { "GuiObject.Position", "GuiObject.Size" } })

Case(Position, "The default GuiObject.AnchorPoint values are (0, 0)", function()
	Eq(Instance.new("Frame").AnchorPoint, Vector2.zero)
end, { covers = { "GuiObject.AnchorPoint" } })

Case(Position, "any changes to its position or size both move and scale outward from this point", function(Gui)
	local A = New("Frame", { AnchorPoint = Vector2.new(0.5, 1), Position = UDim2.fromOffset(200, 100), Size = UDim2.fromOffset(40, 20) }, Gui)
	Frames()
	At(A, 180, 80, 40, 20)
	A.Size = UDim2.fromOffset(80, 60)
	Frames()
	At(A, 160, 40, 80, 60)
end, { covers = { "GuiObject.AnchorPoint", "GuiObject.Position", "GuiObject.Size" } })

Case("GuiObject.Rotation", "Rotation is relative to the center of the object, not the GuiObject.AnchorPoint", function(Gui)
	local A = New("TextButton", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(200, 20), Rotation = 90 }, Gui)
	Frames()
	local X, Y = Centre(A)
	Is(table.find(HitAt(X, Y + 90), A), "the turned button is under its centre")
	Is(not table.find(HitAt(X + 90, Y), A), "the turned button has left its side")
end)

Case("GuiBase2d.AbsoluteRotation", "describes the actual screen rotation of a GuiBase2d element, in degrees. It does not perform bounds checking", function(Gui)
	local A = New("Frame", { Rotation = 300, Size = UDim2.fromOffset(100, 100) }, Gui)
	local B = New("Frame", { Rotation = 100, Size = UDim2.fromOffset(10, 10) }, A)
	Frames()
	Near(B.AbsoluteRotation, 400)
end)

Case("SizeConstraint", "RelativeXX: The scale of X is shared with Y. RelativeYY: The scale of Y is shared with X", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	local A = New("Frame", { Size = UDim2.fromScale(0.5, 0.25), SizeConstraint = Enum.SizeConstraint.RelativeXX }, Box)
	local B = New("Frame", { Size = UDim2.fromScale(0.5, 0.25), SizeConstraint = Enum.SizeConstraint.RelativeYY }, Box)
	Frames()
	At(A, 0, 0, 200, 100, "RelativeXX")
	At(B, 0, 0, 100, 50, "RelativeYY")
end, { covers = { "GuiObject.SizeConstraint", "Enum.SizeConstraint.RelativeXX", "Enum.SizeConstraint.RelativeYY" } })

Case("GuiObject.Visible", "When this property is false, the GuiObject will be ignored by layout structures such as UIListLayout, UIGridLayout, and UITableLayout", function(Gui)
	for _, Class in { "UIListLayout", "UIGridLayout", "UITableLayout" } do
		local Box = New("Frame", { Size = UDim2.fromOffset(400, 400) }, Gui)
		New(Class, { SortOrder = Enum.SortOrder.LayoutOrder }, Box)
		local A = New("Frame", { LayoutOrder = 1, Size = UDim2.fromOffset(400, 50) }, Box)
		local B = New("Frame", { LayoutOrder = 2, Size = UDim2.fromOffset(400, 50) }, Box)
		Frames()
		A.Visible = false
		Frames()
		Near(B.AbsolutePosition, Box.AbsolutePosition, Class)
	end
end)

Case("UIScale.Scale", "When set to 0.5, an AbsoluteSize of {0, 200}, {0, 50} becomes {0, 100}, {0, 25}. Similarly, when set to 2, such an AbsoluteSize would become {0, 400}, {0, 100}", function(Gui)
	local A = New("Frame", { Size = UDim2.fromOffset(200, 50) }, Gui)
	local Scale = New("UIScale", { Scale = 0.5 }, A)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(100, 25))
	Scale.Scale = 2
	Frames()
	Near(A.AbsoluteSize, Vector2.new(400, 100))
end)

Case(Modifiers, "it proportionally scales the object and all of its children", function(Gui)
	local A = New("Frame", { Size = UDim2.fromOffset(200, 50) }, Gui)
	local B = New("Frame", { Position = UDim2.fromOffset(10, 5), Size = UDim2.fromOffset(40, 20) }, A)
	New("UIScale", { Scale = 2 }, A)
	Frames()
	At(B, 20, 10, 80, 40)
end, { covers = { "UIScale.Scale" } })

Case(Modifiers, "By default, it is set to AutomaticSize.None", function()
	for _, Class in { "Frame", "TextLabel", "TextButton", "TextBox", "ImageLabel", "ImageButton", "ScrollingFrame", "CanvasGroup" } do
		Eq(Instance.new(Class).AutomaticSize, Enum.AutomaticSize.None, Class)
	end
end, { covers = { "GuiObject.AutomaticSize", "Enum.AutomaticSize.None" } })

Case(Modifiers, "automatically resizes a parent GuiObject to the size of its descendants", function(Gui)
	for _, Class in { "Frame", "ImageLabel", "ImageButton", "CanvasGroup", "TextButton" } do
		for _, Axis in Enum.AutomaticSize:GetEnumItems() do
			local A = New(Class, { AutomaticSize = Axis, Size = UDim2.fromOffset(10, 10) }, Gui)
			if A:IsA("TextButton") then
				A.Text = ""
			end
			New("Frame", { Position = UDim2.fromOffset(30, 20), Size = UDim2.fromOffset(50, 60) }, A)
			Frames()
			local X = Axis == Enum.AutomaticSize.X or Axis == Enum.AutomaticSize.XY
			local Y = Axis == Enum.AutomaticSize.Y or Axis == Enum.AutomaticSize.XY
			Near(A.AbsoluteSize, Vector2.new(if X then 80 else 10, if Y then 80 else 10), Class .. " " .. Axis.Name)
			A:Destroy()
		end
	end
end, { covers = { "GuiObject.AutomaticSize", "Enum.AutomaticSize.X", "Enum.AutomaticSize.XY" } })

Case(Modifiers, "the object's Size property controls its minimum size. This means that the GuiObject cannot resize smaller than its core size along any axis", function(Gui)
	local A = New("Frame", { AutomaticSize = Enum.AutomaticSize.XY, Size = UDim2.fromOffset(100, 0) }, Gui)
	New("Frame", { Size = UDim2.fromOffset(50, 60) }, A)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(100, 60))
end, { covers = { "GuiObject.AutomaticSize" } })

Case(Modifiers, "takes the GuiObject.AnchorPoint property into consideration when resizing content", function(Gui)
	local A = New("Frame", { AutomaticSize = Enum.AutomaticSize.X, AnchorPoint = Vector2.new(1, 0.5), Position = UDim2.fromOffset(400, 100), Size = UDim2.fromOffset(0, 20) }, Gui)
	New("Frame", { Size = UDim2.fromOffset(150, 10) }, A)
	Frames()
	At(A, 250, 90, 150, 20)
end, { covers = { "GuiObject.AutomaticSize" } })

Case(Modifiers, "when text overflows the width and wraps, the label expands vertically", function(Gui)
	for _, Class in { "TextLabel", "TextButton", "TextBox" } do
		local A = New(Class, { Text = "one two three four five six", TextSize = 20, Font = Enum.Font.SourceSans, TextWrapped = true, AutomaticSize = Enum.AutomaticSize.Y, Size = UDim2.fromOffset(60, 0) }, Gui)
		Frames()
		Eq(A.AbsoluteSize.X, 60, Class)
		Is(A.TextBounds.Y >= 60 and A.AbsoluteSize.Y >= A.TextBounds.Y - 0.01, Class .. " holds its lines")
		Is(A.TextFits, Class .. " TextFits")
	end
end, { font = true, covers = { "GuiObject.AutomaticSize", "TextLabel.TextWrapped" } })

Case("UIPadding", "either as a pixel amount (UDim.Offset) or percentage of the parent's size (UDim.Scale)", function(Gui)
	local A = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	New("UIPadding", { PaddingLeft = UDim.new(0.1, 5), PaddingRight = UDim.new(0, 15), PaddingTop = UDim.new(0.1, 0), PaddingBottom = UDim.new(0.2, 10) }, A)
	local B = New("Frame", { Size = UDim2.fromScale(1, 1) }, A)
	Frames()
	At(B, 45, 20, 340, 130)
end, { covers = { "UIPadding.PaddingLeft", "UIPadding.PaddingRight", "UIPadding.PaddingTop", "UIPadding.PaddingBottom" } })

Case("UISizeConstraint", "the constrained object cannot scale to be larger than 200x200 pixels or smaller than 100x100 pixels", function(Gui)
	local A = New("Frame", {}, Gui)
	New("UISizeConstraint", { MaxSize = Vector2.new(200, 200), MinSize = Vector2.new(100, 100) }, A)
	for _, Try in { { 50, 50, 100, 100 }, { 300, 150, 200, 150 }, { 999, 10, 200, 100 } } do
		A.Size = UDim2.fromOffset(Try[1], Try[2])
		Frames()
		Near(A.AbsoluteSize, Vector2.new(Try[3], Try[4]), Try[1] .. "x" .. Try[2])
	end
end, { covers = { "UISizeConstraint.MaxSize", "UISizeConstraint.MinSize" } })

Case("UISizeConstraint", "if the object with this constraint is also under the control of a UILayout such as UIGridLayout, the constraint determines the object's minimum/maximum size and overwrites any size the layout would apply", function(Gui)
	for _, Class in { "UIListLayout", "UIGridLayout", "UIPageLayout" } do
		local Box = New("Frame", { Size = UDim2.fromOffset(400, 400) }, Gui)
		New(Class, {}, Box)
		local A = New("Frame", { Size = UDim2.fromOffset(300, 300) }, Box)
		New("UISizeConstraint", { MaxSize = Vector2.new(40, 30) }, A)
		Frames()
		Near(A.AbsoluteSize, Vector2.new(40, 30), Class)
		Box:Destroy()
	end
end, { covers = { "UISizeConstraint.MinSize", "UISizeConstraint.MaxSize" } })

Case("UITextSizeConstraint.MaxTextSize", "It will scale upwards with the GuiObject's size until the max size is reached, at which point it will stay constant", function(Gui)
	for _, Class in { "TextLabel", "TextButton", "TextBox" } do
		local A = New(Class, { Text = "Ab", Font = Enum.Font.SourceSans, TextScaled = true, Size = UDim2.fromOffset(700, 60) }, Gui)
		New("UITextSizeConstraint", { MaxTextSize = 40 }, A)
		Frames()
		local Bounds = A.TextBounds
		A.Size = UDim2.fromOffset(700, 400)
		Frames()
		Eq(A.TextBounds, Bounds, Class)
		Near(A.TextBounds.Y, 40, Class .. " height", 0.5)
	end
end, "font")

Case(Modifiers, "Even when the TextLabel becomes smaller, the font never becomes smaller than 50 pixels, and when the object becomes large, the font [never] exceeds 80 pixels", function(Gui)
	local A = New("TextLabel", { Text = "Ab", Font = Enum.Font.SourceSans, TextScaled = true }, Gui)
	New("UITextSizeConstraint", { MinTextSize = 50, MaxTextSize = 80 }, A)
	for _, Try in { { 20, 50 }, { 65, 65 }, { 300, 80 } } do
		A.Size = UDim2.fromOffset(600, Try[1])
		Frames()
		Near(A.TextBounds.Y, Try[2], "at " .. Try[1], 1)
	end
end, { font = true, covers = { "UITextSizeConstraint.MinTextSize", "UITextSizeConstraint.MaxTextSize", "TextLabel.TextScaled" } })

Case("UIAspectRatioConstraint", "setting the constraint's AspectRatio property to 2 (2:1) keeps the frame's width at twice that of its height. Similarly, 0.5 (0.5:1) keeps the frame's width at half that of its height", function(Gui)
	local A = New("Frame", { Size = UDim2.fromOffset(300, 300) }, Gui)
	local C = New("UIAspectRatioConstraint", { AspectRatio = 2 }, A)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(300, 150))
	C.AspectRatio = 0.5
	Frames()
	Near(A.AbsoluteSize, Vector2.new(150, 300))
end, { covers = { "UIAspectRatioConstraint.AspectRatio" } })

Case("UIAspectRatioConstraint", "the default of 1 (1:1)", function()
	Eq(Instance.new("UIAspectRatioConstraint").AspectRatio, 1)
end, { covers = { "UIAspectRatioConstraint.AspectRatio" } })

Case("AspectType.FitWithinMaxSize", "The object will be the maximum size possible within its own GuiBase2d.AbsoluteSize", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 300) }, Gui)
	local A = New("Frame", { Size = UDim2.fromOffset(200, 80) }, Box)
	New("UIAspectRatioConstraint", { AspectRatio = 1, AspectType = Enum.AspectType.FitWithinMaxSize }, A)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(80, 80))
end)

Case("AspectType.ScaleWithParentSize", "The object's maximum size will be the size of the parent while still maintaining the aspect ratio", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 300) }, Gui)
	local A = New("Frame", { Size = UDim2.fromOffset(900, 900) }, Box)
	New("UIAspectRatioConstraint", { AspectRatio = 1, AspectType = Enum.AspectType.ScaleWithParentSize }, A)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(300, 300))
end)

-- The names of Want that are drawn, in drawing order
local function Drawn(Want)
	local Names = {}
	for _, Name in Order() do
		if table.find(Want, Name) then
			table.insert(Names, Name)
		end
	end
	return table.concat(Names, " ")
end

local Dot = UDim2.fromOffset(9, 9)

Case("LayerCollector.ZIndexBehavior", "With ZIndexBehavior.Sibling (default), children always render above their parents, and the GuiObject.ZIndex is used to decide the order in which children of a single UI object will render over each other", function(Gui)
	local A = New("Frame", { Name = "A", ZIndex = 5, Size = Dot }, Gui)
	New("Frame", { Name = "AChild", ZIndex = -3, Size = Dot }, A)
	New("Frame", { Name = "B", ZIndex = 2, Size = Dot }, Gui)
	Frames()
	Eq(Drawn({ "A", "AChild", "B" }), "B A AChild")
end)

Case("LayerCollector.ZIndexBehavior", "ZIndexBehavior.Global sorts all descendants according to the GuiObject.ZIndex, then breaks ties using the hierarchy order", function(Gui)
	Gui.ZIndexBehavior = Enum.ZIndexBehavior.Global
	local A = New("Frame", { Name = "A", ZIndex = 5, Size = Dot }, Gui)
	New("Frame", { Name = "AChild", ZIndex = 1, Size = Dot }, A)
	local B = New("Frame", { Name = "B", ZIndex = 2, Size = Dot }, Gui)
	New("Frame", { Name = "BChild", ZIndex = 2, Size = Dot }, B)
	Frames()
	Eq(Drawn({ "A", "AChild", "B", "BChild" }), "AChild B BChild A")
end)

Case("ScreenGui.DisplayOrder", "Those with a higher ScreenGui.DisplayOrder will be drawn on top of those with a lower value", function(Gui)
	Gui.DisplayOrder = 10
	local Other = New("ScreenGui", { DisplayOrder = 5 }, PlayerGui)
	New("Frame", { Name = "Top", Size = Dot }, Gui)
	New("Frame", { Name = "Under", ZIndex = 99, Size = Dot }, Other)
	Frames()
	local Got = Drawn({ "Top", "Under" })
	Other:Destroy()
	Eq(Got, "Under Top")
end)

Case("LayerCollector.Enabled", "When false, the UI contents will not render, process user input, or update in response to changes", function(Gui)
	local A = New("TextButton", { Name = "Off", Size = UDim2.fromOffset(50, 50) }, Gui)
	Frames()
	local X, Y = Centre(A)
	local Fired = Log(A.Activated, {})
	Gui.Enabled = false
	Frames()
	Eq(Drawn({ "Off" }), "", "drawn")
	Click(X, Y)
	Eq(#Fired, 0, "clicks")
end)

Case("GuiObject.ClipsDescendants", "determines if the GuiObject will clip (make invisible) any portion of descendant GUI elements that would otherwise render outside the bounds of the rectangle", function(Gui)
	local A = New("Frame", { ClipsDescendants = true, Size = UDim2.fromOffset(100, 100) }, Gui)
	local B = New("TextButton", { Position = UDim2.fromOffset(50, 0), Size = UDim2.fromOffset(100, 50) }, A)
	Frames()
	local Origin = A.AbsolutePosition + (GuiService:GetGuiInset())
	Is(table.find(HitAt(Origin.X + 75, Origin.Y + 20), B), "inside")
	Is(not table.find(HitAt(Origin.X + 125, Origin.Y + 20), B), "outside")
end)
