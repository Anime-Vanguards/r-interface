//! Roblox's own ProximityPrompt UI (Style Default) on a playing client's screen: r-engine decides which prompts show, where they
//! are and their holds (`world::interact::shown_prompts`); this draws each and passes a click or a tap on one to it
//! (`world::interact::press_prompt`). From Roblox's documentation (the ProximityPrompt page and the guide
//! create.roblox.com/docs/ui/proximity-prompts: ObjectText, ActionText, KeyboardKeyCode, GamepadKeyCode, HoldDuration, Style,
//! ClickablePrompt, UIOffset, AutoLocalize, RootLocalizationTable) and from pictures of a Studio 0.751 play test's client taken
//! with our own automation tool (2880 x 1620 at device scale 1.5, a part 8 studs ahead of the character, each state against
//! the same view without the prompt, and every frame of the prompt coming, going, pressed and held, numbered by a frame
//! counter of the recording's own;
//! docs/render.md "Roblox's prompt UI").
//!
//! What a client draws, in GUI pixels (the same at every distance: the prompt keeps its size on the screen):
//!   - A panel 72 tall centred on the prompt's point on the screen (WorldToViewportPoint of its part, attachment or the model's
//!     PrimaryPart), UIOffset's X to the right and its Y up: (17, 17, 17) at BackgroundTransparency 0.2, corners of 8. 72 wide
//!     with no text, else 72 + the wider text's width + 24.
//!   - The key: a disc 48 across centred at (36, 36), (163, 162, 165) at 0.5, and centred on it the install's
//!     Controls/key_single.png at 28 x 30 holding the key's name (Gotham Medium 14, white, 1 px above the centre: the KeyCode's
//!     name, "Ctrl" for LeftControl and RightControl, wider than the frame for a long name), or for Return, Tab, LeftShift,
//!     RightShift and Backspace the install's Controls/return.png, tab.png, shift.png or backspace.png at 36 x 36 in it.
//!   - ActionText (Gotham Medium 16, white) and ObjectText (Gotham Medium 12, 0.7 grey) left-aligned at x 72, no rich text:
//!     ActionText alone centred on the panel's height, ObjectText on the upper line whether ActionText is there or not.
//!   - Coming (r-engine shows it, or a press that hid it is let go): the panel and the texts fade in over 0.2 s (Quad Out), the
//!     texts sliding in from 32 px left; the disc and the key fade in over 0.06 s (Linear). Going (r-engine hides it, or a press
//!     triggers it: a HoldDuration 0 prompt at the press, another as its hold triggers) the same backwards.
//!   - A hold (HoldDuration over 0, until it triggers): the panel and the texts fade out over 0.2 s (Quad Out) as the texts slide
//!     right (about 16 px: the ring covers them, so the fit is loose) and the disc grows to 64 across; round it the install's
//!     Controls/RadialFill.png (58 across at the disc's 48, growing with it) fills clockwise from the top over HoldDuration.
//!     Let go early, the panel comes back, the disc shrinks and the ring empties over 0.5 s (Quad Out).
//!
//! It is one ScreenGui outside the DataModel (no game script can reach it), drawn in the PlayerGui pass under every one of the
//! game's ScreenGuis, as a client draws its BillboardGuis, and met by input there too: a ScreenGui of the game's over a prompt
//! takes the click first. A prompt that a click or a tap presses (ClickablePrompt, or a touch screen: r-engine's
//! `ShownPrompt::clickable`) holds a button over its panel: the press reaches no ClickDetector under it, as any GuiButton's; its
//! press holds the prompt (InputHoldBegin), its release, wherever it is, lets go (InputHoldEnd). Without a Roblox install the
//! panel, the disc and the texts are drawn and the install's pictures are not.
//!
//! Not measured, r-interface's own: the gamepad's and the touch screen's look (the install's picture of the gamepad's button,
//! Controls/DesignSystem/<GamepadKeyCode>.png, or of a tap, Controls/TouchTapIcon.png, in place of the key's frame), the hover
//! look, how several prompts on one part stack, and a prompt behind the camera (not drawn).

use std::cell::{OnceCell, RefCell};

use r_engine::luau;
use rbx_dom_weak::types as dom;
use r_engine::lua::instance_value;
use r_engine::world::{
    camera,
    interact::{self, PromptInput, ShownPrompt},
};

use super::{
    Engine, GuiEngine, InstanceId, Options,
    chrome::{Builder, Writer, colour, udim2},
    value::{Str, Value},
};

const GOTHAM: &str = "rbxasset://fonts/families/GothamSSm.json";
const CONTROLS: &str = "rbxasset://textures/ui/Controls/";
const KEY_FRAME: &str = "rbxasset://textures/ui/Controls/key_single.png";
const RING: &str = "rbxasset://textures/ui/Controls/RadialFill.png";
const TAP: &str = "rbxasset://textures/ui/Controls/TouchTapIcon.png";
const PANEL: (f32, f32, f32) = (17.0 / 255.0, 17.0 / 255.0, 17.0 / 255.0);
const PANEL_TRANSPARENCY: f64 = 0.2;
const DISC: (f32, f32, f32) = (163.0 / 255.0, 162.0 / 255.0, 165.0 / 255.0);
const DISC_TRANSPARENCY: f64 = 0.5;
const WHITE: (f32, f32, f32) = (1.0, 1.0, 1.0);
const OBJECT: (f32, f32, f32) = (0.7, 0.7, 0.7);
/// The panel's height, the width the key takes at its left and where the texts start
const HEIGHT: f64 = 72.0;
/// Right of the wider text
const RIGHT: f64 = 24.0;
/// Under every DisplayOrder a game's ScreenGui can have (an int32)
const ORDER: f64 = -2_147_483_649.0;
/// The ring's side round the 48 px disc
const RING_SIDE: f64 = 58.0;
/// How long the panel and the texts take to come and go, and a hold's change (Quad Out), s
const FADE: f64 = 0.2;
/// How long the disc and the key take to come and go (Linear), s
const KEY_FADE: f64 = 0.06;
/// How long a ring let go early takes to empty (Quad Out), s
const UNWIND: f64 = 0.5;
/// How far the texts slide as they come and go, and as a hold starts, px
const SLIDE: f64 = 32.0;
const HOLD_SLIDE: f64 = 16.0;
/// How much the disc grows during a hold (48 to 64 across)
const HOLD_GROWTH: f64 = 1.0 / 3.0;

/// A value moving to `to` since `at` (from `from`), over `length` s, Quad Out or Linear
#[derive(Clone, Copy, Debug, PartialEq)]
struct Tween {
    from: f64,
    to: f64,
    at: f64,
    length: f64,
    quad: bool,
}

impl Tween {
    fn new(from: f64, to: f64, at: f64, length: f64, quad: bool) -> Tween {
        Tween { from, to, at, length, quad }
    }

    fn value(&self, now: f64) -> f64 {
        let t = if self.length <= 0.0 { 1.0 } else { ((now - self.at) / self.length).clamp(0.0, 1.0) };
        let eased = if self.quad { 1.0 - (1.0 - t) * (1.0 - t) } else { t };
        self.from + (self.to - self.from) * eased
    }

    /// Moves to `to` from where it is now, unless it is going there already
    fn head(&mut self, to: f64, now: f64) {
        if self.to != to {
            *self = Tween { from: self.value(now), to, at: now, ..*self };
        }
    }
}

/// A prompt's ring
#[derive(Clone, Copy, Debug, PartialEq)]
enum Ring {
    None,
    /// Filling over its hold
    Filling { began: f64, duration: f64 },
    /// Full, as its hold triggered
    Full,
    /// Emptying from where a hold let go early left it
    Emptying(Tween),
}

impl Ring {
    fn filled(&self, now: f64) -> Option<f64> {
        match *self {
            Ring::None => None,
            Ring::Filling { began, duration } => Some(((now - began) / duration).clamp(0.0, 1.0)),
            Ring::Full => Some(1.0),
            Ring::Emptying(tween) => Some(tween.value(now)).filter(|filled| *filled > 0.0),
        }
    }
}

/// Which pointer holds a prompt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pointer {
    Mouse,
    Finger(u32),
}

/// The prompts' state in an engine (Gui::prompts)
#[derive(Default)]
pub struct Prompts {
    /// Drawing and hit testing have the engine alone. The client's first frame supplies the VM for Translator:Translate.
    vm: OnceCell<luau::WeakLua>,
    tree: RefCell<Option<Tree>>,
    /// The prompts drawn, the shown ones and those still going
    drawn: RefCell<Vec<Drawn>>,
    /// The prompts a pointer holds
    held: RefCell<Vec<(Pointer, InstanceId)>>,
}

impl Prompts {
    pub(super) fn set_vm(&self, lua: &luau::Lua) {
        self.vm.get_or_init(|| lua.weak());
    }

    pub(super) fn teardown(&self) {
        self.drawn.borrow_mut().clear();
    }
}

/// One translator while the prompt is on screen. GetTranslator follows the table's parents and sees edits to its entries.
struct Translator {
    table: InstanceId,
    locale: String,
    object: luau::UserData,
}

/// A prompt drawn, and how it moves
struct Drawn {
    prompt: InstanceId,
    translator: Option<Translator>,
    slot: usize,
    /// What r-engine last said of it (a prompt going keeps its place)
    last: ShownPrompt,
    /// Whether r-engine shows it no more
    gone: bool,
    /// The panel and the texts (1 shown), the disc and the key (1 shown), a hold (1 holding)
    shown: Tween,
    key: Tween,
    holding: Tween,
    ring: Ring,
    /// The panel's width as last laid out
    width: f64,
}

impl Drawn {
    fn new(shown: &ShownPrompt, slot: usize, now: f64) -> Drawn {
        Drawn {
            prompt: shown.prompt,
            translator: None,
            slot,
            last: *shown,
            gone: false,
            shown: Tween::new(0.0, 0.0, shown.since.min(now), FADE, true),
            key: Tween::new(0.0, 0.0, shown.since.min(now), KEY_FADE, false),
            holding: Tween::new(0.0, 0.0, now, FADE, true),
            ring: Ring::None,
            width: HEIGHT,
        }
    }

    /// What r-engine says of it now (`None`: no longer shown). Each change moves from when it happened where r-engine knows (the
    /// prompt shown, a press, a trigger), else from now (a hide, a release), so a picture of one moment shows what a client would
    fn follow(&mut self, shown: Option<&ShownPrompt>, now: f64) {
        if let Some(shown) = shown {
            self.last = *shown;
        }
        self.gone = shown.is_none();
        let hold = shown.and_then(|shown| shown.hold);
        let holding = hold.filter(|hold| hold.duration > 0.0 && !hold.triggered);
        self.ring = match (holding, hold) {
            (Some(hold), _) => Ring::Filling { began: hold.began, duration: hold.duration },
            (None, Some(hold)) if hold.triggered && hold.duration > 0.0 => Ring::Full,
            // (let go before it triggered: the ring empties)
            (None, _) => match self.ring {
                Ring::Filling { .. } => Ring::Emptying(Tween::new(self.ring.filled(now).unwrap_or(0.0), 0.0, now, UNWIND, true)),
                // (shown again after its trigger: none)
                Ring::Full => Ring::None,
                ring => ring,
            },
        };
        let triggered = hold.filter(|hold| hold.triggered).map(|hold| (hold.began + hold.duration).min(now));
        let visible = !self.gone && triggered.is_none();
        let at = match (visible, shown, triggered) {
            // (coming: when r-engine showed it, or now, back from a press)
            (true, Some(shown), _) if shown.since >= self.shown.at => shown.since.min(now),
            (false, _, Some(triggered)) => triggered,
            _ => now,
        };
        let to = if visible { 1.0 } else { 0.0 };
        self.shown.head(to, at);
        self.key.head(to, at);
        let (holding, at) = match holding {
            Some(hold) => (1.0, hold.began.min(now)),
            None => (0.0, triggered.unwrap_or(now)),
        };
        self.holding.head(holding, at);
    }

    /// Whether it is gone and its going is over
    fn over(&self, now: f64) -> bool {
        self.gone && self.shown.value(now) <= 0.0 && self.key.value(now) <= 0.0
    }
}

struct Tree {
    gui: InstanceId,
    slots: Vec<Slot>,
}

/// The instances of one prompt's UI, made as the moment needs them and kept for the next
#[derive(Clone)]
struct Slot {
    holder: InstanceId,
    panel: InstanceId,
    disc: InstanceId,
    disc_scale: InstanceId,
    key_frame: InstanceId,
    key_text: InstanceId,
    key_image: InstanceId,
    /// The ring's halves: each one's clip, image and gradient
    ring: [(InstanceId, InstanceId, InstanceId); 2],
    object: InstanceId,
    action: InstanceId,
    hit: InstanceId,
}

/// Whether this run draws prompts: a playing client
fn shows(options: &Options) -> bool {
    !options.edit_mode() && !options.server()
}

/// Tells r-engine this run draws Roblox's prompt UI
pub fn install(engine: &Engine) {
    if shows(&engine.options) {
        interact::draw_prompts(engine);
    }
}

/// Whether `id` is the prompts' ScreenGui
pub fn is_root(engine: &Engine, id: InstanceId) -> bool {
    engine.gui().prompts.tree.try_borrow().is_ok_and(|tree| tree.as_ref().is_some_and(|tree| tree.gui == id))
}

/// The ScreenGui input meets the prompts in (none until a prompt is first drawn)
pub fn input_roots(engine: &Engine) -> Vec<InstanceId> {
    match engine.gui().prompts.tree.try_borrow() {
        Ok(tree) => tree.as_ref().map(|tree| tree.gui).into_iter().collect(),
        Err(_) => Vec::new(),
    }
}

/// Brings the prompts up to date before an input meets them (as a draw would)
pub fn prepare(engine: &Engine) {
    roots(engine);
}

/// The ScreenGui to draw: none until a prompt shows; set to what the moment shows
pub fn roots(engine: &Engine) -> Vec<InstanceId> {
    if !shows(&engine.options) || engine.reflection.class_id("ScreenGui").is_none() {
        return Vec::new();
    }
    let prompts = &engine.gui().prompts;
    let (shown, input) = interact::shown_prompts(engine);
    let now = engine.state.borrow().sched.time();
    let busy = {
        let Ok(mut drawn) = prompts.drawn.try_borrow_mut() else { return Vec::new() };
        follow(&mut drawn, &shown, now);
        !drawn.is_empty()
    };
    let Ok(mut tree) = prompts.tree.try_borrow_mut() else { return Vec::new() };
    if tree.is_none() {
        if !busy {
            return Vec::new();
        }
        *tree = build(engine);
        if let Some(input) = super::input::get(engine) {
            input.invalidate_hit();
        }
    }
    let Some(tree) = tree.as_mut() else { return Vec::new() };
    update(engine, prompts, tree, input, now);
    super::layout::ensure_uncharged(engine, tree.gui);
    // (the panels' widths follow their texts' as laid out)
    if size_panels(engine, prompts, tree) {
        super::layout::ensure_uncharged(engine, tree.gui);
    }
    vec![tree.gui]
}

/// The drawn list follows the shown one: new prompts come, gone ones go (and are dropped once their going is over), each keeps
/// its slot
fn follow(drawn: &mut Vec<Drawn>, shown: &[ShownPrompt], now: f64) {
    for each in drawn.iter_mut() {
        each.follow(shown.iter().find(|shown| shown.prompt == each.prompt), now);
    }
    drawn.retain(|each| !each.over(now));
    for shown in shown {
        if drawn.iter().all(|each| each.prompt != shown.prompt) {
            let slot = (0..).find(|slot| drawn.iter().all(|each| each.slot != *slot)).unwrap_or(0);
            let mut each = Drawn::new(shown, slot, now);
            each.follow(Some(shown), now);
            drawn.push(each);
        }
    }
}

fn build(engine: &Engine) -> Option<Tree> {
    let b = Builder { engine };
    let gui = b.make("ScreenGui", "ProximityPrompts", None, vec![
        ("DisplayOrder", Value::Number(ORDER)),
        ("IgnoreGuiInset", Value::Bool(true)),
        ("ScreenInsets", b.item("ScreenInsets", "None")),
        ("ZIndexBehavior", b.item("ZIndexBehavior", "Sibling")),
        ("ResetOnSpawn", Value::Bool(false)),
    ])?;
    Some(Tree { gui, slots: Vec::new() })
}

fn make_slot(engine: &Engine, gui: InstanceId, index: usize) -> Option<Slot> {
    let b = Builder { engine };
    let none = |name: &'static str| (name, Value::Number(1.0));
    let centre = || Value::Vector2(dom::Vector2::new(0.5, 0.5));
    let holder = b.make("Frame", &format!("Prompt_{index}"), Some(gui), vec![
        ("AnchorPoint", centre()),
        ("Size", udim2(0.0, HEIGHT, 0.0, HEIGHT)),
        none("BackgroundTransparency"),
        ("BorderSizePixel", Value::Number(0.0)),
        ("Visible", Value::Bool(false)),
    ])?;
    let panel = b.make("Frame", "Panel", Some(holder), vec![
        ("Size", udim2(1.0, 0.0, 1.0, 0.0)),
        ("BackgroundColor3", colour(PANEL)),
        ("BackgroundTransparency", Value::Number(PANEL_TRANSPARENCY)),
        ("BorderSizePixel", Value::Number(0.0)),
    ])?;
    b.corner(panel, 0.0, 8.0)?;
    // (the disc and the ring round it, which grow together during a hold: a UIScale on the disc)
    let disc = b.make("Frame", "Key", Some(holder), vec![
        ("AnchorPoint", centre()),
        ("Position", udim2(0.0, HEIGHT / 2.0, 0.0, HEIGHT / 2.0)),
        ("Size", udim2(0.0, 48.0, 0.0, 48.0)),
        ("BackgroundColor3", colour(DISC)),
        ("BackgroundTransparency", Value::Number(DISC_TRANSPARENCY)),
        ("BorderSizePixel", Value::Number(0.0)),
    ])?;
    b.corner(disc, 1.0, 0.0)?;
    let disc_scale = b.make("UIScale", "UIScale", Some(disc), vec![])?;
    // (the ring: two halves of its box, each clipping the whole ring, whose gradient shows the part filled)
    let mut ring = Vec::new();
    for (name, right) in [("RingRight", true), ("RingLeft", false)] {
        let clip = b.make("Frame", name, Some(disc), vec![
            ("Position", udim2(0.0, if right { 24.0 } else { 24.0 - RING_SIDE / 2.0 }, 0.0, 24.0 - RING_SIDE / 2.0)),
            ("Size", udim2(0.0, RING_SIDE / 2.0, 0.0, RING_SIDE)),
            none("BackgroundTransparency"),
            ("BorderSizePixel", Value::Number(0.0)),
            ("ClipsDescendants", Value::Bool(true)),
            ("Visible", Value::Bool(false)),
        ])?;
        let image = b.make("ImageLabel", "Ring", Some(clip), vec![
            ("Position", udim2(0.0, if right { -RING_SIDE / 2.0 } else { 0.0 }, 0.0, 0.0)),
            ("Size", udim2(0.0, RING_SIDE, 0.0, RING_SIDE)),
            none("BackgroundTransparency"),
            ("BorderSizePixel", Value::Number(0.0)),
            ("Image", Value::String(Str::from(RING))),
        ])?;
        let point = |at: f32, transparency: f32| dom::NumberSequenceKeypoint::new(at, transparency, 0.0);
        let gradient = b.make("UIGradient", "Fill", Some(image), vec![(
            "Transparency",
            Value::NumberSequence(std::rc::Rc::new(dom::NumberSequence { keypoints: vec![point(0.0, 0.0), point(0.5, 0.0), point(0.501, 1.0), point(1.0, 1.0)] })),
        )])?;
        ring.push((clip, image, gradient));
    }
    let centred = |name: &str, width: f64, height: f64| {
        b.make("ImageLabel", name, Some(holder), vec![
            ("AnchorPoint", centre()),
            ("Position", udim2(0.0, HEIGHT / 2.0, 0.0, HEIGHT / 2.0)),
            ("Size", udim2(0.0, width, 0.0, height)),
            none("BackgroundTransparency"),
            ("BorderSizePixel", Value::Number(0.0)),
            ("Image", Value::String(Str::from(""))),
        ])
    };
    let key_frame = centred("KeyFrame", 28.0, 30.0)?;
    let key_image = centred("KeyImage", 36.0, 36.0)?;
    let key_text = b.make("TextLabel", "KeyText", Some(holder), vec![
        ("Position", udim2(0.0, 12.0, 0.0, 11.0)),
        ("Size", udim2(0.0, 48.0, 0.0, 48.0)),
        none("BackgroundTransparency"),
        ("BorderSizePixel", Value::Number(0.0)),
        ("FontFace", b.font(GOTHAM, "Medium")),
        ("TextSize", Value::Number(14.0)),
        ("TextColor3", colour(WHITE)),
        ("Text", Value::String(Str::from(""))),
    ])?;
    let text = |name: &str, size: f64, colour3: (f32, f32, f32)| {
        b.make("TextLabel", name, Some(holder), vec![
            ("Size", udim2(0.0, 0.0, 0.0, HEIGHT)),
            ("AutomaticSize", b.item("AutomaticSize", "X")),
            none("BackgroundTransparency"),
            ("BorderSizePixel", Value::Number(0.0)),
            ("FontFace", b.font(GOTHAM, "Medium")),
            ("TextSize", Value::Number(size)),
            ("TextColor3", colour(colour3)),
            ("TextXAlignment", b.item("TextXAlignment", "Left")),
            ("Text", Value::String(Str::from(""))),
        ])
    };
    let object = text("ObjectText", 12.0, OBJECT)?;
    let action = text("ActionText", 16.0, WHITE)?;
    let hit = b.make("ImageButton", "Button", Some(holder), vec![
        ("Size", udim2(1.0, 0.0, 1.0, 0.0)),
        none("BackgroundTransparency"),
        none("ImageTransparency"),
        ("BorderSizePixel", Value::Number(0.0)),
        ("AutoButtonColor", Value::Bool(false)),
        ("Selectable", Value::Bool(false)),
        ("Active", Value::Bool(true)),
        ("ZIndex", Value::Number(2.0)),
    ])?;
    let [right, left]: [(InstanceId, InstanceId, InstanceId); 2] = ring.try_into().ok()?;
    Some(Slot { holder, panel, disc, disc_scale, key_frame, key_text, key_image, ring: [right, left], object, action, hit })
}

/// What stands for a prompt's key on the disc: its frame holding a name or a picture, or a picture alone
#[derive(Debug, PartialEq)]
enum KeyLook {
    Name(String),
    Framed(String),
    Alone(String),
}

fn enum_name(engine: &Engine, prompt: InstanceId, property: &str) -> String {
    let state = engine.state.borrow();
    let item = engine.reflection.name_id(property).and_then(|name| state.dom.raw_get(prompt, name)).and_then(Value::as_enum);
    item.map(|item| engine.reflection.enum_item_info(item).name.to_string()).unwrap_or_default()
}

fn key_look(engine: &Engine, prompt: InstanceId, input: PromptInput) -> KeyLook {
    match input {
        PromptInput::Touch => KeyLook::Alone(TAP.to_string()),
        PromptInput::Gamepad => KeyLook::Alone(format!("{CONTROLS}DesignSystem/{}.png", enum_name(engine, prompt, "GamepadKeyCode"))),
        PromptInput::Keyboard => keyboard_look(&enum_name(engine, prompt, "KeyboardKeyCode")),
    }
}

/// A keyboard key's look: its picture for the keys that have one, else its name
fn keyboard_look(name: &str) -> KeyLook {
    let picture = match name {
        "Return" => "return",
        "Tab" => "tab",
        "LeftShift" | "RightShift" => "shift",
        "Backspace" => "backspace",
        "LeftControl" | "RightControl" => return KeyLook::Name("Ctrl".to_string()),
        _ => return KeyLook::Name(name.to_string()),
    };
    KeyLook::Framed(format!("{CONTROLS}{picture}.png"))
}

fn property(engine: &Engine, id: InstanceId, name: &str) -> Option<Value> {
    let name = engine.reflection.name_id(name)?;
    engine.state.borrow().dom.raw_get(id, name).cloned()
}

fn text_of(engine: &Engine, id: InstanceId, name: &str) -> String {
    match property(engine, id, name) {
        Some(Value::String(text)) => text.to_str_lossy().into_owned(),
        _ => String::new(),
    }
}

/// Without a root we have a recording for one table directly in LocalizationService. Don't choose between
/// competing tables.
fn service_table(engine: &Engine) -> Option<InstanceId> {
    let service = r_engine::services::find_service(engine, engine.world().game, "LocalizationService")?;
    let class = engine.reflection.class_id("LocalizationTable")?;
    let state = engine.state.borrow();
    let dom = &state.dom;
    let mut tables = dom.children_of(service).iter().copied().filter(|&id| dom.at(id).class == class);
    let table = tables.next()?;
    (tables.next().is_none() && dom.find_child_of_class(table, class).is_none()).then_some(table)
}

impl Drawn {
    /// The prompt's labels live outside the DataModel, where automatic GUI localization does not run. Use the prompt
    /// itself as the context of both translations, before the layout measures the labels for the panel and its button.
    fn texts(&mut self, engine: &Engine, prompts: &Prompts) -> (String, String) {
        let object = text_of(engine, self.prompt, "ObjectText");
        let action = text_of(engine, self.prompt, "ActionText");
        if matches!(property(engine, self.prompt, "AutoLocalize"), Some(Value::Bool(false))) {
            self.translator = None;
            return (object, action);
        }
        let root = property(engine, self.prompt, "RootLocalizationTable").and_then(|value| value.as_instance());
        let Some(table) = root.or_else(|| service_table(engine)) else {
            self.translator = None;
            return (object, action);
        };
        let Some(lua) = prompts.vm.get().and_then(luau::WeakLua::try_upgrade) else { return (object, action) };
        let Some(player) = engine.world().local_player else { return (object, action) };
        let service_locale = engine.options.profile.localization.roblox_locale_id();
        let mut locale = text_of(engine, player, "LocaleId");
        if locale.is_empty() {
            locale = service_locale.to_owned();
        }
        // The recording doesn't settle which locale wins when a player has a different one.
        if root.is_none() && (locale.is_empty() || locale != service_locale) {
            return (object, action);
        }
        if self.translator.as_ref().is_none_or(|t| t.table != table || t.locale != locale) {
            let Ok(luau::Value::UserData(root)) = instance_value(&lua, engine, table) else { return (object, action) };
            let Ok(translator) = root.field("GetTranslator").and_then(|method| {
                method.as_function()?.call_one(&[root.into(), lua.create_string(&locale)?.into()])?.read()
            }) else { return (object, action) };
            self.translator = Some(Translator { table, locale, object: translator });
        }
        let translator = &self.translator.as_ref().unwrap().object;
        let Ok(context) = instance_value(&lua, engine, self.prompt) else { return (object, action) };
        let translate = |text: String| translator.field("Translate").and_then(|method| {
            method.as_function()?.call_one(&[translator.into(), context.clone(), lua.create_string(&text)?.into()])?.to_str()
        }).unwrap_or(text);
        (translate(object), translate(action))
    }
}

fn update(engine: &Engine, prompts: &Prompts, tree: &mut Tree, input: PromptInput, now: f64) {
    let w = Writer { engine };
    let Some(camera_id) = camera::current(engine) else { return };
    let (width, height) = camera::viewport_size(engine, camera_id);
    let mut drawn = prompts.drawn.borrow_mut();
    let used = drawn.iter().map(|each| each.slot + 1).max().unwrap_or(0);
    while tree.slots.len() < used {
        let Some(slot) = make_slot(engine, tree.gui, tree.slots.len()) else { return };
        tree.slots.push(slot);
    }
    for (index, slot) in tree.slots.iter().enumerate() {
        let Some(each) = drawn.iter_mut().find(|each| each.slot == index) else {
            w.set(slot.holder, "Visible", Value::Bool(false));
            continue;
        };
        // (where the prompt is now, in front of the camera)
        let (at, _) = camera::world_to_viewport(engine, camera_id, each.last.at);
        let alive = engine.state.borrow().dom.get(each.prompt).is_some();
        let (shown, key, holding) = (each.shown.value(now), each.key.value(now), each.holding.value(now));
        if !alive || at.z <= 0.0 || (shown <= 0.0 && key <= 0.0) {
            w.set(slot.holder, "Visible", Value::Bool(false));
            continue;
        }
        let offset = match property(engine, each.prompt, "UIOffset") {
            Some(Value::Vector2(offset)) => (f64::from(offset.x), f64::from(offset.y)),
            _ => (0.0, 0.0),
        };
        // (UIOffset's Y is up)
        let (x, y) = (f64::from(at.x) + offset.0, f64::from(at.y) - offset.1);
        w.set(slot.holder, "Visible", Value::Bool(true));
        w.set(slot.holder, "Position", Value::UDim2(dom::UDim2::new(dom::UDim::new((x / f64::from(width)) as f32, 0), dom::UDim::new((y / f64::from(height)) as f32, 0))));
        // (the panel and the texts: shown, less a hold)
        let texts = shown * (1.0 - holding);
        let opaque = |transparency: f64, share: f64| Value::Number(1.0 - (1.0 - transparency) * share);
        w.set(slot.panel, "BackgroundTransparency", opaque(PANEL_TRANSPARENCY, texts));
        let (object, action) = each.texts(engine, prompts);
        // (the texts slide in from the left as they come, out to the left as they go, right as a hold starts; a fraction of the
        // panel's width, for a position between pixels)
        let slide = -SLIDE * (1.0 - shown) + HOLD_SLIDE * holding;
        let along = (slide / each.width.max(1.0)) as f32;
        for (label, text, top, size) in [(slot.object, &object, 14.0, 25.0), (slot.action, &action, if object.is_empty() { 0.0 } else { 33.0 }, if object.is_empty() { HEIGHT } else { 25.0 })] {
            w.set(label, "Visible", Value::Bool(!text.is_empty()));
            w.set(label, "Text", Value::String(Str::from(text.as_str())));
            w.set(label, "Position", Value::UDim2(dom::UDim2::new(dom::UDim::new(along, HEIGHT as i32), dom::UDim::new(0.0, top as i32))));
            w.set(label, "Size", udim2(0.0, 0.0, 0.0, size));
            w.set(label, "TextTransparency", opaque(0.0, texts));
        }
        // (the disc, the key and the ring)
        w.set(slot.disc, "BackgroundTransparency", opaque(DISC_TRANSPARENCY, key));
        w.set(slot.disc_scale, "Scale", Value::Number(1.0 + HOLD_GROWTH * holding));
        let (frame, label, image) = match key_look(engine, each.prompt, input) {
            KeyLook::Name(name) => (true, name, String::new()),
            KeyLook::Framed(image) => (true, String::new(), image),
            KeyLook::Alone(image) => (false, String::new(), image),
        };
        w.set(slot.key_frame, "Image", Value::String(Str::from(if frame { KEY_FRAME } else { "" })));
        w.set(slot.key_frame, "ImageTransparency", opaque(0.0, key));
        w.set(slot.key_text, "Text", Value::String(Str::from(label.as_str())));
        w.set(slot.key_text, "TextTransparency", opaque(0.0, key));
        w.set(slot.key_image, "Image", Value::String(Str::from(image.as_str())));
        w.set(slot.key_image, "ImageTransparency", opaque(0.0, key));
        // (the ring: the right half fills to 180 degrees, the left half past it)
        let filled = each.ring.filled(now);
        let share = filled.unwrap_or(0.0);
        for (half, (clip, image, gradient)) in slot.ring.iter().enumerate() {
            let turn = if half == 0 { 360.0 * share.min(0.5) } else { 180.0 + 360.0 * (share - 0.5).max(0.0) };
            w.set(*clip, "Visible", Value::Bool(filled.is_some()));
            w.set(*gradient, "Rotation", Value::Number(turn));
            w.set(*image, "ImageTransparency", opaque(0.0, key));
        }
        // (the button over the panel, while a click or a tap presses the prompt)
        w.set(slot.hit, "Visible", Value::Bool(each.last.clickable && !each.gone));
    }
}

/// Each drawn panel: 72 + the wider text's laid-out width + 24, 72 with no text. Whether a width changed
fn size_panels(engine: &Engine, prompts: &Prompts, tree: &Tree) -> bool {
    let w = Writer { engine };
    let mut drawn = prompts.drawn.borrow_mut();
    let mut changed = false;
    for each in drawn.iter_mut() {
        let Some(slot) = tree.slots.get(each.slot) else { continue };
        let widest = {
            let layout = engine.layout().borrow();
            let state = engine.state.borrow();
            let visible = engine.reflection.name_id("Visible");
            let shown = |id: InstanceId| !matches!(visible.and_then(|name| state.dom.raw_get(id, name)), Some(Value::Bool(false)));
            [slot.object, slot.action]
                .into_iter()
                .filter(|&id| shown(id))
                .filter_map(|id| layout.as_ref().and_then(|layout| layout.record(id)).map(|record| record.w / record.scale.max(1e-6)))
                .fold(None, |widest: Option<f64>, width| Some(widest.map_or(width, |widest| widest.max(width))))
        };
        let width = widest.map_or(HEIGHT, |widest| HEIGHT + widest + RIGHT);
        changed |= width != each.width;
        each.width = width;
        w.set(slot.holder, "Size", udim2(0.0, width, 0.0, HEIGHT));
    }
    changed
}

/// The pointer went down on a GuiButton (input/mod.rs, input/touch.rs): on a prompt's button, it holds that prompt
pub fn press(engine: &Engine, button: InstanceId, pointer: Pointer) {
    let prompts = &engine.gui().prompts;
    let prompt = {
        let Ok(tree) = prompts.tree.try_borrow() else { return };
        let Some(tree) = tree.as_ref() else { return };
        let Some(index) = tree.slots.iter().position(|slot| slot.hit == button) else { return };
        let Ok(drawn) = prompts.drawn.try_borrow() else { return };
        let Some(each) = drawn.iter().find(|each| each.slot == index && !each.gone) else { return };
        each.prompt
    };
    prompts.held.borrow_mut().push((pointer, prompt));
    interact::press_prompt(engine, prompt, true);
}

/// The pointer went up, wherever it is: the prompt it holds is let go
pub fn release(engine: &Engine, pointer: Pointer) {
    let let_go: Vec<InstanceId> = {
        let Ok(mut held) = engine.gui().prompts.held.try_borrow_mut() else { return };
        let let_go = held.iter().filter(|(by, _)| *by == pointer).map(|(_, prompt)| *prompt).collect();
        held.retain(|(by, _)| *by != pointer);
        let_go
    };
    for prompt in let_go {
        interact::press_prompt(engine, prompt, false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use r_engine::world::interact::PromptHold;

    fn shown(hold: Option<PromptHold>) -> ShownPrompt {
        ShownPrompt { prompt: InstanceId { index: 1, generation: 0 }, at: Default::default(), clickable: true, since: 0.0, hold }
    }

    fn hold(began: f64, duration: f64, triggered: bool) -> Option<PromptHold> {
        Some(PromptHold { began, duration, triggered, pointer: true })
    }

    const FRAME: f64 = 1.0 / 60.0;

    /// Studio 0.751.0.7511587, studio-automation sim-ui-1222/prompt-service/20261222T180057, both clients:
    /// empty Player.LocaleId, one service table, no root, AutoLocalize on and off. The remaining checks guard
    /// our existing root and player-locale behavior.
    #[test]
    fn prompt_labels_with_a_service_table() {
        let setup = r#"
	local Service = game:GetService("LocalizationService")
	local Labels = Instance.new("LocalizationTable")
	Labels.SourceLocaleId = "es-es"
	Labels:SetEntries({
		{ Source = "Open", Values = { [Service.RobloxLocaleId] = "OPEN-T" } },
		{ Source = "Chest", Values = { [Service.RobloxLocaleId] = "CHEST-T" } },
	})
	Labels.Parent = Service
	local Root = Instance.new("LocalizationTable")
	Root:SetEntries({ { Source = "Open", Values = { ["fr-fr"] = "Root", ["de-de"] = "Player" } } })
	local Prompt = Instance.new("ProximityPrompt")
	Prompt.ObjectText, Prompt.ActionText = "Chest", "Open"
	return Prompt, function(Auto, Explicit)
		Prompt.AutoLocalize = Auto
		Prompt.RootLocalizationTable = if Explicit then Root else nil
	end
"#;
        for player_locale in ["", "fr-fr", "de-de"] {
            let mut options = crate::engine::options();
            options.mode = "play".into();
            options.offline = true;
            options.profile.localization.locale_id = Some(player_locale.into());
            options.profile.localization.roblox_locale_id = Some("fr-fr".into());
            let engine = crate::engine::new_engine(options).unwrap();
            let lua = luau::Lua::new().unwrap();
            crate::engine::start_for_test(&lua, &engine).unwrap();
            assert_eq!(text_of(&engine, engine.world().local_player.unwrap(), "LocaleId"), player_locale);
            let shared = engine.lua.borrow().shared_globals().unwrap();
            let values = lua.load_in("=Test", setup, &shared).unwrap().call(&[]).unwrap();
            let prompt = values.first_value();
            let configure = values[1].as_function().unwrap();
            let id = r_engine::lua::instance_id(&prompt).unwrap();
            let mut drawn = Drawn::new(&ShownPrompt { prompt: id, ..shown(None) }, 0, 0.0);
            let prompts = &engine.gui().prompts;
            prompts.set_vm(&lua);
            let mut check = |auto: bool, explicit: bool, object: &str, action: &str| {
                configure.call_void(&[auto.into(), explicit.into()]).unwrap();
                assert_eq!(drawn.texts(&engine, prompts), (object.to_owned(), action.to_owned()), "{player_locale:?}, auto {auto}, root {explicit}");
            };
            if player_locale == "de-de" {
                check(true, false, "Chest", "Open");
                check(true, true, "Chest", "Player");
            } else {
                check(true, false, "CHEST-T", "OPEN-T");
                check(false, false, "Chest", "Open");
                check(true, true, "Chest", "Root");
                check(true, false, "CHEST-T", "OPEN-T");
            }
        }
    }

    /// Coming and going as a client draws them, frame by frame: the panel's opacity (Quad Out over 0.2 s) and the key's (Linear
    /// over 0.06 s) the frame after r-engine shows or hides the prompt
    #[test]
    fn a_prompt_comes_and_goes_as_a_client_draws_it() {
        let mut each = Drawn::new(&shown(None), 0, 0.0);
        each.follow(Some(&shown(None)), 0.0);
        let panel: Vec<f64> = (0..=12).map(|frame| (each.shown.value(f64::from(frame) * FRAME) * 100.0).round() / 100.0).collect();
        // (the client: 0.13 0.24 0.35 0.44 0.53 0.6 0.66 0.71 0.75 0.78 0.8 at a panel opacity of 0.8)
        assert_eq!(panel, [0.0, 0.16, 0.31, 0.44, 0.56, 0.66, 0.75, 0.83, 0.89, 0.94, 0.97, 0.99, 1.0]);
        let key: Vec<f64> = (0..=4).map(|frame| (each.key.value(f64::from(frame) * FRAME) * 100.0).round() / 100.0).collect();
        // (the client: 0.27 0.56 0.84 1)
        assert_eq!(key, [0.0, 0.28, 0.56, 0.83, 1.0]);
        each.follow(None, 1.0);
        assert!(!each.over(1.0) && each.over(1.0 + FADE));
        // (first drawn long after r-engine showed it, as a one-picture render draws it: shown in full)
        let mut late = Drawn::new(&shown(None), 0, 1.0);
        late.follow(Some(&shown(None)), 1.0);
        assert_eq!((late.shown.value(1.0), late.key.value(1.0)), (1.0, 1.0));
        late.follow(Some(&shown(hold(1.5, 0.0, true))), 3.0);
        assert_eq!(late.shown.value(3.0), 0.0, "hidden since its press");
        assert_eq!((each.shown.value(1.0 + FRAME) * 100.0).round() / 100.0, 0.84);
    }

    /// A HoldDuration 0 press hides it until it is let go; a hold fades the panel, grows the disc and fills the ring over the
    /// hold, triggers (hidden, the ring full) and comes back at the release with no ring; let go early, the ring empties
    #[test]
    fn presses_and_holds_move_it_as_a_client_does() {
        let mut each = Drawn::new(&shown(None), 0, 0.0);
        each.follow(Some(&shown(None)), 0.0);
        each.follow(Some(&shown(hold(1.0, 0.0, true))), 1.0);
        assert_eq!(each.shown.to, 0.0, "a press that triggers hides it");
        each.follow(Some(&shown(None)), 2.0);
        assert_eq!((each.shown.to, each.shown.value(2.0)), (1.0, 0.0), "let go, it comes from nothing");
        each.follow(Some(&shown(hold(3.0, 2.0, false))), 3.0);
        assert_eq!((each.holding.to, each.ring.filled(4.0)), (1.0, Some(0.5)));
        each.follow(Some(&shown(hold(3.0, 2.0, true))), 5.0);
        assert_eq!((each.shown.to, each.ring), (0.0, Ring::Full));
        each.follow(Some(&shown(None)), 6.0);
        assert_eq!((each.shown.to, each.ring), (1.0, Ring::None));
        each.follow(Some(&shown(hold(7.0, 2.0, false))), 7.0);
        each.follow(Some(&shown(None)), 8.0);
        assert_eq!(each.ring.filled(8.0), Some(0.5), "let go at half: it empties from there");
        assert_eq!(each.ring.filled(8.0 + UNWIND), None);
        assert_eq!(each.holding.to, 0.0);
    }

    #[test]
    fn keys_show_their_names_or_their_pictures() {
        assert_eq!(keyboard_look("E"), KeyLook::Name("E".into()));
        assert_eq!(keyboard_look("KeypadFive"), KeyLook::Name("KeypadFive".into()));
        assert_eq!(keyboard_look("LeftControl"), KeyLook::Name("Ctrl".into()));
        assert_eq!(keyboard_look("Return"), KeyLook::Framed("rbxasset://textures/ui/Controls/return.png".into()));
        assert_eq!(keyboard_look("LeftShift"), KeyLook::Framed("rbxasset://textures/ui/Controls/shift.png".into()));
    }
}

#[cfg(test)]
mod run_tests {
    use serde_json::Value as Json;

    /// A play run (900 x 500, to `time` s, with `actions`) of a scene: a character 8.5 studs from a part the camera looks at, a
    /// prompt on the part set up by `setup` and a ClickDetector beside it, and a label counting what they fire
    fn played(name: &str, setup: &str, time: f64, actions: &str) -> Json {
        let source = format!(
            r##"return function(Target)
	local Player = game:GetService("Players").LocalPlayer
	local Camera = workspace.CurrentCamera
	Camera.CameraType = Enum.CameraType.Scriptable
	Camera.CFrame = CFrame.lookAt(Vector3.new(0, 0, 20), Vector3.zero)
	local Character = Instance.new("Model")
	local Root = Instance.new("Part")
	Root.Name, Root.Anchored, Root.CanQuery = "HumanoidRootPart", true, false
	Root.Position = Vector3.new(6, 0, 6)
	Root.Parent = Character
	Character.PrimaryPart = Root
	Character.Parent = workspace
	Player.Character = Character
	local Part = Instance.new("Part")
	Part.Anchored, Part.Size, Part.Position = true, Vector3.new(4, 4, 1), Vector3.zero
	Part.Parent = workspace
	local Prompt = Instance.new("ProximityPrompt")
	Prompt.MaxActivationDistance = 10
	Prompt.ActionText, Prompt.ObjectText = "Open", "Door"
	{setup}
	Prompt.Parent = Part
	local Detector = Instance.new("ClickDetector")
	Detector.Parent = Part
	local Label = Instance.new("TextLabel")
	Label.Name = "Counts"
	Label.Size = UDim2.fromOffset(300, 20)
	Label.BackgroundTransparency = 1
	Label.Parent = Target
	local Counts = {{ began = 0, triggered = 0, ended = 0, clicked = 0 }}
	local function Show()
		Label.Text = string.format("began %d triggered %d ended %d clicked %d", Counts.began, Counts.triggered, Counts.ended, Counts.clicked)
	end
	Prompt.PromptButtonHoldBegan:Connect(function() Counts.began += 1 Show() end)
	Prompt.Triggered:Connect(function() Counts.triggered += 1 Show() end)
	Prompt.TriggerEnded:Connect(function() Counts.ended += 1 Show() end)
	Detector.MouseClick:Connect(function() Counts.clicked += 1 Show() end)
	Show()
	return function() end
end
"##
        );
        let dir = crate::test_dirs::unique("r-interface-prompts");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{name}.luau"));
        std::fs::write(&file, source).unwrap();
        let repo = crate::engine::default_repo();
        let mut list: Vec<String> = vec![
            "--repo".into(), repo.to_string_lossy().into_owned(),
            "--roots".into(), repo.join("tools/tests/oracle-root").to_string_lossy().into_owned(),
            "--fixture".into(), file.to_string_lossy().into_owned(),
            "--viewport".into(), "900x500".into(), "--time".into(), format!("{time}"), "--no-snapshots".into(),
            "--mode".into(), "play".into(),
        ];
        if !actions.is_empty() {
            list.extend(["--actions".to_string(), actions.to_string()]);
        }
        // (the tests' own fonts, so the texts measure the same on a machine with no Studio install, as public CI is)
        let fonts = crate::engine::cli::own_fonts(&dir.join(name), &repo);
        let scene = crate::engine::cli::run_once_with_fonts(&crate::engine::cli::parse(&list).unwrap(), &fonts).unwrap().scene;
        let _ = std::fs::remove_dir_all(&dir);
        scene
    }

    fn node<'a>(scene: &'a Json, path: &str) -> Option<&'a Json> {
        scene["nodes"].as_array().unwrap().iter().find(|node| node["path"] == path)
    }

    fn rect(scene: &Json, path: &str) -> Vec<f64> {
        node(scene, path).unwrap_or_else(|| panic!("no {path}"))["rect"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
    }

    fn counts(scene: &Json) -> String {
        scene["nodes"].as_array().unwrap().iter().find(|node| node["name"] == "Counts").unwrap()["props"]["text"].as_str().unwrap().to_string()
    }

    /// A click at the middle of the screen, where the part and its prompt are: down at 0.5 s, up at `up`
    fn click(up: f64) -> String {
        format!(r#"[{{"t":0.3,"type":"move","x":450,"y":250}},{{"t":0.5,"type":"down","button":1,"x":450,"y":250}},{{"t":{up},"type":"up","button":1,"x":450,"y":250}}]"#)
    }

    /// A shown prompt is drawn centred where its part is on the screen, 72 tall and wider than the key by its text, in the
    /// PlayerGui pass under the game's ScreenGuis; a Custom one is not drawn
    #[test]
    fn a_shown_prompt_is_drawn_where_its_part_is() {
        let scene = played("drawn", "", 1.0, "");
        let panel = rect(&scene, "ProximityPrompts.Prompt_0");
        assert_eq!(panel[3], 72.0, "{panel:?}");
        assert!(panel[2] > 96.0, "{panel:?}");
        assert!((panel[0] + panel[2] / 2.0 - 450.0).abs() < 0.01 && (panel[1] + 36.0 - 250.0).abs() < 0.01, "{panel:?}");
        assert_eq!(rect(&scene, "ProximityPrompts.Prompt_0.Key")[..2], [panel[0] + 12.0, panel[1] + 12.0]);
        assert_eq!(node(&scene, "ProximityPrompts.Prompt_0.ActionText").unwrap()["props"]["text"], "Open");
        assert_eq!(node(&scene, "ProximityPrompts.Prompt_0.KeyText").unwrap()["props"]["text"], "E");
        let layers = scene["layers"].as_array().unwrap();
        let prompts = layers.iter().find(|layer| layer["displayOrder"].as_f64() == Some(super::ORDER)).expect("the prompts' layer");
        assert!(prompts["playerGui"] == true && prompts["roblox"] == true);
        let offset = played("offset", "Prompt.UIOffset = Vector2.new(40, -30)", 1.0, "");
        // ("UIOffset" (40, -30) moved a client's prompt 40 px right and 30 px down)
        assert_eq!(rect(&offset, "ProximityPrompts.Prompt_0")[..2], [panel[0] + 40.0, panel[1] + 30.0]);
        let custom = played("custom", "Prompt.Style = Enum.ProximityPromptStyle.Custom", 1.0, "");
        assert!(node(&custom, "ProximityPrompts.Prompt_0").is_none_or(|node| node["visible"] == false));
    }

    #[test]
    fn a_localized_prompt_measures_the_text_it_shows() {
        let setup = r#"
	local Labels = Instance.new("LocalizationTable")
	local Locale = Player.LocaleId
	Labels.SourceLocaleId = if Locale == "fr-fr" then "de-de" else "fr-fr"
	Labels:SetEntries({
		{ Source = "Open", Values = { [Locale] = "Unlock the gatehouse door" } },
		{ Source = "Door", Values = { [Locale] = "Gate" } },
	})
	Labels.Parent = workspace
	Prompt.RootLocalizationTable = Labels
	Prompt.AutoLocalize = true
"#;
        let localized = played("localized", setup, 1.0, "");
        let original = played("original", &format!("{setup}\n\tPrompt.AutoLocalize = false"), 1.0, "");
        let text = |scene: &Json, name: &str| node(scene, &format!("ProximityPrompts.Prompt_0.{name}")).unwrap()["props"]["text"].clone();
        assert_eq!(text(&localized, "ActionText"), "Unlock the gatehouse door");
        assert_eq!(text(&localized, "ObjectText"), "Gate");
        assert_eq!(text(&original, "ActionText"), "Open");
        assert_eq!(text(&original, "ObjectText"), "Door");
        assert!(rect(&localized, "ProximityPrompts.Prompt_0")[2] > rect(&original, "ProximityPrompts.Prompt_0")[2]);
    }

    /// "Whether the prompt can be activated by clicking/tapping on the prompt UI": a click on it triggers it and reaches no
    /// ClickDetector under it; with ClickablePrompt false the click goes past it to the detector
    #[test]
    fn a_click_on_a_clickable_prompt_triggers_it() {
        assert_eq!(counts(&played("click", "", 1.0, &click(0.6))), "began 0 triggered 1 ended 1 clicked 0");
        assert_eq!(counts(&played("unclickable", "Prompt.ClickablePrompt = false", 1.0, &click(0.6))), "began 0 triggered 0 ended 0 clicked 1");
    }

    /// A HoldDuration prompt held by the mouse triggers after its duration and ends as the button comes up; let go early, it
    /// does not trigger
    #[test]
    fn the_mouse_holds_a_prompt() {
        assert_eq!(counts(&played("held", "Prompt.HoldDuration = 0.3", 1.2, &click(1.0))), "began 1 triggered 1 ended 1 clicked 0");
        assert_eq!(counts(&played("short", "Prompt.HoldDuration = 0.3", 1.2, &click(0.6))), "began 1 triggered 0 ended 0 clicked 0");
    }
}
