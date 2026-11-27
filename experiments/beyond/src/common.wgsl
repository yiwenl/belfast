struct View {
    matrix: mat4x4<f32>,
    eye: vec4<f32>, // position (w=1) or direction toward the orthographic camera (w=0)
    light: vec4<f32>,
    grid: vec4<f32>,
    screen: vec4<f32>, // viewport size, initial terrain, height-map mode
    mesh_color: vec4<f32>,
    env_x: vec4<f32>,
    env_y: vec4<f32>,
    env_z: vec4<f32>,
    sun_color: vec4<f32>,
    surface: vec4<f32>, // roughness, metallic, environment strength, shadows
    window_center: vec4<f32>, // XYZ and polygon area (zero for a regular rectangle)
    window_size: vec4<f32>, // bounding box size and its offset from center
    window_edges: array<vec4<f32>, 4>, // relative corner XY, inward unit normal XY
    area_light: vec4<f32>, // emitted radiance, terrain shadows, fast area shadows, padding
    height_detail: vec4<f32>, // displacement in world units (zero disables), UV scale, micro-normal strength, padding
    base: vec4<f32>, // bottom Y in world units, below the camera frustum
    inverse_matrix: mat4x4<f32>,
    fog: vec4<f32>, // density, noise frequency, accumulated drift, tan(vertical spread half-angle)
    dust: vec4<f32>, // intensity, world-space radius, accumulated drift, leak spread
    lens: vec4<f32>, // focus distance, active aperture, maximum blur in pixels, projection scale in pixels
    camera_depth: vec4<f32>, // dot with homogeneous world position for axial focus distance
};
@group(0) @binding(0) var<uniform> view: View;
@group(0) @binding(1) var<storage, read> heights: array<vec4<f32>>;

fn cell(p: vec2<i32>) -> vec4<f32> {
    let q = vec2<u32>(clamp(p, vec2(0), vec2(i32(view.grid.x) - 1)));
    return heights[q.x + q.y * u32(view.grid.x)];
}
fn selected_height(p: vec2<i32>) -> f32 {
    let h = cell(p);
    return mix(h.x, h.y, view.screen.z);
}
fn height_at(p: vec2<f32>) -> f32 {
    let q = vec2<i32>(floor(p));
    let f = fract(p);
    let a = selected_height(q);
    let b = selected_height(q + vec2(1, 0));
    let c = selected_height(q + vec2(0, 1));
    let d = selected_height(q + vec2(1, 1));
    // Match the mesh diagonal when sampling between height-field vertices.
    if (f.x + f.y <= 1.0) { return a * (1.0 - f.x - f.y) + b * f.x + c * f.y; }
    return d * (f.x + f.y - 1.0) + b * (1.0 - f.y) + c * (1.0 - f.x);
}
fn world_position(p: vec2<f32>) -> vec3<f32> {
    let xz = (p - vec2((view.grid.x - 1.0) * 0.5)) * view.grid.y;
    return vec3(xz.x, height_at(p) * view.grid.y, xz.y);
}
fn normal_at(p: vec2<f32>) -> vec3<f32> {
    return normalize(vec3(height_at(p - vec2(1.0, 0.0)) - height_at(p + vec2(1.0, 0.0)), 2.0,
        height_at(p - vec2(0.0, 1.0)) - height_at(p + vec2(0.0, 1.0))));
}
fn terrain_shadow(position: vec3<f32>) -> f32 {
    if (view.surface.w < 0.5) { return 1.0; }
    for (var i = 1u; i < 45u; i++) {
        let ray = position + view.light.xyz * (f32(i) * 0.19);
        let p = ray.xz / view.grid.y + vec2((view.grid.x - 1.0) * 0.5);
        if (any(p < vec2(0.0)) || any(p > vec2(view.grid.x - 1.0))) { break; }
        if (height_at(p) * view.grid.y > ray.y + 0.035) { return 0.4; }
    }
    return 1.0;
}
fn window_margin(world_xy: vec2<f32>) -> f32 {
    let relative = world_xy - view.window_center.xy;
    if (view.window_center.w == 0.0) {
        let margin = view.window_size.xy * 0.5 - abs(relative);
        return min(margin.x, margin.y);
    }
    return aperture_margin(relative, view.window_edges);
}
fn through_window(position: vec3<f32>) -> bool {
    if (position.z >= view.window_center.z) { return false; }
    let toward_camera = view.eye.xyz - position * view.eye.w;
    if (toward_camera.z <= 0.00001) { return false; }
    let t = (view.window_center.z - position.z) / toward_camera.z;
    let hit = position + toward_camera * t;
    let clip = view.matrix * vec4(hit, 1.0);
    // Reject intersections behind the camera or outside its near/far planes.
    if (clip.w <= 0.0 || clip.z < 0.0 || clip.z > clip.w) { return false; }
    return window_margin(hit.xy) >= 0.0;
}
fn rock_hash(p: vec2<i32>) -> f32 {
    let q = vec2<u32>(bitcast<u32>(p.x), bitcast<u32>(p.y));
    var n = q.x * 374761393u + q.y * 668265263u;
    n = (n ^ (n >> 13u)) * 1274126177u;
    return f32((n ^ (n >> 16u)) >> 8u) / 8388608.0 - 1.0;
}
fn rock_noise_deriv(p: vec2<f32>) -> vec3<f32> {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * f * (f * (f * 6.0 - 15.0) + 10.0);
    let du = 30.0 * f * f * (f * (f - 2.0) + 1.0);
    let a = rock_hash(i);
    let b = rock_hash(i + vec2(1, 0));
    let c = rock_hash(i + vec2(0, 1));
    let d = rock_hash(i + vec2(1, 1));
    let k1 = b - a;
    let k2 = c - a;
    let k3 = a - b - c + d;
    return vec3(
        a + k1 * u.x + k2 * u.y + k3 * u.x * u.y,
        du.x * (k1 + k3 * u.y),
        du.y * (k2 + k3 * u.x),
    );
}
// Returns (ridged_height_centered, d/dx, d/dz) in world XZ; footprint fades octaves near Nyquist.
fn ridged_rock(p: vec2<f32>, base_freq: f32, octaves: u32, footprint: f32) -> vec3<f32> {
    let octave_rot = mat2x2<f32>(vec2(0.8, 0.6), vec2(-0.6, 0.8));
    var q = p * base_freq;
    var rot = mat2x2<f32>(vec2(1.0, 0.0), vec2(0.0, 1.0));
    var freq = base_freq;
    var amp = 0.55;
    var sum = 0.0;
    var grad = vec2(0.0);
    var norm = 0.0;
    for (var i = 0u; i < octaves; i++) {
        let fade = select(1.0, 1.0 - smoothstep(0.22, 0.68, footprint * freq), footprint > 0.0);
        if (fade <= 0.001) { break; }
        let n = rock_noise_deriv(q);
        // Smooth abs keeps ridges razor-like without gradient singularities at zero crossings.
        let a = sqrt(n.x * n.x + 0.005);
        let ridge = 1.0 - a;
        let r2 = ridge * ridge;
        let dr2 = (2.0 * ridge * (-n.x / a)) * n.yz;
        let w = amp * fade;
        sum += (r2 - 0.36) * w;
        grad += (transpose(rot) * dr2) * (freq * w);
        norm += w;
        q = (octave_rot * q) * 2.03 + vec2(17.3, 31.7);
        rot = octave_rot * rot;
        freq *= 2.03;
        amp *= 0.54;
    }
    return vec3(sum / max(norm, 0.001), grad);
}
