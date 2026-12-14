//! Downloads what the game's models draw before a window asks for it.
//!
//! A window writes down what it drew and how long after the place opened ([`remember`]), and a build of the
//! game can bring such a log beside its place file ([`shipped`]). What the logs name is downloaded first, the
//! soonest drawn first, from before the place opens ([`opening`]). Then comes what else the place and every
//! model the engine has imported (`<state>/model-bundles`) name, the place's own first, while nothing on
//! screen waits for a download. A visit that no log names anything for downloads nothing ahead ([`downloads`]):
//! there, downloading what the place and models name beside the window made the files the window read from disk
//! slower (p95 135 to 168-356 ms in the owner's lobby), and the window's own log serves the next visit. All of it goes into r-object's disk cache, compressed as Roblox serves it (it
//! is decoded when drawn).
//! A run stops at [`MOST`] bytes, and before a drive it writes to goes under its free space ([`room`]).
//! `R_INTERFACE_PLAY_AHEAD=0` turns it off.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use r_object::r_object_assets::{Assets, Download, Fetcher, Transcode};

/// Downloads at once: the window's own share the rest of the connections.
const THREADS: usize = 8;
/// Downloads at once while the place opens: no window shares the connections yet.
const OPENING_THREADS: usize = 32;
/// A log holds no more lines than this: the last window's, then the earlier ones'.
const LOG_LINES: usize = 20_000;
/// Downloads handed over at a time: about one lookup's worth, so the next models are read meanwhile.
const OUTSTANDING: usize = 200;
/// One run downloads no more than this.
const MOST: u64 = 5_000_000_000;
/// Free space a drive keeps: the larger of this and a twentieth of the drive.
const FLOOR: u64 = 30_000_000_000;

/// A run's downloads ahead; dropping it ends them.
pub struct Ahead {
    stop: Arc<AtomicBool>,
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

/// On unless `R_INTERFACE_PLAY_AHEAD=0`: in the owner's lobby, from the second visit, a file a window had to download
/// was drawn 0.19 s after it was asked for (p50), against 1.2 s without it.
pub fn enabled() -> bool {
    std::env::var("R_INTERFACE_PLAY_AHEAD").as_deref() != Ok("0")
}

/// What to download, in this order: what `logs` name, then what `places` and the models kept in `models` draw.
#[derive(Clone, Default)]
pub struct Wanted {
    pub logs: Vec<PathBuf>,
    pub places: Vec<PathBuf>,
    pub models: PathBuf,
}

/// Starts on what the logs name, before the place opens: nothing else downloads yet.
pub fn opening(assets: &Assets, wanted: &Wanted) -> Option<Ahead> {
    start(assets, Wanted { logs: wanted.logs.clone(), ..Wanted::default() }, OPENING_THREADS)
}

/// Starts on all of it, beside a window that draws with `assets`.
pub fn playing(assets: &Assets, wanted: &Wanted) -> Option<Ahead> {
    start(assets, wanted.clone(), THREADS)
}

fn start(assets: &Assets, wanted: Wanted, threads: usize) -> Option<Ahead> {
    if !enabled() || assets.offline() {
        return None;
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (assets, stopped) = (assets.clone(), stop.clone());
    std::thread::Builder::new().name("r-interface-ahead".into()).spawn(move || run(&assets, &wanted, threads, &stopped)).ok()?;
    Some(Ahead { stop })
}

fn run(assets: &Assets, wanted: &Wanted, threads: usize, stop: &AtomicBool) {
    let started = Instant::now();
    let config = assets.config();
    let drives: Vec<&Path> = std::iter::once(config.state_dir.as_path()).chain(config.store.as_deref()).collect();
    let (done, finished) = mpsc::channel();
    let fetcher = Fetcher::background(assets, r_object::render::transcode_packs, threads, move |()| _ = done.send(()));
    let mut seen = HashSet::new();
    let mut outstanding = 0;
    let Some((logged, downloads)) = downloads(wanted, named) else {
        return;
    };
    for download in downloads {
        if !seen.insert(download.clone()) {
            continue;
        }
        while outstanding >= OUTSTANDING {
            if stop.load(Ordering::Acquire) {
                return;
            }
            outstanding -= finished.recv_timeout(Duration::from_millis(100)).map_or(0, |()| 1);
        }
        if stop.load(Ordering::Acquire) || fetcher.report().bytes > MOST || !room(&drives) {
            return;
        }
        fetcher.request((), &[download]);
        outstanding += 1;
    }
    while outstanding > 0 {
        if stop.load(Ordering::Acquire) {
            return;
        }
        outstanding -= finished.recv_timeout(Duration::from_millis(100)).map_or(0, |()| 1);
    }
    let report = fetcher.report();
    if report.downloaded > 0 {
        let (megabytes, seconds) = (report.bytes as f64 / 1e6, started.elapsed().as_secs_f64());
        eprintln!("r-interface play: downloaded {} files ({megabytes:.1} MB) ahead in {seconds:.1} s, of the {logged} earlier windows drew and what the place and model files name", report.downloaded);
    }
}

/// The log a build of the game brings beside `place`.
pub fn shipped(place: &Path) -> PathBuf {
    let mut name = place.as_os_str().to_owned();
    name.push(".drawn");
    name.into()
}

/// Adds what a window drew, and how long after its place opened, to the `log` of the windows before it.
pub fn remember(log: &Path, drew: Vec<(Duration, Download)>) -> std::io::Result<()> {
    if drew.is_empty() {
        return Ok(());
    }
    let mut earlier: HashMap<Download, Duration> = drawn(&[log.to_path_buf()]).into_iter().map(|(at, download)| (download, at)).collect();
    // (this window's first: the ones a full log lets go of were drawn by earlier windows only)
    let mut lines: Vec<(Duration, Download)> = drew
        .into_iter()
        .map(|(at, download)| (earlier.remove(&download).map_or(at, |before| before.min(at)), download))
        .collect();
    lines.extend(earlier.into_iter().map(|(download, at)| (at, download)));
    lines.truncate(LOG_LINES);
    lines.sort_by_key(|(at, _)| *at);
    let text: String = lines.iter().map(|(at, download)| format!("{} {}\n", at.as_millis(), line(download))).collect();
    if let Some(folder) = log.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = log.with_extension(format!("drawn.{}", std::process::id()));
    std::fs::write(&part, text)?;
    std::fs::rename(&part, log)
}

/// What `logs` name, the soonest drawn first, each once. A log that is missing, or a line not understood, names nothing.
/// What a run downloads, in order: what the logs name, the soonest drawn first, then what the place files and the
/// models kept in `wanted.models` name (`named` reads one file's), read as the run goes. `None` when no log names
/// anything: a first visit downloads nothing ahead, and reads no place or model for it.
fn downloads<'a>(wanted: &'a Wanted, named: impl Fn(&Path) -> Vec<Download> + 'a) -> Option<(usize, impl Iterator<Item = Download> + 'a)> {
    let drawn = drawn(&wanted.logs);
    if drawn.is_empty() {
        return None;
    }
    let logged = drawn.len();
    let files = wanted.places.iter().cloned().chain(models(&wanted.models));
    Some((logged, drawn.into_iter().map(|(_, download)| download).chain(files.flat_map(move |file| named(&file)))))
}

fn drawn(logs: &[PathBuf]) -> Vec<(Duration, Download)> {
    let mut lines: Vec<(Duration, Download)> = Vec::new();
    for text in logs.iter().filter_map(|log| std::fs::read_to_string(log).ok()) {
        lines.extend(text.lines().filter_map(parsed));
    }
    lines.sort_by_key(|(at, _)| *at);
    let mut seen = HashSet::new();
    lines.retain(|(_, download)| seen.insert(download.clone()));
    lines
}

const TRANSCODES: [(&str, Transcode); 4] = [
    ("image", Transcode::Image),
    ("pack-color", Transcode::PackColor),
    ("pack-normal", Transcode::PackNormal),
    ("pack-metalness-roughness", Transcode::PackMetalnessRoughness),
];

fn line(download: &Download) -> String {
    match download {
        Download::Asset(uri) => format!("asset {uri}"),
        Download::Mesh(uri) => format!("mesh {uri}"),
        Download::Transcode(uri, transcode) => {
            let (name, _) = TRANSCODES.iter().find(|(_, named)| named == transcode).expect("every transcode has a name");
            format!("{name} {uri}")
        }
        // one pack of a transcode (r-object's residency-guided fetch): `<transcode>+<pack> <uri>`
        Download::TranscodePack(uri, transcode, pack) => {
            let (name, _) = TRANSCODES.iter().find(|(_, named)| named == transcode).expect("every transcode has a name");
            format!("{name}+{pack} {uri}")
        }
    }
}

fn parsed(line: &str) -> Option<(Duration, Download)> {
    let mut fields = line.splitn(3, ' ');
    let at = Duration::from_millis(fields.next()?.parse().ok()?);
    let (kind, uri) = (fields.next()?, fields.next()?.to_string());
    let download = match kind {
        "asset" => Download::Asset(uri),
        "mesh" => Download::Mesh(uri),
        _ => match kind.split_once('+') {
            Some((name, pack)) => Download::TranscodePack(uri, TRANSCODES.iter().find(|(named, _)| *named == name)?.1, pack.parse().ok()?),
            None => Download::Transcode(uri, TRANSCODES.iter().find(|(name, _)| *name == kind)?.1),
        },
    };
    Some((at, download))
}

/// Every drive holding `dirs` keeps its free space ([`FLOOR`]). False where free space cannot be read: nothing is
/// fetched ahead there.
fn room(dirs: &[&Path]) -> bool {
    dirs.iter().all(|dir| free_space(dir).is_some_and(|(free, total)| free > FLOOR.max(total / 20)))
}

/// The free and total bytes of the drive holding `dir`, or its nearest folder that exists.
#[cfg(windows)]
fn free_space(dir: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    let dir = dir.ancestors().find(|dir| dir.is_dir())?;
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0, 0);
    // SAFETY: a NUL-terminated path, and two out-pointers that live across the call
    let done = unsafe { windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) };
    (done != 0).then_some((free, total))
}

#[cfg(not(windows))]
fn free_space(_: &Path) -> Option<(u64, u64)> {
    None
}

/// The model files in `folder`, the newest first.
fn models(folder: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|extension| extension == "rbxm"))
        .filter_map(|entry| Some((entry.metadata().ok()?.modified().ok()?, entry.path())))
        .collect();
    files.sort_unstable_by(|a, b| b.cmp(a));
    files.into_iter().map(|(_, path)| path).collect()
}

/// What drawing the model in `file` downloads (nothing for one that cannot be read: play says so on import).
fn named(file: &Path) -> Vec<Download> {
    match r_object::scene::load::read_file(file) {
        Ok(document) => {
            let mut scene = r_object::scene::extract::extract(&document);
            // (the engine hands over a SurfaceAppearance's own maps: a world in play draws those, not their pack)
            for appearance in scene.parts.iter_mut().filter(|part| part.surface_appearance.is_some()).filter_map(|part| Arc::make_mut(part).surface_appearance.as_mut()) {
                appearance.texture_pack = None;
            }
            r_object::render::downloads(&scene)
        }
        Err(_) => Vec::new(),
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_drive_s_free_space_is_read_from_a_folder_not_made_yet() {
        let (free, total) = free_space(&std::env::temp_dir().join("r-interface-ahead-not-made/assets")).unwrap();
        assert!(free > 0 && free <= total);
        assert!(room(&[]));
    }

    #[test]
    fn a_log_keeps_what_every_window_drew_the_soonest_first() {
        let folder = std::env::temp_dir().join(format!("r-interface-ahead-{}", std::process::id()));
        let log = folder.join("place.drawn");
        let at = Duration::from_millis;
        let mesh = |id: u32| Download::Mesh(format!("rbxassetid://{id}"));
        let map = Download::Transcode("rbxassetid://7".into(), Transcode::PackMetalnessRoughness);
        let file = Download::Asset("http://www.roblox.com/asset/?id=9".into());
        remember(&log, vec![(at(10), mesh(1)), (at(500), map.clone()), (at(900), file.clone())]).unwrap();
        remember(&log, vec![(at(40), file.clone()), (at(700), map.clone()), (at(800), mesh(2))]).unwrap();
        let merged = drawn(&[log, folder.join("missing.drawn")]);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(merged, [(at(10), mesh(1)), (at(40), file), (at(500), map), (at(800), mesh(2))]);
        assert_eq!(parsed("12 something rbxassetid://1"), None);
        // one pack of a transcode reads back as itself
        let pack = Download::TranscodePack("rbxassetid://8".into(), Transcode::PackColor, 3);
        assert_eq!(parsed(&format!("5 {}", line(&pack))), Some((at(5), pack)));
        assert_eq!(parsed("5 pack-color+x rbxassetid://8"), None);
        assert_eq!(shipped(Path::new("C:/a/lobby.rbxl")), Path::new("C:/a/lobby.rbxl.drawn"));
    }

    #[test]
    fn a_visit_no_log_names_anything_for_downloads_nothing_ahead() {
        let folder = std::env::temp_dir().join(format!("r-interface-ahead-first-{}", std::process::id()));
        let models = folder.join("model-bundles");
        std::fs::create_dir_all(&models).unwrap();
        let (place, model) = (folder.join("place.rbxl"), models.join("asset-1-v1.rbxm"));
        std::fs::write(&place, b"").unwrap();
        std::fs::write(&model, b"").unwrap();
        let (log, empty) = (folder.join("visit.drawn"), folder.join("empty.drawn"));
        std::fs::write(&empty, b"").unwrap();
        let read = std::cell::RefCell::new(Vec::new());
        let named = |file: &Path| {
            read.borrow_mut().push(file.to_path_buf());
            vec![Download::Asset(format!("rbxassetid://{}", read.borrow().len() + 100))]
        };
        // no log yet (missing, or empty): nothing, and no place or model is read for it
        let first = Wanted { logs: vec![log.clone(), empty.clone()], places: vec![place.clone()], models: models.clone() };
        assert!(downloads(&first, named).is_none());
        assert!(read.borrow().is_empty(), "a first visit read {:?}", read.borrow());
        // once a window has drawn: what it drew first, then what the place and the models name
        remember(&log, vec![(Duration::from_millis(5), Download::Mesh("rbxassetid://7".into()))]).unwrap();
        let (logged, next) = downloads(&first, named).expect("a logged visit downloads ahead");
        assert_eq!(logged, 1);
        let next: Vec<Download> = next.collect();
        assert_eq!(next, [Download::Mesh("rbxassetid://7".into()), Download::Asset("rbxassetid://101".into()), Download::Asset("rbxassetid://102".into())]);
        assert_eq!(*read.borrow(), [place, model]);
        let _ = std::fs::remove_dir_all(&folder);
    }

}
