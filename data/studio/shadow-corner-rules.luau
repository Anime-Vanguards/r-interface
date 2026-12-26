-- compare: --viewport 1500x900 --time 0.2 --background 0,0,0
-- UIShadows without blur, one round corner of each shown: which radius decides how many straight segments draw it.
-- Rows: a UIScale of 2; a UIScale of 0.5; Spread above 0; Spread below 0; radii between 50 and 51;
-- one radius beside others of 60 and of 20
return function(Target)
	local function Cell(X, Y, Radius, Factor, Spread, Share, Others)
		local Real = Radius * Factor
		local Clip = Instance.new("Frame")
		Clip.Name = `R{Radius}`
		Clip.Position = UDim2.fromOffset(X, Y)
		Clip.Size = UDim2.fromOffset(Real + Spread / 2 + 4, Real + Spread / 2 + 4)
		Clip.BackgroundTransparency = 1
		Clip.BorderSizePixel = 0
		Clip.ClipsDescendants = true
		Clip.Parent = Target
		local F = Instance.new("Frame")
		F.Position = UDim2.fromOffset(Spread // 2 + 4, Spread // 2 + 4)
		F.Size = UDim2.fromOffset(240, 240)
		F.BackgroundTransparency = 1
		F.BorderSizePixel = 0
		if Factor ~= 1 then
			local Scale = Instance.new("UIScale")
			Scale.Scale = Factor
			Scale.Parent = F
		end
		local Corner = Instance.new("UICorner")
		Corner.CornerRadius = if Share then UDim.new(Radius / 240, 0) else UDim.new(0, Radius)
		if Others then
			Corner.TopRightRadius = UDim.new(0, Others)
			Corner.BottomLeftRadius = UDim.new(0, Others)
			Corner.BottomRightRadius = UDim.new(0, Others)
		end
		Corner.Parent = F
		local Shadow = Instance.new("UIShadow")
		Shadow.Color = Color3.new(1, 1, 1)
		Shadow.BlurRadius = UDim.new(0, 0)
		Shadow.Spread = UDim2.fromOffset(Spread, Spread)
		Shadow.Parent = F
		F.Parent = Clip
	end
	for Index, Radius in { 24, 25, 26, 30, 36, 50, 52 } do
		Cell(20 + (Index - 1) * 150, 20, Radius, 2, 0)
	end
	for Index, Radius in { 80, 100, 104, 120, 48, 52, 60 } do
		Cell(20 + (Index - 1) * 150, 180, Radius, 0.5, 0)
	end
	for Index, Spread in { 4, 8, 12, 16, 24, 40 } do
		Cell(20 + (Index - 1) * 150, 320, 45, 1, Spread)
	end
	for Index, Spread in { 4, 8, 12, 16, 24, 40 } do
		Cell(20 + (Index - 1) * 150, 460, 56, 1, -Spread)
	end
	for Index, Radius in { 50, 50.2, 50.4, 50.6, 50.8, 51, 49.6 } do
		Cell(20 + (Index - 1) * 150, 600, Radius, 1, 0, true)
	end
	for Index, Radius in { 30, 45, 50, 52, 60, 80 } do
		Cell(20 + (Index - 1) * 150, 740, Radius, 1, 0, false, if Radius > 50 then 20 else 60)
	end
end
