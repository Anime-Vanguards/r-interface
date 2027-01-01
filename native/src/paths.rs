//! Where a native host finds its checkout, state directory and project. A build runs in one of two
//! modes, and the mode never changes while the process runs:
//!
//! - **Checkout mode**, for ordinary builds: the checkout Cargo built from (the parent of the native workspace)
//!   supplies the repo, `.cache`, the default project and the asset helper, as it always has. Copying
//!   the executable elsewhere (the Node CLI keeps a copy in its cache) does not change this.
//! - **Standalone mode**, for release builds: nothing comes from the machine that built the binary.
//!   The state directory is a per-user cache folder and the project is the current directory.
//!
//! The release workflow marks its build with `R_INTERFACE_RELEASE_BUILD=1`, read at compile time. A marker in
//! the binary is the one signal that the build runner's checkout, or a folder the user happens to
//! keep it in, cannot fake or remove. Run-time variables are no use for this: a batch job replaces
//! the `R_INTERFACE_*` variables, and a service starts workers that would have to carry the choice along.
//! A build without the marker keeps its checkout defaults even if the baked checkout no longer
//! exists, so the mode never depends on files that can appear or vanish at run time.
//!
//! # Changing the environment
//!
//! `std::env::set_var` is only sound while no other thread reads the environment. Windows guards its
//! environment block, but on Linux and macOS a `setenv` can free memory that another thread's `getenv`
//! (the Vulkan loader's, a GPU driver's) is still reading. So a release build changes its environment
//! once, at the start of `main` before any thread exists (`initialize` and
//! `render::gpu::initialize_loader_environment`; `play` under WSL, in any build, also
//! `studio::hand_wsl_install_to_engine`). Batch jobs with the same environment run in-process;
//! only jobs needing other variables get a child process (`engine::cli::batch_job_process`).
//! Checkout builds keep the code they have always run: in-process batch jobs and temporary Vulkan
//! settings. The Node CLI, the goldens and the checkout tests rely on them, and they are not what a
//! release ships.
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub use r_interface_base::paths::{HELPER_REQUIRED, checkout_script, default_repo, is_standalone};
pub use r_interface_base::paths::{RInterfaceVariables, canonical_path, env_path, standalone_state};

/// The project when `--project` is not given. Checkout mode: the checkout's project (the example
/// project in the public build), as a path under `repo`. Standalone mode: `R_INTERFACE_PROJECT`,
/// else the current directory.
pub fn default_project(repo: &Path) -> PathBuf {
    if !is_standalone() {
        return repo.join("examples/project");
    }
    if let Some(project) = env_path("R_INTERFACE_PROJECT") {
        return std::path::absolute(project).expect("Reading current working directory");
    }
    std::env::current_dir().expect("Reading current working directory")
}

/// Where captures and desktop exports go when `--out` is not given. A checkout keeps `out/native`
/// relative to `--repo`, as before. A standalone binary can be started from any folder, a project
/// among them, so its default goes under the state directory rather than into whatever folder the
/// user ran it in. An output the user names is never moved: a relative one is relative to `--repo`
/// in checkout mode and to the current directory in standalone mode.
pub fn default_output() -> PathBuf {
    if is_standalone() {
        standalone_output("native")
    } else {
        PathBuf::from("out/native")
    }
}

/// `<state dir>/out/<name>`, the standalone default for one kind of output.
pub fn standalone_output(name: &str) -> PathBuf {
    crate::state_dir(&default_repo()).join("out").join(name)
}

/// The path the desktop Open field names. A standalone binary has no checkout to resolve it
/// against, so a relative path is taken in the selected project; a checkout build still takes
/// it in the checkout.
#[cfg(feature = "desktop")]
pub fn open_path(repo: &Path, project: &Path, path: &Path) -> PathBuf {
    relative_open_path(is_standalone(), repo, project, path)
}

#[cfg(feature = "desktop")]
fn relative_open_path(standalone: bool, repo: &Path, project: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else if standalone {
        project.join(path)
    } else {
        repo.join(path)
    }
}

/// The value of `--repo`, written either `--repo <dir>` or `--repo=<dir>`.
pub fn repo_argument(argv: &[String]) -> Option<PathBuf> {
    argv.iter().enumerate().find_map(|(index, arg)| {
        if let Some(value) = arg.strip_prefix("--repo=") {
            return Some(PathBuf::from(value));
        }
        if arg == "--repo" {
            return argv.get(index + 1).map(PathBuf::from);
        }
        None
    })
}

/// The options that take a path. `--profile` and `--benchmark` are not here: their value is
/// optional, so a bare one is a complete option, and an empty profile kind is already an error.
/// `--controls` and `--context` take a file or inline JSON, and the engine's `--client-profile` a preset, a file or
/// inline JSON: all of them are still accepted, but the value must be present.
const PATH_OPTIONS: &[&str] = &[
    "--repo",
    "--project",
    "--place",
    "--out",
    "--dir",
    "--profile-out",
    "--dump-scene",
    "--dependencies",
    "--snapshot-dir",
    "--snapshot",
    "--story",
    "--scene",
    "--batch",
    "--fixture",
    "--module",
    "--model",
    "--harness",
    "--server-harness",
    "--controls",
    "--context",
    "--client-profile",
    "--actions",
    "--plugin",
    "--load",
    "--animations",
    "--frame-times",
    "--roots",
    "--mount",
    "--rojo",
    "--instance",
    "--state-dir",
    "--viewport-from",
    "--icon",
    "--flags",
    "--replay",
    "--requests",
    "--boot-ready",
    "--boot-pack",
    "--cook-boot-pack",
    "--play-profile-dir",
    "--play-profile-pc-status",
    "--standby-app",
    "--exe",
    "--against",
];

/// Whether `value` can follow the path option `option`. Another flag cannot: it would be taken
/// as a path. A lone `-` is not a flag. A value with a NUL character is no path. An empty or blank
/// value is refused too, except for `--roots`, where an empty list suppresses implicit roots.
fn is_path_value(option: &str, value: &str) -> bool {
    let is_flag = value.starts_with('-') && value != "-";
    let has_nul = value.contains('\0');
    let is_blank = value.trim().is_empty();
    let allows_empty = option == "--roots";
    !is_flag && !has_nul && (allows_empty || !is_blank)
}

/// Checks a path from a request, a query or a batch entry. The service and the batch runner call
/// it before they schedule any work, because an empty path would otherwise become the current
/// directory. Checkout builds keep their original handling and accept everything here.
pub fn validate_path_value(name: &str, value: &str) -> Result<(), String> {
    if is_standalone() && !is_path_value(name, value) {
        return Err(format!("{name} needs a nonempty value"));
    }
    Ok(())
}

/// The required string field `name` of a request or batch entry, checked as a path.
pub fn request_path<'a>(
    input: &'a serde_json::Value,
    name: &str,
) -> Result<&'a str, String> {
    let value = input[name]
        .as_str()
        .ok_or_else(|| format!("{name} is required"))?;
    validate_path_value(name, value)?;
    Ok(value)
}

/// Refuses a path option with no value, an empty value or a flag in its value position, in a
/// release binary only. Without a value, a default (the state directory, the current directory)
/// or the engine's own fallback would choose where to write, outside the state directory and the
/// paths the user named; a profiler started from the arguments would already be writing there.
/// A checkout build accepts these inputs, as it always has, and keeps doing so.
///
/// Called before any default is chosen: at startup, by the recorder, by the profile commands, and
/// for batch jobs and service requests, which do not come through `main`.
pub fn validate_arguments(argv: &[String]) -> Result<(), String> {
    if !is_standalone() {
        return Ok(());
    }
    let argv = crate::engine::launch::split_equals(argv);
    for (index, option) in argv.iter().enumerate() {
        if !PATH_OPTIONS.contains(&option.as_str()) {
            continue;
        }
        let has_value = argv
            .get(index + 1)
            .is_some_and(|value| is_path_value(option, value));
        if !has_value {
            return Err(format!("{option} needs a nonempty value"));
        }
    }
    Ok(())
}

/// The commands `main` dispatches before the storybook's own parser (NativeOptions) sees the arguments
const COMMANDS: &[&str] = &[
    "engine",
    "engine-batch",
    "render",
    "rojo-mounts",
    "sequence",
    "serve",
    "record",
    "profile",
    "assets",
    "doctor",
    "debug-report",
    "sweep",
    "diff",
    "cost",
    "play",
    "play-standby",
    "viewport-worker",
    "git-ref",
];

/// Refuses an empty project folder given to the storybook without an option name (`r-interface ""`), which would
/// otherwise open the current folder. A blank word can only be that positional: a blank value of a path option is
/// refused by [`validate_arguments`] (`--roots` takes an empty list), and any other option fails to parse one.
pub(crate) fn validate_storybook_project(argv: &[String]) -> Result<(), String> {
    let command = argv.get(1).map(String::as_str).unwrap_or_default();
    if COMMANDS.contains(&command) || command == crate::engine::cli::BATCH_JOB_COMMAND {
        return Ok(());
    }
    let argv = crate::engine::launch::split_equals(argv);
    let blank = argv.iter().enumerate().skip(1).any(|(index, word)| {
        word.trim().is_empty() && argv[index - 1] != "--roots"
    });
    if blank {
        return Err("PROJECT needs a nonempty value".into());
    }
    Ok(())
}

fn is_r_interface_variable(name: &OsStr) -> bool {
    name.to_string_lossy().starts_with("R_INTERFACE_")
}

/// This process's `R_INTERFACE_*` variables.
pub fn r_interface_variables() -> RInterfaceVariables {
    std::env::vars_os()
        .filter(|(name, _)| is_r_interface_variable(name))
        .collect()
}

/// The `R_INTERFACE_*` variables a batch runner was started with, before `initialize` adds the state
/// directory and repo it chose. Unset in every other process, and in a runner that could not
/// choose a state directory: then every job runs in a child.
static BATCH_STARTUP_VARIABLES: OnceLock<RInterfaceVariables> = OnceLock::new();

/// Whether a release job's `--repo`, if it names one, is the repo this runner chose at startup. Another
/// repo needs a process of its own (see the module comment).
#[doc(hidden)]
pub fn batch_repo_matches(argv: &[String]) -> bool {
    match repo_argument(argv) {
        Some(repo) => std::path::absolute(repo).ok() == env_path("R_INTERFACE_REPO"),
        None => true,
    }
}

/// The variables a release build's batch runner was started with (see [`BATCH_STARTUP_VARIABLES`]):
/// a threaded runner compares a job's with them itself (engine/batch.rs), since a threaded job may
/// set the variables that are held for its thread.
pub(crate) fn batch_startup_variables() -> Option<&'static RInterfaceVariables> {
    BATCH_STARTUP_VARIABLES.get()
}

/// Whether a release job can run in this batch runner as it is. The job's `R_INTERFACE_*` variables must be
/// the ones the runner has, and `--repo` must be the repo the runner chose; anything else would
/// need an environment change that only a child process can make safely (see the module comment).
pub(crate) fn batch_environment_matches(job_variables: &RInterfaceVariables, argv: &[String]) -> bool {
    let Some(startup_variables) = BATCH_STARTUP_VARIABLES.get() else {
        return false;
    };
    if !batch_repo_matches(argv) {
        return false;
    }
    // Startup adds R_INTERFACE_STATE_DIR and R_INTERFACE_REPO, so a job need not repeat them. A job may also name
    // exactly the values the runner now has.
    let as_the_runner_started = job_variables == startup_variables;
    let as_the_runner_has_them = *job_variables == r_interface_variables();
    as_the_runner_started || as_the_runner_has_them
}

/// Called once by `main` before any thread starts. Checkout mode leaves the engine's defaults
/// alone. Standalone mode publishes its state directory and repo, in the environment and to the
/// pinned engine, so the engine, the asset helper and any worker the process starts agree.
///
/// `engine-batch` records its starting variables for jobs that need no environment change. If it
/// has no usable state directory, it still starts: jobs that name their own run in children.
///
/// # Safety
/// Must run before any thread starts, so that nothing reads the environment while it changes (see
/// the module comment).
pub unsafe fn initialize_with(#[cfg(feature = "desktop")] validate_play: fn(&[String]) -> Result<(), String>) -> anyhow::Result<()> {
    if !is_standalone() {
        return Ok(());
    }
    let argv: Vec<String> = std::env::args().collect();
    // Before the state directory is created or any default is chosen
    validate_arguments(&argv).map_err(anyhow::Error::msg)?;
    // The profile commands also take paths without an option name. They run from the desktop
    // build only, and they are checked here too, so that an empty input is refused rather than
    // choosing the profile in the current folder.
    #[cfg(feature = "native")]
    if argv.get(1).is_some_and(|arg| arg == "profile")
        && let Some(command) = argv.get(2)
    {
        crate::profile_cli::validate_arguments(command, &argv[3..]).map_err(anyhow::Error::msg)?;
    }
    // `play`'s place has no option name either (a blank one would be the current folder)
    #[cfg(feature = "desktop")]
    if argv.get(1).is_some_and(|arg| arg == "play" || arg == "play-standby") {
        validate_play(&argv[2..]).map_err(anyhow::Error::msg)?;
    }
    // The storybook's project folder is a positional path too (`r-interface <project folder>`)
    #[cfg(feature = "native")]
    validate_storybook_project(&argv).map_err(anyhow::Error::msg)?;
    let is_batch_runner = argv.get(1).is_some_and(|arg| arg == "engine-batch");
    let startup_variables = is_batch_runner.then(r_interface_variables);
    let state = match standalone_state() {
        Ok(state) => std::path::absolute(state)?,
        // Without a state directory a runner can still serve jobs that name their own
        Err(_) if is_batch_runner => return Ok(()),
        Err(error) => return Err(error),
    };
    let repo = std::path::absolute(repo_argument(&argv).unwrap_or_else(|| state.clone()))?;
    match std::fs::create_dir_all(&state) {
        Ok(()) => {}
        Err(_) if is_batch_runner => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    // SAFETY: the caller guarantees that no other thread exists yet
    unsafe {
        std::env::set_var("R_INTERFACE_STATE_DIR", &state);
        std::env::set_var("R_INTERFACE_REPO", &repo);
    }
    // SAFETY: the caller guarantees that no other thread exists yet
    #[cfg(feature = "native")]
    unsafe {
        default_environment_profile_output(&argv);
    }
    r_engine::set_default_repo(repo);
    if let Some(startup_variables) = startup_variables {
        let _ = BATCH_STARTUP_VARIABLES.set(startup_variables);
    }
    Ok(())
}

/// Gives `r-interface record` a standalone output for a profile that `R_ENGINE_PROFILE` turns on.
///
/// Such a profile needs its own default, apart from the `--profile-out` that [`record_arguments`]
/// appends. When the environment enables a profile, the pinned recorder takes the output from
/// `R_ENGINE_PROFILE_OUT` and ignores `--profile-out`, so with no variable it writes `r-engine-profile` into
/// the current directory. Setting the variable here, once, gives the engine the output the
/// command line implies: `--profile-out`, else `profile` below the recording output, else below the
/// default record output. A nonempty `R_ENGINE_PROFILE_OUT` is the caller's explicit choice and wins
/// over all of these, so it is left alone.
///
/// The environment changes at startup because nothing else may do it: changing it later races with
/// the threads the process starts. Other commands already pass their own default output, which
/// the engine reads when `R_ENGINE_PROFILE_OUT` is unset, so they need nothing here.
///
/// # Safety
/// Must run before any thread starts, so that nothing reads the environment while it changes (see
/// the module comment).
#[cfg(feature = "native")]
unsafe fn default_environment_profile_output(argv: &[String]) {
    let is_recording = argv.get(1).is_some_and(|arg| arg == "record");
    let profile_enabled = std::env::var("R_ENGINE_PROFILE").is_ok_and(|value| !value.trim().is_empty());
    if !is_recording || !profile_enabled || env_path("R_ENGINE_PROFILE_OUT").is_some() {
        return;
    }
    let recorder_arguments = crate::engine::launch::split_equals(&argv[2..]);
    let output = option_value(&recorder_arguments, "--profile-out")
        .map(PathBuf::from)
        .unwrap_or_else(|| record_profile_directory(&recorder_arguments));
    // SAFETY: the caller guarantees that no other thread exists yet
    unsafe { std::env::set_var("R_ENGINE_PROFILE_OUT", output) };
}

/// Standalone mode only: gives the engine arguments a project, which is `--project`, else the
/// default one. The project's roots come from the source's place (or `--place`) unless roots or
/// mounts are given, and the checkout's Studio snapshots do not apply.
///
/// `roots_given` says whether `--roots` was among the arguments. The engine's list of roots drops
/// empty entries, so `--roots ""` leaves it as empty as no `--roots` does. The two differ: omitted
/// roots come from the place, while an empty list means no implicit roots, as in a checkout build.
#[cfg(feature = "native")]
pub fn prepare_project(
    args: &mut crate::engine::launch::Args,
    repo: &Path,
    source: Option<&Path>,
    roots_given: bool,
) -> Result<(), String> {
    if !is_standalone() {
        return Ok(());
    }
    let project = args
        .project
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(|| default_project(repo));
    let project = std::path::absolute(project).map_err(|error| error.to_string())?;
    if !roots_given && args.roots.is_empty() && args.mounts.is_empty() {
        // The place name is kept next to its roots: the arguments, and the service's standby key
        // made from them, then say which place was chosen, not only what it holds.
        let place = selected_place(&project, args.place.as_deref(), source)?;
        args.roots = place
            .roots
            .iter()
            .map(|root| root.to_string_lossy().into_owned())
            .collect();
        args.place = Some(place.name);
    }
    args.project = Some(project.to_string_lossy().into_owned());
    args.no_snapshots = true;
    Ok(())
}

/// The first place with a root that holds `source`, else the first place. Both sides are canonical
/// paths, so a link to the project or to the story (a symlink, a junction) still finds its place;
/// `places::place_of` compares the paths as written.
#[cfg(feature = "native")]
fn place_containing(project: &Path, source: &Path) -> Result<crate::places::Place, String> {
    let source = canonical_path(source).map_err(|error| format!("source: {error}"))?;
    let mut places = crate::places::places(project);
    let root_holds_source =
        |root: &PathBuf| canonical_path(root).is_ok_and(|root| source.starts_with(root));
    let index = places
        .iter()
        .position(|place| place.roots.iter().any(root_holds_source))
        .unwrap_or(0);
    Ok(places.swap_remove(index))
}

/// The named place, else the source's place, else the first place.
#[cfg(feature = "native")]
pub fn selected_place(
    project: &Path,
    name: Option<&str>,
    source: Option<&Path>,
) -> Result<crate::places::Place, String> {
    Ok(match name {
        Some(name) => crate::places::place_named(project, name)
            .ok_or_else(|| format!("unknown place: {name}"))?,
        None => place_containing(project, source.unwrap_or(project))?,
    })
}

/// The engine's options among `arguments`, as the engine parses them, and whether `--roots` was one
/// of them (see `prepare_project` for why that matters). Other arguments are left to their owner.
#[cfg(feature = "native")]
fn parse_engine_arguments(
    arguments: &[String],
) -> Result<(crate::engine::launch::Args, bool), String> {
    let mut engine_args = crate::engine::launch::Args::default();
    let mut roots_given = false;
    let mut index = 0;
    while index < arguments.len() {
        let key = &arguments[index];
        // `accept` gives how many arguments the option used, or `None` when it is not an engine option
        let used = engine_args.accept(key, arguments.get(index + 1))?;
        roots_given |= used.is_some() && key == "--roots";
        index += used.unwrap_or(1);
    }
    Ok((engine_args, roots_given))
}

/// The arguments for `r-interface record`. In standalone mode the pinned recorder would choose its
/// own project, which could be a checkout's, so the project choice of the engine CLI
/// (`prepare_project`) is made here and appended to the caller's arguments. The recorder then
/// mounts the roots and reads their settings as it always does.
#[cfg(feature = "native")]
pub fn record_arguments(argv: &[String]) -> Result<Vec<String>, String> {
    use r_engine::profiler::{Kinds, profile_value};
    let mut recorder_arguments = crate::engine::launch::split_equals(argv);
    for arg in &recorder_arguments {
        if matches!(arg.as_str(), "--saved-quality" | "--quality" | "--preset") {
            return Err(format!("pass {arg} to r-object cost on a recording"));
        }
    }
    let mut selectors = recorder_arguments.iter().enumerate().filter(|(_, arg)| *arg == "--profile-counters");
    if let Some((index, _)) = selectors.next() {
        if selectors.next().is_some() {
            return Err("pass --profile-counters once with comma-separated names".into());
        }
        if recorder_arguments.get(index + 1).is_none_or(|value| value.trim().is_empty() || value.starts_with("--")) {
            return Err("--profile-counters needs a value".into());
        }
        if !profile_value(&recorder_arguments).is_some_and(|text| Kinds::parse(&text).is_ok_and(|kinds| kinds.has(Kinds::HW))) {
            return Err("--profile-counters requires hw among the --profile kinds".into());
        }
    }
    if !is_standalone() {
        return Ok(argv.to_vec());
    }
    // Before the recorder appends its own arguments, which would hide an incomplete one
    validate_arguments(&recorder_arguments)?;
    let profile_out = default_profile_out(&recorder_arguments);

    let (mut engine_args, roots_given) = parse_engine_arguments(&recorder_arguments)?;
    let repo = engine_args
        .repo
        .as_ref()
        .map(PathBuf::from)
        .unwrap_or_else(default_repo);
    prepare_project(&mut engine_args, &repo, None, roots_given)?;

    if let Some(out) = profile_out {
        recorder_arguments.extend(["--profile-out".into(), out.to_string_lossy().into_owned()]);
    }
    let project = engine_args
        .project
        .expect("prepare_project sets the project");
    // `--roots` is passed even when empty: an explicit empty list or `--mount` arguments suppress
    // the place's roots, and the recorder must not pick roots of its own then.
    recorder_arguments.extend([
        "--project".into(),
        project,
        "--roots".into(),
        engine_args.roots.join(";"),
    ]);
    if let Some(place) = engine_args.place {
        recorder_arguments.extend(["--place".into(), place]);
    }
    recorder_arguments.push("--no-snapshots".into());
    Ok(recorder_arguments)
}

/// The value after `key` in `argv`, once `--key=value` has been split into two arguments.
fn option_value<'a>(argv: &'a [String], key: &str) -> Option<&'a String> {
    let index = argv.iter().position(|arg| arg == key)?;
    argv.get(index + 1)
}

/// The `--profile-out` that a standalone recorder is given, or `None` when the caller already
/// chose the profile output: with `--profile-out`, or with `R_INTERFACE_BOUNDARY_PROFILE` while no engine
/// profile is running.
///
/// The pinned recorder starts its profiler before it validates `--out`, and its `--dump-scene`
/// alias has no profile default of its own, so left alone either would write a fallback folder
/// beside the caller. The default is `profile` below the output directory (`--dir`, `--out` or
/// the `--dump-scene` alias), else below the default record output.
///
/// An engine profile (`caches`, `phases` and the other kinds the pinned engine defines; not the
/// `boundary` profile) can be turned on by `--profile` or by `R_ENGINE_PROFILE`. The recorder prefers
/// `--profile-out` to `R_ENGINE_PROFILE_OUT` when the command line turns the profile on, so an appended
/// default would hide an output the caller exported. That explicit `R_ENGINE_PROFILE_OUT` is passed on as
/// the `--profile-out` instead, and so wins over the default. `R_INTERFACE_BOUNDARY_PROFILE` is read only
/// by the boundary profiler. Left set while an engine profile runs, it must not suppress the
/// engine profile's default.
fn default_profile_out(argv: &[String]) -> Option<PathBuf> {
    use r_engine::profiler;
    if option_value(argv, "--profile-out").is_some() {
        return None;
    }
    let boundary_profile = profiler::profile_value(argv).as_deref() == Some("boundary");
    let engine_profile = profiler::requested(argv) && !boundary_profile;
    if !engine_profile && env_path("R_INTERFACE_BOUNDARY_PROFILE").is_some() {
        return None;
    }
    let environment_output = if engine_profile {
        env_path("R_ENGINE_PROFILE_OUT")
    } else {
        None
    };
    Some(environment_output.unwrap_or_else(|| record_profile_directory(argv)))
}

/// The recorder's unnamed profile output, used by both the command line and the environment: the
/// `profile` folder below the recording output, else below the default record output.
fn record_profile_directory(argv: &[String]) -> PathBuf {
    let recording_output = option_value(argv, "--dir")
        .or_else(|| option_value(argv, "--out"))
        .or_else(|| option_value(argv, "--dump-scene"))
        .map(PathBuf::from)
        .unwrap_or_else(|| standalone_output("record"));
    recording_output.join("profile")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "native")]
    #[test]
    fn record_refuses_inactive_counters_and_renderer_settings() {
        for words in [
            &["--saved-quality", "3"][..], &["--saved-quality=3"], &["--quality=5"], &["--preset", "phone"],
            &["--profile-counters=cycles"], &["--profile", "work", "--profile-counters", "cycles"],
            &["--profile=all", "--profile-counters=cycles"], &["--profile=hw", "--profile-counters"],
            &["--profile=hw", "--profile-counters=cycles", "--profile-counters", "instructions"],
        ] {
            let args = words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
            assert!(record_arguments(&args).is_err(), "{words:?}");
        }
        if !is_standalone() {
            let args = ["--profile=hw,timeline", "--profile-counters=cycles"].map(str::to_string);
            assert_eq!(record_arguments(&args).unwrap(), args);
        }
    }

    #[cfg(feature = "native")]
    #[test]
    fn an_empty_storybook_project_is_refused() {
        let argv = |words: &[&str]| words.iter().map(|word| word.to_string()).collect::<Vec<_>>();
        assert!(validate_storybook_project(&argv(&["r-interface", ""])).is_err());
        assert!(validate_storybook_project(&argv(&["r-interface", "--vsync", " "])).is_err());
        assert!(validate_storybook_project(&argv(&["r-interface", "."])).is_ok());
        assert!(validate_storybook_project(&argv(&["r-interface", "--roots", ""])).is_ok());
        assert!(validate_storybook_project(&argv(&["r-interface", "--roots="])).is_ok());
        assert!(validate_storybook_project(&argv(&["r-interface"])).is_ok());
        // Another command's arguments are its own parser's
        assert!(validate_storybook_project(&argv(&["r-interface", "render", "--roots", "", ""])).is_ok());
    }

    #[cfg(feature = "desktop")]
    #[test]
    fn desktop_open_uses_the_selected_project_only_in_standalone_mode() {
        let base = std::env::temp_dir();
        let repo = base.join("state");
        let project = base.join("project");
        let relative = Path::new("src/Example.story.luau");
        assert_eq!(
            relative_open_path(true, &repo, &project, relative),
            project.join(relative)
        );
        assert_eq!(
            relative_open_path(false, &repo, &project, relative),
            repo.join(relative)
        );
        let absolute = base.join("other/Example.story.luau");
        for standalone in [false, true] {
            assert_eq!(
                relative_open_path(standalone, &repo, &project, &absolute),
                absolute
            );
        }
    }

    #[test]
    fn repo_argument_reads_both_spellings() {
        let argv = |words: &[&str]| {
            words
                .iter()
                .map(|word| word.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            repo_argument(&argv(&["r-interface", "--repo", "a"])),
            Some(PathBuf::from("a"))
        );
        assert_eq!(
            repo_argument(&argv(&["r-interface", "--repo=b", "--repo", "a"])),
            Some(PathBuf::from("b"))
        );
        assert_eq!(repo_argument(&argv(&["r-interface", "--repo"])), None);
        assert_eq!(repo_argument(&argv(&["r-interface", "render"])), None);
    }
}
