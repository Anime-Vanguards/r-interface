-- r-interface compare --viewport 1200x800 --time 0.3 --background 0,0,0
-- Turned shapes much larger than the screen: two images of 7200 px of which a corner shows, frames of 1900 px with one square corner
return function(Target)
	local Keys = { "TopLeftRadius", "TopRightRadius", "BottomRightRadius", "BottomLeftRadius" }
	local function Shape(Class, Name, X, Y, W, H, Radii, Rotation)
		local Object: any = Instance.new(Class)
		if Class == "ImageLabel" then
			Object.BackgroundTransparency = 1
			Object.Image = "rbxasset://textures/ui/InGameMenu/WhiteSquare.png"
		else
			Object.BackgroundColor3 = Color3.new(1, 1, 1)
		end
		Object.Name = Name
		Object.AnchorPoint = Vector2.new(0.5, 0.5)
		Object.Position = UDim2.fromOffset(X, Y)
		Object.Size = UDim2.fromOffset(W, H)
		Object.Rotation = Rotation
		Object.BorderSizePixel = 0
		local Corner = Instance.new("UICorner")
		for Index, Key in Keys do
			(Corner :: any)[Key] = UDim.new(0, Radii[Index])
		end
		Corner.Parent = Object
		Object.Parent = Target
	end
	Shape("ImageLabel", "Large", 3250, 4810, 7200, 7200, { 10, 10, 10, 10 }, 10)
	Shape("ImageLabel", "LargeOne", 900 + 5091, 700, 7200, 7200, { 10, 10, 10, 0 }, 45)
	Shape("Frame", "FrameTopLeft", 500 + 822.7 , 60 + 475, 1900, 80, { 0, 10, 10, 10 }, 30)
	Shape("Frame", "FrameBottomLeft", 200 + 893, 160 + 325, 1900, 80, { 10, 10, 10, 0 }, 20)
	Shape("Frame", "FrameRound", 60 + 822.7, 260 + 475, 1900, 80, { 10, 10, 10, 10 }, 30)
end
