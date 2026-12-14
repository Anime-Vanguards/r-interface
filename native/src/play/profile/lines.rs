//! A replay's output against the run's, line by line: which lines the run printed that the replay did not (`missing`) and
//! which the replay printed that the run did not (`extra`). A count says only that something differs; the lines name it (an
//! engine fix that stops a spurious event drops the game's warning about it, and that warning is the cause).
//!
//! Lines are the same when their place, side, kind and message are; their times are reported, not compared, so a line that
//! moved a frame is no difference here (the checkpoints and the clock tape already name a frame that moved).

use serde_json::{Value, json};

/// What makes two output lines the same line: their place, side, kind and message, the message's addresses left out
type Key = (u64, String, String, String);

fn key(line: &Value) -> Key {
    (line["seg"].as_u64().unwrap_or(0), line["side"].as_str().unwrap_or("").into(), line["kind"].as_str().unwrap_or("").into(), without_addresses(line["message"].as_str().unwrap_or("")))
}

/// A message with each address (`0x` and six or more hex digits: a printed table's or function's, which another process
/// puts elsewhere) as `0x?`
fn without_addresses(message: &str) -> String {
    let mut out = String::with_capacity(message.len());
    let mut rest = message;
    while let Some(at) = rest.find("0x") {
        let digits = rest[at + 2..].bytes().take_while(u8::is_ascii_hexdigit).count();
        out.push_str(&rest[..at + 2]);
        if digits >= 6 {
            out.push('?');
        } else {
            out.push_str(&rest[at + 2..at + 2 + digits]);
        }
        rest = &rest[at + 2 + digits..];
    }
    out.push_str(rest);
    out
}

/// Where a line was printed: its place, then its time
fn at(line: &Value) -> (u64, f64) {
    (line["seg"].as_u64().unwrap_or(0), line["time"].as_f64().unwrap_or(0.0))
}

/// The run's lines a replay that ended at `end` (place, time) could have printed: those up to its end
pub fn within(recorded: &[Value], end: (u64, f64)) -> Vec<Value> {
    recorded.iter().filter(|line| at(line).0 < end.0 || (at(line).0 == end.0 && at(line).1 <= end.1)).cloned().collect()
}

/// Above this many cells the middle the two outputs don't share is compared by counts, not in order
const ORDERED_CELLS: usize = 4_000_000;

/// The run's lines the replay is missing and the replay's lines the run doesn't have, each in its own order: the longest
/// common subsequence of the two, after their shared start and end (both in order). A very long differing middle is compared
/// by how often each line occurs instead.
pub fn differences(recorded: &[Value], replayed: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let (recorded_keys, replayed_keys): (Vec<Key>, Vec<Key>) = (recorded.iter().map(key).collect(), replayed.iter().map(key).collect());
    let prefix = recorded_keys.iter().zip(&replayed_keys).take_while(|(a, b)| a == b).count();
    let suffix = recorded_keys[prefix..].iter().rev().zip(replayed_keys[prefix..].iter().rev()).take_while(|(a, b)| a == b).count();
    let run = &recorded[prefix..recorded.len() - suffix];
    let own = &replayed[prefix..replayed.len() - suffix];
    let run_keys = &recorded_keys[prefix..recorded.len() - suffix];
    let own_keys = &replayed_keys[prefix..replayed.len() - suffix];
    if run.len() * own.len() > ORDERED_CELLS {
        return by_counts(run, own);
    }
    // (lengths of the longest common subsequence of run[i..] and own[j..])
    let width = own.len() + 1;
    let mut table = vec![0u32; (run.len() + 1) * width];
    for i in (0..run.len()).rev() {
        for j in (0..own.len()).rev() {
            table[i * width + j] = if run_keys[i] == own_keys[j] { table[(i + 1) * width + j + 1] + 1 } else { table[(i + 1) * width + j].max(table[i * width + j + 1]) };
        }
    }
    let (mut missing, mut extra) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    while i < run.len() && j < own.len() {
        if run_keys[i] == own_keys[j] {
            i += 1;
            j += 1;
        } else if table[(i + 1) * width + j] >= table[i * width + j + 1] {
            missing.push(run[i].clone());
            i += 1;
        } else {
            extra.push(own[j].clone());
            j += 1;
        }
    }
    missing.extend(run[i..].iter().cloned());
    extra.extend(own[j..].iter().cloned());
    (missing, extra)
}

/// [`differences`] by how often each line occurs: the surplus occurrences on each side, in their own order
fn by_counts(run: &[Value], own: &[Value]) -> (Vec<Value>, Vec<Value>) {
    use std::collections::HashMap;
    let surplus = |a: &[Value], b: &[Value]| {
        let mut left: HashMap<Key, usize> = HashMap::new();
        for line in b {
            *left.entry(key(line)).or_default() += 1;
        }
        a.iter()
            .filter(|line| match left.get_mut(&key(line)) {
                Some(count) if *count > 0 => {
                    *count -= 1;
                    false
                }
                _ => true,
            })
            .cloned()
            .collect::<Vec<_>>()
    };
    (surplus(run, own), surplus(own, run))
}

/// A line as a difference names it (`missing` or `extra`): where, which side, what
pub fn named(line: &Value, how: &str) -> Value {
    let mut named = json!({"how": how, "seg": line["seg"], "time": line["time"], "side": line["side"], "kind": line["kind"], "message": line["message"]});
    if let Some(trace) = line["trace"].as_str().filter(|trace| !trace.is_empty()) {
        named["trace"] = json!(trace);
    }
    named
}

/// The earliest of the differences (by place, then time) at or after `from`
pub fn first_from(missing: &[Value], extra: &[Value], from: (u64, f64)) -> Option<Value> {
    let lines = missing.iter().map(|line| (line, "missing")).chain(extra.iter().map(|line| (line, "extra")));
    lines.filter(|(line, _)| at(line) >= from).min_by(|a, b| at(a.0).partial_cmp(&at(b.0)).unwrap_or(std::cmp::Ordering::Equal)).map(|(line, how)| named(line, how))
}

/// A difference in a line of text: `missing at place 0 4.843 s: client warn "..."`
pub fn describe(named: &Value) -> String {
    let time = named["time"].as_f64().map(|time| format!("{time:.3} s")).unwrap_or_else(|| "?".into());
    let trace = named["trace"].as_str().and_then(|trace| trace.lines().next()).map(|line| format!(" ({line})")).unwrap_or_default();
    format!(
        "{} at place {} {time}: {} {} {:?}{trace}",
        named["how"].as_str().unwrap_or("?"),
        named["seg"],
        named["side"].as_str().unwrap_or("?"),
        named["kind"].as_str().unwrap_or("?"),
        named["message"].as_str().unwrap_or("")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time: f64, side: &str, kind: &str, message: &str) -> Value {
        json!({"seg": 0, "time": time, "side": side, "kind": kind, "message": message})
    }

    /// The case that named the change in 000923's replay (r-interface 1871555 stopped a spurious LastInputTypeChanged on the
    /// first mouse move): the run printed one warning the replay does not, and every line after it is the same, so the replay
    /// misses that line alone
    #[test]
    fn a_line_the_replay_no_longer_prints_is_named_alone() {
        let warning = line(4.843, "client", "warn", "LastInputType Change listener called with current type.");
        let run = vec![line(2.9, "server", "warn", "a"), warning.clone(), line(5.1, "client", "warn", "b"), line(5.7, "server", "warn", "a")];
        let replay = vec![line(2.9, "server", "warn", "a"), line(5.1, "client", "warn", "b"), line(5.7, "server", "warn", "a")];
        let (missing, extra) = differences(&run, &replay);
        assert_eq!(missing, vec![warning]);
        assert!(extra.is_empty());
        let first = first_from(&missing, &extra, (0, 4.8)).unwrap();
        assert_eq!(describe(&first), "missing at place 0 4.843 s: client warn \"LastInputType Change listener called with current type.\"");
        assert_eq!(first_from(&missing, &extra, (0, 5.0)), None);
    }

    /// A printed table's address is another in every process (000923's `[Player Data]: table: 0x...` on the server)
    #[test]
    fn lines_that_differ_only_in_an_address_are_the_same() {
        let run = vec![line(0.05, "server", "print", "[Player Data]: table: 0x00000294febc1bd0")];
        let replay = vec![line(0.05, "server", "print", "[Player Data]: table: 0x000001c6b8dd7760")];
        assert_eq!(differences(&run, &replay), (vec![], vec![]));
        assert_eq!(without_addresses("0x1f of 0xABCDEF12 and 0x"), "0x1f of 0x? and 0x");
        assert_ne!(differences(&[line(1.0, "client", "print", "0x10")], &[line(1.0, "client", "print", "0x11")]), (vec![], vec![]));
    }

    #[test]
    fn lines_that_moved_in_time_are_the_same_and_new_ones_are_extra() {
        let run = vec![line(1.0, "client", "print", "x"), line(2.0, "client", "print", "y")];
        let replay = vec![line(1.1, "client", "print", "x"), line(1.5, "server", "error", "new"), line(2.0, "client", "print", "y")];
        let (missing, extra) = differences(&run, &replay);
        assert!(missing.is_empty());
        assert_eq!(extra, vec![line(1.5, "server", "error", "new")]);
        assert_eq!(differences(&run, &run), (vec![], vec![]));
    }

    #[test]
    fn a_long_differing_middle_is_compared_by_counts() {
        let run: Vec<Value> = (0..2100).map(|n| line(n as f64, "client", "print", &format!("r{}", n % 7))).collect();
        let mut replay: Vec<Value> = (0..2100).map(|n| line(n as f64, "client", "print", &format!("r{}", (n + 3) % 7))).collect();
        replay.push(line(9999.0, "client", "print", "only here"));
        let (_, extra) = differences(&run, &replay);
        assert!(extra.iter().any(|line| line["message"] == "only here"));
    }

    #[test]
    fn a_replay_that_stopped_early_is_compared_to_the_run_up_to_its_end() {
        let run = vec![line(1.0, "client", "print", "x"), json!({"seg": 0, "time": 9.0, "side": "client", "kind": "print", "message": "later"}), json!({"seg": 1, "time": 0.5, "side": "client", "kind": "print", "message": "next place"})];
        assert_eq!(within(&run, (0, 4.9)).len(), 1);
        assert_eq!(within(&run, (1, 0.0)).len(), 2);
        assert_eq!(within(&run, (1, 0.5)).len(), 3);
    }
}
