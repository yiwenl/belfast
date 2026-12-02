struct Particle {
    pos_size: vec4<f32>,
    velocity: vec4<f32>,
    color: vec4<f32>,
};
struct SimulationParams {
    step: vec4<f32>, // dt, previous time, particle/trail speed, mouse fluid influence
    counts: vec4<u32>, // particle count, history length, newest slot, padding
    plane_origin: vec4<f32>, // xyz center, w full side length
    plane_right: vec4<f32>,
    plane_up: vec4<f32>,
};
@group(0) @binding(0) var<uniform> simulation: SimulationParams;
@group(0) @binding(1) var<uniform> filament_params: FilamentParams;
@group(0) @binding(2) var<storage, read> filament_vertices: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> velocity_field: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> particles_in: array<Particle>;
@group(0) @binding(5) var<storage, read_write> particles_out: array<Particle>;
@group(0) @binding(6) var<storage, read_write> history: array<vec4<f32>>;
@group(0) @binding(7) var<storage, read> fluid_field: array<vec4<f32>>;

const FIELD_MIN = vec3<f32>(-8.0, -0.5, -8.0);
const FIELD_MAX = vec3<f32>(8.0, 20.0, 8.0);

fn field_index(cell: vec3<u32>) -> u32 {
    return cell.x + FIELD_SIZE.x * (cell.y + FIELD_SIZE.y * cell.z);
}

fn mouse_flow_at(position: vec3<f32>) -> vec3<f32> {
    if (simulation.step.w == 0.0) { return vec3(0.0); }
    let local = position - simulation.plane_origin.xyz;
    let uv = vec2(dot(local, simulation.plane_right.xyz), dot(local, simulation.plane_up.xyz))
        / simulation.plane_origin.w + vec2(0.5);
    // This is a finite interaction plane; do not repeat the brush outside it.
    if (any(uv < vec2(0.0)) || any(uv > vec2(1.0))) { return vec3(0.0); }
    let p = clamp(uv * f32(FLUID_SIZE) - vec2(0.5), vec2(0.0), vec2(f32(FLUID_SIZE - 1u)));
    let lo = vec2<u32>(floor(p));
    let hi = min(lo + 1u, vec2(FLUID_SIZE - 1u));
    let f = fract(p);
    let a = mix(fluid_field[lo.x + lo.y * FLUID_SIZE].xy,
        fluid_field[hi.x + lo.y * FLUID_SIZE].xy, f.x);
    let b = mix(fluid_field[lo.x + hi.y * FLUID_SIZE].xy,
        fluid_field[hi.x + hi.y * FLUID_SIZE].xy, f.x);
    let velocity = mix(a, b, f.y);
    let edge = smoothstep(0.0, 0.05, min(min(uv.x, uv.y), min(1.0 - uv.x, 1.0 - uv.y)));
    // Belfast fluid stores UV/second; convert the velocity back into world space.
    return (simulation.plane_right.xyz * velocity.x + simulation.plane_up.xyz * velocity.y)
        * (simulation.plane_origin.w * simulation.step.w * edge);
}

@compute @workgroup_size(64)
fn sample_field(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= FIELD_SIZE.x * FIELD_SIZE.y * FIELD_SIZE.z) { return; }
    let cell = vec3<u32>(id.x % FIELD_SIZE.x, (id.x / FIELD_SIZE.x) % FIELD_SIZE.y,
        id.x / (FIELD_SIZE.x * FIELD_SIZE.y));
    let position = mix(FIELD_MIN, FIELD_MAX, vec3<f32>(cell) / vec3<f32>(FIELD_SIZE - 1u));
    velocity_field[id.x] = vec4<f32>(filament_velocity(position) + mouse_flow_at(position), 0.0);
}

fn flow_at(position: vec3<f32>) -> vec3<f32> {
    // The grid caches the flow; its edges must not become physical walls.
    if (any(position < FIELD_MIN) || any(position > FIELD_MAX)) {
        return filament_velocity(position) + mouse_flow_at(position);
    }
    let p = clamp((position - FIELD_MIN) / (FIELD_MAX - FIELD_MIN), vec3(0.0), vec3(1.0))
        * vec3<f32>(FIELD_SIZE - 1u);
    let lo = min(vec3<u32>(floor(p)), FIELD_SIZE - 2u);
    let hi = lo + 1u;
    let f = p - vec3<f32>(lo);
    let a = mix(velocity_field[field_index(lo)].xyz,
        velocity_field[field_index(vec3(hi.x, lo.y, lo.z))].xyz, f.x);
    let b = mix(velocity_field[field_index(vec3(lo.x, hi.y, lo.z))].xyz,
        velocity_field[field_index(vec3(hi.x, hi.y, lo.z))].xyz, f.x);
    let c = mix(velocity_field[field_index(vec3(lo.x, lo.y, hi.z))].xyz,
        velocity_field[field_index(vec3(hi.x, lo.y, hi.z))].xyz, f.x);
    let d = mix(velocity_field[field_index(vec3(lo.x, hi.y, hi.z))].xyz,
        velocity_field[field_index(hi)].xyz, f.x);
    return mix(mix(a, b, f.y), mix(c, d, f.y), f.z);
}

fn spawn_position(seed: u32) -> vec3<f32> {
    let radius = 2.4 * sqrt(filament_random01(seed));
    let angle = 6.28318530718 * filament_random01(seed + 1u);
    return vec3(cos(angle) * radius, 0.0, sin(angle) * radius);
}

@compute @workgroup_size(64)
fn update_particles(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= simulation.counts.x) { return; }
    var particle = particles_in[id.x];
    let dt = simulation.step.x;
    let target_velocity = flow_at(particle.pos_size.xyz) * simulation.step.z;
    let velocity = filament_limit_velocity(mix(particle.velocity.xyz, target_velocity, 1.0 - exp(-2.4 * dt)), 0.85 * simulation.step.z);
    let position = particle.pos_size.xyz + (particle.velocity.xyz + velocity) * (dt * 0.5);
    let lifetime = 16.0 + 8.0 * filament_random01(id.x + 401u);
    let phase = filament_random01(id.x + 907u) * lifetime;
    let previous_cycle = floor((simulation.step.y + phase) / lifetime);
    let cycle = floor((simulation.step.y + dt + phase) / lifetime);
    if (cycle > previous_cycle || length(position.xz) > FIELD_MAX.x || position.y > FIELD_MAX.y || position.y < -0.2) {
        let generation = particle.velocity.w + 1.0;
        let seed = filament_hash_u32(id.x + u32(generation) * 7919u);
        particle.pos_size = vec4(spawn_position(seed), particle.pos_size.w);
        particle.velocity = vec4(0.0, 0.0, 0.0, generation);
    } else {
        particle.pos_size = vec4(position, particle.pos_size.w);
        particle.velocity = vec4(velocity, particle.velocity.w);
    }
    particles_out[id.x] = particle;
}

@compute @workgroup_size(64)
fn update_history(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= simulation.counts.x * simulation.counts.y) { return; }
    let particle_index = id.x / simulation.counts.y;
    let slot = id.x % simulation.counts.y;
    if (slot == simulation.counts.z) {
        let particle = particles_out[particle_index];
        history[id.x] = vec4(particle.pos_size.xyz, particle.velocity.w);
        return;
    }
    let previous = history[id.x];
    // Each old node samples its own position, so the whole trail keeps deforming.
    let position = previous.xyz + flow_at(previous.xyz) * (simulation.step.x * simulation.step.z * 0.65);
    history[id.x] = vec4(position, previous.w);
}
