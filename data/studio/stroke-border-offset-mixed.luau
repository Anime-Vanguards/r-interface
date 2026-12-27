-- compare: --viewport 1400x900 --time 0.5 --background 0,0,0
-- BorderOffset with a different radius at each corner, on turned and unturned frames
return function(Target)
	local Index = 0
	for _, Turn in { 0, 20 } do
		for _, Join in { "Round", "Miter", "Bevel" } do
			for _, Position in { "Outer", "Center", "Inner" } do
				for _, Offset in { -8, -4, -2, 1, 4, 8 } do
					local F = Instance.new("Frame")
					F.Position = UDim2.fromOffset(28 + Index % 18 * 76, 32 + Index // 18 * 80)
					Index += 1
					F.Size = UDim2.fromOffset(40, 32)
					F.Rotation = Turn
					F.BackgroundTransparency = 1
					F.BorderSizePixel = 0
					local C = Instance.new("UICorner")
					C.TopLeftRadius = UDim.new(0, 0)
					C.TopRightRadius = UDim.new(0, 8)
					C.BottomRightRadius = UDim.new(0, 2)
					C.BottomLeftRadius = UDim.new(0, 12)
					C.Parent = F
					local S = Instance.new("UIStroke")
					S.Color = Color3.new(1, 1, 1)
					S.LineJoinMode = Join
					S.BorderStrokePosition = Position
					S.Thickness = 5
					S.BorderOffset = UDim.new(0, Offset)
					S.Parent = F
					F.Name = `{Turn}_{Position}_{Join}_{Offset}`
					F.Parent = Target
				end
			end
		end
	end
end
