-- r-interface compare --viewport 1200x560 --time 0.3 --background 0,0,0
-- Turned 9-slices under a round UICorner whose SliceCenter has texels on both axes, on one or on neither: a part without texels on an
-- axis is square, and its edges are hard
return function(Target)
	local Centers = { { "Plain", Rect.new(20, 20, 44, 44) }, { "NoX", Rect.new(32, 20, 32, 44) }, { "NoY", Rect.new(20, 32, 44, 32) }, { "NoXY", Rect.new(32, 32, 32, 32) } }
	for Row, Center in Centers do
		for Column, Turn in { 10, 30, 45, -65, 90 } do
			for Side, Radius in { 6, 14 } do
				local Object = Instance.new("ImageLabel")
				Object.Name = `{Center[1]}A{Turn}R{Radius}`
				Object.BackgroundTransparency = 1
				Object.Image = "rbxasset://textures/ui/InGameMenu/WhiteSquare.png"
				Object.ScaleType = Enum.ScaleType.Slice
				Object.SliceCenter = Center[2]
				Object.SliceScale = 0.6
				Object.AnchorPoint = Vector2.new(0.5, 0.5)
				Object.Position = UDim2.fromOffset(60 + ((Side - 1) * 5 + Column - 1) * 118 + Column % 2, 70 + (Row - 1) * 138)
				Object.Size = UDim2.fromOffset(81, 72)
				Object.Rotation = Turn
				Object.BorderSizePixel = 0
				local Corner = Instance.new("UICorner")
				Corner.CornerRadius = UDim.new(0, Radius)
				Corner.Parent = Object
				Object.Parent = Target
			end
		end
	end
end
