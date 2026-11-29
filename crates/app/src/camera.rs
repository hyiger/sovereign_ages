//! RTS camera. World convention: sim (x, y) maps to render (X, Z); height is +Y.

use glam::{Mat4, Vec2, Vec3, Vec4Swizzles};

#[derive(Clone, Debug)]
pub struct Camera {
    /// Ground point the camera looks at (sim coordinates).
    pub target: Vec2,
    /// Distance from target along the view ray (world units).
    pub distance: f32,
    /// Rotation around the vertical axis (radians).
    pub yaw: f32,
    /// Angle above the horizon (radians).
    pub pitch: f32,
    pub fov_y: f32,
    pub aspect: f32,
    pub min_distance: f32,
    pub max_distance: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            target: Vec2::new(64.0, 64.0),
            distance: 38.0,
            yaw: std::f32::consts::FRAC_PI_4,
            pitch: 0.95,
            fov_y: 0.65,
            aspect: 16.0 / 9.0,
            min_distance: 12.0,
            max_distance: 140.0,
        }
    }
}

/// Convert a sim position + height to a render-space point.
#[inline]
pub fn to_render(p: Vec2, height: f32) -> Vec3 {
    Vec3::new(p.x, height, p.y)
}

impl Camera {
    pub fn eye(&self) -> Vec3 {
        let t = to_render(self.target, 0.0);
        let dir = Vec3::new(self.yaw.cos() * self.pitch.cos(), self.pitch.sin(), self.yaw.sin() * self.pitch.cos());
        t + dir * self.distance
    }

    pub fn view(&self) -> Mat4 {
        glam::camera::rh::view::look_at_mat4(self.eye(), to_render(self.target, 0.0), Vec3::Y)
    }

    pub fn proj(&self) -> Mat4 {
        glam::camera::rh::proj::directx::perspective(self.fov_y, self.aspect.max(0.1), 0.5, 2000.0)
    }

    pub fn view_proj(&self) -> Mat4 {
        self.proj() * self.view()
    }

    /// Ground-plane basis vectors (sim space) for screen-relative panning.
    pub fn ground_axes(&self) -> (Vec2, Vec2) {
        // forward = from eye toward target projected onto the ground
        let fwd = -Vec2::new(self.yaw.cos(), self.yaw.sin());
        let right = Vec2::new(-fwd.y, fwd.x);
        (fwd, right)
    }

    pub fn pan(&mut self, screen_dx: f32, screen_dy: f32) {
        let (fwd, right) = self.ground_axes();
        let k = self.distance * 0.0025;
        self.target += (right * -screen_dx + fwd * screen_dy) * k;
    }

    pub fn zoom(&mut self, steps: f32) {
        self.distance = (self.distance * (1.0 - steps * 0.1)).clamp(self.min_distance, self.max_distance);
    }

    pub fn clamp_to(&mut self, w: f32, h: f32) {
        self.target.x = self.target.x.clamp(0.0, w);
        self.target.y = self.target.y.clamp(0.0, h);
    }

    /// Ray from a screen pixel (origin, direction) in render space.
    pub fn screen_ray(&self, px: Vec2, screen: Vec2) -> (Vec3, Vec3) {
        let ndc = Vec2::new(px.x / screen.x * 2.0 - 1.0, 1.0 - px.y / screen.y * 2.0);
        let inv = self.view_proj().inverse();
        let near = inv * glam::Vec4::new(ndc.x, ndc.y, 0.0, 1.0);
        let far = inv * glam::Vec4::new(ndc.x, ndc.y, 1.0, 1.0);
        let near = near.xyz() / near.w;
        let far = far.xyz() / far.w;
        (near, (far - near).normalize())
    }

    /// Intersect a screen ray with the horizontal plane Y = `height`; returns sim coords.
    pub fn screen_to_ground(&self, px: Vec2, screen: Vec2, height: f32) -> Option<Vec2> {
        let (o, d) = self.screen_ray(px, screen);
        if d.y.abs() < 1e-5 {
            return None;
        }
        let t = (height - o.y) / d.y;
        if t < 0.0 {
            return None;
        }
        let p = o + d * t;
        Some(Vec2::new(p.x, p.z))
    }

    /// Project a render-space point to screen pixels (None if behind the camera).
    pub fn world_to_screen(&self, p: Vec3, screen: Vec2) -> Option<Vec2> {
        let c = self.view_proj() * p.extend(1.0);
        if c.w <= 0.0 {
            return None;
        }
        let n = c.xyz() / c.w;
        Some(Vec2::new((n.x + 1.0) * 0.5 * screen.x, (1.0 - n.y) * 0.5 * screen.y))
    }
}
