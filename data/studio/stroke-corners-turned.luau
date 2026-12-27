-- compare: --viewport 1500x1150 --time 0.5 --background 0,0,0
-- UIStrokes around turned frames with a UICorner: joins, positions, corners alike and not
return function(Target)
	local Index = 0
	for _, Join in { "Round", "Miter", "Bevel" } do
		for _, Position in { "Outer", "Center", "Inner" } do
			for Shape, Radii in { { 10, 10, 10, 10 }, { 3, 3, 3, 3 }, { 0, 8, 2, 12 } } do
				for _, Thickness in { 1, 2.2, 5 } do
					for _, Angle in { 8, 45, 127 } do
						local F = Instance.new("Frame")
						F.Name = `{Join}_{Position}_{Shape}_{Thickness}_{Angle}`
						F.Position = UDim2.fromOffset(20 + Index % 22 * 68, 24 + Index // 22 * 72)
						Index += 1
						F.Size = UDim2.fromOffset(32, 28)
						F.Rotation = Angle
						F.BackgroundTransparency = 1
						F.BorderSizePixel = 0
						local C = Instance.new("UICorner")
						C.TopLeftRadius = UDim.new(0, Radii[1])
						C.TopRightRadius = UDim.new(0, Radii[2])
						C.BottomRightRadius = UDim.new(0, Radii[3])
						C.BottomLeftRadius = UDim.new(0, Radii[4])
						C.Parent = F
						local S = Instance.new("UIStroke")
						S.Color = Color3.new(1, 1, 1)
						S.Thickness = Thickness
						S.LineJoinMode = Join
						S.BorderStrokePosition = Position
						S.Parent = F
						F.Parent = Target
					end
				end
			end
		end
	end
end
