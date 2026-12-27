-- compare: --viewport 1400x900 --time 0.5 --background 0,0,0
-- Round UIStrokes around turned square frames: reaches of 0.3 to 4.2 device pixels, for where they begin to draw past their box
return function(Target)
	local Index = 0
	for _, Position in { "Outer", "Center" } do
		for Step = 0, 39 do
			local F = Instance.new("Frame")
			F.Name = `{Position}_{Step}`
			F.Position = UDim2.fromOffset(28 + Index % 16 * 86, 28 + Index // 16 * 86)
			Index += 1
			F.Size = UDim2.fromOffset(56, 56)
			F.Rotation = 11
			F.BackgroundTransparency = 1
			F.BorderSizePixel = 0
			local S = Instance.new("UIStroke")
			S.Color = Color3.new(1, 1, 1)
			S.Thickness = (0.3 + Step * 0.1) / 1.25 * (if Position == "Center" then 2 else 1)
			S.BorderStrokePosition = Position
			S.Parent = F
			F.Parent = Target
		end
	end
end
