//! Terrain tools: drag in the viewport to raise, smooth, flatten or paint.
use crate::{land, viewport, Player};
use aurora_engine::{Color, FrameCtx, Renderer};
use aurora_project::{Brush, Command, Ground, Id, Stroke, Terrain};
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use winit::{event::MouseButton, keyboard::KeyCode};

/// Strokes sent as one command, below the project's limit.
const FULL: usize = 480;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    Raise,
    Lower,
    Smooth,
    Flatten,
    Paint,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    mode: Mode,
    radius: f32,
    /// How fast it works, from 0 to 1.
    strength: f32,
    #[serde(default)]
    ground: Ground,
}

impl Tool {
    pub fn validate(self) -> Result<Self, String> {
        if (0.5..=200.0).contains(&self.radius) && (0.01..=1.0).contains(&self.strength) {
            Ok(self)
        } else {
            Err("Brush size or strength is out of range".into())
        }
    }

    fn stroke(self, at: Vec2, level: f32, seconds: f32, invert: bool) -> Stroke {
        let speed = seconds * self.strength;
        let lift = speed * (3.0 + self.radius) * if invert { -1.0 } else { 1.0 };
        Stroke {
            at: at.to_array(),
            radius: self.radius,
            brush: match self.mode {
                Mode::Raise => Brush::Raise { amount: lift },
                Mode::Lower => Brush::Raise { amount: -lift },
                Mode::Smooth => Brush::Smooth {
                    strength: (speed * 12.0).min(1.0),
                },
                Mode::Flatten => Brush::Flatten {
                    height: level,
                    strength: (speed * 12.0).min(1.0),
                },
                Mode::Paint => Brush::Paint {
                    ground: self.ground,
                },
            },
        }
    }
}

/// One drag, shown live and saved as a single undo step.
pub struct Sculpting {
    pub id: Id,
    pub terrain: Terrain,
    strokes: Vec<Stroke>,
    level: f32,
    saved: bool,
}

impl Player {
    /// The selected terrain, when a brush is picked.
    pub fn brush_target(&self) -> Option<(Id, &Terrain, Mat4)> {
        self.brush.filter(|_| self.authoring && !self.playing)?;
        let scene = self.editor.scene();
        let item = self.editor.selected().and_then(|id| scene.entity(id))?;
        let terrain = item.components.terrain.as_ref()?;
        let shown = self.sculpting.as_ref().map_or(terrain, |now| &now.terrain);
        let matrix = scene.world_transforms(0.0, None)[&item.id];
        Some((item.id, shown, matrix))
    }

    /// Ground point under the pointer in the terrain's own space.
    fn brush_point(&self, vp: Mat4, size: Vec2) -> Option<Vec3> {
        let (_, terrain, matrix) = self.brush_target()?;
        let (start, delta) = viewport::pointer_ray(vp, size, self.pointer);
        let inverse = matrix.inverse();
        let origin = inverse.transform_point3(start);
        let delta = inverse.transform_vector3(delta);
        land::terrain_hit(terrain, origin, delta).map(|t| origin + delta * t as f32)
    }

    /// Whether the brush used the pointer this frame.
    pub fn update_brush(&mut self, ctx: &FrameCtx<'_>, size: Vec2) -> bool {
        let input = ctx.input;
        if self.sculpting.is_some() && input.key_pressed(KeyCode::Escape) {
            self.sculpting = None;
            return true;
        }
        let Some((id, terrain, _)) = self.brush_target() else {
            self.sculpting = None;
            return false;
        };
        let started = input
            .mouse_pressed(MouseButton::Left)
            .then(|| terrain.clone());
        let vp = self.camera(size, &[]).view_projection();
        let point = self.brush_point(vp, size);
        if let (Some(terrain), Some(point)) = (started, point) {
            self.sculpting = Some(Sculpting {
                id,
                terrain,
                strokes: Vec::new(),
                level: point.y,
                saved: false,
            });
        }
        let Some(tool) = self.brush else { return false };
        // Clicking past the edge selects whatever is there instead.
        let Some(now) = &mut self.sculpting else {
            return input.mouse_down(MouseButton::Left) && point.is_some();
        };
        if let Some(point) = point.filter(|_| input.mouse_down(MouseButton::Left)) {
            let at = Vec2::new(point.x, point.z);
            let seconds = ctx.time.delta.clamp(0.001, 0.05);
            let stroke = tool.stroke(at, now.level, seconds, input.shift_down());
            if now.terrain.sculpt(&[stroke]).is_ok() {
                now.strokes.push(stroke);
            }
        }
        let released =
            input.mouse_released(MouseButton::Left) || !input.mouse_down(MouseButton::Left);
        if (released || now.strokes.len() >= FULL) && !now.strokes.is_empty() {
            let command = Command::Sculpt {
                id,
                strokes: std::mem::take(&mut now.strokes),
            };
            let result = if std::mem::replace(&mut now.saved, true) {
                self.editor.amend(vec![command])
            } else {
                self.editor.apply(command)
            };
            self.error = result.err();
        }
        if released {
            self.sculpting = None;
        }
        true
    }

    pub fn draw_brush(&self, renderer: &mut Renderer, vp: Mat4, size: Vec2) {
        let (Some(tool), Some(center)) = (self.brush, self.brush_point(vp, size)) else {
            return;
        };
        let Some((_, terrain, matrix)) = self.brush_target() else {
            return;
        };
        let half = Vec2::splat(terrain.size * 0.5);
        let points: Vec<_> = (0..=48)
            .map(|i| {
                let turn = Vec2::from_angle(i as f32 / 48.0 * std::f32::consts::TAU);
                let at = Vec2::new(center.x, center.z) + turn * tool.radius;
                let at = at.clamp(-half, half);
                let height = terrain.surface(at).0 + 0.05;
                matrix.transform_point3(Vec3::new(at.x, height, at.y))
            })
            .collect();
        let color = Color::rgb(0.98, 0.86, 0.5);
        self.viewport.draw_ring(renderer, vp, size, &points, color);
    }
}
