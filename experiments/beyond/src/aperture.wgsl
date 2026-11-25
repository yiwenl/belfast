// Edges are counterclockwise in the window's XY plane, with inward unit normals.
fn aperture_margin(relative: vec2<f32>, edges: array<vec4<f32>, 4>) -> f32 {
    let a = dot(relative - edges[0].xy, edges[0].zw);
    let b = dot(relative - edges[1].xy, edges[1].zw);
    let c = dot(relative - edges[2].xy, edges[2].zw);
    let d = dot(relative - edges[3].xy, edges[3].zw);
    return min(min(a, b), min(c, d));
}
