-- compare: --viewport 1440x1200 --time 0.5 --background 0,0,0
-- UIStrokes on frames with a UICorner: joins, unlike corners, UIScale, places between pixels
return function(Target)
	local Index = 0
	local Random = Random.new(7)
	local function Cell(Name, Join, Position, Radii, Thickness, Scale, Shift)
		local F = Instance.new("Frame")
		F.Name = Name
		F.Position = UDim2.new(0, 16 + Index % 30 * 48, 0, 16 + Index // 30 * 48)
		F.Size = UDim2.fromOffset(24 / Scale, 20 / Scale)
		if Shift then
			F.Position += UDim2.fromScale(Shift[1] / Target.AbsoluteSize.X, Shift[2] / Target.AbsoluteSize.Y)
			F.Size = UDim2.fromScale(Shift[3] / Target.AbsoluteSize.X, Shift[4] / Target.AbsoluteSize.Y)
		end
		Index += 1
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
		if Scale ~= 1 then
			local U = Instance.new("UIScale")
			U.Scale = Scale
			U.Parent = F
		end
		F.Parent = Target
	end
	for _, Join in { "Miter", "Bevel" } do
		for _, Position in { "Outer", "Center", "Inner" } do
			for _, Radius in { 1, 3, 6 } do
				for _, Thickness in { 0.6, 1, 1.4, 1.8, 2.2, 3, 4, 5, 6.6, 7.4 } do
					Cell(`J_{Join}_{Position}_{Radius}_{Thickness}`, Join, Position, { Radius, Radius, Radius, Radius }, Thickness, 1)
				end
			end
		end
	end
	for _, Join in { "Round", "Miter", "Bevel" } do
		for _, Position in { "Outer", "Center", "Inner" } do
			for _, Radii in { { 8, 0, 3, 5 }, { 0, 6, 0, 2 } } do
				for _, Thickness in { 0.6, 1, 1.4, 2.2, 3, 3.8, 5, 6.6 } do
					Cell(`M_{Join}_{Position}_{Radii[1]}_{Thickness}`, Join, Position, Radii, Thickness, 1)
				end
			end
		end
	end
	for _, Scale in { 0.5, 2 } do
		for _, Position in { "Outer", "Center", "Inner" } do
			for _, Thickness in { 0.6, 1, 1.4, 1.8, 2.2, 3 } do
				Cell(`S_{Scale}_{Position}_{Thickness}`, "Round", Position, { 4, 4, 4, 4 }, Thickness, Scale)
			end
		end
	end
	for _, Position in { "Outer", "Center", "Inner" } do
		for Case = 1, 60 do
			Cell(`F_{Position}_{Case}`, "Round", Position, table.create(4, Random:NextInteger(2, 7)), Random:NextInteger(2, 24) / 4, 1, { Random:NextInteger(0, 63) / 64, Random:NextInteger(0, 63) / 64, 20 + Random:NextInteger(0, 255) / 64, 18 + Random:NextInteger(0, 127) / 64 })
		end
	end
end
