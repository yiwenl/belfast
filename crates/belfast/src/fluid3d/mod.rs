//! Cubic 3D stable fluids with velocity, density and vorticity confinement.
//!
//! Coordinates and radii use a unit cube; velocity is UVW/second. `field()` is a
//! stable storage buffer of `vec4<f32>(velocity.xyz, density)`, indexed by
//! `x + size * (y + size * z)`. Encode `step` before consumers in the same stream.
//! Grid sampling clamps at the edges; this does not impose solid walls.
use crate::{BindGroup, Buffer, BufferUsage, Compute, ComputeOptions, Device};

pub const MAX_SPLATS: usize = 32;
pub const WGSL_FLUID_3D: &str = include_str!("sampling.wgsl");
const SHADER: &str = include_str!("solver.wgsl");

#[derive(Clone, Copy, Debug)]
pub struct FluidSettings {
    /// Retention per 1/60 second, in [0, 1].
    pub velocity_dissipation: f32,
    pub density_dissipation: f32,
    /// Retention of the previous pressure solution, applied once per step.
    pub pressure_dissipation: f32,
    pub pressure_iterations: u32,
    /// Swirl reinforcement, in [0, 30]. Zero disables the confinement force.
    pub vorticity: f32,
}

impl Default for FluidSettings {
    fn default() -> Self {
        Self {
            velocity_dissipation: 0.985,
            density_dissipation: 0.985,
            pressure_dissipation: 0.985,
            pressure_iterations: 20,
            vorticity: 6.0,
        }
    }
}

impl FluidSettings {
    pub fn validate(&self) -> Result<(), String> {
        if ![
            self.velocity_dissipation,
            self.density_dissipation,
            self.pressure_dissipation,
        ]
        .iter()
        .all(|x| x.is_finite() && (0.0..=1.0).contains(x))
            || !(1..=80).contains(&self.pressure_iterations)
            || !self.vorticity.is_finite()
            || !(0.0..=30.0).contains(&self.vorticity)
        {
            return Err(
                "Fluid3D retention must be 0..1, pressure iterations 1..80 and vorticity 0..30"
                    .into(),
            );
        }
        Ok(())
    }
}

/// A velocity/density impulse. Multiply acceleration by dt at the call site.
#[derive(Clone, Copy, Debug)]
pub struct FluidSplat {
    pub position: [f32; 3],
    pub velocity: [f32; 3],
    pub radius: f32,
    pub density: f32,
}

impl FluidSplat {
    fn validate(&self) -> bool {
        self.position
            .iter()
            .all(|x| x.is_finite() && (0.0..=1.0).contains(x))
            && self
                .velocity
                .iter()
                .all(|x| x.is_finite() && x.abs() <= 100.0)
            && self.radius.is_finite()
            && self.radius > 0.0
            && self.radius <= 1.0
            && self.density.is_finite()
            && (0.0..=10.0).contains(&self.density)
    }
}

pub struct FluidSimulation {
    device: Device,
    size: u32,
    settings: FluidSettings,
    // Stable output, advection scratch, confinement scratch: no final field copy.
    fields: [Buffer; 3],
    pressure: [Buffer; 2],
    pressure_read: usize,
    divergence: Buffer,
    curl: Buffer,
    params: Buffer,
    forces: Vec<FluidSplat>,
    advect: Compute,
    curl_pass: Compute,
    confine: Compute,
    divergence_pass: Compute,
    warm_pressure: Compute,
    jacobi: Compute,
    project: Compute,
    advect_group: BindGroup,
    curl_group: BindGroup,
    confine_group: BindGroup,
    divergence_group: BindGroup,
    warm_pressure_groups: [BindGroup; 2],
    jacobi_groups: [BindGroup; 2],
    project_groups: [BindGroup; 2],
}

impl FluidSimulation {
    pub fn new(device: &Device, size: u32, settings: FluidSettings) -> Result<Self, String> {
        settings.validate()?;
        let limits = device.gpu().limits();
        let cells = u64::from(size)
            .checked_pow(3)
            .ok_or("Fluid3D grid size overflows buffer addressing")?;
        let bytes = cells
            .checked_mul(16)
            .ok_or("Fluid3D grid size overflows buffer addressing")?;
        if size < 4
            || cells > u64::from(u32::MAX)
            || bytes > limits.max_storage_buffer_binding_size
            || bytes > limits.max_buffer_size
            || size.div_ceil(4) > limits.max_compute_workgroups_per_dimension
        {
            return Err(
                "Fluid3D grid must be at least 4 and fit the device storage/dispatch limits".into(),
            );
        }
        let storage = BufferUsage::storage() | wgpu::BufferUsages::COPY_SRC;
        let fields =
            std::array::from_fn(|_| Buffer::create(device, bytes, storage, "Fluid3DField"));
        let pressure =
            std::array::from_fn(|_| Buffer::create(device, cells * 4, storage, "Fluid3DPressure"));
        let divergence = Buffer::create(device, cells * 4, storage, "Fluid3DDivergence");
        let curl = Buffer::create(device, bytes, storage, "Fluid3DCurl");
        let params = Buffer::create(
            device,
            (32 + MAX_SPLATS * 32) as u64,
            BufferUsage::uniform(),
            "Fluid3DParams",
        );
        let pipeline = |entry_point| {
            Compute::new(
                device,
                SHADER,
                ComputeOptions {
                    label: entry_point,
                    layout: None,
                    entry_point,
                },
            )
        };
        let advect = pipeline("advect");
        let curl_pass = pipeline("curl_main");
        let confine = pipeline("confine");
        let divergence_pass = pipeline("divergence_main");
        let warm_pressure = pipeline("warm_pressure");
        let jacobi = pipeline("jacobi");
        let project = pipeline("project");
        let group = |pipeline: &Compute, buffers: &[(u32, &Buffer)]| {
            let entries: Vec<_> = buffers
                .iter()
                .map(|(binding, buffer)| wgpu::BindGroupEntry {
                    binding: *binding,
                    resource: buffer.gpu().as_entire_binding(),
                })
                .collect();
            BindGroup::create(
                device,
                &pipeline.get_bind_group_layout(0),
                &entries,
                "Fluid3DBinding",
            )
        };
        let advect_group = group(&advect, &[(0, &params), (1, &fields[0]), (2, &fields[1])]);
        let curl_group = group(&curl_pass, &[(0, &params), (1, &fields[1]), (6, &curl)]);
        let confine_group = group(
            &confine,
            &[(0, &params), (1, &fields[1]), (2, &fields[2]), (6, &curl)],
        );
        let divergence_group = group(
            &divergence_pass,
            &[(0, &params), (1, &fields[2]), (5, &divergence)],
        );
        let warm_pressure_groups = std::array::from_fn(|i| {
            group(
                &warm_pressure,
                &[(0, &params), (3, &pressure[i]), (4, &pressure[1 - i])],
            )
        });
        let jacobi_groups = std::array::from_fn(|i| {
            group(
                &jacobi,
                &[
                    (0, &params),
                    (3, &pressure[i]),
                    (4, &pressure[1 - i]),
                    (5, &divergence),
                ],
            )
        });
        let project_groups = std::array::from_fn(|i| {
            group(
                &project,
                &[
                    (0, &params),
                    (1, &fields[2]),
                    (2, &fields[0]),
                    (3, &pressure[i]),
                ],
            )
        });
        Ok(Self {
            device: device.clone(),
            size,
            settings,
            fields,
            pressure,
            pressure_read: 0,
            divergence,
            curl,
            params,
            forces: Vec::with_capacity(MAX_SPLATS),
            advect,
            curl_pass,
            confine,
            divergence_pass,
            warm_pressure,
            jacobi,
            project,
            advect_group,
            curl_group,
            confine_group,
            divergence_group,
            warm_pressure_groups,
            jacobi_groups,
            project_groups,
        })
    }

    pub fn size(&self) -> u32 {
        self.size
    }

    pub fn field(&self) -> &Buffer {
        &self.fields[0]
    }

    pub fn set_settings(&mut self, settings: FluidSettings) -> Result<(), String> {
        settings.validate()?;
        self.settings = settings;
        Ok(())
    }

    /// Queue a spherical velocity impulse for the next positive-time step.
    /// `strength` supplies both direction and magnitude, in UVW/second.
    pub fn add_force(
        &mut self,
        position: [f32; 3],
        radius: f32,
        strength: [f32; 3],
    ) -> Result<(), String> {
        let force = FluidSplat {
            position,
            velocity: strength,
            radius,
            density: 0.0,
        };
        if !force.validate() || self.forces.len() == MAX_SPLATS {
            return Err("Fluid3D force needs unit-cube position, radius (0,1], finite strength components within +/-100 and fewer than 32 queued forces".into());
        }
        self.forces.push(force);
        Ok(())
    }

    /// Encode one bounded step, consuming queued forces and supplied splats once.
    /// Errors and dt=0 preserve the queued forces. Multiple steps may share an encoder.
    pub fn step(
        &mut self,
        device: &Device,
        encoder: &mut wgpu::CommandEncoder,
        dt: f32,
        splats: &[FluidSplat],
    ) -> Result<(), String> {
        if !self.device.is_same(device) {
            return Err("Fluid3D device mismatch".into());
        }
        if !dt.is_finite()
            || !(0.0..=1.0 / 30.0).contains(&dt)
            || splats.len() > MAX_SPLATS.saturating_sub(self.forces.len())
            || !splats.iter().all(FluidSplat::validate)
        {
            return Err(
                "Fluid3D step needs dt 0..1/30 and at most 32 finite, bounded forces plus splats"
                    .into(),
            );
        }
        if dt == 0.0 {
            return Ok(());
        }
        let mut data = [0.0f32; 8 + MAX_SPLATS * 8];
        data[..8].copy_from_slice(&[
            self.size as f32,
            dt,
            self.settings.velocity_dissipation.powf(dt * 60.0),
            self.settings.density_dissipation.powf(dt * 60.0),
            (self.forces.len() + splats.len()) as f32,
            self.settings.pressure_dissipation.powf(dt * 60.0),
            self.settings.vorticity,
            0.0,
        ]);
        for (i, splat) in self.forces.iter().chain(splats).enumerate() {
            data[8 + i * 8..16 + i * 8].copy_from_slice(&[
                splat.position[0],
                splat.position[1],
                splat.position[2],
                splat.radius,
                splat.velocity[0],
                splat.velocity[1],
                splat.velocity[2],
                splat.density,
            ]);
        }
        // Encoder ordering keeps several steps in one submission independent.
        let upload = Buffer::from_data(
            device,
            &data,
            wgpu::BufferUsages::COPY_SRC,
            "Fluid3DStepUpload",
        );
        encoder.copy_buffer_to_buffer(upload.gpu(), 0, self.params.gpu(), 0, self.params.size());
        let groups = [self.size.div_ceil(4); 3];
        self.advect.run(
            encoder,
            Some(&self.advect_group),
            groups,
            Some("Fluid3DAdvection"),
        );
        self.curl_pass
            .run(encoder, Some(&self.curl_group), groups, Some("Fluid3DCurl"));
        self.confine.run(
            encoder,
            Some(&self.confine_group),
            groups,
            Some("Fluid3DConfinement"),
        );
        self.divergence_pass.run(
            encoder,
            Some(&self.divergence_group),
            groups,
            Some("Fluid3DDivergence"),
        );
        self.warm_pressure.run(
            encoder,
            Some(&self.warm_pressure_groups[self.pressure_read]),
            groups,
            Some("Fluid3DPressureRetention"),
        );
        self.pressure_read = 1 - self.pressure_read;
        for _ in 0..self.settings.pressure_iterations {
            self.jacobi.run(
                encoder,
                Some(&self.jacobi_groups[self.pressure_read]),
                groups,
                Some("Fluid3DPressure"),
            );
            self.pressure_read = 1 - self.pressure_read;
        }
        self.project.run(
            encoder,
            Some(&self.project_groups[self.pressure_read]),
            groups,
            Some("Fluid3DProjection"),
        );
        self.forces.clear();
        Ok(())
    }

    pub fn reset(&mut self, encoder: &mut wgpu::CommandEncoder) {
        for buffer in self
            .fields
            .iter()
            .chain(self.pressure.iter())
            .chain([&self.divergence, &self.curl])
        {
            encoder.clear_buffer(buffer.gpu(), 0, None);
        }
        self.pressure_read = 0;
        self.forces.clear();
    }
}
