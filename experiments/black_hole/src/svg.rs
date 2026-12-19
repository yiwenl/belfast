//! Portrait A5 (`148 × 210 mm`) SVG exporter matching `black_hole.wgsl` projection and optics.

use std::f32::consts::{PI, TAU};
use std::fmt::Write;

use crate::luminet::{page_thorne_flux, LensingLut, Particle, R_ISCO, R_MAX};

/// ISO 216 A5 portrait dimensions in millimeters (`1 SVG user unit = 1 mm`).
pub const A5_WIDTH_MM: f32 = 148.0;
pub const A5_HEIGHT_MM: f32 = 210.0;
/// Outer sheet margin in millimeters (`1 cm = 10 mm`).
pub const A5_MARGIN_MM: f32 = 10.0;
pub const SVG_STROKE_WIDTH_MM: f32 = 0.12;
pub const DEFAULT_SVG_DOT_RADIUS_MM: f32 = 0.22;
pub const DEFAULT_SVG_MIN_SPACING_MM: f32 = 0.25;

const INV_TAU: f32 = 1.0 / TAU;
const GRID_COLS: usize = 64;
const GRID_ROWS: usize = 96;
const DEDUP_COLS: usize = 128;
const DEDUP_ROWS: usize = 192;

#[derive(Clone, Copy, Debug)]
struct SvgDot {
    cx: f32,
    cy: f32,
    r: f32,
}

/// Drops overlapping dots closer than `min_spacing_mm` (center-to-center) using a uniform spatial grid.
fn dedup_dots(dots: &mut Vec<SvgDot>, min_spacing_mm: f32, inner_w: f32, inner_h: f32) {
    if min_spacing_mm <= 0.0 || dots.len() <= 1 {
        return;
    }

    let cell_w = inner_w / DEDUP_COLS as f32;
    let cell_h = inner_h / DEDUP_ROWS as f32;
    let rx = (min_spacing_mm / cell_w).ceil() as isize;
    let ry = (min_spacing_mm / cell_h).ceil() as isize;
    let min_d2 = min_spacing_mm * min_spacing_mm;

    let mut cells: Vec<Vec<usize>> = vec![Vec::new(); DEDUP_COLS * DEDUP_ROWS];
    let mut kept: Vec<SvgDot> = Vec::with_capacity(dots.len());

    'outer: for &cand in dots.iter() {
        let gx = (((cand.cx - A5_MARGIN_MM) / cell_w).floor() as isize)
            .clamp(0, DEDUP_COLS as isize - 1);
        let gy = (((cand.cy - A5_MARGIN_MM) / cell_h).floor() as isize)
            .clamp(0, DEDUP_ROWS as isize - 1);

        let min_x = (gx - rx).max(0);
        let max_x = (gx + rx).min(DEDUP_COLS as isize - 1);
        let min_y = (gy - ry).max(0);
        let max_y = (gy + ry).min(DEDUP_ROWS as isize - 1);

        for ny in min_y..=max_y {
            let row = ny as usize * DEDUP_COLS;
            for nx in min_x..=max_x {
                for &kept_idx in &cells[row + nx as usize] {
                    let prev = kept[kept_idx];
                    let dx = cand.cx - prev.cx;
                    let dy = cand.cy - prev.cy;
                    if dx * dx + dy * dy < min_d2 {
                        continue 'outer;
                    }
                }
            }
        }

        let new_idx = kept.len();
        kept.push(cand);
        cells[gy as usize * DEDUP_COLS + gx as usize].push(new_idx);
    }

    *dots = kept;
}

/// Reorders dots using grid-accelerated greedy nearest neighbor starting near the top-left
/// plotter origin to minimize pen-up travel distance.
fn sort_dots_for_plotter(dots: &mut Vec<SvgDot>, inner_w: f32, inner_h: f32) {
    let n = dots.len();
    if n <= 2 {
        return;
    }

    let cell_w = inner_w / GRID_COLS as f32;
    let cell_h = inner_h / GRID_ROWS as f32;
    let cell_min = cell_w.min(cell_h);
    let cell_of = |x: f32, y: f32| -> (usize, usize) {
        let gx = (((x - A5_MARGIN_MM) / cell_w).floor() as isize).clamp(0, GRID_COLS as isize - 1);
        let gy = (((y - A5_MARGIN_MM) / cell_h).floor() as isize).clamp(0, GRID_ROWS as isize - 1);
        (gx as usize, gy as usize)
    };

    let mut cells: Vec<Vec<usize>> = vec![Vec::new(); GRID_COLS * GRID_ROWS];
    let mut start_idx = 0usize;
    let mut best_origin_score = f32::INFINITY;
    for (i, d) in dots.iter().enumerate() {
        let (gx, gy) = cell_of(d.cx, d.cy);
        cells[gy * GRID_COLS + gx].push(i);
        let score = d.cx + d.cy;
        if score < best_origin_score {
            best_origin_score = score;
            start_idx = i;
        }
    }

    let mut ordered = Vec::with_capacity(n);
    let mut cur = dots[start_idx];
    let (sgx, sgy) = cell_of(cur.cx, cur.cy);
    let start_cell = &mut cells[sgy * GRID_COLS + sgx];
    if let Some(pos) = start_cell.iter().position(|&idx| idx == start_idx) {
        start_cell.swap_remove(pos);
    }
    ordered.push(cur);

    let max_ring = GRID_COLS.max(GRID_ROWS) as isize;
    for _ in 1..n {
        let (cgx, cgy) = cell_of(cur.cx, cur.cy);
        let cgx = cgx as isize;
        let cgy = cgy as isize;

        let mut best_d2 = f32::INFINITY;
        let mut best_cell = 0usize;
        let mut best_pos = 0usize;
        let mut search_limit = max_ring;

        let mut ring = 0isize;
        while ring <= search_limit {
            let min_x = (cgx - ring).max(0);
            let max_x = (cgx + ring).min(GRID_COLS as isize - 1);
            let min_y = (cgy - ring).max(0);
            let max_y = (cgy + ring).min(GRID_ROWS as isize - 1);

            for gy in min_y..=max_y {
                let row = gy as usize * GRID_COLS;
                let x_step = if ring == 0 || gy == cgy - ring || gy == cgy + ring {
                    1
                } else {
                    (max_x - min_x).max(1)
                };
                let mut gx = min_x;
                while gx <= max_x {
                    let cell_idx = row + gx as usize;
                    let bucket = &cells[cell_idx];
                    if !bucket.is_empty() {
                        for (pos, &dot_idx) in bucket.iter().enumerate() {
                            let cand = dots[dot_idx];
                            let dx = cand.cx - cur.cx;
                            let dy = cand.cy - cur.cy;
                            let d2 = dx * dx + dy * dy;
                            if d2 < best_d2 {
                                best_d2 = d2;
                                best_cell = cell_idx;
                                best_pos = pos;
                                // Distance from current cell to ring `r` is at least `(r - 1) * cell_min`.
                                let bound = (d2.sqrt() / cell_min).ceil() as isize + 1;
                                search_limit = search_limit.min(bound);
                            }
                        }
                    }
                    if x_step == 0 {
                        break;
                    }
                    gx += x_step;
                }
            }
            ring += 1;
        }

        let next_idx = cells[best_cell].swap_remove(best_pos);
        cur = dots[next_idx];
        ordered.push(cur);
    }

    *dots = ordered;
}

#[derive(Clone, Copy, Debug)]
pub struct SvgViewParams {
    pub time: f32,
    pub sin_theta0: f32,
    pub cos_theta0: f32,
    pub yaw: f32,
    pub view_half_height: f32,
    pub offset_y: f32,
    pub dot_radius_mm: f32,
    pub min_spacing_mm: f32,
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Renders the current Luminet black hole state as a portrait A5 (`148 × 210 mm`) SVG
/// with a 10 mm (1 cm) margin and one black-stroked `<circle>` per visible stipple particle,
/// split into `#primary` and `#secondary` groups (no `<rect>` border geometry for plotters).
pub fn render_a5_svg(lut: &LensingLut, particles: &[Particle], params: SvgViewParams) -> String {
    let inner_w = A5_WIDTH_MM - 2.0 * A5_MARGIN_MM;
    let inner_h = A5_HEIGHT_MM - 2.0 * A5_MARGIN_MM;
    let aspect = inner_w / inner_h;
    // Match `black_hole.wgsl` responsive framing (`aspect < 1` -> horizontal half-span = view_half_height).
    let half_w = params.view_half_height * aspect.max(1.0);
    let half_h = half_w / aspect;
    let r_isco = R_ISCO as f32;
    let r_max = R_MAX as f32;
    let base_r = params.dot_radius_mm;
    let half_stroke = SVG_STROKE_WIDTH_MM * 0.5;

    let mut primary_dots = Vec::with_capacity(particles.len() / 2);
    let mut secondary_dots = Vec::with_capacity(3_500);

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

        // Pure black stroke encodes luminosity through stipple density rather than opacity.
        let (density, radius_scale) = if is_secondary {
            let tone = ((1.0 + 24.0 * f_obs).ln() / (1.0 + 24.0 * 2.4_f32).ln())
                .clamp(0.0, 1.0)
                .powf(0.55);
            let density = (0.16 + tone * 0.44).clamp(0.0, 0.60) * smoothstep(0.0, 0.02, f_emit);
            (density, mix(0.75, 1.05, jitter))
        } else {
            let tone = ((1.0 + 48.0 * f_obs).ln() / (1.0 + 48.0 * 3.0_f32).ln())
                .clamp(0.0, 1.0)
                .powf(0.70);
            let inner_fade = smoothstep(0.0, 0.04, f_emit);
            let density = (tone.powf(1.2) * 1.05).clamp(0.0, 1.0) * inner_fade;
            (density, mix(0.78, 1.25, jitter) * mix(0.86, 1.12, tone))
        };

        if p.threshold > density {
            continue;
        }

        let ndc_x = (dir_x * b) / half_w;
        let ndc_y = (dir_y * b) / half_h + params.offset_y * 2.0;
        let cx = A5_MARGIN_MM + (ndc_x * 0.5 + 0.5) * inner_w;
        let cy = A5_MARGIN_MM + (0.5 - ndc_y * 0.5) * inner_h;
        let radius_mm = (base_r * radius_scale).max(0.04);
        let pad = radius_mm + half_stroke;

        // Strictly keep every stroked circle inside the 1 cm margin.
        if cx - pad < A5_MARGIN_MM
            || cx + pad > A5_WIDTH_MM - A5_MARGIN_MM
            || cy - pad < A5_MARGIN_MM
            || cy + pad > A5_HEIGHT_MM - A5_MARGIN_MM
        {
            continue;
        }

        let dot = SvgDot {
            cx,
            cy,
            r: radius_mm,
        };
        if is_secondary {
            secondary_dots.push(dot);
        } else {
            primary_dots.push(dot);
        }
    }

    dedup_dots(&mut primary_dots, params.min_spacing_mm, inner_w, inner_h);
    dedup_dots(&mut secondary_dots, params.min_spacing_mm, inner_w, inner_h);

    sort_dots_for_plotter(&mut primary_dots, inner_w, inner_h);
    sort_dots_for_plotter(&mut secondary_dots, inner_w, inner_h);

    let mut out = String::with_capacity((primary_dots.len() + secondary_dots.len()) * 42 + 512);
    let _ = writeln!(
        out,
        r##"<?xml version="1.0" encoding="UTF-8"?>
<svg xmlns="http://www.w3.org/2000/svg" width="{A5_WIDTH_MM:.0}mm" height="{A5_HEIGHT_MM:.0}mm" viewBox="0 0 {A5_WIDTH_MM:.0} {A5_HEIGHT_MM:.0}" style="background:#ffffff">
  <g id="primary" fill="none" stroke="#000000" stroke-width="{SVG_STROKE_WIDTH_MM:.2}">"##
    );
    for d in &primary_dots {
        let _ = writeln!(
            out,
            r#"    <circle cx="{:.2}" cy="{:.2}" r="{:.2}"/>"#,
            d.cx, d.cy, d.r
        );
    }
    let _ = writeln!(
        out,
        r##"  </g>
  <g id="secondary" fill="none" stroke="#000000" stroke-width="{SVG_STROKE_WIDTH_MM:.2}">"##
    );
    for d in &secondary_dots {
        let _ = writeln!(
            out,
            r#"    <circle cx="{:.2}" cy="{:.2}" r="{:.2}"/>"#,
            d.cx, d.cy, d.r
        );
    }
    out.push_str("  </g>\n</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;
    use crate::luminet::generate_particles;
    use crate::scene::{DEFAULT_PITCH_DEG, DEFAULT_RADIUS};

    fn extract_attr(line: &str, name: &str) -> f32 {
        let prefix = format!(r#"{name}=""#);
        let rest = line.split(&prefix).nth(1).expect("missing attribute");
        let value = rest.split('"').next().expect("unterminated attribute");
        value.parse::<f32>().expect("invalid float attribute")
    }

    #[test]
    fn renders_valid_portrait_a5_svg_with_margin_and_black_strokes() {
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
                offset_y: 0.0,
                dot_radius_mm: DEFAULT_SVG_DOT_RADIUS_MM,
                min_spacing_mm: 0.0,
            },
        );
        assert!(svg.contains(r#"width="148mm" height="210mm" viewBox="0 0 148 210""#));
        assert!(svg.contains(r##"style="background:#ffffff""##));
        assert!(
            !svg.contains("<rect"),
            "SVG must not emit <rect> border geometry for plotters"
        );
        assert!(
            svg.contains(r##"<g id="primary" fill="none" stroke="#000000" stroke-width="0.12">"##)
        );
        assert!(svg
            .contains(r##"<g id="secondary" fill="none" stroke="#000000" stroke-width="0.12">"##));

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

        let half_stroke = SVG_STROKE_WIDTH_MM * 0.5;
        for line in svg.lines().filter(|l| l.contains("<circle ")) {
            let cx = extract_attr(line, "cx");
            let cy = extract_attr(line, "cy");
            let r = extract_attr(line, "r");
            let pad = r + half_stroke;
            // Allow 0.02 mm rounding tolerance from `{:.2}` formatting.
            assert!(
                cx - pad >= A5_MARGIN_MM - 0.02,
                "left margin violated: {line}"
            );
            assert!(
                cx + pad <= A5_WIDTH_MM - A5_MARGIN_MM + 0.02,
                "right margin violated: {line}"
            );
            assert!(
                cy - pad >= A5_MARGIN_MM - 0.02,
                "top margin violated: {line}"
            );
            assert!(
                cy + pad <= A5_HEIGHT_MM - A5_MARGIN_MM + 0.02,
                "bottom margin violated: {line}"
            );
        }
        assert!(svg.ends_with("</svg>\n"));
    }

    #[test]
    fn offset_y_shifts_svg_circles_upward_within_margin() {
        let lut = LensingLut::build();
        let particles = generate_particles();
        let theta0 = FRAC_PI_2 - DEFAULT_PITCH_DEG.to_radians();
        let avg_secondary_cy = |offset_y: f32| {
            let svg = render_a5_svg(
                &lut,
                &particles,
                SvgViewParams {
                    time: 0.0,
                    sin_theta0: theta0.sin(),
                    cos_theta0: theta0.cos(),
                    yaw: 0.0,
                    view_half_height: DEFAULT_RADIUS * 0.78,
                    offset_y,
                    dot_radius_mm: DEFAULT_SVG_DOT_RADIUS_MM,
                    min_spacing_mm: 0.0,
                },
            );
            let sec = svg.split(r#"<g id="secondary""#).nth(1).unwrap();
            let ys: Vec<f32> = sec
                .lines()
                .filter(|l| l.contains("<circle "))
                .map(|l| extract_attr(l, "cy"))
                .collect();
            ys.iter().sum::<f32>() / ys.len() as f32
        };
        let centered = avg_secondary_cy(0.0);
        let shifted_up = avg_secondary_cy(0.15);
        let expected_delta = 0.15 * (A5_HEIGHT_MM - 2.0 * A5_MARGIN_MM);
        assert!(
            ((centered - shifted_up) - expected_delta).abs() < 0.5,
            "centered={centered}, shifted_up={shifted_up}, expected_delta={expected_delta}"
        );
    }

    #[test]
    fn plotter_sort_dramatically_reduces_pen_travel() {
        let inner_w = A5_WIDTH_MM - 2.0 * A5_MARGIN_MM;
        let inner_h = A5_HEIGHT_MM - 2.0 * A5_MARGIN_MM;
        let path_len = |dots: &[SvgDot]| -> f64 {
            dots.windows(2)
                .map(|w| ((w[1].cx - w[0].cx) as f64).hypot((w[1].cy - w[0].cy) as f64))
                .sum()
        };

        // Pseudo-random dots across the A5 inner sheet.
        let mut seed = 0x1234_5678_9abc_def0_u64;
        let mut next_f32 = || {
            seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = seed;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            (((z ^ (z >> 31)) >> 40) as f32) / 16_777_216.0
        };
        let mut dots: Vec<SvgDot> = (0..4_000)
            .map(|_| SvgDot {
                cx: A5_MARGIN_MM + 1.0 + next_f32() * (inner_w - 2.0),
                cy: A5_MARGIN_MM + 1.0 + next_f32() * (inner_h - 2.0),
                r: DEFAULT_SVG_DOT_RADIUS_MM,
            })
            .collect();

        let before = path_len(&dots);
        sort_dots_for_plotter(&mut dots, inner_w, inner_h);
        let after = path_len(&dots);
        assert_eq!(dots.len(), 4_000);
        assert!(
            after < before * 0.05,
            "expected >20x travel reduction: before={before:.1}mm, after={after:.1}mm"
        );
    }

    #[test]
    fn dedup_removes_overlapping_circles_within_min_spacing() {
        let lut = LensingLut::build();
        let particles = generate_particles();
        let theta0 = FRAC_PI_2 - DEFAULT_PITCH_DEG.to_radians();
        let base_params = SvgViewParams {
            time: 0.0,
            sin_theta0: theta0.sin(),
            cos_theta0: theta0.cos(),
            yaw: 0.0,
            view_half_height: DEFAULT_RADIUS * 0.78,
            offset_y: 0.0,
            dot_radius_mm: DEFAULT_SVG_DOT_RADIUS_MM,
            min_spacing_mm: 0.0,
        };

        let raw_svg = render_a5_svg(&lut, &particles, base_params);
        let spacing = 0.55_f32;
        let dedup_svg = render_a5_svg(
            &lut,
            &particles,
            SvgViewParams {
                min_spacing_mm: spacing,
                ..base_params
            },
        );

        let parse_circles = |section: &str| -> Vec<(f32, f32)> {
            section
                .lines()
                .filter(|l| l.contains("<circle "))
                .map(|l| (extract_attr(l, "cx"), extract_attr(l, "cy")))
                .collect()
        };

        let raw_count = raw_svg.matches("<circle ").count();
        let dedup_count = dedup_svg.matches("<circle ").count();
        assert!(
            dedup_count < raw_count / 2,
            "expected substantial overlap removal: raw={raw_count}, dedup={dedup_count}"
        );

        // Verify every pair in both groups respects `min_spacing_mm` (allowing 0.02 mm `{:.2}` rounding).
        let min_allowed = spacing - 0.02;
        for section in [
            dedup_svg.split(r#"<g id="secondary""#).next().unwrap(),
            dedup_svg.split(r#"<g id="secondary""#).nth(1).unwrap(),
        ] {
            let pts = parse_circles(section);
            assert!(!pts.is_empty());
            for i in 0..pts.len() {
                for j in (i + 1)..pts.len() {
                    let dist = (pts[i].0 - pts[j].0).hypot(pts[i].1 - pts[j].1);
                    assert!(
                        dist >= min_allowed,
                        "overlapping circles survived dedup: {:?} vs {:?} (dist={dist:.3} < {min_allowed})",
                        pts[i],
                        pts[j]
                    );
                }
            }
        }
    }
}
