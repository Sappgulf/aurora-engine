use aurora_engine::{
    Color, Material3D, Mesh3D, Mesh3DHandle, MeshVertex, Renderer, Sprite, Texture, TextureHandle,
};
use aurora_project::{Evaluated, Id, Shape};
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Gizmo {
    #[default]
    Move,
    Rotate,
    Scale,
}

#[derive(Clone, Copy)]
pub struct Handle {
    pub axis: usize,
    pub world_axis: Vec3,
    pub screen_axis: Vec2,
    pub pixels_per_unit: f32,
    origin: Vec2,
    end: Vec2,
}

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
const COLORS: [Color; 3] = [
    Color::rgb(0.90, 0.42, 0.39),
    Color::rgb(0.39, 0.78, 0.56),
    Color::rgb(0.43, 0.63, 0.91),
];

#[derive(Default)]
pub struct Viewport {
    shapes: Option<[Mesh3DHandle; 5]>,
    white: TextureHandle,
    grid: Option<Mesh3DHandle>,
}

impl Viewport {
    pub fn new(renderer: &mut Renderer) -> Self {
        let shapes = [
            Mesh3D::cube(),
            Mesh3D::uv_sphere(28, 16),
            Mesh3D::unit_plane(),
            prism(16, 0.5),
            prism(8, 0.29),
        ]
        .map(|mesh| renderer.upload_mesh3d(&mesh));
        let grid = renderer.upload_mesh3d(&grid_mesh());
        let texture = Texture::solid(&renderer.gpu(), Color::WHITE);
        let white = renderer.add_texture(texture);
        Self {
            shapes: Some(shapes),
            white,
            grid: Some(grid),
        }
    }

    pub fn draw_mesh(
        &self,
        renderer: &mut Renderer,
        shape: Shape,
        matrix: Mat4,
        material: Material3D,
    ) {
        if let Some(shapes) = self.shapes {
            let index = match shape {
                Shape::Cube => 0,
                Shape::Sphere => 1,
                Shape::Plane => 2,
                Shape::Cylinder => 3,
                Shape::Pylon => 4,
            };
            renderer.queue_mesh3d(shapes[index], matrix, material);
        }
    }

    pub fn draw_grid(&self, renderer: &mut Renderer) {
        if let Some(mesh) = self.grid {
            renderer.queue_mesh3d(
                mesh,
                Mat4::IDENTITY,
                Material3D {
                    base_color: Color::rgba(0.0, 0.0, 0.0, 0.42),
                    roughness: 1.0,
                    metallic: 0.0,
                    emissive: Color::rgb(0.038, 0.039, 0.043),
                },
            );
        }
    }

    pub fn draw_gizmo(
        &self,
        renderer: &mut Renderer,
        vp: Mat4,
        size: Vec2,
        world: Mat4,
        tool: Gizmo,
    ) -> [Option<[f32; 2]>; 3] {
        let handles = handles(vp, size, world, tool);
        let mut points = [None; 3];
        for handle in handles.iter().flatten() {
            let color = COLORS[handle.axis];
            if tool == Gizmo::Rotate {
                let pivot = world.transform_point3(Vec3::ZERO);
                let ring = ring_segments(
                    vp,
                    size,
                    pivot,
                    handle.world_axis,
                    48.0 / handle.pixels_per_unit,
                );
                let mut best = 0.0_f32;
                for (a, b) in ring {
                    self.line(renderer, a, b, color, 2.0);
                    let point = a.lerp(b, 0.5);
                    let separation = (point - handle.origin).dot(handle.screen_axis.perp()).abs();
                    if separation > best {
                        best = separation;
                        points[handle.axis] = Some(point.to_array());
                    }
                }
            } else {
                points[handle.axis] = Some(handle.end.to_array());
                self.line(renderer, handle.origin, handle.end, color, 2.4);
                let side = handle.screen_axis.perp();
                if tool == Gizmo::Move {
                    let base = handle.end - handle.screen_axis * 8.0;
                    self.line(renderer, handle.end, base + side * 4.0, color, 2.4);
                    self.line(renderer, handle.end, base - side * 4.0, color, 2.4);
                } else {
                    let a = handle.end + Vec2::new(-3.0, -3.0);
                    let b = handle.end + Vec2::new(3.0, 3.0);
                    self.line(
                        renderer,
                        Vec2::new(a.x, handle.end.y),
                        Vec2::new(b.x, handle.end.y),
                        color,
                        6.0,
                    );
                }
            }
        }
        points
    }

    pub fn draw_outline(
        &self,
        renderer: &mut Renderer,
        vp: Mat4,
        size: Vec2,
        world: Mat4,
        shape: Shape,
    ) {
        let (min, max) = shape_bounds(shape);
        self.draw_bounds(renderer, vp, size, world, min, max);
    }

    /// Actual local bounds for imported geometry. This is a selection guide,
    /// not a collision hull, and is only submitted in the authoring viewport.
    pub fn draw_bounds(
        &self,
        renderer: &mut Renderer,
        vp: Mat4,
        size: Vec2,
        world: Mat4,
        min: Vec3,
        max: Vec3,
    ) {
        let points = [
            Vec3::new(min.x, min.y, min.z),
            Vec3::new(max.x, min.y, min.z),
            Vec3::new(max.x, min.y, max.z),
            Vec3::new(min.x, min.y, max.z),
            Vec3::new(min.x, max.y, min.z),
            Vec3::new(max.x, max.y, min.z),
            Vec3::new(max.x, max.y, max.z),
            Vec3::new(min.x, max.y, max.z),
        ]
        .map(|point| project(vp, size, world.transform_point3(point)));
        for (a, b) in [
            (0, 1),
            (1, 2),
            (2, 3),
            (3, 0),
            (4, 5),
            (5, 6),
            (6, 7),
            (7, 4),
            (0, 4),
            (1, 5),
            (2, 6),
            (3, 7),
        ] {
            if let (Some(a), Some(b)) = (points[a], points[b]) {
                self.line(renderer, a, b, Color::rgba(0.70, 0.80, 0.91, 0.64), 1.05);
            }
        }
    }

    fn line(&self, renderer: &mut Renderer, a: Vec2, b: Vec2, color: Color, width: f32) {
        let a = renderer.camera.screen_to_world(a);
        let b = renderer.camera.screen_to_world(b);
        let delta = b - a;
        if delta.length_squared() < 0.01 {
            return;
        }
        renderer.draw_sprite(
            self.white,
            Sprite::new(a.lerp(b, 0.5), Vec2::new(delta.length(), width))
                .with_rotation(delta.y.atan2(delta.x))
                .with_color(color)
                .with_z(10.0),
        );
    }
}

fn project(vp: Mat4, size: Vec2, point: Vec3) -> Option<Vec2> {
    let clip = vp * point.extend(1.0);
    if clip.w <= 0.001 {
        return None;
    }
    let screen = Vec2::new(clip.x, -clip.y) / clip.w;
    Some((screen * 0.5 + Vec2::splat(0.5)) * size)
}

fn handles(vp: Mat4, size: Vec2, world: Mat4, tool: Gizmo) -> [Option<Handle>; 3] {
    let position = world.transform_point3(Vec3::ZERO);
    let Some(origin) = project(vp, size, position) else {
        return [None; 3];
    };
    std::array::from_fn(|axis| {
        let direction = if tool == Gizmo::Move {
            AXES[axis]
        } else {
            world.transform_vector3(AXES[axis]).normalize_or_zero()
        };
        let projected = project(vp, size, position + direction)?;
        let pixels_per_unit = origin.distance(projected);
        if pixels_per_unit < 0.1 {
            return None;
        }
        let screen_axis = (projected - origin) / pixels_per_unit;
        Some(Handle {
            axis,
            screen_axis,
            pixels_per_unit,
            world_axis: direction,
            origin,
            end: origin + screen_axis * 66.0,
        })
    })
}

fn ring_segments(
    vp: Mat4,
    size: Vec2,
    pivot: Vec3,
    axis: Vec3,
    radius: f32,
) -> impl Iterator<Item = (Vec2, Vec2)> {
    let (u, v) = axis.any_orthonormal_pair();
    let ring = move |step| {
        let angle = step as f32 * std::f32::consts::TAU / 42.0;
        project(
            vp,
            size,
            pivot + radius.min(7.0) * (u * angle.cos() + v * angle.sin()),
        )
    };
    (0..42).filter_map(move |step| Some((ring(step)?, ring(step + 1)?)))
}

fn nearest(a: Vec2, b: Vec2, point: Vec2) -> Vec2 {
    let delta = b - a;
    a + delta * (((point - a).dot(delta) / delta.length_squared().max(0.01)).clamp(0.0, 1.0))
}

pub fn hit_handle(vp: Mat4, size: Vec2, world: Mat4, tool: Gizmo, pointer: Vec2) -> Option<Handle> {
    let pivot = world.transform_point3(Vec3::ZERO);
    handles(vp, size, world, tool)
        .into_iter()
        .flatten()
        .filter_map(|mut handle| {
            let distance = if tool == Gizmo::Rotate {
                let (distance, tangent) = ring_segments(
                    vp,
                    size,
                    pivot,
                    handle.world_axis,
                    48.0 / handle.pixels_per_unit,
                )
                .map(|(a, b)| {
                    (
                        nearest(a, b, pointer).distance(pointer),
                        (b - a).normalize_or_zero(),
                    )
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))?;
                handle.screen_axis = tangent;
                distance
            } else {
                nearest(
                    handle.origin + handle.screen_axis * 18.0,
                    handle.end,
                    pointer,
                )
                .distance(pointer)
            };
            (distance < 9.0).then_some((distance, handle))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, handle)| handle)
}

pub fn pick(
    vp: Mat4,
    size: Vec2,
    evaluated: &[Evaluated<'_>],
    pointer: Vec2,
    model_hit: impl Fn(Id, Vec3, Vec3) -> Option<f64>,
) -> Option<Id> {
    let inv = vp.inverse();
    let ndc = (pointer / size * 2.0 - Vec2::ONE) * Vec2::new(1.0, -1.0);
    let start = inv.project_point3(ndc.extend(0.0));
    let delta = inv.project_point3(ndc.extend(1.0)) - start;
    evaluated
        .iter()
        .filter_map(|part| {
            let inverse = part.matrix.inverse();
            let origin = inverse.transform_point3(start);
            let direction = inverse.transform_vector3(delta);
            let model = part
                .item
                .components
                .model
                .and_then(|id| model_hit(id, origin, direction));
            let primitive = part.item.components.mesh.and_then(|mesh| {
                let (min, max) = shape_bounds(mesh.shape);
                let center = (min + max) * 0.5;
                ray_box(origin - center, direction, (max - min) * 0.5)
                    .filter(|t| *t <= 1.0)
                    .map(f64::from)
            });
            model
                .into_iter()
                .chain(primitive)
                .min_by(f64::total_cmp)
                .map(|fraction| (fraction, part.owner))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, id)| id)
}

pub fn shape_bounds(shape: Shape) -> (Vec3, Vec3) {
    let half = if shape == Shape::Plane {
        Vec3::new(0.5, 0.012, 0.5)
    } else {
        Vec3::splat(0.5)
    };
    (-half, half)
}

fn ray_box(origin: Vec3, direction: Vec3, half: Vec3) -> Option<f32> {
    if !origin.is_finite() || !direction.is_finite() || direction == Vec3::ZERO {
        return None;
    }
    let mut near = 0.0_f32;
    let mut far = f32::INFINITY;
    for i in 0..3 {
        if direction[i].abs() < 1e-8 {
            if origin[i].abs() > half[i] {
                return None;
            }
            continue;
        }
        let a = (-half[i] - origin[i]) / direction[i];
        let b = (half[i] - origin[i]) / direction[i];
        near = near.max(a.min(b));
        far = far.min(a.max(b));
        if near > far {
            return None;
        }
    }
    Some(near)
}

pub fn linear(rgb: [f32; 3]) -> Color {
    let [r, g, b] = rgb.map(|v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    Color::rgb(r, g, b)
}

fn triangle(vertices: &mut Vec<MeshVertex>, a: Vec3, b: Vec3, c: Vec3) {
    let normal = (b - a).cross(c - a).normalize_or_zero();
    vertices.extend([a, b, c].map(|position| MeshVertex {
        position,
        normal,
        uv: Vec2::ZERO,
    }));
}

fn grid_mesh() -> Mesh3D {
    let mut vertices = Vec::new();
    let width = 0.012;
    let y = -0.24;
    for n in -16..=16 {
        let n = n as f32;
        for swap in [false, true] {
            let p = |x, z| {
                if swap {
                    Vec3::new(z, y, x)
                } else {
                    Vec3::new(x, y, z)
                }
            };
            let [a, b, c, d] = [
                p(n - width, -16.0),
                p(n - width, 16.0),
                p(n + width, 16.0),
                p(n + width, -16.0),
            ];
            triangle(&mut vertices, a, b, c);
            triangle(&mut vertices, a, c, d);
        }
    }
    let indices = (0..vertices.len() as u32).collect();
    Mesh3D::new(vertices, indices).expect("grid triangles")
}

fn prism(sides: u32, top: f32) -> Mesh3D {
    let mut vertices = Vec::new();
    let point = |i, radius, y| {
        let angle = i as f32 * std::f32::consts::TAU / sides as f32;
        Vec3::new(angle.cos() * radius, y, angle.sin() * radius)
    };
    for i in 0..sides {
        let a = point(i, 0.5, -0.5);
        let b = point(i + 1, 0.5, -0.5);
        let c = point(i + 1, top, 0.5);
        let d = point(i, top, 0.5);
        triangle(&mut vertices, a, d, c);
        triangle(&mut vertices, a, c, b);
        triangle(&mut vertices, Vec3::Y * 0.5, c, d);
        triangle(&mut vertices, Vec3::NEG_Y * 0.5, a, b);
    }
    let indices = (0..vertices.len() as u32).collect();
    Mesh3D::new(vertices, indices).expect("prism triangles")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slab_pick_rejects_misses_and_reports_world_ray_distance() {
        assert_eq!(
            ray_box(Vec3::Z * 4.0, Vec3::NEG_Z * 0.5, Vec3::splat(0.5)),
            Some(7.0)
        );
        assert_eq!(
            ray_box(Vec3::new(1.0, 0.0, 4.0), Vec3::NEG_Z, Vec3::splat(0.5)),
            None
        );
    }
}
