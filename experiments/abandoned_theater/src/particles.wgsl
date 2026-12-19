struct Emitter {
    center: vec4f,
    right: vec4f, // w = half width
    up: vec4f,    // w = half height
    normal: vec4f,
}

struct Params {
    view_projection: mat4x4f,
    emitter: Emitter,
    volume: vec4f, // world minimum and side length
    viewport: vec2f,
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
}

struct Particle {
    position: vec3f,
    age: f32,
    velocity: vec3f,
    lifetime: f32,
}

@group(0) @binding(9) var<uniform> params: Params;
@group(0) @binding(1) var<uniform> filament_params: FilamentParams;
@group(0) @binding(2) var<storage, read> filament_vertices: array<vec4f>;
@group(0) @binding(3) var<storage, read> fluid3d_field: array<vec4f>;
// The compute and vertex stages see the same particle pool with different access modes.
@group(0) @binding(4) var<storage, read_write> pool: array<Particle>;
@group(0) @binding(5) var<storage, read> dust: array<Particle>;

struct LightBin {
    x: atomic<u32>, y: atomic<u32>, z: atomic<u32>, weight: atomic<u32>,
}

struct LightSources {
    // The first four words are the GPU draw_indirect command.
    vertices: u32, count: atomic<u32>, first_vertex: u32, first_instance: u32,
    keys: array<u32, BIN_COUNT>,
    sums: array<LightBin>,
}
@group(0) @binding(6) var<storage, read_write> sources: LightSources;

fn grain_weight(p: Particle, grain: f32) -> f32 {
    let fade = smoothstep(0.0, 0.06, p.age) * (1.0 - smoothstep(0.48, 1.0, p.age / p.lifetime));
    let d = p.position - params.emitter.center.xyz;
    return params.light_budget * (0.026 + 1.5 * pow(grain, 9.0)) * fade / (1.0 + 0.19 * dot(d, d));
}

// Sum energy and its first moment in each occupied cell to splat one light at its centroid.
fn deposit(p: Particle, index: u32) {
    let uvw = (p.position - LIGHT_MIN) / LIGHT_EXTENT;
    if any(uvw < vec3f(0.0)) || any(uvw >= vec3f(1.0)) { return; }
    let grid = uvw * vec3f(BINS);
    let bin = vec3u(grid);
    let key = bin.x + BINS.x * (bin.y + BINS.y * bin.z);
    // At 4096 units per energy the shared 100k brightness budget fits in a u32.
    let energy = params.brightness * grain_weight(p, filament_random01(index + 13u));
    let weight = u32(round(energy * 4096.0));
    if weight == 0u { return; }
    let moment = vec3u(round(fract(grid) * f32(weight)));
    if atomicAdd(&sources.sums[key].weight, weight) == 0u {
        let slot = atomicAdd(&sources.count, 1u);
        sources.keys[slot] = key;
    }
    atomicAdd(&sources.sums[key].x, moment.x);
    atomicAdd(&sources.sums[key].y, moment.y);
    atomicAdd(&sources.sums[key].z, moment.z);
}

fn emitter_rot() -> mat3x3f {
    let e = params.emitter;
    return mat3x3f(e.right.xyz, e.normal.xyz, e.up.xyz);
}

// Decay each ring's pull on dust without weakening the rings' own advection.
fn dust_filament_velocity(local: vec3f) -> vec3f {
    let stride = filament_params.counts.y;
    var velocity = vec3f(0.0);
    for (var ring = 0u; ring < filament_params.counts.x; ring++) {
        let base = ring * stride;
        let age = filament_vertices[base].w / filament_params.step.w;
        let weight = smoothstep(0.0, 0.05, age) * (1.0 - smoothstep(0.05, 1.0, age));
        var previous = filament_vertices[base + stride - 1u].xyz;
        var induced = vec3f(0.0);
        for (var i = 0u; i < stride; i++) {
            let point = filament_vertices[base + i].xyz;
            induced += filament_segment_velocity(previous, point, local);
            previous = point;
        }
        velocity += induced * weight;
    }
    return filament_limit_velocity(velocity * filament_params.motion.w * filament_params.step.z, 0.6);
}

fn emit(seed: u32) -> Particle {
    let e = params.emitter;
    let uv = 2.0 * vec2f(filament_random01(seed), filament_random01(seed + 1u)) - 1.0;
    let point = e.center.xyz + e.right.xyz * (uv.x * e.right.w) + e.up.xyz * (uv.y * e.up.w);
    let speed = (0.9 + 0.5 * filament_random01(seed + 2u)) * params.speed;
    let lifetime = 5.0 + 3.0 * filament_random01(seed + 3u);
    return Particle(point + e.normal.xyz * 0.005, 0.0, e.normal.xyz * speed, lifetime);
}

@compute @workgroup_size(64)
fn cs_main(@builtin(global_invocation_id) id: vec3u) {
    let i = id.x;
    if i >= params.count { return; }
    let seed = filament_hash_u32(i + 11u);
    var p = pool[i];
    if i >= params.previous_count {
        // Stagger the first births, including newly enabled slots after a count change.
        p = emit(seed);
        p.age = -p.lifetime * filament_random01(seed + 4u);
    }
    // Scale the clock so live edits preserve each particle's phase, including delayed births.
    p.age += filament_params.step.x / params.life_scale;
    if p.age < 0.0 {
        pool[i] = p;
        return;
    }
    if p.age >= p.lifetime {
        pool[i] = emit(seed ^ bitcast<u32>(filament_params.step.y));
        return;
    }

    let e = params.emitter;
    let t = p.age / p.lifetime;
    let drive = (0.18 + filament_params.motion.y) * (1.0 - smoothstep(0.15, 0.84, t));
    let lift = params.buoyancy * smoothstep(0.15, 0.85, t);
    var wind = e.normal.xyz * drive + vec3f(0.0, lift, 0.0);
    if params.filament_influence > 0.0 {
        let rot = emitter_rot();
        let local = transpose(rot) * (p.position - e.center.xyz);
        wind += rot * dust_filament_velocity(local) * params.filament_influence;
    }
    wind *= params.speed;
    if params.fluid_influence > 0.0 {
        let uvw = (p.position - params.volume.xyz) / params.volume.w;
        let flow = fluid3d_sample(uvw, GRID).xyz * params.volume.w * params.fluid_influence;
        wind += filament_limit_velocity(flow, 4.0);
    }
    // Preserve the launch direction as the dust leaves the glass.
    let response = 1.0 - exp(-params.dt * (5.0 + 4.0 * filament_random01(seed + 5u)));
    p.velocity = mix(p.velocity, wind, response * smoothstep(0.0, 0.13, p.age));
    p.position += p.velocity * params.dt;
    pool[i] = p;
    if scene.volume.y > 0.0 { deposit(p, i); }
}

struct Billboard {
    @builtin(position) clip: vec4f,
    @location(0) @interpolate(linear, sample) uv: vec2f,
    @location(1) @interpolate(flat) brightness: f32,
}

fn project_ring(index: u32) -> vec4f {
    let world = params.emitter.center.xyz + emitter_rot() * filament_vertices[index].xyz;
    return params.view_projection * vec4f(world, 1.0);
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> Billboard {
    let corner = vec2f(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    // Debug instances turn consecutive filament vertices into one-pixel segments.
    if index >= params.count {
        let i = index - params.count;
        let stride = filament_params.counts.y;
        let a = project_ring(i);
        let b = project_ring((i / stride) * stride + (i + 1u) % stride);
        let d = (b.xy * a.w - a.xy * b.w) * params.viewport;
        let side = vec2f(-d.y, d.x) / max(length(d), 0.0001);
        let end = select(a, b, corner.x > 0.0);
        let offset = side * corner.y * 1.6 * end.w / params.viewport;
        return Billboard(end + vec4f(offset, 0.0, 0.0), vec2f(0.0), 2.0);
    }

    let p = dust[index];
    let clip = params.view_projection * vec4f(p.position, 1.0);
    if p.age <= 0.0 || clip.w <= 0.0 || params.brightness <= 0.0 {
        return Billboard(vec4f(0.0, 0.0, -1.0, 1.0), vec2f(0.0), 0.0);
    }
    let grain = filament_random01(index + 13u);
    let vp = params.view_projection;
    let focal = length(vec3f(vp[0].x, vp[1].x, vp[2].x)) * params.viewport.x * 0.5;
    // Shrink the solid disc as it dissipates, keeping its entire face the same white.
    let radius = clamp((0.005 + 0.006 * grain) * focal / clip.w, 1.1, 4.0)
                 * params.size * sqrt(0.2 * grain_weight(p, grain));
    let offset = corner * 2.0 * radius * clip.w / params.viewport;
    return Billboard(clip + vec4f(offset, 0.0, 0.0), corner, params.brightness);
}

@fragment
fn fs_main(in: Billboard) -> @location(0) vec4f {
    if dot(in.uv, in.uv) > 1.0 { discard; }
    return vec4f(vec3f(in.brightness), 1.0);
}
