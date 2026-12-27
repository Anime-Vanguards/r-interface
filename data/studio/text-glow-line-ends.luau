-- compare: --viewport 1900x1070 --time 0.3 --background 0,0,0
-- How the glow of underlines and strikethroughs (UIShadow Mode = Text) fades and ends where no letter is near: long and short
-- lines of spaces, by BlurRadius and TextSize. Taken at device scales of 1, 1.5, 2 and 3 for text-glow-lines.json
return function(Target)
	local Black = Instance.new("Frame")
	Black.Name = "Black"
	Black.Size = UDim2.fromScale(1, 1)
	Black.BackgroundColor3 = Color3.new(0, 0, 0)
	Black.BorderSizePixel = 0
	Black.Parent = Target
	-- A line of `Spaces` spaces between two I, `Clear` px of spaces from each
	local function Line(Name, X, Y, W, H, Tag, Size, Spaces, Clear, Blur)
		local Gap = string.rep(" ", math.ceil(Clear / (Size * 0.17)))
		local L = Instance.new("TextLabel")
		L.Name = Name
		L.Position = UDim2.fromOffset(X, Y)
		L.Size = UDim2.fromOffset(W, H)
		L.BackgroundTransparency = 1
		L.BorderSizePixel = 0
		L.RichText = true
		L.Text = `I{Gap}<{Tag}>{string.rep(" ", Spaces)}</{Tag}>{Gap}I`
		L.TextTransparency = 1
		L.FontFace = Font.new("rbxasset://fonts/families/SourceSansPro.json", Enum.FontWeight.Bold)
		L.TextSize = Size
		local S = Instance.new("UIShadow")
		S.Mode = Enum.ApplyShadowMode.Text
		S.Color = Color3.new(1, 1, 1)
		S.BlurRadius = UDim.new(0, Blur)
		S.Parent = L
		L.Parent = Black
	end
	local Top = 5
	for _, Kind in { { "u", 20, 25 }, { "u", 20, 1 }, { "u", 45, 11 }, { "u", 45, 1 }, { "u", 90, 5 }, { "u", 90, 1 }, { "s", 30, 16 }, { "s", 30, 2 } } do
		local Tag, Size, Spaces = Kind[1], Kind[2], Kind[3]
		for Index, Blur in { 0, 1, 2, 4, 8 } do
			Line(`{Tag} {Size} {Spaces} {Blur}`, 5 + (Index - 1) * 378, Top, 372, 130, Tag, Size, Spaces, 60, Blur)
		end
		Top += 132
	end
end
