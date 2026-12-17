-- UIDragDetector members and drag enum items that drag.luau doesn't cover, from their reference pages
local Detector = "UIDragDetector"
local Style, Relativity, Bounding = Enum.UIDragDetectorDragStyle, Enum.UIDragDetectorDragRelativity, Enum.UIDragDetectorBoundingBehavior
local Space = (Enum :: any).UIDragDetectorDragSpace

-- A 400 x 300 box at 50, 50 with a 40 x 40 handle at 100, 100 in it and the handle's detector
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

-- Presses the centre of A and moves the mouse by X, Y in two steps; lets go unless Hold
local function Drag(A, X, Y, Hold)
	local FromX, FromY = Centre(A)
	Move(FromX, FromY)
	Down(FromX, FromY)
	Move(FromX + X / 2, FromY + Y / 2)
	Move(FromX + X, FromY + Y)
	if not Hold then
		Up(FromX + X, FromY + Y)
	end
end

-- Presses the centre of A, moves the mouse once by X, Y and lets go
local function Step(A, X, Y)
	local FromX, FromY = Centre(A)
	Move(FromX, FromY)
	Down(FromX, FromY)
	Move(FromX + X, FromY + Y)
	Up(FromX + X, FromY + Y)
end

-- A 20 x 20 reference object centred at X, Y of the ScreenGui, turned by Rotation
local function Reference(Gui, X, Y, Rotation)
	return New("Frame", { Position = UDim2.fromOffset(X - 10, Y - 10), Size = UDim2.fromOffset(20, 20), Rotation = Rotation or 0 }, Gui)
end

-- DragStyle

Case("Enum.UIDragDetectorDragStyle.TranslatePlane", "2D motion in the plane of the LayerCollector", function(Gui)
	local A, D = Make(Gui)
	Eq(D.DragStyle, Style.TranslatePlane, "the default DragStyle")
	Drag(A, 60, 30)
	Eq(A.Position, UDim2.fromOffset(160, 130), "both axes")
	D.DragStyle = Style.TranslatePlane
	Drag(A, -80, 20)
	Eq(A.Position, UDim2.fromOffset(80, 150), "set explicitly")
end, { covers = { "UIDragDetector.DragStyle" } })

Case("Enum.UIDragDetectorDragStyle.Scriptable", "Calculates desired motion via a custom function provided through SetDragStyleFunction()", function(Gui)
	local A, D = Make(Gui, { DragStyle = Style.Scriptable })
	local Seen = {}
	D:SetDragStyleFunction(function(Place)
		table.insert(Seen, Place)
		return UDim2.fromOffset(Place.X - 60, 20), 0
	end)
	local X = Centre(A)
	Drag(A, 40, 30)
	Is(#Seen >= 1, "the function is called")
	Is(typeof(Seen[#Seen]) == "Vector2", "with the screen space input position")
	Eq(A.Position, UDim2.fromOffset(X + 40 - 60, 20), "moved to what the function returns")
end, { covers = { "UIDragDetector.DragStyle", "UIDragDetector:SetDragStyleFunction" } })

Case("UIDragDetector:SetDragStyleFunction", "Passes a function to be used if and only if DragStyle is set to Scriptable", function(Gui)
	local A, D = Make(Gui)
	local Called = 0
	D:SetDragStyleFunction(function()
		Called += 1
		return UDim2.fromOffset(7, 9), 0
	end)
	Drag(A, 60, 30)
	Eq(Called, 0, "not called under TranslatePlane")
	Eq(A.Position, UDim2.fromOffset(160, 130), "TranslatePlane motion")
	D.DragStyle = Style.Scriptable
	Drag(A, 10, 10)
	Is(Called >= 1, "called under Scriptable")
	Eq(A.Position, UDim2.fromOffset(7, 9), "Scriptable motion")
end, { covers = { "Enum.UIDragDetectorDragStyle.Scriptable" } })

-- BoundingBehavior

Case("Enum.UIDragDetectorBoundingBehavior.EntireObject", "Bounds the entire dragged UI object within the BoundingUI", function(Gui)
	local A, D, Box = Make(Gui, { BoundingBehavior = Bounding.EntireObject })
	D.BoundingUI = Box
	Drag(A, 600, 400)
	Near(A.AbsolutePosition - Box.AbsolutePosition, Vector2.new(360, 260), "bottom right", 0.5)
	Drag(A, -700, -500)
	Near(A.AbsolutePosition - Box.AbsolutePosition, Vector2.zero, "top left", 0.5)
end, { covers = { "UIDragDetector.BoundingBehavior" } })

Case("Enum.UIDragDetectorBoundingBehavior.Automatic", "Mimics EntireObject behavior for a UI object that's entirely contained by the BoundingUI, or else HitPoint for a UI object that's partially outside the BoundingUI", function(Gui)
	local A, D, Box = Make(Gui, { BoundingBehavior = Bounding.Automatic })
	D.BoundingUI = Box
	Drag(A, 600, 0)
	Near(A.AbsolutePosition.X - Box.AbsolutePosition.X, 360, "contained: the whole object stops at the edge", 0.5)
	A.Position = UDim2.fromOffset(-15, 100)
	Frames()
	-- (the grab point, the handle's centre, is 5 px inside the box's left edge)
	Drag(A, -60, 0)
	Near(A.AbsolutePosition.X - Box.AbsolutePosition.X, -20, "partly outside: the grab point stops at the edge", 1)
end, { covers = { "UIDragDetector.BoundingBehavior" } })

-- DragSpace

-- A Scriptable, Relative detector whose box is turned 90 degrees; its function returns 30, 0. Returns the handle's move on screen.
local function Turned(Gui, Name)
	local A, D, Box = Make(Gui, { DragStyle = Style.Scriptable, DragRelativity = Relativity.Relative, DragSpace = Space[Name] })
	Box.Rotation = 90
	Frames()
	D:SetDragStyleFunction(function()
		return UDim2.fromOffset(30, 0), 0
	end)
	local Before = A.AbsolutePosition
	Step(A, 5, 5)
	return A.AbsolutePosition - Before
end

Case("Enum.UIDragDetectorDragSpace.Parent", "Designates the input and return values' space as the local space of the detector's parent GuiObject (to the right by 1 pixel in the local space affected by its parent's rotation)", function(Gui)
	Near(Turned(Gui, "Parent"), Vector2.new(0, 30), "the turned box's X axis points down", 1)
end, { covers = { "UIDragDetector.DragSpace" } })

Case("Enum.UIDragDetectorDragSpace.LayerCollector", "Designates the input and return values' space as that of the LayerCollector", function(Gui)
	Near(Turned(Gui, "LayerCollector"), Vector2.new(30, 0), "screen right", 1)
end, { covers = { "UIDragDetector.DragSpace" } })

Case("Enum.UIDragDetectorDragSpace.Reference", "Designates the input and return values' space as that of the ReferenceUIInstance", function(Gui)
	local A, D = Make(Gui, { DragStyle = Style.Scriptable, DragRelativity = Relativity.Relative, DragSpace = Space.Reference })
	D.ReferenceUIInstance = Reference(Gui, 600, 500, 90)
	D:SetDragStyleFunction(function()
		return UDim2.fromOffset(30, 0), 0
	end)
	local Before = A.AbsolutePosition
	Step(A, 5, 5)
	Near(A.AbsolutePosition - Before, Vector2.new(0, 30), "the reference's X axis points down", 1)
end, { covers = { "UIDragDetector.DragSpace", "UIDragDetector.ReferenceUIInstance" } })

-- DragRelativity

Case("Enum.UIDragDetectorDragRelativity.Absolute", "Designates the input and return values as the absolute target position/rotation in the space defined by DragSpace", function(Gui)
	local A, D = Make(Gui, { DragRelativity = Relativity.Absolute, DragSpace = Space.Parent })
	local Got
	D:AddConstraintFunction(1, function(Place, Turn)
		Got = Place
		return Place, Turn
	end)
	Step(A, 60, 30)
	Eq(Got, UDim2.fromOffset(160, 130), "the input is the target position in the parent's space")
	Eq(A.Position, UDim2.fromOffset(160, 130))
	D.DragStyle = Style.Scriptable
	D:SetDragStyleFunction(function()
		return UDim2.fromOffset(7, 9), 0
	end)
	Step(A, 10, 10)
	Eq(A.Position, UDim2.fromOffset(7, 9), "moved to the returned position")
end, { covers = { "UIDragDetector.DragRelativity", "UIDragDetector:AddConstraintFunction" } })

Case("Enum.UIDragDetectorDragRelativity.Relative", "Designates the input and return values as the change from the current position/rotation in the space defined by DragSpace", function(Gui)
	local A, D = Make(Gui, { DragRelativity = Relativity.Relative, DragSpace = Space.Parent })
	local Got
	local Connection = D:AddConstraintFunction(1, function(Place, Turn)
		Got = Place
		return Place, Turn
	end)
	Step(A, 60, 30)
	Eq(Got, UDim2.fromOffset(60, 30), "the input is the change")
	Eq(A.Position, UDim2.fromOffset(160, 130))
	Connection:Disconnect()
	D:AddConstraintFunction(1, function(_, Turn)
		return UDim2.fromOffset(5, 0), Turn
	end)
	Step(A, 60, 30)
	Eq(A.Position, UDim2.fromOffset(165, 130), "moved by the returned change")
end, { covers = { "UIDragDetector.DragRelativity", "UIDragDetector:AddConstraintFunction" } })

-- Other members

Case("UIDragDetector:GetReferenceRotation", "When no ReferenceUIInstance is set, returns the rotation of the dragged object's immediate parent GuiObject (if one exists), or else the rotation of the dragged object. When a ReferenceUIInstance is set, returns the rotation of that reference instance", function(Gui)
	local _, D, Box = Make(Gui)
	Box.Rotation = 20
	Frames()
	Near(D:GetReferenceRotation(), 20, "the parent's")
	D.ReferenceUIInstance = Reference(Gui, 600, 500, 10)
	Near(D:GetReferenceRotation(), 10, "the reference's")
	local Lone = New("Frame", { Position = UDim2.fromOffset(30, 40), Size = UDim2.fromOffset(40, 40), Rotation = 25 }, Gui)
	local E = New(Detector, {}, Lone)
	Frames()
	Near(E:GetReferenceRotation(), 25, "no parent GuiObject: the dragged object's")
end)

Case("UIDragDetector:GetReferencePosition", "When no ReferenceUIInstance is set, returns the UDim2 position of the dragged object's immediate parent GuiObject (if one exists), or else the UDim2 position of the dragged object", function(Gui)
	local Lone = New("Frame", { Position = UDim2.new(0.1, 30, 0.2, 40), Size = UDim2.fromOffset(40, 40) }, Gui)
	local E = New(Detector, {}, Lone)
	Frames()
	Eq(E:GetReferencePosition(), UDim2.new(0.1, 30, 0.2, 40))
end)

Case("UIDragDetector.SelectionModeRotateSpeed", "This value must be positive and any value below 0 will be clamped to 0", function()
	local D = Instance.new(Detector)
	D.SelectionModeRotateSpeed = 45
	Eq(D.SelectionModeRotateSpeed, 45, "positive")
	D.SelectionModeRotateSpeed = -5
	Eq(D.SelectionModeRotateSpeed, 0, "below 0")
end)

-- Cursor icons (Pointer(): the cursor r-interface draws over a recording; no API reads a client's)

for _, Of in { { "CursorIcon", "ActivatedCursorIcon" }, { "CursorIconContent", "ActivatedCursorIconContent" } } do
	local Hovered, Activated = Of[1], Of[2]
	local function Image(Name, Id)
		return if string.find(Name, "Content$") then Content.fromUri(Id) else Id
	end

	Case(Detector .. "." .. Hovered, "Sets the cursor icon to display when the mouse is hovered over the parent of this UIDragDetector", function(Gui)
		local A, D = Make(Gui, { [Hovered] = Image(Hovered, "rbxassetid://101") })
		local X, Y = Centre(A)
		Move(X, Y)
		Eq(select(2, Pointer()), "rbxassetid://101", "over the parent")
		Move(X + 200, Y + 150)
		Eq(select(2, Pointer()), nil, "off it")
		D.Enabled = false
		Move(X, Y)
		Eq(select(2, Pointer()), nil, "over it with the detector disabled")
	end)

	Case(Detector .. "." .. Hovered, "If this property is left blank, the detector will use the default icon", function(Gui)
		local A = Make(Gui)
		Move(Centre(A))
		local Kind, Icon = Pointer()
		Eq(Kind, "DragHover", "the detector's default icon")
		Eq(Icon, nil, "no image of a script's")
	end)

	Case(Detector .. "." .. Activated, "Sets the cursor icon to display when the mouse is activated over the parent of this UIDragDetector", function(Gui)
		local A = Make(Gui, { [Hovered] = Image(Hovered, "rbxassetid://101"), [Activated] = Image(Activated, "rbxassetid://102") })
		local X, Y = Centre(A)
		Move(X, Y)
		Eq(select(2, Pointer()), "rbxassetid://101", "hovered, not activated")
		Down(X, Y)
		Eq(select(2, Pointer()), "rbxassetid://102", "pressed")
		Move(X + 30, Y + 20)
		Eq(select(2, Pointer()), "rbxassetid://102", "dragged")
		Up(X + 30, Y + 20)
		Eq(select(2, Pointer()), "rbxassetid://101", "let go, still over it")
	end)

	Case(Detector .. "." .. Activated, "If this property is left blank, the detector will use the default icon", function(Gui)
		local A = Make(Gui, { [Hovered] = Image(Hovered, "rbxassetid://101") })
		local X, Y = Centre(A)
		Move(X, Y)
		Down(X, Y)
		local Kind, Icon = Pointer()
		Up(X, Y)
		Eq(Kind, "DragActive", "the detector's default activated icon")
		Eq(Icon, nil, "not the CursorIcon")
	end)
end
