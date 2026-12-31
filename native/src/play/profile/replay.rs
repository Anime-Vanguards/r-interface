//! `r-interface profile replay <profile>`: the run played again, headless, from its first frame through the profile's last, as
//! it was played: the first place opened with its options, from its folder, with the run's engine settings and each
//! place's wall clock (`R_INTERFACE_EPOCH`), then every logged frame's Luau, input, server step and draw, teleports followed as
//! the run followed them. Every checkpoint the profile wrote is compared field by field, and every screenshot pixel by
//! pixel; the first frame that differs is named. `--frames` writes chosen frames as PNGs, `--time` times each frame of
//! the profile's span into `frames.jsonl` (an A/B's arm, for `r-interface profile compare`), `--exe` replays with another build.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::{Path, PathBuf},
    time::Instant,
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::{Input, MANIFEST, Segment, VERSION, folder_bytes, frame_line, full_checkpoint, lines, read_lines, reference::{self, Reference}};
use crate::play::{DrawAssets, Options, Play, clock_tape, fetch_log, flag, left_out};

const USAGE: &str = "usage: r-interface profile replay <profile> [--out <dir>] [--frames <[place:]frame>,...] [--to <[place:]frame>] [--time] [--assets complete|window] [--against <replay>] [--keep-store] [--no-seed] [--live-downloads] [--exe <r-interface.exe>]
  frames wait for complete assets by default. Window mode streams them during play. Screenshots still wait.
  a frame is a place's (0 the first, a teleport the next) and its number there; a bare number is in the place the profile started in";

/// A replay draws into textures without acquiring the window's next surface
/// image. Bound the work on its shared queue before sampling the next input.
/// Neither the renderer nor the simulation holds a lock here.
struct ReplayQueue {
    limit: usize,
    pending: std::collections::VecDeque<std::sync::mpsc::Receiver<()>>,
}

impl ReplayQueue {
    fn new(depth: Option<&str>) -> Self {
        let limit = match depth {
            Some("0") => 0,
            Some("3") => 3,
            _ => 2,
        };
        Self { limit, pending: Default::default() }
    }

    fn submitted(&mut self, queue: &wgpu::Queue) {
        if self.limit != 0 {
            self.track(|done| {
                queue.on_submitted_work_done(move || {
                    let _ = done.send(());
                });
            });
        }
    }

    fn track(&mut self, register: impl FnOnce(std::sync::mpsc::Sender<()>)) {
        let (done, ready) = std::sync::mpsc::channel();
        register(done);
        self.pending.push_back(ready);
    }

    fn wait(&mut self, play: &Play, drain: bool) -> Result<()> {
        self.wait_until(drain, std::time::Duration::from_secs(10), || {
            play.gpu().poll(wgpu::PollType::Poll)?;
            Ok(())
        })
    }

    fn wait_until(&mut self, drain: bool, timeout: std::time::Duration, mut poll: impl FnMut() -> Result<()>) -> Result<()> {
        use std::sync::mpsc::{RecvTimeoutError, TryRecvError};
        use std::time::Duration;

        while !self.pending.is_empty() && (drain || self.pending.len() >= self.limit) {
            let frame = self.pending.pop_front().unwrap();
            match frame.try_recv() {
                Ok(()) => continue,
                Err(TryRecvError::Disconnected) => bail!("GPU dropped the replay frame callback"),
                Err(TryRecvError::Empty) => {}
            }
            // The world normally polls independently. A GUI-only or empty
            // frame may have no further submissions to run its callback.
            let started = Instant::now();
            loop {
                poll()?;
                match frame.recv_timeout(Duration::from_millis(1)) {
                    Ok(()) => break,
                    Err(RecvTimeoutError::Disconnected) => bail!("GPU dropped the replay frame callback"),
                    Err(RecvTimeoutError::Timeout) if started.elapsed() >= timeout => bail!("GPU did not finish a replay frame within {timeout:?}"),
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
        }
        Ok(())
    }
}


/// A frame of the run: its place (`seg`) and its number there ([`Play::frame`]).
pub type At = (u32, usize);

#[derive(Debug, Default, PartialEq)]
struct Args {
    profile: PathBuf,
    out: Option<PathBuf>,
    frames: Vec<String>,
    to: Option<String>,
    time: bool,
    assets: DrawAssets,
    exe: Option<PathBuf>,
    /// Another replay of the profile to check against instead of the run ([`reference`])
    against: Option<PathBuf>,
    /// Download into a store of the replay's own (`<out>/store`), kept for replays checked against this one ([`store_plan`])
    keep_store: bool,
    /// Never start from the reference's store: download as a cold run does
    no_seed: bool,
    /// Started from the reference's store, still download what it lacks (checked against live downloads)
    live_downloads: bool,
}

fn parse(argv: &[String]) -> Result<Args, String> {
    let mut args = Args::default();
    let mut profile = None;
    let mut index = 0;
    while index < argv.len() {
        let arg = argv[index].as_str();
        let mut value = || {
            index += 1;
            argv.get(index).cloned().ok_or_else(|| format!("{arg} needs a value"))
        };
        match arg {
            "--out" => args.out = Some(PathBuf::from(value()?)),
            "--frames" => args.frames.extend(value()?.split(',').map(|frame| frame.trim().to_string()).filter(|frame| !frame.is_empty())),
            "--to" => args.to = Some(value()?),
            "--exe" => args.exe = Some(PathBuf::from(value()?)),
            "--against" => args.against = Some(PathBuf::from(value()?)),
            "--keep-store" => args.keep_store = true,
            "--no-seed" => args.no_seed = true,
            "--live-downloads" => args.live_downloads = true,
            "--time" => args.time = true,
            "--assets" => {
                args.assets = match value()?.as_str() {
                    "complete" => DrawAssets::Complete,
                    "window" => DrawAssets::Window,
                    other => return Err(format!("--assets needs complete or window (got {other})")),
                };
            }
            _ if arg.starts_with("--") => return Err(format!("unknown option {arg}")),
            _ if profile.is_none() => profile = Some(PathBuf::from(arg)),
            _ => return Err(format!("one profile at a time ({arg})")),
        }
        index += 1;
    }
    args.profile = profile.ok_or("which profile?")?;
    Ok(args)
}

/// A frame as `--frames` and `--to` name it: `place:frame`, or `frame` in the place `seg`.
pub fn parse_at(text: &str, seg: u32) -> Result<At> {
    let parsed = match text.split_once(':') {
        Some((place, frame)) => place.trim().parse().ok().zip(frame.trim().parse().ok()),
        None => text.trim().parse().ok().map(|frame| (seg, frame)),
    };
    parsed.with_context(|| format!("{text} is not a frame (place:frame, or frame)"))
}

/// `r-interface profile replay`'s exit: 0 when every checkpoint and screenshot matched, 3 when one differed, 4 when each that
/// differed did so in a frame where one side left out an asset for a passing cause the other did not (GPU memory, a failed
/// download: not proven either way, never a match), 1 when the replay failed, 2 for a usage error.
pub fn cli(argv: &[String]) -> i32 {
    let args = match parse(argv) {
        Ok(args) => args,
        Err(error) => {
            eprintln!("r-interface profile replay: {error}\n{USAGE}");
            return 2;
        }
    };
    if let Some(exe) = &args.exe {
        return with_exe(exe, argv);
    }
    match replay(&args) {
        Ok(summary) => {
            if summary["same"] == json!(true) {
                0
            } else if summary["environmentOnly"] == json!(true) {
                4
            } else {
                3
            }
        }
        Err(error) => {
            eprintln!("r-interface profile replay: {error:#}");
            1
        }
    }
}

/// The same replay with another build's `r-interface.exe`: its exit.
fn with_exe(exe: &Path, argv: &[String]) -> i32 {
    let mut rest = Vec::new();
    let mut skip = false;
    for arg in argv {
        if std::mem::take(&mut skip) {
            continue;
        }
        if arg == "--exe" {
            skip = true;
            continue;
        }
        rest.push(arg.clone());
    }
    match std::process::Command::new(exe).arg("profile").arg("replay").args(&rest).status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(error) => {
            eprintln!("r-interface profile replay: starting {}: {error}", exe.display());
            1
        }
    }
}

/// A profile as its files hold it.
pub struct Profile {
    pub dir: PathBuf,
    pub manifest: Value,
    pub segments: Vec<Segment>,
    pub inputs: Vec<Input>,
    pub checkpoints: Vec<Value>,
    pub shots: Vec<Value>,
}

impl Profile {
    pub fn read(dir: &Path) -> Result<Profile> {
        let dir = std::path::absolute(dir)?;
        let manifest: Value = serde_json::from_slice(&std::fs::read(dir.join(MANIFEST)).with_context(|| format!("{} is no play profile (no {MANIFEST})", dir.display()))?)?;
        if manifest["version"].as_u64() != Some(u64::from(VERSION)) {
            bail!("{} is a profile of version {}; this build reads version {VERSION}", dir.display(), manifest["version"]);
        }
        Ok(Profile {
            segments: read_lines(&dir.join("segments.jsonl")),
            inputs: read_lines(&dir.join("inputs.jsonl")),
            checkpoints: read_lines(&dir.join("checkpoints.jsonl")),
            shots: read_lines(&dir.join("shots.jsonl")),
            manifest,
            dir,
        })
    }

    /// The place the profile started in.
    pub fn start_seg(&self) -> u32 {
        self.manifest["start"]["seg"].as_u64().unwrap_or(0) as u32
    }

    /// Where the profile's span starts.
    pub fn start(&self) -> At {
        (self.start_seg(), self.manifest["start"]["frame"].as_u64().unwrap_or(0) as usize)
    }
}

fn at_of(value: &Value) -> Option<At> {
    Some((value["seg"].as_u64()? as u32, value["frame"].as_u64()? as usize))
}

/// The fields of a checkpoint that differ from the recorded one (`name recorded -> replayed`).
pub fn differences(recorded: &Value, replayed: &Value) -> Vec<String> {
    let mut fields = Vec::new();
    for (name, value) in recorded.as_object().into_iter().flatten() {
        let other = replayed.get(name).unwrap_or(&Value::Null);
        if value != other {
            fields.push(format!("{name} {value} -> {other}"));
        }
    }
    fields
}

/// The run's engine settings as the profile has them: each `R_INTERFACE_*`, `R_ENGINE_*` and `R_OBJECT_*` variable set to the run's
/// value, and those the run didn't have removed (the profile's own `R_INTERFACE_PROFILE*` stay). Returns what changed.
pub(crate) fn apply_env(saved: &Value) -> Vec<String> {
    #[cfg(test)]
    assert!(crate::play::test_process::is_alone(), "this replaces every engine setting of the process: a test that calls it runs in one of its own (test_process)");
    let saved = saved.as_object().cloned().unwrap_or_default();
    let mut changed = Vec::new();
    for (name, value) in std::env::vars() {
        if super::engine_var(&name) && !saved.contains_key(&name) {
            // SAFETY: the replay sets its settings before it starts any thread of its own
            unsafe { std::env::remove_var(&name) };
            changed.push(format!("-{name}={value}"));
        }
    }
    for (name, value) in &saved {
        let value = value.as_str().unwrap_or_default();
        if std::env::var(name).ok().as_deref() != Some(value) {
            // SAFETY: as above
            unsafe { std::env::set_var(name, value) };
            changed.push(format!("{name}={value}"));
        }
    }
    changed
}

/// The queue is a replay switch. An explicit depth takes precedence over the recorded environment.
fn restore_settings(saved: &Value) -> ReplayQueue {
    const QUEUE: &str = "R_INTERFACE_REPLAY_QUEUE";
    let depth = std::env::var(QUEUE).ok();
    let changed = apply_env(saved);
    if !changed.is_empty() {
        eprintln!("r-interface profile replay: the run's engine settings: {}", changed.join(" "));
    }
    ReplayQueue::new(depth.as_deref().or_else(|| saved[QUEUE].as_str()))
}

/// The wall clock the next place to open starts from: the recorded place's.
fn pin_clock(segment: &Segment) {
    let epoch = format!("{}", segment.clock.client_epoch_ms);
    // SAFETY: read when an engine starts, on this thread; the replay's other threads never read it
    unsafe { std::env::set_var("R_INTERFACE_EPOCH", epoch) };
}

/// What differs between the place's recorded clock and the one the replay can give it (the zone is the PC's own).
fn clock_warnings(segment: &Segment) -> Vec<String> {
    let mut warnings = Vec::new();
    let clock = &segment.clock;
    let zone = crate::engine::scheduler::standard_offset_seconds();
    if clock.zone_seconds != zone {
        warnings.push(format!(
            "place {}: the run's time zone was UTC{:+} h and this PC's is UTC{:+} h: os.date, tick and DateTime's local time read differently",
            segment.seg,
            clock.zone_seconds / 3600.0,
            zone / 3600.0
        ));
    }
    if let Some(server) = clock.server_epoch_ms
        && server != clock.client_epoch_ms
    {
        warnings.push(format!("place {}: the server's wall clock started an hour apart from the client's; the replay gives both the client's", segment.seg));
    }
    warnings
}

/// Whether the place opened with the run's wall clock and random seed (a replay pins both; a difference here explains
/// any that follow).
fn clock_differs(play: &Play, segment: &Segment) -> Option<String> {
    let opened = play.clock();
    let run = &segment.clock;
    (opened.client_epoch_ms != run.client_epoch_ms || opened.random_seed != run.random_seed).then(|| {
        let what = format!(
            "place {}: opened with the wall clock at {} ms and the seed {}, the run's at {} ms and {}",
            segment.seg, opened.client_epoch_ms, opened.random_seed, run.client_epoch_ms, run.random_seed
        );
        eprintln!("r-interface profile replay: {what}");
        what
    })
}

#[derive(Default)]
struct Check {
    checkpoints: usize,
    shots: usize,
    same_shots: usize,
    first_difference: Option<Value>,
    differing_checkpoints: Vec<Value>,
    differing_shots: Vec<Value>,
    /// Screenshots the replay could not draw (a GPU out of memory: other programs' use), by frame and why
    unshot: Vec<Value>,
    /// Every checkpoint the replay took, as a profile keeps the run's (`checkpoints.jsonl` in the out folder): two replays
    /// compare in full, not only where each differs from the run
    taken: Vec<Value>,
    /// Every output line the replay printed, with its place, as the profile keeps the run's (`output.jsonl` in the out folder)
    output: Vec<Value>,
    /// Each checkpoint field that differed (and `shots`): where it first did and at how many checkpoints (screenshots)
    fields: BTreeMap<String, (Value, usize)>,
    /// Every frame whose clocks or fetches differed from the run's, and how (`clocks.jsonl` in the out folder: what a replay
    /// checked against this one expects)
    frames: Vec<Value>,
    /// Everything the replay left out, by frame (`leftout.jsonl` in the out folder)
    left: Vec<Value>,
    /// The passing causes ([`left_out::transient`]) this replay left something out for, by frame: their class and key
    left_here: HashMap<At, BTreeSet<(String, String)>>,
    /// The same of what it is checked against (a reference's `leftout.jsonl`; a recording keeps none)
    left_there: HashMap<At, BTreeSet<(String, String)>>,
    /// A difference that no passing cause explains came (exit 3, not 4)
    hard: bool,
    /// The GPU memory budget the replay pinned and what the system granted ([`Check::take_vram`])
    gpu: GpuWatch,
}

/// The pinned GPU memory budget against the system's grant over a replay (r-object's `R_OBJECT_VRAM_BUDGET_MB`)
#[derive(Default)]
struct GpuWatch {
    /// The pin as set (`total`, or MB)
    pin: Option<String>,
    pinned_mb: u64,
    lowest_granted_mb: Option<u64>,
    /// Frames where the system granted less than the pin: there the replay may leave out what it would not have
    frames_under: usize,
}

/// What a player sees of a checkpoint: the GUI's scene and the camera (and the screenshots). The other fields (instances, heaps,
/// Luau work, the output count) are the engine's bookkeeping: they differ with the collectors' timing or the code the VMs ran
/// while the picture stays the run's.
const SEEN: [&str; 3] = ["gui", "camera", "shots"];

impl Check {
    /// A field (or `shots`) that differs at `at`
    fn field(&mut self, name: &str, at: At, time: f64) {
        let entry = self.fields.entry(name.to_string()).or_insert_with(|| (json!({"seg": at.0, "frame": at.1, "time": time}), 0));
        entry.1 += 1;
    }

    /// Each field that differed, first where and how often; and the first difference of each thing a player sees
    fn fields_summary(&self) -> (Value, Value) {
        let fields: serde_json::Map<String, Value> = self.fields.iter().map(|(name, (first, count))| (name.clone(), json!({"first": first, "count": count}))).collect();
        let seen: serde_json::Map<String, Value> = SEEN.iter().map(|name| (name.to_string(), self.fields.get(*name).map(|(first, _)| first.clone()).unwrap_or(Value::Null))).collect();
        (Value::Object(fields), Value::Object(seen))
    }

    /// What the frame at `at` found different from the run (its clocks, its fetches, the opening), kept, then checked against
    /// what the reference found there (none without one): each that is not the same is a difference, the first one named
    fn frame(&mut self, at: At, time: f64, found: Vec<Value>, events: &[Value], against: Option<&Reference>) {
        for entry in &found {
            let mut kept = json!({"seg": at.0, "frame": at.1, "time": time});
            kept.as_object_mut().expect("an object").extend(entry.as_object().cloned().unwrap_or_default());
            self.frames.push(kept);
        }
        // (after the reference's end it expects nothing, so nothing there differs from it)
        if against.is_some_and(|reference| at > reference.end()) {
            return;
        }
        let expected = against.and_then(|reference| reference.frames.get(&at)).map(Vec::as_slice).unwrap_or_default();
        let Some(difference) = reference::frame_differences(&found, expected).into_iter().next() else { return };
        self.hard = true;
        if self.first_difference.is_none() {
            eprintln!("r-interface profile replay: place {} frame {}: {}", at.0, at.1, reference::describe(&difference));
        }
        let mut named = json!({"seg": at.0, "frame": at.1, "time": time});
        named.as_object_mut().expect("an object").extend(difference.as_object().cloned().unwrap_or_default());
        // (the input the run gave the frame: a frame whose clocks differ usually ran other code for it)
        if !events.is_empty() {
            named["events"] = json!(events);
        }
        self.first_difference.get_or_insert(named);
    }

    /// What the frame at `at` left out (the frame's draw and a screenshot's), kept
    fn take_left(&mut self, play: &mut Play, at: At) {
        for (kind, reason, about) in play.left_out_mut().take() {
            let class = left_out::class(&reason);
            let key = left_out::key(&reason);
            if left_out::transient(class) {
                self.left_here.entry(at).or_default().insert((class.to_string(), key.clone()));
            }
            self.left.push(json!({"seg": at.0, "frame": at.1, "kind": format!("{kind:?}"), "class": class, "key": key, "about": about}));
        }
    }

    /// The GPU memory now: a frame whose grant is under the pinned budget counts as one that left something out for GPU memory,
    /// a passing cause ([`Check::environment`])
    fn take_vram(&mut self, vram: Option<r_object::render::gpu::Vram>, at: At) {
        let Some(vram) = vram else { return };
        if self.gpu.pin.is_none() {
            return;
        }
        let granted = vram.granted >> 20;
        self.gpu.pinned_mb = vram.budget >> 20;
        self.gpu.lowest_granted_mb = Some(self.gpu.lowest_granted_mb.map_or(granted, |lowest| lowest.min(granted)));
        // (a grant under the pin matters only once this replay's use passes the room the grant leaves: r-object refuses past 90 % of
        // its budget; below that the same assets load either way. Windows never grants a whole GPU, so the grant alone says nothing)
        if vram.granted < vram.budget && vram.usage > vram.granted / 100 * 90 {
            self.gpu.frames_under += 1;
            let key = "the system granted less GPU memory than the pinned budget".to_string();
            self.left_here.entry(at).or_default().insert(("gpu-memory".to_string(), key.clone()));
            self.left.push(json!({"seg": at.0, "frame": at.1, "kind": "Grant", "class": "gpu-memory", "key": key, "about": format!("{granted} of {} MB", vram.budget >> 20)}));
        }
    }

    /// Whether a difference at `at` comes with a passing cause on one side only: what each side left out there for it
    fn environment(&self, at: At) -> Option<Value> {
        let empty = BTreeSet::new();
        let here = self.left_here.get(&at).unwrap_or(&empty);
        let there = self.left_there.get(&at).unwrap_or(&empty);
        let only = |a: &BTreeSet<(String, String)>, b: &BTreeSet<(String, String)>| a.difference(b).map(|(class, key)| json!({"class": class, "key": key})).collect::<Vec<_>>();
        let (only_here, only_there) = (only(here, there), only(there, here));
        (!only_here.is_empty() || !only_there.is_empty()).then(|| json!({"leftOutHere": only_here, "leftOutThere": only_there}))
    }

    /// A difference found at `at`: marked with its passing cause when it has one, else it counts as a real one
    fn mark(&mut self, at: At, difference: &mut Value) {
        match self.environment(at) {
            Some(environment) => difference["environment"] = environment,
            None => self.hard = true,
        }
    }

    /// The output lines the frame just stepped printed
    fn take_output(&mut self, play: &mut Play) {
        for mut line in play.output() {
            line["seg"] = json!(play.segment);
            self.output.push(line);
        }
    }
}

/// Older profiles and references may not have recorded these settings.
pub(super) fn mode_warnings(a: &Value, b: &Value) -> Vec<String> {
    let mut warnings = Vec::new();
    for (key, label) in [("replayMode", "replay mode"), ("assetMode", "asset mode"), ("clockMode", "clock mode"), ("queueDepth", "queue depth")] {
        let (left, right) = (&a[key], &b[key]);
        if !left.is_null() && !right.is_null() && left != right {
            warnings.push(format!("{label} differs ({left} vs {right})"));
        }
    }
    warnings
}

/// Replays the profile `args` names; its summary (`replay.json` in the out folder).
fn replay(args: &Args) -> Result<Value> {
    // (the build, before the run's settings replace this process's: R_INTERFACE_BUILD_COMMIT names its commit)
    let build = flag::build_info();
    // (the replay's own switches, read before the run's settings replace this process's R_INTERFACE_* variables)
    let seed_off = std::env::var("R_INTERFACE_REPLAY_SEED_STORE").as_deref() == Ok("0");
    let gpu_pin_off = std::env::var("R_INTERFACE_REPLAY_GPU_PIN").as_deref() == Ok("0");
    let live_downloads = args.live_downloads || std::env::var("R_INTERFACE_REPLAY_LIVE_DOWNLOADS").as_deref() == Ok("1");
    let profile = Profile::read(&args.profile)?;
    let profile_id = reference::profile_id(&profile.dir)?;
    let against = args.against.as_deref().map(|dir| Reference::read(dir, &profile_id)).transpose()?;
    if let Some(reference) = &against {
        eprintln!("r-interface profile replay: against the replay in {} ({})", reference.dir.display(), reference.made_by());
    }
    let out = std::path::absolute(args.out.clone().unwrap_or_else(|| profile.dir.join("replay")))?;
    std::fs::create_dir_all(&out).with_context(|| format!("making {}", out.display()))?;
    let start_seg = profile.start_seg();
    let wanted: Vec<At> = args.frames.iter().map(|text| parse_at(text, start_seg)).collect::<Result<_>>()?;
    let to = args.to.as_deref().map(|text| parse_at(text, start_seg)).transpose()?;
    if profile.inputs.is_empty() {
        bail!("{} has no input log", profile.dir.display());
    }
    let first = profile.segments.first().context("the profile names no place (segments.jsonl)")?;
    if first.seg != 0 || first.options.is_null() {
        bail!("the profile does not start at the run's first place");
    }
    // Honour the streaming rollback both on this machine and in the recorded settings.
    let requested = args.assets.effective();
    let mut queue = restore_settings(&profile.manifest["env"]);
    let mut warnings: Vec<String> = profile.segments.iter().flat_map(clock_warnings).collect();
    for warning in &warnings {
        eprintln!("r-interface profile replay: {warning}");
    }
    let bundle = json!({"options": first.options});
    let mut options = flag::options_from(&bundle, out.clone())?;
    options.forward_only = std::env::var("R_INTERFACE_REPLAY_HISTORY").as_deref() != Ok("1");
    // the clocks the run's scripts read, given back where it read them (R_INTERFACE_PROFILE_CLOCKS=0: the replay's own; a profile
    // made before they were kept has none)
    let feed = std::env::var("R_INTERFACE_PROFILE_CLOCKS").as_deref() != Ok("0") && (profile.segments.iter().any(|segment| !clock_tape::is_empty(&segment.open_clocks)) || profile.inputs.iter().any(|input| !clock_tape::is_empty(&input.frame.clocks)));
    if feed {
        options.clocks = Some(first.open_clocks.clone());
    }
    options.fetches = fetches_of(&profile, first);
    // (the modules the run's opening prefetched, prefetched again; the app's own list left as it is)
    options.prefetch = Some(first.prefetch.clone().unwrap_or_default());
    // the run's fast boot (its first frames stepped without the GUI's export, the GUI captured once at its end): the
    // replay opens the same way, or the GUI's layout events would come on other frames than the run's
    if first.boot_frames > 0 {
        let args: Vec<String> = serde_json::from_value(profile.manifest["args"].clone()).unwrap_or_default();
        let run = Options::parse(&args).context("the run's command line (play-profile.json args)")?;
        options.boot_frames = run.boot_frames;
        options.boot_max_frames = run.boot_max_frames;
        options.boot_ready = run.boot_ready;
        options.boot_pack = run.boot_pack;
    }
    // (a run whose teleports opened their places with its fast boot: a build from before they stopped)
    options.teleport_boot = profile.segments.iter().any(|segment| segment.seg > 0 && segment.boot_frames > 0);
    if let Some(cwd) = first.options["cwd"].as_str() {
        std::env::set_current_dir(cwd).with_context(|| format!("the run's folder {cwd}"))?;
    }
    crate::engine::lua::modules::share_compiled_modules();
    // the last frame of each place but the run's last: the frame that teleported, before which the next place's clock
    // is pinned
    let mut last_of_place: HashMap<u32, usize> = HashMap::new();
    let mut counted: HashMap<u32, usize> = HashMap::new();
    for input in &profile.inputs {
        *counted.entry(input.seg).or_default() += 1;
    }
    for (seg, count) in &counted {
        if profile.segments.iter().any(|segment| segment.seg == seg + 1) {
            last_of_place.insert(*seg, *count);
        }
    }
    // what each checkpoint and screenshot should be: the run's, or the reference's
    let (expected_checkpoints, expected_shots) = match &against {
        Some(reference) => (reference.checkpoints.clone(), reference.shots(&profile.shots)),
        None => (profile.checkpoints.clone(), taken_shots(&profile.shots)),
    };
    // (a screenshot the run dropped, its window's assets still loading, has no picture to compare: not checked)
    let dropped_in_run = profile.shots.len() - taken_shots(&profile.shots).len();
    let checkpoints: HashMap<At, &Value> = expected_checkpoints.iter().filter_map(|checkpoint| Some((at_of(checkpoint)?, checkpoint))).collect();
    let shots: HashMap<At, &Value> = expected_shots.iter().filter_map(|shot| Some((at_of(shot)?, shot))).collect();
    let mut check = Check::default();
    if let Some(reference) = &against {
        check.left_there = reference.left.clone();
    }
    let mut written = Vec::new();
    let mut timed = args.time.then(|| std::fs::File::create(out.join("frames.jsonl"))).transpose()?.map(std::io::BufWriter::new);
    let span_start = profile.start();
    let started = Instant::now();
    pin_clock(first);
    // (the window drew each frame while it stepped the next, unless the run had R_INTERFACE_PLAY_PIPELINE=0)
    let pipelined = profile.manifest["window"]["pipelined"].as_bool().unwrap_or(true);
    options.download_ahead = requested.effective() == DrawAssets::Window;
    // where its downloads go: a reference's copy for an exactness check, its own kept store, or the settings' (store_plan)
    let reference_store = against.as_ref().map(|reference| reference.dir.join(reference::STORE)).filter(|store| store.is_dir());
    let plan = store_plan(args.keep_store, args.no_seed, args.time, seed_off, reference_store.is_some());
    let own_store = out.join(reference::STORE);
    let mut store = json!({"mode": match plan { StorePlan::Own(_) => "own", StorePlan::Kept => "kept", StorePlan::Seeded => "seeded" }});
    match &plan {
        StorePlan::Own(why) => {
            store["why"] = json!(why);
            store["dir"] = json!(std::env::var("R_OBJECT_STORE").ok());
        }
        StorePlan::Kept => {
            // (from empty: what this replay downloads is what a replay checked against it needs)
            if own_store.exists() {
                std::fs::remove_dir_all(&own_store).with_context(|| format!("emptying {}", own_store.display()))?;
            }
            std::fs::create_dir_all(&own_store)?;
        }
        StorePlan::Seeded => {
            let from = reference_store.as_ref().expect("a reference store");
            let bytes = copy_tree(from, &own_store)?;
            eprintln!("r-interface profile replay: downloads from a copy of the reference's store ({} MB, {})", bytes >> 20, from.display());
            store["from"] = json!(from);
            store["seededBytes"] = json!(bytes);
            // (and nothing more downloaded: what the reference could not download falls back here as it did there;
            // --live-downloads or R_INTERFACE_REPLAY_LIVE_DOWNLOADS=1: what it lacks is downloaded, checked against live downloads)
            if live_downloads {
                store["downloads"] = json!("live");
            } else {
                // SAFETY: set before the replay starts any thread of its own, as apply_env does
                unsafe { std::env::set_var("R_INTERFACE_REPLAY_STORE_ONLY", "1") };
                store["downloads"] = json!("off");
            }
        }
    }
    if !matches!(plan, StorePlan::Own(_)) {
        // SAFETY: set before the replay starts any thread of its own, as apply_env does
        unsafe { std::env::set_var("R_OBJECT_STORE", &own_store) };
        store["dir"] = json!(own_store);
    }
    // the GPU memory budget every room decision reads, pinned (r-object's R_OBJECT_VRAM_BUDGET_MB): the reference's, else the
    // GPU's own memory, so what a replay leaves out does not follow other programs' use (R_INTERFACE_REPLAY_GPU_PIN=0: the system's)
    if !gpu_pin_off {
        let pin = against.as_ref().and_then(|reference| reference.summary["gpu"]["pinnedMB"].as_u64()).filter(|mb| *mb > 0).map_or_else(|| "total".to_string(), |mb| mb.to_string());
        // SAFETY: set before the replay starts any thread of its own, as apply_env does
        unsafe { std::env::set_var("R_OBJECT_VRAM_BUDGET_MB", &pin) };
        check.gpu.pin = Some(pin);
    }
    let mut play = Play::open_parallel(&options)?;
    play.left_out_mut().log();
    play.draw_assets = requested.effective();
    // (a replay of a window reads ahead what the place's last window loaded, as the window does)
    play.start_read_ahead();
    eprintln!("r-interface profile replay: {} assets, queue depth {}", play.draw_assets.name(), queue.limit);
    let mut replayed = 0usize;
    // the frames the opening stepped itself: the run's fast boot, checked to have stopped where the run's did
    warnings.extend(clock_differs(&play, first));
    let opening: Vec<Value> = play.clock_difference().map(|what| json!({"what": format!("the opening: {what}")})).into_iter().collect();
    check.frame((0, play.frame()), play.time(), opening, &[], against.as_ref());
    let booted = if first.boot_frames > 0 { play.frame() } else { 0 };
    if booted != first.boot_frames {
        let what = format!("the run's fast boot stepped {} frames and the replay's {booted}", first.boot_frames);
        check.frame((0, booted), play.time(), vec![json!({"what": what})], &[], against.as_ref());
    }
    check.take_output(&mut play);
    if booted > 0 {
        let at = (play.segment, play.frame());
        check_frame(&mut play, at, &checkpoints, &shots, &wanted, &profile.dir, &out, &mut check, &mut written)?;
    }
    for (index, input) in profile.inputs.iter().enumerate() {
        if input.seg == 0 && index < booted {
            continue;
        }
        if input.seg != play.segment {
            let difference = json!({"seg": play.segment, "frame": play.frame(), "input": index, "what": format!("the run was in place {} here and the replay is in place {}", input.seg, play.segment)});
            check.hard = true;
            check.first_difference.get_or_insert(difference);
            break;
        }
        if last_of_place.get(&input.seg) == Some(&(play.frame() + 1))
            && let Some(next) = profile.segments.iter().find(|segment| segment.seg == input.seg + 1)
        {
            pin_clock(next);
            // (the next place's opening reads its clocks as the run's did)
            if feed {
                play.options.clocks = Some(next.open_clocks.clone());
            }
            play.options.prefetch = Some(next.prefetch.clone().unwrap_or_default());
            play.options.fetches = fetches_of(&profile, next);
        }
        let frame_started = Instant::now();
        queue.wait(&play, false)?;
        let seg_before = play.segment;
        window_frame(&mut play, &input.frame, pipelined, feed).with_context(|| format!("place {} frame {}", input.seg, play.frame() + 1))?;
        queue.submitted(&play.gpu().queue);
        check.take_output(&mut play);
        let at = (play.segment, play.frame());
        check.take_left(&mut play, at);
        check.take_vram(play.gpu().vram(), at);
        let found: Vec<Value> = [play.fetch_difference().map(|what| json!({"fetches": what})), play.clock_difference().map(|what| json!({"clocks": what}))].into_iter().flatten().collect();
        check.frame((play.segment, play.frame()), play.time(), found, &input.frame.events, against.as_ref());
        replayed += 1;
        if play.segment != seg_before
            && let Some(segment) = profile.segments.iter().find(|segment| segment.seg == play.segment)
        {
            // a teleport: the frame that made it closed the place it left and opened this one
            warnings.extend(clock_differs(&play, segment));
            let place = play.segment_info().place;
            if place != segment.place {
                warnings.push(format!("place {}: the teleport went to {place:?}, the run's to {:?}", play.segment, segment.place));
            }
        }
        let at = (play.segment, play.frame());
        if let Some(timed) = timed.as_mut()
            && at >= span_start
        {
            use std::io::Write;
            let record = play.finish_frame(frame_started.elapsed().as_secs_f64() * 1000.0, false).clone();
            writeln!(timed, "{}", frame_line(play.segment, &record, started.elapsed().as_secs_f64(), 0.0, None))?;
        }
        check_frame(&mut play, at, &checkpoints, &shots, &wanted, &profile.dir, &out, &mut check, &mut written)?;
        if replayed.is_multiple_of(3600) {
            eprintln!("r-interface profile replay: {replayed} of {} frames ({:.0} s)", profile.inputs.len(), started.elapsed().as_secs_f64());
        }
        if to == Some(at) {
            break;
        }
    }
    if let Some(timed) = timed.as_mut() {
        use std::io::Write;
        timed.flush()?;
    }
    queue.wait(&play, true)?;
    let end = (play.segment, play.frame());
    let unreached = expected_checkpoints.iter().filter_map(at_of).filter(|at| *at > end).count();
    // the output, line by line against the run's up to where the replay ended; the first line that differs from the first
    // difference on is named beside it
    let expected_output = match &against {
        Some(reference) => reference.output.clone(),
        None => read_lines::<Value>(&profile.dir.join("output.jsonl")),
    };
    // (both up to where the shorter of this replay and its reference ended)
    let compared_to = against.as_ref().map_or((u64::from(end.0), play.time()), |reference| {
        let own = (u64::from(end.0), play.time());
        let theirs = reference.end_time();
        if theirs < own { theirs } else { own }
    });
    let recorded_output = lines::within(&expected_output, compared_to);
    let own_output = lines::within(&check.output, compared_to);
    let (missing, extra) = lines::differences(&recorded_output, &own_output);
    if let Some(first) = check.first_difference.as_mut() {
        let from = (first["seg"].as_u64().unwrap_or(0), first["time"].as_f64().unwrap_or(0.0));
        if let Some(line) = lines::first_from(&missing, &extra, from) {
            eprintln!("r-interface profile replay: output from there: {}", lines::describe(&line));
            first["output"] = line;
        }
    }
    let (fields, seen) = check.fields_summary();
    let mut summary = json!({
        "type": "profileReplayed",
        "replayMode": if args.time { "timed" } else { "check" },
        "clockMode": if feed { "tape" } else { "live" },
        "queueDepth": queue.limit,
        "recording": profile.manifest["recording"],
        "assetMode": play.draw_assets.name(),
        "profile": profile.dir,
        "profileId": profile_id,
        "against": against.as_ref().map(|reference| json!({"dir": reference.dir, "build": reference.summary["build"], "end": reference.summary["end"]})),
        "same": check.first_difference.is_none(),
        "environmentOnly": check.first_difference.is_some() && !check.hard,
        "gpu": {"pin": check.gpu.pin, "pinnedMB": check.gpu.pinned_mb, "lowestGrantedMB": check.gpu.lowest_granted_mb, "framesUnderPin": check.gpu.frames_under},
        "store": store_summary(store),
        "leftOut": {"entries": check.left.len(), "transientFrames": check.left_here.len()},
        "frames": replayed,
        "of": profile.inputs.len(),
        "end": {"seg": end.0, "frame": end.1, "time": play.time()},
        "seconds": (started.elapsed().as_secs_f64() * 10.0).round() / 10.0,
        "checkpoints": {"checked": check.checkpoints, "recorded": expected_checkpoints.len(), "differing": check.differing_checkpoints.len(), "afterEnd": unreached},
        "shots": {"checked": check.shots, "recorded": expected_shots.len(), "droppedInRun": dropped_in_run, "same": check.same_shots, "differing": check.differing_shots.len(), "notTaken": check.unshot.len()},
        "shotsNotTaken": check.unshot.iter().take(20).collect::<Vec<_>>(),
        "firstDifference": check.first_difference,
        "seen": seen,
        "fields": fields,
        "differingCheckpoints": check.differing_checkpoints.iter().take(20).collect::<Vec<_>>(),
        "differingShots": check.differing_shots.iter().take(20).collect::<Vec<_>>(),
        "output": {
            "recorded": recorded_output.len(),
            "replayed": own_output.len(),
            "missing": missing.len(),
            "extra": extra.len(),
            "lines": missing.iter().map(|line| lines::named(line, "missing")).chain(extra.iter().map(|line| lines::named(line, "extra"))).take(40).collect::<Vec<_>>(),
        },
        "frameFiles": written,
        "timed": args.time.then(|| out.join("frames.jsonl")),
        "build": build,
    });
    if let Some(reference) = &against {
        for warning in mode_warnings(&reference.summary, &summary) {
            eprintln!("r-interface profile replay: warning against reference: {warning}");
            warnings.push(warning);
        }
    }
    summary["warnings"] = json!(warnings);
    let taken: String = check.taken.iter().map(|checkpoint| format!("{checkpoint}\n")).collect();
    std::fs::write(out.join("checkpoints.jsonl"), taken)?;
    let printed: String = check.output.iter().map(|line| format!("{line}\n")).collect();
    std::fs::write(out.join("output.jsonl"), printed)?;
    let frames: String = check.frames.iter().map(|entry| format!("{entry}\n")).collect();
    std::fs::write(out.join(reference::FRAMES), frames)?;
    let left: String = check.left.iter().map(|entry| format!("{entry}\n")).collect();
    std::fs::write(out.join(reference::LEFT_OUT), left)?;
    std::fs::write(out.join("replay.json"), serde_json::to_string_pretty(&summary)?)?;
    println!("{}", verdict(&summary));
    Ok(summary)
}

/// How the replay of the run's place `segment` fetches assets ([`fetch_log`]).
fn fetches_of(profile: &Profile, segment: &Segment) -> Option<fetch_log::Plan> {
    let live = segment.options["liveFetches"].as_bool().unwrap_or(false);
    fetch_log::replay_plan(live, profile.inputs.iter().filter(|input| input.seg == segment.seg).map(|input| &input.frame.fetches))
}

/// A logged frame played as the window played it: the clocks its scripts read given back (`feed`), its Luau and input given in, the server stepped as it stepped, then
/// (pipelined) the frame before drawn while this one steps, as [`Play::step_drawing`] does in the window once a place
/// has a frame, or else stepped and drawn. The window's way matters: it takes the GUI's reply in another way than a
/// plain step, and a draw lays the GUI out.
fn window_frame(play: &mut Play, frame: &crate::play::LoggedFrame, pipelined: bool, feed: bool) -> Result<()> {
    if feed {
        play.give_clocks(&frame.clocks);
    }
    play.give_fetches(&frame.fetches);
    for (side, source) in &frame.evals {
        play.eval(side, source)?;
    }
    for event in &frame.events {
        play.input(event.clone());
    }
    if let Some(reason) = play.halted() {
        bail!("the engine stopped ({reason})");
    }
    play.replay_server(frame.server);
    if pipelined && play.frame() > 0 {
        let (stepped, drawn) = play.step_drawing(frame.dt);
        stepped?;
        if let Some(error) = drawn.err() {
            // (a draw that failed changes nothing the engine holds: the window shows its last frame and goes on)
            eprintln!("r-interface profile replay: frame {}: {error:#} (not drawn)", play.frame());
        }
    } else {
        play.step(frame.dt, frame.display)?;
        if let Err(error) = play.draw() {
            eprintln!("r-interface profile replay: frame {}: {error:#} (not drawn)", play.frame());
        }
    }
    Ok(())
}

/// What the profile has at `at` checked against the replay there: its checkpoint field by field, its screenshot pixel
/// by pixel; and the frame written as a PNG when `--frames` asked for it.
#[allow(clippy::too_many_arguments)]
fn check_frame(
    play: &mut Play,
    at: At,
    checkpoints: &HashMap<At, &Value>,
    shots: &HashMap<At, &Value>,
    wanted: &[At],
    profile_dir: &Path,
    out: &Path,
    check: &mut Check,
    written: &mut Vec<String>,
) -> Result<()> {
    if let Some(recorded) = checkpoints.get(&at) {
        check.checkpoints += 1;
        let now = full_checkpoint(play);
        let fields = differences(recorded, &now);
        check.taken.push(now.clone());
        for field in &fields {
            check.field(field.split(' ').next().unwrap_or_default(), at, play.time());
        }
        if !fields.is_empty() {
            let mut difference = json!({"seg": at.0, "frame": at.1, "time": play.time(), "checkpoint": fields});
            check.mark(at, &mut difference);
            // (the GUI's scene where it first differs, beside the profile's own from its first checkpoints: compared
            // node by node, they name what differs)
            if fields.iter().any(|field| field.starts_with("gui ")) && check.differing_checkpoints.iter().all(|earlier| !earlier["checkpoint"].to_string().contains("gui ")) {
                super::write_scene(&out.join(format!("scene-s{}-f{}.json", at.0, at.1)), play.scene());
            }
            if check.first_difference.is_none() {
                eprintln!("r-interface profile replay: place {} frame {} differs from the run: {}", at.0, at.1, fields.join(", "));
            }
            check.first_difference.get_or_insert(difference.clone());
            check.differing_checkpoints.push(difference);
        }
    }
    if let Some(shot) = shots.get(&at) {
        // (a screenshot the GPU cannot draw now is no difference of the run's: named, and the replay goes on)
        let (width, height, rgba) = match play.screenshot() {
            Ok(taken) => taken,
            Err(error) => {
                eprintln!("r-interface profile replay: place {} frame {}: no screenshot ({error:#})", at.0, at.1);
                check.unshot.push(json!({"seg": at.0, "frame": at.1, "why": format!("{error:#}")}));
                return Ok(());
            }
        };
        check.shots += 1;
        check.take_left(play, at);
        // (kept, so this replay can be another's reference)
        let kept = reference::shot_file(out, at);
        if let Some(dir) = kept.parent() {
            std::fs::create_dir_all(dir)?;
        }
        crate::story_render::write_png(&kept, &rgba, width, height)?;
        let saved = image::open(profile_dir.join(shot["file"].as_str().unwrap_or_default())).ok().map(|image| image.to_rgba8());
        let (differing, max_delta, diff) = match &saved {
            Some(saved) if saved.dimensions() == (width, height) => flag::compare(saved.as_raw(), &rgba),
            _ => ((width * height) as usize, 255, None),
        };
        if differing == 0 {
            check.same_shots += 1;
        } else {
            if let Some(diff) = diff {
                crate::story_render::write_png(&out.join(format!("s{}-f{}-diff.png", at.0, at.1)), &diff, width, height)?;
            }
            check.field("shots", at, play.time());
            let mut difference = json!({"seg": at.0, "frame": at.1, "time": play.time(), "shot": shot["file"], "differing": differing, "maxDelta": max_delta, "missing": saved.is_none()});
            if let Some(saved) = saved.as_ref().filter(|saved| saved.dimensions() == (width, height)) {
                difference["region"] = json!(differing_region(saved.as_raw(), &rgba, width));
            }
            check.mark(at, &mut difference);
            if check.first_difference.is_none() {
                eprintln!("r-interface profile replay: place {} frame {}: {differing} pixels differ from the run's screenshot (up to {max_delta})", at.0, at.1);
            }
            check.first_difference.get_or_insert(difference.clone());
            check.differing_shots.push(difference);
        }
    }
    if wanted.contains(&at) {
        let (width, height, rgba) = play.screenshot()?;
        check.take_left(play, at);
        let file = out.join(format!("s{}-f{}.png", at.0, at.1));
        crate::story_render::write_png(&file, &rgba, width, height)?;
        written.push(file.to_string_lossy().into_owned());
    }
    Ok(())
}

/// The box the differing pixels of two same-sized RGBA images lie in: `[x, y, width, height]`; none when none differ
fn differing_region(a: &[u8], b: &[u8], width: u32) -> Option<[u32; 4]> {
    let (mut left, mut top, mut right, mut bottom) = (u32::MAX, u32::MAX, 0, 0);
    for (index, (pa, pb)) in a.chunks_exact(4).zip(b.chunks_exact(4)).enumerate() {
        if pa != pb {
            let (x, y) = (index as u32 % width, index as u32 / width);
            (left, top, right, bottom) = (left.min(x), top.min(y), right.max(x), bottom.max(y));
        }
    }
    (left != u32::MAX).then(|| [left, top, right - left + 1, bottom - top + 1])
}

/// The store's line in replay.json with its size now
fn store_summary(mut store: Value) -> Value {
    if let Some(dir) = store["dir"].as_str().map(PathBuf::from) {
        store["bytes"] = json!(folder_bytes(&dir));
    }
    store
}

/// Where a replay's downloads go (`R_OBJECT_STORE`), and why
#[derive(Debug, PartialEq)]
enum StorePlan {
    /// The settings' own store (the profile's env, else the machine's): what a run would use
    Own(&'static str),
    /// A store of its own under the out folder, from empty: kept for replays checked against this one
    Kept,
    /// A copy of the reference's store under the out folder: nothing the reference downloaded is downloaded again, so a CDN's
    /// passing failure cannot reach the replay
    Seeded,
}

/// The store a replay uses ([`StorePlan`]): a reference's copy only for a replay that checks exactness against it. A timed
/// replay measures downloads and `--no-seed` asks for a cold one, so neither ever starts from it
/// (`R_INTERFACE_REPLAY_SEED_STORE=0`: never).
fn store_plan(keep: bool, no_seed: bool, timed: bool, switched_off: bool, reference_store: bool) -> StorePlan {
    if !reference_store {
        return if keep { StorePlan::Kept } else { StorePlan::Own("no reference store") };
    }
    if timed {
        StorePlan::Own("timed: downloads are what it measures")
    } else if no_seed {
        StorePlan::Own("--no-seed")
    } else if switched_off {
        StorePlan::Own("R_INTERFACE_REPLAY_SEED_STORE=0")
    } else {
        StorePlan::Seeded
    }
}

/// `from` copied into `to` (made empty first), file by file: the bytes copied
fn copy_tree(from: &Path, to: &Path) -> Result<u64> {
    if to.exists() {
        std::fs::remove_dir_all(to).with_context(|| format!("emptying {}", to.display()))?;
    }
    std::fs::create_dir_all(to)?;
    let mut bytes = 0;
    for entry in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            bytes += copy_tree(&entry.path(), &target)?;
        } else {
            bytes += std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(bytes)
}

/// The run's screenshots that it took: a line with no file is one it dropped (`dropped`: why), which a replay cannot compare
fn taken_shots(shots: &[Value]) -> Vec<Value> {
    shots.iter().filter(|shot| shot["file"].as_str().is_some_and(|file| !file.is_empty())).cloned().collect()
}

/// Where each thing a player sees first differed, then the bookkeeping fields that differed (`seen: gui from place 0 frame
/// 4391 (49), camera ..., shots same; also heap (76), output (76)`, counts in checkpoints or screenshots)
fn fields_line(summary: &Value) -> String {
    let fields = summary["fields"].as_object().cloned().unwrap_or_default();
    let place = |value: &Value| format!("place {} frame {}", value["seg"], value["frame"]);
    let seen: Vec<String> = SEEN
        .iter()
        .map(|name| match fields.get(*name) {
            Some(field) => format!("{name} from {} ({})", place(&field["first"]), field["count"]),
            None => format!("{name} same"),
        })
        .collect();
    let rest: Vec<String> = fields.iter().filter(|(name, _)| !SEEN.contains(&name.as_str())).map(|(name, field)| format!("{name} ({})", field["count"])).collect();
    let rest = if rest.is_empty() { String::new() } else { format!("; also {}", rest.join(", ")) };
    format!("seen: {}{rest}", seen.join(", "))
}

/// The replay's result in a line or two.
fn verdict(summary: &Value) -> String {
    let checkpoints = &summary["checkpoints"];
    let shots = &summary["shots"];
    let counts = format!(
        "{} frames in {} s ({} assets), checkpoints {}/{} matched, screenshots {}/{} pixel-identical{}",
        summary["frames"],
        summary["seconds"],
        summary["assetMode"].as_str().unwrap_or("unknown"),
        checkpoints["checked"].as_u64().unwrap_or(0) - checkpoints["differing"].as_u64().unwrap_or(0),
        checkpoints["checked"],
        shots["same"],
        shots["checked"],
        match shots["notTaken"].as_u64().unwrap_or(0) { 0 => String::new(), n => format!(" ({n} not taken: the GPU could not draw them)") },
    );
    let place = |value: &Value| format!("place {} frame {}", value["seg"], value["frame"]);
    let counts = match summary["against"]["dir"].as_str() {
        Some(dir) => format!("{counts}, against the replay in {dir}"),
        None => counts,
    };
    if summary["environmentOnly"] == json!(true) {
        return format!(
            "not proven: differs first at {}, and only where this replay or its expectation left assets out for a passing cause (GPU memory, a failed download): {counts}\n{}",
            place(&summary["firstDifference"]),
            fields_line(summary)
        );
    }
    match summary["firstDifference"].as_object() {
        None => format!("same: {counts}"),
        Some(_) => format!("differs first at {}: {counts}\n{}", place(&summary["firstDifference"]), fields_line(summary)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_queue_prefers_the_explicit_depth_then_the_saved_one() {
        if !crate::play::test_process::alone("play::profile::replay::tests::replay_queue_prefers_the_explicit_depth_then_the_saved_one") {
            return;
        }
        const KEY: &str = "R_INTERFACE_REPLAY_QUEUE";
        for (explicit, saved, expected) in [
            (None, None, 2),
            (None, Some("3"), 3),
            (Some("0"), Some("0"), 0),
            (Some("3"), None, 3),
            (Some("0"), Some("3"), 0),
        ] {
            // SAFETY: this test runs alone in its own process.
            unsafe {
                match explicit {
                    Some(value) => std::env::set_var(KEY, value),
                    None => std::env::remove_var(KEY),
                }
            }
            let env = saved.map_or_else(|| json!({}), |value| json!({(KEY): value}));
            assert_eq!(restore_settings(&env).limit, expected, "explicit {explicit:?}, saved {saved:?}");
        }
    }

    #[test]
    fn replay_waits_only_at_the_limit_then_drains() {
        for limit in [2, 3] {
            let mut queue = ReplayQueue { limit, pending: Default::default() };
            let mut sends = std::collections::VecDeque::new();
            for _ in 0..limit {
                queue.wait_until(false, std::time::Duration::ZERO, || panic!("waited too early")).unwrap();
                queue.track(|done| sends.push_back(done));
            }
            let mut finish = || {
                sends.pop_front().unwrap().send(()).unwrap();
                Ok(())
            };
            queue.wait_until(false, std::time::Duration::ZERO, &mut finish).unwrap();
            assert_eq!(queue.pending.len(), limit - 1);
            queue.wait_until(true, std::time::Duration::ZERO, finish).unwrap();
            assert!(queue.pending.is_empty());
            assert!(sends.is_empty());
        }
    }

    #[test]
    fn replay_handles_a_lost_device_and_frames_without_submissions() {
        let mut queue = ReplayQueue { limit: 2, pending: Default::default() };
        queue.wait_until(true, std::time::Duration::ZERO, || panic!("no frame submitted")).unwrap();
        queue.track(drop);
        assert!(queue.wait_until(true, std::time::Duration::ZERO, || Ok(())).is_err());
        let mut held = None;
        queue.track(|done| held = Some(done));
        assert!(queue.wait_until(true, std::time::Duration::ZERO, || bail!("lost device")).is_err());
        queue.track(|done| held = Some(done));
        assert!(queue.wait_until(true, std::time::Duration::ZERO, || Ok(())).is_err());
        drop(held);
    }


    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn replay_waits_for_assets_unless_asked_to_draw_as_a_window() {
        let options = |args: &[&str]| parse(&strings(args)).map(|args| args.assets);
        assert_eq!(options(&["p", "--time"]).unwrap(), DrawAssets::Complete);
        assert_eq!(options(&["p", "--assets", "complete"]).unwrap(), DrawAssets::Complete);
        assert_eq!(options(&["p", "--assets", "window"]).unwrap(), DrawAssets::Window);
        assert!(options(&["p", "--assets", "other"]).is_err());
        assert!(options(&["p", "--assets"]).is_err());
        for assets in [DrawAssets::Complete, DrawAssets::Window] {
            let summary = json!({"assetMode": assets.name()});
            assert!(verdict(&summary).contains(&format!("{} assets", assets.name())));
        }
    }

    /// Profile 150646 dropped its 54.8 s hitch shot (window assets still loading): its line has no file, and a replay compared
    /// its own frame with nothing, so every replay differed there
    #[test]
    fn a_screenshot_the_run_dropped_is_not_checked() {
        let shots = [
            json!({"file": "shots/s0-f441.png", "frame": 441, "seg": 0}),
            json!({"dropped": "window assets were still loading", "frame": 4672, "seg": 0, "why": "hitch"}),
            json!({"file": "shots/s0-f8263.png", "frame": 8263, "seg": 0}),
        ];
        let taken = taken_shots(&shots);
        assert_eq!(taken.iter().map(|shot| shot["frame"].as_u64().unwrap()).collect::<Vec<_>>(), [441, 8263]);
    }

    /// LOAD-1's replay of 000923 on a copy of the reference's exe drew two faces blank at frame 7521: that frame left out the
    /// Ghoul's textures for GPU memory, the reference left nothing out there. Marked so, and only at that frame
    #[test]
    fn a_difference_where_one_side_left_assets_out_for_a_passing_cause_is_not_proven() {
        let mut check = Check::default();
        let gpu = "SummonScene.Ghoul.Wings: r-object-transcode:image@8:rbxassetid://96431959329860: GPU memory nearly full (4721 of 5178 MB in use)";
        check.left_here.entry((0, 7521)).or_default().insert((left_out::class(gpu).to_string(), left_out::key(gpu)));
        let mut shot = json!({"frame": 7521});
        check.mark((0, 7521), &mut shot);
        assert_eq!(shot["environment"]["leftOutHere"][0]["class"], "gpu-memory");
        assert!(!check.hard);
        let mut later = json!({"frame": 7600});
        check.mark((0, 7600), &mut later);
        assert!(later.get("environment").is_none() && check.hard, "a later frame without its own passing cause is a real difference");
        let mut both = Check::default();
        both.left_here.entry((0, 1)).or_default().insert(("network".into(), "x".into()));
        both.left_there = both.left_here.clone();
        let mut same_cause = json!({});
        both.mark((0, 1), &mut same_cause);
        assert!(both.hard, "the same cause on both sides explains nothing");
        assert_eq!(differing_region(&[0; 16], &[0; 16], 2), None);
        assert_eq!(differing_region(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0], 2), Some([1, 1, 1, 1]));
    }

    /// A reference keeps its downloads; a replay checked against it starts from a copy of them, unless it measures downloads
    /// (timed), asks for a cold start or the switch is off
    #[test]
    fn only_an_exactness_check_starts_from_the_reference_store() {
        assert_eq!(store_plan(false, false, false, false, true), StorePlan::Seeded);
        assert_eq!(store_plan(false, false, true, false, true), StorePlan::Own("timed: downloads are what it measures"));
        assert_eq!(store_plan(false, true, false, false, true), StorePlan::Own("--no-seed"));
        assert_eq!(store_plan(false, false, false, true, true), StorePlan::Own("R_INTERFACE_REPLAY_SEED_STORE=0"));
        assert_eq!(store_plan(true, false, false, false, false), StorePlan::Kept);
        assert_eq!(store_plan(false, false, false, false, false), StorePlan::Own("no reference store"));
        let dir = std::env::temp_dir().join(format!("r-interface-store-test-{}", std::process::id()));
        let (from, to) = (dir.join("from"), dir.join("to"));
        std::fs::create_dir_all(from.join("assets")).unwrap();
        std::fs::write(from.join("assets").join("a"), b"12345").unwrap();
        std::fs::write(from.join("b"), b"123").unwrap();
        std::fs::create_dir_all(&to).unwrap();
        std::fs::write(to.join("stale"), b"x").unwrap();
        assert_eq!(copy_tree(&from, &to).unwrap(), 8);
        assert!(!to.join("stale").exists(), "the copy starts empty");
        assert_eq!(folder_bytes(&to), 8);
        assert_eq!(std::fs::read(from.join("assets").join("a")).unwrap(), b"12345", "the reference's is untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A replay pins the GPU memory budget; a frame where the system granted less than the pin counts as one that left
    /// something out for GPU memory, so a difference there is not proven either way
    #[test]
    fn a_frame_granted_less_than_the_pin_counts_as_a_passing_cause() {
        const MB: u64 = 1 << 20;
        let mut check = Check::default();
        check.take_vram(Some(r_object::render::gpu::Vram { usage: 4721 * MB, budget: 16376 * MB, granted: 5178 * MB }), (0, 7521));
        assert!(check.left.is_empty(), "nothing pinned, nothing counted");
        check.gpu.pin = Some("total".into());
        check.take_vram(Some(r_object::render::gpu::Vram { usage: 4000 * MB, budget: 16376 * MB, granted: 16376 * MB }), (0, 7500));
        // (a quiet GPU: Windows grants 15,293 of 16,061 MB, far above the 4 GB in use; not a passing cause)
        check.take_vram(Some(r_object::render::gpu::Vram { usage: 4000 * MB, budget: 16061 * MB, granted: 15293 * MB }), (0, 7510));
        assert!(!check.left_here.contains_key(&(0, 7510)));
        check.take_vram(Some(r_object::render::gpu::Vram { usage: 4721 * MB, budget: 16376 * MB, granted: 5178 * MB }), (0, 7521));
        assert_eq!((check.gpu.pinned_mb, check.gpu.lowest_granted_mb, check.gpu.frames_under), (16376, Some(5178), 1));
        let mut shot = json!({});
        check.mark((0, 7521), &mut shot);
        assert_eq!(shot["environment"]["leftOutHere"][0]["class"], "gpu-memory");
        let mut fine = json!({});
        check.mark((0, 7500), &mut fine);
        assert!(fine.get("environment").is_none());
    }

    #[test]
    fn the_options_parse_against() {
        let args = parse(&strings(&["p", "--against", "ref", "--to", "0:400"])).unwrap();
        assert_eq!(args.against, Some(PathBuf::from("ref")));
        assert!(parse(&strings(&["p", "--against"])).is_err());
    }

    #[test]
    fn the_options_parse() {
        let args = parse(&strings(&["p", "--frames", "12, 1:40", "--to", "1:90", "--time", "--out", "o"])).unwrap();
        assert_eq!(args.profile, PathBuf::from("p"));
        assert_eq!(args.frames, vec!["12".to_string(), "1:40".to_string()]);
        assert_eq!(args.to.as_deref(), Some("1:90"));
        assert!(args.time);
        assert!(parse(&strings(&["p", "--nope"])).is_err());
        assert!(parse(&strings(&["--time"])).is_err());
        assert!(parse(&strings(&["p", "q"])).is_err());
    }

    #[test]
    fn a_bare_frame_is_in_the_starting_place() {
        assert_eq!(parse_at("12", 2).unwrap(), (2, 12));
        assert_eq!(parse_at("0:40", 2).unwrap(), (0, 40));
        assert!(parse_at("x", 0).is_err());
    }

    /// 000923 on main: its GUI and camera stay the run's long after the bookkeeping fields first differ, and the summary
    /// says so field by field instead of one first difference
    #[test]
    fn the_fields_a_player_sees_are_named_apart_from_the_bookkeeping() {
        let mut check = Check::default();
        for (frame, time) in [(2922, 23.8), (4391, 49.0), (4428, 50.0)] {
            check.field("heap", (0, frame), time);
            check.field("output", (0, frame), time);
        }
        check.field("gui", (0, 4391), 49.0);
        check.field("gui", (0, 4428), 50.0);
        check.field("camera", (0, 4428), 50.0);
        let (fields, seen) = check.fields_summary();
        assert_eq!(seen["gui"], json!({"seg": 0, "frame": 4391, "time": 49.0}));
        assert_eq!(seen["shots"], Value::Null);
        assert_eq!(fields["heap"]["count"], 3);
        let summary = json!({"fields": fields});
        assert_eq!(fields_line(&summary), "seen: gui from place 0 frame 4391 (2), camera from place 0 frame 4428 (1), shots same; also heap (3), output (3)");
    }

    #[test]
    fn a_checkpoint_names_the_fields_that_differ() {
        let recorded = json!({"seg": 0, "frame": 10, "time": 0.5, "instances": 40, "gui": "ab"});
        assert!(differences(&recorded, &recorded.clone()).is_empty());
        let mut replayed = recorded.clone();
        replayed["instances"] = json!(41);
        replayed["gui"] = json!("ac");
        assert_eq!(differences(&recorded, &replayed), vec!["gui \"ab\" -> \"ac\"".to_string(), "instances 40 -> 41".to_string()]);
    }

    #[test]
    fn another_build_gets_the_same_arguments_but_exe() {
        let argv = strings(&["p", "--exe", "other.exe", "--time"]);
        let parsed = parse(&argv).unwrap();
        assert_eq!(parsed.exe, Some(PathBuf::from("other.exe")));
    }
}
