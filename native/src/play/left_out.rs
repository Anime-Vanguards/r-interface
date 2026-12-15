//! What a play run's frames left out, by reason: frames whose draw failed (the window kept showing its last frame, world
//! and GUI alike), world GUIs r-object drew no texture for, assets the world drew without, and images the GUI drew without
//! (each said once: gui_images.rs). Each reason is said when it
//! first comes, then with its count while it repeats (a frame's every few seconds, the others' every minute: an asset
//! missing for good would fill the log), and the run's counts go into its frame times
//! (`r-interface play: frame times`, the session's `stats`) and the overlay. A window whose frames fail on and off looks like a
//! world animating at a few frames a second; without these counts nothing in the log says so.
//!
//! `R_INTERFACE_PLAY_LEFT_OUT=0`: none of it (a failed frame is printed once when the frames start failing, as before).

use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

/// What a frame left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// The frame itself: its draw failed, and the window showed the frame before
    Frame,
    /// A world GUI (SurfaceGui, BillboardGui) r-object drew without, for a reason other than where the camera is
    WorldGui,
    /// An asset the world drew without (a mesh, a texture)
    Asset,
    /// An image a GUI drew without, on the screen or in the world
    GuiImage,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Frame => "frame",
            Kind::WorldGui => "worldGui",
            Kind::Asset => "asset",
            Kind::GuiImage => "guiImage",
        }
    }

    /// What one of them is called in the log.
    fn noun(self, count: u64) -> &'static str {
        match (self, count) {
            (Kind::Frame, 1) => "frame not drawn (the window showed the one before)",
            (Kind::Frame, _) => "frames not drawn (the window showed the one before)",
            (Kind::WorldGui, 1) => "world GUI not drawn",
            (Kind::WorldGui, _) => "world GUIs not drawn",
            (Kind::Asset, 1) => "asset left out of the world",
            (Kind::Asset, _) => "assets left out of the world",
            (Kind::GuiImage, 1) => "image left out of the GUI",
            (Kind::GuiImage, _) => "images left out of the GUI",
        }
    }
}

/// One reason's counts.
struct Tally {
    total: u64,
    /// Since it was last said
    unsaid: u64,
    /// The reason as it came last (its numbers as they were)
    latest: String,
}

/// Every reason's counts (module docs).
pub struct LeftOut {
    /// Every one noted since last taken, as it came (a replay's [`LeftOut::log`]): none kept unless asked
    log: Option<Vec<(Kind, String, Option<String>)>>,
    /// By kind and reason with its numbers masked (`3980 parts: ... (2292 of 2293 MB in use)` is one reason)
    tallies: BTreeMap<(Kind, String), Tally>,
    /// When the frames' reasons were last said with their counts, and the others'
    said: Option<Instant>,
    said_slow: Option<Instant>,
    every: Duration,
    every_slow: Duration,
    on: bool,
}

impl Default for LeftOut {
    fn default() -> Self {
        Self::new(enabled())
    }
}

/// `R_INTERFACE_PLAY_LEFT_OUT=0` turns the counts off.
pub fn enabled() -> bool {
    std::env::var("R_INTERFACE_PLAY_LEFT_OUT").map_or(true, |value| value != "0")
}

/// A skipped world GUI's reason that only says where the camera is, or what the place asked for: Roblox leaves those out
/// too, so they are no fault to count (r-object render::guis plan_with_skips, scene::guis).
pub fn ordinary_gui_skip(reason: &str) -> bool {
    const ORDINARY: [&str; 16] = [
        "disabled",
        "facing away from camera",
        "outside view frustum",
        "behind near plane",
        "beyond MaxDistance",
        "beyond NameDisplayDistance",
        "hidden behind a part",
        "zero pixel size",
        "zero canvas size",
        "the local character's own",
        "ScreenGui outside PlayerGui",
        "R_OBJECT_NO_GUIS set",
        "adornee not in world",
        "adornee has no CFrame",
        "no BasePart adornee",
        "no part, attachment or model adornee",
    ];
    ORDINARY.contains(&reason)
}

/// What kind of cause left something out, by its reason: `gpu-memory` (the GPU memory the system gives the process ran short),
/// `network` (a download that failed for now: HTTP 5xx, 429, a time-out or a dropped connection), `refused` (an asset the
/// server refuses: any other HTTP 4xx, moderation), else `other`.
pub fn class(reason: &str) -> &'static str {
    let lower = reason.to_ascii_lowercase();
    let status = |prefix: &str| lower.match_indices("http ").any(|(at, _)| lower[at + 5..].starts_with(prefix));
    if lower.contains("gpu memory") || lower.contains("out of memory") {
        "gpu-memory"
    } else if status("5") || status("429") || lower.contains("timed out") || lower.contains("time out") || lower.contains("connection") {
        "network"
    } else if status("4") || lower.contains("moderation") {
        "refused"
    } else {
        "other"
    }
}

/// Whether a class depends on the moment, not the build: what else used the GPU, how the network was ([`class`])
pub fn transient(class: &str) -> bool {
    matches!(class, "gpu-memory" | "network")
}

/// A reason as the same cause in another run says it: without the parts' count at its start and the memory figures (`3767
/// parts: GPU memory nearly full ... (4657 of 5031 MB in use)` is `parts: GPU memory nearly full ...`)
pub fn key(reason: &str) -> String {
    let mut text = reason.trim();
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && text[digits..].starts_with(" parts:") {
        text = &text[digits + 1..];
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        let Some(close) = rest[open..].find(')') else { break };
        let inside = &rest[open + 1..open + close];
        out.push_str(&rest[..open]);
        if !inside.ends_with("MB in use") {
            out.push_str(&rest[open..=open + close]);
        }
        rest = &rest[open + close + 1..];
    }
    out.push_str(rest);
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Why a frame was not drawn, from its world's draw and its GUI's: the world's error first, as the frame's
/// ([`super::Play::draw`]); none when both drew.
pub fn frame_failure(world: Option<&anyhow::Error>, gui: Option<&anyhow::Error>) -> Option<String> {
    world.map(|error| format!("the world: {error:#}")).or_else(|| gui.map(|error| format!("the GUI: {error:#}")))
}

/// A reason with each run of digits (and the decimal points among them) as `#`, so counts and sizes in it don't split it.
fn masked(reason: &str) -> String {
    let mut out = String::with_capacity(reason.len());
    let mut in_number = false;
    for character in reason.chars() {
        let digit = character.is_ascii_digit() || (in_number && character == '.');
        if digit {
            if !in_number {
                out.push('#');
            }
        } else {
            out.push(character);
        }
        in_number = digit;
    }
    out
}

impl LeftOut {
    pub fn new(on: bool) -> Self {
        Self { log: None, tallies: BTreeMap::new(), said: None, said_slow: None, every: Duration::from_secs(5), every_slow: Duration::from_secs(60), on }
    }

    /// Keeps every one noted from now on, whether or not the counts are on, until [`LeftOut::take`] (a replay names what each frame
    /// left out: profile/replay.rs)
    pub fn log(&mut self) {
        self.log.get_or_insert_with(Vec::new);
    }

    /// The ones noted since last taken (none unless [`LeftOut::log`])
    pub fn take(&mut self) -> Vec<(Kind, String, Option<String>)> {
        self.log.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Whether it counts anything (`R_INTERFACE_PLAY_LEFT_OUT`).
    pub fn on(&self) -> bool {
        self.on
    }

    /// One left out for `reason` (`about`: what it was, a world GUI's path, said beside the reason but not counted apart):
    /// the line to say now when the reason is new.
    pub fn note(&mut self, kind: Kind, reason: &str, about: Option<&str>) -> Option<String> {
        if let Some(log) = self.log.as_mut() {
            log.push((kind, reason.to_string(), about.map(str::to_string)));
        }
        if !self.on {
            return None;
        }
        let tally = self.tallies.entry((kind, masked(reason))).or_insert_with(|| Tally { total: 0, unsaid: 0, latest: String::new() });
        tally.total += 1;
        tally.latest.clear();
        if let Some(about) = about {
            tally.latest.push_str(about);
            tally.latest.push_str(": ");
        }
        tally.latest.push_str(reason);
        if tally.total == 1 {
            return Some(format!("r-interface play: {}: {}", kind.noun(1), tally.latest));
        }
        tally.unsaid += 1;
        None
    }

    /// The GUI image `uri` that failed for `why`: the line to say when that is new. It failed once, however many frames draw
    /// without it, so it is counted once, and apart from an image whose id differs (its digits are not masked). `about`: the
    /// instance that shows it; `clean`: the id and the reason as the log may show them. A replay's [`LeftOut::log`] has none
    /// of them: the frame a download fails in is no frame's doing.
    pub fn note_image(&mut self, uri: &str, why: &str, about: impl FnOnce() -> String, clean: impl Fn(&str) -> String) -> Option<String> {
        if !self.on {
            return None;
        }
        let std::collections::btree_map::Entry::Vacant(entry) = self.tallies.entry((Kind::GuiImage, format!("{uri}: {why}"))) else { return None };
        let latest = format!("{}: {}: {}", about(), clean(uri), clean(why));
        let line = format!("r-interface play: {}: {latest}", Kind::GuiImage.noun(1));
        entry.insert(Tally { total: 1, unsaid: 0, latest });
        Some(line)
    }

    /// The lines for the reasons that came again since they were last said (`now`): a frame's at most every few seconds,
    /// the others' every minute.
    pub fn due(&mut self, now: Instant) -> Vec<String> {
        let mut lines = Vec::new();
        if !self.on {
            return lines;
        }
        for slow in [false, true] {
            let (said, every) = if slow { (&mut self.said_slow, self.every_slow) } else { (&mut self.said, self.every) };
            // (the first look starts the clock: a reason is said when it comes, its count after a while)
            let Some(last) = *said else {
                *said = Some(now);
                continue;
            };
            if now.duration_since(last) < every {
                continue;
            }
            let seconds = now.duration_since(last).as_secs_f64();
            *said = Some(now);
            for ((kind, _), tally) in &mut self.tallies {
                if (*kind != Kind::Frame) != slow || tally.unsaid == 0 {
                    continue;
                }
                lines.push(format!("r-interface play: {} {} in the last {seconds:.0} s ({} in all): {}", tally.unsaid, kind.noun(tally.unsaid), tally.total, tally.latest));
                tally.unsaid = 0;
            }
        }
        lines
    }

    /// The frames whose draw failed, so far.
    pub fn frames(&self) -> u64 {
        self.tallies.iter().filter(|((kind, _), _)| *kind == Kind::Frame).map(|(_, tally)| tally.total).sum()
    }

    /// The most frequent reason a frame was not drawn, with its count.
    pub fn top_frame_reason(&self) -> Option<(&str, u64)> {
        self.tallies.iter().filter(|((kind, _), _)| *kind == Kind::Frame).max_by_key(|(_, tally)| tally.total).map(|(_, tally)| (tally.latest.as_str(), tally.total))
    }

    /// The run's counts: `{"framesNotDrawn": n, "reasons": [{"kind", "count", "reason"}...]}`, most frequent first; none
    /// when off.
    pub fn summary(&self) -> Option<Value> {
        if !self.on {
            return None;
        }
        let mut reasons: Vec<(&Kind, &Tally)> = self.tallies.iter().map(|((kind, _), tally)| (kind, tally)).collect();
        reasons.sort_by(|a, b| b.1.total.cmp(&a.1.total).then(a.0.cmp(b.0)));
        let reasons: Vec<Value> = reasons.into_iter().map(|(kind, tally)| json!({"kind": kind.name(), "count": tally.total, "reason": tally.latest})).collect();
        Some(json!({"framesNotDrawn": self.frames(), "reasons": reasons}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LOAD-1's copy of the 000923 reference exe drew two faces blank at frame 7521: the GPU memory the system gave it ran short
    /// and two texture transcodes got HTTP 503. Those depend on the moment; a moderation refusal does not
    #[test]
    fn a_reason_says_whether_it_depends_on_the_moment() {
        let gpu = "SummonScene.Ghoul.Wings.Right.WingEndAttachments.EffAt.BlackMist: r-object-transcode:image@8:rbxassetid://96431959329860: GPU memory nearly full: this scene needs more than this GPU holds; render fewer parts at a time (4721 of 5178 MB in use) (its particles are not drawn)";
        let parts = "3767 parts: GPU memory nearly full: this scene needs more than this GPU holds; render fewer parts at a time (4657 of 5031 MB in use)";
        let http = "rbxassetid://114838106062578: its texture transcode did not load (rbxassetid://114838106062578: HTTP 503); drew the uploaded image instead";
        let refused = "MainLobby.Assets.Model~173.Model.Model.Part.Attachment.Fog: rbxassetid://111564993816968: HTTP 403, rejected by Roblox moderation (its particles are not drawn)";
        assert_eq!([class(gpu), class(parts), class(http), class(refused), class("a mesh with no vertices")], ["gpu-memory", "gpu-memory", "network", "refused", "other"]);
        assert!(transient(class(gpu)) && transient(class(http)) && !transient(class(refused)) && !transient("other"));
        assert_eq!(key(parts), key("3780 parts: GPU memory nearly full: this scene needs more than this GPU holds; render fewer parts at a time (4700 of 5000 MB in use)"));
        assert_eq!(key(parts), "parts: GPU memory nearly full: this scene needs more than this GPU holds; render fewer parts at a time");
        assert_eq!(key(gpu), "SummonScene.Ghoul.Wings.Right.WingEndAttachments.EffAt.BlackMist: r-object-transcode:image@8:rbxassetid://96431959329860: GPU memory nearly full: this scene needs more than this GPU holds; render fewer parts at a time (its particles are not drawn)");
        assert_eq!(key(http), http);
        let mut left = LeftOut::new(false);
        assert!(left.take().is_empty());
        left.log();
        left.note(Kind::Asset, http, None);
        assert_eq!(left.take(), vec![(Kind::Asset, http.to_string(), None)]);
        assert!(left.take().is_empty());
    }

    #[test]
    fn a_reason_is_said_first_then_with_its_count() {
        let mut left = LeftOut::new(true);
        let start = Instant::now();
        assert_eq!(left.note(Kind::Frame, "3980 parts: GPU memory nearly full (2292 of 2293 MB in use)", None).as_deref(), Some("r-interface play: frame not drawn (the window showed the one before): 3980 parts: GPU memory nearly full (2292 of 2293 MB in use)"));
        assert!(left.due(start).is_empty(), "nothing came again yet");
        for used in 0..40 {
            assert_eq!(left.note(Kind::Frame, &format!("3980 parts: GPU memory nearly full (22{used} of 2293 MB in use)"), None), None, "the same reason with other numbers");
        }
        assert!(left.due(start + Duration::from_secs(1)).is_empty(), "said at most every few seconds");
        let lines = left.due(start + Duration::from_secs(6));
        assert_eq!(lines, vec!["r-interface play: 40 frames not drawn (the window showed the one before) in the last 6 s (41 in all): 3980 parts: GPU memory nearly full (2239 of 2293 MB in use)".to_string()]);
        assert!(left.due(start + Duration::from_secs(12)).is_empty(), "nothing new since");
        assert_eq!(left.frames(), 41);
        let summary = left.summary().unwrap();
        assert_eq!(summary["framesNotDrawn"], 41);
        assert_eq!(summary["reasons"][0]["count"], 41);
    }

    #[test]
    fn kinds_count_apart_and_off_counts_nothing() {
        let mut left = LeftOut::new(true);
        assert_eq!(
            left.note(Kind::WorldGui, "r-interface failed: GPU memory nearly full", Some("Workspace.Camera.Panel.Story.Hex")).as_deref(),
            Some("r-interface play: world GUI not drawn: Workspace.Camera.Panel.Story.Hex: r-interface failed: GPU memory nearly full")
        );
        assert_eq!(left.note(Kind::WorldGui, "r-interface failed: GPU memory nearly full", Some("Workspace.Camera.Panel.Raid.Hex")), None, "another GUI, the same reason");
        let start = Instant::now();
        assert!(left.due(start).is_empty(), "the first look starts the clock");
        left.note(Kind::WorldGui, "r-interface failed: GPU memory nearly full", Some("Workspace.Camera.Panel.Story.Hex"));
        assert!(left.due(start + Duration::from_secs(6)).is_empty(), "a world GUI's count is said every minute, not every few seconds");
        assert_eq!(
            left.due(start + Duration::from_secs(61)),
            vec!["r-interface play: 2 world GUIs not drawn in the last 61 s (3 in all): Workspace.Camera.Panel.Story.Hex: r-interface failed: GPU memory nearly full".to_string()]
        );
        left.note(Kind::Frame, "missing shaped glyph 2|11.57025|92|0", None);
        left.note(Kind::Frame, "missing shaped glyph 2|7.43802|20|0", None);
        assert_eq!(left.frames(), 2, "one reason, the glyph's numbers masked");
        assert_eq!(left.top_frame_reason(), Some(("missing shaped glyph 2|7.43802|20|0", 2)));
        let summary = left.summary().unwrap();
        assert_eq!(summary["reasons"].as_array().unwrap().len(), 2);
        let mut off = LeftOut::new(false);
        assert_eq!(off.note(Kind::Frame, "x", None), None);
        assert_eq!(off.frames(), 0);
        assert!(off.summary().is_none());
    }

    #[test]
    fn a_gui_image_is_said_once_for_each_reason() {
        let mut left = LeftOut::new(true);
        left.log();
        let mut note = |uri: &str, why: &str| left.note_image(uri, why, || "Players.Player.PlayerGui.Hud.Icon".into(), str::to_string);
        assert_eq!(note("rbxassetid://11", "HTTP 403").as_deref(), Some("r-interface play: image left out of the GUI: Players.Player.PlayerGui.Hud.Icon: rbxassetid://11: HTTP 403"));
        assert!(note("rbxassetid://12", "HTTP 403").is_some(), "another image, though only its digits differ");
        assert!(note("rbxassetid://11", "HTTP 403").is_none(), "the same image for the same reason");
        assert!(note("rbxassetid://11", "HTTP 404").is_some(), "another reason");
        assert!(left.take().is_empty(), "none in a replay's log");
        assert!(left.due(Instant::now()).is_empty() && left.due(Instant::now() + Duration::from_secs(600)).is_empty(), "never said again");
        assert_eq!(left.summary().unwrap()["reasons"].as_array().unwrap().len(), 3);
        assert_eq!(LeftOut::new(false).note_image("rbxassetid://11", "HTTP 403", String::new, str::to_string), None);
    }

    /// A frame whose GUI failed on a text whose glyph was stranded (as every such frame did before r-interface eedb11c, and does
    /// under R_INTERFACE_PLAY_TEXT_SKIP=0) is counted under that reason and said with its count: the window then showed its last
    /// frame, world included, and the log said only the glyph's key, never that its frames stood still.
    #[test]
    fn a_frame_failed_on_a_stranded_glyph_shows_in_the_counts() {
        let mut scene = crate::scene::SceneStore::default();
        scene.apply(&json!({"viewport":{"width":100,"height":50,"scale":1},"fonts":[{"file":"intentionally-unavailable-font.ttf"}],"nodes":[{"id":1,"rect":[0,0,40,20],"bg":{"color":[1,0,0]}},{"id":2,"rect":[0,0,40,20],"text":{"weight":400,"color":[1,1,1],"lines":[{"glyphs":[[0,41,0,18]]}]}}],"layers":[{"draw":[1,2]}],"images":[]})).unwrap();
        let assets = crate::assets::AssetStore::new(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap(), true);
        let error = crate::render::DrawPreparer::new().prepare(&scene, &assets).expect_err("a GUI whose text has no glyph fails, as play's did before");
        let mut left = LeftOut::new(true);
        let start = Instant::now();
        let reason = frame_failure(None, Some(&error)).expect("the frame failed");
        let first = left.note(Kind::Frame, &reason, None).expect("said at once");
        assert!(first.contains("frame not drawn") && first.contains("the GUI: missing shaped glyph 0|18|41|0"), "{first}");
        left.due(start);
        for _ in 0..89 {
            assert_eq!(left.note(Kind::Frame, &frame_failure(None, Some(&error)).unwrap(), None), None);
        }
        let lines = left.due(start + Duration::from_secs(5));
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("r-interface play: 89 frames not drawn") && lines[0].contains("(90 in all)"), "{}", lines[0]);
        assert_eq!(left.summary().unwrap()["framesNotDrawn"], 90);
        assert_eq!(frame_failure(None, None), None, "a frame drawn");
    }

    #[test]
    fn where_the_camera_is_is_no_fault() {
        assert!(ordinary_gui_skip("outside view frustum"));
        assert!(!ordinary_gui_skip("r-interface failed: GPU memory nearly full"));
        assert!(!ordinary_gui_skip("texture unavailable"));
    }
}
