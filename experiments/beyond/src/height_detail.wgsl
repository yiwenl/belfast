@group(0) @binding(2) var<storage, read_write> display_heights: array<vec4<f32>>;

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = u32(view.grid.x);
    if (any(id.xy >= vec2(size))) { return; }
    let index = id.x + id.y * size;
    var height = heights[index];
    if (view.height_detail.x > 0.0) {
        let p = (vec2<f32>(id.xy) - vec2((view.grid.x - 1.0) * 0.5)) * view.grid.y;
        // Domain-warped ridged multifractal carves crisp crags up to mesh resolution.
        let warp = vec2(rock_noise_deriv(p * 1.15 + vec2(9.2, 4.7)).x,
                        rock_noise_deriv(p * 1.15 + vec2(27.1, 13.4)).x);
        let rock = ridged_rock(p + warp * 0.16, view.height_detail.y * 0.55, 4u, 0.0).x;
        let relief = mix(0.35, 1.0, smoothstep(0.05, 0.55, height.x * view.grid.y));
        let displacement = rock * relief * view.height_detail.x / view.grid.y;
        // Keep simulation channels intact; both displayed height states get the same detail.
        height.x += displacement;
        height.y += displacement;
    }
    display_heights[index] = height;
}
