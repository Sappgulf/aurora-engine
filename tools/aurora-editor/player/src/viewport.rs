use aurora_engine::physics3d::cast_triangle;
use aurora_engine::screen_space::{Billboard, BillboardLook};
use aurora_engine::{
    font::{
        default_charset, layout_with_source, line_width_with, wrap_lines_with, Align, Font,
        GlyphAtlas,
    },
    Color, Material3D, MaterialMaps, Mesh3D, Mesh3DHandle, MeshDraw3D, MeshVertex, Renderer,
    Sprite, Texture, TextureHandle,
};
use aurora_project::{Entity, Evaluated, Id, ParticleLook, Particles, Shape, Surface, Terrain};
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

struct Primitive {
    shape: Shape,
    full: Mesh3DHandle,
    reduced: Option<([Mesh3DHandle; 2], [u32; 3])>,
    triangles: Vec<[Vec3; 3]>,
}

#[derive(Default)]
pub struct Viewport {
    shapes: Vec<Primitive>,
    pub detail: crate::detail::Detail,
    white: TextureHandle,
    grid: Option<Mesh3DHandle>,
    lettering: Option<Lettering>,
}

struct Lettering {
    font: Font,
    /// Rasterized at a small and a large size.
    sizes: Vec<(GlyphAtlas, TextureHandle)>,
}

impl Lettering {
    fn new(renderer: &mut Renderer) -> Option<Self> {
        let font = Font::from_bytes(include_bytes!("../cantarell.ttf").to_vec()).ok()?;
        let mut charset = default_charset();
        charset.extend('¡'..='ÿ');
        charset.extend("ŒœŠšŽžŸ‘“”—…€".chars());
        charset.sort_unstable();
        charset.dedup();
        let sizes = [26, 60]
            .map(|height| {
                let atlas = GlyphAtlas::build_with_charset(&font, &charset, height);
                let texture = Texture::from_rgba(
                    &renderer.gpu(),
                    atlas.width(),
                    atlas.height(),
                    atlas.pixels(),
                    "Lettering",
                );
                (atlas, renderer.add_texture(texture))
            })
            .into();
        Some(Self { font, sizes })
    }
}

fn caption_layout<'a>(
    font: &Font,
    text: &'a str,
    height: f32,
    max_width: f32,
    max_height: f32,
) -> (Vec<&'a str>, f32, f32) {
    let mut lines = Vec::new();
    for line in wrap_lines_with(font, text.trim(), height, max_width) {
        if line_width_with(font, line, height) <= max_width {
            lines.push(line);
            continue;
        }
        // The shared wrapper deliberately leaves oversized words intact.
        // HUD captions can break them at character boundaries to stay legible.
        let mut start = 0;
        for (end, _) in line.char_indices().skip(1) {
            let next = line[end..]
                .chars()
                .next()
                .map_or(end, |ch| end + ch.len_utf8());
            if line_width_with(font, &line[start..next], height) > max_width {
                lines.push(&line[start..end]);
                start = end;
            }
        }
        lines.push(&line[start..]);
    }
    let widest = lines
        .iter()
        .map(|line| line_width_with(font, line, height))
        .fold(0.0, f32::max);
    let scale = 1.0_f32
        .min(max_width / widest.max(1.0))
        .min(max_height / (lines.len().max(1) as f32 * height * 1.25));
    (lines, height * scale, widest * scale)
}

impl Viewport {
    pub fn new(renderer: &mut Renderer) -> Self {
        let shapes = SHAPES
            .map(|shape| {
                let mesh = shape_mesh(shape);
                let reduced = reduced_meshes(shape).map(|[medium, low]| {
                    let counts = [&mesh, &medium, &low].map(|m| (m.indices.len() / 3) as u32);
                    (
                        [
                            renderer.upload_mesh3d(&medium),
                            renderer.upload_mesh3d(&low),
                        ],
                        counts,
                    )
                });
                Primitive {
                    shape,
                    full: renderer.upload_mesh3d(&mesh),
                    reduced,
                    triangles: triangles(&mesh),
                }
            })
            .into();
        let grid = renderer.upload_mesh3d(&grid_mesh());
        let texture = Texture::solid(&renderer.gpu(), Color::WHITE);
        let white = renderer.add_texture(texture);
        Self {
            shapes,
            detail: Default::default(),
            white,
            grid: Some(grid),
            lettering: Lettering::new(renderer),
        }
    }

    pub fn draw_mesh(
        &mut self,
        renderer: &mut Renderer,
        part: &Evaluated<'_>,
        shape: Shape,
        material: Material3D,
        surface: Surface,
    ) {
        if let Some(primitive) = self.shapes.iter().find(|entry| entry.shape == shape) {
            let mesh = if let Some(([medium, low], counts)) = primitive.reduced {
                let level = self
                    .detail
                    .choose((part.owner, part.item.id), part.matrix, counts);
                [primitive.full, medium, low][level]
            } else {
                primitive.full
            };
            renderer.draw_mesh3d(MeshDraw3D {
                mesh,
                transform: part.matrix,
                material,
                maps: MaterialMaps::default(),
                surface: surface.shader_slot(),
                casts_shadow: !surface.is_water(),
            });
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
        let color = linear(particles.color);
        let color = Vec3::new(color.r, color.g, color.b);
        let look = match particles.look {
            ParticleLook::Glow => BillboardLook::Glow,
            ParticleLook::Fire => BillboardLook::Fire,
            ParticleLook::Smoke => BillboardLook::Smoke,
        };
        let (_, rotation, origin) = emitter.to_scale_rotation_translation();
        let mut used = 0;
        for particle in particles.at(seconds).take(budget) {
            let life = particle.life;
            let arrive = (life * 8.0).min(1.0);
            let (radius, light, opacity) = match particles.look {
                ParticleLook::Glow => (particle.size * 1.6, color * (1.0 + particles.glow), 1.0),
                ParticleLook::Fire => {
                    // Flames cool from their own color toward deep red.
                    let ember = color * Vec3::new(0.55, 0.4, 0.3);
                    let heat =
                        color.lerp(ember, life) * (0.6 + particles.glow * 0.45 * (1.0 - life));
                    let size = particles.size * (1.5 - life) * arrive;
                    (size, heat, (1.0 - life).powf(0.8) * 0.5)
                }
                ParticleLook::Smoke => (
                    particles.size * (0.6 + life * 2.2),
                    color * (0.6 + particles.glow),
                    arrive * (1.0 - life).powf(1.4) * 0.55,
                ),
            };
            if radius > 1e-3 {
                let mut position = origin + rotation * particle.offset - Vec3::Y * particle.drop;
                if look != BillboardLook::Glow {
                    // Air never moves in straight lines.
                    let sway = particle.seed * 40.0 + life * 5.0;
                    let drift = particles.size * life * 0.9;
                    position += Vec3::new(sway.sin(), 0.0, sway.cos()) * drift;
                }
                renderer.queue_billboard(Billboard {
                    position,
                    radius,
                    color: light.to_array(),
                    opacity,
                    look,
                    seed: particle.seed,
                    turn: particle.seed * 6.3 + life * 1.5,
                });
            }
            used += 1;
        }
        used
    }

    pub fn draw_splash(
        &self,
        renderer: &mut Renderer,
        fall: &crate::simulation::waterfall::Waterfall,
        seconds: f32,
        budget: usize,
    ) -> usize {
        let span = fall.width.clamp(0.2, 14.0);
        let power = fall.strength.sqrt();
        let across = Vec3::Y.cross(fall.outflow);
        let count = ((span * 8.0 * power).ceil() as usize).min(80).min(budget);
        for i in 0..count {
            let phase = seconds * 1.8 + i as f32 * 0.618_034;
            let life = phase.fract();
            let key = i as u32 + (phase.floor() as u32).wrapping_mul(107);
            let sample = |salt: u32| {
                let hashed = key.wrapping_add(salt).wrapping_mul(0x9e37_79b9);
                (hashed ^ (hashed >> 16)) as f32 / u32::MAX as f32
            };
            let side = sample(373) - 0.5;
            let lift = sample(593);
            let mist = i % 4 == 0;
            let position = fall.foot
                + across * (side * span * (0.88 + life * 0.4))
                + fall.outflow * ((0.1 + lift * 1.65) * power * life)
                + Vec3::Y * (0.04 + (0.34 + lift) * power * 4.0 * life * (1.0 - life));
            renderer.queue_billboard(Billboard {
                position,
                radius: if mist {
                    (0.14 + life * 0.55) * power
                } else {
                    0.018 + sample(709) * 0.047
                },
                color: if mist {
                    [0.81, 0.90, 0.94]
                } else {
                    [0.91, 0.97, 1.00]
                },
                opacity: if mist {
                    0.34 * life.sin() * (1.0 - life)
                } else {
                    (1.0 - life) * 0.92
                },
                look: if mist {
                    BillboardLook::Smoke
                } else {
                    BillboardLook::Droplet
                },
                seed: lift,
                turn: side * 1.9,
            });
        }
        count
    }

    /// Circle lying on whatever `height` describes, for the terrain brush.
    pub fn draw_ring(
        &self,
        renderer: &mut Renderer,
        vp: Mat4,
        size: Vec2,
        points: &[Vec3],
        color: Color,
    ) {
        for pair in points.windows(2) {
            if let (Some(a), Some(b)) = (project(vp, size, pair[0]), project(vp, size, pair[1])) {
                self.line(renderer, a, b, color, 2.0);
            }
        }
    }

    /// One line of text centred on `center` in screen pixels.
    pub fn draw_text(
        &self,
        renderer: &mut Renderer,
        text: &str,
        center: Vec2,
        pixel: f32,
        color: Color,
    ) {
        let Some(Lettering { font, sizes }) = &self.lettering else {
            return;
        };
        let height = pixel * 9.0;
        let (atlas, texture) = if height > 24.0 { &sizes[1] } else { &sizes[0] };
        let shrink = height / atlas.pixel_height() as f32;
        let width = line_width_with(font, text, atlas.pixel_height() as f32) * shrink;
        let origin = center + Vec2::new(-width, -height) * 0.5;
        let glyphs = layout_with_source(font, atlas, text, Vec2::ZERO, Align::Left, None);
        for (shift, color, z) in [
            (
                Vec2::new(0.0, 1.0),
                Color::rgba(0.0, 0.0, 0.0, color.a * 0.42),
                20.5,
            ),
            (Vec2::ZERO, color, 21.0),
        ] {
            for glyph in &glyphs {
                let corner = Vec2::new(glyph.screen_pos.x, -glyph.screen_pos.y) * shrink;
                let size = glyph.size * shrink;
                let at = renderer
                    .camera
                    .screen_to_world(origin + shift + corner + size * 0.5);
                let mut sprite = Sprite::new(at, size).with_color(color).with_z(z);
                (sprite.uv_min, sprite.uv_max) = (glyph.uv_min, glyph.uv_max);
                renderer.draw_sprite(*texture, sprite);
            }
        }
    }

    /// Centre wrapped text on a contrasting panel. Returns its bottom edge.
    pub fn draw_caption(
        &self,
        renderer: &mut Renderer,
        text: &str,
        center: Vec2,
        pixel: f32,
        color: Color,
    ) -> f32 {
        let Some(Lettering { font, .. }) = &self.lettering else {
            return center.y;
        };
        if text.trim().is_empty() {
            return center.y;
        }
        let surface = renderer.camera.viewport();
        let max_width = (surface.x * 0.86 - 26.0).clamp(1.0, 540.0);
        let max_height = (surface.y * 0.29 - 16.0).max(1.0);
        let (lines, height, width) = caption_layout(font, text, pixel * 9.0, max_width, max_height);
        let step = height * 1.25;
        let panel_height = step * lines.len() as f32 + 16.0;
        let center = Vec2::new(center.x, center.y.max(panel_height * 0.5 + 4.0));
        self.draw_rect(
            renderer,
            center,
            Vec2::new(width + 26.0, panel_height),
            Color::rgba(0.025, 0.043, 0.065, 0.88),
            20.0,
        );
        let y = center.y - (lines.len() as f32 - 1.0) * step * 0.5;
        for (index, line) in lines.into_iter().enumerate() {
            self.draw_text(
                renderer,
                line,
                Vec2::new(center.x, y + step * index as f32),
                height / 9.0,
                color,
            );
        }
        center.y + panel_height * 0.5
    }

    /// Screen rectangle over everything else.
    fn draw_rect(&self, renderer: &mut Renderer, center: Vec2, size: Vec2, color: Color, z: f32) {
        let position = renderer.camera.screen_to_world(center);
        let sprite = Sprite::new(position, size).with_color(color).with_z(z);
        renderer.draw_sprite(self.white, sprite);
    }

    /// Hearts as solid blocks, or one long bar when there would be too many.
    pub fn draw_health(&self, renderer: &mut Renderer, at: Vec2, pixel: f32, now: f32, max: f32) {
        let full = Color::rgb(0.93, 0.25, 0.29);
        let empty = Color::rgba(0.02, 0.025, 0.035, 0.8);
        let blocks = if max <= 10.0 {
            max.ceil().max(1.0)
        } else {
            1.0
        };
        let size = if blocks > 1.0 {
            Vec2::new(pixel * 8.0, pixel * 7.0)
        } else {
            Vec2::new(pixel * 60.0, pixel * 6.0)
        };
        let each = max / blocks;
        for block in 0..blocks as usize {
            let corner = at + Vec2::X * (size.x + pixel * 2.0) * block as f32;
            let center = corner + size * 0.5;
            self.draw_rect(
                renderer,
                center,
                size + Vec2::splat(pixel * 2.0),
                empty,
                20.0,
            );
            let share = ((now - each * block as f32) / each).clamp(0.0, 1.0);
            if share > 0.0 {
                let filled = Vec2::new(size.x * share, size.y);
                self.draw_rect(renderer, corner + filled * 0.5, filled, full, 21.0);
            }
        }
    }

    /// Small health bar floating at a point in the world.
    pub fn draw_bar(&self, renderer: &mut Renderer, vp: Mat4, size: Vec2, at: Vec3, share: f32) {
        let Some(center) = project(vp, size, at) else {
            return;
        };
        let bar = Vec2::new(44.0, 5.0);
        self.draw_rect(
            renderer,
            center,
            bar + 2.0,
            Color::rgba(0.02, 0.025, 0.035, 0.8),
            18.0,
        );
        let filled = Vec2::new(bar.x * share, bar.y);
        let left = center - Vec2::X * (bar.x - filled.x) * 0.5;
        self.draw_rect(renderer, left, filled, Color::rgb(0.95, 0.55, 0.25), 19.0);
    }

    pub fn draw_stick(&self, renderer: &mut Renderer, base: Vec2, thumb: Vec2, reach: f32) {
        let ring = Color::rgba(0.9, 0.93, 0.96, 0.28);
        let corners: Vec<_> = (0..=24)
            .map(|i| base + Vec2::from_angle(i as f32 * std::f32::consts::TAU / 24.0) * reach)
            .collect();
        for pair in corners.windows(2) {
            self.line(renderer, pair[0], pair[1], ring, 3.0);
        }
        self.draw_rect(
            renderer,
            base + thumb,
            Vec2::splat(44.0),
            Color::rgba(0.9, 0.93, 0.96, 0.4),
            20.0,
        );
    }

    /// Fraction along `displacement` where it first touches the visible shape.
    pub fn shape_hit(&self, shape: Shape, origin: Vec3, displacement: Vec3) -> Option<f64> {
        let (min, max) = shape_bounds(shape);
        ray_box(origin - (min + max) * 0.5, displacement, (max - min) * 0.5)?;
        let triangles = &self
            .shapes
            .iter()
            .find(|entry| entry.shape == shape)?
            .triangles;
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
            renderer.queue_shadowless_mesh3d(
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
    terrain_hit: impl Fn(&Terrain, Vec3, Vec3) -> Option<f64>,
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
    let (start, delta) = pointer_ray(vp, size, pointer);
    first_hit(evaluated, start, delta, model_hit, shape_hit, terrain_hit).map(|(_, id)| id)
}

/// World-space start and displacement of the ray under a screen point.
pub fn pointer_ray(vp: Mat4, size: Vec2, pointer: Vec2) -> (Vec3, Vec3) {
    let inv = vp.inverse();
    let ndc = (pointer / size * 2.0 - Vec2::ONE) * Vec2::new(1.0, -1.0);
    let start = inv.project_point3(ndc.extend(0.0));
    (start, inv.project_point3(ndc.extend(1.0)) - start)
}

/// Fraction along the ray and owner of the first visible thing it meets.
pub fn first_hit(
    evaluated: &[Evaluated<'_>],
    start: Vec3,
    delta: Vec3,
    model_hit: impl Fn(Id, Vec3, Vec3) -> Option<f64>,
    shape_hit: impl Fn(Shape, Vec3, Vec3) -> Option<f64>,
    terrain_hit: impl Fn(&Terrain, Vec3, Vec3) -> Option<f64>,
) -> Option<(f64, Id)> {
    evaluated
        .iter()
        .filter_map(|part| {
            let inverse = part.matrix.inverse();
            let origin = inverse.transform_point3(start);
            let direction = inverse.transform_vector3(delta);
            let components = &part.item.components;
            let model = components
                .model
                .and_then(|id| model_hit(id, origin, direction));
            let primitive = components
                .mesh
                .and_then(|mesh| shape_hit(mesh.shape, origin, direction));
            let ground = components
                .terrain
                .as_ref()
                .and_then(|terrain| terrain_hit(terrain, origin, direction));
            model
                .into_iter()
                .chain(primitive)
                .chain(ground)
                .min_by(f64::total_cmp)
                .map(|fraction| (fraction, part.owner))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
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
        && components.terrain.is_none()
        && (components.light.is_some()
            || components.point_light.is_some()
            || components.camera.is_some()
            || components.player.is_some()
            || components.trigger.is_some()
            || components.sound.is_some()
            || !components.scatter.is_empty()
            || components.enemy.is_some()
            || !components.rules.is_empty()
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

fn reduced_meshes(shape: Shape) -> Option<[Mesh3D; 2]> {
    match shape {
        Shape::Sphere => Some([Mesh3D::uv_sphere(16, 10), Mesh3D::uv_sphere(8, 6)]),
        Shape::Torus => Some([torus(20, 10), torus(12, 6)]),
        Shape::Capsule => Some([capsule(16, 5), capsule(8, 3)]),
        _ => None,
    }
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
    #[test]
    fn cantarell_glyphs_share_a_baseline_with_room_for_descenders() {
        use aurora_engine::font::GlyphSource;

        let font = Font::from_bytes(include_bytes!("../cantarell.ttf").to_vec()).unwrap();
        let atlas = GlyphAtlas::build(&font, 26);
        let glyphs = layout_with_source(&font, &atlas, "Hep", Vec2::ZERO, Align::Left, None);
        let baseline = -font.ascent(26.0);
        assert!(glyphs[0].screen_pos.y > glyphs[1].screen_pos.y);
        assert!((glyphs[0].screen_pos.y - glyphs[0].size.y - baseline).abs() <= 1.0);
        assert!((glyphs[1].screen_pos.y - glyphs[1].size.y - baseline).abs() <= 1.0);
        assert!(glyphs[2].screen_pos.y - glyphs[2].size.y < baseline - 1.0);
        assert!(atlas
            .pixels()
            .chunks_exact(4)
            .any(|pixel| pixel == [255, 255, 255, 0]));
    }

    #[test]
    fn captions_wrap_words_and_fit_long_names_on_narrow_screens() {
        let font = Font::from_bytes(include_bytes!("../cantarell.ttf").to_vec()).unwrap();
        let (lines, _, width) = caption_layout(
            &font,
            "Reach the beacon before the signal goes dark.",
            22.0,
            174.0,
            120.0,
        );
        assert!(lines.len() > 1);
        assert_eq!(
            lines.join(" "),
            "Reach the beacon before the signal goes dark."
        );
        assert!(width <= 174.0);
        let long_word = "Wé".repeat(28);
        let (lines, height, width) = caption_layout(&font, &long_word, 22.0, 174.0, 180.0);
        assert_eq!(lines.concat(), long_word);
        assert!(lines.len() > 1);
        assert_eq!(height, 22.0);
        assert!(width <= 174.001);
    }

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
    fn reduced_geometry_keeps_silhouette_extents_and_full_pick_mesh() {
        for shape in [Shape::Sphere, Shape::Torus, Shape::Capsule] {
            let full = shape_mesh(shape);
            let mut previous = full.indices.len();
            for mesh in reduced_meshes(shape).unwrap() {
                assert!(mesh.indices.len() < previous);
                previous = mesh.indices.len();
                let (low, high) = shape_bounds(shape);
                for axis in AXES {
                    let positions = mesh.vertices.iter().map(|vertex| axis.dot(vertex.position));
                    assert!(
                        (positions.clone().fold(f32::MIN, f32::max) - axis.dot(high)).abs() < 0.025
                    );
                    assert!((positions.fold(f32::MAX, f32::min) - axis.dot(low)).abs() < 0.025);
                }
                for vertex in &mesh.vertices {
                    assert!(vertex.position.length() <= 0.5001 && vertex.normal.is_normalized());
                }
            }
            assert_eq!(shape_triangles(shape), triangles(&full));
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
