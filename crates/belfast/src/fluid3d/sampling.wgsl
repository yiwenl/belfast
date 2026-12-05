// Declare fluid3d_field: array<vec4<f32>> as a read-only storage binding in the consumer.
fn fluid3d_index(p: vec3<u32>, size: u32) -> u32 {
    return p.x + size * (p.y + size * p.z);
}

fn fluid3d_sample(uvw: vec3<f32>, size: u32) -> vec4<f32> {
    if size < 2u || any(uvw < vec3(0.0)) || any(uvw > vec3(1.0)) {
        return vec4(0.0);
    }
    let p = clamp(uvw * f32(size) - 0.5, vec3(0.0), vec3(f32(size - 1u)));
    let lo = vec3<u32>(floor(p));
    let hi = min(lo + 1u, vec3(size - 1u));
    let f = fract(p);
    let a = mix(fluid3d_field[fluid3d_index(lo, size)],
        fluid3d_field[fluid3d_index(vec3(hi.x, lo.y, lo.z), size)], f.x);
    let b = mix(fluid3d_field[fluid3d_index(vec3(lo.x, hi.y, lo.z), size)],
        fluid3d_field[fluid3d_index(vec3(hi.x, hi.y, lo.z), size)], f.x);
    let c = mix(fluid3d_field[fluid3d_index(vec3(lo.x, lo.y, hi.z), size)],
        fluid3d_field[fluid3d_index(vec3(hi.x, lo.y, hi.z), size)], f.x);
    let d = mix(fluid3d_field[fluid3d_index(vec3(lo.x, hi.y, hi.z), size)],
        fluid3d_field[fluid3d_index(hi, size)], f.x);
    return mix(mix(a, b, f.y), mix(c, d, f.y), f.z);
}
