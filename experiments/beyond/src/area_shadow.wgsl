@group(1) @binding(0) var area_shadow_data: texture_2d<f32>;
@group(1) @binding(1) var area_shadow_depth: texture_depth_2d;

fn area_shadow_mask(normal: vec3<f32>, position: vec3<f32>) -> u32 {
    let gap = max(position.z - view.window_center.z, view.grid.y * 0.01);
    let receiver = vec3(position.xy, view.window_center.z + gap);
    let lower = view.window_center.xy - view.window_size.xy * 0.5 - position.xy;
    let upper = view.window_center.xy + view.window_size.xy * 0.5 - position.xy;
    let angle_min = atan2(lower, vec2(gap));
    let angle_step = (atan2(upper, vec2(gap)) - angle_min) * vec2(0.25, 0.5);
    var mask = 0u;
    for (var sample = 0u; sample < 8u; sample++) {
        let cell = vec2<f32>(f32(sample % 4u), f32(sample / 4u)) + 0.5;
        let slope = tan(angle_min + cell * angle_step);
        let emitter = vec3(position.xy + slope * gap, view.window_center.z);
        if (window_light_visibility(receiver, normal, emitter) > 0.5) {
            mask |= 1u << sample;
        }
    }
    return mask;
}

@fragment
fn area_shadow_fragment(in: Vertex) -> @location(0) vec4<f32> {
    // The unlit base occludes terrain but cannot supply its shadow samples or normals.
    if (in.is_base != 0u) { return vec4(0.0); }
    // Rear terrain still occludes this pass, but must never supply foreground shadow samples.
    if (in.world_position.z < view.window_center.z) { return vec4(0.0); }
    let normal = normal_at(in.grid_position);
    return vec4(f32(area_shadow_mask(normal, in.world_position)), normal);
}

fn filtered_area_shadows(pixel: vec3<f32>, depth_tolerance: f32,
    normal: vec3<f32>, position: vec3<f32>) -> array<f32, 8> {
    let size = vec2<i32>(textureDimensions(area_shadow_data));
    let p = pixel.xy / view.screen.xy * vec2<f32>(size) - 0.5;
    let base = vec2<i32>(floor(p));
    let fraction = fract(p);
    var visibility: array<f32, 8>;
    var weight_sum = 0.0;
    for (var corner = 0u; corner < 4u; corner++) {
        let offset = vec2<i32>(i32(corner % 2u), i32(corner / 2u));
        let q = clamp(base + offset, vec2(0), size - 1);
        let data = textureLoad(area_shadow_data, q, 0);
        let agreement = max(dot(normal, data.yzw), 0.0);
        if (agreement < 0.5) { continue; }
        let depth = textureLoad(area_shadow_depth, q, 0);
        let depth_weight = 1.0 - smoothstep(depth_tolerance, depth_tolerance * 2.0, abs(depth - pixel.z));
        let bilinear = mix(1.0 - fraction, fraction, vec2<f32>(offset));
        let weight = bilinear.x * bilinear.y * depth_weight * pow(agreement, 8.0);
        let mask = u32(data.x + 0.5);
        for (var sample = 0u; sample < 8u; sample++) {
            visibility[sample] += f32((mask >> sample) & 1u) * weight;
        }
        weight_sum += weight;
    }
    if (weight_sum > 0.001) {
        for (var sample = 0u; sample < 8u; sample++) {
            visibility[sample] /= weight_sum;
        }
    } else {
        // A thin silhouette may have no matching half-resolution pixel; resolve its eight rays locally.
        let mask = area_shadow_mask(normal, position);
        for (var sample = 0u; sample < 8u; sample++) {
            visibility[sample] = f32((mask >> sample) & 1u);
        }
    }
    return visibility;
}
