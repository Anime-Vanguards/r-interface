//! Execute prepared render packets and read back their pixels.
use r_interface_base::{memtrace, microprofile, paths};

#[cfg(test)]
use r_interface_base::test_gpu;

pub mod render {
    pub use r_interface_base::render::{geometry, packet};
    #[cfg(feature = "native")]
    pub mod cpu;
    pub mod gpu;
    #[cfg(all(test, feature = "native"))]
    mod cpu_shader_parity;
    #[cfg(any(test, feature = "test-support"))]
    pub mod shader_eval;
}
