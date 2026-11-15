@group(0) @binding(2) var<storage, read_write> display_heights: array<vec4<f32>>;
@group(0) @binding(3) var noise_height_map: texture_2d<f32>;
@group(0) @binding(4) var height_sampler: sampler;

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = u32(view.grid.x);
    if (any(id.xy >= vec2(size))) { return; }
    let index = id.x + id.y * size;
    var height = heights[index];
    if (view.height_detail.x > 0.0) {
        let uv = vec2<f32>(id.xy) / (view.grid.x - 1.0) * view.height_detail.y;
        let noise = textureSampleLevel(noise_height_map, height_sampler, uv, 0.0).r;
        let displacement = noise * view.height_detail.x / view.grid.y;
        // Keep simulation channels intact; both displayed height states get the same detail.
        height.x += displacement;
        height.y += displacement;
    }
    display_heights[index] = height;
}
