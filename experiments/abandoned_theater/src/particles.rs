use crate::{
    mouse::{MouseFlow, VOLUME_MIN, VOLUME_SIZE},
    scene::{Rectangle, HDR, SAMPLES},
};
use belfast::{
    filament::{FilamentSettings, FilamentSimulation, WGSL_FILAMENT},
    fluid3D::{FluidSettings, FluidSimulation, WGSL_FLUID_3D},
    BindGroup, Buffer, BufferUsage, Compute, ComputeOptions, Device, Draw, DrawOptions, Mesh,
};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};

const MAX_COUNT: u32 = 500_000;
const GRID: u32 = 64;

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParticleSettings {
    count: u32,
    size: f32,
    brightness: f32,
    speed: f32,
    life_scale: f32,
    filament_influence: f32,
    updraft: f32,
    strength: f32,
    radius: f32,
    buoyancy: f32,
    debug: bool,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Params {
    view_projection: [f32; 16],
    emitter: Rectangle,
    volume: [f32; 4],
    viewport: [f32; 2],
    count: u32,
    previous_count: u32,
    size: f32,
    brightness: f32,
    buoyancy: f32,
    fluid_influence: f32,
    filament_influence: f32,
    speed: f32,
    dt: f32,
    light_budget: f32,
    life_scale: f32,
    _padding: [f32; 3],
}

// Share the 100k light budget across the grain areas and u32 light bins.
fn light_budget(count: u32) -> f32 {
    (100_000.0 / count as f32).min(1.0)
}

fn vortex(updraft: f32, strength: f32, ring_radius: f32) -> FilamentSettings {
    FilamentSettings {
        origin: [0.0; 3],
        updraft,
        strength,
        ring_radius,
        core_radius: 0.045,
        circulation: 0.009,
        xz_drift: 0.07,
        lifetime: 6.0,
    }
}

fn solver(vorticity: f32) -> FluidSettings {
    FluidSettings {
        vorticity,
        velocity_dissipation: 0.975,
        pressure_iterations: 14,
        ..Default::default()
    }
}

pub struct Particles {
    pub mouse: MouseFlow,
    filaments: FilamentSimulation,
    fluid: FluidSimulation,
    enabled: bool,
    mouse_force: f32,
    brush_radius: f32,
    fluid_influence: f32,
    fluid_remaining: f32,
    reset_fluid: bool,
    debug: bool,
    params: Params,
    uniforms: Buffer,
    update: Compute,
    update_group: BindGroup,
    quad: Mesh,
    draw: Draw,
    draw_group: BindGroup,
}

fn bind(binding: u32, buffer: &Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.gpu().as_entire_binding(),
    }
}

impl Particles {
    pub(crate) fn new(
        device: &Device,
        emitter: Rectangle,
        scene: &Buffer,
        sources: &Buffer,
    ) -> Result<Self, String> {
        let filaments = FilamentSimulation::new(device, 6, 12, vortex(0.42, 2.8, 0.22))?;
        let fluid = FluidSimulation::new(device, GRID, solver(6.0))?;
        let uniforms = Buffer::create(
            device,
            size_of::<Params>() as u64,
            BufferUsage::uniform(),
            "Dust uniforms",
        );
        // Each invocation owns two vec4s. Changing the live count never reallocates the pool.
        let state = Buffer::create(
            device,
            u64::from(MAX_COUNT) * 32,
            BufferUsage::storage(),
            "CRT dust",
        );
        let source = format!(
            "{WGSL_FILAMENT}\n{WGSL_FLUID_3D}\nconst GRID: u32 = {GRID}u;\n{}\n{}",
            include_str!("scene.wgsl"),
            include_str!("particles.wgsl")
        );
        let update = Compute::new(device, &source, ComputeOptions::new("Dust advection"));
        let update_group = BindGroup::create(
            device,
            &update.get_bind_group_layout(0),
            &[
                bind(0, scene),
                bind(9, &uniforms),
                bind(1, filaments.params()),
                bind(2, filaments.field()),
                bind(3, fluid.field()),
                bind(4, &state),
                bind(6, sources),
            ],
            "Dust advection",
        );

        let quad = Mesh::new(4).map_err(|e| e.to_string())?;
        let mut options = DrawOptions::new("Luminous dust", HDR);
        options.primitive.topology = wgpu::PrimitiveTopology::TriangleStrip;
        options.multisample.count = SAMPLES;
        options.depth_stencil = Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth24Plus,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        });
        let draw = Draw::new(device, &source, &quad, options);
        let draw_group = BindGroup::create(
            device,
            &draw.get_bind_group_layout(0),
            &[
                bind(9, &uniforms),
                bind(1, filaments.params()),
                bind(2, filaments.field()),
                bind(5, &state),
            ],
            "Dust drawing",
        );
        let [x, y, z] = VOLUME_MIN;
        let count = 255_000;
        Ok(Self {
            mouse: MouseFlow::default(),
            filaments,
            fluid,
            enabled: true,
            mouse_force: 12.0,
            brush_radius: 1.15,
            fluid_influence: 1.8,
            fluid_remaining: 0.0,
            reset_fluid: false,
            debug: false,
            params: Params {
                view_projection: [0.0; 16],
                emitter,
                volume: [x, y, z, VOLUME_SIZE],
                viewport: [1.0; 2],
                count,
                previous_count: 0,
                size: 1.71,
                brightness: 4.29,
                buoyancy: 0.55,
                fluid_influence: 0.0,
                filament_influence: 1.0,
                speed: 0.55,
                dt: 0.0,
                light_budget: light_budget(count),
                life_scale: 0.6,
                _padding: [0.0; 3],
            },
            uniforms,
            update,
            update_group,
            quad,
            draw,
            draw_group,
        })
    }

    pub fn set_particles(&mut self, json: &str) -> Result<(), String> {
        let ParticleSettings {
            count,
            size,
            brightness,
            speed,
            life_scale,
            filament_influence,
            updraft,
            strength,
            radius,
            buoyancy,
            debug,
        } = serde_json::from_str(json).map_err(|e| format!("Theater particles: {e}"))?;
        if !(10_000..=MAX_COUNT).contains(&count)
            || !(0.1..=4.0).contains(&size)
            || !(0.0..=5.0).contains(&brightness)
            || !(0.1..=1.0).contains(&speed)
            || !(0.1..=2.0).contains(&life_scale)
            || !(0.0..=3.0).contains(&filament_influence)
            || !(0.0..=1.5).contains(&updraft)
            || !(0.0..=6.0).contains(&strength)
            || !(0.08..=1.2).contains(&radius)
            || !(0.0..=2.0).contains(&buoyancy)
        {
            return Err("Invalid particle or vortex settings".into());
        }
        self.filaments
            .set_settings(vortex(updraft, strength, radius))?;
        self.params.count = count;
        self.params.size = size;
        self.params.brightness = brightness;
        self.params.light_budget = light_budget(count);
        self.params.speed = speed;
        self.params.life_scale = life_scale;
        self.params.filament_influence = filament_influence;
        self.params.buoyancy = buoyancy;
        self.debug = debug;
        Ok(())
    }

    pub fn set_fluid(
        &mut self,
        enabled: bool,
        force: f32,
        radius: f32,
        influence: f32,
        vorticity: f32,
    ) -> Result<(), String> {
        if !(0.0..=40.0).contains(&force)
            || !(0.2..=3.0).contains(&radius)
            || !(0.0..=5.0).contains(&influence)
        {
            return Err("Invalid fluid brush settings".into());
        }
        self.fluid.set_settings(solver(vorticity))?;
        if enabled != self.enabled {
            self.clear_fluid();
        }
        self.enabled = enabled;
        self.mouse_force = force;
        self.brush_radius = radius;
        self.fluid_influence = influence;
        Ok(())
    }

    pub fn clear_fluid(&mut self) {
        self.mouse.clear();
        self.reset_fluid = true;
        self.fluid_remaining = 0.0;
    }

    pub(crate) fn step(
        &mut self,
        device: &Device,
        encoder: &mut wgpu::CommandEncoder,
        dt: f32,
        view_projection: Mat4,
        viewport: [f32; 2],
    ) -> Result<(), String> {
        // Rings and dust share the speed setting. Mouse flow stays on the real-time clock.
        self.filaments
            .step(device, encoder, dt * self.params.speed)?;
        if self.reset_fluid {
            self.fluid.reset(encoder);
            self.reset_fluid = false;
        }
        let p = &mut self.params;
        if self.enabled
            && dt > 0.0
            && self.mouse.inject(
                &mut self.fluid,
                view_projection,
                Vec3::from_slice(&p.emitter.center),
                Vec3::from_array(p.emitter.normal),
                self.mouse_force,
                self.brush_radius,
            )?
        {
            self.fluid_remaining = 5.0;
        }
        // At 0.975 retention per 1/60 s the impulse is below 0.1% after five seconds.
        if self.fluid_remaining > 0.0 {
            self.fluid.step(device, encoder, dt, &[])?;
            self.fluid_remaining -= dt;
            if self.fluid_remaining <= 0.0 {
                self.fluid.reset(encoder);
            }
        }
        p.dt = dt;
        p.fluid_influence = if self.fluid_remaining > 0.0 {
            self.fluid_influence
        } else {
            0.0
        };
        p.view_projection = view_projection.to_cols_array();
        p.viewport = viewport;
        self.uniforms.write(device, &[*p], 0);
        self.update.run(
            encoder,
            Some(&self.update_group),
            [p.count.div_ceil(64), 1, 1],
            Some("Advect CRT dust"),
        );
        p.previous_count = p.count;
        Ok(())
    }

    pub(crate) fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let segments = if self.debug {
            self.filaments.rings() * self.filaments.vertices_per_ring()
        } else {
            0
        };
        self.draw_group.bind(pass, 0);
        self.draw
            .draw(pass, &self.quad, self.params.count + segments);
    }
}
