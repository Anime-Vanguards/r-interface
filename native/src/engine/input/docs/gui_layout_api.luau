-- GUI API members with no case elsewhere: GuiBase2d, GuiObject, layouts, constraints, ScreenGui, layout enums
-- A case named "<member> (default)" checks only the member's default value: it counts as a documented case but not as
-- a case for the member, whose behaviour it does not show
local List, Grid, Table = "UIListLayout", "UIGridLayout", "UITableLayout"
local H, V = Enum.FillDirection.Horizontal, Enum.FillDirection.Vertical
local ByOrder = Enum.SortOrder.LayoutOrder

-- A box of Width x Height with a layout of Class and one frame per size
local function Lay(Gui, Class, Props, Sizes, Width, Height)
	local Box = New("Frame", { Size = UDim2.fromOffset(Width or 400, Height or 200) }, Gui)
	local Layout = New(Class, { SortOrder = ByOrder }, nil)
	for Name, Value in Props do
		Layout[Name] = Value
	end
	Layout.Parent = Box
	local Items = {}
	for I, Size in Sizes do
		Items[I] = New("Frame", { Name = "Item" .. I, LayoutOrder = I, Size = UDim2.fromOffset(Size[1], Size[2]) }, Box)
	end
	Frames()
	return Items, Layout, Box
end

local function All(Items, Want, What)
	for I, W in Want do
		At(Items[I], W[1], W[2], W[3], W[4], (What or "") .. " item " .. I)
	end
end

-- The names of Want that are drawn, in drawing order
local function Drawn(Want)
	local Names = {}
	for _, Name in Order() do
		if table.find(Want, Name) then
			table.insert(Names, Name)
		end
	end
	return table.concat(Names, " ")
end

local Three = { { 50, 20 }, { 70, 40 }, { 30, 30 } }
local Dot = UDim2.fromOffset(9, 9)

-- GuiBase2d

Case("GuiBase2d.AbsoluteSize", "a read-only property that describes the actual screen size of a GuiBase2d element, in pixels", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	local A = New("Frame", { Size = UDim2.new(0.5, 10, 0.25, 5) }, Box)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(210, 55), "size")
	New("UIScale", { Scale = 2 }, Box)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(420, 110), "under a UIScale of 2")
	Is(not pcall(function()
		(A :: any).AbsoluteSize = Vector2.new(5, 5)
	end), "a script can't set it")
end)

-- A localization table with "Hello" -> "Howdy" for the player's locale (its source locale set apart from it)
local function Howdy()
	local Locales = {}
	pcall(function()
		Locales[game:GetService("LocalizationService").RobloxLocaleId] = "Howdy"
	end)
	pcall(function()
		Locales[Players.LocalPlayer.LocaleId] = "Howdy"
	end)
	Locales[""] = nil
	local Table = Instance.new("LocalizationTable")
	Table.SourceLocaleId = if Locales["fr-fr"] then "de-de" else "fr-fr"
	Table:SetEntries({ { Key = "", Source = "Hello", Context = "", Example = "", Values = Locales } })
	return Table
end

Case("GuiBase2d.AutoLocalize", "When set to true, localization will be applied to this GuiBase2d and its descendants... AutoLocalize must be set to true on the GuiBase2d and its ancestors for automated localization to be applied", function(Gui)
	local Table = Howdy()
	Table.Parent = Gui
	Gui.RootLocalizationTable = Table
	Gui.AutoLocalize = true
	local Box = New("Frame", { AutoLocalize = false }, Gui)
	local A = New("TextLabel", { Text = "Hello", AutoLocalize = true }, Box)
	Frames(2)
	Eq(A.LocalizedText, "Hello", "with an ancestor's AutoLocalize false")
	Box.AutoLocalize = true
	Frames(2)
	Eq(A.LocalizedText, "Howdy", "with AutoLocalize true up the chain")
end, { covers = { "GuiBase2d.RootLocalizationTable", "TextLabel.LocalizedText" } })

Case("GuiBase2d.AutoLocalize", "localization will be applied to this GuiBase2d and its descendants [a button's text too]", function(Gui)
	local Table = Howdy()
	Table.Parent = Gui
	Gui.RootLocalizationTable = Table
	local A = New("TextButton", { Text = "Hello" }, Gui)
	Frames(2)
	Eq(A.LocalizedText, "Howdy", "the translation")
	A.AutoLocalize = false
	Frames(2)
	Eq(A.LocalizedText, "Hello", "with its AutoLocalize false")
	Eq(A.Text, "Hello", "Text is as written")
end, { covers = { "TextButton.LocalizedText" } })

Case("TextLabel.LocalizedText", "this property contains the translated string that is actually displayed; when no translation applies, it falls back to the label's own text. It defaults to an empty string and can't be set from a script", function(Gui)
	Eq(Instance.new("TextLabel").LocalizedText, "", "the default")
	local Table = Howdy()
	Table.Parent = Gui
	Gui.RootLocalizationTable = Table
	local A = New("TextLabel", { Text = "Hello" }, Gui)
	local B = New("TextLabel", { Text = "Goodbye" }, Gui)
	Frames(2)
	Eq(A.LocalizedText, "Howdy", "a translation applies")
	Eq(B.LocalizedText, "Goodbye", "none does")
	A.Text = "Goodbye"
	B.Text = "Hello"
	Frames(2)
	Eq(A.LocalizedText, "Goodbye", "after another Text")
	Eq(B.LocalizedText, "Howdy", "after one with a translation")
	Is(not pcall(function()
		(A :: any).LocalizedText = "x"
	end), "a script can't set it")
end)

Case("TextLabel.LocalizedText", "this property contains the translated string that is actually displayed [and laid out]", function(Gui)
	local Table = Howdy()
	Table.Parent = Gui
	Gui.RootLocalizationTable = Table
	local function Width(Own, Localize)
		local A = New("TextLabel", { Text = Own, AutoLocalize = Localize, TextSize = 40, Size = UDim2.fromOffset(400, 60) }, Gui)
		Frames(2)
		return A.TextBounds.X
	end
	Is(Width("Hello", false) ~= Width("Howdy", false), "the two words are not as wide")
	Eq(Width("Hello", true), Width("Howdy", false), "the translation is laid out")
end, { font = true })

Case("GuiBase2d.RootLocalizationTable", "If there is no translation available in the referenced table, it will look for a translation in the parent of that table, if it is also a LocalizationTable", function(Gui)
	local Parent = Howdy()
	Parent.Parent = game:GetService("ReplicatedStorage")
	local Child = Instance.new("LocalizationTable")
	Child.SourceLocaleId = Parent.SourceLocaleId
	Child.Parent = Parent
	local A = New("TextLabel", { Text = "Hello", AutoLocalize = true, RootLocalizationTable = Child }, Gui)
	Frames(2)
	local Got = A.LocalizedText
	Parent:Destroy()
	Eq(Got, "Howdy")
end, { covers = { "GuiBase2d.AutoLocalize", "TextLabel.LocalizedText" } })

-- GuiObject and ZIndexBehavior

Case("GuiObject.ZIndex", "GuiObjects render in ascending priority order where those with lower ZIndex values are rendered under those with higher values", function(Gui)
	New("Frame", { Name = "Z3", ZIndex = 3, Size = Dot }, Gui)
	New("Frame", { Name = "Z1", ZIndex = 1, Size = Dot }, Gui)
	New("Frame", { Name = "Z2", ZIndex = 2, Size = Dot }, Gui)
	Frames()
	Eq(Drawn({ "Z1", "Z2", "Z3" }), "Z1 Z2 Z3")
end)

Case("Enum.ZIndexBehavior.Sibling", "The ZIndex property controls the order in which the GuiObject renders relative to its siblings", function(Gui)
	Gui.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
	local A = New("Frame", { Name = "A", ZIndex = 1, Size = Dot }, Gui)
	New("Frame", { Name = "AChild", ZIndex = 10, Size = Dot }, A)
	New("Frame", { Name = "B", ZIndex = 2, Size = Dot }, Gui)
	Frames()
	Eq(Drawn({ "A", "AChild", "B" }), "A AChild B")
end, { covers = { "LayerCollector.ZIndexBehavior", "GuiObject.ZIndex" } })

Case("Enum.ZIndexBehavior.Global", "The ZIndex property overrides the default value computed from the depth in the hierarchy", function(Gui)
	Gui.ZIndexBehavior = Enum.ZIndexBehavior.Global
	local A = New("Frame", { Name = "A", ZIndex = 1, Size = Dot }, Gui)
	New("Frame", { Name = "AChild", ZIndex = 10, Size = Dot }, A)
	New("Frame", { Name = "B", ZIndex = 2, Size = Dot }, Gui)
	Frames()
	Eq(Drawn({ "A", "AChild", "B" }), "A B AChild")
end, { covers = { "LayerCollector.ZIndexBehavior", "GuiObject.ZIndex" } })

-- Alignment and sorting

Case("UIGridStyleLayout.HorizontalAlignment", "determines the X axis alignment of the grid of UI elements. Center: aligned to the center of its parent along the X axis; Left: to the left edge; Right: to the right edge", function(Gui)
	for Name, X in { Left = 0, Center = 125, Right = 250 } do
		local Items = Lay(Gui, List, { FillDirection = H, HorizontalAlignment = Enum.HorizontalAlignment[Name] }, Three)
		All(Items, { { X, 0 }, { X + 50, 0 }, { X + 120, 0 } }, "list " .. Name)
	end
	for Name, X in { Left = 0, Center = 50, Right = 100 } do
		local Props = { CellSize = UDim2.fromOffset(100, 30), CellPadding = UDim2.new(), HorizontalAlignment = Enum.HorizontalAlignment[Name] }
		local Items = Lay(Gui, Grid, Props, Three)
		All(Items, { { X, 0 }, { X + 100, 0 }, { X + 200, 0 } }, "grid " .. Name)
	end
end, { covers = { "Enum.HorizontalAlignment.Center", "Enum.HorizontalAlignment.Left", "Enum.HorizontalAlignment.Right" } })

Case("UIGridStyleLayout.VerticalAlignment", "Top: Grid is aligned to the top edge of its parent. Bottom: Grid is aligned to the bottom edge of its parent", function(Gui)
	for Name, Y in { Top = 0, Bottom = 110 } do
		local Items = Lay(Gui, List, { FillDirection = V, VerticalAlignment = Enum.VerticalAlignment[Name] }, Three)
		All(Items, { { 0, Y }, { 0, Y + 20 }, { 0, Y + 60 } }, "list " .. Name)
	end
	for Name, Y in { Top = 0, Bottom = 170 } do
		local Props = { CellSize = UDim2.fromOffset(100, 30), CellPadding = UDim2.new(), VerticalAlignment = Enum.VerticalAlignment[Name] }
		local Items = Lay(Gui, Grid, Props, Three)
		All(Items, { { 0, Y }, { 100, Y }, { 200, Y } }, "grid " .. Name)
	end
end, { covers = { "Enum.VerticalAlignment.Top", "Enum.VerticalAlignment.Bottom" } })

Case("Enum.SortOrder.LayoutOrder", "Elements are ordered by GuiObject.LayoutOrder in ascending order; for example 0 will be placed before 1", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = V, SortOrder = Enum.SortOrder.LayoutOrder }, { { 50, 20 }, { 50, 20 }, { 50, 20 } })
	Items[1].LayoutOrder, Items[2].LayoutOrder, Items[3].LayoutOrder = 2, 0, 1
	Frames()
	All(Items, { { 0, 40 }, { 0, 0 }, { 0, 20 } })
end, { covers = { "UIGridStyleLayout.SortOrder", "GuiObject.LayoutOrder" } })

Case("Enum.SortOrder.Name", "Elements are ordered by their Instance.Name in alphanumeric order", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = V, SortOrder = Enum.SortOrder.Name }, { { 50, 20 }, { 50, 20 }, { 50, 20 } })
	Items[1].Name, Items[2].Name, Items[3].Name = "Beta", "Gamma", "Alpha"
	Items[1].LayoutOrder, Items[2].LayoutOrder, Items[3].LayoutOrder = 1, 0, 2
	Frames()
	All(Items, { { 0, 20 }, { 0, 40 }, { 0, 0 } })
end, { covers = { "UIGridStyleLayout.SortOrder" } })

Case("Enum.StartCorner.TopLeft", "Used by UIGridLayout.StartCorner to decide where the first element is placed. TopLeft, TopRight, BottomLeft, BottomRight: the grid starts in that corner", function(Gui)
	local Four = { { 1, 1 }, { 1, 1 }, { 1, 1 }, { 1, 1 } }
	for Name, First in { TopLeft = { 0, 0 }, TopRight = { 100, 0 }, BottomLeft = { 0, 30 }, BottomRight = { 100, 30 } } do
		local Props = { CellSize = UDim2.fromOffset(50, 30), CellPadding = UDim2.new(), StartCorner = Enum.StartCorner[Name] }
		local Items = Lay(Gui, Grid, Props, Four, 150, 60)
		At(Items[1], First[1], First[2], 50, 30, Name)
	end
end, { covers = { "UIGridLayout.StartCorner", "Enum.StartCorner.TopRight", "Enum.StartCorner.BottomLeft", "Enum.StartCorner.BottomRight" } })

-- Tables

-- A table: Cells[sibling][child], each cell 50 x 20, in a 400 x 200 box
local function Cells(Gui, Props, Siblings, Children)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	local Layout = New(Table, { SortOrder = ByOrder }, nil)
	for Name, Value in Props do
		Layout[Name] = Value
	end
	Layout.Parent = Box
	local Made = {}
	for S = 1, Siblings do
		local Line = New("Frame", { LayoutOrder = S, Size = UDim2.fromOffset(50, 20) }, Box)
		Made[S] = {}
		for C = 1, Children do
			Made[S][C] = New("Frame", { LayoutOrder = C, Size = UDim2.fromOffset(50, 20) }, Line)
		end
	end
	Frames()
	return Made
end

Case("UITableLayout.MajorAxis", "MajorAxis determines whether sibling UI elements are treated as rows or columns. RowMajor: The direct siblings are considered rows", function(Gui)
	local Cell = Cells(Gui, { MajorAxis = Enum.TableMajorAxis.RowMajor }, 2, 2)
	Eq(Cell[2][1].AbsolutePosition.X, Cell[1][1].AbsolutePosition.X, "RowMajor: the second sibling starts in the same column")
	Is(Cell[2][1].AbsolutePosition.Y > Cell[1][1].AbsolutePosition.Y, "RowMajor: the second sibling is the row below")
	Is(Cell[1][2].AbsolutePosition.X > Cell[1][1].AbsolutePosition.X, "RowMajor: a sibling's children go right")
	Cell = Cells(Gui, { MajorAxis = Enum.TableMajorAxis.ColumnMajor }, 2, 2)
	Eq(Cell[2][1].AbsolutePosition.Y, Cell[1][1].AbsolutePosition.Y, "ColumnMajor: the second sibling starts in the same row")
	Is(Cell[2][1].AbsolutePosition.X > Cell[1][1].AbsolutePosition.X, "ColumnMajor: the second sibling is the column to the right")
end, { covers = { "Enum.TableMajorAxis.RowMajor", "Enum.TableMajorAxis.ColumnMajor" } })

Case("UITableLayout.FillEmptySpaceRows", "the row heights will be approximately equal to the parent's AbsoluteSize.Y component divided by the number of rows", function(Gui)
	local Cell = Cells(Gui, { FillEmptySpaceRows = true, FillEmptySpaceColumns = false }, 4, 2)
	for R = 1, 4 do
		for C = 1, 2 do
			Near(Cell[R][C].AbsoluteSize.Y, 50, R .. "," .. C, 1)
		end
	end
end)

-- Flex

local F = Enum.UIFlexAlignment

Case("UIListLayout.VerticalFlex", "When FillDirection is Vertical, VerticalFlex specifies how to distribute extra vertical space. None: siblings maintain their defined height; SpaceAround: equal spacing on both sides of each sibling; SpaceBetween: between siblings but not around; SpaceEvenly: between and around", function(Gui)
	local Two = { { 50, 25 }, { 50, 25 } }
	for Name, Y in { None = { 0, 25 }, SpaceAround = { 37.5, 137.5 }, SpaceBetween = { 0, 175 }, SpaceEvenly = { 50, 125 } } do
		local Items = Lay(Gui, List, { FillDirection = V, VerticalFlex = F[Name] }, Two)
		All(Items, { { 0, Y[1], 50, 25 }, { 0, Y[2], 50, 25 } }, Name)
	end
end, { covers = { "Enum.UIFlexAlignment.None", "Enum.UIFlexAlignment.SpaceAround", "Enum.UIFlexAlignment.SpaceBetween", "Enum.UIFlexAlignment.SpaceEvenly" } })

Case("UIListLayout.VerticalFlex", "Fill: The number of siblings in a column remain unchanged; if three siblings fit vertically within the container's height under the None setting, those three siblings will resize to fill the entire height", function(Gui)
	local Four = { { 50, 60 }, { 50, 60 }, { 50, 60 }, { 50, 60 } }
	local Items = Lay(Gui, List, { FillDirection = V, Wraps = true, VerticalFlex = F.None }, Four)
	All(Items, { { 0, 0 }, { 0, 60 }, { 0, 120 }, { 50, 0 } }, "None")
	Items = Lay(Gui, List, { FillDirection = V, Wraps = true, VerticalFlex = F.Fill }, Four)
	for I = 1, 3 do
		Near(Items[I].AbsoluteSize.Y, 200 / 3, "Fill: item " .. I .. " height", 0.5)
		Eq(Items[I].AbsolutePosition.X, Items[1].AbsolutePosition.X, "Fill: item " .. I .. " stays in the first column")
	end
	Near(Items[4].AbsoluteSize.Y, 200, "Fill: the second column's one sibling", 0.5)
end, { covers = { "Enum.UIFlexAlignment.Fill", "UIListLayout.Wraps" } })

local M = Enum.UIFlexMode
local Column = { { 50, 40 }, { 50, 40 }, { 50, 40 } }

-- A vertical list in a 100 x Height box with a UIFlexItem per Modes entry: a mode, or {grow, shrink} for Custom
local function Flexed(Gui, Modes, Sizes, Height)
	local Items = Lay(Gui, List, { FillDirection = V }, Sizes, 100, Height)
	for I, Mode in Modes do
		if type(Mode) == "table" then
			New("UIFlexItem", { FlexMode = Mode[3] or M.Custom, GrowRatio = Mode[1], ShrinkRatio = Mode[2] }, Items[I])
		elseif Mode then
			New("UIFlexItem", { FlexMode = Mode }, Items[I])
		end
	end
	Frames()
	return Items
end

Case("Enum.UIFlexMode.None", "The parent GuiObject is unaffected and neither shrinks nor grows", function(Gui)
	All(Flexed(Gui, { M.Fill, M.None, false }, Column, 200), { { 0, 0, 50, 120 }, { 0, 120, 50, 40 }, { 0, 160, 50, 40 } }, "free space")
	All(Flexed(Gui, { M.Fill, M.None, false }, Column, 100), { { 0, 0, 50, 20 }, { 0, 20, 50, 40 }, { 0, 60, 50, 40 } }, "overflow")
end, { covers = { "UIFlexItem.FlexMode" } })

Case("Enum.UIFlexMode.Grow", "Sets an effective 1:0 grow-shrink ratio on the parent GuiObject. Objects set to Grow never shrink below their basis size, so overflow may occur", function(Gui)
	All(Flexed(Gui, { false, M.Grow, false }, Column, 200), { { 0, 0, 50, 40 }, { 0, 40, 50, 120 }, { 0, 160, 50, 40 } }, "free space")
	All(Flexed(Gui, { false, M.Grow, false }, Column, 100), { { 0, 0, 50, 40 }, { 0, 40, 50, 40 }, { 0, 80, 50, 40 } }, "overflow")
end, { covers = { "UIFlexItem.FlexMode" } })

Case("Enum.UIFlexMode.Shrink", "Sets an effective 0:1 grow-shrink ratio on the parent GuiObject. Objects set to Shrink never grow above their basis size, so underflow may occur", function(Gui)
	All(Flexed(Gui, { false, M.Shrink, false }, Column, 100), { { 0, 0, 50, 40 }, { 0, 40, 50, 20 }, { 0, 60, 50, 40 } }, "overflow")
	All(Flexed(Gui, { false, M.Shrink, false }, Column, 200), { { 0, 0, 50, 40 }, { 0, 40, 50, 40 }, { 0, 80, 50, 40 } }, "free space")
end, { covers = { "UIFlexItem.FlexMode" } })

Case("Enum.UIFlexMode.Fill", "Sets an effective 1:1 grow-shrink ratio on the parent GuiObject. This setting ensures the flex line always fills the container, even if the container size changes", function(Gui)
	local Items, _, Box = Lay(Gui, List, { FillDirection = V }, Column, 100, 200)
	New("UIFlexItem", { FlexMode = M.Fill }, Items[2])
	Frames()
	All(Items, { { 0, 0, 50, 40 }, { 0, 40, 50, 120 }, { 0, 160, 50, 40 } }, "200 high")
	Box.Size = UDim2.fromOffset(100, 100)
	Frames()
	All(Items, { { 0, 0, 50, 40 }, { 0, 40, 50, 20 }, { 0, 60, 50, 40 } }, "100 high")
end, { covers = { "UIFlexItem.FlexMode" } })

Case("Enum.UIFlexMode.Custom", "Enables the GrowRatio and ShrinkRatio properties for the UIFlexItem, allowing for relative growth or shrinking of the parent GuiObject in a ratio compared to other flex objects", function(Gui)
	local Two = { { 50, 50 }, { 50, 50 } }
	All(Flexed(Gui, { { 1, 0 }, { 3, 0 } }, Two, 200), { { 0, 0, 50, 75 }, { 0, 75, 50, 125 } }, "grow 1:3")
	All(Flexed(Gui, { { 0, 1 }, { 0, 3 } }, Two, 60), { { 0, 0, 50, 40 }, { 0, 40, 50, 20 } }, "shrink 1:3")
	All(Flexed(Gui, { { 1, 0, M.Fill }, { 3, 0, M.Fill } }, Two, 200), { { 0, 0, 50, 100 }, { 0, 100, 50, 100 } }, "ratios unused under Fill")
end, { covers = { "UIFlexItem.FlexMode", "UIFlexItem.GrowRatio", "UIFlexItem.ShrinkRatio" } })

local L = Enum.ItemLineAlignment

-- A vertical list whose line is 70 wide; the third item (30 wide) has a UIFlexItem with ItemLineAlignment Name
local function OneAligned(Gui, Name)
	local Items = Lay(Gui, List, { FillDirection = V, ItemLineAlignment = L.End }, { { 50, 20 }, { 70, 20 }, { 30, 20 } })
	New("UIFlexItem", { ItemLineAlignment = L[Name] }, Items[3])
	Frames()
	return Items[3]
end

Case("Enum.ItemLineAlignment.Start", "Aligns the specific UIFlexItem parent to the line's left in a vertical fill", function(Gui)
	At(OneAligned(Gui, "Start"), 0, 40, 30, 20)
end, { covers = { "UIFlexItem.ItemLineAlignment" } })

Case("Enum.ItemLineAlignment.Center", "Aligns the specific UIFlexItem parent to the line's center in either a horizontal or vertical fill", function(Gui)
	At(OneAligned(Gui, "Center"), 20, 40, 30, 20)
end, { covers = { "UIFlexItem.ItemLineAlignment" } })

Case("Enum.ItemLineAlignment.End", "Aligns the specific UIFlexItem parent to the line's right in a vertical fill", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = V, ItemLineAlignment = L.Start }, { { 50, 20 }, { 70, 20 }, { 30, 20 } })
	New("UIFlexItem", { ItemLineAlignment = L.End }, Items[3])
	Frames()
	At(Items[3], 40, 40, 30, 20, "the item")
	At(Items[1], 0, 0, 50, 20, "a sibling without one")
end, { covers = { "UIFlexItem.ItemLineAlignment", "UIListLayout.ItemLineAlignment" } })

Case("Enum.ItemLineAlignment.Stretch", "Stretches the specific UIFlexItem parent to fill the entire cross-direction of the line in either a horizontal or vertical fill", function(Gui)
	At(OneAligned(Gui, "Stretch"), 0, 40, 70, 20)
end, { covers = { "UIFlexItem.ItemLineAlignment" } })

Case("Enum.ItemLineAlignment.Automatic", "Aligns the siblings to the layout's HorizontalAlignment or VerticalAlignment, depending on its FillDirection. If HorizontalFlex or VerticalFlex is enabled for the cross-direction, Stretch will be used for that direction", function(Gui)
	for Name, Y in { Top = { 0, 0, 0 }, Bottom = { 180, 160, 170 } } do
		local Items = Lay(Gui, List, { FillDirection = H, ItemLineAlignment = L.Automatic, VerticalAlignment = Enum.VerticalAlignment[Name] }, Three)
		All(Items, { { 0, Y[1], 50, 20 }, { 50, Y[2], 70, 40 }, { 120, Y[3], 30, 30 } }, Name)
	end
	local Items = Lay(Gui, List, { FillDirection = H, ItemLineAlignment = L.Automatic, VerticalFlex = F.Fill }, Three)
	All(Items, { { 0, 0, 50, 200 }, { 50, 0, 70, 200 }, { 120, 0, 30, 200 } }, "VerticalFlex Fill")
end, { covers = { "UIListLayout.ItemLineAlignment" } })

-- Sizing

Case("Enum.AutomaticSize.Y", "Automatically resize element along the Y axis to fit child contents", function(Gui)
	local A = New("Frame", { AutomaticSize = Enum.AutomaticSize.Y, Size = UDim2.fromOffset(10, 10) }, Gui)
	New("Frame", { Position = UDim2.fromOffset(30, 20), Size = UDim2.fromOffset(50, 60) }, A)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(10, 80))
end, { covers = { "GuiObject.AutomaticSize" } })

Case("Enum.AutomaticSize.Y", "Text objects will only resize along the Y axis if their TextWrapped property is enabled", function(Gui)
	-- (the recording's labels: Source Sans at 18 in a 120 x 20 TextLabel)
	local function Grown(Say, Wrapped)
		local A = New("TextLabel", { Text = Say, Font = Enum.Font.SourceSans, TextSize = 18, TextWrapped = Wrapped, AutomaticSize = Enum.AutomaticSize.Y, Size = UDim2.fromOffset(120, 20) }, Gui)
		Frames()
		return A.AbsoluteSize
	end
	Eq(Grown("Two\nlines", false), Vector2.new(120, 36), "unwrapped, two lines: taller")
	Eq(Grown("A somewhat longer line of text", false), Vector2.new(120, 20), "unwrapped, one line wider than the label: neither wider nor taller")
	local Wrapped = Grown("Wrapped text that has to break across several lines in a narrow box", true)
	Is(Wrapped.X == 120 and Wrapped.Y >= 36, "wrapped: taller, to its lines, " .. tostring(Wrapped))
end, { font = true, covers = { "GuiObject.AutomaticSize" }, studio = "an unwrapped label grows along Y to its lines too: \"Two\\nlines\" from 120 x 20 to 120 x 36, recording ui-layout/automatic-size" })

Case("Enum.SizeConstraint.RelativeXY", "The scale of X and Y are independent", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	local A = New("Frame", { Size = UDim2.fromScale(0.5, 0.5), SizeConstraint = Enum.SizeConstraint.RelativeXY }, Box)
	Frames()
	At(A, 0, 0, 200, 100)
end, { covers = { "GuiObject.SizeConstraint" } })

Case("UIAspectRatioConstraint.AspectType", "This property determines how the maximum size of the object is limited: FitWithinMaxSize, within its own AbsoluteSize; ScaleWithParentSize, the size of the parent while still maintaining the aspect ratio", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 300) }, Gui)
	local A = New("Frame", { Size = UDim2.fromOffset(900, 600) }, Box)
	local C = New("UIAspectRatioConstraint", { AspectRatio = 2, AspectType = Enum.AspectType.FitWithinMaxSize }, A)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(900, 450), "FitWithinMaxSize")
	C.AspectType = Enum.AspectType.ScaleWithParentSize
	Frames()
	Near(A.AbsoluteSize, Vector2.new(400, 200), "ScaleWithParentSize")
end, { covers = { "Enum.AspectType.FitWithinMaxSize", "Enum.AspectType.ScaleWithParentSize", "UIAspectRatioConstraint.AspectRatio" } })

-- (a 100 x 60 object in a parent it stays well within, so only the axis decides)
for _, Each in { { "Width", Vector2.new(100, 50), "The X axis" }, { "Height", Vector2.new(120, 60), "The Y axis" } } do
	Case("Enum.DominantAxis." .. Each[1], Each[3], function(Gui)
		local Parent = New("Frame", { Size = UDim2.fromOffset(400, 400) }, Gui)
		local A = New("Frame", { Size = UDim2.fromOffset(100, 60) }, Parent)
		New("UIAspectRatioConstraint", { AspectRatio = 2, AspectType = Enum.AspectType.ScaleWithParentSize, DominantAxis = (Enum.DominantAxis :: any)[Each[1]] }, A)
		Frames()
		Near(A.AbsoluteSize, Each[2], "100 x 60 at a ratio of 2")
	end, { covers = { "UIAspectRatioConstraint.DominantAxis" } })
end

Case("UIAspectRatioConstraint.DominantAxis", "This property determines which axis to use when setting the new size of the object", function(Gui)
	local Parent = New("Frame", { Size = UDim2.fromOffset(400, 400) }, Gui)
	local A = New("Frame", { Size = UDim2.fromOffset(100, 60) }, Parent)
	local C = New("UIAspectRatioConstraint", { AspectRatio = 1, AspectType = Enum.AspectType.ScaleWithParentSize, DominantAxis = Enum.DominantAxis.Width }, A)
	Frames()
	Near(A.AbsoluteSize, Vector2.new(100, 100), "from the width")
	C.DominantAxis = Enum.DominantAxis.Height
	Frames()
	Near(A.AbsoluteSize, Vector2.new(60, 60), "from the height")
end)

-- UIPageLayout

-- A 200 x 100 clipping box of full-size pages under a UIPageLayout
local function Pages(Gui, Count, Props)
	local Box = New("Frame", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(200, 100), ClipsDescendants = true }, Gui)
	local Layout = New("UIPageLayout", { SortOrder = ByOrder, FillDirection = H }, nil)
	for Name, Value in Props or {} do
		Layout[Name] = Value
	end
	Layout.Parent = Box
	local Made = {}
	for I = 1, Count do
		Made[I] = New("Frame", { Name = "Page" .. I, LayoutOrder = I, Size = UDim2.fromScale(1, 1) }, Box)
	end
	Frames(2)
	return Layout, Made, Box
end

Case("UIPageLayout.PageLeave", "This event fires on the frame the page's visibility flips from shown to hidden, whether due to an animated transition, a programmatic jump, or user input scrolling", function(Gui)
	local Layout, Made = Pages(Gui, 3, { TweenTime = 0.5, EasingStyle = Enum.EasingStyle.Linear })
	local Leave = Log(Layout.PageLeave, {})
	Layout:Next()
	Frames(10)
	Eq(#Leave, 0, "while the first page is still partly in view")
	Frames(30)
	Eq(#Leave, 1, "after the animated transition")
	Eq(Leave[1][1], Made[1], "the page that left")
	local Other, Pages3 = Pages(Gui, 3, { Animated = false })
	local Jumped = Log(Other.PageLeave, {})
	Other:JumpTo(Pages3[3])
	Frames(2)
	Eq(#Jumped, 1, "a programmatic jump")
	Eq(Jumped[1][1], Pages3[1], "the page the jump left")
end)

-- LayerCollector and ScreenGui

Case("LayerCollector.ResetOnSpawn", "When set to true (default)", function()
	for _, Class in { "ScreenGui", "SurfaceGui", "BillboardGui" } do
		Eq(Instance.new(Class).ResetOnSpawn, true, Class)
	end
end)

Case("ScreenGui.ClipToDeviceSafeArea (default)", "The default is true", function()
	Eq(Instance.new("ScreenGui").ClipToDeviceSafeArea, true)
end)

Case("ScreenGui.SafeAreaCompatibility (default)", "The default value is FullscreenExtension", function()
	Eq(Instance.new("ScreenGui").SafeAreaCompatibility, Enum.SafeAreaCompatibility.FullscreenExtension)
end)

-- A frame filling a ScreenGui with the given insets; its rectangle in window px
local function Full(Gui, Insets)
	if Insets then
		Gui.ScreenInsets = Insets
	end
	local A = New("Frame", { Name = "Full", Size = UDim2.fromScale(1, 1) }, Gui)
	Frames()
	local TopLeft = GuiService:GetGuiInset()
	return A.AbsolutePosition + TopLeft, A.AbsoluteSize, A
end

Case("ScreenGui.ScreenInsets", "The default of CoreUISafeInsets keeps all descendant GuiObjects inside the core UI safe area, clear of the Roblox top bar buttons", function(Gui)
	Eq(Instance.new("ScreenGui").ScreenInsets, Enum.ScreenInsets.CoreUISafeInsets, "default")
	local TopLeft, BottomRight = GuiService:GetGuiInset()
	local Place, Size, A = Full(Gui, nil)
	Near(Place, TopLeft, "top left in the window")
	Near(Size, Vector2.new(800, 600) - TopLeft - BottomRight, "size")
	Is(table.find(HitAt(TopLeft.X + 2, TopLeft.Y + 2), A), "under the top bar's edge")
end)

Case("Enum.ScreenInsets.None", "No insets are added to the fullscreen area", function(Gui)
	local Place, Size, A = Full(Gui, Enum.ScreenInsets.None)
	Near(Place, Vector2.zero, "top left in the window")
	Near(Size, Vector2.new(800, 600), "size")
	Is(table.find(HitAt(2, 2), A), "the window's corner")
end, { covers = { "ScreenGui.ScreenInsets" } })

Case("Enum.ScreenInsets.DeviceSafeInsets", "Device safe area insets are added to the fullscreen area... although no inset is added for Roblox core UI elements like the top bar buttons", function(Gui)
	local Place, Size = Full(Gui, Enum.ScreenInsets.DeviceSafeInsets)
	Near(Place, Vector2.zero, "top left in a window without cutouts")
	Near(Size, Vector2.new(800, 600), "size")
end, { covers = { "ScreenGui.ScreenInsets" } })

Case("Enum.ScreenInsets.CoreUISafeInsets", "Core UI insets are added to the DeviceSafeInsets area, resulting in an area guaranteed to be unobscured by both device screen cutouts and Roblox core UI elements like the top bar buttons", function(Gui)
	local TopLeft, BottomRight = GuiService:GetGuiInset()
	local DevicePlace, DeviceSize = Full(Gui, Enum.ScreenInsets.DeviceSafeInsets)
	Gui:ClearAllChildren()
	local Place, Size = Full(Gui, Enum.ScreenInsets.CoreUISafeInsets)
	Near(Place, DevicePlace + TopLeft, "top left")
	Near(Size, DeviceSize - TopLeft - BottomRight, "size")
end, { covers = { "ScreenGui.ScreenInsets" } })

-- A part of Size with a SurfaceGui on its front face (Props), and a frame filling it
local function Surface(Size, Props)
	local Part = Instance.new("Part")
	Part.Anchored, Part.Size, Part.Parent = true, Size, workspace
	local Gui = New("SurfaceGui", { Adornee = Part, Face = Enum.NormalId.Front }, nil)
	for Name, Value in Props do
		Gui[Name] = Value
	end
	Gui.Parent = PlayerGui
	local A = New("Frame", { Size = UDim2.fromScale(1, 1) }, Gui)
	Frames()
	return Part, Gui, A
end

Case("Enum.SurfaceGuiSizingMode.FixedSize", "Renders with a fixed size set using SurfaceGui.CanvasSize", function()
	local Part, Gui, A = Surface(Vector3.new(4, 2, 1), { SizingMode = Enum.SurfaceGuiSizingMode.FixedSize, CanvasSize = Vector2.new(300, 150), PixelsPerStud = 50 })
	local Got = A.AbsoluteSize
	Part.Size = Vector3.new(8, 2, 1)
	Frames()
	local Later = A.AbsoluteSize
	Gui:Destroy()
	Part:Destroy()
	Near(Got, Vector2.new(300, 150), "a frame filling it")
	Near(Later, Vector2.new(300, 150), "after the part grows")
end, { covers = { "SurfaceGui.SizingMode", "SurfaceGui.CanvasSize" } })

Case("Enum.SurfaceGuiSizingMode.PixelsPerStud", "Renders with a variable size based on SurfaceGui.PixelsPerStud and the SurfaceGui's size in studs", function()
	local Part, Gui, A = Surface(Vector3.new(4, 2, 1), { SizingMode = Enum.SurfaceGuiSizingMode.PixelsPerStud, PixelsPerStud = 50, CanvasSize = Vector2.new(300, 150) })
	local Got = A.AbsoluteSize
	Part.Size = Vector3.new(6, 2, 1)
	Frames()
	local Later = A.AbsoluteSize
	Gui:Destroy()
	Part:Destroy()
	Near(Got, Vector2.new(200, 100), "a 4 x 2 face at 50 px a stud")
	Near(Later, Vector2.new(300, 100), "a 6 x 2 face")
end, { covers = { "SurfaceGui.SizingMode", "SurfaceGui.PixelsPerStud" } })

