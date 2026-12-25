-- compare: --viewport 2690x1160 --time 0.3 --background 0,0,0
-- UIShadow Mode = Text: rows 1 to 4, letters, weights and fonts at TextSize 100 under BlurRadius 0, 12, 30 and 60 (the strength of
-- a glow doesn't depend on the glyph); rows 5 to 8, sizes about 56, where the glow's end changes. The preferred text size is taken off
return function(Target)
	local BIG = ({ Medium = 0, Large = 4, Larger = 8, Largest = 12 })[game:GetService("GuiService").PreferredTextSize.Name] or 0
	local Top = 0
	local function Row(Width: number, Height: number, Cells: { { any } })
		for Index, Cell in Cells do
			local Text, Family, Weight, Size, Blur = table.unpack(Cell)
			local L = Instance.new("TextLabel")
			L.Position = UDim2.fromOffset((Index - 1) * Width, Top)
			L.Size = UDim2.fromOffset(Width, Height)
			L.BackgroundTransparency = 1
			L.BorderSizePixel = 0
			L.Text = Text
			L.TextTransparency = 1
			L.FontFace = Font.new(`rbxasset://fonts/families/{Family}.json`, Weight)
			L.TextSize = Size - BIG
			local S = Instance.new("UIShadow")
			S.Mode = Enum.ApplyShadowMode.Text
			S.Color = Color3.new(1, 1, 1)
			S.BlurRadius = UDim.new(0, Blur)
			S.Parent = L
			L.Parent = Target
		end
		Top += Height
	end
	local Bold, Regular = Enum.FontWeight.Bold, Enum.FontWeight.Regular
	for _, Blur in { 0, 12, 30, 60 } do
		local Cells = {}
		for _, Text in { "I", "L", "E", "H", "M", "l", "r" } do
			table.insert(Cells, { Text, "SourceSansPro", Bold, 100, Blur })
		end
		for _, Text in { "I", "H" } do
			table.insert(Cells, { Text, "SourceSansPro", Regular, 100, Blur })
		end
		for _, Text in { "I", "H", "p" } do
			table.insert(Cells, { Text, "Arimo", Regular, 100, Blur })
		end
		table.insert(Cells, { "L      L", "SourceSansPro", Bold, 100, Blur })
		Row(205, 170, Cells)
	end
	for _, Kind in { { 1 / 2, 120 }, { 1 / 3, 110 }, { 1, 110 } } do
		local Cells = {}
		for _, Size in { 8, 10, 12, 16, 20, 24, 28, 32, 36, 40, 44, 46, 48, 49, 50, 51, 52, 54, 56, 60 } do
			-- (to the nearest whole pixel, a half to the even one)
			local Blur = math.round(Size * Kind[1])
			if Size == 49 and Kind[1] == 1 / 2 then
				Blur = 24
			end
			table.insert(Cells, { "L", "SourceSansPro", Bold, Size, Blur })
		end
		Row(134, Kind[2], Cells)
	end
	local Cells = {}
	for _, Size in { 24, 40, 48, 50, 52, 56, 64, 72, 80, 100 } do
		table.insert(Cells, { "H", "Arimo", Regular, Size, Size / 2 })
	end
	Row(240, 140, Cells)
end
