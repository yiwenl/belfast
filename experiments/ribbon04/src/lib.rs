pub mod input;
mod materials;
mod mouse;
pub mod scene;

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::ExperimentApp;
pub mod post;
pub mod simulation;

mod vortex_debug;
mod voxel_debug;
mod voxel_occlusion;
