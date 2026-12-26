-- r-interface compare --viewport 2736x1244 --time 0.3 --background 0,0,0
-- Bars of 40 x 12 turned by 90, 30 and 45 degrees, by themselves or by their parent, whose turned bounds lie 1/64 px over an edge of the
-- screen, touch it or lie 1/64 px off it, each with a UIStroke that reaches into the screen
return function(Target)
	local W, H = Target.AbsoluteSize.X, Target.AbsoluteSize.Y
	local function Make(Name, Parent, Width, Height, Rotation)
		local Object = Instance.new("Frame")
		Object.Name = Name
		Object.BackgroundTransparency = 1
		Object.BorderSizePixel = 0
		Object.AnchorPoint = Vector2.new(0.5, 0.5)
		Object.Size = UDim2.fromOffset(Width, Height)
		Object.Rotation = Rotation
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
	local Sides = {
		left = { Vector2.new(0, 0), Vector2.new(-1, 0) },
		right = { Vector2.new(W, 0), Vector2.new(1, 0) },
		top = { Vector2.new(0, 0), Vector2.new(0, -1) },
		bottom = { Vector2.new(0, H), Vector2.new(0, 1) },
	}
	-- the parent's turn and the bar's own
	local Turns = { { 0, 90 }, { 0, 30 }, { 0, 45 }, { 90, 0 }, { 30, 0 }, { 45, 0 }, { 30, 60 } }
	for Side, Data in Sides do
		local Edge, Out = Data[1], Data[2]
		local Flat = Out.Y == 0
		for Index, Turn in Turns do
			local Angle = math.rad(Turn[1] + Turn[2])
			local Cos, Sin = math.abs(math.cos(Angle)), math.abs(math.sin(Angle))
			local Half = if Flat then (40 * Cos + 12 * Sin) / 2 else (40 * Sin + 12 * Cos) / 2
			for Step, Off in { -1, 0, 1 } do
				local At = 118 + ((Index - 1) * 3 + Step - 1) * 52
				local Place = Edge + (if Flat then Vector2.new(0, At) else Vector2.new(At + 300, 0))
				local Center = Out * (Half + Off / 64)
				local Parent, Size = Target, Vector2.new(W, H)
				if Turn[1] ~= 0 then
					Size = Vector2.new(80, 80)
					Parent = Make("Turned", Target, 80, 80, Turn[1])
					Parent.Position = UDim2.fromOffset(Place.X, Place.Y)
					-- the way out, as the turned parent sees it
					local Back = math.rad(-Turn[1])
					Center = Vector2.new(Center.X * math.cos(Back) - Center.Y * math.sin(Back), Center.X * math.sin(Back) + Center.Y * math.cos(Back))
					Place = Size / 2
				end
				local Bar = Make(`{Turn[1]} and {Turn[2]} {Side} {Off}/64`, Parent, 40, 12, Turn[2])
				-- (scales keep the fractions that offsets round off)
				Bar.Position = UDim2.fromScale((Place.X + Center.X) / Size.X, (Place.Y + Center.Y) / Size.Y)
				Stroke(Bar, 6)
			end
		end
	end
	-- turned bounds that end 4 px off the left edge, with a stroke of 8 px; its unturned rect reaches 1 px in
	local Bar = Make("90 left 4", Target, 20, 10, 90)
	Bar.Position = UDim2.fromOffset(-9, 70)
	Stroke(Bar, 8)
end
