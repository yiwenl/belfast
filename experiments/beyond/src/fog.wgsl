@group(1) @binding(0) var scene_depth: texture_depth_multisampled_2d;
@group(1) @binding(1) var density_noise: texture_3d<f32>;
@group(1) @binding(2) var noise_sampler: sampler;
@group(1) @binding(3) var<storage, read> mountain_peak: vec4<f32>;

const BEAM_LENGTH: f32 = 8.0;

fn beam_axis() -> vec3<f32> {
    let toward_camera = view.eye.xyz - view.window_center.xyz * view.eye.w;
    let source = vec3(mountain_peak.x * 0.5, view.window_center.y, mountain_peak.z);
    let to_window = view.window_center.xyz - source;
    if (toward_camera.z <= 0.0 || to_window.z <= 0.0001) { return vec3(0.0); }
    return normalize(to_window);
}

fn beam_spread(half_window: vec2<f32>) -> vec2<f32> {
    return vec2(half_window.x / half_window.y, 1.0) * view.fog.w;
}

fn beam_envelope(p: vec3<f32>, axis: vec3<f32>, half_window: vec2<f32>, spread: vec2<f32>) -> f32 {
    let travel = (p.z - view.window_center.z) / axis.z;
    if (travel <= 0.0 || travel >= BEAM_LENGTH) { return 0.0; }
    let center = view.window_center.xy + axis.xy * travel;
    let edge = abs(p.xy - center) / (half_window + spread * travel);
    let fade = clamp(vec4((vec2(1.0) - edge) / 0.6, travel / 0.5, (BEAM_LENGTH - travel) / 5.0),
        vec4(0.0), vec4(1.0));
    let soft = fade * fade * fade * (fade * (fade * 6.0 - 15.0) + 10.0);
    return soft.x * soft.y * soft.z * soft.w;
}

fn beam_illumination(p: vec3<f32>, half_window: vec2<f32>) -> f32 {
    let gap = p.z - view.window_center.z;
    let outside = max(abs(p.xy - view.window_center.xy) - half_window, vec2(0.0));
    let distance_squared = dot(outside, outside) + gap * gap;
    let area = view.window_size.x * view.window_size.y;
    // shortcut: approximate window scattering without light-shadow rays; add them for volumetric shafts.
    return min(view.area_light.x * 0.25, 1.0) * area / (area + 4.0 * distance_squared)
        * gap / sqrt(max(distance_squared, 0.000001));
}

@vertex fn fog_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let p = array(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(p[index], 0.0, 1.0);
}

fn unproject(ndc: vec2<f32>, depth: f32) -> vec3<f32> {
    let p = view.inverse_matrix * vec4(ndc, depth, 1.0);
    return p.xyz / p.w;
}

@fragment fn fog_fragment(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let axis = beam_axis();
    if (axis.z <= 0.0) { return vec4(0.0); }
    // The nearest MSAA sample conservatively stops fog at silhouettes and the black base.
    var depth = 1.0;
    for (var sample = 0u; sample < textureNumSamples(scene_depth); sample++) {
        depth = min(depth, textureLoad(scene_depth, vec2<i32>(pixel.xy), i32(sample)));
    }
    let ndc = pixel.xy / view.screen.xy * vec2(2.0, -2.0) + vec2(-1.0, 1.0);
    let origin = unproject(ndc, 0.0);
    let end = unproject(ndc, depth);
    let ray_length = length(end - origin);
    if (ray_length < 0.0001) { return vec4(0.0); }
    let direction = (end - origin) / ray_length;
    let half_window = view.window_size.xy * 0.5;
    // Spread stays independent of steering, with cross-sections parallel to the window.
    let spread = beam_spread(half_window);
    let far_half = half_window + spread * BEAM_LENGTH;
    let far_center = view.window_center.xyz + axis * BEAM_LENGTH;
    let lower = vec3(min(view.window_center.xy - half_window, far_center.xy - far_half), view.window_center.z);
    let upper = vec3(max(view.window_center.xy + half_window, far_center.xy + far_half), far_center.z);
    let ray_sign = select(vec3(-1.0), vec3(1.0), direction >= vec3(0.0));
    let inverse_direction = ray_sign / max(abs(direction), vec3(0.000001));
    let a = (lower - origin) * inverse_direction;
    let b = (upper - origin) * inverse_direction;
    let near = min(a, b);
    let far = max(a, b);
    let start = max(0.0, max(near.x, max(near.y, near.z)));
    let stop = min(ray_length, min(far.x, min(far.y, far.z)));
    if (stop <= start) { return vec4(0.0); }

    let step_length = (stop - start) / 16.0;
    // Static pixel jitter hides step bands without flickering as time advances.
    let jitter = fract(52.9829189 * fract(dot(floor(pixel.xy), vec2(0.06711056, 0.00583715))));
    var transmission = 1.0;
    var scattering = 0.0;
    for (var i = 0u; i < 16u; i++) {
        let p = origin + direction * (start + (f32(i) + jitter) * step_length);
        let envelope = beam_envelope(p, axis, half_window, spread);
        if (envelope <= 0.0) { continue; }
        let uv = (p - vec3(1.0, 0.15, 0.35) * view.fog.z) * view.fog.y / 32.0;
        let coarse = textureSampleLevel(density_noise, noise_sampler, uv, 0.0).r;
        let fine = textureSampleLevel(density_noise, noise_sampler, uv * 2.03 + vec3(0.37), 0.0).r;
        var density = view.fog.x * envelope * (0.15 + 0.85 * smoothstep(0.2, 0.8, mix(coarse, fine, 0.25)));
        density *= 3.0;
        // Halve density per world unit above the floor at Y = 0.
        density *= exp2(-max(p.y, 0.0));
        let illumination = beam_illumination(p, half_window);
        let opacity = 1.0 - exp(-density * step_length);
        scattering += transmission * opacity * illumination;
        transmission *= 1.0 - opacity;
    }
    let opacity = 1.0 - transmission;
    return vec4(vec3(scattering), opacity);
}
