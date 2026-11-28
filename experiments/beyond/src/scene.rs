use crate::{
    fog::Fog,
    input::SkeletonInput,
    post::{PostProcess, COLOR_FORMAT},
    window::Window,
};
use belfast::{
    rotation_from_to, BelfastResult, BindGroup, Buffer, BufferUsage, Compute, ComputeOptions,
    Device, EnvironmentMap, OrbitalControl, OrbitalControlOptions, OrthographicCamera,
    PerspectiveCamera,
};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

pub const GRID: u32 = 512;
pub const DROPLETS: u32 = 1024;
const WORLD: f32 = 12.0;
const MSAA_SAMPLES: u32 = 4;
const SURFACE_VERTICES: u32 = (GRID - 1) * (GRID - 1) * 6;
const BASE_VERTICES: u32 = (GRID - 1) * 4 * 6 + 6;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct ViewUniform {
    matrix: [f32; 16],
    eye: [f32; 4],
    light: [f32; 4],
    grid: [f32; 4],
    screen: [f32; 4],
    mesh_color: [f32; 4],
    env_x: [f32; 4],
    env_y: [f32; 4],
    env_z: [f32; 4],
    sun_color: [f32; 4],
    surface: [f32; 4],
    window: Window,
    area_light: [f32; 4],
    height_detail: [f32; 4],
    base: [f32; 4],
    inverse_matrix: [f32; 16],
    fog: [f32; 4],
    dust: [f32; 4],
    lens: [f32; 4],
    camera_depth: [f32; 4],
}

pub struct Scene {
    pub camera: PerspectiveCamera,
    pub control: OrbitalControl,
    pub orthographic: bool,
    pub ortho_bound: f32,
    pub skeleton: SkeletonInput,
    pub terrain: Buffer,
    pub display_terrain: Buffer,
    height_compute: Compute,
    height_group: BindGroup,
    last_height_detail: Option<[f32; 2]>,
    droplets: Buffer,
    sim_uniform: Buffer,
    view_uniform: Buffer,
    view_layout: wgpu::BindGroupLayout,
    env_irradiance: wgpu::Texture,
    env_specular: wgpu::Texture,
    env_sampler: wgpu::Sampler,
    detail_map: wgpu::Texture,
    detail_sampler: wgpu::Sampler,
    sun_direction: [f32; 3],
    sun_color: [f32; 4],
    sim_group: BindGroup,
    simulation: Vec<Compute>,
    view_group: wgpu::BindGroup,
    mesh_pipeline: wgpu::RenderPipeline,
    window_pipeline: wgpu::RenderPipeline,
    debug_pipeline: wgpu::RenderPipeline,
    area_depth_pipeline: wgpu::RenderPipeline,
    terrain_depth_pipeline: wgpu::RenderPipeline,
    area_shadow_pipeline: wgpu::RenderPipeline,
    area_shadow_layout: wgpu::BindGroupLayout,
    area_shadow_group: wgpu::BindGroup,
    area_shadow_color: wgpu::TextureView,
    area_shadow_depth: wgpu::TextureView,
    msaa_color: wgpu::TextureView,
    msaa_depth: wgpu::TextureView,
    fog: Fog,
    pub post: PostProcess,
    fog_phase: f32,
    dust_phase: f32,
    grain_time: f32,
    last_peak_initial: Option<bool>,
    width: u32,
    height: u32,
    pub steps: u32,
    pub paused: bool,
    pub step_limit: u32,
    pub steps_per_frame: u32,
    single_steps: u32,
    pub show_heightmap: bool,
    pub show_initial: bool,
    pub debug_mode: f32,
    pub debug_gain: f32,
    pub terrain_height: f32,
    pub light_yaw: f32,
    pub light_pitch: f32,
    pub roughness: f32,
    pub env_gain: f32,
    pub metallic: f32,
    pub mesh_color: [f32; 4],
    pub shadows: bool,
    pub(crate) window: Window,
    pub area_intensity: f32,
    pub area_shadows: bool,
    pub fast_area_shadows: bool,
    pub height_detail: [f32; 4],
    pub fog_enabled: bool,
    pub fog_half_resolution: bool,
    pub fog_intensity: f32,
    pub fog_speed: f32,
    pub fog_frequency: f32,
    pub fog_spread_degrees: f32,
    pub dust_count: u32,
    pub dust_intensity: f32,
    pub dust_radius: f32,
    pub dust_speed: f32,
    pub dust_spread: f32,
}

fn buffer_entry(
    binding: u32,
    visibility: wgpu::ShaderStages,
    ty: wgpu::BufferBindingType,
) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
fn resource(binding: u32, buffer: &Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.gpu().as_entire_binding(),
    }
}
fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}
fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}
fn half_bits(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 127 + 15;
    let mantissa = bits & 0x7fffff;
    if exponent <= 0 {
        if exponent < -10 {
            return sign;
        }
        return sign | (((mantissa | 0x800000) >> (1 - exponent)) >> 13) as u16;
    }
    if exponent >= 31 {
        return sign | 0x7bff;
    }
    sign | ((exponent as u16) << 10) | ((mantissa >> 13) as u16)
}
fn rgba16_texture(
    device: &Device,
    width: u32,
    height: u32,
    rgba: &[f32],
    label: &str,
) -> wgpu::Texture {
    let texture = device.gpu().create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba16Float,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let row_bytes = (width * 8).div_ceil(256) * 256;
    let mut packed = vec![0_u8; row_bytes as usize * height as usize];
    for y in 0..height as usize {
        for x in 0..width as usize {
            let source = (y * width as usize + x) * 4;
            let destination = y * row_bytes as usize + x * 8;
            for channel in 0..4 {
                let bits = half_bits(rgba[source + channel]);
                packed[destination + channel * 2] = bits as u8;
                packed[destination + channel * 2 + 1] = (bits >> 8) as u8;
            }
        }
    }
    device.queue().write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &packed,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(row_bytes),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    texture
}
fn rgba8_mip_texture(
    device: &Device,
    width: u32,
    height: u32,
    rgba: &[u8],
    label: &str,
) -> wgpu::Texture {
    let mip_level_count = width.max(height).ilog2() + 1;
    let texture = device.gpu().create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let mut w = width;
    let mut h = height;
    let mut current = rgba.to_vec();
    for level in 0..mip_level_count {
        let unpadded = (w * 4) as usize;
        let row_bytes = unpadded.div_ceil(256) * 256;
        let upload: std::borrow::Cow<'_, [u8]> = if row_bytes == unpadded {
            std::borrow::Cow::Borrowed(&current)
        } else {
            let mut padded = vec![0u8; row_bytes * h as usize];
            for y in 0..h as usize {
                padded[y * row_bytes..y * row_bytes + unpadded]
                    .copy_from_slice(&current[y * unpadded..(y + 1) * unpadded]);
            }
            std::borrow::Cow::Owned(padded)
        };
        device.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &upload,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row_bytes as u32),
                rows_per_image: Some(h),
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        if level + 1 == mip_level_count {
            break;
        }
        let nw = (w / 2).max(1);
        let nh = (h / 2).max(1);
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            let sy0 = (y * 2).min(h - 1);
            let sy1 = (sy0 + 1).min(h - 1);
            for x in 0..nw {
                let sx0 = (x * 2).min(w - 1);
                let sx1 = (sx0 + 1).min(w - 1);
                let i00 = ((sy0 * w + sx0) * 4) as usize;
                let i10 = ((sy0 * w + sx1) * 4) as usize;
                let i01 = ((sy1 * w + sx0) * 4) as usize;
                let i11 = ((sy1 * w + sx1) * 4) as usize;
                let dst = ((y * nw + x) * 4) as usize;
                for c in 0..4 {
                    let sum = u32::from(current[i00 + c])
                        + u32::from(current[i10 + c])
                        + u32::from(current[i01 + c])
                        + u32::from(current[i11 + c]);
                    next[dst + c] = ((sum + 2) >> 2) as u8;
                }
            }
        }
        current = next;
        w = nw;
        h = nh;
    }
    texture
}
fn height_bind_group(
    device: &Device,
    compute: &Compute,
    uniform: &Buffer,
    terrain: &Buffer,
    display_terrain: &Buffer,
    detail_map: &wgpu::Texture,
    detail_sampler: &wgpu::Sampler,
) -> BindGroup {
    let detail_view = detail_map.create_view(&wgpu::TextureViewDescriptor::default());
    BindGroup::create(
        device,
        &compute.get_bind_group_layout(0),
        &[
            resource(0, uniform),
            resource(1, terrain),
            resource(2, display_terrain),
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&detail_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(detail_sampler),
            },
        ],
        "MountainHeightDetailGroup",
    )
}
fn view_bind_group(
    device: &Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &Buffer,
    terrain: &Buffer,
    irradiance: &wgpu::Texture,
    specular: &wgpu::Texture,
    sampler: &wgpu::Sampler,
    detail_map: &wgpu::Texture,
    detail_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let irradiance_view = irradiance.create_view(&wgpu::TextureViewDescriptor::default());
    let specular_view = specular.create_view(&wgpu::TextureViewDescriptor::default());
    let detail_view = detail_map.create_view(&wgpu::TextureViewDescriptor::default());
    device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("MountainViewGroup"),
        layout,
        entries: &[
            resource(0, uniform),
            resource(1, terrain),
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::TextureView(&irradiance_view),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(&specular_view),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 5,
                resource: wgpu::BindingResource::TextureView(&detail_view),
            },
            wgpu::BindGroupEntry {
                binding: 6,
                resource: wgpu::BindingResource::Sampler(detail_sampler),
            },
        ],
    })
}
fn depth_view(device: &Device, width: u32, height: u32, samples: u32) -> wgpu::TextureView {
    device
        .gpu()
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("MountainCameraDepth"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: samples,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}
fn area_shadow_targets(
    device: &Device,
    width: u32,
    height: u32,
    layout: &wgpu::BindGroupLayout,
) -> (wgpu::TextureView, wgpu::TextureView, wgpu::BindGroup) {
    let make_view = |label, format| {
        device.gpu().create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: width.div_ceil(2).max(1),
                height: height.div_ceil(2).max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        }).create_view(&Default::default())
    };
    let color = make_view("BeyondAreaShadowData", wgpu::TextureFormat::Rgba16Float);
    let depth = make_view("BeyondAreaShadowDepth", wgpu::TextureFormat::Depth32Float);
    let group = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("BeyondAreaShadowGroup"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&color),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&depth),
            },
        ],
    });
    (color, depth, group)
}
fn msaa_color(device: &Device, width: u32, height: u32) -> wgpu::TextureView {
    device
        .gpu()
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("MountainMultisampleColor"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: MSAA_SAMPLES,
            dimension: wgpu::TextureDimension::D2,
            format: COLOR_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        })
        .create_view(&Default::default())
}
impl Scene {
    pub(crate) const DEFAULT_FOV_DEGREES: f32 = 42.0;
    pub(crate) const DEFAULT_ORTHO_BOUND: f32 = 5.906_666_8;

    pub(crate) fn default_orbit() -> BelfastResult<OrbitalControl> {
        let mut control = OrbitalControl::new(OrbitalControlOptions {
            center: [0.0, 1.0, 0.0],
            radius: 28.0,
            min_radius: 21.0,
            max_radius: 40.0,
            rotate_sensitivity: 0.006,
            ..Default::default()
        })?;
        control.set_min_pitch(0.0);
        control.set_yaw_limits(-75.0_f32.to_radians(), 75.0_f32.to_radians());
        control.snap_yaw((-24.475_147_f32).to_radians());
        control.snap_pitch(4.262_268_5_f32.to_radians());
        Ok(control)
    }

    pub(crate) fn set_ortho_bound(&mut self, bound: f32) {
        self.ortho_bound = bound.clamp(4.5, 30.0);
    }

    pub fn new(device: &Device) -> BelfastResult<Self> {
        let terrain = Buffer::create(
            device,
            u64::from(GRID * GRID) * 16,
            BufferUsage::storage() | wgpu::BufferUsages::COPY_SRC,
            "MountainHeightfield",
        );
        let display_terrain = Buffer::create(
            device,
            terrain.size(),
            BufferUsage::storage() | wgpu::BufferUsages::COPY_SRC,
            "MountainDisplayHeightfield",
        );
        let droplets = Buffer::create(
            device,
            u64::from(DROPLETS) * 64,
            BufferUsage::storage(),
            "MountainDroplets",
        );
        let exchanges = Buffer::create(
            device,
            u64::from(GRID * GRID) * 16,
            BufferUsage::storage(),
            "MountainExchanges",
        );
        let soil_flow = Buffer::create(
            device,
            u64::from(GRID * GRID) * 16,
            BufferUsage::storage(),
            "MountainSoilFlow",
        );
        let sim_uniform = Buffer::create(
            device,
            64,
            BufferUsage::uniform(),
            "MountainErosionSettings",
        );
        let view_uniform = Buffer::create(
            device,
            std::mem::size_of::<ViewUniform>() as u64,
            BufferUsage::uniform(),
            "MountainView",
        );
        let sim_layout = device
            .gpu()
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("MountainSimulationLayout"),
                entries: &[
                    buffer_entry(
                        0,
                        wgpu::ShaderStages::COMPUTE,
                        wgpu::BufferBindingType::Uniform,
                    ),
                    buffer_entry(
                        1,
                        wgpu::ShaderStages::COMPUTE,
                        wgpu::BufferBindingType::Storage { read_only: false },
                    ),
                    buffer_entry(
                        2,
                        wgpu::ShaderStages::COMPUTE,
                        wgpu::BufferBindingType::Storage { read_only: false },
                    ),
                    buffer_entry(
                        3,
                        wgpu::ShaderStages::COMPUTE,
                        wgpu::BufferBindingType::Storage { read_only: false },
                    ),
                    buffer_entry(
                        4,
                        wgpu::ShaderStages::COMPUTE,
                        wgpu::BufferBindingType::Storage { read_only: false },
                    ),
                ],
            });
        let sim_pipeline_layout =
            device
                .gpu()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("MountainSimulationPipelineLayout"),
                    bind_group_layouts: &[Some(&sim_layout)],
                    immediate_size: 0,
                });
        let sim_group = BindGroup::create(
            device,
            &sim_layout,
            &[
                resource(0, &sim_uniform),
                resource(1, &terrain),
                resource(2, &droplets),
                resource(3, &exchanges),
                resource(4, &soil_flow),
            ],
            "MountainSimulationGroup",
        );
        let simulation = [
            "clear",
            "request",
            "apply",
            "commit",
            "settle_flow",
            "settle_apply",
        ]
        .into_iter()
        .map(|entry| {
            Compute::new(
                device,
                include_str!("erosion.wgsl"),
                ComputeOptions {
                    label: entry,
                    layout: Some(&sim_pipeline_layout),
                    entry_point: entry,
                },
            )
        })
        .collect();
        let height_compute = Compute::new(
            device,
            &format!(
                "{}\n{}",
                crate::VIEW_SHADER,
                include_str!("height_detail.wgsl")
            ),
            ComputeOptions::new("MountainHeightDetail"),
        );
        let detail_sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("MountainDetailSampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        // Neutral placeholder until the 4K terrain detail map loads asynchronously.
        let detail_map = rgba8_mip_texture(device, 1, 1, &[128, 128, 128, 255], "MountainDetailMap");
        let height_group = height_bind_group(
            device,
            &height_compute,
            &view_uniform,
            &terrain,
            &display_terrain,
            &detail_map,
            &detail_sampler,
        );
        let view_layout = device
            .gpu()
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("MountainViewLayout"),
                entries: &[
                    buffer_entry(
                        0,
                        wgpu::ShaderStages::VERTEX_FRAGMENT,
                        wgpu::BufferBindingType::Uniform,
                    ),
                    buffer_entry(
                        1,
                        wgpu::ShaderStages::VERTEX_FRAGMENT,
                        wgpu::BufferBindingType::Storage { read_only: true },
                    ),
                    texture_entry(2),
                    texture_entry(3),
                    sampler_entry(4),
                    texture_entry(5),
                    sampler_entry(6),
                ],
            });
        let env_sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("MountainEnvironmentSampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let env_irradiance =
            rgba16_texture(device, 1, 1, &[0.0, 0.0, 0.0, 1.0], "MountainIrradiance");
        let env_specular = rgba16_texture(device, 1, 1, &[0.0, 0.0, 0.0, 1.0], "MountainSpecular");
        let view_group = view_bind_group(
            device,
            &view_layout,
            &view_uniform,
            &display_terrain,
            &env_irradiance,
            &env_specular,
            &env_sampler,
            &detail_map,
            &detail_sampler,
        );
        let msaa_depth = depth_view(device, 2, 1, MSAA_SAMPLES);
        let msaa_color = msaa_color(device, 2, 1);
        let post = PostProcess::new(device, &msaa_depth);
        let fog = Fog::new(
            device,
            &view_layout,
            &view_uniform,
            &display_terrain,
            &msaa_depth,
            &post.color_layout,
        );
        let area_shadow_layout = device.gpu().create_bind_group_layout(
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("BeyondAreaShadowLayout"),
                entries: &[
                    texture_entry(0),
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            },
        );
        let (area_shadow_color, area_shadow_depth, area_shadow_group) =
            area_shadow_targets(device, 2, 1, &area_shadow_layout);
        let render_layout = device
            .gpu()
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("MountainRenderLayout"),
                bind_group_layouts: &[Some(&view_layout), Some(&area_shadow_layout)],
                immediate_size: 0,
            });
        let module = device
            .gpu()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("MountainRenderShader"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "const OUTPUT_SRGB_ATTACHMENT: bool = {};\n{}\n{}\n{}\n{}",
                        device.format().is_srgb(),
                        crate::VIEW_SHADER,
                        include_str!("lighting.wgsl"),
                        include_str!("area_shadow.wgsl"),
                        include_str!("terrain.wgsl")
                    )
                    .into(),
                ),
            });
        let make_pipeline = |label: &'static str,
                             vertex: &'static str,
                             fragment: &'static str,
                             depth_write: Option<bool>,
                             samples: u32,
                             cull_mode,
                             format| {
            device
                .gpu()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&render_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some(vertex),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some(fragment),
                        targets: &[Some(wgpu::ColorTargetState {
                            format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                        compilation_options: Default::default(),
                    }),
                    primitive: wgpu::PrimitiveState {
                        cull_mode,
                        ..Default::default()
                    },
                    depth_stencil: depth_write.map(|write| wgpu::DepthStencilState {
                        format: wgpu::TextureFormat::Depth32Float,
                        depth_write_enabled: Some(write),
                        depth_compare: Some(if write {
                            wgpu::CompareFunction::LessEqual
                        } else {
                            wgpu::CompareFunction::Always
                        }),
                        stencil: Default::default(),
                        bias: Default::default(),
                    }),
                    multisample: wgpu::MultisampleState {
                        count: samples,
                        ..Default::default()
                    },
                    multiview_mask: None,
                    cache: None,
                })
        };
        let mesh_pipeline = make_pipeline(
            "BeyondTerrain", "mesh_vertex", "mesh_fragment", Some(true),
            MSAA_SAMPLES, Some(wgpu::Face::Back), COLOR_FORMAT,
        );
        let window_pipeline = make_pipeline(
            "BeyondWindow", "window_vertex", "window_fragment", Some(false), MSAA_SAMPLES, None, COLOR_FORMAT,
        );
        let debug_pipeline =
            make_pipeline("BeyondHeightmap", "debug_vertex", "debug_fragment", None, 1, None, device.format());
        let area_render_layout = device.gpu().create_pipeline_layout(
            &wgpu::PipelineLayoutDescriptor {
                label: Some("BeyondAreaShadowRenderLayout"),
                bind_group_layouts: &[Some(&view_layout)],
                immediate_size: 0,
            },
        );
        let area_targets = [Some(wgpu::ColorTargetState {
            format: wgpu::TextureFormat::Rgba16Float,
            blend: None,
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let make_area_pipeline = |depth_only, samples| {
            device.gpu().create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(if depth_only { "BeyondAreaDepth" } else { "BeyondAreaShadows" }),
                layout: Some(&area_render_layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some("mesh_vertex"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: if depth_only {
                    None
                } else {
                    Some(wgpu::FragmentState {
                        module: &module,
                        entry_point: Some("area_shadow_fragment"),
                        targets: &area_targets,
                        compilation_options: Default::default(),
                    })
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: Some(wgpu::Face::Back),
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(depth_only),
                    depth_compare: Some(if depth_only {
                        wgpu::CompareFunction::LessEqual
                    } else {
                        wgpu::CompareFunction::Equal
                    }),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let area_depth_pipeline = make_area_pipeline(true, 1);
        let terrain_depth_pipeline = make_area_pipeline(true, MSAA_SAMPLES);
        let area_shadow_pipeline = make_area_pipeline(false, 1);
        let mut camera =
            PerspectiveCamera::new(Self::DEFAULT_FOV_DEGREES.to_radians(), 1.0, 0.1, 100.0);
        let mut control = Self::default_orbit()?;
        control.update(0.0, &mut camera);
        let scene = Self {
            camera,
            control,
            orthographic: true,
            ortho_bound: Self::DEFAULT_ORTHO_BOUND,
            skeleton: SkeletonInput::default(),
            terrain,
            display_terrain,
            height_compute,
            height_group,
            last_height_detail: None,
            droplets,
            sim_uniform,
            view_uniform,
            view_layout,
            env_irradiance,
            env_specular,
            env_sampler,
            detail_map,
            detail_sampler,
            sun_direction: [0.0, 1.0, 0.0],
            sun_color: [1.0, 1.0, 1.0, 0.0],
            sim_group,
            simulation,
            view_group,
            mesh_pipeline,
            window_pipeline,
            debug_pipeline,
            area_depth_pipeline,
            terrain_depth_pipeline,
            area_shadow_pipeline,
            area_shadow_layout,
            area_shadow_group,
            area_shadow_color,
            area_shadow_depth,
            msaa_color,
            msaa_depth,
            fog,
            post,
            fog_phase: 0.0,
            dust_phase: 0.0,
            grain_time: 0.0,
            last_peak_initial: None,
            width: 2,
            height: 1,
            steps: 0,
            paused: false,
            step_limit: 2400,
            steps_per_frame: 6,
            single_steps: 0,
            show_heightmap: false,
            show_initial: false,
            debug_mode: 0.0,
            debug_gain: 1.6,
            terrain_height: 2.8,
            light_yaw: -74.0,
            light_pitch: 17.0,
            roughness: 1.0,
            env_gain: 1.3,
            metallic: 0.0,
            mesh_color: [0.6, 0.6, 0.6, 1.0],
            shadows: false,
            window: Window::rectangle(0.0, 1.5, 0.0, 5.5, 3.5),
            area_intensity: 8.3,
            area_shadows: true,
            fast_area_shadows: true,
            height_detail: [0.098, 0.85, 0.81, 0.0],
            fog_enabled: true,
            fog_half_resolution: true,
            fog_intensity: 0.066,
            fog_speed: 0.019,
            fog_frequency: 2.05,
            fog_spread_degrees: 15.0,
            dust_count: 0,
            dust_intensity: 0.28,
            dust_radius: 0.009,
            dust_speed: 0.03,
            dust_spread: 1.35,
        };
        scene.set_erosion(
            device,
            &[0.15, 5.0, 0.8, 0.22, 0.015, 4.0, 1.0, 200.0, 0.2, 0.18],
        );
        Ok(scene)
    }

    pub fn reset(&mut self, device: &Device, heights: &[f32], seeds: &[u32]) {
        let data: Vec<[f32; 4]> = heights.iter().map(|h| [*h, *h, 0.0, 0.0]).collect();
        self.terrain.write(device, &data, 0);
        self.last_height_detail = None;
        let mut state = vec![[0u32; 16]; DROPLETS as usize];
        for (d, seed) in state.iter_mut().zip(seeds) {
            d[12] = (*seed).max(1);
        }
        self.droplets.write(device, &state, 0);
        self.steps = 0;
        self.single_steps = 0;
    }
    pub fn set_erosion(&self, device: &Device, values: &[f32]) {
        let mut data = [0u32; 16];
        data[0] = GRID;
        data[1] = DROPLETS;
        for (destination, value) in data[4..].iter_mut().zip(values) {
            *destination = value.to_bits();
        }
        self.sim_uniform.write(device, &data, 0);
    }
    pub fn set_environment(&mut self, device: &Device, map: &EnvironmentMap) -> [f32; 2] {
        self.env_irradiance = rgba16_texture(
            device,
            map.irradiance.width,
            map.irradiance.height,
            &map.irradiance.rgba,
            "MountainIrradiance",
        );
        self.env_specular = rgba16_texture(
            device,
            map.specular.width,
            map.specular.height,
            &map.specular.rgba,
            "MountainSpecular",
        );
        self.view_group = view_bind_group(
            device,
            &self.view_layout,
            &self.view_uniform,
            &self.display_terrain,
            &self.env_irradiance,
            &self.env_specular,
            &self.env_sampler,
            &self.detail_map,
            &self.detail_sampler,
        );
        self.sun_direction = map.sun_direction;
        self.sun_color = [map.sun_color[0], map.sun_color[1], map.sun_color[2], 1.0];
        let [yaw, pitch] = map.sun_yaw_pitch_degrees();
        self.light_yaw = yaw;
        self.light_pitch = pitch.clamp(5.0, 85.0);
        [self.light_yaw, self.light_pitch]
    }
    pub fn set_detail_map(&mut self, device: &Device, width: u32, height: u32, rgba: &[u8]) {
        self.detail_map = rgba8_mip_texture(device, width, height, rgba, "MountainDetailMap");
        self.height_group = height_bind_group(
            device,
            &self.height_compute,
            &self.view_uniform,
            &self.terrain,
            &self.display_terrain,
            &self.detail_map,
            &self.detail_sampler,
        );
        self.view_group = view_bind_group(
            device,
            &self.view_layout,
            &self.view_uniform,
            &self.display_terrain,
            &self.env_irradiance,
            &self.env_specular,
            &self.env_sampler,
            &self.detail_map,
            &self.detail_sampler,
        );
        self.last_height_detail = None;
    }
    pub fn advance(&mut self, steps: u32) {
        self.single_steps = self.single_steps.saturating_add(steps.min(256));
    }
    pub fn resize(&mut self, device: &Device, width: u32, height: u32) -> BelfastResult<()> {
        self.width = width;
        self.height = height;
        self.camera.set_aspect(width as f32 / height as f32)?;
        self.msaa_color = msaa_color(device, width, height);
        self.msaa_depth = depth_view(device, width, height, MSAA_SAMPLES);
        self.fog.resize(device, &self.msaa_depth);
        self.post.resize(device, &self.msaa_depth, width, height);
        (self.area_shadow_color, self.area_shadow_depth, self.area_shadow_group) =
            area_shadow_targets(device, width, height, &self.area_shadow_layout);
        Ok(())
    }
    pub fn update(&mut self, device: &Device, delta_seconds: f32, _now_ms: f64) {
        self.control.update(delta_seconds, &mut self.camera);
        self.fog_phase += delta_seconds * self.fog_speed;
        self.dust_phase += delta_seconds * self.dust_speed;
        self.grain_time = (self.grain_time + delta_seconds * 24.0) % 4096.0;
        let yaw = self.light_yaw.to_radians();
        let pitch = self.light_pitch.to_radians();
        let light = [
            yaw.sin() * pitch.cos(),
            pitch.sin(),
            yaw.cos() * pitch.cos(),
            0.0,
        ];
        let columns = rotation_from_to(self.sun_direction, [light[0], light[1], light[2]]);
        let eye = self.camera.position();
        let (matrix, view_eye) = if self.orthographic {
            let bound = self.ortho_bound;
            let horizontal = bound * self.camera.aspect();
            let center = self.camera.look_at_target();
            let mut camera =
                OrthographicCamera::new(-horizontal, horizontal, -bound, bound, 0.1, 100.0);
            camera.look_at(eye, center);
            (
                camera.view_projection_matrix(),
                [
                    eye[0] - center[0],
                    eye[1] - center[1],
                    eye[2] - center[2],
                    0.0,
                ],
            )
        } else {
            (
                (Mat4::perspective_rh(
                    self.camera.fovy_radians(),
                    self.camera.aspect(),
                    0.1,
                    100.0,
                ) * Mat4::from_cols_array(&self.camera.view_matrix()))
                .to_cols_array(),
                [eye[0], eye[1], eye[2], 1.0],
            )
        };
        // Extend below the whole visible frustum so the base has no visible lower edge.
        let view_projection = Mat4::from_cols_array(&matrix);
        let inverse = view_projection.inverse();
        let camera_view = Mat4::from_cols_array(&self.camera.view_matrix());
        self.post.update(
            device,
            camera_view * inverse,
            camera_view,
            !self.orthographic,
            &self.window,
            self.grain_time.floor(),
        );
        let mut base_bottom = -0.6_f32;
        for z in [0.0, 1.0] {
            for y in [-1.0, 1.0] {
                for x in [-1.0, 1.0] {
                    let corner = inverse.project_point3(Vec3::new(x, y, z));
                    base_bottom = base_bottom.min(corner.y - 1.0);
                }
            }
        }
        let mut lens = self.post.settings.lens();
        lens[3] = view_projection.row(1).truncate().length() * self.height as f32 * 0.5;
        self.view_uniform.write(
            device,
            &[ViewUniform {
                matrix,
                eye: view_eye,
                light,
                grid: [
                    GRID as f32,
                    WORLD / (GRID - 1) as f32,
                    self.terrain_height * (GRID - 1) as f32 / WORLD,
                    self.debug_gain,
                ],
                screen: [
                    self.width as f32,
                    self.height as f32,
                    if self.show_initial { 1.0 } else { 0.0 },
                    self.debug_mode,
                ],
                mesh_color: self.mesh_color,
                env_x: [columns[0][0], columns[0][1], columns[0][2], 0.0],
                env_y: [columns[1][0], columns[1][1], columns[1][2], 0.0],
                env_z: [columns[2][0], columns[2][1], columns[2][2], 0.0],
                sun_color: self.sun_color,
                surface: [
                    self.roughness,
                    self.metallic,
                    self.env_gain,
                    if self.shadows { 1.0 } else { 0.0 },
                ],
                window: self.window,
                area_light: [
                    self.area_intensity,
                    if self.area_shadows { 1.0 } else { 0.0 },
                    if self.fast_area_shadows { 1.0 } else { 0.0 },
                    0.0,
                ],
                height_detail: self.height_detail,
                base: [base_bottom, 0.0, 0.0, 0.0],
                inverse_matrix: inverse.to_cols_array(),
                fog: [
                    self.fog_intensity, self.fog_frequency, self.fog_phase,
                    self.fog_spread_degrees.to_radians().tan(),
                ],
                dust: [
                    self.dust_intensity, self.dust_radius, self.dust_phase,
                    self.dust_spread,
                ],
                lens,
                camera_depth: (-camera_view.row(2)).to_array(),
            }],
            0,
        );
    }
    pub fn render(&mut self, device: &Device, target: &wgpu::TextureView) {
        let fog_active = self.fog_enabled && self.fog_intensity > 0.0 && self.area_intensity > 0.0;
        let dust_active = self.dust_count > 0 && self.dust_intensity > 0.0 && self.area_intensity > 0.0;
        let mut encoder = device
            .gpu()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("BeyondFrame"),
            });
        let count = if self.single_steps > 0 {
            let count = self.single_steps.min(16);
            self.single_steps -= count;
            count
        } else if !self.paused {
            self.steps_per_frame
                .min(self.step_limit.saturating_sub(self.steps))
        } else {
            0
        };
        for _ in 0..count {
            for (index, compute) in self.simulation.iter().enumerate() {
                let items = if index == 1 || index == 3 {
                    DROPLETS
                } else {
                    GRID * GRID
                };
                compute.run(
                    &mut encoder,
                    Some(&self.sim_group),
                    [items.div_ceil(64), 1, 1],
                    None,
                );
            }
        }
        self.steps += count;
        let height_params = [self.height_detail[0], self.height_detail[1]];
        if count > 0 || self.last_height_detail != Some(height_params) {
            self.height_compute.run(
                &mut encoder,
                Some(&self.height_group),
                [GRID.div_ceil(8), GRID.div_ceil(8), 1],
                None,
            );
            self.last_height_detail = Some(height_params);
            self.last_peak_initial = None;
        }
        if fog_active && self.last_peak_initial != Some(self.show_initial) {
            self.fog.update_peak(&mut encoder);
            self.last_peak_initial = Some(self.show_initial);
        }
        let fast_area_shadows = self.fast_area_shadows
            && self.area_shadows
            && self.area_intensity > 0.0;
        let mesh_vertices = SURFACE_VERTICES + BASE_VERTICES;
        if fast_area_shadows {
            {
                // Prevent hidden full-resolution surfaces from entering the upsampling fallback.
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("BeyondTerrainDepth"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.msaa_depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(1.0),
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &self.view_group, &[]);
                pass.set_pipeline(&self.terrain_depth_pipeline);
                pass.draw(0..mesh_vertices, 0..1);
            }
            // Resolve depth first so hidden layers do not each march eight shadow rays.
            for (pipeline, depth_only) in [
                (&self.area_depth_pipeline, true),
                (&self.area_shadow_pipeline, false),
            ] {
                let colors = [Some(wgpu::RenderPassColorAttachment {
                    view: &self.area_shadow_color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })];
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some(if depth_only { "BeyondAreaDepth" } else { "BeyondAreaShadows" }),
                    color_attachments: if depth_only { &[] } else { &colors },
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.area_shadow_depth,
                        depth_ops: Some(wgpu::Operations {
                            load: if depth_only {
                                wgpu::LoadOp::Clear(1.0)
                            } else {
                                wgpu::LoadOp::Load
                            },
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_bind_group(0, &self.view_group, &[]);
                pass.set_pipeline(pipeline);
                pass.draw(0..mesh_vertices, 0..1);
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("BeyondWindowScene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.msaa_color,
                    depth_slice: None,
                    resolve_target: Some(self.post.scene_target()),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.msaa_depth,
                    depth_ops: Some(wgpu::Operations {
                        load: if fast_area_shadows {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(1.0)
                        },
                        store: if fog_active || dust_active || self.post.needs_depth() {
                            wgpu::StoreOp::Store
                        } else {
                            wgpu::StoreOp::Discard
                        },
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.view_group, &[]);
            pass.set_bind_group(1, &self.area_shadow_group, &[]);
            // Draw the aperture first without depth writes so it cannot cover rear mountains.
            pass.set_pipeline(&self.window_pipeline);
            pass.draw(0..6, 0..1);
            pass.set_pipeline(&self.mesh_pipeline);
            pass.draw(0..mesh_vertices, 0..1);
        }
        let fog_target = self.post.before_fog(&mut encoder);
        if fog_active {
            let half_target = self.fog_half_resolution.then(|| self.post.half_fog_target());
            self.fog.render(&mut encoder, fog_target, &self.view_group, half_target);
        }
        self.post.finish(&mut encoder, target, |encoder, focused| {
            if dust_active {
                self.fog.render_dust(encoder, focused, &self.view_group, self.dust_count);
            }
        });
        if self.show_heightmap {
            // Keep the diagnostic overlay clear of fog and lens effects.
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("BeyondHeightmapOverlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.view_group, &[]);
            pass.set_bind_group(1, &self.area_shadow_group, &[]);
            let width = self.width as f32;
            let height = self.height as f32;
            let size = (height * 0.22)
                .min(width * 0.2)
                .min((height - 24.0).max(1.0))
                .max(1.0);
            let x = 12.0_f32.min((width - size).max(0.0));
            let y = (height - size - 12.0).max(0.0);
            pass.set_viewport(x, y, size, size, 0.0, 1.0);
            pass.set_pipeline(&self.debug_pipeline);
            pass.draw(0..3, 0..1);
        }
        device.queue().submit([encoder.finish()]);
    }
}
