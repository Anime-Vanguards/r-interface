-- compare: --viewport 600x500 --time 0.3 --background 0,0,0
-- Where a Round UIStroke begins to draw past its box, at device scales of 1, 1.25 and 2 (Scale): reaches in device pixels,
-- around square frames (turned and not) and around round corners of 0.5, 1.25 and 2 device px
return function(Target)
	local Scale = 2 -- 1 with --viewport 1200x1000, 1.25 with 960x800
	local Index = 0
	local function Cell(Name, Reach, Radius, Turn, Position)
		local F = Instance.new("Frame")
		F.Name = Name
		F.Position = UDim2.fromOffset((24 + Index % 24 * 48) / Scale, (24 + Index // 24 * 48) / Scale)
		F.Size = UDim2.fromOffset(24 / Scale, 24 / Scale)
		F.Rotation = Turn
		F.BackgroundTransparency = 1
		F.BorderSizePixel = 0
		Index += 1
		if Radius > 0 then
			local C = Instance.new("UICorner")
			C.CornerRadius = UDim.new(Radius / 24, 0)
			C.Parent = F
		end
		local S = Instance.new("UIStroke")
		S.Color = Color3.new(1, 1, 1)
		S.Thickness = Reach / Scale * (if Position == "Center" then 2 else 1)
		S.BorderStrokePosition = Position
		S.Parent = F
		F.Parent = Target
	end
	for _, Position in { "Outer", "Center" } do
		for _, Turn in { 0, 11 } do
			for Step = 0, 23 do
				Cell(`S_{Position}_{Turn}_{Step}`, 1.6 + Step * 0.05, 0, Turn, Position)
			end
			for Step = 0, 23 do
				Cell(`F_{Position}_{Turn}_{Step}`, 1.3 + Step * 0.05, 0, Turn, Position)
			end
			for _, Radius in { 0.5, 1.25, 2 } do
				for Step = 0, 23 do
					Cell(`R{Radius}_{Position}_{Turn}_{Step}`, 0.3 + Step * 0.1, Radius, Turn, Position)
				end
			end
		end
	end
end
