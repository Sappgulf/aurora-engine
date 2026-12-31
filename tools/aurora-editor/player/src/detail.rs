//! Screen-space detail for smooth unit primitives. Counts precede renderer culling.
use super::{Camera3D, Id, Mat4, Vec3};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Default, Serialize)]
pub struct Stats {
    levels: [u32; 3],
    full_triangles: u32,
    submitted_triangles: u32,
}

#[derive(Default)]
pub struct Detail {
    pub stats: Stats,
    context: (Id, u64, bool),
    history: HashMap<(Id, Id), usize>,
    eye: Vec3,
    forward: Vec3,
    focal_pixels: f32,
}

impl Detail {
    pub fn begin(
        &mut self,
        camera: &Camera3D,
        height: u32,
        enabled: bool,
        context: (Id, u64, bool),
    ) {
        self.stats = Stats::default();
        if self.context != context || !enabled {
            self.history.clear();
            self.context = context;
        }
        self.eye = camera.position;
        self.forward = (camera.target - camera.position).normalize_or_zero();
        self.focal_pixels = if enabled {
            height as f32 * 0.5 / (camera.vertical_fov_radians * 0.5).tan()
        } else {
            0.0
        };
    }

    pub fn choose(&mut self, key: (Id, Id), matrix: Mat4, triangles: [u32; 3]) -> usize {
        let level = if self.focal_pixels > 0.0 {
            let pixels = self.diameter(matrix);
            let level = level_for(pixels, self.history.get(&key).copied());
            self.history.insert(key, level);
            level
        } else {
            0
        };
        self.stats.levels[level] += 1;
        self.stats.full_triangles += triangles[0];
        self.stats.submitted_triangles += triangles[level];
        level
    }

    fn diameter(&self, matrix: Mat4) -> f32 {
        // All three shapes fit a radius-0.5 sphere. Bound the maximum stretch
        // by the largest absolute row sum of AᵀA, including parent shear.
        let x = matrix.x_axis.truncate();
        let y = matrix.y_axis.truncate();
        let z = matrix.z_axis.truncate();
        let xy = x.dot(y).abs();
        let xz = x.dot(z).abs();
        let yz = y.dot(z).abs();
        let diameter = (x.length_squared() + xy + xz)
            .max(y.length_squared() + xy + yz)
            .max(z.length_squared() + xz + yz)
            .sqrt();
        let offset = matrix.w_axis.truncate() - self.eye;
        let depth = offset.dot(self.forward);
        let nearest = depth - diameter * 0.5;
        if nearest <= 0.0 {
            return f32::INFINITY;
        }
        // Perspective stretches silhouettes near the edge of a wide lens.
        self.focal_pixels * diameter / nearest * (offset.length() / depth).max(1.0)
    }
}

fn level_for(pixels: f32, previous: Option<usize>) -> usize {
    if !pixels.is_finite() || pixels >= if previous == Some(0) { 72. } else { 88. } {
        0
    } else if pixels < if previous == Some(2) { 28. } else { 22. } {
        2
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lens() -> Camera3D {
        let mut camera = Camera3D::new(1000., 1000.);
        camera.position = Vec3::ZERO;
        camera.target = Vec3::NEG_Z;
        camera.vertical_fov_radians = 90_f32.to_radians();
        camera
    }
    fn at(depth: f32) -> Mat4 {
        Mat4::from_translation(Vec3::NEG_Z * depth)
    }

    #[test]
    fn hysteresis_separates_instances_and_resets_on_project_edits() {
        let mut d = Detail::default();
        let counts = [800, 320, 96];
        d.begin(&lens(), 1000, true, (1, 0, true));
        assert_eq!(d.choose((7, 9), at(2.), counts), 0);
        assert_eq!(d.choose((7, 9), at(6.75), counts), 0);
        assert_eq!(d.choose((8, 9), at(6.75), counts), 1);
        assert_eq!(d.choose((7, 9), at(30.), counts), 2);
        assert_eq!(d.choose((7, 9), at(20.5), counts), 2);
        assert_eq!(d.choose((8, 9), at(20.5), counts), 1);
        assert_eq!(d.stats.levels, [2, 2, 2]);
        assert_eq!(d.stats.submitted_triangles, 2432);
        d.begin(&lens(), 1000, true, (1, 1, true));
        assert_eq!(d.choose((7, 9), at(20.5), counts), 1);
        assert_eq!(d.stats.levels, [0, 1, 0]);
    }

    #[test]
    fn projection_accounts_for_lens_resolution_scale_and_near_plane() {
        let mut d = Detail::default();
        let mut camera = lens();
        let key = (1, 2);
        let counts = [800, 320, 96];
        d.begin(&camera, 1000, true, (1, 0, false));
        assert_eq!(d.choose(key, at(15.), counts), 1);
        assert_eq!(
            d.choose(
                key,
                at(15.) * Mat4::from_scale(Vec3::new(4., 1., 1.)),
                counts
            ),
            0
        );
        assert_eq!(d.choose(key, at(0.25), counts), 0);
        d.begin(&camera, 500, true, (1, 0, false));
        assert_eq!(d.choose(key, at(15.), counts), 2);
        camera.vertical_fov_radians = 15_f32.to_radians();
        d.begin(&camera, 500, true, (1, 0, false));
        assert_eq!(d.choose(key, at(15.), counts), 0);
        d.begin(&camera, 500, false, (1, 0, false));
        assert_eq!(d.choose(key, at(400.), counts), 0);
        assert_eq!(d.stats.full_triangles, d.stats.submitted_triangles);
        assert!(d.history.is_empty());
    }
}
