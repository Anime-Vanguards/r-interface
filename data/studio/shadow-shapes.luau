-- UIShadows without their frames: boxes thin and small against the blur, unequal corners, Spread, Offset, Transparency, Inset
-- compare: --viewport 1500x900 --time 0.2 --background 20,20,20
return function(Target)
	local Cells = {
		{ X = 80, Y = 70, W = 6, H = 6, Blur = 40 },
		{ X = 200, Y = 70, W = 12, H = 12, Blur = 40 },
		{ X = 320, Y = 65, W = 16, H = 16, Blur = 40 },
		{ X = 440, Y = 60, W = 20, H = 20, Blur = 40 },
		{ X = 560, Y = 55, W = 28, H = 28, Blur = 40 },
		{ X = 690, Y = 50, W = 34, H = 34, Blur = 40 },
		{ X = 830, Y = 67, W = 200, H = 6, Blur = 40 },
		{ X = 1190, Y = 64, W = 200, H = 12, Blur = 40 },
		{ X = 90, Y = 190, W = 200, H = 20, Blur = 40 },
		{ X = 450, Y = 188, W = 200, H = 28, Blur = 40 },
		{ X = 820, Y = 170, W = 200, H = 60, Blur = 40 },
		{ X = 1190, Y = 165, W = 200, H = 80, Blur = 40 },
		{ X = 70, Y = 330, W = 160, H = 100, Blur = 24, Radii = { 0, 10, 25, 50 } },
		{ X = 320, Y = 330, W = 160, H = 100, Blur = 60, Radii = { 0, 10, 25, 50 } },
		{ X = 620, Y = 330, W = 160, H = 50, Blur = 40, Radii = { 25, 25, 25, 25 } },
		{ X = 880, Y = 330, W = 100, H = 100, Blur = 40, Radii = { 50, 50, 50, 50 } },
		{ X = 1120, Y = 330, W = 120, H = 40, Blur = 12, Radii = { 8, 8, 8, 8 } },
		{ X = 1320, Y = 330, W = 120, H = 40, Blur = 6, Radii = { 8, 8, 8, 8 } },
		{ X = 70, Y = 540, W = 120, H = 60, Blur = 20, Spread = 10 },
		{ X = 320, Y = 540, W = 120, H = 60, Blur = 20, Spread = -10 },
		{ X = 560, Y = 540, W = 120, H = 60, Blur = 20, Spread = 10, Radii = { 12, 12, 12, 12 } },
		{ X = 800, Y = 540, W = 120, H = 60, Blur = 20, Spread = -10, Radii = { 12, 12, 12, 12 } },
		{ X = 1040, Y = 540, W = 120, H = 60, Blur = 20, Clear = 0.5 },
		{ X = 1270, Y = 540, W = 120, H = 60, Blur = 20, Move = { 10, 14 }, Radii = { 12, 12, 12, 12 } },
		{ X = 60, Y = 700, W = 200, H = 120, Blur = 20, Inset = true },
		{ X = 300, Y = 700, W = 200, H = 120, Blur = 60, Inset = true },
		{ X = 540, Y = 700, W = 200, H = 120, Blur = 20, Inset = true, Radii = { 24, 24, 24, 24 } },
		{ X = 780, Y = 700, W = 200, H = 120, Blur = 20, Inset = true, Move = { 10, 10 } },
		{ X = 1020, Y = 700, W = 200, H = 120, Blur = 20, Inset = true, Spread = 10 },
		{ X = 1260, Y = 700, W = 200, H = 40, Blur = 40, Inset = true },
	}
	local Keys = { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" }
	for Index, Cell in Cells do
		local F = Instance.new("Frame")
		F.Name = `C{Index}`
		F.Position = UDim2.fromOffset(Cell.X, Cell.Y)
		F.Size = UDim2.fromOffset(Cell.W, Cell.H)
		F.BackgroundTransparency = 1
		F.BorderSizePixel = 0
		if Cell.Radii then
			local Corner = Instance.new("UICorner")
			for Place, Key in Keys do
				(Corner :: any)[Key] = UDim.new(0, Cell.Radii[Place])
			end
			Corner.Parent = F
		end
		local Shadow = Instance.new("UIShadow")
		Shadow.Color = Color3.new(1, 1, 1)
		Shadow.BlurRadius = UDim.new(0, Cell.Blur)
		Shadow.Transparency = Cell.Clear or 0
		if Cell.Spread then
			Shadow.Spread = UDim2.fromOffset(Cell.Spread, Cell.Spread)
		end
		if Cell.Move then
			Shadow.Offset = UDim2.fromOffset(Cell.Move[1], Cell.Move[2])
		end
		if Cell.Inset then
			Shadow.Inset = true
		end
		Shadow.Parent = F
		F.Parent = Target
	end
end
