struct Vertex {
    @invariant @builtin(position) position: vec4<f32>,
    @location(0) grid_position: vec2<f32>,
    @location(1) world_position: vec3<f32>,
    @location(2) @interpolate(flat) is_base: u32,
};
fn base_vertex(id: u32) -> Vertex {
    let side = u32(view.grid.x) - 1u;
    let wall_vertices = side * 4u * 6u;
    let bottom = view.base.x;
    let corners = array<vec2<u32>, 6>(vec2(0u, 0u), vec2(0u, 1u), vec2(1u, 0u), vec2(1u, 0u), vec2(0u, 1u), vec2(1u, 1u));
    var out: Vertex;
    if (id < wall_vertices) {
        let edge = id / (side * 6u);
        let corner = corners[id % 6u];
        let starts = array<vec2<f32>, 4>(vec2(0.0), vec2(f32(side), 0.0), vec2(f32(side)), vec2(0.0, f32(side)));
        let directions = array<vec2<f32>, 4>(vec2(1.0, 0.0), vec2(0.0, 1.0), vec2(-1.0, 0.0), vec2(0.0, -1.0));
        let p = starts[edge] + directions[edge] * f32((id / 6u) % side + corner.x);
        // Share every boundary vertex with the displaced terrain to keep the walls sealed.
        out.grid_position = p;
        out.world_position = world_position(p);
        if (corner.y == 0u) { out.world_position.y = bottom; }
    } else {
        // Reverse the surface winding so the bottom faces outward under backface culling.
        let p = vec2<f32>(corners[id - wall_vertices].yx) * f32(side);
        out.grid_position = p;
        out.world_position = world_position(p);
        out.world_position.y = bottom;
    }
    out.position = view.matrix * vec4(out.world_position, 1.0);
    out.is_base = 1u;
    return out;
}
@vertex
fn mesh_vertex(@builtin(vertex_index) id: u32) -> Vertex {
    let side = u32(view.grid.x) - 1u;
    let surface_vertices = side * side * 6u;
    if (id >= surface_vertices) { return base_vertex(id - surface_vertices); }
    let square = id / 6u;
    let corners = array<vec2<u32>, 6>(vec2(0u, 0u), vec2(0u, 1u), vec2(1u, 0u), vec2(1u, 0u), vec2(0u, 1u), vec2(1u, 1u));
    let p = vec2<f32>(vec2(square % side, square / side) + corners[id % 6u]);
    var out: Vertex;
    out.world_position = world_position(p);
    out.position = view.matrix * vec4(out.world_position, 1.0);
    out.grid_position = p;
    out.is_base = 0u;
    return out;
}
fn pbr_output(color: vec3<f32>) -> vec3<f32> {
    // Post-processing filters linear color and performs the display transfer once at the end.
    return tone_map(color);
}
@fragment
fn mesh_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let depth_tolerance = max(fwidth(in.position.z) * 2.0, 0.00001);
    if (in.is_base != 0u) { return vec4(0.0, 0.0, 0.0, 1.0); }
    if (in.world_position.z >= view.window_center.z) {
        let normal = normal_at(in.grid_position);
        var lit = window_light(normal, in.world_position, in.position.xyz, depth_tolerance);
        let gap = in.world_position.z - view.window_center.z;
        let margin = view.window_size.xy * 0.5 - abs(in.world_position.xy - view.window_center.xy);
        let blend_depth = min(min(view.window_size.x, view.window_size.y) * 0.2, min(margin.x, margin.y));
        let camera_side = view.eye.z - view.window_center.z * view.eye.w;
        if (camera_side > 0.00001 && blend_depth > 0.0 && gap < blend_depth && view.area_light.x > 0.0) {
            // Match the rear at the crossing; taper the transition to zero at the aperture edges.
            let blend = (1.0 - smoothstep(0.0, blend_depth, gap)) * smoothstep(0.0, 1.0, view.area_light.x);
            lit = mix(lit, pbr(normal, in.world_position), blend);
        }
        return vec4(pbr_output(lit), 1.0);
    }
    // Rear terrain outside the aperture stays black and still writes depth.
    if (!through_window(in.world_position)) { return vec4(0.0, 0.0, 0.0, 1.0); }
    let normal = normal_at(in.grid_position);
    return vec4(pbr_output(pbr(normal, in.world_position)), 1.0);
}
@vertex
fn window_vertex(@builtin(vertex_index) id: u32) -> @builtin(position) vec4<f32> {
    let toward_camera = view.eye.xyz - view.window_center.xyz * view.eye.w;
    if (toward_camera.z <= 0.00001) { return vec4(2.0, 2.0, 2.0, 1.0); }
    let corners = array<vec2<f32>, 6>(vec2(-0.5, -0.5), vec2(0.5, -0.5), vec2(-0.5, 0.5), vec2(-0.5, 0.5), vec2(0.5, -0.5), vec2(0.5, 0.5));
    let position = view.window_center.xyz + vec3(corners[id] * view.window_size.xy, 0.0);
    return view.matrix * vec4(position, 1.0);
}
@fragment
fn window_fragment() -> @location(0) vec4<f32> {
    return vec4(1.0);
}

@vertex
fn debug_vertex(@builtin(vertex_index) id: u32) -> Vertex {
    let p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    var out: Vertex;
    out.position = vec4(p[id], 0.0, 1.0);
    out.grid_position = p[id] * 0.5 + 0.5;
    return out;
}
@fragment
fn debug_fragment(in: Vertex) -> @location(0) vec4<f32> {
    let uv = vec2(in.grid_position.x, 1.0 - in.grid_position.y);
    let data = cell(vec2<i32>(uv * (view.grid.x - 1.0)));
    var value = data.x / view.grid.z;
    if (view.screen.w > 0.5 && view.screen.w < 1.5) { value = data.y / view.grid.z; }
    if (view.screen.w > 1.5 && view.screen.w < 2.5) { value = 0.5 + (data.x - data.y) / view.grid.z * 5.0 * view.grid.w; }
    if (view.screen.w > 2.5 && view.screen.w < 3.5) { value = data.z / view.grid.z * 3.0; }
    if (view.screen.w > 3.5) { value = data.w / view.grid.z * 3.0; }
    if (view.screen.w < 1.5 || view.screen.w > 2.5) { value *= view.grid.w; }
    if (any(uv < vec2(0.008)) || any(uv > vec2(0.992))) { value = 0.3; }
    var color = vec3(clamp(value, 0.0, 1.0));
    // Keep the diagnostic's displayed values unchanged by the sRGB attachment.
    if (OUTPUT_SRGB_ATTACHMENT) { color = srgb_to_linear(color); }
    return vec4(color, 1.0);
}
