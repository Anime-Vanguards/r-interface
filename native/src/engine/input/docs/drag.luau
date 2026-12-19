local Detector = "UIDragDetector"
local Style, Response, Relativity = Enum.UIDragDetectorDragStyle, Enum.UIDragDetectorResponseStyle, Enum.UIDragDetectorDragRelativity
local Bounding = Enum.UIDragDetectorBoundingBehavior

-- A 400 x 300 box with a 40 x 40 handle at 100, 100 and its detector
local function Make(Gui, Props, Handle)
	local Box = New("Frame", { Position = UDim2.fromOffset(50, 50), Size = UDim2.fromOffset(400, 300) }, Gui)
	local A = New("Frame", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(40, 40) }, nil)
	for Name, Value in Handle or {} do
		A[Name] = Value
	end
	A.Parent = Box
	local D = New(Detector, {}, A)
	for Name, Value in Props or {} do
		D[Name] = Value
	end
	Frames()
	return A, D, Box
end

-- Presses the centre of A and moves the mouse by X, Y; lets go unless Hold
local function Drag(A, X, Y, Hold)
	local FromX, FromY = Centre(A)
	Move(FromX, FromY)
	Down(FromX, FromY)
	Move(FromX + X / 2, FromY + Y / 2)
	Move(FromX + X, FromY + Y)
	if not Hold then
		Up(FromX + X, FromY + Y)
	end
	return FromX + X, FromY + Y
end

Case(Detector, "DragAxis (1, 0); ReferenceUIInstance nil; Min/MaxDragTranslation {0, 0}, {0, 0}; Min/MaxDragAngle 0; BoundingBehavior.Automatic; ResponseStyle.Offset is the setting by default; UIDragSpeedAxisMapping.XY", function()
	local D = Instance.new(Detector)
	Eq(D.DragAxis, Vector2.new(1, 0))
	Eq(D.ReferenceUIInstance, nil)
	Eq(D.MinDragTranslation, UDim2.new())
	Eq(D.MaxDragTranslation, UDim2.new())
	Eq(D.MinDragAngle, 0)
	Eq(D.MaxDragAngle, 0)
	Eq(D.BoundingBehavior, Bounding.Automatic)
	Eq(D.ResponseStyle, Response.Offset)
	Eq(D.UIDragSpeedAxisMapping, (Enum :: any).UIDragSpeedAxisMapping.XY)
	Eq(D.Enabled, true)
	Eq(D.DragStyle, Style.TranslatePlane, "2D motion by default")
end, { covers = { "UIDragDetector.DragAxis", "UIDragDetector.ReferenceUIInstance", "UIDragDetector.MinDragTranslation", "UIDragDetector.MaxDragTranslation", "UIDragDetector.MinDragAngle", "UIDragDetector.MaxDragAngle", "UIDragDetector.BoundingBehavior", "UIDragDetector.ResponseStyle", "UIDragDetector.UIDragSpeedAxisMapping" } })

Case("UIDragDetectorResponseStyle.Offset", "Move by the UDim.Offset values of the detector's parent's GuiObject.Position value", function(Gui)
	local A = Make(Gui, {}, { Position = UDim2.new(0.25, 0, 0.25, 0) })
	Drag(A, 60, 30)
	Eq(A.Position, UDim2.new(0.25, 60, 0.25, 30))
end)

Case("UIDragDetectorResponseStyle.Scale", "Move by the UDim.Scale values of the detector's parent's GuiObject.Position value", function(Gui)
	local A = Make(Gui, { ResponseStyle = Response.Scale }, { Position = UDim2.new(0, 100, 0, 100) })
	Drag(A, 40, 30)
	Near(A.Position.X.Scale, 0.1, "x")
	Near(A.Position.Y.Scale, 0.1, "y")
	Eq(A.Position.X.Offset, 100, "offset")
end)

Case("UIDragDetectorResponseStyle.CustomOffset", "The UI element will not move at all, but the UDim.Offset values of the detector's DragUDim2 will still be updated and the detector's events will still fire", function(Gui)
	local A, D = Make(Gui, { ResponseStyle = Response.CustomOffset })
	local Continue = Log(D.DragContinue, {})
	Drag(A, 60, 30, true)
	Eq(A.Position, UDim2.fromOffset(100, 100))
	Eq(D.DragUDim2, UDim2.fromOffset(60, 30))
	Is(#Continue >= 1, "DragContinue")
end)

Case("UIDragDetectorResponseStyle.CustomScale", "The UI element will not move at all, but the UDim.Scale values of the detector's DragUDim2 will still be updated", function(Gui)
	local A, D = Make(Gui, { ResponseStyle = Response.CustomScale })
	Drag(A, 40, 30, true)
	Eq(A.Position, UDim2.fromOffset(100, 100))
	Near(D.DragUDim2.X.Scale, 0.1)
	Near(D.DragUDim2.Y.Scale, 0.1)
end)

Case("UIDragDetectorDragStyle.TranslateLine", "1D motion along the detector's UIDragDetector.DragAxis", function(Gui)
	local A, D = Make(Gui, { DragStyle = Style.TranslateLine })
	Drag(A, 60, 30)
	Eq(A.Position, UDim2.fromOffset(160, 100), "x")
	D.DragAxis = Vector2.new(0, 1)
	Drag(A, 60, 30)
	Eq(A.Position, UDim2.fromOffset(160, 130), "y")
end)

Case("UIDragDetectorDragStyle.Rotate", "By default, rotation about the absolute center position of the detector's parent GuiObject", function(Gui)
	local A = Make(Gui, { DragStyle = Style.Rotate })
	local X, Y = Centre(A)
	Move(X + 15, Y)
	Down(X + 15, Y)
	Move(X + 10, Y + 10)
	Move(X, Y + 15)
	Up(X, Y + 15)
	Near(A.Rotation, 90, "rotation", 0.5)
	Eq(A.Position, UDim2.fromOffset(100, 100))
end)

Case("UIDragDetector.MaxDragAngle", "If MaxDragAngle is greater than MinDragAngle, rotation will be clamped within that range", function(Gui)
	local A = Make(Gui, { DragStyle = Style.Rotate, MinDragAngle = -20, MaxDragAngle = 30 })
	local X, Y = Centre(A)
	Move(X + 15, Y)
	Down(X + 15, Y)
	Move(X, Y + 15)
	Near(A.Rotation, 30, "clockwise", 0.01)
	Move(X + 15, Y)
	Move(X, Y - 15)
	Near(A.Rotation, -20, "counterclockwise", 0.01)
end)

Case("UIDragDetector.MaxDragTranslation", "If MaxDragTranslation is greater than MinDragTranslation, translation will be clamped within that range", function(Gui)
	local A = Make(Gui, { MinDragTranslation = UDim2.fromOffset(-20, -10), MaxDragTranslation = UDim2.fromOffset(30, 15) })
	local X, Y = Centre(A)
	Move(X, Y)
	Down(X, Y)
	Move(X + 100, Y + 100)
	Eq(A.Position, UDim2.fromOffset(130, 115), "maximum")
	Move(X - 90, Y - 90)
	Eq(A.Position, UDim2.fromOffset(80, 90), "minimum")
end)

Case("UIDragDetector.Enabled", "If true, the UIDragDetector responds to user input; if false, it does not", function(Gui)
	local A, D = Make(Gui, { Enabled = false })
	local Started = Log(D.DragStart, {})
	Drag(A, 50, 50)
	Eq(A.Position, UDim2.fromOffset(100, 100))
	Eq(#Started, 0)
end)

Case(Detector, "DragStart fires when a user starts dragging; DragContinue fires when a user continues dragging after DragStart has been initiated; DragEnd fires when a user stops dragging. inputPosition: the current input position", function(Gui)
	local A, D = Make(Gui)
	local Order2 = {}
	for _, Name in { "DragStart", "DragContinue", "DragEnd" } do
		(D :: any)[Name]:Connect(function(Place)
			Is(typeof(Place) == "Vector2", Name .. " position")
			table.insert(Order2, Name)
		end)
	end
	Drag(A, 60, 30)
	Eq(Order2[1], "DragStart")
	Eq(Order2[2], "DragContinue")
	Eq(Order2[#Order2], "DragEnd")
end, { covers = { "UIDragDetector.DragStart", "UIDragDetector.DragContinue", "UIDragDetector.DragEnd" } })

Case("UIDragDetector.BoundingUI", "will not allow the bounds of the parent GuiObject to be dragged outside the bounds of the BoundingUI instance", function(Gui)
	local A, D, Box = Make(Gui)
	D.BoundingUI = Box
	Drag(A, 600, 400)
	Near(A.AbsolutePosition - Box.AbsolutePosition, Vector2.new(360, 260), "bottom right", 0.5)
	Drag(A, -700, -500)
	Near(A.AbsolutePosition - Box.AbsolutePosition, Vector2.zero, "top left", 0.5)
end)

Case("UIDragDetectorBoundingBehavior.HitPoint", "Bounds the dragged UI only by the exact hit/grab point and its respective position after translation/rotation", function(Gui)
	local A, D, Box = Make(Gui, { BoundingBehavior = Bounding.HitPoint })
	D.BoundingUI = Box
	Drag(A, 600, 0)
	Near(A.AbsolutePosition.X - Box.AbsolutePosition.X, 380, "its centre, the grab point, stops at the edge", 1)
end)

Case("UIDragDetector.SetDragStyleFunction", "By default, the returned UDim2 and float will be the final desired position/rotation in the local space of the detector's parent", function(Gui)
	local A, D = Make(Gui, { DragStyle = Style.Scriptable })
	D:SetDragStyleFunction(function(Place)
		Is(typeof(Place) == "Vector2", "input position")
		return UDim2.fromOffset(7, 9), 15
	end)
	Drag(A, 60, 30)
	Eq(A.Position, UDim2.fromOffset(7, 9))
	Near(A.Rotation, 15)
end)

Case("UIDragDetector.DragRelativity", "returning the same UDim2 with this property set to Relative will move the detector's parent by (1, 0)", function(Gui)
	local A, D = Make(Gui, { DragStyle = Style.Scriptable, DragRelativity = Relativity.Relative })
	D:SetDragStyleFunction(function()
		return UDim2.fromOffset(1, 0), 0
	end)
	Drag(A, 60, 30)
	Eq(A.Position, UDim2.fromOffset(101, 100))
end)

Case("UIDragDetector.SetDragStyleFunction", "If the function returns nil, the object will not be moved", function(Gui)
	local A, D = Make(Gui, { DragStyle = Style.Scriptable })
	D:SetDragStyleFunction(function()
		return nil
	end)
	Drag(A, 60, 30)
	Eq(A.Position, UDim2.fromOffset(100, 100))
end)

Case("UIDragDetector.AddConstraintFunction", "Multiple constraint functions can be registered and they will be called in the order of their priority value passed in upon registration, from least to greatest", function(Gui)
	local A, D = Make(Gui, { DragRelativity = Relativity.Relative })
	local Called = {}
	local Second = D:AddConstraintFunction(5, function(Place, Turn)
		table.insert(Called, "second")
		return Place + UDim2.fromOffset(1, 0), Turn
	end)
	D:AddConstraintFunction(1, function(Place, Turn)
		table.insert(Called, "first")
		return UDim2.fromOffset(Place.X.Offset, 0), Turn
	end)
	Drag(A, 60, 30)
	Eq(Called[1], "first")
	Eq(Called[2], "second")
	Eq(A.Position, UDim2.fromOffset(161, 100))
	Second:Disconnect()
	Drag(A, 10, 30)
	Eq(A.Position, UDim2.fromOffset(171, 100), "To remove an added constraint function, call Disconnect()")
end)

Case("ui/ui-drag-detectors", "Note that this is applied before any existing translation/rotation limits", function(Gui)
	local A, D = Make(Gui, { DragRelativity = Relativity.Relative, MinDragTranslation = UDim2.fromOffset(-20, -20), MaxDragTranslation = UDim2.fromOffset(20, 20) })
	D:AddConstraintFunction(1, function(_, Turn)
		return UDim2.fromOffset(300, 0), Turn
	end)
	Drag(A, 10, 10)
	Eq(A.Position, UDim2.fromOffset(120, 100))
end)

Case("UIDragDetector.SelectionModeDragSpeed", "This value must be positive and any value below 0 will be clamped to 0", function()
	local D = Instance.new(Detector)
	D.SelectionModeRotateSpeed = -5
	Eq(D.SelectionModeRotateSpeed, 0)
	D.SelectionModeDragSpeed = UDim2.new(-1, -5, 0.5, -3)
	Eq(D.SelectionModeDragSpeed, UDim2.new(0, 0, 0.5, 0))
end)

Case("UIDragDetector.GetReferencePosition", "When no ReferenceUIInstance is set, this function returns the UDim2 position of the dragged object's immediate parent GuiObject. When a ReferenceUIInstance is set, this function returns the UDim2 position of that reference instance", function(Gui)
	local _, D, Box = Make(Gui)
	Box.Rotation = 20
	local Other = New("Frame", { Position = UDim2.fromOffset(33, 44), Rotation = 10, Size = UDim2.fromOffset(10, 10) }, Gui)
	Frames()
	Eq(D:GetReferencePosition(), UDim2.fromOffset(50, 50))
	Near(D:GetReferenceRotation(), 20)
	D.ReferenceUIInstance = Other
	Eq(D:GetReferencePosition(), UDim2.fromOffset(33, 44), "reference")
	Near(D:GetReferenceRotation(), 10, "reference")
end)

Case("UIDragDetector.DragUDim2", "This property can be changed while there is no active drag to move the dragged object", function(Gui)
	local A, D = Make(Gui)
	D.DragUDim2 = UDim2.fromOffset(25, 10)
	Frames()
	Eq(A.Position, UDim2.fromOffset(125, 110))
end)

Case("UIDragDetector.DragRotation", "This property can be changed while there is no active drag to rotate the dragged object", function(Gui)
	local A, D = Make(Gui)
	D.DragRotation = 30
	Frames()
	Near(A.Rotation, 30)
end)

-- A 20 x 20 reference object centred at X, Y of the ScreenGui, turned by Rotation
local function Reference(Gui, X, Y, Rotation)
	return New("Frame", { Position = UDim2.fromOffset(X - 10, Y - 10), Size = UDim2.fromOffset(20, 20), Rotation = Rotation or 0 }, Gui)
end

Case("UIDragDetector.DragAxis", "unless UIDragDetector.ReferenceUIInstance is defined, in which case the axis is defined in that instance's local space", function(Gui)
	local A = Make(Gui, { DragStyle = Style.TranslateLine, ReferenceUIInstance = Reference(Gui, 300, 400, 90) })
	Drag(A, 60, 30)
	Near(A.Position.X.Offset, 100, "x", 0.5)
	Near(A.Position.Y.Offset, 130, "y: the reference's X axis points down", 0.5)
end)

Case("UIDragDetectorDragStyle.Rotate", "If UIDragDetector.ReferenceUIInstance is set, rotation happens about that instance's absolute center position", function(Gui)
	-- (the handle's centre is at 170, 170, 50 px right of the reference's)
	local A = Make(Gui, { DragStyle = Style.Rotate, ReferenceUIInstance = Reference(Gui, 120, 170) })
	Drag(A, -50, 50)
	Near(A.Rotation, 90, "rotation", 0.5)
	Near(A.AbsolutePosition + A.AbsoluteSize / 2, Vector2.new(120, 220), "centre", 1.5)
end)

Case("UIDragDetector.DragSpace", "Returning a UDim2.fromOffset(1, 0) with LayerCollector will move the detector's parent GuiObject to the right by 1 pixel in the space of the LayerCollector; with Parent, in the local space affected by its parent's rotation", function(Gui)
	for Name, Want in { LayerCollector = Vector2.new(30, 0), Parent = Vector2.new(0, 30) } do
		local A, D, Box = Make(Gui, { DragStyle = Style.Scriptable, DragRelativity = Relativity.Relative, DragSpace = (Enum :: any).UIDragDetectorDragSpace[Name] })
		Box.Rotation = 90
		Frames()
		D:SetDragStyleFunction(function()
			return UDim2.fromOffset(30, 0), 0
		end)
		local Before = A.AbsolutePosition
		Drag(A, 5, 5)
		Near(A.AbsolutePosition - Before, Want, Name, 1)
		Box:Destroy()
	end
end)

Case("UIDragDetector.AddConstraintFunction", "It can optionally return an UIDragDetectorDragRelativity and UIDragDetectorDragSpace as the third and fourth return values as output overrides", function(Gui)
	local A, D = Make(Gui)
	D:AddConstraintFunction(1, function()
		return UDim2.fromOffset(12, 0), 0, Relativity.Relative
	end)
	Drag(A, 60, 30)
	Eq(A.Position, UDim2.fromOffset(112, 100))
end)

Case("UIDragDetector.BoundingUI", "the initial input position at drag start and its relative position during drag will be used for bounding detection until the entirety of the dragged object is within the bounds, after which the object will be constrained inside the bounds", function(Gui)
	local A, D, Box = Make(Gui, {}, { Position = UDim2.fromOffset(-15, 100) })
	D.BoundingUI = Box
	local X, Y = Centre(A)
	Move(X, Y)
	Down(X, Y)
	Move(X - 60, Y)
	Near(A.AbsolutePosition.X - Box.AbsolutePosition.X, -20, "by the grab point", 1)
	Move(X + 100, Y)
	Move(X - 60, Y)
	Near(A.AbsolutePosition.X - Box.AbsolutePosition.X, 0, "as a whole", 1)
	Up(X, Y)
end)

-- UIDragSpeedAxisMapping as a script reads and writes it (sim recording rui-gui-2/video-values/20261219T173650, two sessions alike). The speeds it picks act only on a gamepad's
-- selection-mode drag, which r-interface has none of and no allowed recorder drives: those stay out of the count.
Case("UIDragDetector.UIDragSpeedAxisMapping", "Enum.UIDragSpeedAxisMapping value that determines the X/Y dimension dragging speeds", function()
	local D = Instance.new("UIDragDetector") :: any
	local Mapping = (Enum :: any).UIDragSpeedAxisMapping
	Eq(D.UIDragSpeedAxisMapping, Mapping.XY, "default")
	local Changed = 0
	D:GetPropertyChangedSignal("UIDragSpeedAxisMapping"):Connect(function()
		Changed += 1
	end)
	-- (written, read back, Changed fired: an item, again the same item, its number and its name)
	for _, Each in { { Mapping.XX, Mapping.XX, 1 }, { Mapping.YY, Mapping.YY, 1 }, { Mapping.XY, Mapping.XY, 1 }, { Mapping.XY, Mapping.XY, 0 }, { 1, Mapping.XX, 1 }, { 2, Mapping.YY, 1 }, { "YY", Mapping.YY, 0 } } do
		local Before = Changed
		D.UIDragSpeedAxisMapping = Each[1]
		Frames(2)
		Eq(D.UIDragSpeedAxisMapping, Each[2], "written " .. tostring(Each[1]))
		Eq(Changed - Before, Each[3], "Changed for " .. tostring(Each[1]))
	end
	local Ok, Err = pcall(function()
		D.UIDragSpeedAxisMapping = "Q"
	end)
	Is(not Ok, "a name it doesn't have fails")
	Eq(tostring(Err), 'Unable to assign property UIDragSpeedAxisMapping. Invalid value "Q" for enum UIDragSpeedAxisMapping', "its error")
	Ok, Err = pcall(function()
		D.UIDragSpeedAxisMapping = Enum.KeyCode.A
	end)
	Is(not Ok, "another enum's item fails")
	Eq(tostring(Err), "Unable to assign property UIDragSpeedAxisMapping. EnumItem of type UIDragSpeedAxisMapping expected, got an EnumItem of type KeyCode", "its error")
	Eq(D.UIDragSpeedAxisMapping, Mapping.YY, "the refused writes changed nothing")
end, { covers = { "Enum.UIDragSpeedAxisMapping.XY", "Enum.UIDragSpeedAxisMapping.XX", "Enum.UIDragSpeedAxisMapping.YY" } })
