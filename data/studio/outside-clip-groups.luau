-- r-interface compare --viewport 1500x900 --time 0.3 --background 0,0,0
-- Objects inside a CanvasGroup that a clipping parent cuts in half: each one ends Off px above that parent's top edge, touches it (0)
-- or reaches into it (below 0), and has a UIStroke, a UIShadow or text that reaches further. Then groups that lie there themselves
return function(Target)
	local White = Color3.new(1, 1, 1)
	local function Make(Class, Name, Parent, X, Y, W, H)
		local Object = Instance.new(Class)
		Object.Name = Name
		Object.BackgroundTransparency = 1
		Object.BorderSizePixel = 0
		Object.Position = UDim2.fromOffset(X, Y)
		Object.Size = UDim2.fromOffset(W, H)
		Object.Parent = Parent
		return Object
	end
	local function Reach(Object, Extra)
		Object.BackgroundColor3 = White
		if Extra == "Stroke" then
			Object.BackgroundTransparency = 0
			local Stroke = Instance.new("UIStroke")
			Stroke.Thickness = 10
			Stroke.Color = White
			Stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
			Stroke.Parent = Object
		elseif Extra == "Shadow" then
			Object.BackgroundTransparency = 0
			local Shadow = Instance.new("UIShadow")
			Shadow.Spread = UDim2.fromOffset(10, 10)
			Shadow.Offset = UDim2.new()
			Shadow.Color = White
			Shadow.Transparency = 0
			Shadow.BlurRadius = UDim.new()
			Shadow.Parent = Object
		else
			Object.Text = "H"
			Object.TextSize = 60
			Object.TextColor3 = White
		end
	end
	local function Window(Kind, X, Y, W, H)
		local Clip = Make(if Kind == "Scrolled" then "ScrollingFrame" else "Frame", "Window", Target, X, Y, W, H)
		Clip.ClipsDescendants = true
		if Kind == "Scrolled" then
			Clip.ScrollBarThickness = 0
			Clip.CanvasSize = UDim2.fromOffset(W, 300)
			Clip.CanvasPosition = Vector2.new(0, 100)
		end
		return Clip
	end
	-- a group of 150 x 80 whose upper half is above the window
	local function Half(Kind, Clip)
		local Top = if Kind == "Scrolled" then 60 else -40
		local Group = Make(if Kind == "Frame" then "Frame" else "CanvasGroup", "Half", Clip, 5, Top, 150, 80)
		Group.ClipsDescendants = true
		if Kind == "Faded" then
			Group.GroupTransparency = 0.4
		elseif Kind == "Off grid" then
			Group.Size = UDim2.fromOffset(150.3, 80.3)
		elseif Kind == "Tilted" then
			Group.Rotation = -4
		elseif Kind == "Upside" then
			Group.Rotation = 180
		elseif Kind == "Nested" then
			return Make("CanvasGroup", "Inner", Group, 0, 0, 150, 80)
		elseif Kind == "Inner clip" then
			-- a clipping Frame inside the group, whose top edge is 10 px below the window's
			local Inner = Make("Frame", "Inner", Group, 0, 50, 150, 30)
			Inner.ClipsDescendants = true
			return Inner
		end
		return Group
	end
	local Kinds = { "Plain", "Faded", "Off grid", "Tilted", "Upside", "Nested", "Scrolled", "Inner clip", "Frame" }
	for Row, Extra in { "Stroke", "Shadow", "Text" } do
		for Column, Kind in Kinds do
			local Group = Half(Kind, Window(Kind, 5 + (Column - 1) * 165, 20 + (Row - 1) * 90, 160, 60))
			for Index, Off in { 3, 0, -1 } do
				local X, Y = 11 + (Index - 1) * 48, (if Kind == "Inner clip" then 0 else 40) - 20 - Off
				if Kind == "Upside" then
					X, Y = 150 - X - 32, 80 - Y - 20
				end
				local Class = if Extra == "Text" then "TextLabel" else "Frame"
				Reach(Make(Class, `{Kind} {Extra} {Off}`, Group, X, Y, 32, 20), Extra)
			end
		end
	end
	-- a group cut at its right, left and lower edge
	for Column, Side in { "Right", "Left", "Bottom" } do
		for Index, Off in { 3, 0, -1 } do
			local Clip = Window(Side, 5 + ((Column - 1) * 3 + Index - 1) * 160, 300, 100, 70)
			if Side == "Right" then
				Reach(Make("Frame", `Right Stroke {Off}`, Make("CanvasGroup", "Half", Clip, 50, 5, 100, 60), 50 + Off, 20, 30, 20), "Stroke")
			elseif Side == "Left" then
				Reach(Make("Frame", `Left Stroke {Off}`, Make("CanvasGroup", "Half", Clip, -50, 5, 100, 60), 20 - Off, 20, 30, 20), "Stroke")
			else
				Reach(Make("Frame", `Bottom Stroke {Off}`, Make("CanvasGroup", "Half", Clip, 5, 20, 90, 100), 30, 50 + Off, 30, 20), "Stroke")
			end
		end
	end
	-- groups that lie wholly above the window, with an effect of their own
	for Row, Extra in { "Stroke", "Shadow" } do
		for Column, Kind in { "Plain", "Faded", "Off grid", "In a group", "In a faded group" } do
			local Clip = Window(Kind, 5 + (Column - 1) * 165, 400 + (Row - 1) * 90, 160, 60)
			local Parent = if Kind == "In a group" then Half("Plain", Clip) elseif Kind == "In a faded group" then Half("Faded", Clip) else Clip
			for Index, Off in { 3, 0, -1 } do
				local Edge = if Parent == Clip then 0 else 40
				local Group = Make("CanvasGroup", `{Kind} own {Extra} {Off}`, Parent, 11 + (Index - 1) * 48, Edge - 20 - Off, 32, 20)
				if Kind == "Faded" then
					Group.GroupTransparency = 0.4
				elseif Kind == "Off grid" then
					Group.Size = UDim2.fromOffset(32.3, 20)
				end
				Reach(Group, Extra)
			end
		end
	end
end
