# 3D fluid

`belfast::fluid3D` provides a cubic GPU stable-fluid solver for particle and trail advection. It follows `belfast::fluid`: simulation settings, a stable field buffer, encoder-ordered steps and explicit reset. It does not own input, particles or rendering.

```rust
use belfast::fluid3D::{FluidSettings, FluidSimulation};

let mut fluid = FluidSimulation::new(&device, 64, FluidSettings::default())?;
// Queue an impulse: position, spherical radius, velocity change (direction × strength).
fluid.add_force([0.5, 0.5, 0.5], 0.08, [0.02, 0.01, 0.0])?;
let mut encoder = device.gpu().create_command_encoder(&Default::default());
fluid.step(&device, &mut encoder, 1.0 / 60.0, &[])?;
// Encode consumers of fluid.field() here, then submit the encoder.
```

## Coordinates and forces

- Position is normalized `[0,1]³`, radius is in unit-cube coordinates and velocity is UVW/second. For a world-space cube of side `L`, map position with `(world - minimum) / L`, radius with `world_radius / L`, and velocity with `world_velocity / L`. Multiply sampled velocity by `L` to get world units/second.
- `add_force(position, radius, strength)` is the Rust equivalent of `addForce(position, radius, strength)`. Its vector strength supplies direction and magnitude. It queues a **velocity impulse**, not acceleration: multiply continuous acceleration by `dt` before calling. Pointer displacement can be used directly, multiplied by an interaction gain.
- `FluidSplat` has 3D `position` and `velocity`, scalar `radius`, and `density`. Pass these to `step` for density injection, or use queued forces for velocity alone. Both use a spherical cubic falloff `(1 - distance/radius)³` inside the brush.
- At most 32 queued forces and supplied splats combined may be applied in a step. Invalid inputs return an error before encoding. A successful positive-time step consumes queued forces once; `dt=0` and validation errors preserve the queue. Supplied splats are borrowed, not queued. `reset` clears queued forces and GPU fields.
- Velocity impulse components must be finite and within ±100; radius must be finite in `(0,1]`; density impulse must be finite in `[0,10]`. Solver velocity components are limited to ±20 and density to `[0,2]`.

## Settings and sampling

`FluidSettings` retains the 2D names `velocity_dissipation`, `density_dissipation`, `pressure_dissipation` and `pressure_iterations`. Retentions are per 1/60 second and default to `0.985`; pressure iterations default to `20` (range 1–80). `vorticity` defaults to `6` (range 0–30), reinforcing small swirls as in the `Sketches/experiments/webgpu_particles` reference.

The field is `size³` consecutive `vec4<f32>(vx, vy, vz, density)` cells at `x + size * (y + size * z)`. `field()` keeps the same buffer identity through steps, settings changes and reset. Grid size is fixed at construction, must be at least four, and must fit device buffer and dispatch limits.

Concatenate `WGSL_FLUID_3D` with your consumer shader and supply the storage binding:

```wgsl
@group(0) @binding(7) var<storage, read> fluid3d_field: array<vec4<f32>>;
// fluid3d_sample(uvw, 64u).xyz is trilinearly interpolated velocity in UVW/second.
```

The helper returns zero outside `[0,1]³` and clamps interpolation to edge cells inside. The caller chooses its world-space volume and can fade near the edges. Moving or rotating a camera need not move the volume.

## Solver and limits

Each step performs semi-Lagrangian advection and force injection, curl and vorticity confinement, divergence, pressure warm-start retention, six-neighbor Jacobi iterations, and pressure projection. Independent pressure parity supports odd/even iteration counts and repeated steps in one encoder. Time steps must be finite in `0..=1/30` seconds. Uploads are encoder-ordered, bind groups are created once, and there is no CPU field readback.

This is a visual, approximately incompressible, inviscid 3D solver. Clamp-to-edge sampling follows the reference; it does not implement solid boundaries, obstacles, free liquid surfaces or a viscosity diffusion solve. Collocated finite differences, finite pressure iterations and semi-Lagrangian smoothing limit accuracy. Vorticity confinement restores some lost swirl detail; it does not provide a turbulence model. There is no ambient noise, upward force or particle bounding behavior in the module.

Three velocity/density buffers avoid copying the final field, alongside curl, divergence and two pressure buffers: about 19 MiB total at `64³`, plus a small uniform. Doubling each axis multiplies cell storage and work per pass by eight.
