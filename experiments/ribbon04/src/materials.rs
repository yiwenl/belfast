pub const ATLAS_SIZE: u32 = 1040;

pub fn validate_materials(amount: f32, scale: f32) -> Result<(), String> {
    if !(0.0..=1.0).contains(&amount) || !(0.25..=4.0).contains(&scale) {
        return Err("Pattern ratio must be 0–1 and scale 0.25–4".into());
    }
    Ok(())
}

pub fn pattern_phase(samples_written: u64, scale: f32) -> f32 {
    let tile_samples = 32.0 * f64::from(scale);
    // Reduce before converting to f32 so long runs retain sub-tile precision.
    ((samples_written as f64).rem_euclid(2.0 * tile_samples) / tile_samples) as f32
}

pub fn validate_atlas(bytes: usize) -> Result<(), String> {
    if bytes != (ATLAS_SIZE * ATLAS_SIZE * 4) as usize {
        return Err("Pattern atlas must be a complete 1040×1040 RGBA image".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn material_controls_accept_endpoints_and_reject_invalid_values() {
        for (amount, size) in [(0.0, 0.25), (0.5, 1.0), (1.0, 4.0)] {
            assert!(super::validate_materials(amount, size).is_ok());
        }
        for amount in [-0.1, 1.1, f32::NAN, f32::INFINITY] {
            assert!(super::validate_materials(amount, 1.0).is_err());
        }
        for size in [0.0, 0.24, 4.1, f32::NAN, f32::INFINITY] {
            assert!(super::validate_materials(0.5, size).is_err());
        }
    }

    #[test]
    fn atlas_upload_requires_a_complete_rgba_image() {
        assert!(super::validate_atlas(1040 * 1040 * 4).is_ok());
        for bytes in [0, 1040 * 1040, 1040 * 1040 * 4 - 1, usize::MAX] {
            assert!(super::validate_atlas(bytes).is_err());
        }
    }
}
