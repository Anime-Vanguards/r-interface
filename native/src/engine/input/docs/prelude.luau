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

-- A case: the documented member it checks (`Page`), the docs' sentence (`Quote`) and its body. `Options` is "font" (it
-- needs a font) or a table: { font = true, known = "<why r-interface differs>", covers = { "<other member>", ... } }.
-- A known case counts as a miss on the parity page and fails the test once it passes; `covers` names the other
-- documented members it checks, for the page's API coverage. Each case's result goes to docs_tests.rs through `Record`;
-- a font case with no font is recorded as not run.
local function Case(Page, Quote, Body, Options)
	local Opts = if type(Options) == "table" then Options else { font = Options == "font" }
	-- (a helper that makes cases passes its caller's line as `line`)
	local Line = Opts.line or debug.info(2, "l")
	local Covers = if Opts.covers then table.concat(Opts.covers, ",") else nil
	if Opts.font and not HasFont then
		Record(Page, Quote, Line, false, "not run: no font on this runner", Opts.known, true, Covers)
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
	Record(Page, Quote, Line, Ok, if Ok then nil else tostring(Message), Opts.known, false, Covers)
end

local function Report() end
