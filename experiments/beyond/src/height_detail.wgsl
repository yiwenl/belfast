@group(0) @binding(2) var<storage, read_write> display_heights: array<vec4<f32>>;
@group(0) @binding(3) var detail_map: texture_2d<f32>;
@group(0) @binding(4) var detail_sampler: sampler;

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = u32(view.grid.x);
    if (any(id.xy >= vec2(size))) { return; }
    let index = id.x + id.y * size;
    var height = heights[index];
    if (view.height_detail.x > 0.0) {
        let uv = vec2<f32>(id.xy) / (view.grid.x - 1.0) * view.height_detail.y;
        // Sample the mip matching the 512 grid so 4K detail displaces cleanly without vertex aliasing.
        let tex_size = f32(textureDimensions(detail_map, 0).x);
        let lod = max(log2(tex_size * view.height_detail.y / view.grid.x), 0.0);
        let sample = textureSampleLevel(detail_map, detail_sampler, uv, lod).r * 2.0 - 1.0;
        let relief = mix(0.25, 1.0, smoothstep(0.05, 0.5, height.x * view.grid.y));
        let displacement = sample * relief * view.height_detail.x / view.grid.y;
        // Keep simulation channels intact; both displayed height states get the same detail.
        height.x += displacement;
        height.y += displacement;
    }
    display_heights[index] = height;
}
