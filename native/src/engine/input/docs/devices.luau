-- Gamepad cursor and haptics as Roblox's API reference states them (create.roblox.com/docs/reference/engine/classes/
-- GamepadService, /HapticService, /HapticEffect): a case per documented rule, the reference's sentence as its quote.
local GamepadService = game:GetService("GamepadService")
local HapticService = game:GetService("HapticService")

Case("GamepadService.GamepadCursorEnabled", "This boolean is a read only variable that maintains the state of the gamepad virtual cursor. You can read this property but not write to it", function()
	Eq(GamepadService.GamepadCursorEnabled, false, "before the cursor is enabled")
	Is(not pcall(function()
		(GamepadService :: any).GamepadCursorEnabled = true
	end), "writing GamepadCursorEnabled errors")
end)
Case("GamepadService:EnableGamepadCursor", "This function enables the gamepad cursor if it's currently disabled", function()
	GamepadService:EnableGamepadCursor(nil)
	Frames()
	local On = GamepadService.GamepadCursorEnabled
	GamepadService:DisableGamepadCursor()
	Frames()
	Eq(On, true, "after EnableGamepadCursor")
	Eq(GamepadService.GamepadCursorEnabled, false, "after DisableGamepadCursor")
end, { known = "r-interface's GamepadCursorEnabled stays false after EnableGamepadCursor(nil)", covers = { "GamepadService:DisableGamepadCursor", "GamepadService.GamepadCursorEnabled" } })
Case("GamepadService:EnableGamepadCursor", "Not a GuiObject: Cursor does not appear, errors", function()
	local Ok = pcall(function()
		GamepadService:EnableGamepadCursor(Instance.new("Folder") :: any)
	end)
	local On = GamepadService.GamepadCursorEnabled
	GamepadService:DisableGamepadCursor()
	Is(not Ok, "EnableGamepadCursor(Folder) errors")
	Eq(On, false, "the cursor after the error")
end, { known = "r-interface's EnableGamepadCursor does not error for a Folder" })
Case("HapticService:GetMotor", "This will not return anything if SetMotor() has not been called prior", function()
	local Got = table.pack(HapticService:GetMotor(Enum.UserInputType.Gamepad3, Enum.VibrationMotor.Large))
	Is(Got.n == 0 or Got[1] == nil, "GetMotor returned " .. tostring(Got[1]))
end)
Case("HapticEffect:GetWaveformKeys", "This method only works when Type is HapticEffectType.Custom. Any other type throws HapticEffect.Type is not Custom", function()
	local Effect = Instance.new("HapticEffect") :: any
	Effect.Type = (Enum :: any).HapticEffectType.GameplayCollision
	local Ok, Message = pcall(function()
		return Effect:GetWaveformKeys()
	end)
	Is(not Ok, "GetWaveformKeys on a GameplayCollision effect errors")
	Is(string.find(tostring(Message), "HapticEffect.Type is not Custom", 1, true) ~= nil, "message: " .. tostring(Message))
end, { known = "r-interface's GetWaveformKeys does not error on a GameplayCollision effect", covers = { "HapticEffect.Type" } })
Case("HapticEffect:GetWaveformKeys", "A custom effect with no keys set returns an empty array. Each call returns a new array. Editing that array does not change the effect", function()
	local Effect = Instance.new("HapticEffect") :: any
	Effect.Type = (Enum :: any).HapticEffectType.Custom
	local Empty = Effect:GetWaveformKeys()
	Eq(#Empty, 0, "keys with none set")
	Effect:SetWaveformKeys({ FloatCurveKey.new(0, 1, Enum.KeyInterpolationMode.Linear) })
	local One, Two = Effect:GetWaveformKeys(), Effect:GetWaveformKeys()
	Is(One ~= Two, "a new array each call")
	table.clear(One)
	Eq(#Effect:GetWaveformKeys(), 1, "keys after clearing a returned array")
end, { known = "r-interface's SetWaveformKeys keeps no keys: GetWaveformKeys returns an empty array after it" })
Case("HapticEffect:GetWaveformKeys", "Keys are FloatCurveKey objects sorted by time", function()
	local Effect = Instance.new("HapticEffect") :: any
	Effect.Type = (Enum :: any).HapticEffectType.Custom
	Effect:SetWaveformKeys({
		FloatCurveKey.new(200, 0.2, Enum.KeyInterpolationMode.Linear),
		FloatCurveKey.new(0, 1, Enum.KeyInterpolationMode.Linear),
		FloatCurveKey.new(100, 0.5, Enum.KeyInterpolationMode.Constant),
	})
	local Keys = Effect:GetWaveformKeys()
	Eq(#Keys, 3, "keys")
	Eq(Keys[1].Time, 0, "first time")
	Eq(Keys[2].Time, 100, "second time")
	Eq(Keys[3].Time, 200, "third time")
	Eq(Keys[2].Interpolation, Enum.KeyInterpolationMode.Constant, "a key keeps its interpolation")
end, { known = "r-interface's SetWaveformKeys keeps no keys: GetWaveformKeys returns an empty array after it", covers = { "HapticEffect:SetWaveformKeys" } })
