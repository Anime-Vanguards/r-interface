local Label, Rich, Service = "TextLabel", "ui/rich-text", "TextService"
local Classes = { "TextLabel", "TextButton", "TextBox" }

-- (SourceSans: "With the exception of the Font.Legacy font", a new label's, "each font will render text with the line height equal
-- to the TextLabel.TextSize property")
local function Text(Gui, Props, Class)
	local A = New(Class or Label, { Size = UDim2.fromOffset(400, 100), TextSize = 20, Font = Enum.Font.SourceSans }, nil)
	for Name, Value in Props do
		A[Name] = Value
	end
	A.Parent = Gui
	Frames()
	return A
end

Case(Label, "LineHeight defaulting to 1.0; OpenTypeFeatures defaults to an empty string; TextDirection.Auto; TextTruncate.None", function()
	for _, Class in Classes do
		local A = Instance.new(Class)
		Eq(A.LineHeight, 1, Class .. ".LineHeight")
		Eq(A.OpenTypeFeatures, "", Class .. ".OpenTypeFeatures")
		Eq(A.OpenTypeFeaturesError, "", Class .. ".OpenTypeFeaturesError")
		Eq(A.TextDirection, Enum.TextDirection.Auto, Class .. ".TextDirection")
		Eq(A.TextTruncate, Enum.TextTruncate.None, Class .. ".TextTruncate")
	end
end, { covers = { "TextLabel.LineHeight", "TextLabel.OpenTypeFeatures", "TextLabel.TextDirection", "TextButton.TextDirection", "TextBox.TextDirection", "TextLabel.TextTruncate" } })

Case("TextLabel.ContentText", "RichText false: <b>Hello,<br/> world!</b>", function(Gui)
	for _, Class in Classes do
		Eq(Text(Gui, { Text = "<b>Hello,<br/> world!</b>" }, Class).ContentText, "<b>Hello,<br/> world!</b>", Class)
	end
end)

Case("TextLabel.FontFace", "This property is kept in sync with the TextLabel.Font property, such that when setting TextLabel.FontFace, the font is set to the corresponding Font value or to Font.Unknown if there are no matches", function()
	for _, Class in Classes do
		local A = Instance.new(Class)
		A.FontFace = Font.fromEnum(Enum.Font.GothamBold)
		Eq(A.Font, Enum.Font.GothamBold, Class)
		A.FontFace = Font.new("rbxasset://fonts/families/GothamSSm.json", Enum.FontWeight.Thin, Enum.FontStyle.Italic)
		Eq(A.Font, Enum.Font.Unknown, Class)
		A.Font = Enum.Font.Code
		Eq(A.FontFace, Font.fromEnum(Enum.Font.Code), Class)
	end
end)

Case("TextLabel.LineHeight", "Controls the height of lines as a multiple of the font's em square size by scaling the spacing between lines of text", function(Gui)
	local One = Text(Gui, { Text = "a\nb\nc" })
	local Two = Text(Gui, { Text = "a\nb\nc", LineHeight = 2 })
	Is(Two.TextBounds.Y > One.TextBounds.Y + 30, "taller: " .. One.TextBounds.Y .. " and " .. Two.TextBounds.Y)
end, "font")

Case("TextLabel.TextSize", "determines the height of one line of rendered text", function(Gui)
	for _, Size in { 12, 20, 48 } do
		Near(Text(Gui, { Text = "Ab", TextSize = Size }).TextBounds.Y, Size, "size " .. Size, 1)
	end
end, "font")

Case("TextLabel.MaxVisibleGraphemes", "Changing the property does not change the position or size of the visible graphemes; the layout will be calculated as if all graphemes are visible. Setting the property to -1 disables the limit", function(Gui)
	Eq(Instance.new(Label).MaxVisibleGraphemes, -1, "default")
	local A = Text(Gui, { Text = "one two three" })
	local Bounds = A.TextBounds
	A.MaxVisibleGraphemes = 2
	Frames()
	Eq(A.TextBounds, Bounds)
end, "font")

Case("TextLabel.TextBounds", "Using TextService:GetTextSize(), you can predict what TextLabel.TextBounds will be given a string, Font, TextSize, and frame size", function(Gui)
	local A = Text(Gui, { Text = "one two three four five", TextSize = 18, Font = Enum.Font.SourceSans, TextWrapped = true, Size = UDim2.fromOffset(90, 300) })
	Near(TextService:GetTextSize(A.Text, 18, Enum.Font.SourceSans, A.AbsoluteSize), A.TextBounds, "size", 1.5)
end, "font")

Case("TextLabel.TextFits", "true when the text rendered by the TextLabel fits entirely within the element's AbsoluteSize, and false when the text is too large", function(Gui)
	for _, Class in Classes do
		local A = Text(Gui, { Text = "one two three" }, Class)
		Eq(A.TextFits, true, Class)
		A.Size = UDim2.fromOffset(30, 100)
		Frames()
		Eq(A.TextFits, false, Class .. " narrow")
	end
end, "font")

Case("TextLabel.TextScaled", "When enabled, TextLabel.TextSize is ignored and TextLabel.TextWrapped is automatically enabled", function(Gui)
	for _, Class in Classes do
		local A = Text(Gui, { Text = "one two three four", TextScaled = true, TextSize = 5, Size = UDim2.fromOffset(100, 90) }, Class)
		Eq(A.TextWrapped, true, Class .. ".TextWrapped")
		Is(A.TextBounds.Y > 40, Class .. " fills its height, " .. A.TextBounds.Y)
		Is(A.TextFits, Class .. " fits")
	end
end, "font")

Case("TextLabel.TextScaled", "AutomaticSize ... scale the font size up to the maximum font size (100) if there are no size constraints", function(Gui)
	local A = Text(Gui, { Text = "A", TextScaled = true, Size = UDim2.fromOffset(700, 500) })
	Near(A.TextBounds.Y, 100, "height", 1)
end, "font")

Case("TextLabel.TextWrapped", "render text on multiple lines within a TextLabel element's space so that TextLabel.TextBounds will never exceed the GuiBase2d.AbsoluteSize of the element", function(Gui)
	for _, Class in Classes do
		local A = Text(Gui, { Text = "one two three four five six seven", TextWrapped = true, Size = UDim2.fromOffset(70, 200) }, Class)
		Is(A.TextBounds.X <= 70 and A.TextBounds.Y >= 60, Class .. " " .. tostring(A.TextBounds))
	end
end, "font")

Case("TextLabel.TextWrapped", "should a long unbroken word exceed the width of the element, that word will be broken into multiple lines", function(Gui)
	local A = Text(Gui, { Text = "mmmmmmmmmmmmmmmmmmmmmmmm", TextWrapped = true, Size = UDim2.fromOffset(70, 400) })
	Is(A.TextBounds.X <= 70 and A.TextBounds.Y >= 60, tostring(A.TextBounds))
end, "font")

Case("TextLabel.TextWrapped", "If further line breaks would cause the vertical height of the text to exceed the vertical height of the element, then that line will not be rendered at all", function(Gui)
	local A = Text(Gui, { Text = "one two three four five six seven", TextWrapped = true, Size = UDim2.fromOffset(70, 45) })
	Is(A.TextBounds.Y <= 45, "TextBounds " .. tostring(A.TextBounds))
	Eq(A.TextFits, false, "TextFits")
end, "font")

Case("TextLabel.TextXAlignment", "this property won't affect the read-only properties TextLabel.TextBounds and TextLabel.TextFits", function(Gui)
	local A = Text(Gui, { Text = "one two three" })
	local Bounds, Fits = A.TextBounds, A.TextFits
	for _, X in Enum.TextXAlignment:GetEnumItems() do
		for _, Y in Enum.TextYAlignment:GetEnumItems() do
			A.TextXAlignment, A.TextYAlignment = X, Y
			Frames()
			Eq(A.TextBounds, Bounds)
			Eq(A.TextFits, Fits)
		end
	end
end, "font")

Case("TextTruncate", "Word boundaries are respected if possible [AtEnd]... the text is truncated inside of that word [SplitWord]", function(Gui)
	-- (SplitWord keeps more of the line than AtEnd; both stay in the label)
	local Wide = {}
	for _, Mode in { "None", "AtEnd", "SplitWord" } do
		Wide[Mode] = Text(Gui, { Text = "Long text is truncated extraordinarily", Size = UDim2.fromOffset(210, 30), TextTruncate = Enum.TextTruncate[Mode] }).TextBounds.X
	end
	Is(Wide.None > 210, "None runs over: " .. Wide.None)
	Is(Wide.AtEnd <= 210 and Wide.SplitWord <= 210, "truncated text stays inside")
	Is(Wide.AtEnd < Wide.SplitWord, "AtEnd " .. Wide.AtEnd .. " keeps whole words, SplitWord " .. Wide.SplitWord)
end, { font = true, covers = { "TextLabel.TextTruncate", "Enum.TextTruncate.None", "Enum.TextTruncate.AtEnd", "Enum.TextTruncate.SplitWord" } })

Case("TextLabel.TextWrap", "determines whether or not text should wrap [TextWrap]; determines the color of text [TextColor]", function()
	for _, Class in Classes do
		local A = Instance.new(Class)
		A.TextWrap = true
		Eq(A.TextWrapped, true, Class)
		A.TextColor = BrickColor.new("Bright red")
		Near(A.TextColor3.R, BrickColor.new("Bright red").Color.R, Class)
	end
end)

local function Shown(Gui, Source)
	return Text(Gui, { RichText = true, Text = Source }).ContentText
end

Case(Rich, "you must include both an opening and closing tag around the formatted text; every supported tag", function(Gui)
	for Source, Want in {
		["Use a <b>bold title</b>"] = "Use a bold title",
		["<b><i><u>Formatted text</u></i></b>"] = "Formatted text",
		['I want the <font color="#FF7800">orange</font> candy.'] = "I want the orange candy.",
		['I want the <font color="rgb(255,125,0)">orange</font> candy.'] = "I want the orange candy.",
		['<font size="40">This is big.</font> <font size="20">This is small.</font>'] = "This is big. This is small.",
		['<font face="Michroma">This is Michroma face.</font>'] = "This is Michroma face.",
		['<font family="rbxasset://fonts/families/Michroma.json">This is Michroma face.</font>'] = "This is Michroma face.",
		['This is normal. <font weight="heavy">This is heavy.</font>'] = "This is normal. This is heavy.",
		['This is normal. <font weight="900">This is heavy.</font>'] = "This is normal. This is heavy.",
		['Text at <font transparency="0.5">50% transparency</font>.'] = "Text at 50% transparency.",
		['You won <stroke color="#00A2FF" thickness="2" transparency="0.25" joins="miter">25 gems</stroke>.'] = "You won 25 gems.",
		['You won <stroke color="#00A2FF" th="2" tr="0.25" sizing="scaled">25 gems</stroke>.'] = "You won 25 gems.",
		['You won <stroke sizing="fixed" joins="bevel">25 gems</stroke>.'] = "You won 25 gems.",
		["Text <i>italicized</i>."] = "Text italicized.",
		["Text <u>underlined</u>."] = "Text underlined.",
		["Text with <s>strikethrough</s> applied."] = "Text with strikethrough applied.",
		['Text <mark color="#009966" transparency="0">highlighted</mark>.'] = "Text highlighted.",
		["After this is a comment...<!--This does not appear in the final text--> and now more text..."] = "After this is a comment... and now more text...",
	} do
		Eq(Shown(Gui, Source), Want, Source)
	end
end, { covers = { "TextLabel.RichText" } })

Case(Rich, "Font weight can be a case-insensitive string name including Thin, ExtraLight, Light, Regular, Medium, SemiBold, Bold, ExtraBold, or Heavy; it can also be a number in factors of 100 between 100 and 900", function(Gui)
	for _, Weight in { "Thin", "ExtraLight", "Light", "Regular", "Medium", "SemiBold", "Bold", "ExtraBold", "Heavy", "hEaVy", "100", "200", "300", "400", "500", "600", "700", "800", "900" } do
		Eq(Shown(Gui, '<font weight="' .. Weight .. '">a</font>'), "a", Weight)
	end
end, { covers = { "TextLabel.RichText" } })

Case(Rich, "Escape forms: &lt; &gt; &quot; &apos; &amp;", function(Gui)
	for Source, Want in {
		["10 &lt; 100"] = "10 < 100",
		["100 &gt; 10"] = "100 > 10",
		["Meet &quot;Diva Dragonslayer&quot;"] = 'Meet "Diva Dragonslayer"',
		["Diva&apos;s pet is a falcon!"] = "Diva's pet is a falcon!",
		["Render another escape form <b>&amp;lt;</b> by escaping an ampersand"] = "Render another escape form &lt; by escaping an ampersand",
	} do
		Eq(Shown(Gui, Source), Want, Source)
	end
end, { covers = { "TextLabel.RichText" } })

Case(Rich, "New line occurs after this sentence.<br />Next sentence...", function(Gui)
	local One = Text(Gui, { RichText = true, Text = "First." })
	for _, Tag in { "<br />", "<br/>" } do
		Is(Text(Gui, { RichText = true, Text = "First." .. Tag .. "Next" }).TextBounds.Y > One.TextBounds.Y * 1.5, Tag)
	end
end, { font = true, covers = { "TextLabel.RichText" } })

Case(Rich, "<font size> sets the size of its text", function(Gui)
	local A = Text(Gui, { RichText = true, Text = '<font size="40">Ab</font>', TextSize = 10 })
	Near(A.TextBounds.Y, 40, "height", 1)
end, { font = true, covers = { "TextLabel.RichText" } })

Case(Rich, "<uppercase>Uppercase</uppercase> makes words read loudly! <uc>Uppercase</uc>", function(Gui)
	local Want = Text(Gui, { Text = "UPPERCASE" }).TextBounds
	for _, Tag in { "uppercase", "uc" } do
		Eq(Text(Gui, { RichText = true, Text = "<" .. Tag .. ">Uppercase</" .. Tag .. ">" }).TextBounds, Want, Tag)
	end
end, { font = true, covers = { "TextLabel.RichText" } })

Case(Rich, "<smallcaps> </smallcaps> <sc> </sc>", function(Gui)
	local Big = Text(Gui, { Text = "DIVA" }).TextBounds.X
	for _, Tag in { "smallcaps", "sc" } do
		local Width = Text(Gui, { RichText = true, Text = "<" .. Tag .. ">diva</" .. Tag .. ">" }).TextBounds.X
		Is(Width < Big, Tag .. " is smaller than capitals")
	end
end, { font = true, covers = { "TextLabel.RichText" } })

Case("TextBox.RichText", "when the TextBox has this property enabled and the box gains focus, the player will be able to edit and interact with the complete XML string. When focus is lost, the text will automatically parse and render the tags as rich text", function(Gui)
	local A = Text(Gui, { RichText = true, Text = "<b>Hi</b>", ClearTextOnFocus = false }, "TextBox")
	local Parsed = A.TextBounds.X
	A:CaptureFocus()
	Frames()
	Is(A.TextBounds.X > Parsed * 1.5, "the tags show while focused")
	A:ReleaseFocus()
	Frames()
	Eq(A.TextBounds.X, Parsed, "and are parsed again")
end, "font")

Case("TextService:GetTextBoundsAsync", "Computes the Vector2 dimensions (in pixels) that will be taken up with text when using parameters defined in a GetTextBoundsParams object", function(Gui)
	local A = Text(Gui, { Text = "one two three four", TextWrapped = true, Size = UDim2.fromOffset(80, 300), FontFace = Font.fromEnum(Enum.Font.SourceSans) })
	local Params = Instance.new("GetTextBoundsParams")
	Params.Text, Params.Font, Params.Size, Params.Width = A.Text, A.FontFace, 20, 80
	local Got
	task.spawn(function()
		Got = TextService:GetTextBoundsAsync(Params)
	end)
	Frames(3)
	Is(Got, "it returned")
	Near(Got, A.TextBounds, "bounds", 1.5)
end, "font")

Case("TextService:GetFamilyInfoAsync", "Returns a table containing the name and faces of a font family", function()
	local Got
	task.spawn(function()
		Got = TextService:GetFamilyInfoAsync("rbxasset://fonts/families/SourceSansPro.json")
	end)
	Frames(3)
	Is(Got and type(Got.Name) == "string" and type(Got.Faces) == "table" and #Got.Faces > 0, "Name and Faces")
end, "font")

Case("TextService:GetTextSizeOffsetAsync", "Returns the offset used to up-scale text based on GuiService.PreferredTextSize", function()
	local Got
	task.spawn(function()
		Got = TextService:GetTextSizeOffsetAsync(20, Font.fromEnum(Enum.Font.SourceSans))
	end)
	Frames(3)
	Eq(GuiService.PreferredTextSize, Enum.PreferredTextSize.Medium)
	Eq(Got, 0, "the offset at Medium")
end)
