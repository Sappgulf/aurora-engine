//! Play-mode physics and gameplay, built from a scene's authored objects.
//! It never edits the document: stopping Play simply drops the simulation.
mod rules;
pub(crate) mod waterfall;

use aurora_project::{
    BodyKind, Character, Evaluated, Id, PlayerView, Shape as MeshShape, SoundKind, Surface,
    Trigger, TriggerAction,
};
use glam::{EulerRot, Mat4, Quat, Vec2, Vec3};
use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::na;
use rapier3d::parry::query::intersection_test;
use rapier3d::prelude::*;
use rules::{Foe, Glide, Happening, Script, Volume};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};

const GRAVITY: f32 = 9.81;
/// Characters fall faster than objects, which makes jumps feel responsive.
const PLAYER_GRAVITY: f32 = 22.0;
const PLAYER_MASS: f32 = 20.0;
/// How far below the lowest object something falls before it is out of play.
const FALL_LIMIT: f32 = 25.0;
/// Grace period for jumping just after a ledge or just before landing.
const JUMP_GRACE: f32 = 0.12;

/// One frame of player intent. `walk` is (right, forward) relative to the view.
#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    pub walk: Vec2,
    pub jump: bool,
    /// Use whatever is within reach.
    pub interact: bool,
}

/// A sound that just happened, somewhere in the world or everywhere.
#[derive(Clone, Copy, Debug)]
pub struct Cue {
    pub sound: SoundKind,
    pub at: Option<Vec3>,
}

/// How a character is moving, for choosing its animation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gait {
    Idle,
    /// Units per second.
    Walk(f32),
    Air,
}

/// What carries over from one scene to the next, and into saved progress.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Progress {
    pub points: u32,
    pub health: Option<f32>,
    pub variables: BTreeMap<String, f32>,
}

#[derive(Clone, Copy)]
struct Pose {
    position: Vec3,
    rotation: Quat,
}

impl Pose {
    fn of(matrix: Mat4) -> Self {
        let (_, rotation, position) = matrix.to_scale_rotation_translation();
        Self { position, rotation }
    }
    fn read(body: &RigidBody) -> Self {
        let q = body.rotation();
        Self {
            position: (*body.translation()).into_glam(),
            rotation: Quat::from_xyzw(q.i, q.j, q.k, q.w),
        }
    }
    fn matrix(self) -> Mat4 {
        Mat4::from_rotation_translation(self.rotation, self.position)
    }
    fn isometry(self) -> Isometry<f32> {
        let q = self.rotation;
        Isometry::from_parts(
            na::Translation3::new(self.position.x, self.position.y, self.position.z),
            na::UnitQuaternion::from_quaternion(na::Quaternion::new(q.w, q.x, q.y, q.z)),
        )
    }
    fn lerp(self, next: Self, alpha: f32) -> Self {
        Self {
            position: self.position.lerp(next.position, alpha),
            rotation: self.rotation.slerp(next.rotation, alpha),
        }
    }
}

trait IntoGlam {
    fn into_glam(self) -> Vec3;
}
impl IntoGlam for Vector<f32> {
    fn into_glam(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}

fn vector(v: Vec3) -> Vector<f32> {
    vector![v.x, v.y, v.z]
}

/// Everything needed to continue from a checkpoint in a later session.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Saved {
    progress: Progress,
    spawn: Option<([f32; 3], f32)>,
    collected: Vec<(Id, Id)>,
    defeated: Vec<(Id, Id)>,
    hidden: Vec<(Id, Id)>,
    moved: Vec<((Id, Id), [f32; 3])>,
    done: Vec<usize>,
}

/// Physics scratch space. It holds no state, so a copy starts fresh.
struct Pipeline(PhysicsPipeline);
impl Clone for Pipeline {
    fn clone(&self) -> Self {
        Self(PhysicsPipeline::new())
    }
}

/// A dynamic body, an enemy, or the player, which moves itself and everything below it.
#[derive(Clone)]
struct Actor {
    part: usize,
    body: RigidBodyHandle,
    start: Pose,
    previous: Pose,
    current: Pose,
}

/// Solid object animated by spin or motion.
#[derive(Clone)]
struct Platform {
    part: usize,
    body: RigidBodyHandle,
    current: Pose,
}

#[derive(Clone)]
struct Zone {
    part: usize,
    shape: SharedShape,
    offset: Isometry<f32>,
    /// Whether something was inside on the previous step.
    occupied: bool,
}

#[derive(Clone)]
struct Avatar {
    actor: usize,
    config: Character,
    shape: SharedShape,
    velocity: Vec3,
    grounded: bool,
    since_ground: f32,
    swimming: bool,
    swim_blend: f32,
    in_waterfall: bool,
    since_jump: f32,
    facing: f32,
}

#[derive(Clone)]
pub struct Goal {
    pub scene: Option<Id>,
    pub message: String,
    pub lost: bool,
}

#[derive(Clone)]
pub struct Simulation {
    /// Parent index and controlling actor of each evaluated part.
    parents: Vec<Option<usize>>,
    owners: Vec<Option<usize>>,
    actors: Vec<Actor>,
    platforms: Vec<Platform>,
    zones: Vec<Zone>,
    water_parts: Vec<(usize, Surface)>,
    waterfall_parts: Vec<usize>,
    avatar: Option<Avatar>,
    /// Objects that are out of the scene: picked up, defeated, or hidden.
    collected: BTreeSet<usize>,
    defeated: BTreeSet<usize>,
    hidden: BTreeSet<usize>,
    /// Identity of every part, stable while the document is edited.
    keys: Vec<(Id, Id)>,
    names: Vec<String>,
    solids: Vec<(usize, ColliderHandle)>,
    glides: BTreeMap<usize, Glide>,
    volumes: Vec<Volume>,
    scripts: Vec<Script>,
    foes: Vec<Foe>,
    happenings: Vec<(Option<usize>, Happening)>,
    started: bool,
    spawn: Option<Pose>,
    pub variables: BTreeMap<String, f32>,
    /// Current and full health, when the player has any.
    pub health: Option<(f32, f32)>,
    shield: f32,
    /// Where the player died so far.
    pub deaths: Vec<Vec3>,
    pub cues: Vec<Cue>,
    /// Whether something within reach can be used.
    pub prompt: bool,
    /// Set by checkpoints until the game stores it.
    pub save: bool,
    lowest: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub points: u32,
    pub collectibles: usize,
    pub message: Option<String>,
    pub goal: Option<Goal>,
    pipeline: Pipeline,
    parameters: IntegrationParameters,
    islands: IslandManager,
    broad_phase: DefaultBroadPhase,
    narrow_phase: NarrowPhase,
    bodies: RigidBodySet,
    colliders: ColliderSet,
    impulse_joints: ImpulseJointSet,
    multibody_joints: MultibodyJointSet,
    ccd: CCDSolver,
    queries: QueryPipeline,
    /// The next physics step would bring hidden objects back into `queries`.
    stale_queries: bool,
}

/// An upright plane is a bounded patch of water. A plane tilted out of
/// horizontal can still be used as an animated decorative material.
struct WaterPlane {
    inverse: Mat4,
    height: f32,
    current: Vec3,
}

impl WaterPlane {
    fn new(matrix: Mat4, surface: Surface) -> Option<Self> {
        let horizontal = |axis: glam::Vec4| axis.y.abs() < axis.truncate().length() * 0.001;
        if !horizontal(matrix.x_axis) || !horizontal(matrix.z_axis) {
            return None;
        }
        let inverse = matrix.inverse();
        inverse.is_finite().then_some(Self {
            inverse,
            height: matrix.w_axis.y,
            // Match the shader's downstream direction, local -Z.
            current: if surface == Surface::River {
                -matrix.z_axis.truncate().with_y(0.0).normalize_or_zero() * 1.65
            } else {
                Vec3::ZERO
            },
        })
    }
}

#[derive(Clone, Copy)]
struct WaterSample {
    level: f32,
    current: Vec3,
}

fn sample_water(water: &[WaterPlane], at: Vec3) -> Option<WaterSample> {
    water
        .iter()
        .filter_map(|plane| {
            if at.y > plane.height {
                return None;
            }
            let local = plane
                .inverse
                .transform_point3(Vec3::new(at.x, plane.height, at.z));
            if local.x.abs() > 0.5 || local.z.abs() > 0.5 {
                return None;
            }
            // Faster in the channel, softer against its banks.
            let edge = ((0.5 - local.x.abs()) * 8.0).clamp(0.0, 1.0);
            Some(WaterSample {
                level: plane.height,
                current: plane.current * edge,
            })
        })
        .max_by(|a, b| {
            a.level.total_cmp(&b.level).then_with(|| {
                a.current
                    .length_squared()
                    .total_cmp(&b.current.length_squared())
            })
        })
}

/// Collider for triangles placed by `matrix`, which may be scaled or sheared.
fn collider(
    shape: Option<MeshShape>,
    triangles: &[[Vec3; 3]],
    matrix: Mat4,
    hollow: bool,
) -> Option<(SharedShape, Isometry<f32>)> {
    let (scale, rotation, position) = matrix.to_scale_rotation_translation();
    let clean = Mat4::from_scale_rotation_translation(scale, rotation, position)
        .abs_diff_eq(matrix, 1e-3 * scale.max_element().max(1.0));
    let pose = Pose { position, rotation };
    let uniform = scale.max_element() - scale.min_element() < 1e-3 * scale.max_element();
    let half = scale * 0.5;
    match shape {
        Some(MeshShape::Cube) if clean => {
            return Some((SharedShape::cuboid(half.x, half.y, half.z), pose.isometry()));
        }
        // Thickness below the visible surface stops fast objects tunnelling.
        Some(MeshShape::Plane) if clean => {
            let position = position + rotation * Vec3::new(0.0, -0.1, 0.0);
            return Some((
                SharedShape::cuboid(half.x, 0.1, half.z),
                Pose { position, rotation }.isometry(),
            ));
        }
        Some(MeshShape::Sphere) if clean && uniform => {
            return Some((SharedShape::ball(half.x), pose.isometry()));
        }
        Some(MeshShape::Capsule) if clean && uniform => {
            let radius = scale.x * 0.25;
            return Some((SharedShape::capsule_y(radius, radius), pose.isometry()));
        }
        _ => {}
    }
    let points: Vec<Point<f32>> = triangles
        .iter()
        .flatten()
        .map(|&point| Point::from(vector(matrix.transform_point3(point))))
        .collect();
    // Only shapes that never move can keep their holes and hollows.
    if hollow && matches!(shape, None | Some(MeshShape::Torus)) {
        let indices = (0..points.len() as u32 / 3).map(|i| [i * 3, i * 3 + 1, i * 3 + 2]);
        return SharedShape::trimesh_with_flags(
            points,
            indices.collect(),
            TriMeshFlags::FIX_INTERNAL_EDGES,
        )
        .ok()
        .map(|shape| (shape, Isometry::identity()));
    }
    SharedShape::convex_hull(&points).map(|shape| (shape, Isometry::identity()))
}

/// Ground and tree trunks, in world space.
fn land_shapes(part: &Evaluated<'_>) -> Vec<(SharedShape, Isometry<f32>)> {
    let components = &part.item.components;
    let mut out = Vec::new();
    if let Some(terrain) = &components.terrain {
        let side = terrain.resolution;
        let points = (0..side)
            .flat_map(|z| (0..side).map(move |x| (x, z)))
            .map(|(x, z)| Point::from(vector(part.matrix.transform_point3(terrain.point(x, z)))))
            .collect();
        let faces = (0..side - 1)
            .flat_map(|z| (0..side - 1).map(move |x| z * side + x))
            .flat_map(|a| [[a, a + side, a + 1], [a + 1, a + side, a + side + 1]])
            .collect();
        if let Ok(shape) =
            SharedShape::trimesh_with_flags(points, faces, TriMeshFlags::FIX_INTERNAL_EDGES)
        {
            out.push((shape, Isometry::identity()));
        }
    }
    for scatter in &components.scatter {
        let Some((radius, height)) = scatter.plant.trunk() else {
            continue;
        };
        let (matrix, extent) = crate::land::footing(part);
        for sprout in scatter.sprouts(components.terrain.as_ref(), extent) {
            let half = height * sprout.scale * 0.5;
            let foot = matrix.transform_point3(sprout.position);
            let pose = Pose {
                position: foot + Vec3::Y * half,
                rotation: Quat::IDENTITY,
            };
            out.push((
                SharedShape::cylinder(half, radius * sprout.scale),
                pose.isometry(),
            ));
        }
    }
    out
}

/// Middle-anchored capsule standing `height` tall.
fn character_shape(height: f32) -> SharedShape {
    let radius = (height * 0.2).min(0.35 * height.max(1.0));
    SharedShape::capsule_y(height * 0.5 - radius, radius)
}

/// Volume of an object for triggers and rules: its mesh or model, otherwise a
/// unit box.
fn zone_shape<'a>(
    part: &Evaluated<'_>,
    shapes: &BTreeMap<u8, Vec<[Vec3; 3]>>,
    model: &impl Fn(Id) -> Option<&'a [[Vec3; 3]]>,
) -> Option<(SharedShape, Isometry<f32>)> {
    let components = &part.item.components;
    let local = Pose::of(part.matrix).matrix().inverse() * part.matrix;
    if let Some(player) = components.player {
        return Some((character_shape(player.height), Isometry::identity()));
    }
    if let Some(enemy) = components.enemy {
        return Some((character_shape(enemy.height), Isometry::identity()));
    }
    match components.mesh.map(|mesh| mesh.shape) {
        // A plane has no volume, so give it enough to notice footsteps.
        Some(MeshShape::Plane) => {
            let size = local.to_scale_rotation_translation().0 * 0.5;
            let shape = SharedShape::cuboid(size.x, 0.15, size.z);
            Some((shape, Isometry::identity()))
        }
        Some(shape) => collider(Some(shape), &shapes[&(shape as u8)], local, false),
        None => match components.model.and_then(model) {
            Some(faces) => collider(None, faces, local, false),
            None => collider(Some(MeshShape::Cube), &[], local, false),
        },
    }
}

impl Simulation {
    /// `model` returns the triangles of an imported model.
    pub fn new<'a>(parts: &[Evaluated<'_>], model: impl Fn(Id) -> Option<&'a [[Vec3; 3]]>) -> Self {
        let index: BTreeMap<_, _> = parts
            .iter()
            .enumerate()
            .map(|(at, part)| ((part.owner, part.item.id), at))
            .collect();
        let parents: Vec<_> = parts
            .iter()
            .map(|part| {
                let key = match part.item.parent {
                    // Prefab members carry the owner of their scene instance.
                    Some(parent) if part.owner == part.item.id => (parent, parent),
                    Some(parent) => (part.owner, parent),
                    None if part.owner != part.item.id => (part.owner, part.owner),
                    None => return None,
                };
                index.get(&key).copied()
            })
            .collect();
        let chain = |at: usize| std::iter::successors(Some(at), |&at| parents[at]);
        let kind = |at: usize| parts[at].item.components.body.map(|body| body.kind);
        // Exactly one part is controlled by the person.
        let avatar_part = parts
            .iter()
            .position(|part| part.item.components.player.is_some());
        let is_foe =
            |at: usize| Some(at) != avatar_part && parts[at].item.components.enemy.is_some();
        let is_actor = |at: usize| {
            Some(at) == avatar_part || is_foe(at) || kind(at) == Some(BodyKind::Dynamic)
        };
        let names: Vec<_> = parts.iter().map(|part| part.item.name.clone()).collect();
        let keys: Vec<_> = parts
            .iter()
            .map(|part| (part.owner, part.item.id))
            .collect();
        // Rules can slide these, so they need bodies that carry what stands on them.
        let sliding = rules::sliding(parts, &keys, &names);

        let mut bodies = RigidBodySet::new();
        let mut colliders = ColliderSet::new();
        let mut actors = Vec::new();
        let mut actor_of = BTreeMap::new();
        for (at, part) in parts.iter().enumerate().filter(|(at, _)| is_actor(*at)) {
            let start = Pose::of(part.matrix);
            let builder = if Some(at) == avatar_part || is_foe(at) {
                RigidBodyBuilder::kinematic_position_based()
            } else {
                RigidBodyBuilder::dynamic().ccd_enabled(true)
            };
            let body = bodies.insert(builder.position(start.isometry()));
            actor_of.insert(at, actors.len());
            actors.push(Actor {
                part: at,
                body,
                start,
                previous: start,
                current: start,
            });
        }
        let owners: Vec<Option<usize>> = (0..parts.len())
            .map(|at| chain(at).find_map(|at| actor_of.get(&at).copied()))
            .collect();

        let mut shapes: BTreeMap<u8, Vec<[Vec3; 3]>> = BTreeMap::new();
        for mesh in parts.iter().filter_map(|part| part.item.components.mesh) {
            shapes
                .entry(mesh.shape as u8)
                .or_insert_with(|| crate::viewport::shape_triangles(mesh.shape));
        }
        let mut lowest = f32::INFINITY;
        let mut platforms: Vec<Platform> = Vec::new();
        let mut solids = Vec::new();
        let mut pieces: Vec<Vec<(usize, Collider)>> = actors.iter().map(|_| Vec::new()).collect();
        for (at, part) in parts.iter().enumerate() {
            lowest = lowest.min(part.matrix.w_axis.y);
            let components = &part.item.components;
            let ghost = chain(at).any(|at| {
                kind(at) == Some(BodyKind::None) || parts[at].item.components.trigger.is_some()
            });
            // Characters collide as capsules, whatever they look like.
            let character = |actor: usize| {
                Some(actors[actor].part) == avatar_part || is_foe(actors[actor].part)
            };
            if ghost || owners[at].is_some_and(character) {
                continue;
            }
            let body_settings = chain(at).find_map(|at| parts[at].item.components.body);
            let material = body_settings.unwrap_or_default();
            let geometry = [
                components
                    .mesh
                    .filter(|mesh| !mesh.surface.is_water() || body_settings.is_some())
                    .map(|mesh| (Some(mesh.shape), shapes[&(mesh.shape as u8)].as_slice())),
                components.model.and_then(&model).map(|faces| (None, faces)),
            ];
            if owners[at].is_none() {
                for shape in land_shapes(part) {
                    let (shape, offset) = shape;
                    lowest = lowest.min(shape.compute_aabb(&offset).mins.y);
                    let built = ColliderBuilder::new(shape)
                        .position(offset)
                        .friction(material.friction)
                        .restitution(material.bounce);
                    solids.push((at, colliders.insert(built)));
                }
            }
            for (shape, triangles) in geometry.into_iter().flatten() {
                let moving = chain(at).any(|at| {
                    let item = &parts[at].item.components;
                    item.spin.is_some() || item.motion.is_some() || sliding.contains(&at)
                });
                let base = match owners[at] {
                    Some(actor) => actors[actor].start.matrix(),
                    None if moving => Pose::of(part.matrix).matrix(),
                    None => Mat4::IDENTITY,
                };
                let local = base.inverse() * part.matrix;
                let Some((shape, offset)) = collider(shape, triangles, local, owners[at].is_none())
                else {
                    continue;
                };
                let built = ColliderBuilder::new(shape)
                    .position(offset)
                    .friction(material.friction)
                    .restitution(material.bounce)
                    .build();
                if let Some(actor) = owners[at] {
                    pieces[actor].push((at, built));
                } else if moving {
                    let current = Pose::of(part.matrix);
                    let body = bodies.insert(
                        RigidBodyBuilder::kinematic_position_based().position(current.isometry()),
                    );
                    let handle = colliders.insert_with_parent(built, body, &mut bodies);
                    solids.push((at, handle));
                    platforms.push(Platform {
                        part: at,
                        body,
                        current,
                    });
                } else {
                    solids.push((at, colliders.insert(built)));
                }
            }
        }
        for (actor, pieces) in actors.iter().zip(pieces) {
            let count = pieces.len() as f32;
            let mass = parts[actor.part]
                .item
                .components
                .body
                .map_or(1.0, |b| b.mass);
            for (at, mut piece) in pieces {
                piece.set_mass(mass / count);
                let handle = colliders.insert_with_parent(piece, actor.body, &mut bodies);
                solids.push((at, handle));
            }
        }

        let avatar = avatar_part.map(|at| {
            let config = parts[at].item.components.player.expect("avatar part");
            let actor = actor_of[&at];
            let shape = character_shape(config.height);
            let handle = colliders.insert_with_parent(
                ColliderBuilder::new(shape.clone()).friction(0.0),
                actors[actor].body,
                &mut bodies,
            );
            solids.push((at, handle));
            let forward = actors[actor].start.rotation * Vec3::NEG_Z;
            Avatar {
                actor,
                config,
                shape,
                velocity: Vec3::ZERO,
                grounded: false,
                since_ground: f32::INFINITY,
                swimming: false,
                swim_blend: 0.0,
                in_waterfall: false,
                since_jump: f32::INFINITY,
                facing: (-forward.x).atan2(-forward.z),
            }
        });

        let foes: Vec<Foe> = (0..parts.len())
            .filter(|&at| is_foe(at))
            .map(|at| {
                let foe = Foe::new(actor_of[&at], &parts[at]);
                let handle = colliders.insert_with_parent(
                    ColliderBuilder::new(foe.shape.clone()).friction(0.0),
                    actors[foe.actor].body,
                    &mut bodies,
                );
                solids.push((at, handle));
                foe
            })
            .collect();
        let health = avatar_part
            .and_then(|at| parts[at].item.components.health)
            .map(|health| (health.max, health.max));

        let mut zones = Vec::new();
        let mut collectibles = 0;
        for (at, part) in parts.iter().enumerate() {
            let Some(trigger) = &part.item.components.trigger else {
                continue;
            };
            collectibles += usize::from(trigger.action == TriggerAction::Collect);
            let shape = zone_shape(part, &shapes, &model);
            if let Some((shape, offset)) = shape {
                zones.push(Zone {
                    part: at,
                    shape,
                    offset,
                    occupied: false,
                });
            }
        }

        let (scripts, volumes) = rules::scripts(parts, |part| zone_shape(part, &shapes, &model));

        let mut simulation = Self {
            parents,
            owners,
            actors,
            platforms,
            zones,
            water_parts: parts
                .iter()
                .enumerate()
                .filter_map(|(at, part)| {
                    let mesh = part.item.components.mesh?;
                    (mesh.shape == MeshShape::Plane
                        && matches!(mesh.surface, Surface::Water | Surface::River))
                    .then_some((at, mesh.surface))
                })
                .collect(),
            waterfall_parts: parts
                .iter()
                .enumerate()
                .filter_map(|(at, part)| {
                    part.item
                        .components
                        .mesh
                        .is_some_and(|mesh| {
                            mesh.shape == MeshShape::Plane && mesh.surface == Surface::Waterfall
                        })
                        .then_some(at)
                })
                .collect(),
            yaw: avatar.as_ref().map_or(0.0, |avatar| avatar.facing),
            pitch: match avatar.as_ref().map(|avatar| avatar.config.view) {
                Some(PlayerView::Third) => 0.28,
                _ => 0.0,
            },
            avatar,
            collected: BTreeSet::new(),
            lowest: if lowest.is_finite() { lowest } else { 0.0 },
            points: 0,
            collectibles,
            message: None,
            goal: None,
            defeated: BTreeSet::new(),
            hidden: BTreeSet::new(),
            keys: parts
                .iter()
                .map(|part| (part.owner, part.item.id))
                .collect(),
            names,
            solids,
            glides: BTreeMap::new(),
            volumes,
            scripts,
            foes,
            happenings: Vec::new(),
            started: false,
            spawn: None,
            variables: BTreeMap::new(),
            health,
            shield: 0.0,
            deaths: Vec::new(),
            cues: Vec::new(),
            prompt: false,
            save: false,
            pipeline: Pipeline(PhysicsPipeline::new()),
            parameters: IntegrationParameters {
                max_ccd_substeps: 4,
                ..IntegrationParameters::default()
            },
            islands: IslandManager::new(),
            broad_phase: DefaultBroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            bodies,
            colliders,
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd: CCDSolver::new(),
            queries: QueryPipeline::new(),
            stale_queries: false,
        };
        simulation.queries.update(&simulation.colliders);
        simulation
    }

    pub fn has_player(&self) -> bool {
        self.avatar.is_some()
    }

    pub fn dynamic_bodies(&self) -> usize {
        self.actors.len() - usize::from(self.avatar.is_some())
    }

    pub fn collected(&self) -> usize {
        self.collected.len()
    }

    pub fn progress(&self) -> Progress {
        Progress {
            points: self.points,
            health: self.health.map(|(now, _)| now),
            variables: self.variables.clone(),
        }
    }

    pub fn restore(&mut self, progress: Progress) {
        self.points = progress.points;
        self.variables = progress.variables;
        if let (Some((now, max)), Some(saved)) = (&mut self.health, progress.health) {
            *now = saved.clamp(0.1, *max);
        }
    }

    /// Player position and whether it stands on something.
    pub fn player(&self) -> Option<(Vec3, bool)> {
        self.avatar
            .as_ref()
            .map(|avatar| (self.actors[avatar.actor].current.position, avatar.grounded))
    }

    pub fn swimming(&self) -> bool {
        self.avatar.as_ref().is_some_and(|avatar| avatar.swimming)
    }

    pub fn in_waterfall(&self) -> bool {
        self.avatar
            .as_ref()
            .is_some_and(|avatar| avatar.in_waterfall)
    }

    pub fn look(&mut self, yaw: f32, pitch: f32) {
        self.yaw = (self.yaw + yaw).rem_euclid(std::f32::consts::TAU);
        self.pitch = (self.pitch + pitch).clamp(-1.4, 1.4);
    }

    /// Advance one fixed step. `parts` holds the authored pose of every object
    /// at the end of the step, in the order given to `new`.
    pub fn step(&mut self, dt: f32, parts: &[Evaluated<'_>], controls: Controls) {
        self.advance_glides(dt);
        let parts = &*self.slide(parts);
        for actor in &mut self.actors {
            actor.previous = actor.current;
        }
        let mut carried = HashMap::new();
        for platform in &mut self.platforms {
            let next = Pose::of(parts[platform.part].matrix);
            carried.insert(platform.body, (platform.current, next));
            platform.current = next;
            self.bodies[platform.body].set_next_kinematic_position(next.isometry());
        }
        let water: Vec<_> = self
            .water_parts
            .iter()
            .filter(|(at, _)| !self.hidden.contains(at))
            .filter_map(|&(at, surface)| WaterPlane::new(parts[at].matrix, surface))
            .collect();
        let falls: Vec<_> = self
            .waterfall_parts
            .iter()
            .filter(|at| !self.hidden.contains(at))
            .filter_map(|&at| waterfall::Waterfall::from_part(&parts[at]))
            .collect();
        if !water.is_empty() || !falls.is_empty() {
            for actor in &self.actors {
                let body = &mut self.bodies[actor.body];
                if !body.is_dynamic() || !body.is_enabled() {
                    continue;
                }
                let position = (*body.translation()).into_glam();
                let mut bottom = position.y;
                let mut top = position.y;
                if !water.is_empty() {
                    for &handle in body.colliders() {
                        let bounds = self.colliders[handle].compute_aabb();
                        bottom = bottom.min(bounds.mins.y);
                        top = top.max(bounds.maxs.y);
                    }
                }
                let wet = sample_water(&water, position.with_y(bottom));
                let mut delta = waterfall::acceleration(&falls, position, wet.is_some()) * dt;
                if let Some(wet) = wet {
                    let submerged =
                        ((wet.level - bottom) / (top - bottom).max(0.1)).clamp(0.0, 1.0);
                    let drag = 1.0 - (-dt * submerged * 4.0).exp();
                    delta += Vec3::Y * (GRAVITY * 2.0 * submerged * dt)
                        + (wet.current - (*body.linvel()).into_glam()) * drag;
                }
                if delta.length_squared() > 0.0 {
                    body.apply_impulse(vector(delta * body.mass()), true);
                }
            }
        }
        self.parameters.dt = dt;
        self.pipeline.0.step(
            &vector![0.0, -GRAVITY, 0.0],
            &self.parameters,
            &mut self.islands,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.ccd,
            Some(&mut self.queries),
            &(),
            &(),
        );
        if std::mem::take(&mut self.stale_queries) {
            self.queries.update(&self.colliders);
        }
        let player = self.avatar.as_ref().map(|avatar| avatar.actor);
        for (at, actor) in self.actors.iter_mut().enumerate() {
            if Some(at) != player {
                actor.current = Pose::read(&self.bodies[actor.body]);
            }
        }
        // The player moves last, against platforms already in their new places.
        self.move_player(dt, controls, &carried, &water, &falls);
        self.move_foes(dt);
        self.run_triggers(parts);
        self.run_rules(dt, parts, controls.interact);
        for at in 0..self.actors.len() {
            if self.actors[at].current.position.y < self.lowest - FALL_LIMIT {
                if self
                    .avatar
                    .as_ref()
                    .is_some_and(|avatar| avatar.actor == at)
                {
                    self.die();
                } else {
                    // Out of sight for good; stop spending time on it.
                    self.bodies[self.actors[at].body].set_enabled(false);
                }
            }
        }
    }

    fn move_player(
        &mut self,
        dt: f32,
        controls: Controls,
        carried: &HashMap<RigidBodyHandle, (Pose, Pose)>,
        water: &[WaterPlane],
        falls: &[waterfall::Waterfall],
    ) {
        let Some(avatar) = &mut self.avatar else {
            return;
        };
        let body = self.actors[avatar.actor].body;
        let filter = QueryFilter::default().exclude_rigid_body(body);
        let mut position = self.actors[avatar.actor].current.position;

        let walk = controls.walk.clamp_length_max(1.0);
        let forward = Vec3::new(-self.yaw.sin(), 0.0, -self.yaw.cos());
        let right = Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin());
        let probe = if avatar.swimming { 0.46 } else { 0.34 };
        let immersion = sample_water(water, position - Vec3::Y * (avatar.config.height * probe));
        avatar.swimming = immersion.is_some();
        avatar.swim_blend +=
            (f32::from(avatar.swimming) - avatar.swim_blend) * (1.0 - (-dt * 9.0).exp());
        let speed = avatar.config.speed * (1.0 - avatar.swim_blend * 0.42);
        let current = immersion.map_or(Vec3::ZERO, |wet| wet.current);
        let wanted = (right * walk.x + forward * walk.y) * speed + current * avatar.swim_blend;
        let dry_response = if avatar.grounded { 16.0 } else { 5.0 };
        let response = dry_response + (7.0 - dry_response) * avatar.swim_blend;
        let grip = 1.0 - (-dt * response).exp();
        let horizontal = Vec3::new(avatar.velocity.x, 0.0, avatar.velocity.z);
        let horizontal = horizontal.lerp(wanted, grip);

        avatar.since_ground = if avatar.grounded {
            0.0
        } else {
            avatar.since_ground + dt
        };
        avatar.since_jump = if controls.jump {
            0.0
        } else {
            avatar.since_jump + dt
        };
        let mut vertical = avatar.velocity.y - PLAYER_GRAVITY * dt;
        if let Some(wet) = immersion {
            let rise = avatar.config.height * if controls.jump { 0.24 } else { 0.05 };
            let target = ((wet.level + rise - position.y) * 6.0).clamp(-2.2, 4.0);
            let buoyant =
                avatar.velocity.y + (target - avatar.velocity.y) * (1.0 - (-dt * 10.0).exp());
            vertical += (buoyant - vertical) * avatar.swim_blend;
            avatar.since_ground = f32::INFINITY;
            avatar.since_jump = f32::INFINITY;
        } else if avatar.since_jump <= JUMP_GRACE && avatar.since_ground <= JUMP_GRACE {
            vertical = (2.0 * PLAYER_GRAVITY * avatar.config.jump).sqrt();
            self.cues.push(Cue {
                sound: SoundKind::Jump,
                at: None,
            });
            avatar.since_jump = f32::INFINITY;
            avatar.since_ground = f32::INFINITY;
        }
        let flow = waterfall::acceleration(falls, position, avatar.swimming);
        avatar.in_waterfall = flow.length_squared() > 1.0;
        avatar.velocity = horizontal + Vec3::Y * vertical + flow * dt;
        let rising = avatar.velocity.y > 0.0;

        // Ride whatever moving platform is underfoot, and never sink into one
        // that rises faster than the player falls.
        let half = avatar.config.height * 0.5;
        let ray = Ray::new(Point::from(vector(position)), vector![0.0, -1.0, 0.0]);
        let below = |ray: &Ray, reach: f32| {
            self.queries
                .cast_ray(&self.bodies, &self.colliders, ray, reach, true, filter)
        };
        if avatar.grounded {
            // A platform that just dropped away is still the one underfoot.
            if let Some((from, to)) = below(&ray, half + 0.5)
                .and_then(|(handle, _)| self.colliders[handle].parent())
                .and_then(|parent| carried.get(&parent))
            {
                let moved = to.matrix() * from.matrix().inverse();
                position = moved.transform_point3(position);
            }
        }
        if !rising {
            let ray = Ray::new(Point::from(vector(position)), vector![0.0, -1.0, 0.0]);
            if let Some((_, distance)) = below(&ray, half) {
                if distance > 0.0 {
                    position.y += half + 0.02 - distance;
                }
            }
        }

        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(0.02),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Relative(0.18),
                min_width: CharacterLength::Absolute(0.15),
                include_dynamic_bodies: false,
            }),
            max_slope_climb_angle: 50.0_f32.to_radians(),
            min_slope_slide_angle: 50.0_f32.to_radians(),
            snap_to_ground: (!rising && !avatar.swimming)
                .then_some(CharacterLength::Relative(0.15)),
            ..KinematicCharacterController::default()
        };
        let mut hits = Vec::new();
        let desired = avatar.velocity * dt;
        // The controller also adds platform motion, but only on some steps, which
        // reads as jitter. An empty body set hides platform velocities from it.
        let moved = controller.move_shape(
            dt,
            &RigidBodySet::new(),
            &self.colliders,
            &self.queries,
            avatar.shape.as_ref(),
            &Isometry::translation(position.x, position.y, position.z),
            vector(desired),
            filter,
            |hit| hits.push(hit),
        );
        let travel = moved.translation.into_glam();
        avatar.grounded = moved.grounded && !rising;
        if avatar.grounded || (rising && travel.y < desired.y * 0.5) {
            avatar.velocity.y = 0.0;
        }
        controller.solve_character_collision_impulses(
            dt,
            &mut self.bodies,
            &self.colliders,
            &self.queries,
            avatar.shape.as_ref(),
            PLAYER_MASS,
            &hits,
            filter,
        );

        match avatar.config.view {
            PlayerView::First => avatar.facing = self.yaw,
            PlayerView::Third if walk.length() > 0.1 => {
                let target = (-wanted.x).atan2(-wanted.z);
                let turn = (target - avatar.facing + std::f32::consts::PI)
                    .rem_euclid(std::f32::consts::TAU)
                    - std::f32::consts::PI;
                avatar.facing += turn * (1.0 - (-14.0 * dt).exp());
            }
            PlayerView::Third => {}
        }
        let next = Pose {
            position: position + travel,
            rotation: Quat::from_rotation_y(avatar.facing),
        };
        self.actors[avatar.actor].current = next;
        self.bodies[body].set_next_kinematic_position(next.isometry());
    }

    fn run_triggers(&mut self, parts: &[Evaluated<'_>]) {
        let player = self.avatar.as_ref().map(|avatar| avatar.actor);
        for zone in 0..self.zones.len() {
            let at = self.zones[zone].part;
            let trigger = parts[at]
                .item
                .components
                .trigger
                .clone()
                .unwrap_or_default();
            if self.is_gone(at) {
                continue;
            }
            let pose = Pose::of(self.place(at, parts, 1.0)).isometry() * self.zones[zone].offset;
            let mut inside = false;
            for actor in 0..self.actors.len() {
                // Something carrying its own trigger must not set it off.
                if self.owners[at] == Some(actor) || !self.touches(actor, zone, &pose) {
                    continue;
                }
                let is_player = Some(actor) == player;
                inside |= is_player;
                let entered = is_player && !self.zones[zone].occupied;
                self.fire(&trigger, actor, is_player, entered, at);
            }
            self.zones[zone].occupied = inside;
        }
    }

    fn touches(&self, actor: usize, zone: usize, pose: &Isometry<f32>) -> bool {
        let body = &self.bodies[self.actors[actor].body];
        body.is_enabled()
            && body.colliders().iter().any(|&handle| {
                let collider = &self.colliders[handle];
                intersection_test(
                    pose,
                    self.zones[zone].shape.as_ref(),
                    collider.position(),
                    collider.shape(),
                )
                .unwrap_or(false)
            })
    }

    fn fire(&mut self, trigger: &Trigger, actor: usize, player: bool, entered: bool, at: usize) {
        match trigger.action {
            TriggerAction::Collect if player => {
                self.collected.insert(at);
                self.points = self.points.saturating_add(trigger.points);
                self.cue(SoundKind::Coin, None);
            }
            TriggerAction::Goal if player => {
                if self.goal.is_none() && entered {
                    self.goal = Some(Goal {
                        scene: trigger.scene,
                        message: trigger.message.clone(),
                        lost: false,
                    });
                    self.cue(SoundKind::Win, None);
                }
                return;
            }
            TriggerAction::Respawn if player => {
                self.cue(SoundKind::Hurt, None);
                self.die();
            }
            TriggerAction::Respawn => self.respawn(actor),
            TriggerAction::Launch => {
                if entered || !player {
                    let at = self.actors[actor].current.position;
                    self.cue(SoundKind::Launch, Some(at));
                }
                if let Some(avatar) = self.avatar.as_mut().filter(|_| player) {
                    avatar.velocity.y = (2.0 * PLAYER_GRAVITY * trigger.height).sqrt();
                    avatar.grounded = false;
                } else {
                    let body = &mut self.bodies[self.actors[actor].body];
                    let mut velocity = *body.linvel();
                    velocity.y = (2.0 * GRAVITY * trigger.height).sqrt();
                    body.set_linvel(velocity, true);
                }
            }
            _ => return,
        }
        if entered && !trigger.message.is_empty() {
            self.message = Some(trigger.message.clone());
        }
    }

    fn respawn(&mut self, at: usize) {
        let is_player = self
            .avatar
            .as_ref()
            .is_some_and(|avatar| avatar.actor == at);
        let actor = &mut self.actors[at];
        let start = self.spawn.filter(|_| is_player).unwrap_or(actor.start);
        let body = &mut self.bodies[actor.body];
        body.set_position(start.isometry(), true);
        body.set_linvel(Vector::zeros(), true);
        body.set_angvel(Vector::zeros(), true);
        (actor.previous, actor.current) = (start, start);
        if let Some(avatar) = self.avatar.as_mut().filter(|avatar| avatar.actor == at) {
            avatar.velocity = Vec3::ZERO;
            avatar.grounded = false;
            avatar.swimming = false;
            avatar.swim_blend = 0.0;
            avatar.in_waterfall = false;
        }
    }

    /// Whether a part, or something it belongs to, is out of the scene.
    pub(crate) fn is_gone(&self, at: usize) -> bool {
        std::iter::successors(Some(at), |&at| self.parents[at]).any(|at| {
            self.collected.contains(&at) || self.defeated.contains(&at) || self.hidden.contains(&at)
        })
    }

    /// How many one-time rules have run.
    pub fn used_up(&self) -> usize {
        self.scripts.iter().filter(|script| script.done).count()
    }

    /// Whether a part's one-time rule has run, such as an opened gate's.
    pub fn is_used_up(&self, part: usize) -> bool {
        self.scripts
            .iter()
            .any(|script| script.done && script.part == part)
    }

    /// World matrix of a part, `alpha` of the way through the latest step.
    fn place(&self, at: usize, parts: &[Evaluated<'_>], alpha: f32) -> Mat4 {
        let Some(actor) = self.owners[at].map(|actor| &self.actors[actor]) else {
            return parts[at].matrix;
        };
        let authored = Pose::of(parts[actor.part].matrix).matrix();
        actor.previous.lerp(actor.current, alpha).matrix() * authored.inverse() * parts[at].matrix
    }

    /// Moves the parts to their simulated places and removes hidden ones.
    pub fn apply(&self, parts: &mut Vec<Evaluated<'_>>, alpha: f32) {
        if let Cow::Owned(moved) = self.slide(parts) {
            *parts = moved;
        }
        let placed: Vec<_> = (0..parts.len())
            .map(|at| self.place(at, parts, alpha))
            .collect();
        let hidden = self
            .avatar
            .as_ref()
            .filter(|avatar| avatar.config.view == PlayerView::First)
            .map(|avatar| avatar.actor);
        let mut at = 0;
        parts.retain_mut(|part| {
            part.matrix = placed[at];
            let own_body = hidden.is_some()
                && self.owners[at] == hidden
                && (part.item.components.mesh.is_some() || part.item.components.model.is_some());
            let keep = !own_body && !self.is_gone(at);
            at += 1;
            keep
        });
    }

    /// Eye position and look direction for the player's view.
    pub fn view(&self, alpha: f32) -> Option<(Vec3, Vec3)> {
        let avatar = self.avatar.as_ref()?;
        let actor = &self.actors[avatar.actor];
        let middle = actor.previous.lerp(actor.current, alpha).position;
        let forward = Quat::from_euler(EulerRot::YXZ, self.yaw, -self.pitch, 0.0) * Vec3::NEG_Z;
        let height = avatar.config.height;
        if avatar.config.view == PlayerView::First {
            return Some((middle + Vec3::Y * height * 0.4, forward));
        }
        // Pull in when a wall would come between the camera and the player.
        let pivot = middle + Vec3::Y * height * 0.45;
        let distance = height * 3.2;
        let ray = Ray::new(Point::from(vector(pivot)), vector(-forward));
        let filter = QueryFilter::exclude_dynamic().exclude_rigid_body(actor.body);
        let clear = self
            .queries
            .cast_ray(&self.bodies, &self.colliders, &ray, distance, true, filter)
            .map_or(distance, |(_, hit)| (hit - 0.25).max(0.3));
        Some((pivot - forward * clear, forward))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use aurora_project::Project;

    pub const STEP: f32 = 1.0 / 60.0;

    pub fn scene(entities: &str) -> Project {
        let project = format!(
            r#"{{"version":2,"name":"Test","startup":1,"next_id":100,"prefabs":[],
            "scenes":[{{"id":1,"name":"Main","entities":[{entities}]}}]}}"#
        );
        Project::parse(&project).unwrap()
    }

    pub fn entity(
        id: u32,
        parent: &str,
        position: [f32; 3],
        scale: [f32; 3],
        parts: &str,
    ) -> String {
        format!(
            r#"{{"id":{id},"name":"Object {id}","parent":{parent},"transform":{{"position":{position:?},
            "rotation":[0,0,0],"scale":{scale:?}}},"components":{{{parts}}}}}"#
        )
    }

    pub const CUBE: &str =
        r#""mesh":{"shape":"cube","color":[1,1,1],"roughness":0.5,"metallic":0,"emission":0}"#;

    pub struct Run {
        pub project: Project,
        pub simulation: Simulation,
        pub time: f32,
    }

    impl Run {
        pub fn new(entities: &[String]) -> Self {
            let project = scene(&entities.join(","));
            let simulation = Simulation::new(&Self::parts(&project, 0.0), |_| None);
            Self {
                project,
                simulation,
                time: 0.0,
            }
        }
        pub fn parts(project: &Project, time: f32) -> Vec<Evaluated<'_>> {
            let scene = &project.scenes[0];
            project.evaluate(scene, &scene.world_transforms(time, None), time)
        }
        pub fn step(&mut self, seconds: f32, controls: Controls) {
            for _ in 0..(seconds / STEP).round() as u32 {
                self.time += STEP;
                let parts = Self::parts(&self.project, self.time);
                self.simulation.step(STEP, &parts, controls);
            }
        }
        pub fn place(&self, id: Id) -> Option<Vec3> {
            let mut parts = Self::parts(&self.project, self.time);
            self.simulation.apply(&mut parts, 1.0);
            parts
                .iter()
                .find(|part| part.item.id == id)
                .map(|part| part.matrix.w_axis.truncate())
        }
        pub fn player(&self) -> Vec3 {
            self.simulation.player().unwrap().0
        }
    }

    pub fn ground() -> String {
        entity(1 + 1, "null", [0.0, -0.5, 0.0], [40.0, 1.0, 40.0], CUBE)
    }

    pub fn hero(position: [f32; 3]) -> String {
        entity(3, "null", position, [1.0; 3], r#""player":{}"#)
    }

    pub fn forward() -> Controls {
        Controls {
            walk: Vec2::Y,
            ..Controls::default()
        }
    }

    #[test]
    fn water_floats_objects_and_players_can_swim_out_of_its_bounds() {
        let water = r#""mesh":{"shape":"plane","surface":"water","color":[0.1,0.4,0.5],"roughness":0.2,"metallic":0,"emission":0}"#;
        let dynamic = format!(r#"{CUBE},"body":{{"kind":"dynamic"}}"#);
        let mut run = Run::new(&[
            entity(2, "null", [0.0, -4.5, 0.0], [40.0, 1.0, 40.0], CUBE),
            hero([0.0, 1.8, 0.0]),
            entity(4, "null", [0.0, 0.0, 0.0], [6.0, 1.0, 6.0], water),
            entity(5, "null", [1.5, 2.0, 0.0], [1.0; 3], &dynamic),
            entity(6, "null", [9.0, 2.0, 0.0], [1.0; 3], &dynamic),
        ]);
        run.step(3.0, Controls::default());
        assert!(run.simulation.swimming());
        assert!((-0.2..0.25).contains(&run.player().y), "{:?}", run.player());
        assert!(
            (-0.65..0.15).contains(&run.place(5).unwrap().y),
            "{:?}",
            run.place(5)
        );
        assert!(run.place(6).unwrap().y < -3.0);
        run.step(2.0, forward());
        assert!(run.player().z < -3.1);
        assert!(!run.simulation.swimming());
    }

    #[test]
    fn falls_displace_swimmers_and_props_within_the_plunge_pool() {
        let water = r#""mesh":{"shape":"plane","surface":"water","color":[0.1,0.4,0.5],"roughness":0.2,"metallic":0,"emission":0}"#;
        let falls = water.replace(r#""water""#, r#""waterfall""#);
        let dynamic = format!(r#"{CUBE},"body":{{"kind":"dynamic"}}"#);
        let entities = [
            entity(2, "null", [0.0, -4.5, 0.0], [40.0, 1.0, 40.0], CUBE),
            hero([0.0, 0.2, -0.9]),
            entity(4, "null", [0.0; 3], [14.0, 1.0, 14.0], water),
            entity(5, "null", [1.2, 0.1, -0.9], [0.6; 3], &dynamic),
            entity(6, "null", [5.0, 0.1, -0.9], [0.6; 3], &dynamic),
        ];
        let sheet = entity(7, "null", [0.0, 3.15, 1.0], [4.0, 1.0, 7.0], &falls)
            .replace("[0,0,0]", "[-63,0,0]");
        let mut control = Run::new(&entities);
        let mut run = Run::new(&[entities.as_slice(), &[sheet]].concat());
        control.step(1.5, Controls::default());
        run.step(1.5, Controls::default());
        assert!(run.simulation.swimming());
        assert!(
            run.player().z < control.player().z - 0.6,
            "{:?}",
            run.player()
        );
        assert!(
            run.place(5).unwrap().z < control.place(5).unwrap().z - 0.6,
            "{:?}",
            run.place(5)
        );
        assert!((run.place(6).unwrap() - control.place(6).unwrap()).length() < 0.05);
    }

    #[test]
    fn current_turns_with_the_river_and_fades_at_the_bank() {
        let matrix = Mat4::from_scale_rotation_translation(
            Vec3::new(8.0, 1.0, 24.0),
            Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            Vec3::ZERO,
        );
        let water = [WaterPlane::new(matrix, Surface::River).unwrap()];
        let middle = sample_water(&water, Vec3::ZERO).unwrap();
        assert!(middle.current.x < -1.6 && middle.current.z.abs() < 0.001);
        let bank =
            sample_water(&water, matrix.transform_point3(Vec3::new(0.48, 0.0, 0.0))).unwrap();
        assert!(bank.current.length() < middle.current.length() * 0.2);
        assert!(sample_water(&water, matrix.transform_point3(Vec3::new(0.51, 0.0, 0.0))).is_none());
        assert!(WaterPlane::new(Mat4::from_rotation_x(1.0), Surface::River).is_none());
    }

    #[test]
    fn river_carries_players_and_floating_props_without_input() {
        let river = r#""mesh":{"shape":"plane","surface":"river","color":[0.1,0.4,0.5],"roughness":0.2,"metallic":0,"emission":0}"#;
        let dynamic = format!(r#"{CUBE},"body":{{"kind":"dynamic"}}"#);
        let mut run = Run::new(&[
            entity(2, "null", [0.0, -4.5, 0.0], [40.0, 1.0, 80.0], CUBE),
            entity(
                3,
                "null",
                [0.0, 0.2, 0.0],
                [1.0; 3],
                r#""player":{"height":0.6}"#,
            ),
            entity(4, "null", [0.0; 3], [8.0, 1.0, 45.0], river),
            entity(5, "null", [1.5, 0.2, 0.0], [0.6; 3], &dynamic),
        ]);
        run.step(
            3.0,
            Controls {
                jump: true,
                ..Controls::default()
            },
        );
        assert!(run.simulation.swimming(), "{:?}", run.player());
        assert!(
            (0.075..0.25).contains(&run.player().y),
            "{:?}",
            run.player()
        );
        assert!(run.player().z < -2.0, "{:?}", run.player());
        assert!(run.place(5).unwrap().z < -1.0, "{:?}", run.place(5));
    }

    #[test]
    fn deeply_sculpted_terrain_is_above_the_fall_limit() {
        use aurora_project::{Brush, Stroke, Terrain};
        let mut ground = Terrain::flat(40.0, 33);
        ground
            .sculpt(&[Stroke {
                at: [0.0; 2],
                radius: 40.0,
                brush: Brush::Raise { amount: -45.0 },
            }])
            .unwrap();
        let terrain = format!("\"terrain\":{}", serde_json::to_string(&ground).unwrap());
        let mut run = Run::new(&[
            entity(2, "null", [0.0; 3], [1.0; 3], &terrain),
            hero([0.0, 4.0, 0.0]),
        ]);
        run.step(4.0, Controls::default());
        assert!(run.player().y < -39.0, "{:?}", run.player());
        assert!(run.simulation.deaths.is_empty());
    }

    #[test]
    fn dynamic_objects_land_on_meshes_that_have_no_physics_setup() {
        let crate_body = format!(r#"{CUBE},"body":{{"kind":"dynamic"}}"#);
        let lamp = entity(5, "4", [0.0, 1.0, 0.0], [1.0; 3], "");
        let mut run = Run::new(&[
            ground(),
            entity(4, "null", [0.0, 4.0, 0.0], [1.0; 3], &crate_body),
            lamp,
        ]);
        run.step(3.0, Controls::default());
        assert!((run.place(4).unwrap().y - 0.5).abs() < 0.03);
        // Children keep their place on the body that carries them.
        assert!((run.place(5).unwrap().y - 1.5).abs() < 0.03);
    }

    #[test]
    fn player_walks_forward_jumps_to_height_and_stops_at_walls() {
        let wall = entity(4, "null", [0.0, 1.0, -6.0], [10.0, 4.0, 1.0], CUBE);
        let mut run = Run::new(&[ground(), hero([0.0, 1.0, 0.0]), wall]);
        run.step(0.5, Controls::default());
        assert!(run.simulation.player().unwrap().1, "stands on the ground");
        let rest = run.player().y;
        run.step(
            STEP,
            Controls {
                jump: true,
                ..Controls::default()
            },
        );
        let mut peak = rest;
        for _ in 0..60 {
            run.step(STEP, Controls::default());
            peak = peak.max(run.player().y);
        }
        assert!((peak - rest - 1.4).abs() < 0.15, "jumped {}", peak - rest);
        run.step(0.5, forward());
        assert!(run.player().z < -1.5, "walks at speed");
        run.step(3.0, forward());
        assert!((-5.3..-4.9).contains(&run.player().z), "{}", run.player().z);
    }

    #[test]
    fn player_pushes_crates_and_climbs_ramps() {
        let crate_body = format!(r#"{CUBE},"body":{{"kind":"dynamic","mass":2}}"#);
        let mut run = Run::new(&[
            ground(),
            hero([0.0, 1.0, 0.0]),
            entity(4, "null", [0.0, 0.5, -2.0], [1.0; 3], &crate_body),
        ]);
        run.step(2.0, forward());
        assert!(run.place(4).unwrap().z < -3.0);

        let ramp = CUBE.replace("cube", "ramp");
        let mut run = Run::new(&[
            ground(),
            hero([0.0, 1.0, 0.0]),
            entity(4, "null", [0.0, 1.0, -4.0], [4.0, 2.0, 4.0], &ramp),
        ]);
        run.step(1.1, forward());
        assert!(run.player().y > 2.0, "{}", run.player());
    }

    #[test]
    fn moving_platforms_carry_the_player() {
        let platform = format!(r#"{CUBE},"motion":{{"offset":[4,0,0],"period":8,"phase":0}}"#);
        let mut run = Run::new(&[
            hero([0.0, 1.0, 0.0]),
            entity(4, "null", [0.0, -0.5, 0.0], [3.0, 1.0, 3.0], &platform),
        ]);
        run.step(2.0, Controls::default());
        assert!((run.place(4).unwrap().x - 4.0).abs() < 0.01);
        assert!((run.player().x - 4.0).abs() < 0.3, "{}", run.player());

        // Riding a lift stays smooth in both directions.
        let lift = format!(r#"{CUBE},"motion":{{"offset":[0,3,0],"period":6,"phase":0}}"#);
        let mut run = Run::new(&[
            hero([0.0, 1.0, 0.0]),
            entity(4, "null", [0.0, -0.5, 0.0], [3.0, 1.0, 3.0], &lift),
        ]);
        run.step(0.5, Controls::default());
        for _ in 0..360 {
            run.step(STEP, Controls::default());
            let gap = run.player().y - run.place(4).unwrap().y - 1.4;
            assert!((-0.02..0.12).contains(&gap), "gap {gap} at {}", run.time);
        }
    }

    #[test]
    fn triggers_collect_launch_respawn_and_finish() {
        let trigger = |id, z: f32, body: &str| {
            let parts = format!(r#""trigger":{{{body}}}"#);
            entity(id, "null", [0.0, 0.9, z], [1.0; 3], &parts)
        };
        let gem =
            format!(r#"{CUBE},"trigger":{{"action":"collect","points":5,"message":"Got it"}}"#);
        let mut run = Run::new(&[
            ground(),
            hero([0.0, 1.0, 0.0]),
            entity(4, "null", [0.0, 0.9, -2.0], [1.0; 3], &gem),
            trigger(5, -6.0, r#""action":"goal","message":"Done","scene":7"#),
        ]);
        run.step(0.7, forward());
        assert_eq!((run.simulation.points, run.simulation.collected()), (5, 1));
        assert_eq!(run.simulation.message.as_deref(), Some("Got it"));
        assert!(run.place(4).is_none(), "collected objects disappear");
        assert!(run.simulation.goal.is_none());
        run.step(1.0, forward());
        assert_eq!(run.simulation.goal.as_ref().unwrap().scene, Some(7));

        let mut run = Run::new(&[
            ground(),
            hero([0.0, 1.0, 0.0]),
            trigger(4, -2.0, r#""action":"respawn""#),
        ]);
        run.step(0.45, forward());
        assert!(run.player().z > -1.0);

        let mut run = Run::new(&[
            ground(),
            hero([0.0, 1.0, 0.0]),
            trigger(4, 0.0, r#""action":"launch","height":6"#),
        ]);
        run.step(0.6, Controls::default());
        assert!(run.player().y > 5.0, "{}", run.player());
    }

    #[test]
    fn falling_out_of_the_world_returns_the_player_to_the_start() {
        let mut run = Run::new(&[hero([0.0, 3.0, 0.0])]);
        let mut lowest = 0.0_f32;
        for _ in 0..240 {
            run.step(STEP, Controls::default());
            lowest = lowest.min(run.player().y);
        }
        assert!((-30.0..-15.0).contains(&lowest), "{lowest}");
    }
}
