struct Sources {
    command: vec4u,
    keys: array<u32, BIN_COUNT>,
    sums: array<vec4u>,
}
@group(0) @binding(1) var<storage, read> bins: Sources;

struct Splat {
    @builtin(position) clip: vec4f,
    @location(0) offset: vec3f,
    @location(1) @interpolate(flat) energy: f32,
}

@vertex
fn vs_main(@location(0) slice: u32, @builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> Splat {
    let key = bins.keys[index];
    let cell = vec3u(key % BINS.x, (key / BINS.x) % BINS.y, key / (BINS.x * BINS.y));
    let total = vec4f(bins.sums[key]);
    let center = (vec3f(cell) + total.xyz / total.w) * LIGHT_EXTENT / vec3f(BINS);
    let z = (f32(slice) + 0.5) * LIGHT_EXTENT.z / f32(BINS.z * 2u);
    let dz = z - center.z;
    let r = scene.volume.x;
    if abs(dz) >= r {
        return Splat(vec4f(2.0, 2.0, 0.0, 1.0), vec3f(0.0), 0.0);
    }
    let corner = vec2f(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    let offset = corner * sqrt(r * r - dz * dz);
    let uv = (center.xy + offset) / LIGHT_EXTENT.xy;
    return Splat(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0),
                 vec3f(offset, dz), total.w / 4096.0);
}

@fragment
fn fs_main(in: Splat) -> @location(0) vec4f {
    let d2 = dot(in.offset, in.offset);
    let window = saturate(1.0 - d2 / (scene.volume.x * scene.volume.x));
    let light = in.energy * 0.00028 * window * window / (0.36 + d2);
    return vec4f(vec3f(light), 0.0);
}
