--
--
--
-- compare: --viewport 1200x800 --time 0.2 --background 0,0,0
return function(Target)
	-- a place or size in px of the 1200 x 800 target: an offset is a whole number, so the fraction goes into Scale
	local function Px(X, Y)
		return UDim2.new(X % 1 / 1200, X // 1, Y % 1 / 800, Y // 1)
	end
	local Index = 0
	local function Pill(X, Y, W, H, Thickness, Position, Scale)
		local Frame = Instance.new("Frame")
		Frame.Name = string.format("P%d", Index)
		Index += 1
		Frame.Position = Px(X, Y)
		Frame.Size = Px(W, H)
		Frame.BackgroundTransparency = 1
		Frame.BorderSizePixel = 0
		local Corner = Instance.new("UICorner")
		Corner.CornerRadius = UDim.new(Scale or 0.5, 0)
		Corner.Parent = Frame
		local Stroke = Instance.new("UIStroke")
		Stroke.Color = Color3.new(1, 1, 1)
		Stroke.Thickness = Thickness
		Stroke.BorderStrokePosition = Position or Enum.BorderStrokePosition.Outer
		Stroke.Parent = Frame
		Frame.Parent = Target
	end
	--
	for K = 0, 9 do
		Pill(20 + K * 115, 20 + (K % 3) / 3, 90, 40 + K / 5, 2)
		Pill(20 + K * 115, 100 + (K % 3) / 3 + 0.25, 90, 40.1 + K / 5, 1.77)
		Pill(20 + K * 115, 180, 90, 38.35 + K / 5, 2.2125, Enum.BorderStrokePosition.Center)
	end
	--
	for K = 0, 3 do
		Pill(20 + K * 230, 260 + K * 0.25, 177, 57.525, ({ 1.77, 2.2125, 1.3275, 3 })[K + 1], ({ Enum.BorderStrokePosition.Outer, Enum.BorderStrokePosition.Outer, Enum.BorderStrokePosition.Inner, Enum.BorderStrokePosition.Outer })[K + 1])
	end
	--
	for K = 0, 5 do
		Pill(20 + K * 160, 360 + K / 6, 120, 30 + K / 3, 2, nil, 0.49)
		Pill(20 + K * 160, 440 + K / 6, 120, 30 + K * 2 / 3, 2, nil, 0.5)
	end
end
