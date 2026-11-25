mod fog;
pub mod input;
mod post;
pub mod scene;
mod window;

const VIEW_SHADER: &str = concat!(
    include_str!("aperture.wgsl"),
    "\n",
    include_str!("common.wgsl")
);

#[cfg(target_arch = "wasm32")]
mod browser;
#[cfg(target_arch = "wasm32")]
pub use browser::ExperimentApp;
