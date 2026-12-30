use std::path::{Path, PathBuf};

use clap::Parser;
use serde_json::Value;

use crate::paths;

/// Shared launch configuration for the desktop app and native headless renderer.
#[derive(Clone, Debug, Parser)]
#[command(
    name = "r-interface",
    version,
    about = "Render Roblox UI natively: the desktop storybook, headless captures, r-interface render and its service"
)]
pub struct NativeOptions {
    /// The project to open, as the folder you would run r-interface from (`r-interface ../my-game`, `.` for the
    /// current one) or a Rojo project file; relative to the current directory. It replaces `--project`.
    #[arg(value_name = "PROJECT", conflicts_with_all = ["rojo", "roots"])]
    pub path: Option<PathBuf>,
    #[arg(long, default_value_os_t = paths::default_repo())]
    pub repo: PathBuf,
    // The project whose places the storybook lists and runs (src/places.rs). The default is a path
    // under the checkout in checkout mode, which resolve() makes relative to --repo, and an
    // absolute path in standalone mode (see paths.rs).
    #[arg(long, default_value_os_t = paths::default_project(Path::new("")))]
    pub project: PathBuf,
    #[arg(long, conflicts_with = "scene")]
    pub story: Option<PathBuf>,
    /// Key in a Flipbook story group (default: first in sorted order)
    #[arg(long, requires = "story")]
    pub story_entry: Option<String>,
    #[arg(long, conflicts_with = "story")]
    pub scene: Option<PathBuf>,
    #[arg(long, conflicts_with_all = ["story", "scene", "actions", "benchmark"])]
    pub batch: Option<PathBuf>,
    #[arg(long, default_value_os_t = paths::default_output())]
    pub out: PathBuf,
    #[arg(long)]
    pub headless: bool,
    #[arg(long, num_args = 0..=1, default_missing_value = "120")]
    pub benchmark: Option<u32>,
    #[arg(long)]
    pub actions: Option<PathBuf>,
    #[arg(long, default_value_t = 1.0 / 120.0)]
    pub dt: f64,
    #[arg(long, default_value_t = 30)]
    pub warmup: u32,
    #[arg(long)]
    pub save_frames: bool,
    /// Writes frames.json in --out: the FNV-1a hash of every measured frame's pixels (as render.png
    /// holds them), for frame-by-frame comparisons without the PNGs (tools/web/frame-identity.mjs)
    #[arg(long)]
    pub frame_hashes: bool,
    #[arg(long)]
    pub strict_assets: bool,
    #[arg(long, default_value = "1200x900", value_parser = parse_viewport)]
    pub viewport: [u32; 2],
    #[arg(long, default_value_t = 1.5)]
    pub scale: f64,
    #[arg(long, default_value_t = 1.0)]
    pub time: f64,
    /// Canvas around the story target (logical px), as Studio's viewport shows around a UI Labs story.
    /// Defaults to 48 in the desktop app and 0 for headless captures and benchmarks.
    #[arg(long)]
    pub margin: Option<u32>,
    #[arg(long, default_value = "{}", value_parser = parse_controls)]
    pub controls: Value,
    #[arg(long)]
    pub offline: bool,
    #[arg(long)]
    pub roots: Option<String>,
    /// A Rojo project (`*.project.json`) whose mounts the stories run with instead of the project's places; also
    /// `--project <file.project.json>`, and in a release build a project folder with a default.project.json and no
    /// r-interface.json places
    #[arg(long, conflicts_with = "roots")]
    pub rojo: Option<PathBuf>,
    #[arg(long)]
    pub snapshot_dir: Option<PathBuf>,
    #[arg(long)]
    pub no_snapshots: bool,
    /// Cap the desktop app at the display's refresh rate. Off by default: frames present uncapped
    /// (mailbox where the driver has it, else immediate).
    #[arg(long)]
    pub vsync: bool,
    /// The desktop storybook talks with the program that started it in JSON lines (docs/storybook.md "Host channel"): the
    /// story's output and the files dragged over or dropped on the window out on stdout, `reload` and `control` commands in
    /// on stdin. Nothing listens on the network.
    #[arg(long, conflicts_with_all = ["headless", "batch", "benchmark"])]
    pub host: bool,
    /// The story alone fills the window (docs/storybook.md "App mode"): none of the storybook's own panels, the story's
    /// viewport following the window's size at --scale, with no canvas around it
    #[arg(long, requires = "story", conflicts_with_all = ["headless", "batch", "benchmark", "scene"])]
    pub app: bool,
    /// The window's title (default: the story's name with --app, else r-interface Storybook)
    #[arg(long, conflicts_with_all = ["headless", "batch", "benchmark"])]
    pub title: Option<String>,
    /// The window's icon, a PNG file (the title bar's and the taskbar's)
    #[arg(long, conflicts_with_all = ["headless", "batch", "benchmark"])]
    pub icon: Option<PathBuf>,
    /// The window opens maximized
    #[arg(long, conflicts_with_all = ["headless", "batch", "benchmark"])]
    pub maximized: bool,
    /// What [`NativeOptions::resolve`] found about the project (the Rojo project it mounts, `$path`s that don't
    /// exist, project files it would not choose between), for the storybook to show
    #[arg(skip)]
    pub notes: Vec<String>,
    /// How the storybook runs its stories (its Device control; set in the app, not on the command line)
    #[arg(skip)]
    pub device: StoryDevice,
}

/// How the desktop storybook runs a story, as `r-interface render`'s options give it: Studio's edit viewport or a playing client
/// (Roblox's top bar and player list drawn over the story), the client's input device, and the top bar's inset and the
/// backdrop in play
#[derive(Clone, Debug, PartialEq)]
pub struct StoryDevice {
    pub play: bool,
    /// `desktop`, `touch` or `gamepad` (`--device`)
    pub input: &'static str,
    /// The top bar's height in play (`--topbar-inset`; a 0.747 client's is 58, 0 shows a client without it)
    pub inset: u32,
    /// The backdrop in play: the sky a client shows behind its GUI (`--background sky`), else the storybook's grey
    pub sky: bool,
}

impl Default for StoryDevice {
    fn default() -> Self {
        StoryDevice { play: false, input: "desktop", inset: 58, sky: false }
    }
}

fn parse_viewport(value: &str) -> Result<[u32; 2], String> {
    let (width, height) = value
        .split_once(['x', 'X'])
        .ok_or("Expected WIDTHxHEIGHT")?;
    let width = width.parse::<u32>().map_err(|_| "Invalid viewport width")?;
    let height = height
        .parse::<u32>()
        .map_err(|_| "Invalid viewport height")?;
    if width == 0 || height == 0 || width > 16384 || height > 16384 {
        return Err("Viewport dimensions must be between 1 and 16384".into());
    }
    Ok([width, height])
}

fn parse_controls(value: &str) -> Result<Value, String> {
    let value: Value = serde_json::from_str(value).map_err(|error| error.to_string())?;
    if !value.is_object() {
        return Err("Controls must be a JSON object".into());
    }
    Ok(value)
}
