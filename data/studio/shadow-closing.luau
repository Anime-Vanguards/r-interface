-- compare: --viewport 1200x800 --time 0.3 --background 0,0,0
-- Inset UIShadows whose Spread closes the hole, along one axis or both, and past it; the last row: outer ones that a
-- Spread below 0 closes. As shares of the frame's size, as an Offset has no half pixels
return function(Target)
	local N, Y = 0, 20
	local function Row(W, H, Radius, Blur, Axes, From, Outer)
		for Index, By in { From, 3, 2, 1, 0.5, 0, -1, -20 } do
			N += 1
			local Close = if Index == 1 then From else H - By
			local F = Instance.new("Frame")
			F.Name = `C{N}`
			F.Position = UDim2.fromOffset(20 + (Index - 1) * 145, Y)
			F.Size = UDim2.fromOffset(W, H)
			F.BackgroundColor3 = Color3.new(0, 0, 0)
			F.BackgroundTransparency = if Outer then 1 else 0
			F.BorderSizePixel = 0
			if Radius > 0 then
				local Corner = Instance.new("UICorner")
				Corner.CornerRadius = UDim.new(0, Radius)
				Corner.Parent = F
			end
			local Shadow = Instance.new("UIShadow")
			Shadow.Color = Color3.new(1, 1, 1)
			Shadow.BlurRadius = if Blur < 1 then UDim.new(Blur, 0) else UDim.new(0, Blur)
			Shadow.Inset = not Outer
			local Sign = if Outer then -1 else 1
			Shadow.Spread = UDim2.fromScale(if Axes == 2 then Sign * Close / W else 0, Sign * Close / H)
			Shadow.Parent = F
			F.Parent = Target
		end
		Y += H + 24
	end
	Row(100, 40, 0, 40, 1, 25)
	Row(100, 40, 0, 10, 1, 25)
	Row(100, 40, 0, 0, 1, 25)
	Row(100, 40, 20, 10, 2, 25)
	Row(80, 80, 40, 0.001, 2, 60)
	Row(80, 80, 40, 1, 2, 60)
	Row(80, 80, 40, 20, 2, 60)
	Row(48, 48, 0, 20, 2, 28)
	Row(60, 40, 0, 20, 1, 25, true)
end
