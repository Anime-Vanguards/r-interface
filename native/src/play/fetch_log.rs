//! The asset files a window's place downloads beside its frames (the emulator's `fetches`): an animation's clip, an
//! EditableImage's image, a mesh, a sound, an InsertService model. A script that asks for one the caches lack goes on
//! without it, as on a Roblox client, and the file arrives between two later frames. LoadAnimation waited for each download
//! in turn: four clips asked for by one click held a window's frame for 849 ms.
//!
//! When a download ends is not a run's to repeat, so each logged frame keeps the files it asked for and lacked and the files
//! that arrived before it ([`Frame`]). A replay is given the run's ([`Plan::Replay`]): the same calls find a file missing,
//! whatever the replay's caches hold, and each file arrives before the same frame, waited for there. A replay that asks for
//! other files than the run did in a frame names that ([`Play::fetch_difference`]).
//!
//! The place's opening downloads at the call, as a headless run does throughout: it shows no frame yet, and its run is then
//! every run's. `R_INTERFACE_PLAY_LIVE_FETCHES=0`: so does a window.
//!
//! A window also has the place's model bundles made ready beside its frames, downloaded and converted on threads of their
//! own (the emulator's `model_assets::prepare_ahead`): what a script's first look at one makes is the same either way, so a
//! replay leaves them to the look.

use super::Play;
use crate::engine::fetches::{self, Arrival, Mode};

/// In [`super::sides`] order. An omitted field means no files on any side.
pub type Sides<T> = Vec<Vec<T>>;

/// How a place fetches once it is open ([`super::Options::fetches`])
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Plan {
    /// A window: beside its frames
    Live,
    /// A replay of a window's run: where the run did, whose frames asked for these files
    Replay(Sides<String>),
}

/// A file that arrived, and why when it could not be had
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct File {
    pub file: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A frame's fetches: what arrived before it, and what it asked for that was not there
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Frame {
    #[serde(default, skip_serializing_if = "none")]
    pub arrived: Sides<File>,
    #[serde(default, skip_serializing_if = "none")]
    pub asked: Sides<String>,
}

fn none<T>(sides: &Sides<T>) -> bool {
    sides.iter().all(Vec::is_empty)
}

impl Frame {
    /// Nothing asked for and nothing arrived (a logged frame leaves it out)
    pub fn is_empty(&self) -> bool {
        none(&self.arrived) && none(&self.asked)
    }
}

/// How a window's place fetches
pub fn window_plan() -> Option<Plan> {
    (std::env::var("R_INTERFACE_PLAY_LIVE_FETCHES").as_deref() != Ok("0")).then_some(Plan::Live)
}

/// How a replay of `frames`, a place's log, fetches when its run was a window's that fetched beside its frames (`live`)
pub fn replay_plan<'a>(live: bool, frames: impl Iterator<Item = &'a Frame>) -> Option<Plan> {
    live.then(|| {
        let mut files = Sides::default();
        for frame in frames {
            files.resize_with(files.len().max(frame.asked.len()), Vec::new);
            for (side, asked) in files.iter_mut().zip(&frame.asked) {
                side.extend(asked.iter().cloned());
            }
        }
        Plan::Replay(files)
    })
}

impl Play {
    /// The place is open: from here on its downloads run beside its frames, where its options say so
    pub(super) fn begin_fetches(&self) {
        let Some(plan) = &self.options.fetches else { return };
        // (a live window's model bundles, downloaded and converted beside its frames: a script's first look at one held a frame
        // while it was; R_INTERFACE_PLAY_BUNDLES_AHEAD=0 leaves them to that look)
        let ahead = *plan == Plan::Live && std::env::var("R_INTERFACE_PLAY_BUNDLES_AHEAD").as_deref() != Ok("0");
        for (index, side) in super::sides(&self.host.engine).enumerate() {
            let mode = match plan {
                Plan::Live => Mode::Live,
                Plan::Replay(files) => Mode::Replay(files.get(index).cloned().unwrap_or_default()),
            };
            side.with(move |engine| {
                fetches::begin(engine, mode);
                if ahead {
                    crate::engine::project::model_assets::prepare_ahead(engine);
                }
            });
        }
    }

    /// What the run's frame fetched, for the replayed frame about to step
    pub fn give_fetches(&mut self, frame: &Frame) {
        self.given_fetches = Some(frame.clone());
    }

    /// Before a frame steps: the files whose downloads ended arrive (never waited for), or in a replay those that arrived here
    /// in the run
    pub(super) fn take_fetches(&mut self) -> Frame {
        let mut frame = Frame::default();
        if self.options.fetches.is_none() {
            return frame;
        }
        let given = matches!(self.options.fetches, Some(Plan::Replay(_))).then(|| self.given_fetches.clone().unwrap_or_default());
        for (index, side) in super::sides(&self.host.engine).enumerate() {
            match &given {
                None => {
                    let arrived = side.with(|engine| fetches::take(engine).into_iter().map(|arrival| File { file: arrival.file, error: arrival.error }).collect());
                    frame.arrived.push(arrived.unwrap_or_default());
                }
                Some(given) => {
                    let files = given.arrived.get(index).cloned().unwrap_or_default();
                    let arrivals: Vec<Arrival> = files.iter().map(|file| Arrival { file: file.file.clone(), error: file.error.clone() }).collect();
                    if let Some(Err(problem)) = side.with(move |engine| fetches::give(engine, &arrivals)) {
                        self.fetch_difference.get_or_insert(problem);
                    }
                    frame.arrived.push(files);
                }
            }
        }
        frame
    }

    /// After a frame stepped: the files it asked for, kept with its logged frame; a replay's checked against the run's
    pub(super) fn log_fetches(&mut self) {
        if self.options.fetches.is_none() {
            return;
        }
        let mut asked: Sides<_> = super::sides(&self.host.engine).map(|side| side.with(|engine| fetches::asked(engine)).unwrap_or_default()).collect();
        if none(&asked) {
            asked.clear();
        }
        if let Some(given) = self.given_fetches.take()
            && given.asked != asked
        {
            self.fetch_difference.get_or_insert_with(|| format!("it asked for the files {asked:?} and the run's for {:?}", given.asked));
        }
        if let Some(frame) = self.log.last_mut() {
            frame.fetches.asked = asked;
        }
    }

    /// The first difference between a replay's fetches and its run's, since the last asked
    pub fn fetch_difference(&mut self) -> Option<String> {
        self.fetch_difference.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_keeps_what_it_asked_for_and_what_arrived() {
        let frame = Frame {
            arrived: vec![vec![File { file: "animations/1.rbxm".into(), error: None }, File { file: "images/2".into(), error: Some("no such asset".into()) }], Vec::new()],
            asked: Sides::default(),
        };
        let text = serde_json::to_string(&frame).unwrap();
        assert_eq!(text, r#"{"arrived":[[{"file":"animations/1.rbxm"},{"file":"images/2","error":"no such asset"}],[]]}"#);
        assert_eq!(serde_json::from_str::<Frame>(&text).unwrap(), frame);
        assert!(!frame.is_empty() && Frame::default().is_empty());
    }

    #[test]
    fn a_replay_knows_every_file_its_run_lacked() {
        let asked = |files: &[&[&str]]| Frame { asked: files.iter().map(|side| side.iter().map(|file| file.to_string()).collect()).collect(), ..Frame::default() };
        let frames = [asked(&[&["a"], &[], &["d"]]), Frame::default(), asked(&[&["b"], &["c"], &[]])];
        assert_eq!(replay_plan(true, frames.iter()), Some(Plan::Replay(vec![vec!["a".into(), "b".into()], vec!["c".into()], vec!["d".into()]])));
        // (a run that fetched at the call, or one from before this: its replay does too)
        assert_eq!(replay_plan(false, frames.iter()), None);
    }
}
