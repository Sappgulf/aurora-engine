//! Local lights can affect the view even when the emitter itself is off screen.
use aurora_engine::{Camera3D, PointLight3D, MAX_POINT_LIGHTS_3D};
use glam::Vec3;
use serde::Serialize;

#[derive(Default, Serialize)]
pub struct LightStats {
    total: usize,
    inactive: usize,
    outside: usize,
    submitted: usize,
    over_budget: usize,
    limit: usize,
}

pub fn select(lights: &mut Vec<PointLight3D>, camera: &Camera3D, focus: Vec3) -> LightStats {
    let mut stats = LightStats {
        total: lights.len(),
        limit: MAX_POINT_LIGHTS_3D,
        ..Default::default()
    };
    if lights.is_empty() {
        return stats;
    }
    // wgpu clips x and y to [-w,w], but z to [0,w]. Normalize once so
    // plane distances can be compared directly to each world-space radius.
    let [x, y, z, w] = camera
        .view_projection()
        .transpose()
        .to_cols_array_2d()
        .map(glam::Vec4::from_array);
    let planes = [w + x, w - x, w + y, w - y, z, w - z].map(|p| p / p.truncate().length());
    lights.retain(|light| {
        if light.intensity <= 0.0
            || light.range <= 0.0
            || light.color.r.max(light.color.g).max(light.color.b) <= 0.0
        {
            stats.inactive += 1;
            return false;
        }
        if planes
            .iter()
            .any(|p| p.dot(light.position.extend(1.0)) < -light.range - 0.001)
        {
            stats.outside += 1;
            return false;
        }
        true
    });
    // Stable ordering preserves authored priority on ties, including shadow slots.
    lights.sort_by(|a, b| {
        a.position
            .distance_squared(focus)
            .total_cmp(&b.position.distance_squared(focus))
    });
    stats.over_budget = lights.len().saturating_sub(stats.limit);
    lights.truncate(stats.limit);
    stats.submitted = lights.len();
    stats
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_engine::Color;

    fn camera() -> Camera3D {
        let mut camera = Camera3D::new(900., 900.);
        camera.position = Vec3::ZERO;
        camera.target = Vec3::NEG_Z;
        camera.vertical_fov_radians = 90f32.to_radians();
        camera.far = 100.;
        camera
    }

    fn lamp(x: f32, z: f32) -> PointLight3D {
        PointLight3D {
            position: Vec3::new(x, 0., z),
            color: Color::WHITE,
            intensity: 1.,
            range: 1.,
            shadows: false,
        }
    }

    #[test]
    fn lights_behind_camera_cannot_starve_visible_lights() {
        let mut lights = vec![lamp(0., 2.); MAX_POINT_LIGHTS_3D];
        let visible = lamp(0., -15.);
        lights.push(visible);
        let stats = select(&mut lights, &camera(), Vec3::ZERO);
        assert_eq!(lights, vec![visible]);
        assert_eq!(stats.outside, MAX_POINT_LIGHTS_3D);
        assert_eq!(stats.over_budget, 0);
    }

    #[test]
    fn intersecting_spheres_survive_and_disabled_lights_do_not_use_slots() {
        let mut off = lamp(0., -1.);
        off.intensity = 0.;
        let mut lights = vec![
            off,
            lamp(6., -5.),
            lamp(7., -5.),
            lamp(0., 0.5),
            lamp(0., -102.),
        ];
        let stats = select(&mut lights, &camera(), Vec3::ZERO);
        assert_eq!(
            (stats.total, stats.inactive, stats.outside, stats.submitted),
            (5, 1, 2, 2)
        );
        assert_eq!(lights, vec![lamp(0., 0.5), lamp(6., -5.)]);
    }

    #[test]
    fn crowded_view_preserves_nearest_lights_and_authored_ties() {
        let mut lights = vec![lamp(0., -50.); MAX_POINT_LIGHTS_3D];
        lights.extend([lamp(1., -3.), lamp(-1., -3.)]);
        let stats = select(&mut lights, &camera(), Vec3::ZERO);
        assert_eq!(stats.over_budget, 2);
        assert_eq!(lights.len(), MAX_POINT_LIGHTS_3D);
        assert_eq!(&lights[..2], &[lamp(1., -3.), lamp(-1., -3.)]);
    }
}
