-- ParticleEmitter2D drawing, with particles at rest so that only their look is compared: Blend 0, 0.5 and 1 and
-- Brightness 2 over a grey frame, Transparency, a turned and a squashed particle, the draw order against the parent's
-- children of ZIndex 1 and 2, and clipping by ClipsDescendants and a UICorner. notes/particles2d.md lists the choices this
-- compares (cases 7, 11, 12, 13 and 14).
--   node cli/r-interface.mjs compare --fixture tools/studio/particles2d-probe-look.luau --viewport 820x300 --time 0.2 --background 0,0,0
return function(Target)
	local SQUARE = "rbxasset://textures/particles/SquareParticle.png"
	local function Cell(Column, Row, Props)
		local Frame = Instance.new("Frame")
		Frame.BorderSizePixel = 0
		Frame.BackgroundColor3 = Color3.fromRGB(128, 128, 128)
		Frame.Position = UDim2.fromOffset(20 + Column * 200, 20 + Row * 140)
		Frame.Size = UDim2.fromOffset(160, 100)
		for Key, Value in Props or {} do
			(Frame :: any)[Key] = Value
		end
		Frame.Parent = Target
		return Frame
	end
	local function Emit(Parent, Props)
		local Emitter = Instance.new("ParticleEmitter2D")
		Emitter.TextureContent = Content.fromUri(SQUARE)
		Emitter.Rate = 0
		Emitter.Lifetime = NumberRange.new(10)
		Emitter.Speed = NumberRange.new(0)
		Emitter.Size = NumberSequence.new(12)
		Emitter.EmissionMode = Enum.ParticleEmitter2DEmissionMode.Point
		Emitter.Color = ColorSequence.new(Color3.new(0.4, 0.2, 0))
		for Key, Value in Props do
			(Emitter :: any)[Key] = Value
		end
		Emitter.Parent = Parent
		Emitter:Emit(1)
		return Emitter
	end
	-- Blend 0, 0.5, 1; Brightness 2 at Blend 1; Transparency 0.5 at Blend 0
	do
		local Holder = Cell(0, 0)
		Emit(Holder, { EmissionOffset = Vector2.new(-55, -20) })
		Emit(Holder, { EmissionOffset = Vector2.new(-20, -20), Blend = 0.5 })
		Emit(Holder, { EmissionOffset = Vector2.new(15, -20), Blend = 1 })
		Emit(Holder, { EmissionOffset = Vector2.new(50, -20), Blend = 1, Brightness = 2 })
		Emit(Holder, { EmissionOffset = Vector2.new(-55, 25), Transparency = NumberSequence.new(0.5) })
	end
	-- turned 30 degrees; Squash 1 and -1
	do
		local Holder = Cell(1, 0)
		Emit(Holder, { EmissionOffset = Vector2.new(-45, 0), Rotation = NumberRange.new(30), Color = ColorSequence.new(Color3.new(1, 1, 1)) })
		Emit(Holder, { Squash = NumberSequence.new(1), Color = ColorSequence.new(Color3.new(1, 1, 1)) })
		Emit(Holder, { EmissionOffset = Vector2.new(45, 0), Squash = NumberSequence.new(-1), Color = ColorSequence.new(Color3.new(1, 1, 1)) })
	end
	-- order: the emitter (ZIndex 1, white) against a child Frame of ZIndex 1 (red) and one of ZIndex 2 (blue) over it
	do
		local Holder = Cell(2, 0)
		local function Child(X, Z, Color)
			local Frame = Instance.new("Frame")
			Frame.BorderSizePixel = 0
			Frame.BackgroundColor3 = Color
			Frame.Position = UDim2.fromOffset(X, 30)
			Frame.Size = UDim2.fromOffset(40, 40)
			Frame.ZIndex = Z
			Frame.Parent = Holder
		end
		Child(30, 1, Color3.new(1, 0, 0))
		Child(90, 2, Color3.new(0, 0, 1))
		Emit(Holder, { EmissionOffset = Vector2.new(-20, 0), Size = NumberSequence.new(20), Color = ColorSequence.new(Color3.new(1, 1, 1)) })
		Emit(Holder, { EmissionOffset = Vector2.new(30, 0), Size = NumberSequence.new(20), Color = ColorSequence.new(Color3.new(1, 1, 1)) })
	end
	-- clipping: ClipsDescendants cuts a particle at the edge; a UICorner does not
	do
		local Clipped = Cell(3, 0, { ClipsDescendants = true })
		Emit(Clipped, { EmissionOffset = Vector2.new(80, 0), Size = NumberSequence.new(20), Color = ColorSequence.new(Color3.new(1, 1, 1)) })
		local Rounded = Cell(3, 1)
		local Corner = Instance.new("UICorner")
		Corner.CornerRadius = UDim.new(0.5, 0)
		Corner.Parent = Rounded
		Emit(Rounded, { EmissionOffset = Vector2.new(-70, -40), Size = NumberSequence.new(20), Color = ColorSequence.new(Color3.new(1, 1, 1)) })
	end
end
