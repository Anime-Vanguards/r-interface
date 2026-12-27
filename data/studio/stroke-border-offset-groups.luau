-- r-interface compare --viewport 1100x660 --time 0.5 --background 0,0,0
-- Strokes inside square frames, many of them smaller than the stroke or without a size, in a plain Frame and in CanvasGroups: one
-- whose texture has the screen's pixels (300 x 180), two whose texture is a pixel wider and higher at a device scale of 1.25, one of
-- them with turned children, and a turned one
return function(Target)
	local Hosts = {
		{ "Frame", 300, 180, 0, 0 },
		{ "Same", 300, 180, 0, 0 },
		{ "More", 301, 181, 0, 0 },
		{ "Other", 303, 183, 0, 0 },
		{ "Inside", 301, 181, 0, 25 },
		{ "Turned", 301, 181, 20, 0 },
	}
	local Sizes = { { 2, 3 }, { 0, 0 }, { 0, 20 }, { 20, 0 }, { 10, 12 }, { 16, 3 }, { 9, 24 }, { 24, 22 } }
	local Strokes = {
		{ "Half", "Miter", "Inner", 6, 0, 0.5 },
		{ "Round", "Round", "Inner", 6, 0, 0 },
		{ "Offset", "Bevel", "Outer", 5, -6, 0.5 },
		{ "Center", "Round", "Center", 4, -3, 0 },
		{ "Thin", "Miter", "Inner", 1, 0, 0 },
	}
	for Index, Host in Hosts do
		local Group = Instance.new(if Host[1] == "Frame" then "Frame" else "CanvasGroup")
		Group.Name = Host[1]
		Group.BackgroundTransparency = 1
		Group.BorderSizePixel = 0
		Group.Position = UDim2.fromOffset(25 + (Index - 1) % 3 * 355, 25 + (Index - 1) // 3 * 300)
		Group.Size = UDim2.fromOffset(Host[2], Host[3])
		Group.Rotation = Host[4]
		for Row, Kind in Strokes do
			for Column, Size in Sizes do
				-- (an offset that moves a stroke past its frame's middle: Studio itself draws that differently from run to run)
				if Kind[5] < 0 and math.min(Size[1], Size[2]) <= 2 then
					continue
				end
				local Frame = Instance.new("Frame")
				Frame.Name = `{Host[1]}_{Kind[1]}_{Size[1]}x{Size[2]}`
				Frame.BackgroundTransparency = 1
				Frame.BorderSizePixel = 0
				Frame.Position = UDim2.fromOffset(9 + (Column - 1) * 37, 7 + (Row - 1) * 35)
				Frame.Size = UDim2.fromOffset(Size[1], Size[2])
				Frame.Rotation = Host[5]
				local Stroke = Instance.new("UIStroke")
				Stroke.Color = Color3.new(1, 1, 1)
				Stroke.LineJoinMode = (Enum.LineJoinMode :: any)[Kind[2]]
				Stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
				Stroke.BorderStrokePosition = (Enum.BorderStrokePosition :: any)[Kind[3]]
				Stroke.Thickness = Kind[4]
				Stroke.BorderOffset = UDim.new(0, Kind[5])
				Stroke.Transparency = Kind[6]
				Stroke.Parent = Frame
				Frame.Parent = Group
			end
		end
		Group.Parent = Target
	end
end
