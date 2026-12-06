//! Orbit camera and screen <-> world conversions.

use eframe::egui::{Pos2, Rect};
use glam::{Mat4, Vec3};

#[derive(Clone)]
pub struct Camera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
    pub ortho: bool,
}

const FOV: f32 = 0.7;

impl Default for Camera {
    fn default() -> Self {
        Camera { target: Vec3::new(0.0, 0.5, 0.0), yaw: 0.65, pitch: 0.45, dist: 6.0, ortho: false }
    }
}

impl Camera {
    pub fn dir(&self) -> Vec3 {
        Vec3::new(self.yaw.sin() * self.pitch.cos(), self.pitch.sin(), self.yaw.cos() * self.pitch.cos())
    }
    pub fn eye(&self) -> Vec3 {
        self.target + self.dir() * self.dist
    }
    pub fn right(&self) -> Vec3 {
        Vec3::Y.cross(self.dir()).normalize_or(Vec3::X)
    }
    pub fn up(&self) -> Vec3 {
        self.dir().cross(self.right()).normalize()
    }
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let up = if self.pitch.abs() > 1.565 { Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos()) * self.pitch.signum() } else { Vec3::Y };
        let view = Mat4::look_at_rh(self.eye(), self.target, up);
        let proj = if self.ortho {
            let h = self.dist * (FOV * 0.5).tan();
            Mat4::orthographic_rh(-h * aspect, h * aspect, -h, h, -500.0, 1000.0)
        } else {
            Mat4::perspective_rh(FOV, aspect, 0.05, 1000.0)
        };
        proj * view
    }
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-1.57, 1.57);
    }
    pub fn pan(&mut self, dx: f32, dy: f32, viewport_h: f32) {
        let k = 2.0 * self.dist * (FOV * 0.5).tan() / viewport_h.max(1.0);
        let (r, u) = (self.right(), self.up());
        self.target += (-r * dx + u * dy) * k;
    }
    /// Distance at which a sphere of radius `radius` fits entirely in view.
    pub fn fit_dist(&self, radius: f32, aspect: f32) -> f32 {
        (radius / (FOV * 0.5).tan() / aspect.clamp(0.2, 1.0) * 1.15).clamp(1.5, 300.0)
    }
    /// Looks around without moving (the eye stays put, the target rotates).
    pub fn look(&mut self, dx: f32, dy: f32) {
        let eye = self.eye();
        self.yaw -= dx * 0.005;
        self.pitch = (self.pitch + dy * 0.005).clamp(-1.57, 1.57);
        self.target = eye - self.dir() * self.dist;
    }
    /// Flies: forward (along the view direction), sideways and up.
    pub fn fly(&mut self, fwd: f32, right: f32, up: f32) {
        if self.ortho {
            self.dist = (self.dist * (-fwd * 0.25).exp()).clamp(0.2, 400.0);
        } else {
            self.target -= self.dir() * fwd;
        }
        self.target += self.right() * right + Vec3::Y * up;
    }
    pub fn zoom(&mut self, factor: f32) {
        let nd = self.dist * factor;
        if nd < 0.6 && factor < 1.0 && !self.ortho {
            // Already right on the target: instead of getting stuck, the camera keeps moving forward.
            self.target -= self.dir() * (1.0 - factor) * self.dist.max(2.0);
        } else {
            self.dist = nd.clamp(0.2, 400.0);
        }
    }
}

/// Camera frozen for one frame, with the screen rectangle it draws into.
#[derive(Clone, Copy)]
pub struct View {
    pub vp: Mat4,
    pub inv: Mat4,
    pub rect: Rect,
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
}

impl View {
    pub fn new(cam: &Camera, rect: Rect) -> View {
        let vp = cam.view_proj(rect.width() / rect.height().max(1.0));
        View { vp, inv: vp.inverse(), rect, eye: cam.eye(), right: cam.right(), up: cam.up(), forward: -cam.dir() }
    }

    pub fn project(&self, p: Vec3) -> Option<Pos2> {
        let c = self.vp * p.extend(1.0);
        if c.w <= 1e-5 {
            return None;
        }
        let n = c.truncate() / c.w;
        if n.z < 0.0 || n.z > 1.0 {
            return None;
        }
        Some(Pos2::new(
            self.rect.left() + (n.x * 0.5 + 0.5) * self.rect.width(),
            self.rect.top() + (0.5 - n.y * 0.5) * self.rect.height(),
        ))
    }

    /// Ray (origin, direction) passing through a screen point.
    pub fn ray(&self, pos: Pos2) -> (Vec3, Vec3) {
        let x = (pos.x - self.rect.left()) / self.rect.width() * 2.0 - 1.0;
        let y = 1.0 - (pos.y - self.rect.top()) / self.rect.height() * 2.0;
        let a = self.inv.project_point3(Vec3::new(x, y, 0.0));
        let b = self.inv.project_point3(Vec3::new(x, y, 1.0));
        (a, (b - a).normalize())
    }

    /// How many world units fit in one screen point at the depth of `p`.
    pub fn world_per_point(&self, p: Vec3) -> f32 {
        match (self.project(p), self.project(p + self.right)) {
            (Some(a), Some(b)) => 1.0 / a.distance(b).max(1e-4),
            _ => 0.01,
        }
    }
}
