--!nocheck
-- The story host, which native/src/engine/story.rs loads with the engine's shared globals. In Luau so that the
-- story gui is built through script-visible property assignments.

local Host = {}

-- MakeStoryGui: the ScreenGui and target frame a story mounts into, in Container (story.rs story_container).
function Host.MakeStoryGui(Margin, TargetWidth, TargetHeight, Container)
	local Gui = Instance.new("ScreenGui")
	Gui.Name = "RInterfaceStory"
	Gui.IgnoreGuiInset = true
	Gui.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
	Gui.ResetOnSpawn = false

	local Target = Instance.new("Frame")
	Target.Name = "StoryTarget"
	Target.Size = if Margin > 0 then UDim2.fromOffset(TargetWidth, TargetHeight) else UDim2.fromScale(1, 1)
	Target.Position = UDim2.fromOffset(Margin, Margin)
	Target.BackgroundTransparency = 1
	Target.BorderSizePixel = 0
	Target.Parent = Gui

	Gui.Parent = Container
	return Gui, Target
end

-- UI Labs control conversion: every control becomes a vide source holding its default value.
local function ConvertControls(Controls, MakeSource)
	local Result = {}
	if type(Controls) ~= "table" then
		return Result
	end
	for Key, Control in Controls do
		local Value = Control
		if type(Control) == "table" then
			if Control.EntryType == "ControlGroup" then
				Result[Key] = ConvertControls(Control.Controls, MakeSource)
				continue
			elseif Control.EntryType == "Control" then
				Value = Control.ControlValue
				if Control.Type == "Choose" and type(Control.List) == "table" and Value == nil then
					Value = Control.List[1]
				end
			elseif #Control > 0 then
				Value = Control[1]
			end
		end
		Result[Key] = MakeSource(Value)
	end
	return Result
end

-- UI Labs controls (runtime/session.luau): a JSON-friendly description of each control and a
-- setter by path

local function DescribeValue(Value)
	local Kind = typeof(Value)
	if Kind == "boolean" or Kind == "number" or Kind == "string" then
		return Kind, Value
	elseif Kind == "Color3" then
		return "color", { Value.R, Value.G, Value.B }
	elseif Kind == "EnumItem" then
		return "enum", tostring(Value)
	elseif Kind == "Instance" then
		return "object", Value:GetFullName()
	end
	return "other", tostring(Value)
end

local function DescribeControls(Specs, Prefix, Out)
	if type(Specs) ~= "table" then
		return
	end
	local Keys = {}
	for Key in Specs do
		table.insert(Keys, Key)
	end
	table.sort(Keys, function(A, B)
		return tostring(A) < tostring(B)
	end)
	for _, Key in Keys do
		local Spec = Specs[Key]
		local Path = table.clone(Prefix)
		table.insert(Path, tostring(Key))
		if type(Spec) == "table" and Spec.EntryType == "ControlGroup" then
			DescribeControls(Spec.Controls, Path, Out)
			continue
		end
		local Entry = { path = Path }
		if type(Spec) == "table" and Spec.EntryType == "Control" then
			Entry.kind, Entry.value = DescribeValue(Spec.ControlValue)
			Entry.control = Spec.Type
			Entry.min = Spec.Min
			Entry.max = Spec.Max
			Entry.step = Spec.Step
			if type(Spec.List) == "table" then
				Host.DescribeList(Entry, Spec)
			elseif Spec.Type == "Object" then
				Entry.kind = "object"
				if Spec.ControlValue == nil then
					Entry.value = ""
				end
			end
		elseif type(Spec) == "table" and #Spec > 0 then
			Entry.kind = "choose"
			Entry.options = {}
			for _, Option in Spec do
				local _, Described = DescribeValue(Option)
				table.insert(Entry.options, Described)
			end
			Entry.value = Entry.options[1]
		else
			Entry.kind, Entry.value = DescribeValue(Spec)
		end
		table.insert(Out, Entry)
	end
end

local function FindControl(Controls, Specs, Path)
	local Source, Spec = Controls, Specs
	for _, Key in Path do
		if type(Source) ~= "table" then
			return nil, nil
		end
		Source = Source[Key]
		if type(Spec) == "table" then
			local Next = Spec[Key]
			if type(Next) == "table" and Next.EntryType == "ControlGroup" then
				Next = Next.Controls
			end
			Spec = Next
		end
	end
	return Source, Spec
end

-- Convert a JSON value back to the control's Luau type.
local function ControlValue(Spec, Value)
	local Descriptor = type(Spec) == "table" and Spec.EntryType == "Control"
	local Current = if Descriptor then Spec.ControlValue else Spec
	local List = if Descriptor then Spec.List elseif type(Spec) == "table" and #Spec > 0 then Spec else nil
	if type(List) == "table" then
		return Host.ListValue(Spec, List, Value)
	end
	if (Descriptor and Spec.Type == "Object") or typeof(Current) == "Instance" then
		return Host.ObjectValue(Value)
	end
	if (typeof(Current) == "Color3" or (Descriptor and (Spec.Type == "Color" or Spec.Type == "Color3"))) and type(Value) == "table" then
		return Color3.new(Value[1], Value[2], Value[3])
	end
	return Value
end

-- Session.DescribeControls: the ready reply's control list
function Host.DescribeControls(Specs)
	local Out = {}
	DescribeControls(Specs, {}, Out)
	return Out
end

-- A session's control change (the "control" command, and "control" events of a frame):
-- `Strict` raises for a path without a settable source, as the command does; events skip it.
function Host.SetControl(Controls, Specs, Path, Value, Strict)
	local Source, Spec = FindControl(Controls, Specs, Path or {})
	if type(Source) ~= "function" and type(Source) ~= "table" then
		if Strict then
			error(`no control at {table.concat(Path or {}, ".")}`, 0)
		end
		return
	end
	Source(ControlValue(Spec, Value))
end

-- Session.ApplyControls: `--controls` of a one-shot render ({"Path.To.Control": value}, decoded),
-- applied to the story's control sources before it mounts. Unknown paths are an error.
local function ApplyControls(Controls, Specs, Decoded)
	for PathText, Value in Decoded do
		local Path = string.split(PathText, ".")
		local Source, ControlSpec = FindControl(Controls, Specs, Path)
		local Converted = ControlValue(ControlSpec, Value)
		if type(Source) == "function" or (type(Source) == "table" and getmetatable(Source) ~= nil) then
			Source(Converted)
		elseif Source ~= nil or ControlSpec ~= nil then
			-- Plain values (stories without vide sources) are replaced in place
			local Parent = FindControl(Controls, Specs, { table.unpack(Path, 1, #Path - 1) })
			Parent[Path[#Path]] = Converted
		else
			error(`--controls: no control at {PathText}`, 0)
		end
	end
end

-- MountStory: mounts a loaded story (or module) into the target. `State.Controls` (decoded
-- --controls) is applied before the mount; the story's control sources and definitions are
-- kept in State.StoryControls / State.StoryControlSpecs for live sessions.
-- An entry of a group always uses its Flipbook renderer, and so does every table with a `story` but a UI Labs Vide
-- story: one that names no UI library is Flipbook's story without packages. (The UI Labs plugin mounts no such table:
-- DefineStoryLibrary in src/UI/StoryPreview/PreviewController/StoryCheck/LibraryDefine.ts lines 190-251,
-- github.com/PepeElToro41/ui-labs at 1e8f45f, wants a library or `render`.)
-- `r-interface compare` runs this file in Studio too (cli/compare.mjs MOUNT_LUAU), so a story mounts there as it does here;
-- it calls what MountStory returns, when that is a function, to take the story down.
function Host.MountStory(Story, Target, IsModule, State)
	local Selected, Key = Host.SelectEntry(Story, State)
	if Key ~= nil then
		return Host.MountRendered(Selected, Target, State, Key)
	elseif IsModule and not Host.IsStoryTable(Story) then
		local Result = if type(Story) == "function" then Story(Target, table.unpack(Host.ModuleArguments(State))) else Story
		if typeof(Result) == "Instance" and Result.Parent == nil then
			Result.Parent = Target
		end
		return nil
	elseif type(Story) == "table" and Story.vide ~= nil and type(Story.story) == "function" then
		local Vide, Component = Story.vide, Host.MappedStory(Story, State)
		local Controls = ConvertControls(Story.controls, Vide.source)
		if State.Controls ~= nil then
			ApplyControls(Controls, Story.controls, State.Controls)
		end
		local Props = { controls = Controls, target = Target, converted = Story.controls }
		State.StoryControls, State.StoryControlSpecs = Controls, Story.controls
		return Vide.mount(function()
			return Component(Props)
		end, Target)
	elseif type(Story) == "table" and Story.story ~= nil then
		return Host.MountRendered(Story, Target, State)
	elseif type(Story) == "table" and Story.render then
		return Host.MountGeneric(Story, Target, State)
	elseif type(Story) == "function" then
		local Mapped, Unmount = Host.MountHoarcekat(Story, Target, State)
		return if Mapped then Unmount else Story(Target)
	else
		error("unsupported story format (expected UI Labs table with story, or a function)", 0)
	end
end

-- The require + mount of main.luau: a story whose require yields mounts when it finishes.
function Host.LoadAndMount(Require, Module, Target, IsModule, BeginMount, State)
	local Loaded = Require(Module)
	if State.RequireYielded then
		BeginMount()
		Host.MountStory(Loaded, Target, IsModule, State)
	end
	return Loaded
end

-- Engine.ClientGuiMount (main.luau, r-interface.json clientGui): requires the ModuleScript at `ModulePath`
-- (dot-separated from game) and calls its Mount(), once, when an edit-mode story first reaches the
-- client's PlayerGui (lua/globals.rs missing_child).
function Host.ClientGuiMount(ModulePath, Require, Warn)
	local Current = game
	for Name in string.gmatch(ModulePath, "[^%.]+") do
		Current = Current and Current:FindFirstChild(Name)
	end
	if not Current then
		Warn(`r-interface.json clientGui: {ModulePath} not found`)
		return
	end
	local Mounted, Error = pcall(function()
		local ClientGui = Require(Current)
		if type(ClientGui) == "table" and type(ClientGui.Mount) == "function" then
			ClientGui.Mount()
		end
	end)
	if not Mounted then
		Warn(`r-interface.json clientGui {ModulePath}: {Error}`)
	end
end

function Host.DescribeList(Entry, Spec)
	local Many = Spec.Type == "Check" or Spec.Type == "MultiSelect"
	Entry.kind = if Many then "multi" else "choose"
	Entry.options = {}
	for _, Option in Spec.List do
		local _, Described = DescribeValue(Option)
		table.insert(Entry.options, Described)
	end
	if Many then
		Entry.value = {}
		for _, Item in Spec.ControlValue do
			local Index = table.find(Spec.List, Item)
			if Index then
				table.insert(Entry.value, Index)
			end
		end
	elseif Spec.ControlValue == nil then
		Entry.value = Entry.options[1]
	end
end

-- Object controls hold Instances. Resolve an absolute path in this run's mounted tree, without yielding.
function Host.ObjectValue(Path)
	if type(Path) ~= "string" then
		error("Object control needs an instance path", 0)
	end
	local Object = game
	for Index, Name in string.split(Path, ".") do
		if Index == 1 and Name == "game" then
			continue
		end
		Object = Object:FindFirstChild(Name)
		if not Object then
			error("Object control: no instance at " .. Path, 0)
		end
	end
	return Object
end

-- Keep the option itself (an enum, Instance, DateTime, etc.), not its JSON label.
local function Choice(List, Value)
	if type(Value) == "number" and List[Value] ~= nil then
		return List[Value]
	end
	for _, Option in List do
		local _, Described = DescribeValue(Option)
		if Option == Value or tostring(Described) == Value then
			return Option
		end
		if typeof(Option) == "Color3" and type(Value) == "table" and Option == Color3.new(Value[1], Value[2], Value[3]) then
			return Option
		end
	end
	return Value
end

function Host.ListValue(Spec, List, Value)
	if Spec.Type ~= "Check" and Spec.Type ~= "MultiSelect" then
		return Choice(List, Value)
	end
	if type(Value) ~= "table" then
		error(Spec.Type .. " control needs a list of choices", 0)
	end
	local Selected = {}
	for _, Item in Value do
		table.insert(Selected, Choice(List, Item))
	end
	return Selected
end

-- A module / fixture returning a UI Labs story table mounts as a story (with --controls)
function Host.IsStoryTable(Story)
	return type(Story) == "table" and (Story.story ~= nil or type(Story.render) == "function" or type(Story.stories) == "table")
end

-- The arguments after Target of a function(Target, Controls) module: --controls as nested tables
-- ({"Size.Scale": 2} -> { Size = { Scale = 2 } }), or none
function Host.ModuleArguments(State)
	if State.Controls == nil then
		return {}
	end
	local Result = {}
	for PathText, Value in State.Controls do
		local Path = string.split(PathText, ".")
		local Parent = Result
		for Index = 1, #Path - 1 do
			local Next = Parent[Path[Index]]
			if type(Next) ~= "table" then
				Next = {}
				Parent[Path[Index]] = Next
			end
			Parent = Next
		end
		Parent[Path[#Path]] = Value
	end
	return { Result }
end

-- UI Labs generic stories (`render`) by their first values table: the subscribed listeners and
-- the current values once a control changed
Host.Generic = setmetatable({}, { __mode = "k" })

-- MountStory's generic story (`render`): the plain control values (with --controls applied),
-- kept in State.StoryControls / State.StoryControlSpecs like a story's, and props for render, whose cleanup it returns
function Host.MountGeneric(Story, Target, State)
	local Controls = ConvertControls(Story.controls, function(Value)
		return Value
	end)
	if State.Controls ~= nil then
		ApplyControls(Controls, Story.controls, State.Controls)
	end
	local Converted = Host.ConvertedControls(Story.controls)
	local Generic = { Listeners = {}, Converted = Converted }
	Host.Generic[Controls] = Generic
	State.StoryControls, State.StoryControlSpecs = Controls, Story.controls
	return Story.render({
		target = Target,
		controls = Controls,
		converted = Converted,
		subscribe = function(Listener)
			if not table.find(Generic.Listeners, Listener) then
				table.insert(Generic.Listeners, Listener)
			end
			return function()
				local Index = table.find(Generic.Listeners, Listener)
				if Index then
					table.remove(Generic.Listeners, Index)
				end
			end
		end,
	})
end

-- The control a literal stands for in the UI Labs package (ConvertControl in ui-labs-utils,
-- src/Controls/ControlConversion.luau lines 20-34, github.com/PepeElToro41/ui-labs-utils at 77fddfb):
-- what its String, Number, Boolean and Color3 constructors make (PrimitiveControls.luau lines 7-35,
-- DatatypeControls.luau lines 5-8), or nil for a value it refuses
local function LiteralControl(Value)
	local Kind = typeof(Value)
	if Kind == "string" then
		return { EntryType = "Control", Type = "String", ControlValue = Value }
	elseif Kind == "number" then
		return { EntryType = "Control", Type = "Number", ControlValue = Value, Dragger = true, Sensibility = Value * 10 }
	elseif Kind == "boolean" then
		return { EntryType = "Control", Type = "Boolean", ControlValue = Value }
	elseif Kind == "Color3" then
		local Clamped = Color3.new(math.clamp(Value.R, 0, 1), math.clamp(Value.G, 0, 1), math.clamp(Value.B, 0, 1))
		return { EntryType = "Control", Type = "Color3", ControlValue = Clamped }
	end
	return nil
end

-- props.converted of a generic story, as the UI Labs plugin builds it (ConvertLiterals and
-- TryConvertControl in src/UI/StoryPreview/PreviewController/Mounters/Utils.tsx lines 20-51,
-- github.com/PepeElToro41/ui-labs at 1e8f45f): a table (a control, or a `{ value, ... }` list) is
-- passed as it is, a group is copied with its controls converted, a literal becomes its control,
-- and a value UI Labs makes no control of is left out with a warning (props.controls keeps it)
function Host.ConvertedControls(Specs, Prefix)
	local Result = {}
	if type(Specs) ~= "table" then
		return Result
	end
	for Key, Spec in Specs do
		local Name = if Prefix then `{Prefix}.{Key}` else tostring(Key)
		if type(Spec) == "table" and Spec.EntryType == "ControlGroup" then
			local Group = table.clone(Spec)
			Group.Controls = Host.ConvertedControls(Spec.Controls, Name)
			Result[Key] = Group
		elseif type(Spec) == "table" then
			Result[Key] = Spec
		else
			local Control = LiteralControl(Spec)
			if Control then
				Result[Key] = Control
			else
				warn(`control {Name}: UI Labs makes no control of a {typeof(Spec)}, so props.converted leaves it out`)
			end
		end
	end
	return Result
end

-- The listener's second argument: { __old, __new } per control of props.converted, groups nested,
-- as the plugin's CreateControlInfos makes it (Mounters/Generic/Utils.ts lines 4-26)
local function ControlInfos(Converted, Values, OldValues)
	local Result = {}
	for Key, Control in Converted do
		if Control.EntryType == "ControlGroup" then
			Result[Key] = ControlInfos(Control.Controls, Values[Key], OldValues[Key])
		else
			Result[Key] = { __new = Values[Key], __old = OldValues[Key] }
		end
	end
	return Result
end

-- The control definition at Path of a generic or rendered story's controls, or nil when the path names a group
-- or nothing. Any control can be set, whatever its value (a Choose of tables, an RGBA), as in the
-- plugin's controls panel.
local function GenericControlSpec(Specs, Path)
	local Spec = { EntryType = "ControlGroup", Controls = Specs }
	for _, Key in Path do
		if type(Spec) ~= "table" or Spec.EntryType ~= "ControlGroup" or type(Spec.Controls) ~= "table" then
			return nil
		end
		Spec = Spec.Controls[Key]
	end
	if type(Spec) == "table" and Spec.EntryType == "ControlGroup" then
		return nil
	end
	return Spec
end

-- One listener call, as the plugin makes each (RunListeners in Mounters/Generic/index.tsx lines
-- 45-61, through YCall in src/Utils/MiscUtils.ts lines 21-35): in a thread of its own under xpcall,
-- so a listener that errors or yields is reported with a warning and the next one still gets the
-- change; a yielded listener carries on when its thread resumes
local function CallListener(Listener, Values, Infos)
	local Failure
	local Thread = coroutine.create(function()
		local Ran, Message = xpcall(Listener, function(Error)
			return debug.traceback(tostring(Error), 2)
		end, Values, Infos)
		if not Ran then
			Failure = Message
		end
	end)
	local Resumed, Error = coroutine.resume(Thread)
	if coroutine.status(Thread) ~= "dead" then
		warn("a control listener of the generic story yielded; the listeners after it did not wait for it")
	elseif not Resumed or Failure ~= nil then
		warn(`a control listener of the generic story errored: {Failure or Error}`)
	end
end

-- A live control change of a generic story: a new values table (as UI Labs passes), then every
-- subscribed listener with the values and their infos
function Host.SetGenericControl(Controls, Specs, Path, Value, Strict)
	local Generic = Host.Generic[Controls]
	local OldValues = Generic.Values or Controls
	local Spec = GenericControlSpec(Specs, Path)
	if Spec == nil then
		if Strict then
			error(`no control at {table.concat(Path, ".")}`, 0)
		end
		return
	end
	local Values = table.clone(OldValues)
	local Parent = Values
	for Index = 1, #Path - 1 do
		Parent[Path[Index]] = table.clone(Parent[Path[Index]])
		Parent = Parent[Path[Index]]
	end
	Parent[Path[#Path]] = ControlValue(Spec, Value)
	Generic.Values = Values
	local Infos = ControlInfos(Generic.Converted, Values, OldValues)
	for _, Listener in table.clone(Generic.Listeners) do
		CallListener(Listener, Values, Infos)
	end
end

-- A session's control change of a generic story goes to SetGenericControl, any other to the
-- SetControl above
local SetSourceControl = Host.SetControl
function Host.SetControl(Controls, Specs, Path, Value, Strict)
	if Host.Generic[Controls] then
		Host.SetGenericControl(Controls, Specs, Path or {}, Value, Strict)
		return
	end
	SetSourceControl(Controls, Specs, Path, Value, Strict)
end


-- Flipbook stories and storybooks (github.com/flipbook-labs/flipbook 2.x, which loads them through Storyteller 1.19:
-- github.com/flipbook-labs/storyteller at v1.19.0, src/loadStoryModuleData.luau, src/createRendererForStory.luau,
-- src/renderers/*, src/render.luau). Every table with a `story` but a UI Labs Vide story is mounted here, by the library
-- that it or its storybook names in `packages` (or in the legacy `react` / `reactRoblox` / `roact` / `fusion` keys, as
-- UI Labs React stories do), or as a story without packages. The storybook is the `*.storybook` ModuleScript whose
-- `storyRoots` hold the story; its middleware (`mapStory`, `mapDefinition`) runs for every story it owns.

Host.Rendered = setmetatable({}, { __mode = "k" })

-- migrateLegacyPackages: the story's (or storybook's) legacy library keys as packages
local function LegacyPackages(Table)
	if type(Table) ~= "table" then
		return nil
	end
	if type(Table.packages) == "table" then
		return Table.packages
	end
	local Packages = {}
	local React = Table.react
	-- (Roblox-internal: `roact` holding React itself)
	if Table.roact and Table.reactRoblox and type(Table.roact) == "table" and (Table.roact.Ref == "ref" or rawget(Table.roact, "useState")) then
		React = Table.roact
	elseif Table.roact then
		Packages.Roact = Table.roact
	end
	Packages.React = React
	Packages.ReactRoblox = Table.reactRoblox
	Packages.Fusion = Table.fusion
	return if next(Packages) then Packages else nil
end

local function IsReactElement(Value)
	return type(Value) == "table" and Value["$$typeof"] ~= nil and Value.props ~= nil and Value.type ~= nil
end

local function IsRoactElement(Value)
	return type(Value) == "table" and Value.component ~= nil and Value.props ~= nil
end

-- Whether a loaded storybook holds a story module: one of its storyRoots (or Roblox's `storyRoot`) is an ancestor of
-- it. The one rule for a story's mount (FindStorybook) and the storybook's story list (engine/story.rs storybook_index).
function Host.StorybookHolds(Storybook, Module)
	local Roots = Storybook.storyRoots or (Storybook.storyRoot and { Storybook.storyRoot }) or {}
	for _, Root in Roots do
		if typeof(Root) == "Instance" and Root:IsAncestorOf(Module) then
			return true
		end
	end
	return false
end

-- The storybook that holds a story module: the first `*.storybook` module whose storyRoots hold it
-- (StorybookHolds), as Storyteller ties stories to storybooks. State.FindStorybooks (engine/story.rs) lists the
-- storybook ModuleScripts from the files of the run's roots and mounts, so finding them loads nothing else.
function Host.FindStorybook(State)
	local Module, Require = State.Module, State.Require
	for _, Candidate in State.FindStorybooks() do
		local Loaded, Storybook = pcall(Require, Candidate)
		if not Loaded then
			warn(`storybook {Candidate:GetFullName()} failed to load: {Storybook}`)
		elseif type(Storybook) == "table" and Host.StorybookHolds(Storybook, Module) then
			return Storybook
		end
	end
	return nil
end

-- The storybook of the mounted story, found once per mount (State.Storybook: false when none owns it); a story
-- module's own packages don't stop the search, since its storybook's middleware still applies
function Host.StorybookOf(State)
	if State.Storybook == nil then
		State.Storybook = Host.FindStorybook(State) or false
	end
	return State.Storybook or nil
end

local function HasMiddleware(Storybook)
	return type(Storybook) == "table" and (type(Storybook.mapStory) == "function" or type(Storybook.mapDefinition) == "function")
end

-- The story mapDefinition receives (loadStoryModuleData): the story's own fields with the id, name, storybook, source
-- module and packages Storyteller gives a loaded story. `Key` is the chosen entry's key in a `stories` group.
local function LoadedStory(Story, Storybook, State, Key)
	local Loaded = table.clone(Story)
	local Module = State.Module
	local ModuleName = if typeof(Module) == "Instance" then (string.gsub(Module.Name, "%.story$", "")) else "story"
	Loaded.name = Story.name or (if Key ~= nil then tostring(Key) else ModuleName)
	Loaded.id = Story.id or (if type(Key) == "string" then Key else Story.name or (if Key ~= nil then tostring(Key) else "default"))
	Loaded.storybook = Storybook
	Loaded.source = Module
	Loaded.packages = LegacyPackages(Story) or LegacyPackages(Storybook)
	return Loaded
end

-- A storybook's middleware for a story it owns, as every renderer of Storyteller 1.19 reads it: the definition
-- mapDefinition makes of the loaded story, once, when the story mounts (else the story itself), and mapStory or nil
local function Middleware(Story, Storybook, State, Key)
	if type(Storybook) ~= "table" then
		return Story, nil
	end
	local MapStory = if type(Storybook.mapStory) == "function" then Storybook.mapStory else nil
	if type(Storybook.mapDefinition) ~= "function" then
		return Story, MapStory
	end
	return Storybook.mapDefinition(LoadedStory(Story, Storybook, State, Key)), MapStory
end

-- A Flipbook controls schema as UI Labs controls, which the rest of the host reads: typed controls
-- (`{ type = "Select", items, default }`...: Storyteller src/controls/ControlTypes.luau) become UI Labs `Control`
-- entries; raw values and `{ value, ... }` lists are the same in both
function Host.FlipbookControls(Controls)
	if type(Controls) ~= "table" then
		return Controls
	end
	local Result = {}
	for Key, Control in Controls do
		if type(Control) == "table" and type(Control.type) == "string" and Control.EntryType == nil then
			local Kind = Control.type
			local Entry = { EntryType = "Control", Type = Kind, ControlValue = Control.default }
			if Kind == "Check" or Kind == "MultiSelect" then
				Entry.List = Control.items
				Entry.ControlValue = Control.default or {}
			elseif Kind == "Select" or Kind == "Radio" then
				Entry.Type = "Choose"
				Entry.List = Control.items
			elseif Kind == "Number" or Kind == "Slider" then
				local Range = Control.range
				Entry.Min = if typeof(Range) == "NumberRange" then Range.Min else nil
				Entry.Max = if typeof(Range) == "NumberRange" then Range.Max else nil
				Entry.Step = Control.step
				if Entry.ControlValue == nil then
					Entry.ControlValue = Entry.Min or 0
				end
			elseif Entry.ControlValue == nil then
				Entry.ControlValue = if Kind == "Boolean" then false
					elseif Kind == "String" then ""
					else nil
			end
			Result[Key] = Entry
		elseif type(Control) == "table" and Control.EntryType == "ControlGroup" then
			local Group = table.clone(Control)
			Group.Controls = Host.FlipbookControls(Control.Controls)
			Result[Key] = Group
		else
			Result[Key] = Control
		end
	end
	return Result
end

-- The catalog and the mount use the same keys. Array positions are decimal strings on the wire.
function Host.StoryEntries(Story)
	local Keys = {}
	if type(Story) ~= "table" or type(Story.stories) ~= "table" or Story.story ~= nil then
		return Keys
	end
	local Count = #Story.stories
	for Key in Story.stories do
		if Count > 0 then
			if type(Key) ~= "number" or Key < 1 or Key > Count or Key % 1 ~= 0 then
				error("stories must be an array or a dictionary with string keys", 0)
			end
			Keys[Key] = tostring(Key)
		elseif type(Key) == "string" then
			table.insert(Keys, Key)
		else
			error("stories must be an array or a dictionary with string keys", 0)
		end
	end
	for Index = 1, Count do
		if Keys[Index] == nil then
			error("stories must be a dense array", 0)
		end
	end
	if Count == 0 then
		table.sort(Keys, function(A, B)
			local Left, Right = string.lower(A), string.lower(B)
			return if Left == Right then A < B else Left < Right
		end)
	end
	return Keys
end

function Host.SelectEntry(Story, State)
	local Keys = Host.StoryEntries(Story)
	local Requested = State.StoryEntry
	State.StoryEntries = Keys
	if Requested and not table.find(Keys, Requested) then
		error("--story-entry: unknown key " .. Requested .. ". Available keys: " .. (if #Keys > 0 then table.concat(Keys, ", ") else "(none)"), 0)
	end
	if type(Story) ~= "table" or type(Story.stories) ~= "table" or Story.story ~= nil then
		return Story
	end
	local Key = Requested or Keys[1]
	if Key == nil then
		error("stories must contain at least one entry", 0)
	end
	local Index = if #Story.stories > 0 then tonumber(Key) else Key
	local Entry = Story.stories[Index]
	local Chosen = if type(Entry) == "table" and Entry.story ~= nil then table.clone(Entry) else { story = Entry }
	if Story.journeys and Chosen.journeys then
		local Journeys = table.clone(Story.journeys)
		for Name, Journey in Chosen.journeys do
			Journeys[Name] = Journey
		end
		Chosen.journeys = Journeys
	end
	for _, Field in { "journeys", "packages", "controls", "props", "summary", "react", "reactRoblox", "roact", "fusion" } do
		if Chosen[Field] == nil then
			Chosen[Field] = Story[Field]
		end
	end
	return Chosen, Index
end

-- Mounts a story with its renderer (Storyteller createRendererForStory: Roact, else React + ReactRoblox, else
-- Fusion, else Vide, else the story itself) and keeps how to show new control values in Host.Rendered, from before the
-- story runs: every control a session lists can be changed, also while the story still waits or after it failed.
-- The storybook's middleware runs as each Storyteller 1.19 renderer runs it: mapDefinition once, at the mount (the
-- story's own controls and props still make its props); mapStory's component renders with the props (React and Roact:
-- with the story's element as its children) and is made again for each render of React, Roact and the Manual
-- renderer, once for Fusion and Vide, whose controls change in place.
-- Returns the renderer's `Unmount`.
function Host.MountRendered(Story, Target, State, Key)
	local Storybook = Host.StorybookOf(State)
	local Packages = LegacyPackages(Story) or LegacyPackages(Storybook) or {}
	local Definition, MapStory = Middleware(Story, Storybook, State, Key)
	local Specs = Host.FlipbookControls(Story.controls)
	local Controls = ConvertControls(Specs, function(Value)
		return Value
	end)
	if State.Controls ~= nil then
		ApplyControls(Controls, Specs, State.Controls)
	end
	-- render.luau's props: Flipbook's own (theme, locale), the story's props, then container, story and controls
	-- (and `target`, as UI Labs names the container)
	local function Props(Values)
		local Props = { theme = "Dark", locale = "en-us" }
		for Name, Value in if type(Story.props) == "table" then Story.props else {} do
			Props[Name] = Value
		end
		Props.container, Props.target, Props.story, Props.controls = Target, Target, Story, Values
		return Props
	end
	-- The story's component, through mapStory when the storybook has it
	local function Mapped()
		return if MapStory then MapStory(Definition.story) else Definition.story
	end
	-- Each renderer: `Mount` runs the story with the controls' values, `Update` shows new ones, `Unmount` takes it down
	local Mount, Update, Unmount
	if Packages.Roact then
		local Roact, Tree = Packages.Roact, nil
		local function Element(Values)
			local StoryProps = Props(Values)
			local Made = if IsRoactElement(Definition.story) then Definition.story else Roact.createElement(Definition.story, StoryProps)
			if MapStory then
				Made = Roact.createElement(MapStory(Definition.story), StoryProps, Made)
			end
			return Made
		end
		function Mount(Values)
			Tree = if Tree then Roact.update(Tree, Element(Values)) else Roact.mount(Element(Values), Target, "RoactRenderer")
		end
		Update = Mount
		function Unmount()
			Roact.unmount(Tree)
		end
	elseif Packages.React and Packages.ReactRoblox then
		local React, ReactRoblox = Packages.React, Packages.ReactRoblox
		local function Element(Values)
			local StoryProps = Props(Values)
			local Made = if IsReactElement(Definition.story) then Definition.story else React.createElement(Definition.story, StoryProps)
			if MapStory then
				Made = React.createElement(MapStory(Definition.story), StoryProps, Made)
			end
			return Made
		end
		local Root = ReactRoblox.createRoot(Target)
		function Mount(Values)
			Root:render(Element(Values))
		end
		Update = Mount
		function Unmount()
			Root:unmount()
		end
	elseif Packages.Fusion or Packages.Vide then
		-- Each control a Fusion Value (0.3: of a scope of its own) or a Vide source, set in place on a change
		local Fusion, Vide = Packages.Fusion, Packages.Vide
		local Scope = Fusion and type(Fusion.scoped) == "function" and Fusion.scoped(Fusion)
		local Sources = {}
		-- An Object with no default starts nil, but still needs a source for its first edit.
		for Key in Specs or {} do
			local Value = Controls[Key]
			Sources[Key] = if Vide then Vide.source(Value) elseif Scope then Scope:Value(Value) else Fusion.Value(Value)
		end
		local Handle, Stop
		local function Build()
			local Component = Mapped()
			Handle = if typeof(Component) == "Instance" then Component else Component(Props(Sources))
			if typeof(Handle) == "Instance" and Handle.Parent == nil then
				Handle.Parent = Target
			end
			return Handle
		end
		function Mount()
			if Vide then
				Stop = Vide.mount(Build, Target)
			else
				Build()
			end
		end
		function Unmount()
			if Vide then
				Stop()
				return
			end
			if typeof(Handle) == "Instance" then
				Handle:Destroy()
			end
			if Scope then
				Scope:doCleanup()
			end
		end
		function Update(Values)
			for Key, Value in Values do
				local Source = Sources[Key]
				if Vide and Source then
					Source(Value)
				elseif Source then
					Source:set(Value)
				end
			end
		end
	else
		-- The Manual renderer: an Instance as it is, else story(container, props) when it takes two arguments, else
		-- story(props); a returned Instance without a parent goes into the container. A change takes the UI down and
		-- runs the story again, in a thread of its own, as a story may wait. A change while its last run still waits
		-- comes after that run: two at once would leave both their UIs in the container.
		local Cleanup, Running, Changed
		function Mount(Values)
			Running, Changed = coroutine.running(), false
			local Component = Mapped()
			local Result = Component
			if type(Component) == "function" then
				local Arity = debug.info(Component, "a")
				Result = if Arity >= 2 then Component(Target, Props(Values)) else Component(Props(Values))
			end
			if typeof(Result) == "Instance" and Result.Parent == nil then
				Result.Parent = Target
			end
			Cleanup = if type(Result) == "function" then Result else nil
			Running = nil
			if Changed then
				Update(Values)
			end
		end
		function Update(Values)
			-- (a run that failed left its thread dead)
			if Running and coroutine.status(Running) == "suspended" then
				Changed = true
				return
			end
			Unmount()
			local Ran, Failure = coroutine.resume(coroutine.create(Mount), Values)
			if not Ran then
				error(Failure, 0)
			end
		end
		function Unmount()
			if Cleanup then
				local Ok, Failure = xpcall(Cleanup, debug.traceback)
				if not Ok then
					warn("Story cleanup failed: " .. tostring(Failure))
				end
				Cleanup = nil
			end
			Target:ClearAllChildren()
		end
	end
	Host.Rendered[Controls] = Update
	State.StoryControls, State.StoryControlSpecs = Controls, Specs
	Mount(Controls)
	return Unmount
end

-- MountStory's UI Labs Vide story: the story function it calls with the UI Labs props. Under a storybook with
-- middleware that is the story mapDefinition made, through mapStory, as Storyteller's Vide renderer runs them:
-- mapDefinition now, at the mount, and mapStory inside vide.mount.
function Host.MappedStory(Story, State)
	local Storybook = Host.StorybookOf(State)
	if not HasMiddleware(Storybook) then
		return Story.story
	end
	local Definition, MapStory = Middleware(Story, Storybook, State, nil)
	return function(Props)
		local Component = if MapStory then MapStory(Definition.story) else Definition.story
		return Component(Props)
	end
end

-- MountStory's Hoarcekat function: under a storybook with middleware it mounts as Storyteller loads it, a story with
-- no packages (so the Manual renderer, whatever the storybook's packages) calling the function with the container and
-- the props. Returns true and its unmount, or false, and MountStory calls it with the target, as before.
function Host.MountHoarcekat(Story, Target, State)
	if not HasMiddleware(Host.StorybookOf(State)) then
		return false
	end
	return true, Host.MountRendered({
		story = function(Props)
			return Story(Props.container, Props)
		end,
		packages = {},
	}, Target, State)
end

-- A session's control change of a rendered story: the value set in its controls table, then the story shown with
-- them (React and Roact render again, Fusion and Vide set the one value, a Manual story runs again)
local SetOtherControl = Host.SetControl
function Host.SetControl(Controls, Specs, Path, Value, Strict)
	local Update = Host.Rendered[Controls]
	if not Update then
		SetOtherControl(Controls, Specs, Path, Value, Strict)
		return
	end
	Path = Path or {}
	local Spec = GenericControlSpec(Specs, Path)
	if Spec == nil then
		if Strict then
			error(`no control at {table.concat(Path, ".")}`, 0)
		end
		return
	end
	local Parent = FindControl(Controls, Specs, { table.unpack(Path, 1, #Path - 1) })
	Parent[Path[#Path]] = ControlValue(Spec, Value)
	Update(Controls)
end

return Host
