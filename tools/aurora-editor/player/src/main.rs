//! Runs authored Aurora scenes on native and WebGPU. The editor uses this
//! same player with an authoring session and input overlays enabled.
mod viewport;

use aurora_engine::{run, Camera3D, Color, FrameCtx, Game, Material3D, Renderer};
use aurora_project::{Command, Editor, Id, Project, Transform};
use glam::{Mat4, Vec2, Vec3};
use serde_json::{json, Value};
use viewport::{Gizmo, Handle, Viewport};
use winit::{
    event::{MouseButton, WindowEvent},
    keyboard::KeyCode,
};

const EXAMPLE: &str = include_str!("../signal-station.json");

struct Drag {
    handle: Handle,
    start: Vec2,
    original: Transform,
    preview: Transform,
    id: Id,
    parent_inverse: Mat4,
}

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
            #[cfg(target_arch = "wasm32")]
            published_revision: None,
        }
    }

    fn camera(&self, size: Vec2, world: &std::collections::BTreeMap<Id, Mat4>) -> Camera3D {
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
            if let Some((entity, component)) = self
                .editor
                .scene()
                .entities
                .iter()
                .find_map(|item| item.components.camera.map(|component| (item, component)))
            {
                let matrix = world[&entity.id];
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
            "load" | "sample" | "blank" => {
                if !self.authoring && action != "load" {
                    return Err("This is a scene player".into());
                }
                let project = match action {
                    "load" => Project::parse(args.as_str().ok_or("Project text is missing")?)?,
                    "sample" => Project::parse(EXAMPLE)?,
                    _ => Project::blank(),
                };
                self.editor.open(project)?;
                self.reset_play();
                if self.authoring {
                    let first = self.editor.scene().entities.first().map(|entity| entity.id);
                    self.editor.select(first)?;
                }
                return Ok(());
            }
            "play" if self.authoring => {
                self.reset_play();
                self.playing = !self.playing;
                return Ok(());
            }
            _ if !self.authoring || self.playing => {
                return Err("Stop play mode before editing".into())
            }
            _ => {}
        }
        self.drag = None;
        match action {
            "edit" => self.editor.apply(
                serde_json::from_value::<Command>(args.clone())
                    .map_err(|error| error.to_string())?,
            ),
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

    fn focus(&mut self) {
        let world = self.editor.scene().world_transforms(0.0, None);
        if let Some(matrix) = self.editor.selected().and_then(|id| world.get(&id)) {
            self.target = matrix.transform_point3(Vec3::ZERO);
        }
    }

    fn reset_play(&mut self) {
        self.time = 0.0;
        self.drag = None;
        self.orbit_override = false;
    }

    fn update_input(&mut self, ctx: &FrameCtx<'_>) {
        let input = ctx.input;
        let size = ctx.renderer.camera.viewport();
        let pointer = input.mouse_position;
        if input.mouse_down(MouseButton::Right) && input.mouse_delta != Vec2::ZERO {
            self.yaw -= input.mouse_delta.x * 0.008;
            self.pitch = (self.pitch + input.mouse_delta.y * 0.008).clamp(-1.40, 1.40);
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
            if input.key_pressed(key) {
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

        if input.mouse_pressed(MouseButton::Left) {
            let scene = self.editor.scene();
            let world = scene.world_transforms(0.0, None);
            let vp = self.camera(size, &world).view_projection();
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
                let picked = viewport::pick(vp, size, scene, &world, pointer);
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
                        drag.handle.world_axis * step / drag.handle.pixels_per_unit,
                    );
                    transform.position = (Vec3::from(transform.position) + delta).to_array();
                }
                Gizmo::Rotate => {
                    transform.rotation[axis] =
                        (transform.rotation[axis] + step * 0.9).rem_euclid(360.0)
                }
                Gizmo::Scale => {
                    transform.scale[axis] =
                        (transform.scale[axis] * (step * 0.013).exp()).clamp(0.01, 1000.0)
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

impl Game for Player {
    fn name(&self) -> &str {
        "Aurora Scene Player"
    }

    fn on_start(&mut self, renderer: &mut Renderer) {
        self.viewport = Viewport::new(renderer);
        renderer.set_clear_color(Color::rgb(0.014, 0.038, 0.069));
        let mut sky = renderer.sky_settings();
        sky.enabled = false;
        renderer.set_sky_settings(sky);
        let mut shadow = renderer.shadow_settings();
        shadow.extent = 13.0;
        renderer.set_shadow_settings(shadow);
        renderer.set_studio_lighting(2.0, 1.1);
        renderer.post_fx.chromatic = 0.0;
        renderer.post_fx.vignette = 0.33;
        renderer.post_fx.bloom_intensity = 0.40;
    }

    fn on_fixed_update(&mut self, ctx: &mut FrameCtx<'_>) {
        if self.playing && !ctx.profile.accessibility.reduced_motion {
            self.time += ctx.time.fixed_dt;
        }
    }

    fn continuous_redraw(&self) -> bool {
        self.playing || self.drag.is_some()
    }

    fn on_event(&mut self, event: &WindowEvent) -> bool {
        if matches!(event, WindowEvent::Focused(false)) {
            self.drag = None;
        }
        false
    }

    fn on_update(&mut self, ctx: &mut FrameCtx<'_>) {
        self.update_input(ctx);
        let scene = self.editor.scene();
        let world = scene.world_transforms(
            self.time,
            self.drag.as_ref().map(|drag| (drag.id, drag.preview)),
        );
        let size = ctx.renderer.camera.viewport();
        let camera = self.camera(size, &world);
        ctx.renderer.set_camera3d(&camera);
        let light = scene
            .entities
            .iter()
            .find_map(|item| item.components.light.map(|light| (item, light)));
        if let Some((item, light)) = light {
            ctx.renderer.set_directional_light(
                world[&item.id].transform_vector3(Vec3::NEG_Z),
                viewport::linear(light.color),
                light.intensity,
            );
        } else {
            ctx.renderer
                .set_directional_light(Vec3::new(-0.35, -0.8, -0.55), Color::WHITE, 2.5);
        }

        if self.authoring && !self.playing {
            self.viewport.draw_grid(ctx.renderer);
        }
        for item in &scene.entities {
            if let Some(mesh) = item.components.mesh {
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
                    .draw_mesh(ctx.renderer, mesh.shape, world[&item.id], material);
            }
        }
        self.handles = [None; 3];
        if self.authoring && !self.playing {
            if let Some(item) = self.editor.selected().and_then(|id| scene.entity(id)) {
                let matrix = world[&item.id];
                let vp = camera.view_projection();
                if let Some(mesh) = item.components.mesh {
                    self.viewport
                        .draw_outline(ctx.renderer, vp, size, matrix, mesh.shape);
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
            }),
        )
    }

    fn on_agent_command(&mut self, action: &str, args: &Value) -> Option<Value> {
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
    match load(path, verify) {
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
