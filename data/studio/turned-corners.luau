-- r-interface compare --viewport 1200x1030 --time 0.3 --background 0,0,0
-- White images (WhiteSquare), CanvasGroups and frames under a UICorner whose radii are all 0, one of whose radii is 0, all round,
-- and without one; turned by 10, 30, 45, -65, 90, 180 and 270 degrees. Below them 9-slices turned by 90, 180 and 270 degrees, each
-- part rounded by itself: their sizes put pixel centers on the seams between the parts on one axis, on both or on none
return function(Target)
	local White = "rbxasset://textures/ui/InGameMenu/WhiteSquare.png"
	local Keys = { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" }
	local function Shape(Kind, Name, X, Y, W, H, Radii, Rotation)
		local Object
		if Kind == "Image" then
			Object = Instance.new("ImageLabel")
			Object.BackgroundTransparency = 1
			Object.Image = White
		elseif Kind == "Frame" then
			Object = Instance.new("Frame")
			Object.BackgroundColor3 = Color3.new(1, 1, 1)
		else
			Object = Instance.new("CanvasGroup")
			Object.BackgroundTransparency = 1
			local Fill = Instance.new("Frame")
			Fill.Size = UDim2.fromScale(1, 1)
			Fill.BackgroundColor3 = Color3.new(1, 1, 1)
			Fill.BorderSizePixel = 0
			Fill.Parent = Object
		end
		Object.Name = Name
		Object.AnchorPoint = Vector2.new(0.5, 0.5)
		Object.Position = UDim2.fromOffset(X, Y)
		Object.Size = UDim2.fromOffset(W, H)
		Object.Rotation = Rotation
		Object.BorderSizePixel = 0
		if Radii then
			local Corner = Instance.new("UICorner")
			for Index, Key in Keys do
				(Corner :: any)[Key] = UDim.new(0, Radii[Index])
			end
			Corner.Parent = Object
		end
		Object.Parent = Target
	end
	local Turns = { 10, 30, 45, -65, 90, 180, 270 }
	local Sets = { { "Zero", { 0, 0, 0, 0 } }, { "None" }, { "One", { 10, 10, 0, 10 } }, { "Round", { 8, 14, 8, 20 } } }
	for Row, Kind in { "Image", "Group", "Frame" } do
		for SetIndex, Set in Sets do
			for Index, Turn in Turns do
				local Column = (SetIndex - 1) % 2 * 7 + Index - 1
				local Line = (Row - 1) * 2 + (SetIndex - 1) // 2
				Shape(Kind, `{Kind}{Set[1]}A{Turn}`, 44 + Column * 84 + Column % 3, 46 + Line * 88 + Column % 2, 50 + Column % 2, 38 + Column // 2 % 2, Set[2], Turn)
			end
		end
	end
	local Index = 0
	for Line, Radii in { { 0, 6, 2, 0 }, { 6, 0, 0, 2 }, { 0, 0, 6, 2 }, { 2, 6, 0, 0 } } do
		for _, Size in { { 56, 52 }, { 52, 56 }, { 52, 52 }, { 56, 56 } } do
			for _, Turn in { 90, 180, 270 } do
				local Object = Instance.new("ImageLabel")
				Object.Name = `Slice{Index + 1}`
				Object.BackgroundTransparency = 1
				Object.Image = "rbxasset://textures/ui/InGameMenu/WhiteSquare.png"
				Object.ScaleType = Enum.ScaleType.Slice
				Object.SliceCenter = Rect.new(20, 20, 44, 44)
				Object.SliceScale = 0.4
				Object.AnchorPoint = Vector2.new(0.5, 0.5)
				Object.Position = UDim2.fromOffset(52 + Index % 12 * 96, 584 + Index // 12 * 120)
				Object.Size = UDim2.fromOffset(Size[1], Size[2])
				Object.Rotation = Turn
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
