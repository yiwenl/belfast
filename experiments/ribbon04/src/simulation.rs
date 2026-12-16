use belfast::{
    filament::{FilamentSettings, FilamentSimulation, WGSL_FILAMENT},
    fluid3D::{FluidSimulation, FluidSplat, WGSL_FLUID_3D},
    BindGroup, Buffer, BufferUsage, Compute, ComputeOptions, Device, PerspectiveCamera,
};
use glam::{Mat4, Vec2, Vec3};

use crate::mouse::{cylinder_hit, MouseFlow, MouseFluidSettings, FLUID_CENTER};

pub const PARTICLE_COUNT: u32 = 4352;
pub const BILLBOARD_COUNT: u32 = 8192;
pub const MAX_BILLBOARD_COUNT: u32 = 65536;
pub const HISTORY_LENGTH: u32 = 800;
const HISTORY_WORKGROUP_SIZE: u32 = 128;
const FIELD_SIZE: [u32; 3] = [40, 64, 40];
const FLUID_SIZE: u32 = 64;

pub fn default_filament_settings() -> FilamentSettings {
    FilamentSettings {
        origin: [0.0, 0.1, 0.0],
        ring_radius: 1.65,
        core_radius: 0.24,
        updraft: 0.32,
        xz_drift: 0.14,
        strength: 1.9,
        circulation: 0.1,
        lifetime: 18.0,
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Particle {
    pub pos_size: [f32; 4],
    pub velocity: [f32; 4],
    pub color: [f32; 4],
}

pub fn seed_particles() -> Vec<Particle> {
    seed_particles_with_count(PARTICLE_COUNT)
}

fn seed_particles_with_count(count: u32) -> Vec<Particle> {
    seed_particles_with_offset(count, 0)
}

fn seed_particles_with_offset(count: u32, offset: u32) -> Vec<Particle> {
    (offset..offset + count)
        .map(|index| {
            let seed = index.wrapping_mul(31).wrapping_add(17);
            let radius = 2.4 * random01(seed).sqrt();
            let angle = std::f32::consts::TAU * random01(seed + 1);
            let shade = random01(seed + 3) * 0.08;
            Particle {
                pos_size: [
                    radius * angle.cos(),
                    0.0,
                    radius * angle.sin(),
                    0.005 + random01(seed + 2) * 0.015,
                ],
                velocity: [0.0; 4],
                // Keep one index-derived color sample for every vertex and particle respawn.
                color: [0.84 + shade, 0.78 + shade, 0.67 + shade, random01(seed + 4)],
            }
        })
        .collect()
}

fn random01(mut value: u32) -> f32 {
    value = (value ^ (value >> 16)).wrapping_mul(0x7feb352d);
    value = (value ^ (value >> 15)).wrapping_mul(0x846ca68b);
    value ^= value >> 16;
    (value >> 8) as f32 / 16_777_216.0
}

fn seed_history(particles: &[Particle]) -> Vec<[f32; 4]> {
    particles
        .iter()
        .flat_map(|p| {
            std::iter::repeat_n(
                [p.pos_size[0], p.pos_size[1], p.pos_size[2], p.velocity[3]],
                HISTORY_LENGTH as usize,
            )
        })
        .collect()
}

fn next_slot(slot: u32) -> u32 {
    (slot + 1) % HISTORY_LENGTH
}

fn shader_source() -> String {
    format!(
        "const FIELD_SIZE: vec3<u32> = vec3<u32>({}u, {}u, {}u);\nconst FLUID_SIZE: u32 = {FLUID_SIZE}u;\nconst HISTORY_WORKGROUP_SIZE: u32 = {HISTORY_WORKGROUP_SIZE}u;\n{WGSL_FILAMENT}\n{WGSL_FLUID_3D}\n{}",
        FIELD_SIZE[0],
        FIELD_SIZE[1],
        FIELD_SIZE[2],
        include_str!("simulation.wgsl")
    )
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    step: [f32; 4],
    counts: [u32; 4],
    volume: [f32; 4],
    billboard: [f32; 4],
}

pub struct Simulation {
    states: [Buffer; 2],
    history: Buffer,
    params: Buffer,
    field: Buffer,
    billboard_particles: Buffer,
    filaments: FilamentSimulation,
    filament_settings: FilamentSettings,
    fluid: FluidSimulation,
    mouse_fluid_settings: MouseFluidSettings,
    reset_fluid: bool,
    mouse_splats: Vec<FluidSplat>,
    field_step: Compute,
    field_binding: BindGroup,
    particle_step: Compute,
    particle_bindings: [BindGroup; 2],
    history_step: Compute,
    history_bindings: [BindGroup; 2],
    billboard_step: Compute,
    billboard_binding: BindGroup,
    current: usize,
    write_slot: u32,
    samples_written: u64,
    time: f32,
    speed: f32,
    particle_count: u32,
    billboard_count: u32,
    billboard_enabled: bool,
    billboard_speed: f32,
}

fn buffer_entry(binding: u32, buffer: &Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.gpu().as_entire_binding(),
    }
}

fn billboard_binding(
    device: &Device,
    compute: &Compute,
    params: &Buffer,
    filaments: &FilamentSimulation,
    field: &Buffer,
    fluid: &FluidSimulation,
    particles: &Buffer,
) -> BindGroup {
    BindGroup::create(
        device,
        &compute.get_bind_group_layout(0),
        &[
            buffer_entry(0, params),
            buffer_entry(1, filaments.params()),
            buffer_entry(2, filaments.field()),
            buffer_entry(3, field),
            buffer_entry(7, fluid.field()),
            buffer_entry(8, particles),
        ],
        "RibbonBillboardBinding",
    )
}

impl Simulation {
    pub fn new(device: &Device) -> Result<Self, String> {
        Self::with_particle_count(device, PARTICLE_COUNT)
    }

    fn with_particle_count(device: &Device, particle_count: u32) -> Result<Self, String> {
        if !(128..=8192).contains(&particle_count) {
            return Err("Particle count must be between 128 and 8192".into());
        }
        let limits = device.gpu().limits();
        let history_bytes = u64::from(particle_count * HISTORY_LENGTH) * 16;
        if history_bytes > limits.max_storage_buffer_binding_size
            || history_bytes > limits.max_buffer_size
            || (particle_count * HISTORY_LENGTH).div_ceil(HISTORY_WORKGROUP_SIZE)
                > limits.max_compute_workgroups_per_dimension
        {
            return Err("Ribbon history exceeds GPU storage or dispatch limits".into());
        }
        let particles = seed_particles_with_count(particle_count);
        let storage = BufferUsage::storage() | wgpu::BufferUsages::COPY_SRC;
        let states = std::array::from_fn(|_| {
            Buffer::from_data(device, &particles, storage, "RibbonParticles")
        });
        let history =
            Buffer::from_data(device, &seed_history(&particles), storage, "RibbonHistory");
        let billboard_particles = Buffer::from_data(
            device,
            &seed_particles_with_offset(BILLBOARD_COUNT, 100003),
            storage,
            "RibbonBillboardParticles",
        );
        let params = Buffer::create(
            device,
            std::mem::size_of::<Params>() as u64,
            BufferUsage::uniform(),
            "RibbonSimulationParams",
        );
        let field = Buffer::create(
            device,
            u64::from(FIELD_SIZE.iter().product::<u32>()) * 16,
            BufferUsage::storage(),
            "RibbonVelocityField",
        );
        let filaments = FilamentSimulation::new(device, 6, 12, default_filament_settings())?;
        let fluid = FluidSimulation::new(device, FLUID_SIZE, MouseFluidSettings::default().solver)?;
        let source = shader_source();
        let pipeline = |label, entry_point| {
            Compute::new(
                device,
                &source,
                ComputeOptions {
                    label,
                    layout: None,
                    entry_point,
                },
            )
        };
        let field_step = pipeline("RibbonField", "sample_field");
        let particle_step = pipeline("RibbonParticles", "update_particles");
        let history_step = pipeline("RibbonHistory", "update_history");
        let billboard_step = pipeline("RibbonBillboards", "update_billboards");
        let billboard_binding = billboard_binding(
            device,
            &billboard_step,
            &params,
            &filaments,
            &field,
            &fluid,
            &billboard_particles,
        );
        let field_binding = BindGroup::create(
            device,
            &field_step.get_bind_group_layout(0),
            &[
                buffer_entry(0, &params),
                buffer_entry(1, filaments.params()),
                buffer_entry(2, filaments.field()),
                buffer_entry(3, &field),
                buffer_entry(7, fluid.field()),
            ],
            "RibbonFieldBinding",
        );
        let particle_bindings = std::array::from_fn(|i| {
            BindGroup::create(
                device,
                &particle_step.get_bind_group_layout(0),
                &[
                    buffer_entry(0, &params),
                    buffer_entry(1, filaments.params()),
                    buffer_entry(2, filaments.field()),
                    buffer_entry(3, &field),
                    buffer_entry(4, &states[i]),
                    buffer_entry(5, &states[1 - i]),
                    buffer_entry(7, fluid.field()),
                ],
                "RibbonParticleBinding",
            )
        });
        let history_bindings = std::array::from_fn(|i| {
            BindGroup::create(
                device,
                &history_step.get_bind_group_layout(0),
                &[
                    buffer_entry(0, &params),
                    buffer_entry(1, filaments.params()),
                    buffer_entry(2, filaments.field()),
                    buffer_entry(3, &field),
                    buffer_entry(5, &states[i]),
                    buffer_entry(6, &history),
                    buffer_entry(7, fluid.field()),
                ],
                "RibbonHistoryBinding",
            )
        });
        Ok(Self {
            states,
            history,
            params,
            field,
            billboard_particles,
            filaments,
            filament_settings: default_filament_settings(),
            fluid,
            mouse_fluid_settings: MouseFluidSettings::default(),
            reset_fluid: false,
            mouse_splats: Vec::with_capacity(belfast::fluid3D::MAX_SPLATS),
            field_step,
            field_binding,
            particle_step,
            particle_bindings,
            history_step,
            history_bindings,
            billboard_step,
            billboard_binding,
            current: 0,
            write_slot: 0,
            samples_written: 0,
            time: 0.0,
            speed: 4.7,
            particle_count,
            billboard_count: BILLBOARD_COUNT,
            billboard_enabled: false,
            billboard_speed: 1.0,
        })
    }

    pub fn particle_count(&self) -> u32 {
        self.particle_count
    }

    pub fn set_particle_count(&mut self, device: &Device, count: u32) -> Result<(), String> {
        if !self.history.device().is_same(device) {
            return Err("Ribbon simulation device mismatch".into());
        }
        let mut simulation = Self::with_particle_count(device, count)?;
        simulation.set_filament_settings(self.filament_settings)?;
        simulation.set_mouse_fluid(self.mouse_fluid_settings)?;
        simulation.speed = self.speed;
        simulation.billboard_particles = self.billboard_particles.clone();
        simulation.billboard_count = self.billboard_count;
        simulation.billboard_enabled = self.billboard_enabled;
        simulation.billboard_speed = self.billboard_speed;
        simulation.billboard_binding = billboard_binding(
            device,
            &simulation.billboard_step,
            &simulation.params,
            &simulation.filaments,
            &simulation.field,
            &simulation.fluid,
            &simulation.billboard_particles,
        );
        *self = simulation;
        Ok(())
    }

    pub fn billboard_particles(&self) -> &Buffer {
        &self.billboard_particles
    }

    pub fn billboard_count(&self) -> u32 {
        self.billboard_count
    }

    pub fn set_billboards(
        &mut self,
        device: &Device,
        count: u32,
        enabled: bool,
        speed: f32,
    ) -> Result<(), String> {
        if !(128..=MAX_BILLBOARD_COUNT).contains(&count) {
            return Err(format!(
                "Billboard count must be between 128 and {MAX_BILLBOARD_COUNT}"
            ));
        }
        if !speed.is_finite() || !(0.0..=4.0).contains(&speed) {
            return Err("Billboard speed must be finite and between 0 and 4".into());
        }
        if !self.billboard_particles.device().is_same(device) {
            return Err("Billboard simulation device mismatch".into());
        }
        let limits = device.gpu().limits();
        let bytes = u64::from(count) * std::mem::size_of::<Particle>() as u64;
        if bytes > limits.max_storage_buffer_binding_size
            || bytes > limits.max_buffer_size
            || count.div_ceil(64) > limits.max_compute_workgroups_per_dimension
        {
            return Err("Billboard particles exceed GPU storage or dispatch limits".into());
        }
        if count != self.billboard_count {
            let particles = Buffer::from_data(
                device,
                &seed_particles_with_offset(count, 100003),
                BufferUsage::storage() | wgpu::BufferUsages::COPY_SRC,
                "RibbonBillboardParticles",
            );
            self.billboard_binding = billboard_binding(
                device,
                &self.billboard_step,
                &self.params,
                &self.filaments,
                &self.field,
                &self.fluid,
                &particles,
            );
            self.billboard_particles = particles;
            self.billboard_count = count;
        }
        self.billboard_enabled = enabled;
        self.billboard_speed = speed;
        Ok(())
    }

    pub fn set_speed(&mut self, speed: f32) -> Result<(), String> {
        if !(0.25..=8.0).contains(&speed) {
            return Err("Particle speed must be between 0.25 and 8".into());
        }
        self.speed = speed;
        Ok(())
    }

    pub fn filaments(&self) -> &FilamentSimulation {
        &self.filaments
    }

    pub fn set_filament_settings(&mut self, settings: FilamentSettings) -> Result<(), String> {
        self.filaments.set_settings(settings)?;
        self.filament_settings = settings;
        Ok(())
    }

    pub(crate) fn set_mouse_fluid(&mut self, settings: MouseFluidSettings) -> Result<(), String> {
        settings.validate()?;
        self.fluid.set_settings(settings.solver)?;
        if settings.enabled != self.mouse_fluid_settings.enabled
            || settings.volume_size != self.mouse_fluid_settings.volume_size
        {
            self.clear_fluid();
        }
        self.mouse_fluid_settings = settings;
        Ok(())
    }

    pub(crate) fn clear_fluid(&mut self) {
        self.reset_fluid = true;
        self.mouse_splats.clear();
    }

    pub(crate) fn center_hit(&self, camera: &PerspectiveCamera) -> Option<Vec3> {
        let inverse = Mat4::from_cols_array(&camera.view_projection_matrix()).inverse();
        cylinder_hit(
            &inverse,
            Vec2::ZERO,
            self.mouse_fluid_settings.hit_radius,
            self.mouse_fluid_settings.hit_height,
        )
    }

    pub(crate) fn prepare_mouse_input(
        &mut self,
        camera: &PerspectiveCamera,
        mouse: &mut MouseFlow,
    ) {
        let settings = self.mouse_fluid_settings;
        self.mouse_splats.clear();
        if settings.enabled {
            mouse.append_splats(camera, &settings, &mut self.mouse_splats);
        } else {
            mouse.clear();
        }
    }

    pub fn step(
        &mut self,
        device: &Device,
        encoder: &mut wgpu::CommandEncoder,
        dt: f32,
    ) -> Result<(), String> {
        if !dt.is_finite() || dt < 0.0 {
            return Err("Ribbon step needs finite nonnegative elapsed time".into());
        }
        if !self.history.device().is_same(device) {
            return Err("Ribbon simulation device mismatch".into());
        }
        let dt = dt.min(1.0 / 30.0);
        if self.reset_fluid {
            self.fluid.reset(encoder);
            self.reset_fluid = false;
        }
        if dt == 0.0 {
            return Ok(());
        }
        let slot = next_slot(self.write_slot);
        // Encoder-ordered uploads preserve parameters when several steps share one submission.
        let upload = Buffer::from_data(
            device,
            &[Params {
                step: [
                    dt,
                    self.time,
                    self.speed,
                    if self.mouse_fluid_settings.enabled {
                        self.mouse_fluid_settings.influence * 0.2
                    } else {
                        0.0
                    },
                ],
                counts: [
                    self.particle_count,
                    HISTORY_LENGTH,
                    slot,
                    if self.billboard_enabled {
                        self.billboard_count
                    } else {
                        0
                    },
                ],
                volume: [
                    FLUID_CENTER[0],
                    FLUID_CENTER[1],
                    FLUID_CENTER[2],
                    self.mouse_fluid_settings.volume_size,
                ],
                billboard: [self.billboard_speed, 0.0, 0.0, 0.0],
            }],
            wgpu::BufferUsages::COPY_SRC,
            "RibbonStepUpload",
        );
        encoder.copy_buffer_to_buffer(upload.gpu(), 0, self.params.gpu(), 0, self.params.size());
        if self.mouse_fluid_settings.enabled {
            for splat in &self.mouse_splats {
                self.fluid
                    .add_force(splat.position, splat.radius, splat.velocity)?;
            }
            self.fluid.step(device, encoder, dt, &[])?;
        }
        self.mouse_splats.clear();
        self.filaments.step(device, encoder, dt)?;
        self.field_step.run(
            encoder,
            Some(&self.field_binding),
            [FIELD_SIZE.iter().product::<u32>().div_ceil(64), 1, 1],
            Some("RibbonSampleField"),
        );
        if self.billboard_enabled {
            self.billboard_step.run(
                encoder,
                Some(&self.billboard_binding),
                [self.billboard_count.div_ceil(64), 1, 1],
                Some("RibbonBillboardUpdate"),
            );
        }
        self.particle_step.run(
            encoder,
            Some(&self.particle_bindings[self.current]),
            [self.particle_count.div_ceil(64), 1, 1],
            Some("RibbonParticleUpdate"),
        );
        self.current = 1 - self.current;
        self.history_step.run(
            encoder,
            Some(&self.history_bindings[self.current]),
            [
                (self.particle_count * HISTORY_LENGTH).div_ceil(HISTORY_WORKGROUP_SIZE),
                1,
                1,
            ],
            Some("RibbonHistoryAdvection"),
        );
        self.write_slot = slot;
        self.samples_written += 1;
        self.time += dt;
        Ok(())
    }

    /// Particle-major history; XYZ is position, W is the particle generation.
    pub fn history(&self) -> &Buffer {
        &self.history
    }

    /// Latest particle output; velocity.w is its integer generation encoded as f32.
    pub fn particles(&self) -> &Buffer {
        &self.states[self.current]
    }

    /// Newest history slot, including the step most recently encoded.
    pub fn write_slot(&self) -> u32 {
        self.write_slot
    }

    pub(crate) fn samples_written(&self) -> u64 {
        self.samples_written
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seeds_fill_the_xz_disk_with_finite_small_particles() {
        let particles = seed_particles();
        assert_eq!(particles.len(), PARTICLE_COUNT as usize);
        assert_eq!(std::mem::size_of::<Particle>(), 48);
        let mut outer = 0;
        for p in &particles {
            assert_eq!(p.pos_size[1], 0.0);
            let radius = p.pos_size[0].hypot(p.pos_size[2]);
            assert!(radius <= 2.4);
            outer += usize::from(radius > 1.2);
            assert!((0.005..=0.02).contains(&p.pos_size[3]));
            assert!(p
                .pos_size
                .iter()
                .chain(&p.velocity)
                .chain(&p.color)
                .all(|v| v.is_finite()));
            assert_eq!(p.velocity[3], 0.0);
        }
        assert!(outer > particles.len() / 2);
    }

    #[test]
    fn history_starts_at_each_head_and_cursor_wraps() {
        let particles = seed_particles();
        let history = seed_history(&particles);
        assert_eq!(history.len(), (PARTICLE_COUNT * HISTORY_LENGTH) as usize);
        for (index, p) in particles.iter().enumerate() {
            for slot in 0..HISTORY_LENGTH as usize {
                assert_eq!(
                    history[index * HISTORY_LENGTH as usize + slot],
                    [p.pos_size[0], 0.0, p.pos_size[2], 0.0]
                );
            }
        }
        assert_eq!(next_slot(0), 1);
        assert_eq!(next_slot(HISTORY_LENGTH - 1), 0);
    }

    #[test]
    fn simulation_shader_validates_all_compute_entries() {
        let source = shader_source();
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|error| panic!("{}", error.emit_to_string(&source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap();
        assert_eq!(module.entry_points.len(), 4);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn read_buffer<T: bytemuck::Pod>(device: &Device, source: &Buffer) -> Vec<T> {
        let staging = device.gpu().create_buffer(&wgpu::BufferDescriptor {
            label: Some("RibbonTestReadback"),
            size: source.size(),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.gpu().create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(source.gpu(), 0, &staging, 0, source.size());
        device.queue().submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        staging
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| tx.send(result).unwrap());
        device
            .gpu()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        rx.recv().unwrap().unwrap();
        let mapped = staging.slice(..).get_mapped_range().unwrap();
        bytemuck::cast_slice(&mapped).to_vec()
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    #[ignore = "requires a native GPU adapter"]
    fn gpu_advects_full_history_and_marks_respawn_discontinuities() {
        let device = pollster::block_on(Device::create_headless()).unwrap();
        let mut simulation = Simulation::new(&device).unwrap();
        let mut escaped = seed_particles()[0];
        escaped.pos_size[1] = 21.0; // Above the shader's 20-unit respawn ceiling.
        escaped.velocity[3] = 4.0;
        simulation.states[0].write(&device, &[escaped], 0);
        let mut encoder = device.gpu().create_command_encoder(&Default::default());
        assert!(simulation.step(&device, &mut encoder, f32::NAN).is_err());
        simulation.step(&device, &mut encoder, 0.0).unwrap();
        assert_eq!(simulation.samples_written(), 0);
        simulation.step(&device, &mut encoder, 1.0 / 60.0).unwrap();
        assert_eq!(simulation.samples_written(), 1);
        device.queue().submit([encoder.finish()]);
        let first = read_buffer::<Particle>(&device, simulation.particles());
        let history = read_buffer::<[f32; 4]>(&device, simulation.history());
        assert_eq!(first[0].pos_size[1], 0.0);
        assert_eq!(first[0].velocity[3], 5.0);
        assert_eq!(history[0][3], 0.0);
        assert_eq!(history[1][3], 5.0);
        assert_eq!(simulation.write_slot(), 1);
        assert!(history
            .iter()
            .enumerate()
            .any(|(index, p)| index % HISTORY_LENGTH as usize != 1 && p[1].abs() > 0.00001));
        let mut encoder = device.gpu().create_command_encoder(&Default::default());
        for _ in 0..3 {
            simulation.step(&device, &mut encoder, 1.0 / 60.0).unwrap();
        }
        device.queue().submit([encoder.finish()]);
        let particles = read_buffer::<Particle>(&device, simulation.particles());
        let history = read_buffer::<[f32; 4]>(&device, simulation.history());
        assert_eq!(simulation.write_slot(), 4);
        assert_eq!(simulation.samples_written(), 4);
        assert!(particles.iter().filter(|p| p.pos_size[1] > 0.0).count() > particles.len() / 2);
        for (index, p) in particles.iter().enumerate() {
            assert!(p.pos_size.iter().chain(&p.velocity).all(|v| v.is_finite()));
            assert!(p.pos_size[0].hypot(p.pos_size[2]) <= 4.0);
            assert!((-0.2..=7.0).contains(&p.pos_size[1]));
            assert_eq!(
                history[index * HISTORY_LENGTH as usize + 4],
                [p.pos_size[0], p.pos_size[1], p.pos_size[2], p.velocity[3]]
            );
        }
        assert!(history.iter().flatten().all(|v| v.is_finite()));

        let handles = [
            std::ptr::from_ref(simulation.states[0].gpu()),
            std::ptr::from_ref(simulation.states[1].gpu()),
            std::ptr::from_ref(simulation.history().gpu()),
        ];
        simulation
            .set_filament_settings(FilamentSettings {
                strength: 0.0,
                ..default_filament_settings()
            })
            .unwrap();
        assert_eq!(simulation.write_slot(), 4);
        assert_eq!(
            handles,
            [
                std::ptr::from_ref(simulation.states[0].gpu()),
                std::ptr::from_ref(simulation.states[1].gpu()),
                std::ptr::from_ref(simulation.history().gpu()),
            ]
        );
        let mut encoder = device.gpu().create_command_encoder(&Default::default());
        simulation.step(&device, &mut encoder, 1.0 / 60.0).unwrap();
        device.queue().submit([encoder.finish()]);
        let no_flow = read_buffer::<Particle>(&device, simulation.particles());
        let still_history = read_buffer::<[f32; 4]>(&device, simulation.history());
        let damping = (-2.4_f32 / 60.0).exp();
        for axis in 0..3 {
            let expected = particles[0].velocity[axis] * damping;
            assert!((no_flow[0].velocity[axis] - expected).abs() < 0.00001);
        }
        assert_eq!(no_flow[0].velocity[3], particles[0].velocity[3]);
        assert_eq!(simulation.write_slot(), 5);
        for (index, previous) in history.iter().enumerate() {
            if index % HISTORY_LENGTH as usize != 5 {
                assert_eq!(&still_history[index], previous);
            }
        }
    }
}
