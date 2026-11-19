// Signed blur radius in render pixels for both the image gather and individual dust motes.
fn lens_coc(depth: f32, lens: vec3<f32>, screen_height: f32, perspective: bool) -> f32 {
    let ratio = (depth - lens.x) / select(lens.x, max(depth, 0.1), perspective);
    return clamp(lens.y * screen_height * ratio, -lens.z, lens.z);
}
