-- compare: --viewport 1500x900 --time 0.3 --background 0,0,0
-- UIShadow Mode = Text beside the straight stem of an L: BlurRadius by TextSize and UIScale. The preferred text size is
-- taken off, which Studio adds after the UIScale: the letters are drawn 90, 45, 90 and 180 px large
return function(Target)
	local BIG = ({ Medium = 0, Large = 4, Larger = 8, Largest = 12 })[game:GetService("GuiService").PreferredTextSize.Name] or 0
	local Bold = Font.new("rbxasset://fonts/families/SourceSansPro.json", Enum.FontWeight.Bold)
	for Row, Kind in { { 90, 1 }, { 45, 1 }, { 45, 2 }, { 90, 2 } } do
		for Index, Blur in { 0.5, 1, 2, 4, 8, 16, 32 } do
			local L = Instance.new("TextLabel")
			L.Name = `R{Row}_{Index}`
			L.Position = UDim2.fromOffset(10 + (Index - 1) * 212, 10 + (Row - 1) * 220)
			L.Size = UDim2.fromOffset(200 / Kind[2], 200 / Kind[2])
			L.BackgroundTransparency = 1
			L.BorderSizePixel = 0
			L.Text = "L"
			L.TextTransparency = 1
			L.FontFace = Bold
			L.TextSize = Kind[1] - BIG / Kind[2]
			local S = Instance.new("UIShadow")
			S.Mode = Enum.ApplyShadowMode.Text
			S.Color = Color3.new(1, 1, 1)
			S.BlurRadius = UDim.new(0, Blur)
			S.Parent = L
			if Kind[2] ~= 1 then
				local U = Instance.new("UIScale")
				U.Scale = Kind[2]
				U.Parent = L
			end
			L.Parent = Target
		end
	end
end
