--
--
return function(Target)
	local F = Instance.new("Frame")
	F.Position = UDim2.fromOffset(480, 480)
	F.Size = UDim2.fromOffset(3000, 3000)
	F.BackgroundTransparency = 1
	F.BorderSizePixel = 0
	local Shadow = Instance.new("UIShadow")
	Shadow.Color = Color3.new(1, 1, 1)
	Shadow.BlurRadius = UDim.new(0, 300)
	Shadow.Parent = F
	F.Parent = Target
end
