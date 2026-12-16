//! Portrait A5 (`148 × 210 mm`) SVG exporter matching `black_hole.wgsl` projection and optics.

use std::f32::consts::{PI, TAU};
use std::fmt::Write;

use crate::luminet::{page_thorne_flux, LensingLut, Particle, R_ISCO, R_MAX};

/// ISO 216 A5 portrait dimensions in millimeters (`1 SVG user unit = 1 mm`).
pub const A5_WIDTH_MM: f32 = 148.0;
pub const A5_HEIGHT_MM: f32 = 210.0;
pub const DEFAULT_SVG_DOT_RADIUS_MM: f32 = 0.22;

const INV_TAU: f32 = 1.0 / TAU;

#[derive(Clone, Copy, Debug)]
pub struct SvgViewParams {
    pub time: f32,
    pub sin_theta0: f32,
    pub cos_theta0: f32,
    pub yaw: f32,
    pub view_half_height: f32,
    pub dot_radius_mm: f32,
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Renders the current Luminet black hole state as a portrait A5 (`148 × 210 mm`) SVG
/// with one `<circle>` per visible stipple particle, split into `#primary` and `#secondary` groups.
pub fn render_a5_svg(lut: &LensingLut, particles: &[Particle], params: SvgViewParams) -> String {
    let aspect = A5_WIDTH_MM / A5_HEIGHT_MM;
    // Match `black_hole.wgsl` responsive framing (`aspect < 1` -> horizontal half-span = view_half_height).
    let half_w = params.view_half_height * aspect.max(1.0);
    let half_h = half_w / aspect;
    let r_isco = R_ISCO as f32;
    let r_max = R_MAX as f32;
    let base_r = params.dot_radius_mm;

    let mut primary = String::with_capacity(particles.len() * 42);
    let mut secondary = String::with_capacity(120_000);

    for p in particles {
        let r = p.radius;
        let is_secondary = p.order_jitter < 0.0;
        let jitter = p.order_jitter.abs();

        let omega = 1.0 / (r * r * r).sqrt();
        let turns = (p.phi0 * INV_TAU + omega * params.time * INV_TAU).rem_euclid(1.0);
        let phi = turns * TAU + params.yaw;
        let c_phi = phi.cos();
        let s_phi = phi.sin();

        let cos_g0 = (c_phi * params.sin_theta0).clamp(-0.999_999, 0.999_999);
        let gamma0 = cos_g0.acos();

        let mut dir_x = s_phi;
        let mut dir_y = -c_phi * params.cos_theta0;
        let dir_len = (dir_x * dir_x + dir_y * dir_y).sqrt();
        if dir_len < 1e-5 {
            dir_x = 0.0;
            dir_y = 1.0;
        } else {
            dir_x /= dir_len;
            dir_y /= dir_len;
        }

        let gamma = if is_secondary {
            dir_x = -dir_x;
            dir_y = -dir_y;
            TAU - gamma0
        } else {
            gamma0
        };

        let b = lut.sample(r as f64, gamma as f64) as f32;

        if is_secondary {
            let gamma_first = gamma - PI;
            let b_inner = lut.sample(r_isco as f64, gamma_first as f64) as f32;
            let b_outer = lut.sample(r_max as f64, gamma_first as f64) as f32;
            if b >= b_inner && b <= b_outer {
                continue;
            }
        }

        let one_plus_z = (1.0 + omega * b * params.sin_theta0 * dir_x) / (1.0 - 3.0 / r).sqrt();
        let g_shift = 1.0 / one_plus_z.max(0.22);
        let f_emit = page_thorne_flux(r as f64) as f32;
        let f_obs = f_emit * g_shift * g_shift * g_shift * g_shift;

        let (tone, vis, radius_scale) = if is_secondary {
            let tone = ((1.0 + 24.0 * f_obs).ln() / (1.0 + 24.0 * 2.4_f32).ln())
                .clamp(0.0, 1.0)
                .powf(0.55);
            let density = (0.14 + tone * 0.42).clamp(0.0, 0.58) * smoothstep(0.0, 0.02, f_emit);
            let vis = smoothstep(p.threshold - 0.05, p.threshold + 0.05, density);
            (tone, vis, mix(0.75, 1.05, jitter))
        } else {
            let tone = ((1.0 + 48.0 * f_obs).ln() / (1.0 + 48.0 * 3.0_f32).ln())
                .clamp(0.0, 1.0)
                .powf(0.70);
            let inner_fade = smoothstep(0.0, 0.04, f_emit);
            let density = ((0.10 + tone * 1.05) * inner_fade).clamp(0.0, 1.0);
            let vis = smoothstep(p.threshold - 0.06, p.threshold + 0.06, density);
            (tone, vis, mix(0.78, 1.25, jitter) * mix(0.86, 1.12, tone))
        };

        if vis < 0.02 {
            continue;
        }

        let ndc_x = (dir_x * b) / half_w;
        let ndc_y = (dir_y * b) / half_h;
        let cx = (ndc_x * 0.5 + 0.5) * A5_WIDTH_MM;
        let cy = (0.5 - ndc_y * 0.5) * A5_HEIGHT_MM;
        let radius_mm = (base_r * radius_scale).max(0.04);

        // Clip circles outside the A5 sheet bounds.
        if cx < -radius_mm
            || cx > A5_WIDTH_MM + radius_mm
            || cy < -radius_mm
            || cy > A5_HEIGHT_MM + radius_mm
        {
            continue;
        }

        let opacity = if is_secondary {
            vis * mix(0.45, 0.95, tone)
        } else {
            vis * mix(0.32, 0.95, tone)
        };
        let target = if is_secondary {
            &mut secondary
        } else {
            &mut primary
        };
        let _ = writeln!(
            target,
            r#"    <circle cx="{cx:.2}" cy="{cy:.2}" r="{radius_mm:.2}" fill-opacity="{opacity:.2}"/>"#
        );
    }

    let mut out = String::with_capacity(primary.len() + secondary.len() + 512);
    let _ = writeln!(
        out,
        r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{A5_WIDTH_MM:.0}mm" height="{A5_HEIGHT_MM:.0}mm" viewBox="0 0 {A5_WIDTH_MM:.0} {A5_HEIGHT_MM:.0}">
  <rect id="background" width="{A5_WIDTH_MM:.0}" height="{A5_HEIGHT_MM:.0}" fill="#080807"/>
  <g id="primary" fill="#ebe5d5">"##
    );
    out.push_str(&primary);
    out.push_str("  </g>\n  <g id=\"secondary\" fill=\"#ebe5d5\">\n");
    out.push_str(&secondary);
    out.push_str("  </g>\n</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;
    use crate::luminet::generate_particles;
    use crate::scene::{DEFAULT_PITCH_DEG, DEFAULT_RADIUS};

    #[test]
    fn renders_valid_portrait_a5_svg_with_primary_and_secondary_circles() {
        let lut = LensingLut::build();
        let particles = generate_particles();
        let theta0 = FRAC_PI_2 - DEFAULT_PITCH_DEG.to_radians();
        let svg = render_a5_svg(
            &lut,
            &particles,
            SvgViewParams {
                time: 0.0,
                sin_theta0: theta0.sin(),
                cos_theta0: theta0.cos(),
                yaw: 0.0,
                view_half_height: DEFAULT_RADIUS * 0.78,
                dot_radius_mm: DEFAULT_SVG_DOT_RADIUS_MM,
            },
        );
        assert!(svg.contains(r#"width="148mm" height="210mm" viewBox="0 0 148 210""#));
        assert!(svg.contains(r#"<rect id="background""#));
        let primary_section = svg
            .split(r#"<g id="secondary""#)
            .next()
            .expect("missing secondary group");
        let secondary_section = svg
            .split(r#"<g id="secondary""#)
            .nth(1)
            .expect("missing secondary group");
        let primary_count = primary_section.matches("<circle ").count();
        let secondary_count = secondary_section.matches("<circle ").count();
        assert!(
            primary_count > 10_000,
            "expected dense primary stippling, got {primary_count}"
        );
        assert!(
            secondary_count > 200 && secondary_count < 3_500,
            "expected occluded secondary ghost arch, got {secondary_count}"
        );
        assert!(svg.ends_with("</svg>\n"));
    }
}
