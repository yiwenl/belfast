use belfast::{
    Buffer, BufferUsage, Device, OrbitalControl, OrbitalControlOptions, OrthographicCamera,
    PerspectiveCamera,
};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

use crate::{
    input::SkeletonInput,
    materials::{pattern_phase, validate_atlas, validate_materials, ATLAS_SIZE},
    mouse::MouseFlow,
    post::{PostProcess, PostSettings, COLOR_FORMAT},
    simulation::{Simulation, HISTORY_LENGTH},
    vortex_debug::VortexDebug,
    voxel_debug::VoxelDebug,
    voxel_occlusion::VoxelOcclusion,
};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SceneUniform {
    view_projection: [f32; 16],
    light_projection: [f32; 16],
    counts: [u32; 4],
    light: [f32; 4],
    trail: [f32; 4],
    palette: [[f32; 4]; 4],
    color_cdf: [f32; 4],
    camera_right: [f32; 4],
    camera_up: [f32; 4],
    billboard: [f32; 4],
    materials: [f32; 4],
}

pub struct BillboardSettings {
    pub count: u32,
    pub enabled: bool,
    pub size: f32,
    pub speed: f32,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
}

pub struct Scene {
    pub camera: PerspectiveCamera,
    pub control: OrbitalControl,
    mouse: MouseFlow,
    pub skeleton: SkeletonInput,
    simulation: Simulation,
    post: PostProcess,
    vortex_debug: VortexDebug,
    voxel_occlusion: VoxelOcclusion,
    voxel_debug: VoxelDebug,
    occlusion_debug: wgpu::RenderPipeline,
    pub show_vortex: bool,
    uniform: Buffer,
    trail_indices: Buffer,
    camera_group: wgpu::BindGroup,
    history_group: wgpu::BindGroup,
    billboard_group: wgpu::BindGroup,
    shadow_group: wgpu::BindGroup,
    shadow_view: wgpu::TextureView,
    pattern_texture: wgpu::Texture,
    trails: wgpu::RenderPipeline,
    shadow: wgpu::RenderPipeline,
    billboards: wgpu::RenderPipeline,
    billboard_shadow: wgpu::RenderPipeline,
    floor: wgpu::RenderPipeline,
    light: OrthographicCamera,
    dt: f32,
    time: f32,
    trail_length: u32,
    trail_thickness: f32,
    shadow_strength: f32,
    palette: [[f32; 4]; 4],
    background_index: u32,
    color_offset: f32,
    color_cdf: [f32; 4],
    materials: [f32; 4],
    billboard_enabled: bool,
    billboard_size: f32,
    billboard_cast_shadow: bool,
    billboard_receive_shadow: bool,
}

fn buffer_entry(
    binding: u32,
    ty: wgpu::BufferBindingType,
    visibility: wgpu::ShaderStages,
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

fn particle_binding(
    device: &Device,
    layout: &wgpu::BindGroupLayout,
    history: &Buffer,
    particles: &Buffer,
) -> wgpu::BindGroup {
    device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("RibbonHistory"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: history.gpu().as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: particles.gpu().as_entire_binding(),
            },
        ],
    })
}

fn pipeline(
    device: &Device,
    shader: &wgpu::ShaderModule,
    layout: &wgpu::PipelineLayout,
    vertex: &str,
    fragment: &str,
    shadow: bool,
    color_format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let targets = [Some(wgpu::ColorTargetState {
        format: color_format,
        blend: None,
        write_mask: wgpu::ColorWrites::ALL,
    })];
    device
        .gpu()
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(vertex),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(vertex),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some(fragment),
                compilation_options: Default::default(),
                targets: if shadow { &[] } else { &targets },
            }),
            primitive: wgpu::PrimitiveState {
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: if shadow {
                    wgpu::DepthBiasState {
                        constant: 2,
                        slope_scale: 1.5,
                        clamp: 0.0,
                    }
                } else {
                    Default::default()
                },
            }),
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
}

impl Scene {
    pub fn new(device: &Device) -> Result<Self, String> {
        let simulation = Simulation::new(device)?;
        let voxel_occlusion = VoxelOcclusion::new(device, &simulation);
        let post = PostProcess::new(device, 1, 1);
        let mut indices = Vec::with_capacity(((HISTORY_LENGTH - 2) * 18) as usize);
        for segment in 0..HISTORY_LENGTH - 2 {
            let base = (segment * 8) as u16;
            for side in 0..3u16 {
                indices.extend_from_slice(&[
                    base + side,
                    base + 4 + side,
                    base + 5 + side,
                    base + side,
                    base + 5 + side,
                    base + 1 + side,
                ]);
            }
        }
        let trail_indices =
            Buffer::from_data(device, &indices, BufferUsage::index(), "RibbonTrailIndices");
        let uniform = Buffer::create(
            device,
            std::mem::size_of::<SceneUniform>() as u64,
            BufferUsage::uniform(),
            "RibbonScene",
        );
        let vortex_debug = VortexDebug::new(device, &uniform, simulation.filaments())?;
        let voxel_debug = VoxelDebug::new(device, &uniform, &voxel_occlusion)?;
        let camera_layout =
            device
                .gpu()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("RibbonCameraLayout"),
                    entries: &[buffer_entry(
                        0,
                        wgpu::BufferBindingType::Uniform,
                        wgpu::ShaderStages::VERTEX_FRAGMENT,
                    )],
                });
        let history_layout =
            device
                .gpu()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("RibbonHistoryLayout"),
                    entries: &[
                        buffer_entry(
                            0,
                            wgpu::BufferBindingType::Storage { read_only: true },
                            wgpu::ShaderStages::VERTEX,
                        ),
                        buffer_entry(
                            1,
                            wgpu::BufferBindingType::Storage { read_only: true },
                            wgpu::ShaderStages::VERTEX,
                        ),
                    ],
                });
        let shadow_layout =
            device
                .gpu()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("RibbonShadowLayout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Depth,
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison),
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 3,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                            count: None,
                        },
                    ],
                });
        let camera_group = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("RibbonCamera"),
            layout: &camera_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform.gpu().as_entire_binding(),
            }],
        });
        // Trail rendering reads only the constant seed radius/color from the particle buffer.
        let history_group = particle_binding(
            device,
            &history_layout,
            simulation.history(),
            simulation.particles(),
        );
        let billboard_group = particle_binding(
            device,
            &history_layout,
            simulation.history(),
            simulation.billboard_particles(),
        );
        let shadow_view = device
            .gpu()
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("RibbonShadowMap"),
                size: wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("RibbonShadowSampler"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let pattern_texture = device.gpu().create_texture(&wgpu::TextureDescriptor {
            label: Some("RibbonPatternAtlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let pattern_view = pattern_texture.create_view(&Default::default());
        let pattern_sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("RibbonPatternSampler"),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let shadow_group = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("RibbonShadows"),
            layout: &shadow_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&shadow_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&pattern_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&pattern_sampler),
                },
            ],
        });
        let render_layout = device
            .gpu()
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("RibbonRenderLayout"),
                bind_group_layouts: &[
                    Some(&camera_layout),
                    Some(&history_layout),
                    Some(&shadow_layout),
                    Some(voxel_occlusion.layout()),
                ],
                immediate_size: 0,
            });
        let depth_layout = device
            .gpu()
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("RibbonDepthLayout"),
                bind_group_layouts: &[Some(&camera_layout), Some(&history_layout)],
                immediate_size: 0,
            });
        let source = format!(
            "{}\n{}",
            belfast::WGSL_SHADOW_PCF_3X3,
            include_str!("trails.wgsl")
        );
        let shader = device
            .gpu()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("RibbonTrails"),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        let trails = pipeline(
            device,
            &shader,
            &render_layout,
            "vs_main",
            "fs_main",
            false,
            COLOR_FORMAT,
        );
        let occlusion_debug = pipeline(
            device,
            &shader,
            &render_layout,
            "vs_main",
            "fs_voxel_debug",
            false,
            device.format(),
        );
        let floor = pipeline(
            device,
            &shader,
            &render_layout,
            "vs_floor",
            "fs_floor",
            false,
            COLOR_FORMAT,
        );
        let shadow = pipeline(
            device,
            &shader,
            &depth_layout,
            "vs_shadow",
            "fs_shadow",
            true,
            COLOR_FORMAT,
        );
        let billboards = pipeline(
            device,
            &shader,
            &render_layout,
            "vs_billboard",
            "fs_billboard",
            false,
            COLOR_FORMAT,
        );
        let billboard_shadow = pipeline(
            device,
            &shader,
            &depth_layout,
            "vs_billboard_shadow",
            "fs_billboard_shadow",
            true,
            COLOR_FORMAT,
        );
        let mut light = OrthographicCamera::new(-16.0, 16.0, -16.0, 16.0, 0.1, 60.0);
        light.look_at([8.0, 28.0, 12.0], [0.0, 8.0, 0.0]);
        let mut camera = PerspectiveCamera::new(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 120.0);
        let mut control = OrbitalControl::new(OrbitalControlOptions {
            center: [0.0, 8.0, 0.0],
            radius: 28.0,
            min_radius: 3.0,
            max_radius: 60.0,
            ..Default::default()
        })
        .map_err(|e| e.to_string())?;
        control.snap_yaw(0.35);
        control.snap_pitch(0.2);
        control.set_min_eye_y(0.0);
        control.update(0.0, &mut camera);
        Ok(Self {
            camera,
            control,
            mouse: MouseFlow::default(),
            skeleton: SkeletonInput::default(),
            simulation,
            post,
            vortex_debug,
            voxel_occlusion,
            voxel_debug,
            occlusion_debug,
            show_vortex: false,
            uniform,
            trail_indices,
            camera_group,
            history_group,
            billboard_group,
            shadow_group,
            shadow_view,
            pattern_texture,
            trails,
            shadow,
            billboards,
            billboard_shadow,
            floor,
            light,
            dt: 0.0,
            time: 0.0,
            trail_length: 410,
            trail_thickness: 1.0,
            shadow_strength: 1.0,
            palette: [
                [0.72, 0.664, 0.616, 1.0],
                [0.84, 0.78, 0.67, 1.0],
                [0.2, 0.45, 0.5, 1.0],
                [0.75, 0.28, 0.12, 1.0],
            ],
            background_index: 0,
            color_offset: 0.0,
            color_cdf: [0.1, 0.7, 0.9, 1.0],
            // Enable patterns after the browser supplies the generated atlas.
            materials: [0.0, 1.0, 0.0, 0.0],
            billboard_enabled: false,
            billboard_size: 0.035,
            billboard_cast_shadow: true,
            billboard_receive_shadow: true,
        })
    }

    pub fn set_filament(
        &mut self,
        settings: belfast::filament::FilamentSettings,
    ) -> Result<(), String> {
        self.simulation.set_filament_settings(settings)
    }

    pub fn set_particle_speed(&mut self, speed: f32) -> Result<(), String> {
        self.simulation.set_speed(speed)
    }

    pub fn set_particle_count(&mut self, device: &Device, count: u32) -> Result<(), String> {
        if count == self.simulation.particle_count() {
            return Ok(());
        }
        self.simulation.set_particle_count(device, count)?;
        self.mouse.clear();
        self.history_group = particle_binding(
            device,
            &self.trails.get_bind_group_layout(1),
            self.simulation.history(),
            self.simulation.particles(),
        );
        self.rebind_billboards(device);
        self.vortex_debug = VortexDebug::new(device, &self.uniform, self.simulation.filaments())?;
        self.voxel_occlusion.rebind(device, &self.simulation);
        Ok(())
    }

    fn rebind_billboards(&mut self, device: &Device) {
        self.billboard_group = particle_binding(
            device,
            &self.billboards.get_bind_group_layout(1),
            self.simulation.history(),
            self.simulation.billboard_particles(),
        );
    }

    pub fn set_billboards(
        &mut self,
        device: &Device,
        settings: BillboardSettings,
    ) -> Result<(), String> {
        let BillboardSettings {
            count,
            enabled,
            size,
            speed,
            cast_shadow,
            receive_shadow,
        } = settings;
        if !(0.005..=0.2).contains(&size) {
            return Err("Billboard size must be between 0.005 and 0.2 world units".into());
        }
        let count_changed = count != self.simulation.billboard_count();
        self.simulation
            .set_billboards(device, count, enabled, speed)?;
        if count_changed {
            self.rebind_billboards(device);
        }
        self.billboard_enabled = enabled;
        self.billboard_size = size;
        self.billboard_cast_shadow = cast_shadow;
        self.billboard_receive_shadow = receive_shadow;
        Ok(())
    }

    pub fn set_trail(&mut self, length: u32, thickness: f32) -> Result<(), String> {
        validate_trail(length, thickness)?;
        self.trail_length = length;
        self.trail_thickness = thickness;
        Ok(())
    }

    pub fn set_trail_materials(&mut self, amount: f32, scale: f32) -> Result<(), String> {
        validate_materials(amount, scale)?;
        self.materials[0] = amount;
        self.materials[1] = scale;
        Ok(())
    }

    pub fn set_pattern_atlas(&mut self, device: &Device, rgba: &[u8]) -> Result<(), String> {
        validate_atlas(rgba.len())?;
        device.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.pattern_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_SIZE * 4),
                rows_per_image: Some(ATLAS_SIZE),
            },
            self.pattern_texture.size(),
        );
        Ok(())
    }

    pub fn set_post_processing(&mut self, settings: PostSettings) -> Result<(), String> {
        self.post.set_settings(settings)
    }

    pub fn set_lighting(&mut self, brightness: f32, shadow_strength: f32) -> Result<(), String> {
        if !(0.0..=3.0).contains(&shadow_strength) {
            return Err("Shadow strength must be between 0 and 3".into());
        }
        self.post.set_brightness(brightness)?;
        self.shadow_strength = shadow_strength;
        Ok(())
    }

    pub fn set_voxel_occlusion(&mut self, enabled: bool, strength: f32) -> Result<(), String> {
        self.voxel_occlusion.set_settings(enabled, strength)
    }

    pub fn set_voxel_debug(&mut self, mode: u32) -> Result<(), String> {
        self.voxel_occlusion.set_debug(mode)
    }

    pub fn set_palette(
        &mut self,
        values: &[f32],
        background_index: u32,
        color_offset: f32,
    ) -> Result<(), String> {
        if values.len() != 12
            || values
                .iter()
                .any(|value| !value.is_finite() || !(0.0..=1.0).contains(value))
        {
            return Err("Expected twelve finite palette channels between 0 and 1".into());
        }
        if background_index >= 4 {
            return Err("Background color index must be between 0 and 3".into());
        }
        if !color_offset.is_finite() || !(0.0..=1.0).contains(&color_offset) {
            return Err("Color shuffle offset must be between 0 and 1".into());
        }
        self.palette = std::array::from_fn(|color| {
            [
                values[color * 3],
                values[color * 3 + 1],
                values[color * 3 + 2],
                1.0,
            ]
        });
        self.background_index = background_index;
        self.color_offset = color_offset;
        Ok(())
    }

    pub fn set_color_weights(&mut self, weights: &[f32]) -> Result<(), String> {
        if weights.len() != 4
            || weights
                .iter()
                .any(|weight| !weight.is_finite() || !(0.0..=100.0).contains(weight))
        {
            return Err("Expected four finite color weights between 0 and 100".into());
        }
        let total: f32 = weights.iter().sum();
        let mut cumulative = 0.0;
        self.color_cdf = std::array::from_fn(|index| {
            cumulative += if total > 0.0 {
                weights[index] / total
            } else {
                0.25
            };
            cumulative.min(1.0)
        });
        self.color_cdf[3] = 1.0;
        Ok(())
    }

    pub fn resize(&mut self, device: &Device, width: u32, height: u32) {
        self.post.resize(device, width.max(1), height.max(1));
        self.mouse.clear();
    }

    pub fn mouse_move(&mut self, x: f32, y: f32, width: f32, height: f32) {
        self.mouse.move_to(x, y, width, height);
    }

    pub fn clear_mouse(&mut self) {
        self.mouse.clear();
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn set_mouse_fluid(
        &mut self,
        settings: crate::mouse::MouseFluidSettings,
    ) -> Result<(), String> {
        self.simulation.set_mouse_fluid(settings)?;
        self.mouse.clear();
        Ok(())
    }

    pub fn clear_fluid(&mut self) {
        self.simulation.clear_fluid();
        self.mouse.clear();
    }

    pub fn update(&mut self, _device: &Device, delta_seconds: f32, _now_ms: f64) {
        self.dt = delta_seconds.clamp(0.0, 1.0 / 30.0);
        self.time += self.dt;
        self.control.update(self.dt, &mut self.camera);
    }

    pub fn render(&mut self, device: &Device, view: &wgpu::TextureView) -> Result<(), String> {
        let mut encoder = device
            .gpu()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("RibbonFrame"),
            });
        self.simulation
            .prepare_mouse_input(&self.camera, &mut self.mouse);
        self.simulation.step(device, &mut encoder, self.dt)?;
        self.materials[2] = pattern_phase(self.simulation.samples_written(), self.materials[1]);
        self.voxel_occlusion.encode(
            device,
            &mut encoder,
            &self.simulation,
            self.trail_length,
            self.trail_thickness,
        );
        let camera_world = Mat4::from_cols_array(&self.camera.view_matrix()).inverse();
        self.uniform.write(
            device,
            &[SceneUniform {
                view_projection: self.camera.view_projection_matrix(),
                light_projection: self.light.view_projection_matrix(),
                counts: [
                    self.simulation.particle_count(),
                    HISTORY_LENGTH,
                    self.simulation.write_slot(),
                    self.trail_length,
                ],
                light: [8.0, 28.0, 12.0, 1.0],
                trail: [
                    self.trail_thickness,
                    self.shadow_strength,
                    self.background_index as f32,
                    self.color_offset,
                ],
                palette: self.palette,
                color_cdf: self.color_cdf,
                materials: self.materials,
                camera_right: camera_world.x_axis.to_array(),
                camera_up: camera_world.y_axis.to_array(),
                billboard: [
                    self.billboard_size,
                    f32::from(self.billboard_receive_shadow),
                    0.0,
                    0.0,
                ],
            }],
            0,
        );
        if self.voxel_occlusion.debug_mode() != 0 {
            // Draw diagnostics directly so lighting, SSAO, DOF and grading cannot alter the data.
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("RibbonVoxelDebugPass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: self.post.depth_view(),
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
                if self.voxel_occlusion.debug_mode() == 1 {
                    self.voxel_debug.draw(&mut pass);
                } else {
                    pass.set_pipeline(&self.occlusion_debug);
                    pass.set_bind_group(0, &self.camera_group, &[]);
                    pass.set_bind_group(1, &self.history_group, &[]);
                    pass.set_bind_group(2, &self.shadow_group, &[]);
                    pass.set_bind_group(3, self.voxel_occlusion.bind_group(), &[]);
                    pass.set_index_buffer(
                        self.trail_indices.gpu().slice(..),
                        wgpu::IndexFormat::Uint16,
                    );
                    pass.draw_indexed(
                        0..(self.trail_length - 2) * 18,
                        0,
                        0..self.simulation.particle_count(),
                    );
                }
            }
            device.queue().submit([encoder.finish()]);
            return Ok(());
        }
        let view_matrix = Mat4::from_cols_array(&self.camera.view_matrix());
        let focus_target = self
            .simulation
            .center_hit(&self.camera)
            .unwrap_or_else(|| Vec3::from_array(self.camera.look_at_target()));
        let focus = -view_matrix.transform_point3(focus_target).z;
        self.post
            .update(device, self.camera.projection_matrix(), focus, self.time);
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("RibbonShadowPass"),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_view,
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
            pass.set_pipeline(&self.shadow);
            pass.set_bind_group(0, &self.camera_group, &[]);
            pass.set_bind_group(1, &self.history_group, &[]);
            pass.set_index_buffer(
                self.trail_indices.gpu().slice(..),
                wgpu::IndexFormat::Uint16,
            );
            pass.draw_indexed(
                0..(self.trail_length - 2) * 18,
                0,
                0..self.simulation.particle_count(),
            );
            if self.billboard_enabled && self.billboard_cast_shadow {
                pass.set_pipeline(&self.billboard_shadow);
                pass.set_bind_group(1, &self.billboard_group, &[]);
                pass.draw(0..6, 0..self.simulation.billboard_count());
            }
        }
        {
            let background = self.palette[self.background_index as usize];
            let colors = [Some(wgpu::RenderPassColorAttachment {
                view: self.post.color_view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: f64::from(background[0]),
                        g: f64::from(background[1]),
                        b: f64::from(background[2]),
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("RibbonColorPass"),
                color_attachments: &colors,
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: self.post.depth_view(),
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
            pass.set_bind_group(0, &self.camera_group, &[]);
            pass.set_bind_group(1, &self.history_group, &[]);
            pass.set_bind_group(2, &self.shadow_group, &[]);
            pass.set_bind_group(3, self.voxel_occlusion.bind_group(), &[]);
            pass.set_pipeline(&self.floor);
            pass.draw(0..6, 0..1);
            pass.set_pipeline(&self.trails);
            pass.set_index_buffer(
                self.trail_indices.gpu().slice(..),
                wgpu::IndexFormat::Uint16,
            );
            pass.draw_indexed(
                0..(self.trail_length - 2) * 18,
                0,
                0..self.simulation.particle_count(),
            );
            if self.billboard_enabled {
                pass.set_pipeline(&self.billboards);
                pass.set_bind_group(1, &self.billboard_group, &[]);
                pass.draw(0..6, 0..self.simulation.billboard_count());
            }
        }
        self.post.render(device, &mut encoder, view);
        if self.show_vortex {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("RibbonVortexOverlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.vortex_debug
                .draw(&mut pass, self.simulation.filaments().rings());
        }
        device.queue().submit([encoder.finish()]);
        Ok(())
    }
}

fn validate_trail(length: u32, thickness: f32) -> Result<(), String> {
    if !(3..=HISTORY_LENGTH).contains(&length) || !(0.1..=5.0).contains(&thickness) {
        return Err(format!(
            "Trail length must be 3–{HISTORY_LENGTH} samples and thickness 0.1–5"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "surface_uv_tests.rs"]
mod surface_uv_tests;

#[cfg(test)]
mod tests {
    #[test]
    fn trail_controls_reject_invalid_geometry() {
        for length in [0, 2, super::HISTORY_LENGTH + 1, u32::MAX] {
            assert!(super::validate_trail(length, 1.0).is_err());
        }
        for thickness in [0.0, 5.1, f32::NAN, f32::INFINITY] {
            assert!(super::validate_trail(100, thickness).is_err());
        }
        assert!(super::validate_trail(3, 0.1).is_ok());
        assert!(super::validate_trail(100, 5.0).is_ok());
    }

    #[test]
    fn trail_and_shadow_shader_validate() {
        let source = format!(
            "{}\n{}",
            belfast::WGSL_SHADOW_PCF_3X3,
            include_str!("trails.wgsl")
        );
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap();
    }
}
