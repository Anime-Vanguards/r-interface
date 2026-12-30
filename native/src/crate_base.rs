//! Shared environment, content resolution, font metrics and the scene-to-renderer contract.
#[cfg(all(any(test, feature = "test-support"), feature = "native"))]
pub mod key_handover;
#[cfg(feature = "native")]
pub mod download;
pub mod memtrace;
#[cfg(feature = "native")]
pub mod process;
pub mod resolve;
pub mod studio;
#[cfg(feature = "native")]
pub mod viewports;

pub mod engine {
    pub use r_engine::*;
    pub use r_engine::gui::cache_counts;
    pub use crate::paths::default_repo;
    pub mod env;
    pub mod sky;
    pub mod text;
}

pub use engine::{microprofile, state_dir};
#[path = "base/paths.rs"]
pub mod paths;
#[cfg(feature = "native")]
#[path = "redaction.rs"]
pub mod report;
#[cfg(any(test, feature = "test-support"))]
pub mod test_dirs;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub mod test_gpu;
#[cfg(feature = "test-support")]
pub mod parity_record;

// The raster crate shares fixtures with capture tests. Using base's test feature here
// keeps raster's own features (and its FreeType build script) identical in both builds.
#[cfg(feature = "test-support")]
#[doc(hidden)]
#[macro_export]
macro_rules! with_test_support {
    ($($items:tt)*) => { $($items)* };
}

#[cfg(not(feature = "test-support"))]
#[doc(hidden)]
#[macro_export]
macro_rules! with_test_support {
    ($($items:tt)*) => {};
}

#[cfg(any(test, feature = "test-support"))]
pub fn native_dir() -> &'static std::path::Path {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap()
}

pub mod render {
    pub mod geometry;
    pub mod packet;
}

#[path = "base/viewport.rs"]
pub mod viewport;

#[path = "base/number.rs"]
pub mod number;
