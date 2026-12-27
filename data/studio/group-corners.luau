-- r-interface compare --viewport 1200x700 --time 0.3 --background 0,0,0
-- Unturned CanvasGroups (filled by their background, or by a child) and frames under a UICorner, at the four places in a 2 x 2 block of
-- pixels
return function(Target)
	Target:FindFirstAncestorOfClass("ScreenGui").ZIndexBehavior = Enum.ZIndexBehavior.Sibling
	local Back = Instance.new("Frame")
	Back.Size = UDim2.fromScale(1, 1)
	Back.BackgroundColor3 = Color3.new(0, 0, 0)
	Back.BorderSizePixel = 0
	Back.ZIndex = -10
	Back.Parent = Target
	local Keys = { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" }
	local Sets = { { 4, 4, 4, 4 }, { 8, 8, 8, 8 }, { 14, 14, 14, 14 }, { 24, 24, 24, 24 }, { 6, 18, 10, 0 }, { 30, 3, 0, 12 } }
	for Row, Radii in Sets do
		for Column = 0, 11 do
			-- (at 1.5x every place and size is a whole pixel, at 1.25x some are not)
			local Object = Instance.new(if Column % 3 == 2 then "Frame" else "CanvasGroup")
			local Step = Column // 3
			Object.Name = `{Object.ClassName}R{Row}C{Column}`
			Object.Position = UDim2.fromOffset(20 + Column * 96 + Step % 2 * 2, 20 + (Row - 1) * 110 + Step // 2 * 2)
			Object.Size = UDim2.fromOffset(60 + Column % 3 * 2, 52 + Row % 2 * 2)
			Object.BorderSizePixel = 0
			if Object:IsA("CanvasGroup") then
				Object.BackgroundTransparency = Column % 3
				Object.BackgroundColor3 = Color3.new(1, 1, 1)
				if Column % 3 == 1 then
					local Fill = Instance.new("Frame")
					Fill.Size = UDim2.fromScale(1, 1)
					Fill.BackgroundColor3 = Color3.new(1, 1, 1)
					Fill.BorderSizePixel = 0
					Fill.Parent = Object
				end
			else
				Object.BackgroundColor3 = Color3.new(1, 1, 1)
			end
			local Corner = Instance.new("UICorner")
			for Index, Key in Keys do
				(Corner :: any)[Key] = UDim.new(0, Radii[Index])
			end
			Corner.Parent = Object
			Object.Parent = Target
		end
	end
end
