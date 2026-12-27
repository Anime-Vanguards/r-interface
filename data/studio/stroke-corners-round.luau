-- compare: --viewport 1440x1100 --time 0.5 --background 0,0,0
-- Round UIStrokes on frames with a UICorner: every position, radii 1 to 8, thicknesses 0.2 to 7.8
return function(Target)
	local Index = 0
	for _, Position in { "Outer", "Center", "Inner" } do
		for _, Radius in { 1, 2, 3, 4, 6, 8 } do
			for Step = 0, 19 do
				local F = Instance.new("Frame")
				F.Name = `{Position}_{Radius}_{Step}`
				F.Position = UDim2.fromOffset(16 + Index % 30 * 48, 16 + Index // 30 * 48)
				Index += 1
				F.Size = UDim2.fromOffset(24, 20)
				F.BackgroundTransparency = 1
				F.BorderSizePixel = 0
				local C = Instance.new("UICorner")
				C.CornerRadius = UDim.new(0, Radius)
				C.Parent = F
				local S = Instance.new("UIStroke")
				S.Color = Color3.new(1, 1, 1)
				S.Thickness = 0.2 + Step * 0.4
				S.BorderStrokePosition = Position
				S.Parent = F
				F.Parent = Target
			end
		end
	end
end
