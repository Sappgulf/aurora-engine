//! Local momentum transfer from an authored falling sheet and its splash.
use glam::{Mat4, Vec3};

pub(crate) struct Waterfall {
    inverse: Mat4,
    center: Vec3,
    normal: Vec3,
    downhill: Vec3,
    pub(crate) foot: Vec3,
    pub(crate) outflow: Vec3,
    pub(crate) width: f32,
    pub(crate) strength: f32,
    radius: f32,
    thickness: f32,
}

fn fade(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Waterfall {
    pub(crate) fn from_part(part: &aurora_project::Evaluated<'_>) -> Option<Self> {
        let mesh = part.item.components.mesh?;
        if mesh.surface != aurora_project::Surface::Waterfall
            || mesh.shape != aurora_project::Shape::Plane
        {
            return None;
        }
        Self::new(part.matrix, mesh.waterfall_strength)
    }

    fn new(matrix: Mat4, strength: f32) -> Option<Self> {
        let inverse = matrix.inverse();
        let width = matrix.x_axis.truncate();
        let downhill = -matrix.z_axis.truncate().normalize_or_zero();
        let normal = width.cross(downhill).normalize_or_zero();
        if strength <= 0.0 || !inverse.is_finite() || downhill.y >= -0.22 || normal == Vec3::ZERO {
            return None;
        }
        let horizontal = downhill.with_y(0.0);
        let outflow = if horizontal.length_squared() > 0.015 {
            horizontal.normalize()
        } else {
            normal.with_y(0.0).normalize_or_zero()
        };
        Some(Self {
            inverse,
            center: matrix.w_axis.truncate(),
            normal,
            downhill,
            foot: matrix.transform_point3(Vec3::new(0.0, 0.0, -0.5)),
            outflow,
            width: width.length(),
            strength,
            radius: (width.length() * 0.78).clamp(0.8, 8.0),
            thickness: (width.length() * 0.22).clamp(0.34, 1.65),
        })
    }

    fn acceleration(&self, at: Vec3, wet: bool) -> Vec3 {
        let offset = (at - self.center).dot(self.normal);
        let local = self.inverse.transform_point3(at - self.normal * offset);
        let width = fade((0.5 - local.x.abs()) * 7.0);
        let along = fade((0.515 - local.z.abs()) * 10.0);
        let sheet = width * along * fade(1.0 - offset.abs() / self.thickness);
        let mut force = self.downhill * (17.0 * sheet);

        if wet {
            let delta = at - self.foot;
            let radial = delta.with_y(0.0);
            let reach = fade(1.0 - radial.length() / self.radius);
            let depth = fade(1.0 - delta.y.abs() / 2.1);
            // Surface water spreads from the impact, biased downstream.
            let outward = (self.outflow + radial / self.radius * 1.25).normalize_or_zero();
            force += (outward * 10.0 - Vec3::Y * 5.0) * reach * depth;
        }
        force.clamp_length_max(20.0) * self.strength
    }
}

pub(super) fn acceleration(falls: &[Waterfall], at: Vec3, wet: bool) -> Vec3 {
    falls
        .iter()
        .map(|fall| fall.acceleration(at, wet))
        .max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        .unwrap_or(Vec3::ZERO)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    #[test]
    fn tilted_sheet_and_wet_impact_follow_the_authored_orientation() {
        let rotation = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-1.15);
        let matrix =
            Mat4::from_scale_rotation_translation(Vec3::new(4., 1., 8.), rotation, Vec3::Y * 3.);
        let falls = [Waterfall::new(matrix, 1.0).unwrap()];
        let center = matrix.w_axis.truncate();
        assert!(acceleration(&falls, center, false).y < -10.0);
        let bank = matrix.transform_point3(Vec3::new(0.7, 0.0, 0.0));
        assert_eq!(acceleration(&falls, bank, false), Vec3::ZERO);
        let foot = falls[0].foot;
        let pool = foot + falls[0].outflow * 1.1 - Vec3::Y * 0.4;
        let plume = acceleration(&falls, pool, true);
        assert!(plume.dot(falls[0].outflow) > 3.0);
        assert!(acceleration(&falls, pool, false).length() < plume.length() * 0.5);
        assert!(Waterfall::new(Mat4::IDENTITY, 1.0).is_none());
        assert!(Waterfall::new(matrix, 0.0).is_none());
        let strong = Waterfall::new(matrix, 2.25).unwrap();
        assert!(strong
            .acceleration(pool, true)
            .abs_diff_eq(plume * 2.25, 1e-4));
    }
}
