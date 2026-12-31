-- r-interface compare --viewport 1290x450 --time 0.3 --background 0,0,0
-- Underlines and strikethroughs at every text size from 8 to 100, under spaces, so that nothing else is drawn
return function(Target)
	-- (a PC whose Preferred Text Size is Large adds 4 to every TextSize)
	local Extra = ({ Medium = 0, Large = 4, Larger = 8, Largest = 12 })[game:GetService("GuiService").PreferredTextSize.Name] or 0
	for Index = 0, 92 do
		local Size = 8 + Index
		for Side, Tag in { "u", "s" } do
			local Label = Instance.new("TextLabel")
			Label.Name = `{Tag}{Size}`
			Label.Position = UDim2.fromOffset(4 + Index % 24 * 53 + (Side - 1) * 26, 4 + Index // 24 * 111)
			Label.Size = UDim2.fromOffset(24, 107)
			Label.BorderSizePixel = 0
			Label.BackgroundColor3 = Color3.fromRGB(0, 0, 200)
			Label.TextColor3 = Color3.new(1, 1, 1)
			Label.FontFace = Font.new("rbxasset://fonts/families/SourceSansPro.json")
			Label.TextSize = Size - Extra
			Label.RichText = true
			Label.TextXAlignment = Enum.TextXAlignment.Left
			Label.TextYAlignment = Enum.TextYAlignment.Top
			Label.Text = `<{Tag}>{string.rep("\u{A0}", if Size < 30 then 3 else 1)}</{Tag}>`
			Label.Parent = Target
		end
	end
end
