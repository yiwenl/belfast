use belfast::{OrbitalControl, OrbitalControlOptions, PerspectiveCamera};
use glam::{Mat4, Vec3};
use serde::Deserialize;

const MIN_RADIUS: f32 = 3.2;
const MAX_RADIUS: f32 = 12.0;
// Keep clear of the balconies, floor debris and the underside of the ceiling beams.
const EYE_MIN: Vec3 = Vec3::new(-5.1, 0.65, 0.85);
const EYE_MAX: Vec3 = Vec3::new(5.1, 8.15, 12.8);

#[derive(Deserialize)]
pub struct Cameras {
    wide: Preset,
    stage_34: Preset,
}

#[derive(Deserialize)]
struct Preset {
    position: [f32; 3],
    forward: [f32; 3],
    lens_mm: f32,
    sensor_mm: f32,
}

pub struct Camera {
    presets: Cameras,
    control: OrbitalControl,
    view: PerspectiveCamera,
    center: Vec3,
    fov: f32,
}

impl Camera {
    pub fn new(cameras: Cameras, aspect: f32) -> Self {
        let mut control = OrbitalControl::new(OrbitalControlOptions {
            min_radius: MIN_RADIUS,
            max_radius: MAX_RADIUS,
            damping: 0.0,
            ..Default::default()
        })
        .expect("valid theater orbit limits");
        let yaw = 52.0_f32.to_radians();
        control.set_yaw_limits(-yaw, yaw);
        let mut camera = Self {
            presets: cameras,
            control,
            view: PerspectiveCamera::new(1.0, aspect, 0.1, 120.0),
            center: Vec3::ZERO,
            fov: 0.0,
        };
        camera.set_preset(true);
        camera
    }

    pub fn set_preset(&mut self, stage: bool) {
        let preset = if stage {
            &self.presets.stage_34
        } else {
            &self.presets.wide
        };
        let eye = Vec3::from_array(preset.position);
        let back = -Vec3::from_array(preset.forward).normalize();
        // The wide lens sits further from the tower than the allowed orbit radius.
        let radius = ((eye.z + 2.45) / back.z).clamp(MIN_RADIUS, MAX_RADIUS);
        self.center = eye - back * radius;
        self.control.snap_radius(radius);
        self.control.snap_yaw(back.x.atan2(back.z));
        self.control.snap_pitch(back.y.asin());
        self.set_fov(
            2.0 * (preset.sensor_mm / (2.0 * preset.lens_mm))
                .atan()
                .to_degrees(),
        );
        self.update();
    }

    pub fn set_aspect(&mut self, aspect: f32) {
        if aspect.is_finite() && aspect > 0.0 {
            self.view.set_aspect(aspect).unwrap();
            self.set_fov(self.fov);
        }
    }

    pub fn set_fov(&mut self, degrees: f32) {
        if degrees.is_finite() {
            self.fov = degrees.clamp(20.0, 100.0);
            // Blender's sensor width specifies the horizontal angle.
            let tan_half = (0.5 * self.fov.to_radians()).tan();
            self.view
                .set_fovy_radians(2.0 * (tan_half / self.view.aspect()).atan())
                .unwrap();
        }
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.control.snap_yaw(self.control.yaw() - dx * 3.0);
        self.control.snap_pitch(self.control.pitch() + dy * 2.0);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        if !dx.is_finite() || !dy.is_finite() {
            return;
        }
        let basis = Mat4::from_cols_array(&self.view.view_matrix()).transpose();
        let scale = 2.0 * self.control.radius() * (0.5 * self.view.fovy_radians()).tan();
        let drag = Vec3::new(-dx * self.view.aspect(), dy, 0.0);
        let target = Vec3::from_array(self.view.look_at_target());
        let offset = self.position() - target;
        self.center = (self.center + basis.transform_vector3(drag) * scale)
            .clamp(EYE_MIN - offset, EYE_MAX - offset)
            .clamp(Vec3::new(-4.0, 0.85, -3.5), Vec3::new(4.0, 7.0, 0.0));
    }

    pub fn zoom(&mut self, delta: f32) {
        self.control.scroll(delta);
    }

    pub fn update(&mut self) {
        self.control.update(0.0, &mut self.view);
        let radius = self.control.radius();
        let pitch_at = |y: f32| ((y - self.center.y) / radius).clamp(-1.0, 1.0).asin();
        let limit = 60.0_f32.to_radians();
        self.control.snap_pitch(self.control.pitch().clamp(
            pitch_at(EYE_MIN.y).max(-limit),
            pitch_at(EYE_MAX.y).min(limit),
        ));
        let horizontal = radius * self.control.pitch().cos();
        let yaw_at = |x: f32| ((x - self.center.x) / horizontal).clamp(-1.0, 1.0).asin();
        self.control.snap_yaw(
            self.control
                .yaw()
                .clamp(yaw_at(EYE_MIN.x), yaw_at(EYE_MAX.x)),
        );
        // Move the pivot forward on close orbits rather than passing the stage edge.
        let offset = Vec3::from_array(self.control.eye());
        let eye = (self.center + offset).clamp(EYE_MIN, EYE_MAX);
        self.view.look_at(eye.to_array(), (eye - offset).to_array());
    }

    pub fn position(&self) -> Vec3 {
        Vec3::from_array(self.view.position())
    }

    pub fn view_projection(&self) -> Mat4 {
        Mat4::from_cols_array(&self.view.view_projection_matrix())
    }
}
