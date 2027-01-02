//! Runs authored Aurora scenes on native and WebGPU. The editor uses this
//! same player with an authoring session and input overlays enabled.
mod anim;
mod bots;
mod brush;
mod detail;
mod land;
mod lighting;
mod models;
mod play;
mod shots;
mod simulation;
mod sounds;
mod viewport;

use aurora_engine::{
    run, screen_space::ScreenEffects, Camera3D, Color, FrameCtx, Game, Input, Material3D,
    MeshDraw3D, PadButton, PointLight3D, Renderer,
};
use aurora_project::{
    Animator, Camera, Command, Components, Editor, Environment, Evaluated, Id, NodeSpec, Project,
    Scene, Transform,
};
use glam::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3};
use play::{Play, Stage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use simulation::{Controls, Simulation};
use std::collections::VecDeque;
use viewport::{Gizmo, Handle, Viewport};
use winit::{
    event::{MouseButton, WindowEvent},
    keyboard::KeyCode,
};

const EXAMPLE: &str = include_str!("../signal-station.json");
const EXPLORER: &[u8] = include_bytes!("../explorer.glb");
const PLAYGROUND: &str = include_str!("../playground.json");

/// Just short of vertical, where the orbit camera would lose its up vector.
const MAX_PITCH: f32 = 1.55;

struct Drag {
    handle: Handle,
    start: Vec2,
    original: Transform,
    preview: Transform,
    id: Id,
    parent_inverse: Mat4,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Snapping {
    enabled: bool,
    movement: f32,
    rotation: f32,
    scaling: f32,
    /// Pull moved objects flush against their neighbors.
    #[serde(default = "yes")]
    faces: bool,
}

fn yes() -> bool {
    true
}

impl Default for Snapping {
    fn default() -> Self {
        Self {
            enabled: false,
            movement: 0.5,
            rotation: 15.0,
            scaling: 0.1,
            faces: true,
        }
    }
}

impl Snapping {
    fn validate(self) -> Result<Self, String> {
        if !(0.01..=100.0).contains(&self.movement)
            || !(1.0..=180.0).contains(&self.rotation)
            || !(0.01..=2.0).contains(&self.scaling)
        {
            return Err("Snap increments out of range".into());
        }
        Ok(self)
    }

    /// Quantize the displacement from the gesture's original transform.
    /// Existing off-grid objects never jump when a handle is first clicked.
    fn delta(self, tool: Gizmo, value: f32) -> f32 {
        if !self.enabled {
            return value;
        }
        let increment = match tool {
            Gizmo::Move => self.movement,
            Gizmo::Rotate => self.rotation,
            Gizmo::Scale => self.scaling,
        };
        (value / increment).round() * increment
    }
}

/// The scene on screen: the edited one, unless Play has moved on.
fn shown_scene(editor: &Editor, play: Option<Id>) -> &Scene {
    play.and_then(|id| editor.project().scene(id))
        .unwrap_or_else(|| editor.scene())
}

const MAX_SCENE_PARTICLES: usize = 1500;
/// Half the width of the shadowed region around the view.
const SHADOW_EXTENT: f32 = 13.0;
/// Light strength in project files to the renderer's scale.
const SUN_GAIN: f32 = 1.9;
struct Player {
    editor: Editor,
    authoring: bool,
    playing: bool,
    time: f32,
    pace: Pace,
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
    orbit_override: bool,
    shot_preview: Option<f32>,
    clip_preview: Option<(Id, usize, f32)>,
    viewport: Viewport,
    gizmo: Gizmo,
    handles: [Option<[f32; 2]>; 3],
    drag: Option<Drag>,
    error: Option<String>,
    models: models::Models,
    model_revision: Option<u64>,
    frame_import: bool,
    surface: [u32; 2],
    rendered: [u32; 2],
    rays_active: bool,
    snapping: Snapping,
    profiling: bool,
    antialiasing_active: bool,
    /// Grid, gizmo, and markers. Turned off for clean captures.
    overlays: bool,
    play: Play,
    bots: Option<bots::Bots>,
    sounds: aurora_engine::soundscape::Soundscape,
    animations: anim::Animations,
    lights: lighting::LightStats,
    muted: bool,
    /// Whether the title can offer to continue.
    saved: bool,
    view_size: Vec2,
    land: land::Land,
    /// Terrain tool, while one is picked.
    brush: Option<brush::Tool>,
    sculpting: Option<brush::Sculpting>,
    pointer: Vec2,
    /// Outcome of the latest correlated agent request.
    agent: Value,
    #[cfg(target_arch = "wasm32")]
    published_revision: Option<u64>,
}

impl Player {
    fn selected_rig(&self) -> Option<&aurora_engine::gltf_rig::GltfRig> {
        let item = self.editor.scene().entity(self.editor.selected()?)?;
        item.components.animator.as_ref()?;
        self.models.get(item.components.model?)?.rig.as_ref()
    }

    fn new(project: Project, authoring: bool) -> Self {
        let mut editor = Editor::new(project).expect("project validated");
        if authoring {
            let selected = editor.scene().entities.first().map(|item| item.id);
            editor.select(selected).expect("selection from scene");
        }
        let mut player = Self {
            editor,
            authoring,
            playing: !authoring,
            time: 0.0,
            pace: Pace::default(),
            yaw: 0.60,
            pitch: 0.40,
            distance: 12.6,
            target: Vec3::new(0.0, 1.48, 0.0),
            orbit_override: false,
            shot_preview: None,
            clip_preview: None,
            viewport: Viewport::default(),
            gizmo: Gizmo::Move,
            handles: [None; 3],
            drag: None,
            error: None,
            models: models::Models::default(),
            model_revision: None,
            frame_import: false,
            surface: [0; 2],
            rendered: [0; 2],
            rays_active: false,
            snapping: Snapping::default(),
            profiling: false,
            antialiasing_active: false,
            overlays: true,
            play: Play::default(),
            bots: None,
            sounds: aurora_engine::soundscape::Soundscape::default(),
            animations: anim::Animations::default(),
            lights: lighting::LightStats::default(),
            muted: false,
            saved: false,
            view_size: Vec2::ONE,
            land: land::Land::default(),
            brush: None,
            sculpting: None,
            pointer: Vec2::ZERO,
            agent: Value::Null,
            #[cfg(target_arch = "wasm32")]
            published_revision: None,
        };
        player.open_title();
        player
    }

    fn camera(&self, size: Vec2, evaluated: &[Evaluated<'_>]) -> Camera3D {
        let mut camera = Camera3D::new(size.x, size.y);
        camera.vertical_fov_radians = 40.0_f32.to_radians();
        camera.target = self.target;
        let fit = (1.18 * size.y / size.x.max(1.0)).clamp(1.0, 1.8);
        camera.position = self.target
            + Vec3::new(
                self.yaw.sin() * self.pitch.cos(),
                self.pitch.sin(),
                self.yaw.cos() * self.pitch.cos(),
            ) * self.distance
                * fit;
        if self.shot_preview.is_some()
            || (self.playing && (!self.orbit_override || self.play.intro.is_some()))
        {
            shots::frame(
                &mut camera,
                evaluated,
                self.shot_preview
                    .or(self.play.intro.map(|intro| intro.elapsed as f32))
                    .unwrap_or(self.time),
            );
        }
        camera
    }

    /// The actual camera submitted to the renderer; authored shots only prevail
    /// for a playable scene while its intro is active.
    fn resolved_camera(&self, size: Vec2, evaluated: &[Evaluated<'_>], alpha: f32) -> Camera3D {
        let mut camera = self.camera(size, evaluated);
        if let Some((eye, forward)) = self
            .play
            .simulation
            .as_ref()
            .filter(|_| self.playing && self.play.intro.is_none())
            .and_then(|sim| sim.view(alpha))
        {
            camera.position = eye;
            camera.target = eye + forward;
            camera.up = Vec3::Y;
            camera.vertical_fov_radians = 60.0_f32.to_radians();
        }
        camera
    }

    fn command(&mut self, action: &str, args: &Value) -> Result<(), String> {
        match action {
            "load" | "sample" | "playground" | "blank" => {
                if !self.authoring && action != "load" {
                    return Err("This is a scene player".into());
                }
                let project = match action {
                    "load" => Project::parse(args.as_str().ok_or("Project text is missing")?)?,
                    "sample" => Project::parse(EXAMPLE)?,
                    "playground" => {
                        // The sample shares the built-in character's model.
                        let model = base64::encode(EXPLORER);
                        Project::parse(&PLAYGROUND.replace("$explorer", &model))?
                    }
                    _ => Project::blank(),
                };
                models::validate_project(&project)?;
                self.editor.open(project)?;
                self.model_revision = None;
                self.reset_play();
                self.open_title();
                if self.authoring {
                    let first = self.editor.scene().entities.first().map(|entity| entity.id);
                    self.editor.select(first)?;
                }
                return Ok(());
            }
            "play" if self.authoring => {
                let playing = args.as_bool().unwrap_or(!self.playing);
                if playing != self.playing {
                    self.reset_play();
                    self.playing = playing;
                }
                return Ok(());
            }
            "profile" if self.authoring => {
                self.profiling = args.as_bool().ok_or("Profile state is missing")?;
                return Ok(());
            }
            "overlays" if self.authoring => {
                self.overlays = args.as_bool().ok_or("Overlay state is missing")?;
                return Ok(());
            }
            "drive" => return self.queue_drive(args),
            "skip_intro" if self.playing => return self.skip_intro(),
            "bots" if self.authoring => return self.command_bots(args),
            "restart" if self.playing => {
                self.reset_play();
                return Ok(());
            }
            "noop" => return Ok(()),
            _ if !self.authoring => return Err("This is a scene player".into()),
            // Objects can be edited mid-game, but the game stays in its scene.
            "scene" | "prefab" | "camera_from_view" | "reveal" if self.playing => {
                return Err("Stop play mode first".into())
            }
            "edit" if self.playing && !editable_in_play(args) => {
                return Err("Stop play mode before changing scenes".into())
            }
            "batch"
                if self.playing
                    && !args
                        .as_array()
                        .is_some_and(|all| all.iter().all(editable_in_play)) =>
            {
                return Err("Stop play mode before changing scenes".into())
            }
            _ => {}
        }
        self.drag = None;
        self.shot_preview = None;
        self.clip_preview = None;
        match action {
            "clip_preview" if !self.playing => {
                if args.is_null() {
                    return Ok(());
                }
                let (id, index, seconds): (Id, usize, f32) =
                    serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
                if self.editor.selected() != Some(id) {
                    return Err("Select this character first".into());
                }
                let clip = self
                    .selected_rig()
                    .and_then(|r| r.clips.get(index))
                    .ok_or("Animation clip unavailable")?;
                if !seconds.is_finite() || seconds < 0.0 {
                    return Err("Invalid clip time".into());
                }
                self.clip_preview = Some((id, index, seconds.min(clip.seconds)));
                Ok(())
            }
            "shot_preview" if !self.playing => {
                let seconds: Option<f32> =
                    serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
                if seconds.is_some_and(|t| !(0.0..=3600.0).contains(&t)) {
                    return Err("Preview time must be within 0–3600 seconds".into());
                }
                self.shot_preview = seconds;
                Ok(())
            }
            "import" => {
                let name = args["name"].as_str().ok_or("Model name is missing")?;
                let data = args["data"].as_str().ok_or("Model data is missing")?;
                let clips = models::validate(data)?;
                let components = Components {
                    animator: (!clips.is_empty()).then(Animator::default),
                    ..Components::default()
                };
                let position = args
                    .get("position")
                    .map(|value| serde_json::from_value::<[f32; 3]>(value.clone()))
                    .transpose()
                    .map_err(|error| format!("Invalid model position: {error}"))?;
                let transform = Transform {
                    position: position.unwrap_or_default(),
                    ..Transform::default()
                };
                self.editor
                    .import_model_at(name.to_owned(), data.into(), components, transform)?;
                self.frame_import = position.is_none();
                Ok(())
            }
            "add_character" => self.add_character(args),
            "import_sound" => {
                let name = args["name"].as_str().ok_or("Sound name is missing")?;
                let data = args["data"].as_str().ok_or("Sound data is missing")?;
                models::validate_sound(data)?;
                self.editor.import_sound(name.to_owned(), data.into())
            }
            "reimport" => {
                let id: Id =
                    serde_json::from_value(args["asset"].clone()).map_err(|e| e.to_string())?;
                let data = args["data"].as_str().ok_or("Model data is missing")?;
                models::validate(data)?;
                self.editor.reimport_model(id, data.into())
            }
            "reveal" => {
                let (scene, entity): (Id, Id) =
                    serde_json::from_value(args.clone()).map_err(|e| e.to_string())?;
                self.editor.reveal(scene, entity)?;
                self.focus();
                Ok(())
            }
            "prefab" => self.editor.edit_prefab(
                serde_json::from_value::<Id>(args.clone()).map_err(|error| error.to_string())?,
            ),
            "edit" => self.editor.apply(
                serde_json::from_value::<Command>(args.clone())
                    .map_err(|error| error.to_string())?,
            ),
            "batch" => self.editor.apply_batch(
                serde_json::from_value::<Vec<Command>>(args.clone())
                    .map_err(|error| error.to_string())?,
            ),
            "view" => self.set_view(args),
            "camera_from_view" => self.camera_from_view(),
            "select" => self.editor.select(
                serde_json::from_value::<Option<Id>>(args.clone())
                    .map_err(|error| error.to_string())?,
            ),
            "scene" => self.editor.switch_scene(
                serde_json::from_value::<Id>(args.clone()).map_err(|error| error.to_string())?,
            ),
            "gizmo" => {
                self.gizmo =
                    serde_json::from_value(args.clone()).map_err(|error| error.to_string())?;
                Ok(())
            }
            "snap" => {
                self.snapping = serde_json::from_value::<Snapping>(args.clone())
                    .map_err(|error| error.to_string())?
                    .validate()?;
                Ok(())
            }
            "reset_view" => {
                self.yaw = 0.60;
                self.pitch = 0.40;
                self.distance = 12.6;
                self.target = Vec3::new(0.0, 1.48, 0.0);
                Ok(())
            }
            "brush" => {
                self.brush = serde_json::from_value::<Option<brush::Tool>>(args.clone())
                    .map_err(|error| error.to_string())?
                    .map(brush::Tool::validate)
                    .transpose()?;
                Ok(())
            }
            "drop" => self.drop_to_ground(),
            "undo" => {
                self.editor.undo();
                Ok(())
            }
            "redo" => {
                self.editor.redo();
                Ok(())
            }
            "focus" => {
                self.focus();
                Ok(())
            }
            _ => Err("Unknown editor action".into()),
        }
    }

    fn set_view(&mut self, args: &Value) -> Result<(), String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct View {
            target: Option<[f32; 3]>,
            yaw: Option<f32>,
            pitch: Option<f32>,
            distance: Option<f32>,
        }
        let view: View = serde_json::from_value(args.clone()).map_err(|error| error.to_string())?;
        let target = view.target.map_or(self.target, Vec3::from);
        let yaw = view.yaw.map_or(self.yaw, f32::to_radians);
        let pitch = view.pitch.map_or(self.pitch, f32::to_radians);
        let distance = view.distance.unwrap_or(self.distance);
        if !(target.is_finite() && yaw.is_finite() && pitch.is_finite() && distance.is_finite()) {
            return Err("View values must be finite".into());
        }
        self.target = target.clamp(Vec3::splat(-10_000.0), Vec3::splat(10_000.0));
        self.yaw = yaw;
        self.pitch = pitch.clamp(-MAX_PITCH, MAX_PITCH);
        self.distance = distance.clamp(1.0, 75.0);
        Ok(())
    }

    /// Place the built-in explorer, importing its model on first use.
    fn add_character(&mut self, args: &Value) -> Result<(), String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Request {
            name: String,
            position: Option<[f32; 3]>,
            components: Components,
        }
        let request: Request =
            serde_json::from_value(args.clone()).map_err(|error| error.to_string())?;
        let data = base64::encode(EXPLORER);
        let known = self
            .editor
            .project()
            .assets
            .iter()
            .find(|asset| *asset.data == *data)
            .map(|asset| asset.id);
        let mut commands = Vec::new();
        let mut components = request.components;
        components.animator.get_or_insert_with(Animator::default);
        if let Some(id) = known {
            components.model = Some(id);
            commands.push(Command::AddTree {
                parent: None,
                nodes: vec![NodeSpec {
                    name: request.name,
                    transform: Transform {
                        position: request.position.unwrap_or([0.0, 0.92, 0.0]),
                        ..Transform::default()
                    },
                    components,
                    prefab: None,
                    children: Vec::new(),
                }],
            });
            return self.editor.apply_batch(commands);
        }
        self.editor
            .import_model("Explorer".into(), data.into(), components)?;
        let id = self
            .editor
            .selected()
            .ok_or("The character was not placed")?;
        let transform = Transform {
            position: request.position.unwrap_or([0.0, 0.92, 0.0]),
            ..Transform::default()
        };
        self.editor.amend(vec![
            Command::Rename {
                id,
                name: request.name,
            },
            Command::SetTransform { id, transform },
        ])
    }

    /// Add a camera whose Play view matches the current editor view.
    fn camera_from_view(&mut self) -> Result<(), String> {
        if self
            .editor
            .project()
            .scene(self.editor.scene().id)
            .is_none()
        {
            return Err("Return to a scene before adding a camera".into());
        }
        let aspect = self.surface.map(|side| side.max(1) as f32);
        let view = self.camera(Vec2::from(aspect), &[]);
        self.editor.apply(Command::AddTree {
            parent: None,
            nodes: vec![NodeSpec {
                name: "Camera".into(),
                transform: Transform {
                    position: view.position.to_array(),
                    rotation: look_rotation(view.target - view.position),
                    ..Transform::default()
                },
                components: Components {
                    camera: Some(Camera {
                        fov: view.vertical_fov_radians.to_degrees(),
                        shot: None,
                    }),
                    ..Components::default()
                },
                prefab: None,
                children: Vec::new(),
            }],
        })
    }

    fn focus(&mut self) {
        let world = self.editor.scene().world_transforms(0.0, None);
        if let Some((id, matrix)) = self
            .editor
            .selected()
            .and_then(|id| world.get(&id).map(|matrix| (id, matrix)))
        {
            self.target = matrix.transform_point3(Vec3::ZERO);
            let subtree = self.editor.scene().subtree_ids(id);
            let evaluated = self
                .editor
                .project()
                .evaluate(self.editor.scene(), &world, 0.0);
            let bounds = evaluated
                .iter()
                .filter(|part| subtree.contains(&part.owner))
                .filter_map(|part| self.part_bounds(part))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
            if let Some((min, max)) = bounds {
                self.target = (min + max) * 0.5;
                self.distance = (max - min).length().mul_add(1.65, 0.8).clamp(1.0, 75.0);
            }
        }
    }

    /// World-space box around what an object shows.
    fn part_bounds(&self, part: &Evaluated<'_>) -> Option<(Vec3, Vec3)> {
        let components = &part.item.components;
        let model = components.model.and_then(|id| self.models.get(id));
        let (lo, hi) = if let Some(model) = model {
            model.bounds
        } else if let Some(mesh) = components.mesh {
            viewport::shape_bounds(mesh.shape)
        } else {
            let terrain = components.terrain.as_ref()?;
            let half = terrain.size * 0.5;
            (Vec3::new(-half, 0.0, -half), Vec3::new(half, 0.0, half))
        };
        [lo.x, hi.x]
            .into_iter()
            .flat_map(|x| [lo.y, hi.y].map(|y| (x, y)))
            .flat_map(|(x, y)| [lo.z, hi.z].map(|z| Vec3::new(x, y, z)))
            .map(|corner| part.matrix.transform_point3(corner))
            .map(|point| (point, point))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// Rests the selection on whatever is below it.
    fn drop_to_ground(&mut self) -> Result<(), String> {
        let scene = self.editor.scene();
        let id = self.editor.selected().ok_or("Select an object to drop")?;
        let item = scene.entity(id).ok_or("Object not found")?;
        let world = scene.world_transforms(0.0, None);
        let subtree = scene.subtree_ids(id);
        let (mine, others): (Vec<_>, Vec<_>) = self
            .editor
            .project()
            .evaluate(scene, &world, 0.0)
            .into_iter()
            .partition(|part| subtree.contains(&part.owner));
        let origin = world[&id].w_axis.truncate();
        let half = item
            .components
            .player
            .map(|player| player.height)
            .or(item.components.enemy.map(|enemy| enemy.height))
            .unwrap_or(0.0)
            * 0.5;
        let (min, max) = mine
            .iter()
            .filter_map(|part| self.part_bounds(part))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
            .filter(|_| half == 0.0)
            .unwrap_or((origin - Vec3::Y * half, origin + Vec3::Y * half));
        let center = (min + max) * 0.5;
        let reach = (max - min) * 0.45;
        let ground = [
            (0.0, 0.0),
            (1.0, 1.0),
            (1.0, -1.0),
            (-1.0, 1.0),
            (-1.0, -1.0),
        ]
        .into_iter()
        .filter_map(|(x, z)| {
            // Starting at the middle still finds ground it has sunk into.
            let start = center + Vec3::new(x * reach.x, 0.0, z * reach.z);
            let fall = Vec3::NEG_Y * 2000.0;
            self.ray(&others, start, fall)
                .map(|(fraction, _)| start.y - 2000.0 * fraction as f32)
        })
        .reduce(f32::max)
        .ok_or("There is nothing below to land on")?;
        let mut transform = item.transform;
        let parent = item.parent.map_or(Mat4::IDENTITY, |id| world[&id]);
        let delta = parent
            .inverse()
            .transform_vector3(Vec3::Y * (ground - min.y));
        transform.position = (Vec3::from(transform.position) + delta).to_array();
        self.editor.apply(Command::SetTransform { id, transform })
    }

    fn ray(&self, parts: &[Evaluated<'_>], start: Vec3, delta: Vec3) -> Option<(f64, Id)> {
        viewport::first_hit(
            parts,
            start,
            delta,
            |id, origin, displacement| self.models.get(id)?.picker.hit(origin, displacement),
            |shape, origin, displacement| self.viewport.shape_hit(shape, origin, displacement),
            land::terrain_hit,
        )
    }

    /// Extra movement along `axis` that brings the dragged object's faces
    /// flush with a neighbor's.
    fn snap_to_faces(&self, id: Id, preview: Transform, axis: Vec3) -> f32 {
        const REACH: f32 = 0.3;
        let along = axis.abs();
        if !self.snapping.enabled || !self.snapping.faces || along.max_element() < 0.999 {
            return 0.0;
        }
        let k = (0..3).find(|&k| along[k] > 0.9).unwrap_or(0);
        let scene = self.editor.scene();
        let world = scene.world_transforms(0.0, Some((id, preview)));
        let subtree = scene.subtree_ids(id);
        let mut mine: Option<(Vec3, Vec3)> = None;
        let mut others = Vec::new();
        for part in self.editor.project().evaluate(scene, &world, 0.0) {
            if part.item.components.terrain.is_some() {
                continue;
            }
            let Some(bounds) = self.part_bounds(&part) else {
                continue;
            };
            if subtree.contains(&part.owner) {
                mine = Some(mine.map_or(bounds, |a| (a.0.min(bounds.0), a.1.max(bounds.1))));
            } else {
                others.push(bounds);
            }
        }
        let Some((min, max)) = mine else { return 0.0 };
        let near = |(lo, hi): &(Vec3, Vec3)| {
            (0..3)
                .filter(|&other| other != k)
                .all(|other| lo[other] < max[other] + REACH && hi[other] > min[other] - REACH)
        };
        others
            .iter()
            .filter(|bounds| near(bounds))
            .flat_map(|(lo, hi)| {
                [
                    hi[k] - min[k],
                    lo[k] - max[k],
                    lo[k] - min[k],
                    hi[k] - max[k],
                ]
            })
            .filter(|gap| gap.abs() < REACH)
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .map_or(0.0, |gap| gap * axis[k].signum())
    }

    fn reset_play(&mut self) {
        self.time = 0.0;
        self.drag = None;
        self.orbit_override = false;
        self.shot_preview = None;
        self.clip_preview = None;
        self.play = Play::default();
    }

    fn update_input(&mut self, ctx: &FrameCtx<'_>) {
        let input = ctx.input;
        let size = ctx.renderer.camera.viewport();
        let pointer = input.mouse_position;
        self.pointer = pointer;
        if input.key_pressed(KeyCode::Escape)
            || self
                .clip_preview
                .is_some_and(|(id, _, _)| self.editor.selected() != Some(id))
        {
            self.clip_preview = None;
        }
        if self.shot_preview.is_some() {
            if input.key_pressed(KeyCode::Escape) {
                self.shot_preview = None;
            }
            return;
        }
        if self.playing {
            if input.key_pressed(KeyCode::KeyR) && !input.control_down() {
                self.reset_play();
                return;
            }
            if self.menu_input(input) {
                return;
            }
            if self
                .play
                .simulation
                .as_ref()
                .is_some_and(Simulation::has_player)
            {
                // The player's own camera replaces orbiting.
                self.look_around(input);
                return;
            }
        }
        if (input.mouse_down(MouseButton::Middle)
            || (input.mouse_down(MouseButton::Right) && input.shift_down()))
            && input.mouse_delta != Vec2::ZERO
        {
            let right = Vec3::new(self.yaw.cos(), 0.0, -self.yaw.sin());
            let up = Vec3::new(
                -self.yaw.sin() * self.pitch.sin(),
                self.pitch.cos(),
                -self.yaw.cos() * self.pitch.sin(),
            );
            let fit = (1.18 * size.y / size.x.max(1.0)).clamp(1.0, 1.8);
            let unit =
                (2.0 * (20.0_f32.to_radians()).tan() * self.distance * fit) / size.y.max(1.0);
            self.target += (up * input.mouse_delta.y - right * input.mouse_delta.x) * unit;
            self.target = self
                .target
                .clamp(Vec3::splat(-10_000.0), Vec3::splat(10_000.0));
            self.orbit_override = true;
        } else if let [a, b] = *input.touches() {
            // Two fingers pinch to zoom and slide to look around.
            let before = (a.position - a.delta).distance(b.position - b.delta);
            let now = a.position.distance(b.position);
            if before > 1.0 && now > 1.0 {
                self.distance = (self.distance * before / now).clamp(1.0, 75.0);
            }
            let slide = (a.delta + b.delta) * 0.5;
            self.yaw -= slide.x * 0.008;
            self.pitch = (self.pitch + slide.y * 0.008).clamp(-MAX_PITCH, MAX_PITCH);
            self.orbit_override = true;
            self.drag = None;
            return;
        } else if let ([touch], None, None) = (input.touches(), &self.drag, self.brush) {
            if touch.ended && touch.start.distance(touch.position) < 8.0 {
                if self.authoring && !self.playing {
                    self.pick_at(size, touch.position);
                }
            } else if !touch.began && touch.delta != Vec2::ZERO {
                self.yaw -= touch.delta.x * 0.008;
                self.pitch = (self.pitch + touch.delta.y * 0.008).clamp(-MAX_PITCH, MAX_PITCH);
                self.orbit_override = true;
            }
        } else if input.mouse_down(MouseButton::Right) && input.mouse_delta != Vec2::ZERO {
            self.yaw -= input.mouse_delta.x * 0.008;
            self.pitch = (self.pitch + input.mouse_delta.y * 0.008).clamp(-MAX_PITCH, MAX_PITCH);
            self.orbit_override = true;
        }
        if input.scroll != 0.0 {
            self.distance = (self.distance * (-input.scroll * 0.12).exp()).clamp(1.0, 75.0);
            self.orbit_override = true;
        }
        if !self.authoring || self.playing {
            return;
        }

        for (key, tool) in [
            (KeyCode::KeyW, Gizmo::Move),
            (KeyCode::KeyE, Gizmo::Rotate),
            (KeyCode::KeyR, Gizmo::Scale),
        ] {
            if !input.control_down() && input.key_pressed(key) {
                self.gizmo = tool;
                self.drag = None;
            }
        }
        if input.key_pressed(KeyCode::Escape) {
            self.drag = None;
        }
        if input.key_pressed(KeyCode::KeyF) {
            self.focus();
        }
        if !input.control_down()
            && input.key_pressed(KeyCode::KeyG)
            && self.editor.selected().is_some()
        {
            self.drag = None;
            self.error = self.drop_to_ground().err();
        }
        if input.control_down() && input.key_pressed(KeyCode::KeyZ) {
            self.drag = None;
            if input.shift_down() {
                self.editor.redo();
            } else {
                self.editor.undo();
            }
        }
        if input.control_down() && input.key_pressed(KeyCode::KeyD) {
            if let Some(id) = self.editor.selected() {
                self.drag = None;
                self.error = self.editor.apply(Command::Duplicate { id }).err();
            }
        }

        if !input.control_down()
            && (input.key_pressed(KeyCode::Delete) || input.key_pressed(KeyCode::Backspace))
        {
            if let Some(id) = self.editor.selected() {
                self.drag = None;
                self.error = self.editor.apply(Command::Remove { id }).err();
            }
        }

        if self.update_brush(ctx, size) {
            return;
        }
        if input.mouse_pressed(MouseButton::Left) {
            let scene = self.editor.scene();
            let world = scene.world_transforms(0.0, None);
            let evaluated = self.editor.project().evaluate(scene, &world, 0.0);
            let vp = self.camera(size, &evaluated).view_projection();
            let selected = self.editor.selected().and_then(|id| scene.entity(id));
            let handle = selected.and_then(|item| {
                viewport::hit_handle(vp, size, world[&item.id], self.gizmo, pointer)
            });
            if let (Some(item), Some(handle)) = (selected, handle) {
                let parent_inverse = item
                    .parent
                    .map_or(Mat4::IDENTITY, |id| world[&id].inverse());
                self.drag = Some(Drag {
                    id: item.id,
                    handle,
                    start: pointer,
                    original: item.transform,
                    preview: item.transform,
                    parent_inverse,
                });
            } else {
                self.pick_at(size, pointer);
            }
        }

        if let Some(mut drag) = self.drag.take() {
            let mut transform = drag.original;
            let step = (pointer - drag.start).dot(drag.handle.screen_axis);
            let axis = drag.handle.axis;
            match self.gizmo {
                Gizmo::Move => {
                    let distance = self
                        .snapping
                        .delta(Gizmo::Move, step / drag.handle.pixels_per_unit);
                    let place = |distance: f32| {
                        let delta = drag
                            .parent_inverse
                            .transform_vector3(drag.handle.world_axis * distance);
                        let mut moved = drag.original;
                        moved.position = (Vec3::from(moved.position) + delta).to_array();
                        moved
                    };
                    let gap = self.snap_to_faces(drag.id, place(distance), drag.handle.world_axis);
                    transform = place(distance + gap);
                }
                Gizmo::Rotate => {
                    transform.rotation[axis] += self.snapping.delta(Gizmo::Rotate, step * 0.9)
                }
                Gizmo::Scale => {
                    let original = transform.scale[axis];
                    let target = (original * (step * 0.013).exp()).clamp(0.01, 1000.0);
                    transform.scale[axis] = (original
                        + self.snapping.delta(Gizmo::Scale, target - original))
                    .clamp(0.01, 1000.0)
                }
            }
            if transform.validate().is_ok() {
                drag.preview = transform;
            }
            self.drag = Some(drag);
        }
        if input.mouse_released(MouseButton::Left) {
            if let Some(drag) = self.drag.take() {
                self.error = self
                    .editor
                    .apply(Command::SetTransform {
                        id: drag.id,
                        transform: drag.preview,
                    })
                    .err();
            }
        }
    }

    fn pick_at(&mut self, size: Vec2, pointer: Vec2) {
        let scene = self.editor.scene();
        let world = scene.world_transforms(0.0, None);
        let evaluated = self.editor.project().evaluate(scene, &world, 0.0);
        let picked = viewport::pick(
            self.camera(size, &evaluated).view_projection(),
            size,
            &evaluated,
            pointer,
            |id, origin, displacement| self.models.get(id)?.picker.hit(origin, displacement),
            |shape, origin, displacement| self.viewport.shape_hit(shape, origin, displacement),
            land::terrain_hit,
        );
        let _ = self.editor.select(picked);
    }

    #[cfg(target_arch = "wasm32")]
    fn publish_document(&mut self) {
        if !self.authoring || self.published_revision == Some(self.editor.revision()) {
            return;
        }
        if let (Some(window), Ok(project)) = (
            web_sys::window(),
            serde_json::to_string(self.editor.project()),
        ) {
            if js_sys::Reflect::set(&window, &"auroraDocument".into(), &project.into()).is_ok() {
                self.published_revision = Some(self.editor.revision());
            }
        }
    }
}

/// Whether an edit leaves the running game in its scene.
fn editable_in_play(command: &Value) -> bool {
    !matches!(
        command["op"].as_str(),
        Some("add_scene" | "remove_scene" | "set_startup" | "remove_prefab" | "set_intro")
    )
}

/// Milliseconds since the Unix epoch, matching JavaScript's `Date.now()`.
fn now_ms() -> f64 {
    #[cfg(target_arch = "wasm32")]
    return js_sys::Date::now();
    #[cfg(not(target_arch = "wasm32"))]
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |elapsed| elapsed.as_secs_f64() * 1000.0)
}

/// Euler degrees that point an object's -Z axis along `direction`.
fn look_rotation(direction: Vec3) -> [f32; 3] {
    let back = -direction.normalize_or(Vec3::NEG_Z);
    let up = if back.y.abs() > 0.999 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let right = up.cross(back).normalize();
    let basis = Mat3::from_cols(right, back.cross(right), back);
    let (x, y, z) = Quat::from_mat3(&basis).to_euler(EulerRot::XYZ);
    [x, y, z].map(f32::to_degrees)
}

fn apply_environment(renderer: &mut Renderer, environment: Option<Environment>) {
    let look = environment.unwrap_or_default();
    renderer.set_cinematic(true);
    let background = environment.map_or(Color::rgb(0.105, 0.114, 0.128), |look| {
        viewport::linear(look.background)
    });
    let horizon = viewport::linear(look.horizon);
    renderer.set_clear_color(background);
    let mut sky = renderer.sky_settings();
    sky.enabled = look.sky;
    sky.zenith = [background.r, background.g, background.b];
    sky.horizon = [horizon.r, horizon.g, horizon.b];
    sky.clouds = if look.sky { look.clouds } else { 0.0 };
    sky.lights_scene = look.sky;
    sky.backdrop = !look.sky;
    if sky.backdrop {
        let base = background;
        sky.zenith = [base.r, base.g, base.b];
    }
    renderer.set_sky_settings(sky);
    renderer.set_studio_lighting(look.ambient, look.exposure);
    renderer.post_fx.bloom_intensity = look.bloom;
    // Distant geometry should dissolve into whatever is drawn behind it.
    let fog = if look.sky {
        Color::rgb(
            horizon.r * look.exposure,
            horizon.g * look.exposure,
            horizon.b * look.exposure,
        )
    } else {
        background
    };
    renderer.set_fog3d(fog, look.fog);
    renderer.set_screen_effects(ScreenEffects {
        occlusion: look.occlusion,
        reflections: look.reflections,
        ..ScreenEffects::default()
    });
}

/// Keeps motion smooth by drawing fewer pixels when frames take too long.
struct Pace {
    scale: f32,
    average: f32,
    /// Frames since the last change.
    held: u32,
    /// Frames to hold a scale before trying a sharper one.
    patience: u32,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            scale: 1.0,
            average: 1.0 / 60.0,
            held: 0,
            patience: 240,
        }
    }
}

impl Pace {
    fn frame(&mut self, seconds: f32, moving: bool) {
        // Loading stalls and pauses between edits say nothing about speed.
        if !moving || !(0.0..0.12).contains(&seconds) {
            return;
        }
        self.average += (seconds - self.average) * 0.06;
        self.held += 1;
        if self.average > 0.0205 && self.held > 45 && self.scale > 0.5 {
            if self.held < 200 {
                // The last sharper attempt was too much; wait longer.
                self.patience = (self.patience * 2).min(4000);
            }
            self.change((self.scale * 0.85).max(0.5));
        } else if self.average < 0.0178 && self.held > self.patience && self.scale < 1.0 {
            self.change((self.scale * 1.15).min(1.0));
        }
    }

    fn change(&mut self, scale: f32) {
        self.scale = scale;
        self.held = 0;
        self.average = 1.0 / 60.0;
    }
}

impl Game for Player {
    fn name(&self) -> &str {
        "Aurora Scene Player"
    }

    fn on_start(&mut self, renderer: &mut Renderer) {
        self.viewport = Viewport::new(renderer);
        let mut shadow = renderer.shadow_settings();
        shadow.extent = SHADOW_EXTENT;
        shadow.cascades = 3;
        renderer.set_shadow_settings(shadow);
        apply_environment(renderer, None);
        renderer.post_fx.chromatic = 0.0;
        renderer.post_fx.vignette = 0.12;
    }

    fn on_fixed_update(&mut self, ctx: &mut FrameCtx<'_>) {
        if self.play.stage != Stage::Running {
            return;
        }
        if self.playing && self.play.intro.is_some() {
            if ctx.profile.accessibility.reduced_motion {
                let _ = self.skip_intro();
            } else {
                self.advance(ctx.input, ctx.time.fixed_dt);
            }
            return;
        }
        if self.playing
            && self.play.simulation.is_none()
            && shown_scene(&self.editor, self.play.scene)
                .intro_seconds
                .is_some()
        {
            return;
        }
        if self.playing && !ctx.profile.accessibility.reduced_motion {
            self.time += ctx.time.fixed_dt;
        }
        if self.playing && self.play.simulation.is_some() {
            self.advance(ctx.input, ctx.time.fixed_dt);
        }
    }

    /// `Pace` lowers the resolution instead, which keeps the lighting intact.
    fn adaptive_quality(&self) -> bool {
        false
    }

    fn continuous_redraw(&self) -> bool {
        self.playing
            || self.sculpting.is_some()
            || self.drag.is_some()
            || self.profiling
            || self.bots.as_ref().is_some_and(bots::Bots::running)
    }

    fn on_event(&mut self, event: &WindowEvent) -> bool {
        if matches!(event, WindowEvent::Focused(false)) {
            self.drag = None;
        }
        false
    }

    fn on_update(&mut self, ctx: &mut FrameCtx<'_>) {
        if self.model_revision != Some(self.editor.revision()) {
            if let Err(error) =
                self.models
                    .sync(self.editor.project(), ctx.renderer, self.authoring)
            {
                self.error = Some(error);
            }
            self.model_revision = Some(self.editor.revision());
            if self.playing && self.play.simulation.is_some() {
                self.prepare_simulation();
            }
        }
        if std::mem::take(&mut self.frame_import) {
            self.focus();
        }
        self.update_input(ctx);
        self.update_bots();
        let shown = self.play.scene.filter(|_| self.playing);
        self.view_size = ctx.renderer.camera.viewport();
        if self.playing && self.play.simulation.is_none() {
            self.prepare_simulation();
        }
        if self.playing
            && self.play.stage == Stage::Running
            && ctx.profile.accessibility.reduced_motion
            && self.play.intro.is_some()
        {
            let _ = self.skip_intro();
        }
        let scene = shown_scene(&self.editor, shown);
        let scene_time = self.shot_preview.unwrap_or(self.time);
        let world = scene.world_transforms(
            scene_time,
            self.drag.as_ref().map(|drag| (drag.id, drag.preview)),
        );
        let size = ctx.renderer.camera.viewport();
        let physical = ctx.renderer.size();
        self.surface = [physical.width, physical.height];
        self.pace
            .frame(ctx.time.wall_delta(), self.continuous_redraw());
        ctx.renderer
            .set_render_scale(self.editor.project().render_scale * self.pace.scale);
        let rendered = ctx.renderer.scene_size();
        self.rendered = [rendered.width, rendered.height];
        self.rays_active = ctx.renderer.stats().ray_shadows_active;
        ctx.renderer
            .set_ray_traced_shadows(self.editor.project().ray_traced_shadows);
        ctx.renderer
            .set_spatial_antialiasing(self.editor.project().spatial_antialiasing);
        self.antialiasing_active = ctx.renderer.spatial_antialiasing();
        let mut evaluated = self.editor.project().evaluate(scene, &world, scene_time);
        let simulation = self.play.simulation.as_ref().filter(|_| self.playing);
        if let Some(simulation) = simulation {
            simulation.apply(&mut evaluated, ctx.time.alpha);
        }
        let camera = self.resolved_camera(size, &evaluated, ctx.time.alpha);
        ctx.renderer.set_camera3d(&camera);
        // Shadows follow what is being looked at instead of the world origin.
        let player = simulation
            .filter(|_| self.play.intro.is_none())
            .and_then(|simulation| simulation.player());
        let shadow_center = match player {
            Some((position, _)) => position,
            None if self.shot_preview.is_none()
                && self.play.intro.is_none()
                && (!self.playing || self.orbit_override) =>
            {
                self.target
            }
            None => {
                let ahead = (camera.target - camera.position).normalize_or_zero();
                camera.position + ahead * camera.position.length().clamp(4.0, SHADOW_EXTENT)
            }
        };
        ctx.renderer.set_shadow_center(shadow_center);
        let light = evaluated
            .iter()
            .find_map(|part| part.item.components.light.map(|light| (part.matrix, light)));
        if let Some((matrix, light)) = light {
            ctx.renderer.set_directional_light(
                matrix.transform_vector3(Vec3::NEG_Z),
                viewport::linear(light.color),
                light.intensity * SUN_GAIN,
            );
        } else {
            ctx.renderer.set_directional_light(
                Vec3::new(-0.35, -0.8, -0.55),
                Color::WHITE,
                2.5 * SUN_GAIN,
            );
        }

        let mut lights: Vec<_> = evaluated
            .iter()
            .filter_map(|part| {
                let light = part.item.components.point_light?;
                Some(PointLight3D {
                    position: part.matrix.transform_point3(Vec3::ZERO),
                    color: viewport::linear(light.color),
                    intensity: light.intensity,
                    range: light.range,
                    shadows: light.shadows,
                })
            })
            .collect();
        // When a scene exceeds the light budget, keep the lights nearest the view.
        let focus = if self.playing || self.shot_preview.is_some() {
            camera.position
        } else {
            self.target
        };
        self.lights = lighting::select(&mut lights, &camera, focus);
        self.animations.stats = Default::default();
        ctx.renderer.set_point_lights3d(&lights);
        ctx.renderer.set_wind_time(self.time);
        let mut falls: Vec<_> = evaluated
            .iter()
            .filter_map(simulation::waterfall::Waterfall::from_part)
            .collect();
        falls.sort_unstable_by(|a, b| {
            a.foot
                .distance_squared(camera.position)
                .total_cmp(&b.foot.distance_squared(camera.position))
        });
        falls.truncate(aurora_engine::MAX_WATER_IMPACTS);
        ctx.renderer.set_water_impacts(
            falls
                .iter()
                .map(|fall| (fall.foot, fall.width, fall.outflow, fall.strength)),
        );
        apply_environment(ctx.renderer, scene.environment);

        let animation_step = if self.play.stage == Stage::Running {
            ctx.time.delta.min(0.1)
        } else {
            0.0
        };
        let show_overlays =
            self.authoring && !self.playing && self.overlays && self.shot_preview.is_none();
        if show_overlays {
            self.viewport.draw_grid(ctx.renderer);
        }
        self.viewport.detail.begin(
            &camera,
            rendered.height,
            self.editor.project().adaptive_detail,
            (scene.id, self.editor.revision(), self.playing),
        );
        for part in &evaluated {
            if let Some(id) = part.item.components.model {
                let key = (part.owner, part.item.id);
                let preview = self
                    .clip_preview
                    .filter(|(owner, _, _)| {
                        !self.playing
                            && Some(*owner) == self.editor.selected()
                            && key == (*owner, *owner)
                    })
                    .map(|(_, clip, seconds)| aurora_engine::gltf_rig::ClipTime { clip, seconds });
                let posed = part
                    .item
                    .components
                    .animator
                    .as_ref()
                    .filter(|_| self.playing || preview.is_some())
                    .and_then(|animator| {
                        let gait = simulation.map_or(simulation::Gait::Idle, |sim| sim.gait(key));
                        self.animations.pose(
                            ctx.renderer,
                            &self.models,
                            key,
                            id,
                            animator,
                            gait,
                            animation_step,
                            preview,
                        )
                    });
                let draws = self.models.get(id).map_or(&[][..], |model| &model.draws);
                for (at, draw) in draws.iter().enumerate() {
                    ctx.renderer.draw_mesh3d(MeshDraw3D {
                        mesh: posed.map_or(draw.mesh, |(_, meshes)| meshes[at]),
                        transform: part.matrix,
                        material: draw.material,
                        maps: draw.maps,
                        surface: 0,
                        casts_shadow: true,
                    });
                }
            }
            if let Some(mesh) = part.item.components.mesh {
                let color = viewport::linear(mesh.color);
                let material = Material3D {
                    base_color: color,
                    roughness: mesh.roughness,
                    metallic: mesh.metallic,
                    emissive: Color::rgb(
                        color.r * mesh.emission,
                        color.g * mesh.emission,
                        color.b * mesh.emission,
                    ),
                };
                self.viewport
                    .draw_mesh(ctx.renderer, part, mesh.shape, material, mesh.surface);
            }
            let preview = self
                .sculpting
                .as_ref()
                .filter(|sculpting| sculpting.id == part.owner)
                .map(|sculpting| &sculpting.terrain);
            let terrain = preview.or(part.item.components.terrain.as_ref());
            self.land.draw(ctx.renderer, part, terrain);
        }
        // Still scenes show a settled moment instead of an empty emitter.
        let seconds = if self.time > 0.0 { self.time } else { 60.0 };
        let mut budget = MAX_SCENE_PARTICLES;
        for fall in &falls {
            budget -= self
                .viewport
                .draw_splash(ctx.renderer, fall, seconds, budget);
        }
        for part in &evaluated {
            if let Some(particles) = part.item.components.particles {
                budget -= self.viewport.draw_particles(
                    ctx.renderer,
                    part.matrix,
                    particles,
                    seconds,
                    budget,
                );
            }
        }
        self.animations.sweep(ctx.renderer);
        self.land.sweep(ctx.renderer);
        let emitters: Vec<_> = evaluated
            .iter()
            .filter_map(|part| {
                let sound = part.item.components.sound?;
                let id = u64::from(part.owner) << 32 | u64::from(part.item.id);
                Some((id, part.matrix.w_axis.truncate(), sound))
            })
            .collect();
        self.handles = [None; 3];
        if show_overlays {
            let vp = camera.view_projection();
            for part in evaluated
                .iter()
                .filter(|part| viewport::has_marker(part.item))
            {
                let components = &part.item.components;
                let color = components
                    .point_light
                    .map(|light| light.color)
                    .or(components.light.map(|light| light.color))
                    .or(components.particles.map(|particles| particles.color))
                    .map_or(Color::rgb(0.62, 0.73, 0.86), viewport::linear);
                let position = part.matrix.transform_point3(Vec3::ZERO);
                self.viewport
                    .draw_marker(ctx.renderer, vp, size, position, color);
            }
            if let Some(bots) = self.bots.as_ref().filter(|bots| bots.visible) {
                bots.draw(&self.viewport, ctx.renderer, vp, size);
            }
            self.draw_brush(ctx.renderer, camera.view_projection(), size);
            let selected = self.editor.selected().and_then(|id| scene.entity(id));
            // The brush needs the ground, not the handles in front of it.
            if let Some(item) = selected.filter(|_| self.brush_target().is_none()) {
                let matrix = world[&item.id];
                let vp = camera.view_projection();
                if let Some(mesh) = item.components.mesh {
                    self.viewport
                        .draw_outline(ctx.renderer, vp, size, matrix, mesh.shape);
                }
                if item.components.trigger.is_some() && item.components.mesh.is_none() {
                    let half = Vec3::splat(0.5);
                    self.viewport
                        .draw_bounds(ctx.renderer, vp, size, matrix, -half, half);
                }
                if let Some(player) = item.components.player {
                    let half = Vec3::new(0.2, 0.5, 0.2) * player.height;
                    let at = Mat4::from_translation(matrix.transform_point3(Vec3::ZERO));
                    self.viewport
                        .draw_bounds(ctx.renderer, vp, size, at, -half, half);
                }
                if let Some(model) = item.components.model.and_then(|id| self.models.get(id)) {
                    self.viewport.draw_bounds(
                        ctx.renderer,
                        vp,
                        size,
                        matrix,
                        model.bounds.0,
                        model.bounds.1,
                    );
                }
                self.handles = self
                    .viewport
                    .draw_gizmo(ctx.renderer, vp, size, matrix, self.gizmo);
            }
        }

        let forward = (camera.target - camera.position).normalize_or(Vec3::NEG_Z);
        let volume = ctx
            .audio
            .mixer()
            .effective_volume(aurora_engine::AudioChannel::Master);
        self.sync_sounds(camera.position, forward, &emitters, volume);
        if self.playing {
            self.draw_hud(ctx.renderer, size, ctx.input, camera.view_projection());
        }

        #[cfg(target_arch = "wasm32")]
        self.publish_document();
    }

    fn agent_state(&self) -> Option<Value> {
        let clips = self.selected_rig().map(|rig| {
            rig.clips
                .iter()
                .map(|c| (&c.name, c.seconds))
                .collect::<Vec<_>>()
        });
        Some(
            json!({ "revision": self.editor.revision(), "scene": self.editor.scene().id,
                "selection": self.editor.selected(), "playing": self.playing, "gizmo": self.gizmo,
                "can_undo": self.editor.can_undo(), "can_redo": self.editor.can_redo(),
                "clips": clips, "clip_preview": self.clip_preview,
                "shot_preview": self.shot_preview, "dragging": self.drag.is_some(), "time": self.time, "error": self.error,
                "detail": self.viewport.detail.stats, "lights":self.lights, "poses":self.animations.stats,
                "objects": self.editor.scene().entities.len(), "handles": self.handles,
                "surface": self.surface, "rendered": self.rendered, "ray_shadows_active": self.rays_active,
                "spatial_antialiasing_active": self.antialiasing_active,
                "overlays": self.overlays, "agent": self.agent, "play": self.play_state(),
                "bots": self.bots.as_ref().map(bots::Bots::report),
                "snapping": self.snapping, "brush": self.brush, "profiling": self.profiling,
                "view_target": self.target.to_array(), "view_angles": [self.yaw,self.pitch], "view_distance":self.distance,
            }),
        )
    }

    fn on_agent_command(&mut self, action: &str, args: &Value) -> Option<Value> {
        // Agents share the viewport with a person, so each request carries an
        // ID and reports its own outcome instead of the latest status text.
        if action == "agent" {
            let before = self.editor.project().next_id;
            let inner = args["action"].as_str().unwrap_or_default();
            // The caller has already been told that an expired request failed.
            let expired = args["expires"].as_f64().is_some_and(|at| now_ms() > at);
            let error = if expired {
                Some("The request expired before the viewport could run it".to_owned())
            } else {
                self.command(inner, &args["args"]).err()
            };
            if inner != "noop" {
                self.error.clone_from(&error);
            }
            let after = self.editor.project().next_id;
            self.agent = json!({ "id": args["id"], "error": error,
                "created": (before..after).collect::<Vec<Id>>() });
            return Some(self.agent.clone());
        }
        self.error = self.command(action, args).err();
        Some(json!({ "error": self.error }))
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    let editor = web_sys::window()
        .and_then(|window| window.location().search().ok())
        .is_some_and(|query| query == "?editor=1");
    let project = if editor {
        Project::parse(EXAMPLE).expect("valid example")
    } else {
        Project::blank()
    };
    run(Player::new(project, editor));
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    use std::{io::Read, path::PathBuf};
    fn load(path: Option<PathBuf>, verify: bool) -> Result<Project, String> {
        if verify && path.is_none() {
            let mut source = String::new();
            std::io::stdin()
                .take((aurora_project::MAX_FILE_BYTES + 1) as u64)
                .read_to_string(&mut source)
                .map_err(|error| error.to_string())?;
            return Project::parse(&source);
        }
        let path = path.or_else(|| {
            let executable = std::env::current_exe().ok()?;
            let directory = executable.parent()?;
            [
                directory.join("scene.json"),
                directory.join("../Resources/scene.json"),
            ]
            .into_iter()
            .find(|path| path.is_file())
        });
        let Some(path) = path else {
            return Project::parse(EXAMPLE);
        };
        let file =
            std::fs::File::open(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        let mut text = String::new();
        file.take((aurora_project::MAX_FILE_BYTES + 1) as u64)
            .read_to_string(&mut text)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Project::parse(&text)
    }

    let mut args = std::env::args_os().skip(1);
    let first = args.next();
    let verify = first.as_ref().is_some_and(|arg| arg == "--verify");
    let path = if verify {
        args.next().map(PathBuf::from)
    } else {
        first.map(PathBuf::from)
    };
    match load(path, verify).and_then(|project| {
        models::validate_project(&project)?;
        Ok(project)
    }) {
        Ok(project) if verify => {
            println!(
                "{}",
                json!({"project": project.name, "scenes": project.scenes.len(), "startup": project.startup})
            );
            std::process::ExitCode::SUCCESS
        }
        Ok(project) => {
            run(Player::new(project, false));
            std::process::ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("Aurora scene: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod snap_tests {
    use super::*;

    #[test]
    fn look_rotation_points_forward_along_the_direction() {
        for direction in [
            Vec3::new(1.0, -0.4, 0.3),
            Vec3::new(-0.2, 0.7, 0.9),
            Vec3::NEG_Y,
            Vec3::Z,
        ] {
            let transform = Transform {
                rotation: look_rotation(direction),
                ..Transform::default()
            };
            let forward = transform.matrix().transform_vector3(Vec3::NEG_Z);
            assert!(forward.distance(direction.normalize()) < 1e-4);
        }
    }

    #[test]
    fn agent_requests_report_their_own_outcome_and_created_ids() {
        let mut player = Player::new(Project::blank(), true);
        let request = |id: u32, action: &str, args: Value| json!({ "id": id, "action": action, "args": args });
        player.on_agent_command(
            "agent",
            &request(
                1,
                "edit",
                json!({"op":"add_tree","parent":null,"nodes":[{"name":"A","children":[{"name":"B"}]}]}),
            ),
        );
        assert_eq!(player.agent, json!({"id":1,"error":null,"created":[2,3]}));
        player.on_agent_command("agent", &request(2, "edit", json!({"op":"remove","id":99})));
        assert!(player.agent["error"].is_string());
        assert_eq!(player.agent["created"], json!([]));
        let late = json!({"id": 9, "action": "blank", "args": null, "expires": 1.0});
        player.on_agent_command("agent", &late);
        assert!(player.agent["error"].as_str().unwrap().contains("expired"));
        assert_eq!(player.editor.scene().entities.len(), 2);
        player.on_agent_command("agent", &request(3, "play", json!(true)));
        player.on_agent_command("agent", &request(4, "play", json!(true)));
        assert!(player.playing);
    }

    #[test]
    fn queued_input_recognizes_a_player_inside_a_linked_prefab() {
        let mut project = Project::blank();
        let mut hero = aurora_project::Entity::new(3, "Hero".into());
        hero.components.player = Some(Default::default());
        project.prefabs.push(Scene {
            id: 2,
            name: "Character".into(),
            entities: vec![hero],
            environment: None,
            intro_seconds: None,
        });
        let mut instance = aurora_project::Entity::new(4, "Spawn".into());
        instance.prefab = Some(2);
        project.scenes[0].entities.push(instance);
        project.next_id = 5;
        let exported = Player::new(project.clone(), false);
        assert_eq!(exported.play.stage, Stage::Title);
        let mut player = Player::new(project, true);
        player.command("play", &json!(true)).unwrap();
        player.command("drive", &json!([{"seconds": 1}])).unwrap();
    }

    #[test]
    fn queued_input_plays_through_goals_into_the_next_scene_and_back() {
        let mut project = Project::blank();
        project.scenes.push(aurora_project::Scene {
            id: 2,
            name: "Next".into(),
            entities: Vec::new(),
            environment: None,
            intro_seconds: None,
        });
        project.next_id = 3;
        let mut player = Player::new(project, true);
        player
            .command(
                "edit",
                &json!({"op":"add_tree","parent":null,"nodes":[
                    {"name":"Floor","transform":{"position":[0,-0.5,0],"rotation":[0,0,0],"scale":[30,1,30]},
                     "components":{"mesh":{"shape":"cube","color":[1,1,1],"roughness":1,"metallic":0,"emission":0}}},
                    {"name":"Hero","transform":{"position":[0,1,0],"rotation":[0,0,0],"scale":[1,1,1]},"components":{"player":{}}},
                    {"name":"Gem","transform":{"position":[0,1,-2],"rotation":[0,0,0],"scale":[1,1,1]},
                     "components":{"trigger":{"action":"collect","points":3}}},
                    {"name":"Exit","transform":{"position":[0,1,-5],"rotation":[0,0,0],"scale":[1,1,1]},
                     "components":{"trigger":{"action":"goal","scene":2}}}]}),
            )
            .unwrap();
        let input = Input::default();
        let steps = json!([{"walk":[0,1],"seconds":2}]);
        assert!(player.command("drive", &steps).is_err(), "not playing yet");
        player.command("play", &json!(true)).unwrap();
        player.command("drive", &steps).unwrap();
        for _ in 0..120 {
            if player.play.simulation.is_none() {
                player.prepare_simulation();
            }
            player.advance(&input, 1.0 / 60.0);
        }
        assert_eq!(player.play_state().unwrap()["scene"], 2);
        assert_eq!(player.play.score(), 3);
        assert_eq!(player.editor.scene().id, 1, "the edited scene is untouched");
        player.command("play", &json!(false)).unwrap();
        assert!(player.play_state().is_none() && player.play.scene.is_none());
    }

    #[test]
    fn snaps_displacements_without_shifting_an_off_grid_origin() {
        let snapped = Snapping {
            enabled: true,
            ..Snapping::default()
        };
        assert_eq!(snapped.delta(Gizmo::Move, 0.12), 0.0);
        assert_eq!(snapped.delta(Gizmo::Move, -0.76), -1.0);
        assert_eq!(snapped.delta(Gizmo::Rotate, 17.0), 15.0);
        assert!((snapped.delta(Gizmo::Scale, 0.27) - 0.3).abs() < 1e-6);
        assert_eq!(Snapping::default().delta(Gizmo::Move, 0.12), 0.12);
        assert!(Snapping {
            movement: f32::NAN,
            ..snapped
        }
        .validate()
        .is_err());
        assert!(Snapping {
            rotation: 0.,
            ..snapped
        }
        .validate()
        .is_err());
    }
}
