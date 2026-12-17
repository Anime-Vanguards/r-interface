-- A touch device: ScrollingFrame members and enums with no case elsewhere (elastic scrolling is a touch behaviour)
-- A case named "<member> (default)" checks only the member's default value: it counts as a documented case but not as
-- a case for the member, whose behaviour it does not show
local Scroll = "ScrollingFrame"

-- A 200 x 100 ScrollingFrame at (100, 100) with 10 px bars and a 10 x 10 frame at its canvas's top left
local function Scroller(Gui, Props)
	local A = New(Scroll, { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(200, 100), ScrollBarThickness = 10, BorderSizePixel = 0 }, nil)
	for Name, Value in Props do
		A[Name] = Value
	end
	A.Parent = Gui
	local Corner = New("Frame", { Name = "Corner", Size = UDim2.fromOffset(10, 10) }, A)
	Frames(2)
	return A, Corner
end

-- A finger put down at the frame's centre and moved by (ByX, ByY) in 8 steps, still down
local function Drag(A, ByX, ByY)
	local X, Y = Centre(A)
	for Step = 0, 8 do
		Send({ type = if Step == 0 then "down" else "move", x = X + ByX * Step / 8, y = Y + ByY * Step / 8, button = 1, finger = 0 })
		Frames()
	end
	return X + ByX, Y + ByY
end

local function Lift(X, Y)
	Send({ type = "up", x = X, y = Y, button = 1, finger = 0 })
	Frames()
end

-- Where the canvas's top left is, from the frame's top left
local function Shift(A, Corner)
	return Corner.AbsolutePosition - A.AbsolutePosition
end

Case("ScrollingFrame.AutomaticCanvasSize", "When this property is set to an Enum.AutomaticSize value other than None, AbsoluteCanvasSize may resize depending on its child content", function(Gui)
	-- (the axes it sizes: X, Y or both; None keeps CanvasSize)
	local Want = { None = { 250, 150 }, X = { 500, nil }, Y = { nil, 300 }, XY = { 500, 300 } }
	for Name, Size in Want do
		local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(250, 150), AutomaticCanvasSize = Enum.AutomaticSize[Name] })
		New("Frame", { Size = UDim2.fromOffset(500, 300) }, A)
		Frames()
		if Size[1] then
			Near(A.AbsoluteCanvasSize.X, Size[1], Name .. " width")
		end
		if Size[2] then
			Near(A.AbsoluteCanvasSize.Y, Size[2], Name .. " height")
		end
		A:Destroy()
	end
end, { covers = { "ScrollingFrame.AbsoluteCanvasSize", "Enum.AutomaticSize.'Y'" } })

Case("ScrollingFrame.TopImageContent (default)", "Defaults to the built-in scroll bar top cap texture (rbxasset://textures/ui/Scroll/scroll-top.png)", function()
	Eq(Instance.new(Scroll).TopImageContent.Uri, "rbxasset://textures/ui/Scroll/scroll-top.png")
end)

Case("ScrollingFrame:GetScrollVelocity", "Returns a Vector2 representing the current inertial scroll velocity after the user stops their input, for example lifts their finger... or (0, 0) if the frame is not coasting", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 2000) })
	Eq(A:GetScrollVelocity(), Vector2.zero, "at rest")
	Lift(Drag(A, 0, -40))
	Is(A:GetScrollVelocity().Magnitude > 0, "coasting after the finger lifts")
	Frames(300)
	Eq(A:GetScrollVelocity(), Vector2.zero, "once it stops")
end)

-- The canvas position while a finger drags a 500 x 300 canvas up and to the left by (ByX, ByY)
local function Dragged(Gui, Direction, ByX, ByY)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(500, 300), ScrollingDirection = Direction, ElasticBehavior = Enum.ElasticBehavior.Never })
	local X, Y = Drag(A, ByX, ByY)
	local Got = A.CanvasPosition
	Lift(X, Y)
	Frames(120)
	return Got
end

Case("Enum.ScrollingDirection.X", "The canvas can only be scrolled along the X axis", function(Gui)
	local Got = Dragged(Gui, Enum.ScrollingDirection.X, -60, -40)
	Is(Got.X > 0, "scrolled along X, to " .. tostring(Got))
	Eq(Got.Y, 0, "Y")
end, { covers = { "ScrollingFrame.ScrollingDirection" } })

Case("Enum.ScrollingDirection.'Y'", "The canvas can only be scrolled along the Y axis", function(Gui)
	local Got = Dragged(Gui, Enum.ScrollingDirection.Y, -40, -60)
	Is(Got.Y > 0, "scrolled along Y, to " .. tostring(Got))
	Eq(Got.X, 0, "X")
end, { covers = { "ScrollingFrame.ScrollingDirection" } })

Case("Enum.ScrollingDirection.XY", "The canvas can be scrolled along both the X and Y axes", function(Gui)
	local Got = Dragged(Gui, Enum.ScrollingDirection.XY, -60, -40)
	Is(Got.X > 0 and Got.Y > 0, "scrolled along both, to " .. tostring(Got))
end, { covers = { "ScrollingFrame.ScrollingDirection" } })

-- How far the canvas's top left has moved past the frame's top while a finger drags down 60 px; Size is the canvas height
local function Pulled(Gui, Behavior, Size)
	local A, Corner = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, Size), ElasticBehavior = Behavior })
	local X, Y = Drag(A, 0, 60)
	local Got = Shift(A, Corner).Y
	Lift(X, Y)
	Frames(120)
	local Rest = Shift(A, Corner).Y
	A:Destroy()
	return Got, Rest
end

local E = Enum.ElasticBehavior

Case("Enum.ElasticBehavior.WhenScrollable", "Scrolling is elastic when there is content to be scrolled to", function(Gui)
	local Got, Rest = Pulled(Gui, E.WhenScrollable, 300)
	Is(Got > 0, "pulled past the top of a canvas that scrolls, by " .. Got)
	Near(Rest, 0, "back at rest")
	Got = Pulled(Gui, E.WhenScrollable, 0)
	Near(Got, 0, "a canvas that fits stays")
end, { covers = { "ScrollingFrame.ElasticBehavior" } })

Case("Enum.ElasticBehavior.Always", "Scrolling is always elastic, even when there isn't content available to scroll to", function(Gui)
	local Got, Rest = Pulled(Gui, E.Always, 0)
	Is(Got > 0, "pulled past the top of a canvas that fits, by " .. Got)
	Near(Rest, 0, "back at rest")
end, { covers = { "ScrollingFrame.ElasticBehavior" }, known = "r-interface doesn't pull a canvas that fits: it stays at the top under Always" })

Case("Enum.ElasticBehavior.Never", "Scrolling is never elastic and the canvas will never scroll beyond its bounds", function(Gui)
	local Got = Pulled(Gui, E.Never, 300)
	Near(Got, 0, "pulled at the top")
	local A, Corner = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300), ElasticBehavior = E.Never })
	A.CanvasPosition = Vector2.new(0, 200)
	Frames()
	local X, Y = Drag(A, 0, -60)
	local End = Shift(A, Corner).Y
	Lift(X, Y)
	Near(End, -200, "pushed at the bottom")
end, { covers = { "ScrollingFrame.ElasticBehavior" } })

Case("Enum.VerticalScrollBarPosition.Right", "Right side of the ScrollingFrame", function(Gui)
	local A = Scroller(Gui, { CanvasSize = UDim2.fromOffset(0, 300), VerticalScrollBarInset = Enum.ScrollBarInset.Always, VerticalScrollBarPosition = Enum.VerticalScrollBarPosition.Right })
	local B = New("Frame", { Size = UDim2.new(1, 0, 0, 10) }, A)
	Frames()
	Near(B.AbsolutePosition.X - A.AbsolutePosition.X, 0, "the canvas starts at the left edge")
	Near(B.AbsoluteSize.X, 190, "and gives up the right 10 px")
end, { covers = { "ScrollingFrame.VerticalScrollBarPosition", "ScrollingFrame.VerticalScrollBarInset" } })
