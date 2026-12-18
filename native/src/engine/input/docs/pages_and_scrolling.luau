local Page, Scroll = "UIPageLayout", "ScrollingFrame"
local H, V = Enum.FillDirection.Horizontal, Enum.FillDirection.Vertical

-- A 200 x 100 clipping box of full-size pages under a UIPageLayout
local function Pages(Gui, Count, Props)
	local Box = New("Frame", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(200, 100), ClipsDescendants = true }, Gui)
	local Layout = New(Page, { SortOrder = Enum.SortOrder.LayoutOrder, FillDirection = H }, nil)
	for Name, Value in Props or {} do
		Layout[Name] = Value
	end
	Layout.Parent = Box
	local Made = {}
	for I = 1, Count do
		Made[I] = New("Frame", { Name = "Page" .. I, LayoutOrder = I, Size = UDim2.fromScale(1, 1) }, Box)
	end
	Frames(2)
	return Layout, Made, Box
end

Case(Page, "Animated defaults to true; Circular defaults to false; EasingDirection.Out; EasingStyle.Back; GamepadInputEnabled, ScrollWheelInputEnabled and TouchInputEnabled default to true; TweenTime defaults to 1", function()
	local A = Instance.new(Page)
	Eq(A.Animated, true, "Animated")
	Eq(A.Circular, false, "Circular")
	Eq(A.EasingDirection, Enum.EasingDirection.Out, "EasingDirection")
	Eq(A.EasingStyle, Enum.EasingStyle.Back, "EasingStyle")
	Eq(A.GamepadInputEnabled, true, "GamepadInputEnabled")
	Eq(A.ScrollWheelInputEnabled, true, "ScrollWheelInputEnabled")
	Eq(A.TouchInputEnabled, true, "TouchInputEnabled")
	Eq(A.TweenTime, 1, "TweenTime")
end, { covers = { "UIPageLayout.Animated", "UIPageLayout.Circular", "UIPageLayout.EasingDirection", "UIPageLayout.EasingStyle", "UIPageLayout.GamepadInputEnabled", "UIPageLayout.ScrollWheelInputEnabled", "UIPageLayout.TouchInputEnabled", "UIPageLayout.TweenTime" } })

Case("UIPageLayout.CurrentPage", "If no page has been explicitly navigated to, it defaults to the first visible GuiObject sibling in layout order", function(Gui)
	local Layout, Made = Pages(Gui, 3)
	Eq(Layout.CurrentPage, Made[1])
	local Other, Hidden = Pages(Gui, 0), nil
	Hidden = New("Frame", { LayoutOrder = 1, Visible = false }, Other.Parent)
	local Shown = New("Frame", { LayoutOrder = 2 }, Other.Parent)
	Frames(2)
	Eq(Other.CurrentPage, Shown, "with the first one hidden (" .. Hidden.Name .. ")")
end)

Case("UIPageLayout.Animated", "When set to false, page transitions are instantaneous", function(Gui)
	local Layout, Made, Box = Pages(Gui, 3, { Animated = false })
	Layout:Next()
	Frames()
	Eq(Layout.CurrentPage, Made[2])
	Near(Made[2].AbsolutePosition, Box.AbsolutePosition)
	Near(Made[1].AbsolutePosition, Box.AbsolutePosition - Vector2.new(200, 0))
end)

Case("UIPageLayout.Next", "If the current page is already the last page and UIPageLayout.Circular is false, this method does nothing. If UIPageLayout.Circular is true, it wraps from the last page to the first", function(Gui)
	local Layout, Made = Pages(Gui, 2, { Animated = false })
	Layout:Next()
	Layout:Next()
	Eq(Layout.CurrentPage, Made[2], "stops")
	Layout.Circular = true
	Layout:Next()
	Eq(Layout.CurrentPage, Made[1], "wraps")
end)

Case("UIPageLayout.Previous", "If the current page is already the first page and UIPageLayout.Circular is false, this method does nothing. If UIPageLayout.Circular is true, it wraps from the first page to the last", function(Gui)
	local Layout, Made = Pages(Gui, 3, { Animated = false })
	Layout:Previous()
	Eq(Layout.CurrentPage, Made[1], "stops")
	Layout.Circular = true
	Layout:Previous()
	Eq(Layout.CurrentPage, Made[3], "wraps")
end)

Case("UIPageLayout.JumpTo", "Sets UIPageLayout.CurrentPage to the target and animates the transition; passing nil or an instance that is not part of the layout throws an error", function(Gui)
	local Layout, Made = Pages(Gui, 3)
	Layout:JumpTo(Made[3])
	Eq(Layout.CurrentPage, Made[3])
	Is(not pcall(Layout.JumpTo, Layout, nil), "nil throws")
	local Outside = New("Frame", {}, Gui)
	Is(not pcall(Layout.JumpTo, Layout, Outside), "a frame outside the layout throws")
end)

Case("UIPageLayout.JumpToIndex", "Navigates to the page at the given zero-based index in layout order. Out-of-bounds indices are wrapped modulo the page count", function(Gui)
	local Layout, Made = Pages(Gui, 3, { Animated = false })
	for Index, Want in { [0] = 1, [2] = 3, [4] = 2, [3] = 1 } do
		Layout:JumpToIndex(Index)
		Eq(Layout.CurrentPage, Made[Want], "index " .. Index)
	end
end)

Case("UIPageLayout.TweenTime", "The duration, in seconds, of the animated transition. The value is clamped to a minimum of 0.01", function(Gui)
	local Layout, Made, Box = Pages(Gui, 2, { TweenTime = 0.5, EasingStyle = Enum.EasingStyle.Linear })
	Layout:Next()
	Frames(15)
	local Gone = (Made[2].AbsolutePosition - Box.AbsolutePosition).X
	Is(Gone > 60 and Gone < 140, "halfway at half the time, at " .. Gone)
	Frames(20)
	Near(Made[2].AbsolutePosition, Box.AbsolutePosition)
	Layout.TweenTime = 0
	Near(Layout.TweenTime, 0.01, "minimum", 1e-6)
	Layout.TweenTime = -5
	Near(Layout.TweenTime, 0.01, "negative", 1e-6)
end)

Case("UIPageLayout.EasingStyle", "Assigning EasingStyle.Bezier or EasingStyle.Spring emits a warning and leaves this property unchanged", function()
	local A = Instance.new(Page)
	for _, Name in { "Bezier", "Spring" } do
		local Ok, Style = pcall(function()
			return Enum.EasingStyle[Name]
		end)
		if Ok then
			pcall(function()
				A.EasingStyle = Style
			end)
			Eq(A.EasingStyle, Enum.EasingStyle.Back, Name)
		end
	end
end)

Case("UIPageLayout.Padding", "Determines the amount that pages are separated from each other by", function(Gui)
	local _, Made = Pages(Gui, 2, { Padding = UDim.new(0.1, 5) })
	Near(Made[2].AbsolutePosition.X - Made[1].AbsolutePosition.X, 225)
end)

Case("UIPageLayout.ScrollWheelInputEnabled", "Scrolling up moves to the previous page and scrolling down moves to the next page", function(Gui)
	local Layout, Made, Box = Pages(Gui, 3, { Animated = false })
	local X, Y = Centre(Box)
	Move(X, Y)
	Send({ type = "wheel", x = X, y = Y, notches = -1 })
	Frames(2)
	Eq(Layout.CurrentPage, Made[2], "down")
	Send({ type = "wheel", x = X, y = Y, notches = 1 })
	Frames(2)
	Eq(Layout.CurrentPage, Made[1], "up")
	Layout.ScrollWheelInputEnabled = false
	Send({ type = "wheel", x = X, y = Y, notches = -1 })
	Frames(2)
	Eq(Layout.CurrentPage, Made[1], "disabled")
end)

Case("UIPageLayout.GamepadInputEnabled", "the L1 and R1 bumper buttons advance to the previous and next page respectively. When false, gamepad input does not interact with the layout", function(Gui)
	local Layout, Made = Pages(Gui, 3, { Animated = false })
	Press("ButtonR1")
	Eq(Layout.CurrentPage, Made[2], "R1")
	Press("ButtonL1")
	Eq(Layout.CurrentPage, Made[1], "L1")
	Layout.GamepadInputEnabled = false
	Press("ButtonR1")
	Eq(Layout.CurrentPage, Made[1], "disabled")
end)

Case("UIPageLayout.GamepadInputEnabled", "the layout overrides sibling NextSelectionLeft and NextSelectionRight (for horizontal fill direction) so that gamepad directional navigation moves between pages", function(Gui)
	local Layout, Made = Pages(Gui, 3, { Animated = false })
	for _, Sibling in Made do
		Sibling.Selectable = true
	end
	GuiService.SelectedObject = Made[1]
	Frames()
	Press("DPadRight")
	Eq(Layout.CurrentPage, Made[2], "page")
	Eq(GuiService.SelectedObject, Made[2], "selection")
	Press("DPadLeft")
	Eq(Layout.CurrentPage, Made[1], "back")
end)

Case("UIPageLayout.PageEnter", "Fires when a sibling page's bounding rect begins intersecting the parent's clip region... PageLeave fires when [it] stops intersecting the parent's clip region", function(Gui)
	local Layout, Made = Pages(Gui, 3, { Animated = false })
	local Enter, Leave = Log(Layout.PageEnter, {}), Log(Layout.PageLeave, {})
	Layout:Next()
	Frames(2)
	Eq(#Enter, 1, "enters")
	Eq(Enter[1][1], Made[2], "entered")
	Eq(#Leave, 1, "leaves")
	Eq(Leave[1][1], Made[1], "left")
end)

Case("UIPageLayout.Stopped", "Fires when a page-navigation animation reaches its target... The currentPage parameter is the GuiObject now displayed", function(Gui)
	local Layout, Made = Pages(Gui, 3, { TweenTime = 0.2 })
	local Stopped = Log(Layout.Stopped, {})
	Layout:Next()
	Frames(5)
	Eq(#Stopped, 0, "under way")
	Frames(15)
	Eq(#Stopped, 1, "at rest")
	Eq(Stopped[1][1], Made[2])
end)

Case("UIPageLayout.Stopped", "This event does not fire for programmatic transitions made while UIPageLayout.Animated is false", function(Gui)
	local Layout = Pages(Gui, 3, { Animated = false })
	local Stopped = Log(Layout.Stopped, {})
	Layout:Next()
	Frames(5)
	Eq(#Stopped, 0)
end)

Case("UIPageLayout.Circular", "Animated transitions take the shortest rotational path around the wrap boundary", function(Gui)
	local Layout, Made, Box = Pages(Gui, 4, { Circular = true, TweenTime = 0.5, EasingStyle = Enum.EasingStyle.Linear })
	Layout:Previous()
	Frames(12)
	Eq(Layout.CurrentPage, Made[4])
	local Gone = (Made[4].AbsolutePosition - Box.AbsolutePosition).X
	Is(Gone < 0 and Gone > -200, "the last page comes in from the left, at " .. Gone)
end)

Case("UIPageLayout", "FillDirection.Vertical puts pages in a single column", function(Gui)
	local _, Made = Pages(Gui, 2, { FillDirection = V })
	Near(Made[2].AbsolutePosition - Made[1].AbsolutePosition, Vector2.new(0, 100))
end, { covers = { "UIGridStyleLayout.FillDirection", "Enum.FillDirection.Vertical" } })

local function Scroller(Gui, Props)
	local A = New(Scroll, { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(200, 100), ScrollBarThickness = 10, BorderSizePixel = 0 }, nil)
	for Name, Value in Props do
		A[Name] = Value
	end
	A.Parent = Gui
	Frames(2)
	return A
end

Case(Scroll, "Defaults to ElasticBehavior.WhenScrollable, ScrollBarInset.None, ScrollingDirection.XY and VerticalScrollBarPosition.Right", function()
	local A = Instance.new(Scroll)
	Eq(A.ElasticBehavior, Enum.ElasticBehavior.WhenScrollable)
	Eq(A.HorizontalScrollBarInset, Enum.ScrollBarInset.None)
	Eq(A.VerticalScrollBarInset, Enum.ScrollBarInset.None)
	Eq(A.ScrollingDirection, Enum.ScrollingDirection.XY)
	Eq(A.VerticalScrollBarPosition, Enum.VerticalScrollBarPosition.Right)
	Eq(A.TopImage, "rbxasset://textures/ui/Scroll/scroll-top.png")
end, { covers = { "ScrollingFrame.ElasticBehavior", "ScrollingFrame.HorizontalScrollBarInset", "ScrollingFrame.VerticalScrollBarInset", "ScrollingFrame.ScrollingDirection", "ScrollingFrame.VerticalScrollBarPosition" } })

Case("ScrollingFrame.AbsoluteWindowSize", "the frame's GuiBase2d.AbsoluteSize minus the space occupied by any currently visible scroll bar gutters. If no scroll bars are visible, this equals the frame's absolute size", function(Gui)
	local Inset = Enum.ScrollBarInset.ScrollBar
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300), VerticalScrollBarInset = Inset, HorizontalScrollBarInset = Inset })
	Near(A.AbsoluteWindowSize, Vector2.new(190, 100), "vertical bar")
	A.CanvasSize = UDim2.fromOffset(300, 300)
	Frames()
	Near(A.AbsoluteWindowSize, Vector2.new(190, 90), "both bars")
	A.CanvasSize = UDim2.new()
	Frames()
	Near(A.AbsoluteWindowSize, Vector2.new(200, 100), "none")
end)

Case("ScrollBarInset", "None: The canvas will never be inset; ScrollBar: only if the respective scroll bar is showing; Always: regardless of whether that scroll bar is showing", function(Gui)
	for Name, Want in { None = { 200, 200 }, ScrollBar = { 190, 200 }, Always = { 190, 190 } } do
		local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300), VerticalScrollBarInset = Enum.ScrollBarInset[Name] })
		local B = New("Frame", { Size = UDim2.new(1, 0, 0, 10) }, A)
		Frames()
		Near(B.AbsoluteSize.X, Want[1], Name .. " with a bar")
		A.CanvasSize = UDim2.new()
		Frames()
		Near(B.AbsoluteSize.X, Want[2], Name .. " without a bar")
	end
end, { covers = { "ScrollingFrame.VerticalScrollBarInset", "Enum.ScrollBarInset.None", "Enum.ScrollBarInset.ScrollBar", "Enum.ScrollBarInset.Always" } })

Case("ScrollingFrame.HorizontalScrollBarInset", "this inset reduces the canvas height", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(300, 0), HorizontalScrollBarInset = Enum.ScrollBarInset.Always })
	local B = New("Frame", { Size = UDim2.fromScale(0.1, 1) }, A)
	Frames()
	Near(B.AbsoluteSize.Y, 90)
end)

Case("VerticalScrollBarPosition.Left", "Left side of the ScrollingFrame", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300), VerticalScrollBarInset = Enum.ScrollBarInset.Always, VerticalScrollBarPosition = Enum.VerticalScrollBarPosition.Left })
	local B = New("Frame", { Size = UDim2.new(1, 0, 0, 10) }, A)
	Frames()
	Near(B.AbsolutePosition.X - A.AbsolutePosition.X, 10)
end)

Case("ScrollingFrame.AbsoluteCanvasSize", "set to the maximum of the CanvasSize property and the size of the children if AutomaticCanvasSize is set to something other than None", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 150), AutomaticCanvasSize = Enum.AutomaticSize.Y })
	local B = New("Frame", { Position = UDim2.fromOffset(0, 50), Size = UDim2.fromOffset(20, 350) }, A)
	Frames()
	Near(A.AbsoluteCanvasSize.Y, 400, "children")
	B.Size = UDim2.fromOffset(20, 20)
	Frames()
	Near(A.AbsoluteCanvasSize.Y, 150, "CanvasSize")
end)

Case("ScrollingFrame.CanvasPosition", "Reflects the current positional offset of the canvas within the frame, in pixels", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300) })
	local B = New("Frame", { Size = UDim2.fromOffset(10, 10) }, A)
	A.CanvasPosition = Vector2.new(0, 60)
	Frames()
	Near(B.AbsolutePosition, A.AbsolutePosition - Vector2.new(0, 60))
end)

local function Wheel(A, Notches)
	local X, Y = Centre(A)
	Move(X, Y)
	Send({ type = "wheel", x = X, y = Y, notches = Notches })
	Frames(60)
end

Case("ui/scrolling-frames", "The frame's CanvasSize is taller than its overall height... Vertical scrolling is enabled", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300) })
	Wheel(A, -1)
	Is(A.CanvasPosition.Y > 0, "scrolled")
	Wheel(A, -50)
	Near(A.CanvasPosition.Y, 200, "to its end")
	local B = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 100), Position = UDim2.fromOffset(400, 100) })
	Wheel(B, -1)
	Eq(B.CanvasPosition, Vector2.zero, "a canvas that fits")
end, { covers = { "ScrollingFrame.CanvasSize" } })

-- "No scroll bars will be rendered" is about drawing: the bars keep their room in the layout (Studio 0.751, recording
-- ui-layout/scrolling-disabled/2026-12-18-010304-c7fc35: a disabled frame's window is as an enabled one's, under every inset)
Case("ScrollingFrame.ScrollingEnabled", "Determines whether scrolling is allowed on the frame. If false, no scroll bars will be rendered", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300), ScrollingEnabled = false, VerticalScrollBarInset = Enum.ScrollBarInset.ScrollBar })
	Wheel(A, -2)
	Eq(A.CanvasPosition, Vector2.zero)
	Near(A.AbsoluteWindowSize, Vector2.new(190, 100), "the bar's room stays")
	local Pixel = Draw(Gui)
	Drawn(Pixel(A, 195, 50), Pixel(A, 100, 50), "no bar where it would be")
end, { draw = true })

Case("ScrollingFrame.ScrollingDirection", "If scrolling is disallowed in a direction, the associated scroll bar will not appear", function(Gui)
	local Inset = Enum.ScrollBarInset.ScrollBar
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(500, 300), ScrollingDirection = Enum.ScrollingDirection.X, VerticalScrollBarInset = Inset, HorizontalScrollBarInset = Inset })
	Near(A.AbsoluteWindowSize, Vector2.new(200, 90), "X")
	A.ScrollingDirection = Enum.ScrollingDirection.Y
	Frames()
	Near(A.AbsoluteWindowSize, Vector2.new(190, 100), "Y")
	Wheel(A, -2)
	Is(A.CanvasPosition.Y > 0 and A.CanvasPosition.X == 0, "scrolls along Y alone")
end)

Case("ScrollingFrame.ScrollBarThickness", "If set to 0, no scroll bars are rendered", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300), ScrollBarThickness = 0, VerticalScrollBarInset = Enum.ScrollBarInset.Always })
	Near(A.AbsoluteWindowSize, Vector2.new(200, 100))
end)

Case("ui/scrolling-frames", "The frame's scroll bars reflect the current canvas position and provide automatic drag-to-scroll interactivity", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 400) })
	local Origin = A.AbsolutePosition + (GuiService:GetGuiInset())
	Move(Origin.X + 195, Origin.Y + 10)
	Down(Origin.X + 195, Origin.Y + 10)
	Move(Origin.X + 195, Origin.Y + 85)
	Up(Origin.X + 195, Origin.Y + 85)
	Frames(5)
	Near(A.CanvasPosition.Y, 300, "the bar's whole way is the canvas's whole way", 12)
end, { covers = { "ScrollingFrame.CanvasPosition" } })

Case("ScrollingFrame.ResetScrollVelocity", "Resets the inertial scroll velocity of the ScrollingFrame to 0 on both axes", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300) })
	Eq(A:GetScrollVelocity(), Vector2.zero, "at rest")
	A:ResetScrollVelocity()
	Eq(A:GetScrollVelocity(), Vector2.zero, "after a reset")
end)
