-- What the clicks in outside-clip.json's `hits` were read on: three bars that stand upright, their centers above a clip
return function(Screen)
	-- a 160 x 20 bar that stands upright, its center 20 px above a clip of 200 x 200: turned itself, turned by its parent, and
	-- turned back in a turned parent
	for Index, Kind in { "Own", "Parent", "Back" } do
		local Clip = Instance.new("Frame")
		Clip.Name = "Clip"
		Clip.ClipsDescendants = true
		Clip.Position = UDim2.fromOffset(300 * Index, 300)
		Clip.Size = UDim2.fromOffset(200, 200)
		Clip.Parent = Screen
		local Parent = Clip
		if Kind ~= "Own" then
			Parent = Instance.new("Frame")
			Parent.Name = "Turned"
			Parent.Rotation = 90
			Parent.Position = UDim2.fromOffset(20, 20)
			Parent.Size = UDim2.fromOffset(160, 160)
			Parent.Parent = Clip
		end
		local Bar = Instance.new("Frame")
		Bar.Name = Kind
		Bar.AnchorPoint = Vector2.new(0.5, 0.5)
		Bar.Position = if Kind == "Own" then UDim2.fromOffset(100, -20) else UDim2.fromOffset(-40, 80)
		Bar.Size = if Kind == "Back" then UDim2.fromOffset(20, 160) else UDim2.fromOffset(160, 20)
		Bar.Rotation = if Kind == "Own" then 90 elseif Kind == "Back" then -90 else 0
		Bar.Parent = Parent
	end
end
