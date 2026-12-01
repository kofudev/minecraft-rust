//! Caméra vanilla (yaw 0 = sud, pitch positif = vers le bas), projection reverse-Z, frustum.
use glam::{DVec3, Mat4, Vec3, Vec4};

#[derive(Clone, Debug)]
pub struct Camera {
    pub eye: DVec3,
    /// Rotation seule (+ balancement) : le monde est rendu relativement à l'œil.
    pub view: Mat4,
    pub proj: Mat4,
    pub view_proj: Mat4,
    pub forward: Vec3,
    pub up: Vec3,
    pub right: Vec3,
    planes: [Vec4; 4],
    pub fov_y: f32,
    pub aspect: f32,
}

/// Plan proche vanilla (0.05).
pub const NEAR: f32 = 0.05;

/// Vecteur de vue `Entity.getVectorForRotation`.
pub fn look_dir(yaw: f32, pitch: f32) -> Vec3 {
    let (y, p) = (yaw.to_radians(), pitch.to_radians());
    Vec3::new(-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos())
}

impl Camera {
    /// `bob` : matrice de balancement (GameRenderer.applyBobbing) appliquée avant la rotation de vue.
    pub fn new(eye: DVec3, yaw: f32, pitch: f32, fov_deg: f32, aspect: f32, bob: Mat4) -> Camera {
        let rot = Mat4::from_rotation_x(pitch.to_radians()) * Mat4::from_rotation_y((yaw + 180.0).to_radians());
        let view = bob * rot;
        let fov_y = fov_deg.to_radians();
        let proj = Mat4::perspective_infinite_reverse_rh(fov_y, aspect.max(1e-3), NEAR);
        let view_proj = proj * view;
        let inv = view.inverse();
        let forward = inv.transform_vector3(Vec3::NEG_Z).normalize();
        let up = inv.transform_vector3(Vec3::Y).normalize();
        let right = inv.transform_vector3(Vec3::X).normalize();
        let m = view_proj.transpose();
        let (r0, r1, r3) = (m.x_axis, m.y_axis, m.w_axis);
        let planes = [r3 + r0, r3 - r0, r3 + r1, r3 - r1];
        Camera { eye, view, proj, view_proj, forward, up, right, planes, fov_y, aspect }
    }

    /// Boîte (relative à l'œil) au moins partiellement dans le frustum (plans latéraux).
    pub fn aabb_visible(&self, min: Vec3, max: Vec3) -> bool {
        for p in &self.planes {
            let v = Vec3::new(
                if p.x >= 0.0 { max.x } else { min.x },
                if p.y >= 0.0 { max.y } else { min.y },
                if p.z >= 0.0 { max.z } else { min.z },
            );
            if p.truncate().dot(v) + p.w < 0.0 {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaw_zero_looks_south_and_frustum_culls_behind() {
        let d = look_dir(0.0, 0.0);
        assert!((d - Vec3::Z).length() < 1e-5);
        assert!((look_dir(90.0, 0.0) - Vec3::NEG_X).length() < 1e-5);
        assert!((look_dir(0.0, 90.0) - Vec3::NEG_Y).length() < 1e-5);
        let c = Camera::new(DVec3::ZERO, 0.0, 0.0, 70.0, 16.0 / 9.0, Mat4::IDENTITY);
        assert!((c.forward - Vec3::Z).length() < 1e-4);
        assert!(c.aabb_visible(Vec3::new(-1.0, -1.0, 10.0), Vec3::new(1.0, 1.0, 12.0)));
        assert!(!c.aabb_visible(Vec3::new(-1.0, -1.0, -12.0), Vec3::new(1.0, 1.0, -10.0)));
    }
}
