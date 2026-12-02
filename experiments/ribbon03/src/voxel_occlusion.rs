use belfast::{BindGroup, Buffer, BufferUsage, Compute, ComputeOptions, Device};
use bytemuck::{Pod, Zeroable};

use crate::simulation::{Simulation, HISTORY_LENGTH};

const GRID_SIZE: [u32; 3] = [64, 96, 64];
const GRID_MIN: [f32; 3] = [-16.0, -4.0, -16.0];
const CELL_SIZE: f32 = 0.5;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    counts: [u32; 4],
    min_cell: [f32; 4],
    dimensions: [u32; 4],
    effect: [f32; 4],
}

pub struct VoxelOcclusion {
    enabled: bool,
    strength: f32,
    debug_mode: u32,
    params: Buffer,
    density: Buffer,
    splat: Compute,
    splat_binding: BindGroup,
    resolve: Compute,
    resolve_binding: BindGroup,
    layout: wgpu::BindGroupLayout,
    binding: wgpu::BindGroup,
}

fn buffer_entry(binding: u32, buffer: &Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.gpu().as_entire_binding(),
    }
}

fn splat_binding(
    device: &Device,
    pipeline: &Compute,
    params: &Buffer,
    density: &Buffer,
    simulation: &Simulation,
) -> BindGroup {
    BindGroup::create(
        device,
        &pipeline.get_bind_group_layout(0),
        &[
            buffer_entry(0, params),
            buffer_entry(1, simulation.history()),
            buffer_entry(2, simulation.particles()),
            buffer_entry(3, density),
        ],
        "RibbonVoxelSplatBinding",
    )
}

impl VoxelOcclusion {
    pub fn new(device: &Device, simulation: &Simulation) -> Self {
        let params = Buffer::create(
            device,
            std::mem::size_of::<Params>() as u64,
            BufferUsage::uniform(),
            "RibbonVoxelParams",
        );
        let density = Buffer::create(
            device,
            u64::from(GRID_SIZE.iter().product::<u32>()) * 4,
            BufferUsage::storage(),
            "RibbonVoxelDensity",
        );
        let visibility = device
            .gpu()
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("RibbonVoxelVisibility"),
                size: wgpu::Extent3d {
                    width: GRID_SIZE[0],
                    height: GRID_SIZE[1],
                    depth_or_array_layers: GRID_SIZE[2],
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::Rgba16Float,
                usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let source = include_str!("voxel-occlusion.wgsl");
        let splat = Compute::new(
            device,
            source,
            ComputeOptions {
                label: "RibbonVoxelSplat",
                layout: None,
                entry_point: "splat_trails",
            },
        );
        let resolve = Compute::new(
            device,
            source,
            ComputeOptions {
                label: "RibbonVoxelResolve",
                layout: None,
                entry_point: "resolve_occlusion",
            },
        );
        let splat_binding = splat_binding(device, &splat, &params, &density, simulation);
        let resolve_binding = BindGroup::create(
            device,
            &resolve.get_bind_group_layout(0),
            &[
                buffer_entry(0, &params),
                buffer_entry(3, &density),
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&visibility),
                },
            ],
            "RibbonVoxelResolveBinding",
        );
        let layout = device
            .gpu()
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("RibbonVoxelRenderLayout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
        let sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("RibbonVoxelSampler"),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let binding = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("RibbonVoxelRenderBinding"),
            layout: &layout,
            entries: &[
                buffer_entry(0, &params),
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&visibility),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        Self {
            enabled: true,
            strength: 1.5,
            debug_mode: 0,
            params,
            density,
            splat,
            splat_binding,
            resolve,
            resolve_binding,
            layout,
            binding,
        }
    }

    pub fn rebind(&mut self, device: &Device, simulation: &Simulation) {
        self.splat_binding =
            splat_binding(device, &self.splat, &self.params, &self.density, simulation);
    }

    pub fn set_settings(&mut self, enabled: bool, strength: f32) -> Result<(), String> {
        if !(0.0..=3.0).contains(&strength) {
            return Err("Voxel occlusion strength must be between 0 and 3".into());
        }
        self.enabled = enabled;
        self.strength = strength;
        Ok(())
    }

    pub fn set_debug(&mut self, mode: u32) -> Result<(), String> {
        if mode > 2 {
            return Err("Voxel debug mode must be 0 (normal), 1 (density) or 2 (occlusion)".into());
        }
        self.debug_mode = mode;
        Ok(())
    }

    pub fn debug_mode(&self) -> u32 {
        self.debug_mode
    }

    pub fn params(&self) -> &Buffer {
        &self.params
    }

    pub fn density(&self) -> &Buffer {
        &self.density
    }

    pub fn cell_count(&self) -> u32 {
        GRID_SIZE.iter().product()
    }

    pub fn encode(
        &self,
        device: &Device,
        encoder: &mut wgpu::CommandEncoder,
        simulation: &Simulation,
        visible_length: u32,
        thickness: f32,
    ) {
        let strength = if self.enabled { self.strength } else { 0.0 };
        self.params.write(
            device,
            &[Params {
                counts: [
                    simulation.particle_count(),
                    HISTORY_LENGTH,
                    simulation.write_slot(),
                    visible_length,
                ],
                min_cell: [GRID_MIN[0], GRID_MIN[1], GRID_MIN[2], CELL_SIZE],
                dimensions: [GRID_SIZE[0], GRID_SIZE[1], GRID_SIZE[2], 0],
                effect: [strength, thickness, 0.0, 0.0],
            }],
            0,
        );
        if strength == 0.0 && self.debug_mode == 0 {
            return;
        }
        encoder.clear_buffer(self.density.gpu(), 0, None);
        self.splat.run(
            encoder,
            Some(&self.splat_binding),
            [
                (simulation.particle_count() * (visible_length - 2).div_ceil(8)).div_ceil(64),
                1,
                1,
            ],
            Some("RibbonVoxelSplatPass"),
        );
        self.resolve.run(
            encoder,
            Some(&self.resolve_binding),
            GRID_SIZE.map(|size| size.div_ceil(4)),
            Some("RibbonVoxelResolvePass"),
        );
    }

    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.binding
    }
}
