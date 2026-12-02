struct VoxelParams {
    counts: vec4<u32>, // particles, history length, newest slot, visible length
    min_cell: vec4<f32>, // world-space minimum and cell width
    dimensions: vec4<u32>,
    effect: vec4<f32>, // strength, trail thickness, padding
};
struct VoxelParticle {
    pos_size: vec4<f32>,
    velocity: vec4<f32>,
    color: vec4<f32>,
};
@group(0) @binding(0) var<uniform> voxel: VoxelParams;
@group(0) @binding(1) var<storage, read> voxel_history: array<vec4<f32>>;
@group(0) @binding(2) var<storage, read> voxel_seeds: array<VoxelParticle>;
@group(0) @binding(3) var<storage, read_write> voxel_density: array<atomic<u32>>;
@group(0) @binding(4) var voxel_output: texture_storage_3d<rgba16float, write>;

const DENSITY_SCALE = 1048576.0;
const DENSITY_LIMIT = 8388608u;

fn voxel_index(cell: vec3<u32>) -> u32 {
    return cell.x + voxel.dimensions.x * (cell.y + voxel.dimensions.y * cell.z);
}

fn voxel_node(particle: u32, age: u32) -> vec4<f32> {
    let slot = (voxel.counts.z + voxel.counts.y + 1u - voxel.counts.w + age) % voxel.counts.y;
    return voxel_history[particle * voxel.counts.y + slot];
}

fn add_density(index: u32, weight: u32) {
    // Saturation avoids wrapping in dense/high-thickness bundles; these cells are already opaque.
    var previous = atomicLoad(&voxel_density[index]);
    loop {
        if (previous >= DENSITY_LIMIT) { break; }
        let result = atomicCompareExchangeWeak(&voxel_density[index], previous,
            min(previous + weight, DENSITY_LIMIT));
        if (result.exchanged) { break; }
        previous = result.old_value;
    }
}

@compute @workgroup_size(64)
fn splat_trails(@builtin(global_invocation_id) id: vec3<u32>) {
    let segments = voxel.counts.w - 2u;
    let batches = (segments + 7u) / 8u;
    if (id.x >= voxel.counts.x * batches) { return; }
    let particle = id.x / batches;
    let first = (id.x % batches) * 8u;
    let radius = voxel_seeds[particle].pos_size.w * voxel.effect.y;
    let cell_volume = voxel.min_cell.w * voxel.min_cell.w * voxel.min_cell.w;
    var a = voxel_node(particle, first);
    var b = voxel_node(particle, first + 1u);
    var accumulated_index = 0u;
    var accumulated_weight = 0u;
    for (var age = first; age < min(first + 8u, segments); age += 1u) {
        let start = a;
        let end = b;
        a = b;
        b = voxel_node(particle, age + 2u);
        let length = distance(start.xyz, end.xyz);
        // Match the visible tube's generation and discontinuity clipping exactly.
        if (start.w != end.w || end.w != b.w || length > 0.5 || length < 0.000001) { continue; }
        let position = (start.xyz + end.xyz) * 0.5;
        let coordinate = (position - voxel.min_cell.xyz) / voxel.min_cell.w;
        if (any(coordinate < vec3(0.0)) || any(coordinate >= vec3<f32>(voxel.dimensions.xyz))) { continue; }
        let index = voxel_index(vec3<u32>(coordinate));
        // Preserve each segment's quantized volume; batching only reduces contended atomics.
        let weight = u32(round(1.2990381 * radius * radius * length / cell_volume * DENSITY_SCALE));
        if (weight == 0u) { continue; }
        if (accumulated_weight != 0u && index != accumulated_index) {
            add_density(accumulated_index, accumulated_weight);
            accumulated_weight = 0u;
        }
        accumulated_index = index;
        accumulated_weight += weight;
    }
    if (accumulated_weight != 0u) { add_density(accumulated_index, accumulated_weight); }
}

fn density_at(cell: vec3<i32>) -> f32 {
    if (any(cell < vec3(0)) || any(cell >= vec3<i32>(voxel.dimensions.xyz))) { return 0.0; }
    return f32(atomicLoad(&voxel_density[voxel_index(vec3<u32>(cell))])) / DENSITY_SCALE;
}

@compute @workgroup_size(4, 4, 4)
fn resolve_occlusion(@builtin(global_invocation_id) id: vec3<u32>) {
    if (any(id >= voxel.dimensions.xyz)) { return; }
    let directions = array<vec3<i32>, 6>(
        vec3(1,0,0), vec3(-1,0,0), vec3(0,1,0),
        vec3(0,-1,0), vec3(0,0,1), vec3(0,0,-1));
    let cell = vec3<i32>(id);
    var visibility = 0.0;
    for (var ray = 0u; ray < 6u; ray += 1u) {
        let direction = directions[ray];
        // Coarse ambient visibility over 0.5, 1 and 2 world units, without local self-occlusion.
        let density = density_at(cell + direction)
            + 2.0 * density_at(cell + direction * 2)
            + 4.0 * density_at(cell + direction * 4);
        visibility += exp(-density * voxel.min_cell.w * 2.0);
    }
    textureStore(voxel_output, cell, vec4(visibility / 6.0, 0.0, 0.0, 1.0));
}
