-- r-interface compare --viewport 1500x640 --time 0.3 --background 0,0,0
-- Objects outside a clip under ZIndexBehavior Global, where a CanvasGroup lies between them, and in a clip that takes its parent's
-- turn back round another center, so that it is upright but moved
return function(Target)
	Target:FindFirstAncestorWhichIsA("LayerCollector").ZIndexBehavior = Enum.ZIndexBehavior.Global
	local White = Color3.new(1, 1, 1)
	local function Make(Class, Parent, Name, X, Y, W, H, Rotation, Color)
		local Object = Instance.new(Class)
		Object.Name = Name
		Object.BorderSizePixel = 0
		Object.BackgroundTransparency = if Color then 0 else 1
		Object.BackgroundColor3 = Color or White
		Object.Position = UDim2.fromOffset(X, Y)
		Object.Size = UDim2.fromOffset(W, H)
		Object.Rotation = Rotation
		Object.Parent = Parent
		return Object
	end
	local function Clip(Parent, X, Y, Size, Rotation)
		local Object = Make("Frame", Parent, "Clip", X, Y, Size, Size, Rotation, Color3.fromRGB(0, 0, 90))
		Object.ClipsDescendants = true
		return Object
	end
	local function Stroke(Object, Thickness)
		local UIStroke = Instance.new("UIStroke")
		UIStroke.Color = White
		UIStroke.Thickness = Thickness
		UIStroke.Parent = Object
	end
	for Index, Kind in { "In a turned group", "In a turned frame", "Turned in a group turned back", "Turned in a clip turned back", "Turned in a frame turned back", "Border in a frame turned back" } do
		local In = Clip(Target, 40 + 240 * (Index - 1), 140, 200, 0)
		if Index <= 2 then
			-- both rects lie above the clip, and the bar's, once turned, reaches 60 px into it
			In = Make(if Index == 1 then "CanvasGroup" else "Frame", In, "Turned", 90, -30, 20, 20, 90)
			Make("Frame", In, Kind, -70, 0, 160, 20, 0, White)
		else
			In = Make("Frame", In, "Turned", 0, 0, 200, 200, 90)
			In = Make(if Index == 3 then "CanvasGroup" else "Frame", In, "Back", 0, 0, 200, 200, -90)
			In.ClipsDescendants = Index == 4
			local Object = Make("Frame", In, Kind, 20, if Index == 6 then -45 else -30, 160, if Index == 6 then 40 else 20, if Index == 6 then 0 else 90, White)
			if Index == 6 then
				Object.BorderColor3 = White
				Object.BorderSizePixel = 30
			end
		end
	end
	for Index, Kind in { "Over", "Touching", "Above", "Far above", "Below", "Right of" } do
		local Outer = Make("Frame", Target, "Outer", 40 + 240 * (Index - 1), 400, 200, 200, 90)
		local X, Y = if Kind == "Right of" then 165 else 50, ({ -20, -30, -35, -60, 165, 50 })[Index]
		Stroke(Make("Frame", Clip(Outer, 30, 20, 160, -90), Kind .. " a moved clip", X, Y, 60, 30, 0, White), 40)
	end
end
