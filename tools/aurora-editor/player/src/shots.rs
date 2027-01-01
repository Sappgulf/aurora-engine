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

    fn intro_document() -> serde_json::Value {
        let mut document: serde_json::Value = serde_json::from_str(crate::PLAYGROUND).unwrap();
        document["scenes"][0]["intro_seconds"] = json!(2.0);
        let camera = document["scenes"][0]["entities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|item| item["components"].get("camera").is_some())
            .unwrap();
        camera["components"]["camera"]["shot"] = json!({"at":0.0,"blend":0.0});
        document
    }

    #[test]
    fn round15_authored_intro_roundtrips_and_rejects_invalid_or_unplayable_scenes() {
        let document = intro_document();
        let parsed = Project::parse(&document.to_string()).expect("valid playable intro");
        assert_eq!(
            serde_json::to_value(&parsed).unwrap()["scenes"][0]["intro_seconds"],
            2.0
        );
        for seconds in [0.0, -1.0, 61.0] {
            let mut invalid = document.clone();
            invalid["scenes"][0]["intro_seconds"] = json!(seconds);
            assert!(Project::parse(&invalid.to_string()).is_err());
        }
        let mut invalid = document.clone();
        for entity in invalid["scenes"][0]["entities"].as_array_mut().unwrap() {
            if let Some(camera) = entity["components"].get_mut("camera") {
                camera.as_object_mut().unwrap().remove("shot");
            }
        }
        assert!(Project::parse(&invalid.to_string()).is_err());
        let mut invalid = document;
        for entity in invalid["scenes"][0]["entities"].as_array_mut().unwrap() {
            entity["components"]
                .as_object_mut()
                .unwrap()
                .remove("player");
        }
        assert!(Project::parse(&invalid.to_string()).is_err());
    }

    #[test]
    fn round15_playable_intro_handoff_freezes_gameplay_rejects_drive_and_restarts() {
        let mut player = Player::new(Project::parse(&intro_document().to_string()).unwrap(), true);
        player.command("play", &json!(true)).unwrap();
        player.prepare_simulation();
        let input = aurora_engine::Input::default();
        let beginning = player.play_state().unwrap();
        assert_eq!(beginning["intro"]["remaining"], 2.0);
        assert!(player
            .command(
                "drive",
                &json!([{"seconds":1.0,"walk":[0.0,1.0],"jump":true}])
            )
            .is_err());
        player.advance(&input, 0.5);
        let during = player.play_state().unwrap();
        assert_eq!(during["intro"]["remaining"], 1.5);
        assert_eq!(during["seconds"], 0.0);
        assert_eq!(during["player"], beginning["player"]);
        player.command("skip_intro", &json!(null)).unwrap();
        assert!(player.play_state().unwrap()["intro"].is_null());
        assert!(player.command("skip_intro", &json!(null)).is_err());
        player.command("restart", &json!(null)).unwrap();
        player.prepare_simulation();
        assert_eq!(player.play_state().unwrap()["intro"]["remaining"], 2.0);
        for _ in 0..120 {
            player.advance(&input, 1.0 / 60.0);
        }
        assert!(player.play_state().unwrap()["intro"].is_null());
        assert_eq!(player.play_state().unwrap()["seconds"], 0.0);
    }

    #[test]
    fn round15_intro_settings_are_one_undo_step_and_cannot_break_the_track() {
        let mut document = intro_document();
        document["scenes"][0]
            .as_object_mut()
            .unwrap()
            .remove("intro_seconds");
        let original = Project::parse(&document.to_string()).unwrap();
        let mut player = Player::new(original.clone(), true);
        let before = serde_json::to_value(player.editor.project()).unwrap();
        assert!(before["scenes"][0].get("intro_seconds").is_none());
        player
            .command("edit", &json!({"op":"set_intro","seconds":3.0}))
            .unwrap();
        let after = serde_json::to_value(player.editor.project()).unwrap();
        assert_eq!(after["scenes"][0]["intro_seconds"], 3.0);
        assert!(player
            .command("edit", &json!({"op":"set_intro","seconds":61.0}))
            .is_err());
        assert_eq!(
            serde_json::to_value(player.editor.project()).unwrap(),
            after
        );
        player.command("undo", &json!(null)).unwrap();
        assert_eq!(player.editor.project(), &original);
    }

    #[test]
    fn round15_menu_skip_consumes_handoff_input_on_keyboard_and_gamepad() {
        // A clean skip followed by one genuinely neutral simulation step is
        // the physics oracle. Rapier can depenetrate a newly spawned character
        // upwards even when no jump was applied.
        let mut neutral = Player::new(Project::parse(&intro_document().to_string()).unwrap(), true);
        neutral.command("play", &json!(true)).unwrap();
        neutral.prepare_simulation();
        neutral.command("skip_intro", &json!(null)).unwrap();
        neutral.advance(&aurora_engine::Input::default(), 1.0 / 60.0);
        let expected = neutral.play_state().unwrap()["player"]["position"].clone();
        for gamepad in [false, true] {
            let mut player =
                Player::new(Project::parse(&intro_document().to_string()).unwrap(), true);
            player.command("play", &json!(true)).unwrap();
            player.prepare_simulation();
            let mut input = aurora_engine::Input::default();
            if gamepad {
                input.simulate_gamepad_button(0, aurora_engine::PadButton::North, true);
                input.simulate_gamepad_button(0, aurora_engine::PadButton::South, true);
                input.simulate_gamepad_button(0, aurora_engine::PadButton::West, true);
                input.simulate_gamepad_stick(0, aurora_engine::input::PadStick::Left, Vec2::Y);
            } else {
                input.simulate_key(winit::keyboard::KeyCode::Enter, true);
                input.simulate_key(winit::keyboard::KeyCode::Space, true);
                input.simulate_key(winit::keyboard::KeyCode::KeyW, true);
                input.simulate_key(winit::keyboard::KeyCode::KeyF, true);
            }
            assert!(player.menu_input(&input));
            assert!(player.play_state().unwrap()["intro"].is_null());
            let blocked = player.controls(&input, 1.0 / 60.0);
            assert_eq!(blocked.walk, Vec2::ZERO);
            assert!(!blocked.jump && !blocked.interact);
            assert!(player.play.intro_handoff);
            player.advance(&input, 1.0 / 60.0);
            let after = player.play_state().unwrap()["player"]["position"].clone();
            for axis in [0, 1, 2] {
                assert!(
                    (after[axis].as_f64().unwrap() - expected[axis].as_f64().unwrap()).abs() < 1e-4
                );
            }
        }
    }

    #[test]
    fn round15_camera_track_hands_off_to_exact_player_view() {
        let mut document = intro_document();
        let camera = document["scenes"][0]["entities"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|item| item["components"].get("camera").is_some())
            .unwrap();
        camera["transform"]["position"] = json!([12.0, 4.0, 8.0]);
        let mut player = Player::new(Project::parse(&document.to_string()).unwrap(), true);
        player.command("play", &json!(true)).unwrap();
        player.prepare_simulation();
        let current_view = |player: &Player| {
            let scene = player.editor.scene();
            let world = scene.world_transforms(player.time, None);
            let parts = player.editor.project().evaluate(scene, &world, player.time);
            player.resolved_camera(Vec2::new(1280.0, 720.0), &parts, 0.0)
        };
        assert!(
            current_view(&player)
                .position
                .distance(Vec3::new(12.0, 4.0, 8.0))
                < 1e-4
        );
        let (eye, forward) = player.play.simulation.as_ref().unwrap().view(0.0).unwrap();
        player.command("skip_intro", &json!(null)).unwrap();
        let camera = current_view(&player);
        assert!(camera.position.distance(eye) < 1e-4);
        assert!((camera.target - camera.position).distance(forward) < 1e-4);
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
