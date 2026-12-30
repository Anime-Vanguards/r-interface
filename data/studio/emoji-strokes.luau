-- r-interface compare --viewport 1285x650 --time 0.3 --background 20,20,26
-- What a stroke does to a letter and a colour emoji beside it: strokes of 0 px and wide ones, the text itself shown, half and not at all
return function(Target)
	local function Stroke(Thickness, Transparency)
		return { Thickness = Thickness, Transparency = Transparency or 0 }
	end
	local Kinds = {
		{ Name = "None" },
		{ Name = "Thin", Stroke = Stroke(0.001) },
		{ Name = "Tenth", Stroke = Stroke(0.04) },
		{ Name = "ThinHalf", Stroke = Stroke(0.001, 0.5) },
		{ Name = "Wide", Stroke = Stroke(3) },
		{ Name = "TagZero", Tag = 'thickness="0"' },
		{ Name = "TagThin", Tag = 'thickness="0.001"' },
		{ Name = "TagNegative", Tag = 'thickness="-4"' },
		{ Name = "TagZeroHalf", Tag = 'thickness="0" transparency="0.5"' },
		{ Name = "TagWide", Tag = 'thickness="3"' },
		{ Name = "Legacy", Legacy = true },
		{ Name = "ThinLegacy", Stroke = Stroke(0.001), Legacy = true },
	}
	-- (the text's own transparency, then a run's in place of it)
	local Rows = { { "Shown", 0 }, { "Half", 0.5 }, { "Clear", 1 }, { "RunClear", 0, 1 }, { "Big", 1 }, { "Plain", 1 } }
	for Column, Kind in Kinds do
		for Row, Look in Rows do
			local Label = Instance.new("TextLabel")
			Label.Name = Kind.Name .. Look[1]
			Label.Position = UDim2.fromOffset(5 + (Column - 1) * 106, 5 + (Row - 1) * 106)
			Label.Size = UDim2.fromOffset(100, 100)
			Label.BorderSizePixel = 0
			Label.BackgroundColor3 = Color3.fromRGB(70, 74, 90)
			Label.TextColor3 = Color3.new(1, 1, 1)
			Label.FontFace = Font.new("rbxasset://fonts/families/GothamSSm.json", Enum.FontWeight.Bold)
			Label.TextSize = if Look[1] == "Big" then 44 else 30
			Label.RichText = Look[1] ~= "Plain"
			local Text = "H\u{1F600}"
			if Kind.Tag then
				Text = `<stroke color="#dc1e1e" {Kind.Tag}>{Text}</stroke>`
			end
			if Look[3] then
				Text = `<font transparency="{Look[3]}">{Text}</font>`
			end
			Label.Text = if Look[1] == "Plain" then "H\u{1F600}" else Text
			Label.TextTransparency = Look[2] :: number
			Label.TextStrokeColor3 = Color3.fromRGB(250, 230, 20)
			Label.TextStrokeTransparency = if Kind.Legacy then 0 else 1
			if Kind.Stroke then
				local UIStroke = Instance.new("UIStroke") :: any
				UIStroke.Color = Color3.fromRGB(220, 30, 30)
				for Key, Value in Kind.Stroke do
					UIStroke[Key] = Value
				end
				UIStroke.Parent = Label
			end
			Label.Parent = Target
		end
	end
end
