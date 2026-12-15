--
--
--
--
-- compare: --viewport 1200x900 --time 0.2 --background 0,0,0
return function(Target)
	for Index = 0, 127 do
		local Column, Row = Index % 12, Index // 12
		local Height = 1 + Index % 32
		local F = Instance.new("Frame")
		F.Name = `B{10 + Index // 32}_H{Height}`
		F.Position = UDim2.fromOffset(25 + Column * 96, 30 + Row * 80 + (32 - Height) // 2)
		F.Size = UDim2.fromOffset(50, Height)
		F.BackgroundTransparency = 1
		F.BorderSizePixel = 0
		local Shadow = Instance.new("UIShadow")
		Shadow.Color = Color3.new(1, 1, 1)
		Shadow.BlurRadius = UDim.new(0, 10 + Index // 32)
		Shadow.Parent = F
		F.Parent = Target
	end
end
