//! `r-interface play`'s window: the frame r-object and r-interface draw, shown at the display's rate, and the window's input given to the client
//! as a Roblox client takes it (keys, text, mouse buttons, the wheel and movement, a locked mouse's deltas, touches as
//! fingers, gamepads through gilrs).
//!
//! The window's own keys, which the game doesn't get: Ctrl+Shift+F1..F4 and Ctrl+F6, the stats overlay ([`overlay`]);
//! F7, a profile; F9, the Developer Console ([`console`]); F11, full screen. F8, a flag ([`flag`]: the moment saved as a bundle, then a
//! note typed for it), goes to the game too. The pointer over the console, or a press outside the game's frame (the MicroProfiler's panel), is
//! the window's, and so are the keys while the console's filter is typed in.
//!
//! The window draws straight to its swapchain ([`super::direct`]), and egui reads its input.

use std::{
    collections::HashMap,
    sync::mpsc,
    time::Instant,
};

use anyhow::Result;
use eframe::egui;
use serde_json::{Value, json};

use super::{Options, Play, console, flag, keys, overlay, profile, stdio};

/// What a window asks of its place, opened cold or woken from standby: that it downloads ahead (play/ahead.rs) when the
/// window draws only what it sees.
pub(super) fn for_window(options: &mut Options) {
    options.download_ahead = super::DrawAssets::Window.effective() == super::DrawAssets::Window;
}

/// Opens the window and plays `options`' place in it until the window closes.
pub fn run(mut options: Options) -> Result<()> {
    for_window(&mut options);
    options.fetches = super::fetch_log::window_plan();
    let mut play = Play::open_parallel(&options)?;
    play.draw_assets = super::DrawAssets::Window.effective();
    play.start_read_ahead();
    let gpu = play.gpu().clone();
    // (the place's server keeps a live server's 60 Hz however fast the window draws; R_INTERFACE_PLAY_FIXED_SERVER=0 steps it with
    // every frame, as a headless run, a proof and a replay of an older flag do)
    if std::env::var("R_INTERFACE_PLAY_FIXED_SERVER").as_deref() != Ok("0") {
        play.keep_server_rate();
    }
    let [width, height] = play.pixels();
    let mut viewport = egui::ViewportBuilder::default().with_title("r-interface play").with_inner_size([width as f32, height as f32]).with_min_inner_size([320.0, 180.0]).with_fullscreen(options.fullscreen);
    // (on a desktop of its own the window leaves the cursor and the gamepads, shared with the desktop on the monitors,
    // alone: play/desktop.rs)
    let own_desktop = super::desktop::OwnDesktop::of_this_thread();
    if let Some(desktop) = &own_desktop {
        eprintln!("r-interface play: on desktop {}, not the one on the monitors: the window opens inactive, reads no gamepads and never grabs or moves the cursor", desktop.name);
    }
    // R_INTERFACE_NO_ACTIVATE=1: the window opens without taking the keyboard focus (automated desktop runs, as the storybook's);
    // R_INTERFACE_PLAY_OFFSCREEN=1 also puts it off the screen and out of the taskbar (the window's own tests)
    if std::env::var("R_INTERFACE_NO_ACTIVATE").as_deref() == Ok("1") || own_desktop.is_some() {
        viewport = viewport.with_active(false);
    }
    if std::env::var("R_INTERFACE_PLAY_OFFSCREEN").as_deref() == Ok("1") {
        viewport = viewport.with_active(false).with_taskbar(false).with_position([-20000.0, 0.0]);
    }
    let session = options.session.then(stdio::reader);
    let out = options.out.clone();
    let flags = stdio::flags_dir(&options, &options.out);
    let fullscreen = options.fullscreen;
    let profiles = options.play_profile_dir.clone().unwrap_or_else(|| options.out.join("profiles"));
    let profile_pc = options.play_profile_pc_status.clone();
    let profile_at_launch = options.play_profile;
    let own = own_desktop.is_some();
    let app = move || {
        let gamepads = if own { Gamepads::None } else { Gamepads::threaded() };
        let mut app = PlayApp::new(play, session, out, gamepads);
        app.own_desktop = own;
        app.flags = flags;
        app.fullscreen = fullscreen;
        app.profiles = profiles;
        app.profile_pc = profile_pc;
        if profile_at_launch {
            app.start_profile("launch");
        }
        app
    };
    super::direct::run(gpu, viewport, options.vsync, own_desktop, app)
}

/// Wakes a parked zero-VRAM standby directly into the live window, overlapping Win32 window creation
/// with `Gpu::on_adapter_with_cache` and `Renderer::new_with_prewarm` + `GpuRenderer::new_with_cache`.
pub(super) fn run_from_standby(mut parked: super::ParkedPlay) -> Result<()> {
    for_window(&mut parked.options);
    let options = parked.options.clone();
    let [width, height] = parked.pixels();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("r-interface play")
        .with_inner_size([width as f32, height as f32])
        .with_min_inner_size([320.0, 180.0])
        .with_fullscreen(options.fullscreen);
    let own_desktop = super::desktop::OwnDesktop::of_this_thread();
    if let Some(desktop) = &own_desktop {
        eprintln!("r-interface play: on desktop {}, not the one on the monitors: the window opens inactive, reads no gamepads and never grabs or moves the cursor", desktop.name);
    }
    if std::env::var("R_INTERFACE_NO_ACTIVATE").as_deref() == Ok("1") || own_desktop.is_some() {
        viewport = viewport.with_active(false);
    }
    if std::env::var("R_INTERFACE_PLAY_OFFSCREEN").as_deref() == Ok("1") {
        viewport = viewport.with_active(false).with_taskbar(false).with_position([-20000.0, 0.0]);
    }
    let out = options.out.clone();
    let flags = stdio::flags_dir(&options, &options.out);
    let fullscreen = options.fullscreen;
    let profiles = options.play_profile_dir.clone().unwrap_or_else(|| options.out.join("profiles"));
    let profile_pc = options.play_profile_pc_status.clone();
    let profile_at_launch = options.play_profile;
    let own = own_desktop.is_some();
    let vsync = options.vsync;
    let pipelined = std::env::var("R_INTERFACE_PLAY_PIPELINE").as_deref() != Ok("0");
    let predraw = (!profile_at_launch && pipelined).then(|| super::DrawAssets::Window.effective());
    let (gpu_rx, tail) = parked.start_wake(predraw);
    super::direct::run_deferred_gpu(gpu_rx, viewport, vsync, own_desktop, move |gpu| {
        let mut play = tail.finish(gpu)?;
        play.draw_assets = super::DrawAssets::Window.effective();
        play.start_read_ahead();
        if std::env::var("R_INTERFACE_PLAY_FIXED_SERVER").as_deref() != Ok("0") {
            play.keep_server_rate();
        }
        let gamepads = if own { Gamepads::None } else { Gamepads::threaded() };
        let mut app = PlayApp::new(play, None, out, gamepads);
        app.own_desktop = own;
        app.flags = flags;
        app.fullscreen = fullscreen;
        app.profiles = profiles;
        app.profile_pc = profile_pc;
        if profile_at_launch {
            app.start_profile("launch");
        }
        Ok(app)
    })
}

/// A frame drawn ([`super::Drawn`]), the world's texture held.
pub(super) struct FrameTextures {
    pub world: wgpu::Texture,
    pub gui: wgpu::TextureView,
    /// Changes when r-interface's frame texture is replaced
    pub generation: u64,
}

/// The frame's rect in `available` (window points): the viewport's shape, as large as fits, centred.
pub(super) fn letterbox(available: egui::Rect, [width, height]: [f64; 2]) -> egui::Rect {
    let aspect = (width / height) as f32;
    let size = if available.width() / available.height() > aspect { egui::vec2(available.height() * aspect, available.height()) } else { egui::vec2(available.width(), available.width() / aspect) };
    egui::Rect::from_center_size(available.center(), size)
}

/// A window point as a GUI pixel of the client's viewport (`[width, height]`), its frame shown at `shown`.
fn gui_point(shown: egui::Rect, [width, height]: [f64; 2], pos: egui::Pos2) -> (f64, f64) {
    if shown.width() <= 0.0 || shown.height() <= 0.0 {
        return (f64::from(pos.x), f64::from(pos.y));
    }
    (f64::from((pos.x - shown.min.x) / shown.width()) * width, f64::from((pos.y - shown.min.y) / shown.height()) * height)
}

/// A GUI pixel of the client's viewport as a window point: [`gui_point`]'s inverse.
fn window_point(shown: egui::Rect, [width, height]: [f64; 2], (x, y): (f64, f64)) -> egui::Pos2 {
    if shown.width() <= 0.0 || shown.height() <= 0.0 {
        return egui::pos2(x as f32, y as f32);
    }
    egui::pos2(shown.min.x + (x / width) as f32 * shown.width(), shown.min.y + (y / height) as f32 * shown.height())
}

/// A locked mouse's motion (winit's raw device motion, which goes on while the system cursor is held still) as the client
/// takes it: a relative move, `scale` GUI pixels a unit. While UserInputService.MouseBehavior locks the mouse a client turns
/// only relative motion into InputChanged's Delta and GetMouseDelta, and an absolute move into none (engine/input's
/// `locked_motion`, measured on a 0.747 client), so a move to the held point moved by the motion turned no camera: a
/// right-drag, which Roblox's camera locks with LockCurrentPosition, never orbited it in the window.
pub(crate) fn locked_motion(delta: egui::Vec2, scale: f64) -> Value {
    json!({"type": "move", "dx": f64::from(delta.x) * scale, "dy": f64::from(delta.y) * scale})
}

/// The grab that holds a locked mouse's system cursor on the pixel it is on. Never Confined on Windows: there winit (0.30,
/// `refresh_os_cursor`) clips a confined cursor that is hidden, as a locked mouse's is, to the window's middle pixel, so a
/// right-drag's cursor sat at the middle and came back there instead of where the drag began. Locked clips it to the pixel
/// it is on. X11 has no Locked grab (winit: NotSupported), and keeps a confined cursor where it is, so Linux confines.
const HELD_GRAB: egui::CursorGrab = if cfg!(target_os = "linux") { egui::CursorGrab::Confined } else { egui::CursorGrab::Locked };

pub(super) struct PlayApp {
    pub(super) play: Play,
    last: Instant,
    /// Where the frame was shown last, in window points
    pub(super) shown: egui::Rect,
    /// The modifier keys held (LeftShift, LeftControl, LeftAlt), where the window gives no keys of its own (`window_keys`)
    modifiers: [bool; 3],
    /// The window's own key events since the last frame (direct.rs sets them each frame)
    pub(super) window_keys: Option<Vec<keys::WindowKey>>,
    /// The keys the game was given down: their releases are the game's wherever they come
    game_keys: Vec<&'static str>,
    /// The mouse while the client locks it: the point the client holds it at (the viewport's centre, or where it was), where
    /// its presses and the wheel go; its motion goes to the client as relative moves ([`locked_motion`])
    locked: Option<(f64, f64)>,
    mouse: (f64, f64),
    /// Touches by the window's id, as fingers 0-9, and where each was last
    fingers: HashMap<u64, (u32, (f64, f64))>,
    gamepads: Gamepads,
    /// Each gamepad's sticks' positions as last sent (left, right), by its number
    sticks: HashMap<usize, [(f32, f32); 2]>,
    /// UserInputService's mouse state read through a cache ([`MouseCache`])
    mouse_cache: MouseCache,
    session: Option<mpsc::Receiver<Value>>,
    out: std::path::PathBuf,
    stats: stdio::Stats,
    pub(super) error: Option<String>,
    /// The stats overlay (Ctrl+Shift+F1..F4, Ctrl+F6)
    overlay: overlay::Overlay,
    /// The Developer Console (F9)
    console: console::Console,
    /// The mouse buttons the game was given down (left, right, middle): their releases are the game's wherever they come
    game_buttons: [bool; 3],
    /// When this frame began (the last frame's record closes at the next's start)
    frame_started: Option<Instant>,
    /// What the window's redraws spent beside the frame's stages (direct.rs sets them), for the profile's split of `present`
    pub(super) redraw: RedrawTimes,
    /// MicroProfiler frame markers
    micro_frames: u64,
    /// Where F8's bundles go, and the bundle waiting for its note (its folder and the note so far)
    flags: std::path::PathBuf,
    noting: Option<(std::path::PathBuf, String)>,
    /// A line shown for a few seconds (a flag saved, or why it failed)
    notice: Option<(String, Instant)>,
    fullscreen: bool,
    /// The frame stepped last drawn while the engine steps the next ([`Play::step_drawing`]); `R_INTERFACE_PLAY_PIPELINE=0`:
    /// each frame stepped, then drawn
    pipelined: bool,
    /// The profile recording (F7, `--play-profile`), where profiles go and the PC status file copied into them
    profile: Option<profile::Recorder>,
    /// Ended profiles whose files are still being written
    saving: Vec<profile::Saving>,
    profiles: std::path::PathBuf,
    profile_pc: Option<std::path::PathBuf>,
    /// The window runs on a desktop of its own (play/desktop.rs): it never grabs or moves the cursor, which the desktop
    /// on the monitors shares
    own_desktop: bool,
}

impl PlayApp {
    fn new(play: Play, session: Option<mpsc::Receiver<Value>>, out: std::path::PathBuf, gamepads: Gamepads) -> Self {
        if session.is_some() {
            stdio::reply(&json!({"type": "ready", "viewport": play.viewport(), "scale": play.scale()}));
        }
        Self {
            play,
            last: Instant::now(),
            shown: egui::Rect::NOTHING,
            modifiers: [false; 3],
            window_keys: None,
            game_keys: Vec::new(),
            locked: None,
            mouse: (0.0, 0.0),
            fingers: HashMap::new(),
            gamepads,
            sticks: HashMap::new(),
            mouse_cache: MouseCache::default(),
            session,
            out,
            stats: stdio::Stats::default(),
            error: None,
            overlay: overlay::Overlay::default(),
            console: console::Console::default(),
            game_buttons: [false; 3],
            frame_started: None,
            redraw: RedrawTimes::default(),
            micro_frames: 0,
            flags: std::path::PathBuf::from("play/flags"),
            noting: None,
            notice: None,
            fullscreen: false,
            pipelined: std::env::var("R_INTERFACE_PLAY_PIPELINE").as_deref() != Ok("0"),
            profile: None,
            saving: Vec::new(),
            profiles: std::path::PathBuf::from("play/profiles"),
            profile_pc: None,
            own_desktop: false,
        }
    }

    /// A window point as a GUI pixel of the client's viewport.
    fn logical(&self, pos: egui::Pos2) -> (f64, f64) {
        gui_point(self.shown, self.play.viewport(), pos)
    }

    /// The window's input since the last frame, as the client's input events.
    fn input(&mut self, ctx: &egui::Context) {
        let (events, modifiers) = ctx.input(|input| (input.events.clone(), input.modifiers));
        let placed = self.window_keys.take();
        // (while a flag's note is typed, the keyboard, the mouse and the touches are the note's: what the game holds comes up)
        if self.noting.is_some() {
            let at = self.locked.unwrap_or(self.mouse);
            for event in let_go(&mut self.game_keys, &mut self.game_buttons, at, &mut self.fingers) {
                self.play.input(event);
            }
            return;
        }
        let mut flagged = false;
        let mut profiled = false;
        let mut fullscreen = false;
        let mut console = false;
        // (which events are the game's, in their order: the window's keys name them by their place in it)
        let game: Vec<bool> = events.iter().map(|event| {
            let egui::Event::Key { key, pressed, repeat, modifiers: held, .. } = event else { return true };
            let plain = !held.ctrl && !held.shift && !held.alt && !held.command;
            let window_key = match key {
                // (the game gets F8 as well: in Roblox it is a key like any other)
                egui::Key::F8 if plain => {
                    flagged |= *pressed && !*repeat;
                    false
                }
                egui::Key::F7 if plain => {
                    profiled |= *pressed && !*repeat;
                    true
                }
                egui::Key::F11 if plain => {
                    fullscreen |= *pressed && !*repeat;
                    true
                }
                egui::Key::F9 if plain => {
                    console |= *pressed && !*repeat;
                    true
                }
                _ => *pressed && !*repeat && self.overlay.key(*key, *held),
            };
            // (the overlay's keys' releases stay the window's too)
            let overlay_release = !*pressed && (held.ctrl || held.command) && matches!(key, egui::Key::F1 | egui::Key::F2 | egui::Key::F3 | egui::Key::F4 | egui::Key::F6);
            !(window_key || overlay_release)
        }).collect();
        if fullscreen {
            self.fullscreen = !self.fullscreen;
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        }
        if flagged {
            self.flag();
        }
        if profiled {
            if self.profile.is_some() {
                self.stop_profile("key");
            } else {
                self.start_profile("key");
            }
        }
        if console {
            self.console.toggle();
        }
        // (while the console's filter is typed in, the keys are its; the window's pointer over the console is the
        // console's, and a press outside the game's frame the window's)
        let typing = ctx.wants_keyboard_input();
        let pointer = ctx.input(|input| input.pointer.latest_pos());
        let touch = self.play.engine().profile().device.kind().touch();
        if placed.is_none() {
            for event in keys::modifier_inputs(&mut self.modifiers, modifiers) {
                self.play.input(event);
            }
        }
        let mut placed = placed.unwrap_or_default().into_iter().peekable();
        let pressed = ctx.input(|input| input.pointer.any_down());
        for (index, event) in events.into_iter().enumerate() {
            while let Some(key) = placed.next_if(|key| key.at <= index) {
                self.game_key(key, typing || (key.shown && !game[index]));
            }
            if !game[index] {
                continue;
            }
            match event {
                egui::Event::Text(_) | egui::Event::Paste(_) if typing => {}
                egui::Event::Text(text) => self.play.input(json!({"type": "text", "text": text})),
                egui::Event::Paste(text) => self.play.input(json!({"type": "paste", "text": text})),
                egui::Event::PointerMoved(pos) if self.locked.is_none() && !self.console.contains(pos) => {
                    let (x, y) = self.logical(pos);
                    self.mouse = (x, y);
                    // (a touch screen's mouse is finger 0, down only while a button is)
                    if !touch || pressed {
                        self.play.input(json!({"type": "move", "x": x, "y": y}));
                    }
                }
                egui::Event::MouseMoved(delta) => {
                    if self.locked.is_some() {
                        let scale = self.play.viewport()[0] / f64::from(self.shown.width().max(1.0));
                        self.play.input(locked_motion(delta, scale));
                    }
                }
                egui::Event::PointerButton { pos, button, pressed, .. } => {
                    let button = match button {
                        egui::PointerButton::Primary => 1,
                        egui::PointerButton::Secondary => 2,
                        egui::PointerButton::Middle => 3,
                        _ => continue,
                    };
                    if touch && button != 1 {
                        continue;
                    }
                    let game_down = self.game_buttons[button - 1];
                    if if pressed { self.locked.is_none() && self.windows(pos) } else { !game_down } {
                        continue;
                    }
                    self.game_buttons[button - 1] = pressed;
                    let (x, y) = self.locked.unwrap_or_else(|| self.logical(pos));
                    self.play.input(json!({"type": if pressed { "down" } else { "up" }, "button": button, "x": x, "y": y}));
                }
                egui::Event::MouseWheel { unit, delta, .. } => {
                    if self.locked.is_none() && pointer.is_some_and(|pos| self.windows(pos)) {
                        continue;
                    }
                    let notches = match unit {
                        egui::MouseWheelUnit::Line => f64::from(delta.y),
                        egui::MouseWheelUnit::Page => f64::from(delta.y) * 3.0,
                        egui::MouseWheelUnit::Point => f64::from(delta.y) / 50.0,
                    };
                    let (x, y) = self.locked.unwrap_or(self.mouse);
                    self.play.input(json!({"type": "wheel", "notches": notches, "x": x, "y": y}));
                }
                egui::Event::WindowFocused(focused) => self.play.input(json!({"type": "focus", "focused": focused})),
                egui::Event::PointerGone if self.locked.is_none() && !touch => self.play.input(json!({"type": "leave"})),
                egui::Event::Touch { id, phase, pos, .. } if touch => {
                    let (x, y) = self.logical(pos);
                    let finger = match self.fingers.get(&id.0) {
                        Some(&(finger, _)) => finger,
                        // (one that went down before a flag's note was typed: it came up for the game then)
                        None if phase != egui::TouchPhase::Start => continue,
                        None => (0..10).find(|finger| !self.fingers.values().any(|(taken, _)| taken == finger)).unwrap_or(9),
                    };
                    self.fingers.insert(id.0, (finger, (x, y)));
                    match phase {
                        egui::TouchPhase::Start => self.play.input(json!({"type": "down", "button": 1, "x": x, "y": y, "finger": finger})),
                        egui::TouchPhase::Move => self.play.input(json!({"type": "move", "x": x, "y": y, "finger": finger})),
                        egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                            self.play.input(json!({"type": "up", "button": 1, "x": x, "y": y, "finger": finger}));
                            self.fingers.remove(&id.0);
                        }
                    }
                }
                _ => {}
            }
        }
        for key in placed {
            self.game_key(key, typing);
        }
        // (what a TextBox's Ctrl+C or Ctrl+X took: the window's clipboard, unless it is shared with another desktop's)
        if let Some(copied) = crate::engine::input::get(self.play.engine()).and_then(|input| input.take_clipboard())
            && !self.own_desktop
        {
            ctx.copy_text(String::from_utf8_lossy(&copied).into_owned());
        }
        self.gamepad_input();
    }

    /// A key of the window's for the game, unless its press is the window's own (`kept`); a release is the game's when the press was.
    fn game_key(&mut self, key: keys::WindowKey, kept: bool) {
        let held = self.game_keys.iter().position(|&code| code == key.code);
        match (key.down, held) {
            (true, None) if !kept => self.game_keys.push(key.code),
            (false, Some(index)) => {
                self.game_keys.remove(index);
            }
            _ => return,
        }
        self.play.input(keys::placed_input(key.code, key.down));
    }

    /// Whether a point is the window's rather than the game's: over the console, or outside the game's frame (the
    /// MicroProfiler's panel, the bars beside a frame of another shape).
    fn windows(&self, pos: egui::Pos2) -> bool {
        self.console.contains(pos) || !self.shown.contains(pos)
    }

    /// The gamepads' buttons and sticks since the last frame.
    fn gamepad_input(&mut self) {
        let pads: Vec<Pad> = match &self.gamepads {
            Gamepads::None => return,
            Gamepads::Threaded(pads) => pads.try_iter().collect(),
        };
        if pads.is_empty() {
            return;
        }
        // (a stick's position as its gamepad has it after the frame's events: the last that moved it of the same gamepad)
        let mut latest: Vec<(usize, [(f32, f32); 2])> = Vec::new();
        for pad in &pads {
            if let Pad::Axes(id, axes) = pad {
                match latest.iter_mut().find(|(other, _)| other == id) {
                    Some(entry) => entry.1 = *axes,
                    None => latest.push((*id, *axes)),
                }
            }
        }
        for pad in pads {
            match pad {
                Pad::Connected { number, connected, micro } => self.play.input(json!({"type": "gamepad", "gamepad": number, "connected": connected, "micro": micro})),
                Pad::Button(number, code, down) => self.play.input(button_input(number, code, down)),
                Pad::Axes(number, _) => {
                    let axes = latest.iter().find(|(other, _)| *other == number).map_or([(0.0, 0.0); 2], |(_, axes)| *axes);
                    for input in stick_inputs(number, self.sticks.entry(number).or_default(), axes) {
                        self.play.input(input);
                    }
                }
            }
        }
    }

    /// F8: the moment saved as a bundle (flag.rs), then a box for its note.
    fn flag(&mut self) {
        let dir = flag::bundle_dir(&self.flags, self.play.frame());
        match self.play.flag(&dir, "") {
            Ok(_) => {
                eprintln!("r-interface play: flagged {}", dir.display());
                self.noting = Some((dir, String::new()));
            }
            Err(error) => {
                eprintln!("r-interface play: the flag failed: {error:#}");
                self.notice = Some((format!("the flag failed: {error:#}"), Instant::now()));
            }
        }
    }

    /// F7 or `--play-profile` (`why`: `key`, `launch`): a profile starts recording ([`profile::Recorder`]).
    pub(super) fn start_profile(&mut self, why: &str) {
        if !profile::enabled() {
            self.notice = Some(("Profiles are off (R_INTERFACE_PROFILE=0)".into(), Instant::now()));
            return;
        }
        match profile::Recorder::start(&mut self.play, &self.profiles, self.profile_pc.clone(), why) {
            Ok(recorder) => {
                self.notice = Some((format!("Profile recording: {} (F7 ends it)", recorder.dir().display()), Instant::now()));
                self.profile = Some(recorder);
            }
            Err(error) => {
                eprintln!("r-interface play: the profile failed to start: {error:#}");
                self.notice = Some((format!("the profile failed to start: {error:#}"), Instant::now()));
            }
        }
    }

    /// F7 again or the window closing (`ended`: `key`, `closed`): the profile recording ends. Its files are written
    /// beside the frames that follow ([`Self::saved_profiles`]).
    pub(super) fn stop_profile(&mut self, ended: &str) {
        let Some(recorder) = self.profile.take() else { return };
        let dir = recorder.dir().to_path_buf();
        match recorder.finish(&mut self.play, ended) {
            Ok(saving) => {
                self.notice = Some((format!("Saving the profile: {}", dir.display()), Instant::now()));
                self.saving.push(saving);
            }
            Err(error) => self.profile_failed(&error),
        }
    }

    /// The GPU device is lost: a profile recording ends, its files are written without an end screenshot, and the error
    /// the window closes with says why ([`super::direct`]).
    pub(super) fn device_lost(&mut self) -> anyhow::Error {
        let why = r_object::render::gpu_lost::lost_reason().unwrap_or_else(|| "no reason given".into());
        let recording = self.profile.as_ref().map(|recorder| recorder.dir().to_path_buf());
        self.stop_profile("device lost");
        for saving in std::mem::take(&mut self.saving) {
            match saving.wait() {
                Ok(dir) => eprintln!("r-interface play: the profile is saved in {} (its end screenshot left out: the GPU device was lost)", dir.display()),
                Err(error) => self.profile_failed(&error),
            }
        }
        let saved = recording.map(|dir| format!("; the profile recording is saved in {}", dir.display())).unwrap_or_default();
        anyhow::anyhow!("The GPU device was lost ({why}): the window closed{saved}. The log above lists the GPU work that was not done.")
    }

    /// Says which ended profiles are saved by now.
    fn saved_profiles(&mut self) {
        while let Some(at) = self.saving.iter().position(profile::Saving::is_done) {
            match self.saving.remove(at).wait() {
                Ok(dir) => self.notice = Some((format!("Profile saved: {}", dir.display()), Instant::now())),
                Err(error) => self.profile_failed(&error),
            }
        }
    }

    fn profile_failed(&mut self, error: &anyhow::Error) {
        eprintln!("r-interface play: the profile failed to save: {error:#}");
        self.notice = Some((format!("the profile failed to save: {error:#}"), Instant::now()));
    }

    /// The flag's note box (Enter saves the note, Esc leaves it empty), the last notice, the mark of a profile recording,
    /// and a development build's frame rate.
    fn note(&mut self, ctx: &egui::Context) {
        self.saved_profiles();
        // (a development build's frame rate has the corner; the recording's mark goes to its left)
        let right = if overlay::dev_build() { overlay::draw_fps(ctx, self.shown, self.play.history().frames()).left() } else { self.shown.right() };
        if let Some(recorder) = &self.profile {
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("r-interface-play-profile")));
            let seconds = recorder.elapsed().as_secs();
            let text = format!("REC {}:{:02}", seconds / 60, seconds % 60);
            let galley = painter.layout_no_wrap(text, egui::FontId::monospace(13.0), egui::Color32::WHITE);
            let at = egui::pos2(right - galley.size().x - 30.0, self.shown.top() + 8.0);
            let rect = egui::Rect::from_min_size(at, galley.size() + egui::vec2(26.0, 8.0));
            painter.rect_filled(rect, 4.0, egui::Color32::from_rgba_premultiplied(15, 15, 15, 200));
            painter.circle_filled(rect.left_center() + egui::vec2(9.0, 0.0), 4.5, egui::Color32::from_rgb(230, 40, 40));
            painter.galley(rect.min + egui::vec2(19.0, 4.0), galley, egui::Color32::WHITE);
        }
        if let Some((text, since)) = &self.notice {
            if since.elapsed().as_secs_f64() > 6.0 {
                self.notice = None;
            } else {
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("r-interface-play-notice")));
                let at = egui::pos2(self.shown.center().x, self.shown.bottom() - 24.0);
                let galley = painter.layout_no_wrap(text.clone(), egui::FontId::proportional(15.0), egui::Color32::WHITE);
                let rect = egui::Rect::from_center_size(at, galley.size() + egui::vec2(24.0, 14.0));
                painter.rect_filled(rect, 6.0, egui::Color32::from_rgba_premultiplied(15, 15, 15, 230));
                painter.galley(rect.min + egui::vec2(12.0, 7.0), galley, egui::Color32::WHITE);
            }
        }
        let Some((dir, text)) = self.noting.as_mut() else { return };
        let mut done = None;
        egui::Window::new("Flag")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(format!("Saved this moment in {}", dir.display()));
                ui.label("What did you see? Enter saves the note, Esc leaves it empty.");
                let edit = ui.add(egui::TextEdit::singleline(text).desired_width(520.0).hint_text("a note for whoever looks at it"));
                edit.request_focus();
                if ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    done = Some(true);
                } else if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                    done = Some(false);
                }
            });
        if let Some(save) = done {
            let (dir, text) = self.noting.take().expect("noting above");
            if save
                && !text.trim().is_empty()
                && let Err(error) = flag::set_note(&dir, text.trim())
            {
                eprintln!("r-interface play: the flag's note: {error:#}");
            }
            self.notice = Some((format!("Flag saved: {}", dir.display()), Instant::now()));
        }
    }

    /// The cursor as the client's UserInputService has it: MouseBehavior LockCenter and LockCurrentPosition lock and hide
    /// it (the moves then come as deltas), MouseIconEnabled false hides it. While the console or the MicroProfiler is
    /// open the mouse is the window's, never locked and the cursor shown, and so it is over a point of the window's.
    fn cursor(&mut self, ctx: &egui::Context) {
        let (behavior, icon) = self.mouse_cache.read(&self.play);
        // (a Modal button on screen frees a mouse locked to the centre: the input layer's `centre_freed`)
        let behavior = if behavior == MouseLock::Center && centre_freed(&self.play) { MouseLock::Free } else { behavior };
        let free = self.console.open || self.overlay.micro;
        let lock = !free && behavior != MouseLock::Free;
        let locking = lock && self.locked.is_none();
        if locking {
            let [width, height] = self.play.viewport();
            self.locked = Some(if behavior == MouseLock::Center { (width / 2.0, height / 2.0) } else { self.mouse });
        } else if !lock && self.locked.is_some() {
            self.locked = None;
            if !self.own_desktop {
                ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(egui::CursorGrab::None));
            }
        }
        // (on a desktop of its own the system cursor and its clip are the monitors' desktop's: left alone, the locked
        // point held as above all the same)
        if let Some(held) = self.locked.filter(|_| !self.own_desktop) {
            // (the system cursor kept still where the client holds the mouse, as a client keeps it: for LockCurrentPosition
            // where it was, not the view's middle, so a right-drag's cursor stays where the drag began. Put there each frame
            // for a platform whose grab doesn't hold it, and before the grab, which holds it on the pixel it is on: HELD_GRAB)
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorPosition(window_point(self.shown, self.play.viewport(), held)));
            if locking {
                ctx.send_viewport_cmd(egui::ViewportCommand::CursorGrab(HELD_GRAB));
            }
        }
        let window = ctx.input(|input| input.pointer.latest_pos()).is_some_and(|pos| self.windows(pos));
        let visible = free || window || (icon && self.locked.is_none());
        ctx.set_cursor_icon(if visible { egui::CursorIcon::Default } else { egui::CursorIcon::None });
    }

    /// The frame times of the run, once its window closed; a profile recording ends and is saved.
    pub(super) fn exit(&mut self) {
        self.stop_profile("closed");
        for saving in std::mem::take(&mut self.saving) {
            if let Err(error) = saving.wait() {
                self.profile_failed(&error);
            }
        }
        if let Some(mut summary) = self.stats.summary() {
            if let (Some(object), Some(left)) = (summary.as_object_mut(), self.play.left_out().summary()) {
                object.insert("notDrawn".into(), left);
            }
            eprintln!("r-interface play: frame times {summary}");
        }
    }
}

/// How the client's MouseBehavior holds the mouse.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MouseLock {
    Free,
    /// LockCenter
    Center,
    /// LockCurrentPosition
    Current,
}

impl MouseLock {
    fn of(behavior: &str) -> Self {
        match behavior {
            "LockCenter" => Self::Center,
            "LockCurrentPosition" => Self::Current,
            _ => Self::Free,
        }
    }
}

/// The client's UserInputService.MouseBehavior and MouseIconEnabled (true until a script turns it off: the input layer's
/// reading, not reflection's default), with UserInputService found once (a service, once made, stays: it is parent-locked),
/// the two properties' names resolved once, and MouseBehavior's item named again only when it changes.
#[derive(Default)]
struct MouseCache {
    service: Option<crate::engine::InstanceId>,
    /// MouseBehavior's and MouseIconEnabled's names (the input layer's `NameId::MAX` for a name reflection lacks)
    names: Option<(Option<crate::engine::NameId>, crate::engine::NameId)>,
    behavior: Option<(crate::engine::reflection::EnumItemId, MouseLock)>,
}

impl MouseCache {
    fn read(&mut self, play: &Play) -> (MouseLock, bool) {
        let engine = play.engine();
        let service = match self.service {
            Some(service) => service,
            None => {
                let Some(service) = crate::engine::services::find_service(engine, engine.world().game, "UserInputService") else { return (MouseLock::Free, true) };
                self.service = Some(service);
                service
            }
        };
        let (behavior_name, icon_name) = *self.names.get_or_insert_with(|| (engine.reflection.name_id("MouseBehavior"), engine.reflection.name_id("MouseIconEnabled").unwrap_or(crate::engine::NameId::MAX)));
        let input = crate::engine::input::get(engine);
        let state = engine.state.borrow();
        let item = behavior_name.and_then(|name| state.dom.raw_get(service, name)).and_then(|value| match value {
            crate::engine::value::Value::EnumItem(item) => Some(*item),
            _ => None,
        });
        let behavior = match (item, self.behavior) {
            (None, _) => MouseLock::Free,
            (Some(item), Some((kept, lock))) if kept == item => lock,
            (Some(item), _) => {
                let lock = MouseLock::of(&engine.reflection.enum_item_info(item).name);
                self.behavior = Some((item, lock));
                lock
            }
        };
        // (the input layer's MouseIconEnabled: input/mod.rs `mouse_icon_enabled`, its service the one found here)
        let icon = input.is_none() || !state.dom.get(service).is_some_and(|instance| matches!(instance.stored(icon_name), Some(crate::engine::value::Value::Bool(false))));
        (behavior, icon)
    }
}

/// The window's gamepads, read on a thread of their own and handed over ([`Gamepads::threaded`]).
pub(super) enum Gamepads {
    None,
    Threaded(mpsc::Receiver<Pad>),
}

/// A gamepad's event as the window gives it to the client, with the gamepad's number (from 1)
pub(super) enum Pad {
    /// It connected or disconnected; `micro`: it has no thumbstick (Enum.PreferredInput.MicroGamepad, "a gamepad without a
    /// thumbstick")
    Connected { number: usize, connected: bool, micro: bool },
    /// A button's KeyCode, and whether it is down
    Button(usize, &'static str, bool),
    /// Its sticks (left, right), when an axis moved
    Axes(usize, [(f32, f32); 2]),
}

/// The client's input for gamepad `number`'s button of KeyCode `code`
pub(crate) fn button_input(number: usize, code: &str, down: bool) -> Value {
    json!({"type": "key", "key": code, "down": down, "gamepad": number})
}

/// The client's input for gamepad `number`'s sticks now at `axes` (left, right), `held` before and `axes` after: one event for each that
/// moved
pub(crate) fn stick_inputs(number: usize, held: &mut [(f32, f32); 2], axes: [(f32, f32); 2]) -> Vec<Value> {
    let moved: Vec<usize> = (0..2).filter(|&stick| axes[stick] != held[stick]).collect();
    *held = axes;
    moved.into_iter().map(|stick| json!({"type": "stick", "x": axes[stick].0, "y": axes[stick].1, "stick": stick + 1, "gamepad": number})).collect()
}

/// Whether a gamepad has no thumbstick
fn micro(gamepad: gilrs::Gamepad<'_>) -> bool {
    gamepad.axis_code(gilrs::Axis::LeftStickX).is_none() && gamepad.axis_code(gilrs::Axis::RightStickX).is_none()
}

impl Gamepads {
    /// gilrs on a thread of its own (`r-interface-gamepad`), waiting for its events: the window takes them each frame without
    /// polling gilrs.
    fn threaded() -> Self {
        let (send, pads) = mpsc::channel();
        let spawned = std::thread::Builder::new().name("r-interface-gamepad".into()).spawn(move || {
            let mut gilrs = match gilrs::Gilrs::new() {
                Ok(gilrs) => gilrs,
                Err(error) => {
                    eprintln!("r-interface play: no gamepads ({error})");
                    return;
                }
            };
            // (those plugged in already: gilrs sends no event for them)
            for (id, gamepad) in gilrs.gamepads() {
                if send.send(Pad::Connected { number: usize::from(id) + 1, connected: true, micro: micro(gamepad) }).is_err() {
                    return;
                }
            }
            loop {
                let Some(event) = gilrs.next_event_blocking(None) else { continue };
                if let Some(pad) = pad_of(&gilrs, event)
                    && send.send(pad).is_err()
                {
                    return;
                }
            }
        });
        match spawned {
            Ok(_) => Self::Threaded(pads),
            Err(error) => {
                eprintln!("r-interface play: no gamepads ({error})");
                Self::None
            }
        }
    }
}

/// A gilrs event as the window gives it: a button with a key code, or an axis that moved (its gamepad's sticks now).
fn pad_of(gilrs: &gilrs::Gilrs, gilrs::Event { id, event, .. }: gilrs::Event) -> Option<Pad> {
    let number = usize::from(id) + 1;
    match event {
        gilrs::EventType::Connected | gilrs::EventType::Disconnected => {
            Some(Pad::Connected { number, connected: event == gilrs::EventType::Connected, micro: gilrs.connected_gamepad(id).is_some_and(micro) })
        }
        gilrs::EventType::ButtonPressed(button, _) | gilrs::EventType::ButtonReleased(button, _) => {
            let down = matches!(event, gilrs::EventType::ButtonPressed(..));
            keys::gamepad_code(&format!("{button:?}"), gilrs.connected_gamepad(id).is_some_and(micro)).map(|code| Pad::Button(number, code, down))
        }
        gilrs::EventType::AxisChanged(..) => {
            let gamepad = gilrs.gamepad(id);
            let axes = [(gilrs::Axis::LeftStickX, gilrs::Axis::LeftStickY), (gilrs::Axis::RightStickX, gilrs::Axis::RightStickY)];
            Some(Pad::Axes(number, axes.map(|(x_axis, y_axis)| (gamepad.value(x_axis), gamepad.value(y_axis)))))
        }
        _ => None,
    }
}

/// Whether a GuiButton with Modal on frees a mouse the client's MouseBehavior locks to the centre
fn centre_freed(play: &Play) -> bool {
    let engine = play.engine();
    crate::engine::input::get(engine).is_some_and(|input| input.centre_freed(engine, &engine.state.borrow()))
}

/// A window's redraw beside the app's frame (direct.rs), in ms: the last redraw's egui (its frame's end and the tessellation),
/// paint ([acquire, encode, submit, present]) and what followed the present, when it ended, and when this redraw began.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct RedrawTimes {
    pub began: Option<Instant>,
    pub ended: Option<Instant>,
    pub egui: f64,
    pub paint: [f64; 4],
    pub after: f64,
}

impl RedrawTimes {
    /// The window's parts of the frame that closes at `now` (this redraw's app frame starting): the last redraw's, egui's
    /// start of this one, and the event loop's time between them. None before a redraw has ended.
    fn parts(&self, now: Instant) -> Option<profile::WindowParts> {
        let (ended, began) = (self.ended?, self.began?);
        let ms = |from: Instant, to: Instant| to.saturating_duration_since(from).as_secs_f64() * 1000.0;
        Some(profile::WindowParts {
            egui: self.egui + ms(began, now),
            acquire: self.paint[0],
            encode: self.paint[1],
            submit: self.paint[2],
            present: self.paint[3],
            after: self.after,
            between: ms(ended, began),
            ..Default::default()
        })
    }
}

impl PlayApp {
    /// One frame of the window: the last frame's record closed, the window's input and a session's commands given in, the
    /// engine stepped while the last frame draws, the window's own panels and the cursor. `paint` shows the frame just
    /// drawn (none when its draw failed: the last one stays) in the room the panels leave, and sets [`PlayApp::shown`].
    pub(super) fn frame(&mut self, ctx: &egui::Context, again: bool, paint: impl FnOnce(&mut Self, &egui::Context, Option<FrameTextures>)) {
        // (the second pass of a frame egui lays out twice: the place was stepped in the first)
        if again {
            self.show(ctx, None, paint);
            return;
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last).as_secs_f64().min(0.25);
        self.last = now;
        // the last frame closes: from its start to this one's, the time its parts leave being the present's
        if let Some(started) = self.frame_started.replace(now) {
            let record = self.play.finish_frame(now.duration_since(started).as_secs_f64() * 1000.0, true);
            self.stats.push(record.times, record.interval);
            if let Some(recorder) = self.profile.as_mut() {
                let record = record.clone();
                let window = self.redraw.parts(now);
                recorder.frame(&mut self.play, &record, window);
            }
        }
        crate::microprofile::register_thread("Main");
        let micro_started = crate::microprofile::now();
        let frame_scope = crate::microprofile::scope("Frame");
        self.input(ctx);
        // (the window's size: the screen the client shows, in GUI pixels, the window's points over the GUI's scale as it opened)
        let shape = ctx.available_rect();
        let scale = self.play.scale().max(1e-6);
        self.play.resize([(f64::from(shape.width()) / scale).round(), (f64::from(shape.height()) / scale).round()]);
        // a session's commands between frames (its frames' input goes into this frame)
        if let Some(session) = &self.session {
            let commands: Vec<Value> = session.try_iter().collect();
            for command in commands {
                if command.get("cmd").and_then(Value::as_str) == Some("quit") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    continue;
                }
                if command.get("cmd").and_then(Value::as_str) == Some("console") {
                    let reply = self.console.command(&command).unwrap_or_else(|error| json!({"type": "error", "message": format!("{error:#}")}));
                    stdio::reply(&reply);
                    continue;
                }
                if command.get("cmd").and_then(Value::as_str) == Some("overlay") {
                    let reply = self.overlay.command(&command).unwrap_or_else(|error| json!({"type": "error", "message": format!("{error:#}")}));
                    stdio::reply(&reply);
                    continue;
                }
                let reply = stdio::window_command(&mut self.play, &command, &self.out, &mut self.stats);
                stdio::reply(&reply);
            }
        }
        // (an engine that was stopped still draws its last frame: Play::halted)
        let (stepped, drawn) = if self.play.halted().is_some() {
            // (no engine frame: none of its parts took time)
            let times = &mut self.play.times;
            (times.r_engine, times.input, times.step, times.gui, times.bridge) = (0.0, 0.0, 0.0, 0.0, 0.0);
            (Ok(Value::Null), self.play.draw())
        } else if self.pipelined && self.play.frame() > 0 {
            // (the first frame steps, then draws: the place's opening moment is never a drawn frame of its log)
            self.play.step_drawing(dt)
        } else {
            let stepped = self.play.step(dt, true);
            (stepped, self.play.draw())
        };
        let drawn = drawn.map(|drawn| FrameTextures { world: drawn.world.clone(), gui: drawn.gui, generation: drawn.gui_generation });
        let step_error = stepped.err().map(|error| format!("{error:#}"));
        if let Some(error) = &step_error
            && self.error.as_ref() != Some(error)
        {
            eprintln!("r-interface play: {error}");
        }
        let drawn = match drawn {
            Ok(textures) => {
                self.error = None;
                Some(textures)
            }
            Err(error) => {
                // (counted and said with its count by Play's left_out, unless R_INTERFACE_PLAY_LEFT_OUT=0)
                if self.error.is_none() && !self.play.left_out().on() {
                    eprintln!("r-interface play: {error:#}");
                }
                self.error = Some(format!("{error:#}"));
                None
            }
        };
        if let Some(error) = step_error {
            self.error = Some(error);
        }
        if let Some(reason) = self.play.halted() {
            self.error = Some(reason.to_string());
        }
        for line in self.play.output() {
            let kind = line["kind"].as_str().unwrap_or("print");
            if kind != "print" || std::env::var_os("R_INTERFACE_PLAY_PRINTS").is_some() {
                eprintln!("{kind}: {}", line["message"].as_str().unwrap_or(""));
            }
            self.console.push(&line);
            if let Some(recorder) = self.profile.as_mut() {
                recorder.output(self.play.segment, &line);
            }
        }
        self.show(ctx, drawn, paint);
        drop(frame_scope);
        crate::microprofile::frame(self.micro_frames, micro_started, crate::microprofile::now());
        self.micro_frames += 1;
    }

    /// What the window shows of a frame: the place (`paint`) and the window's own panels.
    fn show(&mut self, ctx: &egui::Context, drawn: Option<FrameTextures>, paint: impl FnOnce(&mut Self, &egui::Context, Option<FrameTextures>)) {
        self.overlay.show_micro(ctx);
        paint(self, ctx, drawn);
        // (closed, the overlay reads nothing: overlay.rs)
        if self.overlay.wants_counts() {
            let counts = overlay::Counts {
                gauges: self.play.gauges(),
                not_drawn: self.play.left_out().top_frame_reason().map(|(reason, count)| (self.play.left_out().frames(), count, reason.to_string())),
                halted: self.play.halted().map(str::to_string),
                physics: !self.play.options().engine.windows(2).any(|pair| pair[0] == "--physics" && pair[1] == "off"),
            };
            self.overlay.show(ctx, self.shown, self.play.history().frames(), &counts);
        }
        self.console.show(ctx, self.shown);
        self.note(ctx);
        self.cursor(ctx);
    }
}

/// The releases of all the game holds of the window's: its keys, its mouse buttons (the mouse at `at`) and its fingers, each where
/// it was last. Nothing is held after.
fn let_go(game_keys: &mut Vec<&'static str>, buttons: &mut [bool; 3], at: (f64, f64), fingers: &mut HashMap<u64, (u32, (f64, f64))>) -> Vec<Value> {
    let mut events: Vec<Value> = std::mem::take(game_keys).into_iter().map(|code| keys::placed_input(code, false)).collect();
    for (index, held) in std::mem::take(buttons).into_iter().enumerate() {
        if held {
            events.push(json!({"type": "up", "button": index + 1, "x": at.0, "y": at.1}));
        }
    }
    let mut lifted: Vec<(u32, (f64, f64))> = std::mem::take(fingers).into_values().collect();
    lifted.sort_by_key(|&(finger, _)| finger);
    events.extend(lifted.into_iter().map(|(finger, (x, y))| json!({"type": "up", "button": 1, "x": x, "y": y, "finger": finger})));
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F8 while the right button turned the camera left it held for the game: all it holds comes up as the note opens
    #[test]
    fn a_flags_note_lets_go_of_all_the_game_holds() {
        let (mut game_keys, mut buttons) = (vec!["W"], [false, true, false]);
        let mut fingers = HashMap::from([(7, (1, (30.0, 40.0))), (3, (0, (10.0, 20.0)))]);
        let events = let_go(&mut game_keys, &mut buttons, (5.0, 6.0), &mut fingers);
        assert_eq!(events[0], keys::placed_input("W", false));
        assert_eq!(
            events[1..],
            [
                json!({"type": "up", "button": 2, "x": 5.0, "y": 6.0}),
                json!({"type": "up", "button": 1, "x": 10.0, "y": 20.0, "finger": 0}),
                json!({"type": "up", "button": 1, "x": 30.0, "y": 40.0, "finger": 1}),
            ]
        );
        assert!(game_keys.is_empty() && buttons == [false; 3] && fingers.is_empty());
        assert!(let_go(&mut game_keys, &mut buttons, (5.0, 6.0), &mut fingers).is_empty());
    }

    /// A frame's window parts are the last redraw's after the app's frame, egui's start of the next redraw, and the event
    /// loop's time between the two redraws
    #[test]
    fn a_frames_window_parts_span_two_redraws() {
        let ended = Instant::now();
        let began = ended + std::time::Duration::from_millis(1700);
        let now = began + std::time::Duration::from_millis(2);
        assert!(RedrawTimes::default().parts(now).is_none(), "no redraw has ended");
        let redraw = RedrawTimes { began: Some(began), ended: Some(ended), egui: 0.5, paint: [0.1, 0.2, 0.3, 0.4], after: 0.05 };
        let parts = redraw.parts(now).unwrap();
        assert!((parts.between - 1700.0).abs() < 1e-6 && (parts.egui - 2.5).abs() < 1e-6, "{parts:?}");
        assert_eq!([parts.acquire, parts.encode, parts.submit, parts.present, parts.after], [0.1, 0.2, 0.3, 0.4, 0.05]);
    }

    /// The point a locked mouse is held at goes back to the window point it came from, letterboxed or not, so a
    /// right-drag's system cursor stays where the drag began.
    #[test]
    fn a_held_point_is_the_window_point_it_came_from() {
        let viewport = [1600.0, 900.0];
        let whole = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1600.0, 900.0));
        let letterboxed = egui::Rect::from_min_size(egui::pos2(160.0, 0.0), egui::vec2(1280.0, 720.0));
        for shown in [whole, letterboxed] {
            for pos in [egui::pos2(500.0, 300.0), shown.center(), shown.min] {
                let back = window_point(shown, viewport, gui_point(shown, viewport, pos));
                assert!((back - pos).length() < 1e-3, "{pos:?} in {shown:?} came back at {back:?}");
            }
        }
        assert_eq!(gui_point(egui::Rect::from_min_size(egui::pos2(160.0, 0.0), egui::vec2(800.0, 450.0)), viewport, egui::pos2(560.0, 225.0)), (800.0, 450.0));
    }
}
