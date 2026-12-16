@group(0) @binding(0) var<uniform> view_projection: mat4x4<f32>;
@group(0) @binding(1) var<storage, read> filaments: array<vec4<f32>>;

struct DebugVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) color: vec3<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32, @builtin(instance_index) ring: u32) -> DebugVertex {
    // Each pair forms one segment; wrap the last endpoint to close this ring only.
    let vertex = (index / 2u + index % 2u) % VERTICES_PER_RING;
    let point = filaments[ring * VERTICES_PER_RING + vertex].xyz;
    let colors = array<vec3<f32>, 6>(
        vec3<f32>(0.025, 0.16, 0.38),
        vec3<f32>(0.45, 0.035, 0.02),
        vec3<f32>(0.24, 0.03, 0.34),
        vec3<f32>(0.01, 0.24, 0.20),
        vec3<f32>(0.16, 0.07, 0.025),
        vec3<f32>(0.10, 0.04, 0.45),
    );
    var out: DebugVertex;
    out.position = view_projection * vec4<f32>(point, 1.0);
    out.color = colors[ring % 6u];
    return out;
}

@fragment
fn fs_main(in: DebugVertex) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
