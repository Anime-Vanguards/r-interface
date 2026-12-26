-- r-interface compare --viewport 1500x900 --time 0.3 --background 0,0,0
-- Objects with a negative size at the four edges of a clip: In is how far what they cover lies inside it
return function(Target)
	local Row = 0
	for _, Kind in { "Width", "Height", "Both", "Turned" } do
		for Side, Out in { left = Vector2.new(-1, 0), right = Vector2.new(1, 0), top = Vector2.new(0, -1), bottom = Vector2.new(0, 1) } do
			for Column, In in { 26, 20, 10, 1, 1 / 64, 0, -1 / 64, -2, -6 } do
				local Line = Row * 4 + (if Side == "left" then 0 elseif Side == "right" then 1 elseif Side == "top" then 2 else 3)
				local Clip = Instance.new("Frame")
				Clip.Name = "Clip"
				Clip.BackgroundTransparency = 1
				Clip.BorderSizePixel = 0
				Clip.ClipsDescendants = true
				Clip.Size = UDim2.fromOffset(50, 50)
				Clip.Position = UDim2.fromOffset(100 + (Column - 1) * 70 + (Line % 2) * 700, 80 + (Line // 2) * 70)
				Clip.Parent = Target
				local Object = Instance.new("Frame")
				Object.Name = `{Kind} {Side} {In}`
				Object.BackgroundTransparency = 1
				Object.BorderSizePixel = 0
				-- the middle of what it covers, 20 x 20
				local Middle = Vector2.new(25, 25) + Out * (35 - In)
				local W, H = if Kind == "Height" then 20 else -20, if Kind == "Width" then 20 else -20
				Object.Size = UDim2.fromOffset(W, H)
				Object.Position = UDim2.fromScale((Middle.X - W / 2) / 50, (Middle.Y - H / 2) / 50)
				Object.Rotation = if Kind == "Turned" then 180 else 0
				local Stroke = Instance.new("UIStroke")
				Stroke.Color = Color3.new(1, 1, 1)
				Stroke.Thickness = 8
				Stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
				Stroke.Parent = Object
				Object.Parent = Clip
			end
		end
		Row += 1
	end
end
