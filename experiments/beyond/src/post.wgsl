// Pipeline order and half-resolution lens gather inspired by spite/codevember-2026.
// This experiment keeps its original tone curve instead of adopting the reference's AgX.
struct Post {
    inverse_projection: mat4x4<f32>,
    ao: vec4<f32>,
    dof: vec4<f32>,
    bloom: vec4<f32>,
    grain: vec4<f32>, // intensity, grain size in render pixels, discrete frame seed, padding
    screen: vec4<f32>,
    window_center: vec4<f32>, // view-space center
    window_normal: vec4<f32>, // view-space +Z
    window_right: vec4<f32>, // view-space +X
    window_edges: array<vec4<f32>, 4>,
};
@group(0) @binding(0) var<uniform> post: Post;
@group(0) @binding(1) var linear_sampler: sampler;
@group(0) @binding(2) var depth: texture_2d<f32>;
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
    return textureLoad(depth, clamp(p, vec2(0), vec2<i32>(textureDimensions(depth)) - 1), 0).r;
}
fn view_position(p: vec2<i32>) -> vec3<f32> {
    let q = clamp(p, vec2(0), vec2<i32>(post.screen.xy) - 1);
    let uv = (vec2<f32>(q) + 0.5) / post.screen.xy;
    let position = post.inverse_projection * vec4(uv * vec2(2.0, -2.0) + vec2(-1.0, 1.0), depth_at(q), 1.0);
    return position.xyz / position.w;
}
fn view_depth(p: vec2<i32>) -> f32 { return max(-view_position(p).z, 0.1); }
fn hash(p: vec2<f32>) -> f32 { return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))); }
fn source_at(p: vec2<i32>) -> vec4<f32> {
    return textureLoad(source, clamp(p, vec2(0), vec2<i32>(textureDimensions(source)) - 1), 0);
}

@fragment
fn ambient_occlusion(in: Pixel) -> @location(0) vec4<f32> {
    // shortcut: only visible geometry occludes; use terrain ray queries if hidden slopes must contribute.
    let pixel = vec2<i32>(in.uv * post.screen.xy);
    let p = view_position(pixel);
    if (depth_at(pixel) >= 0.999999) { return vec4(1.0, -p.z, 0.0, 1.0); }
    let left = p - view_position(pixel - vec2(1, 0));
    let right = view_position(pixel + vec2(1, 0)) - p;
    let up = p - view_position(pixel - vec2(0, 1));
    let down = view_position(pixel + vec2(0, 1)) - p;
    // Choose neighbours on the same surface instead of crossing a silhouette.
    let dx = select(left, right, abs(right.z) < abs(left.z));
    let dy = select(up, down, abs(down.z) < abs(up.z));
    let cross_normal = cross(dy, dx);
    var normal = cross_normal / max(length(cross_normal), 0.000001);
    let toward_eye = select(vec3(0.0, 0.0, 1.0), normalize(-p), post.screen.w > 0.5);
    if (dot(normal, toward_eye) < 0.0) { normal = -normal; }
    let radius = post.ao.y;
    let projected_radius = clamp(post.screen.z * radius / select(1.0, max(-p.z, 0.1), post.screen.w > 0.5), 1.0, 96.0);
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
    return vec4(clamp(1.0 - blocked / 8.0, 0.0, 1.0), -p.z, 0.0, 1.0);
}

@fragment
fn ao_composite(in: Pixel) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let color = source_at(pixel).rgb;
    if (depth_at(pixel) >= 0.999999) { return vec4(color, 1.0); }
    let center_depth = view_depth(pixel);
    let size = vec2<i32>(textureDimensions(secondary));
    let half_pixel = vec2<i32>(in.uv * vec2<f32>(size));
    var total = 0.0;
    var weight_sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let sample = textureLoad(secondary, clamp(half_pixel + vec2(x, y), vec2(0), size - 1), 0);
            let spatial = f32((2 - abs(x)) * (2 - abs(y)));
            let weight = spatial * exp(-abs(sample.g - center_depth) / max(post.ao.y * 0.1, 0.01));
            total += sample.r * weight;
            weight_sum += weight;
        }
    }
    let visibility = select(1.0, total / max(weight_sum, 0.00001), weight_sum > 0.00001);
    let shade = clamp(mix(1.0, pow(visibility, post.ao.w), post.ao.x), 0.0, 1.0);
    return vec4(color * shade, 1.0);
}

fn circle_of_confusion(z: f32) -> f32 {
    // shortcut: fog shares the surface/background depth; separate volume depth is needed for independent focus.
    return lens_coc(z, post.dof.xyz, post.screen.y, post.screen.w > 0.5);
}

fn dof_depth(pixel: vec2<i32>) -> f32 {
    let position = view_position(pixel);
    let surface_depth = max(-position.z, 0.1);
    var origin = vec3(position.xy, 0.0);
    var direction = vec3(0.0, 0.0, -1.0);
    if (post.screen.w > 0.5) {
        origin = vec3(0.0);
        direction = position;
    }
    let normal = post.window_normal.xyz;
    let denominator = dot(normal, direction);
    if (denominator >= -0.00001) { return surface_depth; }
    let distance = dot(normal, post.window_center.xyz - origin) / denominator;
    let hit = origin + direction * distance;
    let window_depth = -hit.z;
    if (window_depth < 0.1 || window_depth > 100.0) { return surface_depth; }
    let relative = hit - post.window_center.xyz;
    let up = cross(normal, post.window_right.xyz);
    let local = vec2(dot(relative, post.window_right.xyz), dot(relative, up));
    if (aperture_margin(local, post.window_edges) >= 0.0) { return surface_depth; }
    // The aperture's black surround occludes at the window, not at the hidden rear mountains.
    // Use this proxy only for the lens; AO, fog and lighting retain the real terrain depth.
    return min(surface_depth, window_depth);
}

@fragment
fn dof_prefilter(in: Pixel) -> @location(0) vec4<f32> {
    let start = vec2<i32>(in.position.xy) * 2;
    var color = vec3(0.0);
    var nearest = 100.0;
    for (var y = 0; y < 2; y++) {
        for (var x = 0; x < 2; x++) {
            let p = start + vec2(x, y);
            color += source_at(p).rgb;
            nearest = min(nearest, dof_depth(p));
        }
    }
    return vec4(color * 0.25, circle_of_confusion(nearest));
}

@fragment
fn dof_tiles(in: Pixel) -> @location(0) vec4<f32> {
    let start = vec2<i32>(in.position.xy) * 8;
    var radius = 0.0;
    var near_radius = 0.0;
    for (var y = 0; y < 8; y++) {
        for (var x = 0; x < 8; x++) {
            let coc = source_at(start + vec2(x, y)).a;
            radius = max(radius, abs(coc));
            near_radius = max(near_radius, -coc);
        }
    }
    return vec4(radius, near_radius, 0.0, 1.0);
}

@fragment
fn dof_dilate(in: Pixel) -> @location(0) vec4<f32> {
    let p = vec2<i32>(in.position.xy);
    var radius = source_at(p).r;
    // A tile spans 16 full-resolution pixels; the UI caps CoC at 32 pixels.
    let reach = i32(ceil(post.dof.z / 16.0));
    for (var y = -reach; y <= reach; y++) {
        for (var x = -reach; x <= reach; x++) {
            radius = max(radius, source_at(p + vec2(x, y)).g);
        }
    }
    return vec4(radius, 0.0, 0.0, 1.0);
}

@fragment
fn dof_gather(in: Pixel) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let center = source_at(pixel);
    let radius = textureLoad(secondary, pixel / 8, 0).r;
    if (radius < 0.5) { return vec4(center.rgb, 0.0); }
    let count = i32(clamp(radius * radius * 0.6, 8.0, 48.0));
    let rotation = hash(floor(in.position.xy)) * 6.2831853;
    var sum = center.rgb;
    var weights = 1.0;
    var foreground = 0.0;
    for (var i = 0; i < count; i++) {
        let r = radius * sqrt((f32(i) + 0.5) / f32(count));
        let angle = f32(i) * 2.39996323 + rotation;
        let sample = textureSampleLevel(source, linear_sampler, in.uv + vec2(cos(angle), sin(angle)) * r / post.screen.xy, 0.0);
        // Far blur cannot spread over a nearer surface that is in focus.
        let spread = select(min(abs(sample.a), abs(center.a)), abs(sample.a), sample.a < center.a);
        let weight = clamp((spread - r) * 0.5 + 0.5, 0.0, 1.0) * step(0.5, spread);
        sum += sample.rgb * weight;
        weights += weight;
        if (sample.a < center.a - 0.5 && abs(sample.a) > abs(center.a)) { foreground += weight; }
    }
    return vec4(sum / weights, clamp(foreground * 4.0 / weights, 0.0, 1.0));
}

@fragment
fn dof_composite(in: Pixel) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(in.position.xy);
    let sharp = source_at(pixel).rgb;
    let blur = textureSampleLevel(secondary, linear_sampler, in.uv, 0.0);
    let coc = circle_of_confusion(dof_depth(pixel));
    let amount = max(smoothstep(0.5, 1.5, abs(coc)), blur.a);
    return vec4(mix(sharp, blur.rgb, amount), 1.0);
}

fn bright_part(color: vec3<f32>) -> vec3<f32> {
    let luminance = dot(color, vec3(0.2126, 0.7152, 0.0722));
    let threshold = post.bloom.z;
    let knee = max(0.02, threshold * 0.25);
    let soft = clamp(luminance - threshold + knee, 0.0, 2.0 * knee);
    let contribution = max(luminance - threshold, soft * soft / (4.0 * knee));
    return color * clamp(contribution / max(luminance, 0.0001), 0.0, 1.0);
}

fn downsample(uv: vec2<f32>, extract: bool) -> vec3<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(source));
    var sum = vec3(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            var color = textureSampleLevel(source, linear_sampler, uv + vec2(f32(x), f32(y)) * texel, 0.0).rgb;
            if (extract) { color = bright_part(color); }
            sum += color * f32((2 - abs(x)) * (2 - abs(y)));
        }
    }
    return sum / 16.0;
}

@fragment
fn bloom_prefilter(in: Pixel) -> @location(0) vec4<f32> { return vec4(downsample(in.uv, true), 1.0); }
@fragment
fn bloom_down(in: Pixel) -> @location(0) vec4<f32> { return vec4(downsample(in.uv, false), 1.0); }

@fragment
fn bloom_up(in: Pixel) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(secondary));
    var sum = vec3(0.0);
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            sum += textureSampleLevel(secondary, linear_sampler, in.uv + vec2(f32(x), f32(y)) * texel, 0.0).rgb * f32((2 - abs(x)) * (2 - abs(y)));
        }
    }
    let high = textureSampleLevel(source, linear_sampler, in.uv, 0.0).rgb;
    return vec4(mix(high, sum / 16.0, post.bloom.y), 1.0);
}

fn linear_to_srgb(color: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(color, vec3(1.0 / 2.4)) - 0.055, color * 12.92, color <= vec3(0.0031308));
}
fn srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    return select(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, color <= vec3(0.04045));
}
fn grain_hash(cell: vec2<u32>, seed: u32) -> f32 {
    var h = cell.x * 374761393u + cell.y * 668265263u + seed * 1442695041u;
    h = (h ^ (h >> 13u)) * 1274126177u;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777216.0;
}

@fragment
fn post_finish(in: Pixel) -> @location(0) vec4<f32> {
    var color = source_at(vec2<i32>(in.position.xy)).rgb;
    if (post.bloom.x > 0.0) {
        let bloom = textureSampleLevel(secondary, linear_sampler, in.uv, 0.0).rgb;
        // Redistribute highlights instead of adding exposure to the already bright aperture.
        color += (bloom - bright_part(color)) * post.bloom.x;
    }
    var srgb = linear_to_srgb(clamp(color, vec3(0.0), vec3(1.0)));
    if (post.grain.x > 0.0) {
        let cell = vec2<u32>(floor(in.position.xy / max(post.grain.y, 1.0)));
        let seed = u32(post.grain.z);
        // Sum two independent hashes for a bell-shaped monochrome silver-halide grain response.
        let n = grain_hash(cell, seed) + grain_hash(cell + vec2(17u, 31u), seed ^ 0x9e3779b9u) - 1.0;
        let luma = dot(srgb, vec3(0.2126, 0.7152, 0.0722));
        let highlight_protect = 1.0 - smoothstep(0.75, 0.99, luma);
        let response = mix(0.28, 1.0, smoothstep(0.0, 0.25, luma)) * highlight_protect;
        srgb = clamp(srgb + vec3(n * post.grain.x * response), vec3(0.0), vec3(1.0));
    }
    color = select(srgb, srgb_to_linear(srgb), OUTPUT_SRGB_ATTACHMENT);
    return vec4(color, 1.0);
}
