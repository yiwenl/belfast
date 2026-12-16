//! Schwarzschild gravitational lensing and thin accretion disk physics
//! from Jean-Pierre Luminet (1979), "Image of a spherical black hole with
//! thin accretion disk", Astronomy & Astrophysics 75, 228-235.
//!
//! Geometric units are used throughout (`G = c = M = 1`).

use bytemuck::{Pod, Zeroable};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Innermost stable circular orbit (`r = 6M`).
pub const R_ISCO: f64 = 6.0;
/// Outer accretion disk radius (`r = 64M`).
pub const R_MAX: f64 = 64.0;
/// Critical impact parameter (`b_c = 3 * sqrt(3) * M`).
pub const B_CRIT: f64 = 5.196_152_422_706_632;

/// Radial samples in the GPU lensing lookup table (`s in [0, 1]`).
pub const LUT_R: usize = 96;
/// Orbital-angle samples in the GPU lensing lookup table (`gamma in [0, 2*PI]`).
pub const LUT_G: usize = 385;

/// Total particle count (~90,000 dots, matching the Luminet study).
pub const PARTICLE_COUNT: u32 = 90_000;
/// Primary image (`n = 0`) particles.
pub const PRIMARY_PARTICLE_COUNT: u32 = 86_500;

/// Peak of the unnormalized Page-Thorne (1974) flux function at `r ≈ 9.55M`.
const PAGE_THORNE_PEAK: f64 = 1.145_895_44e-4;

/// Static per-particle attributes uploaded once to the GPU.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Particle {
    /// Boyer-Lindquist / Schwarzschild radius `r` in `[6M, R_MAX]`.
    pub radius: f32,
    /// Initial orbital azimuth `phi_0` in `[0, 2*PI)`.
    pub phi0: f32,
    /// Fixed stipple visibility threshold in `(0, 1)`.
    pub threshold: f32,
    /// Signed order + jitter: `>= 0` for primary (`n=0`), `< 0` for secondary (`n=1`);
    /// magnitude in `[0, 1)` carries deterministic per-dot size/tone jitter.
    pub order_jitter: f32,
}

/// Incomplete elliptic integral of the first kind `F(phi, m)` with parameter `m = k^2`,
/// evaluated via Carlson's symmetric form `R_F`.
pub fn elliptic_f(phi: f64, m: f64) -> f64 {
    let s = phi.sin();
    let c = phi.cos();
    let mut x = c * c;
    let mut y = (1.0 - m * s * s).max(0.0);
    let mut z = 1.0_f64;
    for _ in 0..24 {
        let lx = x.sqrt();
        let ly = y.sqrt();
        let lz = z.sqrt();
        let lambda = lx * ly + ly * lz + lz * lx;
        x = 0.25 * (x + lambda);
        y = 0.25 * (y + lambda);
        z = 0.25 * (z + lambda);
        if (x - y).abs() < 1e-15 && (x - z).abs() < 1e-15 {
            break;
        }
    }
    s / x.sqrt()
}

/// Complete elliptic integral of the first kind `K(m) = F(PI/2, m)`.
pub fn elliptic_k(m: f64) -> f64 {
    elliptic_f(FRAC_PI_2, m)
}

/// Jacobi elliptic sine `sn(u, m)` with parameter `m = k^2`, via AGM descent.
pub fn jacobi_sn(u: f64, m: f64) -> f64 {
    if m <= 0.0 {
        return u.sin();
    }
    if m >= 1.0 - 1e-15 {
        return u.tanh();
    }
    let mut a = [0.0_f64; 32];
    let mut c = [0.0_f64; 32];
    a[0] = 1.0;
    let mut b = (1.0 - m).sqrt();
    c[0] = m.sqrt();
    let mut n = 0usize;
    while c[n].abs() > 1e-15 && n + 1 < a.len() {
        let a0 = a[n];
        let b0 = b;
        n += 1;
        a[n] = 0.5 * (a0 + b0);
        b = (a0 * b0).sqrt();
        c[n] = 0.5 * (a0 - b0);
    }
    let mut phi = (1u64 << n) as f64 * a[n] * u;
    for i in (1..=n).rev() {
        let ratio = (c[i] / a[i]) * phi.sin();
        phi = 0.5 * (phi + ratio.clamp(-1.0, 1.0).asin());
    }
    phi.sin()
}

/// Auxiliary parameter `Q = sqrt((P - 2M)(P + 6M))` for periastron `P > 3M`.
#[inline]
pub fn luminet_q(p: f64) -> f64 {
    ((p - 2.0) * (p + 6.0)).sqrt()
}

/// Luminet (1979) Equation 13: inverse radius `1 / r` along a Schwarzschild null
/// geodesic with periastron `p > 3M` at orbital angle `gamma` measured from the observer.
///
/// Note: Luminet (1979) Eq. 13 contains a known typographical inversion `sqrt(P/Q)` in print;
/// the exact Schwarzschild ODE `(du/dgamma)^2 = 2u^3 - u^2 + 1/b^2` requires `sqrt(Q/P)`,
/// matching Eq. 11 of the same paper.
pub fn eq13_inv_r(p: f64, gamma: f64) -> f64 {
    let q = luminet_q(p);
    let m = (q - p + 6.0) / (2.0 * q);
    let sin2_zeta_inf = (q - p + 2.0) / (q - p + 6.0);
    let zeta_inf = sin2_zeta_inf.clamp(0.0, 1.0).sqrt().asin();
    let f_zeta_inf = elliptic_f(zeta_inf, m);
    let w = 0.5 * gamma * (q / p).sqrt() + f_zeta_inf;
    let sn = jacobi_sn(w, m);
    -(q - p + 2.0) / (4.0 * p) + (q - p + 6.0) / (4.0 * p) * sn * sn
}

/// Total orbital angle from `r = inf` through periastron `p > 3M` and back to `r = inf`.
fn gamma_escape(p: f64) -> f64 {
    let q = luminet_q(p);
    let m = (q - p + 6.0) / (2.0 * q);
    let sin2_zeta_inf = (q - p + 2.0) / (q - p + 6.0);
    let zeta_inf = sin2_zeta_inf.clamp(0.0, 1.0).sqrt().asin();
    4.0 * (p / q).sqrt() * (elliptic_k(m) - elliptic_f(zeta_inf, m))
}

/// Direct Schwarzschild geodesic angle for `b <= b_c` (no turning point; front-of-disk rays):
/// `gamma(r, b) = integral_0^(1/r) du / sqrt(2 u^3 - u^2 + 1/b^2)`.
fn gamma_below_bc(r: f64, b: f64) -> f64 {
    const STEPS: usize = 64;
    let u_max = 1.0 / r;
    let h = u_max / STEPS as f64;
    let inv_b2 = 1.0 / (b * b);
    let mut sum = 0.0;
    for i in 0..=STEPS {
        let u = i as f64 * h;
        let val = 1.0 / (2.0 * u * u * u - u * u + inv_b2).sqrt();
        let weight = if i == 0 || i == STEPS {
            1.0
        } else if i % 2 == 1 {
            4.0
        } else {
            2.0
        };
        sum += weight * val;
    }
    sum * h / 3.0
}

/// Exact impact parameter `b(r, gamma)` in Schwarzschild spacetime (`M = 1`)
/// for emission radius `r >= 6M` and orbital deflection angle `gamma in [0, 2*PI]`.
pub fn solve_impact_parameter(r: f64, gamma: f64) -> f64 {
    if gamma <= 1e-12 {
        return 0.0;
    }
    let g_crit = gamma_below_bc(r, B_CRIT);
    if gamma <= g_crit {
        let mut lo = 1e-12;
        let mut hi = B_CRIT;
        for _ in 0..56 {
            let mid = 0.5 * (lo + hi);
            if gamma_below_bc(r, mid) < gamma {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        return 0.5 * (lo + hi);
    }

    let target_u = 1.0 / r;
    let mut lo = 3.0 + 1e-12;
    let mut hi = r;
    if gamma > PI && gamma_escape(r) < gamma {
        let mut p_lo = 3.0 + 1e-12;
        let mut p_hi = r;
        for _ in 0..56 {
            let mid = 0.5 * (p_lo + p_hi);
            if gamma_escape(mid) > gamma {
                p_lo = mid;
            } else {
                p_hi = mid;
            }
        }
        hi = p_lo;
    }

    for _ in 0..58 {
        let mid = 0.5 * (lo + hi);
        if eq13_inv_r(mid, gamma) > target_u {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let p = 0.5 * (lo + hi);
    (p * p * p / (p - 2.0)).sqrt()
}

/// Page & Thorne (1974) / Luminet (1979) Eq. 15 intrinsic bolometric flux `F_s(r)`
/// for a thin Schwarzschild accretion disk, normalized so peak at `r ≈ 9.55M` is `1.0`.
pub fn page_thorne_flux(r: f64) -> f64 {
    if r <= R_ISCO {
        return 0.0;
    }
    let x = r.sqrt();
    let s3 = 3.0_f64.sqrt();
    let s6 = 6.0_f64.sqrt();
    let log_arg = ((x + s3) * (s6 - s3)) / ((x - s3) * (s6 + s3));
    let integral = x - s6 + 0.5 * s3 * log_arg.ln();
    let raw = integral / ((r - 3.0) * r.powf(2.5));
    (raw / PAGE_THORNE_PEAK).max(0.0)
}

/// Luminet (1979) Eq. 19 combined gravitational + Doppler redshift factor `1 + z`.
/// `sin_alpha < 0` is the approaching (left) side; `sin_alpha > 0` is receding (right).
pub fn redshift_factor(r: f64, b: f64, sin_theta0: f64, sin_alpha: f64) -> f64 {
    let omega = r.powf(-1.5);
    (1.0 + omega * b * sin_theta0 * sin_alpha) / (1.0 - 3.0 / r).sqrt()
}

/// Maps radius `r in [R_ISCO, R_MAX]` to normalized LUT coordinate `s in [0, 1]`.
/// Uses `1 / sqrt(r)` spacing to concentrate samples near the ISCO where lensing gradients peak.
pub fn radius_to_lut_s(r: f64) -> f64 {
    let inv_s_min = 1.0 / R_ISCO.sqrt();
    let inv_s_max = 1.0 / R_MAX.sqrt();
    ((inv_s_min - 1.0 / r.sqrt()) / (inv_s_min - inv_s_max)).clamp(0.0, 1.0)
}

/// Inverse of `radius_to_lut_s`.
pub fn lut_s_to_radius(s: f64) -> f64 {
    let inv_s_min = 1.0 / R_ISCO.sqrt();
    let inv_s_max = 1.0 / R_MAX.sqrt();
    let inv_sqrt_r = inv_s_min + s.clamp(0.0, 1.0) * (inv_s_max - inv_s_min);
    1.0 / (inv_sqrt_r * inv_sqrt_r)
}

/// Precomputed GPU lookup table of exact Schwarzschild impact parameters `b(r, gamma)`
/// covering `r in [6M, 64M]` and `gamma in [0, 2*PI]`.
pub struct LensingLut {
    pub values: Vec<f32>,
}

impl LensingLut {
    pub fn build() -> Self {
        let mut values = vec![0.0_f32; LUT_R * LUT_G];
        for ir in 0..LUT_R {
            let s = ir as f64 / (LUT_R - 1) as f64;
            let r = lut_s_to_radius(s);
            let row = ir * LUT_G;
            for ig in 0..LUT_G {
                let gamma = TAU * (ig as f64 / (LUT_G - 1) as f64);
                values[row + ig] = solve_impact_parameter(r, gamma) as f32;
            }
        }
        Self { values }
    }

    /// Bilinear lookup matching the WGSL shader's `sample_impact_parameter`.
    pub fn sample(&self, r: f64, gamma: f64) -> f64 {
        let u = radius_to_lut_s(r) * (LUT_R - 1) as f64;
        let v = (gamma.clamp(0.0, TAU) / TAU) * (LUT_G - 1) as f64;
        let r0 = (u.floor() as usize).min(LUT_R - 2);
        let g0 = (v.floor() as usize).min(LUT_G - 2);
        let fr = u - r0 as f64;
        let fg = v - g0 as f64;
        let idx = |ir: usize, ig: usize| self.values[ir * LUT_G + ig] as f64;
        let b00 = idx(r0, g0);
        let b01 = idx(r0, g0 + 1);
        let b10 = idx(r0 + 1, g0);
        let b11 = idx(r0 + 1, g0 + 1);
        let b0 = b00 + (b01 - b00) * fg;
        let b1 = b10 + (b11 - b10) * fg;
        b0 + (b1 - b0) * fr
    }
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn next_f32(&mut self) -> f32 {
        // 24-bit mantissa in [0, 1)
        ((self.next_u64() >> 40) as f32) * (1.0 / 16_777_216.0)
    }
}

/// Generates deterministic Keplerian accretion disk particles (~90,000 dots):
/// primary (`n = 0`) disk particles plus secondary (`n = 1`) lensed ghost-image particles.
pub fn generate_particles() -> Vec<Particle> {
    let mut rng = SplitMix64(0x1979_0000_0000_0013);
    let mut particles = Vec::with_capacity(PARTICLE_COUNT as usize);
    let r_min = R_ISCO as f32 + 0.02;
    let r_max = R_MAX as f32;

    for i in 0..PARTICLE_COUNT {
        let is_primary = i < PRIMARY_PARTICLE_COUNT;
        let u_r = rng.next_f32();
        let radius = if is_primary {
            // Concentrate dots across the visible luminous disk while feathering smoothly to R_MAX.
            r_min + (r_max - r_min) * u_r.powf(2.05)
        } else {
            // Secondary image: keep tightly focused on the luminous inner ring so the lensed
            // ghost arch inside the shadow reads as a delicate dotted curve.
            let secondary_span = 8.0_f32;
            r_min + secondary_span * u_r.powf(3.0)
        };
        let phi0 = rng.next_f32() * TAU as f32;
        let threshold = rng.next_f32();
        let jitter = 0.001 + rng.next_f32() * 0.998;
        let order_jitter = if is_primary { jitter } else { -jitter };
        particles.push(Particle {
            radius,
            phi0,
            threshold,
            order_jitter,
        });
    }
    particles
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jacobi_sn_inverts_elliptic_f() {
        for &m in &[0.0, 0.25, 0.5, 0.9, 0.999, 0.999_99] {
            for &phi in &[0.1, 0.5, 1.0, 1.4] {
                let u = elliptic_f(phi, m);
                let sn = jacobi_sn(u, m);
                assert!(
                    (sn - phi.sin()).abs() < 1e-11,
                    "m={m}, phi={phi}: sn={sn}, sin={}",
                    phi.sin()
                );
            }
        }
    }

    #[test]
    fn eq13_satisfies_schwarzschild_null_geodesic_ode() {
        let eps = 1e-6;
        for &p in &[3.4_f64, 6.0, 12.0, 30.0] {
            let b = (p * p * p / (p - 2.0)).sqrt();
            for &gamma in &[0.3_f64, 1.2, 2.5] {
                let u = eq13_inv_r(p, gamma);
                if u <= 0.0 {
                    continue;
                }
                let du = (eq13_inv_r(p, gamma + eps) - eq13_inv_r(p, gamma - eps)) / (2.0 * eps);
                let rhs = 2.0 * u * u * u - u * u + 1.0 / (b * b);
                assert!(
                    (du * du - rhs).abs() < 1e-9,
                    "ODE mismatch at p={p}, gamma={gamma}: lhs={}, rhs={rhs}",
                    du * du
                );
            }
        }
    }

    #[test]
    fn impact_parameter_is_smooth_across_critical_boundary() {
        let gamma = 16.0_f64.to_radians();
        let b_below = solve_impact_parameter(18.8, gamma);
        let b_above = solve_impact_parameter(19.0, gamma);
        let flat_step = 0.2 * gamma.sin();
        assert!(b_below < B_CRIT && b_above > B_CRIT);
        assert!((b_above - b_below - flat_step).abs() < 2e-3);
        // Gravitational lensing always increases apparent impact parameter over flat space.
        assert!(solve_impact_parameter(64.0, gamma) > 64.0 * gamma.sin());
    }

    #[test]
    fn eq13_matches_flat_space_at_large_radius() {
        let p = 10_000.0;
        let gamma = 1.1;
        let r = 1.0 / eq13_inv_r(p, gamma);
        let flat_r = p / gamma.sin();
        assert!(((r - flat_r) / flat_r).abs() < 1e-3);
    }

    #[test]
    fn solver_satisfies_luminet_eq13_across_primary_and_secondary() {
        for &r in &[6.0, 9.55, 20.0, 64.0] {
            for &deg in &[
                5.0_f64, 25.0, 60.0, 90.0, 140.0, 175.0, 180.0, 210.0, 270.0, 345.0,
            ] {
                let gamma = deg.to_radians();
                let b = solve_impact_parameter(r, gamma);
                assert!(b.is_finite() && b > 0.0);
                if b > B_CRIT + 1e-7 {
                    // Recover periastron P from b^2 = P^3 / (P - 2)
                    let mut lo = 3.0;
                    let mut hi = b.max(4.0);
                    for _ in 0..64 {
                        let mid = 0.5 * (lo + hi);
                        if (mid * mid * mid / (mid - 2.0)).sqrt() < b {
                            lo = mid;
                        } else {
                            hi = mid;
                        }
                    }
                    let p = 0.5 * (lo + hi);
                    let residual = (eq13_inv_r(p, gamma) - 1.0 / r).abs();
                    assert!(residual < 1e-10, "r={r}, deg={deg}: residual={residual}");
                }
            }
        }
    }

    #[test]
    fn page_thorne_flux_vanishes_at_isco_and_peaks_near_9_55m() {
        assert_eq!(page_thorne_flux(6.0), 0.0);
        assert!(page_thorne_flux(9.55) > 0.999);
        assert!(page_thorne_flux(9.55) > page_thorne_flux(8.5));
        assert!(page_thorne_flux(9.55) > page_thorne_flux(10.5));
        assert!(page_thorne_flux(40.0) < 0.1);
    }

    #[test]
    fn doppler_beaming_brightens_approaching_left_side() {
        let sin_theta0 = 75.0_f64.to_radians().sin();
        let b = solve_impact_parameter(9.55, FRAC_PI_2);
        let z_left = redshift_factor(9.55, b, sin_theta0, -1.0);
        let z_right = redshift_factor(9.55, b, sin_theta0, 1.0);
        assert!(z_left < 1.0, "approaching side should be blueshifted");
        assert!(z_right > 1.0, "receding side should be redshifted");
        let flux_ratio = (z_right / z_left).powi(4);
        assert!(
            flux_ratio > 14.0,
            "expected strong relativistic beaming, got {flux_ratio}"
        );
    }

    #[test]
    fn lut_interpolation_matches_exact_solver() {
        let lut = LensingLut::build();
        let mut max_rel_err = 0.0_f64;
        for &r in &[6.0, 7.2, 9.55, 18.3, 42.7, 64.0] {
            for &deg in &[10.0_f64, 45.0, 90.0, 165.0, 180.0, 225.0, 270.0, 345.0] {
                let gamma = deg.to_radians();
                let exact = solve_impact_parameter(r, gamma);
                let approx = lut.sample(r, gamma);
                let rel_err = (approx - exact).abs() / exact.max(1.0);
                max_rel_err = max_rel_err.max(rel_err);
            }
        }
        assert!(
            max_rel_err < 3e-3,
            "LUT max relative error too large: {max_rel_err}"
        );
    }
}
