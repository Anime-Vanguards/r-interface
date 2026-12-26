-- compare: --viewport 1200x800 --time 0.3 --background 0,0,0
-- UIShadow with BlurRadius 0 (and just above it): round and square, outer and Inset, whole and half pixels.
-- As shares of the frame's size where it is no whole number, as an Offset has only those
return function(Target)
	local N = 0
	local function Cell(W, H, Radius, Props, Turn)
		local X, Y = 30 + (N % 8) * 145, 30 + (N // 8) * 125
		N += 1
		local F = Instance.new("Frame")
		F.Name = `C{N}`
		F.Position = UDim2.fromOffset(X, Y)
		F.Size = UDim2.fromOffset(W, H)
		F.BackgroundColor3 = Color3.new(0, 0, 0)
		F.BorderSizePixel = 0
		F.Rotation = Turn or 0
		if Radius > 0 then
			local Corner = Instance.new("UICorner")
			Corner.CornerRadius = UDim.new(0, Radius)
			Corner.Parent = F
		end
		local Shadow = Instance.new("UIShadow")
		Shadow.Color = Color3.new(1, 1, 1)
		Shadow.BlurRadius = UDim.new(0, 0)
		for Key, Value in Props do
			(Shadow :: any)[Key] = Value
		end
		Shadow.Parent = F
		F.Parent = Target
	end
	for _, Inset in { false, true } do
		for _, Radius in { 0, 20 } do
			for _, By in { 8, 10, 7, 9 } do
				Cell(80, 60, Radius, { Inset = Inset, Offset = UDim2.fromOffset(By, By) })
			end
			for _, By in { 8, 10, 7, 9 } do
				Cell(80, 60, Radius, { Inset = Inset, Spread = UDim2.fromOffset(Inset and -By or By, Inset and -By or By) })
			end
		end
	end
	for _, Radius in { 0, 20 } do
		for _, Blur in { 0.1, 0.4, 0.8, 1.2 } do
			Cell(80, 60, Radius, { BlurRadius = UDim.new(Blur / 60, 0), Offset = UDim2.fromOffset(10, 10) })
		end
	end
	for _, Radius in { 0, 20 } do
		Cell(80, 60, Radius, { Spread = UDim2.fromOffset(12, 12) }, 20)
		Cell(80, 60, Radius, { Spread = UDim2.fromOffset(12, 12), ShowBehindParent = false }, 20)
		Cell(80, 60, Radius, { Inset = true, Spread = UDim2.fromOffset(12, 12) }, 20)
	end
	Cell(80, 60, 20, { Offset = UDim2.fromScale(0.5 / 80, 0.3 / 60), Spread = UDim2.fromOffset(12, 12) })
end
