//! Checkout and standalone locations used by both the host and the renderer.
use std::{collections::BTreeMap, ffi::OsString, path::{Path, PathBuf}};

/// Windows' `canonicalize` returns verbatim paths (`\\?\C:\...`). Paths are compared and handed to
/// Node as plain strings, so the prefix is dropped to match the paths users and the CLI write. A
/// network path (`\\?\UNC\server\share`) becomes `\\server\share`.
#[cfg(windows)]
fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(network_path) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{network_path}"));
    }
    if let Some(local_path) = text.strip_prefix(r"\\?\") {
        return PathBuf::from(local_path);
    }
    path
}

#[cfg(not(windows))]
fn without_verbatim_prefix(path: PathBuf) -> PathBuf {
    path
}

/// `path.canonicalize()` with the Windows verbatim prefix removed (see [`without_verbatim_prefix`]).
pub fn canonical_path(path: &Path) -> std::io::Result<PathBuf> {
    Ok(without_verbatim_prefix(path.canonicalize()?))
}

/// The checkout this binary was built from, as Cargo saw it at compile time.
#[cfg(not(feature = "web"))]
fn build_checkout() -> PathBuf {
    let native_dir = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap();
    native_dir.parent().unwrap().to_path_buf()
}

/// True in standalone mode: a build marked `R_INTERFACE_RELEASE_BUILD=1`. The answer is the same for the
/// whole process, including every batch job and every copy of the executable.
pub fn is_standalone() -> bool {
    option_env!("R_INTERFACE_RELEASE_BUILD") == Some("1")
}

/// A path from an environment variable. An empty value counts as unset.
pub fn env_path(name: &str) -> Option<PathBuf> {
    std::env::var_os(name)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// The state directory of a standalone build: `R_INTERFACE_STATE_DIR`, else `R_INTERFACE_CACHE_DIR`
/// (the names the Node CLI reads), else the per-user cache folder. `env` is a parameter so tests
/// can pass their own variables.
fn standalone_state_with(os: &str, env: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    env("R_INTERFACE_STATE_DIR")
        .or_else(|| env("R_INTERFACE_CACHE_DIR"))
        .or_else(|| user_cache_with(os, env))
}

pub fn standalone_state() -> anyhow::Result<PathBuf> {
    standalone_state_with(std::env::consts::OS, env_path)
        .ok_or_else(|| anyhow::anyhow!("No user cache folder was found. Set R_INTERFACE_STATE_DIR"))
}

/// `%LOCALAPPDATA%\r-interface` on Windows, `~/Library/Caches/r-interface` on macOS, and
/// `$XDG_CACHE_HOME/r-interface` (else `~/.cache/r-interface`) elsewhere.
fn user_cache_with(os: &str, env: impl Fn(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    let base = match os {
        "windows" => env("LOCALAPPDATA"),
        "macos" => env("HOME").map(|home| home.join("Library/Caches")),
        _ => env("XDG_CACHE_HOME").or_else(|| env("HOME").map(|home| home.join(".cache"))),
    }?;
    Some(base.join("r-interface"))
}

/// The engine's "repo", which is where it keeps its caches. Checkout mode: the checkout this
/// binary was built from. Standalone mode: `R_INTERFACE_REPO`, else the state directory.
#[cfg(not(feature = "web"))]
pub fn default_repo() -> PathBuf {
    if !is_standalone() {
        return build_checkout();
    }
    env_path("R_INTERFACE_REPO")
        // Without a cache location this is an empty path, but `initialize` has already refused to start
        .or_else(|| standalone_state_with(std::env::consts::OS, env_path))
        .unwrap_or_default()
}

/// The web build runs on the page's own file system.
#[cfg(feature = "web")]
pub fn default_repo() -> PathBuf {
    PathBuf::from("/r-interface")
}

/// `R_INTERFACE_*` variables by name, as a batch runner has them or a batch job asks for them.
pub type RInterfaceVariables = BTreeMap<OsString, OsString>;

/// Said when an image only an open Studio could give (reading it needs the r-interface CLI's Studio bridge) is
/// asked for and there is no checkout to run the CLI from.
pub const HELPER_REQUIRED: &str =
    "needs the r-interface CLI from a checkout with Node.js; set R_INTERFACE_ASSET_REPO to that checkout";

/// A script of the r-interface CLI (`relative`, e.g. `cli/studio-images.mjs`), or HELPER_REQUIRED when there is
/// no checkout to run it from: `repo`'s in checkout mode; in standalone mode `R_INTERFACE_ASSET_REPO`'s, else
/// `repo`'s. The file must exist. Its real path: Node resolves the links in a script's path but reports
/// the command-line path as written, and a relative `R_INTERFACE_ASSET_REPO` must not depend on the working
/// directory.
pub fn checkout_script(repo: &Path, relative: &str) -> Result<PathBuf, String> {
    let repo = if is_standalone() { env_path("R_INTERFACE_ASSET_REPO").unwrap_or_else(|| repo.to_path_buf()) } else { repo.to_path_buf() };
    let script = repo.join(relative);
    if !script.is_file() {
        return Err(HELPER_REQUIRED.into());
    }
    canonical_path(&script).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn canonical_paths_keep_network_shares_and_drop_local_verbatim_prefixes() {
        assert_eq!(
            without_verbatim_prefix(PathBuf::from(r"\\?\UNC\server\share\project")),
            PathBuf::from(r"\\server\share\project")
        );
        assert_eq!(
            without_verbatim_prefix(PathBuf::from(r"\\?\C:\project")),
            PathBuf::from(r"C:\project")
        );
    }

    #[test]
    fn standalone_cache_uses_only_redirected_user_locations() {
        let temp = std::env::temp_dir().join("r-interface-path-tests");
        let env = |key: &str| match key {
            "HOME" => Some(temp.join("home")),
            "LOCALAPPDATA" => Some(temp.join("local")),
            "XDG_CACHE_HOME" => Some(temp.join("xdg")),
            _ => None,
        };
        assert_eq!(
            user_cache_with("windows", env),
            Some(temp.join("local/r-interface"))
        );
        assert_eq!(
            user_cache_with("macos", env),
            Some(temp.join("home/Library/Caches/r-interface"))
        );
        assert_eq!(user_cache_with("linux", env), Some(temp.join("xdg/r-interface")));
        // Linux without XDG_CACHE_HOME falls back to ~/.cache
        assert_eq!(
            user_cache_with("linux", |key| (key == "HOME").then(|| temp.join("home"))),
            Some(temp.join("home/.cache/r-interface"))
        );
        assert_eq!(user_cache_with("linux", |_| None), None);
        // R_INTERFACE_STATE_DIR wins over R_INTERFACE_CACHE_DIR, and both win over the user cache
        assert_eq!(
            standalone_state_with("linux", |key| match key {
                "R_INTERFACE_STATE_DIR" => Some(temp.join("state")),
                "R_INTERFACE_CACHE_DIR" => Some(temp.join("alias")),
                "XDG_CACHE_HOME" => Some(temp.join("xdg")),
                _ => None,
            }),
            Some(temp.join("state"))
        );
        assert_eq!(
            standalone_state_with("linux", |key| (key == "R_INTERFACE_CACHE_DIR")
                .then(|| temp.join("alias"))),
            Some(temp.join("alias"))
        );
    }
}
