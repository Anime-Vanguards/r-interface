//! `r-interface profile report <profile>`: a profile in a screenful for an agent (frame times by stage, the worst frames with
//! their split and what the PC was doing then, the output's errors and warnings, the unemulated members, what recording
//! cost), naming the files that hold the rest; `r-interface profile compare <a> <b>`: two runs' frame times by stage, the
//! frames both have side by side (a profile, or a replay's `--time` folder).

use std::{collections::{BTreeMap, BTreeSet}, fmt::Write as _, path::Path};

use anyhow::{Context, Result};
use serde_json::{Value, json};

use super::{MANIFEST, read_lines};

/// The stages of a frame as `frames.jsonl` keeps them (r-engine's parts indented under it, r-object's under it)
const STAGES: [&str; 11] = ["r-engine", "input", "step", "gui", "bridge", "r-object", "live", "draw", "r-interface", "guiDrawn", "present"];
const SUBSTAGES: [&str; 6] = ["input", "step", "gui", "live", "draw", "guiDrawn"];

fn stage_note(key: &str) -> &'static str {
    if key == "guiDrawn" { "  (GUI worker, overlaps the world draw)" } else { "" }
}

/// The worst frames the report lists
const WORST: usize = 8;

/// Whether `dir` is a play profile (`r-interface profile report` reads r-engine's profiles too).
pub fn is_play_profile(dir: &Path) -> bool {
    dir.join(MANIFEST).is_file() || dir.join("frames.jsonl").is_file()
}

/// Nearest-rank percentile of sorted values.
fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((fraction * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted[rank - 1]
}

fn sorted(values: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut values: Vec<f64> = values.filter(|value| value.is_finite()).collect();
    values.sort_by(f64::total_cmp);
    values
}

fn number(value: &Value, key: &str) -> f64 {
    value[key].as_f64().unwrap_or(0.0)
}

/// p50, p95, p99, max and mean of a stage over `frames`.
fn stats(frames: &[Value], key: &str) -> [f64; 5] {
    summarize(sorted(frames.iter().map(|frame| number(frame, key))))
}

fn summarize(values: Vec<f64>) -> [f64; 5] {
    let mean = if values.is_empty() { 0.0 } else { values.iter().sum::<f64>() / values.len() as f64 };
    [percentile(&values, 0.5), percentile(&values, 0.95), percentile(&values, 0.99), values.last().copied().unwrap_or(0.0), mean]
}

fn ms(value: f64) -> String {
    if value >= 100.0 { format!("{value:.0}") } else if value >= 10.0 { format!("{value:.1}") } else { format!("{value:.2}") }
}

/// The stage table: one row a stage, the frame's first.
fn stage_table(text: &mut String, frames: &[Value]) {
    let _ = writeln!(text, "{:<10}{:>8}{:>8}{:>8}{:>8}{:>8}", "ms", "p50", "p95", "p99", "max", "mean");
    for key in std::iter::once("ms").chain(STAGES) {
        let [p50, p95, p99, max, mean] = stats(frames, key);
        if key != "ms" && max == 0.0 {
            continue;
        }
        let name = match key {
            "ms" => "frame".to_string(),
            _ if SUBSTAGES.contains(&key) => format!("  {key}"),
            _ => key.to_string(),
        };
        let _ = writeln!(text, "{name:<10}{:>8}{:>8}{:>8}{:>8}{:>8}{}", ms(p50), ms(p95), ms(p99), ms(max), ms(mean), stage_note(key));
    }
}

/// The PC's sample nearest before the wall time `w` (s since the profile's start).
fn pc_at(samples: &[Value], w: f64) -> Option<&Value> {
    let after = samples.partition_point(|sample| number(sample, "w") <= w + 0.125);
    after.checked_sub(1).map(|index| &samples[index])
}

fn measured(row: &Value, key: &str, format: impl FnOnce(f64) -> String) -> String {
    row[key].as_f64().map_or_else(|| "-".into(), format)
}

fn pc_summary(samples: &[Value]) -> String {
    let values = |key: &str| sorted(samples.iter().filter_map(|row| row[key].as_f64()));
    let cpu = values("cpu");
    let load = if cpu.is_empty() {
        "cpu mean - p95 -".to_string()
    } else {
        let stats = summarize(cpu);
        format!("cpu mean {:.0}% p95 {:.0}%", stats[4], stats[1])
    };
    let free = values("ramFreeMB").first().map_or_else(|| "-".into(), |mb| format!("{:.1} GB", mb / 1024.0));
    format!("{load}, ram free min {free}")
}

/// The PC in a line: CPU, this process, free RAM, the GPU and the status file's mode, the busiest other processes.
fn pc_line(sample: &Value, top: Option<&Value>) -> String {
    let mut parts = vec![
        format!("cpu {}", measured(sample, "cpu", |n| format!("{n}%"))),
        format!("self {}", measured(sample, "selfCores", |n| format!("{n} cores"))),
        format!("ram free {}", measured(sample, "ramFreeMB", |n| format!("{:.1} GB", n / 1024.0))),
    ];
    if number(sample, "faults") >= 1000.0 {
        parts.push(format!("{} faults/s", number(sample, "faults")));
    }
    if let Some(gpu) = sample.get("gpu").filter(|gpu| gpu.is_object()) {
        let mut line = format!("gpu {} {}", measured(gpu, "util", |n| format!("{n}%")), measured(gpu, "mhz", |n| format!("{n} MHz")));
        if let Some(reasons) = gpu["reasons"].as_str().filter(|reasons| *reasons != "0x0" && *reasons != "0x1") {
            let _ = write!(line, " held {reasons}");
        }
        parts.push(line);
    }
    if let Some(mode) = sample["status"]["mode"].as_str() {
        parts.push(format!("mode {mode}"));
    }
    if let Some(top) = top.and_then(Value::as_array).filter(|top| !top.is_empty()) {
        let busy: Vec<String> = top.iter().take(3).map(|entry| format!("{} {}", entry[0].as_str().unwrap_or("?"), entry[1])).collect();
        parts.push(format!("busy: {}", busy.join(", ")));
    }
    parts.join(", ")
}

/// The stages that took most of a frame, largest first, with r-engine's largest step parts.
fn split_line(frame: &Value) -> String {
    let mut stages: Vec<(&str, f64)> = ["r-engine", "bridge", "r-object", "r-interface", "present"].iter().map(|key| (*key, number(frame, key))).filter(|(_, ms)| *ms >= 0.5).collect();
    stages.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut line: Vec<String> = stages.iter().map(|(key, value)| format!("{key} {}", ms(*value))).collect();
    let parts: Vec<String> = frame["parts"].as_array().into_iter().flatten().take(3).map(|part| format!("{} {}", part[0].as_str().unwrap_or("?"), ms(part[1].as_f64().unwrap_or(0.0)))).collect();
    if !parts.is_empty() {
        line.push(format!("(step: {})", parts.join(", ")));
    }
    if number(frame, "prof") >= 1.0 {
        line.push(format!("profiler {}", ms(number(frame, "prof"))));
    }
    line.join(" ")
}

/// The output's lines of `kind` grouped by message: (count, message, first time and place), most first.
fn grouped(output: &[Value], kind: &str) -> Vec<(usize, String, String)> {
    let mut groups: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for line in output.iter().filter(|line| line["kind"] == kind) {
        let message: String = line["message"].as_str().unwrap_or_default().lines().next().unwrap_or_default().chars().take(160).collect();
        let entry = groups.entry(message).or_insert_with(|| (0, format!("place {} t {:.1} s", line["seg"], number(line, "time"))));
        entry.0 += 1;
    }
    let mut list: Vec<(usize, String, String)> = groups.into_iter().map(|(message, (count, first))| (count, message, first)).collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list
}

/// The report's text and its numbers.
pub fn report(dir: &Path) -> Result<(String, Value)> {
    let manifest: Value = std::fs::read(dir.join(MANIFEST)).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or(Value::Null);
    let frames: Vec<Value> = read_lines(&dir.join("frames.jsonl"));
    let pc: Vec<Value> = read_lines(&dir.join("pc.jsonl"));
    let output: Vec<Value> = read_lines(&dir.join("output.jsonl"));
    let segments: Vec<Value> = read_lines(&dir.join("segments.jsonl"));
    let shots: Vec<Value> = read_lines(&dir.join("shots.jsonl"));
    let unemulated: Vec<Value> = std::fs::read(dir.join("unemulated.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
    if frames.is_empty() {
        anyhow::bail!("{} has no frames (frames.jsonl)", dir.display());
    }
    let mut text = String::new();
    let seconds = manifest["end"]["seconds"].as_f64().unwrap_or_else(|| frames.last().map(|frame| number(frame, "w")).unwrap_or(0.0));
    let ended = match manifest["ended"].as_str() {
        Some(ended) => format!("ended by {ended}"),
        None => "cut short (no end written: it replays to its last written frame)".into(),
    };
    let _ = writeln!(text, "profile {} ({}, {ended}): {:.1} s, {} frames", dir.display(), manifest["why"].as_str().unwrap_or("?"), seconds, frames.len());
    let places: Vec<String> = segments.iter().map(|segment| format!("{} {}", segment["seg"], segment["place"].as_str().unwrap_or("(the first)"))).collect();
    let build = &manifest["build"];
    let _ = writeln!(
        text,
        "places: {}; build {} {}; window {}x{} px at {}",
        places.join(", "),
        build["rInterfaceCommit"].as_str().or(build["r-interface"].as_str()).unwrap_or("?"),
        build["engine"].as_str().map(|commit| format!("(r-engine {})", &commit[..commit.len().min(10)])).unwrap_or_default(),
        manifest["window"]["pixels"][0],
        manifest["window"]["pixels"][1],
        manifest["window"]["scale"]
    );
    if let Some(warning) = manifest["recording"]["warning"].as_str() {
        let _ = writeln!(text, "warning: {warning}");
    }
    let _ = writeln!(text);
    stage_table(&mut text, &frames);
    let by_place: BTreeMap<u64, Vec<Value>> = frames.iter().fold(BTreeMap::new(), |mut places, frame| {
        places.entry(frame["seg"].as_u64().unwrap_or(0)).or_insert_with(Vec::new).push(frame.clone());
        places
    });
    if by_place.len() > 1 {
        let lines: Vec<String> = by_place
            .iter()
            .map(|(seg, frames)| {
                let [p50, _, p99, max, _] = stats(frames, "ms");
                format!("{seg}: {} frames p50 {} p99 {} max {}", frames.len(), ms(p50), ms(p99), ms(max))
            })
            .collect();
        let _ = writeln!(text, "by place: {}", lines.join("; "));
    }
    let median = stats(&frames, "ms")[0];
    let threshold = (4.0 * median).max(50.0);
    // (a frame's own time, less what the profiler spent in it: its screenshots are not the run's hitches)
    let own = |frame: &Value| number(frame, "ms") - number(frame, "prof");
    let hitches = frames.iter().filter(|frame| own(frame) >= threshold).count();
    let mut worst: Vec<&Value> = frames.iter().collect();
    worst.sort_by(|a, b| own(b).total_cmp(&own(a)));
    let _ = writeln!(text, "\nhitches (frames of {} ms or more, the profiler's own time left out): {hitches}; the worst {}:", ms(threshold), WORST.min(worst.len()));
    let tops: Vec<&Value> = pc.iter().filter(|sample| sample.get("top").is_some()).collect();
    for frame in worst.iter().take(WORST) {
        let w = number(frame, "w");
        let sample = pc_at(&pc, w);
        let top = {
            let after = tops.partition_point(|sample| number(sample, "w") <= w + 0.5);
            after.checked_sub(1).map(|index| &tops[index]["top"])
        };
        let _ = writeln!(text, "  {}:{} t {:.2} s  {} ms  {}", frame["seg"], frame["frame"], number(frame, "time"), ms(number(frame, "ms")), split_line(frame));
        if let Some(sample) = sample {
            let _ = writeln!(text, "      pc: {}", pc_line(sample, top));
        }
    }
    let errors = grouped(&output, "error");
    let warnings = grouped(&output, "warn");
    let _ = writeln!(text, "\noutput: {} lines, {} errors ({} kinds), {} warnings ({} kinds)", output.len(), errors.iter().map(|e| e.0).sum::<usize>(), errors.len(), warnings.iter().map(|w| w.0).sum::<usize>(), warnings.len());
    for (count, message, first) in errors.iter().take(5) {
        let _ = writeln!(text, "  error x{count} (first {first}): {message}");
    }
    for (count, message, first) in warnings.iter().take(3) {
        let _ = writeln!(text, "  warn x{count} (first {first}): {message}");
    }
    let members: Vec<String> = unemulated.iter().take(8).map(|entry| format!("{} x{}", entry["member"].as_str().unwrap_or("?"), entry["count"])).collect();
    let _ = writeln!(text, "unemulated members: {}{}{}", unemulated.len(), if members.is_empty() { "" } else { ": " }, members.join(", "));
    let first = frames.first().expect("checked above");
    let last = frames.last().expect("checked above");
    let _ = writeln!(
        text,
        "memory: Luau heap {} -> {} MB, instances {} -> {}, process {} -> {} GB",
        measured(first, "heap", |n| format!("{:.0}", n / 1048576.0)),
        measured(last, "heap", |n| format!("{:.0}", n / 1048576.0)),
        first["instances"],
        last["instances"],
        measured(first, "processBytes", |n| format!("{:.2}", n / 1073741824.0)),
        measured(last, "processBytes", |n| format!("{:.2}", n / 1073741824.0))
    );
    if !pc.is_empty() {
        let temps = sorted(pc.iter().filter_map(|sample| sample["gpu"]["tempC"].as_f64()));
        let modes: std::collections::BTreeSet<&str> = pc.iter().filter_map(|sample| sample["status"]["mode"].as_str()).collect();
        let _ = writeln!(
            text,
            "pc: {}, gpu temp max {}, status modes {}",
            pc_summary(&pc),
            temps.last().map(|t| format!("{t} C")).unwrap_or("-".into()),
            if modes.is_empty() { "-".to_string() } else { modes.into_iter().collect::<Vec<_>>().join("/") }
        );
    }
    let prof = stats(&frames, "prof");
    let shot_ms = stats(&shots, "ms");
    let bytes = manifest["bytes"].as_f64().unwrap_or_else(|| super::folder_bytes(dir) as f64);
    let _ = writeln!(
        text,
        "recording cost: profiler p50 {} p99 {} ms a frame; {} screenshots, {} ms each (median); {:.0} MB on disk ({:.0} MB an hour)",
        ms(prof[0]),
        ms(prof[2]),
        shots.len(),
        ms(shot_ms[0]),
        bytes / 1048576.0,
        if seconds > 0.0 { bytes / 1048576.0 * 3600.0 / seconds } else { 0.0 }
    );
    let worst_at = worst.first().map(|frame| format!("{}:{}", frame["seg"], frame["frame"])).unwrap_or_default();
    let _ = writeln!(text, "\nfiles: frames.jsonl (every frame's split), pc.jsonl, output.jsonl, unemulated.json, checkpoints.jsonl, shots/");
    let _ = writeln!(text, "replay: r-interface profile replay \"{}\" --frames {worst_at}   (exit 0: every checkpoint and screenshot the same)", dir.display());
    let numbers = json!({
        "frames": frames.len(),
        "recording": manifest["recording"],
        "overlappingStages": ["guiDrawn"],
        "seconds": seconds,
        "ms": stats(&frames, "ms"),
        "stages": STAGES.iter().map(|key| (key.to_string(), json!(stats(&frames, key)))).collect::<serde_json::Map<_, _>>(),
        "hitches": hitches,
        "worst": worst.iter().take(WORST).map(|frame| json!({"seg": frame["seg"], "frame": frame["frame"], "ms": frame["ms"]})).collect::<Vec<_>>(),
        "errors": errors.iter().map(|e| e.0).sum::<usize>(),
        "warnings": warnings.iter().map(|w| w.0).sum::<usize>(),
        "unemulated": unemulated.len(),
        "profilerMs": prof,
        "bytes": bytes,
    });
    Ok((text, numbers))
}

/// `r-interface profile report <profile> [--json]`
pub fn report_cli(argv: &[String]) -> i32 {
    let json_out = argv.iter().any(|arg| arg == "--json");
    let Some(dir) = argv.iter().find(|arg| !arg.starts_with("--")) else {
        eprintln!("usage: r-interface profile report <profile> [--json]");
        return 2;
    };
    match report(Path::new(dir)) {
        Ok((text, numbers)) => {
            if json_out {
                println!("{numbers}");
            } else {
                print!("{text}");
            }
            0
        }
        Err(error) => {
            eprintln!("r-interface profile report: {error:#}");
            1
        }
    }
}

#[derive(Default, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Coverage {
    source_rows: usize,
    malformed_lines: usize,
    invalid_keys: usize,
    duplicate_keys: usize,
    unmatched_keys: usize,
    used_rows: usize,
    missing_stages: BTreeMap<&'static str, usize>,
}

struct Frames {
    rows: BTreeMap<(u64, u64), Value>,
    keys: BTreeSet<(u64, u64)>,
    coverage: Coverage,
}

/// Audit the source before the exploratory comparison defaults keys to zero and keeps the last row.
fn frames_of(dir: &Path, stages: &mut BTreeSet<&'static str>) -> Result<Frames> {
    let file = if dir.is_file() { dir.to_path_buf() } else { dir.join("frames.jsonl") };
    let (frames, malformed_lines) = super::read_lines_counted::<Value>(&file)?;
    if frames.is_empty() {
        anyhow::bail!("{} has no frames (a profile, or a replay's --time --out folder, {malformed_lines} malformed lines)", file.display());
    }
    let mut coverage = Coverage { source_rows: frames.len(), malformed_lines, ..Default::default() };
    let mut rows = BTreeMap::new();
    let mut keys = BTreeSet::new();
    for frame in frames {
        let seg = frame["seg"].as_u64();
        let index = frame["frame"].as_u64();
        if let (Some(seg), Some(index)) = (seg, index) {
            if !keys.insert((seg, index)) {
                coverage.duplicate_keys += 1;
            }
        } else {
            coverage.invalid_keys += 1;
        }
        for key in std::iter::once("ms").chain(STAGES) {
            if let Some(value) = frame.get(key) {
                stages.insert(key);
                if value.as_f64().is_some() {
                    continue;
                }
            }
            *coverage.missing_stages.entry(key).or_default() += 1;
        }
        rows.insert((seg.unwrap_or(0), index.unwrap_or(0)), frame);
    }
    Ok(Frames { rows, keys, coverage })
}

impl Coverage {
    fn complete(&self) -> bool {
        self.malformed_lines == 0 && self.invalid_keys == 0 && self.duplicate_keys == 0 && self.unmatched_keys == 0 && self.missing_stages.is_empty()
    }

    fn describe(&self, text: &mut String, side: &str) {
        let _ = writeln!(
            text,
            "{side}: source rows={}, malformed lines={}, invalid keys={}, duplicate keys={}, unmatched keys={}, used rows={}",
            self.source_rows, self.malformed_lines, self.invalid_keys, self.duplicate_keys, self.unmatched_keys, self.used_rows
        );
        if !self.missing_stages.is_empty() {
            let _ = write!(text, "{side} missing or nonnumeric:");
            for (stage, count) in &self.missing_stages {
                let _ = write!(text, " {stage}={count}");
            }
            text.push('\n');
        }
    }
}

fn run_metadata(path: &Path) -> Value {
    let dir = if path.is_file() { path.parent().unwrap_or(path) } else { path };
    std::fs::read(dir.join("replay.json"))
        .or_else(|_| std::fs::read(dir.join(MANIFEST)))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Two runs' frame times by stage over the frames both have.
pub fn compare(a: &Path, b: &Path) -> Result<(String, Value)> {
    // Older runs can omit a stage entirely. Once either side reports it, check every source row.
    let mut stages = BTreeSet::from(["ms"]);
    let Frames { rows: a_frames, keys: a_keys, coverage: mut left } = frames_of(a, &mut stages).with_context(|| format!("{}", a.display()))?;
    let Frames { rows: b_frames, keys: b_keys, coverage: mut right } = frames_of(b, &mut stages).with_context(|| format!("{}", b.display()))?;
    left.missing_stages.retain(|key, _| stages.contains(key));
    right.missing_stages.retain(|key, _| stages.contains(key));
    let common = a_keys.intersection(&b_keys).count();
    left.unmatched_keys = a_keys.len() - common;
    right.unmatched_keys = b_keys.len() - common;
    let mut time_mismatches = 0;
    if a_frames.values().chain(b_frames.values()).any(|row| row.get("time").is_some()) {
        for key in a_keys.intersection(&b_keys) {
            let time = a_frames[key]["time"].as_f64();
            if time.is_none() || time != b_frames[key]["time"].as_f64() {
                time_mismatches += 1;
            }
        }
    }
    let (a_both, b_both): (Vec<Value>, Vec<Value>) = a_frames.iter().filter_map(|(at, frame)| Some((frame.clone(), b_frames.get(at)?.clone()))).unzip();
    let mut text = String::new();
    let _ = writeln!(text, "A {} ({} frames)\nB {} ({} frames)\n{} frames in both", a.display(), a_frames.len(), b.display(), b_frames.len(), a_both.len());
    let runs = [run_metadata(a), run_metadata(b)];
    let modes = runs.each_ref().map(|run| run["assetMode"].as_str());
    if modes.iter().any(Option::is_some) {
        let _ = writeln!(text, "A uses {} assets and B uses {} assets", modes[0].unwrap_or("unknown"), modes[1].unwrap_or("unknown"));
    }
    let mut warnings = super::replay::mode_warnings(&runs[0], &runs[1]);
    let (a_used, b_used): (Vec<Value>, Vec<Value>) = if a_both.is_empty() {
        warnings.push("no common frames, comparing all frames from each run".into());
        (a_frames.values().cloned().collect(), b_frames.values().cloned().collect())
    } else {
        (a_both, b_both)
    };
    left.used_rows = a_used.len();
    right.used_rows = b_used.len();
    let aligned = left.complete() && right.complete() && time_mismatches == 0 && warnings.is_empty();
    let _ = writeln!(text, "alignment: {} ({common} common valid keys, {time_mismatches} time mismatches)", if aligned { "ok" } else { "failed" });
    left.describe(&mut text, "A");
    right.describe(&mut text, "B");
    for warning in &warnings {
        let _ = writeln!(text, "warning: {warning}");
    }
    let _ = writeln!(text, "{:<10}{:>8}{:>8}{:>8}  {:>8}{:>8}{:>8}  {:>9}{:>9}", "ms", "A p50", "A p95", "A p99", "B p50", "B p95", "B p99", "mean B-A", "p99 B-A");
    let mut rows = serde_json::Map::new();
    for key in std::iter::once("ms").chain(STAGES) {
        let a_stats = stats(&a_used, key);
        let b_stats = stats(&b_used, key);
        if key != "ms" && a_stats[3] == 0.0 && b_stats[3] == 0.0 {
            continue;
        }
        let name = match key {
            "ms" => "frame".to_string(),
            _ if SUBSTAGES.contains(&key) => format!("  {key}"),
            _ => key.to_string(),
        };
        let _ = writeln!(
            text,
            "{name:<10}{:>8}{:>8}{:>8}  {:>8}{:>8}{:>8}  {:>+9.2}{:>+9.2}{}",
            ms(a_stats[0]),
            ms(a_stats[1]),
            ms(a_stats[2]),
            ms(b_stats[0]),
            ms(b_stats[1]),
            ms(b_stats[2]),
            b_stats[4] - a_stats[4],
            b_stats[2] - a_stats[2],
            stage_note(key)
        );
        rows.insert(key.to_string(), json!({"a": a_stats, "b": b_stats}));
    }
    Ok((text, json!({
        "frames": a_used.len(),
        "alignment": {"ok": aligned, "commonKeys": common, "timeMismatches": time_mismatches, "a": left, "b": right},
        "stages": rows,
        "overlappingStages": ["guiDrawn"],
        "assetModes": modes,
        "warnings": warnings,
    })))
}

/// `r-interface profile compare <a> <b> [--strict-align] [--json]`
pub fn compare_cli(argv: &[String]) -> i32 {
    let json_out = argv.iter().any(|arg| arg == "--json");
    let strict = argv.iter().any(|arg| arg == "--strict-align");
    if argv.iter().any(|arg| arg.starts_with("--strict-align=")) {
        eprintln!("--strict-align takes no value");
        return 2;
    }
    let dirs: Vec<&String> = argv.iter().filter(|arg| !arg.starts_with("--")).collect();
    let [a, b] = dirs.as_slice() else {
        eprintln!("usage: r-interface profile compare <a> <b> [--strict-align] [--json]   (each a profile, or a replay's --time --out folder)");
        return 2;
    };
    match compare(Path::new(a.as_str()), Path::new(b.as_str())) {
        Ok((text, numbers)) => {
            if json_out {
                println!("{numbers}");
            } else {
                print!("{text}");
            }
            if strict && numbers["alignment"]["ok"] != true {
                eprintln!("r-interface profile compare: strict alignment failed");
                return 1;
            }
            0
        }
        Err(error) => {
            eprintln!("r-interface profile compare: {error:#}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_are_nearest_rank() {
        let values: Vec<f64> = (1..=100).map(f64::from).collect();
        assert_eq!(percentile(&values, 0.5), 50.0);
        assert_eq!(percentile(&values, 0.99), 99.0);
        assert_eq!(percentile(&values, 1.0), 100.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }

    #[test]
    fn missing_pc_readings_are_distinct_from_measured_zeroes() {
        let samples = [json!({"w":0}), json!({"cpu":80,"ramFreeMB":2048}), json!({"cpu":0})];
        assert_eq!(pc_summary(&samples), "cpu mean 40% p95 80%, ram free min 2.0 GB");
        assert_eq!(pc_summary(&samples[..1]), "cpu mean - p95 -, ram free min -");
        assert_eq!(pc_line(&samples[0], None), "cpu -, self -, ram free -");
        assert!(pc_line(&json!({"gpu":{"util":0}}), None).ends_with("gpu 0% -"));
        assert_eq!(measured(&json!({"processBytes":null}), "processBytes", |n| n.to_string()), "-");
    }

    #[test]
    fn the_pc_sample_is_the_one_before_the_frame() {
        let samples = vec![json!({"w": 0.0}), json!({"w": 0.25}), json!({"w": 0.5})];
        assert_eq!(pc_at(&samples, 0.3).unwrap()["w"], json!(0.25));
        assert_eq!(pc_at(&samples, 0.4).unwrap()["w"], json!(0.5));
        assert!(pc_at(&samples[1..], 0.0).is_none());
    }

    fn compare_inputs(a: &str, b: &str, check: impl FnOnce(&Path, &Path)) {
        let dir = crate::test_dirs::unique("r-interface-profile-align");
        std::fs::create_dir_all(&dir).unwrap();
        let (left, right) = (dir.join("a.jsonl"), dir.join("b.jsonl"));
        std::fs::write(&left, a).unwrap();
        std::fs::write(&right, b).unwrap();
        check(&left, &right);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn strict_status(a: &Path, b: &Path) -> i32 {
        compare_cli(&[a.display().to_string(), b.display().to_string(), "--json".into(), "--strict-align".into()])
    }

    #[test]
    fn compare_exposes_the_spike_outside_the_intersection() {
        let first = r#"{"seg":0,"frame":1,"ms":1}"#;
        let both = format!("{first}\n{{\"seg\":0,\"frame\":2,\"ms\":20}}\n");
        compare_inputs(first, &both, |a, b| {
            let (text, mut numbers) = compare(a, b).unwrap();
            assert!(text.contains("B: source rows=2") && text.contains("unmatched keys=1"), "{text}");
            let alignment = numbers.as_object_mut().unwrap().remove("alignment").unwrap();
            assert_eq!(alignment["commonKeys"], 1);
            assert_eq!(alignment["a"]["unmatchedKeys"], 0);
            assert_eq!(alignment["b"]["unmatchedKeys"], 1);
            assert_eq!(alignment["b"]["sourceRows"], 2);
            assert_eq!(alignment["b"]["usedRows"], 1);
            assert_eq!(alignment["ok"], false);
            assert_eq!(numbers, json!({
                "frames": 1, "assetModes": [null, null], "overlappingStages": ["guiDrawn"], "warnings": [],
                "stages": {"ms": {"a": [1.0,1.0,1.0,1.0,1.0], "b": [1.0,1.0,1.0,1.0,1.0]}}
            }));
            assert_eq!(compare(b, b).unwrap().1["stages"]["ms"]["b"][4], 10.5);
            assert_eq!(compare_cli(&[a.display().to_string(), b.display().to_string()]), 0);
            assert_eq!(strict_status(a, b), 1);
            assert_eq!(strict_status(b, a), 1);
            assert_eq!(strict_status(b, b), 0);
        });
    }

    #[test]
    fn compare_counts_damage_before_defaulting_keys_and_keeping_the_last_row() {
        let good = r#"{"seg":0,"frame":0,"ms":2,"gui":0}"#;
        let bad = format!(" \r\n{{\"frame\":0,\"ms\":9}}\n{{\"seg\":0,\"frame\":0,\"ms\":\"?\",\"gui\":null}}\n{good}\n{{");
        compare_inputs(&bad, good, |a, b| {
            let (_, numbers) = compare(a, b).unwrap();
            assert_eq!(numbers["alignment"]["a"], json!({
                "sourceRows":3, "malformedLines":1, "invalidKeys":1, "duplicateKeys":1, "unmatchedKeys":0,
                "usedRows":1, "missingStages":{"gui":2,"ms":1}
            }));
            assert_eq!(numbers["stages"]["ms"]["a"][4], 2.0);
            assert_eq!(strict_status(a, b), 1);
            assert_eq!(strict_status(b, b), 0);
        });
    }

    #[test]
    fn compare_strict_rejects_each_defect_even_when_the_legacy_numbers_agree() {
        let row = r#"{"seg":0,"frame":0,"time":1,"ms":0}"#;
        compare_inputs(row, row, |a, b| {
            for bad in [
                format!("{row}\n{{"),
                format!("{row}\n{row}"),
                row.replace("\"seg\":0,", ""),
                row.replace("\"frame\":0", "\"frame\":-1"),
                row.replace("\"ms\":0", "\"ms\":null"),
                row.replace("\"ms\":0", "\"ms\":0,\"draw\":0"),
                row.replace("\"time\":1", "\"time\":2"),
            ] {
                std::fs::write(b, &bad).unwrap();
                assert_eq!(strict_status(a, b), 1, "{bad}");
            }
            std::fs::write(b, row).unwrap();
            assert_eq!(strict_status(a, b), 0);
            assert_eq!(compare_cli(&[a.display().to_string(), b.display().to_string(), "--strict-align=true".into()]), 2);
            std::fs::write(b, "{").unwrap();
            assert_eq!(strict_status(a, b), 1);
        });
    }

    #[test]
    fn compare_keeps_the_disjoint_fallback_exploratory() {
        let row = r#"{"seg":0,"frame":1,"ms":1}"#;
        let other = "{\"seg\":1,\"frame\":1,\"ms\":2}\n{\"seg\":1,\"frame\":2,\"ms\":4}";
        compare_inputs(row, other, |a, b| {
            let (_, numbers) = compare(a, b).unwrap();
            assert_eq!(numbers["frames"], 1);
            assert_eq!(numbers["stages"]["ms"]["b"][4], 3.0);
            assert_eq!(numbers["alignment"]["commonKeys"], 0);
            assert_eq!(numbers["alignment"]["b"]["usedRows"], 2);
            assert!(numbers["warnings"][0].as_str().unwrap().contains("no common frames"));
            assert_eq!(strict_status(a, b), 1);
        });
    }

    #[test]
    fn compare_strict_rejects_a_known_mode_difference_on_matching_frames() {
        let row = r#"{"seg":0,"frame":1,"ms":2}"#;
        compare_inputs(row, row, |a, b| {
            let other = b.with_extension("run");
            std::fs::create_dir(&other).unwrap();
            std::fs::copy(b, other.join("frames.jsonl")).unwrap();
            std::fs::write(a.with_file_name("replay.json"), r#"{"queueDepth":2}"#).unwrap();
            assert_eq!(strict_status(a, &other), 0);
            std::fs::write(other.join("replay.json"), r#"{"queueDepth":0}"#).unwrap();
            assert_eq!(strict_status(a, &other), 1);
        });
    }

    #[test]
    fn compare_warns_only_for_known_mode_differences() {
        let dir = std::env::temp_dir().join(format!("r-interface-profile-modes-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        for run in [&a, &b] {
            std::fs::create_dir_all(run).unwrap();
            std::fs::write(run.join("frames.jsonl"), "{\"frame\":1,\"ms\":2}\n").unwrap();
        }
        std::fs::write(a.join("replay.json"), json!({"replayMode":"timed","assetMode":"window","clockMode":"tape","queueDepth":2}).to_string()).unwrap();
        std::fs::write(b.join("replay.json"), json!({"assetMode":"complete","clockMode":"live","queueDepth":0}).to_string()).unwrap();
        let (text, numbers) = compare(&a, &b.join("frames.jsonl")).unwrap();
        assert_eq!(numbers["warnings"].as_array().unwrap().len(), 3, "{text}");
        assert!(text.contains("warning") && text.contains("tape") && text.contains("complete"), "{text}");
        assert_eq!(compare(&a, &a).unwrap().1["warnings"], json!([]));
        std::fs::write(b.join("replay.json"), "{}").unwrap();
        assert_eq!(compare(&a, &b).unwrap().1["warnings"], json!([]));

        let window = dir.join("window");
        std::fs::create_dir_all(&window).unwrap();
        std::fs::write(window.join(MANIFEST), json!({"assetMode":"window","replayMode":"window"}).to_string()).unwrap();
        std::fs::write(window.join("frames.jsonl"), json!({"frame":2,"ms":3}).to_string()).unwrap();
        let (_, comparison) = compare(&a, &window).unwrap();
        assert_eq!(comparison["assetModes"], json!(["window", "window"]));
        assert!(comparison["warnings"][0].as_str().unwrap().contains("replay mode"));
        assert!(comparison["warnings"][1].as_str().unwrap().contains("no common frames"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_report_and_a_compare_read_a_profile() {
        let dir = std::env::temp_dir().join(format!("r-interface-profile-report-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let frames: String = (1..=200)
            .map(|frame| {
                let ms = if frame == 150 { 120.0 } else { 16.6 };
                format!("{}\n", json!({"seg": 0, "frame": frame, "time": frame as f64 / 60.0, "w": frame as f64 / 60.0, "ms": ms, "r-engine": ms - 6.0, "step": ms - 8.0, "guiDrawn": frame as f64 / 10.0, "r-object": 4.0, "r-interface": 1.0, "prof": 0.05, "parts": [["Heartbeat", ms - 9.0]]}))
            })
            .collect();
        std::fs::write(dir.join("frames.jsonl"), frames).unwrap();
        std::fs::write(dir.join("pc.jsonl"), format!("{}\n", json!({"w": 2.4, "cpu": 90.0, "selfCores": 2.5, "ramFreeMB": 8192, "top": [["chrome.exe", 3.1]]}))).unwrap();
        std::fs::write(dir.join("output.jsonl"), format!("{}\n{}\n", json!({"kind": "error", "message": "boom\ntrace", "time": 1.0, "seg": 0}), json!({"kind": "error", "message": "boom", "time": 2.0, "seg": 0}))).unwrap();
        let recording = super::super::recording_metadata(0, true, None);
        std::fs::write(dir.join(MANIFEST), json!({"recording": recording}).to_string()).unwrap();
        let (text, numbers) = report(&dir).unwrap();
        assert_eq!(numbers["recording"]["skipScreenGui"], true);
        assert!(text.contains("PlayerGui ScreenGuis"), "{text}");
        assert!(text.contains("0:150"), "{text}");
        assert!(text.contains("chrome.exe"), "{text}");
        assert!(text.contains("error x2"), "{text}");
        assert_eq!(numbers["hitches"], json!(1));
        assert_eq!(numbers["ms"][0], 16.6);
        assert_eq!(numbers["stages"]["guiDrawn"][1], 19.0);
        assert!(text.contains("guiDrawn") && text.contains("overlap"), "{text}");
        let (text, numbers) = compare(&dir, &dir).unwrap();
        assert_eq!(numbers["frames"], json!(200));
        assert_eq!(numbers["stages"]["guiDrawn"]["b"][2], 19.8);
        assert!(text.contains("guiDrawn") && text.contains("overlap"), "{text}");
        assert!(text.contains("+0.00"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
