-- compare: --viewport 1400x900 --time 0.5 --background 0,0,0
-- BorderOffset against radius, thickness, position and join: 6 px strokes on frames without a fill
return function(Target)
	local Index = 0
	for _, Join in { "Round", "Miter", "Bevel" } do
		for _, Position in { "Outer", "Center", "Inner" } do
			for _, Radius in { 0, 3, 12 } do
				for _, Offset in { -8, -5, -2, 1, 4, 9 } do
					local F = Instance.new("Frame")
					F.Position = UDim2.fromOffset(28 + Index % 18 * 76, 28 + Index // 18 * 72)
					Index += 1
					F.Size = UDim2.fromOffset(40, 32)
					F.BackgroundTransparency = 1
					F.BorderSizePixel = 0
					if Radius > 0 then
						local C = Instance.new("UICorner")
						C.CornerRadius = UDim.new(0, Radius)
						C.Parent = F
					end
					local S = Instance.new("UIStroke")
					S.Color = Color3.new(1, 1, 1)
					S.LineJoinMode = Join
					S.BorderStrokePosition = Position
					S.Thickness = 6
					S.BorderOffset = UDim.new(0, Offset)
					S.Parent = F
					F.Name = `{Radius}_{Position}_{Join}_{Offset}`
					F.Parent = Target
				end
			end
		end
	end
end
