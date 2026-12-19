@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var<uniform> bloom: vec4f; // intensity, radius, threshold
@group(0) @binding(3) var<uniform> mode: vec2f; // extract, upsample

struct Pixel {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs_main(@builtin(vertex_index) id: u32) -> Pixel {
    let p = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return Pixel(vec4f(p * 2.0 - 1.0, 0.0, 1.0), vec2f(p.x, 1.0 - p.y));
}

fn bright_part(light: f32) -> f32 {
    let knee = max(0.0001, bloom.z * 0.25);
    let excess = light - bloom.z;
    let soft = clamp(excess + knee, 0.0, 2.0 * knee);
    return min(light, max(excess, soft * soft / (4.0 * knee)));
}

@fragment
fn fs_main(in: Pixel) -> @location(0) vec4f {
    let texel = 1.0 / vec2f(textureDimensions(source));
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let uv = in.uv + vec2f(f32(x), f32(y)) * texel;
            let rgb = textureSampleLevel(source, linear_sampler, uv, 0.0).rgb;
            var light = dot(rgb, vec3f(0.2126, 0.7152, 0.0722));
            if mode.x > 0.5 {
                light = bright_part(light);
            }
            sum += light * f32((2 - abs(x)) * (2 - abs(y)));
        }
    }
    // Downsampling replaces each level. Upsampling mixes the blurred image with its finer detail.
    return vec4f(vec3f(sum / 16.0), select(1.0, bloom.y, mode.y > 0.5));
}
