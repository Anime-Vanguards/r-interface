--!nocheck
-- The top bar and the insets it gives a ScreenGui, in a playing client of 800 x 600 whose top bar is 58 px high (the inset the docs of
-- GuiService:GetInsetArea show). From create.roblox.com/docs/reference/engine.

local StarterGui = game:GetService("StarterGui")
local BAR = 58

-- The rectangle of a frame filling a ScreenGui, in window px
local function Full(Gui)
	local A = Gui:FindFirstChild("Full") or New("Frame", { Name = "Full", Size = UDim2.fromScale(1, 1) }, Gui)
	Frames()
	return A.AbsolutePosition + (GuiService:GetGuiInset()), A.AbsoluteSize, A
end

Case("Enum.ScreenInsets.TopbarSafeInsets", "this area's position and size is dynamic and is limited to the space available within the top bar area itself. See GuiService.TopbarInset, the absolute size and position of the unobstructed area within the top bar space", function(Gui)
	Gui.ScreenInsets = Enum.ScreenInsets.TopbarSafeInsets
	local Place, Size = Full(Gui)
	local Bar = GuiService.TopbarInset
	Is(Bar.Width > 0 and Bar.Height > 0, "the bar has an area")
	Near(Size, Vector2.new(Bar.Width, Bar.Height), "size")
	Near(Place, Bar.Min, "top left in the window")
end, { covers = { "ScreenGui.ScreenInsets", "GuiService.TopbarInset" } })

Case("GuiService.TopbarInset", "Returns a Rect representing the unoccupied area between the Roblox left-most controls and the edge of the device safe area", function()
	local Bar = GuiService.TopbarInset
	Is(Bar.Min.X > 0, "right of the controls, from " .. Bar.Min.X)
	Eq(Bar.Max.X, 800, "to the window's edge")
	Is(Bar.Min.Y >= 0 and Bar.Max.Y <= BAR and Bar.Height > 0, "within the bar, from " .. Bar.Min.Y .. " to " .. Bar.Max.Y)
end)

Case("GuiService.TopbarInset", "The value is dynamic and can be expected to change based on the usage of StarterGui:SetCoreGuiEnabled(). It's recommended that you detect and react to changes of this property with GetPropertyChangedSignal()", function(Gui)
	Gui.ScreenInsets = Enum.ScreenInsets.TopbarSafeInsets
	local Before, Fired = GuiService.TopbarInset, 0
	local Connection = GuiService:GetPropertyChangedSignal("TopbarInset"):Connect(function()
		Fired += 1
	end)
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Chat, false)
	Frames(40)
	local After = GuiService.TopbarInset
	local Place, Size = Full(Gui)
	StarterGui:SetCoreGuiEnabled(Enum.CoreGuiType.Chat, true)
	Frames(40)
	Connection:Disconnect()
	Is(After.Width > Before.Width, "wider without the chat button: " .. Before.Width .. " to " .. After.Width)
	Is(Fired > 0, "the signal fired")
	Near(Place, After.Min, "a TopbarSafeInsets ScreenGui follows")
	Near(Size, Vector2.new(After.Width, After.Height), "its size")
	Eq(GuiService.TopbarInset.Width, Before.Width, "back with the button")
end, { covers = { "StarterGui:SetCoreGuiEnabled" } })

Case("ScreenGui.IgnoreGuiInset", "ScreenInsets is set to CoreUISafeInsets, effectively keeping its bounds below the Roblox top bar core UI", function(Gui)
	Eq(Gui.IgnoreGuiInset, false, "by default")
	local Place, Size, A = Full(Gui)
	Near(Place, Vector2.new(0, BAR), "top left in the window")
	Near(Size, Vector2.new(800, 600 - BAR), "size")
	Is(not table.find(HitAt(400, BAR - 2), A), "nothing of it over the bar")
	Gui.IgnoreGuiInset = true
	Place, Size, A = Full(Gui)
	Near(Place, Vector2.zero, "top left with the inset ignored")
	Near(Size, Vector2.new(800, 600), "size with the inset ignored")
	Is(table.find(HitAt(400, BAR - 2), A), "over the bar")
end, { covers = { "ScreenGui.ScreenInsets", "GuiBase2d.AbsolutePosition" } })

Case("GuiService:GetGuiInset", "Note that the inset values supplied by this method only take effect on ScreenGuis that have their IgnoreGuiInset property set to false", function(Gui)
	local TopLeft, BottomRight = GuiService:GetGuiInset()
	Near(TopLeft, Vector2.new(0, BAR), "the bar's height")
	local _, Size = Full(Gui)
	Near(Size, Vector2.new(800, 600) - TopLeft - BottomRight, "IgnoreGuiInset false")
	Gui.IgnoreGuiInset = true
	_, Size = Full(Gui)
	Near(Size, Vector2.new(800, 600), "IgnoreGuiInset true")
end, { covers = { "ScreenGui.IgnoreGuiInset" } })

Case("GuiService:GetInsetArea", "effectively the usable rectangle for a particular ScreenInsets area: a top-left corner 58 pixels up from the top-left corner of the core UI area", function(Gui)
	for _, Insets in { Enum.ScreenInsets.None, Enum.ScreenInsets.DeviceSafeInsets, Enum.ScreenInsets.CoreUISafeInsets, Enum.ScreenInsets.TopbarSafeInsets } do
		local Area = GuiService:GetInsetArea(Insets)
		Gui.ScreenInsets = Insets
		local Place, Size = Full(Gui)
		Near(Area.Min + Vector2.new(0, BAR), Place, Insets.Name .. " top left")
		Near(Vector2.new(Area.Width, Area.Height), Size, Insets.Name .. " size")
	end
	Near(GuiService:GetInsetArea(Enum.ScreenInsets.None).Min, Vector2.new(0, -BAR), "None, relative to the core UI area")
end, { covers = { "ScreenGui.ScreenInsets" } })

Case("GuiService.MenuIsOpen", "Returns true if any menu of CoreGui is open", function()
	Eq(GuiService.MenuIsOpen, false, "no menu open")
	Press("Escape")
	Eq(GuiService.MenuIsOpen, true, "the escape menu open")
	Press("Escape")
	Eq(GuiService.MenuIsOpen, false, "closed again")
end)

-- The escape menu twice opened and closed: each event once a time, with what MenuIsOpen reads as it fires, and nothing at a key's release
for _, Event in { { "MenuOpened", "Fires when the user opens the Roblox CoreGui escape menu", true }, { "MenuClosed", "Fires when the user closes the Roblox CoreGui escape menu", false } } do
	Case("GuiService." .. Event[1], Event[2], function()
		local Seen = {}
		local Connection = (GuiService :: any)[Event[1]]:Connect(function(...)
			table.insert(Seen, { GuiService.MenuIsOpen, select("#", ...) })
		end)
		local Counts = {}
		for _ = 1, 4 do
			Press("Escape")
			Frames(2)
			table.insert(Counts, #Seen)
		end
		Connection:Disconnect()
		local Opens = Event[1] == "MenuOpened"
		Eq(table.concat(Counts, " "), if Opens then "1 1 2 2" else "0 1 1 2", "how often it fired after each press")
		for _, Fired in Seen do
			Eq(Fired[1], Event[3], "MenuIsOpen as it fires")
			Eq(Fired[2], 0, "its arguments")
		end
	end)
end
