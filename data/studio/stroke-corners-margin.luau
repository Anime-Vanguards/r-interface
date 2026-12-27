-- compare: --viewport 1500x1180 --time 0.5 --background 0,0,0
-- How far past its box a UIStroke draws: reaches of n + f device pixels, f from 0.32 to 0.52
return function(Target)
	local Index = 0
	for _, Join in { "Round", "Miter", "Bevel" } do
		for _, Position in { "Outer", "Center" } do
			for _, Radius in { 0, 1, 4 } do
				for _, Whole in { 0, 1, 2, 3, 4, 6 } do
					for _, Part in { 0.32, 0.36, 0.385, 0.41, 0.44, 0.48, 0.52 } do
						local Reach = (Whole + Part) / 1.25
						local F = Instance.new("Frame")
						F.Name = `{Join}_{Position}_{Radius}_{Whole}_{Part}`
						F.Position = UDim2.fromOffset(12 + Index % 42 * 32 + Index % 42 // 21 * 4, 12 + Index // 42 * 32)
						F.Size = UDim2.fromOffset(12, 12)
						Index += 1
						F.BackgroundTransparency = 1
						F.BorderSizePixel = 0
						if Radius > 0 then
							local C = Instance.new("UICorner")
							C.CornerRadius = UDim.new(0, Radius)
							C.Parent = F
						end
						local S = Instance.new("UIStroke")
						S.Color = Color3.new(1, 1, 1)
						S.Thickness = if Position == "Center" then Reach * 2 else Reach
						S.LineJoinMode = Join
						S.BorderStrokePosition = Position
						S.Parent = F
						F.Parent = Target
					end
				end
			end
		end
	end
end
