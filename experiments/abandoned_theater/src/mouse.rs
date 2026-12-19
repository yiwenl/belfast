use belfast::fluid3D::{FluidSimulation, MAX_SPLATS};
use glam::{Mat4, Vec2, Vec3};

pub const VOLUME_MIN: [f32; 3] = [-4.0, 0.0, -5.0];
pub const VOLUME_SIZE: f32 = 10.0;

#[derive(Default)]
pub struct MouseFlow {
    previous: Option<Vec2>,
    current: Option<Vec2>,
}

impl MouseFlow {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn move_to(&mut self, x: f32, y: f32, width: f32, height: f32) {
        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
            || !(0.0..=width).contains(&x)
            || !(0.0..=height).contains(&y)
        {
            self.clear();
            return;
        }
        let ndc = Vec2::new(2.0 * x / width - 1.0, 1.0 - 2.0 * y / height);
        self.previous.get_or_insert(ndc);
        self.current = Some(ndc);
    }

    pub fn inject(
        &mut self,
        fluid: &mut FluidSimulation,
        view_projection: Mat4,
        origin: Vec3,
        axis: Vec3,
        strength: f32,
        radius: f32,
    ) -> Result<bool, String> {
        let Some(current) = self.current.take() else {
            return Ok(false);
        };
        let Some(previous) = self.previous.replace(current) else {
            return Ok(false);
        };
        if current == previous || strength == 0.0 {
            return Ok(false);
        }

        // A perspective camera's eye projects to homogeneous (0, 0, z, 0).
        let inverse = view_projection.inverse();
        let eye = inverse.z_axis.truncate() / inverse.z_axis.w;
        let axis = axis.normalize_or_zero();
        let anchor = origin + axis * 1.5;
        let facing = (eye - anchor).normalize_or_zero();
        // Keep the axis in the plane, easing toward a billboard for end-on views.
        let side = facing - axis * facing.dot(axis);
        let normal = (side + facing * (0.3 - side.length()).max(0.0)).normalize_or_zero();
        let hit = |ndc: Vec2| {
            let near = inverse.project_point3(ndc.extend(0.0));
            let ray = (near - eye).try_normalize()?;
            let cosine = -ray.dot(normal);
            if cosine < 0.08 {
                return None;
            }
            let distance = (near - anchor).dot(normal) / cosine;
            let point = near + ray * distance;
            (distance >= 0.0 && point.is_finite())
                .then(|| (point - Vec3::from_array(VOLUME_MIN)) / VOLUME_SIZE)
        };
        // Reproject both endpoints together so camera motion adds no velocity.
        let (Some(start), Some(end)) = (hit(previous), hit(current)) else {
            return Ok(false);
        };
        let stroke = end - start;
        let radius = radius / VOLUME_SIZE;
        let count = (stroke.length() / (radius * 0.5))
            .ceil()
            .clamp(1.0, MAX_SPLATS as f32) as usize;
        let impulse = stroke.clamp_length_max(0.2) * (strength / count as f32);
        let mut injected = false;
        for i in 0..count {
            let point = start + stroke * ((i as f32 + 0.5) / count as f32);
            if point.cmpge(Vec3::ZERO).all() && point.cmple(Vec3::ONE).all() {
                fluid.add_force(point.to_array(), radius, impulse.to_array())?;
                injected = true;
            }
        }
        Ok(injected)
    }
}
