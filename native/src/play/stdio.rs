//! `r-interface play --session`: r-interface's live-session commands on stdin, one JSON object a line, and their replies on stdout, each a
//! line starting `@@R-INTERFACE ` (docs/live-preview.md), plus play's own (docs/play.md "Programs"):
//!
//!   {"cmd":"frame","dt":0.0167,"events":[...]}   input, then a frame (headless: whole frames of the fixed step covering
//!                                                 `dt`; in the window the events go into its next frame)
//!   {"cmd":"step","frames":n,"dt":0.0167?,"events":[...]?}   n whole frames at a fixed dt (the run's `1 / --fps`), the
//!                                                 events in the first; a reply's `teleport` says where a teleport the frames
//!                                                 followed went (play/teleport.rs); `"display":true`: each frame steps by
//!                                                 its dt as a window's does (the display's cadence), not by whole frames
//!   {"cmd":"screenshot","file":"x.png"?}         the composited frame as a PNG (default `<out>/screenshot-<frame>.png`);
//!                                                 `"layer":"world"` the world alone, `"layer":"gui"` the GUI alone
//!   {"cmd":"eval","side":"client"|"server","source":"return ..."}   Luau at a game script's identity, its values as JSON.
//!                                                 Code that yields: `"status":"yielded"` and an `id`, then its result in
//!                                                 the `evals` of the `step` or `frame` reply it ended in (evals.rs)
//!   {"cmd":"record","action":"start"|"stop","out":"<dir>"?}   a recording `r-object video` draws
//!   {"cmd":"stats","reset":true?}   the frame times so far (p50, p95, p99 of each part); `reset`: then from none.
//!                                                 `notDrawn`: what the frames left out, by reason (play::left_out)
//!   a `step`'s `"draw":true` draws each frame as a window's frame is drawn (a failed draw counted, as the window's)
//!   {"cmd":"flag","note":"..."?,"dir":"<dir>"?}   a flag's bundle of this moment (flag.rs), into `dir` or `<flags>/<moment>`
//!   {"cmd":"overlay","panes":[...]?,"micro":bool?,"hover":[x,y]|"spike"|null?}   the window's stats overlay (overlay.rs)
//!   {"cmd":"quit"}
//!
//! `--headless` plays with no window: nothing steps but the session's commands, so the same commands give the same frames.

use std::{
    io::{BufRead, Read, Write},
    path::{Path, PathBuf},
    sync::{Mutex, mpsc},
};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::{FrameTimes, Options, Play};

/// Optional sink overriding stdout for `@@R-INTERFACE` replies (used when `play-standby` wakes over a duplex pipe).
static REPLY_WRITER: Mutex<Option<Box<dyn Write + Send>>> = Mutex::new(None);

/// Installs or clears an alternate writer for [`reply`]. Passing `None` restores stdout.
pub fn set_reply_writer(writer: Option<Box<dyn Write + Send>>) {
    if let Ok(mut guard) = REPLY_WRITER.lock() {
        *guard = writer;
    }
}

/// One reply line on stdout (or the active standby pipe sink).
pub fn reply(value: &Value) {
    if let Ok(mut guard) = REPLY_WRITER.lock()
        && let Some(writer) = guard.as_mut()
    {
        let _ = writeln!(writer, "@@R-INTERFACE {value}");
        let _ = writer.flush();
        return;
    }
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "@@R-INTERFACE {value}");
    let _ = out.flush();
}

/// Output since the last reply that carried it, including any frames replayed before `ready`.
fn with_output(reply: &mut Value, play: &mut Play) {
    let (lines, skipped) = play.reply_output();
    if !lines.is_empty() || skipped != 0 {
        reply["output"] = json!({"lines": lines, "skipped": skipped});
    }
}

/// A frame's or a step's `evals`: the results of the evals that yielded and have ended since the last reply that carried
/// them, each with the `id` of its `yielded` reply (evals.rs); left out when there is none.
fn with_evals(reply: &mut Value, play: &mut Play) {
    let ended = play.ended_evals();
    if !ended.is_empty() {
        reply["evals"] = json!(ended);
    }
}

/// stdin's commands, read on a thread of their own (a line that is no JSON object answered with an error).
pub fn reader() -> mpsc::Receiver<Value> {
    reader_from(std::io::stdin())
}

/// Session JSON commands read line-by-line from `input` on a background thread.
pub fn reader_from(input: impl Read + Send + 'static) -> mpsc::Receiver<Value> {
    let (send, receive) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(input).lines() {
            let Ok(line) = line else { break };
            if line.trim().is_empty() {
                continue;
            }
            match serde_json::from_str::<Value>(&line) {
                Ok(command) if command.is_object() => {
                    if send.send(command).is_err() {
                        break;
                    }
                }
                _ => reply(&json!({"type": "error", "message": format!("not a JSON command: {line}")})),
            }
        }
        let _ = send.send(json!({"cmd": "quit"}));
    });
    receive
}

/// The frame times of a run: each part's, and the whole frame's (the interval between frames in a window).
#[derive(Default)]
pub struct Stats {
    frames: std::sync::Mutex<Vec<(FrameTimes, f64)>>,
}

impl Stats {
    pub fn push(&self, times: FrameTimes, frame: f64) {
        if let Ok(mut frames) = self.frames.lock() {
            frames.push((times, frame));
        }
    }

    /// Forgets the frames so far: a measurement from now on (after a run's start, say).
    pub fn reset(&self) {
        if let Ok(mut frames) = self.frames.lock() {
            frames.clear();
        }
    }

    /// p50, p95 and p99 of each part and of the whole frame, in milliseconds; none before a frame.
    pub fn summary(&self) -> Option<Value> {
        let frames = self.frames.lock().ok()?;
        if frames.is_empty() {
            return None;
        }
        type PartOf = fn(&(FrameTimes, f64)) -> f64;
        let parts: [(&str, PartOf); 12] = [
            ("frame", |(_, frame)| *frame),
            ("r-engine", |(times, _)| times.r_engine),
            ("bridge", |(times, _)| times.bridge),
            ("r-object", |(times, _)| times.r_object),
            ("r-interface", |(times, _)| times.r_interface),
            ("present", |(times, _)| times.present),
            ("input", |(times, _)| times.input),
            ("step", |(times, _)| times.step),
            ("gui", |(times, _)| times.gui),
            ("live", |(times, _)| times.live),
            ("draw", |(times, _)| times.draw),
            ("guiDrawn", |(times, _)| times.gui_drawn),
        ];
        let mut summary = serde_json::Map::new();
        summary.insert("frames".into(), json!(frames.len()));
        for (name, part) in parts {
            let mut values: Vec<f64> = frames.iter().map(part).filter(|value| value.is_finite()).collect();
            values.sort_by(f64::total_cmp);
            let at = |share: f64| values.get(((values.len() as f64 - 1.0) * share).round() as usize).copied().unwrap_or(0.0);
            let round = |value: f64| (value * 1000.0).round() / 1000.0;
            let mean = values.iter().sum::<f64>() / values.len().max(1) as f64;
            summary.insert(name.into(), json!({"p50": round(at(0.5)), "p95": round(at(0.95)), "p99": round(at(0.99)), "mean": round(mean)}));
        }
        Some(Value::Object(summary))
    }
}

/// A screenshot's file: the command's, else `<out>/screenshot-<frame>.png`.
fn screenshot_file(command: &Value, out: &Path, play: &Play) -> PathBuf {
    match command.get("file").and_then(Value::as_str) {
        Some(file) => PathBuf::from(file),
        None => out.join(format!("screenshot-{:.3}.png", play.time())),
    }
}

/// The commands every session takes, a window's or a headless one's (None for those it does not know).
fn common(play: &mut Play, command: &Value, out: &Path, stats: &Stats) -> Option<Result<Value>> {
    let name = command.get("cmd").and_then(Value::as_str).unwrap_or("");
    Some(match name {
        "screenshot" => (|| {
            let file = screenshot_file(command, out, play);
            let (width, height, rgba) = match command.get("layer").and_then(Value::as_str) {
                Some("world") => play.world_rgba()?,
                Some("gui") => play.gui_rgba()?,
                None => play.screenshot()?,
                Some(other) => anyhow::bail!("screenshot's layer is world or gui, not {other:?}"),
            };
            if let Some(parent) = file.parent().filter(|parent| !parent.as_os_str().is_empty()) {
                std::fs::create_dir_all(parent)?;
            }
            crate::story_render::write_png(&file, &rgba, width, height)?;
            Ok(json!({"type": "screenshot", "file": file.to_string_lossy(), "width": width, "height": height, "time": play.time()}))
        })(),
        "eval" => (|| {
            let side = command.get("side").and_then(Value::as_str).unwrap_or("client");
            let source = command.get("source").and_then(Value::as_str).context("eval needs its source")?;
            let mut result = play.eval(side, source)?;
            result["type"] = json!("eval");
            Ok(result)
        })(),
        "record" => (|| match command.get("action").and_then(Value::as_str) {
            Some("start") => {
                play.record_start();
                Ok(json!({"type": "record", "action": "start", "time": play.time()}))
            }
            Some("stop") => {
                let dir = command.get("out").and_then(Value::as_str).map(PathBuf::from).unwrap_or_else(|| out.join(format!("recording-{:.3}", play.time())));
                let mut result = play.record_stop(&dir)?;
                result["type"] = json!("record");
                result["action"] = json!("stop");
                Ok(result)
            }
            _ => anyhow::bail!("record's action is start or stop"),
        })(),
        "stats" => {
            let mut times = stats.summary();
            // (what the frames left out, by reason: play::left_out)
            if let (Some(Value::Object(object)), Some(left)) = (times.as_mut(), play.left_out().summary()) {
                object.insert("notDrawn".into(), left);
            }
            if command.get("reset").and_then(Value::as_bool) == Some(true) {
                stats.reset();
            }
            Ok(json!({"type": "stats", "times": times}))
        }
        "flag" => (|| {
            let note = command.get("note").and_then(Value::as_str).unwrap_or("");
            let dir = match command.get("dir").and_then(Value::as_str) {
                Some(dir) => PathBuf::from(dir),
                None => super::flag::bundle_dir(&flags_dir(play.options(), out), play.frame()),
            };
            let mut bundle = play.flag(&dir, note)?;
            bundle["type"] = json!("flag");
            bundle["dir"] = json!(dir.to_string_lossy());
            Ok(bundle)
        })(),
        _ => return None,
    })
}

/// Where a run's flags go: `--flags`, else `<out>/flags`.
pub fn flags_dir(options: &Options, out: &Path) -> PathBuf {
    options.flags.clone().unwrap_or_else(|| out.join("flags"))
}

/// One command between a window's frames ([`super::window`]): a frame's or a step's events go into its next frame.
pub fn window_command(play: &mut Play, command: &Value, out: &Path, stats: &Stats) -> Value {
    if let Some(result) = common(play, command, out, stats) {
        return result.unwrap_or_else(|error| json!({"type": "error", "message": format!("{error:#}")}));
    }
    match command.get("cmd").and_then(Value::as_str).unwrap_or("") {
        "frame" | "step" => {
            for event in command.get("events").and_then(Value::as_array).into_iter().flatten() {
                play.input(event.clone());
            }
            let mut queued = json!({"type": "queued", "time": play.time()});
            with_evals(&mut queued, play);
            queued
        }
        other => json!({"type": "error", "message": format!("unknown command {other:?}")}),
    }
}

/// Features of every headless session (`ready` adds `players` for a live roster). Tools/play runs a scenario that `needs` one
/// only where it is listed: `flag` and `replay` (flag.rs), and `sound`: Sounds play on the engine's clock as a 0.747
/// client's do (the engine's world/sound.rs: IsPlaying, TimePosition, loops, Ended) and a recording's sound log carries them
/// to `r-object video`'s sound track. Nothing is heard while the session plays.
pub const FEATURES: [&str; 3] = ["flag", "replay", "sound"];

/// `r-interface play --headless`: the session's commands drive the frames, `1 / --fps` of the engine's clock each.
pub fn run(options: &Options) -> Result<()> {
    let mut play = Play::open_parallel(options)?;
    serve(&mut play, options, None)
}

/// One command of a headless session (any but `quit`) and its reply. A frame covers `step` seconds unless the command says.
pub(super) fn headless_command(play: &mut Play, command: &Value, out: &Path, stats: &Stats, step: f64) -> Value {
    let name = command.get("cmd").and_then(Value::as_str).unwrap_or("");
    let result = match common(play, command, out, stats) {
        Some(result) => result,
        None => match name {
            "frame" | "step" => (|| {
                for event in command.get("events").and_then(Value::as_array).into_iter().flatten() {
                    play.input(event.clone());
                }
                let frames = match name {
                    "step" => command.get("frames").and_then(Value::as_u64).unwrap_or(1).max(1),
                    _ => (command.get("dt").and_then(Value::as_f64).unwrap_or(step) / step).round().max(1.0) as u64,
                };
                let dt = command.get("dt").and_then(Value::as_f64).filter(|_| name == "step").unwrap_or(step);
                // (`display`: each frame steps as a window's does, by its dt at the display's cadence: Play::step)
                let display = command.get("display").and_then(Value::as_bool).unwrap_or(false);
                let mut last = Value::Null;
                let mut teleport = None;
                let draw = command.get("draw").and_then(Value::as_bool).unwrap_or(false);
                for _ in 0..frames {
                    let started = std::time::Instant::now();
                    last = play.step(dt, display)?;
                    // (a teleport the frames followed: where the run went)
                    teleport = last.get("teleport").cloned().or(teleport);
                    // (a headless frame draws only when asked to: a screenshot, or `draw` as a window's frame is drawn,
                    // a failed draw counted as the window's: play::left_out)
                    if draw {
                        let _ = play.draw();
                    }
                    let record = play.finish_frame(started.elapsed().as_secs_f64() * 1000.0, false);
                    stats.push(record.times, record.interval);
                }
                let mut result = if name == "frame" { last } else { json!({}) };
                if !result.is_object() {
                    result = json!({});
                }
                result["type"] = json!(if name == "frame" { result.get("type").and_then(Value::as_str).unwrap_or("frame").to_string() } else { "step".to_string() });
                result["time"] = json!(play.time());
                if let Some(teleport) = teleport {
                    result["teleport"] = teleport;
                }
                with_output(&mut result, play);
                Ok(result)
            })(),
            _ => Err(anyhow::anyhow!("unknown command {name:?}")),
        },
    };
    let mut reply = result.unwrap_or_else(|error| json!({"type": "error", "message": format!("{error:#}")}));
    if matches!(name, "frame" | "step") {
        with_evals(&mut reply, play);
    }
    reply
}

/// A headless session on `play` (opened, or replayed to a bundle's moment): `ready` (with `first`'s fields), then the
/// commands on stdin until `quit` or its end.
pub fn serve(play: &mut Play, options: &Options, first: Option<Value>) -> Result<()> {
    serve_with_reader(play, options, first, reader())
}

/// Like [`serve`], taking commands from a pre-constructed receiver (e.g. a standby wake pipe).
pub fn serve_with_reader(play: &mut Play, options: &Options, first: Option<Value>, commands: mpsc::Receiver<Value>) -> Result<()> {
    let stats = Stats::default();
    let step = 1.0 / options.fps;
    let mut ready = json!({"type": "ready", "viewport": play.viewport(), "scale": play.scale(), "time": play.time(), "features": FEATURES});
    if !play.host.engine.other_clients().is_empty() {
        ready["features"].as_array_mut().unwrap().push(json!("players"));
    }
    if let Some(Value::Object(first)) = first {
        for (key, value) in first {
            if key != "type" {
                ready[key] = value;
            }
        }
    }
    with_output(&mut ready, play);
    reply(&ready);
    let play = &mut *play;
    for command in commands {
        if command.get("cmd").and_then(Value::as_str) == Some("quit") {
            break;
        }
        reply(&headless_command(play, &command, &options.out, &stats, step));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// A headless session says it plays sounds (tools/play's "Sound/plays" ran only once it did), and in r-interface play's engine
    /// (a playing loopback client and its server) they play: two Sounds of a 0.332 s asset the server plays reach the
    /// client playing, and 30 frames on the looped one has gone round and the other has ended, at rest at 0.
    #[test]
    fn a_session_says_sounds_play_and_a_server_sound_plays_on_the_client() {
        assert!(super::FEATURES.contains(&"sound"), "{:?}", super::FEATURES);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let dir = std::env::temp_dir().join(format!("r-interface-play-sound-test-{}-{nanos}", std::process::id()));
        let server_dir = dir.join("src").join("ServerScriptService");
        std::fs::create_dir_all(&server_dir).unwrap();
        std::fs::write(
            dir.join("default.project.json"),
            r#"{"name":"SoundTest","tree":{"$className":"DataModel","ServerScriptService":{"$className":"ServerScriptService","$path":"src/ServerScriptService"}}}"#,
        )
        .unwrap();
        std::fs::write(
            server_dir.join("Sounds.server.luau"),
            r#"
for _, Looped in { true, false } do
	local Sound = Instance.new("Sound")
	Sound.Name = if Looped then "Looped" else "Once"
	Sound.SoundId = "rbxasset://sounds/uuhhh.mp3"
	Sound.Looped = Looped
	Sound.Parent = workspace
	Sound:Play()
end
"#,
        )
        .unwrap();
        let repo_dir = dir.join("repo");
        std::fs::create_dir_all(&repo_dir).unwrap();
        let options = super::Options::parse(&[dir.to_string_lossy().into_owned(), "--offline".into()]).unwrap();
        let mut args = crate::engine::cli::parse_command(&crate::engine::cli::with_rojo_project(&options.engine).unwrap()).unwrap();
        args.play = true;
        args.engine.repo = Some(repo_dir.to_string_lossy().into_owned());
        args.engine.client_profiles.push(r#"{"playerScripts":false}"#.into());
        let mut host = crate::engine::cli::Host::start_with(&args, None).unwrap();
        let _ = host.mount(&args).unwrap();
        let read = |host: &crate::engine::cli::Host| {
            let source = r#"
local function Read(Name)
	local Sound = workspace:FindFirstChild(Name)
	return if Sound then string.format("%s %s %.3f", Name, if Sound.IsPlaying then "playing" else "stopped", Sound.TimePosition) else Name .. " none"
end
return Read("Looped") .. ", " .. Read("Once")
"#;
            let result = super::super::eval_on(&host.lua, &host.engine, source, 1).unwrap();
            result["values"][0].as_str().unwrap_or_default().to_string()
        };
        let step = |host: &mut crate::engine::cli::Host, frames: usize| {
            for _ in 0..frames {
                host.handle(&json!({"cmd": "frame", "dt": 1.0 / 60.0, "events": []})).unwrap();
            }
        };
        step(&mut host, 6);
        let early = read(&host);
        let time = |line: &str, name: &str| -> f64 {
            let part = line.split(", ").find(|part| part.starts_with(name)).unwrap_or_default();
            part.rsplit(' ').next().and_then(|time| time.parse().ok()).unwrap_or(f64::NAN)
        };
        assert!(early.contains("Looped playing") && early.contains("Once playing"), "{early}");
        assert!(time(&early, "Once") > 0.05, "the playhead moves on the client: {early}");
        step(&mut host, 30);
        let late = read(&host);
        // The server's head start can put a second wrap within these 30 frames (0.5 s).
        let expected = (time(&early, "Looped") + 0.5) % 0.3322902494331066;
        assert!(late.contains("Looped playing") && (time(&late, "Looped") - expected).abs() < 0.002, "the looped one went round: {late}");
        assert!(late.contains("Once stopped 0.000"), "the other ended: {late}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
