@group(0) @binding(0) var hdr: texture_2d<f32>;
@group(0) @binding(1) var linear_sampler: sampler;
struct Post {
    bloom: vec4f, // intensity, radius, threshold, extra linear headroom above SDR white
    film: vec4f, // exposure, grain strength, film frame, sRGB attachment
}
@group(0) @binding(2) var<uniform> post: Post;
@group(0) @binding(3) var glow: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) id: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((id << 1u) & 2u), f32(id & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn grain_hash(cell: vec2u, seed: u32) -> f32 {
    var h = cell.x * 374761393u + cell.y * 668265263u + seed * 1442695041u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777216.0;
}

@fragment
fn fs_main(@builtin(position) pixel: vec4f) -> @location(0) vec4f {
    let color = textureLoad(hdr, vec2i(pixel.xy), 0).rgb;
    var light = dot(color, vec3f(0.2126, 0.7152, 0.0722));
    if post.bloom.x > 0.0 {
        let uv = pixel.xy / vec2f(textureDimensions(hdr));
        light += textureSampleLevel(glow, linear_sampler, uv, 0.0).r * post.bloom.x;
    }
    let x = max(light * post.film.x, 0.0);
    let print = saturate((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14));
    // Keep the silver print's shadows and roll bright dust and glass into extended sRGB.
    let highlight = max(x - 0.5, 0.0);
    let mapped = print + post.bloom.w * (highlight * highlight / (1.0 + highlight * highlight));
    var silver = select(1.055 * pow(mapped, 1.0 / 2.4) - 0.055, 12.92 * mapped, mapped <= 0.0031308);
    if post.film.y > 0.0 {
        let cell = vec2u(pixel.xy);
        let seed = u32(post.film.z);
        let noise = grain_hash(cell, seed) + grain_hash(cell + vec2u(17u, 31u), seed ^ 0x9e3779b9u) - 1.0;
        let response = mix(0.22, 1.0, smoothstep(0.0, 0.28, silver)) * (1.0 - smoothstep(0.72, 0.99, silver));
        silver = max(0.0, silver + noise * post.film.y * response);
    }
    if post.film.w > 0.5 {
        silver = select(pow((silver + 0.055) / 1.055, 2.4), silver / 12.92, silver <= 0.04045);
    }
    return vec4f(vec3f(silver), 1.0);
}
