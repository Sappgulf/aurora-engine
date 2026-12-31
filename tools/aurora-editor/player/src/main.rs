//! Runs authored Aurora scenes on native and WebGPU. The editor uses this
//! same player with an authoring session and input overlays enabled.
mod models;
mod simulation;
mod viewport;

use aurora_engine::{
    run, Camera3D, Color, FrameCtx, Game, Input, Material3D, PadButton, PointLight3D, Renderer,
};
use aurora_project::{
    Camera, Command, Components, Editor, Environment, Evaluated, Id, NodeSpec, Project, Scene,
    Transform,
};
use glam::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3};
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
}

impl Default for Snapping {
    fn default() -> Self {
        Self {
            enabled: false,
            movement: 0.5,
            rotation: 15.0,
            scaling: 0.1,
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

/// Input an agent queued for the player, held for `seconds`.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Drive {
    /// Right and forward, each -1..=1.
    walk: [f32; 2],
    jump: bool,
    /// Degrees turned over the whole step. Positive turns right and looks up.
    turn: [f32; 2],
    seconds: f32,
}

/// Everything that exists only while playing.
#[derive(Default)]
struct Play {
    simulation: Option<Simulation>,
    /// Scene reached through a goal, when it is not the edited one.
    scene: Option<Id>,
    /// Points from scenes already finished.
    banked: u32,
    script: VecDeque<Drive>,
    toast: Option<(String, f32)>,
    finished: Option<String>,
    seconds: f32,
}

impl Play {
    fn score(&self) -> u32 {
        self.banked
            .saturating_add(self.simulation.as_ref().map_or(0, |sim| sim.points))
    }
}

/// The scene on screen: the edited one, unless Play has moved on.
fn shown_scene(editor: &Editor, play: Option<Id>) -> &Scene {
    play.and_then(|id| editor.project().scene(id))
        .unwrap_or_else(|| editor.scene())
}

const MAX_SCENE_PARTICLES: usize = 1500;
/// Half the width of the shadowed region around the view.
const SHADOW_EXTENT: f32 = 16.0;
const TOAST_SECONDS: f32 = 2.5;

struct Player {
    editor: Editor,
    authoring: bool,
    playing: bool,
    time: f32,
    yaw: f32,
    pitch: f32,
    distance: f32,
    target: Vec3,
    orbit_override: bool,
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
    /// Outcome of the latest correlated agent request.
    agent: Value,
    #[cfg(target_arch = "wasm32")]
    published_revision: Option<u64>,
}

impl Player {
    fn new(project: Project, authoring: bool) -> Self {
        let mut editor = Editor::new(project).expect("project validated");
        if authoring {
            let selected = editor.scene().entities.first().map(|item| item.id);
            editor.select(selected).expect("selection from scene");
        }
        Self {
            editor,
            authoring,
            playing: !authoring,
            time: 0.0,
            yaw: 0.60,
            pitch: 0.40,
            distance: 12.6,
            target: Vec3::new(0.0, 1.48, 0.0),
            orbit_override: false,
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
            agent: Value::Null,
            #[cfg(target_arch = "wasm32")]
            published_revision: None,
        }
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
        if self.playing && !self.orbit_override {
            if let Some((matrix, component)) = evaluated.iter().find_map(|part| {
                part.item
                    .components
                    .camera
                    .map(|component| (part.matrix, component))
            }) {
                camera.position = matrix.transform_point3(Vec3::ZERO);
                camera.target = camera.position + matrix.transform_vector3(Vec3::NEG_Z).normalize();
                camera.up = matrix.transform_vector3(Vec3::Y).normalize();
                camera.vertical_fov_radians = component.fov.to_radians();
            }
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
                    "playground" => Project::parse(PLAYGROUND)?,
                    _ => Project::blank(),
                };
                models::validate_project(&project)?;
                self.editor.open(project)?;
                self.model_revision = None;
                self.reset_play();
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
            "restart" if self.playing => {
                self.reset_play();
                return Ok(());
            }
            "noop" => return Ok(()),
            _ if !self.authoring || self.playing => {
                return Err("Stop play mode before editing".into())
            }
            _ => {}
        }
        self.drag = None;
        match action {
            "import" => {
                let name = args["name"].as_str().ok_or("Model name is missing")?;
                let data = args["data"].as_str().ok_or("Model data is missing")?;
                models::validate(data)?;
                self.editor.import_model(name.to_owned(), data.into())?;
                self.frame_import = true;
                Ok(())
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

    fn queue_drive(&mut self, args: &Value) -> Result<(), String> {
        let steps: Vec<Drive> =
            serde_json::from_value(args.clone()).map_err(|error| error.to_string())?;
        if !self.playing {
            return Err("Start Play first".into());
        }
        let has_player = shown_scene(&self.editor, self.play.scene)
            .entities
            .iter()
            .any(|item| item.components.player.is_some());
        if !has_player {
            return Err("The scene has no object with a player component".into());
        }
        let valid = steps.len() <= 64
            && steps.iter().all(|step| {
                (0.0..=20.0).contains(&step.seconds)
                    && step.walk.iter().all(|v| (-1.0..=1.0).contains(v))
                    && step.turn.iter().all(|v| (-720.0..=720.0).contains(v))
            })
            && steps.iter().map(|step| step.seconds).sum::<f32>() <= 30.0;
        if !valid {
            return Err("Input is out of range: up to 64 steps and 30 seconds in total".into());
        }
        self.play.script = steps.into();
        Ok(())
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
            let mut min = Vec3::splat(f32::INFINITY);
            let mut max = Vec3::splat(f32::NEG_INFINITY);
            for part in self
                .editor
                .project()
                .evaluate(self.editor.scene(), &world, 0.0)
                .into_iter()
                .filter(|part| subtree.contains(&part.owner))
            {
                let bounds = part
                    .item
                    .components
                    .model
                    .and_then(|id| self.models.get(id))
                    .map(|model| model.bounds)
                    .or_else(|| {
                        part.item
                            .components
                            .mesh
                            .map(|mesh| viewport::shape_bounds(mesh.shape))
                    });
                if let Some((lo, hi)) = bounds {
                    for x in [lo.x, hi.x] {
                        for y in [lo.y, hi.y] {
                            for z in [lo.z, hi.z] {
                                let point = part.matrix.transform_point3(Vec3::new(x, y, z));
                                min = min.min(point);
                                max = max.max(point);
                            }
                        }
                    }
                }
            }
            if min.is_finite() && max.is_finite() {
                self.target = (min + max) * 0.5;
                self.distance = (max - min).length().mul_add(1.65, 0.8).clamp(1.0, 75.0);
            }
        }
    }

    fn reset_play(&mut self) {
        self.time = 0.0;
        self.drag = None;
        self.orbit_override = false;
        self.play = Play::default();
    }

    /// What the person, or an agent's queued input, asks of the player.
    fn controls(&mut self, input: &Input, dt: f32) -> Controls {
        if let Some(step) = self.play.script.front_mut() {
            let share = (dt / step.seconds.max(dt)).min(1.0);
            let controls = Controls {
                walk: Vec2::from(step.walk),
                jump: std::mem::take(&mut step.jump),
            };
            // `turn` and `seconds` shrink together, so the rate stays constant.
            let turn = Vec2::from(step.turn) * share;
            step.turn = (Vec2::from(step.turn) - turn).to_array();
            step.seconds -= dt;
            if step.seconds <= dt * 0.5 {
                self.play.script.pop_front();
            }
            if let Some(simulation) = &mut self.play.simulation {
                simulation.look(-turn.x.to_radians(), -turn.y.to_radians());
            }
            return controls;
        }
        let held =
            |keys: [KeyCode; 2]| f32::from(u8::from(keys.iter().any(|&k| input.key_down(k))));
        let mut walk = Vec2::new(
            held([KeyCode::KeyD, KeyCode::ArrowRight]) - held([KeyCode::KeyA, KeyCode::ArrowLeft]),
            held([KeyCode::KeyW, KeyCode::ArrowUp]) - held([KeyCode::KeyS, KeyCode::ArrowDown]),
        );
        let mut jump = input.key_pressed(KeyCode::Space);
        let mut turn = held([KeyCode::KeyQ; 2]) - held([KeyCode::KeyE; 2]);
        let mut tilt = 0.0;
        if let Some(pad) = input.first_pad() {
            walk += input.pad_left_stick(pad);
            jump |= input.pad_button_pressed(pad, PadButton::South);
            let look = input.pad_right_stick(pad);
            turn -= look.x;
            tilt -= look.y;
        }
        if input.control_down() {
            walk = Vec2::ZERO;
        }
        if let Some(simulation) = &mut self.play.simulation {
            simulation.look(turn * 2.4 * dt, tilt * 1.8 * dt);
        }
        Controls { walk, jump }
    }

    fn advance(&mut self, input: &Input, dt: f32) {
        self.play.seconds += dt;
        let controls = self.controls(input, dt);
        let scene = shown_scene(&self.editor, self.play.scene);
        let world = scene.world_transforms(self.time, None);
        let parts = self.editor.project().evaluate(scene, &world, self.time);
        let Some(simulation) = &mut self.play.simulation else {
            return;
        };
        simulation.step(dt, &parts, controls);
        if let Some(message) = simulation.message.take() {
            self.play.toast = Some((message, TOAST_SECONDS));
        }
        if let Some((_, left)) = &mut self.play.toast {
            *left -= dt;
            if *left <= 0.0 {
                self.play.toast = None;
            }
        }
        if self.play.finished.is_some() {
            return;
        }
        let Some(goal) = simulation.goal.take() else {
            return;
        };
        let next = goal
            .scene
            .filter(|&id| self.editor.project().scene(id).is_some());
        if let Some(next) = next {
            let banked = self.play.score();
            self.time = 0.0;
            self.play = Play {
                scene: Some(next),
                banked,
                toast: (!goal.message.is_empty()).then_some((goal.message, TOAST_SECONDS)),
                ..Play::default()
            };
        } else {
            self.play.finished = Some(if goal.message.is_empty() {
                "Finished".to_owned()
            } else {
                goal.message
            });
        }
    }

    /// What happened so far in Play, for the editor and for agents.
    fn play_state(&self) -> Option<Value> {
        let simulation = self.play.simulation.as_ref().filter(|_| self.playing)?;
        let player = simulation.player().map(|(position, grounded)| {
            json!({ "position": position.to_array(), "grounded": grounded,
                "yaw": -simulation.yaw.to_degrees() })
        });
        Some(json!({
            "scene": shown_scene(&self.editor, self.play.scene).id,
            "seconds": self.play.seconds, "score": self.play.score(),
            "collected": simulation.collected(), "collectibles": simulation.collectibles,
            "message": self.play.toast.as_ref().map(|(message, _)| message),
            "finished": self.play.finished, "player": player,
            "dynamic_bodies": simulation.dynamic_bodies(), "driving": !self.play.script.is_empty(),
        }))
    }

    fn draw_hud(&self, renderer: &mut Renderer, size: Vec2) {
        let Some(simulation) = self.play.simulation.as_ref().filter(|s| s.has_player()) else {
            return;
        };
        let pixel = if size.x < 700.0 { 2.0 } else { 3.0 };
        let plain = Color::rgb(0.9, 0.93, 0.96);
        let accent = Color::rgb(1.0, 0.82, 0.42);
        let row = |line: f32| Vec2::new(size.x * 0.5, pixel * 15.0 * line);
        if simulation.collectibles > 0 || self.play.score() > 0 {
            let text = format!(
                "SCORE {}   {}/{}",
                self.play.score(),
                simulation.collected(),
                simulation.collectibles
            );
            self.viewport
                .draw_text(renderer, &text, row(1.0), pixel, plain);
        }
        let middle = Vec2::new(size.x * 0.5, size.y * 0.3);
        if let Some(message) = &self.play.finished {
            self.viewport
                .draw_text(renderer, message, middle, pixel * 1.5, accent);
            let below = middle + Vec2::Y * pixel * 24.0;
            self.viewport
                .draw_text(renderer, "PRESS R TO RESTART", below, pixel * 0.67, plain);
        } else if let Some((message, _)) = &self.play.toast {
            self.viewport
                .draw_text(renderer, message, middle, pixel, accent);
        }
        if self.play.seconds < 7.0 && self.play.scene.is_none() && self.play.finished.is_none() {
            let bottom = Vec2::new(size.x * 0.5, size.y - pixel * 12.0);
            let hint = "WASD MOVE   SPACE JUMP   DRAG OR Q/E LOOK";
            self.viewport
                .draw_text(renderer, hint, bottom, pixel * 0.67, plain);
        }
    }

    fn update_input(&mut self, ctx: &FrameCtx<'_>) {
        let input = ctx.input;
        let size = ctx.renderer.camera.viewport();
        let pointer = input.mouse_position;
        if self.playing {
            if input.key_pressed(KeyCode::KeyR) && !input.control_down() {
                self.reset_play();
                return;
            }
            if let Some(simulation) = self.play.simulation.as_mut().filter(|s| s.has_player()) {
                // The player's own camera replaces orbiting.
                if input.mouse_down(MouseButton::Left) || input.mouse_down(MouseButton::Right) {
                    simulation.look(-input.mouse_delta.x * 0.005, input.mouse_delta.y * 0.005);
                }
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
                let picked = viewport::pick(
                    vp,
                    size,
                    &evaluated,
                    pointer,
                    |id, origin, displacement| {
                        self.models
                            .get(id)
                            .and_then(|model| model.picker.hit(origin, displacement))
                    },
                    |shape, origin, displacement| {
                        self.viewport.shape_hit(shape, origin, displacement)
                    },
                );
                let _ = self.editor.select(picked);
            }
        }

        if let Some(drag) = &mut self.drag {
            let mut transform = drag.original;
            let step = (pointer - drag.start).dot(drag.handle.screen_axis);
            let axis = drag.handle.axis;
            match self.gizmo {
                Gizmo::Move => {
                    let delta = drag.parent_inverse.transform_vector3(
                        drag.handle.world_axis
                            * self
                                .snapping
                                .delta(Gizmo::Move, step / drag.handle.pixels_per_unit),
                    );
                    transform.position = (Vec3::from(transform.position) + delta).to_array();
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
    let background = environment.map_or(Color::rgb(0.105, 0.114, 0.128), |look| {
        viewport::linear(look.background)
    });
    let horizon = viewport::linear(look.horizon);
    renderer.set_clear_color(background);
    let mut sky = renderer.sky_settings();
    sky.enabled = look.sky;
    sky.zenith = [background.r, background.g, background.b];
    sky.horizon = [horizon.r, horizon.g, horizon.b];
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
}

impl Game for Player {
    fn name(&self) -> &str {
        "Aurora Scene Player"
    }

    fn on_start(&mut self, renderer: &mut Renderer) {
        self.viewport = Viewport::new(renderer);
        let mut shadow = renderer.shadow_settings();
        shadow.extent = SHADOW_EXTENT;
        renderer.set_shadow_settings(shadow);
        apply_environment(renderer, None);
        renderer.post_fx.chromatic = 0.0;
        renderer.post_fx.vignette = 0.18;
    }

    fn on_fixed_update(&mut self, ctx: &mut FrameCtx<'_>) {
        if self.playing && !ctx.profile.accessibility.reduced_motion {
            self.time += ctx.time.fixed_dt;
        }
        if self.playing && self.play.simulation.is_some() {
            self.advance(ctx.input, ctx.time.fixed_dt);
        }
    }

    fn continuous_redraw(&self) -> bool {
        self.playing || self.drag.is_some() || self.profiling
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
        }
        if std::mem::take(&mut self.frame_import) {
            self.focus();
        }
        self.update_input(ctx);
        let shown = self.play.scene.filter(|_| self.playing);
        if self.playing && self.play.simulation.is_none() {
            let scene = shown_scene(&self.editor, shown);
            let world = scene.world_transforms(self.time, None);
            let parts = self.editor.project().evaluate(scene, &world, self.time);
            self.play.simulation = Some(Simulation::new(&parts, |id| self.models.triangles(id)));
        }
        let scene = shown_scene(&self.editor, shown);
        let world = scene.world_transforms(
            self.time,
            self.drag.as_ref().map(|drag| (drag.id, drag.preview)),
        );
        let size = ctx.renderer.camera.viewport();
        let physical = ctx.renderer.size();
        self.surface = [physical.width, physical.height];
        ctx.renderer
            .set_render_scale(self.editor.project().render_scale);
        let rendered = ctx.renderer.scene_size();
        self.rendered = [rendered.width, rendered.height];
        self.rays_active = ctx.renderer.stats().ray_shadows_active;
        ctx.renderer
            .set_ray_traced_shadows(self.editor.project().ray_traced_shadows);
        ctx.renderer
            .set_spatial_antialiasing(self.editor.project().spatial_antialiasing);
        self.antialiasing_active = ctx.renderer.spatial_antialiasing();
        let mut evaluated = self.editor.project().evaluate(scene, &world, self.time);
        let simulation = self.play.simulation.as_ref().filter(|_| self.playing);
        if let Some(simulation) = simulation {
            simulation.apply(&mut evaluated, ctx.time.alpha);
        }
        let mut camera = self.camera(size, &evaluated);
        if let Some((eye, forward)) = simulation.and_then(|sim| sim.view(ctx.time.alpha)) {
            camera.position = eye;
            camera.target = eye + forward;
            camera.up = Vec3::Y;
            camera.vertical_fov_radians = 60.0_f32.to_radians();
        }
        ctx.renderer.set_camera3d(&camera);
        // Shadows follow what is being looked at instead of the world origin.
        let player = simulation.and_then(|simulation| simulation.player());
        let shadow_center = match player {
            Some((position, _)) => position,
            None if !self.playing || self.orbit_override => self.target,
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
                light.intensity,
            );
        } else {
            ctx.renderer
                .set_directional_light(Vec3::new(-0.35, -0.8, -0.55), Color::WHITE, 2.5);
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
                })
            })
            .collect();
        // When a scene exceeds the light budget, keep the lights nearest the view.
        let focus = if self.playing {
            camera.position
        } else {
            self.target
        };
        lights.sort_by(|a, b| {
            a.position
                .distance_squared(focus)
                .total_cmp(&b.position.distance_squared(focus))
        });
        ctx.renderer.set_point_lights3d(&lights);
        apply_environment(ctx.renderer, scene.environment);

        let show_overlays = self.authoring && !self.playing && self.overlays;
        if show_overlays {
            self.viewport.draw_grid(ctx.renderer);
        }
        for part in &evaluated {
            if let Some(model) = part
                .item
                .components
                .model
                .and_then(|id| self.models.get(id))
            {
                for draw in &model.draws {
                    ctx.renderer.queue_textured_mesh3d(
                        draw.mesh,
                        part.matrix,
                        draw.material,
                        draw.texture,
                    );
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
                    .draw_mesh(ctx.renderer, mesh.shape, part.matrix, material);
            }
        }
        // Still scenes show a settled moment instead of an empty emitter.
        let seconds = if self.time > 0.0 { self.time } else { 60.0 };
        let mut budget = MAX_SCENE_PARTICLES;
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
        if self.playing {
            self.draw_hud(ctx.renderer, size);
        }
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
            if let Some(item) = self.editor.selected().and_then(|id| scene.entity(id)) {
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

        #[cfg(target_arch = "wasm32")]
        self.publish_document();
    }

    fn agent_state(&self) -> Option<Value> {
        Some(
            json!({ "revision": self.editor.revision(), "scene": self.editor.scene().id,
                "selection": self.editor.selected(), "playing": self.playing, "gizmo": self.gizmo,
                "can_undo": self.editor.can_undo(), "can_redo": self.editor.can_redo(),
                "dragging": self.drag.is_some(), "time": self.time, "error": self.error,
                "objects": self.editor.scene().entities.len(), "handles": self.handles,
                "surface": self.surface, "rendered": self.rendered, "ray_shadows_active": self.rays_active,
                "spatial_antialiasing_active": self.antialiasing_active,
                "overlays": self.overlays, "agent": self.agent, "play": self.play_state(),
                "snapping": self.snapping, "profiling": self.profiling,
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
    fn queued_input_plays_through_goals_into_the_next_scene_and_back() {
        let mut project = Project::blank();
        project.scenes.push(aurora_project::Scene {
            id: 2,
            name: "Next".into(),
            entities: Vec::new(),
            environment: None,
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
                let scene = shown_scene(&player.editor, player.play.scene);
                let world = scene.world_transforms(0.0, None);
                let parts = player.editor.project().evaluate(scene, &world, 0.0);
                player.play.simulation = Some(Simulation::new(&parts, |_| None));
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
