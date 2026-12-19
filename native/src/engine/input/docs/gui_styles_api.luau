-- Styles: StyleBase, StyleSheet, StyleRule, StyleLink, StyleDerive and StyleQuery, from their reference pages
local Red, Blue, Green = Color3.new(1, 0, 0), Color3.new(0, 0, 1), Color3.new(0, 1, 0)

-- A StyleSheet under the case's Gui, linked to it through a StyleLink
local function Sheet(Gui)
	local S = New("StyleSheet", {}, Gui)
	New("StyleLink", { StyleSheet = S }, Gui)
	return S
end

local function Rule(Parent, Selector, Props, Priority)
	local R = New("StyleRule", { Selector = Selector }, nil)
	if Priority then
		R.Priority = Priority
	end
	R.Parent = Parent
	if Props then
		R:SetProperties(Props)
	end
	return R
end

local function Styled(Object, Name)
	return Object:GetStyled(Name or "BackgroundColor3")
end

local function Has(List, Item)
	return table.find(List, Item) ~= nil
end

-- StyleLink

Case("StyleLink.StyleSheet", "placing a StyleLink under a ScreenGui applies the referenced StyleSheet to both the ScreenGui and all of the GuiObjects within it", function(Gui)
	local S = New("StyleSheet", {}, Gui)
	Rule(S, "Frame", { BackgroundColor3 = Red })
	local A = New("Frame", {}, Gui)
	local B = New("Frame", {}, New("Frame", {}, A))
	Frames()
	Is(Styled(B) ~= Red, "no link, no style")
	New("StyleLink", { StyleSheet = S }, Gui)
	Frames()
	Eq(Styled(A), Red, "child")
	Eq(Styled(B), Red, "descendant")
end)

Case("StyleLink.StyleSheet", "a StyleSheet may exist outside the DataModel, but it cannot be derived or linked to a DataModel tree in such a case", function(Gui)
	local S = Instance.new("StyleSheet")
	Rule(S, "Frame", { BackgroundColor3 = Red })
	New("StyleLink", { StyleSheet = S }, Gui)
	local A = New("Frame", {}, Gui)
	Frames()
	Is(Styled(A) ~= Red, "a sheet outside the DataModel does not style")
	S.Parent = Gui
	Frames()
	Eq(Styled(A), Red, "in the DataModel")
end)

-- StyleRule.Selector

Case("StyleRule.Selector", "[class]: Matches instances of a GuiObject or UIComponent class", function(Gui)
	Rule(Sheet(Gui), "Frame", { BackgroundColor3 = Red })
	local A = New("Frame", {}, Gui)
	local B = New("ImageLabel", {}, Gui)
	Frames()
	Eq(Styled(A), Red, "Frame")
	Is(Styled(B) ~= Red, "the ImageLabel is not a Frame")
end)

Case("StyleRule.Selector", "[class]: Matches instances of a UIComponent class (\"UICorner\")", function(Gui)
	Rule(Sheet(Gui), "UICorner", { CornerRadius = UDim.new(0, 12) })
	local C = New("UICorner", {}, New("Frame", {}, Gui))
	Frames()
	Eq(Styled(C, "CornerRadius"), UDim.new(0, 12))
end)

Case("StyleRule.Selector", ".[tag]: Matches instances tagged with a CollectionService tag", function(Gui)
	Rule(Sheet(Gui), ".Container", { BackgroundColor3 = Red })
	local A = New("Frame", {}, Gui)
	local B = New("Frame", {}, Gui)
	A:AddTag("Container")
	Frames()
	Eq(Styled(A), Red, "tagged")
	Is(Styled(B) ~= Red, "untagged")
end)

Case("StyleRule.Selector", "#[name]: Matches instances of a specific Instance.Name", function(Gui)
	Rule(Sheet(Gui), "#ModalFrame", { BackgroundColor3 = Red })
	local A = New("Frame", { Name = "ModalFrame" }, Gui)
	local B = New("Frame", { Name = "Other" }, Gui)
	Frames()
	Eq(Styled(A), Red, "named")
	Is(Styled(B) ~= Red, "other name")
end)

Case("StyleRule.Selector", ":[state]: Matches instances currently in a GuiState (\":Hover\")", function(Gui)
	Rule(Sheet(Gui), "TextButton:Hover", { BackgroundColor3 = Red })
	local A = New("TextButton", { Position = UDim2.fromOffset(100, 100), Size = UDim2.fromOffset(100, 50), Text = "", AutoButtonColor = false }, Gui)
	Move(20, 400)
	Frames()
	Is(Styled(A) ~= Red, "not hovered")
	local X, Y = Centre(A)
	Move(X, Y)
	Frames()
	Eq(A.GuiState, Enum.GuiState.Hover, "GuiState")
	Eq(Styled(A), Red, "hovered")
	Move(20, 400)
	Frames()
	Is(Styled(A) ~= Red, "no longer hovered")
end)

Case("StyleRule.Selector", "\".Container > ImageLabel.BlueOnHover\": every ImageLabel that's a child of an instance tagged with Container and is tagged with BlueOnHover", function(Gui)
	Rule(Sheet(Gui), ".Container > ImageLabel.BlueOnHover", { BackgroundColor3 = Blue })
	local Box = New("Frame", {}, Gui)
	Box:AddTag("Container")
	local A = New("ImageLabel", {}, Box)
	A:AddTag("BlueOnHover")
	local B = New("ImageLabel", {}, Box)
	local C = New("ImageLabel", {}, New("Frame", {}, Box))
	C:AddTag("BlueOnHover")
	local D = New("Frame", {}, Box)
	D:AddTag("BlueOnHover")
	Frames()
	Eq(Styled(A), Blue, "child, tagged")
	Is(Styled(B) ~= Blue, "child, untagged")
	Is(Styled(C) ~= Blue, "grandchild")
	Is(Styled(D) ~= Blue, "a Frame, not an ImageLabel")
end)

Case("StyleRule.Selector", ">: Matches instances that are direct children of the previous filter matches", function(Gui)
	Rule(Sheet(Gui), "#Box > .Inventory", { BackgroundColor3 = Red })
	local Box = New("Frame", { Name = "Box" }, Gui)
	local A = New("Frame", {}, Box)
	local B = New("Frame", {}, A)
	A:AddTag("Inventory")
	B:AddTag("Inventory")
	Frames()
	Eq(Styled(A), Red, "child")
	Is(Styled(B) ~= Red, "grandchild")
end)

Case("StyleRule.Selector", ">>: Matches instances that are descendants of the previous filter matches", function(Gui)
	Rule(Sheet(Gui), "#Box >> .BlueOnHover", { BackgroundColor3 = Blue })
	local Box = New("Frame", { Name = "Box" }, Gui)
	local A = New("Frame", {}, Box)
	local B = New("Frame", {}, A)
	local C = New("Frame", {}, Gui)
	for _, Object in { A, B, C } do
		Object:AddTag("BlueOnHover")
	end
	Frames()
	Eq(Styled(A), Blue, "child")
	Eq(Styled(B), Blue, "grandchild")
	Is(Styled(C) ~= Blue, "outside the box")
end)

Case("StyleRule.Selector", ",: Specifies a list of multiple independent selectors for the style rule (\"Frame.TagA, TextLabel.TagA\")", function(Gui)
	Rule(Sheet(Gui), "Frame.TagA, ImageLabel.TagA", { BackgroundColor3 = Red })
	local A = New("Frame", {}, Gui)
	local B = New("ImageLabel", {}, Gui)
	local C = New("ImageButton", {}, Gui)
	for _, Object in { A, B, C } do
		Object:AddTag("TagA")
	end
	Frames()
	Eq(Styled(A), Red, "Frame.TagA")
	Eq(Styled(B), Red, "ImageLabel.TagA")
	Is(Styled(C) ~= Red, "ImageButton")
end)

Case("StyleRule.Selector", "@[StyleQuery name]: Matches instances with child StyleQuery that has IsActive set to true", function(Gui)
	Rule(Sheet(Gui), "@Wide", { BackgroundColor3 = Red })
	local A = New("Frame", { Size = UDim2.fromOffset(200, 100) }, Gui)
	local Q = New("StyleQuery", { Name = "Wide" }, A)
	Q:SetCondition("MinSize", Vector2.new(150, 50))
	local B = New("Frame", { Size = UDim2.fromOffset(100, 100) }, Gui)
	local R = New("StyleQuery", { Name = "Wide" }, B)
	R:SetCondition("MinSize", Vector2.new(150, 50))
	Frames(2)
	Eq(Q.IsActive, true, "A's query")
	Eq(R.IsActive, false, "B's query")
	Eq(Styled(A), Red, "active query")
	Is(Styled(B) ~= Red, "inactive query")
end, { covers = { "StyleQuery.IsActive", "StyleQuery:SetCondition" } })

Case("StyleRule.Selector", "built-in selectors for \"@ReducedMotionEnabledFalse\", \"@ReducedMotionEnabledTrue\" ... can match an instance without a StyleQuery instance", function(Gui)
	local On = GuiService.ReducedMotionEnabled
	local S = Sheet(Gui)
	Rule(S, if On then "#A@ReducedMotionEnabledTrue" else "#A@ReducedMotionEnabledFalse", { BackgroundColor3 = Red })
	Rule(S, if On then "#B@ReducedMotionEnabledFalse" else "#B@ReducedMotionEnabledTrue", { BackgroundColor3 = Red })
	local A = New("Frame", { Name = "A" }, Gui)
	local B = New("Frame", { Name = "B" }, Gui)
	Frames()
	Eq(Styled(A), Red, "the selector that matches GuiService.ReducedMotionEnabled")
	Is(Styled(B) ~= Red, "the other one")
end)

Case("StyleRule.SelectorError", "A read-only string that displays errors from the Selector property such as syntax errors", function(Gui)
	local S = Sheet(Gui)
	local Good = Rule(S, "Frame")
	local Bad = Rule(S, "Frame >")
	Frames()
	Eq(Good.SelectorError, "", "a valid selector")
	Is(type(Bad.SelectorError) == "string" and Bad.SelectorError ~= "", "a syntax error is shown")
	Is(not pcall(function()
		(Good :: any).SelectorError = "x"
	end), "read-only")
end)

-- StyleRule.Priority

Case("StyleRule.Priority", "Higher priority values take precedence over lower", function(Gui)
	local S = Sheet(Gui)
	local High = Rule(S, "Frame", { AnchorPoint = Vector2.new(1, 0) }, 10)
	local Low = Rule(S, "Frame", { AnchorPoint = Vector2.new(0, 1) }, 5)
	local A = New("Frame", {}, Gui)
	Frames()
	Eq(Styled(A, "AnchorPoint"), Vector2.new(1, 0), "priority 10 over 5")
	High.Priority = 1
	Frames()
	Eq(Styled(A, "AnchorPoint"), Vector2.new(0, 1), "priority 5 over 1")
	Eq(Low.Priority, 5)
end)

-- StyleRule properties

Case("StyleRule:SetProperty", "Sets a new property (or modifies an existing property) for the StyleRule", function(Gui)
	local R = Rule(Sheet(Gui), "Frame")
	local A = New("Frame", {}, Gui)
	R:SetProperty("BackgroundColor3", Red)
	Frames()
	Eq(R:GetProperty("BackgroundColor3"), Red, "GetProperty")
	Eq(Styled(A), Red, "styled")
	R:SetProperty("BackgroundColor3", Blue)
	Frames()
	Eq(R:GetProperty("BackgroundColor3"), Blue, "modified")
	Eq(Styled(A), Blue, "styled after the change")
end, { covers = { "StyleRule:GetProperty" } })

Case("StyleRule:SetProperty", "Attempts to assign invalid property names such as \"AnchorPt\" or \"BkColor\" will silently fail. Type mismatches such as UDim2 for BackgroundColor3 will also fail", function(Gui)
	local R = Rule(Sheet(Gui), "Frame")
	local A = New("Frame", {}, Gui)
	Is(pcall(function()
		R:SetProperty("BkColor", Red)
	end), "an invalid name does not throw")
	pcall(function()
		R:SetProperty("BackgroundColor3", UDim2.fromOffset(1, 1))
	end)
	Frames()
	Is(typeof(Styled(A)) == "Color3", "the mismatch is not applied")
end)

Case("StyleRule:SetProperty", "you can assign tokens as property values through the $ prefix", function(Gui)
	local S = Sheet(Gui)
	S:SetAttribute("MainBackgroundColor", Green)
	local R = Rule(S, "Frame")
	R:SetProperty("BackgroundColor3", "$MainBackgroundColor")
	local A = New("Frame", {}, Gui)
	Frames()
	Eq(Styled(A), Green)
end)

Case("StyleRule:SetProperties", "lets you declare and set multiple properties of the StyleRule at once", function(Gui)
	local R = Rule(Sheet(Gui), "Frame")
	R:SetProperties({ AnchorPoint = Vector2.new(0.5, 0), BackgroundColor3 = Color3.new(1, 0, 0.25) })
	local A = New("Frame", {}, Gui)
	Frames()
	local Props = R:GetProperties()
	Eq(Props.AnchorPoint, Vector2.new(0.5, 0), "GetProperties AnchorPoint")
	Eq(Props.BackgroundColor3, Color3.new(1, 0, 0.25), "GetProperties BackgroundColor3")
	Eq(Styled(A, "AnchorPoint"), Vector2.new(0.5, 0), "styled AnchorPoint")
	Eq(Styled(A), Color3.new(1, 0, 0.25), "styled BackgroundColor3")
end, { covers = { "StyleRule:GetProperties" } })

Case("StyleRule:SetProperties", "Attempts to assign invalid property names such as \"AnchorPt\" or \"BkColor\" will silently fail", function(Gui)
	local R = Rule(Sheet(Gui), "Frame")
	Is(pcall(function()
		R:SetProperties({ AnchorPt = Vector2.one, BackgroundColor3 = Red })
	end), "no error")
	Eq(R:GetProperties().BackgroundColor3, Red, "the valid one is set")
end)

-- StyleRule transitions

Case("StyleRule:SetPropertyTransition", "Sets or clears the transition for a single property; GetPropertyTransitions: each key is a property name and each value is a TweenInfo", function(Gui)
	local R = Rule(Sheet(Gui), "Frame")
	R:SetPropertyTransition("BackgroundColor3", TweenInfo.new(0.5))
	local Got = R:GetPropertyTransitions().BackgroundColor3
	Is(typeof(Got) == "TweenInfo", "a TweenInfo")
	Near(Got.Time, 0.5, "Time")
	R:SetPropertyTransition("BackgroundColor3", nil)
	Eq(R:GetPropertyTransitions().BackgroundColor3, nil, "nil removes the transition")
end, { covers = { "StyleRule:GetPropertyTransitions" } })

Case("StyleRule:SetPropertyTransition", "When a transition is set for a property, any change to that property's styled value will be animated over time instead of applied immediately", function(Gui)
	local R = Rule(Sheet(Gui), "Frame", { BackgroundTransparency = 0 })
	local A = New("Frame", {}, Gui)
	Frames()
	Eq(Styled(A, "BackgroundTransparency"), 0, "before")
	R:SetPropertyTransition("BackgroundTransparency", TweenInfo.new(1, Enum.EasingStyle.Linear))
	R:SetProperty("BackgroundTransparency", 1)
	Frames(30)
	Near(Styled(A, "BackgroundTransparency"), 0.5, "halfway through a 1 s linear transition", 0.1)
	Frames(40)
	Near(Styled(A, "BackgroundTransparency"), 1, "after it")
end)

Case("StyleRule:SetPropertyTransitions", "Calling this method replaces all existing transitions on the StyleRule with the provided set", function(Gui)
	local R = Rule(Sheet(Gui), "Frame")
	R:SetPropertyTransition("BackgroundColor3", TweenInfo.new(0.5))
	R:SetPropertyTransitions({ Size = TweenInfo.new(0.25), Rotation = TweenInfo.new(2) })
	local Got = R:GetPropertyTransitions()
	Eq(Got.BackgroundColor3, nil, "replaced")
	Near(Got.Size.Time, 0.25, "Size")
	Near(Got.Rotation.Time, 2, "Rotation")
end, { covers = { "StyleRule:GetPropertyTransitions" } })

Case("StyleRule:SetDefaultPropertyTransition", "This is equivalent to calling SetPropertyTransition() with \"*\" as the property name; GetDefaultPropertyTransition: equivalent to reading GetPropertyTransitions() at key \"*\", or nil if no default transition is set", function(Gui)
	local R = Rule(Sheet(Gui), "Frame")
	Eq(R:GetDefaultPropertyTransition(), nil, "none set")
	R:SetDefaultPropertyTransition(TweenInfo.new(0.75))
	Near(R:GetDefaultPropertyTransition().Time, 0.75, "default")
	Near(R:GetPropertyTransitions()["*"].Time, 0.75, "at key *")
	R:SetPropertyTransition("*", TweenInfo.new(0.3))
	Near(R:GetDefaultPropertyTransition().Time, 0.3, "set through *")
	R:SetDefaultPropertyTransition(nil)
	Eq(R:GetDefaultPropertyTransition(), nil, "nil removes the default transition")
end, { covers = { "StyleRule:GetDefaultPropertyTransition", "StyleRule:SetPropertyTransition", "StyleRule:GetPropertyTransitions" } })

Case("StyleRule:SetDefaultPropertyTransition", "a default transition that applies to all properties of the StyleRule that don't have an explicit transition set", function(Gui)
	local R = Rule(Sheet(Gui), "Frame", { BackgroundTransparency = 0 })
	local A = New("Frame", {}, Gui)
	Frames()
	R:SetDefaultPropertyTransition(TweenInfo.new(1, Enum.EasingStyle.Linear))
	R:SetProperty("BackgroundTransparency", 1)
	Frames(30)
	Near(Styled(A, "BackgroundTransparency"), 0.5, "halfway", 0.1)
end)

Case("StyleRule:SetDefaultPropertyTransition", "A per-property transition set via SetPropertyTransition() takes precedence over the default transition for that property", function(Gui)
	local R = Rule(Sheet(Gui), "Frame", { BackgroundTransparency = 0 })
	local A = New("Frame", {}, Gui)
	Frames()
	R:SetDefaultPropertyTransition(TweenInfo.new(10, Enum.EasingStyle.Linear))
	R:SetPropertyTransition("BackgroundTransparency", TweenInfo.new(1, Enum.EasingStyle.Linear))
	R:SetProperty("BackgroundTransparency", 1)
	Frames(30)
	Near(Styled(A, "BackgroundTransparency"), 0.5, "the 1 s transition, not the 10 s one", 0.1)
end, { covers = { "StyleRule:SetPropertyTransition" } })

-- StyleBase

Case("StyleBase:InsertStyleRule", "Inserts a new StyleRule so that its Priority is greater than all previous StyleRules. If priority is specified, sets the new rule's Priority to the specified value", function()
	local function Inserted(Before, Own)
		local S = Instance.new("StyleSheet")
		for _, Priority in Before do
			local R = Instance.new("StyleRule")
			R.Selector = "Frame"
			S:InsertStyleRule(R, Priority)
			Eq(R.Priority, Priority, "given priority " .. Priority)
		end
		local R = Instance.new("StyleRule")
		R.Selector = "Frame"
		if Own then
			R.Priority = Own
		end
		S:InsertStyleRule(R)
		local Rules = S:GetStyleRules()
		Eq(#Rules, #Before + 1, "every rule in GetStyleRules")
		Is(Has(Rules, R), "the inserted one in GetStyleRules")
		return R.Priority
	end
	Eq(Inserted({}), 0, "into an empty sheet")
	Eq(Inserted({ 7 }), 0, "after a rule of 7")
	Eq(Inserted({ 50, 2 }), 0, "after rules of 50 and 2")
	Eq(Inserted({ -3 }), 0, "after a rule of -3")
	Eq(Inserted({ 7 }, 4), 4, "a rule with a Priority of its own keeps it")
end, { covers = { "StyleBase:GetStyleRules", "StyleRule.Priority" }, studio = "a rule inserted without a priority gets Priority 0, also after rules of 7, of 50 and 2 and of -3, and one with a Priority of its own keeps it, recording ui-style/insert-rule-conditions" })

Case("StyleBase:InsertStyleRule", "the inserted rule's Priority is greater than all previous StyleRules, so its properties take precedence", function(Gui)
	local S = Sheet(Gui)
	Rule(S, "Frame", { BackgroundColor3 = Red }, 50)
	local B = Instance.new("StyleRule")
	B.Selector = "Frame"
	B:SetProperty("BackgroundColor3", Blue)
	S:InsertStyleRule(B)
	local A = New("Frame", {}, Gui)
	Frames()
	Eq(B.Priority, 0, "the inserted rule's Priority")
	Eq(Styled(A), Red, "the earlier priority-50 rule's colour")
end, { covers = { "StyleRule.Priority" }, studio = "a rule inserted without a priority gets Priority 0, recording ui-style/insert-rule-conditions, and of two rules the higher Priority's colour applies (P1: 10 over 5), recording ui-style/style-priority-derive; so the earlier priority-50 rule's colour applies" })

Case("StyleBase:GetStyleRules", "Returns an array of associated StyleRules", function(Gui)
	local S = Sheet(Gui)
	local A = Rule(S, "Frame")
	local B = Rule(S, "TextLabel")
	local Rules = S:GetStyleRules()
	Eq(#Rules, 2, "count")
	Is(Has(Rules, A) and Has(Rules, B), "both rules")
	for _, R in Rules do
		Is(R:IsA("StyleRule"), "each is a StyleRule")
	end
end)

Case("StyleBase:SetStyleRules", "lets you declare and set multiple StyleRules at once", function(Gui)
	local S = Sheet(Gui)
	local A, B = Instance.new("StyleRule"), Instance.new("StyleRule")
	A.Selector = "Frame"
	A:SetProperty("BackgroundColor3", Red)
	B.Selector = "ImageLabel"
	B:SetProperty("BackgroundColor3", Blue)
	S:SetStyleRules({ A, B })
	local Rules = S:GetStyleRules()
	Eq(#Rules, 2, "count")
	Is(Has(Rules, A) and Has(Rules, B), "both rules")
	local F, I = New("Frame", {}, Gui), New("ImageLabel", {}, Gui)
	Frames()
	Eq(Styled(F), Red, "Frame")
	Eq(Styled(I), Blue, "ImageLabel")
end, { covers = { "StyleBase:GetStyleRules" } })

Case("StyleBase.StyleRulesChanged", "Fires when one or more StyleRules is explicitly changed on the connected StyleSheet or StyleRule, for example when InsertStyleRule() is called", function(Gui)
	local S = Sheet(Gui)
	local Fired = Log(S.StyleRulesChanged, {})
	local A = Instance.new("StyleRule")
	A.Selector = "Frame"
	S:InsertStyleRule(A)
	Frames()
	Is(#Fired >= 1, "the sheet's event fired")
	local Nested = Log(A.StyleRulesChanged, {})
	local B = Instance.new("StyleRule")
	B.Selector = "::UICorner"
	A:InsertStyleRule(B)
	Frames()
	Is(#Nested >= 1, "the rule's event fired")
end, { covers = { "StyleBase:InsertStyleRule" } })

Case("StyleBase:GetStyleRules", "The base class for StyleSheet and StyleRule. Holds a list of child StyleRules (a StyleRule holds rules too)", function(Gui)
	local S = Sheet(Gui)
	local A = Rule(S, "#Box")
	local B = Instance.new("StyleRule")
	B.Selector = "::UICorner"
	B:SetProperty("CornerRadius", UDim.new(0, 9))
	A:InsertStyleRule(B)
	local Rules = A:GetStyleRules()
	Eq(#Rules, 1, "the rule holds one rule")
	Eq(Rules[1], B)
end, { covers = { "StyleBase:InsertStyleRule" } })

-- StyleSheet derives

Case("StyleSheet:SetDerives", "Sets the StyleSheet to derive StyleRules and token definitions from one or more other StyleSheets. This method spawns the appropriate StyleDerive instances", function(Gui)
	local Base = New("StyleSheet", { Name = "Base" }, Gui)
	Rule(Base, "Frame", { BackgroundColor3 = Red })
	local Tokens = New("StyleSheet", { Name = "Tokens" }, Gui)
	Tokens:SetAttribute("Turn", 15)
	local S = Sheet(Gui)
	Rule(S, "Frame", { Rotation = "$Turn" })
	S:SetDerives({ Base, Tokens })
	local A = New("Frame", {}, Gui)
	Frames()
	local Derives = S:GetDerives()
	Eq(#Derives, 2, "GetDerives count")
	Is(Has(Derives, Base) and Has(Derives, Tokens), "GetDerives lists both sheets")
	local Spawned = {}
	for _, Child in S:GetChildren() do
		if Child:IsA("StyleDerive") then
			table.insert(Spawned, Child.StyleSheet)
		end
	end
	Eq(#Spawned, 2, "StyleDerive children")
	Is(Has(Spawned, Base) and Has(Spawned, Tokens), "one StyleDerive per sheet")
	Eq(Styled(A), Red, "a derived rule")
	Near(Styled(A, "Rotation"), 15, "a derived token")
end, { covers = { "StyleSheet:GetDerives", "StyleDerive.StyleSheet" } })

Case("StyleSheet:GetDerives", "Returns an array of other StyleSheets from which the StyleSheet is deriving StyleRules and token definitions", function(Gui)
	local Base = New("StyleSheet", {}, Gui)
	local S = Sheet(Gui)
	Eq(#S:GetDerives(), 0, "none")
	New("StyleDerive", { StyleSheet = Base }, S)
	local Derives = S:GetDerives()
	Eq(#Derives, 1, "one StyleDerive")
	Eq(Derives[1], Base)
end, { covers = { "StyleDerive.StyleSheet" } })

-- StyleDerive

Case("StyleDerive.StyleSheet", "The StyleSheet from which the parent StyleSheet inherits StyleRules and token definitions (changing it switches the theme)", function(Gui)
	local Light = New("StyleSheet", {}, Gui)
	Light:SetAttribute("Background", Color3.new(0.9, 0.9, 0.9))
	local Dark = New("StyleSheet", {}, Gui)
	Dark:SetAttribute("Background", Color3.new(0.2, 0.2, 0.2))
	local S = Sheet(Gui)
	Rule(S, "Frame", { BackgroundColor3 = "$Background" })
	local D = New("StyleDerive", { StyleSheet = Light }, S)
	local A = New("Frame", {}, Gui)
	Frames()
	Eq(Styled(A), Color3.new(0.9, 0.9, 0.9), "light")
	D.StyleSheet = Dark
	Frames()
	Eq(Styled(A), Color3.new(0.2, 0.2, 0.2), "dark")
end)

Case("StyleDerive.Priority", "Higher priority takes precedence over lower: its StyleRules and tokens take precedence over the same StyleRules and tokens inherited through lower-priority StyleDerives", function(Gui)
	local SheetA = New("StyleSheet", {}, Gui)
	Rule(SheetA, "Frame", { BackgroundColor3 = Red })
	SheetA:SetAttribute("Turn", 10)
	local SheetB = New("StyleSheet", {}, Gui)
	Rule(SheetB, "Frame", { BackgroundColor3 = Blue })
	SheetB:SetAttribute("Turn", 20)
	local S = Sheet(Gui)
	Rule(S, "ImageLabel", { Rotation = "$Turn" })
	local DA = New("StyleDerive", { StyleSheet = SheetA, Priority = 10 }, S)
	New("StyleDerive", { StyleSheet = SheetB, Priority = 5 }, S)
	local F, I = New("Frame", {}, Gui), New("ImageLabel", {}, Gui)
	Frames()
	Eq(Styled(F), Red, "rule through priority 10")
	Near(Styled(I, "Rotation"), 10, "token through priority 10")
	DA.Priority = 1
	Frames()
	Eq(Styled(F), Blue, "rule through priority 5 over 1")
	Near(Styled(I, "Rotation"), 20, "token through priority 5 over 1")
end)

-- StyleQuery

Case("StyleQuery:SetCondition", "Sets a new condition (or modifies an existing condition) for the StyleQuery; GetCondition returns the value of a specific condition", function(Gui)
	local Q = New("StyleQuery", {}, New("Frame", {}, Gui))
	Q:SetCondition("MinSize", Vector2.new(100, 0))
	Eq(Q:GetCondition("MinSize"), Vector2.new(100, 0), "set")
	Q:SetCondition("MinSize", Vector2.new(50, 20))
	Eq(Q:GetCondition("MinSize"), Vector2.new(50, 20), "modified")
end, { covers = { "StyleQuery:GetCondition" } })

Case("StyleQuery:SetCondition", "Attempts to assign invalid condition names such as \"Size\" or \"Input\" will silently fail", function(Gui)
	local Q = New("StyleQuery", {}, New("Frame", {}, Gui))
	Is(pcall(function()
		Q:SetCondition("Size", Vector2.new(1, 1))
		Q:SetCondition("Input", Enum.PreferredInput.Touch)
	end), "an invalid name does not throw")
	local Got = Q:GetConditions()
	Eq(Got.Size, nil, "no Size")
	Eq(Got.Input, nil, "no Input")
end, { covers = { "StyleQuery:GetConditions" } })

Case("StyleQuery:SetCondition", "Type mismatches such as UDim2 for MaxSize or string for ReducedMotionEnabled will also fail", function(Gui)
	-- (a 100 x 100 frame's query: a 1 x 1 MaxSize or a MinSize of 500 would make it inactive if it counted)
	local Wrong = {
		{ "MaxSize", UDim2.fromOffset(1, 1) },
		{ "MaxSize", UDim2.fromOffset(500, 500) },
		{ "MinSize", 500 },
		{ "ReducedMotionEnabled", "yes" },
		{ "ReducedMotionEnabled", "no" },
		{ "AspectRatioRange", 2 },
		{ "PreferredInput", Enum.PreferredTextSize.Large },
	}
	for _, Holding in { false, true } do
		for _, Each in Wrong do
			local Name, Value = Each[1], Each[2]
			local What = Name .. " = " .. tostring(Value) .. (if Holding then ", beside a MinSize that holds" else "")
			local Box = New("Frame", { Size = UDim2.fromOffset(100, 100) }, Gui)
			local Q = New("StyleQuery", {}, Box)
			if Holding then
				Q:SetCondition("MinSize", Vector2.new(10, 10))
			end
			Is(pcall(function()
				Q:SetCondition(Name, Value)
			end), What .. ": no error")
			Eq(Q:GetCondition(Name), Value, What .. ": kept as given")
			Frames()
			Eq(Q.IsActive, true, What .. ": it counts for nothing")
			Box:Destroy()
		end
	end
end, { covers = { "StyleQuery:GetConditions" }, studio = "SetCondition keeps a value of another type, with no error, and it counts for nothing: a 100 x 100 frame's query with a UDim2 MaxSize of 1 x 1, a MinSize of 500 or a string ReducedMotionEnabled stays active, alone or beside a MinSize that holds, recording ui-style/condition-mismatch/2026-12-19-073605-3cbccd-auto" })

Case("StyleQuery:SetConditions", "lets you declare and set multiple conditions of the StyleQuery at once; GetConditions returns a dictionary of the conditions set", function(Gui)
	local Q = New("StyleQuery", {}, New("Frame", {}, Gui))
	Q:SetConditions({ MinSize = Vector2.new(10, 20), MaxSize = Vector2.new(300, 400) })
	local Got = Q:GetConditions()
	Eq(Got.MinSize, Vector2.new(10, 20), "MinSize")
	Eq(Got.MaxSize, Vector2.new(300, 400), "MaxSize")
	Eq(Q:GetCondition("MaxSize"), Vector2.new(300, 400), "GetCondition")
end, { covers = { "StyleQuery:GetConditions", "StyleQuery:GetCondition" } })

Case("StyleQuery:SetConditions", "Attempts to assign invalid condition names such as \"Size\" or \"Input\" will silently fail", function(Gui)
	local Q = New("StyleQuery", {}, New("Frame", {}, Gui))
	Is(pcall(function()
		Q:SetConditions({ Input = Enum.PreferredInput.Touch, MinSize = Vector2.new(5, 5) })
	end), "no error")
	local Got = Q:GetConditions()
	Eq(Got.Input, nil, "Input")
	Eq(Got.MinSize, Vector2.new(5, 5), "the valid one is set")
end, { covers = { "StyleQuery:GetConditions" } })

-- A 200 x 100 frame with a StyleQuery holding Conditions; returns the query's IsActive
local function Active(Gui, Conditions)
	local Box = New("Frame", { Size = UDim2.fromOffset(200, 100) }, Gui)
	local Q = New("StyleQuery", {}, Box)
	Q:SetConditions(Conditions)
	Frames()
	local On = Q.IsActive
	Box:Destroy()
	return On
end

Case("StyleQuery.IsActive", "MinSize: Evaluates to true if the parent AbsoluteSize is greater than or equal to MinSize", function(Gui)
	Eq(Active(Gui, { MinSize = Vector2.new(200, 100) }), true, "equal")
	Eq(Active(Gui, { MinSize = Vector2.new(100, 50) }), true, "greater")
	Eq(Active(Gui, { MinSize = Vector2.new(300, 200) }), false, "smaller")
end)

Case("StyleQuery.IsActive", "MaxSize: Evaluates to true if the parent AbsoluteSize is less than MaxSize", function(Gui)
	Eq(Active(Gui, { MaxSize = Vector2.new(201, 101) }), true, "less")
	Eq(Active(Gui, { MaxSize = Vector2.new(200, 100) }), false, "equal is not less")
	Eq(Active(Gui, { MaxSize = Vector2.new(100, 50) }), false, "greater")
end)

Case("StyleQuery.IsActive", "AspectRatioRange: true if the parent width-to-height ratio of AbsoluteSize is greater than or equal to AspectRatioRange.Min and less than AspectRatioRange.Max", function(Gui)
	Eq(Active(Gui, { AspectRatioRange = NumberRange.new(2, 3) }), true, "ratio 2 at Min")
	Eq(Active(Gui, { AspectRatioRange = NumberRange.new(1, 2) }), false, "ratio 2 at Max")
	Eq(Active(Gui, { AspectRatioRange = NumberRange.new(2.5, 3) }), false, "below Min")
end)

Case("StyleQuery.IsActive", "if a StyleQuery has two conditions and both of these conditions are true, the parent of the StyleQuery will match", function(Gui)
	Eq(Active(Gui, { MinSize = Vector2.new(100, 50), MaxSize = Vector2.new(300, 200) }), true, "both true")
	Eq(Active(Gui, { MinSize = Vector2.new(100, 50), MaxSize = Vector2.new(150, 200) }), false, "one false")
end)

Case("StyleQuery.IsActive", "ReducedMotionEnabled: Evaluates to true if ReducedMotionEnabled matches GuiService.ReducedMotionEnabled", function(Gui)
	local On = GuiService.ReducedMotionEnabled
	Eq(Active(Gui, { ReducedMotionEnabled = On }), true, "matches")
	Eq(Active(Gui, { ReducedMotionEnabled = not On }), false, "differs")
end)

Case("StyleQuery.IsActive", "PreferredInput: Evaluates to true if PreferredInput matches UserInputService.PreferredInput", function(Gui)
	local Now = UserInputService.PreferredInput
	local Other = if Now == Enum.PreferredInput.Touch then Enum.PreferredInput.Gamepad else Enum.PreferredInput.Touch
	Eq(Active(Gui, { PreferredInput = Now }), true, "matches")
	Eq(Active(Gui, { PreferredInput = Other }), false, "differs")
end)

Case("StyleQuery.IsActive", "PreferredTextSize: Evaluates to true if PreferredTextSize matches GuiService.PreferredTextSize", function(Gui)
	local Now = GuiService.PreferredTextSize
	local Other = if Now == Enum.PreferredTextSize.Largest then Enum.PreferredTextSize.Medium else Enum.PreferredTextSize.Largest
	Eq(Active(Gui, { PreferredTextSize = Now }), true, "matches")
	Eq(Active(Gui, { PreferredTextSize = Other }), false, "differs")
end)

Case("StyleQuery.IsActive", "ViewportDisplaySize: Evaluates to true if ViewportDisplaySize matches GuiService.ViewportDisplaySize", function(Gui)
	local Now = GuiService.ViewportDisplaySize
	local Other = if Now == Enum.DisplaySize.Small then Enum.DisplaySize.Large else Enum.DisplaySize.Small
	Eq(Active(Gui, { ViewportDisplaySize = Now }), true, "matches")
	Eq(Active(Gui, { ViewportDisplaySize = Other }), false, "differs")
end)

Case("StyleQuery.IsActive", "MinSize follows the parent's AbsoluteSize as it changes", function(Gui)
	local Box = New("Frame", { Size = UDim2.fromOffset(100, 100) }, Gui)
	local Q = New("StyleQuery", {}, Box)
	Q:SetCondition("MinSize", Vector2.new(150, 0))
	Frames()
	Eq(Q.IsActive, false, "100 wide")
	Box.Size = UDim2.fromOffset(200, 100)
	Frames()
	Eq(Q.IsActive, true, "200 wide")
	Is(not pcall(function()
		(Q :: any).IsActive = false
	end), "read-only")
end)
