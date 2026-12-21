-- Roblox Studio 0.751.0.7511587, parity/touch_tap_in_world/2026-12-21-102814-ca31df.
-- Two play tests agreed (1920x1080 at scale 1.5, 242.1 and 239.3 fps). A client LocalScript sent
-- VirtualInput:SendTouch down and up 60 ms apart. Each tap below gives its screen Y, the GUI under it,
-- then the recorded TouchTap Y, TouchTapInWorld Y and the processed flag that both reported.
local UIS = game:GetService("UserInputService")
local PlayerGui = game:GetService("Players").LocalPlayer.PlayerGui
local GuiService = game:GetService("GuiService")
local Seen = {}
UIS.TouchTap:Connect(function(Positions, Processed)
	table.insert(Seen, { "TouchTap", Positions[1], Processed })
end)
UIS.TouchTapInWorld:Connect(function(Position, Processed)
	table.insert(Seen, { "TouchTapInWorld", Position, Processed })
end)

local function Tap(Y, ScreenProperties, Class, Properties, TapY, WorldY, Processed)
	local Screen = Instance.new("ScreenGui")
	for Key, Value in ScreenProperties do
		Screen[Key] = Value
	end
	if Class then
		local Object = Instance.new(Class)
		Object.Size = UDim2.fromScale(1, 1)
		for Key, Value in Properties do
			Object[Key] = Value
		end
		Object.Parent = Screen
	end
	Screen.Parent = PlayerGui
	UpdateAll()
	assert(GuiService:GetGuiInset() == Vector2.new(0, 58))
	table.clear(Seen)
	Dispatch({ type = "down", x = 400, y = Y, finger = 1 })
	StepDisplay(0.06)
	Dispatch({ type = "up", x = 400, y = Y, finger = 1 })
	StepDisplay(1 / 60)
	Flush()
	Screen:Destroy()
	assert(#Seen == 2, `expected two tap events, got {#Seen}`)
	for Index, Name in { "TouchTap", "TouchTapInWorld" } do
		local Event = Seen[Index]
		local Expected = Vector2.new(400, if Index == 1 then TapY else WorldY)
		assert(Event[1] == Name, `expected {Name}, got {Event[1]}`)
		assert(Event[2] == Expected, `{Name} position {Event[2]}, expected {Expected}`)
		assert(Event[3] == Processed, `{Name} processed {Event[3]}, expected {Processed}`)
	end
end

local Ignore = { IgnoreGuiInset = true }
local Active = { Active = true, BackgroundTransparency = 1 }
local Passive = { Active = false, BackgroundTransparency = 1 }
Tap(300, {}, nil, {}, 242, 300, false)
Tap(300, {}, "Frame", Passive, 242, 300, false)
Tap(300, {}, "Frame", { Active = false, BackgroundTransparency = 0 }, 242, 300, false)
Tap(300, {}, "Frame", Active, 242, 300, true)
Tap(300, {}, "Frame", { Active = true, Visible = false }, 242, 300, false)
Tap(300, { Enabled = false }, "Frame", { Active = true }, 242, 300, false)
Tap(300, Ignore, "Frame", Passive, 242, 300, false)
Tap(300, Ignore, "Frame", Active, 242, 300, true)
Tap(300, { ScreenInsets = Enum.ScreenInsets.None }, "Frame", Active, 242, 300, true)
Tap(300, { ScreenInsets = Enum.ScreenInsets.CoreUISafeInsets }, "Frame", Active, 242, 300, true)
Tap(300, {}, "TextButton", { BackgroundTransparency = 1, Text = "" }, 242, 300, true)
Tap(300, {}, "TextButton", { Active = false, BackgroundTransparency = 1, Text = "" }, 242, 300, false)
Tap(300, {}, "TextLabel", { Active = true, BackgroundTransparency = 1, Text = "" }, 242, 300, true)
Tap(20, {}, nil, {}, -38, 20, false)
Tap(20, {}, "Frame", Active, -38, 20, false)
Tap(20, Ignore, "Frame", Active, -38, 20, true)
Tap(62, {}, nil, {}, 4, 62, false)
