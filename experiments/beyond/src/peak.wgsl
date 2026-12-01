@group(0) @binding(2) var<storage, read_write> peak: vec4<f32>;
var<workgroup> peak_heights: array<f32, 256>;
var<workgroup> peak_indices: array<u32, 256>;

@compute @workgroup_size(256)
fn cs_main(@builtin(local_invocation_index) lane: u32) {
    let size = u32(view.grid.x);
    var best_height = -3.402823e38;
    var best_index = 0u;
    for (var i = lane; i < size * size; i += 256u) {
        let height = mix(heights[i].x, heights[i].y, view.screen.z);
        if (height > best_height) {
            best_height = height;
            best_index = i;
        }
    }
    peak_heights[lane] = best_height;
    peak_indices[lane] = best_index;
    workgroupBarrier();
    for (var stride = 128u; stride > 0u; stride /= 2u) {
        if (lane < stride) {
            let other = lane + stride;
            if (peak_heights[other] > peak_heights[lane]
                || (peak_heights[other] == peak_heights[lane] && peak_indices[other] < peak_indices[lane])) {
                peak_heights[lane] = peak_heights[other];
                peak_indices[lane] = peak_indices[other];
            }
        }
        workgroupBarrier();
    }
    if (lane == 0u) {
        let p = vec2<f32>(f32(peak_indices[0] % size), f32(peak_indices[0] / size));
        let xz = (p - vec2((view.grid.x - 1.0) * 0.5)) * view.grid.y;
        peak = vec4(xz.x, peak_heights[0] * view.grid.y, xz.y, 1.0);
    }
}
