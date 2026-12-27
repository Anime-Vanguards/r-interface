-- r-interface compare --viewport 1400x900 --time 0.3 --background 0,0,0
-- Strokes with a BorderOffset on frames without a width or a height: by place, offset, join and corner, straight and turned (not Inner
-- ones moved in: Studio itself draws those differently from run to run)
return function(Target)
	local Kinds = {
		{ "Inner", 1 }, { "Inner", 2 }, { "Inner", 4 }, { "Inner", 6 }, { "Inner", 8 },
		{ "Center", 1 }, { "Center", 2 }, { "Center", 3 }, { "Center", 5 },
		{ "Outer", 2 },
		{ "Inner", 0, 8 }, { "Inner", 4, 8 }, { "Center", 2, 8 },
		{ "Outer", -1 }, { "Outer", -2 }, { "Outer", -5 }, { "Center", -1 }, { "Center", -2 },
	}
	local Row = 0
	for _, Turn in { 0, 25 } do
		for _, Join in { "Round", "Miter", "Bevel" } do
			for _, Size in { { 0, 0 }, { 0, 20 }, { 40, 0 } } do
				for Column, Kind in Kinds do
					local Frame = Instance.new("Frame")
					Frame.Name = `{Turn}_{Join}_{Size[1]}x{Size[2]}_{Kind[1]}_{Kind[2]}{if Kind[3] then "_corner" else ""}`
					Frame.BackgroundTransparency = 1
					Frame.BorderSizePixel = 0
					Frame.Position = UDim2.fromOffset(36 + (Column - 1) * 73 - Size[1] / 2, 26 + Row * 49 - Size[2] / 2)
					Frame.Size = UDim2.fromOffset(Size[1], Size[2])
					Frame.Rotation = Turn
					if Kind[3] then
						local Corner = Instance.new("UICorner")
						Corner.CornerRadius = UDim.new(0, Kind[3] :: number)
						Corner.Parent = Frame
					end
					local Stroke = Instance.new("UIStroke")
					Stroke.Color = Color3.new(1, 1, 1)
					Stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
					Stroke.LineJoinMode = (Enum.LineJoinMode :: any)[Join]
					Stroke.BorderStrokePosition = (Enum.BorderStrokePosition :: any)[Kind[1]]
					Stroke.Thickness = 6
					Stroke.BorderOffset = UDim.new(0, Kind[2] :: number)
					Stroke.Parent = Frame
					Frame.Parent = Target
				end
				Row += 1
			end
		end
	end
end
