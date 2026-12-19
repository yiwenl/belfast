use crate::scene::{entry, Effects, HDR};
use belfast::{
    BindGroup, Buffer, BufferUsage, Device, Draw, DrawOptions, Mesh, RenderPassOptions,
    RenderTarget, RenderTargetOptions,
};
use wgpu::BindingResource::{Sampler, TextureView};

struct Level {
    target: RenderTarget,
    down: BindGroup,
    up: BindGroup,
}

pub(crate) struct Post {
    triangle: Mesh,
    filter: Draw,
    display: Draw,
    params: Buffer,
    levels: Vec<Level>,
    composite: BindGroup,
}

fn bindings(
    device: &Device,
    hdr: &RenderTarget,
    filter: &Draw,
    display: &Draw,
    params: &Buffer,
) -> (Vec<Level>, BindGroup) {
    let mode = |extract: f32, upsample: f32| {
        Buffer::from_data(
            device,
            &[extract, upsample],
            BufferUsage::uniform(),
            "Bloom mode",
        )
    };
    let prefilter = mode(1.0, 0.0);
    let down = mode(0.0, 0.0);
    let up = mode(0.0, 1.0);
    let bind = |layout: &wgpu::BindGroupLayout, source: &RenderTarget, extra| {
        BindGroup::create(
            device,
            layout,
            &[
                entry(0, TextureView(source.color_view())),
                entry(1, Sampler(hdr.sampler())),
                entry(2, params.gpu().as_entire_binding()),
                entry(3, extra),
            ],
            "Theater post",
        )
    };
    let filter_layout = filter.get_bind_group_layout(0);
    let mut levels: Vec<Level> = Vec::with_capacity(6);
    for i in 0..6 {
        let source = levels.last().map_or(hdr, |level| &level.target);
        let target = RenderTarget::create(
            device,
            RenderTargetOptions {
                width: source.width().div_ceil(2),
                height: source.height().div_ceil(2),
                format: Some(HDR),
                label: format!("Theater bloom {i}"),
                ..Default::default()
            },
        );
        let smallest = target.width() == 1 && target.height() == 1;
        let pass = if i == 0 { &prefilter } else { &down };
        levels.push(Level {
            down: bind(&filter_layout, source, pass.gpu().as_entire_binding()),
            up: bind(&filter_layout, &target, up.gpu().as_entire_binding()),
            target,
        });
        if smallest {
            break;
        }
    }
    let composite = bind(
        &display.get_bind_group_layout(0),
        hdr,
        TextureView(levels[0].target.color_view()),
    );
    (levels, composite)
}

impl Post {
    pub(crate) fn new(device: &Device, hdr: &RenderTarget) -> Result<Self, String> {
        let triangle = Mesh::new(3).map_err(|e| e.to_string())?;
        let params = Buffer::create(device, 32, BufferUsage::uniform(), "Theater post");
        let mut options = DrawOptions::new("Theater bloom", HDR);
        // Upsampling blends directly into the next finer level, saving a second pyramid.
        options.targets[0].as_mut().unwrap().blend = Some(wgpu::BlendState::ALPHA_BLENDING);
        let filter = Draw::new(device, include_str!("post.wgsl"), &triangle, options);
        let display = Draw::new(
            device,
            include_str!("display.wgsl"),
            &triangle,
            DrawOptions::new("Theater silver print", device.format()),
        );
        let (levels, composite) = bindings(device, hdr, &filter, &display, &params);
        Ok(Self {
            triangle,
            filter,
            display,
            params,
            levels,
            composite,
        })
    }

    pub(crate) fn resize(&mut self, device: &Device, hdr: &RenderTarget) {
        (self.levels, self.composite) =
            bindings(device, hdr, &self.filter, &self.display, &self.params);
    }

    pub(crate) fn render(
        &mut self,
        device: &Device,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        settings: &Effects,
        time: f32,
    ) {
        let intensity = if settings.bloom_enabled {
            settings.bloom_intensity
        } else {
            0.0
        };
        let headroom = if device.hdr() && settings.hdr_output {
            settings.hdr_peak - 1.0
        } else {
            0.0
        };
        self.params.write(
            device,
            &[
                intensity,
                settings.bloom_radius,
                settings.bloom_threshold,
                headroom,
                settings.exposure,
                settings.grain,
                (time * 24.0).floor(),
                f32::from(device.format().is_srgb()),
            ],
            0,
        );
        if intensity > 0.0 {
            for level in &self.levels {
                let mut pass = level
                    .target
                    .begin_render_pass(encoder, RenderPassOptions::default());
                level.down.bind(&mut pass, 0);
                self.filter.draw(&mut pass, &self.triangle, 1);
            }
            for pair in self.levels.windows(2).rev() {
                let mut pass = pair[0].target.begin_render_pass(
                    encoder,
                    RenderPassOptions {
                        load_op: wgpu::LoadOp::Load,
                        ..Default::default()
                    },
                );
                pair[1].up.bind(&mut pass, 0);
                self.filter.draw(&mut pass, &self.triangle, 1);
            }
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Theater silver print"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        self.composite.bind(&mut pass, 0);
        self.display.draw(&mut pass, &self.triangle, 1);
    }
}
