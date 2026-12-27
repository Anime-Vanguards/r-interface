-- r-interface compare --viewport 1500x820 --scale 1.25 --time 0.5 --background 0,0,0
-- CanvasGroups that are turned (20 and 90 degrees), turned back by the frame that holds them (-20 in 20, -90 in 90) and not turned,
-- with hard edges in them and hard UIShadows of their own: Studio filters the turned ones, but draws the turned back ones like the
-- one that was never turned. (ZIndexBehavior is Sibling because Studio draws no CanvasGroup as one picture under Global)
return function(Target)
	Target:FindFirstAncestorOfClass("ScreenGui").ZIndexBehavior = Enum.ZIndexBehavior.Sibling
	local White, Black, Grey = Color3.new(1, 1, 1), Color3.new(0, 0, 0), Color3.fromRGB(128, 128, 128)
	local function Box(Class, Name, Parent, X, Y, W, H, Turn, Color)
		local B = Instance.new(Class)
		B.Name = Name
		B.Position = UDim2.fromOffset(X, Y)
		B.Size = UDim2.fromOffset(W, H)
		B.Rotation = Turn
		B.BorderSizePixel = 0
		B.BackgroundTransparency = Color and 0 or 1
		B.BackgroundColor3 = Color or Black
		B.Parent = Parent
		return B
	end
	local function Shadow(Parent, Inset)
		local S = Instance.new("UIShadow")
		S.Color = White
		S.BlurRadius = UDim.new(0, 0)
		S.Spread = UDim2.fromOffset(8, 8)
		S.Inset = Inset
		S.Parent = Parent
	end
	Box("Frame", "Black", Target, 0, 0, 1500, 820, 0, Black)
	for Index, Turn in { { 20 }, { 90 }, { -20, 20 }, { -90, 90 }, { 0 } } do
		local Name, X = `{Turn[1]} in {Turn[2] or 0}`, 41 + (Index - 1) * 292
		local function Group(Kind, Y, W, H, Color)
			local Parent = Target
			if Turn[2] then
				-- (the group off the holder's middle, so the turned back one lies at a fraction of a pixel)
				Parent = Box("Frame", `{Name} {Kind} holder`, Target, X, Y, W + 14, H + 6, Turn[2])
				return Box("CanvasGroup", `{Name} {Kind}`, Parent, 11, 3, W, H, Turn[1], Color)
			end
			return Box("CanvasGroup", `{Name} {Kind}`, Parent, X, Y, W, H, Turn[1], Color)
		end
		-- frames in the group: straight and turned, outer and Inset
		local Holds = Group("holds", 45, 200, 200)
		for Cell, Data in { { 21, 23, 0, false }, { 121, 23, 0, true }, { 21, 123, 20, false }, { 121, 123, 20, true } } do
			Shadow(Box("Frame", `F{Cell}`, Holds, Data[1], Data[2], 53, 37, Data[3], Black), Data[4])
		end
		-- the group's own shadow
		Shadow(Group("outer", 345, 92, 60, Grey), false)
		Shadow(Group("inset", 495, 92, 60, Grey), true)
		-- the group alone, and a plain frame turned the same way with the same shadow
		Group("bare", 645, 92, 60, White)
		local Parent, FX, FY = Target, X + 130, 645
		if Turn[2] then
			Parent, FX, FY = Box("Frame", `{Name} frame holder`, Target, X + 130, 645, 106, 66, Turn[2]), 11, 3
		end
		Shadow(Box("Frame", `{Name} frame`, Parent, FX, FY, 91, 61, Turn[1], Grey), false)
	end
end
