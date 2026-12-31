//! Conservative visibility tests for right-handed wgpu clip space.
//! Shared by imported and procedural meshes; independent of a graphics device.

use glam::{Mat4, Vec3};

/// Local-space axis-aligned bounds. Transform the camera or light matrix, not
/// the box: this remains conservative under rotation, shear and negative scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeshBounds {
    center: Vec3,
    half: Vec3,
}

impl MeshBounds {
    pub fn from_positions(mut points: impl Iterator<Item = Vec3>) -> Option<Self> {
        let first = points.next()?;
        let (mut min, mut max) = (first, first);
        if !first.is_finite() {
            return None;
        }
        for p in points {
            if !p.is_finite() {
                return None;
            }
            min = min.min(p);
            max = max.max(p);
        }
        Some(Self {
            center: min * 0.5 + max * 0.5,
            half: max * 0.5 - min * 0.5,
        })
    }

    /// False only when the entire box is outside one clip plane. A touching
    /// box is visible. Matrices are projection × view × object-to-world.
    pub fn potentially_visible(self, clip_from_local: Mat4) -> bool {
        let rows = clip_from_local.transpose();
        let (x, y, z, w) = (rows.x_axis, rows.y_axis, rows.z_axis, rows.w_axis);
        // WebGPU depth is 0..w (not OpenGL's -w..w).
        for plane in [w + x, w - x, w + y, w - y, z, w - z] {
            let n = plane.truncate();
            let center_d = n.dot(self.center) + plane.w;
            let radius = n.abs().dot(self.half);
            // Include near-touching boxes even for large world-space offsets.
            let epsilon = (n.abs().dot(self.center.abs()) + plane.w.abs() + radius + 1.0)
                * (8.0 * f32::EPSILON);
            if center_d + radius < -epsilon {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    #[test]
    fn culls_all_six_webgpu_planes_but_keeps_their_boundaries() {
        let point = MeshBounds::from_positions([Vec3::ZERO].into_iter()).unwrap();
        for (axis, distance) in [
            (Vec3::X, 1.),
            (-Vec3::X, 1.),
            (Vec3::Y, 1.),
            (-Vec3::Y, 1.),
            (Vec3::Z, 1.),
            (-Vec3::Z, 0.),
        ] {
            assert!(point.potentially_visible(Mat4::from_translation(axis * distance)));
            assert!(!point.potentially_visible(Mat4::from_translation(axis * (distance + 0.01))));
        }
    }

    #[test]
    fn clipped_center_does_not_remove_visible_elongated_mirrored_mesh() {
        let bounds =
            MeshBounds::from_positions([Vec3::splat(-0.5), Vec3::splat(0.5)].into_iter()).unwrap();
        let p = Mat4::perspective_rh(1.0, 1.0, 0.1, 50.);
        let world = Mat4::from_scale_rotation_translation(
            Vec3::new(-5., 1., 1.),
            Quat::from_rotation_z(0.4),
            Vec3::new(3., 0., -4.),
        );
        assert!(bounds.potentially_visible(p * world));
        assert!(!bounds.potentially_visible(p * Mat4::from_translation(Vec3::new(0., 0., 3.))));
        assert!(bounds.potentially_visible(p * Mat4::from_translation(Vec3::new(0., 0., -0.1))));
        assert!(MeshBounds::from_positions([Vec3::splat(f32::NAN)].into_iter()).is_none());
    }

    #[test]
    fn camera_and_light_visibility_are_independent() {
        let b =
            MeshBounds::from_positions([Vec3::splat(-0.5), Vec3::splat(0.5)].into_iter()).unwrap();
        let model = Mat4::from_translation(Vec3::new(6., 0., -3.));
        let eye = Mat4::perspective_rh(1.0, 1.0, 0.1, 30.);
        let light = Mat4::orthographic_rh(-10., 10., -10., 10., 0.1, 30.);
        assert!(!b.potentially_visible(eye * model));
        assert!(b.potentially_visible(light * model));
    }
}
