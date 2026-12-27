-- r-interface compare --viewport 900x420 --time 0.3 --background 0,0,0
-- White 9-slices (WhiteSquare) and frames under a UICorner whose radii differ, of parts an odd number of pixels wide or high: their
-- middle column or row has its centers on the line between two corners
return function(Target)
	local Keys = { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" }
	local Index = 0
	for _, Radii in { { 0, 6, 2, 0 }, { 6, 0, 0, 2 }, { 0, 0, 6, 2 }, { 2, 6, 0, 0 } } do
		for _, Kind in { 0.26, 0.22, 0.3, 0.36, 0 } do
			for _, Size in { { 22, 22 }, { 23, 21 }, { 21, 24 }, { 24, 23 } } do
				local Slice = Kind > 0
				local Object: any = Instance.new(if Slice then "ImageLabel" else "Frame")
				Object.Name = `{if Slice then "Slice" else "Frame"}{Index + 1}`
				if Slice then
					Object.BackgroundTransparency = 1
					Object.Image = "rbxasset://textures/ui/InGameMenu/WhiteSquare.png"
					Object.ScaleType = Enum.ScaleType.Slice
					Object.SliceCenter = Rect.new(20, 20, 44, 44)
					Object.SliceScale = Kind
				else
					Object.BackgroundColor3 = Color3.new(1, 1, 1)
				end
				Object.BorderSizePixel = 0
				Object.Position = UDim2.fromOffset(18 + Index % 20 * 43, 20 + Index // 20 * 95)
				Object.Size = if Slice then UDim2.fromOffset(Size[1], Size[2]) else UDim2.fromOffset(Size[1] - 15, Size[2] - 14)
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
