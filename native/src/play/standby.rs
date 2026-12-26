//! Zero-CPU / zero-VRAM pre-booted standby host (`r-interface play-standby`).
//!
//! Boots a place at `BELOW_NORMAL` priority through `fast_boot` (`N_boot`), captures Frame `N_boot`
//! GUI and pushes Frame `0..N_boot` into pure-CPU `r_object::scene::live::Live`, discovers the GPU
//! adapter (`GpuAdapter::find`, 0 `wgpu::Device`, <= 4 MiB VRAM), pre-reads the driver pipeline
//! cache bytes, runs `CpuPrewarm::build`, trims mimalloc + Win32 working set, and parks on
//! `WaitForMultipleObjects` (0.00% CPU) over:
//!   - an overlapped user-SID-DACL Named Pipe (`\\.\pipe\r-interface-play-standby-<sha16>`),
//!   - overlapped `ReadDirectoryChangesW` watchers on the project tree and app folder, and
//!   - `CreateMemoryResourceNotification(LowMemoryResourceNotification)` with a 1 s heartbeat
//!     checking free physical RAM (`R_INTERFACE_STANDBY_MIN_FREE_MB`, default 6144 MiB),
//!     free system commit (`R_INTERFACE_STANDBY_MIN_COMMIT_FREE_MB`, default 8192 MiB),
//!     60-minute TTL (`R_INTERFACE_STANDBY_TTL_SECS`, default 3600 s), and UTC date rollover.
//!
//! Kill switches:
//!   - `R_INTERFACE_PLAY_STANDBY=0` or `--no-standby`: disables standby completely.
//!   - `R_INTERFACE_STANDBY_MIN_FREE_MB=<N>`: low-RAM exit threshold in MiB (default 6144).
//!   - `R_INTERFACE_STANDBY_MIN_COMMIT_FREE_MB=<N>`: low system commit exit threshold in MiB (default 8192).
//!   - `R_INTERFACE_STANDBY_TTL_SECS=<N>`: max parked age before auto-reboot (default 3600).
//!   - `R_INTERFACE_STANDBY_NO_REPLENISH=1`: suppresses spawning a fresh standby on window exit.
//!
//! A start that may have an Open Cloud API key has no standby either (`standby_key::may_have_api_key`): a parked process is
//! never given the key, so it could not draw private assets.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::standby_key;
use super::{Options, ParkedPlay};

/// Maximum wake/control request line accepted over the Named Pipe (64 KiB).
const MAX_REQUEST_BYTES: usize = 64 * 1024;

/// Default minimum available physical RAM (MiB) required to keep a standby resident.
const DEFAULT_MIN_FREE_MB: u64 = 6144;

/// Default minimum available system commit (MiB, `ullAvailPageFile`) required to keep a standby resident.
/// Prevents standby from contributing to commit exhaustion (Windows OS error 1455) even when physical RAM is free.
const DEFAULT_MIN_COMMIT_FREE_MB: u64 = 8192;

/// Parked wait heartbeat interval (ms) for checking physical RAM, system commit, TTL, and UTC date
/// without cancelling the pending overlapped `ConnectNamedPipe`.
#[cfg(windows)]
const MEMORY_POLL_MS: u32 = 1_000;

/// Default maximum parked lifetime (seconds) before refreshing standby clocks (60 min).
const DEFAULT_TTL_SECS: u64 = 3600;

/// Whether the play standby host is enabled: not with `R_INTERFACE_PLAY_STANDBY=0`, nor when this process started with what may
/// be an Open Cloud API key (its variables have left the environment by now: download.rs).
pub fn enabled() -> bool {
    std::env::var("R_INTERFACE_PLAY_STANDBY").as_deref() != Ok("0") && !standby_key::may_have_api_key(&crate::download::variable_at_start)
}

/// Minimum free physical memory (MiB) below which standby exits cleanly.
pub fn min_free_mb() -> u64 {
    std::env::var("R_INTERFACE_STANDBY_MIN_FREE_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_MIN_FREE_MB)
}

/// Minimum free system commit (MiB) below which standby refuses to start or exits cleanly.
pub fn min_commit_free_mb() -> u64 {
    std::env::var("R_INTERFACE_STANDBY_MIN_COMMIT_FREE_MB")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_MIN_COMMIT_FREE_MB)
}

/// Maximum parked lifetime (seconds) before standby refreshes itself.
pub fn ttl_secs() -> u64 {
    std::env::var("R_INTERFACE_STANDBY_TTL_SECS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(DEFAULT_TTL_SECS)
}

/// Whether post-close auto-replenish is suppressed (`R_INTERFACE_STANDBY_NO_REPLENISH=1`).
pub fn replenish_suppressed() -> bool {
    std::env::var("R_INTERFACE_STANDBY_NO_REPLENISH").as_deref() == Ok("1")
}

/// Whether a wake request JSON line is valid and what command it asks for.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum PipeCommand {
    Ping,
    Stop,
    Wake(WakeRequest),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WakeRequest {
    pub boot_key: String,
    pub qpc: Option<i64>,
    pub log: Option<PathBuf>,
    pub session: bool,
    pub headless: bool,
    pub out: Option<PathBuf>,
    pub flags: Option<PathBuf>,
    pub fullscreen: Option<bool>,
    pub play_profile: Option<bool>,
}

/// Parses one JSON command line received over the standby Named Pipe.
pub(crate) fn parse_pipe_command(line: &str) -> Result<PipeCommand> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_REQUEST_BYTES {
        bail!("request empty or oversized");
    }
    let value: Value = serde_json::from_str(trimmed).context("malformed JSON request")?;
    let obj = value.as_object().context("request must be a JSON object")?;
    let cmd = obj.get("cmd").and_then(Value::as_str).context("missing cmd")?;
    match cmd {
        "ping" => Ok(PipeCommand::Ping),
        "stop" => Ok(PipeCommand::Stop),
        "wake" => {
            let boot_key = obj
                .get("boot_key")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .context("wake missing boot_key")?
                .to_string();
            let qpc = obj.get("qpc").and_then(Value::as_i64);
            let log = obj.get("log").and_then(Value::as_str).filter(|s| !s.is_empty()).map(PathBuf::from);
            let session = obj.get("session").and_then(Value::as_bool).unwrap_or(false);
            let headless = obj.get("headless").and_then(Value::as_bool).unwrap_or(false);
            let out = obj.get("out").and_then(Value::as_str).filter(|s| !s.is_empty()).map(PathBuf::from);
            let flags = obj.get("flags").and_then(Value::as_str).filter(|s| !s.is_empty()).map(PathBuf::from);
            let fullscreen = obj.get("fullscreen").and_then(Value::as_bool);
            let play_profile = obj.get("play_profile").and_then(Value::as_bool);
            Ok(PipeCommand::Wake(WakeRequest {
                boot_key,
                qpc,
                log,
                session,
                headless,
                out,
                flags,
                fullscreen,
                play_profile,
            }))
        }
        other => bail!("unknown standby command {other:?}"),
    }
}

/// Checks whether a relative path reported by `ReadDirectoryChangesW` in `app_dir` invalidates standby.
///
/// Logs, captures, profiles, and auto-update watch logs are ignored; config, binaries, boot pack,
/// snapshot, extras, and staged-update readiness markers invalidate immediately so auto-updates
/// and launcher swaps are never blocked by an idle standby.
pub(crate) fn app_dir_change_invalidates(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").trim_start_matches('/').to_ascii_lowercase();
    if norm.is_empty() {
        return false;
    }
    if norm.starts_with("logs/") || norm == "logs"
        || norm.starts_with("captures/") || norm == "captures"
        || norm.starts_with("profiles/") || norm == "profiles"
    {
        return false;
    }
    if norm == "update/watch.log" || norm == "update/log.txt" || norm == "update/prepare.lock" || norm == "update/swap.lock" {
        return false;
    }
    if norm == "update/preparing/.prepared" || norm.starts_with("staging/") || norm == "staging" {
        return true;
    }
    if norm.starts_with("update/") {
        return false;
    }
    true
}

/// Resolves the standby's app directory (`--standby-app`, or parent of `bin/`, or parent of `--project`, or cwd).
fn resolve_app_dir(options: &Options) -> PathBuf {
    if let Some(dir) = &options.standby_app {
        return dir.clone();
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(bin_dir) = exe.parent()
        && bin_dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("bin"))
        && let Some(app_dir) = bin_dir.parent()
        && app_dir.join("launch.json").is_file()
    {
        return app_dir.to_path_buf();
    }
    if let Some(project) = super::boot_pack_project_root(&options.engine)
        && let Some(parent) = project.parent()
        && parent.join("launch.json").is_file()
    {
        return parent.to_path_buf();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// Whether a window of `options` leaves a standby behind when it closes
fn leaves_standby(options: &Options) -> bool {
    enabled() && !options.no_standby && !options.session && !options.headless && !replenish_suppressed() && std::env::var("R_INTERFACE_PLAY_OFFSCREEN").as_deref() != Ok("1")
}

/// Spawns one detached low-priority `r-interface play-standby` process after a clean window close ([`leaves_standby`]).
pub fn maybe_replenish(options: &Options, original_argv: &[String]) {
    if !leaves_standby(options) {
        return;
    }
    let Ok(exe) = std::env::current_exe() else { return };
    let app_dir = resolve_app_dir(options);
    let mut args = vec!["play-standby".to_string()];
    let mut skip_next = false;
    for arg in original_argv {
        if skip_next {
            skip_next = false;
            continue;
        }
        if arg == "--session" || arg == "--headless" || arg == "--no-standby" {
            continue;
        }
        if arg == "--standby-app" || arg == "--standby-boot-key" {
            skip_next = true;
            continue;
        }
        args.push(arg.clone());
    }
    args.push("--standby-app".to_string());
    args.push(app_dir.to_string_lossy().into_owned());
    spawn_detached_standby(&exe, &app_dir, &args);
}

#[cfg(windows)]
fn spawn_detached_standby(exe: &Path, cwd: &Path, args: &[String]) {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    let _ = Command::new(exe)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS | BELOW_NORMAL_PRIORITY_CLASS)
        .spawn();
}

#[cfg(not(windows))]
fn spawn_detached_standby(_exe: &Path, _cwd: &Path, _args: &[String]) {}

/// `r-interface play-standby [play options] [--standby-app <dir>] [--standby-stop]` entry point.
pub fn cli(argv: &[String]) -> i32 {
    if argv.iter().any(|a| a == "--standby-stop" || a == "--stop") {
        let app_dir = argv
            .windows(2)
            .find(|w| w[0] == "--standby-app")
            .map(|w| PathBuf::from(&w[1]))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        match send_stop(&app_dir) {
            Ok(true) => {
                eprintln!("r-interface play-standby: stopped standby for {}", app_dir.display());
                return 0;
            }
            Ok(false) => {
                eprintln!("r-interface play-standby: no standby running for {}", app_dir.display());
                return 0;
            }
            Err(err) => {
                eprintln!("r-interface play-standby: stop failed: {err:#}");
                return 1;
            }
        }
    }
    let options = match Options::parse(argv) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("r-interface play-standby: {error:#}");
            return 2;
        }
    };
    if !enabled() || options.no_standby {
        return 0;
    }
    if super::play_stat_cache_enabled() {
        crate::engine::lua::modules::share_compiled_modules();
    }
    match run_standby(options, argv.to_vec(), true) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("r-interface play-standby: {error:#}");
            1
        }
    }
}

#[cfg(windows)]
fn mutex_name(app_dir: &Path) -> String {
    format!(r"Local\r-interface-play-standby-{}", standby_key::app_hash16(app_dir))
}

/// Sends `{"cmd":"stop"}` to any running standby for `app_dir`. Returns `Ok(true)` if one answered.
pub fn send_stop(app_dir: &Path) -> Result<bool> {
    #[cfg(windows)]
    {
        let pipe = standby_key::pipe_name(app_dir);
        win::send_stop_pipe(&pipe)
    }
    #[cfg(not(windows))]
    {
        let _ = app_dir;
        Ok(false)
    }
}

/// Runs the standby daemon lifecycle on Windows (no-op exit on non-Windows).
#[cfg(not(windows))]
fn run_standby(_options: Options, _original_argv: Vec<String>, _fast_exit: bool) -> Result<()> {
    Ok(())
}

#[cfg(test)]
thread_local! {
    /// How many places this thread began to boot parked
    static PARKS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Boots `options`' place parked for a window to wake: it downloads as a window's does, beside its frames from the wake on
/// (r-engine readies that before the place's scripts start, so here and not at the wake)
#[cfg(any(windows, test))]
fn park(options: &mut Options) -> Result<super::ParkedPlay> {
    #[cfg(test)]
    PARKS.with(|parks| parks.set(parks.get() + 1));
    options.fetches = super::fetch_log::window_plan();
    super::Play::open_standby(options)
}

#[cfg(windows)]
fn run_standby(mut options: Options, original_argv: Vec<String>, fast_exit: bool) -> Result<()> {
    let app_dir = resolve_app_dir(&options);
    let min_free = min_free_mb();
    let min_commit = min_commit_free_mb();
    if let Some((avail, avail_commit)) = win::available_memory_mb()
        && (avail < min_free || avail_commit < min_commit)
    {
        if super::boot_timings_enabled() {
            eprintln!("[boot] {{\"phase\":\"standby_skip\",\"reason\":\"low_memory\",\"avail_mb\":{avail},\"min_free_mb\":{min_free},\"avail_commit_mb\":{avail_commit},\"min_commit_mb\":{min_commit}}}");
        }
        return Ok(());
    }

    let mutex_name = mutex_name(&app_dir);
    let Some(mutex_guard) = win::acquire_single_instance_mutex(&mutex_name)? else {
        // Another standby for this app directory is already resident.
        return Ok(());
    };

    let exe_path = std::env::current_exe().unwrap_or_else(|_| app_dir.join("bin").join("r-interface.exe"));
    let boot_utc_date = standby_key::utc_date_ymd();
    let boot_key = options.standby_boot_key.clone().unwrap_or_else(|| {
        let mut full_args = Vec::with_capacity(original_argv.len() + 1);
        full_args.push("play-standby".to_string());
        full_args.extend(original_argv.iter().cloned());
        standby_key::compute_boot_key(&app_dir, &exe_path, &full_args, &boot_utc_date)
    });

    // Drop CPU + I/O priority while warming in the background so the owner never feels it.
    let bg_io = win::enter_background_warmup();
    let t_warm = Instant::now();
    let mut parked = park(&mut options)?;
    if bg_io {
        win::leave_background_io();
    }
    // Release boot scratch pages back to the OS on both the main thread and Rayon worker threads
    // (cross-thread frees from parallel prewarm/boot stay in Rayon thread-local mimalloc heaps until collected).
    rayon::broadcast(|_| crate::engine::alloc::collect());
    crate::engine::alloc::collect();
    if super::boot_timings_enabled() && let Some((priv_b, ws_b)) = crate::memtrace::process_bytes() {
        eprintln!(
            "[boot] {{\"phase\":\"standby_mem\",\"stage\":\"after_collect\",\"private_mb\":{:.2},\"ws_mb\":{:.2}}}",
            priv_b as f64 / (1024.0 * 1024.0),
            ws_b as f64 / (1024.0 * 1024.0)
        );
    }
    win::trim_working_set();
    if super::boot_timings_enabled() && let Some((priv_b, ws_b)) = crate::memtrace::process_bytes() {
        eprintln!(
            "[boot] {{\"phase\":\"standby_mem\",\"stage\":\"after_trim\",\"private_mb\":{:.2},\"ws_mb\":{:.2}}}",
            priv_b as f64 / (1024.0 * 1024.0),
            ws_b as f64 / (1024.0 * 1024.0)
        );
    }
    let warm_ms = t_warm.elapsed().as_secs_f64() * 1000.0;
    let mem_now = win::available_memory_mb();
    if super::boot_timings_enabled() {
        let (avail_mb, avail_commit_mb) = mem_now.unwrap_or((0, 0));
        eprintln!(
            "[boot] {{\"phase\":\"standby_parked\",\"warm_ms\":{warm_ms:.2},\"boot_key\":{},\"pid\":{},\"avail_mb\":{avail_mb},\"avail_commit_mb\":{avail_commit_mb}}}",
            serde_json::to_string(&boot_key).unwrap_or_else(|_| "\"?\"".into()),
            std::process::id(),
        );
    }

    // Re-check physical RAM and system commit headroom after warmup before parking.
    if let Some((avail, avail_commit)) = mem_now
        && (avail < min_free || avail_commit < min_commit)
    {
        return Ok(());
    }

    // Start zero-CPU directory watchers (project tree + app dir) and low-memory notification.
    let project_root = super::boot_pack_project_root(&options.engine);
    let mut project_watch = project_root.as_deref().and_then(|p| win::DirWatcher::new(p, true).ok());
    let mut app_watch = win::DirWatcher::new(&app_dir, true).ok();
    let low_mem = win::LowMemoryHandle::new().ok();

    let pipe_name = standby_key::pipe_name(&app_dir);
    let security = win::SecurityDescriptor::for_current_user()?;
    let ttl = Duration::from_secs(ttl_secs());
    let parked_at = Instant::now();

    let mut pipe = Some(win::PipeServer::create(&pipe_name, &security)?);
    let wake_decision = loop {
        // Check TTL / UTC date rollover / free RAM & system commit headroom before blocking again.
        if let Some((avail, avail_commit)) = win::available_memory_mb()
            && (avail < min_free || avail_commit < min_commit)
        {
            if super::boot_timings_enabled() {
                eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"low_mem_threshold\",\"avail_mb\":{avail},\"min_free_mb\":{min_free},\"avail_commit_mb\":{avail_commit},\"min_commit_mb\":{min_commit}}}");
            }
            break WaitOutcome::Exit;
        }
        if parked_at.elapsed() >= ttl || standby_key::utc_date_ymd() != boot_utc_date {
            if super::boot_timings_enabled() {
                eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"ttl_or_date\"}}");
            }
            break WaitOutcome::Refresh;
        }
        if project_watch.as_mut().is_some_and(|w| w.poll_dirty(|_| true)) {
            if super::boot_timings_enabled() {
                eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"proj_watch_poll\"}}");
            }
            break WaitOutcome::Exit;
        }
        if app_watch.as_mut().is_some_and(|w| w.poll_dirty(app_dir_change_invalidates)) {
            if super::boot_timings_enabled() {
                eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"app_watch_poll\"}}");
            }
            break WaitOutcome::Exit;
        }

        let pipe_ref = pipe.as_ref().expect("standby pipe live");
        let mut connect_evt = pipe_ref.begin_connect()?;
        let mut handles: Vec<win::Handle> = Vec::with_capacity(4);
        handles.push(connect_evt.raw());
        let proj_idx = project_watch.as_ref().map(|w| {
            let idx = handles.len();
            handles.push(w.event_raw());
            idx
        });
        let app_idx = app_watch.as_ref().map(|w| {
            let idx = handles.len();
            handles.push(w.event_raw());
            idx
        });
        let low_idx = low_mem.as_ref().map(|m| {
            let idx = handles.len();
            handles.push(m.raw());
            idx
        });

        enum PollStop {
            Signaled(usize),
            Exit,
            Refresh,
        }
        let poll = loop {
            let remaining_ms = ttl.saturating_sub(parked_at.elapsed()).as_millis().min(u128::from(MEMORY_POLL_MS)) as u32;
            let sig = win::wait_for_multiple(&handles, remaining_ms.max(1));
            if sig != win::WAIT_TIMEOUT {
                break PollStop::Signaled(sig);
            }
            if let Some((avail, avail_commit)) = win::available_memory_mb()
                && (avail < min_free || avail_commit < min_commit)
            {
                if super::boot_timings_enabled() {
                    eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"low_mem_threshold\",\"avail_mb\":{avail},\"min_free_mb\":{min_free},\"avail_commit_mb\":{avail_commit},\"min_commit_mb\":{min_commit}}}");
                }
                break PollStop::Exit;
            }
            if parked_at.elapsed() >= ttl || standby_key::utc_date_ymd() != boot_utc_date {
                if super::boot_timings_enabled() {
                    eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"ttl_or_date\"}}");
                }
                break PollStop::Refresh;
            }
        };
        let signaled = match poll {
            PollStop::Signaled(sig) => sig,
            PollStop::Exit => {
                connect_evt.cancel(pipe_ref);
                break WaitOutcome::Exit;
            }
            PollStop::Refresh => {
                connect_evt.cancel(pipe_ref);
                break WaitOutcome::Refresh;
            }
        };
        if low_idx.is_some_and(|i| signaled == i) {
            connect_evt.cancel(pipe_ref);
            if super::boot_timings_enabled() {
                let (avail_mb, avail_commit_mb) = win::available_memory_mb().unwrap_or((0, 0));
                eprintln!(
                    "[boot] {{\"phase\":\"standby_exit\",\"reason\":\"low_mem_os\",\"avail_mb\":{avail_mb},\"avail_commit_mb\":{avail_commit_mb}}}"
                );
            }
            break WaitOutcome::Exit;
        }
        if proj_idx.is_some_and(|i| signaled == i) {
            connect_evt.cancel(pipe_ref);
            if project_watch.as_mut().is_some_and(|w| w.consume_and_check(|_| true)) {
                if super::boot_timings_enabled() {
                    eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"proj_watch\"}}");
                }
                break WaitOutcome::Exit;
            }
            continue;
        }
        if app_idx.is_some_and(|i| signaled == i) {
            connect_evt.cancel(pipe_ref);
            if app_watch.as_mut().is_some_and(|w| w.consume_and_check(app_dir_change_invalidates)) {
                if super::boot_timings_enabled() {
                    eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"app_watch\"}}");
                }
                break WaitOutcome::Exit;
            }
            continue;
        }
        if signaled != 0 {
            connect_evt.cancel(pipe_ref);
            if super::boot_timings_enabled() {
                eprintln!("[boot] {{\"phase\":\"standby_exit\",\"reason\":\"wait_other\",\"signaled\":{signaled}}}");
            }
            break WaitOutcome::Exit;
        }

        // Pipe client connected!
        connect_evt.finish_connect(pipe_ref)?;
        let line = match pipe_ref.read_line_bounded(MAX_REQUEST_BYTES, 500) {
            Ok(line) => line,
            Err(_) => {
                pipe_ref.disconnect();
                continue;
            }
        };
        match parse_pipe_command(&line) {
            Err(err) => {
                let msg = json!({"status": "error", "message": format!("{err:#}")});
                let _ = pipe_ref.write_line(&msg.to_string());
                pipe_ref.disconnect();
            }
            Ok(PipeCommand::Ping) => {
                let msg = json!({
                    "status": "ready",
                    "pid": std::process::id(),
                    "boot_key": boot_key,
                    "age_s": parked_at.elapsed().as_secs(),
                });
                let _ = pipe_ref.write_line(&msg.to_string());
                pipe_ref.disconnect();
            }
            Ok(PipeCommand::Stop) => {
                let msg = json!({"status": "stopping", "pid": std::process::id()});
                let _ = pipe_ref.write_line(&msg.to_string());
                pipe_ref.disconnect();
                break WaitOutcome::Exit;
            }
            Ok(PipeCommand::Wake(req)) => {
                // Zero-race freshness check: verify boot_key, UTC date, TTL, and queued directory events.
                let dir_dirty = project_watch.as_mut().is_some_and(|w| w.poll_dirty(|_| true))
                    || app_watch.as_mut().is_some_and(|w| w.poll_dirty(app_dir_change_invalidates));
                let stale = req.boot_key != boot_key || dir_dirty || parked_at.elapsed() >= ttl || standby_key::utc_date_ymd() != boot_utc_date;
                if stale {
                    let msg = json!({"status": "stale", "pid": std::process::id()});
                    let _ = pipe_ref.write_line(&msg.to_string());
                    pipe_ref.disconnect();
                    break WaitOutcome::Exit;
                }
                // Match! Elevate priority immediately before replying.
                win::elevate_normal_priority();
                let msg = json!({"status": "awake", "pid": std::process::id()});
                let _ = pipe_ref.write_line(&msg.to_string());
                if req.session {
                    let duplex = pipe.take().expect("standby pipe live").into_duplex()?;
                    break WaitOutcome::Wake(req, Some(duplex));
                } else {
                    pipe_ref.disconnect();
                    break WaitOutcome::Wake(req, None);
                }
            }
        }
    };

    // Close pipe (unless moved into session duplex), watchers, low-memory handle, and mutex before proceeding.
    drop(pipe);
    drop(project_watch);
    drop(app_watch);
    drop(low_mem);
    drop(mutex_guard);

    match wake_decision {
        WaitOutcome::Exit => {
            if fast_exit {
                // Kernel handles (pipe, watchers, mutex) are closed above; exit directly so the OS
                // reclaims trimmed standby pages in < 5 ms without faulting them back in during teardown.
                use std::io::Write as _;
                let _ = std::io::stdout().flush();
                let _ = std::io::stderr().flush();
                std::process::exit(0);
            }
            Ok(())
        }
        WaitOutcome::Refresh => {
            // Re-boot fresh standby at background priority to keep clocks within the 60-min window.
            maybe_replenish(&options, &original_argv);
            if fast_exit {
                use std::io::Write as _;
                let _ = std::io::stdout().flush();
                let _ = std::io::stderr().flush();
                std::process::exit(0);
            }
            Ok(())
        }
        WaitOutcome::Wake(req, duplex) => {
            // Keep log file alive for the duration of the woken play session if redirected.
            let _log_guard = if !req.session {
                req.log.as_deref().and_then(|p| win::redirect_stdio_to_log(p).ok())
            } else {
                None
            };
            if let Some(qpc) = req.qpc {
                super::log_launch_to_main_qpc(qpc);
            }
            apply_wake_overrides(&mut parked, &req);
            let run_result = if req.headless {
                run_woken_headless(parked, duplex)
            } else {
                run_woken_window(parked, duplex, &original_argv)
            };
            super::stdio::set_reply_writer(None);
            run_result
        }
    }
}

#[cfg(windows)]
enum WaitOutcome {
    Exit,
    Refresh,
    Wake(WakeRequest, Option<win::PipeDuplex>),
}

#[cfg(windows)]
fn apply_wake_overrides(parked: &mut ParkedPlay, req: &WakeRequest) {
    if let Some(out) = &req.out {
        parked.options.out = out.clone();
    }
    if let Some(flags) = &req.flags {
        parked.options.flags = Some(flags.clone());
    }
    if let Some(fs) = req.fullscreen {
        parked.options.fullscreen = fs;
    }
    if let Some(pp) = req.play_profile {
        parked.options.play_profile = pp;
    }
    parked.options.session = req.session;
    parked.options.headless = req.headless;
}

#[cfg(windows)]
fn run_woken_headless(parked: ParkedPlay, duplex: Option<win::PipeDuplex>) -> Result<()> {
    let options = parked.options.clone();
    let mut play = parked.wake_headless()?;
    match duplex {
        Some((reader, writer)) => {
            super::stdio::set_reply_writer(Some(Box::new(writer)));
            let commands = super::stdio::reader_from(reader);
            super::stdio::serve_with_reader(&mut play, &options, None, commands)
        }
        None => super::stdio::serve(&mut play, &options, None),
    }
}

#[cfg(windows)]
fn run_woken_window(parked: ParkedPlay, duplex: Option<win::PipeDuplex>, original_argv: &[String]) -> Result<()> {
    let options = parked.options.clone();
    let session = match duplex {
        Some((reader, writer)) => {
            super::stdio::set_reply_writer(Some(Box::new(writer)));
            Some(super::stdio::reader_from(reader))
        }
        None => options.session.then(super::stdio::reader),
    };
    let result = super::window::run_from_standby(parked, session);
    if result.is_ok() {
        maybe_replenish(&options, original_argv);
    }
    result
}

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    use std::io::{self, Read, Write};
    use std::path::Path;
    use std::ptr;

    use anyhow::{Context, Result, bail};
    use windows_sys::Win32::{
        Foundation::{
            CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_ALREADY_EXISTS, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_BUSY,
            ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE, INVALID_HANDLE_VALUE, LocalFree, WAIT_OBJECT_0, WAIT_TIMEOUT as WAIT_TIMEOUT_RAW,
        },
        Security::SECURITY_ATTRIBUTES,
        Storage::FileSystem::{
            CreateFileW, FILE_APPEND_DATA, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_DIR_NAME,
            FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FlushFileBuffers, OPEN_ALWAYS,
            OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadDirectoryChangesW, ReadFile, WriteFile,
        },
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
            Threading::{
                BELOW_NORMAL_PRIORITY_CLASS, CreateEventW, CreateMutexW, GetCurrentProcess, GetPriorityClass, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_MODE_BACKGROUND_BEGIN,
                PROCESS_MODE_BACKGROUND_END, ResetEvent, SetPriorityClass, SetProcessWorkingSetSize, WaitForMultipleObjects, WaitForSingleObject,
            },
        },
    };

    pub(super) type Handle = HANDLE;
    pub(super) const WAIT_TIMEOUT: usize = usize::MAX;
    const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
    const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
    const PIPE_WAIT: u32 = 0x0000_0000;

    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER: u32 = 1;
    const SDDL_REVISION_1: u32 = 1;
    const LOW_MEMORY_RESOURCE_NOTIFICATION: i32 = 0;

    const STD_OUTPUT_HANDLE: u32 = 0xFFFF_FFF5;
    const STD_ERROR_HANDLE: u32 = 0xFFFF_FFF4;

    #[repr(C)]
    struct SidAndAttributes {
        sid: *const c_void,
        attributes: u32,
    }

    #[repr(C)]
    struct TokenUser {
        user: SidAndAttributes,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateMemoryResourceNotification(notification_type: i32) -> Handle;
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            max_instances: u32,
            out_buf_size: u32,
            in_buf_size: u32,
            default_timeout: u32,
            attrs: *const SECURITY_ATTRIBUTES,
        ) -> Handle;
        fn ConnectNamedPipe(pipe: Handle, overlapped: *mut OVERLAPPED) -> i32;
        fn DisconnectNamedPipe(pipe: Handle) -> i32;
        fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
        fn SetStdHandle(std_handle: u32, handle: Handle) -> i32;
        fn GetStdHandle(std_handle: u32) -> Handle;
    }

    // Signatures match `src/serve/token.rs` exactly so there are no clashing extern declarations.
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(process: Handle, access: u32, token: *mut Handle) -> i32;
        fn GetTokenInformation(token: Handle, class: u32, information: *mut c_void, length: u32, returned: *mut u32) -> i32;
        fn ConvertSidToStringSidW(sid: *const c_void, text: *mut *mut u16) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut *mut c_void, size: *mut u32) -> i32;
    }

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    fn zeroed_overlapped(event: Handle) -> OVERLAPPED {
        // SAFETY: Win32 OVERLAPPED is a plain-data C struct; zero-initialization is documented.
        let mut ov: OVERLAPPED = unsafe { std::mem::zeroed() };
        ov.hEvent = event;
        ov
    }

    /// RAII guard for a Win32 kernel `HANDLE`.
    pub(super) struct OwnedHandle(Handle);

    // SAFETY: Win32 kernel handles (pipes, files, events, mutexes) are process-wide and safe to move across threads.
    unsafe impl Send for OwnedHandle {}

    impl OwnedHandle {
        fn new(raw: Handle) -> Option<Self> {
            if raw.is_null() || raw == INVALID_HANDLE_VALUE { None } else { Some(Self(raw)) }
        }

        pub(super) fn raw(&self) -> Handle {
            self.0
        }
    }

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                // SAFETY: owned kernel handle created by Win32 API and not yet closed.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    /// RAII guard for a `LocalAlloc`-allocated Win32 pointer (`LocalFree` on drop).
    struct LocalPtr(*mut c_void);

    impl Drop for LocalPtr {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: pointer returned by ConvertSidToStringSidW / ConvertStringSecurityDescriptorToSecurityDescriptorW.
                unsafe {
                    LocalFree(self.0);
                }
            }
        }
    }

    /// Builds the SDDL string restricting access exclusively to the current user's SID.
    pub(crate) fn current_user_sddl() -> Result<String> {
        let mut token_raw: Handle = ptr::null_mut();
        // SAFETY: valid out-pointer; GetCurrentProcess() is the current process pseudo-handle.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token_raw) } == 0 {
            bail!("OpenProcessToken failed ({})", unsafe { GetLastError() });
        }
        let token = OwnedHandle::new(token_raw).context("OpenProcessToken returned null")?;
        let mut needed = 0u32;
        // SAFETY: querying required buffer size with null buffer is documented Win32 usage.
        unsafe {
            GetTokenInformation(token.raw(), TOKEN_USER, ptr::null_mut(), 0, &mut needed);
        }
        if needed == 0 || needed > 64 * 1024 {
            bail!("GetTokenInformation returned invalid size {needed}");
        }
        let mut buf = vec![0u8; needed as usize];
        // SAFETY: buf has exact `needed` bytes allocated for TOKEN_USER.
        if unsafe { GetTokenInformation(token.raw(), TOKEN_USER, buf.as_mut_ptr().cast(), needed, &mut needed) } == 0 {
            bail!("GetTokenInformation failed ({})", unsafe { GetLastError() });
        }
        if buf.len() < size_of::<TokenUser>() {
            bail!("TOKEN_USER buffer smaller than struct");
        }
        // SAFETY: buf is filled by GetTokenInformation(TokenUser) and large enough for TokenUser; read_unaligned avoids alignment assumptions.
        let token_user = unsafe { ptr::read_unaligned(buf.as_ptr().cast::<TokenUser>()) };
        let mut sid_ptr: *mut u16 = ptr::null_mut();
        // SAFETY: token_user.user.sid points into `buf` which is live; ConvertSidToStringSidW allocates a NUL-terminated UTF-16 string via LocalAlloc.
        if unsafe { ConvertSidToStringSidW(token_user.user.sid, &mut sid_ptr) } == 0 || sid_ptr.is_null() {
            bail!("ConvertSidToStringSidW failed ({})", unsafe { GetLastError() });
        }
        let _sid_guard = LocalPtr(sid_ptr.cast());
        let mut len = 0usize;
        // SAFETY: Win32 guarantees NUL-terminated UTF-16 SID string (< 256 chars).
        while len < 256 && unsafe { *sid_ptr.add(len) } != 0 {
            len += 1;
        }
        // SAFETY: bounded slice of UTF-16 units before the NUL terminator.
        let sid = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(sid_ptr, len) });
        if !sid.starts_with("S-1-") {
            bail!("unexpected user SID {sid:?}");
        }
        Ok(format!("D:(A;;GA;;;{sid})"))
    }

    /// Holds an OS-allocated `PSECURITY_DESCRIPTOR` restricted to the current user's SID.
    pub(super) struct SecurityDescriptor {
        _sd: LocalPtr,
        raw: *mut c_void,
    }

    impl SecurityDescriptor {
        pub(super) fn for_current_user() -> Result<Self> {
            let sddl = current_user_sddl()?;
            let wide = to_wide(&sddl);
            let mut sd: *mut c_void = ptr::null_mut();
            // SAFETY: wide is NUL-terminated UTF-16 SDDL; sd is a valid out-pointer freed via LocalFree.
            if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(wide.as_ptr(), SDDL_REVISION_1, &mut sd, ptr::null_mut()) } == 0 || sd.is_null() {
                bail!("ConvertStringSecurityDescriptorToSecurityDescriptorW failed ({})", unsafe { GetLastError() });
            }
            Ok(Self { _sd: LocalPtr(sd), raw: sd })
        }

        fn as_attrs(&self) -> SECURITY_ATTRIBUTES {
            SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: self.raw,
                bInheritHandle: 0,
            }
        }
    }

    pub(super) fn enter_background_warmup() -> bool {
        // SAFETY: GetCurrentProcess() is always valid; setting priority class has no memory preconditions.
        unsafe {
            let proc = GetCurrentProcess();
            // If an external governor already placed this process in IDLE_PRIORITY_CLASS, do not
            // raise it or stack PROCESS_MODE_BACKGROUND_BEGIN (which would evict pages during boot).
            if GetPriorityClass(proc) == IDLE_PRIORITY_CLASS {
                return false;
            }
            SetPriorityClass(proc, BELOW_NORMAL_PRIORITY_CLASS);
            if std::env::var("R_INTERFACE_STANDBY_BG_IO").as_deref() == Ok("0") {
                return false;
            }
            SetPriorityClass(proc, PROCESS_MODE_BACKGROUND_BEGIN) != 0
        }
    }

    pub(super) fn leave_background_io() {
        // SAFETY: ends background I/O mode entered above.
        unsafe {
            SetPriorityClass(GetCurrentProcess(), PROCESS_MODE_BACKGROUND_END);
        }
    }

    pub(super) fn elevate_normal_priority() {
        // SAFETY: restores normal CPU scheduling priority on wake.
        unsafe {
            SetPriorityClass(GetCurrentProcess(), NORMAL_PRIORITY_CLASS);
        }
    }

    pub(super) fn trim_working_set() {
        // SAFETY: passing (usize::MAX, usize::MAX) asks Windows to trim inactive working set pages safely.
        unsafe {
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
    }

    /// Returns `(available_physical_mb, available_commit_mb)` via `GlobalMemoryStatusEx`.
    pub(super) fn available_memory_mb() -> Option<(u64, u64)> {
        // SAFETY: MEMORYSTATUSEX is plain data; zeroing and setting dwLength is required by Win32.
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: status has valid dwLength and valid mutable pointer.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return None;
        }
        Some((status.ullAvailPhys / (1024 * 1024), status.ullAvailPageFile / (1024 * 1024)))
    }

    pub(super) fn acquire_single_instance_mutex(name: &str) -> Result<Option<OwnedHandle>> {
        let wide = to_wide(name);
        // SAFETY: wide is NUL-terminated UTF-16; null security attributes uses default process DACL.
        let raw = unsafe { CreateMutexW(ptr::null(), 0, wide.as_ptr()) };
        let err = unsafe { GetLastError() };
        let Some(handle) = OwnedHandle::new(raw) else {
            bail!("CreateMutexW failed ({err})");
        };
        if err == ERROR_ALREADY_EXISTS {
            return Ok(None);
        }
        Ok(Some(handle))
    }

    pub(super) struct LowMemoryHandle(OwnedHandle);

    impl LowMemoryHandle {
        pub(super) fn new() -> Result<Self> {
            // SAFETY: LowMemoryResourceNotification (0) is a documented enum value.
            let raw = unsafe { CreateMemoryResourceNotification(LOW_MEMORY_RESOURCE_NOTIFICATION) };
            let handle = OwnedHandle::new(raw).context("CreateMemoryResourceNotification failed")?;
            Ok(Self(handle))
        }

        pub(super) fn raw(&self) -> Handle {
            self.0.raw()
        }
    }

    pub(super) fn wait_for_multiple(handles: &[Handle], timeout_ms: u32) -> usize {
        if handles.is_empty() {
            return WAIT_TIMEOUT;
        }
        // SAFETY: handles slice holds `handles.len()` live waitable kernel handles.
        let res = unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, timeout_ms) };
        if res == WAIT_TIMEOUT_RAW {
            WAIT_TIMEOUT
        } else if let Some(idx) = res.checked_sub(WAIT_OBJECT_0)
            && (idx as usize) < handles.len()
        {
            idx as usize
        } else {
            usize::MAX - 1
        }
    }

    /// Zero-CPU overlapped `ReadDirectoryChangesW` watcher.
    pub(super) struct DirWatcher {
        dir: OwnedHandle,
        event: OwnedHandle,
        overlapped: Box<OVERLAPPED>,
        buf: Box<[u8; 16384]>,
        subtree: bool,
        armed: bool,
    }

    impl DirWatcher {
        pub(super) fn new(path: &Path, subtree: bool) -> Result<Self> {
            let wide = to_wide(&path.to_string_lossy());
            // SAFETY: opens directory handle for ReadDirectoryChangesW only.
            let raw_dir = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    FILE_LIST_DIRECTORY,
                    FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                    ptr::null(),
                    OPEN_EXISTING,
                    FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                    ptr::null_mut(),
                )
            };
            let dir = OwnedHandle::new(raw_dir).context("CreateFileW(dir) failed")?;
            // SAFETY: creates unnamed manual-reset event.
            let raw_evt = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            let event = OwnedHandle::new(raw_evt).context("CreateEventW(dir) failed")?;
            let overlapped = Box::new(zeroed_overlapped(event.raw()));
            let mut watcher = Self {
                dir,
                event,
                overlapped,
                buf: Box::new([0u8; 16384]),
                subtree,
                armed: false,
            };
            watcher.arm()?;
            Ok(watcher)
        }

        fn arm(&mut self) -> Result<()> {
            // SAFETY: event is live manual-reset event.
            unsafe {
                ResetEvent(self.event.raw());
            }
            *self.overlapped = zeroed_overlapped(self.event.raw());
            let filter = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
            // SAFETY: `self.buf` and `self.overlapped` are heap-pinned (`Box`) and live until `Drop` cancels I/O.
            let ok = unsafe {
                ReadDirectoryChangesW(
                    self.dir.raw(),
                    self.buf.as_mut_ptr().cast(),
                    self.buf.len() as u32,
                    i32::from(self.subtree),
                    filter,
                    ptr::null_mut(),
                    self.overlapped.as_mut(),
                    None,
                )
            };
            if ok == 0 {
                bail!("ReadDirectoryChangesW failed ({})", unsafe { GetLastError() });
            }
            self.armed = true;
            Ok(())
        }

        pub(super) fn event_raw(&self) -> Handle {
            self.event.raw()
        }

        pub(super) fn poll_dirty(&mut self, filter: fn(&str) -> bool) -> bool {
            if !self.armed {
                return true;
            }
            // SAFETY: non-blocking check on live event handle.
            if unsafe { WaitForSingleObject(self.event.raw(), 0) } != WAIT_OBJECT_0 {
                return false;
            }
            self.consume_and_check(filter)
        }

        pub(super) fn consume_and_check(&mut self, filter: fn(&str) -> bool) -> bool {
            let mut transferred = 0u32;
            // SAFETY: overlapped completed; querying bytes written into `self.buf`.
            let ok = unsafe { GetOverlappedResult(self.dir.raw(), self.overlapped.as_ref(), &mut transferred, 0) };
            self.armed = false;
            if ok == 0 {
                return true;
            }
            // Buffer overflow (transferred == 0) conservatively invalidates standby.
            if transferred == 0 {
                return true;
            }
            let total = (transferred as usize).min(self.buf.len());
            let mut dirty = false;
            let mut offset = 0usize;
            while offset + 12 <= total {
                let next = u32::from_le_bytes([self.buf[offset], self.buf[offset + 1], self.buf[offset + 2], self.buf[offset + 3]]) as usize;
                let name_bytes = u32::from_le_bytes([self.buf[offset + 8], self.buf[offset + 9], self.buf[offset + 10], self.buf[offset + 11]]) as usize;
                let name_start = offset + 12;
                let name_end = name_start.saturating_add(name_bytes).min(total);
                let units = (name_end - name_start) / 2;
                let mut utf16 = Vec::with_capacity(units);
                for i in 0..units {
                    let lo = self.buf[name_start + i * 2];
                    let hi = self.buf[name_start + i * 2 + 1];
                    utf16.push(u16::from_le_bytes([lo, hi]));
                }
                let rel = String::from_utf16_lossy(&utf16);
                if filter(&rel) {
                    dirty = true;
                    break;
                }
                if next == 0 || offset.saturating_add(next) <= offset {
                    break;
                }
                offset += next;
            }
            if !dirty {
                let _ = self.arm();
            }
            dirty
        }
    }

    impl Drop for DirWatcher {
        fn drop(&mut self) {
            if self.armed {
                // SAFETY: cancel pending overlapped ReadDirectoryChangesW and wait for kernel to finish touching self.buf before deallocating Box.
                unsafe {
                    CancelIoEx(self.dir.raw(), self.overlapped.as_ref());
                    let mut dummy = 0u32;
                    GetOverlappedResult(self.dir.raw(), self.overlapped.as_ref(), &mut dummy, 1);
                }
            }
        }
    }

    pub(super) struct PipeConnectEvent {
        event: OwnedHandle,
        overlapped: Box<OVERLAPPED>,
        already_connected: bool,
    }

    impl PipeConnectEvent {
        pub(super) fn raw(&self) -> Handle {
            self.event.raw()
        }

        pub(super) fn finish_connect(&mut self, pipe: &PipeServer) -> Result<()> {
            if self.already_connected {
                return Ok(());
            }
            let mut dummy = 0u32;
            // SAFETY: event was signaled for this pipe's ConnectNamedPipe overlapped operation.
            if unsafe { GetOverlappedResult(pipe.handle.raw(), self.overlapped.as_ref(), &mut dummy, 1) } == 0 {
                bail!("GetOverlappedResult(ConnectNamedPipe) failed ({})", unsafe { GetLastError() });
            }
            Ok(())
        }

        pub(super) fn cancel(self, pipe: &PipeServer) {
            if self.already_connected {
                pipe.disconnect();
                return;
            }
            // SAFETY: cancels the pending overlapped ConnectNamedPipe and waits for kernel completion
            // before `self.overlapped` drops; disconnects if a client raced and connected before cancel.
            let connected = unsafe {
                CancelIoEx(pipe.handle.raw(), self.overlapped.as_ref());
                let mut dummy = 0u32;
                GetOverlappedResult(pipe.handle.raw(), self.overlapped.as_ref(), &mut dummy, 1) != 0
            };
            if connected {
                pipe.disconnect();
            }
        }
    }

    pub(super) struct PipeServer {
        handle: OwnedHandle,
    }

    pub(super) type PipeDuplex = (PipeReader, PipeWriter);

    pub(super) struct PipeReader {
        handle: OwnedHandle,
        event: OwnedHandle,
    }

    pub(super) struct PipeWriter {
        handle: OwnedHandle,
        event: OwnedHandle,
    }

    impl Read for PipeReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            // SAFETY: overlapped ReadFile on live duplex pipe handle, waited synchronously before returning.
            unsafe {
                ResetEvent(self.event.raw());
                let mut ov = zeroed_overlapped(self.event.raw());
                let mut got = 0u32;
                let ok = ReadFile(self.handle.raw(), buf.as_mut_ptr(), buf.len().min(u32::MAX as usize) as u32, &mut got, &mut ov);
                if ok != 0 {
                    return Ok(got as usize);
                }
                let err = GetLastError();
                if err == ERROR_BROKEN_PIPE || err == ERROR_NO_DATA {
                    return Ok(0);
                }
                if err != ERROR_IO_PENDING {
                    return Err(io::Error::from_raw_os_error(err as i32));
                }
                if GetOverlappedResult(self.handle.raw(), &ov, &mut got, 1) == 0 {
                    let err2 = GetLastError();
                    if err2 == ERROR_BROKEN_PIPE || err2 == ERROR_NO_DATA {
                        return Ok(0);
                    }
                    return Err(io::Error::from_raw_os_error(err2 as i32));
                }
                Ok(got as usize)
            }
        }
    }

    impl Write for PipeWriter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            // SAFETY: overlapped WriteFile on live duplex pipe handle, waited synchronously before returning.
            unsafe {
                ResetEvent(self.event.raw());
                let mut ov = zeroed_overlapped(self.event.raw());
                let mut put = 0u32;
                let ok = WriteFile(self.handle.raw(), buf.as_ptr(), buf.len().min(u32::MAX as usize) as u32, &mut put, &mut ov);
                if ok != 0 {
                    return Ok(put as usize);
                }
                let err = GetLastError();
                if err != ERROR_IO_PENDING {
                    return Err(io::Error::from_raw_os_error(err as i32));
                }
                if GetOverlappedResult(self.handle.raw(), &ov, &mut put, 1) == 0 {
                    return Err(io::Error::from_raw_os_error(GetLastError() as i32));
                }
                Ok(put as usize)
            }
        }

        fn flush(&mut self) -> io::Result<()> {
            // SAFETY: live pipe handle.
            unsafe {
                FlushFileBuffers(self.handle.raw());
            }
            Ok(())
        }
    }

    impl PipeServer {
        pub(super) fn create(name: &str, security: &SecurityDescriptor) -> Result<Self> {
            let wide = to_wide(name);
            let attrs = security.as_attrs();
            // SAFETY: user-SID-restricted SECURITY_ATTRIBUTES + FIRST_PIPE_INSTANCE prevents pipe squatting.
            let raw = unsafe {
                CreateNamedPipeW(
                    wide.as_ptr(),
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                    1,
                    65536,
                    65536,
                    0,
                    &attrs,
                )
            };
            let handle = OwnedHandle::new(raw).with_context(|| format!("CreateNamedPipeW({name}) failed ({})", unsafe { GetLastError() }))?;
            Ok(Self { handle })
        }

        pub(super) fn begin_connect(&self) -> Result<PipeConnectEvent> {
            // SAFETY: creates unnamed manual-reset event.
            let raw_evt = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            let event = OwnedHandle::new(raw_evt).context("CreateEventW(pipe) failed")?;
            let mut overlapped = Box::new(zeroed_overlapped(event.raw()));
            // SAFETY: `overlapped` is heap-allocated and returned inside PipeConnectEvent which outlives the wait.
            let ok = unsafe { ConnectNamedPipe(self.handle.raw(), overlapped.as_mut()) };
            if ok != 0 {
                return Ok(PipeConnectEvent { event, overlapped, already_connected: true });
            }
            let err = unsafe { GetLastError() };
            if err == ERROR_PIPE_CONNECTED {
                let sig_raw = unsafe { CreateEventW(ptr::null(), 1, 1, ptr::null()) };
                let sig = OwnedHandle::new(sig_raw).context("CreateEventW(signaled) failed")?;
                return Ok(PipeConnectEvent { event: sig, overlapped, already_connected: true });
            }
            if err == ERROR_IO_PENDING {
                return Ok(PipeConnectEvent { event, overlapped, already_connected: false });
            }
            bail!("ConnectNamedPipe failed ({err})");
        }

        pub(super) fn read_line_bounded(&self, max_bytes: usize, timeout_ms: u32) -> Result<String> {
            let raw_evt = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            let event = OwnedHandle::new(raw_evt).context("CreateEventW(read) failed")?;
            let mut out = Vec::with_capacity(512);
            let mut chunk = [0u8; 1024];
            let deadline = std::time::Instant::now() + std::time::Duration::from_millis(u64::from(timeout_ms));
            while out.len() < max_bytes {
                let remaining = deadline.saturating_duration_since(std::time::Instant::now()).as_millis() as u32;
                if remaining == 0 {
                    bail!("pipe read timed out");
                }
                let take = chunk.len().min(max_bytes - out.len()) as u32;
                // SAFETY: overlapped ReadFile on live pipe handle; cancelled cleanly if timeout fires.
                unsafe {
                    ResetEvent(event.raw());
                    let mut ov = zeroed_overlapped(event.raw());
                    let mut got = 0u32;
                    let ok = ReadFile(self.handle.raw(), chunk.as_mut_ptr(), take, &mut got, &mut ov);
                    if ok == 0 {
                        let err = GetLastError();
                        if err == ERROR_IO_PENDING {
                            let w = WaitForSingleObject(event.raw(), remaining);
                            if w != WAIT_OBJECT_0 {
                                CancelIoEx(self.handle.raw(), &ov);
                                let mut dummy = 0u32;
                                GetOverlappedResult(self.handle.raw(), &ov, &mut dummy, 1);
                                bail!("pipe read timed out");
                            }
                            if GetOverlappedResult(self.handle.raw(), &ov, &mut got, 0) == 0 {
                                bail!("pipe read error ({})", GetLastError());
                            }
                        } else if err == ERROR_BROKEN_PIPE || err == ERROR_NO_DATA {
                            break;
                        } else {
                            bail!("ReadFile failed ({err})");
                        }
                    }
                    if got == 0 {
                        break;
                    }
                    out.extend_from_slice(&chunk[..got as usize]);
                    if out.contains(&b'\n') {
                        break;
                    }
                }
            }
            let end = out.iter().position(|&b| b == b'\n').unwrap_or(out.len());
            Ok(String::from_utf8_lossy(&out[..end]).into_owned())
        }

        pub(super) fn write_line(&self, line: &str) -> Result<()> {
            let mut bytes = Vec::with_capacity(line.len() + 1);
            bytes.extend_from_slice(line.as_bytes());
            bytes.push(b'\n');
            let raw_evt = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            let event = OwnedHandle::new(raw_evt).context("CreateEventW(write) failed")?;
            // SAFETY: overlapped WriteFile waited up to 1s; cancelled if client disappeared.
            unsafe {
                let mut ov = zeroed_overlapped(event.raw());
                let mut put = 0u32;
                let ok = WriteFile(self.handle.raw(), bytes.as_ptr(), bytes.len() as u32, &mut put, &mut ov);
                if ok == 0 {
                    let err = GetLastError();
                    if err == ERROR_IO_PENDING {
                        let w = WaitForSingleObject(event.raw(), 1000);
                        if w != WAIT_OBJECT_0 {
                            CancelIoEx(self.handle.raw(), &ov);
                            let mut dummy = 0u32;
                            GetOverlappedResult(self.handle.raw(), &ov, &mut dummy, 1);
                            bail!("pipe write timed out");
                        }
                        if GetOverlappedResult(self.handle.raw(), &ov, &mut put, 0) == 0 {
                            bail!("pipe write failed ({})", GetLastError());
                        }
                    } else {
                        bail!("WriteFile failed ({err})");
                    }
                }
                FlushFileBuffers(self.handle.raw());
            }
            Ok(())
        }

        pub(super) fn disconnect(&self) {
            // SAFETY: disconnects current client so the same pipe instance can accept the next connection.
            unsafe {
                DisconnectNamedPipe(self.handle.raw());
            }
        }

        pub(super) fn into_duplex(self) -> Result<PipeDuplex> {
            let proc = unsafe { GetCurrentProcess() };
            let mut dup_raw: Handle = ptr::null_mut();
            // SAFETY: duplicates our live pipe handle so reader and writer own independent handles.
            if unsafe { DuplicateHandle(proc, self.handle.raw(), proc, &mut dup_raw, 0, 0, DUPLICATE_SAME_ACCESS) } == 0 {
                bail!("DuplicateHandle(pipe) failed ({})", unsafe { GetLastError() });
            }
            let write_handle = OwnedHandle::new(dup_raw).context("DuplicateHandle returned null")?;
            let read_evt = OwnedHandle::new(unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) }).context("CreateEventW(r)")?;
            let write_evt = OwnedHandle::new(unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) }).context("CreateEventW(w)")?;
            Ok((
                PipeReader { handle: self.handle, event: read_evt },
                PipeWriter { handle: write_handle, event: write_evt },
            ))
        }
    }

    /// Sends a single JSON request line to a running standby pipe and returns its reply line (or None if no server).
    pub(super) fn client_request(pipe_name: &str, request_line: &str, timeout_ms: u32) -> Result<Option<String>> {
        let wide = to_wide(pipe_name);
        let mut handle_raw = INVALID_HANDLE_VALUE;
        for attempt in 0..2 {
            // SAFETY: opens client end of local Named Pipe.
            handle_raw = unsafe {
                CreateFileW(
                    wide.as_ptr(),
                    GENERIC_READ | GENERIC_WRITE,
                    0,
                    ptr::null(),
                    OPEN_EXISTING,
                    0,
                    ptr::null_mut(),
                )
            };
            if handle_raw != INVALID_HANDLE_VALUE && !handle_raw.is_null() {
                break;
            }
            let err = unsafe { GetLastError() };
            if err == ERROR_FILE_NOT_FOUND {
                return Ok(None);
            }
            if err == ERROR_PIPE_BUSY && attempt == 0 {
                // SAFETY: waits at most `timeout_ms` for the pipe instance to become available.
                if unsafe { WaitNamedPipeW(wide.as_ptr(), timeout_ms) } == 0 {
                    return Ok(None);
                }
                continue;
            }
            return Ok(None);
        }
        let Some(handle) = OwnedHandle::new(handle_raw) else {
            return Ok(None);
        };
        let mut payload = Vec::with_capacity(request_line.len() + 1);
        payload.extend_from_slice(request_line.as_bytes());
        payload.push(b'\n');
        let mut written = 0u32;
        // SAFETY: synchronous WriteFile on blocking client pipe handle.
        if unsafe { WriteFile(handle.raw(), payload.as_ptr(), payload.len() as u32, &mut written, ptr::null_mut()) } == 0 {
            bail!("client WriteFile failed ({})", unsafe { GetLastError() });
        }
        let mut out = Vec::with_capacity(256);
        let mut chunk = [0u8; 512];
        while out.len() < super::MAX_REQUEST_BYTES {
            let mut got = 0u32;
            // SAFETY: synchronous ReadFile on blocking client pipe handle.
            let ok = unsafe { ReadFile(handle.raw(), chunk.as_mut_ptr(), chunk.len() as u32, &mut got, ptr::null_mut()) };
            if ok == 0 || got == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..got as usize]);
            if out.contains(&b'\n') {
                break;
            }
        }
        let end = out.iter().position(|&b| b == b'\n').unwrap_or(out.len());
        Ok(Some(String::from_utf8_lossy(&out[..end]).into_owned()))
    }

    pub(super) fn send_stop_pipe(pipe_name: &str) -> Result<bool> {
        Ok(client_request(pipe_name, "{\"cmd\":\"stop\"}", 50)?.is_some())
    }

    /// Redirects Win32 `STD_OUTPUT_HANDLE` and `STD_ERROR_HANDLE` to append to `log_path`, restoring on drop.
    pub(super) struct StdioLogGuard {
        prev_out: Handle,
        prev_err: Handle,
        _file: OwnedHandle,
    }

    impl Drop for StdioLogGuard {
        fn drop(&mut self) {
            // SAFETY: restores original standard handles saved before redirection.
            unsafe {
                SetStdHandle(STD_OUTPUT_HANDLE, self.prev_out);
                SetStdHandle(STD_ERROR_HANDLE, self.prev_err);
            }
        }
    }

    pub(super) fn redirect_stdio_to_log(log_path: &Path) -> Result<StdioLogGuard> {
        if let Some(parent) = log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let wide = to_wide(&log_path.to_string_lossy());
        // SAFETY: opens log file with FILE_APPEND_DATA + shared read/write so launcher & engine share cleanly.
        let raw = unsafe {
            CreateFileW(
                wide.as_ptr(),
                FILE_APPEND_DATA,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                ptr::null(),
                OPEN_ALWAYS,
                0,
                ptr::null_mut(),
            )
        };
        let file = OwnedHandle::new(raw).with_context(|| format!("CreateFileW({}) failed", log_path.display()))?;
        // SAFETY: reads and swaps current process standard handles; StdioLogGuard keeps `file` alive and restores on drop.
        let (prev_out, prev_err) = unsafe {
            let po = GetStdHandle(STD_OUTPUT_HANDLE);
            let pe = GetStdHandle(STD_ERROR_HANDLE);
            SetStdHandle(STD_OUTPUT_HANDLE, file.raw());
            SetStdHandle(STD_ERROR_HANDLE, file.raw());
            (po, pe)
        };
        Ok(StdioLogGuard { prev_out, prev_err, _file: file })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With an API key, from its variable or the file's, a window leaves no standby behind and `play-standby` parks nothing
    #[test]
    fn a_start_with_an_api_key_has_no_standby() {
        crate::download::key_handover::started_with_a_key("play::standby::tests::a_start_with_an_api_key_has_no_standby", |folder| {
            assert!(!leaves_standby(&Options::default()));
            // (it would fail on the missing project)
            let missing = folder.join("no-project").to_string_lossy().into_owned();
            assert_eq!(cli(&["--project".to_string(), missing]), 0);
        });
    }

    #[test]
    fn a_start_without_an_api_key_leaves_a_standby_as_before() {
        crate::download::key_handover::started_without_a_key("play::standby::tests::a_start_without_an_api_key_leaves_a_standby_as_before", |_| {
            assert!(enabled() && leaves_standby(&Options::default()));
            for options in [Options { no_standby: true, ..Default::default() }, Options { session: true, ..Default::default() }, Options { headless: true, ..Default::default() }] {
                assert!(!leaves_standby(&options));
            }
        });
    }

    #[test]
    fn app_dir_change_filter_ignores_logs_and_flags_updates() {
        assert!(!app_dir_change_invalidates("logs\\last-run.log"));
        assert!(!app_dir_change_invalidates("captures\\flags\\f1\\bundle.json"));
        assert!(!app_dir_change_invalidates("profiles\\20261213\\frames.jsonl"));
        assert!(!app_dir_change_invalidates("update\\watch.log"));
        assert!(!app_dir_change_invalidates("update\\log.txt"));
        assert!(app_dir_change_invalidates("options.txt"));
        assert!(app_dir_change_invalidates("launch.json"));
        assert!(app_dir_change_invalidates("boot.rurboot"));
        assert!(app_dir_change_invalidates("lobby-world.rbxl"));
        assert!(app_dir_change_invalidates("bin\\r-interface.exe"));
        assert!(app_dir_change_invalidates("staging\\READY"));
        assert!(app_dir_change_invalidates("update\\preparing\\.prepared"));
    }

    static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[test]
    fn standby_exits_cleanly_under_low_memory() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Verify low-memory threshold parsing and immediate exit when threshold exceeds system RAM.
        let prev = std::env::var_os("R_INTERFACE_STANDBY_MIN_FREE_MB");
        // SAFETY: serialized via ENV_LOCK; restores env var immediately.
        unsafe {
            std::env::set_var("R_INTERFACE_STANDBY_MIN_FREE_MB", "99999999");
        }
        assert_eq!(min_free_mb(), 99_999_999);
        let dir = crate::test_dirs::unique("standby-lowmem");
        let opts = Options {
            standby_app: Some(dir.clone()),
            ..Default::default()
        };
        let parks = PARKS.with(std::cell::Cell::get);
        let res = run_standby(opts, Vec::new(), false);
        match prev {
            Some(v) => unsafe { std::env::set_var("R_INTERFACE_STANDBY_MIN_FREE_MB", v) },
            None => unsafe { std::env::remove_var("R_INTERFACE_STANDBY_MIN_FREE_MB") },
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(res.is_ok(), "low-memory standby must exit cleanly: {res:?}");
        assert_eq!(PARKS.with(std::cell::Cell::get), parks, "low-memory standby must exit before it boots its place");
    }

    #[test]
    fn standby_exits_cleanly_under_low_commit() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Verify commit-headroom threshold parsing and immediate clean exit when ullAvailPageFile < threshold.
        let prev = std::env::var_os("R_INTERFACE_STANDBY_MIN_COMMIT_FREE_MB");
        // SAFETY: serialized via ENV_LOCK; restores env var immediately.
        unsafe {
            std::env::set_var("R_INTERFACE_STANDBY_MIN_COMMIT_FREE_MB", "99999999");
        }
        assert_eq!(min_commit_free_mb(), 99_999_999);
        let dir = crate::test_dirs::unique("standby-lowcommit");
        let opts = Options {
            standby_app: Some(dir.clone()),
            ..Default::default()
        };
        let parks = PARKS.with(std::cell::Cell::get);
        let res = run_standby(opts, Vec::new(), false);
        match prev {
            Some(v) => unsafe { std::env::set_var("R_INTERFACE_STANDBY_MIN_COMMIT_FREE_MB", v) },
            None => unsafe { std::env::remove_var("R_INTERFACE_STANDBY_MIN_COMMIT_FREE_MB") },
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(res.is_ok(), "low-commit standby must exit cleanly: {res:?}");
        assert_eq!(PARKS.with(std::cell::Cell::get), parks, "low-commit standby must exit before it boots its place");
    }

    #[cfg(windows)]
    #[test]
    fn standby_pipe_dacl_rejects_other_users_and_malformed_json() {
        // 1. Verify SDDL grants access exclusively to the current user SID (no Everyone/Users/Authenticated Users ACEs).
        let sddl = win::current_user_sddl().expect("current user SDDL");
        assert!(sddl.starts_with("D:(A;;GA;;;S-1-"), "unexpected SDDL: {sddl}");
        assert!(!sddl.contains("WD") && !sddl.contains("BU") && !sddl.contains("AU"), "SDDL must not allow other users: {sddl}");

        // 2. Verify parser rejects malformed JSON, oversized payloads, missing boot_key, and unknown cmds.
        assert!(parse_pipe_command("").is_err());
        assert!(parse_pipe_command("{not json").is_err());
        assert!(parse_pipe_command("[]").is_err());
        assert!(parse_pipe_command("{\"cmd\":\"wake\"}").is_err());
        assert!(parse_pipe_command("{\"cmd\":\"drop_tables\"}").is_err());

        // 3. Round-trip over a real DACL-protected Named Pipe: malformed JSON -> error reply, ping -> ready, stop -> stopping.
        let dir = crate::test_dirs::unique("standby-pipe-dacl");
        let pipe_name = standby_key::pipe_name(&dir);
        let pipe_for_thread = pipe_name.clone();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let server = std::thread::spawn(move || -> Result<()> {
            let sd = win::SecurityDescriptor::for_current_user()?;
            let srv = win::PipeServer::create(&pipe_for_thread, &sd)?;
            let _ = ready_tx.send(());
            for _ in 0..3 {
                let mut evt = srv.begin_connect()?;
                assert_eq!(win::wait_for_multiple(&[evt.raw()], 5000), 0);
                evt.finish_connect(&srv)?;
                let line = srv.read_line_bounded(MAX_REQUEST_BYTES, 1000)?;
                let reply = match parse_pipe_command(&line) {
                    Err(e) => json!({"status": "error", "message": format!("{e:#}")}),
                    Ok(PipeCommand::Ping) => json!({"status": "ready", "boot_key": "k1"}),
                    Ok(PipeCommand::Stop) => json!({"status": "stopping"}),
                    Ok(PipeCommand::Wake(_)) => json!({"status": "stale"}),
                };
                srv.write_line(&reply.to_string())?;
                srv.disconnect();
            }
            Ok(())
        });
        ready_rx.recv().unwrap();

        let bad = win::client_request(&pipe_name, "{broken json", 1000).unwrap().expect("error reply");
        let bad_v: Value = serde_json::from_str(&bad).unwrap();
        assert_eq!(bad_v["status"], "error");

        let ping = win::client_request(&pipe_name, "{\"cmd\":\"ping\"}", 1000).unwrap().expect("ping reply");
        let ping_v: Value = serde_json::from_str(&ping).unwrap();
        assert_eq!(ping_v["status"], "ready");

        let stop = win::client_request(&pipe_name, "{\"cmd\":\"stop\"}", 1000).unwrap().expect("stop reply");
        let stop_v: Value = serde_json::from_str(&stop).unwrap();
        assert_eq!(stop_v["status"], "stopping");

        server.join().unwrap().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn standby_wake_matches_cold_boot_byte_for_byte() {
        let dir = crate::test_dirs::unique("standby-wake-parity");
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(
            dir.join("default.project.json"),
            r#"{"name":"StandbyParity","tree":{"$className":"DataModel","Workspace":{"$className":"Workspace","Floor":{"$className":"Part","Size":[16,1,16],"Position":[0,-2,0],"Anchored":true}},"StarterPlayer":{"$className":"StarterPlayer","StarterPlayerScripts":{"$className":"StarterPlayerScripts","Boot":{"$path":"src/Boot.client.luau"}}}}}"#,
        )
        .unwrap();
        std::fs::write(
            src.join("Boot.client.luau"),
            r#"
local Players = game:GetService("Players")
local RunService = game:GetService("RunService")
local player = Players.LocalPlayer
local gui = Instance.new("ScreenGui")
gui.Name = "ParityHud"
local label = Instance.new("TextLabel")
label.Name = "Counter"
label.Size = UDim2.fromOffset(200, 40)
label.Position = UDim2.fromOffset(20, 20)
label.BackgroundColor3 = Color3.fromRGB(24, 32, 48)
label.TextColor3 = Color3.fromRGB(240, 244, 250)
label.Text = "0"
label.Parent = gui
gui.Parent = player:WaitForChild("PlayerGui")
local n = 0
RunService.Heartbeat:Connect(function()
    n += 1
    label.Text = tostring(n)
end)
"#,
        )
        .unwrap();
        let ready_file = dir.join("ready.luau");
        std::fs::write(&ready_file, "return game:GetService('Players').LocalPlayer.PlayerGui:FindFirstChild('ParityHud') ~= nil").unwrap();

        let argv = vec![
            dir.to_string_lossy().into_owned(),
            "--viewport".to_string(),
            "320x240".to_string(),
            "--boot-frames".to_string(),
            "3".to_string(),
            "--boot-ready".to_string(),
            ready_file.to_string_lossy().into_owned(),
            "--offline".to_string(),
        ];
        let opts = Options::parse(&argv).expect("parse options");

        // Arm A: Cold Play::open_parallel
        let mut cold = super::super::Play::open_parallel(&opts).expect("cold open");
        for _ in 0..10 {
            cold.step(1.0 / 60.0, false).expect("cold step");
        }
        let cold_eval = cold.eval("client", "return game:GetService('Players').LocalPlayer.PlayerGui.ParityHud.Counter.Text").expect("cold eval");
        let cold_work = cold.engine().state.borrow().sched.work_total();
        let cold_time = cold.time();
        let (cw, ch, cold_rgba) = cold.screenshot().expect("cold shot");
        drop(cold);

        // Arm B: Zero-VRAM Play::open_standby -> wake_headless (CpuPrewarm + Gpu::on_adapter_with_cache)
        let parked = super::super::Play::open_standby(&opts).expect("standby open");
        let mut woke = parked.wake_headless().expect("standby wake");
        for _ in 0..10 {
            woke.step(1.0 / 60.0, false).expect("woke step");
        }
        let woke_eval = woke.eval("client", "return game:GetService('Players').LocalPlayer.PlayerGui.ParityHud.Counter.Text").expect("woke eval");
        let woke_work = woke.engine().state.borrow().sched.work_total();
        let woke_time = woke.time();
        let (ww, wh, woke_rgba) = woke.screenshot().expect("woke shot");
        drop(woke);

        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(woke_eval, cold_eval, "client state must match cold boot");
        assert_eq!(woke_work, cold_work, "work_total must match cold boot");
        assert!((woke_time - cold_time).abs() < 1e-9, "clock must match cold boot: {woke_time} vs {cold_time}");
        assert_eq!((ww, wh), (cw, ch), "screenshot dimensions must match");
        assert_eq!(woke_rgba, cold_rgba, "standby wake screenshot must be 0 px diff against cold boot");
    }

    #[test]
    fn a_window_woken_from_standby_downloads_ahead_as_a_cold_window_does() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = crate::test_dirs::unique("standby-wake-ahead");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("default.project.json"),
            r#"{"name":"StandbyAhead","tree":{"$className":"DataModel","Workspace":{"$className":"Workspace","Floor":{"$className":"Part","Size":[16,1,16],"Position":[0,-2,0],"Anchored":true}}}}"#,
        )
        .unwrap();
        // (not --offline, which never downloads ahead; nothing downloads all the same: no window has drawn this place, so
        // its drawn log is empty, and the opening download takes only what the logs name)
        let argv = [dir.to_string_lossy().into_owned(), "--viewport".into(), "64x64".into(), "--boot-frames".into(), "2".into()];
        let opts = Options::parse(&argv).expect("parse options");
        let previous = std::env::var_os("R_INTERFACE_PLAY_AHEAD");
        let woken = |switch: &str, window: bool| {
            // SAFETY: serialized via ENV_LOCK; restored below.
            unsafe { std::env::set_var("R_INTERFACE_PLAY_AHEAD", switch) };
            let mut parked = super::super::Play::open_standby(&opts).expect("standby open");
            if window {
                super::super::window::for_window(&mut parked.options);
            }
            let play = parked.wake_headless().expect("standby wake");
            play._ahead.is_some()
        };
        let started = [woken("1", true), woken("1", false), woken("0", true)];
        // SAFETY: serialized via ENV_LOCK.
        match previous {
            Some(value) => unsafe { std::env::set_var("R_INTERFACE_PLAY_AHEAD", value) },
            None => unsafe { std::env::remove_var("R_INTERFACE_PLAY_AHEAD") },
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(started, [true, false, false], "[window, switch on] [headless, switch on] [window, switch off]: only a window with the switch on downloads ahead");
    }

    #[test]
    fn a_window_woken_from_standby_downloads_beside_its_frames() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = crate::test_dirs::unique("standby-wake-fetches");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("default.project.json"),
            r#"{"name":"StandbyFetches","tree":{"$className":"DataModel","Workspace":{"$className":"Workspace","Floor":{"$className":"Part","Size":[16,1,16],"Position":[0,-2,0],"Anchored":true}}}}"#,
        )
        .unwrap();
        // (not --offline: an offline place downloads nothing, so it never readies live fetches)
        let argv = [dir.to_string_lossy().into_owned(), "--viewport".into(), "64x64".into(), "--boot-frames".into(), "2".into()];
        let previous = [std::env::var_os("R_INTERFACE_PLAY_LIVE_FETCHES"), std::env::var_os("R_INTERFACE_PLAY_AHEAD")];
        // SAFETY: serialized via ENV_LOCK; restored below.
        unsafe { std::env::set_var("R_INTERFACE_PLAY_AHEAD", "1") };
        let woken = |switch: Option<&str>| {
            // SAFETY: serialized via ENV_LOCK; restored below.
            match switch {
                Some(value) => unsafe { std::env::set_var("R_INTERFACE_PLAY_LIVE_FETCHES", value) },
                None => unsafe { std::env::remove_var("R_INTERFACE_PLAY_LIVE_FETCHES") },
            }
            let mut opts = Options::parse(&argv).expect("parse options");
            // (as run_from_standby wakes it: the window's own asks, then the wake)
            let mut parked = park(&mut opts).expect("standby open");
            super::super::window::for_window(&mut parked.options);
            let play = parked.wake_headless().expect("standby wake");
            let live = crate::play::sides(&play.host.engine).filter_map(|side| side.with(|engine| crate::engine::fetches::live(engine))).collect::<Vec<_>>();
            (live, play._ahead.is_some())
        };
        let live = [woken(None), woken(Some("0"))];
        // SAFETY: serialized via ENV_LOCK.
        for (name, value) in ["R_INTERFACE_PLAY_LIVE_FETCHES", "R_INTERFACE_PLAY_AHEAD"].into_iter().zip(previous) {
            match value {
                Some(value) => unsafe { std::env::set_var(name, value) },
                None => unsafe { std::env::remove_var(name) },
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!live[0].0.is_empty() && live[0].0.iter().all(|&on| on), "a woken window's engines download beside its frames: {live:?}");
        assert!(live[1].0.iter().all(|&on| !on), "R_INTERFACE_PLAY_LIVE_FETCHES=0: they download at the call: {live:?}");
        assert!(live[0].1 && live[1].1, "either way the woken window downloads ahead what earlier windows drew (play/ahead.rs): {live:?}");
    }

    /// An update's checks (`--headless`, and `--session` for the window check) ran with the player's own project and wrote
    /// the bundles they imported over the list the player's last visit left, so the next visit decoded ahead what a
    /// 10 s check had used. Only a place the player opens, cold or woken from standby, writes down what it used now. (In a
    /// process of its own: every place other tests have open meanwhile asks for the switch.)
    #[test]
    fn only_a_place_the_player_opens_writes_down_what_it_used() {
        if !crate::play::test_process::alone("play::standby::tests::only_a_place_the_player_opens_writes_down_what_it_used") {
            return;
        }
        let dir = crate::test_dirs::unique("remembers");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("default.project.json"),
            r#"{"name":"Remembers","tree":{"$className":"DataModel","Workspace":{"$className":"Workspace","Floor":{"$className":"Part","Size":[16,1,16],"Position":[0,-2,0],"Anchored":true}}}}"#,
        )
        .unwrap();
        let opts = |extra: &[&str]| {
            let mut argv = vec![dir.to_string_lossy().into_owned(), "--viewport".into(), "64x64".into(), "--boot-frames".into(), "2".into(), "--offline".into(), "--repo".into(), dir.join("repo").to_string_lossy().into_owned()];
            argv.extend(extra.iter().map(|word| word.to_string()));
            Options::parse(&argv).expect("parse options")
        };
        let previous = std::env::var_os("R_INTERFACE_PLAY_REMEMBER");
        let set = |switch: Option<&str>| match switch {
            // SAFETY: this process runs this one test
            Some(value) => unsafe { std::env::set_var("R_INTERFACE_PLAY_REMEMBER", value) },
            None => unsafe { std::env::remove_var("R_INTERFACE_PLAY_REMEMBER") },
        };
        let cold = |options: &Options| super::super::Play::open_parallel(options).expect("cold open").remembers;
        let woken = || super::super::Play::open_standby(&opts(&[])).expect("standby open").wake_headless().expect("standby wake").remembers;
        let replay = Options { forward_only: true, ..opts(&[]) };
        set(None);
        let by_default = [cold(&opts(&[])), woken(), cold(&opts(&["--headless"])), cold(&opts(&["--session"])), cold(&replay)];
        set(Some("0"));
        let off = [cold(&opts(&[])), woken()];
        set(Some("1"));
        let on = [cold(&opts(&["--headless"])), cold(&replay)];
        set(previous.as_ref().map(|value| value.to_str().unwrap()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(by_default, [true, true, false, false, false], "[window, standby wake, --headless, --session, replay]: only the player's places write");
        assert_eq!(off, [false, false], "R_INTERFACE_PLAY_REMEMBER=0: none writes");
        assert_eq!(on, [true, true], "R_INTERFACE_PLAY_REMEMBER=1: every run writes");
    }
}
