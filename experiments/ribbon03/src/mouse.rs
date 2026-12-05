use belfast::{
    fluid3D::{FluidSettings, FluidSplat, MAX_SPLATS},
    PerspectiveCamera,
};
use glam::{Mat4, Vec2, Vec3};

const VOLUME_SIZE: f32 = 24.0;
pub(crate) const FLUID_CENTER: [f32; 3] = [0.0, 8.0, 0.0];

#[derive(Clone, Copy)]
pub(crate) struct MouseFluidSettings {
    pub enabled: bool,
    pub strength: f32,
    pub radius: f32,
    pub influence: f32,
    pub volume_size: f32,
    pub hit_radius: f32,
    pub hit_height: f32,
    pub solver: FluidSettings,
}

impl Default for MouseFluidSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 13.0,
            radius: 0.15,
            influence: 2.1,
            volume_size: VOLUME_SIZE,
            hit_radius: 3.5,
            hit_height: 20.0,
            solver: FluidSettings {
                vorticity: 2.0,
                ..FluidSettings::default()
            },
        }
    }
}

impl MouseFluidSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !(0.0..=40.0).contains(&self.strength)
            || !(0.01..=0.3).contains(&self.radius)
            || !(0.0..=5.0).contains(&self.influence)
            || !(8.0..=80.0).contains(&self.volume_size)
            || !(0.5..=12.0).contains(&self.hit_radius)
            || !(1.0..=40.0).contains(&self.hit_height)
        {
            return Err("Mouse fluid needs force 0..40, brush radius 0.01..0.3, influence 0..5, volume size 8..80, hit radius 0.5..12 and hit height 1..40".into());
        }
        self.solver.validate()
    }
}

#[derive(Default)]
pub struct MouseFlow {
    current: Option<Vec2>,
    previous: Option<Vec2>,
}

impl MouseFlow {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn move_to(&mut self, x: f32, y: f32, width: f32, height: f32) {
        if ![x, y, width, height].iter().all(|v| v.is_finite())
            || width <= 0.0
            || height <= 0.0
            || !(0.0..=width).contains(&x)
            || !(0.0..=height).contains(&y)
        {
            self.clear();
            return;
        }
        let ndc = Vec2::new(x / width * 2.0 - 1.0, 1.0 - y / height * 2.0);
        self.current = Some(ndc);
        self.previous.get_or_insert(ndc);
    }

    pub(crate) fn append_splats(
        &mut self,
        camera: &PerspectiveCamera,
        settings: &MouseFluidSettings,
        splats: &mut Vec<FluidSplat>,
    ) {
        let Some(current) = self.current else {
            return;
        };
        let previous = self.previous.replace(current);
        // Reproject both screen points together so camera easing cannot create an impulse.
        let inverse = Mat4::from_cols_array(&camera.view_projection_matrix()).inverse();
        let hit = |ndc| cylinder_hit(&inverse, ndc, settings.hit_radius, settings.hit_height);
        let Some(current_hit) = hit(current) else {
            self.previous = None;
            return;
        };
        let Some(previous) = previous else {
            return;
        };
        let Some(previous_hit) = hit(previous) else {
            return;
        };
        let distance = current_hit.distance(previous_hit) / settings.volume_size;
        let remaining = MAX_SPLATS.saturating_sub(splats.len());
        if distance < 0.000001 || remaining == 0 || settings.strength == 0.0 {
            return;
        }
        let count = (distance / (settings.radius * 0.5))
            .ceil()
            .clamp(1.0, remaining as f32) as u32;
        for i in 0..count {
            // Recast along the screen stroke so splats follow the curved surface, not a chord.
            let Some(start) = hit(previous.lerp(current, i as f32 / count as f32)) else {
                continue;
            };
            let Some(end) = hit(previous.lerp(current, (i + 1) as f32 / count as f32)) else {
                continue;
            };
            let Some(world) = hit(previous.lerp(current, (i as f32 + 0.5) / count as f32)) else {
                continue;
            };
            let position =
                (world - Vec3::from_array(FLUID_CENTER)) / settings.volume_size + Vec3::splat(0.5);
            if position.cmplt(Vec3::ZERO).any() || position.cmpgt(Vec3::ONE).any() {
                continue;
            }
            let velocity = ((end - start) / settings.volume_size)
                .clamp_length_max(0.2 / count as f32)
                * settings.strength;
            splats.push(FluidSplat {
                position: position.to_array(),
                velocity: velocity.to_array(),
                radius: settings.radius,
                density: 0.0,
            });
        }
    }
}

/// Nearest visible surface of a closed Y-axis cylinder, centered at XZ=0 and based at Y=0.
pub(crate) fn cylinder_hit(inverse: &Mat4, ndc: Vec2, radius: f32, height: f32) -> Option<Vec3> {
    let near = inverse.project_point3(ndc.extend(0.0));
    let far = inverse.project_point3(ndc.extend(1.0));
    let ray = (far - near).try_normalize()?;
    if !near.is_finite() || !ray.is_finite() {
        return None;
    }
    let mut nearest = f32::INFINITY;
    let a = ray.x * ray.x + ray.z * ray.z;
    let b = near.x * ray.x + near.z * ray.z;
    let c = near.x * near.x + near.z * near.z - radius * radius;
    let discriminant = b * b - a * c;
    if a > 0.000001 && discriminant >= 0.0 {
        let root = discriminant.sqrt();
        for distance in [(-b - root) / a, (-b + root) / a] {
            let y = near.y + ray.y * distance;
            if distance >= 0.0 && (0.0..=height).contains(&y) {
                nearest = nearest.min(distance);
            }
        }
    }
    if ray.y.abs() > 0.000001 {
        for y in [0.0, height] {
            let distance = (y - near.y) / ray.y;
            let point = near + ray * distance;
            if distance >= 0.0 && point.x * point.x + point.z * point.z <= radius * radius {
                nearest = nearest.min(distance);
            }
        }
    }
    nearest.is_finite().then(|| near + ray * nearest)
}
