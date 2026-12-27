-- r-interface compare --viewport 2240x490 --time 0.3 --background 0,0,60
-- What frames with a negative width, height or both draw, below the same frame with the usual size
return function(Target)
	local White, Red, Green = Color3.new(1, 1, 1), Color3.new(1, 0, 0), Color3.new(0, 1, 0)
	local function Frame(Name, X, Y, W, H, Class)
		local Object = Instance.new(Class or "Frame") :: any
		Object.Name = Name
		Object.BorderSizePixel = 0
		Object.BackgroundColor3 = White
		Object.Position = UDim2.fromOffset(X, Y)
		Object.Size = UDim2.fromOffset(W, H)
		Object.Parent = Target
		return Object
	end
	local function Stroke(Object, Thickness, Transparency, Position)
		local Extra = Instance.new("UIStroke") :: any
		Extra.Color = White
		Extra.Thickness = Thickness
		Extra.Transparency = Transparency
		Extra.ApplyStrokeMode = Enum.ApplyStrokeMode.Border
		Extra.BorderStrokePosition = Position
		Extra.Parent = Object
		return Extra
	end
	for Row, Sign in { Vector2.new(1, 1), Vector2.new(-1, 1), Vector2.new(1, -1), Vector2.new(-1, -1) } do
		for Column, Kind in { "Plain", "Gradient", "Gradient90", "Corner", "Corners", "Border", "BorderGradient", "Inset", "Middle", "Offset", "Cut", "InsetShadow", "StrokeGradient", "TurnedGradient", "TurnedBorder", "TurnedStroke", "TurnedShadow", "Group", "Clip", "CornerScale", "StrokeScale", "OffsetScale", "ShadowScale", "BlurScale" } do
			local W, H = 44 * Sign.X, 28 * Sign.Y
			local X, Y = 40 + (Column - 1) * 90, 40 + (Row - 1) * 112
			local Object = Frame(`{Kind} {Sign.X} {Sign.Y}`, if W < 0 then X + 44 else X, if H < 0 then Y + 28 else Y, W, H, if Kind == "Group" then "CanvasGroup" else "Frame")
			if Kind:find("Gradient") then
				local Gradient = Instance.new("UIGradient")
				Gradient.Color = ColorSequence.new(Red, Green)
				Gradient.Rotation = if Kind == "Gradient90" then 90 else 20
				Gradient.Parent = if Kind == "StrokeGradient" then Stroke(Object, 6, 0, Enum.BorderStrokePosition.Outer) else Object
			end
			if Kind == "CornerScale" then
				Instance.new("UICorner", Object).CornerRadius = UDim.new(0.3, 0)
			elseif Kind == "StrokeScale" then
				Stroke(Object, 0.2, 0, Enum.BorderStrokePosition.Outer).StrokeSizingMode = Enum.StrokeSizingMode.ScaledSize
			elseif Kind == "OffsetScale" then
				Stroke(Object, 3, 0, Enum.BorderStrokePosition.Outer).BorderOffset = UDim.new(0.15, 0)
			elseif Kind == "Corner" then
				Instance.new("UICorner", Object).CornerRadius = UDim.new(0, 9)
			elseif Kind == "Corners" then
				local Corner = Instance.new("UICorner") :: any
				Corner.TopLeftRadius = UDim.new(0, 14)
				Corner.TopRightRadius = UDim.new(0, 0)
				Corner.BottomRightRadius = UDim.new(0, 6)
				Corner.BottomLeftRadius = UDim.new(0, 3)
				Corner.Parent = Object
			elseif Kind:find("Border") or Kind == "Inset" or Kind == "Middle" then
				Object.BorderSizePixel = 5
				Object.BorderColor3 = Red
				Object.BorderMode = if Kind == "Inset" then Enum.BorderMode.Inset elseif Kind == "Middle" then Enum.BorderMode.Middle else Enum.BorderMode.Outline
			elseif Kind == "TurnedStroke" then
				Stroke(Object, 6, 0.5, Enum.BorderStrokePosition.Outer)
			elseif Kind:find("Shadow") or Kind == "BlurScale" or Kind == "Offset" or Kind == "Cut" then
				local Shadow = Instance.new("UIShadow") :: any
				Shadow.Color = Red
				Shadow.Transparency = 0
				Shadow.Offset = if Kind == "ShadowScale" then UDim2.fromScale(0.15, 0.2) else UDim2.fromOffset(6, 4)
				Shadow.Spread = if Kind == "ShadowScale" then UDim2.fromScale(0.1, 0.2) else UDim2.fromOffset(4, 4)
				Shadow.BlurRadius = if Kind == "BlurScale" then UDim.new(0.3, 0) elseif Kind == "ShadowScale" then UDim.new() else UDim.new(0, 5)
				Shadow.ShowBehindParent = Kind ~= "Cut"
				if Kind == "InsetShadow" then
					Shadow.Inset = true
				end
				Shadow.Parent = Object
			elseif Kind == "Group" or Kind == "Clip" then
				Object.ClipsDescendants = true
				local Inner = Frame("Inner", 0, 0, 20, 20)
				Inner.BackgroundColor3 = Red
				Inner.Position = UDim2.fromScale(0.75, 0.75)
				Inner.Parent = Object
			end
			if Kind:find("Turned") then
				Object.Rotation = 25
			end
		end
	end
end
