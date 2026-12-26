-- compare: --viewport 1500x900 --time 0.2 --background 0,0,0
-- UIShadows without blur, each with one round corner as large as its box: how many straight segments draw it, by radius
return function(Target)
	local Radii = { 4, 7, 10, 14, 18, 22, 26, 30, 34, 38, 42, 46, 48, 50, 51, 52, 54, 56, 58, 60, 64, 68, 72, 76, 80, 88, 96, 104, 112, 120, 132, 148, 164, 180, 200 }
	local X, Y, Tall = 20, 20, 0
	for Index, Radius in Radii do
		if X + Radius + 20 > 1500 then
			X, Y, Tall = 20, Y + Tall + 20, 0
		end
		local F = Instance.new("Frame")
		F.Name = `R{Radius}`
		F.Position = UDim2.fromOffset(X, Y)
		F.Size = UDim2.fromOffset(Radius * 2, Radius * 2)
		F.BackgroundTransparency = 1
		F.BorderSizePixel = 0
		local Clip = Instance.new("Frame")
		Clip.Position = F.Position
		Clip.Size = UDim2.fromOffset(Radius, Radius)
		F.Position = UDim2.new()
		Clip.BackgroundTransparency = 1
		Clip.BorderSizePixel = 0
		Clip.ClipsDescendants = true
		Clip.Parent = Target
		local Corner = Instance.new("UICorner")
		Corner.CornerRadius = UDim.new(0, Radius)
		Corner.Parent = F
		local Shadow = Instance.new("UIShadow")
		Shadow.Color = Color3.new(1, 1, 1)
		Shadow.BlurRadius = UDim.new(0, 0)
		Shadow.Parent = F
		F.Parent = Clip
		X += Radius + 20
		Tall = math.max(Tall, Radius)
	end
end
