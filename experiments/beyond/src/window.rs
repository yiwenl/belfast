use bytemuck::{Pod, Zeroable};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub(crate) struct Window {
    pub center: [f32; 4], // XYZ and polygon area (zero selects rectangular sampling)
    pub size: [f32; 4],   // bounding box size and its offset from center
    pub edges: [[f32; 4]; 4], // relative corner XY and inward edge normal XY
}

impl Window {
    pub fn rectangle(x: f32, y: f32, z: f32, width: f32, height: f32) -> Self {
        let w = width * 0.5;
        let h = height * 0.5;
        Self {
            center: [x, y, z, 0.0],
            size: [width, height, 0.0, 0.0],
            edges: [
                [-w, -h, 0.0, 1.0],
                [w, -h, -1.0, 0.0],
                [w, h, 0.0, -1.0],
                [-w, h, 1.0, 0.0],
            ],
        }
    }

    #[cfg(target_arch = "wasm32")]
    pub fn from_corners(xy: &[f32], z: f32) -> Option<Self> {
        use glam::Vec2;

        let xy: &[f32; 8] = xy.try_into().ok()?;
        if !(-12.0..=12.0).contains(&z) || !xy.iter().all(|v| v.is_finite()) {
            return None;
        }
        let corners: [Vec2; 4] = std::array::from_fn(|i| Vec2::new(xy[i * 2], xy[i * 2 + 1]));
        let center = corners.iter().sum::<Vec2>() * 0.25;
        let mut min = corners[0];
        let mut max = corners[0];
        let mut area = 0.0;
        let mut edges = [[0.0; 4]; 4];
        for i in 0..4 {
            let a = corners[i];
            let b = corners[(i + 1) % 4];
            let side = b - a;
            let turn = side.perp_dot(corners[(i + 2) % 4] - b);
            if turn <= 0.0 || !turn.is_finite() {
                return None;
            }
            let local = a - center;
            let inward = side.perp().try_normalize()?;
            edges[i] = [local.x, local.y, inward.x, inward.y];
            area += local.perp_dot(b - center) * 0.5;
            min = min.min(a);
            max = max.max(a);
        }
        if !area.is_finite() || area <= 0.0 {
            return None;
        }
        let size = max - min;
        let offset = (min - center) + size * 0.5;
        Some(Self {
            center: [center.x, center.y, z, area],
            size: [size.x, size.y, offset.x, offset.y],
            edges,
        })
    }
}
