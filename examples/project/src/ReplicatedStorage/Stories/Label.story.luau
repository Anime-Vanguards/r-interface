-- A Flipbook group. Try --story-entry Wide --controls '{"Style.Source":"ReplicatedStorage","Size":2}'.
local function Label(Props)
	local Controls = Props.controls
	local Text = Instance.new("TextLabel")
	Text.Name = Props.width == 320 and "Wide" or "Compact"
	Text.AnchorPoint = Vector2.new(0.5, 0.5)
	Text.Position = UDim2.fromScale(0.5, 0.5)
	Text.Size = UDim2.fromOffset(Props.width, 56)
	Text.Text = Controls.Style.Source.Name
	Text.TextSize = Controls.Size
	Text.TextColor3 = Controls.Ink
	Text.BackgroundColor3 = Controls.Paper
	Text.Parent = Props.container
	return function()
		Text:Destroy()
	end
end

return {
	packages = {},
	controls = {
		Style = {
			EntryType = "ControlGroup",
			Controls = { Source = { type = "Object", default = script.Parent } },
		},
		Size = { type = "Select", items = { 16, 22, 28 } },
		Ink = { EntryType = "Control", Type = "Color3", ControlValue = Color3.new(1, 1, 1) },
		Paper = Color3.fromRGB(36, 65, 110),
	},
	journeys = { Preview = function() end },
	stories = {
		Compact = { story = Label, props = { width = 168 } },
		Wide = { story = Label, props = { width = 320 } },
	},
}
