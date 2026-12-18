-- The mouse's cursor and the picture over a selected object, as Roblox's API reference states them
-- (create.roblox.com/docs/reference/engine/classes/UserInputService, /Mouse, /ClickDetector, /DragDetector, /UIDragDetector,
-- /GuiObject, /PlayerGui): a case per documented rule, the reference's sentence as its quote. `Shown()` is the cursor the app draws
-- (`Pointer()`, docs_tests.rs drawing_hooks)
-- and `Highlight(ScreenGui)` the node its scene draws over the selected object (docs_tests.rs screen_hooks).
local ICON, OTHER = "rbxassetid://9200000011", "rbxassetid://9200000012"
local Mouse = Players.LocalPlayer:GetMouse() :: any
local Service = UserInputService :: any
local function Shown()
	local Kind, Icon = Pointer()
	return { Visible = Kind ~= nil, Kind = Kind, Icon = Icon }
end

-- Runs `Body` with the mouse's icon put back after
local function WithIcon(Body)
	return function(Gui)
		local Ok, Message = pcall(Body, Gui)
		Service.MouseIcon, Mouse.Icon, Service.MouseIconEnabled = "", "", true
		if not Ok then
			error(Message, 0)
		end
	end
end
local function ContentOf(Uri)
	return (Content :: any).fromUri(Uri)
end

for _, Row in {
	{ "UserInputService.MouseIcon", "This property determines the content ID of the image for the user's mouse icon. If blank, a default arrow pointer is used", Service, "MouseIcon" },
	{ "Mouse.Icon", "Icon is a property that determines the image used as the pointer. If blank, a default arrow is used", Mouse, "Icon" },
} do
	local Page, Quote, Object, Name = Row[1], Row[2], Row[3], Row[4]
	for _, Kind in { "", "Content" } do
		Case(Page .. Kind, Quote, WithIcon(function()
			Move(700, 500)
			local Blank = Shown()
			Object[Name .. Kind] = if Kind == "" then ICON else ContentOf(ICON)
			local Set = Shown()
			Object[Name .. Kind] = if Kind == "" then "" else (Content :: any).none
			local Again = Shown()
			Eq(Blank.Visible, true, "the cursor shows")
			Eq(Blank.Icon, nil, "the image with the property blank")
			Eq(Blank.Kind, "Default", "the cursor with the property blank")
			Eq(Set.Icon, ICON, "the image once it is set")
			Eq(Again.Icon, nil, "the image once it is blank again")
		end), { line = debug.info(1, "l") })
	end
end
-- (what each write leaves in the other: Studio 0.751.630, a play test's client, the recording docs_input_play_3)
Case("Mouse.Icon", "For getting/setting the user mouse icon in experiences, you should use UserInputService.MouseIcon", WithIcon(function()
	Service.MouseIcon = ICON
	Eq(Mouse.Icon, "", "Mouse.Icon after a write of UserInputService.MouseIcon")
	Mouse.Icon = OTHER
	Eq(Service.MouseIcon, OTHER, "UserInputService.MouseIcon after a write of Mouse.Icon")
	Eq(Mouse.Icon, OTHER, "Mouse.Icon after its own write")
	Service.MouseIcon = ""
	Eq(Mouse.Icon, OTHER, "Mouse.Icon once UserInputService.MouseIcon is blank")
end), { covers = { "UserInputService.MouseIcon" } })
for _, Class in { "ImageButton", "TextButton", "TextBox" } do
	Case("UserInputService.MouseIcon", `While the cursor hovers over certain UI objects such as an ImageButton, TextButton, TextBox, or ProximityPrompt, this image will be overridden and temporarily ignored ({Class})`, WithIcon(function(Gui)
		New(Class, { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(100, 50), Text = if Class == "ImageButton" then nil else "" }, Gui)
		Service.MouseIcon = ICON
		Frames()
		Move(400, 400)
		local Away = Shown().Icon
		Move(150, 125)
		local Over = Shown().Icon
		Move(400, 400)
		local After = Shown().Icon
		Eq(Away, ICON, "the image away from it")
		Eq(Over, nil, "the image over it")
		Eq(After, ICON, "the image away from it again")
	end), { line = debug.info(1, "l") })
end
-- (it ends with the mouse over its button, which goes with the case: the cursor of the cases after it is over no button)
Case("Mouse.Icon", "While the cursor hovers over a GuiButton, this property is temporarily ignored", WithIcon(function(Gui)
	New("TextButton", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(100, 50), Text = "" }, Gui)
	Mouse.Icon = ICON
	Frames()
	Move(400, 400)
	local Away = Shown().Icon
	Move(150, 125)
	local Over = Shown().Icon
	Eq(Away, ICON, "the image away from it")
	Eq(Over, nil, "the image over it")
end))
Case("UserInputService.MouseIconEnabled", "This property determines whether the mouse icon is visible", WithIcon(function()
	Move(400, 400)
	local Before = Shown().Visible
	Service.MouseIconEnabled = false
	local Off = Shown().Visible
	Service.MouseIconEnabled = true
	local On = Shown().Visible
	Eq(Before, true, "at first")
	Eq(Off, false, "with MouseIconEnabled false")
	Eq(On, true, "with MouseIconEnabled true")
end))

-- Detectors: a part before the camera with a detector in it, the mouse over it and away from it
local function WithDetector(Class, Body)
	return WithIcon(function()
		local Camera = workspace.CurrentCamera
		local Before = { Type = Camera.CameraType, CFrame = Camera.CFrame }
		Camera.CameraType = Enum.CameraType.Scriptable
		Camera.CFrame = CFrame.new(0, 900, 0)
		local Part = New("Part", { Anchored = true, Size = Vector3.new(4, 4, 1), Position = Vector3.new(0, 900, -15) }, workspace)
		local Detector = New(Class, { MaxActivationDistance = 1e6 }, Part) :: any
		local Character = Players.LocalPlayer.Character
		local Rig = New("Model", { Name = "Rig" }, workspace)
		Rig.PrimaryPart = New("Part", { Name = "HumanoidRootPart", Anchored = true, Position = Vector3.new(0, 900, 5) }, Rig)
		Players.LocalPlayer.Character = Rig
		Frames(2)
		local Ok, Message = pcall(Body, Detector)
		Up(1, 1)
		Players.LocalPlayer.Character = Character
		Rig:Destroy()
		Part:Destroy()
		Camera.CFrame, Camera.CameraType = Before.CFrame, Before.Type
		Frames()
		if not Ok then
			error(Message, 0)
		end
	end)
end
for _, Class in { "ClickDetector", "DragDetector" } do
	for _, Kind in { "", "Content" } do
		Case(`ClickDetector.CursorIcon{Kind}`, `Sets the cursor icon to display when the mouse is hovered over the parent of this ClickDetector or DragDetector. If this property is left blank, the detector will use the default icon ({Class})`, WithDetector(Class, function(Detector)
			Service.MouseIcon = OTHER
			Move(400, 300)
			local Blank = Shown()
			Detector[`CursorIcon{Kind}`] = if Kind == "" then ICON else ContentOf(ICON)
			local Over = Shown().Icon
			Move(20, 560)
			local Away = Shown().Icon
			Eq(Blank.Icon, nil, "the image over it with CursorIcon blank")
			Is(Blank.Kind ~= "Default", "the detector's own cursor shows with CursorIcon blank")
			Eq(Over, ICON, "the image over it")
			Eq(Away, OTHER, "the image away from it")
		end), { line = debug.info(1, "l") })
	end
end
for _, Kind in { "", "Content" } do
	Case(`DragDetector.ActivatedCursorIcon{Kind}`, "Sets the cursor icon to display when the mouse is activated over the parent of this DragDetector. If this property is left blank, the detector will use the default icon", WithDetector("DragDetector", function(Detector)
		Detector.CursorIcon = OTHER
		Move(400, 300)
		Down(400, 300)
		local Blank = Shown().Icon
		Detector[`ActivatedCursorIcon{Kind}`] = if Kind == "" then ICON else ContentOf(ICON)
		local Held = Shown().Icon
		Up(400, 300)
		local After = Shown().Icon
		Eq(Blank, nil, "the image while it is held, with ActivatedCursorIcon blank")
		Eq(Held, ICON, "the image while it is held")
		Eq(After, OTHER, "the image once it is let go")
	end), { line = debug.info(1, "l"), covers = { `ClickDetector.CursorIcon{Kind}` } })
end
-- (a UIDragDetector's two icons: gui_drag_api.luau)

-- The picture over the selected object
local function Adornment(Transparency)
	return New("Frame", { Size = UDim2.fromScale(1, 1), BackgroundColor3 = Color3.fromRGB(255, 200, 0), BackgroundTransparency = Transparency or 0 })
end
local function WithSelected(Body)
	return function(Gui)
		local A = New("TextButton", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(100, 50), Text = "" }, Gui)
		local B = New("TextButton", { Position = UDim2.fromOffset(300, 100), Size = UDim2.fromOffset(100, 50), Text = "" }, Gui)
		GuiService.SelectedObject = A
		Frames()
		local Ok, Message = pcall(Body, Gui, A, B);
		(PlayerGui :: any).SelectionImageObject = nil
		if not Ok then
			error(Message, 0)
		end
	end
end
Case("GuiObject.SelectionImageObject", "This property overrides the default selection adornment used for gamepads ... the chosen SelectionImageObject overlays the selected GuiObject with the Size of the image", WithSelected(function(Gui, A)
	local Default = Highlight(Gui)
	local Custom = Adornment()
	Custom.Size = UDim2.new(1, 20, 0.5, 10)
	A.SelectionImageObject = Custom
	local Node = Highlight(Gui)
	Is(Default and Default.image ~= nil, "the default adornment is an image")
	Is(Node and Node.image == nil, "the default adornment is gone")
	Eq(Node.bg.transparency, 0, "the custom one's background")
	Near(Node.rect[3], 120, "the width of a Size of (1, 20) over a 100 px wide button")
	Near(Node.rect[4], 35, "the height of a Size of (0.5, 10) over a 50 px high button")
end), { covers = { "GuiService.SelectedObject" } })
Case("GuiObject.SelectionImageObject", "Changing the SelectionImageObject for a GuiObject element only affects that element. To affect all of a user's GUI elements, set the PlayerGui.SelectionImageObject property", WithSelected(function(Gui, A, B)
	A.SelectionImageObject = Adornment()
	GuiService.SelectedObject = B
	Frames()
	local Other = Highlight(Gui);
	(PlayerGui :: any).SelectionImageObject = Adornment(0.5)
	local All = Highlight(Gui)
	GuiService.SelectedObject = A
	Frames()
	local Own = Highlight(Gui)
	Is(Other and Other.image ~= nil, "another element keeps the default adornment")
	Is(All and All.image == nil, "with the PlayerGui's, every element's is replaced")
	Near(All.bg.transparency, 0.5, "the PlayerGui's background")
	Near(Own.bg.transparency, 0, "an element with its own keeps it")
end), { covers = { "PlayerGui.SelectionImageObject" } })
