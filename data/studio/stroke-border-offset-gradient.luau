-- compare: --viewport 1400x900 --time 0.5 --background 0,0,0
-- Strokes of square frames under a white UIGradient, and turned see-through BorderSizePixel borders
return function(Target)
	local Index = 0
	for _, Turn in { 0, 15, 40 } do
		for _, Join in { "Round", "Miter", "Bevel" } do
			for _, Position in { "Outer", "Center", "Inner" } do
				for _, Offset in { 0, -5, -2, -1, 1, 4 } do
					local F = Instance.new("Frame")
					F.Position = UDim2.fromOffset(28 + Index % 18 * 76, 32 + Index // 18 * 72)
					Index += 1
					F.Size = UDim2.fromOffset(40, 32)
					F.Rotation = Turn
					F.BackgroundTransparency = 1
					F.BorderSizePixel = 0
					local S = Instance.new("UIStroke")
					S.Color = Color3.new(1, 1, 1)
					S.LineJoinMode = Join
					S.BorderStrokePosition = Position
					S.Thickness = 4
					S.BorderOffset = UDim.new(0, Offset)
					Instance.new("UIGradient").Parent = S
					S.Parent = F
					F.Name = `{Turn}_{Position}_{Join}_{Offset}`
					F.Parent = Target
				end
			end
		end
	end
	for Index, Turn in { 0, 15, 40, 90 } do
		for Column, Mode in { "Outline", "Middle", "Inset" } do
			local F = Instance.new("Frame")
			F.Position = UDim2.fromOffset(28 + ((Index - 1) * 3 + Column - 1) * 100, 760)
			F.Size = UDim2.fromOffset(60, 40)
			F.Rotation = Turn
			F.BackgroundColor3 = Color3.new()
			F.BorderColor3 = Color3.new(1, 1, 1)
			F.BorderSizePixel = 6
			F.BorderMode = Mode
			F.BackgroundTransparency = 0.5
			F.Name = `Border_{Turn}_{Mode}`
			F.Parent = Target
		end
	end
end
