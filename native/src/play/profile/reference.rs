//! `profile replay --against <replay>`: a replay checked against another replay of the same profile instead of the run. After
//! an engine change that knowingly makes the game do something else (a fix that stops a spurious event, say), the run can
//! no longer be matched exactly; one replay on the changed build becomes the reference, and later builds are checked
//! exactly against it: its checkpoints, its screenshots, the frames where its clocks or fetches differed from the run's,
//! and its output.
//!
//! Every replay can be a reference: it keeps what one needs in its out folder (`replay.json` with the profile's identity and
//! the build that made it, `checkpoints.jsonl`, `clocks.jsonl`, `output.jsonl`, `shots/`). A reference made on another
//! profile is refused, and so is one a build made before replays kept these.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use super::{read_lines, replay::At};

/// A replay's files that make it a reference
pub const FRAMES: &str = "clocks.jsonl";
pub const SHOTS: &str = "shots";
/// The downloads it made, when made with `--keep-store`: a replay checked against it starts from a copy
pub const STORE: &str = "store";
/// What it left out, by frame ([`crate::play::left_out`]); a reference made before this kept none
pub const LEFT_OUT: &str = "leftout.jsonl";

/// What identifies a profile's run whatever folder it is in: the SHA-256 of its input log (every frame's input and clock
/// work, so two runs never share one), its first 16 hex digits
pub fn profile_id(dir: &Path) -> Result<String> {
    use sha2::{Digest, Sha256};
    let inputs = std::fs::read(dir.join("inputs.jsonl")).with_context(|| format!("{} has no input log", dir.display()))?;
    Ok(Sha256::digest(&inputs).iter().take(8).map(|byte| format!("{byte:02x}")).collect())
}

/// The file a replay keeps the frame it drew at a screenshot's place and frame in
pub fn shot_file(out: &Path, at: At) -> PathBuf {
    out.join(SHOTS).join(format!("s{}-f{}.png", at.0, at.1))
}

/// A replay read as the reference of another
pub struct Reference {
    pub dir: PathBuf,
    /// Its `replay.json`: the build that made it (`build`), where it ended (`end`)
    pub summary: Value,
    pub checkpoints: Vec<Value>,
    /// Each frame's clock and fetch differences from the run (`{"clocks": ...}`, `{"fetches": ...}`, `{"what": ...}`)
    pub frames: HashMap<At, Vec<Value>>,
    pub output: Vec<Value>,
    /// The passing causes it left something out for, by frame: their class and key
    pub left: HashMap<At, std::collections::BTreeSet<(String, String)>>,
}

impl Reference {
    /// The replay in `dir`, refused unless it replayed the profile `profile_id` names and kept a reference's files
    pub fn read(dir: &Path, profile_id: &str) -> Result<Reference> {
        let dir = std::path::absolute(dir)?;
        let summary: Value = serde_json::from_slice(&std::fs::read(dir.join("replay.json")).with_context(|| format!("{} is no profile replay (no replay.json)", dir.display()))?)
            .with_context(|| format!("{}'s replay.json", dir.display()))?;
        let Some(theirs) = summary["profileId"].as_str() else {
            bail!("{} was replayed by a build that keeps no profile identity: replay the profile again with this build to make a reference", dir.display());
        };
        if theirs != profile_id {
            bail!("{} is a replay of another profile ({theirs}; this profile is {profile_id}): a reference must replay the same run", dir.display());
        }
        if !dir.join(FRAMES).is_file() || !dir.join("output.jsonl").is_file() || !dir.join("checkpoints.jsonl").is_file() {
            bail!("{} lacks a reference's files ({FRAMES}, output.jsonl, checkpoints.jsonl): replay the profile again to make one", dir.display());
        }
        let mut frames: HashMap<At, Vec<Value>> = HashMap::new();
        for mut entry in read_lines::<Value>(&dir.join(FRAMES)) {
            let at = (entry["seg"].as_u64().unwrap_or(0) as u32, entry["frame"].as_u64().unwrap_or(0) as usize);
            frames.entry(at).or_default().push(kind_of(&mut entry));
        }
        let mut left: HashMap<At, std::collections::BTreeSet<(String, String)>> = HashMap::new();
        for entry in read_lines::<Value>(&dir.join(LEFT_OUT)) {
            let class = entry["class"].as_str().unwrap_or_default();
            // (a grant under the pin says what that replay might have left out, not what it did: only this side's counts)
            if entry["kind"] == "Grant" {
                continue;
            }
            if crate::play::left_out::transient(class) {
                let at = (entry["seg"].as_u64().unwrap_or(0) as u32, entry["frame"].as_u64().unwrap_or(0) as usize);
                left.entry(at).or_default().insert((class.to_string(), entry["key"].as_str().unwrap_or_default().to_string()));
            }
        }
        Ok(Reference { checkpoints: read_lines(&dir.join("checkpoints.jsonl")), output: read_lines(&dir.join("output.jsonl")), frames, left, summary, dir })
    }

    /// The profile's screenshots as this replay drew them: each one it kept, at its absolute file
    pub fn shots(&self, recorded: &[Value]) -> Vec<Value> {
        recorded
            .iter()
            .filter_map(|shot| {
                let at = (shot["seg"].as_u64()? as u32, shot["frame"].as_u64()? as usize);
                let file = shot_file(&self.dir, at);
                file.is_file().then(|| {
                    let mut shot = shot.clone();
                    shot["file"] = json!(file);
                    shot
                })
            })
            .collect()
    }

    /// Where it ended (`--to`, or the run's end): nothing after it is expected of a replay checked against it
    pub fn end(&self) -> At {
        let end = &self.summary["end"];
        (end["seg"].as_u64().unwrap_or(0) as u32, end["frame"].as_u64().unwrap_or(0) as usize)
    }

    /// Where it ended, as a place and the time there
    pub fn end_time(&self) -> (u64, f64) {
        (self.summary["end"]["seg"].as_u64().unwrap_or(0), self.summary["end"]["time"].as_f64().unwrap_or(0.0))
    }

    /// Which build made it: `r-interface <commit or version>, engine <commit>, r-object <commit>`
    pub fn made_by(&self) -> String {
        let build = &self.summary["build"];
        let or = |value: &Value| value.as_str().map(|text| text.chars().take(10).collect::<String>()).unwrap_or_else(|| "?".into());
        let interface = build["rInterfaceCommit"].as_str().map(|commit| commit.chars().take(10).collect()).unwrap_or_else(|| format!("v{}", or(&build["r-interface"])));
        format!("r-interface {interface}, engine {}, r-object {}", or(&build["engine"]), or(&build["r-object"]))
    }
}

/// A frame difference's kind and text alone (`{"clocks": ...}`), its place and time left out
pub fn kind_of(entry: &mut Value) -> Value {
    let mut kind = serde_json::Map::new();
    for name in ["clocks", "fetches", "what"] {
        if let Some(value) = entry.get_mut(name) {
            kind.insert(name.into(), value.take());
        }
    }
    Value::Object(kind)
}

/// A frame's differences from what was expected of it: those found that the reference did not have there, then those the
/// reference had and this replay did not (`{"reference": ...}`). Without a reference every one found is a difference.
pub fn frame_differences(found: &[Value], expected: &[Value]) -> Vec<Value> {
    let mut differences: Vec<Value> = found.iter().filter(|entry| !expected.contains(entry)).cloned().collect();
    differences.extend(expected.iter().filter(|entry| !found.contains(entry)).map(|entry| json!({"reference": entry})));
    differences
}

/// A frame difference in words
pub fn describe(difference: &Value) -> String {
    let text = |entry: &Value| ["clocks", "fetches", "what"].iter().find_map(|name| entry[*name].as_str().map(str::to_string)).unwrap_or_else(|| entry.to_string());
    match difference.get("reference") {
        Some(theirs) => format!("the reference's replay found here: {}; this one did not", text(theirs)),
        None => text(difference),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("r-interface-reference-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A replay made on main after a knowing change (000923: since r-interface 3a4e342 the first mouse move is an InputChanged,
    /// not an InputBegan, so the client reads its clocks 8 fewer times at frame 388): a later build that does the same matches
    /// it, one that reads them as the run did, or otherwise, differs
    #[test]
    fn a_frame_matches_the_reference_where_it_differed_the_same_way() {
        let known = json!({"clocks": "the client read its clocks 8 fewer times than the run did"});
        assert!(frame_differences(std::slice::from_ref(&known), std::slice::from_ref(&known)).is_empty());
        let back = frame_differences(&[], std::slice::from_ref(&known));
        assert_eq!(back, vec![json!({"reference": known.clone()})]);
        assert_eq!(describe(&back[0]), "the reference's replay found here: the client read its clocks 8 fewer times than the run did; this one did not");
        let other = json!({"clocks": "the client read its clocks 3 fewer times than the run did"});
        assert_eq!(frame_differences(std::slice::from_ref(&other), std::slice::from_ref(&known)).len(), 2);
        assert_eq!(frame_differences(std::slice::from_ref(&other), &[]), vec![other]);
    }

    #[test]
    fn a_reference_of_another_profile_or_without_its_files_is_refused() {
        let profile = folder("profile");
        std::fs::write(profile.join("inputs.jsonl"), "{\"seg\":0,\"dt\":0.016}\n").unwrap();
        let id = profile_id(&profile).unwrap();
        assert_eq!(id.len(), 16);
        let other = folder("other");
        std::fs::write(other.join("inputs.jsonl"), "{\"seg\":0,\"dt\":0.017}\n").unwrap();
        assert_ne!(profile_id(&other).unwrap(), id);

        let replay = folder("replay");
        let error = |dir: &Path| Reference::read(dir, &id).err().map(|error| format!("{error:#}")).unwrap_or_default();
        assert!(error(&replay).contains("no profile replay"));
        std::fs::write(replay.join("replay.json"), r#"{"type": "profileReplayed"}"#).unwrap();
        assert!(error(&replay).contains("keeps no profile identity"));
        std::fs::write(replay.join("replay.json"), json!({"profileId": profile_id(&other).unwrap()}).to_string()).unwrap();
        assert!(error(&replay).contains("another profile"));
        std::fs::write(replay.join("replay.json"), json!({"profileId": id, "end": {"seg": 0, "frame": 400, "time": 4.9}, "build": {"r-interface": "0.27.0", "rInterfaceCommit": "664fe22a26b0", "engine": "359ccffd0def40da", "r-object": "fddfdf9a"}}).to_string()).unwrap();
        assert!(error(&replay).contains("lacks a reference's files"));

        for name in ["checkpoints.jsonl", "output.jsonl"] {
            std::fs::write(replay.join(name), "").unwrap();
        }
        std::fs::write(replay.join(LEFT_OUT), "{\"seg\":0,\"frame\":7,\"kind\":\"Grant\",\"class\":\"gpu-memory\",\"key\":\"g\"}\n{\"seg\":0,\"frame\":8,\"kind\":\"Asset\",\"class\":\"network\",\"key\":\"n\"}\n").unwrap();
        std::fs::write(replay.join(FRAMES), "{\"seg\":0,\"frame\":388,\"time\":4.84,\"clocks\":\"the client read its clocks 8 fewer times than the run did\"}\n").unwrap();
        std::fs::create_dir_all(replay.join(SHOTS)).unwrap();
        std::fs::write(shot_file(&replay, (0, 3493)), b"png").unwrap();
        let reference = Reference::read(&replay, &id).unwrap();
        assert_eq!(reference.frames[&(0, 388)], vec![json!({"clocks": "the client read its clocks 8 fewer times than the run did"})]);
        assert_eq!(reference.made_by(), "r-interface 664fe22a26, engine 359ccffd0d, r-object fddfdf9a");
        assert_eq!((reference.end(), reference.end_time()), ((0, 400), (0, 4.9)));
        assert!(!reference.left.contains_key(&(0, 7)), "a grant entry is the other side's, never read");
        assert!(reference.left[&(0, 8)].contains(&("network".to_string(), "n".to_string())));
        let shots = reference.shots(&[json!({"seg": 0, "frame": 3493, "file": "shots/s0-f3493.png"}), json!({"seg": 0, "frame": 5371, "file": "shots/s0-f5371.png"})]);
        assert_eq!(shots.len(), 1);
        assert_eq!(shots[0]["file"], json!(shot_file(&replay, (0, 3493))));
        for dir in [profile, other, replay] {
            let _ = std::fs::remove_dir_all(dir);
        }
    }
}
