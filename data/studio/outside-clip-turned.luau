-- r-interface compare --viewport 2200x1244 --time 0.3 --background 0,0,0
-- Objects far outside a clip whose strokes reach into it, by what lies between them and the clip: nothing, a turned parent, a turned
-- parent and an unturned one, a turn that the object takes back, and a parent that takes it back
return function(Target)
	local Row = 0
	for _, Kind in { "Plain", "Own", "Turned", "Deeper", "Back", "InBack", "GroupTurned", "GroupBack", "Whole", "OwnWhole", "ClipInBack" } do
		for Column, Way in { Vector2.new(0, -1), Vector2.new(0, 1), Vector2.new(-1, 0), Vector2.new(1, 0) } do
			for Step, D in { 0, 27, 33, 60, 100 } do
				local Clip = Instance.new(if Kind:sub(1, 5) == "Group" then "CanvasGroup" else "Frame")
				Clip.Name = "Clip"
				Clip.BackgroundTransparency = 1
				Clip.ClipsDescendants = true
				Clip.Position = UDim2.fromOffset(180 + ((Column - 1) * 5 + Step - 1) * 90, if Kind == "ClipInBack" then 1100 else 60 + Row * 70)
				Clip.Size = UDim2.fromOffset(60, 60)
				if Kind == "ClipInBack" then
					-- the clip itself lies in a turned parent and takes its turn back
					local Outer = Instance.new("Frame")
					Outer.Name = "Outer"
					Outer.BackgroundTransparency = 1
					Outer.Position = Clip.Position
					Outer.Size = Clip.Size
					Outer.Rotation = 45
					Outer.Parent = Target
					Clip.Position = UDim2.fromOffset(0, 0)
					Clip.Rotation = -45
					Clip.Parent = Outer
				else
					Clip.Parent = Target
				end
				local function Layer(Parent, Rotation)
					local Frame = Instance.new("Frame")
					Frame.Name = "Layer"
					Frame.BackgroundTransparency = 1
					Frame.AnchorPoint = Vector2.new(0.5, 0.5)
					Frame.Position = UDim2.fromScale(0.5, 0.5)
					Frame.Size = UDim2.fromOffset(40, 40)
					Frame.Rotation = Rotation
					Frame.Parent = Parent
					return Frame
				end
				local Parent, Turn, Own, Side = Clip, 0, 0, 60
				if Kind == "Own" then
					Own = 45
				elseif Kind == "OwnWhole" then
					Own = 360
				elseif Kind == "Whole" then
					Parent, Side = Layer(Clip, 360), 40
				elseif Kind == "Turned" or Kind == "GroupTurned" then
					Parent, Turn, Side = Layer(Clip, 45), 45, 40
				elseif Kind == "Deeper" then
					Parent, Turn, Side = Layer(Layer(Clip, 45), 0), 45, 40
				elseif Kind == "Back" or Kind == "GroupBack" then
					Parent, Turn, Own, Side = Layer(Clip, 45), 45, -45, 40
				elseif Kind == "InBack" then
					Parent, Side = Layer(Layer(Clip, 45), -45), 40
				end
				local At = Way * (30 + D)
				local A = math.rad(-Turn)
				local Object = Instance.new("Frame")
				Object.Name = `{Kind} {if Column == 1 then "above" elseif Column == 2 then "below" elseif Column == 3 then "left" else "right"} {D}`
				Object.BorderSizePixel = 0
				Object.BackgroundColor3 = Color3.new(1, 1, 1)
				Object.AnchorPoint = Vector2.new(0.5, 0.5)
				Object.Position = UDim2.fromScale(0.5 + (At.X * math.cos(A) - At.Y * math.sin(A)) / Side, 0.5 + (At.X * math.sin(A) + At.Y * math.cos(A)) / Side)
				Object.Size = UDim2.fromOffset(60, 60)
				Object.Rotation = Own
				local Stroke = Instance.new("UIStroke")
				Stroke.Color = Color3.new(1, 1, 1)
				Stroke.Thickness = 150
				Stroke.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
				Stroke.Parent = Object
				Object.Parent = Parent
			end
		end
		Row += 1
	end
end
