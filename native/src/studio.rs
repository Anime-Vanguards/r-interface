//! Where r-interface finds Roblox Studio's `content` folder: the fonts, built-in (`rbxasset://`) textures and Roblox's
//! player scripts it reads at run time from the user's own Studio install (r-interface ships none of them).
//!
//! `R_INTERFACE_ROBLOX_CONTENT` names the folder when it is set. Otherwise r-interface looks for the install:
//!
//! - the one the Studio locator (`roblox_install`) names: `ROBLOX_STUDIO_PATH`'s, the Windows registry's, macOS's
//!   `RobloxStudio.app`;
//! - the Windows installs, `%LOCALAPPDATA%\Roblox\Versions\*`: the newest folder holding `RobloxStudioBeta.exe`;
//! - on Linux under WSL, the same folders on the Windows side, `/mnt/c/Users/<user>/AppData/Local/Roblox/Versions/*`,
//!   picked the same way. The kernel's release (`/proc/sys/kernel/osrelease`) says WSL: it names Microsoft.
//!
//! [`content_folder`] is the one answer for every reader: the fonts (engine/text/fonts.rs), r-object's sky (backdrop.rs) and
//! world in `r-interface play` (play/mod.rs), and `r-interface doctor`. The texture lookup (resolve.rs) reads every install
//! [`installs`] lists. The engine finds the player scripts itself, and on Linux only through `R_INTERFACE_ROBLOX_CONTENT`;
//! `r-interface play` under WSL sets that variable from this lookup at startup ([`hand_wsl_install_to_engine`]).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

/// Where a Studio content folder was found
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// `R_INTERFACE_ROBLOX_CONTENT` names it
    Variable,
    /// `ROBLOX_STUDIO_PATH`, the Studio locator's variable, names the install
    StudioPath,
    /// Studio installed on Windows: the registry's install, or one under `%LOCALAPPDATA%\Roblox\Versions`
    Windows,
    /// Studio installed on macOS (`RobloxStudio.app`)
    Mac,
    /// Studio installed on Windows, found from Linux under WSL (`/mnt/c/Users/<user>/AppData/Local/Roblox/Versions`)
    Wsl,
}

impl Source {
    /// What `r-interface doctor` says of it
    pub fn describe(self) -> &'static str {
        match self {
            Source::Variable => "R_INTERFACE_ROBLOX_CONTENT",
            Source::StudioPath => "ROBLOX_STUDIO_PATH",
            Source::Windows => "the Windows install",
            Source::Mac => "the macOS install",
            Source::Wsl => "the Windows install, found from WSL",
        }
    }
}

/// A Studio `content` folder and where it was found
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub content: PathBuf,
    pub source: Source,
}

impl Found {
    /// The folder holding the content folder, with `ExtraContent` and `PlatformContent` beside it: an install's version folder
    pub fn install(&self) -> &Path {
        self.content.parent().filter(|root| !root.as_os_str().is_empty()).unwrap_or(&self.content)
    }
}

/// A Studio install: a version folder holding `RobloxStudioBeta.exe` and its `content` folder
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Install {
    pub root: PathBuf,
    pub source: Source,
}

/// What the lookup reads of a machine: [`Machine::this`], or a test's own folders and kernel release
#[derive(Clone, Debug, Default)]
pub struct Machine {
    /// `%LOCALAPPDATA%` (else `%USERPROFILE%\AppData\Local`): its `Roblox\Versions` holds the Windows installs
    pub local: Option<PathBuf>,
    /// The Linux kernel's release (`/proc/sys/kernel/osrelease`); none on other systems
    pub kernel_release: Option<String>,
    /// The Windows users' folders as WSL mounts them: `/mnt/c/Users`
    pub windows_users: PathBuf,
}

impl Machine {
    /// This machine
    pub fn this() -> Machine {
        let variable = |name: &str| std::env::var_os(name).filter(|value| !value.is_empty()).map(PathBuf::from);
        Machine {
            local: variable("LOCALAPPDATA").or_else(|| variable("USERPROFILE").map(|home| home.join("AppData").join("Local"))),
            kernel_release: if cfg!(target_os = "linux") { std::fs::read_to_string("/proc/sys/kernel/osrelease").ok() } else { None },
            windows_users: PathBuf::from("/mnt/c/Users"),
        }
    }

    /// Linux under WSL: its kernel's release names Microsoft (`5.15.167.4-microsoft-standard-WSL2`, WSL 1's
    /// `4.4.0-19041-Microsoft`)
    pub fn is_wsl(&self) -> bool {
        self.kernel_release.as_deref().is_some_and(|release| release.to_ascii_lowercase().contains("microsoft"))
    }
}

/// Every Studio install on `machine` that `wanted` accepts, best first: the Windows installs under `local`'s
/// `Roblox/Versions`, then, on Linux under WSL, the ones under every Windows user's `AppData/Local/Roblox/Versions`. Each
/// group is newest first by its folder's modification time (one of a time by its path, so the pick never depends on the
/// listing's order). An install is a folder holding `RobloxStudioBeta.exe`.
pub fn installs(machine: &Machine, wanted: &dyn Fn(&Path) -> bool) -> Vec<Install> {
    let mut found = Vec::new();
    if let Some(local) = &machine.local {
        found.extend(newest_first(&[versions(local)], wanted, Source::Windows));
    }
    if machine.is_wsl() {
        let users: Vec<PathBuf> = std::fs::read_dir(&machine.windows_users)
            .into_iter()
            .flatten()
            .flatten()
            .map(|user| versions(&user.path().join("AppData").join("Local")))
            .collect();
        found.extend(newest_first(&users, wanted, Source::Wsl));
    }
    found
}

/// The folder Studio's installs are in, under a Windows user's `AppData\Local`
fn versions(local: &Path) -> PathBuf {
    local.join("Roblox").join("Versions")
}

/// The installs in `folders` that `wanted` accepts, newest first
fn newest_first(folders: &[PathBuf], wanted: &dyn Fn(&Path) -> bool, source: Source) -> Vec<Install> {
    let mut installs: Vec<(Option<SystemTime>, PathBuf)> = folders
        .iter()
        .flat_map(|folder| std::fs::read_dir(folder).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|root| root.join("RobloxStudioBeta.exe").is_file() && wanted(root))
        .map(|root| (std::fs::metadata(&root).and_then(|meta| meta.modified()).ok(), root))
        .collect();
    installs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    installs.into_iter().map(|(_, root)| Install { root, source }).collect()
}

/// The install the Studio locator (`roblox_install`, as Lune's `roblox.studioContentPath`) names: `ROBLOX_STUDIO_PATH`'s, else
/// the Windows registry's or macOS's application bundle. Its content folder may not exist.
pub(crate) fn locate() -> Option<Found> {
    let studio = roblox_install::RobloxStudio::locate().ok()?;
    let source = if std::env::var_os("ROBLOX_STUDIO_PATH").is_some() {
        Source::StudioPath
    } else if cfg!(target_os = "macos") {
        Source::Mac
    } else {
        Source::Windows
    };
    Some(Found { content: studio.content_path().to_path_buf(), source })
}

/// The Studio content folder r-interface reads Roblox's files from, and where it came from: the folder
/// `R_INTERFACE_ROBLOX_CONTENT` names when it is one (a batch job's own value on its thread), else [`installed`]'s.
pub fn content_folder() -> Option<Found> {
    let named = crate::engine::text::variable("R_INTERFACE_ROBLOX_CONTENT").map(PathBuf::from);
    content_folder_with(named, HANDED.get(), installed)
}

/// [`content_folder`] with the variable's value, the folder startup handed on in it and the install lookup as parameters
fn content_folder_with(named: Option<PathBuf>, handed: Option<&Found>, installed: impl FnOnce() -> Option<Found>) -> Option<Found> {
    if let Some(content) = named.filter(|named| named.is_dir()) {
        // (the folder `r-interface play` put in the variable under WSL keeps its source)
        let source = handed.filter(|handed| handed.content == content).map_or(Source::Variable, |handed| handed.source);
        return Some(Found { content, source });
    }
    installed()
}

/// The Studio install r-interface finds without `R_INTERFACE_ROBLOX_CONTENT`, and where: the one the Studio locator names
/// when its content folder is there, else the first of [`installs`] that holds Studio's fonts. Found once a process, and
/// again when its folder is gone (a Studio update removes the old version's).
pub fn installed() -> Option<Found> {
    static FOUND: OnceLock<Mutex<Option<Found>>> = OnceLock::new();
    let cache = FOUND.get_or_init(|| r_engine::alloc::long_lived(|| Mutex::new(None)));
    cached(cache, || installed_on(&Machine::this(), locate))
}

/// [`installed`]'s lookup on `machine`, with the Studio locator `locate`
fn installed_on(machine: &Machine, locate: impl FnOnce() -> Option<Found>) -> Option<Found> {
    if let Some(found) = locate().filter(|found| found.content.is_dir()) {
        return Some(found);
    }
    let holds_fonts = |root: &Path| root.join("content").join("fonts").is_dir();
    let install = installs(machine, &holds_fonts).into_iter().next()?;
    Some(Found { content: install.root.join("content"), source: install.source })
}

/// The folder `cache` holds while it is there, else what `find` finds now (kept for the next call)
fn cached(cache: &Mutex<Option<Found>>, find: impl FnOnce() -> Option<Found>) -> Option<Found> {
    if let Ok(guard) = cache.lock()
        && let Some(found) = guard.as_ref().filter(|found| found.content.is_dir())
    {
        return Some(found.clone());
    }
    let found = r_engine::alloc::long_lived(find);
    if let Ok(mut guard) = cache.lock() {
        *guard = found.clone();
    }
    found
}

/// The folder [`hand_wsl_install_to_engine`] put in `R_INTERFACE_ROBLOX_CONTENT`
static HANDED: OnceLock<Found> = OnceLock::new();

/// `r-interface play` under WSL with `R_INTERFACE_ROBLOX_CONTENT` unset: sets the variable to the content folder [`installed`]
/// finds, for this process, its threads and its children. The engine looks for Roblox's player scripts (the PlayerModule,
/// PlayerScriptsLoader, RbxCharacterSounds and a character's Animate) itself, and on Linux only in the install that variable
/// names. [`content_folder`] still says where the folder came from.
///
/// Only the commands that start the player scripts do this: a render service and a batch runner compare their own
/// variables with each request's, and the lookup gives their fonts and textures the same install without it.
///
/// # Safety
/// Must run before any thread starts, so that nothing reads the environment while it changes (the `paths` module comment).
pub unsafe fn hand_wsl_install_to_engine() {
    let Some(found) = wsl_hand_off(std::env::var_os("R_INTERFACE_ROBLOX_CONTENT").as_deref(), &Machine::this(), installed) else {
        return;
    };
    // SAFETY: the caller guarantees that no other thread exists yet
    unsafe { std::env::set_var("R_INTERFACE_ROBLOX_CONTENT", &found.content) };
    let _ = HANDED.set(found);
}

/// The folder [`hand_wsl_install_to_engine`] gives the engine: [`installed`]'s, on Linux under WSL when the variable is unset
fn wsl_hand_off(variable: Option<&OsStr>, machine: &Machine, installed: impl FnOnce() -> Option<Found>) -> Option<Found> {
    if variable.is_some_and(|value| !value.is_empty()) || !machine.is_wsl() {
        return None;
    }
    installed()
}

#[cfg(test)]
mod tests {
    use super::*;

    const WSL2: &str = "5.15.167.4-microsoft-standard-WSL2\n";
    const WSL1: &str = "4.4.0-19041-Microsoft\n";
    const PLAIN_LINUX: &str = "6.8.0-1021-azure\n";

    /// Sets a folder's modification time (after everything inside it is written, since writing changes it)
    fn set_modified(folder: &Path, seconds: u64) {
        #[cfg(windows)]
        let handle = {
            use std::os::windows::fs::OpenOptionsExt;
            // FILE_WRITE_ATTRIBUTES; FILE_FLAG_BACKUP_SEMANTICS lets a folder be opened
            std::fs::OpenOptions::new().access_mode(0x100).custom_flags(0x0200_0000).open(folder).unwrap()
        };
        #[cfg(not(windows))]
        let handle = std::fs::File::open(folder).unwrap();
        handle.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds)).unwrap();
    }

    /// A stand-in install at `root`: an empty `RobloxStudioBeta.exe` and an empty `content` folder (with an empty `fonts`
    /// folder when `fonts`), modified at `seconds`
    fn fake_install(root: &Path, fonts: bool, seconds: u64) {
        std::fs::create_dir_all(root.join("content")).unwrap();
        if fonts {
            std::fs::create_dir_all(root.join("content").join("fonts")).unwrap();
        }
        std::fs::write(root.join("RobloxStudioBeta.exe"), "").unwrap();
        set_modified(root, seconds);
    }

    fn roots(installs: &[Install]) -> Vec<(PathBuf, Source)> {
        installs.iter().map(|install| (install.root.clone(), install.source)).collect()
    }

    /// Linux under WSL finds Studio on the Windows side as Windows does: the newest version folder holding RobloxStudioBeta.exe
    /// (and fonts, for the content folder), across the Windows users; a plain Linux machine finds nothing there
    #[test]
    fn wsl_finds_the_newest_windows_install_and_plain_linux_does_not_look() {
        let base = crate::test_dirs::unique("r-interface-studio-wsl");
        let users = base.join("Users");
        let alice = users.join("alice").join("AppData").join("Local").join("Roblox").join("Versions");
        let bob = users.join("bob").join("AppData").join("Local").join("Roblox").join("Versions");
        fake_install(&alice.join("version-old"), true, 1_000_000_000);
        fake_install(&alice.join("version-new"), true, 1_000_000_020);
        fake_install(&bob.join("version-middle"), true, 1_000_000_010);
        // Newer still, but no Studio (the player's own install) or no fonts
        std::fs::create_dir_all(alice.join("version-player").join("content").join("fonts")).unwrap();
        set_modified(&alice.join("version-player"), 1_000_000_030);
        fake_install(&alice.join("version-fontless"), false, 1_000_000_040);
        // A user without Studio, and a file among the users
        std::fs::create_dir_all(users.join("Public")).unwrap();
        std::fs::write(users.join("desktop.ini"), "").unwrap();

        let machine = |release: Option<&str>| Machine { local: None, kernel_release: release.map(str::to_owned), windows_users: users.clone() };
        let wsl = machine(Some(WSL2));
        assert!(wsl.is_wsl() && machine(Some(WSL1)).is_wsl());
        assert_eq!(
            roots(&installs(&wsl, &|_| true)),
            [
                (alice.join("version-fontless"), Source::Wsl),
                (alice.join("version-new"), Source::Wsl),
                (bob.join("version-middle"), Source::Wsl),
                (alice.join("version-old"), Source::Wsl),
            ]
        );
        let newest = Found { content: alice.join("version-new").join("content"), source: Source::Wsl };
        assert_eq!(installed_on(&wsl, || None), Some(newest.clone()));
        assert_eq!(installed_on(&machine(Some(WSL1)), || None), Some(newest.clone()));
        assert_eq!(newest.install(), alice.join("version-new"));

        // Plain Linux, and the systems with no kernel release read, never look at the Windows side
        for other in [machine(Some(PLAIN_LINUX)), machine(None)] {
            assert!(!other.is_wsl());
            assert!(installs(&other, &|_| true).is_empty());
            assert_eq!(installed_on(&other, || None), None);
        }

        // %LOCALAPPDATA%'s installs come first, even when older; the locator's install before every one when it is there
        let local = base.join("local");
        let windows = local.join("Roblox").join("Versions").join("version-windows");
        fake_install(&windows, true, 1_000_000_001);
        let both = Machine { local: Some(local), ..wsl.clone() };
        assert_eq!(roots(&installs(&both, &|_| true))[..2], [(windows.clone(), Source::Windows), (alice.join("version-fontless"), Source::Wsl)]);
        assert_eq!(installed_on(&both, || None), Some(Found { content: windows.join("content"), source: Source::Windows }));
        let located = Found { content: base.join("located").join("content"), source: Source::StudioPath };
        assert_eq!(installed_on(&wsl, || Some(located.clone())), Some(newest.clone()), "a located folder that is not there");
        std::fs::create_dir_all(&located.content).unwrap();
        assert_eq!(installed_on(&wsl, || Some(located.clone())), Some(located));

        let _ = std::fs::remove_dir_all(&base);
    }

    /// R_INTERFACE_ROBLOX_CONTENT wins over the lookup when it names a folder; the folder `play` handed on in it under WSL
    /// keeps its source; only WSL with the variable unset hands one on
    #[test]
    fn the_variable_wins_and_only_wsl_without_it_hands_the_install_on() {
        let base = crate::test_dirs::unique("r-interface-studio-variable");
        let named = base.join("copy").join("content");
        std::fs::create_dir_all(&named).unwrap();
        let wsl = Found { content: base.join("version-new").join("content"), source: Source::Wsl };
        let never = || -> Option<Found> { panic!("the variable wins") };

        assert_eq!(content_folder_with(Some(named.clone()), None, never), Some(Found { content: named.clone(), source: Source::Variable }));
        assert_eq!(content_folder_with(Some(named.clone()), Some(&wsl), never), Some(Found { content: named.clone(), source: Source::Variable }));
        std::fs::create_dir_all(&wsl.content).unwrap();
        assert_eq!(content_folder_with(Some(wsl.content.clone()), Some(&wsl), never), Some(wsl.clone()));
        // A variable naming no folder, or none, leaves it to the lookup
        assert_eq!(content_folder_with(Some(base.join("nowhere")), None, || Some(wsl.clone())), Some(wsl.clone()));
        assert_eq!(content_folder_with(None, None, || None), None);

        let machine = |release: &str| Machine { kernel_release: Some(release.to_owned()), ..Machine::default() };
        assert_eq!(wsl_hand_off(None, &machine(WSL2), || Some(wsl.clone())), Some(wsl.clone()));
        assert_eq!(wsl_hand_off(Some(OsStr::new("")), &machine(WSL2), || Some(wsl.clone())), Some(wsl.clone()));
        assert_eq!(wsl_hand_off(Some(named.as_os_str()), &machine(WSL2), never), None);
        assert_eq!(wsl_hand_off(None, &machine(PLAIN_LINUX), never), None);
        assert_eq!(wsl_hand_off(None, &Machine::default(), never), None);
        assert_eq!(wsl_hand_off(None, &machine(WSL2), || None), None);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_install_is_found_again_after_its_folder_disappears() {
        let base = crate::test_dirs::unique("r-interface-studio-update");
        let found = |name: &str| Found { content: base.join(name).join("content"), source: Source::Windows };
        let (v1, v2) = (found("version-aaa"), found("version-bbb"));
        std::fs::create_dir_all(&v1.content).unwrap();
        let cache = Mutex::new(None);

        let calls = std::cell::Cell::new(0usize);
        let first = cached(&cache, || {
            calls.set(calls.get() + 1);
            Some(v1.clone())
        });
        assert_eq!((first.as_ref(), calls.get()), (Some(&v1), 1));

        // While v1 is still on disk, the cached folder is kept without looking again
        let kept = cached(&cache, || {
            calls.set(calls.get() + 1);
            Some(v2.clone())
        });
        assert_eq!((kept.as_ref(), calls.get()), (Some(&v1), 1));

        // A Studio update removes v1 and installs v2: the lookup runs again
        std::fs::remove_dir_all(base.join("version-aaa")).unwrap();
        std::fs::create_dir_all(&v2.content).unwrap();
        let updated = cached(&cache, || {
            calls.set(calls.get() + 1);
            Some(v2.clone())
        });
        assert_eq!((updated.as_ref(), calls.get()), (Some(&v2), 2));

        let _ = std::fs::remove_dir_all(&base);
    }
}
