//! `r-interface doctor [--json]`: what this install uses and what it is missing, each with how to fix it:
//! the build, the state directory, the Roblox Studio install fonts and textures come from, the account
//! private assets are downloaded with (never its secret), and r-object, which draws ViewportFrames.
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use crate::download::Account;
use crate::studio::{Found, Source};

/// The checks, as `(name, value, problem)`: a problem says what is missing and how to get it
pub(crate) fn checks() -> Vec<(&'static str, String, bool)> {
    let repo = crate::paths::default_repo();
    let build = if crate::paths::is_standalone() { "release build".to_owned() } else { format!("checkout build of {}", repo.display()) };
    let mut checks = vec![("r-interface", format!("{} ({build})", env!("CARGO_PKG_VERSION")), false)];
    checks.push(("state", crate::state_dir(&repo).display().to_string(), false));
    let content = std::env::var_os("R_INTERFACE_ROBLOX_CONTENT").filter(|content| !content.is_empty()).map(PathBuf::from);
    checks.push(studio_check(content.as_deref(), crate::studio::installed()));
    let mut resolver = crate::resolve::Resolver::new(&repo, true);
    let account = match resolver.downloads_mut().account() {
        Account::Broker { .. } => Some("an account broker (its token is never shown)".to_owned()),
        Account::Cookie(_) => Some("the account cookie (never shown)".to_owned()),
        Account::BrokerRefused(_) | Account::Public => None,
    };
    let account = account.as_deref();
    checks.push((
        "account",
        match (resolver.downloads_mut().api_key_state(), account) {
            (Some(Ok(())), Some(account)) => format!("an Open Cloud API key (never shown), then {account}"),
            (Some(Ok(())), None) => "an Open Cloud API key (never shown)".to_owned(),
            (Some(Err(reason)), account) => format!("{}; {reason}", account.unwrap_or("none: public assets only")),
            (None, Some(account)) => account.to_owned(),
            (None, None) => "none: public assets only (an Open Cloud API key reads your private ones; a cookie is used only with ROBLOX_ASSET_DELIVERY_USE_COOKIE=1: docs/assets.md)".to_owned(),
        },
        false,
    ));
    checks.push(match crate::viewports::executable(&repo) {
        Ok(worker) => match worker_version(&worker) {
            Ok(version) => ("viewports", format!("{} ({version})", worker.display()), false),
            Err(problem) => ("viewports", problem, true),
        },
        Err(missing) => ("viewports", missing, true),
    });
    checks
}

/// The `studio` check: where fonts and built-in textures come from, and where that folder was found, from `content`
/// (R_INTERFACE_ROBLOX_CONTENT, when set) and `install` (the Studio install r-interface finds without it: on Windows, or under
/// WSL on the Windows side). A `content` that is not a folder, or lacks the `fonts` or `textures` folder r-interface reads (the
/// font lookup takes any folder it names, so text is then not drawn), is a problem as much as no Studio at all.
fn studio_check(content: Option<&Path>, install: Option<Found>) -> (&'static str, String, bool) {
    const FIX: &str = "set R_INTERFACE_ROBLOX_CONTENT to a Roblox Studio content folder, the one that holds fonts/ and textures/";
    let install = install.map(|found| format!("{} ({})", found.install().display(), found.source.describe()));
    let Some(content) = content else {
        return match install {
            Some(install) => ("studio", install, false),
            None => ("studio", "not found: fonts and built-in textures come from a Roblox Studio install (or set R_INTERFACE_ROBLOX_CONTENT to its content folder)".to_owned(), true),
        };
    };
    let named = format!("R_INTERFACE_ROBLOX_CONTENT is {}", content.display());
    if !content.is_dir() {
        let instead = match &install {
            Some(install) => format!("fonts and built-in textures come from {install} instead"),
            None => "with no Roblox Studio install either, text is not drawn and built-in textures are missing".to_owned(),
        };
        return ("studio", format!("{named}, which is not a folder: {instead} ({FIX})"), true);
    }
    let missing: Vec<&str> = ["fonts", "textures"].into_iter().filter(|folder| !content.join(folder).is_dir()).collect();
    if !missing.is_empty() {
        let mut effects = Vec::new();
        if missing.contains(&"fonts") {
            effects.push("text is not drawn".to_owned());
        }
        if missing.contains(&"textures") {
            effects.push(match &install {
                Some(install) => format!("built-in textures come from {install}"),
                None => "built-in textures are missing".to_owned(),
            });
        }
        let folders = missing.iter().map(|folder| format!("{folder}/")).collect::<Vec<_>>().join(" or ");
        return ("studio", format!("{named}, which has no {folders} folder: {} ({FIX})", effects.join("; ")), true);
    }
    // (the install folder holding it, as textures are looked up)
    let given = Found { content: content.to_path_buf(), source: Source::Variable };
    ("studio", format!("{} ({})", given.install().display(), given.source.describe()), false)
}

/// The worker's version, or why it can't draw ViewportFrames
fn worker_version(worker: &Path) -> Result<String, String> {
    let run = |args: &[&str]| crate::download::without_account(&mut Command::new(worker)).args(args).stdin(Stdio::null()).stderr(Stdio::null()).output();
    let version = run(&["--version"]).ok().map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned()).filter(|version| !version.is_empty());
    let version = version.unwrap_or_else(|| "version unknown".into());
    match run(&["viewport-worker", "--help"]) {
        Ok(output) if output.status.success() => Ok(version),
        Ok(_) => Err(format!("{} ({version}) has no viewport worker: ViewportFrames need r-object 0.5.0 or later", worker.display())),
        Err(error) => Err(format!("{} can't be started: {error}", worker.display())),
    }
}

pub fn cli(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("usage: r-interface doctor [--json]\n\nWhat this install uses and what it is missing: the build, the state directory, the Roblox\nStudio install, the account for private assets and r-object, which draws ViewportFrames.");
        return 0;
    }
    if let Some(unknown) = args.iter().find(|arg| *arg != "--json") {
        eprintln!("r-interface doctor: unknown argument {unknown} (usage: r-interface doctor [--json])");
        return 2;
    }
    let checks = checks();
    if args.iter().any(|arg| arg == "--json") {
        let object: serde_json::Map<String, Value> = checks.iter().map(|(name, value, _)| (name.to_string(), json!(value))).collect();
        println!("{}", Value::Object(object));
    } else {
        for (name, value, problem) in &checks {
            println!("{}{name:<10} {value}", if *problem { "! " } else { "  " });
        }
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A R_INTERFACE_ROBLOX_CONTENT that is not a folder, or lacks fonts/ or textures/, is a problem, as no Studio at all is;
    /// a whole content folder is not. Each folder says where it was found.
    #[test]
    fn a_studio_content_folder_that_is_missing_or_lacks_fonts_is_a_problem() {
        let directory = crate::test_dirs::unique("r-interface-doctor");
        let install = Found { content: directory.join("install").join("content"), source: Source::Windows };
        let installed = format!("{} (the Windows install)", directory.join("install").display());
        let content = directory.join("copy").join("content");
        std::fs::create_dir_all(content.join("textures")).unwrap();

        let (_, value, problem) = studio_check(Some(&directory.join("nowhere")), None);
        assert!(problem && value.contains("which is not a folder") && value.contains("text is not drawn"), "{value}");
        let (_, value, problem) = studio_check(Some(&directory.join("nowhere")), Some(install.clone()));
        assert!(problem && value.contains(&format!("come from {installed} instead")), "{value}");

        let (_, value, problem) = studio_check(Some(&content), Some(install.clone()));
        assert!(problem && value.contains("which has no fonts/ folder: text is not drawn") && value.contains("R_INTERFACE_ROBLOX_CONTENT"), "{value}");
        std::fs::create_dir_all(content.join("fonts")).unwrap();
        let named = format!("{} (R_INTERFACE_ROBLOX_CONTENT)", directory.join("copy").display());
        assert_eq!(studio_check(Some(&content), Some(install.clone())), ("studio", named, false));
        std::fs::remove_dir_all(content.join("textures")).unwrap();
        let (_, value, problem) = studio_check(Some(&content), None);
        assert!(problem && value.contains("which has no textures/ folder: built-in textures are missing"), "{value}");

        assert_eq!(studio_check(None, Some(install.clone())), ("studio", installed, false));
        // Under WSL, the install on the Windows side
        let wsl = Found { content: PathBuf::from("/mnt/c/Users/someone/AppData/Local/Roblox/Versions/version-new/content"), source: Source::Wsl };
        let (_, value, problem) = studio_check(None, Some(wsl));
        assert!(!problem && value.ends_with("version-new (the Windows install, found from WSL)"), "{value}");
        assert!(studio_check(None, None).2);
        let _ = std::fs::remove_dir_all(&directory);
    }
}
