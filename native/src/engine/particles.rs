//! ParticleEmitter2D: the particles of a GuiObject's 2D emitters, simulated a frame at a time and drawn by the export
//! (export.rs `particles_json`) and the renderer (render/particles2d.rs).
//!
//! What the docs give (create.roblox.com/docs/ui/2D-particle-emitters and the class reference): an emitter emits from its
//! parent GuiObject; Enabled stops new particles and leaves the live ones to expire; Emit(n = 16) makes a burst, also while
//! disabled; Clear() removes the live ones; Rate, Lifetime (seconds, random per particle), Speed (offset units a second),
//! Acceleration (velocity a second), Drag, Rotation and RotSpeed (degrees, clockwise), SpreadAngle (degrees around
//! EmissionAngle), EmissionMode Point or BoundingBox with EmissionOffset and EmissionSpread, Size (offset units, half the
//! drawn size), Transparency, Color and Squash over life, LockedToParent, TimeScale (0 to 1), Brightness and Blend
//! (0 normal, 1 additive). Where they are silent this module chooses, and notes/particles2d.md lists each choice as a case
//! to confirm in Studio:
//!
//! - EmissionAngle is in degrees, 0 pointing up the screen and growing clockwise, as Rotation does; a particle leaves at
//!   EmissionAngle plus a uniform turn within SpreadAngle either way, turned with the parent.
//! - Point emits from the parent's centre moved by EmissionOffset (offset units, in the parent's turned frame);
//!   BoundingBox from a uniform point of the parent's box grown by EmissionSpread (offset units, half on each side) and
//!   moved by EmissionOffset.
//! - Drag halves a particle's speed every 1 / Drag seconds, as the 3D ParticleEmitter's does; a frame adds the
//!   acceleration, takes the drag's share, then moves the particle.
//! - Squash s stretches the height by 1 + s and narrows the width by as much (1 / (1 - s) both ways for s < 0), as the 3D
//!   ParticleEmitter's does; a NumberSequence's envelope gives each particle its own offset within it.
//! - The flipbook follows the 3D ParticleEmitter's: Grid2x2, Grid4x4, Grid8x8 or Custom (FlipbookSizeX columns by
//!   FlipbookSizeY rows); OneShot spreads the frames over the life, Loop and PingPong run at FlipbookFramerate, Random
//!   picks a frame per step from the particle's index, FlipbookStartRandom starts at a random frame and
//!   FlipbookBlendFrames crossfades into the next.
//! - A step spawns its particles at age 0 after it moved the older ones; a Rate's fraction carries to the next frame
//!   and is dropped while the emitter is disabled. An emitter keeps at most [`MAX_PARTICLES`] live particles.
//! - New particles come only from an emitter whose parent is a GuiObject the layout placed; an Emit before that waits
//!   for the first frame that places it. Live particles keep moving whatever their parent does.
//! - Determinism: each emitter draws from its own generator seeded by the instance's serial, so the same story gives
//!   the same particles at the same frame in `render --time`, `sequence` and `play`.

use std::{cell::RefCell, rc::Rc};

use mlua::prelude::*;
use rbx_dom_weak::types as dom;
use rustc_hash::FxHashMap;

use crate::engine::{
    ClassId, Engine, GuiEngine, InstanceId, NameId, State,
    layout::{Layout, Record},
    lua::values,
    scheduler::{IdleHook, Phase},
    services::method,
    value::Value,
};

/// The most live particles one emitter keeps; spawns past it are dropped.
pub const MAX_PARTICLES: usize = 10_000;

/// What `Emit` makes without a count (the class reference's default).
const DEFAULT_BURST: f64 = 16.0;

/// A splitmix64 generator: the same seed gives the same draws on every machine.
#[derive(Clone, Copy, Debug, Default)]
struct Rng(u64);

impl Rng {
    fn seeded(serial: u32) -> Rng {
        Rng(0x2D45_6D69_7474_6572 ^ u64::from(serial).wrapping_mul(0x9E37_79B9_7F4A_7C15))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * self.unit()
    }
}

/// One live particle. A particle emitted while LockedToParent was on keeps its place and velocity in its parent's
/// unturned frame, from the parent's centre; another keeps them on the screen (GUI pixels).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    pub position: [f64; 2],
    pub velocity: [f64; 2],
    pub age: f64,
    pub life: f64,
    /// Degrees, clockwise, and degrees a second
    pub rotation: f64,
    pub spin: f64,
    /// Where the particle lies within the envelopes of Size, Transparency and Squash (0 to 1)
    pub shares: [f64; 3],
    pub framerate: f64,
    /// The flipbook frame it starts at (FlipbookStartRandom)
    pub start: f64,
    /// Its place among the emitter's spawns, from 0
    pub index: u64,
    pub locked: bool,
}

#[derive(Default)]
struct Emitter {
    particles: Vec<Particle>,
    pending: u64,
    carry: f64,
    spawned: u64,
    rng: Rng,
    seeded: bool,
    changed: bool,
}

impl Emitter {
    fn idle(&self) -> bool {
        self.particles.is_empty() && self.pending == 0 && !self.changed
    }
}

/// The property names the simulation reads.
struct Names {
    enabled: NameId,
    rate: NameId,
    lifetime: NameId,
    speed: NameId,
    emission_angle: NameId,
    spread_angle: NameId,
    emission_mode: NameId,
    emission_offset: NameId,
    emission_spread: NameId,
    acceleration: NameId,
    drag: NameId,
    rotation: NameId,
    rot_speed: NameId,
    locked_to_parent: NameId,
    time_scale: NameId,
    flipbook_framerate: NameId,
    flipbook_start_random: NameId,
    flipbook_layout: NameId,
    flipbook_size_x: NameId,
    flipbook_size_y: NameId,
}

impl Names {
    fn of(engine: &Engine) -> Option<Names> {
        let n = |name: &str| engine.reflection.name_id(name);
        Some(Names {
            enabled: n("Enabled")?,
            rate: n("Rate")?,
            lifetime: n("Lifetime")?,
            speed: n("Speed")?,
            emission_angle: n("EmissionAngle")?,
            spread_angle: n("SpreadAngle")?,
            emission_mode: n("EmissionMode")?,
            emission_offset: n("EmissionOffset")?,
            emission_spread: n("EmissionSpread")?,
            acceleration: n("Acceleration")?,
            drag: n("Drag")?,
            rotation: n("Rotation")?,
            rot_speed: n("RotSpeed")?,
            locked_to_parent: n("LockedToParent")?,
            time_scale: n("TimeScale")?,
            flipbook_framerate: n("FlipbookFramerate")?,
            flipbook_start_random: n("FlipbookStartRandom")?,
            flipbook_layout: n("FlipbookLayout")?,
            flipbook_size_x: n("FlipbookSizeX")?,
            flipbook_size_y: n("FlipbookSizeY")?,
        })
    }
}

type Listener = Box<dyn Fn(&State, InstanceId)>;

/// The GUI layer's particles (engine `Gui::particles`): every emitter's live particles and who hears of a change.
#[derive(Default)]
pub struct Particles {
    emitters: RefCell<FxHashMap<InstanceId, Emitter>>,
    listeners: RefCell<Vec<Listener>>,
    class: std::cell::Cell<Option<ClassId>>,
    gui_object: std::cell::Cell<Option<ClassId>>,
}

impl Particles {
    /// Someone that draws the emitters (the retained export) hears of every emitter whose particles changed, after the
    /// frame's step and after a Clear
    pub fn listen(&self, listener: Listener) {
        self.listeners.borrow_mut().push(listener);
    }

    pub fn teardown(&self) {
        drop(std::mem::take(&mut *self.listeners.borrow_mut()));
        drop(std::mem::take(&mut *self.emitters.borrow_mut()));
    }

    /// An emitter's live particles, oldest first
    pub fn of(&self, emitter: InstanceId) -> Vec<Particle> {
        self.emitters.borrow().get(&emitter).map(|e| e.particles.clone()).unwrap_or_default()
    }

    /// The ParticleEmitter2D class, when the reflection has it
    pub fn class(&self) -> Option<ClassId> {
        self.class.get()
    }
}

/// Whether the engine holds any ParticleEmitter2D (no export looks for them otherwise)
pub fn any(state: &State, class: Option<ClassId>) -> bool {
    class.is_some_and(|class| state.dom.tracked_count(class) > 0)
}

/// Installs the methods and the frame step (the GUI layer's install, after the layout's own frame pass).
pub fn install(engine: &Rc<Engine>) {
    let Some(class) = engine.reflection.class_id("ParticleEmitter2D") else { return };
    let Some(names) = Names::of(engine) else { return };
    let particles = &engine.gui().particles;
    particles.class.set(Some(class));
    particles.gui_object.set(engine.reflection.class_id("GuiObject"));
    // (the DOM keeps an index of the class from now on: the step and the export find emitters without a walk)
    engine.state.borrow_mut().dom.count_of_class(class);
    {
        let mut behaviors = engine.behaviors.borrow_mut();
        if let Some(name) = engine.reflection.name_id("Emit") {
            behaviors.add_method(class, name, method(|_, engine, id, args| {
                let count = match args.get(1) {
                    LuaValue::Nil => DEFAULT_BURST,
                    _ => args.number(1).unwrap_or(0.0),
                };
                let count = if count.is_finite() { count.trunc().clamp(0.0, MAX_PARTICLES as f64) as u64 } else { 0 };
                if count > 0 {
                    let mut emitters = engine.gui().particles.emitters.borrow_mut();
                    let emitter = emitters.entry(id).or_default();
                    emitter.pending = (emitter.pending + count).min(MAX_PARTICLES as u64);
                }
                Ok(values([]))
            }));
        }
        if let Some(name) = engine.reflection.name_id("Clear") {
            behaviors.add_method(class, name, method(|_, engine, id, _| {
                let mut emitters = engine.gui().particles.emitters.borrow_mut();
                if let Some(emitter) = emitters.get_mut(&id) {
                    emitter.changed |= !emitter.particles.is_empty();
                    emitter.particles.clear();
                    emitter.pending = 0;
                }
                Ok(values([]))
            }));
        }
    }
    let names = Rc::new(names);
    let idle_names = names.clone();
    let idle = IdleHook { idle: Rc::new(move |engine| idle(engine, &idle_names)), skipped: None };
    engine.state.borrow_mut().sched.add_idle_hook(
        Phase::Render,
        Rc::new(move |_, engine, dt| {
            step(engine, &names, dt);
            Ok(())
        }),
        idle,
    );
}

/// Whether the next frame's step would change nothing: no emitter holds particles or a burst, and none under a GuiObject
/// emits by Rate
fn idle(engine: &Engine, names: &Names) -> bool {
    let particles = &engine.gui().particles;
    let Some(class) = particles.class.get() else { return true };
    let Ok(state) = engine.state.try_borrow() else { return false };
    if state.dom.tracked_count(class) == 0 {
        return particles.emitters.borrow().is_empty();
    }
    if particles.emitters.borrow().values().any(|emitter| !emitter.idle()) {
        return false;
    }
    let Some(slots) = state.dom.tracked_slots(class) else { return true };
    let gui_object = particles.gui_object.get();
    let under_gui = |id: InstanceId| {
        state.dom.parent_of(id).zip(gui_object).is_some_and(|(parent, class)| engine.reflection.class(state.dom.at(parent).class).is_a(class))
    };
    !slots.iter().filter_map(|&slot| state.dom.id_at_slot(slot)).any(|id| emitting(&state, names, id) && under_gui(id))
}

fn emitting(state: &State, names: &Names, id: InstanceId) -> bool {
    state.dom.boolean(id, names.enabled).unwrap_or(true) && state.dom.number(id, names.rate).unwrap_or(0.0) > 0.0
}

fn range(state: &State, id: InstanceId, name: NameId, default: (f64, f64)) -> (f64, f64) {
    match state.dom.raw_get(id, name) {
        Some(Value::NumberRange(r)) => (f64::from(r.min), f64::from(r.max)),
        _ => default,
    }
}

fn vector(state: &State, id: InstanceId, name: NameId) -> [f64; 2] {
    state.dom.raw_get(id, name).and_then(Value::as_vector2).map_or([0.0, 0.0], |v| [f64::from(v.x), f64::from(v.y)])
}

fn enum_name<'a>(engine: &'a Engine, state: &State, id: InstanceId, name: NameId) -> Option<&'a str> {
    state.dom.raw_get(id, name).and_then(Value::as_enum).map(|item| &*engine.reflection.enum_item_info(item).name)
}

/// The columns and rows of an emitter's flipbook sheet
pub fn flipbook_grid(engine: &Engine, state: &State, id: InstanceId) -> (u32, u32) {
    let (Some(layout), Some(x), Some(y)) =
        (engine.reflection.name_id("FlipbookLayout"), engine.reflection.name_id("FlipbookSizeX"), engine.reflection.name_id("FlipbookSizeY"))
    else {
        return (1, 1);
    };
    grid(engine, state, id, layout, x, y)
}

fn grid(engine: &Engine, state: &State, id: InstanceId, layout: NameId, x: NameId, y: NameId) -> (u32, u32) {
    let side = |name: NameId| state.dom.number(id, name).unwrap_or(1.0).clamp(1.0, 64.0) as u32;
    match enum_name(engine, state, id, layout) {
        Some("Grid2x2") => (2, 2),
        Some("Grid4x4") => (4, 4),
        Some("Grid8x8") => (8, 8),
        Some("Custom") => (side(x), side(y)),
        _ => (1, 1),
    }
}

/// Where an emitter's parent is: its unturned box and the turn of its frame (the layout's record), when the parent is a
/// GuiObject the layout placed
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub transform: Option<[f64; 6]>,
    pub rotation: f64,
}

impl Frame {
    pub fn of(record: &Record) -> Frame {
        Frame { x: record.x, y: record.y, w: record.w, h: record.h, transform: record.transform, rotation: record.rotation }
    }

    fn centre(&self) -> [f64; 2] {
        [self.x + self.w / 2.0, self.y + self.h / 2.0]
    }

    /// A point of the unturned screen through the frame's turn
    pub fn place(&self, p: [f64; 2]) -> [f64; 2] {
        match self.transform {
            Some(m) => [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]],
            None => p,
        }
    }

    /// A direction through the frame's turn
    fn turn(&self, v: [f64; 2]) -> [f64; 2] {
        match self.transform {
            Some(m) => [m[0] * v[0] + m[2] * v[1], m[1] * v[0] + m[3] * v[1]],
            None => v,
        }
    }

    /// A locked particle's place (from the parent's centre, unturned) on the screen
    pub fn locked(&self, p: [f64; 2]) -> [f64; 2] {
        let c = self.centre();
        self.place([c[0] + p[0], c[1] + p[1]])
    }
}

/// The parent of `id` as the simulation reads it: a GuiObject with a layout record
pub fn parent_frame(engine: &Engine, state: &State, layout: &Layout, id: InstanceId) -> Option<Frame> {
    let parent = state.dom.get(id)?.parent?;
    let gui_object = engine.gui().particles.gui_object.get()?;
    if !engine.reflection.class(state.dom.at(parent).class).is_a(gui_object) {
        return None;
    }
    layout.record(parent).map(Frame::of)
}

/// The frame's step (Phase::Render, after the layout's pass): every emitter's particles age, move and expire, its Rate and
/// bursts spawn, and the listeners hear of each emitter that changed.
fn step(engine: &Rc<Engine>, names: &Names, dt: f64) {
    let particles = &engine.gui().particles;
    let Some(class) = particles.class.get() else { return };
    let state = engine.state.borrow();
    let ids: Vec<InstanceId> = match state.dom.tracked_slots(class) {
        Some(slots) => slots.iter().filter_map(|&slot| state.dom.id_at_slot(slot)).collect(),
        None => Vec::new(),
    };
    let mut changed = Vec::new();
    {
        let mut emitters = particles.emitters.borrow_mut();
        if !emitters.is_empty() {
            let live: rustc_hash::FxHashSet<InstanceId> = ids.iter().copied().collect();
            emitters.retain(|id, _| live.contains(id));
        }
        let layout_guard = engine.layout().try_borrow().ok();
        let layout = layout_guard.as_ref().and_then(|guard| guard.as_ref());
        for &id in &ids {
            let frame = layout.and_then(|layout| parent_frame(engine, &state, layout, id));
            let active = frame.is_some() || emitters.get(&id).is_some_and(|emitter| !emitter.particles.is_empty());
            if !active {
                continue;
            }
            let emitter = emitters.entry(id).or_default();
            if !emitter.seeded {
                emitter.rng = Rng::seeded(state.dom.at(id).serial);
                emitter.seeded = true;
            }
            step_emitter(engine, &state, names, id, emitter, frame, dt);
            if std::mem::take(&mut emitter.changed) {
                changed.push(id);
            }
        }
    }
    if changed.is_empty() {
        return;
    }
    let listeners = particles.listeners.borrow();
    for id in changed {
        for listener in listeners.iter() {
            listener(&state, id);
        }
    }
}

fn step_emitter(engine: &Engine, state: &State, names: &Names, id: InstanceId, emitter: &mut Emitter, frame: Option<Frame>, dt: f64) {
    let dt = dt * state.dom.number(id, names.time_scale).unwrap_or(1.0).clamp(0.0, 1.0);
    let acceleration = vector(state, id, names.acceleration);
    let drag = state.dom.number(id, names.drag).unwrap_or(0.0);
    if !emitter.particles.is_empty() {
        emitter.changed |= dt > 0.0;
        let before = emitter.particles.len();
        emitter.particles.retain_mut(|particle| advance(particle, acceleration, drag, dt));
        emitter.changed |= emitter.particles.len() != before;
    }
    let Some(frame) = frame else {
        emitter.carry = 0.0;
        return;
    };
    let mut count = std::mem::take(&mut emitter.pending);
    if emitting(state, names, id) {
        emitter.carry += state.dom.number(id, names.rate).unwrap_or(0.0) * dt;
        let whole = emitter.carry.floor();
        emitter.carry -= whole;
        count += whole.min(MAX_PARTICLES as f64) as u64;
    } else {
        emitter.carry = 0.0;
    }
    let room = MAX_PARTICLES.saturating_sub(emitter.particles.len()) as u64;
    let count = count.min(room);
    if count == 0 {
        return;
    }
    let shape = Shape::read(engine, state, names, id);
    for _ in 0..count {
        let particle = shape.spawn(&mut emitter.rng, &frame, emitter.spawned);
        emitter.spawned += 1;
        emitter.particles.push(particle);
    }
    emitter.changed = true;
}

/// One frame of a particle's life: false once it expired
fn advance(particle: &mut Particle, acceleration: [f64; 2], drag: f64, dt: f64) -> bool {
    particle.age += dt;
    if particle.age >= particle.life {
        return false;
    }
    let keep = if drag != 0.0 { (-drag * dt).exp2() } else { 1.0 };
    for axis in 0..2 {
        particle.velocity[axis] = (particle.velocity[axis] + acceleration[axis] * dt) * keep;
        particle.position[axis] += particle.velocity[axis] * dt;
    }
    particle.rotation += particle.spin * dt;
    true
}

/// What a spawn reads of its emitter
struct Shape {
    lifetime: (f64, f64),
    speed: (f64, f64),
    angle: f64,
    spread: f64,
    point: bool,
    offset: [f64; 2],
    grow: [f64; 2],
    rotation: (f64, f64),
    spin: (f64, f64),
    locked: bool,
    framerate: (f64, f64),
    start_random: bool,
    frames: u32,
}

impl Shape {
    fn read(engine: &Engine, state: &State, names: &Names, id: InstanceId) -> Shape {
        let (columns, rows) = grid(engine, state, id, names.flipbook_layout, names.flipbook_size_x, names.flipbook_size_y);
        Shape {
            lifetime: range(state, id, names.lifetime, (5.0, 10.0)),
            speed: range(state, id, names.speed, (64.0, 64.0)),
            angle: state.dom.number(id, names.emission_angle).unwrap_or(0.0),
            spread: state.dom.number(id, names.spread_angle).unwrap_or(0.0),
            point: enum_name(engine, state, id, names.emission_mode) == Some("Point"),
            offset: vector(state, id, names.emission_offset),
            grow: vector(state, id, names.emission_spread),
            rotation: range(state, id, names.rotation, (0.0, 0.0)),
            spin: range(state, id, names.rot_speed, (0.0, 0.0)),
            locked: state.dom.boolean(id, names.locked_to_parent).unwrap_or(false),
            framerate: range(state, id, names.flipbook_framerate, (1.0, 1.0)),
            start_random: state.dom.boolean(id, names.flipbook_start_random).unwrap_or(false),
            frames: columns * rows,
        }
    }

    /// A new particle, its draws in a fixed order: lifetime, speed, turn, place across, place down, rotation, spin, the
    /// three envelope shares, framerate, first frame
    fn spawn(&self, rng: &mut Rng, frame: &Frame, index: u64) -> Particle {
        let life = rng.range(self.lifetime.0, self.lifetime.1);
        let speed = rng.range(self.speed.0, self.speed.1);
        let angle = (self.angle + rng.range(-self.spread, self.spread)).to_radians();
        let (across, down) = (rng.unit() - 0.5, rng.unit() - 0.5);
        let local = if self.point {
            self.offset
        } else {
            [across * (frame.w + self.grow[0]) + self.offset[0], down * (frame.h + self.grow[1]) + self.offset[1]]
        };
        let direction = [angle.sin() * speed, -angle.cos() * speed];
        let rotation = rng.range(self.rotation.0, self.rotation.1);
        let spin = rng.range(self.spin.0, self.spin.1);
        let shares = [rng.unit(), rng.unit(), rng.unit()];
        let framerate = rng.range(self.framerate.0, self.framerate.1).max(0.0);
        let start = if self.start_random { (rng.unit() * f64::from(self.frames)).floor() } else { 0.0 };
        let (position, velocity, rotation) = if self.locked {
            (local, direction, rotation)
        } else {
            (frame.locked(local), frame.turn(direction), rotation + frame.rotation)
        };
        Particle { position, velocity, age: 0.0, life, rotation, spin, shares, framerate, start, index, locked: self.locked }
    }
}

/// A NumberSequence at `t` (0 to 1), each keypoint moved within its envelope by `share` (0 low, 1 high)
pub fn number_at(sequence: Option<&dom::NumberSequence>, t: f64, share: f64, default: f64) -> f64 {
    let Some(keys) = sequence.map(|s| &s.keypoints).filter(|k| !k.is_empty()) else { return default };
    let value = |k: &dom::NumberSequenceKeypoint| f64::from(k.value) + f64::from(k.envelope) * (share * 2.0 - 1.0);
    if t <= f64::from(keys[0].time) {
        return value(&keys[0]);
    }
    for pair in keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if t <= f64::from(b.time) {
            let span = f64::from(b.time - a.time);
            let f = if span > 0.0 { (t - f64::from(a.time)) / span } else { 1.0 };
            return value(a) + (value(b) - value(a)) * f;
        }
    }
    value(&keys[keys.len() - 1])
}

/// A ColorSequence at `t` (0 to 1)
pub fn color_at(sequence: Option<&dom::ColorSequence>, t: f64) -> [f64; 3] {
    let Some(keys) = sequence.map(|s| &s.keypoints).filter(|k| !k.is_empty()) else { return [1.0; 3] };
    let rgb = |k: &dom::ColorSequenceKeypoint| [f64::from(k.color.r), f64::from(k.color.g), f64::from(k.color.b)];
    if t <= f64::from(keys[0].time) {
        return rgb(&keys[0]);
    }
    for pair in keys.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if t <= f64::from(b.time) {
            let span = f64::from(b.time - a.time);
            let f = if span > 0.0 { (t - f64::from(a.time)) / span } else { 1.0 };
            let (a, b) = (rgb(a), rgb(b));
            return std::array::from_fn(|c| a[c] + (b[c] - a[c]) * f);
        }
    }
    rgb(&keys[keys.len() - 1])
}

/// How much Squash `s` stretches the height (and narrows the width by)
pub fn squash_stretch(squash: f64) -> f64 {
    if squash >= 0.0 { 1.0 + squash } else { 1.0 / (1.0 - squash) }
}

/// The flipbook frame a particle shows, the next one and the crossfade towards it
pub fn flipbook_frame(particle: &Particle, frames: u32, mode: &str, blend: bool) -> (u32, u32, f64) {
    if frames <= 1 {
        return (0, 0, 0.0);
    }
    let count = f64::from(frames);
    let (frame, next, fraction) = match mode {
        "OneShot" => {
            let life = (particle.age / particle.life.max(1e-6)).clamp(0.0, 1.0);
            let position = if blend {
                particle.start + (count - 1.0 - particle.start).max(0.0) * life
            } else {
                particle.start + (count - particle.start).max(0.0) * life
            };
            let frame = (position.floor() as u32).min(frames - 1);
            (frame, (frame + 1).min(frames - 1), position.fract())
        }
        "PingPong" => {
            let period = 2 * (frames - 1);
            let position = particle.start + particle.age * particle.framerate;
            let step = position.floor() as u64 % u64::from(period);
            let bounce = |step: u64| if step < u64::from(frames) { step as u32 } else { period - step as u32 };
            (bounce(step), bounce((step + 1) % u64::from(period)), position.fract())
        }
        "Random" => {
            let position = particle.age * particle.framerate;
            let step = (position.floor() + particle.start) as u64;
            let pick = |step: u64| (mix(particle.index.wrapping_mul(0x1_0000_0001).wrapping_add(step)) % u64::from(frames)) as u32;
            (pick(step), pick(step + 1), position.fract())
        }
        _ => {
            let position = particle.start + particle.age * particle.framerate;
            let frame = (position.floor() as u64 % u64::from(frames)) as u32;
            (frame, (frame + 1) % frames, position.fract())
        }
    };
    (frame, next, if blend { fraction } else { 0.0 })
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[cfg(test)]
#[path = "particles_tests.rs"]
mod tests;
