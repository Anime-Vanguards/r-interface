-- r-interface compare --viewport 1285x650 --time 0.3 --background 20,20,26
-- Which strokes a text draws: every kind of UIStroke, alone and two in a row, with and without TextStroke and a <stroke> tag
return function(Target)
	local Red = { Thickness = 3, Color = Color3.fromRGB(220, 30, 30) }
	local Blue = { Thickness = 5, Color = Color3.fromRGB(30, 30, 220) }
	local function With(Stroke, Changes)
		local Copy = table.clone(Stroke) :: any
		for Key, Value in Changes do
			Copy[Key] = Value
		end
		return Copy
	end
	local Border = With(Red, { ApplyStrokeMode = Enum.ApplyStrokeMode.Border })
	local Kinds = {
		{ "None" },
		{ "One", Red },
		{ "Thin", With(Red, { Thickness = 0.001, LineJoinMode = Enum.LineJoinMode.Miter }) },
		{ "Zero", With(Red, { Thickness = 0 }) },
		{ "Negative", With(Red, { Thickness = -3 }) },
		{ "Clear", With(Red, { Transparency = 1 }) },
		{ "Off", With(Red, { Enabled = false }) },
		{ "Border", Border },
		{ "Two", Red, Blue },
		{ "TwoBack", Blue, Red },
		{ "TwoRaised", With(Red, { ZIndex = 5 }), Blue },
		{ "TwoMoved", Red, Blue },
		{ "ZeroFirst", With(Red, { Thickness = 0 }), Blue },
		{ "NegativeFirst", With(Red, { Thickness = -3 }), Blue },
		{ "ClearFirst", With(Red, { Transparency = 1 }), Blue },
		{ "OffFirst", With(Red, { Enabled = false }), Blue },
		{ "BorderFirst", Border, Blue },
	}
	local Tags = { "", ' thickness="4"', ' thickness="0" joins="bevel"', ' thickness="4" transparency="1"', ' thickness="-4" joins="miter"' }
	for Column, Kind in Kinds do
		for Row = 0, 9 do
			local Tag, Legacy = Tags[Row // 2 + 1], Row % 2 == 1
			local Label = Instance.new(if Column % 3 == 0 then "TextButton" elseif Column % 3 == 1 then "TextLabel" else "TextBox") :: any
			Label.Name = `{Kind[1]}{Row // 2}{if Legacy then "Legacy" else ""}`
			Label.Position = UDim2.fromOffset(5 + (Column - 1) * 75, 5 + Row * 64)
			Label.Size = UDim2.fromOffset(69, 58)
			Label.BorderSizePixel = 0
			Label.BackgroundColor3 = Color3.fromRGB(70, 74, 90)
			Label.TextColor3 = Color3.new(1, 1, 1)
			Label.FontFace = Font.new("rbxasset://fonts/families/GothamSSm.json", Enum.FontWeight.Bold)
			Label.TextSize = 24
			Label.RichText = true
			-- (a run each: the left one in the tag, if there is one)
			Label.Text = if Row < 2 then "<b>H</b> H" else `<stroke color="#1ec83c"{Tag}>H</stroke> H`
			Label.TextStrokeColor3 = Color3.fromRGB(250, 230, 20)
			Label.TextStrokeTransparency = if Legacy then 0 else 1
			for Index = 2, #Kind do
				local Stroke = Instance.new("UIStroke") :: any
				for Key, Value in Kind[Index] :: any do
					Stroke[Key] = Value
				end
				Stroke.Parent = Label
			end
			if Kind[1] == "TwoMoved" then
				local First = Label:FindFirstChildOfClass("UIStroke")
				First.Parent = nil
				First.Parent = Label
			end
			Label.Parent = Target
		end
	end
end
