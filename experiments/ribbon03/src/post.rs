use belfast::{Buffer, BufferUsage, Device};
use bytemuck::{Pod, Zeroable};
use glam::Mat4;

pub const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[derive(Clone, Copy, Debug)]
pub struct PostSettings {
    pub ao_enabled: bool,
    pub ao_intensity: f32,
    pub ao_radius: f32,
    pub ao_bias: f32,
    pub ao_power: f32,
    pub dof_enabled: bool,
    pub auto_focus: bool,
    pub focus: f32,
    pub aperture: f32,
    pub max_blur: f32,
    pub contrast: f32,
    pub grain_enabled: bool,
    pub grain_strength: f32,
    pub grain_size: f32,
}

impl Default for PostSettings {
    fn default() -> Self {
        Self {
            ao_enabled: true,
            ao_intensity: 1.0,
            ao_radius: 0.3,
            ao_bias: 0.006,
            ao_power: 0.85,
            dof_enabled: true,
            auto_focus: true,
            focus: 28.0,
            aperture: 0.012,
            max_blur: 5.0,
            contrast: 1.09,
            grain_enabled: true,
            grain_strength: 0.04,
            grain_size: 1.5,
        }
    }
}

impl PostSettings {
    pub fn validate(&self) -> Result<(), String> {
        for (name, value, min, max) in [
            ("AO intensity", self.ao_intensity, 0.0, 3.0),
            ("AO radius", self.ao_radius, 0.02, 2.0),
            ("AO bias", self.ao_bias, 0.0, 0.1),
            ("AO power", self.ao_power, 0.25, 4.0),
            ("Focus distance", self.focus, 0.1, 60.0),
            ("Aperture", self.aperture, 0.0, 0.1),
            ("Maximum blur", self.max_blur, 0.0, 24.0),
            ("Contrast", self.contrast, 0.0, 2.0),
            ("Grain strength", self.grain_strength, 0.0, 0.3),
            ("Grain size", self.grain_size, 1.0, 4.0),
        ] {
            if !value.is_finite() || !(min..=max).contains(&value) {
                return Err(format!("{name} must be finite and between {min} and {max}"));
            }
        }
        Ok(())
    }

    fn ao_active(&self) -> bool {
        self.ao_enabled && self.ao_intensity > 0.0
    }

    fn dof_active(&self) -> bool {
        self.dof_enabled && self.aperture > 0.0 && self.max_blur > 0.0
    }

    fn focus_distance(&self, camera_distance: f32) -> f32 {
        if self.auto_focus {
            camera_distance.max(0.1)
        } else {
            self.focus
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    inverse_projection: [f32; 16],
    screen: [f32; 4],
    ao: [f32; 4],
    lens: [f32; 4],
    grain: [f32; 4],
}

struct Surface {
    view: wgpu::TextureView,
    group: wgpu::BindGroup,
}

struct Targets {
    colors: [Surface; 2],
    ao: Surface,
    depth: wgpu::TextureView,
    common_group: wgpu::BindGroup,
}

pub struct PostProcess {
    settings: PostSettings,
    brightness: f32,
    uniform: Buffer,
    sampler: wgpu::Sampler,
    lookup: wgpu::TextureView,
    common_layout: wgpu::BindGroupLayout,
    color_layout: wgpu::BindGroupLayout,
    ao: wgpu::RenderPipeline,
    ao_composite: wgpu::RenderPipeline,
    dof: wgpu::RenderPipeline,
    finish: wgpu::RenderPipeline,
    targets: Targets,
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
                width: width.max(1),
                height: height.max(1),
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

fn binding(binding: u32, ty: wgpu::BindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty,
        count: None,
    }
}

fn color_binding() -> wgpu::BindingType {
    wgpu::BindingType::Texture {
        sample_type: wgpu::TextureSampleType::Float { filterable: true },
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    }
}

impl Targets {
    fn new(
        device: &Device,
        width: u32,
        height: u32,
        common_layout: &wgpu::BindGroupLayout,
        color_layout: &wgpu::BindGroupLayout,
        uniform: &Buffer,
        sampler: &wgpu::Sampler,
        lookup: &wgpu::TextureView,
    ) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let depth = texture(
            device,
            width,
            height,
            wgpu::TextureFormat::Depth32Float,
            "RibbonPostDepth",
        );
        let common_group = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("RibbonPostCommon"),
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
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(lookup),
                },
            ],
        });
        let surface = |w, h, label| {
            let view = texture(device, w, h, COLOR_FORMAT, label);
            let group = device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: color_layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                }],
            });
            Surface { view, group }
        };
        Self {
            colors: [
                surface(width, height, "RibbonSceneColor"),
                surface(width, height, "RibbonPostColor"),
            ],
            ao: surface(width.div_ceil(2), height.div_ceil(2), "RibbonAO"),
            depth,
            common_group,
        }
    }
}

impl PostProcess {
    pub fn new(device: &Device, width: u32, height: u32) -> Self {
        let uniform = Buffer::create(
            device,
            std::mem::size_of::<PostUniform>() as u64,
            BufferUsage::uniform(),
            "RibbonPostUniform",
        );
        let sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("RibbonPostSampler"),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // Raw pixels from ribbon02/public/assets/lookupFuji.png avoid a runtime image decoder.
        let lookup_texture = device.gpu().create_texture(&wgpu::TextureDescriptor {
            label: Some("RibbonFujiLookup"),
            size: wgpu::Extent3d {
                width: 512,
                height: 512,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        device.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &lookup_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            include_bytes!("lookup_fuji.rgba"),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(512 * 4),
                rows_per_image: Some(512),
            },
            lookup_texture.size(),
        );
        let lookup = lookup_texture.create_view(&Default::default());
        let common_layout =
            device
                .gpu()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("RibbonPostCommonLayout"),
                    entries: &[
                        binding(
                            0,
                            wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                        ),
                        binding(
                            1,
                            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        ),
                        binding(
                            2,
                            wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Depth,
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                        ),
                        binding(3, color_binding()),
                    ],
                });
        let color_layout =
            device
                .gpu()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("RibbonPostColorLayout"),
                    entries: &[binding(0, color_binding())],
                });
        let layout = device
            .gpu()
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("RibbonPostLayout"),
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
                label: Some("RibbonPostShader"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "const OUTPUT_SRGB_ATTACHMENT: bool = {};\n{}",
                        device.format().is_srgb(),
                        include_str!("post.wgsl")
                    )
                    .into(),
                ),
            });
        let pipeline = |entry, format| {
            device
                .gpu()
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("post_vertex"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &module,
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
        };
        let targets = Targets::new(
            device,
            width,
            height,
            &common_layout,
            &color_layout,
            &uniform,
            &sampler,
            &lookup,
        );
        Self {
            settings: PostSettings::default(),
            brightness: 1.16,
            ao: pipeline("ambient_occlusion", COLOR_FORMAT),
            ao_composite: pipeline("ao_composite", COLOR_FORMAT),
            dof: pipeline("depth_of_field", COLOR_FORMAT),
            finish: pipeline("post_finish", device.format()),
            uniform,
            sampler,
            lookup,
            common_layout,
            color_layout,
            targets,
        }
    }

    pub fn resize(&mut self, device: &Device, width: u32, height: u32) {
        if self.targets.depth.texture().width() == width.max(1)
            && self.targets.depth.texture().height() == height.max(1)
        {
            return;
        }
        self.targets = Targets::new(
            device,
            width,
            height,
            &self.common_layout,
            &self.color_layout,
            &self.uniform,
            &self.sampler,
            &self.lookup,
        );
    }

    pub fn set_settings(&mut self, settings: PostSettings) -> Result<(), String> {
        settings.validate()?;
        self.settings = settings;
        Ok(())
    }

    pub fn set_brightness(&mut self, brightness: f32) -> Result<(), String> {
        if !(0.25..=2.0).contains(&brightness) {
            return Err("Brightness must be between 0.25 and 2".into());
        }
        self.brightness = brightness;
        Ok(())
    }

    pub fn settings(&self) -> PostSettings {
        self.settings
    }

    pub fn color_view(&self) -> &wgpu::TextureView {
        &self.targets.colors[0].view
    }
    pub fn depth_view(&self) -> &wgpu::TextureView {
        &self.targets.depth
    }

    pub fn update(&self, device: &Device, projection: [f32; 16], focus_distance: f32, time: f32) {
        let size = self.targets.depth.texture().size();
        let settings = &self.settings;
        self.uniform.write(
            device,
            &[PostUniform {
                inverse_projection: Mat4::from_cols_array(&projection).inverse().to_cols_array(),
                screen: [
                    size.width as f32,
                    size.height as f32,
                    projection[5].abs() * size.height as f32 * 0.5,
                    self.brightness,
                ],
                ao: [
                    settings.ao_intensity,
                    settings.ao_radius,
                    settings.ao_bias,
                    settings.ao_power,
                ],
                lens: [
                    settings.focus_distance(focus_distance),
                    settings.aperture,
                    settings.max_blur,
                    settings.contrast,
                ],
                grain: [
                    if settings.grain_enabled {
                        settings.grain_strength
                    } else {
                        0.0
                    },
                    settings.grain_size,
                    (time * 60.0).floor(),
                    0.0,
                ],
            }],
            0,
        );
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
            label: Some("RibbonPostPass"),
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

    pub fn render(
        &self,
        _device: &Device,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
    ) {
        let t = &self.targets;
        let mut color = 0;
        if self.settings.ao_active() {
            self.draw(encoder, &self.ao, &t.ao.view, &t.colors[0], &t.colors[0]);
            self.draw(
                encoder,
                &self.ao_composite,
                &t.colors[1].view,
                &t.colors[0],
                &t.ao,
            );
            color = 1;
        }
        if self.settings.dof_active() {
            let source = &t.colors[color];
            self.draw(
                encoder,
                &self.dof,
                &t.colors[1 - color].view,
                source,
                source,
            );
            color = 1 - color;
        }
        self.draw(
            encoder,
            &self.finish,
            output,
            &t.colors[color],
            &t.colors[color],
        );
    }
}

#[cfg(test)]
mod tests {
    use super::PostSettings;

    #[test]
    fn post_settings_accept_defaults_and_reject_invalid_parameters() {
        assert!(PostSettings::default().validate().is_ok());
        type Setting = (&'static str, fn(&mut PostSettings, f32), f32, f32);
        let cases: [Setting; 8] = [
            ("ao_intensity", |s, v| s.ao_intensity = v, 0.0, 3.0),
            ("ao_radius", |s, v| s.ao_radius = v, 0.02, 2.0),
            ("ao_bias", |s, v| s.ao_bias = v, 0.0, 0.1),
            ("ao_power", |s, v| s.ao_power = v, 0.25, 4.0),
            ("focus", |s, v| s.focus = v, 0.1, 60.0),
            ("aperture", |s, v| s.aperture = v, 0.0, 0.1),
            ("max_blur", |s, v| s.max_blur = v, 0.0, 24.0),
            (
                "focus",
                |s, v| {
                    s.auto_focus = false;
                    s.focus = v;
                },
                0.1,
                60.0,
            ),
        ];
        for (name, set, min, max) in cases {
            for value in [min, max] {
                let mut settings = PostSettings::default();
                set(&mut settings, value);
                assert!(
                    settings.validate().is_ok(),
                    "{name} accepts boundary {value}"
                );
            }
            for value in [
                min - 0.01,
                max + 0.01,
                f32::NAN,
                f32::INFINITY,
                f32::NEG_INFINITY,
            ] {
                let mut settings = PostSettings::default();
                set(&mut settings, value);
                assert!(settings.validate().is_err(), "{name} rejects {value}");
            }
        }
    }

    #[test]
    fn disabled_and_zero_strength_effects_skip_their_passes() {
        let settings = PostSettings::default();
        assert!(settings.ao_active() && settings.dof_active());
        assert!(!PostSettings {
            ao_enabled: false,
            ..settings
        }
        .ao_active());
        assert!(!PostSettings {
            ao_intensity: 0.0,
            ..settings
        }
        .ao_active());
        assert!(!PostSettings {
            dof_enabled: false,
            ..settings
        }
        .dof_active());
        assert!(!PostSettings {
            aperture: 0.0,
            ..settings
        }
        .dof_active());
        assert!(!PostSettings {
            max_blur: 0.0,
            ..settings
        }
        .dof_active());
    }

    #[test]
    fn manual_focus_ignores_camera_distance() {
        let mut settings = PostSettings::default();
        assert_eq!(settings.focus_distance(12.0), 12.0);
        assert_eq!(settings.focus_distance(0.0), 0.1);
        settings.auto_focus = false;
        settings.focus = 23.0;
        assert_eq!(settings.focus_distance(9.0), 23.0);
    }

    #[test]
    fn post_shader_supports_each_render_pass() {
        let source = include_str!("post.wgsl");
        for srgb in [false, true] {
            let source = format!("const OUTPUT_SRGB_ATTACHMENT: bool = {srgb};\n{source}");
            let module = naga::front::wgsl::parse_str(&source).expect("post WGSL parses");
            naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::empty(),
            )
            .validate(&module)
            .expect("post WGSL validates for WebGPU");
            for name in [
                "ambient_occlusion",
                "ao_composite",
                "depth_of_field",
                "post_finish",
            ] {
                assert!(
                    module.entry_points.iter().any(|entry| {
                        entry.name == name && entry.stage == naga::ShaderStage::Fragment
                    }),
                    "missing fragment entry point: {name}"
                );
            }
        }
    }
}
