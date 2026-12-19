use crate::scene::{entry, HDR};
use belfast::{BindGroup, Buffer, BufferUsage, Compute, ComputeOptions, Device};
use wgpu::BindingResource::TextureView;

const SIZE: wgpu::Extent3d = wgpu::Extent3d {
    width: 96,
    height: 64,
    depth_or_array_layers: 64,
};
// One key and four fixed-point sums per half-resolution cell, after the draw command.
const CELLS: u64 = (SIZE.width * SIZE.height * SIZE.depth_or_array_layers / 8) as u64;

pub(crate) struct LightVolume {
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub sources: Buffer,
    slices: Vec<wgpu::TextureView>,
    slice_ids: Buffer,
    splat: wgpu::RenderPipeline,
    splat_group: BindGroup,
    resolve: Compute,
    resolve_group: BindGroup,
}

impl LightVolume {
    pub fn new(device: &Device, uniforms: &Buffer) -> Self {
        let sources = Buffer::create(
            device,
            16 + CELLS * 20,
            BufferUsage::storage() | wgpu::BufferUsages::INDIRECT,
            "Dust light bins",
        );
        sources.write(device, &[4u32], 0);
        let texture = |label, dimension, usage| {
            device.gpu().create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: SIZE,
                mip_level_count: 1,
                sample_count: 1,
                dimension,
                format: HDR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | usage,
                view_formats: &[],
            })
        };
        let view = texture(
            "Dust light volume",
            wgpu::TextureDimension::D3,
            wgpu::TextureUsages::STORAGE_BINDING,
        )
        .create_view(&Default::default());
        let sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Dust light trilinear"),
            min_filter: wgpu::FilterMode::Linear,
            mag_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // wgpu 30 on WebGPU drops depth_slice. Accumulate into an array, then resolve once.
        let layers = texture(
            "Dust light slices",
            wgpu::TextureDimension::D2,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let slices = (0..SIZE.depth_or_array_layers)
            .map(|z| {
                layers.create_view(&wgpu::TextureViewDescriptor {
                    dimension: Some(wgpu::TextureViewDimension::D2),
                    base_array_layer: z,
                    array_layer_count: Some(1),
                    ..Default::default()
                })
            })
            .collect();
        // One slice ID per quad vertex avoids requesting INDIRECT_FIRST_INSTANCE.
        let ids: Vec<_> = (0..SIZE.depth_or_array_layers).map(|z| [z; 4]).collect();
        let slice_ids = Buffer::from_data(device, &ids, BufferUsage::vertex(), "Light slice IDs");
        let shader = device
            .gpu()
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Dust light splat"),
                source: wgpu::ShaderSource::Wgsl(
                    concat!(
                        include_str!("scene.wgsl"),
                        "\n",
                        include_str!("light_volume.wgsl")
                    )
                    .into(),
                ),
            });
        let additive = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let splat = device
            .gpu()
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Dust light splat"),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 4,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Uint32],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: HDR,
                        blend: Some(wgpu::BlendState {
                            color: additive,
                            alpha: additive,
                        }),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            });
        let splat_group = BindGroup::create(
            device,
            &splat.get_bind_group_layout(0),
            &[
                entry(0, uniforms.gpu().as_entire_binding()),
                entry(1, sources.gpu().as_entire_binding()),
            ],
            "Dust light splat",
        );
        let resolve = Compute::new(
            device,
            include_str!("../../firefly_forest/src/light-volume-resolve.wgsl"),
            ComputeOptions::new("Dust light resolve"),
        );
        let resolve_group = BindGroup::create(
            device,
            &resolve.get_bind_group_layout(0),
            &[
                entry(0, TextureView(&layers.create_view(&Default::default()))),
                entry(1, TextureView(&view)),
            ],
            "Dust light resolve",
        );
        Self {
            view,
            sampler,
            sources,
            slices,
            slice_ids,
            splat,
            splat_group,
            resolve,
            resolve_group,
        }
    }

    pub fn clear(&self, encoder: &mut wgpu::CommandEncoder) {
        // Preserve the quad vertex count. The particle step writes the instance count and bins.
        encoder.clear_buffer(self.sources.gpu(), 4, None);
    }

    pub fn render(&self, encoder: &mut wgpu::CommandEncoder) {
        for (z, view) in self.slices.iter().enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Dust light slice"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.splat);
            self.splat_group.bind(&mut pass, 0);
            pass.set_vertex_buffer(0, self.slice_ids.gpu().slice(z as u64 * 16..));
            pass.draw_indirect(self.sources.gpu(), 0);
        }
        self.resolve.run(
            encoder,
            Some(&self.resolve_group),
            [
                SIZE.width.div_ceil(8),
                SIZE.height.div_ceil(8),
                SIZE.depth_or_array_layers,
            ],
            Some("Resolve dust light"),
        );
    }
}
