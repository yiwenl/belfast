@group(1) @binding(0) var scene_depth: texture_depth_multisampled_2d;
@group(1) @binding(1) var density_noise: texture_3d<f32>;
@group(1) @binding(2) var noise_sampler: sampler;
@group(1) @binding(3) var<storage, read> mountain_peak: vec4<f32>;
@group(2) @binding(0) var half_fog: texture_2d<f32>;

const BEAM_LENGTH: f32 = 8.0;

fn beam_axis() -> vec3<f32> {
    let toward_camera = view.eye.xyz - view.window_center.xyz * view.eye.w;
    let source = vec3(mountain_peak.x * 0.5, view.window_center.y, mountain_peak.z);
    let to_window = view.window_center.xyz - source;
    if (toward_camera.z <= 0.0 || to_window.z <= 0.0001) { return vec3(0.0); }
    return normalize(to_window);
}

fn beam_scale(travel: f32) -> f32 {
    return 1.0 + travel * view.fog.w / (view.window_size.y * 0.5);
}

struct BeamBounds {
    lower: vec3<f32>,
    upper: vec3<f32>,
};

fn beam_bounds(axis: vec3<f32>) -> BeamBounds {
    let half_window = view.window_size.xy * 0.5;
    let near_min = view.window_size.zw - half_window;
    let near_max = view.window_size.zw + half_window;
    let far_offset = axis * BEAM_LENGTH;
    let far_scale = beam_scale(BEAM_LENGTH);
    return BeamBounds(
        view.window_center.xyz + vec3(min(near_min, far_offset.xy + near_min * far_scale), 0.0),
        view.window_center.xyz + vec3(max(near_max, far_offset.xy + near_max * far_scale), far_offset.z),
    );
}

fn beam_envelope(p: vec3<f32>, axis: vec3<f32>) -> f32 {
    let travel = (p.z - view.window_center.z) / axis.z;
    if (travel <= 0.0 || travel >= BEAM_LENGTH) { return 0.0; }
    let center = view.window_center.xy + axis.xy * travel;
    let scale = beam_scale(travel);
    var cross_fade: vec2<f32>;
    if (view.window_center.w == 0.0) {
        cross_fade = 1.0 - abs(p.xy - center) / (view.window_size.xy * (0.5 * scale));
    } else {
        let relative = (p.xy - center) / scale;
        var margins: vec4<f32>;
        for (var i = 0u; i < 4u; i++) {
            let edge = view.window_edges[i];
            let center_margin = -dot(edge.xy, edge.zw);
            margins[i] = dot(relative - edge.xy, edge.zw) / max(center_margin, 0.000001);
        }
        // Fade from each pair of opposite edges, reaching full density toward the center.
        cross_fade = min(margins.xy, margins.zw);
    }
    let fade = clamp(vec4(cross_fade / 0.6, travel / 0.5, (BEAM_LENGTH - travel) / 5.0),
        vec4(0.0), vec4(1.0));
    let soft = fade * fade * fade * (fade * (fade * 6.0 - 15.0) + 10.0);
    return soft.x * soft.y * soft.z * soft.w;
}

fn aperture_distance_squared(relative: vec2<f32>) -> f32 {
    if (view.window_center.w == 0.0) {
        let outside = max(abs(relative) - view.window_size.xy * 0.5, vec2(0.0));
        return dot(outside, outside);
    }
    let outside = -aperture_margin(relative, view.window_edges);
    if (outside <= 0.0) { return 0.0; }
    for (var i = 0u; i < 4u; i++) {
        let corner = view.window_edges[i].xy;
        let offset = relative - corner;
        let prev = view.window_edges[(i + 3u) % 4u].xy - corner;
        let next = view.window_edges[(i + 1u) % 4u].xy - corner;
        // A corner is closest when both adjacent segments lead away from the sample.
        if (dot(offset, prev) <= 0.0 && dot(offset, next) <= 0.0) { return dot(offset, offset); }
    }
    return outside * outside;
}

fn beam_illumination(p: vec3<f32>) -> f32 {
    let gap = p.z - view.window_center.z;
    let distance_squared = aperture_distance_squared(p.xy - view.window_center.xy) + gap * gap;
    let area = select(view.window_size.x * view.window_size.y, view.window_center.w, view.window_center.w > 0.0);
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

fn fog_ndc(pixel: vec2<f32>) -> vec2<f32> {
    return pixel / view.screen.xy * vec2(2.0, -2.0) + vec2(-1.0, 1.0);
}

fn fog_endpoint(pixel: vec2<f32>) -> vec3<f32> {
    // The nearest MSAA sample conservatively stops fog at silhouettes and the black base.
    var depth = 1.0;
    for (var sample = 0u; sample < textureNumSamples(scene_depth); sample++) {
        depth = min(depth, textureLoad(scene_depth, vec2<i32>(pixel), i32(sample)));
    }
    return unproject(fog_ndc(pixel), depth);
}

fn march_fog(pixel: vec2<f32>, end: vec3<f32>) -> vec4<f32> {
    let axis = beam_axis();
    if (axis.z <= 0.0) { return vec4(0.0); }
    let origin = unproject(fog_ndc(pixel), 0.0);
    let ray_length = length(end - origin);
    if (ray_length < 0.0001) { return vec4(0.0); }
    let direction = (end - origin) / ray_length;
    let bounds = beam_bounds(axis);
    let ray_sign = select(vec3(-1.0), vec3(1.0), direction >= vec3(0.0));
    let inverse_direction = ray_sign / max(abs(direction), vec3(0.000001));
    let a = (bounds.lower - origin) * inverse_direction;
    let b = (bounds.upper - origin) * inverse_direction;
    let near = min(a, b);
    let far = max(a, b);
    let start = max(0.0, max(near.x, max(near.y, near.z)));
    let stop = min(ray_length, min(far.x, min(far.y, far.z)));
    if (stop <= start) { return vec4(0.0); }

    let step_length = (stop - start) / 16.0;
    // Static pixel jitter hides step bands without flickering as time advances.
    let jitter = fract(52.9829189 * fract(dot(floor(pixel), vec2(0.06711056, 0.00583715))));
    var transmission = 1.0;
    var scattering = 0.0;
    for (var i = 0u; i < 16u; i++) {
        let p = origin + direction * (start + (f32(i) + jitter) * step_length);
        let envelope = beam_envelope(p, axis);
        if (envelope <= 0.0) { continue; }
        let uv = (p - vec3(1.0, 0.15, 0.35) * view.fog.z) * view.fog.y / 32.0;
        let coarse = textureSampleLevel(density_noise, noise_sampler, uv, 0.0).r;
        let fine = textureSampleLevel(density_noise, noise_sampler, uv * 2.03 + vec3(0.37), 0.0).r;
        var density = view.fog.x * envelope * (0.15 + 0.85 * smoothstep(0.2, 0.8, mix(coarse, fine, 0.25)));
        density *= 3.0;
        // Halve density per world unit above the floor at Y = 0.
        density *= exp2(-max(p.y, 0.0));
        let illumination = beam_illumination(p);
        let opacity = 1.0 - exp(-density * step_length);
        scattering += transmission * opacity * illumination;
        transmission *= 1.0 - opacity;
    }
    let opacity = 1.0 - transmission;
    return vec4(vec3(scattering), opacity);
}

@fragment fn fog_fragment(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    return march_fog(pixel.xy, fog_endpoint(pixel.xy));
}

@fragment fn fog_half_fragment(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    // Sample a real full-resolution pixel so its ray and its occluding depth agree.
    let full_pixel = floor(pixel.xy) * 2.0 + 0.5;
    let end = fog_endpoint(full_pixel);
    let fog = march_fog(full_pixel, end);
    return vec4(fog.r, fog.a, dot(view.camera_depth, vec4(end, 1.0)), 1.0);
}

@fragment fn fog_upsample(@builtin(position) pixel: vec4<f32>) -> @location(0) vec4<f32> {
    let end = fog_endpoint(pixel.xy);
    let depth = dot(view.camera_depth, vec4(end, 1.0));
    let tolerance = max(0.05, depth * 0.005);
    let half_pixel = (pixel.xy - 0.5) * 0.5;
    let fraction = fract(half_pixel);
    let last = vec2<i32>(textureDimensions(half_fog)) - 1;
    var fog = vec2(0.0);
    var weight_sum = 0.0;
    for (var i = 0; i < 4; i++) {
        let offset = vec2(i % 2, i / 2);
        let tap = textureLoad(half_fog, min(vec2<i32>(half_pixel) + offset, last), 0);
        let spatial = mix(1.0 - fraction, fraction, vec2<f32>(offset));
        let weight = spatial.x * spatial.y * (1.0 - smoothstep(tolerance, 2.0 * tolerance, abs(tap.b - depth)));
        fog += tap.rg * weight;
        weight_sum += weight;
    }
    // A thin ridge can fall between all half-res samples. Integrate just that ray at its own depth.
    if (weight_sum < 0.001) { return march_fog(pixel.xy, end); }
    fog /= weight_sum;
    return vec4(fog.xxx, fog.y);
}
