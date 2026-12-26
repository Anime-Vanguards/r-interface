-- r-interface compare --viewport 1500x900 --time 0.3 --background 0,0,0
-- What an unturned object draws past its own rect (UIStroke, UIShadow, border, overflowing text, children) when that rect lies
-- outside a clipping parent by Off px, touches its edge (0) or reaches into it (below 0)
return function(Target)
	local White = Color3.new(1, 1, 1)
	local function Shape(Parent, Name, X, Y, W, H, Extra)
		local Object = Instance.new(if Extra == "Text" or Extra == "Glow" then "TextLabel" else "Frame")
		Object.Name = Name
		Object.BorderSizePixel = 0
		Object.BackgroundColor3 = White
		Object.Size = UDim2.fromOffset(W, H)
		Object.Position = UDim2.fromOffset(X, Y)
		if Extra == "Stroke" then
			local Stroke = Instance.new("UIStroke")
			Stroke.Thickness = 10
			Stroke.Color = White
			Stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
			Stroke.Parent = Object
		elseif Extra == "Shadow" then
			local Shadow = Instance.new("UIShadow")
			Shadow.Spread = UDim2.fromOffset(10, 10)
			Shadow.Offset = UDim2.fromOffset(0, 0)
			Shadow.Color = White
			Shadow.Transparency = 0
			Shadow.BlurRadius = UDim.new(0, 0)
			Shadow.Parent = Object
		elseif Extra == "Border" then
			Object.BorderSizePixel = 10
			Object.BorderColor3 = White
		elseif Extra == "Text" then
			Object.BackgroundTransparency = 1
			-- (one letter that is taller and wider than every object here)
			Object.Text = "H"
			Object.TextSize = 60
			Object.TextColor3 = White
		elseif Extra == "Child" then
			local Child = Instance.new("Frame")
			Child.Name = Name .. " child"
			Child.BorderSizePixel = 0
			Child.BackgroundColor3 = White
			Child.Size = UDim2.fromOffset(W + 20, H + 20)
			Child.Position = UDim2.fromOffset(-10, -10)
			Child.Parent = Object
		end
		Object.Parent = Parent
		return Object
	end
	local function Window(Name, Kind, X, Y, W, H)
		local Object = Instance.new(Kind)
		Object.Name = Name
		Object.BackgroundTransparency = 1
		Object.BorderSizePixel = 0
		Object.Position = UDim2.fromOffset(X, Y)
		Object.Size = UDim2.fromOffset(W, H)
		Object.ClipsDescendants = true
		if Kind == "ScrollingFrame" then
			Object.ScrollBarThickness = 0
			Object.CanvasSize = UDim2.fromOffset(W, 1000)
			Object.CanvasPosition = Vector2.new(0, 100)
		end
		Object.Parent = Target
		return Object
	end
	-- each kind above its window's top edge by Off
	for Row, Extra in { "Stroke", "Shadow", "Border", "Text", "Child" } do
		local Clip = Window("Clip" .. Extra, "Frame", 10, 80 + (Row - 1) * 60, 840, 40)
		for Index, Off in { 5, 1, 0.5, 0.2, 0, -0.2, -0.5, -1 } do
			Shape(Clip, `{Extra} {Off}`, 20 + (Index - 1) * 100, -20 - Off, 60, 20, Extra)
		end
	end
	-- the same at the left, right and bottom edge
	for Row, Extra in { "Stroke", "Shadow", "Border", "Text" } do
		for Index, Off in { 1, 0, -1 } do
			local Clip = Window("Sides", "Frame", 900 + (Index - 1) * 150, 80 + (Row - 1) * 100, 120, 80)
			Shape(Clip, `{Extra} left {Off}`, -30 - Off, 10, 30, 20, Extra)
			Shape(Clip, `{Extra} right {Off}`, 120 + Off, 10, 30, 20, Extra)
			Shape(Clip, `{Extra} bottom {Off}`, 45, 80 + Off, 30, 20, Extra)
		end
	end
	-- other windows
	for Row, Kind in { "ScrollingFrame", "CanvasGroup" } do
		for Index, Off in { 1, 0, -1 } do
			local Clip = Window(Kind, Kind, 10 + (Index - 1) * 260, 400 + (Row - 1) * 70, 240, 50)
			local Top = if Kind == "ScrollingFrame" then 100 else 0
			for Column, Extra in { "Stroke", "Shadow", "Text" } do
				Shape(Clip, `{Kind} {Extra} {Off}`, 20 + (Column - 1) * 75, Top - 20 - Off, 50, 20, Extra)
			end
		end
	end
	-- objects without a size, inside, on the edge of and outside a window
	for Row, Extra in { "Stroke", "Shadow", "Text" } do
		local Clip = Window("Empty", "Frame", 10, 560 + (Row - 1) * 60, 840, 40)
		for Index, Size in { { 0, 0 }, { 0, 20 }, { 60, 0 } } do
			for Column, Y in { 15, 0, -3 } do
				Shape(Clip, `Empty{Extra} {Size[1]}x{Size[2]} at {Y}`, 50 + ((Index - 1) * 3 + Column - 1) * 90, Y, Size[1], Size[2], Extra)
			end
		end
	end
	-- a window inside a window: the object is in the inner one's rect, but that part is cut by the outer one
	local Outer = Window("Outer", "Frame", 10, 760, 400, 100)
	local Inner = Instance.new("Frame")
	Inner.Name = "Inner"
	Inner.BackgroundTransparency = 1
	Inner.ClipsDescendants = true
	Inner.Position = UDim2.fromOffset(20, -50)
	Inner.Size = UDim2.fromOffset(300, 100)
	Inner.Parent = Outer
	Shape(Inner, "Cut Stroke", 20, 25, 60, 20, "Stroke")
	Shape(Inner, "Cut Text", 120, 25, 60, 20, "Text")
end
