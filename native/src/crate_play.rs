//! Desktop play host, live world, replay and window.
#![cfg(feature = "desktop")]

pub mod microprofiler_ui;
pub mod play;

use r_interface_base::{download, memtrace, microprofile, studio};
use r_interface_capture::{render, story_render, world_letters};
use r_interface_gui::{luau_profile, paths, places, rojo};
use r_interface_raster::{assets, presentation, scene};

#[cfg(not(test))]
use r_interface_gui::engine;
#[cfg(test)]
use r_interface_base::{key_handover, native_dir, process, test_dirs, test_gpu};
#[cfg(test)]
mod test_delivery;
#[cfg(test)]
mod engine {
    pub use r_interface_gui::engine::*;

    pub mod script_assets {
        pub use r_interface_gui::engine::script_assets::*;
        mod tests;
    }
}
