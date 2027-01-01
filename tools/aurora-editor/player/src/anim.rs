//! Animates placed models. Every animated object owns its posed meshes, so
//! copies of one character can be in different moments of different clips.
use crate::models::{Draw, Model, Models};
use crate::simulation::Gait;
use aurora_engine::gltf_rig::{ClipTime, GltfRig};
use aurora_engine::{Mesh3DHandle, MeshVertex, Renderer};
use aurora_project::{Animator, Id};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Speeds the built-in walk and run look right at.
const WALK_SPEED: f32 = 1.9;
const RUN_SPEED: f32 = 4.6;

struct Actor {
    source: Arc<str>,
    /// Posed copy of each of the model's parts.
    meshes: Vec<Mesh3DHandle>,
    now: ClipTime,
    before: Option<ClipTime>,
    fade: f32,
    moving: bool,
    previewing: bool,
    uploaded: Option<PoseKey>,
    used: bool,
}

#[derive(Default)]
pub struct Animations {
    actors: BTreeMap<(Id, Id), Actor>,
    pub stats: PoseStats,
}

#[derive(Default, serde::Serialize)]
pub struct PoseStats {
    updated: usize,
    reused: usize,
}

#[derive(Clone, Copy, PartialEq)]
struct PoseKey {
    from: Option<ClipTime>,
    to: ClipTime,
    blend: f32,
}

impl PoseStats {
    fn needs_upload(&mut self, previous: Option<PoseKey>, next: PoseKey) -> bool {
        if previous == Some(next) {
            self.reused += 1;
            false
        } else {
            self.updated += 1;
            true
        }
    }
}

/// Which clip suits a movement, and how fast to play it.
fn choose(rig: &GltfRig, animator: &Animator, gait: Gait) -> Option<(usize, f32)> {
    let named = |name: &str| {
        (!name.is_empty())
            .then(|| rig.clips.iter().position(|clip| clip.name == name))
            .flatten()
    };
    let idle = named(&animator.idle)
        .or_else(|| rig.find(&["idle", "stand", "breath", "survey"]))
        .unwrap_or(0);
    let (clip, rate) = match gait {
        Gait::Idle => (idle, 1.0),
        Gait::Walk(speed) => {
            let chosen = named(&animator.walk);
            // An explicit walk used to override the whole locomotion cycle.
            let run = named(&animator.run).or_else(|| {
                rig.find(&["run", "sprint", "jog"])
                    .filter(|_| chosen.is_none())
            });
            match (chosen.or_else(|| rig.find(&["walk"])), run) {
                (None, Some(run)) => (run, speed / RUN_SPEED),
                (_, Some(run)) if speed > animator.run_threshold => (run, speed / RUN_SPEED),
                (Some(walk), _) => (walk, speed / WALK_SPEED),
                (None, None) => (idle, 1.0),
            }
        }
        Gait::Air => (
            named(&animator.jump)
                .or_else(|| rig.find(&["jump", "fall", "air"]))
                .unwrap_or(idle),
            1.0,
        ),
    };
    let rate = if matches!(gait, Gait::Walk(_)) {
        rate.clamp(0.5, 2.2)
    } else {
        rate
    };
    (clip < rig.clips.len()).then_some((clip, rate * animator.speed))
}

impl Animations {
    /// Poses one object for this frame and returns what to draw.
    #[allow(clippy::too_many_arguments)]
    pub fn pose<'a>(
        &mut self,
        renderer: &mut Renderer,
        models: &'a Models,
        key: (Id, Id),
        id: Id,
        animator: &Animator,
        gait: Gait,
        dt: f32,
        preview: Option<ClipTime>,
    ) -> Option<(&'a [Draw], &[Mesh3DHandle])> {
        let model: &Model = models.get(id)?;
        let rig = model.rig.as_ref()?;
        let (clip, rate) = match preview {
            Some(at) => {
                rig.clips.get(at.clip)?;
                (at.clip, 0.0)
            }
            None => choose(rig, animator, gait)?,
        };
        if self
            .actors
            .get(&key)
            .is_some_and(|actor| !Arc::ptr_eq(&actor.source, &model.source))
        {
            self.release(renderer, key);
        }
        let actor = self.actors.entry(key).or_insert_with(|| Actor {
            source: model.source.clone(),
            meshes: model
                .parts
                .iter()
                .map(|part| renderer.upload_moving_mesh3d(part))
                .collect(),
            now: ClipTime { clip, seconds: 0.0 },
            before: None,
            fade: 1.0,
            moving: false,
            previewing: false,
            uploaded: None,
            used: true,
        });
        actor.used = true;
        let moving = matches!(gait, Gait::Walk(_));
        if preview.is_some() || actor.previewing {
            // Enter play at time zero even if no sweep ran after scrubbing.
            actor.before = None;
            actor.now = preview.unwrap_or(ClipTime { clip, seconds: 0.0 });
            actor.fade = 1.0;
        } else if actor.now.clip != clip {
            // Steps keep their rhythm when walking turns into running.
            let phase = actor.now.seconds / rig.clips[actor.now.clip].seconds.max(1e-3);
            let carry = actor.moving && moving && phase.is_finite();
            actor.before = Some(actor.now);
            actor.now = ClipTime {
                clip,
                seconds: if carry {
                    phase * rig.clips[clip].seconds
                } else {
                    0.0
                },
            };
            actor.fade = 0.0;
        }
        actor.previewing = preview.is_some();
        actor.moving = moving;
        actor.fade = if animator.fade == 0.0 {
            1.0
        } else {
            (actor.fade + dt / animator.fade).min(1.0)
        };
        if actor.fade >= 1.0 {
            actor.before = None;
        }
        let length = rig.clips[clip].seconds;
        let next = actor.now.seconds + dt * rate;
        // A jump holds its last pose; everything else repeats.
        actor.now.seconds = if preview.is_some() || gait == Gait::Air {
            next.min(length)
        } else if length > 0.0 {
            next.rem_euclid(length)
        } else {
            0.0
        };
        let smooth = actor.fade * actor.fade * (3.0 - 2.0 * actor.fade);
        // Moving meshes belong to this actor and model source. World transforms
        // are submitted separately, so an unchanged local pose needs no skinning.
        let key = PoseKey {
            from: actor.before,
            to: actor.now,
            blend: smooth,
        };
        if !self.stats.needs_upload(actor.uploaded, key) {
            return Some((&model.draws, &actor.meshes));
        }
        let pose = rig.pose(actor.before, Some(actor.now), smooth);
        let mut vertices: Vec<MeshVertex> = Vec::new();
        for (part, &mesh) in actor.meshes.iter().enumerate() {
            rig.vertices(part, &pose, &mut vertices);
            renderer.update_mesh3d(mesh, &vertices);
        }
        actor.uploaded = Some(key);
        Some((&model.draws, &actor.meshes))
    }

    fn release(&mut self, renderer: &mut Renderer, key: (Id, Id)) {
        for mesh in self
            .actors
            .remove(&key)
            .into_iter()
            .flat_map(|actor| actor.meshes)
        {
            renderer.release_mesh3d(mesh);
        }
    }

    /// Frees objects that were not drawn since the last call.
    pub fn sweep(&mut self, renderer: &mut Renderer) {
        let unused: Vec<_> = self
            .actors
            .iter_mut()
            .filter_map(|(key, actor)| (!std::mem::take(&mut actor.used)).then_some(*key))
            .collect();
        for key in unused {
            self.release(renderer, key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_poses_reuse_meshes_but_fades_and_seeks_update_them() {
        let mut stats = PoseStats::default();
        let at = ClipTime {
            clip: 1,
            seconds: 0.5,
        };
        let pose = PoseKey {
            from: None,
            to: at,
            blend: 1.0,
        };
        assert!(stats.needs_upload(None, pose));
        assert!(!stats.needs_upload(Some(pose), pose));
        for next in [
            PoseKey {
                from: Some(at),
                ..pose
            },
            PoseKey { blend: 0.3, ..pose },
            PoseKey {
                to: ClipTime { seconds: 0.2, ..at },
                ..pose
            },
            PoseKey {
                to: ClipTime { clip: 2, ..at },
                ..pose
            },
        ] {
            assert!(stats.needs_upload(Some(pose), next));
        }
        assert_eq!((stats.updated, stats.reused), (5, 1));
    }

    #[test]
    fn custom_walk_keeps_legacy_override_until_a_run_is_assigned() {
        let rig = GltfRig::from_bytes(include_bytes!("../explorer.glb"))
            .unwrap()
            .unwrap();
        let mut actor = Animator {
            walk: "Walk".into(),
            ..Animator::default()
        };
        let chosen = |actor: &Animator, speed| {
            let (i, _) = choose(&rig, actor, Gait::Walk(speed)).unwrap();
            rig.clips[i].name.as_str()
        };
        assert_eq!(chosen(&actor, 5.0), "Walk");
        actor.run = "Run".into();
        actor.run_threshold = 4.0;
        assert_eq!(chosen(&actor, 4.0), "Walk");
        assert_eq!(chosen(&actor, 4.01), "Run");
        actor.run = "Deleted".into();
        assert_eq!(chosen(&actor, 6.0), "Walk");
    }

    #[test]
    fn the_built_in_explorer_has_clips_for_every_movement() {
        let bytes = include_bytes!("../explorer.glb");
        let rig = GltfRig::from_bytes(bytes).unwrap().unwrap();
        let animator = Animator::default();
        let clip = |gait| {
            let (clip, rate) = choose(&rig, &animator, gait).unwrap();
            (rig.clips[clip].name.as_str(), rate)
        };
        assert_eq!(clip(Gait::Idle), ("Idle", 1.0));
        assert_eq!(clip(Gait::Walk(1.9)), ("Walk", 1.0));
        assert_eq!(clip(Gait::Walk(4.6)), ("Run", 1.0));
        assert_eq!(clip(Gait::Air), ("Jump", 1.0));

        // Its surface faces outward and it is as tall as a default player.
        let parts = aurora_engine::GltfScene::textured_parts(bytes).unwrap();
        assert_eq!(parts.len(), rig.part_count());
        let (mut low, mut high) = (f32::MAX, f32::MIN);
        for part in &parts {
            let mesh = &part.part.mesh;
            for triangle in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[triangle[i] as usize]);
                let face = (b.position - a.position).cross(c.position - a.position);
                assert!(face.dot(a.normal + b.normal + c.normal) > -1e-6);
                low = low.min(a.position.y);
                high = high.max(a.position.y);
            }
        }
        assert!(
            (low + 0.9).abs() < 0.04 && (0.85..1.1).contains(&high),
            "{low} {high}"
        );
    }
}
