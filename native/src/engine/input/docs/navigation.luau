-- Gamepad navigation: GuiService's selection, the GuiObject and GuiBase2d selection members and the D-pad, as Roblox's
-- API reference states them (create.roblox.com/docs/reference/engine/classes/<Class>). docs/input.luau has the first
-- selection cases; these are the rest.

local function Make(Parent, Class, Props)
	local A = New(Class, { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(60, 40) }, nil)
	for Name, Value in Props or {} do
		A[Name] = Value
	end
	A.Parent = Parent
	return A
end

local function Select(Object)
	GuiService.SelectedObject = Object
	Frames()
end

-- Five buttons: the middle one and one to its right, below, left and above
local function Grid(Gui)
	local Made = {}
	for I, Place in { { 300, 200 }, { 450, 200 }, { 300, 300 }, { 150, 200 }, { 300, 100 } } do
		Made[I] = Make(Gui, "TextButton", { Position = UDim2.fromOffset(Place[1], Place[2]), Size = UDim2.fromOffset(60, 40) })
	end
	Frames()
	return Made[1], Made[2], Made[3], Made[4], Made[5]
end

local Ways = { "Up", "Down", "Left", "Right" }

-- The button of Grid's that lies in a direction from the middle one
local function Toward(Way, Right, Under, Left, Over)
	return ({ Up = Over, Down = Under, Left = Left, Right = Right })[Way]
end

Case("GuiObject.SelectionOrder", "Default value is 0", function(Gui)
	for _, Class in { "TextButton", "ImageButton", "Frame", "TextLabel", "TextBox", "ScrollingFrame" } do
		Eq(Instance.new(Class).SelectionOrder, 0, Class)
	end
end)

Case("GuiObject.SelectionOrder", "This property does not affect directional navigation", function(Gui)
	local Mid, Right, Under, Left, Over = Grid(Gui)
	Right.SelectionOrder, Under.SelectionOrder, Left.SelectionOrder, Over.SelectionOrder = 100, -100, 50, -50
	for _, Way in Ways do
		Select(Mid)
		Press("DPad" .. Way)
		Eq(GuiService.SelectedObject, Toward(Way, Right, Under, Left, Over), Way)
	end
end)

Case("GuiObject.SelectionOrder", "GuiObjects with a lower SelectionOrder are selected earlier than GuiObjects with a higher SelectionOrder when starting the gamepad selection", function(Gui)
	local Mid, Right, Under, Left, Over = Grid(Gui)
	Mid.SelectionOrder, Right.SelectionOrder, Under.SelectionOrder, Left.SelectionOrder, Over.SelectionOrder = 3, 2, -1, 4, 5
	Select(nil)
	Press("ButtonSelect")
	Eq(GuiService.SelectedObject, Under)
end)

Case("GuiObject.NextSelectionUp", "Note that this property can be set to a GUI element even if it is not Selectable", function(Gui)
	local Mid, Right = Grid(Gui)
	Right.Selectable = false
	for _, Way in Ways do
		(Mid :: any)["NextSelection" .. Way] = Right
		Eq((Mid :: any)["NextSelection" .. Way], Right, Way)
	end
end, { covers = { "GuiObject.NextSelectionDown", "GuiObject.NextSelectionLeft", "GuiObject.NextSelectionRight" } })

for _, Way in { "Up", "Down", "Left" } do
	Case("GuiObject.NextSelection" .. Way, "Moving the gamepad selector [" .. Way:lower() .. "] sets the GuiService.SelectedObject to this object unless the GUI is not Selectable", function(Gui)
		local Mid, Right, Under, Left, Over = Grid(Gui)
		-- (the target is the button across the grid, which no geometric move from the middle reaches)
		local Opposite = ({ Up = Under, Down = Over, Left = Right })[Way]
		;(Mid :: any)["NextSelection" .. Way] = Opposite
		Select(Mid)
		Press("DPad" .. Way)
		Eq(GuiService.SelectedObject, Opposite, "selectable")
		Opposite.Selectable = false
		Select(Mid)
		Press("DPad" .. Way)
		Is(GuiService.SelectedObject ~= Opposite, "not Selectable")
	end)
end

Case("GuiObject.Selectable", "If this property is true, a GUI can be selected. Selecting a GUI also sets the GuiService.SelectedObject property to that object. When this is false, the GUI cannot be selected", function(Gui)
	local Mid, Right = Grid(Gui)
	local Far = Make(Gui, "TextButton", { Position = UDim2.fromOffset(600, 200), Size = UDim2.fromOffset(60, 40) })
	Frames()
	Select(Mid)
	Press("DPadRight")
	Eq(GuiService.SelectedObject, Right, "selectable")
	Right.Selectable = false
	Select(Mid)
	Press("DPadRight")
	Eq(GuiService.SelectedObject, Far, "passes over the one that is not")
end)

Case("GuiObject.Selectable", "when you want the gamepad selector to be able to select the GUI, simply re-enable its selectable property", function(Gui)
	local Mid, Right = Grid(Gui)
	Right.Selectable = false
	Select(Mid)
	Press("DPadRight")
	Is(GuiService.SelectedObject ~= Right, "disabled")
	Right.Selectable = true
	Select(Mid)
	Press("DPadRight")
	Eq(GuiService.SelectedObject, Right, "re-enabled")
end)

Case("GuiObject.SelectionGained", "When a GUI gains selection focus, the value of the SelectedObject property also changes to the one that gains selection", function(Gui)
	local Mid, Right = Grid(Gui)
	local Seen = {}
	Right.SelectionGained:Connect(function()
		table.insert(Seen, GuiService.SelectedObject)
	end)
	Select(Mid)
	Press("DPadRight")
	Eq(#Seen, 1, "gained once")
	Eq(Seen[1], Right)
end)

Case("GuiObject.SelectionLost", "When a GUI loses selection focus, the value of the SelectionObject property changes either to nil or to the GUI element that gains selection focus", function(Gui)
	local Mid, Right = Grid(Gui)
	local Lost = Log(Mid.SelectionLost, {})
	Select(Mid)
	Press("DPadRight")
	Eq(#Lost, 1, "lost to a move")
	Eq(GuiService.SelectedObject, Right, "the one that gains it")
	Select(Right)
	local RightLost = Log(Right.SelectionLost, {})
	Select(nil)
	Eq(#RightLost, 1, "lost to nil")
	Eq(GuiService.SelectedObject, nil, "nil")
end)

Case("GuiObject.SelectionGained", "[GuiNavigationDirection] Up: negative Y; Down: positive Y; Left: negative X; Right: positive X, in directional navigation", function(Gui)
	local Mid, Right, Under, Left, Over = Grid(Gui)
	for _, Way in Ways do
		local To = Toward(Way, Right, Under, Left, Over)
		local Gained, Lost = Log(To.SelectionGained, {}), Log(Mid.SelectionLost, {})
		Select(Mid)
		Press("DPad" .. Way)
		Eq(#Gained, 1, Way .. " gained")
		Eq(Gained[1][1], (Enum :: any).GuiNavigationDirection[Way], Way .. " gained")
		Eq(Lost[#Lost][1], (Enum :: any).GuiNavigationDirection[Way], Way .. " lost")
		Select(nil)
	end
end, { covers = { "GuiObject.SelectionLost", "Enum.GuiNavigationDirection.Up", "Enum.GuiNavigationDirection.Down", "Enum.GuiNavigationDirection.Left", "Enum.GuiNavigationDirection.Right" } })

Case("GuiService.SelectedObject", "If you would like to determine when this property changes without tracking these events for all GUI elements, you can use the Changed event", function(Gui)
	local Mid, Right = Grid(Gui)
	local Changes = {}
	local Connection = GuiService.Changed:Connect(function(Name)
		if Name == "SelectedObject" then
			table.insert(Changes, { GuiService.SelectedObject })
		end
	end)
	Select(Mid)
	Press("DPadRight")
	Select(nil)
	Connection:Disconnect()
	Eq(#Changes, 3, "a change each")
	Eq(Changes[1][1], Mid)
	Eq(Changes[2][1], Right)
	Eq(Changes[3][1], nil)
end)

for _, Way in { "Up", "Down", "Left" } do
	Case("GuiBase2d.SelectionBehavior" .. Way, "Escape (default) allows the selection to move to a GuiObject outside the group in the [" .. Way:lower() .. "] direction if no suitable button is found inside. Stop constrains the selection to the group", function(Gui)
		local Group = Make(Gui, "Frame", { Position = UDim2.fromOffset(250, 150), Size = UDim2.fromOffset(160, 140) })
		local A = Make(Group, "TextButton", { Position = UDim2.fromOffset(50, 50), Size = UDim2.fromOffset(60, 40) })
		local Out = ({
			Up = { 300, 40 },
			Down = { 300, 400 },
			Left = { 60, 200 },
		})[Way]
		local Outside = Make(Gui, "TextButton", { Position = UDim2.fromOffset(Out[1], Out[2]), Size = UDim2.fromOffset(60, 40) })
		Frames()
		Eq((Group :: any)["SelectionBehavior" .. Way], Enum.SelectionBehavior.Escape, "default")
		Group.SelectionGroup = true
		Select(A)
		Press("DPad" .. Way)
		Eq(GuiService.SelectedObject, Outside, "Escape")
		;(Group :: any)["SelectionBehavior" .. Way] = Enum.SelectionBehavior.Stop
		Select(A)
		Press("DPad" .. Way)
		Eq(GuiService.SelectedObject, A, "Stop")
		Group.SelectionGroup = false
		Select(A)
		Press("DPad" .. Way)
		Eq(GuiService.SelectedObject, Outside, "no effect while SelectionGroup is false")
	end)
end

Case("GuiBase2d.SelectionChanged", "fires when the gamepad selection moves to, leaves, or changes within the connected GuiBase2d or any descendant GuiObjects", function(Gui)
	local Holder = Make(Gui, "Frame", { Position = UDim2.fromOffset(250, 150), Size = UDim2.fromOffset(300, 140) })
	local A = Make(Holder, "TextButton", { Position = UDim2.fromOffset(50, 50), Size = UDim2.fromOffset(60, 40) })
	local B = Make(Holder, "TextButton", { Position = UDim2.fromOffset(180, 50), Size = UDim2.fromOffset(60, 40) })
	local Outside = Make(Gui, "TextButton", { Position = UDim2.fromOffset(620, 200), Size = UDim2.fromOffset(60, 40) })
	Frames()
	local Seen = Log(Holder.SelectionChanged, {})
	Select(A)
	Eq(#Seen, 1, "moves to")
	Press("DPadRight")
	Eq(GuiService.SelectedObject, B, "moved within")
	Eq(#Seen, 2, "changes within")
	Press("DPadRight")
	Eq(GuiService.SelectedObject, Outside, "moved out")
	Eq(#Seen, 3, "leaves")
	Eq(Seen[3][2], B, "previous")
	Eq(Seen[3][3], Outside, "new")
end)

Case("GuiService:Select", "When called on an instance selectionParent that is the PlayerGui or a descendant of it, the engine searches all ... descendants of selectionParent", function(Gui)
	local Outer = Make(Gui, "Frame", { Position = UDim2.fromOffset(0, 0), Size = UDim2.fromOffset(700, 500) })
	local Inner = Make(Outer, "Frame", { Position = UDim2.fromOffset(0, 0), Size = UDim2.fromOffset(700, 500) })
	local Near = Make(Gui, "TextButton", { Position = UDim2.fromOffset(100, 100), SelectionOrder = 2 })
	local Deep = Make(Inner, "TextButton", { Position = UDim2.fromOffset(300, 300), SelectionOrder = 1 })
	Frames()
	GuiService:Select(PlayerGui)
	Frames()
	Eq(GuiService.SelectedObject, Deep, "from the PlayerGui")
	GuiService:Select(Outer)
	Frames()
	Eq(GuiService.SelectedObject, Deep, "a descendant, not only a child")
	Deep.SelectionOrder = 3
	GuiService:Select(Gui)
	Frames()
	Eq(GuiService.SelectedObject, Near, "the smallest SelectionOrder")
end)

Case("GuiService.AutoSelectGuiEnabled", "Disabling this means that GUI navigation will still work if GuiNavigationEnabled is enabled, but you will have to set SelectedObject manually to start navigation", function(Gui)
	local Mid, Right = Grid(Gui)
	GuiService.AutoSelectGuiEnabled = false
	local Ok, Message = pcall(function()
		Select(nil)
		Press("ButtonSelect")
		Eq(GuiService.SelectedObject, nil, "no automatic selection")
		Select(Mid)
		Press("DPadRight")
		Eq(GuiService.SelectedObject, Right, "navigation still works")
	end)
	GuiService.AutoSelectGuiEnabled = true
	Is(Ok, Message)
end)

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

Case("GuiButton.Selected", "This property defaults to false, and the engine never changes it automatically", function(Gui)
	local A = Make(Gui, "TextButton")
	local B = Make(Gui, "TextButton", { Position = UDim2.fromOffset(300, 100) })
	Frames()
	Eq(A.Selected, false, "default")
	Select(A)
	Press("DPadRight")
	Eq(GuiService.SelectedObject, B, "moved")
	Press("ButtonA")
	local X, Y = Centre(A)
	Click(X, Y)
	Eq(A.Selected, false, "after gamepad selection and a click")
	Eq(B.Selected, false, "the selected one")
end)

Case("GuiButton.Activated", "or A/cross is activated in UI navigation mode on console. The first time this method is called, clickCount will start at 0", function(Gui)
	local A = Make(Gui, "TextButton")
	Frames()
	local Fired = Log(A.Activated, {})
	Select(A)
	Press("ButtonA")
	Eq(#Fired, 1, "ButtonA")
	Eq(Fired[1][1].KeyCode, Enum.KeyCode.ButtonA, "the input")
	Eq(Fired[1][2], 0, "clickCount")
end)
