local List, Flex, Grid, Table = "UIListLayout", "ui/list-flex-layouts", "UIGridLayout", "UITableLayout"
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

local Three = { { 50, 20 }, { 70, 40 }, { 30, 30 } }

Case(List, "FillDirection.Horizontal arranges objects from left to right, while FillDirection.Vertical arranges objects from top to bottom", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H }, Three)
	All(Items, { { 0, 0, 50, 20 }, { 50, 0, 70, 40 }, { 120, 0, 30, 30 } }, "horizontal")
	Items = Lay(Gui, List, { FillDirection = V }, Three)
	All(Items, { { 0, 0, 50, 20 }, { 0, 20, 70, 40 }, { 0, 60, 30, 30 } }, "vertical")
end, { covers = { "UIGridStyleLayout.FillDirection", "Enum.FillDirection.Horizontal", "Enum.FillDirection.Vertical" } })

Case("UIGridStyleLayout.SortOrder", "If two children share the same GuiObject.LayoutOrder, whichever was added sooner to the parent object takes precedence", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	New(List, { SortOrder = ByOrder }, Box)
	local A = New("Frame", { Name = "A", Size = UDim2.fromOffset(10, 10) }, nil)
	local B = New("Frame", { Name = "B", Size = UDim2.fromOffset(10, 10) }, nil)
	B.Parent = Box
	A.Parent = Box
	Frames()
	At(B, 0, 0)
	At(A, 0, 10)
end)

Case("UIGridStyleLayout.SortOrder", "For SortOrder.Name, an alphanumeric sort is used on the Instance.Name of the child UI objects", function(Gui)
	local Items = Lay(Gui, List, { SortOrder = Enum.SortOrder.Name }, Three)
	Items[1].Name, Items[2].Name, Items[3].Name = "c", "b", "a"
	Frames()
	At(Items[3], 0, 0)
	At(Items[2], 0, 30)
	At(Items[1], 0, 70)
end)

Case(Flex, "To reverse elements... negate each value to form an order of 0, -1, -2, -3", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H }, Three)
	for I, Item in Items do
		Item.LayoutOrder = -I
	end
	Frames()
	At(Items[3], 0, 0)
	At(Items[2], 30, 0)
	At(Items[1], 100, 0)
end, { covers = { "GuiObject.LayoutOrder" } })

Case(Flex, "a horizontally-filled list with VerticalAlignment of Center centrally aligns the list's siblings with each other and centers the list vertically in its container", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H, VerticalAlignment = Enum.VerticalAlignment.Center, HorizontalAlignment = Enum.HorizontalAlignment.Right }, Three)
	All(Items, { { 250, 90 }, { 300, 80 }, { 370, 85 } })
end, { covers = { "UIGridStyleLayout.VerticalAlignment", "Enum.VerticalAlignment.Center" } })

Case("UIListLayout.Padding", "a scale (percentage of the parent's size in the current direction) or an offset (static spacing value similar to pixel size)", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H, Padding = UDim.new(0.1, 5) }, Three)
	All(Items, { { 0, 0 }, { 95, 0 }, { 210, 0 } }, "horizontal")
	Items = Lay(Gui, List, { FillDirection = V, Padding = UDim.new(0.1, 5) }, Three)
	All(Items, { { 0, 0 }, { 0, 45 }, { 0, 110 } }, "vertical")
end)

Case("UIListLayout.Wraps", "Controls whether siblings within the parent container wrap to another line when their default size exceeds the width/height of the container's bounds", function(Gui)
	local Four = { { 60, 20 }, { 60, 30 }, { 60, 10 }, { 60, 20 } }
	local Items = Lay(Gui, List, { FillDirection = H, Wraps = true }, Four, 130)
	All(Items, { { 0, 0 }, { 60, 0 }, { 0, 30 }, { 60, 30 } }, "wraps")
	Items = Lay(Gui, List, { FillDirection = H, Wraps = false }, Four, 130)
	All(Items, { { 0, 0 }, { 60, 0 }, { 120, 0 }, { 180, 0 } }, "does not")
end)

local F = Enum.UIFlexAlignment
local Two = { { 50, 20 }, { 50, 20 } }

Case("UIFlexAlignment.Fill", "Siblings resize to fill the entire parent container, overriding their defined width or height", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H, HorizontalFlex = F.Fill }, Two)
	All(Items, { { 0, 0, 200, 20 }, { 200, 0, 200, 20 } })
	Items = Lay(Gui, List, { FillDirection = V, VerticalFlex = F.Fill }, Two)
	All(Items, { { 0, 0, 50, 100 }, { 0, 100, 50, 100 } }, "vertical")
end)

Case("UIFlexAlignment.SpaceAround", "Equal spacing is added on both sides of each sibling", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H, HorizontalFlex = F.SpaceAround }, Two)
	All(Items, { { 75, 0, 50, 20 }, { 275, 0, 50, 20 } })
end)

Case("UIFlexAlignment.SpaceBetween", "Equal spacing is added between siblings, but no additional space is added around siblings", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H, HorizontalFlex = F.SpaceBetween }, { { 50, 20 }, { 50, 20 }, { 50, 20 } })
	All(Items, { { 0, 0, 50, 20 }, { 175, 0, 50, 20 }, { 350, 0, 50, 20 } })
end)

Case("UIFlexAlignment.SpaceEvenly", "Equal spacing is added both between and around siblings", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H, HorizontalFlex = F.SpaceEvenly }, Two)
	All(Items, { { 100, 0, 50, 20 }, { 250, 0, 50, 20 } })
end)

Case("UIListLayout.HorizontalFlex", "In vertical list layouts... a setting of UIFlexAlignment.Fill makes the siblings fill the entire horizontal space while vertical spacing adheres to UIListLayout.VerticalFlex", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = V, HorizontalFlex = F.Fill }, Three)
	All(Items, { { 0, 0, 400, 20 }, { 0, 20, 400, 40 }, { 0, 60, 400, 30 } }, "vertical")
	Items = Lay(Gui, List, { FillDirection = H, VerticalFlex = F.Fill }, Three)
	All(Items, { { 0, 0, 50, 200 }, { 50, 0, 70, 200 }, { 120, 0, 30, 200 } }, "horizontal")
end)

Case("UIListLayout.HorizontalFlex", "If GuiObject.AutomaticSize is enabled for a child of the UIListLayout in the FillDirection, it is interpreted as 'automatic flex basis' and it defines the size of the GuiObject from which it can grow or shrink", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	New(List, { FillDirection = H, SortOrder = ByOrder, HorizontalFlex = F.Fill }, Box)
	local A = New("Frame", { LayoutOrder = 1, AutomaticSize = Enum.AutomaticSize.X, Size = UDim2.fromOffset(0, 20) }, Box)
	New("Frame", { Size = UDim2.fromOffset(100, 10) }, A)
	local B = New("Frame", { LayoutOrder = 2, Size = UDim2.fromOffset(100, 20) }, Box)
	Frames()
	At(A, 0, 0, 200, 20)
	At(B, 200, 0, 200, 20)
end)

local L = Enum.ItemLineAlignment

Case("UIListLayout.ItemLineAlignment", "Start: the line's top in a horizontal fill; Center: the line's center; End: the line's bottom; Stretch: to fill the entire cross-direction of the line", function(Gui)
	for Name, Y in { Start = { 0, 0, 0 }, Center = { 10, 0, 5 }, End = { 20, 0, 10 } } do
		local Items = Lay(Gui, List, { FillDirection = H, ItemLineAlignment = L[Name] }, Three)
		All(Items, { { 0, Y[1], 50, 20 }, { 50, Y[2], 70, 40 }, { 120, Y[3], 30, 30 } }, Name)
	end
	local Items = Lay(Gui, List, { FillDirection = H, ItemLineAlignment = L.Stretch, Wraps = true }, Three, 120)
	All(Items, { { 0, 0, 50, 40 }, { 50, 0, 70, 40 }, { 0, 40, 30, 30 } }, "Stretch")
end)

Case("UIListLayout.ItemLineAlignment", "the line's left in a vertical fill; the line's right in a vertical fill", function(Gui)
	for Name, X in { Start = { 0, 0, 0 }, Center = { 10, 0, 20 }, End = { 20, 0, 40 } } do
		local Items = Lay(Gui, List, { FillDirection = V, ItemLineAlignment = L[Name] }, Three)
		All(Items, { { X[1], 0 }, { X[2], 20 }, { X[3], 60 } }, Name)
	end
end)

local M = Enum.UIFlexMode

-- The items of a horizontal list with a UIFlexItem each: a mode, {grow, shrink} for Custom, or false for none
local function Flexed(Gui, Modes, Sizes, Width)
	local Items = Lay(Gui, List, { FillDirection = H }, Sizes, Width)
	for I, Mode in Modes do
		if type(Mode) == "table" then
			New("UIFlexItem", { FlexMode = M.Custom, GrowRatio = Mode[1], ShrinkRatio = Mode[2] }, Items[I])
		elseif Mode then
			New("UIFlexItem", { FlexMode = Mode }, Items[I])
		end
	end
	Frames()
	return Items
end

local Grown = { { 0, 0, 50, 20 }, { 50, 0, 320, 40 }, { 370, 0, 30, 30 } }
local Shrunk = { { 0, 0, 50, 20 }, { 50, 0, 20, 40 }, { 70, 0, 30, 30 } }
local Basis = { { 0, 0, 50, 20 }, { 50, 0, 70, 40 }, { 120, 0, 30, 30 } }

Case("UIFlexItem.FlexMode", "Grow sets an effective 1:0 grow-shrink ratio on the parent GuiObject. Objects set to UIFlexMode.Grow never shrink below their basis size", function(Gui)
	All(Flexed(Gui, { false, M.Grow, false }, Three), Grown, "larger")
	All(Flexed(Gui, { false, M.Grow, false }, Three, 100), Basis, "smaller")
end)

Case("UIFlexItem.FlexMode", "Shrink sets an effective 0:1 grow-shrink ratio on the parent GuiObject. Objects set to UIFlexMode.Shrink never grow above their basis size", function(Gui)
	All(Flexed(Gui, { false, M.Shrink, false }, Three, 100), Shrunk, "smaller")
	All(Flexed(Gui, { false, M.Shrink, false }, Three), Basis, "larger")
end)

Case("UIFlexItem.FlexMode", "Fill sets an effective 1:1 grow-shrink ratio on the parent GuiObject. This setting ensures the flex line always fills the container, even if the container size changes", function(Gui)
	All(Flexed(Gui, { false, M.Fill, false }, Three, 100), Shrunk, "smaller")
	All(Flexed(Gui, { false, M.Fill, false }, Three), Grown, "larger")
end)

Case("UIFlexItem.GrowRatio", "If there is free space in the flex line, this property determines the amount the parent GuiObject grows relative to other flex items in the line", function(Gui)
	All(Flexed(Gui, { { 1, 0 }, { 3, 0 } }, { { 100, 20 }, { 100, 20 } }), { { 0, 0, 150, 20 }, { 150, 0, 250, 20 } })
end)

Case("UIFlexItem.ShrinkRatio", "If there is overflow in the flex line, this property determines the amount the parent GuiObject shrinks relative to other flex items in the line", function(Gui)
	All(Flexed(Gui, { { 0, 1 }, { 0, 3 } }, { { 100, 20 }, { 100, 20 } }, 160), { { 0, 0, 90, 20 }, { 90, 0, 70, 20 } })
end)

Case("UIFlexItem.ItemLineAlignment", "Cross-axis alignment of the specific parent GuiObject within the flex line", function(Gui)
	local Items = Lay(Gui, List, { FillDirection = H, ItemLineAlignment = L.Start }, Three)
	New("UIFlexItem", { ItemLineAlignment = L.End }, Items[1])
	New("UIFlexItem", { ItemLineAlignment = L.Stretch }, Items[3])
	Frames()
	At(Items[1], 0, 20, 50, 20)
	At(Items[3], 120, 0, 30, 40)
end)

local Five = { { 1, 1 }, { 1, 1 }, { 1, 1 }, { 1, 1 }, { 1, 1 } }

Case("UIGridStyleLayout.AbsoluteContentSize", "how much space the elements of the grid are taking up, including any padding created by the grid", function(Gui)
	local _, Layout = Lay(Gui, List, { FillDirection = H, Padding = UDim.new(0, 5) }, Three)
	Near(Layout.AbsoluteContentSize, Vector2.new(160, 40), "list")
	_, Layout = Lay(Gui, Grid, { CellSize = UDim2.fromOffset(100, 30), CellPadding = UDim2.fromOffset(10, 5) }, Five, 330)
	Near(Layout.AbsoluteContentSize, Vector2.new(320, 65), "grid")
end)

Case("UIGridStyleLayout.AbsoluteContentSize", "This property updates as soon as it's read", function(Gui)
	local Items, Layout = Lay(Gui, List, { FillDirection = H }, Three)
	Items[1].Size = UDim2.fromOffset(90, 20)
	Eq(Layout.AbsoluteContentSize.X, 190)
end)

Case(Grid, "adding elements to a row one-by-one until the next element would not fit. It then continues adding elements in the next row", function(Gui)
	local Items = Lay(Gui, Grid, { CellSize = UDim2.fromOffset(100, 30), CellPadding = UDim2.fromOffset(10, 5) }, Five, 330)
	All(Items, { { 0, 0, 100, 30 }, { 110, 0, 100, 30 }, { 220, 0, 100, 30 }, { 0, 35, 100, 30 }, { 110, 35, 100, 30 } })
end, { covers = { "UIGridLayout.CellSize" } })

Case(Grid, "CellPadding (default {0, 5},{0, 5}); CellSize (default {0, 100},{0, 100})", function()
	local A = Instance.new(Grid)
	Eq(A.CellPadding, UDim2.fromOffset(5, 5))
	Eq(A.CellSize, UDim2.fromOffset(100, 100))
end, { covers = { "UIGridLayout.CellPadding", "UIGridLayout.CellSize" } })

Case("UIGridLayout.CellSize", "this size can be both in a percentage of the parent container's size and raw pixel offset", function(Gui)
	local Items = Lay(Gui, Grid, { CellSize = UDim2.new(0.25, -5, 0.5, -10), CellPadding = UDim2.new(0.01, 1, 0, 10) }, Five)
	All(Items, { { 0, 0, 95, 90 }, { 100, 0, 95, 90 }, { 200, 0, 95, 90 }, { 300, 0, 95, 90 }, { 0, 100, 95, 90 } })
end)

Case("UIGridLayout.FillDirectionMaxCells", "determines the number of cells in the grid that can be used before continuing on the next row/column", function(Gui)
	local Props = { CellSize = UDim2.fromOffset(50, 30), CellPadding = UDim2.new(), FillDirectionMaxCells = 2, FillDirection = H }
	local Items = Lay(Gui, Grid, Props, Five)
	All(Items, { { 0, 0 }, { 50, 0 }, { 0, 30 }, { 50, 30 }, { 0, 60 } }, "rows")
	Props.FillDirection = V
	Items = Lay(Gui, Grid, Props, Five)
	All(Items, { { 0, 0 }, { 0, 30 }, { 50, 0 }, { 50, 30 }, { 100, 0 } }, "columns")
end)

Case("UIGridLayout.FillDirectionMaxCells", "This value must be non-negative", function()
	local A = Instance.new(Grid)
	pcall(function()
		A.FillDirectionMaxCells = -3
	end)
	Is(A.FillDirectionMaxCells >= 0, "a negative value is not kept")
end)

Case("UIGridLayout.StartCorner", "determines from which corner the grid starts laying out UI elements", function(Gui)
	local Want = {
		TopLeft = { { 0, 0 }, { 50, 0 }, { 0, 30 } },
		TopRight = { { 50, 0 }, { 0, 0 }, { 50, 30 } },
		BottomLeft = { { 0, 30 }, { 50, 30 }, { 0, 0 } },
		BottomRight = { { 50, 30 }, { 0, 30 }, { 50, 0 } },
	}
	for Name, Places in Want do
		local Items = Lay(Gui, Grid, { CellSize = UDim2.fromOffset(50, 30), CellPadding = UDim2.new(), FillDirectionMaxCells = 2, StartCorner = Enum.StartCorner[Name] }, Three, 100, 60)
		All(Items, Places, Name)
	end
end)

Case("UIGridLayout.AbsoluteCellSize", "Not affected by any UIScale, UISizeConstraint or UIAspectRatioConstraint applied to any individual element in the grid", function(Gui)
	local Items, Layout = Lay(Gui, Grid, { CellSize = UDim2.new(0.25, 0, 0, 30) }, Five)
	New("UISizeConstraint", { MinSize = Vector2.new(180, 90) }, Items[1])
	New("UIScale", { Scale = 3 }, Items[2])
	New("UIAspectRatioConstraint", {}, Items[3])
	Frames()
	Near(Layout.AbsoluteCellSize, Vector2.new(100, 30))
end)

Case("UIGridLayout.AbsoluteCellCount", "Measures the maximum number of elements in each direction", function(Gui)
	local _, Layout = Lay(Gui, Grid, { CellSize = UDim2.fromOffset(100, 30), CellPadding = UDim2.new() }, Five, 300)
	Eq(Layout.AbsoluteCellCount, Vector2.new(3, 2))
end)

Case(Grid, "A UIGridLayout will respect UI constraints placed with it, such as UISizeConstraint and UIAspectRatioConstraint", function(Gui)
	local Items = Lay(Gui, Grid, { CellSize = UDim2.fromOffset(100, 50), CellPadding = UDim2.new() }, Five)
	New("UIAspectRatioConstraint", { AspectRatio = 1 }, Items[1])
	New("UISizeConstraint", { MaxSize = Vector2.new(60, 20) }, Items[2])
	Frames()
	Near(Items[1].AbsoluteSize, Vector2.new(50, 50))
	Near(Items[2].AbsoluteSize, Vector2.new(60, 20))
end)

-- A table: Cells[sibling][child], each cell 50 x 20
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

local Fill = { FillEmptySpaceColumns = true, FillEmptySpaceRows = true }

Case(Table, "Each cell within a row has the same height, and each cell within a column has the same width", function(Gui)
	local Cell = Cells(Gui, {}, 2, 2)
	New("UISizeConstraint", { MinSize = Vector2.new(90, 45) }, Cell[1][2])
	Frames()
	for I = 1, 2 do
		Eq(Cell[I][1].AbsoluteSize.Y, Cell[I][2].AbsoluteSize.Y, "row " .. I)
		Eq(Cell[1][I].AbsoluteSize.X, Cell[2][I].AbsoluteSize.X, "column " .. I)
		Eq(Cell[1][I].AbsolutePosition.X, Cell[2][I].AbsolutePosition.X, "column place " .. I)
	end
	Is(Cell[1][2].AbsolutePosition.X >= Cell[1][1].AbsolutePosition.X + Cell[1][1].AbsoluteSize.X, "columns go right")
	Is(Cell[2][1].AbsolutePosition.Y >= Cell[1][1].AbsolutePosition.Y + Cell[1][1].AbsoluteSize.Y, "rows go down")
end)

Case("UITableLayout.FillEmptySpaceColumns", "the column widths will be approximately equal to the parent's AbsoluteSize.X component divided by the number of columns", function(Gui)
	local Cell = Cells(Gui, Fill, 4, 2)
	for R = 1, 4 do
		for C = 1, 2 do
			Near(Cell[R][C].AbsoluteSize, Vector2.new(200, 50), R .. "," .. C, 1)
		end
	end
end)

Case("TableMajorAxis.ColumnMajor", "The direct siblings are considered columns", function(Gui)
	local Cell = Cells(Gui, { MajorAxis = Enum.TableMajorAxis.ColumnMajor }, 2, 2)
	Is(Cell[2][1].AbsolutePosition.X > Cell[1][1].AbsolutePosition.X, "siblings go right")
	Is(Cell[1][2].AbsolutePosition.Y > Cell[1][1].AbsolutePosition.Y, "their children go down")
end)

Case("UITableLayout.Padding", "Padding will position elements with extra space between them. This can be done using Scale or Offset components of UDim2", function(Gui)
	local Cell = Cells(Gui, { Padding = UDim2.new(0, 10, 0.1, 0) }, 2, 2)
	Near(Cell[1][2].AbsolutePosition.X - Cell[1][1].AbsolutePosition.X - Cell[1][1].AbsoluteSize.X, 10, "between columns")
	Near(Cell[2][1].AbsolutePosition.Y - Cell[1][1].AbsolutePosition.Y - Cell[1][1].AbsoluteSize.Y, 20, "between rows")
end)

Case("ui/grid-table-layouts", "if an object has a UISizeConstraint with a MinSize property within a header cell, the rest of the cells within the column will be the same size as the header cell", function(Gui)
	local Cell = Cells(Gui, {}, 2, 2)
	New("UISizeConstraint", { MinSize = Vector2.new(120, 0) }, Cell[1][1])
	Frames()
	Is(Cell[1][1].AbsoluteSize.X >= 120, "header")
	Eq(Cell[2][1].AbsoluteSize.X, Cell[1][1].AbsoluteSize.X)
end, { covers = { "UISizeConstraint.MinSize" } })

Case("ui/grid-table-layouts", "if the MaxSize property restricts a cell's size from filling the allotted space of a row or column that is wider than the cell, the object aligns to the top-left of the cell", function(Gui)
	local Cell = Cells(Gui, Fill, 2, 2)
	New("UISizeConstraint", { MaxSize = Vector2.new(30, 10) }, Cell[2][2])
	Frames()
	Near(Cell[2][2].AbsoluteSize, Vector2.new(30, 10))
	Eq(Cell[2][2].AbsolutePosition, Vector2.new(Cell[1][2].AbsolutePosition.X, Cell[2][1].AbsolutePosition.Y))
end, { covers = { "UISizeConstraint.MaxSize" } })

Case("ui/grid-table-layouts", "a TextLabel of size UDim2.new(0.25, 0, 0.1, 0) will create a table cell of 25% width and 10% height inside the parent container", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(400, 200) }, Gui)
	New(Table, {}, Box)
	local Row = New("Frame", { Size = UDim2.new(0.25, 0, 0.1, 0) }, Box)
	local Cell = New("TextLabel", { Size = UDim2.new(0.25, 0, 0.1, 0) }, Row)
	Frames()
	Near(Cell.AbsoluteSize, Vector2.new(100, 20))
end)
