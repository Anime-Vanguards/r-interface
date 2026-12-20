-- A phone's screen turned by what a game asks for (create.roblox.com/docs/reference/engine/enums/ScreenOrientation and
-- classes/PlayerGui). docs_tests.rs runs these on a phone of 390 x 844 pixels started on its side, and again started upright
-- (`Upright`); no recording: Studio's documented calls turn no device.
local Gui = PlayerGui :: any
local Upright = workspace.CurrentCamera.ViewportSize.Y > workspace.CurrentCamera.ViewportSize.X

-- The screen a write of `Asked` leaves: what the player's game is displayed as, the camera's viewport and a ScreenGui's size
local function Turned(Asked, Current, Vertical)
	local Screen = New("ScreenGui", { IgnoreGuiInset = true }, PlayerGui)
	Gui.ScreenOrientation = Asked
	Frames(2)
	local What = `with {Asked.Name} asked for`
	Eq(Gui.ScreenOrientation, Asked, `ScreenOrientation {What}`)
	Eq(Gui.CurrentScreenOrientation, Current, `CurrentScreenOrientation {What}`)
	local Want = if Vertical then Vector2.new(390, 844) else Vector2.new(844, 390)
	Eq(workspace.CurrentCamera.ViewportSize, Want, `the viewport {What}`)
	Eq(Screen.AbsoluteSize, Want, `a ScreenGui's size {What}`)
	Screen:Destroy()
end

local Item = Enum.ScreenOrientation

Case("ScreenOrientation.Portrait", "A preference where the game is displayed portrait (vertically)", function()
	Turned(Item.LandscapeLeft, Item.LandscapeLeft, false)
	Turned(Item.Portrait, Item.Portrait, true)
end)

Case("ScreenOrientation.LandscapeLeft", "A preference where the game is displayed landscape (horizontally) with the bottom of the device on the left side of the screen", function()
	Turned(Item.Portrait, Item.Portrait, true)
	Turned(Item.LandscapeLeft, Item.LandscapeLeft, false)
end)

Case("ScreenOrientation.LandscapeRight", "A preference where the game is displayed landscape (horizontally) with the bottom of the device on the right side of the screen", function()
	Turned(Item.Portrait, Item.Portrait, true)
	Turned(Item.LandscapeRight, Item.LandscapeRight, false)
end)

Case("ScreenOrientation.Sensor", "A preference where the game is displayed depending on the best match to the device's current orientation - either landscape (left/right) or portrait", function()
	-- (from the orientation the device is not held in)
	Turned(if Upright then Item.LandscapeRight else Item.Portrait, if Upright then Item.LandscapeRight else Item.Portrait, not Upright)
	Turned(Item.Sensor, if Upright then Item.Portrait else Item.LandscapeLeft, Upright)
end)

Case("ScreenOrientation.LandscapeSensor", "A preference where the game is displayed landscape (horizontally) ... depending on the device's orientation", function()
	Turned(Item.Portrait, Item.Portrait, true)
	Turned(Item.LandscapeSensor, Item.LandscapeLeft, false)
end)

Case("PlayerGui.CurrentScreenOrientation", "reports the orientation the device is actually displaying", function()
	Gui.ScreenOrientation = Item.LandscapeLeft
	Frames(2)
	local Fired = 0
	local Connection = Gui:GetPropertyChangedSignal("CurrentScreenOrientation"):Connect(function()
		Fired += 1
	end)
	Gui.ScreenOrientation = Item.Portrait
	Frames(2)
	Connection:Disconnect()
	Eq(Fired, 1, "times its changed signal fired for a turn")
end)
