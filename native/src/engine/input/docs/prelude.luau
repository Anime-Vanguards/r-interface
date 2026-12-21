-- (the input hook, as Send: tests.rs `Dispatch`)
local Send = Dispatch
local Players = game:GetService("Players")
local GuiService = game:GetService("GuiService")
local UserInputService = game:GetService("UserInputService")
local TextService = game:GetService("TextService")
local PlayerGui = Players.LocalPlayer:WaitForChild("PlayerGui")

local function New(Class, Props, Parent)
	local Object = Instance.new(Class)
	for Name, Value in Props or {} do
		Object[Name] = Value
	end
	Object.Parent = Parent
	return Object
end

local function Show(Value)
	return if type(Value) == "string" then string.format("%q", Value) else tostring(Value)
end

local function Eq(Got, Want, What)
	if Got ~= Want then
		error(string.format("%s: got %s, want %s", What or "value", Show(Got), Show(Want)), 2)
	end
end

local function Near(Got, Want, What, Slack)
	local Apart = if typeof(Got) == "Vector2" then (Got - Want).Magnitude else math.abs(Got - Want)
	if not (Apart <= (Slack or 0.01)) then
		error(string.format("%s: got %s, want %s", What or "value", Show(Got), Show(Want)), 2)
	end
end

local function Is(Value, What)
	if not Value then
		error((What or "condition") .. " does not hold", 2)
	end
end

-- The player's choice in the settings menu changes UserGameSettings while the controls are running.
-- The developer's modes come from StarterPlayer when the player joins.
local function ChooseMode(Value)
	SetUserMode(UserSettings():GetService("UserGameSettings"), Value)
end

local function WithModes(Set)
	local Settings = UserSettings():GetService("UserGameSettings") :: any
	local Starter = game:GetService("StarterPlayer") :: any
	local Names = { DevComputerCameraMode = "DevComputerCameraMovementMode", DevTouchCameraMode = "DevTouchCameraMovementMode" }
	local function Apply(Target, Property, Value)
		if Target == Settings then
			ChooseMode(Value)
		else
			Starter[Property] = Value
		end
	end
	local Was = {}
	for Name, Value in Set do
		local Own = string.match(Name, "^Settings%.(.+)$")
		local Target, Property = if Own then Settings else Starter, Own or Names[Name] or Name
		table.insert(Was, { Target, Property, Target[Property] })
		Apply(Target, Property, Value)
	end
	Join()
	return function()
		for _, Row in Was do
			Apply(Row[1], Row[2], Row[3])
		end
		Join()
	end
end

local function Frames(Count)
	for _ = 1, Count or 1 do
		StepDisplay(1 / 60)
	end
	Flush()
	UpdateAll()
end

-- An object's place in its container: position and size in logical px
local function At(Object, X, Y, Width, Height, What)
	local Parent = Object.Parent
	local Origin = if Parent:IsA("GuiObject") then Parent.AbsolutePosition else Vector2.zero
	local Place, Size = Object.AbsolutePosition - Origin, Object.AbsoluteSize
	if (Place - Vector2.new(X, Y)).Magnitude > 0.01 or (Width and (Size - Vector2.new(Width, Height)).Magnitude > 0.01) then
		error(
			string.format("%s: at %s size %s, want %g, %g size %s, %s", What or Object.Name, tostring(Place), tostring(Size), X, Y, tostring(Width), tostring(Height)),
			2
		)
	end
end

-- The centre of an object in window px
local function Centre(Object)
	local Place = Object.AbsolutePosition + Object.AbsoluteSize / 2 + (GuiService:GetGuiInset())
	return Place.X, Place.Y
end

local function Move(X, Y)
	Send({ type = "move", x = X, y = Y })
	Frames()
end

local function Down(X, Y, Button)
	Send({ type = "down", x = X, y = Y, button = Button or 1 })
	Frames()
end

local function Up(X, Y, Button)
	Send({ type = "up", x = X, y = Y, button = Button or 1 })
	Frames()
end

local function Click(X, Y, Button)
	Move(X, Y)
	Down(X, Y, Button)
	Up(X, Y, Button)
end

local function Press(Key, Props)
	for _, On in { true, false } do
		local Event = { type = "key", key = Key, down = On }
		for Name, Value in Props or {} do
			Event[Name] = Value
		end
		Send(Event)
		Frames()
	end
end

local function Type(Text)
	Send({ type = "text", text = Text })
	Frames()
end

local function Log(Event, List, Name)
	Event:Connect(function(...)
		table.insert(List, if Name then Name else table.pack(...))
	end)
	return List
end

-- What the screen shows: draws `Gui` over `Background` (black unless given) and returns a function that gives the colour
-- `X`, `Y` px from an object's top-left corner, as { red, green, blue } from 0 to 255. `Rendered` (the URI of an image file)
-- stands for the picture r-object renders of a ViewportFrame's world
local function Draw(Gui, Background, Rendered)
	local Under = Background or Color3.new()
	local Bytes, Width, Height = DrawScreen(Gui, Under.R, Under.G, Under.B, Rendered)
	local Inset = (GuiService:GetGuiInset())
	-- (an object's corner is read once a picture: where it was when it was drawn)
	local Corners = {}
	return function(Object, X, Y)
		local Corner = Corners[Object]
		if not Corner then
			Corner = Object.AbsolutePosition + Inset
			Corners[Object] = Corner
		end
		local Place = Corner + Vector2.new(X, Y)
		local Column, Row = math.floor(Place.X), math.floor(Place.Y)
		if Column < 0 or Row < 0 or Column >= Width or Row >= Height then
			error(string.format("no pixel at %s", tostring(Place)), 2)
		end
		local Start = (Row * Width + Column) * 4
		return { buffer.readu8(Bytes, Start), buffer.readu8(Bytes, Start + 1), buffer.readu8(Bytes, Start + 2) }
	end
end

local function Channels(Colour)
	return if typeof(Colour) == "Color3" then { Colour.R * 255, Colour.G * 255, Colour.B * 255 } else Colour
end

-- The furthest apart a channel of two colours is, out of 255 ({ red, green, blue } or a Color3 each)
local function Apart(A, B)
	local One, Two = Channels(A), Channels(B)
	return math.max(math.abs(One[1] - Two[1]), math.abs(One[2] - Two[2]), math.abs(One[3] - Two[3]))
end

-- A drawn colour is `Want` to within `Slack` a channel (2 of 255 unless given: the rounding of a blend)
local function Drawn(Got, Want, What, Slack)
	if Apart(Got, Want) > (Slack or 2) then
		local Wanted = Channels(Want)
		error(string.format("%s: drawn %d, %d, %d, want %.0f, %.0f, %.0f", What or "colour", Got[1], Got[2], Got[3], Wanted[1], Wanted[2], Wanted[3]), 2)
	end
end

-- A case: the documented member it checks (`Page`), the docs' sentence (`Quote`) and its body. `Options` is "font" (it
-- needs a font) or a table: { font = true (or "studio": Studio's own fonts, not any font), draw = true (it looks at drawn pixels), known = "<why r-interface differs>",
-- covers = { "<other member>", ... }, install = true (it uses something of a Studio install's, on a machine that has one) }.
-- A known case counts as a miss on the parity page and fails the test once it passes; `covers` names the other
-- documented members it checks, for the page's API coverage. Each case's result goes to docs_tests.rs through `Record`;
-- a font case with no font is recorded as not run, as is a drawn one on a machine that can't draw.
-- A file whose cases each run in an engine of their own (docs_tests.rs `docs_each`) is run once a case: `Only` is the one this run is
-- for, counted from 1, and `Total` takes how many the file has. `Install(found)` says whether the machine has the Studio install the
-- file's `install` cases use.
local Ordinal, Installed = 0, true
local function Install(Found)
	Installed = Found
end
local function Case(Page, Quote, Body, Options)
	Ordinal += 1
	if Only and Ordinal ~= Only then
		return
	end
	local Opts = if type(Options) == "table" then Options else { font = Options == "font" }
	-- (a helper that makes cases passes its caller's line as `line`)
	local Line = Opts.line or debug.info(2, "l")
	local Covers = if Opts.covers then table.concat(Opts.covers, ",") else nil
	-- (a Studio recording through documented APIs that answers otherwise than the sentence wins: `studio` says what it shows and which
	-- one it is, and the case expects that. notes/docs-vs-studio.md lists them all.)
	if Opts.studio then
		Quote ..= ` [Studio answers otherwise: {Opts.studio}]`
	end
	if Opts.font and not HasFont then
		Record(Page, Quote, Line, false, "not run: no font on this runner", Opts.known, true, Covers)
		return
	end
	if Opts.font == "studio" and not HasStudioFonts then
		Record(Page, Quote, Line, false, "not run: Studio's fonts aren't on this runner", Opts.known, true, Covers, true)
		return
	end
	if Opts.install and not Installed then
		Record(Page, Quote, Line, false, "not run: no Studio install on this runner", Opts.known, true, Covers, true)
		return
	end
	local Why = if Opts.draw then CannotDraw() else nil
	if Why then
		Record(Page, Quote, Line, false, "not run: this runner can't draw (" .. Why .. ")", Opts.known, true, Covers)
		return
	end
	local Gui = New("ScreenGui", { Name = "Case", ZIndexBehavior = Enum.ZIndexBehavior.Sibling }, PlayerGui)
	local Ok, Message = pcall(function()
		Frames()
		Body(Gui)
	end)
	pcall(function()
		GuiService.SelectedObject = nil
		Send({ type = "up", x = 799, y = 599, button = 1 })
		Gui:Destroy()
		Frames()
	end)
	Record(Page, Quote, Line, Ok, if Ok then nil else tostring(Message), Opts.known, false, Covers, Opts.font == "studio" or Opts.install == true)
end

local function Report()
	if Only then
		Total(Ordinal)
	end
end
