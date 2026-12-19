use std::f32::consts::FRAC_PI_2;

use belfast::{
    BelfastResult, BindGroup, Buffer, BufferUsage, Device, Draw, DrawOptions, Mesh, OrbitalControl,
    OrbitalControlOptions, PerspectiveCamera,
};
use bytemuck::{Pod, Zeroable};

use crate::luminet::{generate_particles, LensingLut, Particle, PARTICLE_COUNT};
use crate::svg::{render_a5_svg, SvgViewParams};

/// Default observer elevation above the equatorial disk plane (`theta_0 = 66 deg`).
pub const DEFAULT_PITCH_DEG: f32 = 24.0;
pub const DEFAULT_YAW_DEG: f32 = 0.0;
/// Default orbital radius; directly scales photographic plate half-height in `M`.
pub const DEFAULT_RADIUS: f32 = 17.5;
/// Geometric time units per wall-clock second (`r = 6M` completes one orbit in ~7.7 s).
const ORBIT_TIME_SCALE: f32 = 12.0;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct ShaderParams {
    viewport_px: [f32; 2],
    dpr: f32,
    time: f32,
    sin_theta0: f32,
    cos_theta0: f32,
    yaw: f32,
    view_half_height: f32,
    offset_y: f32,
    _pad: [f32; 3],
}

/// Rust-owned Luminet (1979) black hole stipple scene.
pub struct Scene {
    pub camera: PerspectiveCamera,
    pub control: OrbitalControl,
    paused: bool,
    sim_time: f32,
    offset_y: f32,
    viewport_px: [f32; 2],
    dpr: f32,
    lut: LensingLut,
    particles: Vec<Particle>,
    params_buffer: Buffer,
    bind_group: BindGroup,
    quad_mesh: Mesh,
    draw: Draw,
}

impl Scene {
    pub fn new(device: &Device) -> BelfastResult<Self> {
        let lut = LensingLut::build();
        let particles = generate_particles();

        let params_buffer = Buffer::create(
            device,
            std::mem::size_of::<ShaderParams>() as u64,
            BufferUsage::uniform(),
            "BlackHoleParams",
        );
        let particle_buffer = Buffer::from_data(
            device,
            &particles,
            BufferUsage::storage(),
            "BlackHoleParticles",
        );
        let lut_buffer = Buffer::from_data(
            device,
            &lut.values,
            BufferUsage::storage(),
            "BlackHoleLensingLut",
        );

        let bind_group_layout =
            device
                .gpu()
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("BlackHoleBindGroupLayout"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::VERTEX,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Storage { read_only: true },
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });

        let pipeline_layout =
            device
                .gpu()
                .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("BlackHolePipelineLayout"),
                    bind_group_layouts: &[Some(&bind_group_layout)],
                    immediate_size: 0,
                });

        let bind_group = BindGroup::create(
            device,
            &bind_group_layout,
            &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buffer.gpu().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: particle_buffer.gpu().as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: lut_buffer.gpu().as_entire_binding(),
                },
            ],
            "BlackHoleBindGroup",
        );

        let quad_mesh = Mesh::new(6)?;
        let mut draw_options = DrawOptions::new("BlackHoleDots", device.format());
        draw_options.layout = Some(&pipeline_layout);
        draw_options.targets = vec![Some(wgpu::ColorTargetState {
            format: device.format(),
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let draw = Draw::new(
            device,
            include_str!("black_hole.wgsl"),
            &quad_mesh,
            draw_options,
        );

        let mut camera = PerspectiveCamera::new(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 200.0);
        let mut control = OrbitalControl::new(OrbitalControlOptions {
            radius: DEFAULT_RADIUS,
            min_radius: 10.0,
            max_radius: 56.0,
            ..Default::default()
        })?;
        control.snap_yaw(DEFAULT_YAW_DEG.to_radians());
        control.snap_pitch(DEFAULT_PITCH_DEG.to_radians());
        control.update(0.0, &mut camera);

        Ok(Self {
            camera,
            control,
            paused: false,
            sim_time: 0.0,
            offset_y: 0.0,
            viewport_px: [1280.0, 720.0],
            dpr: 1.0,
            lut,
            particles,
            params_buffer,
            bind_group,
            quad_mesh,
            draw,
        })
    }

    pub fn set_viewport(&mut self, width_px: u32, height_px: u32, dpr: f32) {
        self.viewport_px = [width_px.max(1) as f32, height_px.max(1) as f32];
        self.dpr = dpr.max(0.5);
    }

    pub fn set_offset_y(&mut self, offset_y: f32) {
        self.offset_y = offset_y.clamp(-1.0, 1.0);
    }

    pub fn toggle_pause(&mut self) -> bool {
        self.paused = !self.paused;
        self.paused
    }

    pub fn reset_view(&mut self) {
        self.control.set_yaw(DEFAULT_YAW_DEG.to_radians());
        self.control.set_pitch(DEFAULT_PITCH_DEG.to_radians());
        self.control.set_radius(DEFAULT_RADIUS);
    }

    pub fn export_svg(&self, dot_radius_mm: f32, min_spacing_mm: f32) -> String {
        let pitch = self
            .control
            .pitch()
            .clamp(-FRAC_PI_2 + 0.02, FRAC_PI_2 - 0.02);
        let theta0 = FRAC_PI_2 - pitch;
        render_a5_svg(
            &self.lut,
            &self.particles,
            SvgViewParams {
                time: self.sim_time,
                sin_theta0: theta0.sin(),
                cos_theta0: theta0.cos(),
                yaw: self.control.yaw(),
                view_half_height: self.control.radius() * 0.78,
                offset_y: self.offset_y,
                dot_radius_mm,
                min_spacing_mm,
            },
        )
    }

    pub fn update(&mut self, device: &Device, delta_seconds: f32) {
        self.control.update(delta_seconds, &mut self.camera);
        if !self.paused {
            self.sim_time += delta_seconds * ORBIT_TIME_SCALE;
        }
        // Inclination theta_0 is measured from the disk's north pole: theta_0 = PI/2 - pitch.
        let pitch = self
            .control
            .pitch()
            .clamp(-FRAC_PI_2 + 0.02, FRAC_PI_2 - 0.02);
        let theta0 = FRAC_PI_2 - pitch;
        let params = ShaderParams {
            viewport_px: self.viewport_px,
            dpr: self.dpr,
            time: self.sim_time,
            sin_theta0: theta0.sin(),
            cos_theta0: theta0.cos(),
            yaw: self.control.yaw(),
            view_half_height: self.control.radius() * 0.78,
            offset_y: self.offset_y,
            _pad: [0.0; 3],
        };
        self.params_buffer.write(device, &[params], 0);
    }

    pub fn render(&self, device: &Device, view: &wgpu::TextureView) {
        let mut encoder = device
            .gpu()
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("BlackHoleEncoder"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("BlackHolePass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.0024,
                            g: 0.0023,
                            b: 0.0020,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.bind_group.bind(&mut pass, 0);
            self.draw.draw(&mut pass, &self.quad_mesh, PARTICLE_COUNT);
        }
        device.queue().submit([encoder.finish()]);
    }
}
