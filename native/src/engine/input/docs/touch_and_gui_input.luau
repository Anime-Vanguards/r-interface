-- Touch events and gestures as Roblox's API reference states them (create.roblox.com/docs/reference/engine/classes/
-- UserInputService, /GuiObject, /TextBox): a case per documented rule, the reference's sentence as its quote. A touch
-- device (docs_tests.rs runs this file with the touch flag); every finger event steps one frame (1/60 s).

local GESTURE_PROCESSED = "gameProcessedEvent is true only when a UI element in your experience's UI or in Roblox's core UI sank the gesture. This requires an Active element under the gesture and a connected gesture event on any GuiObject in the same ScreenGui"

local function Finger(Kind, X, Y, Index)
	Send({ type = Kind, x = X, y = Y, button = 1, finger = Index or 0 })
	Frames()
end

local function Tap(X, Y)
	Finger("down", X, Y)
	Finger("up", X, Y)
	Frames(14)
end

-- One finger from X, Y by ByX, ByY over `Steps` frames, then lifted
local function Drag(X, Y, ByX, ByY, Steps)
	Steps = Steps or 8
	Finger("down", X, Y)
	for Step = 1, Steps do
		Finger("move", X + ByX * Step / Steps, Y + ByY * Step / Steps)
	end
	Finger("up", X + ByX, Y + ByY)
	Frames(2)
end

-- Two fingers from A and B to A2 and B2 over `Steps` frames, then lifted
local function Two(A, B, A2, B2, Steps)
	Steps = Steps or 12
	Finger("down", A.X, A.Y, 0)
	Finger("down", B.X, B.Y, 1)
	for Step = 1, Steps do
		local T = Step / Steps
		local P, Q = A:Lerp(A2, T), B:Lerp(B2, T)
		Send({ type = "move", x = P.X, y = P.Y, button = 1, finger = 0 })
		Send({ type = "move", x = Q.X, y = Q.Y, button = 1, finger = 1 })
		Frames()
	end
	Finger("up", A2.X, A2.Y, 0)
	Finger("up", B2.X, B2.Y, 1)
	Frames(2)
end

local function Hold(X, Y, Seconds)
	Finger("down", X, Y)
	Frames(math.floor(Seconds * 60))
	Finger("up", X, Y)
	Frames(2)
end

-- The states a gesture signal fired with, in order, the repeated Change ones as one
local function States(List, At)
	local Out = {}
	for _, E in List do
		local Name = E[At].Name
		if Out[#Out] ~= Name then
			table.insert(Out, Name)
		end
	end
	return table.concat(Out, ",")
end

local function Pad(Gui, Props)
	local P = New("Frame", { Position = UDim2.fromOffset(200, 150), Size = UDim2.fromOffset(400, 300), Active = true }, Gui)
	for Name, Value in Props or {} do
		(P :: any)[Name] = Value
	end
	Frames()
	return P
end

-- UserInputService: touches
Case("UserInputService.TouchStarted", "This is the same object throughout the lifetime of the touch, so comparing InputObjects when they are touch objects is valid to determine if it's the same finger", function()
	local Started, Moved, Ended = Log(UserInputService.TouchStarted, {}), Log(UserInputService.TouchMoved, {}), Log(UserInputService.TouchEnded, {})
	Finger("down", 300, 300)
	Finger("move", 320, 300)
	Finger("up", 320, 300)
	Frames(14)
	Eq(#Started, 1, "TouchStarted")
	Is(#Moved >= 1, "TouchMoved fires")
	Eq(#Ended, 1, "TouchEnded")
	Eq(Started[1][1].UserInputType, Enum.UserInputType.Touch, "its UserInputType")
	Is(Moved[1][1] == Started[1][1], "TouchMoved's object is TouchStarted's")
	Is(Ended[1][1] == Started[1][1], "TouchEnded's object is TouchStarted's")
end, { covers = { "UserInputService.TouchMoved", "UserInputService.TouchEnded" } })
Case("UserInputService.TouchStarted", "comparing InputObjects when they are touch objects is valid to determine if it's the same finger", function()
	local Started = Log(UserInputService.TouchStarted, {})
	Finger("down", 300, 300, 0)
	Finger("down", 500, 300, 1)
	Finger("up", 300, 300, 0)
	Finger("up", 500, 300, 1)
	Frames(14)
	Eq(#Started, 2, "TouchStarted for two fingers")
	Is(Started[1][1] ~= Started[2][1], "two fingers have two InputObjects")
end)
Case("UserInputService.TouchStarted", "Fires when a user places their finger on the screen of a TouchEnabled device", function()
	local States = {}
	local C = UserInputService.TouchStarted:Connect(function(Touch)
		table.insert(States, Touch.UserInputState.Name)
	end)
	local E = UserInputService.TouchEnded:Connect(function(Touch)
		table.insert(States, Touch.UserInputState.Name)
	end)
	Finger("down", 300, 300)
	Finger("up", 300, 300)
	Frames(14)
	C:Disconnect()
	E:Disconnect()
	Eq(table.concat(States, ","), "Begin,End", "the touch's state at TouchStarted and TouchEnded")
end, { covers = { "UserInputService.TouchEnded" } })
Case("UserInputService.TouchMoved", "Note that its Position is a Vector3 but only includes X and Y coordinates (Z is always 0)", function()
	local Positions = {}
	local C = UserInputService.TouchMoved:Connect(function(Touch)
		table.insert(Positions, Touch.Position)
	end)
	Finger("down", 300, 300)
	Finger("move", 340, 310)
	Finger("move", 380, 320)
	Finger("up", 380, 320)
	Frames(14)
	C:Disconnect()
	Is(#Positions >= 2, "TouchMoved for two moves")
	for _, P in Positions do
		Eq(typeof(P), "Vector3", "Position's type")
		Eq(P.Z, 0, "Position.Z")
	end
	Near(Positions[#Positions].X - Positions[1].X, 40, "X travel between the moves", 0.01)
end)

-- UserInputService: gestures
Case("UserInputService.TouchTap", "This event fires when a user taps their finger on the screen of a TouchEnabled device, regardless of whether the user taps in the 3D world or on a GuiObject element", function(Gui)
	local Button = New("TextButton", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(100, 60), Text = "" }, Gui)
	Frames()
	local Taps = Log(UserInputService.TouchTap, {})
	local X, Y = Centre(Button)
	Tap(X, Y)
	Tap(600, 450)
	Eq(#Taps, 2, "TouchTap for a tap on a button and one on the world")
	Eq(#Taps[1][1], 1, "positions of a one-finger tap")
	Eq(typeof(Taps[1][1][1]), "Vector2", "a position's type")
	Eq(Taps[1][2], true, "gameProcessedEvent for a tap on the button")
	Eq(Taps[2][2], false, "gameProcessedEvent for a tap on the world")
end)
Case("UserInputService.TouchTapInWorld", "This event fires when a user taps their finger on the screen of a TouchEnabled device and the tap location is in the 3D world rather than on a GuiObject element", function(Gui)
	local Button = New("TextButton", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(100, 60), Text = "" }, Gui)
	Frames()
	local Taps = Log(UserInputService.TouchTapInWorld, {})
	Tap(600, 450)
	local World = #Taps
	local X, Y = Centre(Button)
	Tap(X, Y)
	Eq(World, 1, "TouchTapInWorld for a tap on the world")
	Eq(typeof(Taps[1][1]), "Vector2", "its position")
	Eq(Taps[1][2], false, "processedByUI")
	Eq(#Taps, 2, "TouchTapInWorld for a tap on a button")
	Eq(Taps[2][1], Vector2.new(X, Y), "the button tap's screen position")
	Eq(Taps[2][2], true, "processedByUI on a button")
	Button.Active = false
	Frames()
	Tap(X, Y)
	Eq(#Taps, 3, "TouchTapInWorld on an inactive button")
	Eq(Taps[3][2], false, "processedByUI on an inactive button")
end, { studio = "TouchTapInWorld also fires over GUI objects, with the screen position and the same processed flag as TouchTap, recording parity/touch_tap_in_world/2026-12-21-102814-ca31df" })
Case("UserInputService.TouchLongPress", "This event fires when a user holds at least one finger for a short amount of time on the screen of a TouchEnabled device", function()
	local Presses = Log(UserInputService.TouchLongPress, {})
	Hold(400, 300, 1.5)
	Eq(States(Presses, 2), "Begin,End", "TouchLongPress states for a 1.5 s hold")
	Eq(#Presses[1][1], 1, "positions of a one-finger long press")
	Tap(400, 300)
	Eq(States(Presses, 2), "Begin,End", "after a tap")
end)
Case("UserInputService.TouchPan", "totalTranslation: The size of the pan gesture from start to end, in pixels", function()
	local Pans = Log(UserInputService.TouchPan, {})
	Drag(250, 300, 300, 0, 20)
	Is(#Pans >= 2, "TouchPan fires (" .. #Pans .. ")")
	Eq(States(Pans, 4), "Begin,Change,End", "its states")
	local Last = Pans[#Pans][2]
	Near(Last.X, 300, "totalTranslation.X at the end", 1)
	Near(Last.Y, 0, "totalTranslation.Y at the end", 1)
end)
Case("UserInputService.TouchPinch", "scale: The magnitude of the pinch from start to finish (in pixels) divided by the starting pinch positions", function()
	local Pinches = Log(UserInputService.TouchPinch, {})
	Two(Vector2.new(350, 300), Vector2.new(450, 300), Vector2.new(250, 300), Vector2.new(550, 300))
	Is(#Pinches >= 2, "TouchPinch fires (" .. #Pinches .. ")")
	Eq(States(Pinches, 4), "Begin,Change,End", "its states")
	local Biggest = 0
	for _, E in Pinches do
		Biggest = math.max(Biggest, E[2])
	end
	Is(Biggest > 1.5, "the scale of fingers moving apart 100 to 300 px grows past 1.5 (got " .. Biggest .. ")")
	Eq(#Pinches[1][1], 2, "positions of a two-finger pinch")
end)
Case("UserInputService.TouchPinch", "This event fires when a user performs a pinch gesture on the screen of a TouchEnabled device", function()
	local Pinches = Log(UserInputService.TouchPinch, {})
	Two(Vector2.new(250, 300), Vector2.new(550, 300), Vector2.new(350, 300), Vector2.new(450, 300))
	Is(#Pinches >= 2, "TouchPinch fires (" .. #Pinches .. ")")
	local Smallest = math.huge
	for _, E in Pinches do
		Smallest = math.min(Smallest, E[2])
	end
	Is(Smallest < 0.6, "the scale of fingers moving together 300 to 100 px drops below 0.6 (got " .. Smallest .. ")")
end)
Case("UserInputService.TouchRotate", "rotation: The number of degree the gesture has rotated since the start of the gesture", function()
	local Turns = Log(UserInputService.TouchRotate, {})
	local Centre_ = Vector2.new(400, 300)
	Finger("down", 500, 300, 0)
	Finger("down", 300, 300, 1)
	for Step = 1, 15 do
		local Angle = math.rad(90 * Step / 15)
		local Off = Vector2.new(math.cos(Angle), math.sin(Angle)) * 100
		local P, Q = Centre_ + Off, Centre_ - Off
		Send({ type = "move", x = P.X, y = P.Y, button = 1, finger = 0 })
		Send({ type = "move", x = Q.X, y = Q.Y, button = 1, finger = 1 })
		Frames()
	end
	Finger("up", 400, 400, 0)
	Finger("up", 400, 200, 1)
	Frames(2)
	Is(#Turns >= 2, "TouchRotate fires (" .. #Turns .. ")")
	Eq(States(Turns, 4), "Begin,Change,End", "its states")
	local Most = 0
	for _, E in Turns do
		if math.abs(E[2]) > math.abs(Most) then
			Most = E[2]
		end
	end
	-- (Studio passes radians)
	Near(math.abs(Most), math.pi / 2, "radians turned for a quarter turn", 0.035)
end, { studio = "a quarter turn passes 1.571, radians, recording play_probe_099" })
Case("UserInputService.TouchSwipe", "This event fires on a TouchEnabled device when a user places their finger(s) down on the screen, pans across the screen, and lifts their finger(s) off with a certain speed of movement", function()
	local Swipes = Log(UserInputService.TouchSwipe, {})
	Drag(600, 300, -300, 0, 6)
	Drag(400, 450, 0, -300, 6)
	Eq(#Swipes, 2, "TouchSwipe for two quick swipes")
	Eq(Swipes[1][1], Enum.SwipeDirection.Left, "the first's direction")
	Eq(Swipes[2][1], Enum.SwipeDirection.Up, "the second's direction")
	Eq(Swipes[1][2], 1, "numberOfTouches")
end)
Case("UserInputService.TouchSwipe", "lifts their finger(s) off with a certain speed of movement", function()
	local Swipes = Log(UserInputService.TouchSwipe, {})
	Finger("down", 300, 300)
	for Step = 1, 120 do
		Finger("move", 300 + Step, 300)
	end
	Frames(30)
	Finger("up", 420, 300)
	Frames(2)
	Eq(#Swipes, 0, "TouchSwipe for a slow drag that stops before the lift")
end)
Case("UserInputService.TouchDrag", "dragDirection: The predominant drag direction for the event (Up, Down, Left, or Right). numberOfTouches: Currently only supports one touch for a value of 1", function()
	local Drags = Log(UserInputService.TouchDrag, {})
	Drag(250, 300, 300, 40, 6)
	Is(#Drags >= 1, "TouchDrag fires for a quick drag")
	Eq(Drags[1][1], Enum.SwipeDirection.Right, "its direction")
	Eq(Drags[1][2], 1, "numberOfTouches")
end)

-- gameProcessedEvent for gestures
Case("UserInputService.TouchPan", GESTURE_PROCESSED, function(Gui)
	local Area = Pad(Gui)
	local Pans = Log(UserInputService.TouchPan, {})
	local X, Y = Centre(Area)
	Drag(X - 100, Y, 200, 0, 12)
	local Without = Pans[#Pans] and Pans[#Pans][5]
	local C = Area.TouchTap:Connect(function() end)
	Frames()
	Drag(X - 100, Y, 200, 0, 12)
	local With = Pans[#Pans] and Pans[#Pans][5]
	C:Disconnect()
	Eq(Without, false, "gameProcessedEvent with no GuiObject gesture connection")
	Eq(With, true, "gameProcessedEvent with a TouchTap connection in the ScreenGui")
end, { covers = { "GuiObject.TouchTap" } })
Case("UserInputService.TouchPan", "Connections on UserInputService do not count", function(Gui)
	local Area = Pad(Gui)
	local Pans = Log(UserInputService.TouchPan, {})
	Log(UserInputService.TouchTap, {})
	local X, Y = Centre(Area)
	Drag(X - 100, Y, 200, 0, 12)
	Eq(Pans[#Pans] and Pans[#Pans][5], false, "gameProcessedEvent with only UserInputService connections")
end)
Case("UserInputService.TouchSwipe", "GuiButtons are active by default, but Frame and ScrollingFrame are not", function(Gui)
	local Area = Pad(Gui, { Active = false })
	local Hook = New("TextButton", { Position = UDim2.fromOffset(0, 0), Size = UDim2.fromOffset(20, 20), Text = "" }, Gui)
	Hook.TouchSwipe:Connect(function() end)
	local Swipes = Log(UserInputService.TouchSwipe, {})
	local X, Y = Centre(Area)
	Drag(X + 150, Y, -300, 0, 6)
	Eq(#Swipes, 1, "TouchSwipe")
	Eq(Swipes[1][3], false, "gameProcessedEvent over a Frame that is not Active")
end, { covers = { "GuiObject.TouchSwipe" } })

-- GuiObject gestures
Case("GuiObject.TouchTap", "A tap is a quick single touch without any movement involved ... It fires with a table of Vector2 objects that describe the relative positions of the fingers involved in the gesture", function(Gui)
	local Area = Pad(Gui)
	local Taps, Pans = Log(Area.TouchTap, {}), Log(Area.TouchPan, {})
	local X, Y = Centre(Area)
	Tap(X, Y)
	Eq(#Taps, 1, "TouchTap for a tap")
	Eq(#Taps[1][1], 1, "its positions")
	Eq(#Pans, 0, "TouchPan for a tap")
	Drag(X - 100, Y, 200, 0, 12)
	Eq(#Taps, 1, "TouchTap for a drag")
end, { covers = { "GuiObject.TouchPan" } })
Case("GuiObject.TouchLongPress", "it fires multiple times: Begin after a brief delay, Change if the player moves their finger during the gesture, and finally End", function(Gui)
	local Area = Pad(Gui)
	local Presses = Log(Area.TouchLongPress, {})
	local X, Y = Centre(Area)
	Finger("down", X, Y)
	local Right = #Presses
	Frames(90)
	Finger("move", X + 2, Y + 1)
	Finger("up", X + 2, Y + 1)
	Frames(2)
	Eq(Right, 0, "TouchLongPress right as the finger comes down")
	Eq(States(Presses, 2), "Begin,Change,End", "its states")
end)
Case("GuiObject.TouchLongPress", "Fires when the player starts, continues and stops long-pressing the UI element", function(Gui)
	local Area = Pad(Gui)
	local Presses = Log(Area.TouchLongPress, {})
	local X, Y = Centre(Area)
	Hold(X, Y, 1.5)
	Eq(States(Presses, 2), "Begin,End", "TouchLongPress states for a 1.5 s hold")
	Eq(#Presses[1][1], 1, "its positions")
end)
Case("GuiObject.TouchPan", "it fires multiple times: Begin after a brief delay, Change when the player moves their finger during the gesture, and finally with End", function(Gui)
	local Area = Pad(Gui)
	local Pans = Log(Area.TouchPan, {})
	local X, Y = Centre(Area)
	Drag(X - 150, Y, 300, 0, 20)
	Is(#Pans >= 2, "TouchPan fires (" .. #Pans .. ")")
	Eq(States(Pans, 4), "Begin,Change,End", "its states")
	Near(Pans[#Pans][2].X, 300, "totalTranslation.X: how far the pan has gone from its starting point", 1)
end)
Case("GuiObject.TouchPinch", "A pinch happens when two or more fingers move closer together, and a pull happens when they move apart", function(Gui)
	local Area = Pad(Gui)
	local Pinches = Log(Area.TouchPinch, {})
	Two(Vector2.new(350, 330), Vector2.new(450, 330), Vector2.new(250, 330), Vector2.new(550, 330))
	Is(#Pinches >= 2, "TouchPinch fires (" .. #Pinches .. ")")
	Eq(States(Pinches, 4), "Begin,Change,End", "its states")
	Is(Pinches[#Pinches - 1][2] > 1, "the scale of a pull is above 1 (got " .. Pinches[#Pinches - 1][2] .. ")")
end)
Case("GuiObject.TouchRotate", "rotation: A float indicating how much the rotation has gone from the start of the gesture ... it fires multiple times: Begin after a brief delay, Change when the player moves a finger during the gesture, and finally with End", function(Gui)
	local Area = Pad(Gui)
	local Turns = Log(Area.TouchRotate, {})
	local Centre_ = Vector2.new(400, 330)
	Finger("down", 480, 330, 0)
	Finger("down", 320, 330, 1)
	for Step = 1, 12 do
		local Angle = math.rad(60 * Step / 12)
		local Off = Vector2.new(math.cos(Angle), math.sin(Angle)) * 80
		local P, Q = Centre_ + Off, Centre_ - Off
		Send({ type = "move", x = P.X, y = P.Y, button = 1, finger = 0 })
		Send({ type = "move", x = Q.X, y = Q.Y, button = 1, finger = 1 })
		Frames()
	end
	Finger("up", 440, 399, 0)
	Finger("up", 360, 261, 1)
	Frames(2)
	Is(#Turns >= 2, "TouchRotate fires (" .. #Turns .. ")")
	Eq(States(Turns, 4), "Begin,Change,End", "its states")
	local Last = math.abs(Turns[#Turns - 1][2])
	Is(Last > math.abs(Turns[1][2]), "the rotation grows from the gesture's start as the fingers turn")
end)
Case("GuiObject.TouchSwipe", "It fires with the direction of the gesture (Up, Down, Left or Right) and the number of touch points involved in the gesture", function(Gui)
	local Area = Pad(Gui)
	local Swipes = Log(Area.TouchSwipe, {})
	local X, Y = Centre(Area)
	Drag(X, Y - 100, 0, 200, 5)
	Eq(#Swipes, 1, "TouchSwipe for a quick swipe down")
	Eq(Swipes[1][1], Enum.SwipeDirection.Down, "its direction")
	Eq(Swipes[1][2], 1, "numberOfTouches")
end)

-- GuiObject input events from a finger
Case("GuiObject.InputBegan", "This event fires when a user begins interacting with the GuiObject via a Human-Computer Interface device (Mouse button down, touch begin, keyboard button down, etc)", function(Gui)
	local Area = Pad(Gui)
	local Seen = {}
	for _, Signal in { "InputBegan", "InputChanged", "InputEnded" } do
		(Area :: any)[Signal]:Connect(function(Input)
			if Input.UserInputType == Enum.UserInputType.Touch then
				local Entry = Signal .. ":" .. Input.UserInputState.Name
				if Seen[#Seen] ~= Entry then
					table.insert(Seen, Entry)
				end
			end
		end)
	end
	local X, Y = Centre(Area)
	Finger("down", X, Y)
	Finger("move", X + 20, Y)
	Finger("move", X + 40, Y)
	Finger("up", X + 40, Y)
	Frames(14)
	Eq(table.concat(Seen, ","), "InputBegan:Begin,InputChanged:Change,InputEnded:End", "a finger's events on the frame")
end, { covers = { "GuiObject.InputChanged", "GuiObject.InputEnded" } })

-- TextBox
Case("TextBox.Focused", "This event fires when the TextBox gains focus, typically when a player clicks/taps on the TextBox to begin text entry", function(Gui)
	local A = New("TextBox", { Position = UDim2.fromOffset(200, 150), Size = UDim2.fromOffset(200, 50), Text = "", ClearTextOnFocus = false }, Gui)
	Frames()
	local Focused = Log(A.Focused, {})
	local X, Y = Centre(A)
	Tap(X, Y)
	local Tapped = A:IsFocused()
	A:ReleaseFocus()
	Frames()
	Eq(#Focused, 1, "Focused after a tap")
	Eq(Tapped, true, "IsFocused after a tap")
end, { covers = { "TextBox:IsFocused" } })
