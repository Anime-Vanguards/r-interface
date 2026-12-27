-- r-interface compare --viewport 1200x500 --time 0.3 --background 0,0,0
-- White 9-slices (WhiteSquare) under a UICorner whose radii differ, each part rounded by itself: the parts are 10 px, some radii
-- 7.5 px at a device scale of 1.25, so a 2x2 block of screen pixels can lie across two corners
return function(Target)
	local Keys = { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" }
	local Index = 0
	for Line, Radii in { { 0, 6, 2, 0 }, { 6, 0, 0, 2 }, { 0, 0, 6, 2 }, { 2, 6, 0, 0 } } do
		for _, Size in { { 56, 52 }, { 52, 56 }, { 52, 52 }, { 56, 56 } } do
			for _, Shift in { 0, 0.4, 0.8 } do
				local Object = Instance.new("ImageLabel")
				Object.Name = `Slice{Index + 1}`
				Object.BackgroundTransparency = 1
				Object.Image = "rbxasset://textures/ui/InGameMenu/WhiteSquare.png"
				Object.ScaleType = Enum.ScaleType.Slice
				Object.SliceCenter = Rect.new(20, 20, 44, 44)
				Object.SliceScale = 0.4
				Object.AnchorPoint = Vector2.new(0.5, 0.5)
				Object.Position = UDim2.fromOffset(52 + Shift + Index % 12 * 96, 52 + Shift + Index // 12 * 120)
				Object.Size = UDim2.fromOffset(Size[1], Size[2])
				Object.BorderSizePixel = 0
				local Corner = Instance.new("UICorner")
				for Side, Key in Keys do
					(Corner :: any)[Key] = UDim.new(0, Radii[Side])
				end
				Corner.Parent = Object
				Object.Parent = Target
				Index += 1
			end
		end
	end
end
