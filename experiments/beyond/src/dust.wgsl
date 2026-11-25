struct Mote {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) light: f32,
    @location(2) @interpolate(flat) softness: f32,
};

const TILE_FADE_START: f32 = 0.43;

fn dust_random(index: u32) -> f32 {
    var h = (index ^ (index >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777216.0;
}

@vertex fn dust_vertex(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Mote {
    var out: Mote;
    out.position = vec4(2.0, 2.0, 2.0, 1.0);
    let axis = beam_axis();
    if (axis.z <= 0.0) { return out; }

    let id = instance * 4u + 1u;
    let seed = vec3(dust_random(id), dust_random(id + 1u), dust_random(id + 2u));
    let grain = dust_random(id + 3u);
    let phase = view.dust.z;
    let drift = phase * vec3(0.76, 0.22, 0.4)
        + 0.18 * sin(seed.yzx * 6.2831853 + phase * vec3(1.7, 1.2, 1.5));
    // Select a nearby copy of each world-space mote. Moving the window changes its light, not its path.
    let period = vec3(20.0, 12.0, 12.0);
    let mid = 0.5 * BEAM_LENGTH;
    var center = view.window_center.xyz + axis * mid + vec3(view.window_size.zw * beam_scale(mid), 0.0);
    if (view.window_center.w > 0.0) {
        // For a wide gesture, select mote copies across the beam using the same world-space period.
        let bounds = beam_bounds(axis);
        let first = bounds.lower.xy + period.xy * TILE_FADE_START;
        let last = bounds.upper.xy - period.xy * TILE_FADE_START;
        let placement = vec2(dust_random(~id), dust_random(~(id + 1u)));
        center = vec3(select(center.xy, mix(first, last, placement), last > first), center.z);
    }
    let tile = fract(seed + (drift - center) / period + 0.5) - 0.5;
    let p = center + tile * period;
    let envelope = beam_envelope(p, axis);
    if (envelope <= 0.0) { return out; }

    let grid_position = p.xz / view.grid.y + (view.grid.x - 1.0) * 0.5;
    var floor_y = 0.0;
    if (all(grid_position >= vec2(0.0)) && all(grid_position <= vec2(view.grid.x - 1.0))) {
        floor_y = height_at(grid_position) * view.grid.y;
    }
    let clearance = smoothstep(0.0, 0.15, p.y - floor_y);
    let world = vec4(p, 1.0);
    let clip = view.matrix * world;
    if (clearance <= 0.0 || clip.z <= 0.0 || clip.z >= clip.w) { return out; }

    let depth = dot(view.camera_depth, world);
    let blur = abs(lens_coc(depth, view.lens.xyz, view.screen.y, view.eye.w > 0.5));
    let core = min(16.0, view.dust.y * (0.45 + 1.8 * grain * grain) * view.dust.w / clip.w);
    let radius = max(1.0, sqrt(core * core + blur * blur));
    let wrap_fade = 1.0 - smoothstep(TILE_FADE_START, 0.5, max(abs(tile.x), max(abs(tile.y), abs(tile.z))));
    let glint = 0.7 + 0.3 * sin(seed.z * 6.2831853 + phase * (1.0 + grain));
    out.light = view.dust.x * envelope * beam_illumination(p) * clearance * wrap_fade
        * glint * (core * core) / (radius * radius);
    out.softness = smoothstep(0.5, 3.0, blur);
    let corners = array(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0),
                        vec2(-1.0, 1.0), vec2(1.0, -1.0), vec2(1.0, 1.0));
    out.local = corners[vertex];
    out.position = vec4(clip.xy + out.local * (2.0 * radius / view.screen.xy) * clip.w, clip.zw);
    return out;
}

@fragment fn dust_fragment(in: Mote) -> @location(0) vec4<f32> {
    let r = length(in.local);
    if (r >= 1.0) { discard; }
    let samples = textureNumSamples(scene_depth);
    var visible = 0.0;
    for (var i = 0u; i < samples; i++) {
        let depth = textureLoad(scene_depth, vec2<i32>(in.position.xy), i32(i));
        visible += select(0.0, 1.0, in.position.z < depth);
    }
    let speck = 1.0 - smoothstep(0.0, 1.0, r);
    let disc = (0.8 + 0.2 * smoothstep(0.45, 0.85, r)) * (1.0 - smoothstep(0.72, 1.0, r));
    let light = in.light * mix(speck, disc, in.softness) * visible / f32(samples);
    // Zero alpha adds scattered light with the shared premultiplied blend and preserves the scene alpha.
    return vec4(vec3(light), 0.0);
}
