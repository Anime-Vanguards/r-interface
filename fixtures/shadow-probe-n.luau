--
--
return function(Target)
	local Index = 0
	local X, Y, RowH = 30, 30, 0
	for H = 1, 64 do
		if X + 80 + 30 > 2000 then
			X = 30
			Y += RowH + 62
			RowH = 0
		end
		local F = Instance.new("Frame")
		F.Position = UDim2.fromOffset(X, Y)
		F.Size = UDim2.fromOffset(80, H)
		F.BackgroundTransparency = 1
		F.BorderSizePixel = 0
		local Shadow = Instance.new("UIShadow")
		Shadow.Color = Color3.new(1, 1, 1)
		Shadow.BlurRadius = UDim.new(0, 20)
		Shadow.Parent = F
		F.Parent = Target
		X += 80 + 62
		RowH = math.max(RowH, H)
		Index += 1
	end
end
