//! Profiles: the profile key (F7) in a play window starts recording one and stops it, `--play-profile` starts one at
//! launch, and closing the window ends it. A profile is a folder of its own in `--play-profile-dir` (`<out>/profiles`),
//! named by its UTC start (`20261208-141502`), with `latest.txt` there naming the newest. It is written as it goes, so a
//! run that crashes or is killed leaves one that replays up to its last written frame (docs/play.md "Profiles").
//!
//! | File | |
//! |---|---|
//! | `play-profile.json` | the start (frame, time, why), the run's command line, options, working folder, build, engine settings, how it ended (none: cut short) |
//! | `segments.jsonl` | each place of the run (a teleport opens the next): its opening frames, its wall clock and zone, its random seed |
//! | `inputs.jsonl` | every frame from the run's first, each place's from its first: what [`replay`] steps again |
//! | `frames.jsonl` | every frame of the span: its time and split ([`super::FrameTimes`], [`super::FrameDetail`]), the wall clock since the start, the profiler's own time in it |
//! | `checkpoints.jsonl` | the state each second of the engine's clock: counts, heaps, the camera, a hash of the GUI's scene |
//! | `shots.jsonl`, `shots/` | the frame as shown, every 60 s, after a few of the worst frames and at the end |
//! | `pc.jsonl` | what the PC was doing ([`pc`]) |
//! | `output.jsonl`, `unemulated.json` | the output lines and the engine members the run used that r-interface doesn't emulate |
//! | `recording/` | with `R_INTERFACE_PROFILE_RECORDING=1`, the last place's recording (`r-object video`), at the end (about 2 MB a second) |
//! | `README.txt` | the commands to read and replay it |
//!
//! `r-interface profile report <dir>` summarises one, `r-interface profile replay <dir>` plays it again headless from the run's first frame
//! and checks every checkpoint and screenshot, `r-interface profile compare <a> <b>` sets two runs' times side by side.
//!
//! Switches: `R_INTERFACE_PROFILE=0` (no profiles: the key and `--play-profile` do nothing), `R_INTERFACE_PROFILE_PC=0` (no PC samples),
//! `R_INTERFACE_PROFILE_SHOTS=0` (no screenshots), `R_INTERFACE_PROFILE_SHOT_SECONDS` (60), `R_INTERFACE_PROFILE_RECORDING=1` (the recording too),
//! `R_INTERFACE_PROFILE_GPU=0` (no GPU samples).

pub mod pc;
mod lines;
mod reference;
mod replay;
mod report;

pub(crate) use replay::apply_env;

use std::{
    collections::VecDeque,
    fs::File,
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use serde_json::{Map, Value, json};

pub use replay::cli as replay_cli;
pub use report::{compare_cli, is_play_profile, report_cli};

use super::{LoggedFrame, Play, flag};
use crate::scene::SceneStore;

/// The format's version (`play-profile.json` `version`)
const VERSION: u32 = 1;

/// The file that makes a folder a play profile
pub const MANIFEST: &str = "play-profile.json";

/// Whether profiles can be recorded at all (`R_INTERFACE_PROFILE=0`: no)
pub fn enabled() -> bool {
    switch("R_INTERFACE_PROFILE")
}

fn switch(name: &str) -> bool {
    std::env::var(name).as_deref() != Ok("0")
}

/// Seconds between a profile's screenshots (`R_INTERFACE_PROFILE_SHOT_SECONDS`, 60): each draws the frame again and reads it back,
/// 100-300 ms on a busy GPU, so they are few; a replay writes any frame's (`--frames`)
fn shot_seconds() -> f64 {
    std::env::var("R_INTERFACE_PROFILE_SHOT_SECONDS").ok().and_then(|text| text.trim().parse().ok()).filter(|seconds: &f64| *seconds > 0.0).unwrap_or(60.0)
}

/// A frame this much longer than the recent median (and at least [`HITCH_MS`]) is a hitch: the frame after it is
/// screenshot, at most once in [`HITCH_COOLDOWN`] and [`HITCH_SHOTS`] times a profile.
const HITCH_FACTOR: f64 = 4.0;
const HITCH_MS: f64 = 50.0;
const HITCH_COOLDOWN: Duration = Duration::from_secs(30);
const HITCH_SHOTS: u32 = 10;

/// How long a due screenshot waits for the GUI's images before it is dropped ([`deferred_shot`])
const SHOT_WAIT: Duration = Duration::from_secs(10);

/// What a frame does with a screenshot due for `waited` ([`Recorder::frame`])
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ShotStep {
    /// The GUI's images are in: taken now, with nothing to wait for
    Take,
    /// Not yet: asked again next frame
    Wait,
    /// Still loading after [`SHOT_WAIT`]: dropped, its line in shots.jsonl says so
    Drop,
}

/// Take the first complete view without waiting for any pending window assets.
fn window_shot(waited: Duration, try_capture: impl FnOnce() -> bool) -> ShotStep {
    if waited >= SHOT_WAIT {
        return ShotStep::Drop;
    }
    deferred_shot(try_capture(), waited)
}

/// A due screenshot is taken in the first frame whose GUI images are all in, never by holding a frame until they are.
/// The screenshot's draw waits for every image the GUI shows (`present_gui` with `settle`, up to 120 s), so a shot after
/// a hitch, as the login rewards closed and the lobby asked for its images, held that frame until they had downloaded:
/// 30.1 s in a window's recording (frame 3797), the process idle in the frame's present. A shot taken once they are in
/// shows what a replay's settled shot of that frame shows.
fn deferred_shot(settled: bool, waited: Duration) -> ShotStep {
    if settled {
        ShotStep::Take
    } else if waited >= SHOT_WAIT {
        ShotStep::Drop
    } else {
        ShotStep::Wait
    }
}

/// The wall clock, zone and random seed a place's engines started with: what a replay gives them again.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Clock {
    /// The Unix milliseconds the client's wall clock (os.time, tick, DateTime) starts from: the hour it opened
    pub client_epoch_ms: f64,
    /// The server's (none without one)
    pub server_epoch_ms: Option<f64>,
    /// The zone's standard offset from UTC (tick, DateTime's local time)
    pub zone_seconds: f64,
    /// math.random's seed (`R_ENGINE_RANDOM_SEED`)
    pub random_seed: f64,
}

/// A place of the run: the n-th (`seg`, 0 the one it started in), the frames its opening stepped (its fast boot), how
/// long it took to open, the clock it started with and the options it was opened with (a replay opens the first place
/// with its options, and checks each later one's against those its teleport gave).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Segment {
    pub seg: u32,
    pub place: Option<String>,
    pub boot_frames: usize,
    pub open_ms: f64,
    pub clock: Clock,
    pub options: Value,
    /// The clocks its opening read, the client's and the server's ([`super::clock_tape`]): a replay gives them back
    #[serde(skip_serializing_if = "super::clock_tape::is_empty")]
    pub open_clocks: super::clock_tape::Sides,
    /// The module files its opening prefetched: a replay prefetches the same ([`super::Options::prefetch`])
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefetch: Option<Vec<String>>,
}

/// A place the run left by a teleport: its input log and what it was ([`Play::follow`] keeps them, so a profile started
/// after a teleport still replays from the run's first frame).
#[derive(Clone, Debug, Default)]
pub struct Closed {
    pub segment: Segment,
    pub log: Vec<LoggedFrame>,
    pub unemulated: Vec<Value>,
}

/// One line of `inputs.jsonl`: a logged frame of the place `seg`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Input {
    pub seg: u32,
    #[serde(flatten)]
    pub frame: LoggedFrame,
}

impl Play {
    /// The clock this place's engines started with ([`Clock`]).
    pub fn clock(&self) -> Clock {
        let engine = &self.host.engine;
        let (client_epoch_ms, random_seed) = {
            let state = engine.state.borrow();
            (state.sched.epoch_millis, state.sched.random_seed)
        };
        Clock {
            client_epoch_ms,
            server_epoch_ms: engine.with_server(|_, server| server.state.borrow().sched.epoch_millis),
            zone_seconds: crate::engine::scheduler::standard_offset_seconds(),
            random_seed,
        }
    }

    /// This place as a profile's `segments.jsonl` names it.
    pub fn segment_info(&self) -> Segment {
        let place = self.options.engine.windows(2).rev().find(|pair| pair[0] == "--place").map(|pair| pair[1].clone());
        Segment { seg: self.segment, place, boot_frames: self.boot_frames, open_ms: self.open_ms, clock: self.clock(), options: flag::options_json(&self.options), open_clocks: self.open_clocks.clone(), prefetch: Some(self.prefetched.clone()) }
    }

    /// The places the run left by a teleport, the first first.
    pub fn earlier(&self) -> &[Closed] {
        &self.earlier
    }

    /// This place closing for a teleport ([`Play::follow`]): its log taken, the rest of it described.
    pub(super) fn close(&mut self) -> Closed {
        Closed { segment: self.segment_info(), unemulated: self.unemulated(), log: std::mem::take(&mut self.log) }
    }

    /// The engine members this place's client and server used that r-interface doesn't emulate (r-engine's `unemulated` list).
    pub fn unemulated(&self) -> Vec<Value> {
        let engine = &self.host.engine;
        let mut sides = vec![engine.state.borrow().output.unemulated()];
        if let Some(server) = engine.with_server(|_, server| server.state.borrow().output.unemulated()) {
            sides.push(server);
        }
        match crate::engine::output::unemulated(&sides) {
            Some(Value::Array(list)) => list,
            _ => Vec::new(),
        }
    }

    /// The state a checkpoint compares, after the frame last stepped: its place and number, the engine's time, the
    /// client's and the server's instances and Luau heaps, the output so far and the camera. The GUI's scene is hashed
    /// apart ([`scene_hash`]: on the writer's thread while recording).
    pub fn checkpoint(&self) -> Value {
        let gauges = self.gauges();
        let output = self.host.engine.state.borrow().output.entries.len();
        let camera = format!("{:?}", self.world.as_ref().map(|world| world.live.camera()));
        // (the Luau work each VM ran, at the collector's fixed prices: where it differs, the VMs ran other code, and their collectors
        // step elsewhere)
        // SAFETY: the counters are the VM's own, alive while its engine is
        let luau_work = |engine: &crate::engine::Engine| engine.state.borrow().sched.vm_counters.map(|counters| crate::engine::cost::collector_work(unsafe { &*counters }));
        let server_work = self.host.engine.with_server(move |_, server| luau_work(server)).flatten();
        json!({
            "seg": self.segment,
            "frame": self.frame(),
            "time": self.time(),
            "instances": gauges.client_instances,
            "heap": self.host.lua.used_memory() as u64,
            "serverInstances": gauges.server_instances,
            "serverHeap": gauges.server_heap,
            "luauWork": luau_work(&self.host.engine),
            "serverLuauWork": server_work,
            "output": output,
            "camera": format!("{:016x}", fnv(camera.as_bytes())),
        })
    }

    /// The GUI's scene as the frame last stepped left it.
    pub fn scene(&self) -> &SceneStore {
        &self.scene
    }
}

/// FNV-1a over bytes, 64-bit: a checkpoint's hashes (stable across builds and machines).
pub(super) fn fnv(bytes: &[u8]) -> u64 {
    let mut hash = Fnv::default();
    hash.write_all(bytes).expect("hashing never fails");
    hash.0
}

struct Fnv(u64);

impl Default for Fnv {
    fn default() -> Self {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
}

impl Write for Fnv {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        for byte in bytes {
            self.0 = (self.0 ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// A hash of the GUI's scene: its nodes in their order, its header, layers, fonts and images, as JSON.
pub fn scene_hash(scene: &SceneStore) -> String {
    let mut hash = Fnv::default();
    for node in scene.ordered_nodes() {
        let _ = serde_json::to_writer(&mut hash, node);
    }
    let _ = serde_json::to_writer(&mut hash, scene.header());
    let _ = serde_json::to_writer(&mut hash, scene.layers());
    let _ = serde_json::to_writer(&mut hash, scene.fonts());
    let _ = serde_json::to_writer(&mut hash, scene.images());
    format!("{:016x}", hash.0)
}

/// A checkpoint with its GUI hash: what a replay compares.
pub fn full_checkpoint(play: &Play) -> Value {
    let mut checkpoint = play.checkpoint();
    checkpoint["gui"] = json!(scene_hash(play.scene()));
    checkpoint
}

/// The first checkpoints whose GUI scene a profile keeps whole (`scenes/`): the opening's, where a replay that differs
/// usually differs first
const SCENES_KEPT: u64 = 2;

/// The GUI's scene as JSON, its nodes in their order (a profile's `scenes/`, a replay's scene where it first differs).
pub fn write_scene(file: &Path, scene: &SceneStore) {
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let nodes: Vec<&Value> = scene.ordered_nodes().collect();
    let value = json!({"header": scene.header(), "layers": scene.layers(), "fonts": scene.fonts(), "images": scene.images(), "nodes": nodes});
    if let Err(error) = std::fs::write(file, value.to_string()) {
        eprintln!("r-interface play: the profile's scene {}: {error}", file.display());
    }
}

/// The files a profile streams into.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stream {
    Segments,
    Inputs,
    Frames,
    Checkpoints,
    Shots,
    Pc,
    Output,
}

impl Stream {
    const ALL: [Stream; 7] = [Stream::Segments, Stream::Inputs, Stream::Frames, Stream::Checkpoints, Stream::Shots, Stream::Pc, Stream::Output];

    fn file(self) -> &'static str {
        match self {
            Stream::Segments => "segments.jsonl",
            Stream::Inputs => "inputs.jsonl",
            Stream::Frames => "frames.jsonl",
            Stream::Checkpoints => "checkpoints.jsonl",
            Stream::Shots => "shots.jsonl",
            Stream::Pc => "pc.jsonl",
            Stream::Output => "output.jsonl",
        }
    }
}

pub(super) type ReadShot = Box<dyn FnOnce() -> Result<(u32, u32, Vec<u8>)> + Send>;

enum Message {
    Line(Stream, String),
    /// A checkpoint whose GUI hash the writer adds; with a file, the GUI's scene written there too (the first
    /// [`SCENES_KEPT`] checkpoints', which a replay that differs there compares node by node)
    Checkpoint(Value, SceneStore, Option<PathBuf>),
    Shot(PathBuf, ReadShot, Value),
    Finish,
}

/// What the writer's thread did: the screenshots it wrote, and the first line it could not write, if any
#[derive(Debug, Default)]
struct Written {
    shots: u32,
    failed: Option<String>,
}

impl Written {
    /// `result`'s value; its error, said and kept when it is the first (the run goes on: a recorder must not stop the game)
    fn keep<T>(&mut self, stream: Stream, result: std::io::Result<T>) -> Option<T> {
        result
            .inspect_err(|error| {
                if self.failed.is_none() {
                    let failed = format!("{}: {error}", stream.file());
                    eprintln!("r-interface play: the profile could not write {failed}");
                    self.failed = Some(failed);
                }
            })
            .ok()
    }
}

/// The writer's thread: each line appended to its file, the files flushed twice a second (what a killed run leaves).
fn write_loop(dir: PathBuf, messages: Receiver<Message>) -> Written {
    let mut written = Written::default();
    let mut files: Vec<Option<BufWriter<File>>> = Stream::ALL
        .iter()
        .map(|&stream| written.keep(stream, std::fs::OpenOptions::new().create(true).append(true).open(dir.join(stream.file()))).map(|file| BufWriter::with_capacity(1 << 16, file)))
        .collect();
    let index = |stream: Stream| Stream::ALL.iter().position(|each| *each == stream).expect("every stream is listed");
    let mut flushed = Instant::now();
    loop {
        let message = messages.recv_timeout(Duration::from_millis(250));
        let line = |written: &mut Written, files: &mut Vec<Option<BufWriter<File>>>, stream: Stream, text: &str| {
            if let Some(file) = &mut files[index(stream)] {
                written.keep(stream, writeln!(file, "{text}"));
            }
        };
        match message {
            Ok(Message::Line(stream, text)) => line(&mut written, &mut files, stream, &text),
            Ok(Message::Checkpoint(mut checkpoint, scene, file)) => {
                checkpoint["gui"] = json!(scene_hash(&scene));
                if let Some(file) = file {
                    write_scene(&file, &scene);
                }
                line(&mut written, &mut files, Stream::Checkpoints, &checkpoint.to_string());
            }
            Ok(Message::Shot(file, read, mut entry)) => {
                // (a readback on a lost GPU device can panic inside wgpu: the shot is left out and the profile still saved)
                let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).unwrap_or_else(|_| Err(anyhow::anyhow!("its readback failed (the GPU device was lost)")));
                match read.and_then(|(width, height, rgba)| crate::story_render::write_png(&file, &rgba, width, height)) {
                    Ok(()) => written.shots += 1,
                    Err(error) => {
                        eprintln!("r-interface play: the profile's screenshot {}: {error:#}", file.display());
                        entry.as_object_mut().expect("shot entry").remove("file");
                        entry["dropped"] = json!(format!("{error:#}"));
                    }
                }
                line(&mut written, &mut files, Stream::Shots, &entry.to_string());
            }
            Ok(Message::Finish) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if flushed.elapsed() >= Duration::from_millis(500) {
            flush(&mut files, &mut written);
            flushed = Instant::now();
        }
    }
    flush(&mut files, &mut written);
    written
}

fn flush(files: &mut [Option<BufWriter<File>>], written: &mut Written) {
    for (&stream, file) in Stream::ALL.iter().zip(files) {
        if let Some(file) = file {
            written.keep(stream, file.flush());
        }
    }
}

/// A profile being recorded in a window ([`super::window`]).
pub struct Recorder {
    dir: PathBuf,
    send: Sender<Message>,
    writer: Option<JoinHandle<Written>>,
    started: Instant,
    manifest: Value,
    pc: Option<pc::Sampler>,
    /// The place being written and how much of its log is
    segment: u32,
    sent: usize,
    frames: u64,
    checkpoints: u64,
    last_checkpoint: Option<(u32, usize)>,
    next_checkpoint: f64,
    hitch_shots: u32,
    last_shot: Instant,
    /// A screenshot due but not taken yet, why and since when ([`deferred_shot`])
    due_shot: Option<(&'static str, Instant)>,
    last_hitch: Option<Instant>,
    shot_seconds: f64,
    recent: VecDeque<f64>,
    /// The profiler's own time at the last frame's start, charged to that frame's record
    profiler_ms: f64,
    /// The process's counters at the last window frame's record ([`WindowParts`]: the next frame's are the difference)
    counters: Option<crate::memtrace::ProcessCounters>,
}

/// Engine settings a replay needs as the run had them: every `R_INTERFACE_*`, `R_ENGINE_*` and `R_OBJECT_*` variable but the profile's own
/// and any that names a secret.
pub(crate) fn engine_env() -> Map<String, Value> {
    let mut env: Vec<(String, String)> = std::env::vars().filter(|(name, _)| engine_var(name)).collect();
    env.sort();
    env.into_iter().map(|(name, value)| (name, Value::String(value))).collect()
}

/// Whether a profile keeps an environment variable as an engine setting ([`engine_env`]), and a replay sets it.
fn engine_var(name: &str) -> bool {
    ["R_INTERFACE_", "R_ENGINE_", "R_OBJECT_"].iter().any(|prefix| name.starts_with(prefix))
        && !name.starts_with("R_INTERFACE_PROFILE")
        && !["KEY", "TOKEN", "SECRET", "PASSWORD", "COOKIE"].iter().any(|word| name.contains(word))
}

/// What identifies the place's files (the project, the snapshot, the boot pack): size and modification time of each
/// file named after those options, a folder's git commit, so a replay can tell it plays other files.
pub fn inputs_identity(engine: &[String]) -> Value {
    let mut files = Map::new();
    for pair in engine.windows(2) {
        if !["--rojo", "--project", "--snapshot", "--boot-pack", "--repo"].contains(&pair[0].as_str()) {
            continue;
        }
        let path = Path::new(&pair[1]);
        let identity = if path.is_dir() {
            std::fs::read_to_string(path.join(".git").join("HEAD")).ok().map(|head| json!({"git": head.trim()})).unwrap_or(json!({"dir": true}))
        } else if let Ok(meta) = std::fs::metadata(path) {
            let modified = meta.modified().ok().and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok()).map(|since| since.as_secs());
            json!({"bytes": meta.len(), "modified": modified})
        } else {
            json!({"missing": true})
        };
        files.insert(pair[1].clone(), identity);
    }
    Value::Object(files)
}

/// The run's `r-interface play` command line (what follows `play`).
fn play_args() -> Vec<String> {
    let args: Vec<String> = std::env::args().collect();
    match args.iter().position(|arg| arg == "play") {
        Some(at) => args[at + 1..].to_vec(),
        None => args.into_iter().skip(1).collect(),
    }
}

fn round2(value: f64) -> f64 {
    if value.is_finite() { (value * 100.0).round() / 100.0 } else { 0.0 }
}

/// A window frame's time beside its stages, which its `present` holds (that is the frame's interval less the stages), in ms:
/// egui's frame around the app's (its input taken, its end, the tessellation); the paint's acquire, encode, submit and the
/// present call; what followed the present in its redraw (the window's commands, pacing); and the event loop's time between
/// two redraws (window messages, waits). With them, the main thread's CPU time in the frame (all, and the kernel's part), the
/// process's page faults in it and its private bytes at its end (the record's `processBytes` is sampled at most twice a
/// second). A stall the stages don't hold names its part here, and whether the main thread ran or waited through it.
/// `R_INTERFACE_PROFILE_WINDOW_SPLIT=0`: left out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindowParts {
    pub egui: f64,
    pub acquire: f64,
    pub encode: f64,
    pub submit: f64,
    pub present: f64,
    pub after: f64,
    pub between: f64,
    pub cpu: f64,
    pub kernel: f64,
    pub faults: u32,
    pub private: u64,
}

/// A frame's record as `frames.jsonl` keeps it: ms rounded to 0.01, its largest step parts, `w` the wall clock since the
/// profile's start (s), `prof` the profiler's own ms in it, and a window frame's [`WindowParts`] as `window`.
pub fn frame_line(seg: u32, record: &flag::FrameRecord, wall: f64, profiler_ms: f64, window: Option<&WindowParts>) -> Value {
    let times = &record.times;
    let detail = &record.detail;
    let mut line = json!({
        "seg": seg,
        "frame": record.frame,
        "time": (record.time * 1e4).round() / 1e4,
        "w": (wall * 1e3).round() / 1e3,
        "ms": round2(record.interval),
        "r-engine": round2(times.r_engine),
        "input": round2(times.input),
        "step": round2(times.step),
        "gui": round2(times.gui),
        "bridge": round2(times.bridge),
        "r-object": round2(times.r_object),
        "live": round2(times.live),
        "draw": round2(times.draw),
        "r-interface": round2(times.r_interface),
        "guiDrawn": round2(times.gui_drawn),
        "present": round2(times.present),
        "prof": round2(profiler_ms),
        "parts": detail.step_parts.iter().take(5).map(|(name, ms)| json!([name, round2(*ms)])).collect::<Vec<_>>(),
        "jobs": detail.deferred_jobs,
        "instances": detail.instances,
        "heap": detail.luau_heap,
        "processBytes": detail.process_bytes,
        "serverWaits": detail.server_waits,
    });
    if let Some(parts) = window {
        line["window"] = json!({
            "egui": round2(parts.egui),
            "acquire": round2(parts.acquire),
            "encode": round2(parts.encode),
            "submit": round2(parts.submit),
            "present": round2(parts.present),
            "after": round2(parts.after),
            "between": round2(parts.between),
            "cpu": round2(parts.cpu),
            "kernel": round2(parts.kernel),
            "faults": parts.faults,
            "privateBytes": parts.private,
        });
    }
    line
}

const README: &str = "A profile of an `r-interface play` run: every frame of the span with its times, what the PC was doing, the
output, checkpoints of the state each second and screenshots, and the input log from the run's first frame, which
replays it exactly.

  r-interface profile report <this folder>                 a short summary: frame times by stage, the worst frames, errors
  r-interface profile replay <this folder>                 replay it headless from the run's first frame; checks every
                                                   checkpoint and screenshot, names the first frame that differs
  r-interface profile replay <this folder> --frames 1200,3400 --out <dir>    also writes those frames as PNGs
  r-interface profile replay <this folder> --time --out <dir>                times each replayed frame (an A/B's arm)
  r-interface profile replay <this folder> --assets window --time --out <dir>    streams assets when timing window draws
  r-interface profile replay <this folder> --exe <other r-interface.exe> --time --out <dir>   the same with another build
  r-interface profile compare <a> <b>                      two runs' frame times by stage (a profile or a replay's --out)

Files: play-profile.json (start, end, command line, build), segments.jsonl (each place), inputs.jsonl (the input log),
frames.jsonl (every frame's split), checkpoints.jsonl, shots.jsonl + shots/, pc.jsonl, output.jsonl, unemulated.json,
recording/ (the last place's, for r-object video). Check recording/summary.json before estimating UI costs. When
skipScreenGui is true, the recording omits PlayerGui ScreenGuis.
No end in play-profile.json: the run was cut short; it replays to its last written frame.
";

pub(super) fn recording_metadata(seg: u32, skip_screen_gui: bool, device: Option<&str>) -> Map<String, Value> {
    let mut extra = Map::new();
    extra.insert("seg".into(), json!(seg));
    extra.insert("skipScreenGui".into(), json!(skip_screen_gui));
    if let Some(kind) = device {
        extra.insert("clientProfile".into(), json!({"profile": {"device": {"kind": kind}}}));
    }
    if skip_screen_gui {
        extra.insert("warning".into(), json!("This recording omits PlayerGui ScreenGuis. UI cost estimates will be incomplete."));
    }
    extra
}

impl Recorder {
    /// Starts a profile of `play` in a new folder of `root` (`why`: `key` or `launch`): the input log from the run's first
    /// frame, each place's, and the output so far written at once; the rest as the frames go.
    pub fn start(play: &mut Play, root: &Path, pc_status: Option<PathBuf>, why: &str) -> Result<Recorder> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        std::fs::create_dir_all(root).with_context(|| format!("making {}", root.display()))?;
        let root = std::path::absolute(root)?;
        let stamp = flag::utc_stamp(now.as_secs());
        let mut dir = root.join(&stamp);
        let mut suffix = 2;
        while dir.exists() {
            dir = root.join(format!("{stamp}-{suffix}"));
            suffix += 1;
        }
        std::fs::create_dir_all(dir.join("shots")).with_context(|| format!("making {}", dir.display()))?;
        std::fs::write(dir.join("README.txt"), README)?;
        let options = play.options();
        let manifest = json!({
            "version": VERSION,
            "replayMode": "window",
            "assetMode": play.draw_assets.name(),
            "started": stamp,
            "startedUnix": now.as_secs_f64(),
            "why": why,
            "start": {"seg": play.segment, "frame": play.frame(), "time": play.time()},
            "args": play_args(),
            "options": flag::options_json(options),
            "cwd": std::env::current_dir().ok().map(|dir| dir.to_string_lossy().into_owned()),
            "build": flag::build_info(),
            "env": engine_env(),
            "files": inputs_identity(&options.engine),
            "window": {
                "pipelined": std::env::var("R_INTERFACE_PLAY_PIPELINE").as_deref() != Ok("0"),
                "viewport": play.viewport(),
                "pixels": play.pixels(),
                "scale": play.scale(),
            },
            "ended": null,
        });
        std::fs::write(dir.join(MANIFEST), serde_json::to_string_pretty(&manifest)?)?;
        let (send, messages) = channel();
        let writer_dir = dir.clone();
        let writer = std::thread::Builder::new().name("r-interface-profile-writer".into()).spawn(move || write_loop(writer_dir, messages))?;
        let started = Instant::now();
        let pc = if switch("R_INTERFACE_PROFILE_PC") {
            let sender = std::sync::Mutex::new(send.clone());
            pc::Sampler::start(
                move |sample| {
                    if let Ok(sender) = sender.lock() {
                        let _ = sender.send(Message::Line(Stream::Pc, sample.to_string()));
                    }
                },
                pc_status,
                started,
                Some(play.gpu().clone()),
            )
        } else {
            None
        };
        let mut recorder = Recorder {
            dir: dir.clone(),
            send,
            writer: Some(writer),
            started,
            manifest,
            pc,
            segment: 0,
            sent: 0,
            frames: 0,
            checkpoints: 0,
            last_checkpoint: None,
            next_checkpoint: 0.0,
            hitch_shots: 0,
            last_shot: Instant::now(),
            due_shot: None,
            last_hitch: None,
            shot_seconds: shot_seconds(),
            recent: VecDeque::new(),
            profiler_ms: 0.0,
            counters: None,
        };
        // the places the run left, then this one: their logs from their first frames
        for closed in play.earlier() {
            recorder.line(Stream::Segments, &closed.segment)?;
            for frame in &closed.log {
                recorder.line(Stream::Inputs, &Input { seg: closed.segment.seg, frame: frame.clone() })?;
            }
        }
        recorder.segment = play.segment;
        recorder.line(Stream::Segments, &play.segment_info())?;
        recorder.catch_up(play);
        {
            let state = play.host.engine.state.borrow();
            for entry in state.output.entries.iter().take(play.reported.unwrap_or_default()) {
                let mut line = entry.json();
                line["seg"] = json!(play.segment);
                let _ = recorder.send.send(Message::Line(Stream::Output, line.to_string()));
            }
        }
        recorder.checkpoint(play);
        let _ = std::fs::write(root.join("latest.txt"), format!("{}\n", dir.display()));
        eprintln!("r-interface play: recording a profile into {}", dir.display());
        Ok(recorder)
    }

    /// The profile's folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// How long it has recorded.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    fn line(&self, stream: Stream, value: &impl serde::Serialize) -> Result<()> {
        let text = serde_json::to_string(value)?;
        let _ = self.send.send(Message::Line(stream, text));
        Ok(())
    }

    /// The frames of the log not written yet: the rest of a place the run left since, then the place it is in.
    fn catch_up(&mut self, play: &Play) {
        while self.segment < play.segment {
            if let Some(closed) = play.earlier().get(self.segment as usize) {
                for frame in closed.log.iter().skip(self.sent) {
                    let _ = self.line(Stream::Inputs, &Input { seg: self.segment, frame: frame.clone() });
                }
            }
            self.segment += 1;
            self.sent = 0;
            let info = play.earlier().get(self.segment as usize).map(|closed| closed.segment.clone()).unwrap_or_else(|| play.segment_info());
            let _ = self.line(Stream::Segments, &info);
            self.next_checkpoint = 0.0;
        }
        for frame in play.log().iter().skip(self.sent) {
            let _ = self.line(Stream::Inputs, &Input { seg: self.segment, frame: frame.clone() });
        }
        self.sent = play.log().len();
    }

    /// A checkpoint of the frame last stepped, unless it has one.
    fn checkpoint(&mut self, play: &Play) {
        let key = (play.segment, play.frame());
        if self.last_checkpoint == Some(key) {
            return;
        }
        self.last_checkpoint = Some(key);
        self.checkpoints += 1;
        self.next_checkpoint = play.time().floor() + 1.0;
        let scene = (self.checkpoints <= SCENES_KEPT).then(|| self.dir.join("scenes").join(format!("s{}-f{}.json", play.segment, play.frame())));
        let _ = self.send.send(Message::Checkpoint(play.checkpoint(), play.scene().clone(), scene));
    }

    /// The frame as shown, into `shots/`, named in `shots.jsonl` with why it was taken and what it cost.
    /// Returns false only when the requested view still needs an asset.
    fn shot(&mut self, play: &mut Play, why: &str, window: bool) -> bool {
        if !switch("R_INTERFACE_PROFILE_SHOTS") {
            return true;
        }
        let started = Instant::now();
        let times = play.times;
        let taken = if window {
            play.try_profile_shot()
        } else if why != "end" && switch("R_INTERFACE_PROFILE_ASYNC_SHOTS") {
            play.begin_screenshot().map(Some)
        } else {
            play.screenshot().map(|pixels| Some(Box::new(move || Ok(pixels)) as ReadShot))
        };
        play.times = times;
        match taken {
            Ok(None) => return false,
            Ok(Some(read)) => {
                let name = format!("s{}-f{}.png", play.segment, play.frame());
                let line = json!({"seg": play.segment, "frame": play.frame(), "time": play.time(), "file": format!("shots/{name}"), "why": why, "ms": round2(started.elapsed().as_secs_f64() * 1000.0), "w": round2(self.started.elapsed().as_secs_f64())});
                let _ = self.send.send(Message::Shot(self.dir.join("shots").join(&name), read, line));
            }
            Err(error) => eprintln!("r-interface play: the profile's screenshot: {error:#}"),
        }
        true
    }

    /// The frame `record` just closed (the window's last, its state the play's now): its record, the log since, a
    /// checkpoint each second of the engine's clock, a screenshot every [`shot_seconds`] and after a hitch.
    pub fn frame(&mut self, play: &mut Play, record: &flag::FrameRecord, window: Option<WindowParts>) {
        let started = Instant::now();
        self.catch_up(play);
        let window = window.filter(|_| switch("R_INTERFACE_PROFILE_WINDOW_SPLIT")).and_then(|parts| {
            let now = crate::memtrace::process_counters();
            let last = std::mem::replace(&mut self.counters, now);
            let (now, last) = (now?, last?);
            Some(WindowParts {
                cpu: (now.thread_user_ms + now.thread_kernel_ms - last.thread_user_ms - last.thread_kernel_ms).max(0.0),
                kernel: (now.thread_kernel_ms - last.thread_kernel_ms).max(0.0),
                faults: now.faults.wrapping_sub(last.faults),
                private: now.private,
                ..parts
            })
        });
        let line = frame_line(self.segment, record, self.started.elapsed().as_secs_f64(), self.profiler_ms, window.as_ref());
        let _ = self.send.send(Message::Line(Stream::Frames, line.to_string()));
        self.frames += 1;
        let net = record.interval - self.profiler_ms;
        let median = {
            let mut recent: Vec<f64> = self.recent.iter().copied().collect();
            recent.sort_by(f64::total_cmp);
            recent.get(recent.len() / 2).copied().unwrap_or(net)
        };
        self.recent.push_back(net);
        if self.recent.len() > 120 {
            self.recent.pop_front();
        }
        if play.time() >= self.next_checkpoint {
            self.checkpoint(play);
        }
        let hitch = net >= HITCH_MS.max(HITCH_FACTOR * median) && self.hitch_shots < HITCH_SHOTS && self.last_hitch.is_none_or(|at| at.elapsed() >= HITCH_COOLDOWN);
        let due = if hitch {
            self.hitch_shots += 1;
            self.last_hitch = Some(Instant::now());
            Some("hitch")
        } else if self.last_shot.elapsed().as_secs_f64() >= self.shot_seconds && self.due_shot.is_none() {
            Some("every")
        } else {
            None
        };
        if let Some(why) = due {
            self.checkpoint(play);
            self.due_shot.get_or_insert((why, Instant::now()));
        }
        if let Some((why, since)) = self.due_shot {
            let window = streams_shots(play);
            let step = if window {
                window_shot(since.elapsed(), || self.shot(play, why, true))
            } else {
                deferred_shot(play.gui_images_settled() && self.shot(play, why, false), since.elapsed())
            };
            if self.settle_shot(step) == ShotStep::Drop {
                self.dropped(play, why);
            }
        }
        self.profiler_ms = started.elapsed().as_secs_f64() * 1000.0;
    }

    /// A due screenshot that is over with, taken, failed, switched off or dropped, makes the next one due [`shot_seconds`] on.
    fn settle_shot(&mut self, step: ShotStep) -> ShotStep {
        if step != ShotStep::Wait {
            self.due_shot = None;
            self.last_shot = Instant::now();
        }
        step
    }

    /// A screenshot left out because the view still needed an asset: its line in `shots.jsonl` says so.
    fn dropped(&self, play: &Play, why: &str) {
        self.dropped_because(play, why, "window assets were still loading");
    }

    /// A screenshot (`why`) left out, and the reason (`dropped`).
    fn dropped_because(&self, play: &Play, why: &str, dropped: &str) {
        let line = json!({"seg": play.segment, "frame": play.frame(), "time": play.time(), "why": why, "dropped": dropped, "w": round2(self.started.elapsed().as_secs_f64())});
        let _ = self.send.send(Message::Line(Stream::Shots, line.to_string()));
    }

    /// Output lines the window took from the place (`seg`).
    pub fn output(&mut self, seg: u32, line: &Value) {
        let mut line = line.clone();
        line["seg"] = json!(seg);
        let _ = self.send.send(Message::Line(Stream::Output, line.to_string()));
    }

    /// Ends the profile (`ended`: `key`, `closed`): the rest of the log, a last checkpoint and screenshot, the unemulated
    /// members and the recording are taken here; the files are written on a thread of their own ([`Saving`]).
    ///
    /// A window's last screenshot never waits for an asset: it is the complete view or, with one still loading, left
    /// out with a line that says so. It waited for every missing one, and a recording's F7 held the window 38.1 s.
    /// `R_INTERFACE_PROFILE_STOP_STREAM=0`: the screenshot waits and the caller writes the files, as before.
    pub fn finish(mut self, play: &mut Play, ended: &str) -> Result<Saving> {
        let stream = switch("R_INTERFACE_PROFILE_STOP_STREAM");
        self.catch_up(play);
        self.checkpoint(play);
        let window = stream && streams_shots(play);
        // (a lost device draws nothing: the profile ends without its end screenshot)
        if play.gpu().is_lost() {
            self.dropped_because(play, "end", "the GPU device was lost");
        } else if !self.shot(play, "end", window) {
            self.dropped(play, "end");
        }
        let mut unemulated: Vec<Value> = Vec::new();
        for closed in play.earlier().iter().skip(self.manifest["start"]["seg"].as_u64().unwrap_or(0) as usize) {
            unemulated.extend(closed.unemulated.iter().map(|entry| with_seg(entry, closed.segment.seg)));
        }
        unemulated.extend(play.unemulated().iter().map(|entry| with_seg(entry, play.segment)));
        if std::env::var("R_INTERFACE_PROFILE_RECORDING").as_deref() == Ok("1") {
            let extra = play.recording_metadata();
            match play.recorder.write(&play.host.engine, &self.dir.join("recording"), extra.clone()) {
                Ok(_) => {
                    if let Some(warning) = extra.get("warning").and_then(Value::as_str) {
                        eprintln!("r-interface play: {warning}");
                    }
                    self.manifest["recording"] = Value::Object(extra);
                }
                Err(error) => eprintln!("r-interface play: the profile's recording: {error}"),
            }
        }
        self.manifest["ended"] = json!(ended);
        self.manifest["end"] = json!({"seg": play.segment, "frame": play.frame(), "time": play.time(), "seconds": self.started.elapsed().as_secs_f64()});
        if stream { self.save_beside(unemulated) } else { Ok(Saving::done(self.save(unemulated))) }
    }

    /// [`Recorder::save`] on a thread of its own.
    fn save_beside(self, unemulated: Vec<Value>) -> Result<Saving> {
        let thread = std::thread::Builder::new().name("r-interface-profile-save".into()).spawn(move || self.save(unemulated))?;
        Ok(Saving(Some(SavingState::Writing(thread))))
    }

    /// Waits for the writer (the last screenshot's pixels and PNG) and the PC sampler, then writes what is left:
    /// `unemulated.json` and `play-profile.json`'s end. Returns the profile's folder.
    fn save(mut self, unemulated: Vec<Value>) -> Result<PathBuf> {
        std::fs::write(self.dir.join("unemulated.json"), serde_json::to_string_pretty(&unemulated)?)?;
        if let Some(pc) = self.pc.take() {
            pc.stop();
        }
        let _ = self.send.send(Message::Finish);
        let Written { shots, failed } = self.writer.take().and_then(|writer| writer.join().ok()).context("profile writer stopped")?;
        self.manifest["frames"] = json!(self.frames);
        self.manifest["checkpoints"] = json!(self.checkpoints);
        self.manifest["shots"] = json!(shots);
        self.manifest["bytes"] = json!(folder_bytes(&self.dir));
        if let Some(failed) = &failed {
            self.manifest["incomplete"] = json!(failed);
        }
        std::fs::write(self.dir.join(MANIFEST), serde_json::to_string_pretty(&self.manifest)?)?;
        if let Some(failed) = failed {
            anyhow::bail!("the profile in {} is not whole, a line could not be written ({failed}): a replay of it goes wrong from there", self.dir.display());
        }
        eprintln!("r-interface play: the profile is saved in {}", self.dir.display());
        Ok(self.dir.clone())
    }
}

enum SavingState {
    Writing(JoinHandle<Result<PathBuf>>),
    Done(Result<PathBuf>),
}

/// An ended profile whose files are being written. Dropping it waits for them, so a window that closes right after F7
/// leaves a whole profile.
pub struct Saving(Option<SavingState>);

impl Saving {
    fn done(result: Result<PathBuf>) -> Saving {
        Saving(Some(SavingState::Done(result)))
    }

    /// Whether [`Saving::wait`] returns at once.
    pub fn is_done(&self) -> bool {
        match &self.0 {
            Some(SavingState::Writing(thread)) => thread.is_finished(),
            _ => true,
        }
    }

    /// The profile's folder, once its files are written.
    pub fn wait(mut self) -> Result<PathBuf> {
        match self.0.take().expect("taken only here and by the drop") {
            SavingState::Writing(thread) => thread.join().map_err(|_| anyhow::anyhow!("the thread writing the profile panicked"))?,
            SavingState::Done(result) => result,
        }
    }
}

impl Drop for Saving {
    fn drop(&mut self) {
        if let Some(SavingState::Writing(thread)) = self.0.take() {
            let _ = thread.join();
        }
    }
}

/// Whether `play` draws a window, whose screenshots are taken only when nothing they show is still loading.
fn streams_shots(play: &Play) -> bool {
    play.draw_assets == super::DrawAssets::Window && switch("R_INTERFACE_PROFILE_STREAM_SHOTS")
}

fn with_seg(entry: &Value, seg: u32) -> Value {
    let mut entry = entry.clone();
    entry["seg"] = json!(seg);
    entry
}

/// The bytes of a folder's files, its subfolders' too.
pub fn folder_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => folder_bytes(&entry.path()),
            _ => entry.metadata().map(|meta| meta.len()).unwrap_or(0),
        })
        .sum()
}

impl Drop for Recorder {
    /// A profile dropped without [`Recorder::finish`] (the window's thread panicked) keeps what it wrote: its end stays
    /// unwritten, as a killed run's.
    fn drop(&mut self) {
        if let Some(pc) = self.pc.take() {
            pc.stop();
        }
        let _ = self.send.send(Message::Finish);
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

/// Reads a JSONL file: every whole line that parses (a killed run's last line may be cut).
pub fn read_lines<T: serde::de::DeserializeOwned>(file: &Path) -> Vec<T> {
    read_lines_counted(file).unwrap_or_default().0
}

fn read_lines_counted<T: serde::de::DeserializeOwned>(file: &Path) -> std::io::Result<(Vec<T>, usize)> {
    let text = std::fs::read_to_string(file)?;
    let mut rows = Vec::new();
    let mut malformed = 0;
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        match serde_json::from_str(line) {
            Ok(row) => rows.push(row),
            Err(_) => malformed += 1,
        }
    }
    Ok((rows, malformed))
}

#[cfg(test)]
mod tests {

    /// A due screenshot is taken in the first frame whose GUI images are in, never by holding a frame for them: it
    /// waits while they load and is dropped after SHOT_WAIT (the login rewards' close held a recording's frame 30.1 s)
    #[test]
    fn a_due_screenshot_waits_for_the_guis_images_without_holding_a_frame() {
        assert_eq!(window_shot(Duration::ZERO, || false), ShotStep::Wait);
        assert_eq!(window_shot(SHOT_WAIT - Duration::from_millis(1), || true), ShotStep::Take);
        assert_eq!(window_shot(SHOT_WAIT, || panic!("a skipped shot must not draw")), ShotStep::Drop);
        use std::time::Duration;
        assert_eq!(deferred_shot(true, Duration::ZERO), ShotStep::Take);
        assert_eq!(deferred_shot(false, Duration::ZERO), ShotStep::Wait);
        assert_eq!(deferred_shot(false, SHOT_WAIT - Duration::from_millis(1)), ShotStep::Wait);
        assert_eq!(deferred_shot(true, SHOT_WAIT * 2), ShotStep::Take);
        assert_eq!(deferred_shot(false, SHOT_WAIT), ShotStep::Drop);
    }
    use super::*;

    #[test]
    fn the_writer_appends_each_stream_and_flushes_on_finish() {
        let dir = std::env::temp_dir().join(format!("r-interface-profile-writer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (send, messages) = channel();
        let writer_dir = dir.clone();
        let writer = std::thread::spawn(move || write_loop(writer_dir, messages));
        send.send(Message::Line(Stream::Inputs, r#"{"seg":0,"dt":0.016}"#.into())).unwrap();
        send.send(Message::Line(Stream::Inputs, r#"{"seg":0,"dt":0.017}"#.into())).unwrap();
        send.send(Message::Checkpoint(json!({"frame": 3}), SceneStore::default(), None)).unwrap();
        let drawing = std::thread::current().id();
        let read = Box::new(move || {
            assert_ne!(drawing, std::thread::current().id());
            Ok((1, 1, vec![120, 45, 80, 255]))
        });
        send.send(Message::Shot(dir.join("frame.png"), read, json!({"file": "frame.png"}))).unwrap();
        let failed = Box::new(|| Err(anyhow::anyhow!("cancelled readback")));
        send.send(Message::Shot(dir.join("failed.png"), failed, json!({"file": "failed.png"}))).unwrap();
        send.send(Message::Finish).unwrap();
        let written = writer.join().unwrap();
        assert_eq!((written.shots, written.failed), (1, None));
        assert!(dir.join("frame.png").is_file());
        let shots: Vec<Value> = read_lines(&dir.join("shots.jsonl"));
        assert_eq!(shots[0]["file"], "frame.png");
        assert!(shots[1].get("file").is_none());
        assert_eq!(shots[1]["dropped"], "cancelled readback");
        let inputs: Vec<Input> = read_lines(&dir.join("inputs.jsonl"));
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[1].frame.dt, 0.017);
        let checkpoints: Vec<Value> = read_lines(&dir.join("checkpoints.jsonl"));
        assert_eq!(checkpoints[0]["gui"], json!(scene_hash(&SceneStore::default())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file the profile cannot write is not a saved profile: the rest is written, and its end says what is missing (a folder
    /// in the inputs' place stands for a full or locked disk)
    #[test]
    fn a_profile_with_a_file_it_could_not_write_says_so() {
        let dir = crate::test_dirs::unique("r-interface-profile-unwritten");
        std::fs::create_dir_all(dir.join("inputs.jsonl")).unwrap();
        let recorder = recorder(&dir);
        recorder.send.send(Message::Line(Stream::Inputs, r#"{"seg":0,"dt":0.016}"#.into())).unwrap();
        recorder.send.send(Message::Line(Stream::Frames, r#"{"frame":1}"#.into())).unwrap();
        let error = recorder.save(Vec::new()).unwrap_err().to_string();
        assert!(error.contains("inputs.jsonl"), "{error}");
        assert_eq!(read_lines::<Value>(&dir.join("frames.jsonl")).len(), 1);
        let manifest: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(MANIFEST)).unwrap()).unwrap();
        assert!(manifest["incomplete"].as_str().unwrap().starts_with("inputs.jsonl"), "{manifest}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A due screenshot that is not taken (switched off, or its capture failed) is not due again in the next frame, which
    /// made a checkpoint of every frame
    #[test]
    fn a_due_screenshot_is_over_with_once() {
        let dir = crate::test_dirs::unique("r-interface-profile-due");
        std::fs::create_dir_all(&dir).unwrap();
        let mut recorder = recorder(&dir);
        let long_ago = Instant::now().checked_sub(Duration::from_secs(90)).unwrap();
        for (step, over) in [(ShotStep::Wait, false), (ShotStep::Take, true), (ShotStep::Drop, true)] {
            (recorder.last_shot, recorder.due_shot) = (long_ago, Some(("every", long_ago)));
            recorder.settle_shot(step);
            assert_eq!((recorder.due_shot.is_none(), recorder.last_shot.elapsed().as_secs_f64() < recorder.shot_seconds), (over, over), "{step:?}");
        }
        drop(recorder);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A recorder into `dir` with its writer running, for a profile of no window
    fn recorder(dir: &Path) -> Recorder {
        let (send, messages) = channel();
        let writer_dir = dir.to_path_buf();
        Recorder {
            dir: dir.to_path_buf(),
            send,
            writer: Some(std::thread::spawn(move || write_loop(writer_dir, messages))),
            started: Instant::now(),
            manifest: json!({"ended": "key"}),
            pc: None,
            segment: 0,
            sent: 0,
            frames: 3,
            checkpoints: 1,
            last_checkpoint: None,
            next_checkpoint: 0.0,
            hitch_shots: 0,
            last_shot: Instant::now(),
            due_shot: None,
            last_hitch: None,
            shot_seconds: 60.0,
            recent: VecDeque::new(),
            profiler_ms: 0.0,
            counters: None,
        }
    }

    /// F7 held the window while the last screenshot's pixels were read and its PNG written: the profile now ends at
    /// once, its files written beside, whole even when it is dropped right away (the window closing after F7).
    #[test]
    fn a_profile_ends_without_waiting_for_its_files() {
        for wait in [true, false] {
            let dir = std::env::temp_dir().join(format!("r-interface-profile-saving-{}-{wait}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let recorder = recorder(&dir);
            let (release, held) = channel::<()>();
            let read = Box::new(move || {
                held.recv().unwrap();
                Ok((1, 1, vec![120, 45, 80, 255]))
            });
            recorder.send.send(Message::Shot(dir.join("end.png"), read, json!({"file": "end.png"}))).unwrap();
            let saving = recorder.save_beside(Vec::new()).unwrap();
            assert!(!saving.is_done(), "the screenshot is still being read");
            assert!(!dir.join(MANIFEST).exists());
            release.send(()).unwrap();
            if wait {
                assert_eq!(saving.wait().unwrap(), dir);
            } else {
                drop(saving);
            }
            let manifest: Value = serde_json::from_str(&std::fs::read_to_string(dir.join(MANIFEST)).unwrap()).unwrap();
            assert_eq!((&manifest["shots"], &manifest["frames"], &manifest["ended"]), (&json!(1), &json!(3), &json!("key")));
            assert!(dir.join("end.png").is_file());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// A screenshot whose readback panics (wgpu panics on a poll of a lost GPU device) is left out and the writer goes on:
    /// the profile is still saved, and the shot's line says why.
    #[test]
    fn a_screenshot_whose_readback_panics_is_left_out() {
        let dir = std::env::temp_dir().join(format!("r-interface-profile-lost-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (send, messages) = channel();
        let writer_dir = dir.clone();
        let writer = std::thread::spawn(move || write_loop(writer_dir, messages));
        let lost: ReadShot = Box::new(|| panic!("Error in Device::poll: Validation Error"));
        let fine: ReadShot = Box::new(|| Ok((1, 1, vec![120, 45, 80, 255])));
        send.send(Message::Shot(dir.join("lost.png"), lost, json!({"file": "lost.png", "why": "every"}))).unwrap();
        send.send(Message::Shot(dir.join("after.png"), fine, json!({"file": "after.png", "why": "every"}))).unwrap();
        send.send(Message::Finish).unwrap();
        assert_eq!(writer.join().expect("the writer goes on").shots, 1);
        assert!(!dir.join("lost.png").exists() && dir.join("after.png").is_file());
        let shots: Vec<Value> = read_lines(&dir.join("shots.jsonl"));
        assert_eq!(shots.len(), 2, "{shots:?}");
        assert!(shots[0].get("file").is_none() && shots[0]["dropped"].as_str().is_some_and(|why| why.contains("GPU device was lost")), "{shots:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_cut_line_is_left_out() {
        let file = std::env::temp_dir().join(format!("r-interface-profile-cut-{}.jsonl", std::process::id()));
        std::fs::write(&file, "{\"seg\":0,\"dt\":0.016}\n{\"seg\":0,\"dt\":0.0").unwrap();
        let inputs: Vec<Input> = read_lines(&file);
        assert_eq!(inputs.len(), 1);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn an_input_line_is_a_logged_frame_with_its_place() {
        let input = Input { seg: 2, frame: LoggedFrame { dt: 0.25, display: true, server: Some(0.0), events: vec![json!({"type": "key"})], evals: Vec::new(), drawn: true, fetches: Default::default(), clocks: vec![vec![4_607_182_418_800_017_408], vec![]] } };
        let text = serde_json::to_string(&input).unwrap();
        assert_eq!(text, r#"{"seg":2,"dt":0.25,"display":true,"server":0.0,"events":[{"type":"key"}],"drawn":true,"clocks":[[4607182418800017408],[]]}"#);
        assert_eq!(serde_json::from_str::<Input>(&text).unwrap(), input);
    }

    #[test]
    fn the_scene_hash_follows_the_scene() {
        let mut scene = SceneStore::default();
        let empty = scene_hash(&scene);
        assert_eq!(empty, scene_hash(&SceneStore::default()));
        let mut reply = json!({"type": "frame", "delta": {"nodes": [{"id": 1, "kind": "frame"}]}});
        scene.apply_owned(&mut reply).unwrap();
        assert_eq!(scene.node_count(), 1);
        assert_ne!(scene_hash(&scene), empty, "{:?}", scene.node_count());
    }

    #[test]
    fn recording_labels_player_gui_screen_omissions() {
        assert!(!recording_metadata(2, false, None).contains_key("clientProfile"));
        for skip in [true, false] {
            let metadata = Value::Object(recording_metadata(2, skip, Some("phone")));
            assert_eq!(metadata["clientProfile"]["profile"]["device"]["kind"], "phone");
            assert_eq!(metadata["seg"], 2);
            assert_eq!(metadata["skipScreenGui"], skip);
            assert_eq!(metadata["warning"].as_str().is_some_and(|s| s.contains("PlayerGui ScreenGuis")), skip);
        }
    }

    #[test]
    fn a_frame_line_rounds_its_times() {
        let record = flag::FrameRecord { frame: 7, time: 1.234_567_89, interval: 16.666_666, ..Default::default() };
        let line = frame_line(1, &record, 2.000_4, 0.5, None);
        assert_eq!(line["ms"], json!(16.67));
        assert_eq!(line["time"], json!(1.2346));
        assert_eq!(line["seg"], json!(1));
        assert_eq!(line["prof"], json!(0.5));
        assert!(line.get("window").is_none(), "a headless frame has no window parts");
    }

    /// A window frame's line splits the time its stages leave (its `present`): a stall there names its part, and whether
    /// the main thread ran through it
    #[test]
    fn a_window_frames_line_splits_its_present() {
        let record = flag::FrameRecord { frame: 7, interval: 1734.23, ..Default::default() };
        let parts = WindowParts { egui: 0.4, acquire: 0.104, present: 1700.0, between: 3.0, cpu: 1690.5, kernel: 1500.0, faults: 150_000, private: 13_645_070_336, ..Default::default() };
        let line = frame_line(0, &record, 127.534, 0.03, Some(&parts));
        assert_eq!(line["window"], json!({"egui": 0.4, "acquire": 0.1, "encode": 0.0, "submit": 0.0, "present": 1700.0, "after": 0.0, "between": 3.0, "cpu": 1690.5, "kernel": 1500.0, "faults": 150_000, "privateBytes": 13_645_070_336u64}));
    }

    /// The counters a window frame's parts take are this process's: they move as the thread works and touches new memory.
    /// (Only counts that never fall: the private bytes and working set are the whole process's, which the suite's other
    /// tests free from beside this one.)
    #[test]
    #[cfg(windows)]
    fn the_process_counters_follow_the_thread_and_its_memory() {
        let before = crate::memtrace::process_counters().unwrap();
        let mut held = vec![0u8; 64 << 20];
        for page in held.chunks_mut(4096) {
            page[0] = 1;
        }
        // (Windows thread times tick in ~15.6 ms steps and a loaded machine can leave the thread under one tick in a fixed
        // spin: it spins at least 60 ms and until the thread's time has risen, 5 s at most)
        let thread_ms = |counters: &crate::memtrace::ProcessCounters| counters.thread_user_ms + counters.thread_kernel_ms;
        let spun = Instant::now();
        let mut after = crate::memtrace::process_counters().unwrap();
        while spun.elapsed() < std::time::Duration::from_millis(60)
            || (thread_ms(&after) <= thread_ms(&before) && spun.elapsed() < std::time::Duration::from_secs(5))
        {
            for _ in 0..10_000 {
                std::hint::black_box(&held);
            }
            after = crate::memtrace::process_counters().unwrap();
        }
        assert!(after.faults.wrapping_sub(before.faults) >= 8192, "{before:?} {after:?}");
        assert!(after.thread_user_ms + after.thread_kernel_ms > before.thread_user_ms + before.thread_kernel_ms, "{before:?} {after:?}");
        drop(held);
    }

    /// (in a process of its own: its variables would stay for the tests that come after)
    #[test]
    fn the_engine_env_leaves_out_the_profiles_own_and_secrets() {
        if !crate::play::test_process::alone("play::profile::tests::the_engine_env_leaves_out_the_profiles_own_and_secrets") {
            return;
        }
        // SAFETY: this process runs this one test
        unsafe {
            std::env::set_var("R_INTERFACE_PROFILE_TEST_SWITCH", "0");
            std::env::set_var("R_INTERFACE_TEST_TOKEN", "x");
            std::env::set_var("R_ENGINE_TEST_SETTING", "1");
        }
        let env = engine_env();
        assert!(!env.contains_key("R_INTERFACE_PROFILE_TEST_SWITCH"));
        assert!(!env.contains_key("R_INTERFACE_TEST_TOKEN"));
        assert_eq!(env["R_ENGINE_TEST_SETTING"], "1");
    }
}
