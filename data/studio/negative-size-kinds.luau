-- r-interface compare --viewport 1840x520 --time 1.5 --background 0,0,60
-- What text, images and a ViewportFrame of a negative width, height or both draw, below those of the usual size; then frames of a
-- width or height of 0, the other one negative or not
return function(Target)
	local BIG = ({ Medium = 0, Large = 4, Larger = 8, Largest = 12 })[game:GetService("GuiService").PreferredTextSize.Name] or 0
	local White, Red, Green, Blue = Color3.new(1, 1, 1), Color3.new(1, 0, 0), Color3.new(0, 1, 0), Color3.new(0.2, 0.3, 0.6)
	local function New(Class, Name, X, Y, W, H, Parent)
		local Object = Instance.new(Class) :: any
		Object.Name = Name
		Object.BorderSizePixel = 0
		Object.BackgroundColor3 = Blue
		Object.Position = UDim2.fromOffset(X, Y)
		Object.Size = UDim2.fromOffset(W, H)
		Object.Parent = Parent or Target
		return Object
	end
	local function Gradient(Parent)
		local Object = Instance.new("UIGradient")
		Object.Color = ColorSequence.new(Red, Green)
		Object.Parent = Parent
	end
	local Kinds = {
		"Text", "TextClip", "TextGradient", "TextGradientClip", "TextWrapEnd", "TextScaled", "TextTurned", "TextRich", "TextStroke",
		"Button", "GroupText", "ImageGradient", "ImageSlice", "ImageTile", "ImageFit", "ImageCrop", "ImageTurned", "Viewport",
	}
	for Row, Sign in { Vector2.new(1, 1), Vector2.new(-1, 1), Vector2.new(1, -1), Vector2.new(-1, -1) } do
		for Column, Kind in Kinds do
			local W, H = 70 * Sign.X, 56 * Sign.Y
			local X, Y = 20 + (Column - 1) * 100 + (if W < 0 then 70 else 0), 20 + (Row - 1) * 104 + (if H < 0 then 56 else 0)
			local Class = if Kind:find("^Image") then "ImageLabel" elseif Kind == "Viewport" then "ViewportFrame" elseif Kind == "Button" then "TextButton" elseif Kind == "GroupText" then "CanvasGroup" else "TextLabel"
			local Object = New(Class, `{Kind} {Sign.X} {Sign.Y}`, X, Y, W, H)
			local Label = if Kind == "GroupText" then New("TextLabel", "Label", 0, 0, 0, 0, Object) elseif Class:find("^Text") then Object else nil
			if Kind == "GroupText" then
				Label.Size = UDim2.fromScale(1, 1)
				Label.BackgroundTransparency = 1
			end
			if Label then
				Label.Text = "Left wide words"
				Label.TextSize = 16 - BIG
				Label.TextColor3 = White
				Label.TextXAlignment = Enum.TextXAlignment.Left
				Label.TextYAlignment = Enum.TextYAlignment.Top
			end
			if Kind:find("Clip") then
				Object.ClipsDescendants = true
			end
			if Kind:find("Gradient") then
				Gradient(Object)
			end
			if Kind == "TextWrapEnd" then
				Object.TextWrapped = true
				Object.TextXAlignment = Enum.TextXAlignment.Right
				Object.TextYAlignment = Enum.TextYAlignment.Bottom
			elseif Kind == "TextScaled" then
				Object.TextScaled = true
			elseif Kind == "TextTurned" then
				Object.Rotation = 25
				Gradient(Object)
			elseif Kind == "TextRich" then
				Object.RichText = true
				Object.Text = "<u>Left</u> <s>wide</s>"
				Gradient(Object)
			elseif Kind == "TextStroke" then
				local Stroke = Instance.new("UIStroke")
				Stroke.Color = Red
				Stroke.Thickness = 2
				Stroke.Parent = Object
			elseif Class == "ImageLabel" then
				Object.Image = if Kind == "ImageSlice" then "rbxasset://textures/ui/SelectionBox.png" else "rbxasset://textures/ui/GuiImagePlaceholder.png"
				Object.ScaleType = if Kind == "ImageSlice" then Enum.ScaleType.Slice elseif Kind == "ImageTile" then Enum.ScaleType.Tile elseif Kind == "ImageFit" then Enum.ScaleType.Fit elseif Kind == "ImageCrop" then Enum.ScaleType.Crop else Enum.ScaleType.Stretch
				Object.SliceCenter = Rect.new(19, 19, 43, 43)
				Object.TileSize = UDim2.fromScale(0.4, 0.5)
				Object.Rotation = if Kind == "ImageTurned" then 25 else 0
			elseif Kind == "Viewport" then
				local Part = Instance.new("Part")
				Part.Anchored = true
				Part.Size = Vector3.new(4, 2, 2)
				Part.Color = Red
				Part.Material = Enum.Material.SmoothPlastic
				Part.CFrame = CFrame.new(1, 0.5, 0)
				Part.Parent = Object
				local Camera = Instance.new("Camera")
				Camera.FieldOfView = 50
				Camera.CFrame = CFrame.lookAt(Vector3.new(0, 0, 10), Vector3.zero)
				Camera.Parent = Object
				Object.CurrentCamera = Camera
				Object.Ambient = White
				Object.LightColor = Color3.new()
			end
		end
	end
	local Sizes = { Vector2.new(44, 0), Vector2.new(-44, 0), Vector2.new(0, 28), Vector2.new(0, -28), Vector2.new(0, 0) }
	for Row, Kind in { "Spread", "Border" } do
		for Column, Size in Sizes do
			local X, Y = 40 + (Column - 1) * 100 + (Row - 1) * 540, 460
			local Object = New("Frame", `{Kind} {Size.X}x{Size.Y}`, if Size.X < 0 then X + 44 else X, if Size.Y < 0 then Y + 28 else Y, Size.X, Size.Y)
			if Kind == "Border" then
				Object.BorderSizePixel = 5
				Object.BorderColor3 = Red
			else
				local Shadow = Instance.new("UIShadow") :: any
				Shadow.Color = Red
				Shadow.Transparency = 0
				Shadow.Offset = UDim2.fromOffset(0, 0)
				Shadow.Spread = UDim2.fromOffset(8, 8)
				Shadow.BlurRadius = UDim.new()
				Shadow.Parent = Object
			end
		end
	end
end
