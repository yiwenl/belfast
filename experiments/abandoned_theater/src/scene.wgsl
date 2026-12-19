struct Rectangle {
    center: vec4f, // xyz position, w radiance
    right: vec4f,  // xyz unit axis, w half width
    up: vec4f,     // xyz unit axis, w half height
    normal: vec3f,
    stage_y: f32,
}

struct Uniforms {
    view_projection: mat4x4f,
    eye: vec4f, // w is the sqrt-RGBM range
    surface: vec4f,
    lights: array<Rectangle, 6>,
    inverse_view_projection: mat4x4f,
    fog: vec4f, // density, screen beams, particle scattering, wind time
    volume: vec4f, // particle light radius (metres), strength
}

@group(0) @binding(0) var<uniform> scene: Uniforms;
@group(0) @binding(7) var particle_light: texture_3d<f32>;
@group(0) @binding(8) var light_sampler: sampler;

const LIGHT_MIN = vec3f(-7.5, -1.0, -6.0);
const LIGHT_EXTENT = vec3f(15.0, 10.0, 12.0);
const BINS = vec3u(48u, 32u, 32u);
const BIN_COUNT = BINS.x * BINS.y * BINS.z;

fn light_at(world: vec3f) -> f32 {
    let uvw = (world - LIGHT_MIN) / LIGHT_EXTENT;
    if scene.volume.y <= 0.0 || any(uvw < vec3f(0.0)) || any(uvw > vec3f(1.0)) { return 0.0; }
    let edge = min(uvw, 1.0 - uvw);
    let fade = smoothstep(0.0, 0.06, min(edge.x, min(edge.y, edge.z)));
    return textureSampleLevel(particle_light, light_sampler, uvw, 0.0).r * scene.volume.y * fade;
}
