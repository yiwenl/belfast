struct SceneUniform {
    view_projection: mat4x4<f32>,
    light_projection: mat4x4<f32>,
    counts: vec4<u32>, // particles, history length, newest slot, visible length
    light: vec4<f32>,
    trail: vec4<f32>, // radius scale, shadow strength, background color index, shuffle offset
    palette: array<vec4<f32>, 4>,
    color_cdf: vec4<f32>,
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    billboard: vec4<f32>, // radius in world units, receive PCF shadow, unused, unused
    materials: vec4<f32>, // pattern ratio, axial scale, newest node's mirrored-repeat phase, unused
};
struct Particle {
    pos_size: vec4<f32>,
    velocity: vec4<f32>,
    color: vec4<f32>,
};
@group(0) @binding(0) var<uniform> scene: SceneUniform;
@group(1) @binding(0) var<storage, read> history: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read> seeds: array<Particle>;
@group(2) @binding(0) var shadow_map: texture_depth_2d;
@group(2) @binding(1) var shadow_sampler: sampler_comparison;
@group(2) @binding(2) var pattern_atlas: texture_2d<f32>;
@group(2) @binding(3) var pattern_sampler: sampler;

struct VoxelRenderParams {
    counts: vec4<u32>,
    min_cell: vec4<f32>,
    dimensions: vec4<u32>,
    effect: vec4<f32>,
};
@group(3) @binding(0) var<uniform> voxel_render: VoxelRenderParams;
@group(3) @binding(1) var voxel_visibility_map: texture_3d<f32>;
@group(3) @binding(2) var voxel_visibility_sampler: sampler;

fn voxel_sample(world: vec3<f32>) -> vec2<f32> {
    let extent = vec3<f32>(voxel_render.dimensions.xyz) * voxel_render.min_cell.w;
    let relative = world - voxel_render.min_cell.xyz;
    if (any(relative < vec3(0.0)) || any(relative >= extent)) { return vec2(1.0, 0.0); }
    let visibility = textureSampleLevel(voxel_visibility_map, voxel_visibility_sampler,
        relative / extent, 0.0).r;
    let edge = min(relative, extent - relative);
    let fade = smoothstep(0.0, 2.0, min(edge.x, min(edge.y, edge.z)));
    return vec2(visibility, fade);
}
fn voxel_visibility(world: vec3<f32>) -> f32 {
    if (voxel_render.effect.x <= 0.0) { return 1.0; }
    let sample = voxel_sample(world);
    return mix(1.0, pow(clamp(sample.x, 0.12, 1.0), voxel_render.effect.x), sample.y);
}

struct Vertex {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) world: vec3<f32>,
    @location(2) @interpolate(flat) color: vec3<f32>,
    @location(3) @interpolate(flat) skip: u32,
    @location(4) @interpolate(flat) particle: u32,
    @location(5) surface_uv: vec2<f32>,
};
fn node(particle: u32, age: u32) -> vec4<f32> {
    let slot = (scene.counts.z + scene.counts.y + 1u - scene.counts.w + age) % scene.counts.y;
    return history[particle * scene.counts.y + slot];
}
fn safe_normalize(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    return select(fallback, v * inverseSqrt(max(dot(v, v), 1e-12)), dot(v,v) > 1e-12);
}
fn particle_color(seed: Particle) -> vec3<f32> {
    let shade = seed.color.r - 0.84;
    let sample = fract(seed.color.a + scene.trail.w);
    let color_index = u32(sample >= scene.color_cdf.x)
        + u32(sample >= scene.color_cdf.y) + u32(sample >= scene.color_cdf.z);
    return scene.palette[color_index].rgb + vec3(shade);
}
fn trail_vertex(vertex: u32, particle: u32) -> Vertex {
    let segment = vertex / 8u;
    let next_node = (vertex % 8u) / 4u;
    let side = vertex % 4u;
    let a = node(particle, segment);
    let b = node(particle, segment + 1u);
    let c = node(particle, segment + 2u);
    var out: Vertex;
    out.skip = select(0u, 1u, a.w != b.w || b.w != c.w || distance(a.xyz,b.xyz) > 0.5);
    if (out.skip != 0u) {
        // Skip entire segments before rasterization, including their shadow geometry.
        out.position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    let current = select(a.xyz, b.xyz, next_node == 1u);
    let tangent = safe_normalize(select(b.xyz-a.xyz, c.xyz-b.xyz, next_node == 1u), vec3<f32>(0.,1.,0.));
    let helper = select(vec3<f32>(0.,1.,0.), vec3<f32>(1.,0.,0.), abs(tangent.y) > 0.92);
    let normal = safe_normalize(cross(tangent, helper), vec3<f32>(0.,0.,1.));
    let binormal = cross(normal, tangent);
    let angle = f32(side) * 2.0943951;
    let ring_normal = normal * cos(angle) + binormal * sin(angle);
    let world = current + ring_normal * seeds[particle].pos_size.w * scene.trail.x;
    out.world = world;
    out.position = scene.view_projection * vec4<f32>(world, 1.);
    out.normal = ring_normal;
    out.color = particle_color(seeds[particle]);
    out.particle = particle;
    let age = scene.counts.w - 1u - (segment + next_node);
    // Anchor to each history sample; the duplicated side closes a full mirrored period.
    out.surface_uv = vec2(f32(side) * (2.0 / 3.0),
        scene.materials.z - f32(age) / (32.0 * scene.materials.y));
    return out;
}
@vertex fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) particle: u32) -> Vertex {
    return trail_vertex(vertex, particle);
}
@vertex fn vs_shadow(@builtin(vertex_index) vertex: u32, @builtin(instance_index) particle: u32) -> Vertex {
    var out = trail_vertex(vertex, particle);
    if (out.skip == 0u) {
        out.position = scene.light_projection * vec4<f32>(out.world,1.);
    }
    return out;
}
@fragment fn fs_shadow(in: Vertex) {
    if (in.skip != 0u) { discard; }
}
fn visibility(world: vec3<f32>) -> f32 {
    // Half the map resolution preserves ribbon02's two-texel PCF tap spacing.
    return sampleShadowPcf3x3(shadow_map, shadow_sampler, scene.light_projection * vec4<f32>(world,1.), 1024., 0.0015);
}
// circles08's material hash keeps each whole trail stable as the ratio changes.
fn material_hash(value: u32) -> u32 {
    var h = value;
    h = (h ^ (h >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return h ^ (h >> 16u);
}
fn trail_color(in: Vertex) -> vec3<f32> {
    let hash = material_hash(in.particle ^ 0x9e3779b9u);
    let choice = f32(hash & 65535u) / 65536.0;
    if (choice >= scene.materials.x) { return in.color; }
    let index = hash % 15u;
    let uv = 1.0 - abs(fract(in.surface_uv * 0.5) * 2.0 - 1.0);
    let cell = vec2(f32(index % 4u), f32(index / 4u));
    // Half-texel inset and duplicated gutters prevent adjacent materials bleeding.
    let atlas_uv = (cell * 260.0 + 2.5 + uv * 255.0) / 1040.0;
    return textureSampleLevel(pattern_atlas, pattern_sampler, atlas_uv, 0.0).rgb;
}
@fragment fn fs_main(in: Vertex) -> @location(0) vec4<f32> {
    if (in.skip != 0u) { discard; }
    let diffuse = max(dot(normalize(in.normal), normalize(scene.light.xyz-in.world)),0.);
    let shadow = mix(vec3<f32>(0.88,0.88,0.87), vec3<f32>(1.), visibility(in.world));
    let shade = mix(vec3<f32>(1.), shadow, scene.trail.y);
    return vec4<f32>(trail_color(in) * (0.78*voxel_visibility(in.world)+0.22*diffuse) * shade,1.);
}

struct BillboardVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world: vec3<f32>,
    @location(2) @interpolate(flat) color: vec3<f32>,
};
fn billboard_vertex(vertex: u32, particle: u32) -> BillboardVertex {
    let corners = array<vec2<f32>, 6>(vec2(-1.0,-1.0), vec2(1.0,-1.0), vec2(1.0,1.0),
        vec2(-1.0,-1.0), vec2(1.0,1.0), vec2(-1.0,1.0));
    let seed = seeds[particle];
    let uv = corners[vertex];
    let radius = scene.billboard.x * seed.pos_size.w / 0.0125;
    let world = seed.pos_size.xyz + radius * (scene.camera_right.xyz * uv.x + scene.camera_up.xyz * uv.y);
    var out: BillboardVertex;
    out.position = scene.view_projection * vec4(world, 1.0);
    out.uv = uv;
    out.world = world;
    out.color = particle_color(seed);
    return out;
}
@vertex fn vs_billboard(@builtin(vertex_index) vertex: u32, @builtin(instance_index) particle: u32) -> BillboardVertex {
    return billboard_vertex(vertex, particle);
}
@vertex fn vs_billboard_shadow(@builtin(vertex_index) vertex: u32, @builtin(instance_index) particle: u32) -> BillboardVertex {
    // Project the same camera-facing discs so their visible and shadow silhouettes agree.
    var out = billboard_vertex(vertex, particle);
    out.position = scene.light_projection * vec4(out.world, 1.0);
    return out;
}
@fragment fn fs_billboard_shadow(in: BillboardVertex) {
    if (dot(in.uv, in.uv) > 1.0) { discard; }
}
@fragment fn fs_billboard(in: BillboardVertex) -> @location(0) vec4<f32> {
    let radius_squared = dot(in.uv, in.uv);
    if (radius_squared > 1.0) { discard; }
    let facing = cross(scene.camera_right.xyz, scene.camera_up.xyz);
    let normal = normalize(scene.camera_right.xyz * in.uv.x + scene.camera_up.xyz * in.uv.y
        + facing * sqrt(max(1.0 - radius_squared, 0.0)));
    let diffuse = max(dot(normal, normalize(scene.light.xyz - in.world)), 0.0);
    var shade = vec3(1.0);
    if (scene.billboard.y > 0.5) {
        let shadow = mix(vec3(0.88,0.88,0.87), vec3(1.0), visibility(in.world));
        shade = mix(vec3(1.0), shadow, scene.trail.y);
    }
    return vec4(in.color * (0.78 * voxel_visibility(in.world) + 0.22 * diffuse) * shade, 1.0);
}
@fragment fn fs_voxel_debug(in: Vertex) -> @location(0) vec4<f32> {
    if (in.skip != 0u) { discard; }
    let sample = voxel_sample(in.world);
    let visibility = mix(1.0, sample.x, sample.y);
    return vec4(vec3(visibility), 1.0);
}
@vertex fn vs_floor(@builtin(vertex_index) index: u32) -> Vertex {
    let corners = array<vec2<f32>,6>(vec2<f32>(-1.,-1.),vec2<f32>(1.,-1.),vec2<f32>(1.,1.),vec2<f32>(-1.,-1.),vec2<f32>(1.,1.),vec2<f32>(-1.,1.));
    let p = corners[index] * 200.;
    var out: Vertex;
    out.world = vec3<f32>(p.x,-0.04,p.y);
    out.position = scene.view_projection * vec4<f32>(out.world,1.);
    out.normal = vec3<f32>(0.,1.,0.);
    out.color = scene.palette[u32(scene.trail.z)].rgb;
    out.skip = 0u;
    return out;
}
@fragment fn fs_floor(in: Vertex) -> @location(0) vec4<f32> {
    let shadow = mix(0.82,1.,visibility(in.world));
    return vec4<f32>(in.color * mix(1., shadow, scene.trail.y),1.);
}
