use glam::{Mat4, Vec3, Vec4};

#[derive(Debug, Clone)]
pub struct OrbitCamera {
    pub target: Vec3,
    pub distance: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub fov_y_deg: f32,
}

impl OrbitCamera {
    pub fn for_world(width: usize, depth: usize) -> Self {
        let cx = width as f32 * 0.5;
        let cz = depth as f32 * 0.5;
        let span = width.max(depth) as f32;
        Self {
            target: Vec3::new(cx, 72.0, cz),
            distance: span * 0.92,
            yaw: 0.72,
            pitch: 0.58,
            fov_y_deg: 46.0,
        }
    }

    pub fn set_perspective_preset(&mut self, width: usize, depth: usize) {
        *self = Self::for_world(width, depth);
    }

    pub fn set_top_down_preset(&mut self, width: usize, depth: usize) {
        let span = width.max(depth) as f32;
        self.target = Vec3::new(width as f32 * 0.5, 72.0, depth as f32 * 0.5);
        self.distance = span * 1.18;
        self.yaw = 0.0;
        self.pitch = 1.54; // Nearly straight down (classic WorldPainter angle!)
    }

    pub fn set_cinematic_low_preset(&mut self, width: usize, depth: usize) {
        let span = width.max(depth) as f32;
        self.target = Vec3::new(width as f32 * 0.5, 84.0, depth as f32 * 0.5);
        self.distance = span * 0.58;
        self.yaw = 1.15;
        self.pitch = 0.24;
    }

    pub fn eye(&self) -> Vec3 {
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        let cy = self.yaw.cos();
        let sy = self.yaw.sin();
        self.target + Vec3::new(cp * cy, sp, cp * sy) * self.distance
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw += dx * 0.007;
        self.pitch = (self.pitch + dy * 0.007).clamp(0.06, 1.55);
    }

    pub fn pan(&mut self, dx: f32, dy: f32) {
        let forward = (self.target - self.eye()).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let scale = self.distance * 0.0014;
        self.target += (-right * dx + up * dy) * scale;
    }

    pub fn zoom(&mut self, scroll_delta: f32) {
        let factor = (1.0 - scroll_delta * 0.0015).clamp(0.75, 1.35);
        self.distance = (self.distance * factor).clamp(24.0, 2800.0);
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.eye(), self.target, Vec3::Y)
    }

    pub fn proj_matrix(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh_gl(
            self.fov_y_deg.to_radians(),
            aspect.max(0.05),
            1.5,
            6000.0,
        )
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.proj_matrix(aspect) * self.view_matrix()
    }

    /// Convert normalized viewport coordinates `nx, ny` in `[0, 1]` (top-left origin) to world ray `(origin, dir)`.
    pub fn screen_to_ray(&self, nx: f32, ny: f32, aspect: f32) -> (Vec3, Vec3) {
        let ndc_x = nx * 2.0 - 1.0;
        let ndc_y = 1.0 - ny * 2.0;
        let inv_vp = self.view_proj(aspect).inverse();

        let near_p = inv_vp * Vec4::new(ndc_x, ndc_y, -1.0, 1.0);
        let far_p = inv_vp * Vec4::new(ndc_x, ndc_y, 1.0, 1.0);
        let near = near_p.truncate() / near_p.w.max(1e-6);
        let far = far_p.truncate() / far_p.w.max(1e-6);
        (near, (far - near).normalize_or_zero())
    }

    /// Project a 3D world point into 2D local viewport pixel coordinates `[x, y]` (top-left origin).
    pub fn project_to_screen(&self, world_pos: Vec3, width: f32, height: f32) -> Option<[f32; 2]> {
        let aspect = (width / height.max(1.0)).max(0.1);
        let clip = self.view_proj(aspect) * Vec4::new(world_pos.x, world_pos.y, world_pos.z, 1.0);
        if clip.w <= 0.001 {
            return None;
        }
        let ndc = clip.truncate() / clip.w;
        if ndc.z < -1.2 || ndc.z > 1.2 {
            return None;
        }
        let sx = (ndc.x * 0.5 + 0.5) * width;
        let sy = (0.5 - ndc.y * 0.5) * height;
        Some([sx, sy])
    }
}
