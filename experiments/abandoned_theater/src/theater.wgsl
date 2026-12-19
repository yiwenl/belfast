@group(0) @binding(1) var lightmap: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(0) @binding(3) var floor_albedo: texture_2d_array<f32>;
@group(0) @binding(4) var floor_normal: texture_2d_array<f32>;
@group(0) @binding(5) var floor_roughness: texture_2d_array<f32>;
@group(0) @binding(6) var tiling_sampler: sampler;

struct Vertex {
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) light_uv: vec2f,
    @location(4) kind: u32,
    @location(5) reflectance: f32,
}

struct Varyings {
    @builtin(position) clip: vec4f,
    @location(0) world: vec3f,
    @location(1) normal: vec3f,
    @location(2) uv: vec2f,
    @location(3) light_uv: vec2f,
    @location(4) @interpolate(flat) kind: u32,
    @location(5) @interpolate(flat) reflectance: f32,
}

@vertex
fn vs_main(v: Vertex) -> Varyings {
    return Varyings(scene.view_projection * vec4f(v.world, 1.0), v.world, v.normal, v.uv, v.light_uv, v.kind, v.reflectance);
}

// Approximate the finite emitter by the point nearest the mirror ray on its
// rectangle. The projected solid angle bounds the GGX lobe near the glass.
fn highlight(light: Rectangle, p: vec3f, n: vec3f, v: vec3f, roughness: f32, auditorium: bool) -> f32 {
    let center = light.center.xyz - p;
    let gap = -dot(center, light.normal);
    if gap <= 0.0 { return 0.0; }
    var coverage = 1.0;
    if auditorium {
        // The plane through this floor point and the stage lip (z = 0) cuts the light rectangle.
        let edge = vec3f(0.0, p.z, light.stage_y - p.y);
        let spread = max(abs(dot(light.up.xyz, edge)) * light.up.w +
                         abs(dot(light.right.xyz, edge)) * light.right.w, 0.0001);
        coverage = smoothstep(-spread, spread, dot(center, edge));
        if coverage == 0.0 { return 0.0; }
    }
    let ray = reflect(-v, n);
    let toward = -dot(ray, light.normal);
    let hit = ray * (gap / max(toward, 0.001)) - center;
    let half_size = vec2f(light.right.w, light.up.w);
    let xy = clamp(vec2f(dot(hit, light.right.xyz), dot(hit, light.up.xyz)), -half_size, half_size);
    let offset = light.right.xyz * xy.x + light.up.xyz * xy.y;
    let alpha = roughness * roughness;
    let l = normalize(center + offset * ((1.0 - alpha) * smoothstep(0.0, 0.1, toward)));
    let area = 4.0 * half_size.x * half_size.y;
    let inv_dist = inverseSqrt(max(dot(center, center), 0.00001));
    let omega = area * gap * inv_dist * inv_dist * inv_dist;
    return coverage * light.center.w * ggx(n, l, v, alpha, omega);
}

fn ggx(n: vec3f, l: vec3f, v: vec3f, alpha: f32, omega: f32) -> f32 {
    let nl = dot(n, l);
    if nl <= 0.0 { return 0.0; }

    let h = normalize(l + v);
    let nv = max(dot(n, v), 0.001);
    let nh = saturate(dot(n, h));
    let a2 = alpha * alpha;
    let d = 1.0 + (a2 - 1.0) * nh * nh;
    let distribution = a2 / (3.14159265 * d * d);
    let visibility = 0.5 / (nl * sqrt(nv * nv * (1.0 - a2) + a2)
                         + nv * sqrt(nl * nl * (1.0 - a2) + a2));
    let fresnel = 0.04 + 0.96 * pow(1.0 - saturate(dot(v, h)), 5.0);
    return fresnel * min(1.0, distribution * visibility * nl * omega);
}

fn dust_illumination(p: vec3f, n: vec3f, v: vec3f, albedo: vec3f, roughness: f32, glossy: bool) -> vec3f {
    let energy = light_at(p);
    if energy < 0.00001 { return vec3f(0.0); }
    // Central differences in metres point toward the brightest nearby part of the plume.
    let step = LIGHT_EXTENT / vec3f(textureDimensions(particle_light));
    let dx = vec3f(step.x, 0.0, 0.0);
    let dy = vec3f(0.0, step.y, 0.0);
    let dz = vec3f(0.0, 0.0, step.z);
    let gradient = vec3f(light_at(p + dx) - light_at(p - dx),
                         light_at(p + dy) - light_at(p - dy),
                         light_at(p + dz) - light_at(p - dz)) / (2.0 * step);
    let l = gradient / max(length(gradient), 0.00001);
    let diffuse = albedo * (0.08 + 0.92 * saturate(dot(n, l)));
    var specular = 0.0;
    if glossy && dot(n, v) > 0.0 {
        specular = ggx(n, l, v, max(roughness * roughness, 0.12), 0.4) * scene.surface.y;
    }
    return energy * (diffuse + specular);
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4f {
    let du = dpdx(in.uv);
    let dv = dpdy(in.uv);
    if in.kind >= 4u {
        let lit = vec3f(0.98, 0.99, 1.0) * scene.lights[1].center.w;
        let hero = vec3f(1.0, 0.985, 0.96) * scene.lights[0].center.w;
        return vec4f(select(lit, hero, in.kind == 5u), 1.0);
    }

    let texel = textureSampleLevel(lightmap, atlas_sampler, in.light_uv, 0.0);
    let scaled = texel.rgb * texel.a;
    var color = scaled * scaled * scene.eye.w * scene.surface.x;
    let v = normalize(scene.eye.xyz - in.world);
    var n = normalize(in.normal);
    var albedo = vec3f(in.reflectance);
    if in.kind == 0u {
        return vec4f(color + dust_illumination(in.world, n, v, albedo, 1.0, false), 1.0);
    }
    var roughness = 0.16;
    if in.kind <= 2u {
        let layer = in.kind - 1u;
        // Only these two surfaces were baked without albedo.
        albedo = textureSampleGrad(floor_albedo, tiling_sampler, in.uv, layer, du, dv).rgb;
        color *= albedo;
        roughness = textureSampleGrad(floor_roughness, tiling_sampler, in.uv, layer, du, dv).g;
        let detail = textureSampleGrad(floor_normal, tiling_sampler, in.uv, layer, du, dv).xyz * 2.0 - 1.0;
        // Both floor UV bases in build_scene.py follow Blender's X/Y (+X/-Z).
        let tangent = normalize(vec3f(1.0, 0.0, 0.0) - n.x * n);
        let bitangent = cross(n, tangent);
        n = normalize(n * detail.z + (tangent * detail.x + bitangent * detail.y) * scene.surface[2u + layer]);
    } else {
        // The GLB's curved glass is single-sheet geometry with inward normals.
        n = faceForward(n, -v, n);
    }
    color += dust_illumination(in.world, n, v, albedo, roughness, true);
    if dot(n, v) <= 0.0 { return vec4f(color, 1.0); }
    var specular = 0.0;
    for (var i = 0u; i < 6u; i++) {
        specular += highlight(scene.lights[i], in.world, n, v, max(roughness, 0.08), in.kind == 1u);
    }
    return vec4f(color + specular * scene.surface.y, 1.0);
}
