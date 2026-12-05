//! Rust implementation of the Belfast WebGPU rendering API.

mod bind_group;
mod buffer;
mod camera;
mod compute;
mod controls;
mod device;
mod draw;
mod environment;
mod error;
pub mod filament;
pub mod fluid;
#[allow(non_snake_case)]
#[path = "fluid3d/mod.rs"]
pub mod fluid3D;
mod geom;
mod helpers;
mod mesh;
mod render_target;
mod surface;
mod texture;
mod uniform_block;

pub use bind_group::BindGroup;
pub use buffer::{Buffer, BufferUsage};
pub use camera::{OrthographicCamera, PerspectiveCamera};
pub use compute::{Compute, ComputeOptions};
pub use controls::{OrbitalControl, OrbitalControlOptions, OrbitalPointerButton};
pub use device::{Device, DeviceOptions};
pub use draw::{Draw, DrawOptions};
pub use environment::{rotation_from_to, EnvironmentImage, EnvironmentMap};
pub use error::{BelfastError, BelfastResult};
pub use geom::{Geom, GeometryData};
pub use helpers::{
    AxisHelper, AxisHelperOptions, BallHelper, BallHelperOptions, CameraHelper, CameraHelperOptions,
};
pub use mesh::{
    Mesh, MeshIndexFormat, MeshLayoutSignature, VertexAttributeDescriptor, VertexBufferBinding,
    VertexBufferLayoutDescriptor,
};
pub use render_target::{RenderPassOptions, RenderPassTarget, RenderTarget, RenderTargetOptions};
pub use surface::{pick_surface_color, SurfaceColorChoice};
pub use texture::{Texture, TextureOptions};
pub use uniform_block::{UniformBlock, UniformFieldType};

pub const WGSL_SHADOW_PCF_3X3: &str = include_str!("shaders/shadow_pcf_3x3.wgsl");
