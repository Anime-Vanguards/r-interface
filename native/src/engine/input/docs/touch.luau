-- A touch device

local function Swipe(X, Y, ByX, ByY)
	for Step = 0, 8 do
		Send({ type = if Step == 0 then "down" else "move", x = X + ByX * Step / 8, y = Y + ByY * Step / 8, button = 1, finger = 0 })
		Frames()
	end
	Send({ type = "up", x = X + ByX, y = Y + ByY, button = 1, finger = 0 })
	Frames(2)
end

Case("UIPageLayout.TouchInputEnabled", "When set to true, touch-based swipe gestures navigate between pages", function(Gui)
	for Name, Way in { Horizontal = Vector2.new(-150, 0), Vertical = Vector2.new(0, -150) } do
		local Box = New("Frame", { Position = UDim2.fromOffset(200, 150), Size = UDim2.fromOffset(400, 300), ClipsDescendants = true }, Gui)
		local Layout = New("UIPageLayout", { Animated = false, SortOrder = Enum.SortOrder.LayoutOrder, FillDirection = (Enum :: any).FillDirection[Name] }, Box)
		local Made = {}
		for I = 1, 3 do
			Made[I] = New("Frame", { LayoutOrder = I, Size = UDim2.fromScale(1, 1) }, Box)
		end
		Frames(2)
		local X, Y = Centre(Box)
		Swipe(X, Y, Way.X, Way.Y)
		Eq(Layout.CurrentPage, Made[2], Name .. " on")
		Swipe(X, Y, -Way.X, -Way.Y)
		Eq(Layout.CurrentPage, Made[1], Name .. " back")
		Layout.TouchInputEnabled = false
		Swipe(X, Y, Way.X, Way.Y)
		Eq(Layout.CurrentPage, Made[1], Name .. " disabled")
		Box:Destroy()
	end
end)

Case("GuiButton.Activated", "touch release is detected on mobile", function(Gui)
	local A = New("TextButton", { Position = UDim2.fromOffset(200, 150), Size = UDim2.fromOffset(100, 50) }, Gui)
	Frames()
	local Fired = Log(A.Activated, {})
	local X, Y = Centre(A)
	Send({ type = "down", x = X, y = Y, button = 1, finger = 0 })
	Frames()
	Eq(#Fired, 0, "pressed")
	Send({ type = "up", x = X, y = Y, button = 1, finger = 0 })
	Frames()
	Eq(#Fired, 1, "released")
	Eq(Fired[1][1].UserInputType, Enum.UserInputType.Touch)
end)
