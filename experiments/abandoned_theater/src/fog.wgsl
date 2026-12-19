@group(0) @binding(1) var scene_depth: texture_depth_multisampled_2d;
@group(0) @binding(2) var density_noise: texture_3d<f32>;
@group(0) @binding(3) var noise_sampler: sampler;
@group(0) @binding(4) var fog_out: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var quarter_fog: texture_2d<f32>;

fn surface_ray(pixel: vec2i) -> vec3f {
    var depth = 1.0;
    for (var i = 0u; i < textureNumSamples(scene_depth); i++) {
        depth = min(depth, textureLoad(scene_depth, pixel, i32(i)));
    }
    let uv = (vec2f(pixel) + 0.5) / vec2f(textureDimensions(scene_depth));
    let ndc = uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);
    let end = scene.inverse_view_projection * vec4f(ndc, depth, 1.0);
    return end.xyz / end.w - scene.eye.xyz;
}

fn density_at(p: vec3f) -> f32 {
    let moving = p - vec3f(0.08, 0.015, 0.035) * scene.fog.w;
    let broad = textureSampleLevel(density_noise, noise_sampler, moving * 0.025, 0.0).r;
    let fine = textureSampleLevel(density_noise, noise_sampler, moving * 0.065 + vec3f(0.31), 0.0).r;
    let billows = smoothstep(0.23, 0.77, mix(broad, fine, 0.25));
    let height = 0.15 + 1.5 * exp(-max(p.y, 0.0) * 0.42);
    return scene.fog.x * height * mix(0.3, 1.7, billows);
}

fn screen_light(p: vec3f) -> f32 {
    var light = 0.0;
    for (var i = 0u; i < 6u; i++) {
        let crt = scene.lights[i];
        let delta = p - crt.center.xyz;
        // Put the cone apex behind the glass so its base spans the screen.
        let axis = dot(delta, crt.normal);
        let offset = delta + crt.normal * crt.right.w;
        let cosine = (axis + crt.right.w) * inverseSqrt(max(dot(offset, offset), 0.0001));
        let cone = smoothstep(0.70, 0.97, cosine) * smoothstep(0.0, 0.06, axis);
        let area = 4.0 * crt.right.w * crt.up.w;
        light += crt.center.w * cone * area / (dot(delta, delta) + area);
    }
    return light / (4.0 * 3.14159265);
}

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) id: vec3u) {
    if any(id.xy >= textureDimensions(fog_out)) { return; }
    let pixel = min(vec2i(id.xy) * 4 + 1, vec2i(textureDimensions(scene_depth)) - 1);
    let ray = surface_ray(pixel);
    let distance = min(length(ray), 24.0);
    let step_size = distance / 32.0;
    let stride = normalize(ray) * step_size;
    // Keep sample jitter fixed in screen space to avoid temporal shimmer.
    let jitter = fract(52.9829189 * fract(dot(vec2f(pixel), vec2f(0.06711056, 0.00583715))));
    var transmission = 1.0;
    var scattering = 0.0;
    for (var i = 0u; i < 32u; i++) {
        let p = scene.eye.xyz + stride * (f32(i) + jitter);
        let incoming = screen_light(p) * scene.fog.y + light_at(p) * scene.fog.z;
        let attenuation = exp(-density_at(p) * step_size);
        scattering += transmission * (1.0 - attenuation) * incoming;
        transmission *= attenuation;
    }
    textureStore(fog_out, vec2i(id.xy), vec4f(scattering, transmission, distance, 1.0));
}

@vertex
fn vs_main(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let depth = min(length(surface_ray(vec2i(pixel.xy))), 24.0);
    let tolerance = max(0.10, depth * 0.012);
    let grid = (pixel.xy - 1.5) * 0.25;
    let fraction = fract(grid);
    let last = vec2i(textureDimensions(quarter_fog)) - 1;
    var fog = vec2f(0.0);
    var weight_sum = 0.0;
    for (var i = 0; i < 4; i++) {
        let offset = vec2i(i % 2, i / 2);
        let coord = clamp(vec2i(floor(grid)) + offset, vec2i(0), last);
        let tap = textureLoad(quarter_fog, coord, 0);
        let spatial = mix(1.0 - fraction, fraction, vec2f(offset));
        let error = (tap.b - depth) / tolerance;
        let bilateral = 1.0 / (1.0 + error * error);
        let weight = spatial.x * spatial.y * bilateral * bilateral;
        // Thin foreground props can miss all four rays. Limit their fog to the shorter path.
        let coverage = min(1.0, depth / tap.b);
        fog += mix(vec2f(0.0, 1.0), tap.rg, coverage) * weight;
        weight_sum += weight;
    }
    fog /= weight_sum;
    return vec4f(fog.xxx, fog.y);
}
