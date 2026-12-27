-- compare: --viewport 1900x1070 --time 0.3 --background 0,0,0
-- text-glow-line-ends.luau's lines under a BlurRadius of 16 and 32, with room for their glow at a device scale of 1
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
	for Index, Kind in { { 20, 25 }, { 45, 11 }, { 90, 5 }, { 30, 1 }, { 20, 1 }, { 45, 1 }, { 90, 1 }, { 60, 8 } } do
		Line(`u {Kind[1]} {Kind[2]} 16`, 5 + (Index - 1) % 4 * 474, 5 + (Index - 1) // 4 * 180, 468, 176, "u", Kind[1], Kind[2], 125, 16)
	end
	for Index, Kind in { { 20, 25 }, { 90, 5 }, { 45, 11 }, { 20, 1 } } do
		Line(`u {Kind[1]} {Kind[2]} 32`, 5 + (Index - 1) % 2 * 948, 365 + (Index - 1) // 2 * 350, 942, 346, "u", Kind[1], Kind[2], 245, 32)
	end
end
