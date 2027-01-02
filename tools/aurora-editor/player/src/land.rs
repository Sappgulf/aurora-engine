//! Draws terrain and scattered plants, and finds where a ray meets them.
use crate::viewport;
use aurora_engine::{
    Color, Material3D, MaterialMaps, Mesh3D, Mesh3DHandle, MeshDraw3D, MeshVertex, Renderer,
    Texture, TextureHandle,
};
use aurora_project::{Evaluated, Ground, Id, Plant, Scatter, Sprout, Terrain};
use glam::{Mat4, Vec2, Vec3};
use std::collections::BTreeMap;
use std::f32::consts::TAU;

/// Grid cells along each side of one terrain mesh.
const CHUNK: u32 = 32;
/// Shader pattern that adds fine grain to ground colors.
const GROUND_DETAIL: u8 = 8;
/// Bends in the wind and lets light through.
const FOLIAGE: u8 = 9;

struct Chunk {
    corner: (u32, u32),
    mesh: Mesh3DHandle,
}

struct Field {
    drawn: Terrain,
    chunks: Vec<Chunk>,
    colors: TextureHandle,
    used: bool,
}

struct Thicket {
    scatter: Scatter,
    terrain: Option<Terrain>,
    extent: Vec2,
    meshes: Vec<Mesh3DHandle>,
    used: bool,
}

#[derive(Default)]
pub struct Land {
    fields: BTreeMap<(Id, Id), Field>,
    thickets: BTreeMap<(Id, Id, usize), Thicket>,
    palette: Option<TextureHandle>,
}

fn chunk_vertices(terrain: &Terrain, (cx, cz): (u32, u32)) -> Vec<MeshVertex> {
    let last = terrain.resolution - 1;
    let mut out = Vec::with_capacity((CHUNK as usize + 1).pow(2));
    for z in cz..=(cz + CHUNK).min(last) {
        for x in cx..=(cx + CHUNK).min(last) {
            out.push(MeshVertex {
                position: terrain.point(x, z),
                normal: terrain.normal(x, z),
                uv: (Vec2::new(x as f32, z as f32) + 0.5) / terrain.resolution as f32,
            });
        }
    }
    out
}

fn chunk_mesh(terrain: &Terrain, corner: (u32, u32)) -> Mesh3D {
    let last = terrain.resolution - 1;
    let wide = (corner.0 + CHUNK).min(last) - corner.0;
    let deep = (corner.1 + CHUNK).min(last) - corner.1;
    let mut indices = Vec::with_capacity((wide * deep * 6) as usize);
    for z in 0..deep {
        for x in 0..wide {
            let a = z * (wide + 1) + x;
            let (b, c) = (a + 1, a + wide + 1);
            indices.extend([a, c, b, b, c, c + 1]);
        }
    }
    Mesh3D {
        vertices: chunk_vertices(terrain, corner),
        indices,
    }
}

fn ground_color(ground: Ground, steepness: f32) -> [f32; 3] {
    const GRASS: [f32; 3] = [112.0, 152.0, 78.0];
    const ROCK: [f32; 3] = [142.0, 137.0, 130.0];
    match ground {
        Ground::Natural => {
            let rock = ((steepness - 0.18) / 0.16).clamp(0.0, 1.0);
            [0, 1, 2].map(|i| GRASS[i] + (ROCK[i] - GRASS[i]) * rock)
        }
        Ground::Grass => GRASS,
        Ground::Dirt => [140.0, 116.0, 90.0],
        Ground::Rock => ROCK,
        Ground::Sand => [206.0, 184.0, 136.0],
        Ground::Snow => [232.0, 238.0, 244.0],
        Ground::Gravel => [158.0, 151.0, 138.0],
        Ground::Clay => [179.0, 104.0, 71.0],
        Ground::Moss => [88.0, 113.0, 61.0],
        Ground::Ice => [138.0, 184.0, 207.0],
        Ground::Silt => [154.0, 128.0, 91.0],
        Ground::Basalt => [87.0, 95.0, 108.0],
    }
}

/// One texel per grid point, so painting blends across a cell.
fn ground_texture(renderer: &mut Renderer, terrain: &Terrain) -> TextureHandle {
    let side = terrain.resolution;
    let mut pixels = Vec::with_capacity((side * side * 4) as usize);
    for z in 0..side {
        for x in 0..side {
            let point = terrain.point(x, z);
            let ground = terrain.ground(Vec2::new(point.x, point.z));
            let color = ground_color(ground, 1.0 - terrain.normal(x, z).y);
            // Broad patches keep large fields from looking flat.
            let patch = (point.x * 0.21 + (point.z * 0.13).sin() * 2.0).sin()
                * (point.z * 0.17 + (point.x * 0.11).cos() * 2.0).sin();
            let shade = 1.0 + patch * 0.07;
            pixels.extend(color.map(|value| (value * shade).clamp(0.0, 255.0) as u8));
            pixels.push(255);
        }
    }
    let texture = Texture::from_rgba(&renderer.gpu(), side, side, &pixels, "Ground");
    renderer.add_texture(texture)
}

const ROUGH: Material3D = Material3D {
    base_color: Color::WHITE,
    metallic: 0.0,
    roughness: 0.94,
    emissive: Color::BLACK,
};

/// Where plants stand on an object that has no terrain: on top of its shape.
/// Plants keep their own proportions, so the object's scale only sets the area.
pub fn footing(part: &Evaluated<'_>) -> (Mat4, Vec2) {
    if part.item.components.terrain.is_some() {
        return (part.matrix, Vec2::ONE);
    }
    let (scale, rotation, position) = part.matrix.to_scale_rotation_translation();
    let top = part
        .item
        .components
        .mesh
        .map_or(0.0, |mesh| viewport::shape_bounds(mesh.shape).1.y);
    let position = position + rotation * Vec3::Y * top * scale.y;
    (
        Mat4::from_rotation_translation(rotation, position),
        Vec2::new(scale.x, scale.z).abs(),
    )
}

impl Land {
    pub fn draw(
        &mut self,
        renderer: &mut Renderer,
        part: &Evaluated<'_>,
        terrain: Option<&Terrain>,
    ) {
        let key = (part.owner, part.item.id);
        if let Some(terrain) = terrain {
            self.draw_terrain(renderer, key, part.matrix, terrain);
        }
        for (layer, &scatter) in part.item.components.scatter.iter().enumerate() {
            self.draw_scatter(renderer, (key.0, key.1, layer), part, scatter, terrain);
        }
    }

    fn draw_terrain(
        &mut self,
        renderer: &mut Renderer,
        key: (Id, Id),
        matrix: Mat4,
        terrain: &Terrain,
    ) {
        let reshaped = self.fields.get(&key).is_some_and(|field| {
            field.drawn.resolution != terrain.resolution || field.drawn.size != terrain.size
        });
        if reshaped {
            self.release_field(renderer, key);
        }
        let field = self.fields.entry(key).or_insert_with(|| {
            let corners = (0..terrain.resolution - 1).step_by(CHUNK as usize);
            let chunks = corners
                .clone()
                .flat_map(|z| corners.clone().map(move |x| (x, z)))
                .map(|corner| Chunk {
                    corner,
                    mesh: renderer.upload_moving_mesh3d(&chunk_mesh(terrain, corner)),
                })
                .collect();
            Field {
                drawn: terrain.clone(),
                chunks,
                colors: ground_texture(renderer, terrain),
                used: true,
            }
        });
        field.used = true;
        if !field.drawn.is(terrain) {
            for chunk in &field.chunks {
                let before = chunk_vertices(&field.drawn, chunk.corner);
                let after = chunk_vertices(terrain, chunk.corner);
                if before != after {
                    renderer.update_mesh3d(chunk.mesh, &after);
                }
            }
            renderer.release_texture(field.colors);
            field.colors = ground_texture(renderer, terrain);
            field.drawn = terrain.clone();
        }
        for chunk in &field.chunks {
            renderer.draw_mesh3d(MeshDraw3D {
                mesh: chunk.mesh,
                transform: matrix,
                material: ROUGH,
                maps: MaterialMaps {
                    base_color: Some(field.colors),
                    ..MaterialMaps::default()
                },
                surface: GROUND_DETAIL,
                casts_shadow: true,
            });
        }
    }

    fn draw_scatter(
        &mut self,
        renderer: &mut Renderer,
        key: (Id, Id, usize),
        part: &Evaluated<'_>,
        scatter: Scatter,
        terrain: Option<&Terrain>,
    ) {
        let (matrix, extent) = footing(part);
        let current = self.thickets.get(&key).is_some_and(|thicket| {
            thicket.scatter == scatter
                && thicket.extent == extent
                && match (&thicket.terrain, terrain) {
                    (Some(a), Some(b)) => a.is(b),
                    (None, None) => true,
                    _ => false,
                }
        });
        if !current {
            self.release_thicket(renderer, key);
            let meshes = plant_meshes(scatter.plant, &scatter.sprouts(terrain, extent))
                .iter()
                .map(|mesh| renderer.upload_mesh3d(mesh))
                .collect();
            let terrain = terrain.cloned();
            self.thickets.insert(
                key,
                Thicket {
                    scatter,
                    terrain,
                    extent,
                    meshes,
                    used: true,
                },
            );
        }
        let palette = *self.palette.get_or_insert_with(|| palette(renderer));
        let Some(thicket) = self.thickets.get_mut(&key) else {
            return;
        };
        thicket.used = true;
        for &mesh in &thicket.meshes {
            renderer.draw_mesh3d(MeshDraw3D {
                mesh,
                transform: matrix,
                material: ROUGH,
                maps: MaterialMaps {
                    base_color: Some(palette),
                    ..MaterialMaps::default()
                },
                surface: if scatter.plant == Plant::Rock {
                    0
                } else {
                    FOLIAGE
                },
                // Thousands of blades cost more shadow than they show.
                casts_shadow: !matches!(scatter.plant, Plant::Grass | Plant::Flowers),
            });
        }
    }

    fn release_field(&mut self, renderer: &mut Renderer, key: (Id, Id)) {
        if let Some(field) = self.fields.remove(&key) {
            for chunk in field.chunks {
                renderer.release_mesh3d(chunk.mesh);
            }
            renderer.release_texture(field.colors);
        }
    }

    fn release_thicket(&mut self, renderer: &mut Renderer, key: (Id, Id, usize)) {
        for mesh in self
            .thickets
            .remove(&key)
            .into_iter()
            .flat_map(|t| t.meshes)
        {
            renderer.release_mesh3d(mesh);
        }
    }

    /// Frees what was not drawn since the last call.
    pub fn sweep(&mut self, renderer: &mut Renderer) {
        let gone: Vec<_> = self
            .fields
            .iter_mut()
            .filter_map(|(key, field)| (!std::mem::take(&mut field.used)).then_some(*key))
            .collect();
        for key in gone {
            self.release_field(renderer, key);
        }
        let gone: Vec<_> = self
            .thickets
            .iter_mut()
            .filter_map(|(key, thicket)| (!std::mem::take(&mut thicket.used)).then_some(*key))
            .collect();
        for key in gone {
            self.release_thicket(renderer, key);
        }
    }
}

/// Fraction along `displacement` where it first meets the ground, all in the
/// terrain's own space.
pub fn terrain_hit(terrain: &Terrain, origin: Vec3, displacement: Vec3) -> Option<f64> {
    let half = terrain.size * 0.5;
    let (mut enter, mut leave) = (0.0_f32, 1.0_f32);
    for axis in [0, 2] {
        if displacement[axis].abs() < 1e-9 {
            if origin[axis].abs() > half {
                return None;
            }
            continue;
        }
        let a = (-half - origin[axis]) / displacement[axis];
        let b = (half - origin[axis]) / displacement[axis];
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
    }
    if enter > leave {
        return None;
    }
    let above = |t: f32| {
        let point = origin + displacement * t;
        point.y - terrain.surface(Vec2::new(point.x, point.z)).0
    };
    let flat = Vec2::new(displacement.x, displacement.z).length() * (leave - enter);
    let steps = (flat / (terrain.cell() * 0.5)).ceil().clamp(1.0, 2048.0) as u32;
    let start_above = above(enter) >= 0.0;
    let mut before = enter;
    for step in 1..=steps {
        let t = enter + (leave - enter) * step as f32 / steps as f32;
        if (above(t) >= 0.0) != start_above {
            let (mut low, mut high) = (before, t);
            for _ in 0..24 {
                let middle = (low + high) * 0.5;
                if (above(middle) >= 0.0) == start_above {
                    low = middle;
                } else {
                    high = middle;
                }
            }
            return Some(f64::from(high));
        }
        before = t;
    }
    None
}

// Plants share one palette: a column per material, running from its shaded
// tone to its lit one. How far across its column a vertex sits says how much
// it moves in the wind, so columns are wide and even.
const COLUMNS: u32 = 8;
const COLUMN_TEXELS: u32 = 16;
const SHADES: u32 = 32;
const BARK: u32 = 0;
const LEAF: u32 = 1;
const NEEDLE: u32 = 2;
const BLADE: u32 = 3;
const STONE: u32 = 4;
const PETAL: u32 = 5;

/// Texture coordinate for a material, lightness, and sway, all 0..=1.
fn paint(column: u32, light: f32, sway: f32) -> Vec2 {
    Vec2::new(
        (column as f32 + 0.08 + sway.clamp(0.0, 1.0) * 0.84) / COLUMNS as f32,
        0.03 + light.clamp(0.0, 1.0) * 0.94,
    )
}

fn palette(renderer: &mut Renderer) -> TextureHandle {
    const TONES: [[[f32; 3]; 2]; COLUMNS as usize] = [
        [[62.0, 48.0, 38.0], [134.0, 104.0, 78.0]],
        [[40.0, 74.0, 32.0], [150.0, 178.0, 78.0]],
        [[24.0, 54.0, 38.0], [92.0, 140.0, 84.0]],
        [[58.0, 84.0, 36.0], [172.0, 194.0, 96.0]],
        [[92.0, 90.0, 88.0], [168.0, 162.0, 152.0]],
        [[214.0, 150.0, 40.0], [255.0, 222.0, 110.0]],
        [[196.0, 70.0, 92.0], [252.0, 156.0, 168.0]],
        [[158.0, 150.0, 214.0], [240.0, 236.0, 255.0]],
    ];
    let mut pixels = Vec::new();
    for shade in 0..SHADES {
        let t = shade as f32 / (SHADES - 1) as f32;
        for [low, high] in TONES {
            let color = [0, 1, 2].map(|i| (low[i] + (high[i] - low[i]) * t) as u8);
            for _ in 0..COLUMN_TEXELS {
                pixels.extend(color);
                pixels.push(255);
            }
        }
    }
    let width = COLUMNS * COLUMN_TEXELS;
    let texture = Texture::from_rgba(&renderer.gpu(), width, SHADES, &pixels, "Plants");
    renderer.add_texture(texture)
}

/// Repeatable 0..1 value for part `k` of a plant.
fn random(seed: f32, k: usize) -> f32 {
    ((seed * 913.17 + k as f32 * 78.233).sin() * 43_758.547)
        .fract()
        .abs()
}

/// Evenly spread directions over a sphere.
fn spiral(i: usize, count: usize) -> Vec3 {
    let y = 1.0 - (i as f32 + 0.5) / count as f32 * 2.0;
    let ring = (1.0 - y * y).sqrt();
    let angle = i as f32 * 2.399_963;
    Vec3::new(angle.cos() * ring, y, angle.sin() * ring)
}

#[derive(Default)]
struct Builder {
    /// Detail of trees and bushes, 0..=1. Forests get by with less.
    lush: f32,
    vertices: Vec<MeshVertex>,
    indices: Vec<u32>,
}

impl Builder {
    fn shaded(&mut self, corners: [Vec3; 3], normals: [Vec3; 3], uvs: [Vec2; 3]) {
        let base = self.vertices.len() as u32;
        for ((position, normal), uv) in corners.into_iter().zip(normals).zip(uvs) {
            self.vertices.push(MeshVertex {
                position,
                normal: normal.normalize_or(Vec3::Y),
                uv,
            });
        }
        self.indices.extend([base, base + 1, base + 2]);
    }

    /// Tapered limb between two points.
    fn limb(&mut self, at: Mat4, from: Vec3, to: Vec3, base: f32, tip: f32, seed: f32) {
        const SIDES: u32 = 7;
        let along = (to - from).normalize_or(Vec3::Y);
        let side = along.any_orthonormal_vector();
        let other = along.cross(side);
        let ring = |i: u32| {
            let angle = i as f32 / SIDES as f32 * TAU;
            side * angle.cos() + other * angle.sin()
        };
        for i in 0..SIDES {
            let (a, b) = (ring(i), ring(i + 1));
            let points = [from + a * base, from + b * base, to + b * tip, to + a * tip]
                .map(|p| at.transform_point3(p));
            let [a, b] = [a, b].map(|n| at.transform_vector3(n));
            let light = 0.25 + 0.4 * random(seed, i as usize);
            let (low, high) = (paint(BARK, light * 0.7, 0.0), paint(BARK, light, 0.1));
            self.shaded(
                [points[0], points[1], points[2]],
                [a, b, b],
                [low, low, high],
            );
            self.shaded(
                [points[0], points[2], points[3]],
                [a, b, a],
                [low, high, high],
            );
        }
    }

    /// Loose ball of leaves around a dark core.
    fn foliage(&mut self, at: Mat4, center: Vec3, size: Vec3, seed: f32, count: usize, leaf: f32) {
        self.lump(at, center, size * 0.74, seed, 1, |up| {
            paint(LEAF, 0.05 + 0.22 * up, 0.2)
        });
        // Fewer leaves are larger, so a crown stays equally full.
        let count = (count as f32 * self.lush) as usize;
        let leaf = leaf / self.lush.sqrt();
        for i in 0..count {
            let out = spiral(i, count);
            let r = |k: usize| random(seed + i as f32 * 0.137, k);
            let spot = center + out * size * (0.78 + 0.34 * r(1));
            // Leaves face outward but never all alike.
            let tilt = Vec3::new(r(2) - 0.5, r(3) - 0.35, r(4) - 0.5) * 1.5;
            let facing = (out + tilt).normalize_or(Vec3::Y);
            let turn = r(5) * TAU;
            let side = facing.any_orthonormal_vector();
            let long = side * turn.cos() + facing.cross(side) * turn.sin();
            let wide = facing.cross(long);
            let half = leaf * (0.7 + 0.6 * r(6));
            let corners = [
                spot - long * half,
                spot + wide * half * 0.46 - long * half * 0.15 - facing * half * 0.14,
                spot + long * half,
                spot - wide * half * 0.46 - long * half * 0.15 - facing * half * 0.14,
            ]
            .map(|p| at.transform_point3(p));
            // Lit as one soft canopy rather than as separate cards.
            let normal = at.transform_vector3((out / size + Vec3::Y * 0.3).normalize());
            let light = 0.28 + 0.36 * (out.y * 0.5 + 0.5) + 0.36 * r(7);
            let uv = [
                paint(LEAF, light * 0.72, 0.3),
                paint(LEAF, light, 0.42),
                paint(LEAF, light * 1.08, 0.5),
                paint(LEAF, light, 0.42),
            ];
            let [a, b, c, d] = corners;
            let mut front = [a, b, c, d];
            let mut paints = uv;
            if (b - a).cross(c - a).dot(normal) < 0.0 {
                front = [a, d, c, b];
                paints = [uv[0], uv[3], uv[2], uv[1]];
            }
            let n = [normal; 3];
            self.shaded(
                [front[0], front[1], front[2]],
                n,
                [paints[0], paints[1], paints[2]],
            );
            self.shaded(
                [front[0], front[2], front[3]],
                n,
                [paints[0], paints[2], paints[3]],
            );
        }
    }

    /// Uneven sphere, smooth enough to light well. `tone` gets the height on
    /// it, 0..1.
    fn lump(
        &mut self,
        at: Mat4,
        center: Vec3,
        size: Vec3,
        seed: f32,
        detail: usize,
        tone: impl Fn(f32) -> Vec2,
    ) {
        let bump = |p: Vec3| {
            let q = p * 2.1 + seed * 31.0;
            let broad = (q.x * 1.3 + (q.y * 1.1).sin()).sin() * (q.z * 1.2 + q.y).cos();
            let fine = (p.x * 7.3 + seed * 9.0).sin() * (p.y * 6.1 + p.z * 5.7).sin();
            1.0 + 0.15 * broad + 0.05 * fine
        };
        // Octahedron faces split into a triangular grid.
        let split = 2 * detail + 2;
        for corner in 0..8 {
            let sign = |bit: usize| if corner >> bit & 1 == 0 { 1.0 } else { -1.0 };
            let (x, y, z) = (Vec3::X * sign(0), Vec3::Y * sign(1), Vec3::Z * sign(2));
            let flipped = sign(0) * sign(1) * sign(2) < 0.0;
            let point = |i: usize, j: usize| {
                let (u, v) = (i as f32 / split as f32, j as f32 / split as f32);
                let p = (x * u + z * v + y * (1.0 - u - v)).normalize();
                (p, p * bump(p) * size)
            };
            let mut add = |a: (usize, usize), b: (usize, usize), c: (usize, usize)| {
                let mut all = [point(a.0, a.1), point(c.0, c.1), point(b.0, b.1)];
                if flipped {
                    all.swap(1, 2);
                }
                let flat = (all[1].1 - all[0].1)
                    .cross(all[2].1 - all[0].1)
                    .normalize_or(all[0].0);
                let normals = all.map(|(p, _)| {
                    let round = (p / size).normalize();
                    at.transform_vector3(round * 0.45 + flat * 0.55)
                });
                let uv = all.map(|(p, _)| tone(p.y * 0.5 + 0.5));
                self.shaded(
                    all.map(|(_, q)| at.transform_point3(center + q)),
                    normals,
                    uv,
                );
            };
            for i in 0..split {
                for j in 0..split - i {
                    add((i, j), (i + 1, j), (i, j + 1));
                    if i + j + 1 < split {
                        add((i + 1, j), (i + 1, j + 1), (i, j + 1));
                    }
                }
            }
        }
    }

    fn blade(&mut self, at: Mat4, root: Vec3, out: Vec3, height: f32, lean: f32, light: f32) {
        let side = Vec3::new(-out.z, 0.0, out.x) * 0.02;
        let middle = root + out * lean * 0.3 + Vec3::Y * height * 0.58;
        let tip = root + out * lean + Vec3::Y * height;
        let points = [
            root - side,
            root + side,
            middle + side * 0.8,
            middle - side * 0.8,
            tip,
        ]
        .map(|p| at.transform_point3(p));
        // Grass is lit like the ground it grows from, so fields look even.
        let normal = at.transform_vector3(Vec3::Y + out * 0.25);
        let n = [normal; 3];
        let low = paint(BLADE, 0.22, 0.0);
        let mid = paint(BLADE, light * 0.6, 0.45);
        let top = paint(BLADE, light, 1.0);
        self.shaded([points[0], points[1], points[2]], n, [low, low, mid]);
        self.shaded([points[0], points[2], points[3]], n, [low, mid, mid]);
        self.shaded([points[3], points[2], points[4]], n, [mid, mid, top]);
    }

    fn plant(&mut self, plant: Plant, sprout: &Sprout) {
        let at = Mat4::from_translation(sprout.position)
            * Mat4::from_rotation_y(sprout.turn)
            * Mat4::from_scale(Vec3::splat(sprout.scale));
        let seed = sprout.tint;
        let r = |k: usize| random(seed, k);
        match plant {
            Plant::Grass => {
                for i in 0..22 {
                    let angle = i as f32 * 2.399_963 + seed * 5.0;
                    let out = Vec3::new(angle.cos(), 0.0, angle.sin());
                    let root = out * 0.7 * ((i as f32 + r(i)) / 22.0).sqrt();
                    let height = 0.2 + 0.2 * r(i + 20);
                    let lean = 0.05 + 0.13 * r(i + 40);
                    let light = 0.5 + 0.35 * r(i + 60) + 0.2 * seed;
                    self.blade(at, root, out, height, lean, light);
                }
            }
            Plant::Flowers => {
                let height = 0.24 + 0.14 * seed;
                let color = PETAL + (seed * 97.0) as u32 % 3;
                for i in 0..4 {
                    let angle = i as f32 * 1.9 + seed * 7.0;
                    let out = Vec3::new(angle.cos(), 0.0, angle.sin());
                    self.blade(at, out * 0.05, out, height * 0.6, 0.1, 0.5);
                }
                for flower in 0..3 {
                    let angle = flower as f32 * 2.2 + seed * 11.0;
                    let out = Vec3::new(angle.cos(), 0.0, angle.sin());
                    let tall = height * (0.8 + 0.3 * r(flower));
                    let head = out * 0.1 * flower as f32 + Vec3::Y * tall;
                    self.blade(at, head * Vec3::new(1.0, 0.0, 1.0), out, tall, 0.0, 0.5);
                    for i in 0..6 {
                        let turn = i as f32 / 6.0 * TAU;
                        let petal = |swing: f32, reach: f32, lift: f32| {
                            let (sin, cos) = (turn + swing).sin_cos();
                            head + Vec3::new(cos * reach, lift, -sin * reach)
                        };
                        let corners = [head, petal(-0.45, 0.042, 0.014), petal(0.45, 0.042, 0.014)]
                            .map(|p| at.transform_point3(p));
                        let (heart, edge) = (paint(color, 0.1, 1.0), paint(color, 0.95, 1.0));
                        self.shaded(corners, [Vec3::Y; 3], [heart, edge, edge]);
                        let corners = [
                            corners[1],
                            at.transform_point3(petal(0.0, 0.062, 0.02)),
                            corners[2],
                        ];
                        self.shaded(corners, [Vec3::Y; 3], [edge; 3]);
                    }
                }
            }
            Plant::Bush => {
                let size = Vec3::new(0.46, 0.38, 0.46);
                self.foliage(at, Vec3::Y * 0.3, size, seed, 420, 0.068);
                let beside = Vec3::new(0.36, 0.22, 0.14);
                self.foliage(at, beside, size * 0.68, seed + 0.31, 230, 0.062);
            }
            Plant::Tree => {
                let lean = Vec3::new(r(1) - 0.5, 0.0, r(2) - 0.5) * 0.35;
                let fork = Vec3::Y * 1.25 + lean;
                self.limb(at, Vec3::Y * -0.15, Vec3::Y * 0.25, 0.27, 0.16, seed);
                self.limb(at, Vec3::Y * 0.25, fork, 0.16, 0.115, seed + 0.1);
                let crown = fork + Vec3::Y * 1.35;
                self.limb(at, fork, crown, 0.11, 0.03, seed + 0.2);
                self.foliage(at, crown, Vec3::new(0.86, 0.74, 0.86), seed, 760, 0.1);
                let branches = 5;
                for i in 0..branches {
                    let angle = (i as f32 + 0.5 * r(i + 5)) / branches as f32 * TAU;
                    let reach = 0.72 + 0.3 * r(i + 10);
                    let lift = 0.45 + 0.6 * r(i + 15);
                    let end = fork + Vec3::new(angle.cos() * reach, lift, angle.sin() * reach);
                    self.limb(at, fork, end, 0.07, 0.025, seed + i as f32);
                    let size = Vec3::new(0.62, 0.5, 0.62) * (0.85 + 0.35 * r(i + 25));
                    self.foliage(at, end, size, seed + 0.17 * (i + 1) as f32, 430, 0.094);
                }
            }
            Plant::Pine => {
                self.limb(at, Vec3::Y * -0.15, Vec3::Y * 3.2, 0.16, 0.02, seed);
                let tiers = 9 + (8.0 * self.lush) as usize;
                for tier in 0..tiers {
                    let t = tier as f32 / (tiers - 1) as f32;
                    let y = 0.62 + 2.6 * t;
                    let reach = (1.08 - 0.98 * t) * (0.9 + 0.2 * r(tier));
                    let boughs = 17 - tier * 8 / tiers;
                    for i in 0..boughs {
                        let k = tier * 24 + i;
                        let angle =
                            (i as f32 + 0.6 * r(k)) / boughs as f32 * TAU + tier as f32 * 0.7;
                        self.bough(
                            at,
                            y,
                            angle,
                            reach * (0.82 + 0.3 * r(k + 300)),
                            t,
                            r(k + 600),
                        );
                    }
                }
            }
            Plant::Rock => {
                let size = Vec3::new(0.5 + 0.14 * r(1), 0.3 + 0.12 * r(2), 0.4 + 0.14 * r(3));
                self.lump(at, Vec3::Y * 0.1, size, seed, 3, |up| {
                    paint(STONE, 0.12 + 0.6 * up + 0.25 * (seed - 0.5), 0.0)
                });
            }
        }
    }

    /// Drooping pine branch: a ridge with needles hanging to both sides.
    fn bough(&mut self, at: Mat4, y: f32, angle: f32, reach: f32, high: f32, tint: f32) {
        let out = Vec3::new(angle.cos(), 0.0, angle.sin());
        let side = Vec3::new(-out.z, 0.0, out.x);
        let root = Vec3::Y * (y + 0.12);
        let middle = root + out * reach * 0.55 - Vec3::Y * (0.04 + reach * 0.1);
        let tip = root + out * reach - Vec3::Y * (0.16 + reach * 0.36);
        let light = 0.3 + 0.3 * tint + 0.2 * high;
        let (inner, mid, end) = (
            paint(NEEDLE, 0.02, 0.05),
            paint(NEEDLE, light, 0.2),
            paint(NEEDLE, light + 0.3, 0.4),
        );
        for sign in [-1.0, 1.0] {
            let hang = middle + side * sign * (0.05 + reach * 0.2) - Vec3::Y * (0.1 + reach * 0.16);
            let normal = at.transform_vector3(out * 0.7 + Vec3::Y * 0.75 + side * sign * 0.4);
            let mut upper = [root, middle, hang];
            let mut lower = [middle, tip, hang];
            if sign > 0.0 {
                upper.swap(1, 2);
                lower.swap(1, 2);
            }
            let uv = |swapped: bool, a, b, c| if swapped { [a, c, b] } else { [a, b, c] };
            let n = [normal; 3];
            self.shaded(
                upper.map(|p| at.transform_point3(p)),
                n,
                uv(sign > 0.0, inner, mid, end),
            );
            self.shaded(
                lower.map(|p| at.transform_point3(p)),
                n,
                uv(sign > 0.0, mid, end, end),
            );
        }
    }
}

/// Merges plants into a few meshes, grouped by place so that ones out of view
/// are skipped.
fn plant_meshes(plant: Plant, sprouts: &[Sprout]) -> Vec<Mesh3D> {
    let far = sprouts
        .iter()
        .map(|sprout| sprout.position.x.abs().max(sprout.position.z.abs()))
        .fold(1.0, f32::max);
    let tiles = if sprouts.len() > 400 { 8 } else { 3 };
    let mut groups: BTreeMap<(u32, u32), Builder> = BTreeMap::new();
    for sprout in sprouts {
        let tile = |v: f32| (((v / far * 0.5 + 0.5) * tiles as f32) as u32).min(tiles - 1);
        groups
            .entry((tile(sprout.position.x), tile(sprout.position.z)))
            .or_insert_with(|| Builder {
                lush: (150.0 / sprouts.len() as f32).clamp(0.25, 1.0),
                ..Builder::default()
            })
            .plant(plant, sprout);
    }
    groups
        .into_values()
        .map(|builder| Mesh3D {
            vertices: builder.vertices,
            indices: builder.indices,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use aurora_project::{Brush, Stroke};

    fn hill() -> Terrain {
        let mut terrain = Terrain::flat(40.0, 65);
        terrain
            .sculpt(&[Stroke {
                at: [5.0, -3.0],
                radius: 8.0,
                brush: Brush::Raise { amount: 4.0 },
            }])
            .unwrap();
        terrain
    }

    #[test]
    fn rays_meet_the_same_ground_that_is_drawn() {
        let terrain = hill();
        let down = terrain_hit(&terrain, Vec3::new(5.0, 20.0, -3.0), Vec3::NEG_Y * 40.0);
        let y = 20.0 - 40.0 * down.unwrap() as f32;
        assert!((y - terrain.surface(Vec2::new(5.0, -3.0)).0).abs() < 0.01 && y > 3.5);
        // Skimming the plain, the hill is what gets hit.
        let across = terrain_hit(&terrain, Vec3::new(-30.0, 1.5, -3.0), Vec3::X * 60.0).unwrap();
        let x = -30.0 + 60.0 * across as f32;
        assert!((-3.0..5.0).contains(&x), "{x}");
        assert_eq!(
            terrain_hit(&terrain, Vec3::new(-30.0, 9.0, 0.0), Vec3::X * 60.0),
            None
        );
        assert_eq!(
            terrain_hit(&terrain, Vec3::new(60.0, 9.0, 0.0), Vec3::NEG_Y * 60.0),
            None
        );
    }

    #[test]
    fn terrain_chunks_and_plants_face_outward() {
        let terrain = hill();
        let ground = chunk_mesh(&terrain, (32, 32));
        for plant in [Plant::Tree, Plant::Pine, Plant::Rock, Plant::Bush] {
            let sprout = Sprout {
                position: Vec3::ZERO,
                turn: 1.0,
                scale: 1.0,
                tint: 0.4,
            };
            for mesh in plant_meshes(plant, &[sprout]).iter().chain([&ground]) {
                let mut inward = 0;
                for corners in mesh.indices.chunks_exact(3) {
                    let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[corners[i] as usize]);
                    let face = (b.position - a.position).cross(c.position - a.position);
                    let outward = face.dot(a.normal + b.normal + c.normal) > 0.0;
                    inward += usize::from(!outward);
                }
                // Loose leaves may hang edge-on.
                assert!(inward * 3 * 50 <= mesh.indices.len(), "{plant:?} {inward}");
            }
        }
    }
}
