pub mod api;
pub mod bench;
pub mod fem;
pub mod geometry;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod mesh;
pub mod par;
mod simd;
pub mod solver;
pub mod stl;
