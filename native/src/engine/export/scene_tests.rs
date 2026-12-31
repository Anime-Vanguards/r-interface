//! Export tests. The scripts run in the engine with test hooks as globals:
//!   Check(root, name)   Layout.UpdateAll, a build of the test's retained cache (Scene.Build with
//!                       the cache), then the comparison with a one-shot build (Scene.Build without
//!                       one) the Luau tests make: same node count, every node the same (without
//!                       `order`; in presentation mode without clipOwners / rotationCull /
//!                       scroll.presentation), same draw lists. Returns { nodes = by id, layers,
//!                       rebuilt = ids, count }.
//!   Export(root)        the same build without the comparison
//!   Presentation(on)    Cache.Presentation (Retained::set_presentation)
//!   Fresh(root)         Scene.Build without a cache (the scene table)
//!   FreshCacheDraw(root) Scene.Build with a new presentation cache: layers[1].draw
//!   Id(object)          the node id (creation serial)
//!   Contains(object, x, y) / GroupCulled(object)   Hit.Contains / Entry.Groups[1].Culled
//!
//! The retained export returns what the client does not hold yet (rebuilt nodes whole or as patches,
//! removed ids, changed draw lists), so the hooks merge each update into a client's view and compare
//! that. The `presentation` header is written by `Session::delta`: its checks run through a session.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::Rc,
};

use r_engine::luau::prelude::*;
use rustc_hash::FxHashSet;
use serde_json::{Map, Value as Json};

use super::{build, node_images, retained::{Retained, Update}};
use crate::engine::{
    Engine, Options,
    input::{self, hit, test_hooks::{id_of, start_options, to_lua}},
    layout,
    lua::{self as engine_lua, globals::CallOutcome},
};

/// What the client holds after applying every build's update.
#[derive(Default)]
struct Client {
    nodes: BTreeMap<u64, Map<String, Json>>,
    layers: Json,
    /// Every image an update named: what the client was told to load
    images: FxHashSet<String>,
}

impl Client {
    /// Applies `update` (runtime/session.luau's client merge); returns the rebuilt ids.
    fn apply(&mut self, update: Update) -> Result<Vec<u64>, String> {
        let mut rebuilt = Vec::new();
        self.images.extend(update.images);
        for node in update.nodes {
            let Json::Object(mut node) = node else { return Err("node is not an object".into()) };
            let id = node.get("id").and_then(Json::as_u64).ok_or("node without id")?;
            rebuilt.push(id);
            if node.remove("patch") == Some(Json::Bool(true)) {
                let unset = node.remove("unset");
                let held = self.nodes.get_mut(&id).ok_or_else(|| format!("patch for node {id} the client does not hold"))?;
                held.extend(node);
                for key in unset.as_ref().and_then(Json::as_array).into_iter().flatten() {
                    held.remove(key.as_str().unwrap_or_default());
                }
            } else {
                self.nodes.insert(id, node);
            }
        }
        for id in update.removed {
            self.nodes.remove(&(id as u64));
        }
        if let Some(layers) = update.layers {
            self.layers = layers;
        }
        Ok(rebuilt)
    }

    /// The Luau tests' comparison with a one-shot export (scene_presentation strips the
    /// presentation-only fields first).
    fn compare(&self, fresh: &Json, presentation: bool) -> Result<(), String> {
        let nodes = fresh["nodes"].as_array().ok_or("one-shot export without nodes")?;
        if nodes.len() != self.nodes.len() {
            return Err(format!("unexpected culling: retained {} nodes, one-shot {}", self.nodes.len(), nodes.len()));
        }
        for node in nodes {
            let mut expected = node.as_object().cloned().unwrap_or_default();
            expected.remove("order");
            let id = expected.get("id").and_then(Json::as_u64).unwrap_or_default();
            let mut held = self.nodes.get(&id).cloned().ok_or_else(|| format!("retained export omitted node {id}"))?;
            if presentation {
                held.remove("clipOwners");
                held.remove("rotationCull");
                if let Some(Json::Object(scroll)) = held.get_mut("scroll") {
                    scroll.remove("presentation");
                }
            }
            if held != expected {
                return Err(format!(
                    "stale node {}:\n retained {}\n one-shot {}",
                    expected.get("name").cloned().unwrap_or(Json::Null),
                    Json::Object(held),
                    Json::Object(expected)
                ));
            }
        }
        let mut images = Vec::new();
        for node in self.nodes.values() {
            node_images(node, &self.images, &mut images);
        }
        if let Some(image) = images.iter().find(|&image| !self.images.contains(image)) {
            return Err(format!("{image} is drawn, no update named it to load"));
        }
        if self.layers != fresh["layers"] {
            return Err(format!("stale draw order:\n retained {}\n one-shot {}", self.layers, fresh["layers"]));
        }
        Ok(())
    }
}

/// The test hooks as globals of a script environment (one retained cache per script, created
/// before the script's instances as the Luau tests install their hooks first).
fn hooks(lua: &Lua, engine: &Rc<Engine>, env: &LuaTable) -> LuaResult<()> {
    let cache = Rc::new(RefCell::new(Retained::new(engine)));
    let client = Rc::new(RefCell::new(Client::default()));
    let presentation = Rc::new(Cell::new(false));

    for (name, compare) in [("Check", true), ("Export", false)] {
        let (engine, cache, client, presentation) = (engine.clone(), cache.clone(), client.clone(), presentation.clone());
        let f = lua.create_scalar(c"scene", move |lua, args| {
            let root: LuaValue = LuaValue::argument(args, 0)?;
            let label: Option<String> = LuaValue::argument(args, 1)?;
            let root = id_of(&root)?;
            let label = label.unwrap_or_default();
            let fail = |message: String| LuaError::message(format!("{label}: {message}"));
            layout::update_all(&engine);
            let update = cache.borrow_mut().build(&engine, &[root]);
            let mut client = client.borrow_mut();
            let rebuilt = client.apply(update).map_err(fail)?;
            if compare {
                let fresh = build(&engine, &[root], Map::new());
                client.compare(&fresh, presentation.get()).map_err(fail)?;
            }
            let result = lua.create_table()?;
            let nodes = lua.create_table()?;
            for (id, node) in &client.nodes {
                nodes.raw_put(*id, to_lua(lua, &Json::Object(node.clone()))?)?;
            }
            result.raw_put("nodes", nodes)?;
            result.raw_put("layers", to_lua(lua, &client.layers)?)?;
            result.raw_put("rebuilt", lua.sequence(rebuilt)?)?;
            result.raw_put("count", client.nodes.len())?;
            Ok(result)
        })?;
        env.raw_put(name, f)?;
    }
    {
        let (cache, presentation) = (cache.clone(), presentation.clone());
        let f = lua.create_action(c"Presentation", move |_, args| {
            let on: bool = LuaValue::argument(args, 0)?;
            presentation.set(on);
            cache.borrow_mut().set_presentation(on);
            Ok(())
        })?;
        env.raw_put("Presentation", f)?;
    }
    {
        let engine = engine.clone();
        let f = lua.create_function_one(c"Fresh", move |lua, args| {
            let root: LuaValue = LuaValue::argument(args, 0)?;
            layout::update_all(&engine);
            to_lua(lua, &build(&engine, &[id_of(&root)?], Map::new()))
        })?;
        env.raw_put("Fresh", f)?;
    }
    {
        let engine = engine.clone();
        let f = lua.create_function_one(c"FreshCacheDraw", move |lua, args| {
            let root: LuaValue = LuaValue::argument(args, 0)?;
            let mut cache = Retained::new(&engine);
            cache.set_presentation(true);
            layout::update_all(&engine);
            let layers = cache.build(&engine, &[id_of(&root)?]).layers.ok_or_else(|| LuaError::message("first build without layers"))?;
            to_lua(lua, &layers[0]["draw"])
        })?;
        env.raw_put("FreshCacheDraw", f)?;
    }
    {
        let engine = engine.clone();
        let f = lua.create_scalar(c"Id", move |_, args| {
            let object: LuaValue = LuaValue::argument(args, 0)?;
            Ok(engine.state.borrow().dom.at(id_of(&object)?).serial)
        })?;
        env.raw_put("Id", f)?;
    }
    {
        let engine = engine.clone();
        let f = lua.create_scalar(c"Contains", move |_, args| {
            let object: LuaValue = LuaValue::argument(args, 0)?;
            let x: f64 = LuaValue::argument(args, 1)?;
            let y: f64 = LuaValue::argument(args, 2)?;
            let id = id_of(&object)?;
            let order = input::get(&engine).expect("input").draw_order(&engine);
            Ok(order.iter().find(|e| e.id == id).is_some_and(|e| hit::contains(e, x, y)))
        })?;
        env.raw_put("Contains", f)?;
    }
    {
        let engine = engine.clone();
        let f = lua.create_scalar(c"GroupCulled", move |_, args| {
            let object: LuaValue = LuaValue::argument(args, 0)?;
            let id = id_of(&object)?;
            let order = input::get(&engine).expect("input").draw_order(&engine);
            Ok(order.iter().find(|e| e.id == id).and_then(|e| e.groups.as_ref().and_then(|g| g.first().map(|g| g.culled))))
        })?;
        env.raw_put("GroupCulled", f)?;
    }
    env.raw_put("LeftOut", lua.create_scalar(c"LeftOut", |lua, args| {
        let node: LuaValue = LuaValue::argument(args, 0)?;
        let width: f64 = LuaValue::argument(args, 1)?;
        let height: f64 = LuaValue::argument(args, 2)?;
        Ok(crate::render::geometry::left_out(&crate::engine::script_json(lua, &node)?, Some([width, height])))
    })?)?;
    env.raw_put("TextStrokes", lua.create_function_one(c"TextStrokes", |lua, args| {
        let node: LuaValue = LuaValue::argument(args, 0)?;
        let run: usize = LuaValue::argument(args, 1)?;
        to_lua(lua, &serde_json::json!(crate::render::text::stroke_colors(&crate::engine::script_json(lua, &node)?, run)))
    })?)?;
    env.raw_put("SeenColors", lua.create_function_one(c"SeenColors", |lua, args| {
        let node: LuaValue = LuaValue::argument(args, 0)?;
        let field: bool = LuaValue::argument(args, 1)?;
        to_lua(lua, &serde_json::json!(crate::render::text::seen_colors(&crate::engine::script_json(lua, &node)?, 1.25, field, [70.0, 74.0, 90.0])))
    })?)?;
    {
        let engine = engine.clone();
        let f = lua.create_action(c"StepDisplay", move |lua, args| {
            let dt: f64 = LuaValue::argument(args, 0)?;
            crate::engine::scheduler::step_display_duration(lua, &engine, dt).map(|_| ())
        })?;
        env.raw_put("StepDisplay", f)?;
    }
    {
        let engine = engine.clone();
        let f = lua.create_action(c"Dispatch", move |lua, args| {
            let event: LuaValue = LuaValue::argument(args, 0)?;
            let event: Json = crate::engine::script_json(lua, &event)?;
            input::get(&engine).expect("input").dispatch(lua, &engine, &event)
        })?;
        env.raw_put("Dispatch", f)?;
    }
    Ok(())
}

/// Runs `source` with the test hooks (and `globals`); panics with the script's error.
pub(super) fn run(options: Options, source: &str, globals: &[(&str, bool)]) {
    run_with_text(options, source, globals, None);
}

fn run_with_text(options: Options, source: &str, globals: &[(&str, bool)], text: Option<crate::engine::text::TextEngine>) {
    let (lua, engine) = start_options(options);
    if let Some(text) = text {
        use crate::engine::GuiEngine;
        *engine.text().borrow_mut() = Some(text);
    }
    let script = {
        let mut state = engine.state.borrow_mut();
        let class = engine.reflection.class_id("ModuleScript").unwrap();
        crate::engine::instance::create_named(&mut state, &engine.reflection, class, "Test")
    };
    let env = engine_lua::modules::environment(&lua, &engine, script).expect("environment");
    hooks(&lua, &engine, &env).expect("hooks");
    for (name, value) in globals {
        env.raw_put(*name, *value).unwrap();
    }
    let function = lua.load_in("=Test", &format!("{PRELUDE}\n{source}"), &env).expect("compile");
    let call = engine_lua::globals::call(&lua, &engine, function, LuaMultiValue::new()).expect("call");
    if let CallOutcome::Failed(message, _) = call.outcome().unwrap() {
        panic!("test script failed: {message}");
    }
    let output = engine.state.borrow().output.entries.iter().map(|e| format!("{}: {}", e.kind, e.message)).filter(|l| l.starts_with("error")).collect::<Vec<_>>();
    assert!(output.is_empty(), "{output:?}");
}

const PRELUDE: &str = r#"
local function Same(A, B): boolean
	if type(A) ~= type(B) then return false end
	if type(A) ~= "table" then return A == B end
	for Key, Value in A do if not Same(Value, B[Key]) then return false end end
	for Key in B do if A[Key] == nil then return false end end
	return true
end
"#;

/// Styled GUI as a client draws it (r-engine's styles; engine/styled.rs): a StyleSheet's class, tag and name rules give a Frame its
/// colours (a token among them) and pseudo-instances, which lay out (::UIPadding, ::UIListLayout, ::UISizeConstraint, a real
/// constraint winning), draw (::UICorner, ::UIStroke) and shape the hit area (the corner) as the real components do, while
/// scripts read the own values and see no child; the retained export redraws when a rule's value, a token or a tag changes
/// (Check compares it with a one-shot build each time), and AutoButtonColor tints a styled BackgroundColor3 as an own one
/// (measured: r-engine tools/parity/probes/style_pseudo.luau, style_values.luau and style_tokens.luau, a 0.747 client)
#[test]
fn styled_gui_draws_its_styled_values_and_pseudo_instances() {
    let mut styled = options(800.0, 600.0, 1.0);
    styled.mode = "play".into();
    run(styled, r##"
local Gui = Instance.new("ScreenGui")
Gui.Name = "G"
Gui.IgnoreGuiInset = true
local Sheet = Instance.new("StyleSheet")
Sheet:SetAttribute("Accent", Color3.fromRGB(0, 0, 255))
Sheet.Parent = Gui
local Link = Instance.new("StyleLink")
Link.StyleSheet = Sheet
Link.Parent = Gui
local function Rule(Selector, Properties)
	local R = Instance.new("StyleRule")
	R.Selector = Selector
	R:SetProperties(Properties)
	R.Parent = Sheet
	return R
end
local Fill = Rule(".Card", { BackgroundColor3 = Color3.fromRGB(255, 0, 0), BackgroundTransparency = 0.25 })
Rule(".Card::UICorner", { CornerRadius = UDim.new(0, 12) })
local Stroke = Rule(".Card::UIStroke", { Thickness = 3, Color = "$Accent" })
Rule("#Box::UIPadding", { PaddingLeft = UDim.new(0, 10), PaddingTop = UDim.new(0, 5) })
Rule("#List::UIListLayout", { Padding = UDim.new(0, 4), SortOrder = Enum.SortOrder.LayoutOrder })
Rule("#Capped::UISizeConstraint", { MaxSize = Vector2.new(50, 40) })
Rule("#Real::UISizeConstraint", { MaxSize = Vector2.new(50, 40) })
Rule("#Styled", { BackgroundColor3 = Color3.fromRGB(200, 100, 50) })
Rule(".Hov:Hover", { BackgroundColor3 = Color3.fromRGB(0, 200, 0) })
local function Make(Class, Name, Parent, X, Y, W, H)
	local O = Instance.new(Class)
	O.Name = Name
	O.Position = UDim2.fromOffset(X, Y)
	O.Size = UDim2.fromOffset(W, H)
	O.Parent = Parent
	return O
end
local Box = Make("Frame", "Box", Gui, 10, 10, 200, 100)
Box:AddTag("Card")
local Inner = Make("Frame", "Inner", Box, 0, 0, 0, 0)
Inner.Size = UDim2.fromScale(1, 1)
Inner.BackgroundTransparency = 1
local List = Make("Frame", "List", Gui, 300, 10, 200, 200)
local A = Make("Frame", "A", List, 0, 0, 50, 20)
A.LayoutOrder = 1
local B = Make("Frame", "B", List, 0, 0, 50, 20)
B.LayoutOrder = 2
local Capped = Make("Frame", "Capped", Gui, 10, 300, 200, 200)
local Real = Make("Frame", "Real", Gui, 300, 300, 200, 200)
local Constraint = Instance.new("UISizeConstraint")
Constraint.MaxSize = Vector2.new(30, 200)
Constraint.Parent = Real
-- two stacked buttons (both hovered): one's colour its own, the other's styled
local Own = Make("TextButton", "Own", Gui, 600, 300, 100, 50)
Own.BackgroundColor3 = Color3.fromRGB(200, 100, 50)
local Styled = Make("TextButton", "Styled", Gui, 600, 300, 100, 50)
-- and a :Hover style's colour beside the same own colour (measured in a hidden Studio 0.747: (0, 200, 0) drawn 0, 140, 0)
local Green = Make("TextButton", "Green", Gui, 600, 400, 100, 50)
Green.BackgroundColor3 = Color3.fromRGB(0, 200, 0)
local HoverGreen = Make("TextButton", "HoverGreen", Gui, 600, 400, 100, 50)
HoverGreen:AddTag("Hov")
Gui.Parent = game:GetService("Players").LocalPlayer:WaitForChild("PlayerGui")
StepDisplay(1 / 60)
StepDisplay(1 / 60)

local Scene = Check(Gui, "styled")
local Node = Scene.nodes[Id(Box)]
assert(Same(Node.bg, { color = { 1, 0, 0 }, transparency = 0.25 }), "the styled background")
assert(Node.corner == 12, `the pseudo UICorner draws: {Node.corner}`)
assert(Node.strokes and #Node.strokes == 1 and Node.strokes[1].thickness == 3 and Same(Node.strokes[1].color, { 0, 0, 1 }), "the pseudo UIStroke, its colour a token")
assert(Inner.AbsolutePosition - Box.AbsolutePosition == Vector2.new(10, 5), `the pseudo UIPadding: {Inner.AbsolutePosition - Box.AbsolutePosition}`)
assert(Inner.AbsoluteSize == Vector2.new(190, 95), `the pseudo UIPadding: {Inner.AbsoluteSize}`)
assert(B.AbsolutePosition.Y - A.AbsolutePosition.Y == 24, `the pseudo UIListLayout: {B.AbsolutePosition.Y - A.AbsolutePosition.Y}`)
assert(Capped.AbsoluteSize == Vector2.new(50, 40), `the pseudo UISizeConstraint: {Capped.AbsoluteSize}`)
assert(Real.AbsoluteSize == Vector2.new(30, 200), `a real UISizeConstraint wins: {Real.AbsoluteSize}`)
assert(Contains(Box, 20, 50) and not Contains(Box, 11, 11), "the pseudo UICorner rounds the hit area")
assert(Box.BackgroundTransparency == 0 and #Box:GetChildren() == 1 and Box:FindFirstChildWhichIsA("UICorner") == nil, "scripts read own values")

-- a hover: AutoButtonColor tints the styled colour as it tints an own one
Dispatch({ type = "move", x = 650, y = 325 })
StepDisplay(1 / 60)
Scene = Check(Gui, "hovered")
local OwnTint, StyledTint = Scene.nodes[Id(Own)].interaction, Scene.nodes[Id(Styled)].interaction
assert(OwnTint and StyledTint and Same(OwnTint, StyledTint), "the styled colour tinted")
Dispatch({ type = "move", x = 650, y = 425 })
StepDisplay(1 / 60)
StepDisplay(1 / 60)
Scene = Check(Gui, "hovered green")
local GreenTint, HoverTint = Scene.nodes[Id(Green)].interaction, Scene.nodes[Id(HoverGreen)].interaction
assert(HoverGreen.GuiState == Enum.GuiState.Hover and GreenTint and HoverTint and Same(GreenTint, HoverTint), "the :Hover colour tinted")
assert(HoverTint.bg[1] == 0 and HoverTint.bg[2] == 140 and HoverTint.bg[3] == 0, `0, 140, 0: {HoverTint.bg[2]}`)
Dispatch({ type = "move", x = 790, y = 590 })

-- a rule's value and a token change: the cached export draws them
Fill:SetProperty("BackgroundTransparency", 0.5)
Sheet:SetAttribute("Accent", Color3.fromRGB(0, 255, 0))
Stroke:SetProperty("Thickness", 5)
StepDisplay(1 / 60)
Scene = Check(Gui, "restyled")
Node = Scene.nodes[Id(Box)]
assert(Node.bg.transparency == 0.5 and Node.strokes[1].thickness == 5 and Same(Node.strokes[1].color, { 0, 1, 0 }), "restyled")

-- the tag goes: its values and pseudo-instances go, the name's padding stays
Box:RemoveTag("Card")
StepDisplay(1 / 60)
Scene = Check(Gui, "untagged")
Node = Scene.nodes[Id(Box)]
assert(Node.corner == nil and Node.strokes == nil and Node.bg.transparency == 0, "untagged")
assert(Inner.AbsolutePosition - Box.AbsolutePosition == Vector2.new(10, 5), "the name's padding stays")

-- the link goes: nothing is styled
Link:Destroy()
StepDisplay(1 / 60)
Scene = Check(Gui, "unlinked")
assert(Inner.AbsolutePosition - Box.AbsolutePosition == Vector2.new(0, 0), "no padding")
assert(Capped.AbsoluteSize == Vector2.new(200, 200), "no constraint")
"##, &[]);
}

/// The docs' StyleRule.Selector, `::` row: "Multiple instances can be created for StyleQuery and UIStroke by aliasing the instance
/// with a name selector" (`::UIStroke #Outer`), and "Some nested instances are supported, including UIGradient under UIStroke": two
/// aliased strokes both draw, a `::UIGradient` nested in a `::UIStroke` rule (or `::UIStroke::UIGradient`) fills that stroke and not
/// the frame, and a real UIStroke takes a styled gradient (`UIStroke::UIGradient`).
/// Source: docs https://create.roblox.com/docs/reference/engine/classes/StyleRule#Selector
#[test]
fn aliased_strokes_and_a_strokes_styled_gradient_draw() {
    let mut styled = options(800.0, 600.0, 1.0);
    styled.mode = "play".into();
    run(styled, r##"
local Gui = Instance.new("ScreenGui")
Gui.Name = "G"
Gui.IgnoreGuiInset = true
local Sheet = Instance.new("StyleSheet")
Sheet.Parent = Gui
local Link = Instance.new("StyleLink")
Link.StyleSheet = Sheet
Link.Parent = Gui
local function Rule(Selector, Properties, Parent)
	local R = Instance.new("StyleRule")
	R.Selector = Selector
	R:SetProperties(Properties)
	R.Parent = Parent or Sheet
	return R
end
Rule(".Two::UIStroke #Outer", { Thickness = 6, Color = Color3.fromRGB(255, 0, 0) })
Rule(".Two::UIStroke #Inner", { Thickness = 2, Color = Color3.fromRGB(0, 0, 255) })
local Stroke = Rule(".Fade::UIStroke", { Thickness = 4 })
Rule("::UIGradient", { Rotation = 45 }, Stroke)
Rule(".Chain::UIStroke::UIGradient", { Rotation = 90 })
Rule("UIStroke::UIGradient", { Rotation = 30 })
local function Make(Name, Tag, X)
	local O = Instance.new("Frame")
	O.Name = Name
	O.Position = UDim2.fromOffset(X, 20)
	O.Size = UDim2.fromOffset(100, 60)
	if Tag then
		O:AddTag(Tag)
	end
	O.Parent = Gui
	return O
end
local Two = Make("Two", "Two", 20)
local Fade = Make("Fade", "Fade", 160)
local Chain = Make("Chain", "Chain", 300)
local Real = Make("Real", nil, 440)
local RealStroke = Instance.new("UIStroke")
RealStroke.Thickness = 3
RealStroke.Parent = Real
Gui.Parent = game:GetService("Players").LocalPlayer:WaitForChild("PlayerGui")
StepDisplay(1 / 60)
StepDisplay(1 / 60)

local Scene = Check(Gui, "aliased")
local Node = Scene.nodes[Id(Two)]
assert(Node.strokes and #Node.strokes == 2, `two aliased strokes: {Node.strokes and #Node.strokes}`)
local Thick = {}
for _, S in Node.strokes do
	table.insert(Thick, S.thickness)
end
table.sort(Thick)
assert(Thick[1] == 2 and Thick[2] == 6, `each with its own values: {Thick[1]} {Thick[2]}`)
for Name, Turned in { Fade = 45, Chain = 90, Real = 30 } do
	local Of = Scene.nodes[Id(Gui[Name])]
	assert(Of.strokes and #Of.strokes == 1 and Of.strokes[1].gradient, `{Name}: the stroke's gradient`)
	assert(Of.strokes[1].gradient.rotation == Turned, `{Name}: {Of.strokes[1].gradient.rotation}`)
	assert(Of.gradient == nil, `{Name}: the frame itself has no gradient`)
end
"##, &[]);
}

#[test]
fn viewport_models_and_external_cameras_update() {
    run(crate::engine::options(), r#"
local root = Instance.new("ScreenGui")
local viewport = Instance.new("ViewportFrame", root)
local eye = Vector3.new(6, 4, 9)
local look = CFrame.lookAt(eye, Vector3.zero)
assert(look.LookVector:Dot(-eye.Unit) > 0.999, "lookAt must face the target")
assert((look:PointToObjectSpace(Vector3.zero) - Vector3.new(0, 0, -eye.Magnitude)).Magnitude < 0.01)
viewport.Size = UDim2.fromOffset(320, 240)
local camera = Instance.new("Camera")
camera.CFrame = CFrame.new(0, 0, 10)
viewport.CurrentCamera = camera
local world = Instance.new("WorldModel", viewport)
local model = Instance.new("Model", world)
local part = Instance.new("Part", model)
part.Color = Color3.new(1, 0, 0)
part.Size = Vector3.new(2, 2, 2)
model:PivotTo(CFrame.new(3, 4, 5))
assert((part.CFrame.Position - Vector3.new(3, 4, 5)).Magnitude < 0.01)
model:ScaleTo(2)
assert((part.Size - Vector3.new(4, 4, 4)).Magnitude < 0.01)
model:ScaleTo(1)
model:PivotTo(CFrame.new())
local function image()
    local result = Check(root, "viewport")
    return result.nodes[Id(viewport)].image.uri
end
local initial = image()
assert(string.sub(initial, 1, 23) == "r-interface-viewport://")
assert(image() == initial)
part.Color = Color3.new(0, 1, 0)
local recolored = image()
assert(recolored ~= initial)
camera.CFrame = CFrame.new(2, 0, 10)
local moved = image()
assert(moved ~= recolored)
camera.FieldOfView = 40
assert(image() ~= moved)
local beforeResize = image()
viewport.Size = UDim2.fromOffset(600, 300)
assert(image() ~= beforeResize)
local beforeRemoval = image()
part.Parent = nil
assert(image() ~= beforeRemoval)
part.Parent = model
image()
world:Destroy()
image()
local beforeCameraRemoval = image()
viewport.CurrentCamera = nil
camera:Destroy()
assert(image() ~= beforeCameraRemoval)
"#, &[]);
}

/// A retained session's ViewportFrame world exports what a one-shot export does while its parts move and the frame
/// resizes, and the same state gives the same picture however it came back.
#[test]
fn viewport_world_follows_moves_and_resizes() {
    run(crate::engine::options(), r#"
local root = Instance.new("ScreenGui")
local viewport = Instance.new("ViewportFrame", root)
local world = Instance.new("WorldModel", viewport)
local part = Instance.new("Part", world)
part.Size = Vector3.new(2, 2, 2)
local other = Instance.new("Part", world)
other.Name = "Other"
local uris = {}
for step = 1, 7 do
    part.CFrame = CFrame.new(step % 3, 0, 0)
    viewport.Size = UDim2.fromOffset(200 + step % 3, 100)
    if step == 5 then
        other.Transparency = 0.5
    elseif step == 6 then
        other.Transparency = 0
        other.Name = "Renamed"
    end
    uris[step] = Check(root, "viewport").nodes[Id(viewport)].image.uri
end
assert(uris[4] == uris[1], "the same world and size, reached again")
assert(uris[2] ~= uris[1] and uris[3] ~= uris[2])
assert(uris[5] ~= uris[2], "a part's change")
assert(uris[6] ~= uris[3], "a part's name")
"#, &[]);
}

/// A retained session's ViewportFrame snapshots reuse each unchanged instance's entry and JSON: through random changes
/// of a world (moves, colours, names, parents, references whose targets are destroyed and made again, attributes, the
/// camera, the frame's size) each snapshot is the one-shot export's (Check compares them: the picture's URI is the
/// digest of the JSON), every reused entry equals the instance made anew, and a still world makes no entry again
#[test]
fn viewport_snapshots_reuse_unchanged_instances_byte_for_byte() {
    super::viewport::VERIFY_IN_TEST.with(|on| on.set(true));
    let mismatches = super::viewport::mismatches();
    run(crate::engine::options(), r#"
local root = Instance.new("ScreenGui")
local viewport = Instance.new("ViewportFrame", root)
viewport.Size = UDim2.fromOffset(200, 100)
local camera = Instance.new("Camera")
viewport.CurrentCamera = camera
local world = Instance.new("WorldModel", viewport)
local models = { Instance.new("Model", world), Instance.new("Model", world) }
local parts = {}
for i = 1, 24 do
    local part = Instance.new("Part", models[i % 2 + 1])
    part.Name = "P" .. i
    part.Size = Vector3.new(1, i % 3 + 1, 1)
    parts[i] = part
end
local link = Instance.new("ObjectValue", world)
link.Value = parts[3]
local joint = Instance.new("Motor6D", parts[1])
joint.Part0 = parts[1]
joint.Part1 = parts[2]
local seed = 7
local function rand(n)
    seed = (seed * 1103515245 + 12345) % 2147483648
    return seed % n + 1
end
local check = 0
for step = 1, 160 do
    local op = rand(10)
    local part = parts[rand(#parts)]
    if op == 1 then
        part.CFrame = CFrame.new(rand(9), rand(9), rand(9))
    elseif op == 2 then
        part.Color = Color3.new(rand(10) / 10, 0, 1)
    elseif op == 3 then
        part.Name = "N" .. step
    elseif op == 4 then
        part.Parent = models[rand(2)]
    elseif op == 5 then
        local target = parts[2]
        target:Destroy()
        local made = Instance.new("Part", models[1])
        made.Name = "Made" .. step
        parts[2] = made
        if rand(2) == 1 then joint.Part1 = made end
    elseif op == 6 then
        part:SetAttribute("Tick", step)
    elseif op == 7 then
        camera.CFrame = CFrame.new(0, 0, 10 + rand(5))
    elseif op == 8 then
        viewport.Size = UDim2.fromOffset(200 + rand(3), 100)
    elseif op == 9 then
        link.Value = parts[rand(#parts)]
    else
        joint.Transform = CFrame.Angles(0, rand(6) / 6, 0)
    end
    if rand(3) ~= 1 then
        check += 1
        Check(root, "step " .. step)
    end
end
assert(check > 80)
"#, &[]);
    assert_eq!(super::viewport::mismatches(), mismatches, "a reused entry or a joined snapshot differs from one made anew");
    // A still world: its second and later snapshots make no entry again; moving one part makes only its own
    let built = || super::viewport::BUILT_IN_TEST.with(std::cell::Cell::get);
    let before = built();
    run(crate::engine::options(), r#"
local root = Instance.new("ScreenGui")
local viewport = Instance.new("ViewportFrame", root)
viewport.Size = UDim2.fromOffset(200, 100)
local world = Instance.new("WorldModel", viewport)
local parts = {}
for i = 1, 30 do
    parts[i] = Instance.new("Part", world)
end
Check(root, "first")
for step = 1, 10 do
    parts[1].CFrame = CFrame.new(step, 0, 0)
    Check(root, "moved " .. step)
end
"#, &[]);
    let made = built() - before;
    assert!((32..=32 + 10 * 2).contains(&made), "{made} entries made for a 30-part world and 10 moves of one part");
    super::viewport::VERIFY_IN_TEST.with(|on| on.set(false));
}

pub(super) fn options(width: f64, height: f64, pixel_scale: f64) -> Options {
    let mut options = Options { pixel_scale, ..crate::engine::options() };
    options.profile.device.viewport = Some((width, height));
    options
}

/// The selection highlight (measured in sim captures of a 0.747 client, notes/interaction.md "Gamepad selection"):
/// SelectionBox.png as a 9-slice over GuiService.SelectedObject's rect grown by 14 px, last in its ScreenGui's draw
/// list, clipped by nothing and turned with the object; a SelectionImageObject replaces it, placed in the object's
/// rect; it leaves with the selection. The retained export agrees with a one-shot one at every step.
#[test]
fn selection_highlight_follows_the_selected_object() {
    run(
        options(800.0, 600.0, 1.0),
        r##"
local GuiService = game:GetService("GuiService")
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local Clip = Instance.new("Frame", Root)
Clip.Position = UDim2.fromOffset(60, 60)
Clip.Size = UDim2.fromOffset(240, 120)
Clip.ClipsDescendants = true
local A = Instance.new("TextButton", Clip)
A.Position = UDim2.fromOffset(3, 3)
A.Size = UDim2.fromOffset(120, 50)
local Over = Instance.new("Frame", Root)
Over.ZIndex = 5
Over.Size = UDim2.fromOffset(100, 100)
local HL = 4294967295
assert(Check(Root, "nothing selected").nodes[HL] == nil, "a highlight without a selection")
GuiService.SelectedObject = A
local S = Check(Root, "selected")
local Node = S.nodes[HL]
assert(Node, "no highlight")
assert(Same(Node.rect, { 49, 49, 148, 78 }), "rect " .. table.concat(Node.rect, ","))
assert(Node.clip == nil, "clipped")
assert(Node.image.uri == "rbxasset://textures/ui/SelectionBox.png" and Node.image.scaleType == "Slice", Node.image.uri)
assert(Same(Node.image.sliceCenter, { 19, 19, 43, 43 }), "slice")
local Draw = S.layers[1].draw
assert(Draw[#Draw] == HL, "not drawn last in its ScreenGui")
assert(#Check(Root, "unchanged").rebuilt == 0, "an unchanged highlight was sent again")
A.Rotation = 30
assert(Check(Root, "turned").nodes[HL].matrix, "the highlight does not turn with the object")
A.Rotation = 0
local Custom = Instance.new("Frame")
Custom.Size = UDim2.new(1, 20, 0.5, 10)
Custom.Position = UDim2.new(0, -10, 0.5, 0)
Custom.BackgroundColor3 = Color3.fromRGB(255, 200, 0)
A.SelectionImageObject = Custom
Node = Check(Root, "custom").nodes[HL]
assert(Same(Node.rect, { 53, 88, 140, 35 }), "custom rect " .. table.concat(Node.rect, ","))
assert(Node.image == nil and Node.bg.transparency == 0, "custom appearance")
GuiService.SelectedObject = nil
assert(Check(Root, "deselected").nodes[HL] == nil, "the highlight stayed")
"##,
        &[],
    );
}

#[test]
fn export_mixed_pens_after_a_combining_mark() {
    use crate::engine::text::{FontPaths, Glyph, LayoutParams, TextEngine, layout::round_pen};

    let absent = "no-fonts-for-export-test".to_string();
    let mut text = TextEngine::new(FontPaths { cache: absent.clone(), content_root: Some(absent), fonts: None });
    let family = "rbxasset://fonts/families/SourceSansPro.json";
    let face = text.fonts.register_test_face(family);
    // Fix the advances at the shaping boundary. The label still truncates, reorders
    // and exports through the normal paths, with the test font's own brackets and ellipsis.
    for source in ["x\u{301}אב", "x\u{301}א(ב)ג"] {
        let mut params = LayoutParams::new(source.as_bytes(), family, 400.0, "normal", 10.0, 1.0);
        // Prime only the shape used below. The zero-width layout cannot match the label.
        params.max_width = Some(0.0);
        assert_eq!(text.layout_plain(&params).face, Some(face));
        let mut glyphs: Vec<_> = source.char_indices().map(|(at, c)| {
            let advance = match c {
                'x' => 10.375,
                '\u{301}' => 0.0,
                _ => 10.25,
            };
            Glyph {
                glyph: c as u32, face, x: 0.0, x_offset: 0.0, advance, cluster: at as u32 + 1, joined: at as u32 + 1, code: c as u32,
                size: 10.0, run: 0, pen: 0.0, end: 0.0, offset: 0.0, rise: 0.0,
            }
        }).collect();
        round_pen(std::slice::from_mut(&mut glyphs));
        text.set_test_shape(source, glyphs);
    }
    let dots = text.ellipsis(face, 10.0);
    let box_width = 21.0 + dots.1;
    let dot = &dots.0[0];
    // (the Hebrew starts at its whole pixel, 10, and is 10.25 px wide)
    let dot_x = 20.25 + dot.offset;
    // (it takes the place of the hidden Hebrew, on that pixel)
    let moved_x = 10.0 + dot.x_offset;
    let open = text.face(face).font.cmap.lookup('(' as u32).unwrap();
    let close = text.face(face).font.cmap.lookup(')' as u32).unwrap();
    let source = format!(r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
local Label = Instance.new("TextLabel", Root)
Label.Size = UDim2.fromOffset(160, 40)
Label.FontFace = Font.new("{family}")
Label.TextSize = 10
local function Line(Name)
	return Check(Root, Name).nodes[Id(Label)].text.lines[1]
end

Label.Text = "x\u{{301}}אב"
local Full = Line("whole pixels")
assert(Full.width == 31 and Full.glyphs[3][3] == 10 and Full.glyphs[4][3] == 20)
Label.Rotation = 1
local Exact = Line("exact pens").glyphs
assert(Exact[2][3] == 10.375 and Exact[3][3] == 10 and Exact[4][3] == 20.25)
Label.MaxVisibleGraphemes = 2
local Part = Line("logical prefix")
assert(Part.shown == 3 and Same(Part.glyphs[3], Exact[4]) and Same(Part.glyphs[4], Exact[3]))

Label.MaxVisibleGraphemes = -1
Label.Text = "x\u{{301}}א(ב)ג"
local Brackets = Line("mirrored brackets").glyphs
assert(Brackets[4][2] == {open} and Brackets[4][3] == 20.25)
assert(Brackets[6][2] == {close} and Brackets[6][3] == 40.75)
Label.MaxVisibleGraphemes = 3
local Prefix = Line("revealed opening bracket")
assert(Prefix.shown == 4 and Same(Prefix.glyphs[3], Brackets[6]) and Same(Prefix.glyphs[4], Brackets[7]))

Label.MaxVisibleGraphemes = -1
Label.TextTruncate = Enum.TextTruncate.AtEnd
Label.Size = UDim2.fromOffset({box_width}, 40)
local Cut = Line("truncated after the first Hebrew letter")
assert(Cut.width == {box_width} and Cut.glyphs[4][2] == {dot_id} and Cut.glyphs[4][3] == {dot_x}, `{{Cut.width}} {{Cut.glyphs[4][2]}} {{Cut.glyphs[4][3]}}`)
Label.MaxVisibleGraphemes = 1
local Moved = Line("ellipsis after the mark")
assert(Moved.shown == 2 and Moved.ellipsis == {count} and Moved.glyphs[4][3] == {moved_x}, `{{Moved.shown}} {{Moved.ellipsis}} {{Moved.glyphs[4][3]}}`)
"#, dot_id = dot.glyph, count = dots.0.len());
    run_with_text(options(800.0, 600.0, 1.0), &source, &[], Some(text));
}

/// runtime/tests/export_cache.luau: after every change the retained export (the client's view of
/// its updates) equals a one-shot export, and unchanged / unrelated nodes are not rebuilt.
#[test]
fn export_cache_geometry_decorations_text_ordering() {
    run(
        options(800.0, 600.0, 1.5),
        r##"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
Root.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
local Holder = Instance.new("Frame", Root)
Holder.Position = UDim2.fromOffset(50, 40)
Holder.Size = UDim2.fromOffset(400, 250)
Holder.ClipsDescendants = true
local A, B = Instance.new("TextLabel", Holder), Instance.new("Frame", Holder)
A.Size = UDim2.fromOffset(180, 70)
A.Text = "Cached geometry"
B.Size = UDim2.fromOffset(70, 60)
local Corner = Instance.new("UICorner", A)
local Stroke = Instance.new("UIStroke", A)
local Gradient = Instance.new("UIGradient", Stroke)

local function Run(Name) return Check(Root, Name) end
Run("initial")
Run("retain stable branch")
-- Cache.Branches[Holder] unchanged: nothing was rebuilt
assert(#Run("unchanged retained branch").rebuilt == 0, "unchanged branch was rebuilt")
Holder.Position = UDim2.fromOffset(65.25, 62.75)
Run("translate cached appearance")
A.Size = UDim2.fromOffset(190, 90)
Corner.CornerRadius = UDim.new(0.3, 2)
Run("resize decorations")
Holder.Rotation = 12
Run("rotate ancestor")
Gradient.Color = ColorSequence.new(Color3.fromRGB(255, 0, 50), Color3.fromRGB(0, 80, 255))
Run("stroke gradient grandchild")
A.BackgroundColor3 = Color3.fromRGB(20, 30, 40)
A.Text = "Changed content"
Run("appearance and text")
A.RichText = true
A.TextWrapped = true
A.Text = '<font color="#ff8800">Rich text</font> with <u>wrapped runs</u> and "quoted" text'
Run("rich multiline content")
Holder.Position = UDim2.fromOffset(72.5, 65.125)
Run("translate cached rich lines")
A.TextTransparency = 0.35
A.MaxVisibleGraphemes = 12
Run("cached text appearance invalidation")
A.TextSize = 19
Run("cached glyph size invalidation")
A.Size = UDim2.fromOffset(120, 130)
Run("cached rich wrapping invalidation")
A.LineHeight = 1.4
Run("cached rich line height invalidation")
A.TextScaled = true
Run("cached scaled text invalidation")
Holder.Position = UDim2.fromOffset(80, 70)
Run("translate cached scaled text")
A.TextScaled = false
for _, Value in { 0.1, 1 / 3, math.pi, 2 ^ -24, -1e-7 } do
	A.Position = UDim2.new(Value / 100, 0, Value / 100, 0)
	A.Rotation = Value
	Run("serialized numeric precision")
end
A.ZIndex, B.ZIndex = 3, 1
Run("sibling order")
Root.ZIndexBehavior = Enum.ZIndexBehavior.Global
Run("global order")
A.Text = "Changed while globally ordered"
Run("global appearance invalidates retained sibling branch")
Root.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
Run("restore sibling order")
Holder.Visible = false
Run("hide retained branch")
A.Text = "Changed while hidden"
Run("hidden appearance change")
Holder.Visible = true
Run("show updated branch")
B.Name = "Renamed"
B.Parent = Root
Run("rename and reparent")
B:Destroy()
Run("destroy")

local Unrelated = Instance.new("Frame", Root)
Unrelated.Size = UDim2.fromOffset(20, 20)
local Folder = Instance.new("Folder", Holder)
local NestedFolder = Instance.new("Folder", Folder)
local Nested = Instance.new("Frame", NestedFolder)
Nested.Size = UDim2.fromOffset(25, 25)
local NestedLabel = Instance.new("TextLabel", Nested)
NestedLabel.Size = UDim2.fromOffset(20, 20)
Run("independent hierarchy branches")
-- Cache.Nodes[Unrelated].Node identity from here on: Unrelated is never rebuilt
local function Unchanged(Name, Message)
	assert(not table.find(Run(Name).rebuilt, Id(Unrelated)), Message or `{Name}: rebuilt unrelated branch`)
end
Folder.Name = "RenamedFolder"
Unchanged("ancestor folder rename updates descendant paths", "rename invalidated unrelated branch")
Folder.Parent = Root
Unchanged("folder subtree reparent updates paths and GUI parent ids", "reparent invalidated unrelated branch")
Corner.Parent = Nested
Unchanged("decoration reparent invalidates both owners")
Gradient.Parent = Nested
Unchanged("nested stroke gradient reparent invalidates both owners")
Gradient.Parent = Stroke
Unchanged("stroke gradient reattachment")
Corner:Destroy()
Unchanged("decoration destruction invalidates owner")
Folder:Destroy()
Unchanged("subtree destruction", "destroy invalidated unrelated branch")
local Empty = Instance.new("Frame", Root)
local Removed = Instance.new("Frame", Empty)
Run("branch before final child removed")
Removed:Destroy()
Run("empty branch after final child removed")
Run("empty branch remains empty")
local Scale = Instance.new("UIScale", Holder)
Scale.Scale = 0.8
Run("inherited scale invalidates descendant records")
Scale.Scale = 1
Run("restore inherited scale")
"##,
        &[],
    );
}

/// runtime/tests/export_order.luau: draw lists (Sibling / Global, nested CanvasGroups, scroll bar
/// entries, disabled roots, automatic-size suppression) with and without a presentation cache.
#[test]
fn export_order_sibling_global_groups_and_automatic_size() {
    run(
        options(800.0, 600.0, 1.0),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local Names = {}
local function Make(Class, Name, Parent, Z)
	local Object = Instance.new(Class, Parent)
	Object.Name = Name
	Object.Size = UDim2.fromOffset(100, 100)
	Object.ZIndex = Z
	Names[Id(Object)] = Name
	return Object
end
local A = Make("Frame", "A", Root, 2)
Make("Frame", "AChild", A, 0)
Make("Frame", "B", Root, 1)
local Group = Make("CanvasGroup", "Group", Root, 3)
Make("Frame", "GChild", Group, 0)
local Scroll = Make("ScrollingFrame", "Scroll", Group, 1)
Make("Frame", "ScrollChild", Scroll, 2)
local Nested = Make("CanvasGroup", "Nested", Group, 4)
Make("Frame", "NestedChild", Nested, 1)
local Hidden = Make("Frame", "Hidden", Root, 0)
Hidden.Visible = false
Make("Frame", "HiddenChild", Hidden, 0)
local function Describe(Draw)
	local Result = {}
	for _, Entry in Draw do
		if type(Entry) == "table" then
			table.insert(Result, { group = Names[Entry.group], draw = Describe(Entry.draw) })
		else
			table.insert(Result, if Entry < 0 then Names[-Entry] .. ":bars" else Names[Entry])
		end
	end
	return Result
end
local GroupDraw = { group = "Group", draw = { "Group", "GChild", "Scroll", "Scroll:bars", "ScrollChild",
	{ group = "Nested", draw = { "Nested", "NestedChild" } } } }
-- Under Global a CanvasGroup is a group of itself alone and its descendants draw among every object by ZIndex, then tree
-- order (Studio 0.751.630, ui-draw/canvasgroup 2026-12-18-022947-1f18ef under a new ScreenGui's Global ZIndexBehavior):
-- AChild 0, GChild 0; B 1, Scroll 1 (its bars after it), NestedChild 1; A 2, ScrollChild 2; Group 3; Nested 4
local GlobalDraw = { "AChild", "GChild", "B", "Scroll", "Scroll:bars", "NestedChild", "A", "ScrollChild",
	{ group = "Group", draw = { "Group" } }, { group = "Nested", draw = { "Nested" } } }
local function Check(Mode, Expected)
	Root.ZIndexBehavior = Enum.ZIndexBehavior[Mode]
	assert(Same(Describe(Fresh(Root).layers[1].draw), Expected), `{Mode}: draw topology changed`)
	assert(Same(Describe(FreshCacheDraw(Root)), Expected), `{Mode}: draw topology changed (presentation cache)`)
end
Check("Sibling", { "B", "A", "AChild", GroupDraw })
Check("Global", GlobalDraw)
Root.Enabled = false
Check("Sibling", {})
Check("Global", {})
Root.Enabled = true
local Clip = Make("Frame", "Clip", Root, 5)
Clip.Size = UDim2.fromOffset(20, 20)
Clip.ClipsDescendants = true
local Auto = Make("Frame", "Auto", Clip, 1)
Auto.Position = UDim2.fromOffset(100, 100)
Auto.AutomaticSize = Enum.AutomaticSize.XY
Make("Frame", "AutoChild", Auto, 1)
local AutoGroup = Make("CanvasGroup", "AutoGroup", Clip, 2)
AutoGroup.Position = UDim2.fromOffset(100, 100)
AutoGroup.AutomaticSize = Enum.AutomaticSize.XY
Make("Frame", "AutoGroupChild", AutoGroup, 1)
Check("Sibling", { "B", "A", "AChild", GroupDraw, "Clip" })
Check("Global", { "AChild", "GChild", "B", "Scroll", "Scroll:bars", "NestedChild", "A", "ScrollChild",
	{ group = "Group", draw = { "Group" } }, { group = "Nested", draw = { "Nested" } }, "Clip" })
Instance.new("UIListLayout", Auto)
Check("Sibling", { "B", "A", "AChild", GroupDraw, "Clip", "AutoChild" })
-- (AutoChild, ZIndex 1, after NestedChild in tree order)
Check("Global", { "AChild", "GChild", "B", "Scroll", "Scroll:bars", "NestedChild", "AutoChild", "A", "ScrollChild",
	{ group = "Group", draw = { "Group" } }, { group = "Nested", draw = { "Nested" } }, "Clip" })
"#,
        &[],
    );
}

/// A culled AutomaticSize object (its centre outside its clip, turned or not) and its own children draw nothing, their
/// children do; a culled text object keeps itself; a culled CanvasGroup takes its whole content (sim client 0.747,
/// fixtures/stories-autosize-cull6.luau)
#[test]
fn culled_automatic_size_objects_leave_their_grandchildren_drawn() {
    run(
        Options { clips_descendants_supports_rotation: true, ..options(800.0, 600.0, 1.0) },
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local Names = {}
local function Make(Class, Name, Parent)
	local Object = Instance.new(Class, Parent)
	Object.Name = Name
	Object.Size = UDim2.fromOffset(100, 100)
	Names[Id(Object)] = Name
	return Object
end
local Clip = Make("Frame", "Clip", Root)
Clip.Size = UDim2.fromOffset(20, 20)
Clip.ClipsDescendants = true
local function Card(Name, Class, Rotation)
	local Card = Make(Class, Name, Clip)
	Card.Position = UDim2.fromOffset(0, 15)
	Card.AutomaticSize = Enum.AutomaticSize.Y
	Card.Rotation = Rotation or 0
	local Mid = Make("Frame", Name .. "Mid", Card)
	Make("Frame", Name .. "Grand", Mid)
	return Card
end
Card("Plain", "Frame")
Card("Turned", "Frame", 3)
Card("Text", "TextLabel")
Card("Group", "CanvasGroup")
local Draw = {}
for _, Entry in Fresh(Root).layers[1].draw do
	table.insert(Draw, if type(Entry) == "table" then "group" else Names[Entry])
end
assert(Same(Draw, { "Clip", "PlainGrand", "TurnedGrand", "Text", "TextGrand" }), table.concat(Draw, ","))
"#,
        &[],
    );
}

/// Which objects outside their clip Studio still draws something of (data/studio/outside-clip.json: UIStrokes, UIShadows, borders
/// and texts that reach into the clip, by how far the rect is from it, what clips and what is turned): each way of exporting
/// leaves out the same ones
#[test]
fn objects_outside_their_clip_are_left_out_as_in_studio() {
    // (the live export doesn't send what its clip hides entirely)
    left_out_as_recorded("data/studio/outside-clip.json", true);
}

/// The same at the four edges of the screen, in a client (data/studio/screen-edge.json: 1/64 px over the edge, touching it and
/// 1/64 px off it, unturned, turned by 180, 90, 45 and 30 degrees, in groups, clips, turned parents and parents that are off the
/// screen themselves). Every recorded object is in each export.
#[test]
fn objects_off_the_screen_are_left_out_as_in_studio() {
    left_out_as_recorded("data/studio/screen-edge.json", false);
}

/// A picture that is a part of a larger screen (`--camera`) says so, for the screen's edge is where the screen's is
#[test]
fn a_part_of_a_screen_says_its_size() {
    let mut options = options(400.0, 300.0, 1.0);
    let assert = |options, wanted: &str| run(options, &format!(r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Export(Root)
local Screen = Fresh(Root).viewport.screen
assert({wanted}, if Screen then table.concat(Screen, ", ") else "none")
"#), &[]);
    assert(options.clone(), "Screen == nil");
    options.profile.device.camera = Some((800.0, 600.0));
    assert(options, "Same(Screen, { 800, 600 })");
}

/// Compares every recorded object with what each export leaves out. With `unsent` the live export may miss objects that Studio
/// doesn't draw.
fn left_out_as_recorded(file: &str, unsent: bool) {
    let root = crate::native_dir().parent().unwrap();
    let recorded: Json = serde_json::from_str(&std::fs::read_to_string(root.join(file)).unwrap()).unwrap();
    for scene in recorded["scenes"].as_array().unwrap() {
        let file = scene["scene"].as_str().unwrap();
        let [width, height] = [0, 1].map(|i| scene["viewport"][i].as_f64().unwrap());
        let drawn = scene["drawn"].as_object().unwrap().iter().map(|(name, drawn)| format!("[{name:?}] = {drawn},")).collect::<String>();
        let build = std::fs::read_to_string(root.join(file)).unwrap();
        run(
            Options { clips_descendants_supports_rotation: true, ..options(width, height, recorded["scale"].as_f64().unwrap()) },
            &format!(
                r#"
local Build = (function()
{build}
end)()
local Drawn = {{ {drawn} }}
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
Root.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
local Target = Instance.new("Frame", Root)
Target.Size = UDim2.fromOffset({width}, {height})
Build(Target)
local Exports = {{ ["one-shot"] = Fresh(Root).nodes, live = Export(Root).nodes }}
Presentation(true)
Exports.presentation = Export(Root).nodes
for Way, Nodes in Exports do
	local Off, Missing = {{}}, table.clone(Drawn)
	for _, Node in Nodes do
		local Studio = Drawn[Node.name]
		if Studio ~= nil then
			Missing[Node.name] = nil
			if LeftOut(Node, {width}, {height}) == Studio then
				table.insert(Off, `{{Node.name}} (drawn in Studio: {{Studio}})`)
			end
		end
	end
	for Name, Studio in Missing do
		if Studio or Way ~= "live" or not {unsent} then
			table.insert(Off, `{{Name}} (not exported)`)
		end
	end
	assert(#Off == 0, `{file}, {{Way}} export: {{#Off}} objects differ: {{table.concat(Off, ", ")}}`)
end
"#
            ),
            &[],
        );
    }
}

/// An object in a turned parent is hit where it shows, also when its own unturned rect lies outside the clip; one that is only
/// turned itself is not (`hits` in data/studio/outside-clip.json: GetGuiObjectsAtPosition in a Studio 0.751 play test's client)
#[test]
fn an_object_in_a_turned_parent_is_hit_where_it_shows() {
    let root = crate::native_dir().parent().unwrap();
    let recorded: Json = serde_json::from_str(&std::fs::read_to_string(root.join("data/studio/outside-clip.json")).unwrap()).unwrap();
    let build = std::fs::read_to_string(root.join(recorded["hits"]["scene"].as_str().unwrap())).unwrap();
    let listed = |point: &Json| point["listed"].as_array().unwrap().iter().map(|name| name.as_str().unwrap()).collect::<Vec<_>>().join(",");
    let points = recorded["hits"]["points"].as_array().unwrap().iter();
    let points = points.map(|point| format!("{{ X = {}, Y = {}, Listed = {:?} }},", point["at"][0], point["at"][1], listed(point))).collect::<String>();
    run(
        Options { clips_descendants_supports_rotation: true, ..options(1500.0, 900.0, 1.25) },
        &format!(
            r#"
local Build = (function()
{build}
end)()
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
Root.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
Build(Root)
Export(Root)
for _, Point in {{ {points} }} do
	-- topmost first: every object here lies on its parent
	local Hit = {{}}
	for _, Object in Root:GetDescendants() do
		if Contains(Object, Point.X, Point.Y) then
			table.insert(Hit, 1, Object.Name)
		end
	end
	local Listed = table.concat(Hit, ",")
	assert(Listed == Point.Listed, `{{Point.X}}, {{Point.Y}}: {{Listed}}, in Studio {{Point.Listed}}`)
end
"#
        ),
        &[],
    );
}

/// An object with a negative width or height is exported as one of the usual size on the area it covers: the same node, bar its
/// name, id and parent, and the same clip for what it holds (data/studio/negative-sizes.luau, negative-size-kinds.luau: the
/// four rows of each look alike in Studio)
#[test]
fn a_negative_size_exports_the_area_it_covers() {
    let scene = |name: &str| std::fs::read_to_string(crate::native_dir().parent().unwrap().join("data/studio").join(name)).unwrap();
    run(
        options(2240.0, 520.0, 1.25),
        &format!(
            r#"
local Scenes = {{
	{{ 112, 78, (function()
{}
end)() }},
	{{ 104, 61, (function()
{}
end)() }},
}}
for Index, Scene in Scenes do
	local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
	Root.IgnoreGuiInset = true
	local Target = Instance.new("Frame", Root)
	Target.Size = UDim2.fromOffset(2240, 520)
	Scene[3](Target)
	-- The nodes with the scene moved by (X, Y), by their parent's name and their own
	local function Nodes(X, Y)
		Target.Position = UDim2.fromOffset(X, Y)
		if X == 0 and Y == 0 then Check(Root, "retained") end
		local List, Names, ByName = Fresh(Root).nodes, {{}}, {{}}
		for _, Node in List do Names[Node.id] = Node.name end
		for _, Node in List do
			ByName[`{{Names[Node.parent] or ""}}/{{Node.name}}`] = Node
			for _, Key in {{ "id", "name", "path", "parent", "order" }} do Node[Key] = nil end
			if Node.viewport then
				-- (they hold the frame's own id and AbsolutePosition)
				Node.image.uri, Node.viewport.instances = nil, nil
			end
		end
		return ByName
	end
	local Usual, Compared = Nodes(0, 0), 0
	local function Compare(Moved, Name, UsualName)
		local Node, Other = Moved[Name], Usual[UsualName]
		assert(Node and Other, Name)
		if Name:find("/Inner$") then
			-- (placed by a scale of its parent's own negative size)
			Node.rect, Other.rect = nil, nil
		end
		for Key in Other do assert(Same(Node[Key], Other[Key]), `{{Name}}: {{Key}}`) end
		for Key in Node do assert(Other[Key] ~= nil, `{{Name}}: {{Key}}`) end
		Compared += 1
	end
	for Row, Sign in {{ "-1 1", "1 -1", "-1 -1" }} do
		local Moved = Nodes(0, -Row * Scene[1])
		for UsualName in Usual do
			if UsualName:find(" 1 1") then
				Compare(Moved, (UsualName:gsub(" 1 1", " " .. Sign, 1)), UsualName)
			end
		end
	end
	if Index == 2 then
		local Moved = Nodes(-100, 0)
		for _, Kind in {{ "Spread", "Border" }} do
			Compare(Moved, `Frame/{{Kind}} -44x0`, `Frame/{{Kind}} 44x0`)
			Compare(Moved, `Frame/{{Kind}} 0x-28`, `Frame/{{Kind}} 0x28`)
		end
	end
	assert(Compared == Scene[2], `{{Compared}} compared`)
	Root:Destroy()
end
"#,
            scene("negative-sizes.luau"),
            scene("negative-size-kinds.luau"),
        ),
        &[],
    );
}

/// A ScrollingFrame of a negative size keeps its rect: its window and bars go by it
#[test]
fn a_scrolling_frame_keeps_its_negative_size() {
    run(
        options(400.0, 300.0, 1.0),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local Scroller = Instance.new("ScrollingFrame", Root)
Scroller.Position = UDim2.fromOffset(200, 50)
Scroller.Size = UDim2.fromOffset(-100, 80)
assert(Same(Check(Root, "scroller").nodes[Id(Scroller)].rect, { 200, 50, -100, 80 }))
"#,
        &[],
    );
}

/// A scroll bar's thumb follows the lengths a script reads, which float32 leaves a little off where the frame's end or its canvas's
/// passes a power of two: `scroll.read` has them there, and only there (Studio 0.751, recording ui-draw/scroll-thumb-ties-3: 480
/// frames, bars 7_4 and 7_5 here)
#[test]
fn a_scroll_bars_lengths_are_the_ones_a_script_reads() {
    run(
        options(1200.0, 900.0, 1.0),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
for Column, Read in { [4] = { 5, 59.9999695, 8, 159.999969 }, [5] = false } do
	local Scroller = Instance.new("ScrollingFrame", Root)
	Scroller.Position = UDim2.new(0, Column * 10, Column / 41 / 900, 459)
	Scroller.Size = UDim2.fromOffset(8, 60)
	Scroller.CanvasSize = UDim2.fromOffset(0, 160)
	Scroller.ScrollBarThickness = 3
	Scroller.BorderSizePixel = 0
	local Scroll = Check(Root, "scroller").nodes[Id(Scroller)].scroll
	assert(if Read then Same(Scroll.read, Read) else Scroll.read == nil, `bar {Column}`)
end
"#,
        &[],
    );
}

/// A color emoji has no stroke of any kind: it shows at its text's own transparency alone, also with a stroke of 0 px, which draws
/// the letter beside it once more (data/studio/emoji-strokes.json). The same in a BillboardGui, whose letters are drawn another way
#[test]
fn an_emoji_shows_as_studio_shows_it_whatever_its_stroke() {
    let root = crate::native_dir().join("../data/studio");
    let recorded: Json = serde_json::from_str(&std::fs::read_to_string(root.join("emoji-strokes.json")).unwrap()).unwrap();
    let texts = recorded["texts"].as_object().unwrap();
    assert_eq!(texts.len(), 72);
    let texts = texts.iter().map(|(name, colors)| format!("{name} = {},", colors.to_string().replace('[', "{").replace(']', "}"))).collect::<String>();
    let build = std::fs::read_to_string(root.join("emoji-strokes.luau")).unwrap();
    run(
        options(1285.0, 650.0, 1.25),
        &format!(
            r#"
local Build = (function()
{build}
end)()
local Texts = {{ {texts} }}
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Build(Root)
local Wrong = {{}}
local function Compare(Name, What, Ours, Studio)
	for Channel = 1, 3 do
		if math.abs(Ours[Channel] - Studio[Channel]) > 1 then
			table.insert(Wrong, `{{Name}}'s {{What}} is {{table.concat(Ours, " ")}}, not {{table.concat(Studio, " ")}}`)
			return
		end
	end
end
for _, Node in Check(Root, "strokes").nodes do
	local Studio = Texts[Node.name]
	if Studio then
		local Screen = SeenColors(Node, false)
		Compare(Node.name, "letter", Screen[1], Studio[1])
		Compare(Node.name, "emoji", Screen[2], Studio[2])
		Compare(Node.name, "emoji in a BillboardGui", SeenColors(Node, true)[2], Studio[2])
		Texts[Node.name] = nil
	end
end
assert(next(Texts) == nil, "a text is not exported")
assert(#Wrong == 0, `{{#Wrong}} differ: {{table.concat(Wrong, "; ")}}`)
"#
        ),
        &[],
    );
}

/// Which strokes Studio draws around a text's letters (data/studio/text-strokes.json): every kind of UIStroke, alone and two in a
/// row, with and without TextStroke, on a run in a `<stroke>` tag and on one beside it
#[test]
fn a_text_has_the_strokes_studio_draws() {
    let root = crate::native_dir().join("../data/studio");
    let recorded: Json = serde_json::from_str(&std::fs::read_to_string(root.join("text-strokes.json")).unwrap()).unwrap();
    let texts = recorded["texts"].as_object().unwrap();
    assert_eq!(texts.len(), 170);
    let texts = texts.iter().map(|(name, runs)| format!("{name} = {{ \"{}\", \"{}\" }},", runs[0].as_str().unwrap(), runs[1].as_str().unwrap())).collect::<String>();
    let build = std::fs::read_to_string(root.join("text-strokes.luau")).unwrap();
    run(
        options(1285.0, 650.0, 1.25),
        &format!(
            r#"
local Build = (function()
{build}
end)()
local Texts = {{ {texts} }}
local Colors = {{ red = {{ 220, 30, 30 }}, blue = {{ 30, 30, 220 }}, green = {{ 30, 200, 60 }}, yellow = {{ 250, 230, 20 }} }}
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Build(Root)
local Wrong = {{}}
for _, Node in Check(Root, "strokes").nodes do
	for Run, Studio in Texts[Node.name] or {{}} do
		local Drawn = TextStrokes(Node, Run - 1)
		if not Same(Drawn, if Studio == "" then {{}} else {{ Colors[Studio] }}) then
			table.insert(Wrong, `{{Node.name}} {{Run}}: {{#Drawn}} strokes, not "{{Studio}}"`)
		end
	end
	Texts[Node.name] = nil
end
assert(next(Texts) == nil, "a text is not exported")
assert(#Wrong == 0, `{{#Wrong}} runs differ: {{table.concat(Wrong, ", ")}}`)
"#
        ),
        &[],
    );
}

/// The size a text's glow is as strong as: the laid-out TextSize, not yet whole device px, and a rich text's through the UIScale
/// once more, whatever its runs (Studio 0.751 at 1.5x, recordings ui-draw/text-glow-uiscale and text-glow-rich)
#[test]
fn a_texts_glow_takes_a_rich_texts_size_through_the_ui_scale_twice() {
    run(
        options(1200.0, 900.0, 1.5),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
for _, Case in {
	{ 17, 1, 25.5, 25.5 }, { 13, 0.75, 13.5, 10.125 }, { 10, 0.5, 7.5, 3.75 }, { 14, 1.25, 25.5, 31.875 }, { 12.9, 1.5, 27, 40.5 }, { 20, 2, 60, 120 },
} do
	for Rich, Expected in { [false] = Case[3], [true] = Case[4] } do
		local Label = Instance.new("TextLabel", Root)
		Label.Size = UDim2.fromOffset(200, 100)
		Label.FontFace = Font.fromEnum(Enum.Font.SourceSans)
		Label.TextSize = Case[1]
		Label.RichText = Rich
		Label.Text = if Rich then '<font size="40">H</font>' else "H"
		Instance.new("UIScale", Label).Scale = Case[2]
		local Shadow = Instance.new("UIShadow", Label)
		Shadow.Mode = Enum.ApplyShadowMode.Text
		Shadow.BlurRadius = UDim.new(0, 4)
		local Frames = Instance.new("UIShadow", Label)
		local Shadows = Check(Root, "shadow").nodes[Id(Label)].shadows
		assert(#Shadows == 2 and Shadows[2].size == nil, "a shadow of the frame has none")
		assert(Shadows[1].size == Expected, `{Case[1]} at {Case[2]}, rich {Rich}: {Shadows[1].size}`)
	end
end
"#,
        &[],
    );
}

/// A UITextSizeConstraint bounds a rich text's glow size after the second UIScale, not before it (Studio 0.751 at 1x, recording
/// ui-draw/text-glow-rich-sizes)
#[test]
fn a_rich_texts_glow_size_is_bounded_after_the_second_ui_scale() {
    run(
        options(1200.0, 900.0, 1.0),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
for _, Case in { { 0.5, 7.5 }, { 0.65, 12.35 }, { 0.8, 17 }, { 1.25, 17 }, { 2, 17 } } do
	local Label = Instance.new("TextLabel", Root)
	Label.Size = UDim2.fromOffset(60 / Case[1], 21)
	Label.FontFace = Font.fromEnum(Enum.Font.SourceSans)
	Label.TextSize = 30
	Label.RichText = true
	Label.Text = "H"
	Instance.new("UIScale", Label).Scale = Case[1]
	Instance.new("UITextSizeConstraint", Label).MaxTextSize = 17
	local Shadow = Instance.new("UIShadow", Label)
	Shadow.Mode = Enum.ApplyShadowMode.Text
	Shadow.BlurRadius = UDim.new(0, 8)
	local Size = Check(Root, "shadow").nodes[Id(Label)].shadows[1].size
	assert(Size == Case[2], `at {Case[1]}: {Size}`)
end
"#,
        &[],
    );
}

/// A rich TextScaled text's glow size is the size its search landed on rounded up, though its letters are drawn at that size rounded
/// down (Studio 0.751 at 1x, recording ui-draw/text-glow-rich-sizes). Where the search lands goes by the font's widths.
#[test]
fn a_rich_scaled_texts_glow_size_is_rounded_up() {
    if crate::engine::text::fonts::discover_content_root().is_none() {
        eprintln!("skipped: no Roblox install");
        return;
    }
    run(
        options(1200.0, 900.0, 1.0),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
for _, Case in { { 0.8, 13.6 }, { 1.25, 32.5 }, { 1.5, 46.5 }, { 2, 84 } } do
	local Label = Instance.new("TextLabel", Root)
	Label.Size = UDim2.fromOffset(60 / Case[1], 21)
	Label.FontFace = Font.fromEnum(Enum.Font.SourceSans)
	Label.TextSize = 14
	Label.TextScaled = true
	Label.RichText = true
	Label.Text = "H"
	Instance.new("UIScale", Label).Scale = Case[1]
	local Shadow = Instance.new("UIShadow", Label)
	Shadow.Mode = Enum.ApplyShadowMode.Text
	Shadow.BlurRadius = UDim.new(0, 8)
	local Size = Check(Root, "shadow").nodes[Id(Label)].shadows[1].size
	assert(Size == Case[2], `at {Case[1]}: {Size}`)
end
"#,
        &[],
    );
}

/// The outline of a selected object of a negative size goes 14 px out from the signed size, so it is smaller than the object,
/// and a SelectionImageObject's scales take the signed size (data/studio/negative-size-selected.luau in a client)
#[test]
fn a_negative_sizes_selection_outline_goes_by_the_signed_size() {
    run(
        options(600.0, 300.0, 1.0),
        r#"
local GuiService = game:GetService("GuiService")
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local Image = Instance.new("Frame")
Image.Position = UDim2.new(0.25, 5, 0.25, 0)
Image.Size = UDim2.new(1, 20, 1, 10)
for _, Case in {
	{ 1, 1, { 186, 86, 128, 88 }, { 230, 115, 120, 70 } },
	{ -1, 1, { 214, 86, 72, 88 }, { 200, 115, 80, 70 } },
	{ 1, -1, { 186, 114, 128, 32 }, { 230, 95, 120, 50 } },
	{ -1, -1, { 214, 114, 72, 32 }, { 200, 95, 80, 50 } },
} do
	local X, Y, Outline, Custom = table.unpack(Case)
	local Object = Instance.new("TextButton", Root)
	Object.Position = UDim2.fromOffset(if X < 0 then 300 else 200, if Y < 0 then 160 else 100)
	Object.Size = UDim2.fromOffset(100 * X, 60 * Y)
	GuiService.SelectedObject = Object
	for _, Rect in { Outline, Custom } do
		local Node = Check(Root, "selected").nodes[4294967295]
		assert(Same(Node.rect, Rect), `{X} {Y}: {table.concat(Node.rect, ", ")}`)
		Object.SelectionImageObject = Image
	end
	Object:Destroy()
end
"#,
        &[],
    );
}

/// A whole turn (AbsoluteRotation 360 or -360, 180 under 180, a child of a frame turned 360) is drawn turned: its node says
/// `turned` beside its translation's matrix; a turn cancelled to AbsoluteRotation 0 says nothing (sim client 0.747,
/// fixtures/rotation-probe-whole.luau)
#[test]
fn whole_turns_are_marked_turned() {
    run(
        options(800.0, 600.0, 1.5),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local function Make(Name, Parent, Rotation)
	local Object = Instance.new("Frame", Parent)
	Object.Name = Name
	Object.Position = UDim2.fromOffset(123, 11)
	Object.Size = UDim2.fromOffset(61, 41)
	Object.Rotation = Rotation
	return Object
end
local Plain = Make("Plain", Root, 0)
local Whole = Make("Whole", Root, 360)
local Back = Make("Back", Root, -360)
local Half = Make("Half", Make("HalfParent", Root, 180), 180)
local Inside = Make("Inside", Make("WholeParent", Root, 360), 0)
local Cancelled = Make("Cancelled", Make("Quarter", Root, 90), -90)
local Turn = Make("Turn", Root, 1)
local Nodes = {}
for _, Node in Fresh(Root).nodes do
	Nodes[Node.id] = Node
end
for _, Object in { Whole, Back, Half, Inside } do
	local Node = Nodes[Id(Object)]
	assert(Node.turned == true and Node.matrix ~= nil, Object.Name .. " is not marked turned")
end
for _, Object in { Plain, Cancelled, Turn } do
	assert(Nodes[Id(Object)].turned == nil, Object.Name .. " is marked turned")
end
"#,
        &[],
    );
}

/// runtime/tests/scene_presentation.luau: presentation mode retains culled nodes with their clip
/// provenance and scroll metadata (range, direction, zeroSensitive / enabled), without changing
/// the canonical node fields or draw lists; normal mode carries none of it.
#[test]
fn scene_presentation_clip_owners_and_scroll_metadata() {
    run(
        options(320.0, 240.0, 1.5),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local Frame = Instance.new("Frame", Root)
Frame.Size = UDim2.fromOffset(220, 180)
Frame.ClipsDescendants = true
local Scroll = Instance.new("ScrollingFrame", Frame)
Scroll.Size = UDim2.fromOffset(180, 120)
Scroll.CanvasSize = UDim2.fromOffset(180, 900)
Scroll.ScrollingDirection = Enum.ScrollingDirection.Y
local Nested = Instance.new("Frame", Scroll)
Nested.Size = UDim2.fromOffset(150, 400)
Nested.ClipsDescendants = true
local Label = Instance.new("TextLabel", Nested)
Label.Position = UDim2.fromOffset(10, 300)
Label.Size = UDim2.fromOffset(80, 40)
Label.Text = "retained row"
local Group = Instance.new("CanvasGroup", Scroll)
Group.Position = UDim2.fromOffset(0, 600)
Group.Size = UDim2.fromOffset(150, 80)
local GroupChild = Instance.new("Frame", Group)
GroupChild.Size = UDim2.fromOffset(30, 30)
local Before = Export(Root)
local function Run()
	-- Check compares with the one-shot export (count, canonical fields, draw lists)
	local Retained = Check(Root, "presentation")
	for _, Node in Retained.nodes do
		if Node.parent then
			assert(Retained.nodes[Node.parent], "missing retained parent")
		end
		for _, Owner in Node.clipOwners do
			assert(Retained.nodes[Owner], "missing clip owner")
		end
	end
	return Retained.nodes, Retained
end
Presentation(true)
local Nodes, Retained = Run()
assert(Retained.count > Before.count, "fixture must exercise exporter culling")
assert(Same(Nodes[Id(Label)].clipOwners, { Id(Frame), Id(Scroll), Id(Nested) }), "nested clip provenance lost")
-- (Root is a new ScreenGui, so Global: a CanvasGroup there clips nothing, and its child keeps only its ancestors' clips;
-- Studio 0.751.630, ui-draw/canvasgroup 2026-12-18-022947-1f18ef)
assert(Same(Nodes[Id(GroupChild)].clipOwners, { Id(Frame), Id(Scroll) }), "offscreen group subtree lost")
assert(Nodes[Id(Scroll)].scroll.presentation.direction == "Y")
assert(Nodes[Id(Scroll)].scroll.presentation.range[2] > 0)
Scroll.CanvasPosition = Vector2.new(0, 320)
Run()
Nested.Rotation = 360
Nodes = Run()
assert(Same(Nodes[Id(Label)].clipOwners, { Id(Frame), Id(Scroll) }), "modern rotated descendants retain ancestor clips; rotated owners add none")
Nested.Rotation = 0
Nested.ClipsDescendants = false
Nodes = Run()
assert(Same(Nodes[Id(Label)].clipOwners, { Id(Frame), Id(Scroll) }), "clip owner toggle was cached")

local AutoRow = Instance.new("Frame", Scroll)
AutoRow.Position = UDim2.fromOffset(0, 300)
AutoRow.Size = UDim2.fromOffset(80, 0)
AutoRow.AutomaticSize = Enum.AutomaticSize.Y
local AutoChild = Instance.new("Frame", AutoRow)
AutoChild.Size = UDim2.fromOffset(80, 40)
Scroll.CanvasPosition = Vector2.zero
Nodes, Retained = Run()
assert(Nodes[Id(AutoRow)].culled and Nodes[Id(AutoChild)].culled, "fixture must exercise zero-pose automatic culling")
assert(Nodes[Id(Scroll)].scroll.presentation.zeroSensitive, "automatic descendant did not invalidate scroll metadata")
assert(Nodes[Id(Scroll)].scroll.presentation.enabled == false, "zero-pose prediction must wait for authoritative draw lists")
local function DrawContains(Draw, Target)
	for _, Entry in Draw do
		if Entry == Target then
			return true
		end
		if type(Entry) == "table" and (Entry.group == Target or DrawContains(Entry.draw, Target)) then
			return true
		end
	end
	return false
end
assert(not DrawContains(Retained.layers[1].draw, Id(AutoChild)), "zero-pose suppressed descendant unexpectedly drawn")
Scroll.CanvasPosition = Vector2.new(0, 280)
Nodes, Retained = Run()
assert(not Nodes[Id(AutoRow)].culled and not Nodes[Id(AutoChild)].culled, "authoritative scroll did not reveal automatic row")
assert(DrawContains(Retained.layers[1].draw, Id(AutoChild)), "revealed automatic row missing from draw lists")
assert(Nodes[Id(Scroll)].scroll.presentation.enabled ~= false, "nonzero pose must restore prediction eligibility")
AutoRow.AutomaticSize = Enum.AutomaticSize.None
Nodes = Run()
assert(not Nodes[Id(Scroll)].scroll.presentation.zeroSensitive, "automatic-size property removal left stale eligibility")
AutoRow.AutomaticSize = Enum.AutomaticSize.Y
Nodes = Run()
assert(Nodes[Id(Scroll)].scroll.presentation.zeroSensitive, "automatic-size property restoration missed eligibility")
AutoRow.Parent = Root
Nodes = Run()
assert(not Nodes[Id(Scroll)].scroll.presentation.zeroSensitive, "reparented automatic row left stale eligibility")
AutoRow.Parent = Scroll
Nodes = Run()
assert(Nodes[Id(Scroll)].scroll.presentation.zeroSensitive, "inserted automatic row missed eligibility")
AutoRow:Destroy()
Nodes = Run()
assert(not Nodes[Id(Scroll)].scroll.presentation.zeroSensitive, "destroyed automatic row left stale eligibility")
Presentation(false)
local Normal = Export(Root)
for _, Node in Normal.nodes do
	assert(Node.clipOwners == nil and (not Node.scroll or not Node.scroll.presentation), "presentation metadata leaked into normal export")
end
"#,
        &[],
    );
}

/// scene_presentation.luau's header checks (`presentation.version == 1 and retained` while
/// enabled, no header and no presentation fields in normal mode): in Rust the header is the
/// session's (Session::delta), so this runs a story in the in-process session.
#[test]
fn scene_presentation_header_follows_the_session_mode() {
    let fixture = std::env::temp_dir().join(format!("r-interface-presentation-header-test-{}.luau", std::process::id()));
    std::fs::write(
        &fixture,
        r#"
        return function(Target)
            local Frame = Instance.new("Frame")
            Frame.Size = UDim2.fromOffset(220, 180)
            Frame.ClipsDescendants = true
            Frame.Parent = Target
            local Scroll = Instance.new("ScrollingFrame")
            Scroll.Size = UDim2.fromOffset(180, 120)
            Scroll.CanvasSize = UDim2.fromOffset(180, 900)
            Scroll.Parent = Frame
            local Row = Instance.new("Frame")
            Row.Position = UDim2.fromOffset(0, 600)
            Row.Size = UDim2.fromOffset(150, 40)
            Row.Parent = Scroll
        end
        "#,
    )
    .unwrap();
    let (lua, _engine, mut session) = crate::engine::session_fixture::mount_fixture(&fixture, None);
    let ready = session.ready(&lua).unwrap();
    assert!(ready.pointer("/delta/header/presentation").is_none(), "{ready}");

    let enabled = session.frame_with(&lua, 1.0 / 60.0, None, &[], Some(&serde_json::json!({ "version": 1 })));
    let header = enabled.pointer("/delta/header/presentation").unwrap_or_else(|| panic!("no presentation header: {enabled}"));
    assert_eq!(header["version"], 1, "{header}");
    assert_eq!(header["retained"], true, "{header}");
    let nodes = enabled.pointer("/delta/nodes").and_then(Json::as_array).expect("nodes");
    assert!(nodes.iter().any(|n| n.get("clipOwners").is_some()), "presentation fields missing: {enabled}");

    let normal = session.frame_with(&lua, 1.0 / 60.0, None, &[], Some(&serde_json::json!({ "version": 0 })));
    let header = normal.pointer("/delta/header").unwrap_or_else(|| panic!("mode switch did not resend the header: {normal}"));
    assert!(header.get("presentation").is_none(), "{header}");
    for node in normal.pointer("/delta/nodes").and_then(Json::as_array).expect("nodes") {
        assert!(
            node.get("clipOwners").is_none() && node.pointer("/scroll/presentation").is_none(),
            "presentation metadata leaked into normal export: {node}"
        );
    }
    drop(session);
    drop(lua);
    let _ = std::fs::remove_file(fixture);
}

const ROTATION_CLIPPING: &str = r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
-- (under Global a CanvasGroup that is left out still shows what it holds: data/studio/outside-clip-global.luau)
Root.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
local function Box(Parent, Name, X, Y, W, H, Angle, Class)
	local F = Instance.new(Class or "Frame", Parent)
	F.Name = Name
	F.Position = UDim2.fromOffset(X, Y)
	F.Size = UDim2.fromOffset(W, H)
	F.BorderSizePixel = 0
	F.Rotation = Angle or 0
	return F
end
local Clip = Box(Root, "Clip", 100, 100, 100, 100)
Clip.ClipsDescendants = true
local Partial = Box(Clip, "Partial", -40, 25, 180, 40, 10)
local Outside = Box(Clip, "Outside", 20, -45, 180, 8, 45)
local Arm = Box(Clip, "Arm", 20, 40, 70, 40, 20)
Arm.ClipsDescendants = true
local Cancel = Box(Arm, "Cancel", -40, 0, 180, 8, -20)
local NoClip = Box(Root, "NoClip", 300, 100, 100, 100, 0, "ScrollingFrame")
NoClip.CanvasSize = UDim2.fromOffset(100, 300)
NoClip.ScrollBarThickness = 0
NoClip.ClipsDescendants = false
local Overflow = Box(NoClip, "Overflow", 110, 0, 50, 50)
local Group = Box(Root, "Group", 100, 300, 100, 100, 0, "CanvasGroup")
local GroupChild = Box(Group, "GroupChild", -40, 25, 180, 40, 10)
local Disjoint = Box(Clip, "Disjoint", 150, 0, 100, 100)
Disjoint.ClipsDescendants = true
local EmptyChild = Box(Disjoint, "EmptyChild", -200, 30, 300, 20, 10)
local OutsideGroup = Box(Clip, "OutsideGroup", 150, 0, 80, 30, 10, "CanvasGroup")
local OutsideGroupChild = Box(OutsideGroup, "OutsideGroupChild", -150, 10, 200, 10, 10)
Presentation(true)
local function Nodes(Result)
	local ByName = {}
	for _, Node in Result.nodes do ByName[Node.name] = Node end
	return ByName
end
-- (twice: the second round runs on the cache the first one filled)
for _ = 1, 2 do
	local Result = Export(Root)
	local N = Nodes(Result)
	assert((N.Partial.clip ~= nil) == Modern)
	assert(N.Outside.culled == true, "wholly outside unrotated layout bounds are rejected in both modes")
	assert(N.Outside.rotationCull.baseCulled == false)
	assert(N.Outside.rotationCull.owners[1] == N.Clip.id)
	assert(N.Cancel.clip ~= nil, "net-zero rotation restores ancestor clip")
	assert(N.Cancel.clip[1] == 100 and N.Cancel.clip[3] == 100, "rotated owner does not add its own clip")
	assert(N.Overflow.clip == nil, "ClipsDescendants=false applies to scrolling windows")
	assert(Contains(Partial, 70, 145) == not Modern, "hit clipping follows the selected rollout")
	assert(Contains(Partial, 150, 145))
	assert(Contains(Overflow, 420, 120), "non-clipping scroller overflow remains interactive")
	assert(not Contains(GroupChild, 70, 345), "CanvasGroup texture still clips legacy rotated hit targets")
	assert(not Contains(EmptyChild, 250, 145), "empty intersections hide spanning rotated descendants")
	if not Modern then
		assert(#N.Outside.clipOwners == 0)
		assert(table.find(Result.layers[1].draw, N.Outside.id), "retained coarse-culled nodes keep draw membership")
		assert(N.EmptyChild.culled, "zero-area clips reject rotated visuals")
		assert(N.OutsideGroup.culled and not N.OutsideGroupChild.culled, "retained culled groups keep releasable descendant state")
		assert(GroupCulled(OutsideGroupChild), "coarse-culled group rejects descendant hit targets")
		assert(not Contains(OutsideGroupChild, 250, 120))
		assert(not Nodes(Fresh(Root)).OutsideGroupChild, "canonical culling prunes the hidden CanvasGroup texture instead of flattening its children")
	else
		assert(N.Outside.clipOwners[1] == N.Clip.id)
	end
	-- Nodes(Again).Partial == N.Partial: the unchanged export rebuilds nothing
	assert(#Export(Root).rebuilt == 0, "unchanged export reuses the cached node")
end
"#;

/// tools/tests/rotation_clipping.luau with ClipsDescendantsSupportsRotation (modern)
#[test]
fn rotation_clipping_modern() {
    run(Options { clips_descendants_supports_rotation: true, ..options(600.0, 500.0, 1.0) }, ROTATION_CLIPPING, &[("Modern", true)]);
}

/// tools/tests/rotation_clipping.luau without ClipsDescendantsSupportsRotation (legacy)
#[test]
fn rotation_clipping_legacy() {
    run(Options { clips_descendants_supports_rotation: false, ..options(600.0, 500.0, 1.0) }, ROTATION_CLIPPING, &[("Modern", false)]);
}

/// A Path2D is a node of its own under its parent's: its segments on the screen, its stroke, the box the stroke
/// reaches. It draws after its parent and before the parent's GuiObjects of its ZIndex wherever it sits among them,
/// follows its parent when the parent moves, and takes the clip its parent's children get.
const PATH2D: &str = r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local Names = {}
local function Box(Parent, Name, X, Y, W, H)
	local F = Instance.new("Frame", Parent)
	F.Name = Name
	F.Position = UDim2.fromOffset(X, Y)
	F.Size = UDim2.fromOffset(W, H)
	Names[Id(F)] = Name
	return F
end
local function Path(Parent, Name, Points, Thickness)
	local P = Instance.new("Path2D")
	P.Name = Name
	P.Thickness = Thickness
	P.Color3 = Color3.new(1, 0.5, 0)
	P:SetControlPoints(Points)
	P.Parent = Parent
	Names[Id(P)] = Name
	return P
end
local Point, Offset = Path2DControlPoint.new, UDim2.fromOffset
local A = Box(Root, "A", 100, 50, 200, 100)
local Child = Box(A, "Child", 10, 10, 20, 20)
-- (made after Child: it still draws before it)
local Line = Path(A, "Line", { Point(Offset(0, 0)), Point(UDim2.new(1, 0, 0.5, 10)) }, 4)
local function Nodes(Result)
	local ByName = {}
	for _, Node in Result.nodes do ByName[Node.name] = Node end
	return ByName
end
local function Draw(Result)
	local Out = {}
	for _, Entry in Result.layers[1].draw do table.insert(Out, Names[Entry]) end
	return table.concat(Out, " ")
end

local Result = Check(Root, "first")
local N = Nodes(Result)
assert(N.Line.class == "Path2D" and N.Line.parent == N.A.id and N.Line.matrix == nil and N.Line.rotation == 0)
assert(Same(N.Line.path2d.segments, { { 100, 50, 300, 110 } }), "a line's two points on the screen")
assert(N.Line.path2d.thickness == 4 and N.Line.path2d.closed == nil)
assert(math.abs(N.Line.path2d.color[2] - 0.5) < 0.01 and N.Line.path2d.transparency == nil)
-- the curve's bounds grown by (Thickness + 1) / 2: what GetBoundingRect answers
local Rect = Line:GetBoundingRect()
assert(Same(N.Line.rect, { 97.5, 47.5, 205, 65 }), "the box the stroke reaches")
assert(Rect.Min == Vector2.new(97.5, 47.5) and Rect.Width == 205 and Rect.Height == 65)
assert(Same(N.Line.path2d.origin, { 97.5, 47.5 }))
assert(Draw(Result) == "A Line Child", Draw(Result))

-- ZIndex among the parent's children; equal paths in child order; a Global root sorts it among every descendant
Line.ZIndex = 2
assert(Draw(Check(Root, "above")) == "A Child Line")
Line.ZIndex = 1
local Curve = Path(A, "Curve", { Point(Offset(0, 100), Offset(0, 0), Offset(50, -50)), Point(Offset(100, 100), Offset(-50, -50), Offset(0, 0)), Point(Offset(200, 100)) }, 2)
Result = Check(Root, "two paths")
assert(Draw(Result) == "A Line Curve Child", Draw(Result))
assert(#Nodes(Result).Curve.path2d.segments == 2 and #Nodes(Result).Curve.path2d.segments[1] == 8 and #Nodes(Result).Curve.path2d.segments[2] == 4, "a cubic, then a line")
Curve.Closed = true
assert(#Nodes(Check(Root, "closed")).Curve.path2d.segments == 3 and Nodes(Check(Root, "closed")).Curve.path2d.closed == true)
Curve.Closed = false
Root.ZIndexBehavior = Enum.ZIndexBehavior.Global
Child.ZIndex = 0
Curve.ZIndex = 3
assert(Draw(Check(Root, "global")) == "Child A Line Curve", Draw(Check(Root, "global")))
Root.ZIndexBehavior = Enum.ZIndexBehavior.Sibling
Child.ZIndex = 1
Curve.ZIndex = 1

-- unchanged: nothing is rebuilt; the parent moves: the path's node is, with its segments where the parent is
Check(Root, "settled")
assert(#Check(Root, "idle").rebuilt == 0, "an unchanged path is not rebuilt")
A.Position = UDim2.fromOffset(120, 50)
Result = Check(Root, "moved")
assert(table.find(Result.rebuilt, Id(Line)) and table.find(Result.rebuilt, Id(Curve)), "a path follows its parent")
assert(Same(Nodes(Result).Line.path2d.segments, { { 120, 50, 320, 110 } }))
-- its own points and properties
Line:UpdateControlPoint(2, Point(UDim2.new(1, 0, 1, 0)))
Result = Check(Root, "points")
assert(Same(Nodes(Result).Line.path2d.segments, { { 120, 50, 320, 150 } }) and not table.find(Result.rebuilt, Id(Curve)))
Line.Thickness = 10
assert(Nodes(Check(Root, "thickness")).Line.path2d.thickness == 10)
-- a turned parent turns the points about its centre: the node has no matrix
A.Rotation = 90
Result = Check(Root, "turned")
local Turned = Nodes(Result).Line.path2d.segments[1]
assert(math.abs(Turned[1] - 270) < 0.001 and math.abs(Turned[2] - 0) < 0.001 and math.abs(Turned[3] - 170) < 0.001 and math.abs(Turned[4] - 200) < 0.001, table.concat(Turned, " "))
assert(Nodes(Result).Line.matrix == nil)
A.Rotation = 0

-- not drawn: Visible false, or an invisible parent
Line.Visible = false
Result = Check(Root, "hidden")
assert(Draw(Result) == "A Curve Child" and Nodes(Result).Line.visible == false)
Line.Visible = true
A.Visible = false
assert(Draw(Check(Root, "parent hidden")) == "")
A.Visible = true

-- the clip of the parent's children: a clipping parent's rectangle, never a turned one's
A.ClipsDescendants = true
Result = Check(Root, "clipped")
assert(Same(Nodes(Result).Line.clip, { 120, 50, 200, 100 }) == Modern, "a clipping parent clips its path (not before rotated clipping)")
A.Rotation = 30
assert(Nodes(Check(Root, "turned clip")).Line.clip == nil, "a turned parent adds no clip")
A.Rotation = 0
A.ClipsDescendants = false

-- removed: its node goes
Curve.Parent = nil
Result = Check(Root, "removed")
assert(Nodes(Result).Curve == nil and Draw(Result) == "A Line Child")
-- a path of the root itself resolves against the screen
local Screen = Path(Root, "Screen", { Point(UDim2.fromScale(0, 0)), Point(UDim2.fromScale(1, 1)) }, 1)
Result = Check(Root, "screen")
assert(Same(Nodes(Result).Screen.path2d.segments, { { 0, 0, 600, 500 } }))
assert(Draw(Result) == "Screen A Line Child", Draw(Result))
"#;

#[test]
fn path2d_nodes_order_clip_and_rebuild() {
    run(Options { clips_descendants_supports_rotation: true, ..options(600.0, 500.0, 1.0) }, PATH2D, &[("Modern", true)]);
}

/// Before Roblox clipped rotated elements no ancestor clipped a Path2D (its announcement; notes/path2d.md)
#[test]
fn path2d_legacy_rotation_clipping_has_no_clip() {
    run(Options { clips_descendants_supports_rotation: false, ..options(600.0, 500.0, 1.0) }, PATH2D, &[("Modern", false)]);
}


fn viewport_snapshots(root: &std::path::Path) -> Vec<Json> {
    let out = std::env::temp_dir().join(format!("r-interface-viewport-snapshot-{}.json", std::process::id()));
    let fixture = crate::engine::default_repo().join("fixtures/viewport-models.luau");
    let mut args: Vec<String> = ["--fixture", &fixture.to_string_lossy(), "--viewport", "820x360", "--scale", "1.5", "--time", "0", "--dump-scene", &out.to_string_lossy()]
        .iter()
        .map(|s| s.to_string())
        .collect();
    args.extend(["--roots".to_string(), root.to_string_lossy().into_owned()]);
    let parsed = crate::engine::cli::parse(&args).expect("args");
    assert_eq!(crate::engine::cli::run(parsed).expect("render"), 0);
    let scene: Json = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let _ = std::fs::remove_file(&out);
    scene["nodes"].as_array().unwrap().iter().filter_map(|node| node.get("viewport").cloned()).collect()
}

/// A ViewportFrame's snapshot asks for its picture at the frame's logical size whatever the device scale
/// (Studio stretches a picture of that size over the frame), carries the frame's fill the picture is laid
/// over, and the DataModel's MaterialService: without r-interface.json `use2022Materials` the place has the
/// pre-2022 materials, as a place saved without the property does in Studio 0.747.
#[test]
fn viewport_snapshot_is_logical_size_over_its_fill_with_the_places_materials() {
    // A folder for each r-interface.json: a play running beside this test freezes the files read in the whole process.
    let snapshots_with = |name: &str, config: &str| {
        let project = std::env::temp_dir().join(format!("r-interface-viewport-materials-{name}-{}", std::process::id()));
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::write(project.join("r-interface.json"), config).unwrap();
        let snapshots = viewport_snapshots(&project.join("src"));
        let _ = std::fs::remove_dir_all(&project);
        snapshots
    };
    let snapshots = snapshots_with("place", "{}");
    assert_eq!(snapshots.len(), 3);
    for snapshot in &snapshots {
        assert_eq!((snapshot["width"].as_u64(), snapshot["height"].as_u64()), (Some(240), Some(280)), "the frame's logical size at 1.5x");
        let colour: Vec<f64> = snapshot["background"]["color"].as_array().unwrap().iter().map(|v| (v.as_f64().unwrap() * 255.0).round()).collect();
        assert_eq!(colour, [30.0, 36.0, 50.0]);
        assert_eq!(snapshot["background"]["transparency"].as_f64(), Some(0.0));
        let instances = snapshot["instances"].as_array().unwrap();
        assert_eq!(instances[0]["class"], "ViewportFrame", "the frame is the snapshot's first instance");
        let service = instances.iter().find(|i| i["class"] == "MaterialService").expect("the place's MaterialService");
        assert_eq!((service["parent"].as_u64(), &service["properties"]["Use2022MaterialsXml"]), (Some(0), &serde_json::json!({ "Bool": false })));
    }
    let snapshots = snapshots_with("project", r#"{ "use2022Materials": { "src": true } }"#);
    let service = snapshots[0]["instances"].as_array().unwrap().iter().find(|i| i["class"] == "MaterialService").unwrap().clone();
    assert_eq!(service["properties"]["Use2022MaterialsXml"], serde_json::json!({ "Bool": true }), "r-interface.json use2022Materials");
}

/// A solid in a ViewportFrame takes its mesh into the snapshot: the one a model file holds, under each name Studio saves it as, the
/// asset that holds it, and the one a solid made in the run has. The snapshot held none of them, so the frame drew without the solid.
/// A MeshPart's collision data and what Studio edits a solid from stay out.
#[test]
fn viewport_snapshot_carries_a_solids_mesh() {
    use rbx_dom_weak::types::{BinaryString, ContentId, SharedString, Variant, Vector3};
    use rbx_dom_weak::{InstanceBuilder, WeakDom};
    let project = std::env::temp_dir().join(format!("r-interface-viewport-solids-{}", std::process::id()));
    let storage = project.join("src/ReplicatedStorage");
    std::fs::create_dir_all(&storage).unwrap();
    let size = Vector3::new(6.0, 4.0, 2.0);
    let solid = |class: &str, name: &str| InstanceBuilder::new(class).with_name(name).with_property("Size", size).with_property("InitialSize", size);
    let model = InstanceBuilder::new("Model")
        .with_name("Solids")
        .with_child(solid("UnionOperation", "Inline").with_property("MeshData", BinaryString::from(b"one".to_vec())).with_property("ChildData", BinaryString::from(b"parts".to_vec())))
        .with_child(solid("IntersectOperation", "Newer").with_property("MeshData2", SharedString::new(b"two".to_vec())))
        .with_child(solid("UnionOperation", "Published").with_property("AssetId", ContentId::from("rbxassetid://123456789")))
        .with_child(InstanceBuilder::new("MeshPart").with_name("Mesh").with_property("PhysicalConfigData", SharedString::new(b"CSGPHS".to_vec())));
    let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_child(model));
    rbx_binary::to_writer(std::fs::File::create(storage.join("Solids.rbxm")).unwrap(), &dom, dom.root().children()).unwrap();
    let fixture = project.join("Solids.luau");
    std::fs::write(
        &fixture,
        r##"
return function(Target)
	local Frame = Instance.new("ViewportFrame")
	Frame.Size = UDim2.fromOffset(200, 200)
	Frame.Parent = Target
	game:GetService("ReplicatedStorage"):WaitForChild("Solids"):Clone().Parent = Frame
	local A, B = Instance.new("Part"), Instance.new("Part")
	local Made = game:GetService("GeometryService"):UnionAsync(A, { B }, { SplitApart = false })[1]
	Made.Name = "Made"
	Made.Parent = Frame
end
"##,
    )
    .unwrap();
    let out = project.join("scene.json");
    let args: Vec<String> = ["--roots", &project.join("src").to_string_lossy(), "--fixture", &fixture.to_string_lossy(), "--viewport", "400x400", "--time", "0.2", "--dump-scene", &out.to_string_lossy()]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(crate::engine::cli::run(crate::engine::cli::parse(&args).expect("args")).expect("render"), 0);
    let scene: Json = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&project);
    let viewport = scene["nodes"].as_array().unwrap().iter().find_map(|node| node.get("viewport")).expect("a viewport node");
    let property = |name: &str, property: &str| -> Option<Variant> {
        let instance = viewport["instances"].as_array().unwrap().iter().find(|instance| instance["name"] == name).unwrap_or_else(|| panic!("no {name}"));
        instance["properties"].get(property).map(|value| serde_json::from_value(value.clone()).unwrap())
    };
    let mesh = |name: &str| match property(name, "MeshData") {
        Some(Variant::BinaryString(bytes)) => AsRef::<[u8]>::as_ref(&bytes).to_vec(),
        other => panic!("{name}: {other:?}"),
    };
    assert_eq!((mesh("Inline"), mesh("Newer")), (b"one".to_vec(), b"two".to_vec()));
    assert!(mesh("Made").starts_with(b"RENGMESH"));
    // (rbx-dom files AssetId under its newer name)
    assert!(matches!(property("Published", "Content"), Some(Variant::Content(content)) if content.as_uri() == Some("rbxassetid://123456789")));
    for name in ["Inline", "Newer", "Published", "Made"] {
        assert!(matches!(property(name, "InitialSize"), Some(Variant::Vector3(_))), "{name}");
    }
    assert!(property("Inline", "ChildData").is_none() && property("Mesh", "PhysicalConfigData").is_none());
}

/// A ViewportFrame from a file, which holds no CurrentCamera, is drawn through its CameraCFrame and CameraFieldOfView. The values are what an
/// unmodified Studio 0.751.0.7511605 wrote for frames whose camera stood at (0, 0, 12) with a FieldOfView of 40, 70 and 100 and for one that
/// never had a camera (studio-public-api viewport-camera/make-saved.luau): radians. "Widest" is worked out: a Camera's most, 120 degrees. The
/// three after "NoCamera" are written as r-engine 0.37.0 and older record a frame: degrees, and 0 for one without a camera. "Posed" holds a
/// CameraCFrame alone, in a file of its own (the binary format gives every frame of a file the properties that one of them has). "Given" holds
/// a view as "Forty" does, and the fixture gives it a CurrentCamera, whose view it takes. No snapshot holds the frame's own view a second time,
/// among its instances: there it would change the picture's URI, but not the picture.
#[test]
fn viewport_snapshot_takes_a_files_field_of_view_in_radians() {
    use rbx_dom_weak::types::{CFrame, Matrix3, Vector3};
    use rbx_dom_weak::{InstanceBuilder, WeakDom};
    let project = std::env::temp_dir().join(format!("r-interface-viewport-view-{}", std::process::id()));
    let storage = project.join("src/ReplicatedStorage");
    std::fs::create_dir_all(&storage).unwrap();
    let cases: [(&str, f32, Option<f32>, f64, f64); 10] = [
        ("Forty", 12.0, Some(0.698_131_7), 12.0, 40.0),
        ("Seventy", 12.0, Some(1.221_730_6), 12.0, 70.0),
        ("Hundred", 12.0, Some(1.745_329_3), 12.0, 100.0),
        ("Widest", 12.0, Some(2.094_395_2), 12.0, 120.0),
        ("NoCamera", 0.0, Some(1.221_730_6), 0.0, 70.0),
        ("RecordedForty", 12.0, Some(40.0), 12.0, 40.0),
        ("RecordedNarrow", 12.0, Some(2.1), 12.0, 2.1),
        ("RecordedNoCamera", 12.0, Some(0.0), 0.0, 70.0),
        ("Posed", 12.0, None, 12.0, 70.0),
        ("Given", 12.0, Some(0.698_131_7), 5.0, 35.0),
    ];
    let write = |file: &str, held: InstanceBuilder| {
        let dom = WeakDom::new(InstanceBuilder::new("DataModel").with_child(held));
        rbx_binary::to_writer(std::fs::File::create(storage.join(file)).unwrap(), &dom, dom.root().children()).unwrap();
    };
    let mut frames = InstanceBuilder::new("Folder").with_name("Frames");
    for (name, z, kept, _, _) in cases {
        let frame = InstanceBuilder::new("ViewportFrame").with_name(name).with_property("CameraCFrame", CFrame::new(Vector3::new(0.0, 0.0, z), Matrix3::identity()));
        match kept {
            Some(kept) => frames = frames.with_child(frame.with_property("CameraFieldOfView", kept)),
            None => write("Posed.rbxm", frame),
        }
    }
    write("Frames.rbxm", frames);
    let fixture = project.join("Frames.luau");
    std::fs::write(
        &fixture,
        r##"
return function(Target)
	local Storage = game:GetService("ReplicatedStorage")
	local Frames = Storage:WaitForChild("Frames"):Clone():GetChildren()
	table.insert(Frames, Storage:WaitForChild("Posed"):Clone())
	for _, Frame in Frames do
		Frame.Size = UDim2.fromOffset(50, 50)
		if Frame.Name == "Given" then
			local Camera = Instance.new("Camera")
			Camera.CFrame = CFrame.new(0, 0, 5)
			Camera.FieldOfView = 35
			Frame.CurrentCamera = Camera
		end
		Frame.Parent = Target
	end
end
"##,
    )
    .unwrap();
    let out = project.join("scene.json");
    let args: Vec<String> = ["--roots", &project.join("src").to_string_lossy(), "--fixture", &fixture.to_string_lossy(), "--viewport", "400x400", "--time", "0.2", "--dump-scene", &out.to_string_lossy()]
        .iter()
        .map(|s| s.to_string())
        .collect();
    assert_eq!(crate::engine::cli::run(crate::engine::cli::parse(&args).expect("args")).expect("render"), 0);
    let scene: Json = serde_json::from_str(&std::fs::read_to_string(&out).unwrap()).unwrap();
    let _ = std::fs::remove_dir_all(&project);
    let viewports: Vec<&Json> = scene["nodes"].as_array().unwrap().iter().filter_map(|node| node.get("viewport")).collect();
    for (name, _, _, z, fov) in cases {
        let viewport = viewports.iter().find(|viewport| viewport["instances"][0]["name"] == name).unwrap_or_else(|| panic!("no {name}"));
        let (drawn_z, drawn_fov) = (viewport["camera"]["components"][2].as_f64().unwrap(), viewport["camera"]["fov"].as_f64().unwrap());
        assert!(drawn_z == z && (drawn_fov - fov).abs() < 1e-3, "{name}: from z {drawn_z} at {drawn_fov} degrees");
        let held = viewport["instances"][0]["properties"].as_object().unwrap();
        assert!(held.contains_key("AbsoluteSize") && !held.contains_key("CameraCFrame") && !held.contains_key("CameraFieldOfView"), "{name} holds {:?}", held.keys());
    }
}

/// Turns that cancel: a frame turned back by its parent's turn about the same centre is drawn as an unturned one
/// (no matrix: its rect snaps to whole pixels as a client draws it, fixtures/group-probe-stroke-gradient.luau);
/// a turn that does not cancel, one about another centre, or a whole turn keeps its matrix.
#[test]
fn turns_that_cancel_leave_no_matrix() {
    run(
        options(800.0, 600.0, 1.5),
        r#"
local Root = Instance.new("ScreenGui", game:GetService("CoreGui"))
Root.IgnoreGuiInset = true
local function Turned(Turn, Back, Offset)
	local Outer = Instance.new("Frame", Root)
	Outer.AnchorPoint = Vector2.new(0.5, 0.5)
	Outer.Position = UDim2.fromOffset(160, 50)
	Outer.Size = UDim2.fromOffset(90, 64)
	Outer.Rotation = Turn
	local Inner = Instance.new("Frame", Outer)
	Inner.Name = `I{Turn}_{Back}_{Offset}`
	Inner.AnchorPoint = Vector2.new(0.5, 0.5)
	Inner.Position = UDim2.fromOffset(45 + Offset, 32)
	Inner.Size = UDim2.fromOffset(70, 44)
	Inner.Rotation = Back
end
for _, Turn in { 30, 45, 17.5, 200 } do
	Turned(Turn, -Turn, 0)
end
Turned(30, -29, 0)
Turned(30, -30, 6)
Turned(180, 180, 0)
local ByName = {}
for _, Node in Check(Root, "cancelled").nodes do ByName[Node.name] = Node end
for _, Turn in { 30, 45, 17.5, 200 } do
	local Node = ByName[`I{Turn}_{-Turn}_0`]
	assert(Node.matrix == nil, `{Turn} / {-Turn}: no matrix`)
	assert(math.abs(Node.rect[1] - 125) < 1e-6 and math.abs(Node.rect[2] - 28) < 1e-6, `{Turn}: {Node.rect[1]} {Node.rect[2]}`)
end
assert(ByName["I30_-29_0"].matrix ~= nil, "a turn left over keeps its matrix")
assert(ByName["I30_-30_6"].matrix ~= nil, "turned back about another centre: a translation, kept")
assert(ByName["I180_180_0"].matrix ~= nil, "a whole turn (AbsoluteRotation 360) keeps its matrix")
"#,
        &[],
    );
}

/// A text line's top keeps three decimals unless they would snap to another whole device pixel than the exact top
/// (the renderer's anchor rule: up from 0.001 GUI px below k + 0.5; fixtures/text-probe-toptie.luau, -toptie2.luau)
#[test]
fn a_line_top_keeps_the_digits_its_pixel_needs() {
    assert_eq!(super::exported_top(660.4968, false, 3.0), 660.4968, "660.497 would go up at 3x, the exact top down");
    assert_eq!(super::exported_top(660.4972, false, 3.0), 660.497);
    assert_eq!(super::exported_top(194.49895, false, 1.0), 194.49895, "194.499 would go up at 1x, the exact top down");
    assert_eq!(super::exported_top(928.4983, false, 1.5), 928.498);
    assert_eq!(super::exported_top(660.4968, true, 3.0), 660.497, "rotated text draws its exact top");
}

/// A world GUI's marked canvas (world_canvas.rs), a 100 x 40 one in an atlas's clipping cell: what a 0.747 client leaves out
/// past it is not drawn, and the layer says how far the rest reaches on each side, the cell's own cut aside. Without the
/// mark everything is drawn as before and nothing is said.
#[test]
fn past_a_world_guis_canvas_draws_what_lies_over_it() {
    run(
        options(800.0, 600.0, 1.0),
        r#"
local function Make(Class, Parent, X, Y, W, H, Set)
	local Object = Instance.new(Class)
	Object.Position, Object.Size = UDim2.fromOffset(X, Y), UDim2.fromOffset(W, H)
	Object.BorderSizePixel = 0
	for Key, Value in Set or {} do Object[Key] = Value end
	Object.Parent = Parent
	return Object
end
local function World(Marked)
	local Root = Instance.new("ScreenGui")
	Root.IgnoreGuiInset = true
	Root:SetAttribute("RInterfaceWorldGui", "BillboardGui")
	local Cell = Make("Frame", Root, 300, 200, 120, 60, { BackgroundTransparency = 1, ClipsDescendants = true })
	local Canvas = Make("Frame", Cell, 10, 10, 100, 40, { BackgroundTransparency = 1 })
	if Marked then Canvas:SetAttribute("RInterfaceWorldCanvas", true) end
	Root.Parent = game:GetService("CoreGui")
	return Root, Canvas
end
local function Drawn(Layer, Object)
	local Found = false
	local function Walk(List)
		for _, Entry in List do
			if type(Entry) == "table" then
				Found = Found or Entry.group == Id(Object)
				Walk(Entry.draw)
			elseif Entry == Id(Object) then
				Found = true
			end
		end
	end
	Walk(Layer.draw)
	return Found
end
local function Reach(Build)
	local Root, Canvas = World(true)
	local Objects = { Build(Canvas) }
	local Layer = Fresh(Root).layers[1]
	local Seen = {}
	for Index, Object in Objects do Seen[Index] = Drawn(Layer, Object) end
	Root:Destroy()
	return Layer.reach, Seen
end
local function Same(Reach, Left, Top, Right, Bottom, Name)
	for Side, Value in { Left, Top, Right, Bottom } do
		assert(math.abs(Reach[Side] - Value) < 1e-3, `{Name}: side {Side} {Reach[Side]}, not {Value}`)
	end
end

-- each side on its own, however far past the cell
Same(Reach(function(C) return Make("Frame", C, -500, 0, 501, 10) end), 500, 0, 0, 0, "left")
Same(Reach(function(C) return Make("Frame", C, 0, -300, 10, 301) end), 0, 300, 0, 0, "top")
Same(Reach(function(C) return Make("Frame", C, 99, 0, 3001, 10) end), 0, 0, 3000, 0, "right")
Same(Reach(function(C) return Make("Frame", C, 0, 39, 10, 101) end), 0, 0, 0, 100, "bottom")
Same(Reach(function(C) return Make("Frame", C, 0, 0, 100, 40) end), 0, 0, 0, 0, "fits")

-- touching the canvas is not over it, a pixel in is; a culled parent's child is judged by its own rect
local R, Seen = Reach(function(C)
	local Outside = Make("Frame", C, 120, 0, 40, 10)
	return Make("Frame", C, 100, 0, 60, 6), Make("Frame", C, -60, 0, 60, 6), Make("Frame", C, 0, 40, 5, 5), Make("Frame", C, -59, 10, 60, 6),
		Outside, Make("Frame", Outside, -60, 0, 50, 8)
end)
assert(not Seen[1] and not Seen[2] and not Seen[3] and Seen[4] and not Seen[5] and Seen[6], "which are drawn")
Same(R, 59, 0, 10, 0, "only what is drawn counts")

-- its turn does not count for being over the canvas, and does for how far it reaches
R, Seen = Reach(function(C)
	return Make("Frame", C, -105, 10, 110, 6, { Rotation = 90 }), Make("Frame", C, 10, 60, 100, 6, { Rotation = 90 })
end)
assert(Seen[1] and not Seen[2], "judged unturned")
Same(R, 53, 42, 0, 28, "turned")

-- strokes reach past their object, and do not bring one in
R, Seen = Reach(function(C)
	local In, Out = Make("Frame", C, 60, 10, 40, 20), Make("Frame", C, 104, 10, 40, 20)
	for _, Frame in { In, Out } do
		local Stroke = Instance.new("UIStroke")
		Stroke.Thickness = 12
		Stroke.Parent = Frame
	end
	return In, Out
end)
assert(Seen[1] and not Seen[2], "a stroke brings nothing in")
Same(R, 0, 2, 12, 2, "stroke")

-- a clipping frame cuts what it holds, left out or not; a clear holder paints nothing itself
R = Reach(function(C)
	local Clip = Make("Frame", C, 10, 0, 50, 20, { ClipsDescendants = true })
	Make("Frame", Clip, -300, 0, 900, 10)
	local Holder = Make("Frame", C, -200, 0, 900, 30, { BackgroundTransparency = 1 })
	return Make("Frame", Holder, 210, 0, 10, 10)
end)
Same(R, 0, 0, 0, 0, "clipped and clear")
R, Seen = Reach(function(C)
	local Clip = Make("Frame", C, -80, 0, 70, 30, { ClipsDescendants = true })
	return Clip, Make("Frame", Clip, 40, 0, 100, 10)
end)
assert(not Seen[1] and Seen[2], "the clipper left out, its child drawn")
Same(R, 40, 0, -0, 0, "a frame left out still clips")

-- a CanvasGroup left out is no group: its content is drawn, not cut to it
R, Seen = Reach(function(C)
	local Group = Make("CanvasGroup", C, 105, 0, 80, 20)
	return Group, Make("Frame", Group, -30, 0, 60, 10)
end)
assert(not Seen[1] and Seen[2], "the group left out, its child drawn")
Same(R, 0, 0, 35, 0, "not cut to the group")

-- not marked: as before
local Root, Canvas = World(false)
local Out = Make("Frame", Canvas, 101, 0, 8, 8)
local Layer = Fresh(Root).layers[1]
assert(Layer.reach == nil and Drawn(Layer, Out), "nothing left out, nothing said")
"#,
        &[],
    );
}

/// ViewportFrames marked with `RInterfaceViewport` (export.rs VIEWPORT_ATTRIBUTE, a caller that draws their worlds itself):
/// the layer lists each one's number with the rect its background is drawn in and its UIScale, wherever the layout objects
/// put it (UIListLayout and UIGridLayout slots, UIPadding, UIScale, UIAspectRatioConstraint, AutomaticSize holders with
/// AnchorPoint). An unmarked layer lists none.
#[test]
fn a_layer_lists_where_its_marked_viewport_frames_are_drawn() {
    run(
        options(800.0, 600.0, 1.0),
        r#"
local function Make(Class, Parent, Set)
	local Object = Instance.new(Class)
	if Object:IsA("GuiObject") then Object.BorderSizePixel = 0 end
	for Key, Value in Set or {} do Object[Key] = Value end
	Object.Parent = Parent
	return Object
end
local Root = Instance.new("ScreenGui")
Root.IgnoreGuiInset = true
local Canvas = Make("Frame", Root, { Size = UDim2.fromScale(1, 1), BackgroundTransparency = 1 })
local Marked = {}
local function Viewport(Parent, Name, Set)
	local Frame = Make("ViewportFrame", Parent, Set)
	Frame.Name = Name
	Frame.BackgroundColor3 = Color3.fromRGB(128, 128, 128)
	Frame:SetAttribute("RInterfaceViewport", #Marked)
	table.insert(Marked, Frame)
	return Frame
end
local function Holder(Set)
	Set.BackgroundTransparency = 1
	return Make("Frame", Canvas, Set)
end

-- a horizontal list sorted by name, padding 20
local List = Holder({ Position = UDim2.fromOffset(0, 0), Size = UDim2.fromOffset(400, 140) })
Make("UIListLayout", List, { FillDirection = Enum.FillDirection.Horizontal, Padding = UDim.new(0, 20), SortOrder = Enum.SortOrder.Name })
local B = Viewport(List, "B", { Size = UDim2.fromOffset(120, 120) })
local A = Viewport(List, "A", { Size = UDim2.fromOffset(120, 120) })
-- a grid of 120 px cells, cell padding 20
local Grid = Holder({ Position = UDim2.fromOffset(0, 200), Size = UDim2.fromOffset(400, 140) })
Make("UIGridLayout", Grid, { CellSize = UDim2.fromOffset(120, 120), CellPadding = UDim2.fromOffset(20, 20), SortOrder = Enum.SortOrder.Name })
local G1 = Viewport(Grid, "G1")
local G2 = Viewport(Grid, "G2")
-- padding left and top 20
local Padded = Holder({ Position = UDim2.fromOffset(420, 0), Size = UDim2.fromOffset(200, 200) })
Make("UIPadding", Padded, { PaddingLeft = UDim.new(0, 20), PaddingTop = UDim.new(0, 20) })
local P = Viewport(Padded, "P", { Size = UDim2.fromOffset(120, 120) })
-- a 240 px frame in a container scaled by half
local Scaled = Holder({ Position = UDim2.fromOffset(420, 220), Size = UDim2.fromOffset(240, 240) })
Make("UIScale", Scaled, { Scale = 0.5 })
local S = Viewport(Scaled, "S", { Size = UDim2.fromOffset(240, 240) })
-- 160 x 80 squared by its constraint
local Q = Viewport(Canvas, "Q", { Position = UDim2.fromOffset(640, 0), Size = UDim2.fromOffset(160, 80) })
Make("UIAspectRatioConstraint", Q, { AspectRatio = 1 })
-- an AutomaticSize holder of no size of its own, anchored at its middle
local Auto = Holder({ Position = UDim2.fromOffset(700, 300), Size = UDim2.fromOffset(0, 0), AnchorPoint = Vector2.new(0.5, 0.5), AutomaticSize = Enum.AutomaticSize.XY })
local C = Viewport(Auto, "C", { Size = UDim2.fromOffset(120, 120) })
-- a row in such a holder anchored at its bottom middle
local Row = Holder({ Position = UDim2.fromOffset(400, 600), Size = UDim2.fromOffset(0, 0), AnchorPoint = Vector2.new(0.5, 1), AutomaticSize = Enum.AutomaticSize.XY })
Make("UIListLayout", Row, { FillDirection = Enum.FillDirection.Horizontal, Padding = UDim.new(0, 20), SortOrder = Enum.SortOrder.Name })
local R1 = Viewport(Row, "R1", { Size = UDim2.fromOffset(120, 120) })
local R2 = Viewport(Row, "R2", { Size = UDim2.fromOffset(120, 120) })
Root.Parent = game:GetService("CoreGui")

local Scene = Fresh(Root)
local Nodes = {}
for _, Node in Scene.nodes do
	Nodes[Node.id] = Node
end
local Listed = {}
for _, Entry in Scene.layers[1].viewports do
	Listed[Entry[1]] = Entry
end
local function Near(A, B) return math.abs(A - B) < 1e-3 end
local function At(Frame, X, Y, W, H, Scale)
	local Number = Frame:GetAttribute("RInterfaceViewport")
	local Entry = Listed[Number]
	assert(Entry, `{Frame.Name}: not listed`)
	local Node = Nodes[Id(Frame)]
	for Index = 1, 4 do
		assert(Near(Entry[Index + 1], Node.rect[Index]), `{Frame.Name}: {Entry[Index + 1]} where its background has {Node.rect[Index]}`)
	end
	assert(Near(Entry[6], Node.scale or 1), `{Frame.Name}: scale {Entry[6]}, its node's {Node.scale}`)
	for Index, Value in { X, Y, W, H, Scale } do
		assert(Near(Entry[Index + 1], Value), `{Frame.Name}: [{Index}] {Entry[Index + 1]}, not {Value}`)
	end
end
At(A, 0, 0, 120, 120, 1)
At(B, 140, 0, 120, 120, 1)
At(G1, 0, 200, 120, 120, 1)
At(G2, 140, 200, 120, 120, 1)
At(P, 440, 20, 120, 120, 1)
At(S, 420, 220, 120, 120, 0.5)
At(Q, 640, 0, 80, 80, 1)
At(C, 640, 240, 120, 120, 1)
At(R1, 270, 480, 120, 120, 1)
At(R2, 410, 480, 120, 120, 1)
local Count = 0
for _ in Listed do Count += 1 end
assert(Count == #Marked, `{Count} listed of {#Marked}`)

-- unmarked: nothing listed
for _, Frame in Marked do Frame:SetAttribute("RInterfaceViewport", nil) end
assert(Fresh(Root).layers[1].viewports == nil, "an unmarked layer lists none")
"#,
        &[],
    );
}
