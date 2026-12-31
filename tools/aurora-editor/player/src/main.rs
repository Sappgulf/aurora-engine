//! Runs authored Aurora scenes on native and WebGPU. The editor uses this
//! same player with an authoring session and input overlays enabled.
mod models;
mod viewport;

use aurora_engine::{run, Camera3D, Color, FrameCtx, Game, Material3D, Renderer};
use aurora_project::{Command, Editor, Evaluated, Id, Project, Transform};
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};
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
            "load" | "sample" | "blank" => {
                if !self.authoring && action != "load" {
                    return Err("This is a scene player".into());
                }
                let project = match action {
                    "load" => Project::parse(args.as_str().ok_or("Project text is missing")?)?,
                    "sample" => Project::parse(EXAMPLE)?,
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
                self.reset_play();
                self.playing = !self.playing;
                return Ok(());
            }
            "profile" if self.authoring => {
                self.profiling = args.as_bool().ok_or("Profile state is missing")?;
                return Ok(());
            }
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
    }

    fn update_input(&mut self, ctx: &FrameCtx<'_>) {
        let input = ctx.input;
        let size = ctx.renderer.camera.viewport();
        let pointer = input.mouse_position;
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
                let picked =
                    viewport::pick(vp, size, &evaluated, pointer, |id, origin, displacement| {
                        self.models
                            .get(id)
                            .and_then(|model| model.picker.hit(origin, displacement))
                    });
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

impl Game for Player {
    fn name(&self) -> &str {
        "Aurora Scene Player"
    }

    fn on_start(&mut self, renderer: &mut Renderer) {
        self.viewport = Viewport::new(renderer);
        renderer.set_clear_color(Color::rgb(0.105, 0.114, 0.128));
        let mut sky = renderer.sky_settings();
        sky.enabled = false;
        renderer.set_sky_settings(sky);
        let mut shadow = renderer.shadow_settings();
        shadow.extent = 13.0;
        renderer.set_shadow_settings(shadow);
        renderer.set_studio_lighting(2.0, 1.1);
        renderer.post_fx.chromatic = 0.0;
        renderer.post_fx.vignette = 0.18;
        renderer.post_fx.bloom_intensity = 0.40;
    }

    fn on_fixed_update(&mut self, ctx: &mut FrameCtx<'_>) {
        if self.playing && !ctx.profile.accessibility.reduced_motion {
            self.time += ctx.time.fixed_dt;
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
        let scene = self.editor.scene();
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
        let evaluated = self.editor.project().evaluate(scene, &world, self.time);
        let camera = self.camera(size, &evaluated);
        ctx.renderer.set_camera3d(&camera);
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

        if self.authoring && !self.playing {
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
        self.handles = [None; 3];
        if self.authoring && !self.playing {
            if let Some(item) = self.editor.selected().and_then(|id| scene.entity(id)) {
                let matrix = world[&item.id];
                let vp = camera.view_projection();
                if let Some(mesh) = item.components.mesh {
                    self.viewport
                        .draw_outline(ctx.renderer, vp, size, matrix, mesh.shape);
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
                "snapping": self.snapping, "profiling": self.profiling,
                "view_target": self.target.to_array(), "view_angles": [self.yaw,self.pitch], "view_distance":self.distance,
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
