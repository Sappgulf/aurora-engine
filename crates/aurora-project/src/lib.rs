//! Versioned scene authoring documents shared by Aurora's editor and player.

mod editor;
mod gameplay;
mod terrain;

pub use editor::{Command, Editor, NodeSpec};
pub use gameplay::{
    Action, Animator, Comparison, Condition, Enemy, Event, Health, Rule, Sound, SoundKind,
};

pub use terrain::{Brush, Ground, Plant, Scatter, Sprout, Stroke, Terrain, MAX_SCATTER};

use glam::{EulerRot, Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

pub const VERSION: u32 = 2;
pub const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_MODEL_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_SOUND_BYTES: usize = 8 * 1024 * 1024;
const MAX_ENTITIES: usize = 2048;
/// Most particles one emitter keeps alive.
pub const MAX_PARTICLES: usize = 500;
const MAX_COLLECTIONS: usize = 32;
pub type Id = u32;

fn full_resolution() -> f32 {
    1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub version: u32,
    pub name: String,
    pub startup: Id,
    pub next_id: Id,
    pub scenes: Vec<Scene>,
    pub prefabs: Vec<Prefab>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assets: Vec<ModelAsset>,
    /// Imported sound files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sounds: Vec<ModelAsset>,
    #[serde(default)]
    pub ray_traced_shadows: bool,
    /// Optional spatial edge smoothing. Existing version-2 files retain their
    /// original rendering when the field is absent.
    #[serde(default)]
    pub spatial_antialiasing: bool,
    /// Allow simplified curved primitives at small projected sizes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub adaptive_detail: bool,
    #[serde(default = "full_resolution")]
    pub render_scale: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scene {
    pub id: Id,
    pub name: String,
    pub entities: Vec<Entity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<Environment>,
    /// Optional timed camera track before a playable scene begins simulation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intro_seconds: Option<f32>,
}

pub type Prefab = Scene;

/// Per-scene look. Colors are sRGB channel values in 0..=1. An absent
/// environment keeps the neutral studio look of earlier project files.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Environment {
    pub sky: bool,
    /// Background without a sky; the sky's zenith with one.
    pub background: [f32; 3],
    pub horizon: [f32; 3],
    /// Studio environment lighting.
    pub ambient: f32,
    pub exposure: f32,
    pub bloom: f32,
    /// Exponential density per world unit.
    pub fog: f32,
    /// Darkening where surfaces meet.
    pub occlusion: f32,
    /// Mirror nearby objects in smooth surfaces.
    pub reflections: bool,
    /// How much of the sky is covered, 0..=1.
    pub clouds: f32,
}

impl Default for Environment {
    fn default() -> Self {
        Self {
            sky: false,
            background: [0.358, 0.373, 0.394],
            horizon: [0.78, 0.86, 0.94],
            ambient: 2.0,
            exposure: 1.1,
            bloom: 0.4,
            fog: 0.0,
            occlusion: 0.7,
            reflections: true,
            clouds: 0.45,
        }
    }
}

impl Environment {
    fn validate(self) -> Result<(), String> {
        if !valid_color(self.background)
            || !valid_color(self.horizon)
            || !(0.0..=8.0).contains(&self.ambient)
            || !(0.1..=8.0).contains(&self.exposure)
            || !(0.0..=3.0).contains(&self.bloom)
            || !(0.0..=0.5).contains(&self.fog)
            || !(0.0..=2.0).contains(&self.occlusion)
            || !(0.0..=1.0).contains(&self.clouds)
        {
            return Err("Scene environment is out of range".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelAsset {
    pub id: Id,
    pub name: String,
    /// Base64 GLB or self-contained glTF. Arc keeps undo snapshots shallow.
    pub data: Arc<str>,
}

#[derive(Clone, Copy, Debug)]
pub struct Evaluated<'a> {
    /// Selecting a rendered prefab member selects its scene instance.
    pub owner: Id,
    pub item: &'a Entity,
    pub matrix: Mat4,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub id: Id,
    pub name: String,
    pub parent: Option<Id>,
    pub transform: Transform,
    pub components: Components,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefab: Option<Id>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Transform {
    pub position: [f32; 3],
    pub rotation: [f32; 3],
    pub scale: [f32; 3],
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            rotation: [0.0; 3],
            scale: [1.0; 3],
        }
    }
}

impl Transform {
    pub fn matrix(self) -> Mat4 {
        let [x, y, z] = self.rotation.map(f32::to_radians);
        Mat4::from_scale_rotation_translation(
            self.scale.into(),
            Quat::from_euler(EulerRot::XYZ, x, y, z),
            self.position.into(),
        )
    }

    pub fn validate(self) -> Result<(), String> {
        if !self
            .position
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 10_000.0)
            || !self
                .rotation
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 36_000.0)
            || !self.scale.iter().all(|v| (0.01..=1000.0).contains(v))
        {
            return Err("Transform is out of range".to_owned());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Components {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh: Option<Mesh>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<Light>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub camera: Option<Camera>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spin: Option<Spin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub point_light: Option<PointLight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub motion: Option<Motion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<Body>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub player: Option<Character>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger: Option<Trigger>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub particles: Option<Particles>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub health: Option<Health>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enemy: Option<Enemy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sound: Option<Sound>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub animator: Option<Animator>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terrain: Option<Terrain>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scatter: Vec<Scatter>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    Cube,
    Sphere,
    Plane,
    Cylinder,
    Pylon,
    Cone,
    Torus,
    Capsule,
    Ramp,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Mesh {
    pub shape: Shape,
    /// sRGB channel values in 0..=1.
    pub color: [f32; 3],
    pub roughness: f32,
    pub metallic: f32,
    pub emission: f32,
    #[serde(default, skip_serializing_if = "Surface::is_plain")]
    pub surface: Surface,
    /// Multiplier for waterfall forces and impact effects.
    #[serde(
        default = "normal_waterfall_strength",
        skip_serializing_if = "is_normal_waterfall_strength"
    )]
    pub waterfall_strength: f32,
}

fn normal_waterfall_strength() -> f32 {
    1.0
}

fn is_normal_waterfall_strength(strength: &f32) -> bool {
    *strength == normal_waterfall_strength()
}

/// Built-in material detail, sized in world units so it never stretches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    #[default]
    Plain,
    Bricks,
    Planks,
    Tiles,
    Stone,
    Metal,
    Grass,
    Checker,
    Water,
    River,
    Waterfall,
}

impl Surface {
    /// The player renderer reserves 8 and 9 for terrain and foliage.
    pub fn shader_slot(self) -> u8 {
        match self {
            Self::Water => 10,
            Self::River => 11,
            Self::Waterfall => 12,
            surface => surface as u8,
        }
    }

    pub fn is_water(self) -> bool {
        matches!(self, Self::Water | Self::River | Self::Waterfall)
    }

    fn is_plain(&self) -> bool {
        *self == Self::Plain
    }
}

impl Default for Mesh {
    fn default() -> Self {
        Self {
            shape: Shape::Cube,
            color: [0.49, 0.66, 0.77],
            roughness: 0.62,
            metallic: 0.1,
            emission: 0.0,
            surface: Surface::Plain,
            waterfall_strength: normal_waterfall_strength(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Light {
    pub color: [f32; 3],
    pub intensity: f32,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            color: [1.0, 0.88, 0.74],
            intensity: 3.3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Camera {
    pub fov: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shot: Option<Shot>,
}

/// Arrival time and duration of the incoming blend, in scene seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shot {
    pub at: f32,
    pub blend: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            fov: 50.0,
            shot: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spin {
    pub degrees_per_second: f32,
}

impl Default for Spin {
    fn default() -> Self {
        Self {
            degrees_per_second: 32.0,
        }
    }
}

/// Local light with a smooth falloff reaching zero at `range`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointLight {
    pub color: [f32; 3],
    pub intensity: f32,
    pub range: f32,
    /// The nearest few shadowed lights cast real shadows.
    #[serde(default = "enabled")]
    pub shadows: bool,
}

fn enabled() -> bool {
    true
}

impl Default for PointLight {
    fn default() -> Self {
        Self {
            color: [1.0, 0.78, 0.52],
            intensity: 12.0,
            range: 8.0,
            shadows: true,
        }
    }
}

/// Smooth back-and-forth travel in the parent's space during Play.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    /// Furthest displacement from the authored position, in both directions.
    pub offset: [f32; 3],
    /// Seconds for one full cycle.
    pub period: f32,
    /// Starting point in the cycle, 0..=1.
    pub phase: f32,
}

impl Default for Motion {
    fn default() -> Self {
        Self {
            offset: [0.0, 0.5, 0.0],
            period: 3.0,
            phase: 0.0,
        }
    }
}

impl Motion {
    /// Displacement at `seconds`. Zero at time zero so the first Play frame
    /// matches the authored pose for any phase.
    pub fn displacement(self, seconds: f32) -> Vec3 {
        let start = self.phase * std::f32::consts::TAU;
        let turn = (seconds / self.period).rem_euclid(1.0) * std::f32::consts::TAU;
        Vec3::from(self.offset) * ((start + turn).sin() - start.sin())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    /// Never pushed by physics. Spin and motion still move it, and it carries
    /// whatever stands on it.
    Solid,
    /// Falls, collides, and gets pushed, together with its children.
    Dynamic,
    /// Decoration that everything passes through.
    None,
}

/// How an object and its children collide during Play. Meshes and models
/// without a body anywhere above them are solid.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Body {
    pub kind: BodyKind,
    /// Kilograms. Only affects dynamic bodies.
    pub mass: f32,
    pub friction: f32,
    pub bounce: f32,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            kind: BodyKind::Dynamic,
            mass: 1.0,
            friction: 0.6,
            bounce: 0.1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerView {
    First,
    Third,
}

/// Walking, jumping character the person controls during Play. The object's
/// position is the middle of the character.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Character {
    pub view: PlayerView,
    /// Units per second.
    pub speed: f32,
    /// Peak height of a jump in units.
    pub jump: f32,
    pub height: f32,
}

impl Default for Character {
    fn default() -> Self {
        Self {
            view: PlayerView::Third,
            speed: 5.0,
            jump: 1.4,
            height: 1.8,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerAction {
    /// The player picks the object up and scores `points`.
    Collect,
    /// Sends the player or a dynamic body back to where it started.
    Respawn,
    /// Throws the player or a dynamic body `height` units upward.
    Launch,
    /// Finishes the scene, continuing in `scene` when one is set.
    Goal,
}

/// Volume that reacts when something enters it: the object's mesh if it has
/// one, otherwise a unit box.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trigger {
    pub action: TriggerAction,
    pub points: u32,
    pub height: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene: Option<Id>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
}

impl Default for Trigger {
    fn default() -> Self {
        Self {
            action: TriggerAction::Collect,
            points: 1,
            height: 4.0,
            scene: None,
            message: String::new(),
        }
    }
}

/// Continuous glowing particles emitted along the object's +Y axis.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Particles {
    pub look: ParticleLook,
    pub color: [f32; 3],
    pub glow: f32,
    /// Particles per second.
    pub rate: f32,
    /// Seconds each particle lives.
    pub lifetime: f32,
    pub speed: f32,
    /// Half-angle of the emission cone in degrees.
    pub spread: f32,
    pub size: f32,
    /// Downward acceleration. Negative values rise.
    pub gravity: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParticleLook {
    /// Soft points of light.
    #[default]
    Glow,
    /// Licking flames that cool and shrink.
    Fire,
    /// Puffs that grow and fade, darkening what is behind them.
    Smoke,
}

impl Default for Particles {
    fn default() -> Self {
        Self {
            look: ParticleLook::Glow,
            color: [1.0, 0.55, 0.2],
            glow: 3.0,
            rate: 40.0,
            lifetime: 1.4,
            speed: 1.6,
            spread: 18.0,
            size: 0.12,
            gravity: -0.6,
        }
    }
}

/// One live particle relative to its emitter.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Particle {
    /// Travel in the emitter's rotated, unscaled frame.
    pub offset: Vec3,
    /// Extra world-space drop due to gravity.
    pub drop: f32,
    pub size: f32,
    /// Share of its lifetime that has passed, 0..1.
    pub life: f32,
    /// Random value in 0..1.
    pub seed: f32,
}

impl Particles {
    /// Every particle alive at `seconds`. Purely a function of time, so any
    /// moment can be drawn without simulating the ones before it.
    pub fn at(self, seconds: f32) -> impl Iterator<Item = Particle> {
        let count = (self.rate * self.lifetime).ceil().max(1.0) as u32;
        (0..count).map(move |slot| {
            let turn = seconds / self.lifetime + slot as f32 / count as f32;
            let life = turn.rem_euclid(1.0);
            let age = life * self.lifetime;
            let mut seed = slot
                .wrapping_mul(0x9E37_79B9)
                .wrapping_add((turn.floor() as i32 as u32).wrapping_mul(0x85EB_CA6B));
            let mut random = || {
                // SplitMix-style scramble: cheap, and uncorrelated between slots.
                seed = seed.wrapping_add(0x9E37_79B9);
                let mut value = (seed ^ (seed >> 16)).wrapping_mul(0x21F0_AAAD);
                value = (value ^ (value >> 15)).wrapping_mul(0x735A_2D97);
                ((value ^ (value >> 15)) >> 8) as f32 / 16_777_216.0
            };
            let tilt = self.spread.to_radians() * random().sqrt();
            let around = random() * std::f32::consts::TAU;
            let speed = self.speed * (0.7 + 0.6 * random());
            Particle {
                offset: Vec3::new(
                    tilt.sin() * around.cos(),
                    tilt.cos(),
                    tilt.sin() * around.sin(),
                ) * speed
                    * age,
                drop: 0.5 * self.gravity * age * age,
                size: self.size * (life * 8.0).min(1.0) * (1.0 - life),
                life,
                seed: random(),
            }
        })
    }
}

impl Entity {
    pub fn new(id: Id, name: String) -> Self {
        Self {
            id,
            name,
            parent: None,
            transform: Transform::default(),
            components: Components::default(),
            prefab: None,
        }
    }
}

impl Project {
    pub fn parse(source: &str) -> Result<Self, String> {
        if source.len() > MAX_FILE_BYTES {
            return Err("Project exceeds 32 MiB".to_owned());
        }
        let mut project: Self = serde_json::from_str(source).map_err(|error| error.to_string())?;
        if project.version == 1 {
            // Older prefab instances were independent copies; their ownership
            // cannot be inferred, so preserve their authored data as-is.
            project.version = VERSION;
        }
        project.validate()?;
        Ok(project)
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.version != VERSION {
            return Err(format!("Unsupported project version {}", self.version));
        }
        valid_name(&self.name)?;
        if !(0.5..=1.0).contains(&self.render_scale) {
            return Err("Render scale must be between 50% and 100%".into());
        }
        if self.scenes.is_empty()
            || self.scenes.len() > MAX_COLLECTIONS
            || self.prefabs.len() > MAX_COLLECTIONS
        {
            return Err("Project supports 1–32 scenes and up to 32 prefabs".to_owned());
        }
        if self.scene(self.startup).is_none() {
            return Err("Startup scene is missing".to_owned());
        }
        let mut ids = BTreeSet::new();
        let mut asset_bytes = 0;
        if self.assets.len() > MAX_COLLECTIONS {
            return Err("Project supports up to 32 model assets".to_owned());
        }
        for asset in &self.assets {
            claim_id(&mut ids, asset.id)?;
            valid_name(&asset.name)?;
            if asset.data.is_empty() || asset.data.len() > MAX_MODEL_BYTES.div_ceil(3) * 4 {
                return Err("Model asset must contain up to 16 MiB of glTF data".to_owned());
            }
            asset_bytes += asset.data.len();
        }
        if self.sounds.len() > MAX_COLLECTIONS {
            return Err("Project supports up to 32 sound files".to_owned());
        }
        for sound in &self.sounds {
            claim_id(&mut ids, sound.id)?;
            valid_name(&sound.name)?;
            if sound.data.is_empty() || sound.data.len() > MAX_SOUND_BYTES.div_ceil(3) * 4 {
                return Err("A sound file must be up to 8 MiB".to_owned());
            }
            asset_bytes += sound.data.len();
        }
        if asset_bytes > 27 * 1024 * 1024 {
            return Err("Imported assets exceed the project payload budget".to_owned());
        }
        for scene in &self.scenes {
            claim_id(&mut ids, scene.id)?;
            valid_name(&scene.name)?;
            if let Some(environment) = scene.environment {
                environment.validate()?;
            }
            validate_entities(&scene.entities, &mut ids)?;
            let mut expanded = scene.entities.len();
            for entity in &scene.entities {
                self.validate_asset_reference(entity)?;
                if let Some(id) = entity.prefab {
                    let prefab = self
                        .prefab(id)
                        .ok_or_else(|| format!("Missing prefab {id}"))?;
                    expanded += prefab.entities.len();
                }
            }
            if expanded > 8 * MAX_ENTITIES {
                return Err("Expanded scene exceeds 16384 objects".into());
            }
            if let Some(seconds) = scene.intro_seconds {
                if !(0.1..=60.0).contains(&seconds) {
                    return Err("Gameplay intro must be between 0.1 and 60 seconds".into());
                }
                if !self.scene_has_player(scene) {
                    return Err("Gameplay intro requires a playable character".into());
                }
                let last = scene
                    .entities
                    .iter()
                    .filter_map(|item| item.components.camera.and_then(|camera| camera.shot))
                    .map(|shot| shot.at)
                    .reduce(f32::max);
                if last.is_none_or(|end| end > seconds) {
                    return Err(
                        "Gameplay intro requires authored camera cues within its duration".into(),
                    );
                }
            }
        }
        for prefab in &self.prefabs {
            claim_id(&mut ids, prefab.id)?;
            valid_name(&prefab.name)?;
            validate_entities(&prefab.entities, &mut ids)?;
            for entity in &prefab.entities {
                self.validate_asset_reference(entity)?;
                if entity.prefab.is_some() {
                    return Err("Nested linked prefabs are not supported".into());
                }
            }
            if prefab.environment.is_some() {
                return Err("Prefabs do not have an environment".into());
            }
            if prefab.intro_seconds.is_some() {
                return Err("Prefabs do not have a gameplay intro".into());
            }
            if prefab
                .entities
                .iter()
                .filter(|entity| entity.parent.is_none())
                .count()
                != 1
            {
                return Err("A prefab must have exactly one root".to_owned());
            }
        }
        if ids.last().is_some_and(|id| self.next_id <= *id) {
            return Err("Project ID counter is behind an existing ID".to_owned());
        }
        Ok(())
    }

    pub fn scene(&self, id: Id) -> Option<&Scene> {
        self.scenes.iter().find(|scene| scene.id == id)
    }

    /// Includes players in linked prefab instances, matching the runtime's
    /// single-level expansion contract.
    pub fn scene_has_player(&self, scene: &Scene) -> bool {
        scene.entities.iter().any(|item| {
            item.components.player.is_some()
                || item
                    .prefab
                    .and_then(|id| self.prefab(id))
                    .is_some_and(|source| {
                        source
                            .entities
                            .iter()
                            .any(|part| part.components.player.is_some())
                    })
        })
    }

    pub fn prefab(&self, id: Id) -> Option<&Prefab> {
        self.prefabs.iter().find(|prefab| prefab.id == id)
    }

    fn validate_asset_reference(&self, entity: &Entity) -> Result<(), String> {
        if let Some(id) = entity.components.model {
            if !self.assets.iter().any(|asset| asset.id == id) {
                return Err(format!("Missing model asset {id}"));
            }
        }
        if let Some(id) = entity.components.sound.and_then(|sound| sound.file) {
            if !self.sounds.iter().any(|sound| sound.id == id) {
                return Err(format!("Missing sound file {id}"));
            }
        }
        Ok(())
    }

    /// Evaluate source transforms once per prefab, then compose each placement.
    pub fn evaluate<'a>(
        &'a self,
        scene: &'a Scene,
        world: &BTreeMap<Id, Mat4>,
        seconds: f32,
    ) -> Vec<Evaluated<'a>> {
        let mut templates = BTreeMap::new();
        let mut output = Vec::with_capacity(scene.entities.len());
        for item in &scene.entities {
            let matrix = world[&item.id];
            output.push(Evaluated {
                owner: item.id,
                item,
                matrix,
            });
            if let Some(prefab) = item.prefab.and_then(|id| self.prefab(id)) {
                let source = templates
                    .entry(prefab.id)
                    .or_insert_with(|| prefab.world_transforms(seconds, None));
                output.extend(prefab.entities.iter().map(|part| Evaluated {
                    owner: item.id,
                    item: part,
                    matrix: matrix * source[&part.id],
                }));
            }
        }
        output
    }

    pub fn blank() -> Self {
        Self {
            version: VERSION,
            name: "Untitled project".to_owned(),
            startup: 1,
            next_id: 2,
            scenes: vec![Scene {
                id: 1,
                name: "Main".to_owned(),
                entities: Vec::new(),
                environment: None,
                intro_seconds: None,
            }],
            prefabs: Vec::new(),
            assets: Vec::new(),
            sounds: Vec::new(),
            ray_traced_shadows: false,
            spatial_antialiasing: false,
            adaptive_detail: false,
            render_scale: 1.0,
        }
    }

    fn allocate(&mut self) -> Result<Id, String> {
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or("No project IDs remain")?;
        Ok(id)
    }
}

impl Scene {
    pub fn entity(&self, id: Id) -> Option<&Entity> {
        self.entities.iter().find(|entity| entity.id == id)
    }

    /// Parent-first evaluated transforms using versioned authoring IDs.
    /// The optional override previews one local edit without mutating the document.
    pub fn world_transforms(
        &self,
        seconds: f32,
        preview: Option<(Id, Transform)>,
    ) -> BTreeMap<Id, Mat4> {
        let by_id: BTreeMap<_, _> = self.entities.iter().map(|item| (item.id, item)).collect();
        let mut world = BTreeMap::new();
        let mut chain = Vec::new();
        for entity in &self.entities {
            let mut cursor = Some(entity.id);
            while let Some(id) = cursor {
                if world.contains_key(&id) || chain.len() >= MAX_ENTITIES {
                    break;
                }
                let Some(parent) = by_id.get(&id) else { break };
                chain.push(id);
                cursor = parent.parent;
            }
            let mut matrix = cursor
                .and_then(|id| world.get(&id))
                .copied()
                .unwrap_or(Mat4::IDENTITY);
            while let Some(id) = chain.pop() {
                let entity = by_id[&id];
                let mut transform = preview
                    .filter(|(selected, _)| *selected == id)
                    .map_or(entity.transform, |(_, local)| local);
                if let Some(spin) = entity.components.spin {
                    transform.rotation[1] += (spin.degrees_per_second * seconds).rem_euclid(360.0);
                }
                if let Some(motion) = entity.components.motion {
                    transform.position =
                        (Vec3::from(transform.position) + motion.displacement(seconds)).to_array();
                }
                matrix *= transform.matrix();
                world.insert(id, matrix);
            }
        }
        world
    }

    pub fn subtree_ids(&self, root: Id) -> BTreeSet<Id> {
        let mut ids = BTreeSet::from([root]);
        loop {
            let before = ids.len();
            for entity in &self.entities {
                if entity.parent.is_some_and(|parent| ids.contains(&parent)) {
                    ids.insert(entity.id);
                }
            }
            if before == ids.len() {
                return ids;
            }
        }
    }
}

fn claim_id(ids: &mut BTreeSet<Id>, id: Id) -> Result<(), String> {
    if id == 0 || !ids.insert(id) {
        return Err(format!("Invalid or duplicate ID {id}"));
    }
    Ok(())
}

fn valid_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > 80 || name.chars().any(char::is_control) {
        return Err("Names must contain 1–80 printable characters".to_owned());
    }
    Ok(())
}

fn validate_entities(entities: &[Entity], claimed: &mut BTreeSet<Id>) -> Result<(), String> {
    if entities.len() > MAX_ENTITIES {
        return Err(format!(
            "A scene or prefab supports up to {MAX_ENTITIES} objects"
        ));
    }
    let parents: BTreeMap<_, _> = entities.iter().map(|item| (item.id, item.parent)).collect();
    for entity in entities {
        claim_id(claimed, entity.id)?;
        valid_name(&entity.name)?;
        entity
            .transform
            .validate()
            .map_err(|error| format!("{}: {error}", entity.name))?;
        let mut cursor = entity.parent;
        let mut depth = 0;
        while let Some(parent) = cursor {
            depth += 1;
            if entity.id == parent || depth > 12 {
                return Err(format!(
                    "{}: hierarchy is cyclic or deeper than 12 parents",
                    entity.name
                ));
            }
            cursor = *parents
                .get(&parent)
                .ok_or_else(|| format!("Missing parent {parent}"))?;
        }
        validate_components(&entity.components)
            .map_err(|error| format!("{}: {error}", entity.name))?;
    }
    // Bound composed transforms too. Even individually finite transforms can
    // produce unusable world coordinates when nested.
    let world = Scene {
        id: 0,
        name: String::new(),
        entities: entities.to_vec(),
        environment: None,
        intro_seconds: None,
    }
    .world_transforms(0.0, None);
    for matrix in world.values() {
        if !matrix.is_finite()
            || matrix.x_axis.truncate().length() <= 1e-6
            || matrix.y_axis.truncate().length() <= 1e-6
            || matrix.z_axis.truncate().length() <= 1e-6
            || matrix.w_axis.truncate().abs().max_element() > 100_000.0
            || matrix.to_cols_array().iter().any(|v| v.abs() > 100_000.0)
        {
            return Err("Hierarchy produces an out-of-range world transform".to_owned());
        }
    }
    Ok(())
}

fn valid_color(rgb: [f32; 3]) -> bool {
    rgb.iter().all(|v| (0.0..=1.0).contains(v))
}

fn validate_components(components: &Components) -> Result<(), String> {
    let invalid_mesh = components.mesh.is_some_and(|mesh| {
        !valid_color(mesh.color)
            || !(0.04..=1.0).contains(&mesh.roughness)
            || !(0.0..=1.0).contains(&mesh.metallic)
            || !(0.0..=8.0).contains(&mesh.emission)
    });
    if invalid_mesh {
        return Err("Mesh material is out of range".to_owned());
    }
    if components
        .mesh
        .is_some_and(|mesh| !(0.0..=3.0).contains(&mesh.waterfall_strength))
    {
        return Err("Waterfall strength must be 0–300%".to_owned());
    }
    if components
        .light
        .is_some_and(|light| !valid_color(light.color) || !(0.0..=12.0).contains(&light.intensity))
    {
        return Err("Light is out of range".to_owned());
    }
    if components
        .camera
        .is_some_and(|camera| !(15.0..=100.0).contains(&camera.fov))
    {
        return Err("Camera field of view must be 15–100 degrees".to_owned());
    }
    if let Some(shot) = components.camera.and_then(|camera| camera.shot) {
        if !(0.0..=3600.0).contains(&shot.at) || !(0.0..=shot.at).contains(&shot.blend) {
            return Err("Camera cue must be within 0–3600 seconds and blend within 0–cue".into());
        }
    }
    if components
        .spin
        .is_some_and(|spin| !(-720.0..=720.0).contains(&spin.degrees_per_second))
    {
        return Err("Spin speed must be -720 to 720 degrees per second".to_owned());
    }
    if components.point_light.is_some_and(|light| {
        !valid_color(light.color)
            || !(0.0..=500.0).contains(&light.intensity)
            || !(0.1..=200.0).contains(&light.range)
    }) {
        return Err("Point light is out of range".to_owned());
    }
    if components.motion.is_some_and(|motion| {
        !motion
            .offset
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 1000.0)
            || !(0.1..=600.0).contains(&motion.period)
            || !(0.0..=1.0).contains(&motion.phase)
    }) {
        return Err("Motion is out of range".to_owned());
    }
    gameplay::validate_rules(&components.rules)?;
    if let Some(terrain) = &components.terrain {
        terrain.validate()?;
    }
    if components.scatter.len() > 8 || components.scatter.iter().any(|layer| !layer.valid()) {
        return Err("Scatter is out of range, or has more than 8 layers".to_owned());
    }
    if components.health.is_some_and(|health| !health.valid()) {
        return Err("Health is out of range".to_owned());
    }
    if components.enemy.is_some_and(|enemy| !enemy.valid()) {
        return Err("Enemy is out of range".to_owned());
    }
    if components.sound.is_some_and(|sound| !sound.valid()) {
        return Err("Sound is out of range".to_owned());
    }
    if components
        .animator
        .as_ref()
        .is_some_and(|animator| !animator.valid())
    {
        return Err("Animator is out of range".to_owned());
    }
    if components.body.is_some_and(|body| {
        !(0.01..=10_000.0).contains(&body.mass)
            || !(0.0..=2.0).contains(&body.friction)
            || !(0.0..=1.0).contains(&body.bounce)
    }) {
        return Err("Physics body is out of range".to_owned());
    }
    if components.player.is_some_and(|player| {
        !(0.1..=50.0).contains(&player.speed)
            || !(0.0..=50.0).contains(&player.jump)
            || !(0.4..=20.0).contains(&player.height)
    }) {
        return Err("Player is out of range".to_owned());
    }
    if components.trigger.as_ref().is_some_and(|trigger| {
        trigger.points > 1_000_000
            || !(0.1..=100.0).contains(&trigger.height)
            || trigger.message.chars().count() > 80
            || trigger.message.chars().any(char::is_control)
    }) {
        return Err("Trigger is out of range, or its message exceeds 80 characters".to_owned());
    }
    if components.particles.is_some_and(|particles| {
        !valid_color(particles.color)
            || !(0.0..=8.0).contains(&particles.glow)
            || !(0.1..=400.0).contains(&particles.rate)
            || !(0.1..=20.0).contains(&particles.lifetime)
            || !(0.0..=50.0).contains(&particles.speed)
            || !(0.0..=180.0).contains(&particles.spread)
            || !(0.01..=10.0).contains(&particles.size)
            || !(-50.0..=50.0).contains(&particles.gravity)
            || particles.rate * particles.lifetime > MAX_PARTICLES as f32
    }) {
        return Err(format!(
            "Particles are out of range. Rate × lifetime may not exceed {MAX_PARTICLES}"
        ));
    }
    Ok(())
}
