-- UIGradient colours at places where only the Transparency has a keypoint, and at the ends of a list with close
-- keypoints: opaque strips on black, so each pixel is the gradient's own colour. The last three fade.
-- compare: --viewport 840x420 --time 0.2 --background 0,0,0
return function(Target)
	local function Colors(Keys)
		local List = {}
		for _, K in Keys do
			table.insert(List, ColorSequenceKeypoint.new(K[1], Color3.new(K[2], K[3], K[4])))
		end
		return ColorSequence.new(List)
	end
	local function Numbers(Keys)
		local List = {}
		for _, K in Keys do
			table.insert(List, NumberSequenceKeypoint.new(K[1], K[2]))
		end
		return NumberSequence.new(List)
	end
	local WhiteBlack = { { 0, 1, 1, 1 }, { 1, 0, 0, 0 } }
	local RedBlue = { { 0, 1, 0, 0 }, { 1, 0, 0, 1 } }
	local Three = { { 0, 1, 0.8, 0 }, { 0.4, 1, 0, 0.5 }, { 1, 0, 0.2, 0.6 } }
	local Close = { { 0, 0, 0, 0 }, { 0.3, 1, 1, 1 }, { 0.8, 0, 0, 0 }, { 0.801, 1, 1, 1 }, { 1, 0, 0, 0 } }
	local Strips = {
		{ WhiteBlack, { { 0, 0 }, { 1, 0 } } },
		{ WhiteBlack, { { 0, 0 }, { 0.5, 0 }, { 1, 0 } } },
		{ WhiteBlack, { { 0, 0 }, { 0.15, 0 }, { 0.85, 0 }, { 1, 0 } } },
		{ RedBlue, { { 0, 0 }, { 0.5, 0 }, { 1, 0 } } },
		{ RedBlue, { { 0, 0 }, { 0.7, 0 }, { 1, 0 } } },
		{ Three, { { 0, 0 }, { 0.7, 0 }, { 1, 0 } } },
		{ Close, { { 0, 0 }, { 1, 0 } }, 4 },
		{ Close, { { 0, 0 }, { 1, 0 } }, 1 },
		{ Close, { { 0, 0 }, { 1, 0 } }, 0.5 },
		{ WhiteBlack, { { 0, 1 }, { 0.5, 0 }, { 1, 1 } } },
		{ RedBlue, { { 0, 0 }, { 0.7, 0 }, { 1, 1 } } },
		{ Three, { { 0, 1 }, { 0.15, 0 }, { 0.85, 0 }, { 1, 1 } } },
	}
	for Index, Strip in Strips do
		local Frame = Instance.new("Frame")
		Frame.Name = `Strip{Index}`
		Frame.Position = UDim2.fromOffset(20, Index * 32 - 20)
		Frame.Size = UDim2.fromOffset(800, 24)
		Frame.BackgroundColor3 = Color3.new(1, 1, 1)
		Frame.BorderSizePixel = 0
		local Gradient = Instance.new("UIGradient")
		Gradient.Color = Colors(Strip[1])
		Gradient.Transparency = Numbers(Strip[2])
		Gradient.Scale = Strip[3] or 1
		Gradient.Parent = Frame
		Frame.Parent = Target
	end
end
