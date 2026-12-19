use crate::{
    light_volume::LightVolume,
    scene::{entry, HDR},
};
use belfast::{
    BindGroup, Buffer, Compute, ComputeOptions, Device, Draw, DrawOptions, Mesh, RenderTarget,
};
use wgpu::{
    util::DeviceExt,
    BindingResource::{Sampler, TextureView},
};

const SHADER: &str = concat!(include_str!("scene.wgsl"), "\n", include_str!("fog.wgsl"));

pub(crate) struct Fog {
    march: Compute,
    composite: Draw,
    triangle: Mesh,
    noise: (wgpu::TextureView, wgpu::Sampler),
    groups: [BindGroup; 2],
}

fn noise(device: &Device) -> (wgpu::TextureView, wgpu::Sampler) {
    let mut seed = 0x9e3779b9u32;
    let data: Vec<u8> = (0..32 * 32 * 32)
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 24) as u8
        })
        .collect();
    let texture = device.gpu().create_texture_with_data(
        device.queue(),
        &wgpu::TextureDescriptor {
            label: Some("Theater fog noise"),
            size: wgpu::Extent3d {
                width: 32,
                height: 32,
                depth_or_array_layers: 32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        },
        wgpu::util::TextureDataOrder::LayerMajor,
        &data,
    );
    let sampler = device.gpu().create_sampler(&wgpu::SamplerDescriptor {
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    (texture.create_view(&Default::default()), sampler)
}

fn bindings(
    device: &Device,
    hdr: &RenderTarget,
    uniforms: &Buffer,
    volume: &LightVolume,
    noise: &(wgpu::TextureView, wgpu::Sampler),
    march: &Compute,
    composite: &Draw,
) -> [BindGroup; 2] {
    let fog = device.gpu().create_texture(&wgpu::TextureDescriptor {
        label: Some("Theater quarter fog"),
        size: wgpu::Extent3d {
            width: hdr.width().div_ceil(4),
            height: hdr.height().div_ceil(4),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: HDR,
        usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = fog.create_view(&Default::default());
    let depth = hdr.depth_view().expect("theater HDR depth");
    [
        BindGroup::create(
            device,
            &march.get_bind_group_layout(0),
            &[
                entry(0, uniforms.gpu().as_entire_binding()),
                entry(1, TextureView(depth)),
                entry(2, TextureView(&noise.0)),
                entry(3, Sampler(&noise.1)),
                entry(4, TextureView(&view)),
                entry(7, TextureView(&volume.view)),
                entry(8, Sampler(&volume.sampler)),
            ],
            "Theater fog march",
        ),
        BindGroup::create(
            device,
            &composite.get_bind_group_layout(0),
            &[
                entry(0, uniforms.gpu().as_entire_binding()),
                entry(1, TextureView(depth)),
                entry(5, TextureView(&view)),
            ],
            "Theater fog composite",
        ),
    ]
}

impl Fog {
    pub(crate) fn new(
        device: &Device,
        hdr: &RenderTarget,
        uniforms: &Buffer,
        volume: &LightVolume,
    ) -> Result<Self, String> {
        let march = Compute::new(device, SHADER, ComputeOptions::new("Theater fog march"));
        let triangle = Mesh::new(3).map_err(|e| e.to_string())?;
        let mut options = DrawOptions::new("Theater fog composite", HDR);
        let target = options.targets[0].as_mut().unwrap();
        target.write_mask = wgpu::ColorWrites::COLOR;
        target.blend = Some(wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::SrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::REPLACE,
        });
        let composite = Draw::new(device, SHADER, &triangle, options);
        let noise = noise(device);
        let groups = bindings(device, hdr, uniforms, volume, &noise, &march, &composite);
        Ok(Self {
            march,
            composite,
            triangle,
            noise,
            groups,
        })
    }

    pub(crate) fn resize(
        &mut self,
        device: &Device,
        hdr: &RenderTarget,
        uniforms: &Buffer,
        volume: &LightVolume,
    ) {
        self.groups = bindings(
            device,
            hdr,
            uniforms,
            volume,
            &self.noise,
            &self.march,
            &self.composite,
        );
    }

    pub(crate) fn render(&self, encoder: &mut wgpu::CommandEncoder, hdr: &RenderTarget) {
        // Each 8 x 8 workgroup covers 32 x 32 full-resolution pixels.
        self.march.run(
            encoder,
            Some(&self.groups[0]),
            [hdr.width().div_ceil(32), hdr.height().div_ceil(32), 1],
            Some("Theater fog march"),
        );
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Theater fog composite"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: hdr.color_view(),
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        self.groups[1].bind(&mut pass, 0);
        self.composite.draw(&mut pass, &self.triangle, 1);
    }
}
