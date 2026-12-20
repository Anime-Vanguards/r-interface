local Label = "TextLabel"
local Classes = { "TextLabel", "TextButton", "TextBox" }
local Others = { "TextButton", "TextBox" }

-- A text object in the case's ScreenGui, in SourceSans at size 20 in a 400 x 100 box unless `Props` says otherwise
local function Text(Gui, Props, Class)
	local A = New(Class or Label, { Size = UDim2.fromOffset(400, 100), TextSize = 20, Font = Enum.Font.SourceSans }, nil)
	for Name, Value in Props do
		A[Name] = Value
	end
	A.Parent = Gui
	Frames()
	return A
end

-- TextLabel and TextButton

Case("TextLabel.Font", "This property is kept in sync with the FontFace property [TextBox: When setting Font, the FontFace property will be set to Font.fromEnum(value)]", function()
	for _, Class in Classes do
		local A = Instance.new(Class)
		for _, Item in { Enum.Font.Code, Enum.Font.Merriweather, Enum.Font.SourceSansBold } do
			A.Font = Item
			Eq(A.FontFace, Font.fromEnum(Item), Class .. " " .. Item.Name)
		end
	end
end, { covers = { "TextButton.Font", "TextBox.Font" } })

Case("TextButton.FontFace", "when setting FontFace, the font is set to the corresponding Font value or to Font.Unknown if there are no matches", function()
	for _, Class in Others do
		local A = Instance.new(Class)
		A.FontFace = Font.fromEnum(Enum.Font.Oswald)
		Eq(A.Font, Enum.Font.Oswald, Class)
		A.FontFace = Font.new("rbxassetid://1")
		Eq(A.Font, Enum.Font.Unknown, Class .. " unmatched")
	end
end, { covers = { "TextBox.FontFace" } })

Case("TextLabel.Font", "With the exception of the Font.Legacy font, each font will render text with the line height equal to the TextSize property", function(Gui)
	for _, Item in Enum.Font:GetEnumItems() do
		if Item ~= Enum.Font.Legacy and Item ~= Enum.Font.Unknown then
			Near(Text(Gui, { Text = "Ab", Font = Item, TextSize = 30 }).TextBounds.Y, 30, Item.Name, 1)
		end
	end
end, "font")

Case("TextLabel.Font", "The Font.Code font ... each character has the exact same width and height ratio of 1:2, where the width of each character is approximately half the TextSize property", function(Gui)
	local Thin = Text(Gui, { Text = "iiiiiiiiii", Font = Enum.Font.Code, TextSize = 40 }).TextBounds
	local Wide = Text(Gui, { Text = "MMMMMMMMMM", Font = Enum.Font.Code, TextSize = 40 }).TextBounds
	Near(Thin.X, Wide.X, "the same width for i and M", 0.5)
	Near(Wide.X / 10, 20, "a character's width", 2)
end, "font")

Case("TextLabel.LocalizedText", "It defaults to an empty string and can't be set from a script", function()
	local A = Instance.new(Label)
	Eq(A.LocalizedText, "", "default")
	Is(not pcall(function()
		A.LocalizedText = "x"
	end), "setting it throws")
end)

Case("TextLabel.LocalizedText", "when no translation applies, it falls back to the label's own text", function(Gui)
	Eq(Text(Gui, { Text = "Untranslated words" }).LocalizedText, "Untranslated words")
end)

Case("TextLabel.OpenTypeFeaturesError", "It defaults to an empty string, which indicates that the requested features were applied successfully", function(Gui)
	for _, Class in Classes do
		Eq(Instance.new(Class).OpenTypeFeaturesError, "", Class .. " default")
		local A = Text(Gui, { Text = "0123", OpenTypeFeatures = "zero" }, Class)
		Eq(A.OpenTypeFeaturesError, "", Class .. " zero")
	end
end, { covers = { "TextButton.OpenTypeFeaturesError", "TextBox.OpenTypeFeaturesError" } })

Case("TextLabel.OpenTypeFeaturesError", "Failed to parse features. / Unsupported feature: <tag> / Partial feature enabling not supported.", function(Gui)
	local A = Text(Gui, { Text = "0123" })
	for Features, Want in {
		["!!!"] = "Failed to parse features.",
		["abcd"] = "Unsupported feature: abcd",
		["zero[1:3]"] = "Partial feature enabling not supported.",
	} do
		A.OpenTypeFeatures = Features
		Frames()
		Eq(A.OpenTypeFeaturesError, Want, Features)
	end
end)

Case("TextButton.OpenTypeFeatures", "Whitespace around each tag is ignored. Defaults to an empty string", function(Gui)
	for _, Class in Others do
		Eq(Instance.new(Class).OpenTypeFeatures, "", Class .. " default")
		local A = Text(Gui, { Text = "0123", OpenTypeFeatures = " zero , ss03 " }, Class)
		Eq(A.OpenTypeFeaturesError, "", Class)
	end
end, { covers = { "TextBox.OpenTypeFeatures" } })

Case("TextButton.OpenTypeFeaturesError", "Read-only message produced when a tag in OpenTypeFeatures can't be applied, for example, when a tag fails to parse, isn't supported, or uses unsupported partial (bracketed) enabling", function(Gui)
	for _, Class in Others do
		local A = Text(Gui, { Text = "0123" }, Class)
		for _, Features in { "!!!", "abcd", "zero[1:3]" } do
			A.OpenTypeFeatures = Features
			Frames()
			Is(A.OpenTypeFeaturesError ~= "", Class .. " " .. Features .. " has an error")
		end
		A.OpenTypeFeatures = "zero"
		Frames()
		Eq(A.OpenTypeFeaturesError, "", Class .. " empty again once the value applies")
		Is(not pcall(function()
			A.OpenTypeFeaturesError = "x"
		end), Class .. " read-only")
	end
end, { covers = { "TextBox.OpenTypeFeaturesError" } })

Case("TextLabel.Text", "This property may contain newline characters. Similarly, this property may contain a tab character, but it will render as a space instead", function(Gui)
	-- (a tab is four spaces of its face and size, each rounded half up to a whole device px: at device scale 1.5 the recording
	-- ui-text/tabs gives "a\tb" 24, 37 and 70 wide in Source Sans at 14, 24 and 47, against "a    b" 22, 37 and 70. This runner
	-- is at scale 1, where the rule makes "a\tb" 21, 37 and 72 (Source Sans's space is 2.39, 3.98 and 7.64 px, so a tab 8, 16
	-- and 32) and "a    b" 22, 37 and 71; scene ui-text/tabs-1x asks Studio the same at 1)
	local Want, WantFour = { [14] = 21, [24] = 37, [47] = 72 }, { [14] = 22, [24] = 37, [47] = 71 }
	for _, Class in Classes do
		for _, Size in { 14, 24, 47 } do
			if Class == Label or Size == 24 then
				local function Width(Say)
					return Text(Gui, { Text = Say, TextSize = Size, Size = UDim2.fromOffset(180, 32) }, Class).TextBounds.X
				end
				local At = Class .. " at " .. Size
				local Tab, Space, Four = Width("a\tb"), Width("a b"), Width("a    b")
				Is(Tab > Space, At .. ": a tab is wider than a space, " .. Tab .. " and " .. Space)
				Eq(Tab, Want[Size], At .. ": a tab is four spaces each rounded to a whole px")
				Eq(Four, WantFour[Size], At .. ": four spaces typed one after another")
			end
		end
		local Space = Text(Gui, { Text = "a b" }, Class).TextBounds
		local Two = Text(Gui, { Text = "a\nb" }, Class).TextBounds
		Is(Two.Y > Space.Y * 1.5, Class .. " a newline makes a second line: " .. Space.Y .. " and " .. Two.Y)
	end
end, { font = "studio", covers = { "TextButton.Text", "TextBox.Text" }, studio = "a tab is drawn about four spaces wide: \"a\\tb\" and \"a    b\" are both 37 px and \"a b\" 25 px in Source Sans at size 24, in all three classes, recording ui-text/tabs" })

for _, Class in Classes do
	Case(Class .. ".Text", "This property may contain newline characters", function(Gui)
		local A = Text(Gui, { Text = "one\ntwo\nthree" }, Class)
		Eq(A.Text, "one\ntwo\nthree", "kept")
		Eq(A.ContentText, "one\ntwo\nthree", "rendered")
		local One, Widest = Text(Gui, { Text = "one" }, Class).TextBounds, Text(Gui, { Text = "three" }, Class).TextBounds
		Is(A.TextBounds.Y > One.Y * 2.5, "three lines of " .. One.Y .. " px in " .. A.TextBounds.Y)
		Eq(A.TextBounds.X, Widest.X, "as wide as the widest line")
	end, { font = true })
end

Case("TextLabel.TextYAlignment", "this property won't affect the read-only properties TextBounds and TextFits", function(Gui)
	for _, Class in Classes do
		local A = Text(Gui, { Text = "one two three four", TextWrapped = true, Size = UDim2.fromOffset(60, 40) }, Class)
		local Bounds, Fits = A.TextBounds, A.TextFits
		for _, Y in Enum.TextYAlignment:GetEnumItems() do
			for _, X in Enum.TextXAlignment:GetEnumItems() do
				A.TextXAlignment, A.TextYAlignment = X, Y
				Frames()
				Eq(A.TextBounds, Bounds, Class .. " " .. X.Name .. " " .. Y.Name)
				Eq(A.TextFits, Fits, Class .. " " .. X.Name .. " " .. Y.Name)
			end
		end
	end
end, { font = true, covers = { "TextButton.TextXAlignment", "TextButton.TextYAlignment", "TextBox.TextXAlignment", "TextBox.TextYAlignment" } })

Case("TextButton.ContentText", "RichText false: <b>Hello,<br/> world!</b>; RichText true: Hello,<br/> world!", function(Gui)
	for _, Class in Others do
		local A = Text(Gui, { Text = "<b>Hello,<br/> world!</b>" }, Class)
		Eq(A.ContentText, "<b>Hello,<br/> world!</b>", Class .. " plain")
		A.RichText = true
		Frames()
		Eq(A.ContentText, "Hello,\n world!", Class .. " rich")
	end
end, { covers = { "TextBox.ContentText", "TextButton.RichText" } })

Case("TextButton.LineHeight", "Controls the height of lines as a multiple of the font's em square size; Valid values range from 1.0 to 3.0, defaulting to 1.0", function(Gui)
	for _, Class in Others do
		Eq(Instance.new(Class).LineHeight, 1, Class .. " default")
		local One = Text(Gui, { Text = "a\nb\nc" }, Class)
		local Two = Text(Gui, { Text = "a\nb\nc", LineHeight = 2 }, Class)
		Is(Two.TextBounds.Y > One.TextBounds.Y + 30, Class .. " taller: " .. One.TextBounds.Y .. " and " .. Two.TextBounds.Y)
	end
end, { font = true, covers = { "TextBox.LineHeight" } })

Case("TextButton.MaxVisibleGraphemes", "Changing the property does not change the position or size of the visible graphemes; the layout will be calculated as if all graphemes are visible", function(Gui)
	for _, Class in Others do
		local A = Text(Gui, { Text = "one two three" }, Class)
		local Bounds = A.TextBounds
		A.MaxVisibleGraphemes = 2
		Frames()
		Eq(A.TextBounds, Bounds, Class)
		A.MaxVisibleGraphemes = -1
		Frames()
		Eq(A.TextBounds, Bounds, Class .. " -1")
	end
end, { font = true, covers = { "TextBox.MaxVisibleGraphemes" } })

Case("TextBox.MaxVisibleGraphemes", "regardless of whether it's showing the PlaceholderText or Text", function(Gui)
	local A = Text(Gui, { Text = "", PlaceholderText = "type your name here" }, "TextBox")
	local Bounds = A.TextBounds
	A.MaxVisibleGraphemes = 3
	Frames()
	Eq(A.TextBounds, Bounds)
end, "font")

Case("TextButton.TextBounds", "if you try to fit text into a rectangle, this property would reflect the minimum dimensions of the rectangle you'd need in order to fit the text", function(Gui)
	for _, Class in Others do
		local A = Text(Gui, { Text = "one two three" }, Class)
		local Bounds = A.TextBounds
		A.Size = UDim2.fromOffset(math.ceil(Bounds.X), math.ceil(Bounds.Y))
		Frames()
		Eq(A.TextFits, true, Class .. " fits its bounds")
		A.Size = UDim2.fromOffset(math.ceil(Bounds.X) - 4, math.ceil(Bounds.Y))
		Frames()
		Eq(A.TextFits, false, Class .. " narrower than its bounds")
	end
end, { font = true, covers = { "TextBox.TextBounds", "TextButton.TextFits", "TextBox.TextFits" } })

Case("TextButton.TextBounds", "Using TextService:GetTextSize(), you can predict what TextBounds will be given a string, Font, TextSize, and frame size", function(Gui)
	for _, Class in Others do
		local A = Text(Gui, { Text = "one two three four five", TextSize = 18, TextWrapped = true, Size = UDim2.fromOffset(90, 300) }, Class)
		Near(TextService:GetTextSize(A.Text, 18, Enum.Font.SourceSans, A.AbsoluteSize), A.TextBounds, Class, 1.5)
	end
end, { font = true, covers = { "TextBox.TextBounds" } })

Case("TextButton.TextFits", "A boolean representation of whether the button's text fits within the size of it [TextLabel: false when the text is too large and is therefore clipped or truncated]", function(Gui)
	for _, Class in Others do
		local A = Text(Gui, { Text = "one two three four", Size = UDim2.fromOffset(60, 40) }, Class)
		Eq(A.TextFits, false, Class .. " runs over")
		A.TextTruncate = Enum.TextTruncate.AtEnd
		Frames()
		Eq(A.TextFits, false, Class .. " truncated")
		A.TextTruncate = Enum.TextTruncate.None
		A.TextScaled = true
		Frames()
		Eq(A.TextFits, true, Class .. " scaled to fit")
	end
end, { font = true, covers = { "TextBox.TextFits" } })

Case("TextButton.TextScaled", "When enabled, TextSize is ignored and TextWrapped is automatically enabled", function(Gui)
	for _, Class in Others do
		local Small = Text(Gui, { Text = "one two three", TextScaled = true, TextSize = 5, Size = UDim2.fromOffset(120, 80) }, Class)
		local Big = Text(Gui, { Text = "one two three", TextScaled = true, TextSize = 60, Size = UDim2.fromOffset(120, 80) }, Class)
		Eq(Small.TextBounds, Big.TextBounds, Class .. " the same text at any TextSize")
		Eq(Small.TextWrapped, true, Class .. ".TextWrapped")
		Is(Small.TextFits, Class .. " fits")
	end
end, { font = true, covers = { "TextBox.TextScaled" } })

Case("TextButton.TextSize", "This property determines the height of one line of rendered text", function(Gui)
	for _, Class in Others do
		for _, Size in { 12, 20, 48 } do
			Near(Text(Gui, { Text = "Ab", TextSize = Size }, Class).TextBounds.Y, Size, Class .. " size " .. Size, 1)
		end
	end
end, { font = true, covers = { "TextBox.TextSize" } })

Case("TextButton.TextTruncate", "Controls the truncation of the text displayed [TextLabel: It defaults to TextTruncate.None, which leaves text untruncated]", function(Gui)
	for _, Class in Others do
		Eq(Instance.new(Class).TextTruncate, Enum.TextTruncate.None, Class .. " default")
		local Whole = Text(Gui, { Text = "Long text is truncated extraordinarily", Size = UDim2.fromOffset(210, 30) }, Class).TextBounds.X
		local Cut = Text(Gui, { Text = "Long text is truncated extraordinarily", Size = UDim2.fromOffset(210, 30), TextTruncate = Enum.TextTruncate.AtEnd }, Class).TextBounds.X
		Is(Whole > 210, Class .. " None runs over: " .. Whole)
		Is(Cut <= 210, Class .. " AtEnd stays inside: " .. Cut)
	end
end, { font = true, covers = { "TextBox.TextTruncate" } })

Case("TextButton.TextWrapped", "Line breaks will prefer whitespace; should a long unbroken word exceed the width of the element, that word will be broken into multiple lines", function(Gui)
	for _, Class in Others do
		local A = Text(Gui, { Text = "one two three four five six seven", TextWrapped = true, Size = UDim2.fromOffset(70, 300) }, Class)
		Is(A.TextBounds.X <= 70 and A.TextBounds.Y >= 60, Class .. " words " .. tostring(A.TextBounds))
		local B = Text(Gui, { Text = "mmmmmmmmmmmmmmmmmmmmmmmm", TextWrapped = true, Size = UDim2.fromOffset(70, 400) }, Class)
		Is(B.TextBounds.X <= 70 and B.TextBounds.Y >= 60, Class .. " one word " .. tostring(B.TextBounds))
	end
end, { font = true, covers = { "TextBox.TextWrapped" } })

Case("TextButton.TextDirection", "TextLabel.TextDirection, TextButton.TextDirection, and TextBox.TextDirection, which default to TextDirection.Auto", function()
	for _, Class in Others do
		Eq(Instance.new(Class).TextDirection, Enum.TextDirection.Auto, Class)
	end
end, { covers = { "TextBox.TextDirection" } })

-- TextService

Case("TextService:GetTextSize", "GetTextSize() can calculate the dimensions required by a particular text string in a TextLabel or TextButton before such an object is created or text property set", function(Gui)
	for _, Class in { "TextLabel", "TextButton" } do
		local Want = TextService:GetTextSize("one two three four five", 24, Enum.Font.Merriweather, Vector2.new(120, 400))
		local A = Text(Gui, { Text = "one two three four five", TextSize = 24, Font = Enum.Font.Merriweather, TextWrapped = true, Size = UDim2.fromOffset(120, 400) }, Class)
		Near(Want, A.TextBounds, Class, 1.5)
	end
end, "font")

Case("TextService:GetTextSize", "fontSize: The integer representing the font size used. Does not accept an Enum.FontSize value", function()
	Is(not pcall(function()
		TextService:GetTextSize("abc", Enum.FontSize.Size14, Enum.Font.SourceSans, Vector2.new(100, 100))
	end), "an Enum.FontSize throws")
end)

-- Enum.Font

Case("Enum.Font.Unknown", "Set when the GUI object's font face is set to a Font that has no corresponding enum value [Font.fromEnum: Throws an error when called with Font.Unknown]", function()
	for _, Class in Classes do
		local A = Instance.new(Class)
		A.FontFace = Font.new("rbxassetid://1", Enum.FontWeight.Bold, Enum.FontStyle.Italic)
		Eq(A.Font, Enum.Font.Unknown, Class)
	end
	Is(not pcall(Font.fromEnum, Enum.Font.Unknown), "Font.fromEnum(Unknown) throws")
end)

-- (Font.fromEnum's table, and the enum's own lines for the removed Arial and Gotham fonts; r-interface still maps those to
-- Arial.json and GothamSSm.json)
local Families = {
	AmaticSC = "AmaticSC",
	Antique = "RomanAntique",
	Arcade = "PressStart2P",
	Arimo = "Arimo",
	ArimoBold = "Arimo",
	Bangers = "Bangers",
	Bodoni = "AccanthisADFStd",
	BuilderSans = "BuilderSans",
	BuilderSansMedium = "BuilderSans",
	BuilderSansBold = "BuilderSans",
	BuilderSansExtraBold = "BuilderSans",
	Cartoon = "ComicNeueAngular",
	Code = "Inconsolata",
	Creepster = "Creepster",
	DenkOne = "DenkOne",
	Fantasy = "Balthazar",
	Fondamento = "Fondamento",
	FredokaOne = "FredokaOne",
	Garamond = "Guru",
	GrenzeGotisch = "GrenzeGotisch",
	Highway = "HighwayGothic",
	IndieFlower = "IndieFlower",
	JosefinSans = "JosefinSans",
	Jura = "Jura",
	Kalam = "Kalam",
	Legacy = "LegacyArial",
	LuckiestGuy = "LuckiestGuy",
	Merriweather = "Merriweather",
	Michroma = "Michroma",
	Nunito = "Nunito",
	Oswald = "Oswald",
	PatrickHand = "PatrickHand",
	PermanentMarker = "PermanentMarker",
	Roboto = "Roboto",
	RobotoCondensed = "RobotoCondensed",
	RobotoMono = "RobotoMono",
	Sarpanch = "Sarpanch",
	SciFi = "Zekton",
	SourceSans = "SourceSansPro",
	SourceSansBold = "SourceSansPro",
	SourceSansItalic = "SourceSansPro",
	SourceSansLight = "SourceSansPro",
	SourceSansSemibold = "SourceSansPro",
	SpecialElite = "SpecialElite",
	TitilliumWeb = "TitilliumWeb",
	Ubuntu = "Ubuntu",
}
-- The removed items: the family the reference maps each to, the family Studio's Font.fromEnum still names, and the item's weight
local Removed = {
	Arial = { "Arimo", "Arial", Enum.FontWeight.Regular },
	ArialBold = { "Arimo", "Arial", Enum.FontWeight.Bold },
	Gotham = { "Montserrat", "GothamSSm", Enum.FontWeight.Regular },
	GothamMedium = { "Montserrat", "GothamSSm", Enum.FontWeight.Medium },
	GothamBold = { "Montserrat", "GothamSSm", Enum.FontWeight.Bold },
	GothamBlack = { "Montserrat", "GothamSSm", Enum.FontWeight.Heavy },
}

local Names = {}
for Name in Families do
	table.insert(Names, Name)
end
table.sort(Names)
for _, Name in Names do
	local Family = "rbxasset://fonts/families/" .. Families[Name] .. ".json"
	Case("Enum.Font." .. Name, "Font.fromEnum maps Enum.Font." .. Name .. " to " .. Family, function()
		Eq(Font.fromEnum(Enum.Font[Name]).Family, Family, "Font.fromEnum")
		local A = Instance.new(Label)
		A.Font = Enum.Font[Name]
		Eq(A.FontFace.Family, Family, "a label's FontFace")
	end)
end

local Gone = {}
for Name in Removed do
	table.insert(Gone, Name)
end
table.sort(Gone)
for _, Name in Gone do
	local To, Old, Weight = table.unpack(Removed[Name])
	local Family = "rbxasset://fonts/families/" .. To .. ".json"
	local Kept = "rbxasset://fonts/families/" .. Old .. ".json"
	Case("Enum.Font." .. Name, Name .. " has been removed. Using it will map to the " .. To .. " font family of the Font data type (" .. Family .. ")", function(Gui)
		Eq(Font.fromEnum(Enum.Font[Name]), Font.new(Kept, Weight, Enum.FontStyle.Normal), "Font.fromEnum")
		local A = Instance.new(Label)
		A.Font = Enum.Font[Name]
		Eq(A.FontFace.Family, Kept, "a label's FontFace")
		-- (its text measures as the family it maps to at its weight, and not as Source Sans: the recording's label)
		local function Bounds(Face)
			return Text(Gui, { Text = "Hamburgevons 0123, WA.ji!", TextSize = 32, Size = UDim2.fromOffset(900, 40), FontFace = Face }).TextBounds
		end
		-- (the recording measured at device scale 1.5, this runner at 1: the families are compared with each other, not with its pixels)
		local Got = Bounds(Font.fromEnum(Enum.Font[Name]))
		Eq(Got, Bounds(Font.new(Family, Weight)), "measured as " .. To)
		Is(Got ~= Bounds(Font.new("rbxasset://fonts/families/SourceSansPro.json", Weight)), "not as Source Sans: " .. tostring(Got))
	end, { font = "studio", studio = "Font.fromEnum and a label's FontFace keep " .. Kept .. ", and its text measures as " .. To .. "'s (Gotham and Montserrat 363 x 32 px, Arial and Arimo 353 x 32), recording ui-text/font-enum-families" })
end
