@group(0) @binding(2) var env_irradiance: texture_2d<f32>;
@group(0) @binding(3) var env_specular: texture_2d<f32>;
@group(0) @binding(4) var env_sampler: sampler;
@group(0) @binding(5) var<storage, read> mountain_peak: vec4<f32>;
@group(0) @binding(6) var detail_normal_map: texture_2d<f32>;

fn terrain_shading_normal(geometric_normal: vec3<f32>, texel_position: vec2<f32>, footprint: f32) -> vec3<f32> {
    // Fade subpixel grains before nearest-texel sampling can turn them into flickering noise.
    let intensity = view.normal_detail.x * (1.0 - smoothstep(0.5, 1.5, footprint));
    if (intensity <= 0.0) { return geometric_normal; }
    let size = vec2<i32>(textureDimensions(detail_normal_map));
    let cell = vec2<i32>(floor(texel_position));
    let texel = ((cell % size) + size) % size;
    let detail = textureLoad(detail_normal_map, texel, 0).xyz;
    let tangent = normalize(vec3(geometric_normal.y, -geometric_normal.x, 0.0));
    let bitangent = cross(tangent, geometric_normal);
    let slope = detail.xy / max(detail.z, 0.001);
    return normalize(geometric_normal + intensity * (tangent * slope.x + bitangent * slope.y));
}

fn srgb_to_linear(color: vec3<f32>) -> vec3<f32> {
    return select(pow((color + 0.055) / 1.055, vec3(2.4)), color / 12.92, color <= vec3(0.04045));
}
fn linear_to_srgb(color: vec3<f32>) -> vec3<f32> {
    return select(1.055 * pow(color, vec3(1.0 / 2.4)) - 0.055, color * 12.92, color <= vec3(0.0031308));
}
fn tone_map(color: vec3<f32>) -> vec3<f32> {
    let x = max(color, vec3(0.0));
    // ACES fitted curve keeps HDR highlights within the SDR canvas range.
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3(0.0), vec3(1.0));
}
fn hdr_uv(world_dir: vec3<f32>) -> vec2<f32> {
    let d = normalize(vec3(
        dot(view.env_x.xyz, world_dir),
        dot(view.env_y.xyz, world_dir),
        dot(view.env_z.xyz, world_dir),
    ));
    return vec2(
        atan2(d.z, d.x) * 0.15915494 + 0.5,
        acos(clamp(d.y, -1.0, 1.0)) * 0.31830989,
    );
}
fn pbr(normal: vec3<f32>, position: vec3<f32>) -> vec3<f32> {
    let shadow = terrain_shadow(position);
    let env_gain = view.surface.z;
    // Add the sun extracted from the HDR back into its environment lighting.
    let sun_cosine = max(dot(normal, view.light.xyz), 0.0);
    let direct = sun_cosine * env_gain * shadow;
    let env = textureSampleLevel(env_irradiance, env_sampler, hdr_uv(normal), 0.0).rgb * env_gain;
    let view_dir = normalize(view.eye.xyz - position * view.eye.w);
    let ndotv = max(dot(normal, view_dir), 0.001);
    let reflection = reflect(-view_dir, normal);
    let albedo = srgb_to_linear(view.mesh_color.rgb);
    let fresnel_base = mix(vec3(0.04), albedo, view.surface.y);
    let roughness = clamp(view.surface.x, 0.0, 1.0);
    // The unfiltered grazing Fresnel made even fully rough dark surfaces turn glossy white.
    let fresnel_grazing = max(vec3(1.0 - roughness), fresnel_base);
    let fresnel = fresnel_base + (fresnel_grazing - fresnel_base) * pow(1.0 - ndotv, 5.0);
    // The stored specular is the sharpest prefilter. Roughness broadens it without erasing it.
    let gloss = 1.0 - roughness;
    let sharp = textureSampleLevel(env_specular, env_sampler, hdr_uv(reflection), 0.0).rgb * env_gain;
    let sun_highlight = smoothstep(0.9, 0.99, max(dot(reflection, view.light.xyz), 0.0));
    let rough_env = env + view.sun_color.rgb * env_gain * sun_cosine * shadow;
    let specular = mix(rough_env, sharp * mix(1.0, shadow, sun_highlight), gloss) * fresnel;
    let diffuse = (1.0 - view.surface.y) * (1.0 - fresnel) * (env + direct * view.sun_color.rgb);
    return albedo * diffuse + specular;
}

fn window_light_visibility(position: vec3<f32>, normal: vec3<f32>, emitter: vec3<f32>) -> f32 {
    if (view.area_light.y < 0.5) { return 1.0; }
    // Keep the shadow origin above the surface and on the emitting side of the window.
    let bias = min(view.grid.y * 0.6, (position.z - view.window_center.z) * 0.25);
    let origin = position + normal * bias;
    for (var step = 1u; step <= 32u; step++) {
        let ray = mix(origin, emitter, f32(step) / 32.0);
        let p = ray.xz / view.grid.y + vec2((view.grid.x - 1.0) * 0.5);
        if (any(p < vec2(0.0)) || any(p > vec2(view.grid.x - 1.0))) { continue; }
        // Include the endpoint so a light sample buried in the mountain cannot emit through it.
        if (height_at(p) * view.grid.y > ray.y + 0.001) { return 0.0; }
    }
    return 1.0;
}

fn directional_window_visibility(position: vec3<f32>, normal: vec3<f32>) -> f32 {
    // Shadow rays travel toward the peak, opposite the peak-to-window light direction.
    let toward_light = mountain_peak.xyz - view.window_center.xyz;
    let horizontal_length = length(toward_light.xz);
    if (horizontal_length < 0.00001) { return select(0.0, 1.0, toward_light.y >= 0.0); }
    let direction = toward_light / horizontal_length;
    let origin = position + normal * (view.grid.y * 0.6);
    let reach = (view.grid.x - 1.0) * view.grid.y * 1.41421356;
    // shortcut: 32 samples can miss thin ridges; use a shadow map if these gaps become visible.
    for (var step = 1u; step <= 32u; step++) {
        let t = f32(step) / 32.0;
        let ray = origin + direction * (reach * t * t);
        let p = ray.xz / view.grid.y + vec2((view.grid.x - 1.0) * 0.5);
        if (any(p < vec2(0.0)) || any(p > vec2(view.grid.x - 1.0))) { break; }
        if (direction.y >= 0.0 && ray.y > mountain_peak.y + 0.035) { break; }
        if (height_at(p) * view.grid.y > ray.y + 0.035) { return 0.0; }
    }
    return 1.0;
}

fn window_light_brdf(normal: vec3<f32>, view_dir: vec3<f32>, light_dir: vec3<f32>, albedo: vec3<f32>) -> vec3<f32> {
    let halfway_sum = view_dir + light_dir;
    let halfway = halfway_sum * inverseSqrt(max(dot(halfway_sum, halfway_sum), 0.000001));
    let ndotv = max(dot(normal, view_dir), 0.001);
    let ndotl = max(dot(normal, light_dir), 0.001);
    let ndoth = clamp(dot(normal, halfway), 0.0, 1.0);
    let vdoth = clamp(dot(view_dir, halfway), 0.0, 1.0);
    let roughness = max(view.surface.x, 0.08);
    let alpha = roughness * roughness;
    let alpha2 = alpha * alpha;
    let denominator = ndoth * ndoth * (alpha2 - 1.0) + 1.0;
    let distribution = alpha2 / (3.14159265 * denominator * denominator);
    let k = (roughness + 1.0) * (roughness + 1.0) * 0.125;
    let geometry = (ndotv / (ndotv * (1.0 - k) + k)) * (ndotl / (ndotl * (1.0 - k) + k));
    let f0 = mix(vec3(0.04), albedo, view.surface.y);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - vdoth, 5.0);
    let diffuse = (1.0 - view.surface.y) * (1.0 - fresnel) * albedo * 0.31830989;
    let specular = distribution * geometry * fresnel / (4.0 * ndotv * ndotl);
    return diffuse + specular;
}

fn window_light(normal: vec3<f32>, geometric_normal: vec3<f32>, position: vec3<f32>,
    pixel: vec3<f32>, depth_tolerance: f32) -> vec3<f32> {
    if (view.area_light.x <= 0.0 || position.z < view.window_center.z) { return vec3(0.0); }
    if (view.area_light.y > 0.5 && view.area_light.z > 0.5) {
        if (directional_window_visibility(position, geometric_normal) == 0.0) { return vec3(0.0); }
    }
    let fast_shadows = view.area_light.y > 0.5 && view.area_light.z < 0.5 && view.area_light.w > 0.5;
    var shadow_samples: array<f32, 8>;
    if (fast_shadows) {
        shadow_samples = filtered_area_shadows(pixel, depth_tolerance, geometric_normal, position);
    }
    let view_dir = normalize(view.eye.xyz - position * view.eye.w);
    let albedo = srgb_to_linear(view.mesh_color.rgb);
    // Sample projected angles so the near-field contribution cannot fall between fixed area samples.
    let gap = max(position.z - view.window_center.z, view.grid.y * 0.01);
    let receiver = vec3(position.xy, view.window_center.z + gap);
    let lower = view.window_center.xy - view.window_size.xy * 0.5 - position.xy;
    let upper = view.window_center.xy + view.window_size.xy * 0.5 - position.xy;
    let angle_min = atan2(lower, vec2(gap));
    let angle_step = (atan2(upper, vec2(gap)) - angle_min) * 0.25;
    var reflected = vec3(0.0);
    // shortcut: 4x4 angular samples and 32 shadow steps can band or miss thin ridges; refine if visible.
    for (var sample = 0u; sample < 16u; sample++) {
        let cell = vec2<f32>(f32(sample % 4u), f32(sample / 4u)) + 0.5;
        let slope = tan(angle_min + cell * angle_step);
        let slope_squared = slope * slope;
        let inverse_length = inverseSqrt(1.0 + slope_squared.x + slope_squared.y);
        let light_dir = vec3(slope, -1.0) * inverse_length;
        let emitter = vec3(position.xy + slope * gap, view.window_center.z);
        let surface_cosine = max(dot(normal, light_dir), 0.0);
        if (surface_cosine <= 0.0) { continue; }
        var visibility = 1.0;
        if (fast_shadows) {
            // Each of the 4x2 shadow rays covers two rows of the original 4x4 light samples.
            visibility = shadow_samples[sample % 4u + (sample / 8u) * 4u];
        } else if (view.area_light.z < 0.5) {
            visibility = window_light_visibility(receiver, geometric_normal, emitter);
        }
        if (visibility == 0.0) { continue; }
        // Jacobian from the two projected angles to solid angle, including emitter foreshortening.
        let solid_angle = angle_step.x * angle_step.y * (1.0 + slope_squared.x) * (1.0 + slope_squared.y)
            * inverse_length * inverse_length * inverse_length;
        let weight = surface_cosine * solid_angle * visibility;
        reflected += window_light_brdf(normal, view_dir, light_dir, albedo) * weight;
    }
    return reflected * view.area_light.x;
}
