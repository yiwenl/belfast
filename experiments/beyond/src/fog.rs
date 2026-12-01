use belfast::{BindGroup, Buffer, BufferUsage, Compute, ComputeOptions, Device};

pub struct Fog {
    pipeline: wgpu::RenderPipeline,
    half_pipeline: wgpu::RenderPipeline,
    upsample_pipeline: wgpu::RenderPipeline,
    dust_pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    group: wgpu::BindGroup,
    noise: wgpu::TextureView,
    sampler: wgpu::Sampler,
    peak: Buffer,
    peak_compute: Compute,
    peak_group: BindGroup,
}

impl Fog {
    pub fn new(
        device: &Device,
        view_layout: &wgpu::BindGroupLayout,
        view_uniform: &Buffer,
        terrain: &Buffer,
        depth: &wgpu::TextureView,
        half_texture_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let peak = Buffer::create(device, 16, BufferUsage::storage(), "BeyondFogPeak");
        let peak_compute = Compute::new(
            device,
            &format!(
                "{}\n{}",
                crate::VIEW_SHADER,
                include_str!("peak.wgsl")
            ),
            ComputeOptions::new("BeyondFogPeak"),
        );
        let peak_group = BindGroup::create(
            device,
            &peak_compute.get_bind_group_layout(0),
            &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: view_uniform.gpu().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: terrain.gpu().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: peak.gpu().as_entire_binding(),
                },
            ],
            "BeyondFogPeakGroup",
        );
        let texture = device.gpu().create_texture(&wgpu::TextureDescriptor {
            label: Some("BeyondFogNoise"),
            size: wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Generate once; animation only moves the sampling coordinates.
        let mut seed = 0x9e3779b9u32;
        let data: Vec<u8> = (0..32 * 32 * 32)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                (seed >> 24) as u8
            })
            .collect();
        device.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(32),
                rows_per_image: Some(32),
            },
            wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 32,
            },
        );
        let noise = texture.create_view(&Default::default());
        let sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("BeyondFogNoiseSampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::Repeat,
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let layout = device
            .gpu()
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("BeyondFogLayout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Depth,
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: true,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Storage { read_only: true },
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                ],
            });
        let group = Self::bind_group(device, &layout, depth, &noise, &sampler, &peak);
        let module = device
            .gpu()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("BeyondFogShader"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{}\n{}\n{}\n{}",
                        crate::VIEW_SHADER,
                        include_str!("lens.wgsl"),
                        include_str!("fog.wgsl"),
                        include_str!("dust.wgsl"),
                    )
                    .into(),
                ),
            });
        let pipeline_layout =
            device
                .gpu()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("BeyondFogPipelineLayout"),
                    bind_group_layouts: &[Some(view_layout), Some(&layout)],
                    immediate_size: 0,
                });
        let gpu = device.gpu();
        let upsample_layout = gpu.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("BeyondFogUpsampleLayout"),
            bind_group_layouts: &[Some(view_layout), Some(&layout), Some(half_texture_layout)],
            immediate_size: 0,
        });
        let make_pipeline = |label, vertex, fragment, pipeline_layout, blend| {
            gpu.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(pipeline_layout),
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
                        format: crate::post::COLOR_FORMAT,
                        blend,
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
        let over = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        Self {
            pipeline: make_pipeline(
                "BeyondVolumetricFog", "fog_vertex", "fog_fragment", &pipeline_layout, over,
            ),
            half_pipeline: make_pipeline(
                "BeyondHalfFog", "fog_vertex", "fog_half_fragment", &pipeline_layout, None,
            ),
            upsample_pipeline: make_pipeline(
                "BeyondFogUpsample", "fog_vertex", "fog_upsample", &upsample_layout, over,
            ),
            dust_pipeline: make_pipeline(
                "BeyondLightParticles", "dust_vertex", "dust_fragment", &pipeline_layout, over,
            ),
            layout,
            group,
            noise,
            sampler,
            peak,
            peak_compute,
            peak_group,
        }
    }

    fn bind_group(
        device: &Device,
        layout: &wgpu::BindGroupLayout,
        depth: &wgpu::TextureView,
        noise: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
        peak: &Buffer,
    ) -> wgpu::BindGroup {
        device.gpu().create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("BeyondFogGroup"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(depth),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(noise),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: peak.gpu().as_entire_binding(),
                },
            ],
        })
    }

    pub fn resize(&mut self, device: &Device, depth: &wgpu::TextureView) {
        self.group = Self::bind_group(
            device, &self.layout, depth, &self.noise, &self.sampler, &self.peak,
        );
    }

    pub fn update_peak(&self, encoder: &mut wgpu::CommandEncoder) {
        self.peak_compute
            .run(encoder, Some(&self.peak_group), [1, 1, 1], None);
    }

    pub fn render(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        view_group: &wgpu::BindGroup,
        half_target: Option<(&wgpu::TextureView, &wgpu::BindGroup)>,
    ) {
        if let Some((half, _)) = half_target {
            let mut pass = self.begin_pass(
                encoder, half, view_group, "BeyondHalfFog",
                wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
            );
            pass.set_pipeline(&self.half_pipeline);
            pass.draw(0..3, 0..1);
        }
        let mut pass = self.begin_pass(
            encoder, target, view_group, "BeyondFogComposite", wgpu::LoadOp::Load,
        );
        if let Some((_, samples)) = half_target {
            pass.set_pipeline(&self.upsample_pipeline);
            pass.set_bind_group(2, samples, &[]);
        } else {
            pass.set_pipeline(&self.pipeline);
        }
        pass.draw(0..3, 0..1);
    }

    pub fn render_dust(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        view_group: &wgpu::BindGroup,
        count: u32,
    ) {
        let mut pass = self.begin_pass(
            encoder, target, view_group, "BeyondDustComposite", wgpu::LoadOp::Load,
        );
        pass.set_pipeline(&self.dust_pipeline);
        pass.draw(0..3, 0..count);
    }

    fn begin_pass<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        view_group: &wgpu::BindGroup,
        label: &'static str,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> wgpu::RenderPass<'a> {
        // Depth is sampled only after the terrain pass has released its attachment.
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_bind_group(0, view_group, &[]);
        pass.set_bind_group(1, &self.group, &[]);
        pass
    }
}
