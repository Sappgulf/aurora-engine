use aurora_engine::physics3d::cast_triangle;
use aurora_engine::{
    BitmapText, Color, Material3D, Mesh3D, Mesh3DHandle, MeshVertex, Renderer, Sprite, Texture,
    TextureHandle,
};
use aurora_project::{Entity, Evaluated, Id, Particles, Shape};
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

const SHAPES: [Shape; 9] = [
    Shape::Cube,
    Shape::Sphere,
    Shape::Plane,
    Shape::Cylinder,
    Shape::Pylon,
    Shape::Cone,
    Shape::Torus,
    Shape::Capsule,
    Shape::Ramp,
];
const TORUS_TUBE: f32 = 0.15;
const MARKER_RADIUS: f32 = 8.0;

const AXES: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];
const COLORS: [Color; 3] = [
    Color::rgb(0.90, 0.42, 0.39),
    Color::rgb(0.39, 0.78, 0.56),
    Color::rgb(0.43, 0.63, 0.91),
];

#[derive(Default)]
pub struct Viewport {
    shapes: Vec<(Shape, Mesh3DHandle, Vec<[Vec3; 3]>)>,
    white: TextureHandle,
    grid: Option<Mesh3DHandle>,
    particle: Option<Mesh3DHandle>,
}

impl Viewport {
    pub fn new(renderer: &mut Renderer) -> Self {
        let shapes = SHAPES
            .map(|shape| {
                let mesh = shape_mesh(shape);
                (shape, renderer.upload_mesh3d(&mesh), triangles(&mesh))
            })
            .to_vec();
        let grid = renderer.upload_mesh3d(&grid_mesh());
        let texture = Texture::solid(&renderer.gpu(), Color::WHITE);
        let white = renderer.add_texture(texture);
        Self {
            shapes,
            white,
            grid: Some(grid),
            particle: Some(renderer.upload_mesh3d(&Mesh3D::uv_sphere(8, 5))),
        }
    }

    pub fn draw_mesh(
        &self,
        renderer: &mut Renderer,
        shape: Shape,
        matrix: Mat4,
        material: Material3D,
    ) {
        if let Some((_, handle, _)) = self.shapes.iter().find(|entry| entry.0 == shape) {
            renderer.queue_mesh3d(*handle, matrix, material);
        }
    }

    /// Draws up to `budget` particles and returns how many it used.
    pub fn draw_particles(
        &self,
        renderer: &mut Renderer,
        emitter: Mat4,
        particles: Particles,
        seconds: f32,
        budget: usize,
    ) -> usize {
        let Some(mesh) = self.particle else { return 0 };
        let color = linear(particles.color);
        let material = Material3D {
            base_color: color,
            roughness: 1.0,
            metallic: 0.0,
            emissive: Color::rgb(
                color.r * particles.glow,
                color.g * particles.glow,
                color.b * particles.glow,
            ),
        };
        let (_, rotation, origin) = emitter.to_scale_rotation_translation();
        let mut used = 0;
        for particle in particles.at(seconds).take(budget) {
            let position = origin + rotation * particle.offset - Vec3::Y * particle.drop;
            if particle.size > 1e-3 {
                let matrix =
                    Mat4::from_translation(position) * Mat4::from_scale(Vec3::splat(particle.size));
                renderer.queue_shadowless_mesh3d(mesh, matrix, material);
            }
            used += 1;
        }
        used
    }

    /// Text on a dark plate, centred on `center` in screen pixels.
    pub fn draw_text(
        &self,
        renderer: &mut Renderer,
        text: &str,
        center: Vec2,
        pixel: f32,
        color: Color,
    ) {
        let width = text.chars().count() as f32 * pixel * 6.0 - pixel;
        let height = pixel * 7.0;
        let origin = center - Vec2::new(width, height) * 0.5;
        let plate = renderer.camera.screen_to_world(center);
        renderer.draw_sprite(
            self.white,
            Sprite::new(plate, Vec2::new(width, height) + Vec2::splat(pixel * 8.0))
                .with_color(Color::rgba(0.02, 0.025, 0.035, 0.88))
                .with_z(20.0),
        );
        for cell in BitmapText::glyphs(text, Vec2::ZERO, pixel) {
            let corner = origin + Vec2::new(cell.position.x, -cell.position.y);
            let position = renderer
                .camera
                .screen_to_world(corner + Vec2::splat(pixel * 0.5));
            renderer.draw_sprite(
                self.white,
                Sprite::new(position, Vec2::splat(cell.size))
                    .with_color(color)
                    .with_z(21.0),
            );
        }
    }

    /// Fraction along `displacement` where it first touches the visible shape.
    pub fn shape_hit(&self, shape: Shape, origin: Vec3, displacement: Vec3) -> Option<f64> {
        let (min, max) = shape_bounds(shape);
        ray_box(origin - (min + max) * 0.5, displacement, (max - min) * 0.5)?;
        let (_, _, triangles) = self.shapes.iter().find(|entry| entry.0 == shape)?;
        triangles
            .iter()
            .filter_map(|&triangle| cast_triangle(origin, displacement, triangle))
            .map(|hit| hit.fraction)
            .min_by(f64::total_cmp)
    }

    /// Screen-space marker for lights and cameras, which have no geometry.
    pub fn draw_marker(
        &self,
        renderer: &mut Renderer,
        vp: Mat4,
        size: Vec2,
        position: Vec3,
        color: Color,
    ) {
        if let Some(center) = project(vp, size, position) {
            let [top, right, bottom, left] = [
                Vec2::new(0.0, -MARKER_RADIUS),
                Vec2::new(MARKER_RADIUS, 0.0),
                Vec2::new(0.0, MARKER_RADIUS),
                Vec2::new(-MARKER_RADIUS, 0.0),
            ]
            .map(|offset| center + offset);
            for (a, b) in [(top, right), (right, bottom), (bottom, left), (left, top)] {
                self.line(renderer, a, b, color, 2.0);
            }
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
    shape_hit: impl Fn(Shape, Vec3, Vec3) -> Option<f64>,
) -> Option<Id> {
    // Markers draw on top of the scene, so they also win the click.
    let marker = evaluated
        .iter()
        .filter(|part| has_marker(part.item))
        .filter_map(|part| {
            let center = project(vp, size, part.matrix.transform_point3(Vec3::ZERO))?;
            let distance = center.distance(pointer);
            (distance <= MARKER_RADIUS + 2.0).then_some((distance, part.owner))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, id)) = marker {
        return Some(id);
    }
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
            let primitive = part
                .item
                .components
                .mesh
                .and_then(|mesh| shape_hit(mesh.shape, origin, direction));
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
    let half = match shape {
        Shape::Plane => Vec3::new(0.5, 0.012, 0.5),
        Shape::Torus => Vec3::new(0.5, TORUS_TUBE, 0.5),
        Shape::Capsule => Vec3::new(0.25, 0.5, 0.25),
        _ => Vec3::splat(0.5),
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

/// Lights and cameras without visible geometry need a marker to be clickable.
pub fn has_marker(item: &Entity) -> bool {
    let components = &item.components;
    components.mesh.is_none()
        && components.model.is_none()
        && (components.light.is_some()
            || components.point_light.is_some()
            || components.camera.is_some()
            || components.player.is_some()
            || components.trigger.is_some()
            || components.particles.is_some())
}

fn triangles(mesh: &Mesh3D) -> Vec<[Vec3; 3]> {
    mesh.indices
        .chunks_exact(3)
        .map(|face| [0, 1, 2].map(|corner| mesh.vertices[face[corner] as usize].position))
        .collect()
}

/// Triangles of a primitive in its own unit space.
pub fn shape_triangles(shape: Shape) -> Vec<[Vec3; 3]> {
    triangles(&shape_mesh(shape))
}

fn shape_mesh(shape: Shape) -> Mesh3D {
    match shape {
        Shape::Cube => Mesh3D::cube(),
        Shape::Sphere => Mesh3D::uv_sphere(28, 16),
        Shape::Plane => Mesh3D::unit_plane(),
        Shape::Cylinder => prism(16, 0.5),
        Shape::Pylon => prism(8, 0.29),
        Shape::Cone => prism(24, 0.0),
        Shape::Torus => torus(32, 14),
        Shape::Capsule => capsule(24, 8),
        Shape::Ramp => ramp(),
    }
}

/// Smooth surface from a (u, v) grid returning position and unit normal.
/// `u` must turn from +X towards +Z and `v` run so faces wind outwards.
fn surface(columns: u32, rows: u32, point: impl Fn(u32, u32) -> (Vec3, Vec3)) -> Mesh3D {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for row in 0..=rows {
        for column in 0..=columns {
            let (position, normal) = point(column, row);
            vertices.push(MeshVertex {
                position,
                normal,
                uv: Vec2::new(column as f32 / columns as f32, row as f32 / rows as f32),
            });
        }
    }
    let stride = columns + 1;
    for row in 0..rows {
        for column in 0..columns {
            let a = row * stride + column;
            let b = a + stride;
            indices.extend([a, a + 1, b, a + 1, b + 1, b]);
        }
    }
    Mesh3D::new(vertices, indices).expect("surface triangles")
}

fn torus(columns: u32, rows: u32) -> Mesh3D {
    surface(columns, rows, |column, row| {
        let around = column as f32 / columns as f32 * std::f32::consts::TAU;
        let tube = -(row as f32) / rows as f32 * std::f32::consts::TAU;
        let outward = Vec3::new(around.cos(), 0.0, around.sin());
        let normal = outward * tube.cos() + Vec3::Y * tube.sin();
        (outward * (0.5 - TORUS_TUBE) + normal * TORUS_TUBE, normal)
    })
}

/// Total height 1, radius 0.25. `rings` applies to each hemisphere.
fn capsule(columns: u32, rings: u32) -> Mesh3D {
    surface(columns, rings * 2 + 1, |column, row| {
        let around = column as f32 / columns as f32 * std::f32::consts::TAU;
        let upper = row <= rings;
        let step = if upper { row } else { row - 1 };
        let polar = step as f32 / (rings * 2) as f32 * std::f32::consts::PI;
        let normal = Vec3::new(
            polar.sin() * around.cos(),
            polar.cos(),
            polar.sin() * around.sin(),
        );
        let center = Vec3::Y * if upper { 0.25 } else { -0.25 };
        (center + normal * 0.25, normal)
    })
}

/// Rises from the +Z edge up to the -Z edge.
fn ramp() -> Mesh3D {
    let p = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * 0.5;
    let [a, b, c, d] = [
        p(-1., -1., 1.),
        p(1., -1., 1.),
        p(1., -1., -1.),
        p(-1., -1., -1.),
    ];
    let [e, f] = [p(1., 1., -1.), p(-1., 1., -1.)];
    let mut vertices = Vec::new();
    for [x, y, z] in [
        [a, b, e],
        [a, e, f],
        [c, d, f],
        [c, f, e],
        [a, d, c],
        [a, c, b],
        [b, c, e],
        [a, f, d],
    ] {
        triangle(&mut vertices, x, y, z);
    }
    let indices = (0..vertices.len() as u32).collect();
    Mesh3D::new(vertices, indices).expect("ramp triangles")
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
        if top > 0.0 {
            triangle(&mut vertices, a, d, c);
            triangle(&mut vertices, Vec3::Y * 0.5, c, d);
        }
        triangle(&mut vertices, a, c, b);
        triangle(&mut vertices, Vec3::NEG_Y * 0.5, a, b);
    }
    let indices = (0..vertices.len() as u32).collect();
    Mesh3D::new(vertices, indices).expect("prism triangles")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_closed_outward_facing_and_match_their_bounds() {
        for shape in SHAPES {
            let mesh = shape_mesh(shape);
            let (min, max) = shape_bounds(shape);
            let mut low = Vec3::splat(f32::INFINITY);
            let mut high = Vec3::splat(f32::NEG_INFINITY);
            for vertex in &mesh.vertices {
                assert!((vertex.normal.length() - 1.0).abs() < 1e-3, "{shape:?}");
                low = low.min(vertex.position);
                high = high.max(vertex.position);
            }
            if shape == Shape::Plane {
                continue;
            }
            assert!((low - min).abs().max_element() < 0.02, "{shape:?} {low}");
            assert!((high - max).abs().max_element() < 0.02, "{shape:?} {high}");
            // Signed volume is positive only for consistently outward winding.
            let mut volume = 0.0;
            for (index, [a, b, c]) in triangles(&mesh).into_iter().enumerate() {
                volume += a.dot(b.cross(c)) / 6.0;
                let face = (b - a).cross(c - a);
                let vertex = mesh.vertices[mesh.indices[index * 3] as usize];
                assert!(
                    face.length() < 1e-5 || face.dot(vertex.normal) > 0.0,
                    "{shape:?} face {index} opposes its normal"
                );
            }
            assert!(volume > 0.1, "{shape:?} volume {volume}");
        }
    }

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
