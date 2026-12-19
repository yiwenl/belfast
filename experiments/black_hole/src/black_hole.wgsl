const PI: f32 = 3.14159265359;
const TAU: f32 = 6.28318530718;
const INV_TAU: f32 = 0.15915494309;
const R_ISCO: f32 = 6.0;
const R_MAX: f32 = 64.0;
const INV_SQRT_R_ISCO: f32 = 0.40824829046;
const INV_SQRT_R_MAX: f32 = 0.125;
const SQRT_3: f32 = 1.73205080757;
const SQRT_6: f32 = 2.44948974278;
const PAGE_THORNE_PEAK: f32 = 0.000114589544;
const LUT_R: u32 = 96u;
const LUT_G: u32 = 385u;

struct Params {
    viewport_px: vec2<f32>,
    dpr: f32,
    time: f32,
    sin_theta0: f32,
    cos_theta0: f32,
    yaw: f32,
    view_half_height: f32,
    offset_y: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

struct Particle {
    radius: f32,
    phi0: f32,
    threshold: f32,
    order_jitter: f32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;
@group(0) @binding(2) var<storage, read> lensing_lut: array<f32>;

struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) color: vec3<f32>,
    @location(2) alpha: f32,
};

fn sample_b(r: f32, gamma: f32) -> f32 {
    let s = clamp(
        (INV_SQRT_R_ISCO - inverseSqrt(r)) / (INV_SQRT_R_ISCO - INV_SQRT_R_MAX),
        0.0,
        1.0,
    );
    let u = s * f32(LUT_R - 1u);
    let v = (clamp(gamma, 0.0, TAU) * INV_TAU) * f32(LUT_G - 1u);
    let r0 = min(u32(floor(u)), LUT_R - 2u);
    let g0 = min(u32(floor(v)), LUT_G - 2u);
    let fr = u - f32(r0);
    let fg = v - f32(g0);
    let row0 = r0 * LUT_G;
    let row1 = (r0 + 1u) * LUT_G;
    let b0 = mix(lensing_lut[row0 + g0], lensing_lut[row0 + g0 + 1u], fg);
    let b1 = mix(lensing_lut[row1 + g0], lensing_lut[row1 + g0 + 1u], fg);
    return mix(b0, b1, fr);
}

fn page_thorne_flux(r: f32) -> f32 {
    if (r <= R_ISCO) {
        return 0.0;
    }
    let x = sqrt(r);
    let log_arg = ((x + SQRT_3) * (SQRT_6 - SQRT_3)) / ((x - SQRT_3) * (SQRT_6 + SQRT_3));
    let integral = x - SQRT_6 + 0.5 * SQRT_3 * log(log_arg);
    let raw = integral / ((r - 3.0) * r * r * x);
    return max(raw / PAGE_THORNE_PEAK, 0.0);
}

fn culled_vertex() -> VertexOut {
    var out: VertexOut;
    out.position = vec4<f32>(2.0, 2.0, 0.0, 1.0);
    out.local = vec2<f32>(0.0);
    out.color = vec3<f32>(0.0);
    out.alpha = 0.0;
    return out;
}

@vertex
fn vs_main(
    @builtin(vertex_index) vertex_index: u32,
    @builtin(instance_index) instance_index: u32,
) -> VertexOut {
    let p = particles[instance_index];
    let r = p.radius;
    let is_secondary = p.order_jitter < 0.0;
    let jitter = abs(p.order_jitter);

    // Keplerian angular velocity in Schwarzschild spacetime: Omega = sqrt(M / r^3).
    let omega = inverseSqrt(r * r * r);
    let turns = fract(p.phi0 * INV_TAU + omega * params.time * INV_TAU);
    let phi = turns * TAU + params.yaw;
    let c_phi = cos(phi);
    let s_phi = sin(phi);

    // Orbital angle gamma0 between observer direction and particle on the equatorial plane.
    let cos_g0 = clamp(c_phi * params.sin_theta0, -0.999999, 0.999999);
    let gamma0 = acos(cos_g0);

    // Sky-plane unit direction for primary image (x = right = sin(alpha), y = up = cos(alpha)).
    var dir = vec2<f32>(s_phi, -c_phi * params.cos_theta0);
    let dir_len = length(dir);
    if (dir_len < 1e-5) {
        dir = vec2<f32>(0.0, 1.0);
    } else {
        dir = dir / dir_len;
    }

    var gamma = gamma0;
    if (is_secondary) {
        gamma = TAU - gamma0;
        dir = -dir;
    }

    let b = sample_b(r, gamma);

    // Secondary-image rays that cross the equatorial plane inside [R_ISCO, R_MAX] on their
    // first pass (at gamma - PI) are occluded by the opaque primary accretion disk.
    if (is_secondary) {
        let gamma_first = gamma - PI;
        let b_inner = sample_b(R_ISCO, gamma_first);
        let b_outer = sample_b(R_MAX, gamma_first);
        if (b >= b_inner && b <= b_outer) {
            return culled_vertex();
        }
    }

    // Luminet (1979) Eq. 19: combined gravitational + Doppler redshift (1 + z).
    // dir.x = sin(alpha): negative on approaching (left) side -> blueshift -> bright.
    let one_plus_z = (1.0 + omega * b * params.sin_theta0 * dir.x) * inverseSqrt(1.0 - 3.0 / r);
    let g_shift = 1.0 / max(one_plus_z, 0.22);
    // Photographic log compression for archival stipple dynamic range.
    let f_emit = page_thorne_flux(r);
    let f_obs = f_emit * g_shift * g_shift * g_shift * g_shift;

    var tone: f32;
    var vis: f32;
    var dot_radius_css: f32;
    if (is_secondary) {
        tone = pow(clamp(log(1.0 + 24.0 * f_obs) / log(1.0 + 24.0 * 2.4), 0.0, 1.0), 0.55);
        // Keep the secondary ghost ring crisp and distinctly dotted rather than a solid stripe.
        let density = clamp(0.14 + tone * 0.42, 0.0, 0.58) * smoothstep(0.0, 0.02, f_emit);
        vis = smoothstep(p.threshold - 0.05, p.threshold + 0.05, density);
        dot_radius_css = mix(0.85, 1.20, jitter);
    } else {
        tone = pow(clamp(log(1.0 + 48.0 * f_obs) / log(1.0 + 48.0 * 3.0), 0.0, 1.0), 0.70);
        let inner_fade = smoothstep(0.0, 0.04, f_emit);
        let density = clamp((0.10 + tone * 1.05) * inner_fade, 0.0, 1.0);
        vis = smoothstep(p.threshold - 0.06, p.threshold + 0.06, density);
        dot_radius_css = mix(0.92, 1.62, jitter) * mix(0.86, 1.12, tone);
    }

    if (vis < 0.005) {
        return culled_vertex();
    }

    // Project photographic-plate coordinates (b * dir) into NDC, preserving horizontal framing
    // on both landscape and portrait viewports.
    let aspect = params.viewport_px.x / max(params.viewport_px.y, 1.0);
    let half_w = params.view_half_height * max(aspect, 1.0);
    let half_h = half_w / max(aspect, 1e-4);
    let plate_pos = dir * b;
    let ndc_center = vec2<f32>(
        plate_pos.x / half_w,
        plate_pos.y / half_h + params.offset_y * 2.0,
    );

    // Coarse off-screen cull before emitting the quad.
    if (abs(ndc_center.x) > 1.05 || abs(ndc_center.y) > 1.05) {
        return culled_vertex();
    }

    let corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let corner = corners[vertex_index];

    let radius_px = dot_radius_css * params.dpr;
    let ndc_offset = corner * (radius_px * 2.0) / max(params.viewport_px, vec2<f32>(1.0));

    // Warm archival ivory ink in linear RGB (converted to sRGB by surface format).
    let grain = mix(0.68, 1.12, jitter);
    let ink_dim = vec3<f32>(0.22, 0.21, 0.175);
    let ink_bright = vec3<f32>(0.93, 0.89, 0.77);
    let color = mix(ink_dim, ink_bright, tone) * grain;
    let alpha = vis * select(mix(0.45, 0.94, tone), mix(0.55, 0.92, tone), is_secondary);

    var out: VertexOut;
    out.position = vec4<f32>(ndc_center + ndc_offset, 0.0, 1.0);
    out.local = corner;
    out.color = color;
    out.alpha = alpha;
    return out;
}

@fragment
fn fs_main(in: VertexOut) -> @location(0) vec4<f32> {
    let dist = length(in.local);
    if (dist > 1.0) {
        discard;
    }
    let edge = 1.0 - smoothstep(0.42, 1.0, dist);
    return vec4<f32>(in.color, in.alpha * edge);
}
