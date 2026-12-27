-- compare: --viewport 1100x640 --time 0.5 --background 0,0,0
-- Inner strokes of square frames, see-through and with a UIGradient, turned and not
return function(Target)
	local Index = 0
	for _, Turn in { 0, 25 } do
		for _, Position in { "Inner", "Outer" } do
			for _, Kind in { "Plain", "Half", "Gradient", "Slant", "HalfGradient", "Fade" } do
				local F = Instance.new("Frame")
				F.Position = UDim2.fromOffset(50 + Index % 6 * 170, 40 + Index // 6 * 150)
				Index += 1
				F.Size = UDim2.fromOffset(100, 70)
				F.Rotation = Turn
				F.BackgroundTransparency = 1
				F.BorderSizePixel = 0
				local S = Instance.new("UIStroke")
				S.Color = Color3.new(1, 1, 1)
				S.LineJoinMode = "Miter"
				S.BorderStrokePosition = Position
				S.Thickness = 10
				if string.find(Kind, "Half") then
					S.Transparency = 0.5
				end
				if string.find(Kind, "Gradient") or Kind == "Slant" or Kind == "Fade" then
					local G = Instance.new("UIGradient")
					G.Color = ColorSequence.new(Color3.new(1, 0, 0), Color3.new(0, 0, 1))
					G.Rotation = if Kind == "Slant" then 30 else 0
					if Kind == "Fade" then
						G.Transparency = NumberSequence.new(0, 1)
					end
					G.Parent = S
				end
				S.Parent = F
				F.Name = `{Turn}_{Position}_{Kind}`
				F.Parent = Target
			end
		end
	end
end
