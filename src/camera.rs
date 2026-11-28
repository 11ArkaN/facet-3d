use glam::{Mat4, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum CameraPreset {
    Iso,
    Front,
    Back,
    Left,
    Right,
    Top,
}

pub struct OrbitCamera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,

    // Smooth damped targets
    desired_target: Vec3,
    desired_yaw: f32,
    desired_pitch: f32,
    desired_distance: f32,

    pub fov_y_rad: f32,
    pub near: f32,
    pub far: f32,
    pub min_distance: f32,
    pub max_distance: f32,
}

impl OrbitCamera {
    pub fn new() -> Self {
        Self {
            target: Vec3::new(0.0, 0.5, 0.0),
            yaw: 0.72,
            pitch: 0.42,
            distance: 3.0,
            desired_target: Vec3::new(0.0, 0.5, 0.0),
            desired_yaw: 0.72,
            desired_pitch: 0.42,
            desired_distance: 3.0,
            fov_y_rad: 40.0_f32.to_radians(),
            near: 0.01,
            far: 500.0,
            min_distance: 0.05,
            max_distance: 200.0,
        }
    }

    pub fn eye_position(&self) -> Vec3 {
        let cos_p = self.pitch.cos();
        let dir = Vec3::new(
            cos_p * self.yaw.sin(),
            self.pitch.sin(),
            cos_p * self.yaw.cos(),
        );
        self.target + dir * self.distance
    }

    pub fn view_matrix(&self) -> Mat4 {
        Mat4::look_at_rh(self.eye_position(), self.target, Vec3::Y)
    }

    pub fn proj_matrix(&self, aspect: f32) -> Mat4 {
        Mat4::perspective_rh(self.fov_y_rad, aspect.max(0.1), self.near, self.far)
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        self.proj_matrix(aspect) * self.view_matrix()
    }

    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.desired_yaw -= dx * 0.0075;
        self.desired_pitch = (self.desired_pitch + dy * 0.0075).clamp(-1.52, 1.52);
    }

    pub fn pan(&mut self, dx: f32, dy: f32, viewport_height: f32) {
        let eye = self.eye_position();
        let forward = (self.target - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = right.cross(forward).normalize_or_zero();
        let scale = (2.0 * self.distance * (self.fov_y_rad * 0.5).tan()) / viewport_height.max(1.0);
        self.desired_target += (-right * dx + up * dy) * scale;
    }

    pub fn zoom(&mut self, scroll_delta: f32) {
        let factor = (-scroll_delta * 0.12).exp();
        self.desired_distance =
            (self.desired_distance * factor).clamp(self.min_distance, self.max_distance);
    }

    pub fn frame_bounds(&mut self, center: Vec3, radius: f32, preset: CameraPreset, instant: bool) {
        let r = radius.max(0.05);
        self.near = (r * 0.004).max(0.001);
        self.far = (r * 260.0).max(120.0);
        self.min_distance = (r * 0.12).max(0.01);
        self.max_distance = (r * 25.0).max(20.0);

        let dist = (r / (self.fov_y_rad * 0.5).sin()) * 1.18;
        let (yaw, pitch) = match preset {
            CameraPreset::Iso => (0.72, 0.38),
            CameraPreset::Front => (0.0, 0.06),
            CameraPreset::Back => (std::f32::consts::PI, 0.06),
            CameraPreset::Left => (-std::f32::consts::FRAC_PI_2, 0.06),
            CameraPreset::Right => (std::f32::consts::FRAC_PI_2, 0.06),
            CameraPreset::Top => (0.0, 1.48),
        };

        self.desired_target = center;
        self.desired_yaw = yaw;
        self.desired_pitch = pitch;
        self.desired_distance = dist.clamp(self.min_distance, self.max_distance);

        if instant {
            self.target = self.desired_target;
            self.yaw = self.desired_yaw;
            self.pitch = self.desired_pitch;
            self.distance = self.desired_distance;
        }
    }

    pub fn focus_point(&mut self, center: Vec3, radius: f32) {
        let r = radius.max(0.05);
        let dist = (r / (self.fov_y_rad * 0.5).sin()) * 1.35;
        self.desired_target = center;
        self.desired_distance = dist.clamp(self.min_distance, self.max_distance);
    }

    pub fn update(&mut self, dt: f32, auto_rotate: bool) -> bool {
        if auto_rotate {
            self.desired_yaw += dt * 0.42;
        }
        let t = 1.0 - (-dt * 14.0).exp();
        let prev_t = self.target;
        let prev_y = self.yaw;
        let prev_p = self.pitch;
        let prev_d = self.distance;

        self.target = self.target.lerp(self.desired_target, t);
        self.yaw += (self.desired_yaw - self.yaw) * t;
        self.pitch += (self.desired_pitch - self.pitch) * t;
        self.distance += (self.desired_distance - self.distance) * t;

        (self.target - prev_t).length_squared() > 1e-8
            || (self.yaw - prev_y).abs() > 1e-5
            || (self.pitch - prev_p).abs() > 1e-5
            || (self.distance - prev_d).abs() > 1e-5
            || auto_rotate
    }
}
