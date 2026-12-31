//! Interactive fixture for collision, deterministic input replay, and level edits.
use aurora_engine::{
    cast_segment, run, Aabb, Color, EditorCommand, EditorSelection, FrameCtx, Game, LevelEditor,
    Renderer, Sprite, TextureHandle,
};
use glam::Vec2;
use platformer::{
    game_core::{CoreIntent, GameCore},
    ui_kit,
};
use winit::{event::MouseButton, keyboard::KeyCode};

const LEVEL: &str = include_str!("../../levels/physics-lab.json");
const MAX_TICKS: usize = 60 * 60;
const BACKGROUND: Color = Color::rgb(0.027, 0.05, 0.085);
const INK: Color = Color::rgb(0.77, 0.90, 0.96);
const MINT: Color = Color::rgb(0.33, 0.88, 0.75);
const GOLD: Color = Color::rgb(1.0, 0.72, 0.37);

struct Recording {
    level: aurora_engine::Level,
    inputs: Vec<CoreIntent>,
    final_hash: u64,
}

struct Lab {
    editor: LevelEditor,
    core: GameCore,
    previous_position: Vec2,
    editing: bool,
    paused: bool,
    drag_start: Option<Vec2>,
    capture: Option<Recording>,
    recording: bool,
    playback: Option<usize>,
    status: String,
    white: TextureHandle,
}

impl Lab {
    fn new() -> Self {
        let editor = LevelEditor::from_json(LEVEL).expect("the lab fixture must validate");
        let core = GameCore::from_level(editor.preview().clone());
        Self {
            previous_position: core.body.position,
            editor,
            core,
            editing: false,
            paused: false,
            drag_start: None,
            capture: None,
            recording: false,
            playback: None,
            status: "LIVE".into(),
            white: TextureHandle::default(),
        }
    }

    fn reset(&mut self, checkpoint: bool) {
        self.core = GameCore::from_level(self.editor.preview().clone());
        if checkpoint {
            if let Some(&position) = self.core.level.checkpoints.first() {
                self.core.active_checkpoint = position;
                self.core.teleport(position);
            }
        }
        self.previous_position = self.core.body.position;
        self.recording = false;
        self.playback = None;
    }

    fn advance(&mut self, intent: CoreIntent) {
        self.previous_position = self.core.body.position;
        let report = self.core.advance(intent);
        if report.respawned {
            self.previous_position = self.core.body.position;
        }
    }

    fn editable_shapes(&self) -> impl Iterator<Item = (EditorSelection, Aabb)> + '_ {
        let level = self.editor.preview();
        level
            .movers
            .iter()
            .map(|mover| mover.bounds_at(0.0))
            .enumerate()
            .map(|(i, bounds)| (EditorSelection::Mover(i), bounds))
            .chain(
                level
                    .one_ways
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(i, bounds)| (EditorSelection::OneWay(i), bounds)),
            )
            .chain(
                level
                    .solids
                    .iter()
                    .copied()
                    .enumerate()
                    .map(|(i, bounds)| (EditorSelection::Solid(i), bounds)),
            )
    }

    fn select_at(&mut self, point: Vec2) {
        let selection = self
            .editable_shapes()
            .filter(|(_, bounds)| {
                Aabb::from_center_size(bounds.center(), bounds.size().max(Vec2::splat(20.0)))
                    .contains_point(point)
            })
            .min_by(|(_, a), (_, b)| {
                let a = a.size();
                let b = b.size();
                (a.x * a.y).total_cmp(&(b.x * b.y))
            })
            .map_or(EditorSelection::None, |(selection, _)| selection);
        self.editor
            .apply(EditorCommand::Select(selection))
            .expect("selection came from editor");
        self.drag_start = (selection != EditorSelection::None).then_some(point);
    }

    fn select_next(&mut self) {
        let current = self.editor.selection();
        let next = {
            let mut shapes = self.editable_shapes().map(|(selection, _)| selection);
            let first = shapes.next().unwrap_or(EditorSelection::None);
            if first == current {
                shapes.next()
            } else {
                shapes.skip_while(|&selection| selection != current).nth(1)
            }
            .unwrap_or(first)
        };
        self.editor
            .apply(EditorCommand::Select(next))
            .expect("selection came from editor");
    }

    fn translate(&mut self, offset: Vec2) {
        self.status = match self.editor.apply(EditorCommand::Translate(offset)) {
            Ok(_) => "EDIT VALIDATED".into(),
            Err(error) => {
                log::warn!("{error}");
                "EDIT REJECTED".into()
            }
        };
    }

    fn draw_rect(&self, renderer: &mut Renderer, bounds: Aabb, color: Color) {
        renderer.draw_sprite(
            self.white,
            Sprite::new(bounds.center(), bounds.size()).with_color(color),
        );
    }

    fn draw_world(&self, ctx: &mut FrameCtx<'_>, pointer: Vec2) {
        let level = if self.editing {
            self.editor.preview()
        } else {
            &self.core.level
        };
        let renderer = &mut *ctx.renderer;
        renderer.draw_debug_grid(
            80.0,
            level.camera_bounds,
            Color::rgba(0.16, 0.31, 0.41, 0.25),
        );
        for &solid in &level.solids {
            self.draw_rect(renderer, solid, Color::rgb(0.09, 0.18, 0.27));
            renderer.draw_debug_aabb(solid, Color::rgb(0.25, 0.44, 0.57));
        }
        for &ledge in &level.one_ways {
            self.draw_rect(renderer, ledge, Color::rgb(0.09, 0.42, 0.40));
            renderer.draw_debug_aabb(ledge, MINT);
        }
        for slope in &level.slopes {
            let start = Vec2::new(slope.bounds.min.x, slope.surface_left);
            let end = Vec2::new(slope.bounds.max.x, slope.surface_right);
            renderer.draw_debug_ray(start, end - start);
        }
        for mover in &level.movers {
            let bounds = mover.bounds_at(if self.editing { 0.0 } else { self.core.elapsed });
            self.draw_rect(renderer, bounds, Color::rgb(0.45, 0.26, 0.12));
            renderer.draw_debug_aabb(bounds, GOLD);
        }
        for &checkpoint in &level.checkpoints {
            renderer.draw_debug_aabb(Aabb::from_center_size(checkpoint, Vec2::splat(17.0)), GOLD);
        }
        if self.editing {
            if let Some(bounds) = self.editor.selection_bounds_at(0.0) {
                renderer.draw_debug_aabb(bounds, GOLD);
                if let Some(start) = self.drag_start {
                    let offset = pointer - start;
                    renderer.draw_debug_aabb(
                        Aabb {
                            min: bounds.min + offset,
                            max: bounds.max + offset,
                        },
                        MINT,
                    );
                }
            }
            return;
        }
        let body = &self.core.body;
        let position = if self.paused {
            body.position
        } else {
            self.previous_position
                .lerp(body.position, ctx.time.alpha.clamp(0.0, 1.0))
        };
        self.draw_rect(
            renderer,
            Aabb::from_center_size(position, body.half_size * 2.0),
            MINT,
        );
        renderer.draw_debug_aabb(body.aabb(), INK);
        let ray = pointer - body.position;
        if let Some(hit) = cast_segment(&self.core.collision_context(), body.position, ray) {
            renderer.draw_debug_ray(body.position, hit.point - body.position);
            renderer.draw_debug_aabb(Aabb::from_center_size(hit.point, Vec2::splat(10.0)), GOLD);
            renderer.draw_debug_ray(hit.point, hit.normal * 32.0);
        } else {
            renderer.draw_debug_ray(body.position, ray);
        }
    }
}

impl Game for Lab {
    fn name(&self) -> &str {
        "Aurora Physics Lab"
    }

    fn on_start(&mut self, renderer: &mut Renderer) {
        renderer.set_clear_color(BACKGROUND);
        renderer.post_fx.enabled = false;
        let white =
            aurora_engine::Texture::from_rgba(&renderer.gpu(), 1, 1, &[255; 4], "lab white");
        self.white = renderer.add_texture(white);
    }

    fn on_fixed_update(&mut self, ctx: &mut FrameCtx<'_>) {
        if self.editing || self.paused {
            return;
        }
        if let (Some(tick), Some(capture)) = (self.playback, self.capture.as_ref()) {
            let intent = capture.inputs[tick];
            let next = tick + 1;
            let done = next == capture.inputs.len();
            let expected = capture.final_hash;
            self.advance(intent);
            if done {
                self.playback = None;
                self.paused = true;
                self.status = if self.core.state_hash() == expected {
                    "REPLAY MATCH"
                } else {
                    "REPLAY DIVERGED"
                }
                .into();
            } else {
                self.playback = Some(next);
            }
            return;
        }
        let jump = ctx.input.key_pressed(KeyCode::Space);
        let intent = CoreIntent {
            move_x: f32::from(
                ctx.input.key_down(KeyCode::KeyD) || ctx.input.key_down(KeyCode::ArrowRight),
            ) - f32::from(
                ctx.input.key_down(KeyCode::KeyA) || ctx.input.key_down(KeyCode::ArrowLeft),
            ),
            jump_pressed: jump,
            jump_held: ctx.input.key_down(KeyCode::Space),
            self_drop: jump && ctx.input.key_down(KeyCode::KeyS),
            dash: ctx.input.key_pressed(KeyCode::ShiftLeft),
        };
        self.advance(intent);
        if self.recording {
            if let Some(recording) = &mut self.capture {
                recording.inputs.push(intent);
                recording.final_hash = self.core.state_hash();
                if recording.inputs.len() == MAX_TICKS {
                    self.recording = false;
                    self.status = "RECORDING FULL".into();
                }
            }
        }
    }

    fn on_update(&mut self, ctx: &mut FrameCtx<'_>) {
        let viewport = ctx.renderer.camera.viewport();
        let bounds = self.editor.preview().camera_bounds;
        ctx.renderer.camera.position = bounds.center();
        ctx.renderer.camera.zoom = (viewport / bounds.size()).min_element() * 0.94;
        let pointer = if ctx.input.mouse_position == Vec2::ZERO {
            self.core.body.position + Vec2::new(230.0, -44.0)
        } else {
            ctx.renderer
                .camera
                .screen_to_world(ctx.input.mouse_position)
        };

        if ctx.input.key_pressed(KeyCode::F2) {
            self.editing = !self.editing;
            self.drag_start = None;
            self.reset(false);
            self.paused = false;
            self.status = if self.editing { "EDIT LEVEL" } else { "LIVE" }.into();
        }
        if self.editing {
            if ctx.input.mouse_pressed(MouseButton::Left) {
                self.select_at(pointer);
            }
            if ctx.input.mouse_released(MouseButton::Left) {
                if let Some(start) = self.drag_start.take() {
                    let offset = pointer - start;
                    if offset.length_squared() > 9.0 {
                        self.translate(offset);
                    }
                }
            }
            if ctx.input.key_pressed(KeyCode::KeyE) {
                self.select_next();
            }
            let x = f32::from(ctx.input.key_pressed(KeyCode::ArrowRight))
                - f32::from(ctx.input.key_pressed(KeyCode::ArrowLeft));
            let y = f32::from(ctx.input.key_pressed(KeyCode::ArrowUp))
                - f32::from(ctx.input.key_pressed(KeyCode::ArrowDown));
            let offset = Vec2::new(x, y) * 8.0;
            if offset != Vec2::ZERO && self.editor.selection() != EditorSelection::None {
                self.translate(offset);
            }
            if ctx.input.key_pressed(KeyCode::KeyZ) && self.editor.undo() {
                self.status = "UNDONE".into();
            }
            if ctx.input.key_pressed(KeyCode::KeyY) && self.editor.redo() {
                self.status = "REDONE".into();
            }
            if ctx.input.key_pressed(KeyCode::Enter) {
                self.reset(true);
                self.editing = false;
                self.status = "CHECKPOINT PLAYTEST".into();
            }
        } else {
            if ctx.input.key_pressed(KeyCode::KeyR) {
                self.reset(false);
                self.paused = false;
                self.status = "RESET".into();
            }
            if ctx.input.key_pressed(KeyCode::KeyP) && self.playback.is_none() {
                self.paused = !self.paused;
            }
            if self.paused && ctx.input.key_pressed(KeyCode::KeyN) && !self.recording {
                self.advance(CoreIntent::default());
            }
            if ctx.input.key_pressed(KeyCode::F9) {
                if self.recording {
                    self.recording = false;
                    self.status = "RECORDING READY".into();
                } else {
                    self.reset(false);
                    self.paused = false;
                    self.capture = Some(Recording {
                        level: self.core.level.clone(),
                        inputs: Vec::new(),
                        final_hash: self.core.state_hash(),
                    });
                    self.recording = true;
                    self.status = "RECORDING".into();
                }
            }
            if ctx.input.key_pressed(KeyCode::F10) {
                if let Some(capture) = self
                    .capture
                    .as_ref()
                    .filter(|capture| !capture.inputs.is_empty())
                {
                    self.core = GameCore::from_level(capture.level.clone());
                    self.previous_position = self.core.body.position;
                    self.recording = false;
                    self.playback = Some(0);
                    self.paused = false;
                    self.status = "PLAYING RECORDING".into();
                }
            }
        }
        self.draw_world(ctx, pointer);
        let corner = ctx.renderer.camera.screen_to_world(Vec2::new(13.0, 19.0));
        let stats = ctx.diagnostics.latest();
        let mut label = format!("{}  TICK {}", self.status, self.core.ticks);
        if self.paused {
            label.push_str("  PAUSED");
        }
        let pixel = if viewport.x < 450.0 { 1.25 } else { 1.65 } / ctx.renderer.camera.zoom;
        ui_kit::text(ctx.renderer, self.white, corner, &label, pixel, INK, 20.0);
        if let Some(stats) = stats {
            let detail = format!(
                "FIXED {:.2}  UPDATE {:.2}  RENDER {:.2} MS",
                stats.fixed_cpu_ms, stats.update_cpu_ms, stats.render_cpu_ms
            );
            ui_kit::text(
                ctx.renderer,
                self.white,
                corner - Vec2::Y * pixel * 12.0,
                &detail,
                pixel,
                MINT,
                20.0,
            );
        }
    }

    fn agent_state(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({
            "status": self.status, "editing": self.editing, "paused": self.paused,
            "tick": self.core.ticks, "hash": format!("{:016x}", self.core.state_hash()),
            "can_undo": self.editor.can_undo(), "can_redo": self.editor.can_redo(),
            "selection": format!("{:?}", self.editor.selection()),
        }))
    }
}

fn main() {
    run(Lab::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_playtest_uses_the_edited_geometry_and_checkpoint() {
        let mut lab = Lab::new();
        let original = lab.editor.preview().one_ways[0];
        lab.select_at(original.center());
        assert_eq!(lab.editor.selection(), EditorSelection::OneWay(0));
        lab.editor
            .apply(EditorCommand::Translate(Vec2::Y * 35.0))
            .unwrap();
        lab.reset(true);
        assert_eq!(
            lab.core.level.one_ways[0].center(),
            original.center() + Vec2::Y * 35.0
        );
        assert_eq!(lab.core.body.position, lab.core.level.checkpoints[0]);
        assert!(lab.editor.undo());
        lab.reset(false);
        assert_eq!(lab.core.level.one_ways[0], original);
    }
}
