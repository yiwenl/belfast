@group(0) @binding(0) var depth: texture_depth_multisampled_2d;

@vertex
fn post_vertex(@builtin(vertex_index) id: u32) -> @builtin(position) vec4<f32> {
    let p = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    return vec4(p[id], 0.0, 1.0);
}

@fragment
fn resolve_depth(@builtin(position) p: vec4<f32>) -> @location(0) f32 {
    var nearest = 1.0;
    for (var sample = 0; sample < 4; sample++) {
        nearest = min(nearest, textureLoad(depth, vec2<i32>(p.xy), sample));
    }
    return nearest;
}
