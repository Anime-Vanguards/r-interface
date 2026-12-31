//! Layout tests through the script API of what r-interface's text engine lays out: the layout is the engine's
//! (r-engine's gui::layout, its own tests cover what needs no font), the text this crate's (GuiLayer gives
//! the layout its text engine). Expected values are a Roblox client's and Studio's captures; the golden corpus
//! (`tools/engine/golden.mjs`) covers the stories.

use std::rc::Rc;

use r_engine::luau::prelude::*;

use crate::engine::{
    Engine, Options,
    lua::{self as engine_lua, globals::CallOutcome},
    run_script, scheduler,
};

fn start(pixel_scale: f64) -> (Lua, Rc<Engine>) {
    start_in(pixel_scale, None)
}

/// [`start`] with the viewport `viewport` (logical px) instead of the default one.
fn start_in(pixel_scale: f64, viewport: Option<(f64, f64)>) -> (Lua, Rc<Engine>) {
    let mut options = Options { pixel_scale, ..crate::engine::options() };
    if viewport.is_some() {
        options.profile.device.viewport = viewport;
    }
    let engine = crate::engine::new_engine(options).expect("engine");
    let lua = Lua::new().unwrap();
    crate::engine::start_for_test(&lua, &engine).expect("start");
    (lua, engine)
}

/// Runs `source` ([`show`]), runs virtual time to `until`, and returns the output lines.
fn run(source: &str, pixel_scale: f64, until: f64) -> Vec<String> {
    let (lua, engine) = start(pixel_scale);
    show(&lua, &engine, source);
    scheduler::run_until(&lua, &engine, until).expect("frames");
    let lines = engine.state.borrow().output.entries.iter().map(|e| format!("{}: {}", e.kind, e.message)).collect();
    drop(lua);
    lines
}

/// Runs `source` (a chunk returning `function(Target)`) against a full-viewport Target frame in a CoreGui ScreenGui.
fn show(lua: &Lua, engine: &Rc<Engine>, source: &str) {
    let wrapper = format!(
        "local Story = (function() {source} end)()\n\
         local Gui = Instance.new('ScreenGui') Gui.Name = 'Story' Gui.Parent = game:GetService('CoreGui')\n\
         local Target = Instance.new('Frame') Target.Name = 'StoryTarget' Target.Size = UDim2.fromScale(1, 1)\n\
         Target.BackgroundTransparency = 1 Target.Parent = Gui\n\
         Story(Target)"
    );
    run_script(lua, engine, &wrapper, "test script failed", &|_, _| Ok(()));
}

/// LineHeight spaces a label's lines in float32, as a client does: LineHeight 0.8 is kept as 0.800000012, so three
/// 20 px SourceSans lines are 52 high, not 52.0000005 rounded up to 53 (Studio 0.751, recording
/// ui-text/wrap-align/2026-12-16-115245-8efa20: Lines1-3 TextBounds 132, 52; only the height is this test's). It needs
/// Studio's fonts.
#[test]
fn line_height_spaces_lines_in_float32() {
    if crate::engine::text::fonts::discover_content_root().is_none() {
        eprintln!("no Studio fonts: left out");
        return;
    }
    for pixel_scale in [1.0, 1.25, 1.5, 2.0] {
        let lines = run(
            r#"
            return function(Target)
                for Index, Alignment in { Enum.TextYAlignment.Top, Enum.TextYAlignment.Center, Enum.TextYAlignment.Bottom } do
                    local L = Instance.new("TextLabel")
                    L.Font = Enum.Font.SourceSans
                    L.TextSize = 20
                    L.LineHeight = 0.8
                    L.TextYAlignment = Alignment
                    L.Text = "First line\nSecond, longer line\n3"
                    L.Size = UDim2.fromOffset(300, 100)
                    L.Parent = Target
                    print("bounds", Index, L.TextBounds.Y)
                end
            end
        "#,
            pixel_scale,
            0.2,
        );
        for index in 1..=3 {
            assert!(lines.contains(&format!("print: bounds {index} 52")), "at {pixel_scale}: {lines:#?}");
        }
    }
}

/// A wrapped AutomaticSize Y label in an AutomaticSize Y frame keeps every line it was measured with. The frame's
/// height comes back from the label's bounds through float32 local units and the UIScale; the final pass lays the
/// label out again in that height, a few float32 roundings below the line it was measured to hold (87 px of text
/// against an 86.9999974 px box at DPI 1.3333 under UIScale 810 / 806), and the 1e-6 px slack of the line test cut
/// the last line: the label was sized for two of its three lines while its frame kept three. Each label is
/// checked against the same label in a fixed frame.
#[test]
fn an_automatic_label_keeps_the_lines_its_automatic_frame_was_sized_for() {
    let script = r#"
        return function(Target)
            local function Label(Parent, Lines)
                local Label = Instance.new("TextLabel")
                Label.AutomaticSize = Enum.AutomaticSize.Y
                Label.FontFace = Font.new("rbxasset://fonts/families/FredokaOne.json")
                Label.Size = UDim2.fromOffset(179, 0)
                Label.Text = string.rep("Line\n", Lines - 1) .. "Line"
                Label.TextSize = 22
                Label.TextWrapped = true
                Label.Parent = Parent
                return Label
            end
            local Cases = {}
            local Scales = { 810 / 806 }
            for Percent = 70, 130 do
                table.insert(Scales, Percent / 100)
            end
            for Index, Value in Scales do
                for Lines = 1, 4 do
                    local Card = Instance.new("Frame")
                    Card.Size = UDim2.fromOffset(400, 300)
                    Card.Position = UDim2.fromOffset(Lines * 10, Index * 2)
                    local Scale = Instance.new("UIScale")
                    Scale.Scale = Value
                    Scale.Parent = Card
                    Card.Parent = Target
                    local Holder = Instance.new("Frame")
                    Holder.AutomaticSize = Enum.AutomaticSize.Y
                    Holder.Size = UDim2.fromOffset(190, 0)
                    Holder.Parent = Card
                    local Fixed = Instance.new("Frame")
                    Fixed.Position = UDim2.fromOffset(200, 0)
                    Fixed.Size = UDim2.fromOffset(190, 300)
                    Fixed.Parent = Card
                    table.insert(Cases, { Value, Lines, Label(Holder, Lines), Holder, Label(Fixed, Lines) })
                end
            end
            local Short = 0
            local Unfit = 0
            for _, Case in Cases do
                local Value, Lines, Inner, Holder, Reference = table.unpack(Case)
                local Kept = math.abs(Inner.TextBounds.Y - Reference.TextBounds.Y) < 0.01
                local Filled = math.abs(Inner.AbsoluteSize.Y - Holder.AbsoluteSize.Y) < 0.01
                if not (Kept and Filled) then
                    Short += 1
                    print(`short {Value} x{Lines}: bounds {Inner.TextBounds.Y} of {Reference.TextBounds.Y}, label {Inner.AbsoluteSize.Y} in {Holder.AbsoluteSize.Y}`)
                end
                if not Inner.TextFits then
                    Unfit += 1
                    print(`unfit {Value} x{Lines}: bounds {Inner.TextBounds.Y}, size {Inner.AbsoluteSize.Y}`)
                end
            end
            print(`checked {#Cases}, short {Short}, unfit {Unfit}`)
        end
    "#;
    for pixel_scale in [1.0, 1.25, 1.3333, 1.5, 2.0] {
        let lines = run(script, pixel_scale, 0.1);
        assert_eq!(lines.last().map(String::as_str), Some("print: checked 248, short 0, unfit 0"), "DPI {pixel_scale}: {lines:#?}");
    }
}

/// What lays a text out again, in Roblox 0.751's numbers at a display scale of 1.5 (recordings automation/client/rui_focus_fits and
/// rui_features_fits, 2026-12-24, two sessions each). The focus shows a RichText TextBox's tags, as plain text whose height TextFits
/// leaves out; a TextBox without RichText keeps its layout, and its height counts from its first focus on. OpenTypeFeatures written after
/// a new Size, which alone lays nothing out, does.
#[test]
fn the_focus_and_text_features_lay_text_out_again() {
    if crate::engine::text::fonts::discover_content_root().is_none() {
        eprintln!("skipped: no Roblox install");
        return;
    }
    let script = r#"
        return function(Target)
            local function Say(What, A)
                print(string.format("%s %d,%d %s", What, A.TextBounds.X, A.TextBounds.Y, tostring(A.TextFits)))
            end
            local function Made(Class, Size, Rich, Text, W, H)
                local A = Instance.new(Class)
                A.Font = Enum.Font.SourceSans
                A.TextSize = Size
                A.RichText = Rich
                A.Text = Text
                A.Size = UDim2.fromOffset(W, H)
                A.Parent = Target
                return A
            end
            for _, Case in { { true, "<b>Hi</b> you" }, { false, "one two three" } } do
                for _, H in { 100, 12 } do
                    local A = Made("TextBox", 20, Case[1], Case[2], 400, H)
                    A.ClearTextOnFocus = false
                    Say("made", A)
                    A:CaptureFocus()
                    Say("focused", A)
                    A:ReleaseFocus()
                    Say("released", A)
                end
            end
            for _, Class in { "TextLabel", "TextBox" } do
                local A = Made(Class, 60, false, "ffi fi ffl ff fl office ffi fi ffl ff fl", 1600, 200)
                Say("made", A)
                A.Size = UDim2.fromOffset(1500, 40)
                Say("resized", A)
                A.OpenTypeFeatures = "-liga"
                Say("without ligatures", A)
            end
        end
    "#;
    let lines = run(script, 1.5, 0.1);
    let expected = [
        "made 45,20 true", "focused 100,20 true", "released 45,20 true",
        "made 45,20 false", "focused 100,20 true", "released 45,20 false",
        "made 96,20 true", "focused 96,20 true", "released 96,20 true",
        "made 96,20 true", "focused 96,20 false", "released 96,20 false",
        "made 528,60 true", "resized 528,60 false", "without ligatures 530,60 true",
        "made 528,60 true", "resized 528,60 false", "without ligatures 530,60 true",
    ];
    assert_eq!(lines, expected.map(|line| format!("print: {line}")), "{lines:#?}");
}

/// Moving a non-scroll parent shifts its same-shape subtree via `store` -> `moved(id, false)` ->
/// `shift_children(id, false)`. Every shifted record must count under `stats.moved`, never
/// `stats.scroll_moved` or `stats.scroll_passes`, so `desktop_layout_cpu_ms` does not charge
/// a second (scroll) pass.
#[test]
fn non_scroll_parent_move_counts_moved_descendants_not_scroll_moved() {
    let (lua, engine) = start(1.0);
    let exports = lua.create_table().expect("exports");
    let source = r#"
        local Gui = Instance.new("ScreenGui")
        Gui.Name = "Story"
        Gui.Parent = game:GetService("CoreGui")
        local Target = Instance.new("Frame")
        Target.Size = UDim2.fromScale(1, 1)
        Target.Parent = Gui
        local Panel = Instance.new("Frame")
        Panel.Size = UDim2.fromOffset(200, 200)
        Panel.Position = UDim2.fromOffset(0, 0)
        Panel.Parent = Target
        local Wrapper = Instance.new("Frame")
        Wrapper.Size = UDim2.fromOffset(180, 180)
        Wrapper.Position = UDim2.fromOffset(10, 10)
        Wrapper.Parent = Panel
        for I = 1, 20 do
            local Child = Instance.new("Frame")
            Child.Size = UDim2.fromOffset(40, 20)
            Child.Position = UDim2.fromOffset(0, (I - 1) * 8)
            Child.Parent = Wrapper
        end
        Exports.move_panel = function(X, Y)
            Panel.Position = UDim2.fromOffset(X, Y)
        end
    "#;
    run_script(&lua, &engine, source, "setup failed", &|_, env| env.put("Exports", &exports));
    let move_panel: LuaFunction = exports.read("move_panel").expect("move_panel fn");
    scheduler::run_until(&lua, &engine, 0.1).expect("initial layout");

    let before = super::layout::stats_snapshot(&engine);
    let call = engine_lua::globals::call(
        &lua,
        &engine,
        move_panel,
        LuaMultiValue::from([LuaValue::Number(40.0), LuaValue::Number(25.0)]),
    )
    .expect("move");
    if let CallOutcome::Failed(message, _) = call.outcome().unwrap() {
        panic!("move_panel failed: {message}");
    }
    super::layout::update_all(&engine);
    let after = super::layout::stats_snapshot(&engine);
    let delta = after.delta_since(&before);

    assert_eq!(delta.passes, 1, "expected 1 layout pass: {delta:?}");
    assert_eq!(delta.scroll_moved, 0, "non-scroll parent move must not increment scroll_moved: {delta:?}");
    assert_eq!(delta.scroll_passes, 0, "non-scroll parent move must not increment scroll_passes: {delta:?}");
    assert_eq!(delta.moved, 22, "expected Panel + Wrapper + 20 children moved via same_shape/shift_children: {delta:?}");
    drop(lua);
}

/// Runs `job` (a sim job's body: `emit` prints, its result printed as `RESULT`) as a playing client's script at device
/// scale `pixel_scale` for `seconds` of frames; returns the output lines.
fn run_play_job(job: &str, pixel_scale: f64, seconds: f64) -> Vec<String> {
    let mut options = Options { mode: "play".into(), pixel_scale, ..crate::engine::options() };
    options.profile.device.viewport = Some((1200.0, 900.0));
    let engine = crate::engine::new_engine(options).expect("engine");
    let lua = Lua::new().unwrap();
    crate::engine::start_for_test(&lua, &engine).expect("start");
    let source = format!(
        "task.spawn(function()\n local function emit(Value) print('EMIT ' .. tostring(Value)) end\n local Result = (function()\n{job}\n end)()\n print('RESULT ' .. tostring(Result))\nend)"
    );
    run_script(&lua, &engine, &source, "job failed", &|_, _| Ok(()));
    scheduler::run_until(&lua, &engine, seconds).expect("frames");
    let lines = engine.state.borrow().output.entries.iter().map(|e| format!("{}: {}", e.kind, e.message)).collect();
    drop(lua);
    lines
}

/// StyleQueries take the sizes written before the frame's layout point, where a playing client's style pass runs (after the
/// render step's bindings and the tween step): a Size, UIScale or 0-length tween written in Stepped, PostSimulation,
/// Heartbeat, deferred work or after a task.wait reads IsActive true at the next RenderStepped, one in a binding at its own
/// render step's, one in RenderStepped, PreRender or a MessageOut handler (after the style pass) a render step later (a
/// 0.747 client, data/studio/style-query-late: every line of the 18 cases).
#[test]
fn style_queries_take_the_sizes_written_before_the_frames_layout_point() {
    let client: serde_json::Value = serde_json::from_str(include_str!("../../../data/studio/style-query-late/client.json")).expect("measurements");
    let lines = run_play_job(include_str!("../../../data/studio/style-query-late/probe.luau"), 1.0, 5.0);
    let result = lines.iter().find_map(|line| line.strip_prefix("print: RESULT ")).unwrap_or_else(|| panic!("no result: {lines:#?}"));
    let got: Vec<&str> = result.split('\n').collect();
    let want: Vec<&str> = client["lines"].as_array().unwrap().iter().map(|line| line.as_str().unwrap()).collect();
    let misses: Vec<String> = want.iter().zip(&got).filter(|(want, got)| want != got).map(|(want, got)| format!("client {want}\nours   {got}")).collect();
    assert_eq!(got.len(), want.len(), "{} cases, the client {}: {got:#?}", got.len(), want.len());
    assert!(misses.is_empty(), "{} of {} cases differ:\n{}", misses.len(), want.len(), misses.join("\n"));
}

/// A joiner (ZWJ, ZWNJ) is one grapheme cluster with the character before it, and the cluster takes a face that has
/// both: in SourceSans, which has no joiner, "A\u{200D}" measures as Arimo's "A", "A\u{200C}B" as "A\u{200D}B", and the B
/// after a joiner stays SourceSans' (a Roblox 0.747 client, fixtures/text-probe-zwj.luau). Needs Studio's fonts.
#[test]
fn a_joiner_takes_the_character_before_it_into_a_face_that_has_both() {
    if crate::engine::text::fonts::discover_content_root().is_none() {
        eprintln!("skipped: needs Studio's fonts (SourceSans without a joiner, Arimo with one)");
        return;
    }
    let script = r#"
        return function(Target)
            local TextService = game:GetService("TextService")
            local function Width(Text, Family)
                local L = Instance.new("TextLabel")
                L.FontFace = Font.new("rbxasset://fonts/families/" .. Family .. ".json")
                L.TextSize = 32
                L.Size = UDim2.fromOffset(400, 50)
                L.Text = Text
                L.Parent = Target
                return L.TextBounds.X
            end
            print(Width("A\u{200D}", "SourceSansPro"), Width("A", "Arimo"))
            print(Width("A\u{200C}B", "SourceSansPro"), Width("A\u{200D}B", "SourceSansPro"))
            print(Width("\u{200D}B", "SourceSansPro"), Width("B", "SourceSansPro"))
            print(Width("A", "SourceSansPro") ~= Width("A", "Arimo"))
        end
    "#;
    let lines = run(script, 1.5, 0.2);
    let printed: Vec<&str> = lines.iter().filter_map(|line| line.strip_prefix("print: ")).collect();
    assert_eq!(printed.len(), 4, "{lines:#?}");
    for pair in &printed[..3] {
        let values: Vec<&str> = pair.split(' ').collect();
        assert_eq!(values[0], values[1], "{lines:#?}");
    }
    assert_eq!(printed[3], "true", "the two faces' A differ, so the first line is not vacuous: {lines:#?}");
}

/// A UIScale in a ScreenGui scales the ScreenGui's content, its texts' TextBounds included, as a client does (a 0.747 client
/// through the sim: a 200 x 100 frame reads 300 x 150 under a ScreenGui's UIScale 1.5, a wrapped AutomaticSize Y label's
/// TextBounds 280 x 169.56 where unscaled it is 189 x 113.04, pass.rs `layout_root`). A window whose UIScale follows the
/// screen holds a UIListLayout column of wrapped AutomaticSize Y labels and of blocks sized as a game sizes its notes
/// (TextBounds over the UIScale above, again on each TextBounds change): no text runs into the block below it, at the start
/// and after the screen is resized (a window's resize, layout::resize_screen).
#[test]
fn a_screen_guis_ui_scale_scales_its_text_and_wrapped_blocks_keep_their_height() {
    let script = r#"
        return function(Target)
            local Gui = Instance.new("ScreenGui")
            Gui.Name = "Notes"
            Gui.IgnoreGuiInset = true
            local Scale = Instance.new("UIScale")
            Scale.Parent = Gui
            local function Fit()
                if Gui.AbsoluteSize.Y > 0 then
                    Scale.Scale = Gui.AbsoluteSize.Y / 400
                end
            end
            Gui:GetPropertyChangedSignal("AbsoluteSize"):Connect(Fit)
            local Column = Instance.new("Frame")
            Column.Size = UDim2.new(0, 300, 1, 0)
            Column.Parent = Gui
            local List = Instance.new("UIListLayout")
            List.SortOrder = Enum.SortOrder.LayoutOrder
            List.Parent = Column
            local Box = Instance.new("Frame")
            Box.Name = "Box"
            Box.Size = UDim2.fromOffset(100, 10)
            Box.LayoutOrder = 0
            Box.Parent = Column
            local Face = Font.new("rbxasset://fonts/families/SourceSansPro.json")
            local function Label(Name, Words)
                local L = Instance.new("TextLabel")
                L.Name = Name
                L.FontFace = Face
                L.TextSize = 18
                L.LineHeight = 1.32
                L.TextWrapped = true
                L.TextXAlignment = Enum.TextXAlignment.Left
                L.TextYAlignment = Enum.TextYAlignment.Top
                -- (a line break in each line: lines without a font too, which wrapping adds to where one measures)
                L.Text = string.rep("words of a long paragraph\n", Words)
                return L
            end
            local Items = { Box }
            for Index = 1, 3 do
                local L = Label("Auto" .. Index, Index * 5)
                L.AutomaticSize = Enum.AutomaticSize.Y
                L.Size = UDim2.new(1, 0, 0, 0)
                L.LayoutOrder = Index
                L.Parent = Column
                table.insert(Items, L)
            end
            for Index = 4, 5 do
                local Block = Instance.new("Frame")
                Block.Name = "Block" .. Index
                Block.LayoutOrder = Index
                Block.Size = UDim2.new(1, 0, 0, 0)
                Block.Parent = Column
                -- (rich, as the game's notes: its TextBounds is the whole text's however short the box starts)
                local L = Label("Text", Index * 4)
                L.RichText = true
                L.Size = UDim2.new(1, 0, 0, 0)
                local function Resize()
                    local Height = math.ceil(L.TextBounds.Y / Scale.Scale)
                    L.Size = UDim2.new(1, 0, 0, Height)
                    Block.Size = UDim2.new(1, 0, 0, Height)
                end
                L:GetPropertyChangedSignal("TextBounds"):Connect(Resize)
                L.Parent = Block
                Resize()
                table.insert(Items, Block)
            end
            Fit()
            Gui.Parent = Target:FindFirstAncestorOfClass("ScreenGui").Parent
            local function Report(Phase)
                local Overlaps, Short = 0, 0
                for Index, Item in Items do
                    local L = if Item:IsA("TextLabel") then Item else Item:FindFirstChild("Text")
                    if L then
                        if L.AbsoluteSize.Y < L.TextBounds.Y - 0.01 then
                            Short += 1
                        end
                        local Next = Items[Index + 1]
                        if Next and L.AbsolutePosition.Y + L.TextBounds.Y > Next.AbsolutePosition.Y + 0.01 then
                            Overlaps += 1
                        end
                    end
                end
                local Last = Items[#Items]:FindFirstChild("Text")
                print(string.format("%s scale %.2f box %.2f overlaps %d short %d", Phase, Scale.Scale, Box.AbsoluteSize.X, Overlaps, Short))
                print(string.format("%s text %.2f", Phase, Last.TextBounds.Y / Scale.Scale))
            end
            task.spawn(function()
                task.wait(0.1)
                Report("start")
                task.wait(0.2)
                Report("resized")
            end)
        end
    "#;
    let directory = crate::test_dirs::unique("r-interface-screen-uiscale");
    let fonts = (crate::engine::text::fonts::discover_content_root().is_none() && crate::test_dirs::test_font().is_some()).then(|| {
        std::fs::create_dir_all(&directory).unwrap();
        crate::engine::cli::own_fonts(&directory, &crate::engine::default_repo())
    });
    let (lua, engine) = start_in(1.5, Some((800.0, 600.0)));
    if let Some(fonts) = &fonts {
        use crate::engine::GuiEngine;
        *engine.text().borrow_mut() = Some(crate::engine::text::TextEngine::new(fonts.clone()));
    }
    show(&lua, &engine, script);
    scheduler::run_until(&lua, &engine, 0.2).expect("frames");
    super::layout::resize_screen(&engine, 1000.0, 500.0);
    scheduler::run_until(&lua, &engine, 0.5).expect("frames");
    let lines: Vec<String> = engine.state.borrow().output.entries.iter().map(|e| format!("{}: {}", e.kind, e.message)).collect();
    drop(lua);
    let _ = std::fs::remove_dir_all(&directory);
    let printed: Vec<&str> = lines.iter().filter_map(|line| line.strip_prefix("print: ")).collect();
    let checks: Vec<&str> = printed.iter().copied().filter(|line| !line.contains(" text ")).collect();
    assert_eq!(checks, ["start scale 1.50 box 150.00 overlaps 0 short 0", "resized scale 1.25 box 125.00 overlaps 0 short 0"], "{lines:#?}");
    // (the last block holds its 20 lines: TextBounds measured them, in local px 18 + 19 x 18 x 1.32 or more)
    let text = |phase: &str| printed.iter().find_map(|line| line.strip_prefix(phase)?.strip_prefix(" text ")?.parse::<f64>().ok()).unwrap_or(0.0);
    assert!(text("start") > 400.0 && text("resized") > 400.0, "{lines:#?}");
}

/// TextService:GetTextSize measures Enum.Font.SourceSansItalic with the upright face, though a label of that font shows the
/// italic one (Studio 0.751; r-engine's recording parity-server/text_source_sans_italic). Needs Studio's fonts.
#[test]
fn get_text_size_measures_source_sans_italic_upright() {
    if crate::engine::text::fonts::discover_content_root().is_none() {
        eprintln!("skipped: needs Studio's fonts (SourceSans, SourceSans Italic)");
        return;
    }
    let script = r#"
        return function(Target)
            local TextService = game:GetService("TextService")
            local Text = "The quick brown fox jumps over the lazy dog"
            local function Size(Font)
                return TextService:GetTextSize(Text, 32, Font, Vector2.new(4000, 100)).X
            end
            local L = Instance.new("TextLabel")
            L.Font, L.TextSize, L.Size, L.Text = Enum.Font.SourceSansItalic, 32, UDim2.fromOffset(4000, 100), Text
            L.Parent = Target
            print(Size(Enum.Font.SourceSansItalic) == Size(Enum.Font.SourceSans), math.abs(L.TextBounds.X - Size(Enum.Font.SourceSans)) > 5)
        end
    "#;
    let lines = run(script, 1.0, 0.2);
    assert!(lines.iter().any(|line| line == "print: true true"), "{lines:#?}");
}

/// TextService:GetTextSizeOffsetAsync refuses what its signature refuses, as every method does
#[test]
fn get_text_size_offset_checks_its_arguments() {
    let script = r#"
        return function()
            local TextService = game:GetService("TextService")
            local function Runs(...)
                return (pcall(TextService.GetTextSizeOffsetAsync, TextService, ...))
            end
            print(Runs(), Runs(20), Runs("wide", Font.fromEnum(Enum.Font.SourceSans)), Runs(20, Font.fromEnum(Enum.Font.SourceSans)))
        end
    "#;
    let lines = run(script, 1.0, 0.2);
    assert!(lines.iter().any(|line| line == "print: false false false true"), "{lines:#?}");
}
