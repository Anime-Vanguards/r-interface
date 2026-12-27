-- compare: --viewport 1200x800 --time 0.3 --background 0,0,0
-- UIShadow without blur by the turn it has on the screen, a row each: 180, 90, 270, 360, a turn that a holder's cancels (90 and
-- 20 degrees, the frame off its middle), 45, 179.99 and none. At a device scale of 1.25 most of the edges lie on pixel centers.
return function(Target)
	local Rows = { { 180 }, { 90 }, { 270 }, { 360 }, { -90, 90 }, { -20, 20 }, { 45 }, { 179.99 }, { 0 } }
	local Cells = {
		{ 2, 0, 8 }, { 2, 0, 10 }, { 1, 0, 8 }, { 2, 8, 8 }, { 1, 8, 10 },
		{ 2, 0, 8, "Inset" }, { 1, 0, 12, "Inset" }, { 2, 8, 8, "Inset" },
		{ 2, 0, 8, "Cut" }, { 1, 8, 10, "Cut" }, { 2, 0 }, { 1, 0 },
	}
	for Row, Turn in Rows do
		for Column, Cell in Cells do
			local X, Y = 28 + (Column - 1) * 96 + Cell[1], 28 + (Row - 1) * 84 + Cell[1]
			local F = Instance.new("Frame")
			F.Name = `R{Row}C{Column}`
			F.Size = UDim2.fromOffset(40, 24)
			F.BorderSizePixel = 0
			F.Rotation = Turn[1]
			F.BackgroundColor3 = Cell[3] and Color3.new(0, 0, 0) or Color3.new(1, 1, 1)
			if Cell[2] > 0 then
				local Corner = Instance.new("UICorner")
				Corner.CornerRadius = UDim.new(0, Cell[2])
				Corner.Parent = F
			end
			if Cell[3] then
				local Shadow = Instance.new("UIShadow")
				Shadow.Color = Color3.new(1, 1, 1)
				Shadow.BlurRadius = UDim.new(0, 0)
				Shadow.Spread = UDim2.fromOffset(Cell[3], Cell[3])
				Shadow.Inset = Cell[4] == "Inset"
				Shadow.ShowBehindParent = Cell[4] ~= "Cut"
				Shadow.Parent = F
			end
			local Holder = F
			if Turn[2] then
				Holder = Instance.new("Frame")
				Holder.Name = `H{Row}C{Column}`
				Holder.Size = UDim2.fromOffset(54, 24)
				Holder.BackgroundTransparency = 1
				Holder.Rotation = Turn[2]
				F.Position = UDim2.fromOffset(9, 3)
				F.Parent = Holder
			end
			Holder.Position = UDim2.fromOffset(X, Y)
			Holder.Parent = Target
		end
	end
end
