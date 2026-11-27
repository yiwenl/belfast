struct Mote {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) @interpolate(flat) light: f32,
};

const TILE_FADE_START: f32 = 0.43;

fn dust_random(index: u32) -> f32 {
    var h = (index ^ (index >> 16u)) * 0x7feb352du;
    h = (h ^ (h >> 15u)) * 0x846ca68bu;
    return f32((h ^ (h >> 16u)) >> 8u) / 16777216.0;
}

// Returns (closest_relative_xy, squared_distance_outside_aperture) for both rectangles and 4-corner quads.
fn aperture_closest(relative: vec2<f32>) -> vec3<f32> {
    if (view.window_center.w == 0.0) {
        let half_w = view.window_size.xy * 0.5;
        let closest = clamp(relative, -half_w, half_w);
        let diff = relative - closest;
        return vec3(closest, dot(diff, diff));
    }
    if (aperture_margin(relative, view.window_edges) >= 0.0) {
        return vec3(relative, 0.0);
    }
    var best = view.window_edges[0].xy;
    var best_d2 = 1e20;
    for (var i = 0u; i < 4u; i++) {
        let a = view.window_edges[i].xy;
        let b = view.window_edges[(i + 1u) % 4u].xy;
        let ab = b - a;
        let t = clamp(dot(relative - a, ab) / max(dot(ab, ab), 0.000001), 0.0, 1.0);
        let q = a + ab * t;
        let d = relative - q;
        let d2 = dot(d, d);
        if (d2 < best_d2) {
            best_d2 = d2;
            best = q;
        }
    }
    return vec3(best, best_d2);
}

@vertex fn dust_vertex(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Mote {
    var out: Mote;
    out.position = vec4(2.0, 2.0, 2.0, 1.0);
    let toward_camera = view.eye.xyz - view.window_center.xyz * view.eye.w;
    if (toward_camera.z <= 0.00001) { return out; }

    let id = instance * 5u + 1u;
    let seed = vec3(dust_random(id), dust_random(id + 1u), dust_random(id + 2u));
    let survive_r = dust_random(id + 3u);
    let grain = dust_random(id + 4u);
    let phase = view.dust.z;
    let drift = phase * vec3(0.28, 0.14, 0.42)
        + 0.14 * sin(seed.yzx * 6.2831853 + phase * vec3(1.3, 0.9, 1.1));

    let area = select(view.window_size.x * view.window_size.y, view.window_center.w, view.window_center.w > 0.0);
    let size_scale = clamp(sqrt(max(area, 0.05)) / 4.18, 0.38, 1.75);
    let spread = max(view.dust.w, 0.15) * size_scale;

    // Two fixed-period world-space layers: dense rim halo near the aperture + deeper valley spill.
    // Because period is constant in world space, resizing/moving the window never stretches particles.
    let is_near = (instance % 10u) < 7u;
    let period = select(vec3(18.0, 12.5, 6.8), vec3(9.5, 6.8, 2.0), is_near);
    let z_mid = view.window_center.z + select(3.35, 0.95, is_near);
    let win_xy = view.window_center.xy + view.window_size.zw;
    let box_half = view.window_size.xy * 0.5 + vec2(spread * select(2.6, 1.8, is_near));
    let span = max(box_half - period.xy * TILE_FADE_START, vec2(0.0));
    let placement = vec2(dust_random(~id), dust_random(~(id + 1u))) * 2.0 - 1.0;
    let center = vec3(win_xy + span * placement, z_mid);

    let tile = fract(seed + (drift - center) / period + 0.5) - 0.5;
    let p = center + tile * period;
    let dz = p.z - view.window_center.z;
    if (dz <= 0.0) { return out; }

    let relative = p.xy - view.window_center.xy;
    let closest = aperture_closest(relative);
    // Light streams further forward (+Z) into the valley than it spills sideways around the frame.
    let aniso_d = sqrt(closest.z + (dz * 0.58) * (dz * 0.58));
    let radial = exp(-aniso_d / spread) / (1.0 + (aniso_d * aniso_d) / (spread * spread * 0.45));
    let margin = window_margin(p.xy);
    // Keep rear mountains readable deep inside the opening while preserving dense rim glow and valley haze.
    let inner_atten = mix(1.0, 0.28, smoothstep(0.0, 0.75, margin) * (1.0 - smoothstep(0.0, 2.2, dz)));
    let noise_uv = (p - vec3(0.5, 0.1, 0.25) * phase) * 0.065;
    let wisp = 0.65 + 0.7 * textureSampleLevel(density_noise, noise_sampler, noise_uv, 0.0).r;
    let front_ramp = smoothstep(0.0, 0.05, dz);
    let spill = radial * inner_atten * wisp * front_ramp;

    // Stochastic survival turns smooth falloff into dense rim stipple dissolving into sparse dark-sky motes.
    let survival = smoothstep(survive_r * 0.55, survive_r * 0.55 + 0.28, spill);
    if (survival <= 0.001) { return out; }

    let grid_position = p.xz / view.grid.y + (view.grid.x - 1.0) * 0.5;
    var floor_y = -100.0;
    if (all(grid_position >= vec2(0.0)) && all(grid_position <= vec2(view.grid.x - 1.0))) {
        floor_y = height_at(grid_position) * view.grid.y;
    }
    let clearance = smoothstep(0.0, 0.08, p.y - floor_y);
    let world = vec4(p, 1.0);
    let clip = view.matrix * world;
    if (clearance <= 0.0 || clip.z <= 0.0 || clip.z >= clip.w) { return out; }

    var shadow_vis = 1.0;
    if (view.area_light.y > 0.5) {
        let emitter = vec3(view.window_center.xy + closest.xy, view.window_center.z);
        // shortcut: 6-step volumetric shadow ray can miss thin ridges; raise steps if light leaks through crests.
        for (var step = 1u; step <= 6u; step++) {
            let ray = mix(p, emitter, f32(step) / 7.0);
            let gp = ray.xz / view.grid.y + (view.grid.x - 1.0) * 0.5;
            if (any(gp < vec2(0.0)) || any(gp > vec2(view.grid.x - 1.0))) { continue; }
            if (height_at(gp) * view.grid.y > ray.y + 0.02) {
                shadow_vis = 0.14;
                break;
            }
        }
    }

    let core = clamp(view.dust.y * (0.45 + 1.35 * grain * grain) * view.lens.w / clip.w, 0.35, 3.2);
    let radius = max(1.15, core);
    let wrap_fade = 1.0 - smoothstep(TILE_FADE_START, 0.5, max(abs(tile.x), max(abs(tile.y), abs(tile.z))));
    let glint = 0.65 + 0.35 * sin(seed.z * 6.2831853 + phase * (1.2 + grain));
    let spark = 0.35 + 1.45 * grain * grain;
    let area_light = min(view.area_light.x * 0.18, 1.4);
    let layer_gain = select(0.75, 1.0, is_near);
    out.light = view.dust.x * area_light * spill * survival * shadow_vis * clearance
        * wrap_fade * glint * spark * layer_gain * (core * core) / (radius * radius);

    let corners = array(vec2(0.0, 2.0), vec2(-1.7320508, -1.0), vec2(1.7320508, -1.0));
    out.local = corners[vertex];
    out.position = vec4(clip.xy + out.local * (2.0 * radius / view.screen.xy) * clip.w, clip.zw);
    return out;
}

@fragment fn dust_fragment(in: Mote) -> @location(0) vec4<f32> {
    let r2 = dot(in.local, in.local);
    if (r2 >= 1.0) { discard; }
    let samples = textureNumSamples(scene_depth);
    var visible = 0.0;
    for (var i = 0u; i < samples; i++) {
        let depth = textureLoad(scene_depth, vec2<i32>(in.position.xy), i32(i));
        visible += select(0.0, 1.0, in.position.z < depth);
    }
    if (visible <= 0.0) { discard; }
    let falloff = (1.0 - r2) * (1.0 - r2);
    let light = in.light * falloff * visible / f32(samples);
    // Zero alpha adds scattered light with the shared premultiplied blend and preserves the scene alpha.
    return vec4(vec3(light), 0.0);
}
