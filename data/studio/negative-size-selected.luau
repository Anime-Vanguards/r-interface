-- Client only (GuiService.SelectedObject): in a playtest, Target a 600 x 300 Frame in a ScreenGui with IgnoreGuiInset
-- The gamepad's outline around a selected Frame of a negative size: the default one, and a SelectionImageObject sized by scale
return function(Target)
	local Case = 0 -- 0 to 7: the four signs, with the default outline and then with a SelectionImageObject
	local Sign = ({ Vector2.new(1, 1), Vector2.new(-1, 1), Vector2.new(1, -1), Vector2.new(-1, -1) })[Case % 4 + 1]
	local Object = Instance.new("Frame")
	Object.BorderSizePixel = 0
	Object.BackgroundColor3 = Color3.new(1, 1, 1)
	Object.Position = UDim2.fromOffset(if Sign.X < 0 then 300 else 200, if Sign.Y < 0 then 160 else 100)
	Object.Size = UDim2.fromOffset(100 * Sign.X, 60 * Sign.Y)
	Object.Selectable = true
	if Case >= 4 then
		local Image = Instance.new("Frame")
		Image.BorderSizePixel = 0
		Image.BackgroundColor3 = Color3.new(1, 0, 0)
		Image.BackgroundTransparency = 0.5
		Image.Position = UDim2.new(0.25, 5, 0.25, 0)
		Image.Size = UDim2.new(1, 20, 1, 10)
		Object.SelectionImageObject = Image
	end
	Object.Parent = Target
	game:GetService("GuiService").SelectedObject = Object
end
