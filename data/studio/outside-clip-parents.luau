-- r-interface compare --viewport 1500x900 --time 0.3 --background 0,0,0
-- Objects outside a clipping parent by fractions of a pixel (positions by Scale), under a parent with a UICorner, a UIScale or a
-- turn, under a grandparent that clips, and texts with a Contextual UIStroke
return function(Target)
	local White = Color3.new(1, 1, 1)
	local function Shape(Parent, Name, Position, W, H, Extra)
		local Text = Extra == "Contextual"
		local Object = Instance.new(if Text then "TextLabel" else "Frame")
		Object.Name = Name
		Object.BorderSizePixel = 0
		Object.BackgroundColor3 = White
		Object.Size = UDim2.fromOffset(W, H)
		Object.Position = Position
		if Text then
			Object.BackgroundTransparency = 1
			Object.Text = "HHHH"
			Object.TextSize = 24
			Object.TextColor3 = White
		end
		if Extra == "Shadow" then
			local Shadow = Instance.new("UIShadow")
			Shadow.Spread = UDim2.fromOffset(10, 10)
			Shadow.Offset = UDim2.fromOffset(0, 0)
			Shadow.Color = White
			Shadow.Transparency = 0
			Shadow.BlurRadius = UDim.new(0, 0)
			Shadow.Parent = Object
		else
			local Stroke = Instance.new("UIStroke")
			Stroke.Thickness = 10
			Stroke.Color = White
			Stroke.ApplyStrokeMode = if Text then Enum.ApplyStrokeMode.Contextual else Enum.ApplyStrokeMode.Border
			Stroke.Parent = Object
		end
		Object.Parent = Parent
		return Object
	end
	local function Window(Parent, Name, X, Y, W, H, Clips)
		local Object = Instance.new("Frame")
		Object.Name = Name
		Object.BackgroundTransparency = 1
		Object.BorderSizePixel = 0
		Object.Position = UDim2.fromOffset(X, Y)
		Object.Size = UDim2.fromOffset(W, H)
		Object.ClipsDescendants = Clips
		Object.Parent = Parent
		return Object
	end
	-- fractions, above and below: Off / 64 of a pixel (a negative one is inside)
	local Steps = { 64, 32, 16, 4, 1, 0, -1, -4, -16, -32, -64 }
	for Row, Extra in { "Stroke", "Shadow", "Contextual" } do
		local Clip = Window(Target, "Clip" .. Extra, 10, 80 + (Row - 1) * 110, 1100, 80, true)
		for Index, Off in Steps do
			Shape(Clip, `{Extra} above {Off}/64`, UDim2.new(0, 20 + (Index - 1) * 100, -Off / 64 / 80, -20), 60, 20, Extra)
			Shape(Clip, `{Extra} below {Off}/64`, UDim2.new(0, 20 + (Index - 1) * 100, 1 + Off / 64 / 80, 0), 60, 20, Extra)
		end
	end
	for Column, Off in { 3, 0, -1 } do
		local function Above(Parent, Name, X, Top)
			Shape(Parent, `{Name} stroke {Off}`, UDim2.fromOffset(X, (Top or 0) - 20 - Off), 50, 20, "Stroke")
			Shape(Parent, `{Name} text {Off}`, UDim2.fromOffset(X + 90, (Top or 0) - 20 - Off), 50, 20, "Contextual")
		end
		local X = 10 + (Column - 1) * 480
		local Round = Window(Target, "Round", X, 430, 220, 60, true)
		Instance.new("UICorner", Round).CornerRadius = UDim.new(0, 20)
		Above(Round, "UICorner", 30)
		local Scaled = Window(Target, "Scaled", X, 520, 300, 40, true)
		Instance.new("UIScale", Scaled).Scale = 0.75
		Above(Scaled, "UIScale", 30)
		-- the object itself scaled: its rect grows from its corner
		local Own = Window(Target, "Own", X + 240, 520, 220, 60, true)
		local Big = Shape(Own, `OwnScale stroke {Off}`, UDim2.fromOffset(30, -30 - Off), 40, 20, "Stroke")
		Instance.new("UIScale", Big).Scale = 1.5
		-- a turned parent that clips, and a clipping one around a turned one
		local Turned = Window(Target, "Turned", X + 20, 640, 180, 60, true)
		Turned.Rotation = 20
		Above(Turned, "TurnedClip", 20)
		local Around = Window(Target, "Around", X + 240, 620, 220, 80, true)
		local Inside = Window(Around, "TurnedInside", 20, 0, 180, 60, false)
		Inside.Rotation = 90
		Shape(Inside, `TurnedParent stroke {Off}`, UDim2.fromOffset(-30 - Off, 0), 20, 50, "Stroke")
		Shape(Inside, `TurnedParent low {Off}`, UDim2.fromOffset(20, 110 + Off), 50, 20, "Stroke")
		-- a grandparent clips, the parent does not; the parent lies in the clip, or outside it
		local Grand = Window(Target, "Grand", X, 760, 460, 60, true)
		local Free = Window(Grand, "Free", 10, 20, 200, 30, false)
		Above(Free, "Grandparent", 10, -20)
		local Away = Window(Grand, "Away", 230, -80, 200, 30, false)
		Above(Away, "ParentAway", 10, 80)
	end
end
