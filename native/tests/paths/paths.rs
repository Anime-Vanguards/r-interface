//! Run the standalone path inventory without compiling the programs it inspects.

#![cfg(test)]

use std::path::Path;

#[path = "../../src/options.rs"]
mod options;
pub use options::{NativeOptions, StoryDevice};
#[path = "../support/process.rs"]
pub mod process;
#[path = "../support/path_contract.rs"]
mod path_contract;

fn native_dir() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap()
}

// Clap evaluates the defaults even when listing just the names, aliases and positionals. The
// standalone suite checks the real default paths in checkout and installed builds.
mod paths {
    use std::path::{Path, PathBuf};

    pub fn default_repo() -> PathBuf {
        super::native_dir().parent().unwrap().into()
    }

    pub fn default_project(repo: &Path) -> PathBuf {
        repo.join("project")
    }

    pub fn default_output() -> PathBuf {
        PathBuf::from("out/native")
    }
}
