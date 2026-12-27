-- r-interface compare --viewport 1100x340 --time 0.3 --background 0,0,0
-- See-through inner strokes of square frames that are less than two strokes wide or high, unturned and turned
return function(Target)
	for Turn = 0, 1 do
		for Row, H in { 3, 6, 9, 12, 16, 30 } do
			for Column, W in { 2, 4, 6, 8, 10, 12, 16, 30 } do
				local Frame = Instance.new("Frame")
				Frame.Name = `Thin_{Turn}_{W}x{H}`
				Frame.BackgroundTransparency = 1
				Frame.BorderSizePixel = 0
				Frame.Position = UDim2.fromOffset(30 + Turn * 520 + (Column - 1) * 58, 30 + (Row - 1) * 50)
				Frame.Size = UDim2.fromOffset(W, H)
				Frame.Rotation = Turn * 25
				local Stroke = Instance.new("UIStroke")
				Stroke.Color = Color3.new(1, 1, 1)
				Stroke.Thickness = 6
				Stroke.Transparency = 0.5
				Stroke.LineJoinMode = Enum.LineJoinMode.Miter
				Stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
				Stroke.BorderStrokePosition = Enum.BorderStrokePosition.Inner
				Stroke.Parent = Frame
				Frame.Parent = Target
			end
		end
	end
end
