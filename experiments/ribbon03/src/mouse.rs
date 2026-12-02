use belfast::{
    fluid::{FluidSettings, FluidSplat, MAX_SPLATS},
    PerspectiveCamera,
};
use glam::{Mat4, Vec2, Vec3, Vec4};

pub(crate) const PLANE_SIZE: f32 = 24.0;

#[derive(Clone, Copy)]
pub(crate) struct MouseFluidSettings {
    pub enabled: bool,
    pub strength: f32,
    pub radius: f32,
    pub influence: f32,
    pub plane_size: f32,
    pub solver: FluidSettings,
}

impl Default for MouseFluidSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            strength: 12.0,
            radius: 0.08,
            influence: 1.0,
            plane_size: PLANE_SIZE,
            solver: FluidSettings::default(),
        }
    }
}

impl MouseFluidSettings {
    pub fn validate(&self) -> Result<(), String> {
        if !(0.0..=40.0).contains(&self.strength)
            || !(0.01..=0.3).contains(&self.radius)
            || !(0.0..=5.0).contains(&self.influence)
            || !(8.0..=80.0).contains(&self.plane_size)
        {
            return Err("Mouse fluid needs force 0..40, radius 0.01..0.3, influence 0..5 and plane size 8..80".into());
        }
        self.solver.validate()
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct FlowPlane {
    pub origin: [f32; 4],
    pub right: [f32; 4],
    pub up: [f32; 4],
}

impl FlowPlane {
    pub fn from_camera(camera: &PerspectiveCamera, size: f32) -> Self {
        let inverse = Mat4::from_cols_array(&camera.view_matrix()).inverse();
        Self {
            origin: Vec3::from_array(camera.look_at_target())
                .extend(size)
                .to_array(),
            right: inverse.x_axis.truncate().extend(0.0).to_array(),
            up: inverse.y_axis.truncate().extend(0.0).to_array(),
        }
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

    pub fn append_splats(
        &mut self,
        camera: &PerspectiveCamera,
        plane: &FlowPlane,
        strength: f32,
        radius: f32,
        splats: &mut Vec<FluidSplat>,
    ) {
        let Some(current) = self.current else {
            return;
        };
        let previous = self.previous.replace(current);
        // Reproject both screen points together so camera easing cannot create an impulse.
        let inverse = Mat4::from_cols_array(&camera.view_projection_matrix()).inverse();
        let Some(current) = plane_uv(&inverse, plane, current) else {
            self.previous = None;
            return;
        };
        let Some(previous) = previous.and_then(|ndc| plane_uv(&inverse, plane, ndc)) else {
            return;
        };
        let delta = current - previous;
        let distance = delta.length();
        let remaining = MAX_SPLATS.saturating_sub(splats.len());
        if distance < 0.000001 || remaining == 0 || strength == 0.0 {
            return;
        }
        let count = (distance / (radius * 0.5))
            .ceil()
            .clamp(1.0, remaining as f32) as u32;
        let impulse = delta.clamp_length_max(0.2) * strength / count as f32;
        for i in 0..count {
            let position = previous.lerp(current, (i as f32 + 0.5) / count as f32);
            splats.push(FluidSplat {
                position: position.to_array(),
                velocity: impulse.to_array(),
                radius,
                density: (distance * 8.0).min(2.0) / count as f32,
            });
        }
    }
}

fn plane_uv(inverse: &Mat4, plane: &FlowPlane, ndc: Vec2) -> Option<Vec2> {
    let near = inverse.project_point3(ndc.extend(0.0));
    let far = inverse.project_point3(ndc.extend(1.0));
    let ray = far - near;
    let origin = Vec4::from_array(plane.origin).truncate();
    let right = Vec4::from_array(plane.right).truncate();
    let up = Vec4::from_array(plane.up).truncate();
    let normal = right.cross(up);
    let denominator = ray.dot(normal);
    if !near.is_finite() || !ray.is_finite() || denominator.abs() < 0.00001 {
        return None;
    }
    let distance = (origin - near).dot(normal) / denominator;
    let relative = near + ray * distance - origin;
    let uv = Vec2::new(relative.dot(right), relative.dot(up)) / plane.origin[3] + Vec2::splat(0.5);
    if distance < 0.0 || !uv.is_finite() || uv.cmplt(Vec2::ZERO).any() || uv.cmpgt(Vec2::ONE).any()
    {
        return None;
    }
    Some(uv)
}
