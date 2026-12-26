-- compare: --viewport 1300x980 --time 0.3 --background 0,0,0
-- UIShadows of boxes about as deep as the shadow reaches (1.5 BlurRadius from the middle to a side), a little less deep and a
-- little deeper, by Spread. Rows: outer long bars, outer squares and Inset ones with a long and with a square hole, at three
-- blurs, on frames an even and an odd number of device pixels high at 1.25x. For the shapes with a `scale` of 2 in
-- shadow-shapes.json `Scale` was 2 on a Studio of that device scale, where all of them are even
return function(Target)
	local Scale = 1.25
	local N, Y = 0, 14
	local function Row(Blur, Odd, Kind)
		-- device pixels between half the box's side and the reach
		for Index, By in { -1, -0.5, -0.25, -0.05, -0.002, 0.002, 0.05, 0.25, 0.5, 0.75, 1, 1.5, 2.5 } do
			N += 1
			local Side = 2 * (1.5 * Blur * Scale + By) / Scale
			local Inset, Square = Kind > 2, Kind % 2 == 0
			local H = if Odd then 20 else 24 -- 25 and 30 device pixels
			local W = if Square then H else 64
			local F = Instance.new("Frame")
			F.Name = `C{N}`
			F.Position = UDim2.fromOffset(16 + (Index - 1) * 100, Y)
			F.Size = UDim2.fromOffset(W, H)
			F.BackgroundColor3 = Color3.new(0, 0, 0)
			F.BackgroundTransparency = if Inset then 0 else 1
			F.BorderSizePixel = 0
			local S = Instance.new("UIShadow")
			S.Color = Color3.new(1, 1, 1)
			S.BlurRadius = UDim.new(0, Blur)
			S.Inset = Inset
			local Grow = (if Inset then H - Side else Side - H) / H
			S.Spread = UDim2.fromScale(if Square then Grow else 0, Grow)
			S.Parent = F
			F.Parent = Target
		end
		Y += 40
	end
	for _, Blur in { 1, 3, 6 } do
		for _, Odd in { false, true } do
			for Kind = 1, 4 do
				Row(Blur, Odd, Kind)
			end
		end
	end
end
