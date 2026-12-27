-- r-interface compare --viewport 1500x900 --time 0.3 --background 0,0,0
-- What objects without a width or a height draw: strokes by size, thickness, place, join and corner, turned ones, shadows, borders
return function(Target)
	local Sizes = { { 0, 0 }, { 0, 20 }, { 40, 0 }, { -20, 20 }, { 20, -20 }, { -20, 0 }, { 0.3, 20 }, { 20, 0.3 }, { 0.7, 0.7 } }
	local Kinds = { "Round", "Miter", "Bevel", "Thin", "Thick", "Center", "Inner", "Offset", "Corner", "Turned", "Gradient", "Fading", "Fill", "Border", "Shadow", "Soft", "Text", "Group", "GroupInner", "Child" }
	for Column, Kind in Kinds do
		for Row, Size in Sizes do
			local Class = if Kind == "Text" then "TextLabel" elseif Kind:sub(1, 5) == "Group" then "CanvasGroup" else "Frame"
			local Object = Instance.new(Class) :: any
			Object.Name = `{Kind} {Size[1]}x{Size[2]}`
			Object.BackgroundTransparency = if Kind == "Fill" or Kind == "Border" or Kind == "Shadow" or Kind == "Soft" then 0 else 1
			Object.BackgroundColor3 = Color3.new(1, 0, 0)
			Object.BorderSizePixel = if Kind == "Border" then 6 else 0
			Object.BorderColor3 = Color3.new(1, 1, 1)
			Object.Position = UDim2.fromOffset(30 + (Column - 1) * 74, 30 + (Row - 1) * 74)
			Object.Size = UDim2.fromScale(Size[1] / 1500, Size[2] / 900)
			Object.Rotation = if Kind == "Turned" then 30 else 0
			if Kind == "Shadow" or Kind == "Soft" then
				local Extra = Instance.new("UIShadow") :: any
				Extra.Color = Color3.new(1, 1, 1)
				Extra.Transparency = 0
				Extra.Spread = UDim2.fromOffset(6, 6)
				Extra.Offset = UDim2.fromOffset(0, 0)
				Extra.BlurRadius = UDim.new(0, if Kind == "Soft" then 6 else 0)
				Extra.Parent = Object
			elseif Kind == "Text" then
				Object.Text = "H"
				Object.TextSize = 30
				Object.TextColor3 = Color3.new(1, 1, 1)
			elseif Kind == "Child" then
				local Inner = Instance.new("Frame")
				Inner.Name = "Inner"
				Inner.BorderSizePixel = 0
				Inner.BackgroundColor3 = Color3.new(1, 1, 1)
				Inner.Size = UDim2.fromOffset(12, 12)
				Inner.Parent = Object
			elseif Kind ~= "Fill" and Kind ~= "Border" then
				local Stroke = Instance.new("UIStroke") :: any
				Stroke.Color = Color3.new(1, 1, 1)
				Stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
				Stroke.Thickness = if Kind == "Thin" then 1 elseif Kind == "Thick" then 14 else 6
				Stroke.LineJoinMode = if Kind == "Miter" then Enum.LineJoinMode.Miter elseif Kind == "Bevel" then Enum.LineJoinMode.Bevel else Enum.LineJoinMode.Round
				Stroke.BorderStrokePosition = if Kind == "Center" then Enum.BorderStrokePosition.Center elseif Kind:find("Inner") then Enum.BorderStrokePosition.Inner else Enum.BorderStrokePosition.Outer
				if Kind == "Offset" then
					Stroke.BorderOffset = UDim.new(0, 4)
				elseif Kind == "Fading" then
					Stroke.Transparency = 0.5
				end
				Stroke.Parent = Object
				if Kind == "Corner" then
					Instance.new("UICorner", Object).CornerRadius = UDim.new(0, 8)
				elseif Kind == "Gradient" then
					Instance.new("UIGradient", Stroke).Color = ColorSequence.new(Color3.new(1, 0, 0), Color3.new(0, 1, 0))
				end
			end
			Object.Parent = Target
		end
	end
end
