struct VoxelDebugParams {
    counts: vec4<u32>,
    min_cell: vec4<f32>,
    dimensions: vec4<u32>,
    effect: vec4<f32>,
};
@group(0) @binding(0) var<uniform> view_projection: mat4x4<f32>;
@group(0) @binding(1) var<uniform> voxel: VoxelDebugParams;
@group(0) @binding(2) var<storage, read> density: array<u32>;

struct VoxelDebugVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) color: vec3<f32>,
};

fn density_color(value: f32) -> vec3<f32> {
    let blue = vec3<f32>(0.0, 0.15, 1.0);
    let cyan = vec3<f32>(0.0, 1.0, 1.0);
    let yellow = vec3<f32>(1.0, 1.0, 0.0);
    let red = vec3<f32>(1.0, 0.0, 0.0);
    if (value < 1.0 / 3.0) { return mix(blue, cyan, value * 3.0); }
    if (value < 2.0 / 3.0) { return mix(cyan, yellow, value * 3.0 - 1.0); }
    return mix(yellow, red, value * 3.0 - 2.0);
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, @builtin(instance_index) index: u32) -> VoxelDebugVertex {
    var out: VoxelDebugVertex;
    let stored = density[index];
    if (stored == 0u) {
        out.position = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        return out;
    }
    let cell = vec3<u32>(index % voxel.dimensions.x,
        (index / voxel.dimensions.x) % voxel.dimensions.y,
        index / (voxel.dimensions.x * voxel.dimensions.y));
    let corner = vec3<f32>(f32(vertex & 1u), f32((vertex >> 1u) & 1u), f32((vertex >> 2u) & 1u));
    // Small gaps reveal individual cells without changing the density they represent.
    let world = voxel.min_cell.xyz
        + (vec3<f32>(cell) + vec3(0.5) + (corner - vec3(0.5)) * 0.92) * voxel.min_cell.w;
    out.position = view_projection * vec4<f32>(world, 1.0);
    let value = sqrt(1.0 - exp(-f32(stored) / 1048576.0 * 8.0));
    out.color = density_color(value);
    return out;
}

@fragment
fn fs_main(in: VoxelDebugVertex) -> @location(0) vec4<f32> {
    return vec4<f32>(in.color, 1.0);
}
