//! Compose a GUI session, prepared scene and backend into story and sequence captures.
#[cfg(feature = "native")]
pub mod cursor;
#[cfg(feature = "native")]
pub mod placeholder;
#[cfg(feature = "native")]
pub mod sequence;
#[cfg(feature = "native")]
pub mod story_render;
#[cfg(feature = "native")]
pub mod world_letters;

#[cfg(feature = "native")]
use r_interface_base::{download, process, resolve};
#[cfg(feature = "native")]
use r_interface_gui::{hints, paths, term};
#[cfg(any(feature = "native", test))]
use r_interface_raster::{assets, backdrop, glyphs, presentation, scene};
#[cfg(all(not(test), feature = "native"))]
use r_interface_gui::engine;
#[cfg(test)]
use r_interface_base::{native_dir, test_dirs, test_gpu};
#[cfg(all(test, feature = "native"))]
mod test_delivery;
#[cfg(test)]
use r_interface_base::parity_record;

#[cfg(all(test, feature = "desktop"))]
use r_interface_gui::play;

#[cfg(test)]
mod engine {
    pub use r_interface_gui::engine::*;

    pub mod export {
        pub use r_interface_gui::engine::export::*;
        mod scene_tests;
        mod docs_tests;
    }
    pub mod input {
        pub use r_interface_gui::engine::input::*;
        mod docs_tests;
        mod docs_pairs;
    }
    mod particles {
        mod tests;
    }
    #[path = "session_scene_tests.rs"]
    mod session_tests;
    mod session_dirty_tests;
}

pub mod render {
    pub use r_interface_raster::render::*;
    #[cfg(not(test))]
    pub use r_interface_backend::render::gpu;
    #[cfg(all(not(test), feature = "native"))]
    pub use r_interface_backend::render::cpu;

    #[cfg(test)]
    use r_interface_backend::render::shader_eval;
    #[cfg(test)]
    pub mod gpu {
        pub use r_interface_backend::render::gpu::*;
        pub(crate) mod tests;
    }
    #[cfg(all(test, feature = "native"))]
    pub mod cpu {
        pub use r_interface_backend::render::cpu::*;
        mod tests;
    }
    #[cfg(test)]
    pub mod edges {
        pub use r_interface_raster::render::edges::*;
        mod shape_tests;
    }
    #[cfg(test)]
    mod image_records {
        mod tests;
    }
    #[cfg(test)]
    mod scene_draw {
        mod tests;
    }
    #[cfg(test)]
    pub mod particles2d {
        pub use r_interface_raster::render::particles2d::*;
        mod tests;
    }
}
