//! Scene camera cuts. Scan adjacent cues without allocating or sorting each frame.
use super::{Camera3D, Evaluated, Mat3, Mat4, Quat, Vec3};
use aurora_project::Camera;

fn orientation(matrix: Mat4) -> Quat {
    // A scaled parent may shear the basis. Rebuild it before interpolation.
    let back = matrix.z_axis.truncate().normalize();
    let right = matrix.y_axis.truncate().cross(back).normalize();
    Quat::from_mat3(&Mat3::from_cols(right, back.cross(right), back)).normalize()
}

pub(super) fn frame(view: &mut Camera3D, parts: &[Evaluated<'_>], seconds: f32) {
    let mut fallback = None;
    let mut previous: Option<(f32, Mat4, Camera)> = None;
    let mut next: Option<(f32, Mat4, Camera)> = None;
    for part in parts {
        let Some(camera) = part.item.components.camera else {
            continue;
        };
        fallback.get_or_insert((0.0, part.matrix, camera));
        // Instanced prefabs must not insert repeated cues in their host scene.
        if part.owner != part.item.id {
            continue;
        }
        let Some(shot) = camera.shot else { continue };
        let cue = (shot.at, part.matrix, camera);
        if shot.at <= seconds {
            if previous.is_none_or(|p| shot.at > p.0) {
                previous = Some(cue);
            }
        } else if next.is_none_or(|p| shot.at < p.0) {
            next = Some(cue);
        }
    }
    let Some((at, matrix, camera)) = previous.or(next).or(fallback) else {
        return;
    };
    let mut position = matrix.w_axis.truncate();
    let mut rotation = orientation(matrix);
    let mut fov = camera.fov;
    if let Some((end, target, lens)) = next {
        let duration = lens.shot.unwrap().blend.min(end - at);
        if duration > 0.0 && seconds > end - duration {
            let t = (1.0 - (end - seconds) / duration).clamp(0., 1.);
            let eased = t * t * (3.0 - 2.0 * t);
            position = position.lerp(target.w_axis.truncate(), eased);
            rotation = rotation.slerp(orientation(target), eased);
            fov += (lens.fov - fov) * eased;
        }
    }
    view.position = position;
    view.target = position + rotation * Vec3::NEG_Z;
    view.up = rotation * Vec3::Y;
    view.vertical_fov_radians = fov.to_radians();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Player, Project, Vec2, EXAMPLE};
    use aurora_project::Shot;
    use serde_json::json;

    fn sequence() -> Project {
        let mut p = Project::parse(EXAMPLE).unwrap();
        let scene = &mut p.scenes[0];
        let mut camera = scene
            .entities
            .iter()
            .find(|e| e.components.camera.is_some())
            .unwrap()
            .clone();
        for (at, blend, x, yaw, fov) in [
            (6., 0., 30., 0., 40.),
            (0., 0., 0., 170., 30.),
            (4., 2., 10., -170., 70.),
        ] {
            camera.id = p.next_id;
            p.next_id += 1;
            camera.transform.position = [x, 0., 0.];
            camera.transform.rotation = [0., yaw, 0.];
            camera.components.camera = Some(Camera {
                fov,
                shot: Some(Shot { at, blend }),
            });
            scene.entities.push(camera.clone());
        }
        p
    }

    fn view(player: &Player) -> Camera3D {
        let scene = player.editor.scene();
        let t = player.shot_preview.unwrap_or(player.time);
        let world = scene.world_transforms(t, None);
        let parts = player.editor.project().evaluate(scene, &world, t);
        player.camera(Vec2::new(1280., 720.), &parts)
    }

    #[test]
    fn exported_sequence_blends_short_arc_and_cuts_at_boundary() {
        let document = serde_json::to_string(&sequence()).unwrap();
        let mut player = Player::new(Project::parse(&document).unwrap(), false);
        for (time, x) in [
            (0., 0.),
            (2., 0.),
            (2.5, 1.5625),
            (3., 5.),
            (4., 10.),
            (5.99, 10.),
            (6., 30.),
            (100., 30.),
        ] {
            player.time = time;
            let camera = view(&player);
            assert!((camera.position.x - x).abs() < 1e-4);
            if time == 3. {
                assert!((camera.vertical_fov_radians.to_degrees() - 50.).abs() < 1e-4);
                assert!((camera.target - camera.position).distance(Vec3::Z) < 1e-4);
            }
        }
    }

    #[test]
    fn preview_is_non_destructive_and_resets_on_edit_or_play() {
        let mut player = Player::new(sequence(), true);
        let orbit = view(&player).position;
        let revision = player.editor.revision();
        player.command("shot_preview", &json!(3)).unwrap();
        assert_eq!(view(&player).position.x, 5.);
        assert_eq!(revision, player.editor.revision());
        player.command("shot_preview", &json!(null)).unwrap();
        assert_eq!(view(&player).position, orbit);
        assert!(player.command("shot_preview", &json!(-1)).is_err());
        player.command("shot_preview", &json!(4)).unwrap();
        player.command("select", &json!(2)).unwrap();
        assert_eq!(player.shot_preview, None);
        player.command("shot_preview", &json!(3)).unwrap();
        player.command("play", &json!(true)).unwrap();
        assert_eq!(player.shot_preview, None);
        assert_eq!(view(&player).position.x, 0.);
    }

    #[test]
    fn legacy_camera_and_invalid_timings() {
        let p = Project::parse(EXAMPLE).unwrap();
        assert!(!serde_json::to_string(&p).unwrap().contains("\"shot\""));
        let player = Player::new(p, false);
        assert_eq!(view(&player).position, Vec3::new(7.25, 6.5, 10.55));
        for (at, blend) in [(-1., 0.), (3601., 0.), (1., 2.), (0., -1.)] {
            let mut p = sequence();
            p.scenes[0]
                .entities
                .last_mut()
                .unwrap()
                .components
                .camera
                .as_mut()
                .unwrap()
                .shot = Some(Shot { at, blend });
            assert!(p.validate().is_err());
        }
    }
}
