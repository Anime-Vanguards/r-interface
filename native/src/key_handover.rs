//! Subprocess checks of key handover, called by both test binaries.
use crate::download::{API_KEY_VARIABLE, COOKIE_SETTING, CREDENTIAL_VARIABLES, drop_account_from_environment, take_api_key_from_environment};
use std::{path::Path, process::Command};

pub const DUMMY: &str = "dummy-handed-over-key-0123456789";
const ROLE: &str = "R_INTERFACE_TEST_KEY_HANDOVER";

/// Runs `check` in processes of their own, after r-interface's startup took the key out of the environment: the key in
/// its variable in one, in the file `R_INTERFACE_COOKIE_ENV` names in the other. Then a child process that one starts
/// must find the key nowhere in its environment. `test` is the calling test's full name; `check` gets an empty folder.
pub fn started_with_a_key(test: &str, check: impl FnOnce(&Path)) {
    started(test, &["variable", "file"], check);
}

/// [`started_with_a_key`] with no key configured
#[cfg(feature = "desktop")]
pub fn started_without_a_key(test: &str, check: impl FnOnce(&Path)) {
    started(test, &["nowhere"], check);
}

fn started(test: &str, keys: &[&str], check: impl FnOnce(&Path)) {
    let run = |command: &mut Command, what: &str| {
        let output = command.args(["--exact", test, "--test-threads", "1"]).output().unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{what}: {stdout}\n{}", String::from_utf8_lossy(&output.stderr));
    };
    let this = std::env::current_exe().unwrap();
    match std::env::var(ROLE).as_deref() {
        Err(_) => {
            for &from in keys {
                let folder = crate::test_dirs::unique("r-interface-key-handover");
                std::fs::create_dir_all(&folder).unwrap();
                let mut command = Command::new(&this);
                // (nothing of this machine's own credentials, nor r-object's shared store, nor a standby setting)
                for name in CREDENTIAL_VARIABLES.into_iter().chain([COOKIE_SETTING, "R_OBJECT_COOKIE_ENV", "R_INTERFACE_COOKIE_ENV"]) {
                    command.env_remove(name);
                }
                for name in ["R_INTERFACE_PLAY_STANDBY", "R_INTERFACE_STANDBY_NO_REPLENISH", "R_INTERFACE_PLAY_OFFSCREEN"] {
                    command.env_remove(name);
                }
                command.env(ROLE, &folder).env("R_OBJECT_STATE_DIR", folder.join("state")).env("R_OBJECT_STORE", "0").env("R_OBJECT_ROBLOX_CONTENT", folder.join("content"));
                if from == "variable" {
                    command.env(API_KEY_VARIABLE, DUMMY);
                } else if from == "file" {
                    let file = folder.join("key.env");
                    std::fs::write(&file, format!("{API_KEY_VARIABLE}=\"{DUMMY}\"\n")).unwrap();
                    command.env("R_INTERFACE_COOKIE_ENV", file);
                }
                run(&mut command, from);
                let _ = std::fs::remove_dir_all(&folder);
            }
        }
        Ok("child") => {
            assert!(std::env::var_os(API_KEY_VARIABLE).is_none() && std::env::var_os("R_INTERFACE_COOKIE_ENV").is_none(), "a child inherits the key");
            assert!(std::env::vars_os().all(|(_, value)| !value.to_string_lossy().contains(DUMMY)), "a child has the key under another name");
        }
        Ok(folder) => {
            // SAFETY: this test process runs this one test, on one thread
            unsafe {
                take_api_key_from_environment();
                drop_account_from_environment(false);
            }
            check(Path::new(folder));
            run(Command::new(&this).env(ROLE, "child"), "a child process");
        }
    }
}

/// `assets` has the key it was handed, and shows it nowhere
#[cfg(feature = "desktop")]
pub fn assert_handed(assets: &r_object_assets::Assets) {
    assert_eq!(assets.api_key_source().as_deref(), Some("given by the program"));
    assert!(assets.has_api_key());
    let error = assets.fetch("rbxassetid://1").unwrap_err();
    let shown = format!("{error} {error:?} {:?} {:?}", assets.config(), assets.api_key_source());
    assert!(!shown.contains(DUMMY), "{shown}");
}
