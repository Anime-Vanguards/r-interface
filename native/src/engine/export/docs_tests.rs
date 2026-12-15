//! What Roblox's public documentation states about how interfaces are drawn, one test a sentence, at the scene (the
//! export's nodes and draw lists). Each test quotes its sentence and names its page under
//! https://create.roblox.com/docs/reference/engine/classes/. The retained export is checked against a one-shot one
//! wherever the sentence is about something that can change (`Check`).
use super::scene_tests::{options, run};

/// The helpers every script here starts with
const SETUP: &str = r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
Root.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
local function Make(Class, Parent, Properties)
	local Object = Instance.new(Class)
	if Object:IsA("GuiObject") then Object.Size = UDim2.fromOffset(100, 80) end
	for Key, Value in Properties or {} do Object[Key] = Value end
	Object.Parent = Parent
	return Object
end
local RedBlue = ColorSequence.new(Color3.new(1, 0, 0), Color3.new(0, 0, 1))
local function Node(Object, Label) return Check(Root, Label).nodes[Id(Object)] end
"#;

fn script(source: &str) {
    let mut play = options(800.0, 600.0, 1.0);
    play.mode = "play".into();
    run(play, &format!("{SETUP}\n{source}"), &[]);
}

/// UIGradient: "You can apply UIGradient modifiers to Frame, TextLabel, TextButton, ImageLabel, ImageButton, Path2D, and
/// ViewportFrame. However, ScrollingFrame and TextBox are not currently supported."
#[test]
fn a_gradient_is_for_the_classes_its_page_lists() {
    script(
        r##"
for _, Class in { "Frame", "TextLabel", "TextButton", "ImageLabel", "ImageButton", "ViewportFrame" } do
	local Object = Make(Class, Root)
	Make("UIGradient", Object, { Color = RedBlue })
	assert(Node(Object, Class).gradient, Class)
end
for _, Class in { "ScrollingFrame", "TextBox" } do
	local Object = Make(Class, Root)
	Make("UIGradient", Object, { Color = RedBlue })
	assert(Node(Object, Class).gradient == nil, Class)
end
"##,
    );
}

/// UICorner: "UDim.Scale rounding will always apply to the minimum width or height" and "Rounded rectangles will always
/// be in a pill shape if CornerRadius is set to a value that leads to a calculated result greater than half of the
/// rectangle's minimum width or height"
#[test]
fn a_corner_scales_with_the_shorter_side_up_to_a_pill() {
    script(
        r##"
local Frame = Make("Frame", Root)
local Corner = Make("UICorner", Frame, { CornerRadius = UDim.new(0.25, 0) })
assert(Node(Frame).corner == 20)
Corner.CornerRadius = UDim.new(0, 500)
assert(Node(Frame).corner == 40)
"##,
    );
}

/// UIStroke.Color: "You can also insert a UIGradient instance as a child to create gradient strokes."
#[test]
fn a_strokes_gradient_is_its_child() {
    script(
        r##"
local Own = Make("Frame", Root)
local OwnStroke = Make("UIStroke", Own)
assert(Node(Own).strokes[1].gradient == nil)
Make("UIGradient", OwnStroke, { Color = RedBlue, Rotation = 30 })
assert(Node(Own, "child").strokes[1].gradient.rotation == 30)
"##,
    );
}

/// Path2D.Color3: "A child UIGradient can override the solid color with a gradient fill."
#[test]
fn a_paths_gradient_is_its_child() {
    script(
        r##"
local Host = Make("Frame", Root, { Position = UDim2.fromOffset(40, 50) })
local Path = Make("Path2D", Host, { Thickness = 4 })
Path:SetControlPoints({ Path2DControlPoint.new(UDim2.fromOffset(0, 10)), Path2DControlPoint.new(UDim2.fromOffset(90, 10)) })
assert(Node(Path, "plain").path2d.gradient == nil)
local Gradient = Make("UIGradient", Path, { Color = RedBlue })
local Drawn = Node(Path, "gradient").path2d
assert(Drawn.gradient and Same(Drawn.gradientRect, Node(Path).rect), "over the path's bounding rect")
assert(Drawn.gradientMatrix == nil)
Gradient.Rotation = 90
assert(Node(Path, "a change of the gradient draws the path again").path2d.gradient.rotation == 90)
Host.Rotation = 90
assert(Node(Path, "turned").path2d.gradientMatrix, "turned with its parent")
Gradient.Enabled = false
assert(Node(Path, "off").path2d.gradient == nil)
Gradient:Destroy()
assert(Node(Path, "gone").path2d.gradient == nil)
"##,
    );
}

/// UIStroke.StrokeSizingMode ScaledSize: "Thickness is relative to minimum parent width or height", and BorderOffset is
/// "an additional offset to the stroke's position, relative to the parent's minimum height or width"
#[test]
fn a_scaled_stroke_and_its_offset_follow_the_shorter_side() {
    script(
        r##"
local Frame = Make("Frame", Root)
Make("UIStroke", Frame, { Thickness = 0.1, StrokeSizingMode = Enum.StrokeSizingMode.ScaledSize, BorderOffset = UDim.new(0.25, -4) })
local Stroke = Node(Frame).strokes[1]
assert(math.abs(Stroke.thickness - 8) < 1e-4, Stroke.thickness)
assert(Stroke.borderOffset == 16, Stroke.borderOffset)
"##,
    );
}

/// UIStroke.ZIndex: "Those with a lower ZIndex render under (behind) those with a higher ZIndex", and UIStroke.Enabled:
/// "When set to false, the stroke will not be rendered"
#[test]
fn strokes_lie_in_their_z_order() {
    script(
        r##"
local Frame = Make("Frame", Root)
Make("UIStroke", Frame, { Thickness = 2, ZIndex = 5 })
Make("UIStroke", Frame, { Thickness = 4, ZIndex = 2 })
Make("UIStroke", Frame, { Thickness = 9, Enabled = false })
local Strokes = Node(Frame).strokes
assert(#Strokes == 2 and Strokes[1].zIndex == 2 and Strokes[2].zIndex == 5)
"##,
    );
}

/// environment/skybox: "If you utilize a Sky within a ViewportFrame, it will reflect the global SkyboxOrientation values.
/// You cannot adjust the angle per ViewportFrame." A kept frame with a Sky gets a new picture when Lighting's Sky turns,
/// comes, goes or is moved among others; a frame without one keeps its picture and isn't exported again.
#[test]
fn a_viewports_sky_turns_as_lightings() {
    script(
        r##"
local Lighting = game:GetService("Lighting")
local With, Without = Make("ViewportFrame", Root), Make("ViewportFrame", Root)
local Own = Make("Sky", With, { SkyboxOrientation = Vector3.new(1, 2, 3) })
local Plain
local function Angle(Label, X, Y, Z)
	local Result = Check(Root, Label)
	local Uri = Result.nodes[Id(Without)].image.uri
	assert(Uri == (Plain or Uri), `{Label}: the frame without a Sky keeps its picture`)
	Plain = Uri
	assert(Result.nodes[Id(Without)].viewport.skyboxOrientation == nil, Label)
	assert(not Plain or Label == "none" or not table.find(Result.rebuilt, Id(Without)), `{Label}: and isn't exported again`)
	local Node = Result.nodes[Id(With)]
	assert(Same(Node.viewport.skyboxOrientation, { X, Y, Z }), `{Label}: {table.concat(Node.viewport.skyboxOrientation, " ")}`)
	return Node.image.uri
end
local None = Angle("none", 0, 0, 0)
local First = Make("Sky", Lighting, { SkyboxOrientation = Vector3.new(0, 90, 0) })
local Added = Angle("added", 0, 90, 0)
assert(Added ~= None)
First.SkyboxOrientation = Vector3.new(30, 90, 0)
local Turned = Angle("turned", 30, 90, 0)
assert(Turned ~= Added)
assert(Angle("still", 30, 90, 0) == Turned)
-- the last of several; the one put back goes to the end
local Second = Make("Sky", Lighting, { SkyboxOrientation = Vector3.new(0, 0, 45) })
Angle("second", 0, 0, 45)
First.Parent = nil
First.Parent = Lighting
assert(Angle("reordered", 30, 90, 0) == Turned)
First:Destroy()
Angle("removed", 0, 0, 45)
Second:Destroy()
assert(Angle("all gone", 0, 0, 0) == None)
"##,
    );
}
