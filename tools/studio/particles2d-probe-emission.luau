-- ParticleEmitter2D emission, set up so that every particle lands where its emitter's rules alone put it (no spread, one
-- speed, one lifetime): EmissionAngle 0, 90, 180 and 270 at Speed 60 (which way is 0, and which way the angle grows),
-- Point with and without EmissionOffset, BoundingBox with EmissionSpread 0 and negative (a line, then a point), Acceleration
-- and Drag on one particle each. Every burst is an Emit(1) at mount, so at --time 0.5 each particle has lived 30 frames.
-- notes/particles2d.md lists the choices this compares (cases 1, 3, 6, 9 and 10).
--   node cli/r-interface.mjs compare --fixture tools/studio/particles2d-probe-emission.luau --viewport 820x300 --time 0.5 --background 0,0,0
return function(Target)
	local SQUARE = "rbxasset://textures/particles/SquareParticle.png"
	local function Cell(Column, Row)
		local Frame = Instance.new("Frame")
		Frame.BorderSizePixel = 0
		Frame.BackgroundColor3 = Color3.fromRGB(40, 40, 40)
		Frame.Position = UDim2.fromOffset(20 + Column * 200, 20 + Row * 140)
		Frame.Size = UDim2.fromOffset(160, 100)
		Frame.Parent = Target
		return Frame
	end
	local function Emit(Parent, Props, Count)
		local Emitter = Instance.new("ParticleEmitter2D")
		Emitter.TextureContent = Content.fromUri(SQUARE)
		Emitter.Rate = 0
		Emitter.Lifetime = NumberRange.new(10)
		Emitter.Speed = NumberRange.new(60)
		Emitter.SpreadAngle = 0
		Emitter.Size = NumberSequence.new(3)
		Emitter.EmissionMode = Enum.ParticleEmitter2DEmissionMode.Point
		for Key, Value in Props do
			(Emitter :: any)[Key] = Value
		end
		Emitter.Parent = Parent
		Emitter:Emit(Count or 1)
		return Emitter
	end
	local Colors = { Color3.new(1, 0, 0), Color3.new(0, 1, 0), Color3.new(0, 0.5, 1), Color3.new(1, 1, 0) }
	-- four angles from one point
	do
		local Holder = Cell(0, 0)
		for Index, Angle in { 0, 90, 180, 270 } do
			Emit(Holder, { EmissionAngle = Angle, Color = ColorSequence.new(Colors[Index]) })
		end
	end
	-- Point with an EmissionOffset, at rest
	do
		local Holder = Cell(1, 0)
		Emit(Holder, { Speed = NumberRange.new(0), Color = ColorSequence.new(Colors[1]) })
		Emit(Holder, { Speed = NumberRange.new(0), EmissionOffset = Vector2.new(40, -20), Color = ColorSequence.new(Colors[2]) })
	end
	-- BoundingBox: EmissionSpread that cancels the box's height (a line across) and both sides (a point), at rest
	do
		local Holder = Cell(2, 0)
		Emit(Holder, {
			Speed = NumberRange.new(0), EmissionMode = Enum.ParticleEmitter2DEmissionMode.BoundingBox,
			EmissionSpread = Vector2.new(0, -100), Color = ColorSequence.new(Colors[3]),
		}, 40)
		Emit(Holder, {
			Speed = NumberRange.new(0), EmissionMode = Enum.ParticleEmitter2DEmissionMode.BoundingBox,
			EmissionSpread = Vector2.new(-160, -100), EmissionOffset = Vector2.new(0, 30), Color = ColorSequence.new(Colors[4]),
		}, 5)
	end
	-- Acceleration down from rest; Drag 2 on a particle sent right
	do
		local Holder = Cell(3, 0)
		Emit(Holder, { Speed = NumberRange.new(0), Acceleration = Vector2.new(0, 160), EmissionOffset = Vector2.new(-40, -40), Color = ColorSequence.new(Colors[1]) })
		Emit(Holder, { EmissionAngle = 90, Speed = NumberRange.new(120), Drag = 2, EmissionOffset = Vector2.new(-70, 20), Color = ColorSequence.new(Colors[2]) })
	end
	-- a turned parent: the angle turns with it
	do
		local Holder = Cell(0, 1)
		Holder.Rotation = 30
		Emit(Holder, { EmissionAngle = 90, Color = ColorSequence.new(Colors[4]) })
	end
	-- Lifetime 0.4: gone by --time 0.5; TimeScale 0.5: half way
	do
		local Holder = Cell(1, 1)
		Emit(Holder, { EmissionAngle = 90, Lifetime = NumberRange.new(0.4), Color = ColorSequence.new(Colors[1]) })
		Emit(Holder, { EmissionAngle = 90, TimeScale = 0.5, Color = ColorSequence.new(Colors[2]) })
	end
end
