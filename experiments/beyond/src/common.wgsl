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
