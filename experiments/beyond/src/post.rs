use crate::window::Window;
use belfast::{Buffer, BufferUsage, Device};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

// Keep the scene's existing tone curve, with linear float intermediates for filtering.
pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

pub struct PostSettings {
    pub ao_enabled: bool,
    pub ao_intensity: f32,
    pub ao_radius: f32,
    pub ao_bias: f32,
    pub ao_power: f32,
    pub dof_enabled: bool,
    pub focus: f32,
    pub aperture: f32,
    pub max_blur: f32,
    pub bloom_enabled: bool,
    pub bloom_intensity: f32,
    pub bloom_radius: f32,
    pub bloom_threshold: f32,
    pub grain_enabled: bool,
    pub grain_intensity: f32,
    pub grain_size: f32,
}

impl Default for PostSettings {
    fn default() -> Self {
        Self {
            ao_enabled: false,
            ao_intensity: 0.6,
            ao_radius: 0.35,
            ao_bias: 0.015,
            ao_power: 1.5,
            dof_enabled: true,
            focus: 28.0,
            aperture: 0.025,
            max_blur: 12.0,
            bloom_enabled: false,
            bloom_intensity: 0.08,
            bloom_radius: 0.7,
            bloom_threshold: 0.65,
            grain_enabled: true,
            grain_intensity: 0.12,
            grain_size: 1.0,
        }
    }
}

impl PostSettings {
    pub fn lens(&self) -> [f32; 4] {
        [self.focus, if self.dof_enabled { self.aperture } else { 0.0 }, self.max_blur, 0.0]
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    inverse_projection: [f32; 16],
    ao: [f32; 4],
    dof: [f32; 4],
    bloom: [f32; 4],
    grain: [f32; 4],
    screen: [f32; 4],
    window_center: [f32; 4],
    window_normal: [f32; 4],
    window_right: [f32; 4],
    window_edges: [[f32; 4]; 4],
}

struct Surface {
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
}

impl Surface {
    fn new(
        device: &Device,
        layout: &wgpu::BindGroupLayout,
        width: u32,
        height: u32,
        label: &str,
    ) -> Self {
        let view = texture(device, width, height, COLOR_FORMAT, label);
        let group = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        Self { view, group }
    }
}

struct Targets {
    colors: [Surface; 2],
    ao: Surface,
    dof_half: Surface,
    dof_tiles: Surface,
    dof_reach: Surface,
    dof_blur: Surface,
    bloom: Vec<[Surface; 2]>,
    depth: wgpu::TextureView,
    depth_group: wgpu::BindGroup,
    common_group: wgpu::BindGroup,
}

pub struct PostProcess {
    pub settings: PostSettings,
    uniform: Buffer,
    sampler: wgpu::Sampler,
    common_layout: wgpu::BindGroupLayout,
    pub(crate) color_layout: wgpu::BindGroupLayout,
    resolve: wgpu::RenderPipeline,
    ao: wgpu::RenderPipeline,
    ao_composite: wgpu::RenderPipeline,
    dof_prefilter: wgpu::RenderPipeline,
    dof_tiles: wgpu::RenderPipeline,
    dof_dilate: wgpu::RenderPipeline,
    dof_gather: wgpu::RenderPipeline,
    dof_composite: wgpu::RenderPipeline,
    bloom_prefilter: wgpu::RenderPipeline,
    bloom_down: wgpu::RenderPipeline,
    bloom_up: wgpu::RenderPipeline,
    finish: wgpu::RenderPipeline,
    targets: Targets,
    size: [u32; 2],
}

fn texture(
    device: &Device,
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
    label: &str,
) -> wgpu::TextureView {
    device
        .gpu()
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

fn layout_entry(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    }
}

fn color_binding(filterable: bool) -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    }
}

fn pipeline(
    device: &Device,
    module: &wgpu::ShaderModule,
    layout: Option<&wgpu::PipelineLayout>,
    entry: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device
        .gpu()
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(entry),
            layout,
            vertex: wgpu::VertexState {
                module,
                entry_point: Some("post_vertex"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module,
                entry_point: Some(entry),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        })
}

impl Targets {
    fn new(
        device: &Device,
        common_layout: &wgpu::BindGroupLayout,
        color_layout: &wgpu::BindGroupLayout,
        resolve: &wgpu::RenderPipeline,
        uniform: &Buffer,
        sampler: &wgpu::Sampler,
        msaa_depth: &wgpu::TextureView,
        width: u32,
        height: u32,
    ) -> Self {
        let depth = texture(
            device,
            width,
            height,
            wgpu::TextureFormat::R32Float,
            "BeyondPostDepth",
        );
        let depth_group = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("BeyondPostResolveDepth"),
            layout: &resolve.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(msaa_depth),
            }],
        });
        let common_group = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("BeyondPostCommon"),
            layout: common_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.gpu().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&depth),
                },
            ],
        });
        let surface = |w, h, label| Surface::new(device, color_layout, w, h, label);
        let half = [width.div_ceil(2), height.div_ceil(2)];
        let tiles = [half[0].div_ceil(8), half[1].div_ceil(8)];
        let mut bloom = Vec::new();
        let mut level = half;
        for _ in 0..6 {
            bloom.push([
                surface(level[0], level[1], "BeyondBloomDown"),
                surface(level[0], level[1], "BeyondBloomUp"),
            ]);
            if level == [1, 1] {
                break;
            }
            level = [level[0].div_ceil(2), level[1].div_ceil(2)];
        }
        Self {
            colors: [
                surface(width, height, "BeyondSceneColor"),
                surface(width, height, "BeyondPostColor"),
            ],
            ao: surface(half[0], half[1], "BeyondAO"),
            dof_half: surface(half[0], half[1], "BeyondDofHalf"),
            dof_tiles: surface(tiles[0], tiles[1], "BeyondDofTiles"),
            dof_reach: surface(tiles[0], tiles[1], "BeyondDofReach"),
            dof_blur: surface(half[0], half[1], "BeyondDofBlur"),
            bloom,
            depth,
            depth_group,
            common_group,
        }
    }
}

impl PostProcess {
    pub fn new(device: &Device, depth: &wgpu::TextureView) -> Self {
        let uniform = Buffer::create(
            device,
            std::mem::size_of::<PostUniform>() as u64,
            BufferUsage::uniform(),
            "BeyondPostUniform",
        );
        let sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("BeyondPostSampler"),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let common_layout =
            device
                .gpu()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("BeyondPostCommonLayout"),
                    entries: &[
                        layout_entry(
                            0,
                            wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                        ),
                        layout_entry(
                            1,
                            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        ),
                        layout_entry(2, color_binding(false)),
                    ],
                });
        let color_layout =
            device
                .gpu()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("BeyondPostColorLayout"),
                    entries: &[layout_entry(0, color_binding(true))],
                });
        let layout = device
            .gpu()
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("BeyondPostLayout"),
                bind_group_layouts: &[
                    Some(&common_layout),
                    Some(&color_layout),
                    Some(&color_layout),
                ],
                immediate_size: 0,
            });
        let module = device
            .gpu()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("BeyondPostShader"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "const OUTPUT_SRGB_ATTACHMENT: bool = {};\n{}\n{}\n{}",
                        device.format().is_srgb(),
                        include_str!("aperture.wgsl"),
                        include_str!("lens.wgsl"),
                        include_str!("post.wgsl"),
                    )
                    .into(),
                ),
            });
        let depth_module = device
            .gpu()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("BeyondPostDepthShader"),
                source: wgpu::ShaderSource::Wgsl(include_str!("post_depth.wgsl").into()),
            });
        let resolve = pipeline(
            device,
            &depth_module,
            None,
            "resolve_depth",
            wgpu::TextureFormat::R32Float,
        );
        let make = |entry| pipeline(device, &module, Some(&layout), entry, COLOR_FORMAT);
        let targets = Targets::new(
            device,
            &common_layout,
            &color_layout,
            &resolve,
            &uniform,
            &sampler,
            depth,
            2,
            1,
        );
        Self {
            settings: PostSettings::default(),
            ao: make("ambient_occlusion"),
            ao_composite: make("ao_composite"),
            dof_prefilter: make("dof_prefilter"),
            dof_tiles: make("dof_tiles"),
            dof_dilate: make("dof_dilate"),
            dof_gather: make("dof_gather"),
            dof_composite: make("dof_composite"),
            bloom_prefilter: make("bloom_prefilter"),
            bloom_down: make("bloom_down"),
            bloom_up: make("bloom_up"),
            finish: pipeline(
                device,
                &module,
                Some(&layout),
                "post_finish",
                device.format(),
            ),
            uniform,
            sampler,
            common_layout,
            color_layout,
            resolve,
            targets,
            size: [2, 1],
        }
    }

    pub fn resize(&mut self, device: &Device, depth: &wgpu::TextureView, width: u32, height: u32) {
        self.targets = Targets::new(
            device,
            &self.common_layout,
            &self.color_layout,
            &self.resolve,
            &self.uniform,
            &self.sampler,
            depth,
            width,
            height,
        );
        self.size = [width, height];
    }

    pub(crate) fn update(
        &self,
        device: &Device,
        inverse_projection: Mat4,
        camera_view: Mat4,
        perspective: bool,
        window: &Window,
        grain_seed: f32,
    ) {
        let s = &self.settings;
        let center = camera_view.transform_point3(Vec3::from_slice(&window.center));
        self.uniform.write(
            device,
            &[PostUniform {
                inverse_projection: inverse_projection.to_cols_array(),
                ao: [s.ao_intensity, s.ao_radius, s.ao_bias, s.ao_power],
                dof: s.lens(),
                bloom: [
                    if self.bloom_active() {
                        s.bloom_intensity
                    } else {
                        0.0
                    },
                    s.bloom_radius,
                    s.bloom_threshold,
                    0.0,
                ],
                grain: [
                    if s.grain_enabled {
                        s.grain_intensity
                    } else {
                        0.0
                    },
                    s.grain_size,
                    grain_seed,
                    0.0,
                ],
                screen: [
                    self.size[0] as f32,
                    self.size[1] as f32,
                    inverse_projection.inverse().y_axis.y.abs() * self.size[1] as f32 * 0.5,
                    if perspective { 1.0 } else { 0.0 },
                ],
                window_center: center.extend(1.0).to_array(),
                window_normal: camera_view.z_axis.to_array(),
                window_right: camera_view.x_axis.to_array(),
                window_edges: window.edges,
            }],
            0,
        );
    }

    fn ao_active(&self) -> bool {
        self.settings.ao_enabled && self.settings.ao_intensity > 0.0
    }
    fn dof_active(&self) -> bool {
        self.settings.dof_enabled && self.settings.aperture > 0.0 && self.settings.max_blur > 0.0
    }
    fn bloom_active(&self) -> bool {
        self.settings.bloom_enabled && self.settings.bloom_intensity > 0.0
    }
    pub fn needs_depth(&self) -> bool {
        self.ao_active() || self.dof_active()
    }
    pub fn scene_target(&self) -> &wgpu::TextureView {
        &self.targets.colors[0].view
    }

    pub(crate) fn half_fog_target(&self) -> (&wgpu::TextureView, &wgpu::BindGroup) {
        // AO has already been composited by before_fog, so its half-size surface is free.
        (&self.targets.ao.view, &self.targets.ao.group)
    }

    fn draw(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        pipeline: &wgpu::RenderPipeline,
        target: &wgpu::TextureView,
        source: &Surface,
        secondary: &Surface,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("BeyondPostPass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.targets.common_group, &[]);
        pass.set_bind_group(1, &source.group, &[]);
        pass.set_bind_group(2, &secondary.group, &[]);
        pass.draw(0..3, 0..1);
    }

    // AO is composed before fog, so it cannot darken the scattering in front of terrain.
    pub fn before_fog(&self, encoder: &mut wgpu::CommandEncoder) -> &wgpu::TextureView {
        let t = &self.targets;
        if self.needs_depth() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("BeyondResolvePostDepth"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &t.depth,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.resolve);
            pass.set_bind_group(0, &t.depth_group, &[]);
            pass.draw(0..3, 0..1);
        }
        if self.ao_active() {
            self.draw(encoder, &self.ao, &t.ao.view, &t.colors[0], &t.colors[0]);
            self.draw(
                encoder,
                &self.ao_composite,
                &t.colors[1].view,
                &t.colors[0],
                &t.ao,
            );
        }
        &t.colors[usize::from(self.ao_active())].view
    }

    pub fn finish(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        after_focus: impl FnOnce(&mut wgpu::CommandEncoder, &wgpu::TextureView),
    ) {
        let t = &self.targets;
        let mut color = usize::from(self.ao_active());
        if self.dof_active() {
            let source = &t.colors[color];
            self.draw(
                encoder,
                &self.dof_prefilter,
                &t.dof_half.view,
                source,
                source,
            );
            self.draw(
                encoder,
                &self.dof_tiles,
                &t.dof_tiles.view,
                &t.dof_half,
                &t.dof_half,
            );
            self.draw(
                encoder,
                &self.dof_dilate,
                &t.dof_reach.view,
                &t.dof_tiles,
                &t.dof_tiles,
            );
            self.draw(
                encoder,
                &self.dof_gather,
                &t.dof_blur.view,
                &t.dof_half,
                &t.dof_reach,
            );
            self.draw(
                encoder,
                &self.dof_composite,
                &t.colors[1 - color].view,
                source,
                &t.dof_blur,
            );
            color = 1 - color;
        }
        let source = &t.colors[color];
        after_focus(encoder, &source.view);
        let mut bloom = source;
        if self.bloom_active() {
            for (index, level) in t.bloom.iter().enumerate() {
                let pipeline = if index == 0 {
                    &self.bloom_prefilter
                } else {
                    &self.bloom_down
                };
                self.draw(encoder, pipeline, &level[0].view, bloom, bloom);
                bloom = &level[0];
            }
            for level in t.bloom.iter().rev().skip(1) {
                self.draw(encoder, &self.bloom_up, &level[1].view, &level[0], bloom);
                bloom = &level[1];
            }
        }
        self.draw(encoder, &self.finish, target, source, bloom);
    }
}
