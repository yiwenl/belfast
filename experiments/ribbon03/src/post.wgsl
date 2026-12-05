struct Post {
    inverse_projection: mat4x4<f32>,
    screen: vec4<f32>, // width, height, projection scale, brightness
    ao: vec4<f32>, // intensity, world-space radius, depth bias, power
    lens: vec4<f32>, // focus distance, aperture, maximum blur, contrast
    grain: vec4<f32>, // strength (zero when disabled), size in render pixels, frame, unused
};
@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var depth: texture_depth_2d;
@group(0) @binding(3) var lookup: texture_2d<f32>;
@group(1) @binding(0) var source: texture_2d<f32>;
@group(2) @binding(0) var secondary: texture_2d<f32>;

struct Pixel {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
@vertex
fn post_vertex(@builtin(vertex_index) id: u32) -> Pixel {
    let p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var out: Pixel;
    out.position = vec4(p[id], 0.0, 1.0);
    out.uv = p[id] * vec2(0.5, -0.5) + 0.5;
    return out;
}
fn depth_at(p: vec2<i32>) -> f32 {
    return textureLoad(depth, clamp(p, vec2(0), vec2<i32>(post.screen.xy) - 1), 0);
}
fn view_position(p: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2(0), vec2<i32>(post.screen.xy) - 1);
    let uv = (vec2<f32>(q) + 0.5) / post.screen.xy;
    let p4 = post.inverse_projection * vec4(uv * vec2(2.0, -2.0) + vec2(-1.0, 1.0), depth_at(q), 1.0);
    return p4.xyz / p4.w;
}
fn view_depth(p: vec2<i32>) -> f32 {
    let d = depth_at(p);
    // PerspectiveCamera's inverse projection has zero XY coefficients in Z and W.
    let z = post.inverse_projection[2].z * d + post.inverse_projection[3].z;
    let w = post.inverse_projection[2].w * d + post.inverse_projection[3].w;
    return max(-z / w, 0.1);
}
fn hash(p: vec2<f32>) -> f32 { return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))); }
fn source_at(p: vec2<i32>) -> vec4<f32> {
    return textureLoad(source, clamp(p, vec2(0), vec2<i32>(textureDimensions(source)) - 1), 0);
}

@fragment
fn ambient_occlusion(in: Pixel) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.uv * post.screen.xy);
    let p = view_position(pixel);
    if (depth_at(pixel) >= 0.999999) { return vec4(1.0, -p.z, 0.0, 1.0); }
    let left = p - view_position(pixel - vec2(1, 0));
    let right = view_position(pixel + vec2(1, 0)) - p;
    let up = p - view_position(pixel - vec2(0, 1));
    let down = view_position(pixel + vec2(0, 1)) - p;
    // Reconstruct the normal from neighbours on the same surface, preserving thin tubes.
    let dx = select(left, right, abs(right.z) < abs(left.z));
    let dy = select(up, down, abs(down.z) < abs(up.z));
    let n = cross(dy, dx);
    var normal = n / max(length(n), 0.000001);
    if (dot(normal, -p) < 0.0) { normal = -normal; }
    let radius = post.ao.y;
    let projected_radius = clamp(post.screen.z * radius / max(-p.z, 0.1), 1.0, 64.0);
    let rotation = hash(floor(in.position.xy)) * 6.2831853;
    var blocked = 0.0;
    for (var direction = 0; direction < 8; direction++) {
        let angle = rotation + f32(direction) * 0.78539816;
        let axis = vec2(cos(angle), sin(angle));
        var horizon = 0.0;
        for (var step = 1; step <= 4; step++) {
            let fraction = f32(step) * 0.25;
            let offset = vec2<i32>(round(axis * max(1.0, projected_radius * fraction * fraction)));
            let q = pixel + offset;
            if (any(q < vec2(0)) || any(q >= vec2<i32>(post.screen.xy)) || depth_at(q) >= 0.999999) { continue; }
            let delta = view_position(q) - p;
            let distance = length(delta);
            let elevation = max(dot(normal, delta) - post.ao.z, 0.0) / max(distance, 0.0001);
            horizon = max(horizon, elevation * (1.0 - smoothstep(radius * 0.25, radius, distance)));
        }
        blocked += horizon;
    }
    return vec4(clamp(1.0 - blocked * 0.225, 0.0, 1.0), -p.z, 0.0, 1.0);
}

@fragment
fn ao_composite(in: Pixel) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let color = source_at(pixel).rgb;
    if (depth_at(pixel) >= 0.999999) { return vec4(color, 1.0); }
    let center_depth = view_depth(pixel);
    let size = vec2<i32>(textureDimensions(secondary));
    let half_pixel = vec2<i32>(in.uv * vec2<f32>(size));
    var sum = 0.0;
    var weights = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let value = textureLoad(secondary, clamp(half_pixel + vec2(x, y), vec2(0), size - 1), 0);
            let weight = f32((2 - abs(x)) * (2 - abs(y))) * exp(-abs(value.g - center_depth) / max(post.ao.y * 0.1, 0.002));
            sum += value.r * weight;
            weights += weight;
        }
    }
    let visibility = select(1.0, sum / max(weights, 0.00001), weights > 0.00001);
    let shade = clamp(mix(1.0, pow(visibility, post.ao.w), post.ao.x), 0.0, 1.0);
    let tint = mix(vec3(0.2, 0.2, 0.18), vec3(1.0), shade);
    return vec4(color * tint, 1.0);
}

fn circle_of_confusion(z: f32) -> f32 {
    return clamp(post.lens.y * post.screen.y * (z - post.lens.x) / max(z, 0.1), -post.lens.z, post.lens.z);
}

@fragment
fn depth_of_field(in: Pixel) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let center = source_at(pixel).rgb;
    let center_coc = circle_of_confusion(view_depth(pixel));
    var sum = center;
    var weights = 1.0;
    let rotation = hash(floor(in.position.xy)) * 6.2831853;
    for (var i = 0; i < 32; i++) {
        let radius = post.lens.z * sqrt((f32(i) + 0.5) / 32.0);
        let angle = f32(i) * 2.39996323 + rotation;
        let offset = vec2(cos(angle), sin(angle)) * radius;
        let uv = in.uv + offset / post.screen.xy;
        let sample_coc = circle_of_confusion(view_depth(vec2<i32>(uv * post.screen.xy)));
        // Foreground blur may cover the focal plane; background blur must not bleed across it.
        let spread = select(min(abs(sample_coc), abs(center_coc)), abs(sample_coc), sample_coc < center_coc);
        let weight = clamp((spread - radius) * 0.5 + 0.5, 0.0, 1.0) * step(0.5, spread);
        sum += textureSampleLevel(source, linear_sampler, uv, 0.0).rgb * weight;
        weights += weight;
    }
    return vec4(sum / weights, 1.0);
}

fn lookup_slice(color: vec3<f32>, slice: f32) -> vec3<f32> {
    let tile = vec2(slice % 8.0, floor(slice / 8.0));
    let pixel = tile * 64.0 + color.rg * 63.0 + 0.5;
    return textureSampleLevel(lookup, linear_sampler, pixel / 512.0, 0.0).rgb;
}
fn srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    return select(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, color <= vec3(0.04045));
}

fn film_grain(pixel: vec2<f32>) -> f32 {
    let cell = vec2<u32>(floor(pixel / post.grain.y));
    var seed = cell.x * 1973u + cell.y * 9277u + u32(post.grain.z) * 26699u;
    seed = (seed ^ (seed >> 16u)) * 2246822519u;
    seed = (seed ^ (seed >> 13u)) * 3266489917u;
    seed = seed ^ (seed >> 16u);
    return f32(seed & 0x00ffffffu) / 16777216.0 * 2.0 - 1.0;
}

@fragment
fn post_finish(in: Pixel) -> @location(0) vec4<f32> {
    var color = max(source_at(vec2<i32>(in.position.xy)).rgb, vec3(0.0));
    // Preserve ribbon02's warm Fuji grade, lifted contrast and asymmetric corner shade.
    let corner = smoothstep(0.4, 1.2, length(in.uv));
    color = clamp(color - corner * 0.18243475, vec3(0.0), vec3(1.0));
    let blue = color.b * 63.0;
    let graded = mix(lookup_slice(color, floor(blue)), lookup_slice(color, ceil(blue)), fract(blue));
    color = mix(color, graded, 0.3051997);
    color = mix(color, smoothstep(vec3(0.0), vec3(1.0), color), 0.35);
    let ratio = post.screen.x / post.screen.y;
    let uv = (in.uv - 0.5) * select(vec2(ratio, 1.0), vec2(1.0, 1.0 / ratio), ratio > 1.0);
    color *= mix(1.0, 1.0 - 0.4293759, smoothstep(0.3, 0.8, length(uv)));
    color = clamp(color, vec3(0.0), vec3(1.0));
    // Gently lift midtones without pushing highlights beyond the display range.
    color = clamp(pow(color, vec3(0.92)) * post.screen.w, vec3(0.0), vec3(1.0));
    color = clamp(mix(vec3(0.5), color, post.lens.w), vec3(0.0), vec3(1.0));
    if (post.grain.x > 0.0) {
        let luminance = dot(color, vec3(0.2126, 0.7152, 0.0722));
        // Fade grain at the tonal extremes so blacks and highlights stay clean.
        let weight = 4.0 * luminance * (1.0 - luminance);
        color = clamp(color + film_grain(in.position.xy) * post.grain.x * weight, vec3(0.0), vec3(1.0));
    }
    return vec4(select(color, srgb_to_linear(color), OUTPUT_SRGB_ATTACHMENT), 1.0);
}
