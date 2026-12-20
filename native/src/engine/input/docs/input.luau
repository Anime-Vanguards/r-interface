local Button, Box, Object, Service = "GuiButton", "TextBox", "GuiObject", "GuiService"

local function Make(Gui, Class, Props)
	local A = New(Class, { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(120, 40) }, nil)
	for Name, Value in Props or {} do
		A[Name] = Value
	end
	A.Parent = Gui
	Frames()
	return A
end

Case("GuiButton.Activated", "When using a mouse, this means clicking the button and releasing with the cursor still over the UI object", function(Gui)
	for _, Class in { "TextButton", "ImageButton" } do
		local A = Make(Gui, Class)
		local Fired = Log(A.Activated, {})
		local X, Y = Centre(A)
		Click(X, Y)
		Eq(#Fired, 1, Class)
		Move(X, Y)
		Down(X, Y)
		Move(X + 300, Y)
		Up(X + 300, Y)
		Eq(#Fired, 1, Class .. " released outside")
		A:Destroy()
	end
end)

Case("GuiButton.Activated", "clickCount: The number of consecutive rapid activations, starting at 0 for the first activation and incrementing with each subsequent activation within quick succession", function(Gui)
	local A = Make(Gui, "TextButton")
	local Fired = Log(A.Activated, {})
	local X, Y = Centre(A)
	Frames(120)
	for _ = 1, 3 do
		Click(X, Y)
	end
	for I = 1, 3 do
		Eq(Fired[I][1].UserInputType, Enum.UserInputType.MouseButton1, "input " .. I)
		Eq(Fired[I][2], I - 1, "count " .. I)
	end
	Frames(120)
	Click(X, Y)
	Eq(Fired[4][2], 0, "after a while")
end)

Case("GuiButton.Activated", "starting at 0 for the first activation and incrementing with each subsequent activation within quick succession", function(Gui)
	-- (a button clicked in the frames after it was made, with a mouse and after another button's clicks)
	local Old = Make(Gui, "TextButton")
	local X, Y = Centre(Old)
	Click(X, Y)
	Old:Destroy()
	local A = Make(Gui, "TextButton")
	local Fired = Log(A.Activated, {})
	Frames()
	Click(X, Y)
	Click(X, Y)
	Eq(#Fired, 2, "activations")
	Eq(Fired[1][2], 0, "the first count")
	Eq(Fired[2][2], 1, "the second count")
end)

Case("GuiButton.MouseButton1Click", "the mouse must be in bounds of the GuiButton and the mouse button must be pressed down and up again before this event fires. If the mouse leaves the bounds of the GuiButton and is released, the event will not fire", function(Gui)
	local A = Make(Gui, "TextButton")
	local X, Y = Centre(A)
	for Number, Name in { "MouseButton1Click", "MouseButton2Click" } do
		local Fired = Log((A :: any)[Name], {})
		Move(X, Y)
		Down(X, Y, Number)
		Eq(#Fired, 0, Name .. " on the press")
		Up(X, Y, Number)
		Eq(#Fired, 1, Name)
		Down(X, Y, Number)
		Move(X + 300, Y)
		Up(X + 300, Y, Number)
		Eq(#Fired, 1, Name .. " released outside")
	end
end, { covers = { "GuiButton.MouseButton2Click" } })

Case("GuiButton.MouseButton1Down", "fires when the user presses their left mouse button down on the GuiButton; MouseButton2Down: their right mouse button", function(Gui)
	local A = Make(Gui, "TextButton")
	local X, Y = Centre(A)
	for Number = 1, 2 do
		local Pressed, Released = Log(A["MouseButton" .. Number .. "Down"], {}), Log(A["MouseButton" .. Number .. "Up"], {})
		Move(X, Y)
		Down(X, Y, Number)
		Eq(#Pressed, 1, "down " .. Number)
		Eq(#Released, 0, "no up " .. Number)
		Up(X, Y, Number)
		Eq(#Released, 1, "up " .. Number)
	end
end, { covers = { "GuiButton.MouseButton2Down" } })

Case("GuiButton.SecondaryActivated", "Fires when a right-click press-and-release is detected from a mouse", function(Gui)
	local A = Make(Gui, "TextButton")
	local Fired, Main = Log(A.SecondaryActivated, {}), Log(A.Activated, {})
	local X, Y = Centre(A)
	Click(X, Y, 2)
	Eq(#Fired, 1)
	Eq(Fired[1][1].UserInputType, Enum.UserInputType.MouseButton2)
	Eq(#Main, 0, "Activated")
end)

Case("GuiButton", "for gamepads, GuiButton.Activated fires if a GuiButton is selected when the A button is pressed and released", function(Gui)
	local A = Make(Gui, "TextButton")
	local Fired = Log(A.Activated, {})
	GuiService.SelectedObject = A
	Frames()
	Send({ type = "key", key = "ButtonA", down = true })
	Frames()
	Eq(#Fired, 0, "pressed")
	Send({ type = "key", key = "ButtonA", down = false })
	Frames()
	Eq(#Fired, 1, "released")
	Eq(Fired[1][1].KeyCode, Enum.KeyCode.ButtonA)
end, { covers = { "GuiButton.Activated" } })

Case("GuiButton.SecondaryActivated", "R3 is detected from a gamepad", function(Gui)
	local A = Make(Gui, "TextButton")
	local Fired = Log(A.SecondaryActivated, {})
	GuiService.SelectedObject = A
	Frames()
	Press("ButtonR3")
	Eq(#Fired, 1)
end)

Case("GuiButton.SecondaryActivated", "or Alt+Enter is detected in UI navigation mode using keyboard", function(Gui)
	local A = Make(Gui, "TextButton")
	local Fired, Main = Log(A.SecondaryActivated, {}), Log(A.Activated, {})
	GuiService.SelectedObject = A
	Frames()
	Send({ type = "key", key = "LeftAlt", down = true })
	Frames()
	Press("Return", { alt = true })
	Send({ type = "key", key = "LeftAlt", down = false })
	Frames()
	Eq(#Fired, 1)
	Eq(#Main, 0, "Activated")
end)

Case("GuiObject.Active", "For GuiButton objects, this property determines whether GuiButton.Activated fires", function(Gui)
	local A = Make(Gui, "TextButton", { Active = false })
	local Fired = Log(A.Activated, {})
	Click(Centre(A))
	Eq(#Fired, 0)
end)

Case("GuiObject.Active", "The events GuiObject.InputBegan, GuiObject.InputChanged, and GuiObject.InputEnded work as normal no matter the value of this property", function(Gui)
	for _, On in { true, false } do
		local A = Make(Gui, "Frame", { Active = On })
		local Began, Changed, Ended = Log(A.InputBegan, {}), Log(A.InputChanged, {}), Log(A.InputEnded, {})
		local X, Y = Centre(A)
		Click(X, Y)
		Move(X + 5, Y)
		Move(X + 400, Y)
		local function Has(List, Kind)
			for _, Entry in List do
				if Entry[1].UserInputType == Kind then
					return true
				end
			end
			return false
		end
		Is(Has(Began, Enum.UserInputType.MouseButton1), "press began")
		Is(Has(Ended, Enum.UserInputType.MouseButton1), "press ended")
		Is(Has(Changed, Enum.UserInputType.MouseMovement), "move")
		A:Destroy()
	end
end)

Case("GuiObject.Interactable", "When Interactable is set to false, the GuiButton will no longer be able to be pressed or clicked, and the GuiObject.GuiState will be constantly set to GuiState.NonInteractable", function(Gui)
	local A = Make(Gui, "TextButton")
	local Fired = Log(A.Activated, {})
	A.Interactable = false
	Frames()
	Eq(A.GuiState, Enum.GuiState.NonInteractable, "off")
	Click(Centre(A))
	Eq(#Fired, 0, "clicks")
	Eq(A.GuiState, Enum.GuiState.NonInteractable, "under the mouse")
	A.Interactable = true
	Frames()
	Click(Centre(A))
	Eq(#Fired, 1, "behaves normally again")
end, { covers = { "Enum.GuiState.NonInteractable" } })

Case("GuiState", "Idle: neither hovered nor pressed; Hover: being hovered over by the user; Press: being pressed/held down by the user. defaults to GuiState.Idle", function(Gui)
	local A = Make(Gui, "TextButton")
	local X, Y = Centre(A)
	Eq(Instance.new("Frame").GuiState, Enum.GuiState.Idle, "default")
	Move(X + 400, Y)
	Eq(A.GuiState, Enum.GuiState.Idle, "away")
	Move(X, Y)
	Eq(A.GuiState, Enum.GuiState.Hover, "over")
	Down(X, Y)
	Eq(A.GuiState, Enum.GuiState.Press, "down")
	Up(X, Y)
	Eq(A.GuiState, Enum.GuiState.Hover, "up")
	Move(X + 400, Y)
	Eq(A.GuiState, Enum.GuiState.Idle, "left")
end, { covers = { "GuiObject.GuiState", "Enum.GuiState.Idle", "Enum.GuiState.Hover", "Enum.GuiState.Press" } })

Case("GuiObject.InputSink", "It defaults to InputSink.None, except on GuiButton objects (ImageButton and TextButton), where it defaults to InputSink.Activate", function()
	for Class, Want in { Frame = "None", TextLabel = "None", ImageLabel = "None", TextButton = "Activate", ImageButton = "Activate" } do
		Eq(Instance.new(Class).InputSink, (Enum :: any).InputSink[Want], Class)
	end
end)

Case("GuiObject.InputSink", "Activate — the object sinks the mouse-button and touch press/release input used to activate it, but lets other input (such as mouse movement) pass through; All — the object sinks all input; None — the object does not sink input on its own", function(Gui)
	local Sunk
	local Connection = UserInputService.InputBegan:Connect(function(Input, Processed)
		if Input.UserInputType == Enum.UserInputType.MouseButton1 then
			Sunk = Processed
		end
	end)
	for Name, Want in { None = false, Activate = true, All = true } do
		local A = Make(Gui, "Frame", { InputSink = (Enum :: any).InputSink[Name] })
		Sunk = nil
		Click(Centre(A))
		Eq(Sunk, Want, Name)
		A:Destroy()
	end
	Connection:Disconnect()
end)

Case("GuiObject.MouseEnter", "fires when a user moves their mouse into a GuiObject element... This event fires even when the GUI element renders beneath another element", function(Gui)
	local A = Make(Gui, "Frame")
	local Cover = Make(Gui, "TextButton", { ZIndex = 5 })
	local Enter, Leave, Moved = Log(A.MouseEnter, {}), Log(A.MouseLeave, {}), Log(A.MouseMoved, {})
	local X, Y = Centre(A)
	Move(X + 400, Y)
	Move(X, Y)
	Eq(#Enter, 1, "enter")
	Cover:Destroy()
	Move(X + 2, Y)
	Is(#Moved >= 1, "moved")
	Move(X + 400, Y)
	Eq(#Leave, 1, "leave")
end)

Case("GuiObject.MouseWheelForward", "fires when a user scrolls their mouse wheel forward when the mouse is over a GuiObject element", function(Gui)
	local A = Make(Gui, "Frame")
	local Forward, Backward = Log(A.MouseWheelForward, {}), Log(A.MouseWheelBackward, {})
	local X, Y = Centre(A)
	Move(X, Y)
	Send({ type = "wheel", x = X, y = Y, notches = 1 })
	Frames()
	Eq(#Forward, 1, "forward")
	Send({ type = "wheel", x = X, y = Y, notches = -1 })
	Frames()
	Eq(#Backward, 1, "backward")
	Eq(#Forward, 1, "forward stays")
end)

Case("GuiButton", "GuiButton.Style defaults to ButtonStyle.Custom; Selected defaults to false; HoverHapticEffect and PressHapticEffect default to nil", function()
	for _, Class in { "TextButton", "ImageButton" } do
		local A = Instance.new(Class)
		Eq(A.Style, Enum.ButtonStyle.Custom)
		Eq(A.Selected, false)
		Eq(A.HoverHapticEffect, nil)
		Eq(A.PressHapticEffect, nil)
	end
end, { covers = { "GuiButton.Style", "GuiButton.Selected", "GuiButton.HoverHapticEffect", "GuiButton.PressHapticEffect" } })

Case("BasePlayerGui:GetGuiObjectsAtPosition", "a list of all the GuiObject instances which are occupying that screen position, sorted in the order they appear on screen from top to bottom", function(Gui)
	local A = Make(Gui, "Frame", { ZIndex = 1 })
	local B = Make(Gui, "Frame", { ZIndex = 2 })
	Make(Gui, "Frame", { Position = UDim2.fromOffset(500, 100) })
	local Place = A.AbsolutePosition + A.AbsoluteSize / 2
	local Got = PlayerGui:GetGuiObjectsAtPosition(Place.X, Place.Y)
	Eq(Got[1], B)
	Eq(Got[2], A)
	Eq(#Got, 2)
end)

-- TextBox

local function Field(Gui, Props)
	return Make(Gui, "TextBox", Props)
end

Case("TextBox", "By default, the TextBox.ClearTextOnFocus property is enabled and ensures there is no existing text when a TextBox is focused", function(Gui)
	local A = Field(Gui, { Text = "hello" })
	Eq(A.ClearTextOnFocus, true)
	Click(Centre(A))
	Eq(A.Text, "")
	A:ReleaseFocus()
	local B = Field(Gui, { Text = "hello", ClearTextOnFocus = false, Position = UDim2.fromOffset(400, 100) })
	Click(Centre(B))
	Eq(B.Text, "hello")
end, { covers = { "TextBox.ClearTextOnFocus" } })

Case("TextBox", "a single TextBox can be put in focus by clicking, tapping, or gamepad selection [a click here]. UserInputService:GetFocusedTextBox() can be used to check if any TextBox is in focus", function(Gui)
	local A, B = Field(Gui), Field(Gui, { Position = UDim2.fromOffset(400, 100) })
	Eq(UserInputService:GetFocusedTextBox(), nil)
	Click(Centre(A))
	Eq(UserInputService:GetFocusedTextBox(), A)
	Is(A:IsFocused() and not B:IsFocused(), "A")
	Click(Centre(B))
	Is(B:IsFocused() and not A:IsFocused(), "B")
	B:ReleaseFocus()
	Frames()
	Is(not B:IsFocused(), "released")
end, { covers = { "UserInputService:GetFocusedTextBox" } })

Case("TextBox.CaptureFocus", "Forces the client to focus on the TextBox... Focused also fires if TextBox focus is forced through TextBox:CaptureFocus()", function(Gui)
	local A = Field(Gui)
	local Focused = Log(A.Focused, {})
	A:CaptureFocus()
	Frames()
	Is(A:IsFocused(), "focused")
	Eq(#Focused, 1)
	A:ReleaseFocus()
end)

Case("TextBox.FocusLost", "enterPressed: whether the client pressed Enter to lose focus (true) or not (false); inputThatCausedFocusLoss: the type of input that caused the TextBox to lose focus", function(Gui)
	local A = Field(Gui)
	local Lost = Log(A.FocusLost, {})
	local X, Y = Centre(A)
	Click(X, Y)
	Type("hi")
	Press("Return")
	Eq(#Lost, 1, "Enter")
	Eq(Lost[1][1], true, "enterPressed")
	Eq(Lost[1][2].KeyCode, Enum.KeyCode.Return, "input")
	Eq(A.Text, "hi")
	Click(X, Y)
	Click(X + 400, Y + 100)
	Eq(#Lost, 2, "a click outside")
	Eq(Lost[2][1], false, "enterPressed")
	Eq(Lost[2][2].UserInputType, Enum.UserInputType.MouseButton1, "input")
end)

Case("TextBox.ReleaseFocus", "The submitted parameter lets you override the enterPressed parameter in the TextBox.FocusLost event. Defaults to false", function(Gui)
	local A = Field(Gui)
	local Lost = Log(A.FocusLost, {})
	for I, Args in { {}, { true }, { false } } do
		A:CaptureFocus()
		Frames()
		A:ReleaseFocus(table.unpack(Args))
		Frames()
		Eq(#Lost, I)
		Eq(Lost[I][1], Args[1] or false, "release " .. I)
	end
end)

Case("TextBox.MultiLine", "When set to true, text inside a TextBox is able to move onto multiple lines. This also enables players to use the Enter key to move onto a new line", function(Gui)
	Eq(Instance.new("TextBox").MultiLine, false, "default")
	local A = Field(Gui, { MultiLine = true })
	Click(Centre(A))
	Type("a")
	Press("Return")
	Type("b")
	Eq(A.Text, "a\nb")
	Is(A:IsFocused(), "keeps its focus")
	A:ReleaseFocus()
end)

Case("TextBox.CursorPosition", "the offset of the text cursor in bytes, or -1 if the TextBox is not currently being edited. if a player types in Hello and the waving hand sign, the cursor position would be 10, not 7, since the emoji uses 4 bytes", function(Gui)
	local A = Field(Gui)
	Eq(A.CursorPosition, -1, "not edited")
	Click(Centre(A))
	Eq(A.CursorPosition, 1, "empty")
	Type("Hello👋")
	Eq(A.CursorPosition, 10)
	A:ReleaseFocus()
	Frames()
	Eq(A.CursorPosition, -1, "released")
end)

Case("TextBox.SelectionStart", "the starting position of a text selection, or -1 if the TextBox has no range of selected text", function(Gui)
	local A = Field(Gui, { Text = "hello world", ClearTextOnFocus = false })
	A:CaptureFocus()
	Frames()
	Eq(A.SelectionStart, -1)
	A.CursorPosition, A.SelectionStart = 6, 1
	Frames()
	Type("bye")
	Eq(A.Text, "bye world", "typing replaces the selected text")
	A:ReleaseFocus()
end)

Case("TextBox.TextEditable", "determines whether the player can change the TextBox.Text through input", function(Gui)
	local A = Field(Gui, { Text = "keep", ClearTextOnFocus = false, TextEditable = false })
	Click(Centre(A))
	Type("x")
	Press("Backspace")
	Eq(A.Text, "keep")
	A:ReleaseFocus()
end)

Case("ui/text-input", "the following code uses GetPropertyChangedSignal to detect when the TextBox.Text changes, then it uses string.gsub() to disallow non-numbers", function(Gui)
	local A = Field(Gui)
	A:GetPropertyChangedSignal("Text"):Connect(function()
		A.Text = string.gsub(A.Text, "%D", "")
	end)
	Click(Centre(A))
	Type("1")
	Type("a")
	Type("2")
	Eq(A.Text, "12")
	A:ReleaseFocus()
end)

-- Selection

local function Select(Object)
	GuiService.SelectedObject = Object
	Frames()
end

local function Grid(Gui, Parent)
	local Made = {}
	for I, Place in { { 300, 200 }, { 450, 200 }, { 300, 300 }, { 150, 200 }, { 300, 100 } } do
		Made[I] = Make(Gui, "TextButton", { Position = UDim2.fromOffset(Place[1], Place[2]), Size = UDim2.fromOffset(60, 40) })
		Made[I].Parent = Parent or Gui
	end
	Frames()
	return Made[1], Made[2], Made[3], Made[4], Made[5]
end

Case("GuiService.GuiNavigationEnabled", "Used to enable and disable the default controller GUI navigation", function(Gui)
	local Mid, Right, Under, Left, Over = Grid(Gui)
	for Key, Want in { DPadRight = Right, DPadDown = Under, DPadLeft = Left, DPadUp = Over } do
		Select(Mid)
		Press(Key)
		Eq(GuiService.SelectedObject, Want, Key)
	end
	GuiService.GuiNavigationEnabled = false
	Select(Mid)
	Press("DPadRight")
	local Got = GuiService.SelectedObject
	GuiService.GuiNavigationEnabled = true
	Eq(Got, Mid, "disabled")
end)

Case("GuiObject.NextSelectionRight", "sets the GuiObject selected when the user moves the gamepad selector to the right", function(Gui)
	local Mid, Right, Under, Left, Over = Grid(Gui)
	for Key, Want in { Right = Under, Down = Left, Left = Over, Up = Right } do
		(Mid :: any)["NextSelection" .. Key] = Want
	end
	for Key, Want in { Right = Under, Down = Left, Left = Over, Up = Right } do
		Select(Mid)
		Press("DPad" .. Key)
		Eq(GuiService.SelectedObject, Want, Key)
	end
end, { covers = { "GuiObject.NextSelectionDown", "GuiObject.NextSelectionLeft", "GuiObject.NextSelectionUp" } })

Case("GuiObject.NextSelectionRight", "Moving the gamepad selector to the right sets the GuiService.SelectedObject to this object unless the GUI is not GuiObject.Selectable", function(Gui)
	local Mid, Right = Grid(Gui)
	Right.Selectable = false
	Mid.NextSelectionRight = Right
	Select(Mid)
	Press("DPadRight")
	Is(GuiService.SelectedObject ~= Right, "an object that is not Selectable")
end)

Case("GuiObject.Selectable", "setting this to false when a GUI is selected will not deselect it nor change the value of the GuiService.SelectedObject property", function(Gui)
	local Mid = Grid(Gui)
	Select(Mid)
	Eq(GuiService.SelectedObject, Mid, "selected")
	Mid.Selectable = false
	Frames(3)
	Eq(GuiService.SelectedObject, Mid, "after Selectable false")
end)

Case("GuiObject.SelectionGained", "The navigation direction that moved selection to this object, or GuiNavigationDirection.None if selection did not change through navigation input", function(Gui)
	local Mid, Right = Grid(Gui)
	local Gained, Lost, RightGained = Log(Mid.SelectionGained, {}), Log(Mid.SelectionLost, {}), Log(Right.SelectionGained, {})
	Select(Mid)
	Eq(#Gained, 1, "gained")
	Eq(Gained[1][1], (Enum :: any).GuiNavigationDirection.None, "direction when set")
	Press("DPadRight")
	Eq(#Lost, 1, "lost")
	Eq(Lost[1][1], (Enum :: any).GuiNavigationDirection.Right, "direction away")
	Eq(#RightGained, 1, "right gained")
	Eq(RightGained[1][1], (Enum :: any).GuiNavigationDirection.Right, "direction to")
end, { covers = { "GuiObject.SelectionLost", "Enum.GuiNavigationDirection.None", "Enum.GuiNavigationDirection.Right" } })

Case("GuiBase2d.SelectionChanged", "the event bubbles from that GuiObject to all of its ancestors. amISelected: True if the new selection matches the attached GuiBase2d", function(Gui)
	local Holder = Make(Gui, "Frame", { Position = UDim2.new(), Size = UDim2.fromScale(1, 1) })
	local Mid, Right = Grid(Gui, Holder)
	local Own, Up1, Root = Log(Mid.SelectionChanged, {}), Log(Holder.SelectionChanged, {}), Log(Gui.SelectionChanged, {})
	Select(Mid)
	for Name, List in { own = Own, parent = Up1, root = Root } do
		Eq(#List, 1, Name)
		Eq(List[1][1], Name == "own", Name .. " amISelected")
		Eq(List[1][2], nil, Name .. " previous")
		Eq(List[1][3], Mid, Name .. " new")
	end
	Select(Right)
	Eq(#Own, 2, "own when it leaves")
	Eq(Own[2][1], false)
	Eq(Own[2][2], Mid)
	Eq(Own[2][3], Right)
end)

Case("GuiBase2d.SelectionGroup", "SelectionBehavior.Escape (default): tries to first find a selection within the selection group and only moves outside if it does not find a suitable button; Stop: does not move outside of the group", function(Gui)
	local Group = Make(Gui, "Frame", { Position = UDim2.new(), Size = UDim2.fromOffset(300, 400) })
	Eq(Group.SelectionGroup, false, "default")
	for _, Way in { "Up", "Down", "Left", "Right" } do
		Eq((Group :: any)["SelectionBehavior" .. Way], Enum.SelectionBehavior.Escape, Way)
	end
	local A = Make(Group, "TextButton", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(60, 40) })
	local Inside = Make(Group, "TextButton", { Position = UDim2.fromOffset(220, 160), Size = UDim2.fromOffset(60, 40) })
	local Outside = Make(Gui, "TextButton", { Position = UDim2.fromOffset(400, 100), Size = UDim2.fromOffset(60, 40) })
	Group.SelectionGroup = true
	Select(A)
	Press("DPadRight")
	Eq(GuiService.SelectedObject, Inside, "the group's own first")
	Inside.Selectable = false
	Select(A)
	Press("DPadRight")
	Eq(GuiService.SelectedObject, Outside, "Escape")
	Group.SelectionBehaviorRight = Enum.SelectionBehavior.Stop
	Select(A)
	Press("DPadRight")
	Eq(GuiService.SelectedObject, A, "Stop")
	Group.SelectionGroup = false
	Press("DPadRight")
	Eq(GuiService.SelectedObject, Outside, "It only has an effect when SelectionGroup is true")
end, { covers = { "GuiBase2d.SelectionBehaviorRight", "Enum.SelectionBehavior.Escape", "Enum.SelectionBehavior.Stop" } })

Case("GuiService:Select", "searches all available selectable, visible and on-screen GuiObject that are descendants of selectionParent and sets the GuiService.SelectedObject to the GuiObject with the smallest GuiObject.SelectionOrder", function(Gui)
	local Mid, Right, Under, Left, Over = Grid(Gui)
	Eq(Mid.SelectionOrder, 0, "default")
	Mid.SelectionOrder, Right.SelectionOrder, Under.SelectionOrder, Left.SelectionOrder, Over.SelectionOrder = 5, 1, 4, -2, -3
	Over.Visible, Left.Selectable = false, false
	GuiService:Select(Gui)
	Frames()
	Eq(GuiService.SelectedObject, Right)
	Right.Position = UDim2.fromOffset(5000, 0)
	Frames()
	GuiService:Select(Gui)
	Frames()
	Eq(GuiService.SelectedObject, Under, "with the first one off screen")
end, { covers = { "GuiObject.SelectionOrder" } })

Case("GuiService.AutoSelectGuiEnabled", "the Select button on a gamepad or Backslash will automatically set a GUI as the selected object", function(Gui)
	Make(Gui, "TextButton")
	for _, Key in { "ButtonSelect", "BackSlash" } do
		Select(nil)
		Press(Key)
		Is(GuiService.SelectedObject, Key)
	end
	GuiService.AutoSelectGuiEnabled = false
	Select(nil)
	Press("ButtonSelect")
	local Got = GuiService.SelectedObject
	GuiService.AutoSelectGuiEnabled = true
	Eq(Got, nil, "disabled")
end)

Case(Service, "AddSelectionParent: gamepad GUI navigation will only consider selectable objects that are within the group (children of selectionParent)", function(Gui)
	local Menu = Make(Gui, "Frame", { Position = UDim2.new(), Size = UDim2.fromScale(1, 1) })
	local A = Make(Menu, "TextButton", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(60, 40) })
	local B = Make(Menu, "TextButton", { Position = UDim2.fromOffset(400, 100), Size = UDim2.fromOffset(60, 40) })
	local Other = Make(Gui, "TextButton", { Position = UDim2.fromOffset(250, 100), Size = UDim2.fromOffset(60, 40) })
	GuiService:AddSelectionParent("Menu", Menu)
	Select(A)
	Press("DPadRight")
	local Grouped = GuiService.SelectedObject
	GuiService:RemoveSelectionGroup("Menu")
	Eq(Grouped, B, "within the group")
	Select(A)
	Press("DPadRight")
	Eq(GuiService.SelectedObject, Other, "after RemoveSelectionGroup")
	GuiService:AddSelectionTuple("Pair", A, B)
	Select(A)
	Press("DPadRight")
	Grouped = GuiService.SelectedObject
	GuiService:RemoveSelectionGroup("Pair")
	Eq(Grouped, B, "AddSelectionTuple")
end, { covers = { "GuiService:AddSelectionParent", "GuiService:AddSelectionTuple" } })

-- GuiService and ScreenGui

Case(Service, "PreferredTextSize.Medium (default); PreferredTransparency: A value of 1 (default); TouchControlsEnabled defaults to true", function()
	Eq(GuiService.PreferredTextSize, Enum.PreferredTextSize.Medium)
	Eq(GuiService.PreferredTransparency, 1)
	Eq(GuiService.ReducedMotionEnabled, false)
	Eq(GuiService.TouchControlsEnabled, true)
	Eq(GuiService.MenuIsOpen, false)
	Eq(GuiService:IsTenFootInterface(), false)
	Is(typeof(GuiService.TopbarInset) == "Rect", "TopbarInset is a Rect")
	Eq(GuiService.ViewportDisplaySize.EnumType, Enum.DisplaySize)
end, { covers = { "GuiService.PreferredTextSize", "GuiService.PreferredTransparency", "GuiService.TouchControlsEnabled" } })

Case(Service, "GetInspectMenuEnabled: The feature is enabled by default and can be disabled using the GuiService:SetInspectMenuEnabled() method", function()
	Eq(GuiService:GetInspectMenuEnabled(), true)
	GuiService:SetInspectMenuEnabled(false)
	Eq(GuiService:GetInspectMenuEnabled(), false)
	GuiService:SetInspectMenuEnabled(true)
end, { covers = { "GuiService:GetInspectMenuEnabled", "GuiService:SetInspectMenuEnabled" } })

Case(Service, "GetGameplayPausedNotificationEnabled / SetGameplayPausedNotificationEnabled; GetEmotesMenuOpen / SetEmotesMenuOpen", function()
	GuiService:SetGameplayPausedNotificationEnabled(false)
	Eq(GuiService:GetGameplayPausedNotificationEnabled(), false)
	GuiService:SetGameplayPausedNotificationEnabled(true)
	Eq(GuiService:GetGameplayPausedNotificationEnabled(), true)
	GuiService:SetEmotesMenuOpen(true)
	Eq(GuiService:GetEmotesMenuOpen(), true)
	GuiService:SetEmotesMenuOpen(false)
	Eq(GuiService:GetEmotesMenuOpen(), false)
end, { covers = { "GuiService:GetGameplayPausedNotificationEnabled", "GuiService:SetGameplayPausedNotificationEnabled", "GuiService:GetEmotesMenuOpen", "GuiService:SetEmotesMenuOpen" } })

Case("ScreenGui.IgnoreGuiInset", "If this property is false (default), ScreenGui.ScreenInsets is set to CoreUISafeInsets. If this property is changed to true and ScreenInsets is currently set to CoreUISafeInsets, ScreenInsets will be set to DeviceSafeInsets", function()
	local A = Instance.new("ScreenGui")
	Eq(A.IgnoreGuiInset, false)
	Eq(A.ScreenInsets, Enum.ScreenInsets.CoreUISafeInsets)
	Eq(A.ClipToDeviceSafeArea, true, "ClipToDeviceSafeArea")
	Eq(A.SafeAreaCompatibility, Enum.SafeAreaCompatibility.FullscreenExtension, "SafeAreaCompatibility")
	Eq(A.ResetOnSpawn, true, "ResetOnSpawn")
	A.IgnoreGuiInset = true
	Eq(A.ScreenInsets, Enum.ScreenInsets.DeviceSafeInsets)
end)

Case("GuiBase2d.AbsolutePosition", "If the GuiBase2d is in a ScreenGui, the AbsolutePosition property uses the CoreUISafeInsets viewport coordinate system. The origin of this coordinate system is located at the bottom-left corner of the Roblox top bar", function(Gui)
	local Inset = GuiService:GetGuiInset()
	local A = New("Frame", { Size = UDim2.fromScale(1, 1) }, Gui)
	Frames()
	Eq(A.AbsolutePosition, Vector2.zero, "CoreUISafeInsets")
	Eq(A.AbsoluteSize, Vector2.new(800, 600) - Inset)
	for _, Name in { "DeviceSafeInsets", "None" } do
		Gui.ScreenInsets = Enum.ScreenInsets[Name]
		Frames()
		Eq(A.AbsolutePosition, -Inset, Name)
		Eq(A.AbsoluteSize, Vector2.new(800, 600), Name)
	end
end)

Case("GuiService:GetInsetArea", "returns a Rect describing the inset region relative to the ScreenInsets.CoreUISafeInsets area", function(Gui)
	for _, Insets in Enum.ScreenInsets:GetEnumItems() do
		local Area = GuiService:GetInsetArea(Insets)
		Gui.ScreenInsets = Insets
		Frames()
		Near(Area.Min, Gui.AbsolutePosition, Insets.Name .. " position", 1)
		Near(Area.Max - Area.Min, Gui.AbsoluteSize, Insets.Name .. " size", 1)
	end
	Eq(GuiService:GetInsetArea(Enum.ScreenInsets.CoreUISafeInsets).Min, Vector2.zero)
end)

-- Members of a phone's on-screen keyboard and of the mouse lock, as a desktop client's script reads them (recordings parity/play_probe_107 to play_probe_114 of 2026-12-19 (a Studio play test's client, two takes alike))
Case("TextBox.ShowNativeInput", "If set to true, input native to the platform is used instead of Roblox's built-in keyboard", function(Gui)
	local T = New("TextBox", { Size = UDim2.fromOffset(200, 40) }, Gui)
	Eq(T.ShowNativeInput, true, "default")
	T.ShowNativeInput = false
	Eq(T.ShowNativeInput, false, "written false")
	T.ShowNativeInput = true
	T:CaptureFocus()
	Frames()
	Eq(T:IsFocused(), true, "focused")
	Eq(UserInputService.OnScreenKeyboardVisible, false, "no on-screen keyboard on a desktop")
	Eq(UserInputService.OnScreenKeyboardPosition, Vector2.zero, "its position")
	Eq(UserInputService.OnScreenKeyboardSize, Vector2.zero, "its size")
	T:ReleaseFocus()
end)

Case("GuiButton.Modal", "If true while the GUI element is visible, the mouse will not be locked unless the right mouse button is down", function(Gui)
	local B = New("TextButton", { Size = UDim2.fromOffset(100, 40) }, Gui)
	Eq(B.Modal, false, "default")
	for _, Behavior in { Enum.MouseBehavior.LockCenter, Enum.MouseBehavior.LockCurrentPosition, Enum.MouseBehavior.Default } do
		UserInputService.MouseBehavior = Behavior
		Frames()
		B.Modal = true
		Frames()
		Eq(UserInputService.MouseBehavior, Behavior, Behavior.Name .. ": MouseBehavior reads as written with a visible Modal button")
		B.Visible = false
		Frames()
		Eq(UserInputService.MouseBehavior, Behavior, Behavior.Name .. ": with it hidden")
		B.Visible = true
		B.Modal = false
		Frames()
		Eq(UserInputService.MouseBehavior, Behavior, Behavior.Name .. ": not modal")
	end
	UserInputService.MouseBehavior = Enum.MouseBehavior.Default
end)

-- (what the screen shows of the button's middle at rest, under the mouse and pressed: its BackgroundColor3 stays as it was set)
Case("GuiButton.AutoButtonColor", "If true, the button will automatically change color when the mouse hovers over or clicks on it. If false, the button will not change", function(Gui)
	local Colour = Color3.fromRGB(200, 40, 40)
	local Seen = {}
	for _, Auto in { true, false } do
		local Button = New("TextButton", { Text = "", AutoButtonColor = Auto, BorderSizePixel = 0, BackgroundColor3 = Colour, Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(100, 50) }, Gui)
		Move(20, 20)
		Frames(3)
		local Rest = Draw(Gui)(Button, 50, 25)
		Move(150, 125)
		Frames(3)
		local Hover = Draw(Gui)(Button, 50, 25)
		Send({ type = "down", x = 150, y = 125, button = 1 })
		Frames(3)
		local Pressed = Draw(Gui)(Button, 50, 25)
		Send({ type = "up", x = 150, y = 125, button = 1 })
		Frames(3)
		Eq(Button.BackgroundColor3, Colour, `BackgroundColor3 with AutoButtonColor {Auto}`)
		Seen[Auto] = { table.concat(Rest, ","), table.concat(Hover, ","), table.concat(Pressed, ",") }
		Button:Destroy()
	end
	Is(Seen[true][2] ~= Seen[true][1], `with AutoButtonColor true, hovered {Seen[true][2]} against {Seen[true][1]} at rest`)
	Is(Seen[true][3] ~= Seen[true][1], `with AutoButtonColor true, pressed {Seen[true][3]} against {Seen[true][1]} at rest`)
	Eq(Seen[false][2], Seen[false][1], "with AutoButtonColor false, hovered against at rest")
	Eq(Seen[false][3], Seen[false][1], "with AutoButtonColor false, pressed against at rest")
end)

-- TextBox.ReturnPressedFromOnScreenKeyboard on a desktop, which has no on-screen keyboard: it connects, and neither Return nor a
-- release of the focus as if by Enter fires it (sim recording automation/client/punch_two_distances/20261220T171741, two sessions alike)
Case("TextBox.ReturnPressedFromOnScreenKeyboard", "On mobile and console, this event fires when the TextBox is focused and the player presses the on-screen keyboard's return/enter button", function(Gui)
	local T = Field(Gui)
	local Returns, Lost = Log(T.ReturnPressedFromOnScreenKeyboard, {}), Log(T.FocusLost, {})
	T:CaptureFocus()
	Frames()
	Eq(UserInputService.OnScreenKeyboardVisible, false, "no on-screen keyboard")
	Press("Return")
	Frames()
	Eq(#Lost, 1, "Return took the focus")
	Eq(Lost[1][1], true, "enterPressed")
	T:CaptureFocus()
	Frames()
	T:ReleaseFocus(true)
	Frames()
	Eq(#Lost, 2, "released")
	Eq(#Returns, 0, "the event never fired")
end)
