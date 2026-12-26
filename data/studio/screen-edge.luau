-- r-interface compare --viewport 2736x1244 --time 0.3 --background 0,0,0
-- Objects 1/64 px over each edge of the screen, touching it and 1/64 px off it, each with something that reaches into the screen
return function(Target)
	local W, H = Target.AbsoluteSize.X, Target.AbsoluteSize.Y
	local Sides = {
		left = { Vector2.new(0, 0.5), Vector2.new(-1, 0) },
		right = { Vector2.new(1, 0.5), Vector2.new(1, 0) },
		top = { Vector2.new(0.5, 0), Vector2.new(0, -1) },
		bottom = { Vector2.new(0.5, 1), Vector2.new(0, 1) },
	}
	local function Make(Class, Parent, Width, Height)
		local Object = Instance.new(Class) :: any
		Object.Name = "Part"
		Object.BackgroundTransparency = 1
		Object.BorderSizePixel = 0
		Object.Size = UDim2.fromOffset(Width, Height)
		Object.Parent = Parent
		return Object
	end
	local function Stroke(Object, Thickness)
		local Extra = Instance.new("UIStroke")
		Extra.Color = Color3.new(1, 1, 1)
		Extra.Thickness = Thickness
		Extra.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
		Extra.Parent = Object
	end
	local Kinds = { "Stroke", "Shadow", "Border", "Text", "Group", "InGroup", "InParent", "InTurned", "TurnedBack", "InClip", "Scaled", "Negative", "Child" }
	for Side, Data in Sides do
		local Edge, Out = Data[1], Data[2]
		local Flat = Out.Y == 0
		for Index, Kind in Kinds do
			for Step, Off in { -1, 0, 1 } do
				local At = 45 + ((Index - 1) * 3 + Step - 1) * 30 + (if Flat then 0 else 300)
				-- the edge's point of this place
				local Place = if Flat then UDim2.new(Edge.X, 0, 0, At) else UDim2.new(0, At, Edge.Y, 0)
				local Parent, Span, Turn = Target, Vector2.new(W, H), 1
				if Kind:sub(1, 2) == "In" or Kind == "TurnedBack" then
					Span = if Flat then Vector2.new(80, 32) else Vector2.new(32, 80)
					Parent = Make(if Kind == "InGroup" then "CanvasGroup" else "Frame", Target, Span.X, Span.Y)
					Parent.AnchorPoint = Vector2.new(0.5, 0.5)
					Parent.Position = Place
					Parent.ClipsDescendants = Kind == "InClip"
					if Kind == "InParent" then
						-- the parent itself lies off the screen
						Parent.Position += UDim2.fromOffset(Out.X * 100, Out.Y * 100)
						Place = UDim2.new(0.5, -Out.X * 100, 0.5, -Out.Y * 100)
					else
						Place = UDim2.fromScale(0.5, 0.5)
					end
					if Kind == "InTurned" or Kind == "TurnedBack" then
						Parent.Rotation = 180
						Turn = -1
					end
				end
				local Class = if Kind == "Text" then "TextLabel" elseif Kind == "Group" then "CanvasGroup" else "Frame"
				local Size = if Kind == "Scaled" then 7 else 14
				local Object = Make(Class, Parent, Size, Size)
				if Kind == "Negative" then
					Object.Size = UDim2.fromOffset(-Size, -Size)
					Turn = -1
				end
				Object.Name = `{Kind} {Side} {Off}/64`
				Object.AnchorPoint = Vector2.new(0.5, 0.5) - Out * 0.5 * Turn
				-- (a negative size goes the other way from its anchor)
				local Way = Out * Off / 64 * (if Kind == "Negative" then 1 else Turn)
				Object.Position = Place + UDim2.fromScale(Way.X / Span.X, Way.Y / Span.Y)
				if Kind == "Shadow" then
					local Extra = Instance.new("UIShadow") :: any
					Extra.Color = Color3.new(1, 1, 1)
					Extra.Transparency = 0
					Extra.Spread = UDim2.fromOffset(6, 6)
					Extra.Offset = UDim2.fromOffset(0, 0)
					Extra.BlurRadius = UDim.new(0, 0)
					Extra.Parent = Object
					Object.BackgroundTransparency = 0
				elseif Kind == "Border" then
					Object.BorderSizePixel = 6
					Object.BorderColor3 = Color3.new(1, 1, 1)
					Object.BackgroundTransparency = 0
				elseif Kind == "Text" then
					Object.Text = "H"
					Object.TextSize = 34
					Object.TextColor3 = Color3.new(1, 1, 1)
				elseif Kind == "Child" then
					local Inner = Make("Frame", Object, 26, 26)
					Inner.AnchorPoint = Vector2.new(0.5, 0.5)
					Inner.Position = UDim2.fromScale(0.5, 0.5)
					Inner.BackgroundTransparency = 0
					Inner.BackgroundColor3 = Color3.new(1, 1, 1)
					Inner.Name = Object.Name
					Object.Name = "Part"
				else
					Stroke(Object, if Kind == "Scaled" then 3 else 6)
				end
				if Kind == "Scaled" then
					Instance.new("UIScale", Object).Scale = 2
				elseif Kind == "TurnedBack" then
					Object.Rotation = 180
				end
			end
		end
	end
end
