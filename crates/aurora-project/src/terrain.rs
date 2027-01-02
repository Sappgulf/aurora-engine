//! Sculpted ground and the plants and rocks scattered over it.
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Stored heights are whole centimetres.
const STEP: f32 = 0.01;
/// Most plants or rocks one scatter layer places.
pub const MAX_SCATTER: usize = 6000;
const MAX_STROKES: usize = 512;

/// Heights and ground cover on a square grid, centred on the object.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terrain {
    /// Units along each side.
    pub size: f32,
    /// Grid points along each side.
    pub resolution: u32,
    #[serde(with = "packed_heights")]
    heights: Arc<[i16]>,
    #[serde(with = "packed_ground")]
    ground: Arc<[u8]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[repr(u8)]
pub enum Ground {
    /// Grass that turns to rock where it is steep.
    #[default]
    Natural,
    Grass,
    Dirt,
    Rock,
    Sand,
    Snow,
    Gravel,
    Clay,
    Moss,
    Ice,
    Silt,
    Basalt,
}

impl Ground {
    fn read(value: u8) -> Self {
        match value {
            1 => Self::Grass,
            2 => Self::Dirt,
            3 => Self::Rock,
            4 => Self::Sand,
            5 => Self::Snow,
            6 => Self::Gravel,
            7 => Self::Clay,
            8 => Self::Moss,
            9 => Self::Ice,
            10 => Self::Silt,
            11 => Self::Basalt,
            _ => Self::Natural,
        }
    }
}

/// One dab of a brush at `at` (x, z) in the terrain's own space.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stroke {
    pub at: [f32; 2],
    pub radius: f32,
    pub brush: Brush,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tool", rename_all = "snake_case", deny_unknown_fields)]
pub enum Brush {
    /// Raise by `amount` units in the middle. Negative values dig.
    Raise {
        amount: f32,
    },
    Smooth {
        strength: f32,
    },
    /// Pull toward one height.
    Flatten {
        height: f32,
        strength: f32,
    },
    /// Rolling hills up to `amount` high, about `scale` units apart.
    Hills {
        amount: f32,
        scale: f32,
        seed: u32,
    },
    Paint {
        ground: Ground,
    },
}

impl Stroke {
    fn validate(self) -> Result<(), String> {
        let fits = |value: f32, limit: f32| value.is_finite() && value.abs() <= limit;
        let brush = match self.brush {
            Brush::Raise { amount } => fits(amount, 300.0),
            Brush::Smooth { strength } => (0.0..=1.0).contains(&strength),
            Brush::Flatten { height, strength } => {
                fits(height, 300.0) && (0.0..=1.0).contains(&strength)
            }
            Brush::Hills { amount, scale, .. } => {
                fits(amount, 300.0) && (1.0..=1000.0).contains(&scale)
            }
            Brush::Paint { .. } => true,
        };
        if !brush
            || !self.at.iter().all(|&v| fits(v, 1000.0))
            || !(0.1..=1500.0).contains(&self.radius)
        {
            return Err("Terrain stroke is out of range".into());
        }
        Ok(())
    }
}

fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    (h ^ (h >> 15)) as f32 / u32::MAX as f32
}

/// Smooth noise in 0..=1.
fn noise(at: Vec2, seed: u32) -> f32 {
    let cell = at.floor();
    let t = at - cell;
    let t = t * t * (Vec2::splat(3.0) - 2.0 * t);
    let corner = |x: i32, y: i32| hash(cell.x as i32 + x, cell.y as i32 + y, seed);
    let top = corner(0, 0) + (corner(1, 0) - corner(0, 0)) * t.x;
    let low = corner(0, 1) + (corner(1, 1) - corner(0, 1)) * t.x;
    top + (low - top) * t.y
}

impl Terrain {
    pub fn flat(size: f32, resolution: u32) -> Self {
        let count = (resolution * resolution) as usize;
        Self {
            size,
            resolution,
            heights: vec![0; count].into(),
            ground: vec![0; count].into(),
        }
    }

    pub(crate) fn validate(&self) -> Result<(), String> {
        let count = (self.resolution as usize).saturating_mul(self.resolution as usize);
        if !(4.0..=1000.0).contains(&self.size)
            || !(9..=257).contains(&self.resolution)
            || self.heights.len() != count
            || self.ground.len() != count
        {
            return Err("Terrain is out of range".into());
        }
        Ok(())
    }

    /// Whether both share the same data. Cheap, because edits replace it.
    pub fn is(&self, other: &Self) -> bool {
        self.size == other.size
            && self.resolution == other.resolution
            && Arc::ptr_eq(&self.heights, &other.heights)
            && Arc::ptr_eq(&self.ground, &other.ground)
    }

    /// Distance between grid points.
    pub fn cell(&self) -> f32 {
        self.size / (self.resolution - 1) as f32
    }

    pub fn point(&self, x: u32, z: u32) -> Vec3 {
        let at = Vec2::new(x as f32, z as f32) * self.cell() - Vec2::splat(self.size * 0.5);
        let height = f32::from(self.heights[(z * self.resolution + x) as usize]) * STEP;
        Vec3::new(at.x, height, at.y)
    }

    fn grid(&self, at: Vec2) -> Vec2 {
        ((at + Vec2::splat(self.size * 0.5)) / self.cell())
            .clamp(Vec2::ZERO, Vec2::splat((self.resolution - 1) as f32))
    }

    /// Height and upward direction of the surface at (x, z).
    pub fn surface(&self, at: Vec2) -> (f32, Vec3) {
        let grid = self.grid(at);
        let cell = grid.floor().min(Vec2::splat((self.resolution - 2) as f32));
        let t = grid - cell;
        let (x, z) = (cell.x as u32, cell.y as u32);
        let [a, b, c, d] =
            [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)].map(|(x, z)| self.point(x, z).y);
        // The same diagonal as the mesh, so objects sit exactly on it.
        let (height, along_x, along_z) = if t.x + t.y <= 1.0 {
            (a + (b - a) * t.x + (c - a) * t.y, b - a, c - a)
        } else {
            (
                d + (c - d) * (1.0 - t.x) + (b - d) * (1.0 - t.y),
                d - c,
                d - b,
            )
        };
        (
            height,
            Vec3::new(-along_x, self.cell(), -along_z).normalize(),
        )
    }

    pub fn normal(&self, x: u32, z: u32) -> Vec3 {
        let last = self.resolution - 1;
        let height = |x: u32, z: u32| self.point(x, z);
        let across = height((x + 1).min(last), z) - height(x.saturating_sub(1), z);
        let along = height(x, (z + 1).min(last)) - height(x, z.saturating_sub(1));
        along.cross(across).normalize_or(Vec3::Y)
    }

    pub fn ground(&self, at: Vec2) -> Ground {
        let grid = self.grid(at).round();
        Ground::read(self.ground[grid.y as usize * self.resolution as usize + grid.x as usize])
    }

    pub fn sculpt(&mut self, strokes: &[Stroke]) -> Result<(), String> {
        if strokes.is_empty() || strokes.len() > MAX_STROKES {
            return Err(format!("Send between 1 and {MAX_STROKES} terrain strokes"));
        }
        let mut heights = self.heights.to_vec();
        let mut ground = self.ground.to_vec();
        let side = self.resolution as usize;
        for stroke in strokes {
            stroke.validate()?;
            let before = heights.clone();
            let middle = Vec2::from(stroke.at);
            let reach = Vec2::splat(stroke.radius);
            let (low, high) = (
                self.grid(middle - reach).floor(),
                self.grid(middle + reach).ceil(),
            );
            for z in low.y as usize..=high.y as usize {
                for x in low.x as usize..=high.x as usize {
                    let at =
                        Vec2::new(x as f32, z as f32) * self.cell() - Vec2::splat(self.size * 0.5);
                    let distance = at.distance(middle) / stroke.radius;
                    if distance >= 1.0 {
                        continue;
                    }
                    let soft = (1.0 - distance * distance).powi(2);
                    let index = z * side + x;
                    let height = f32::from(before[index]) * STEP;
                    let next = match stroke.brush {
                        Brush::Raise { amount } => height + amount * soft,
                        Brush::Smooth { strength } => {
                            let mut sum = 0.0;
                            let mut count = 0.0;
                            for nz in z.saturating_sub(1)..=(z + 1).min(side - 1) {
                                for nx in x.saturating_sub(1)..=(x + 1).min(side - 1) {
                                    sum += f32::from(before[nz * side + nx]) * STEP;
                                    count += 1.0;
                                }
                            }
                            height + (sum / count - height) * strength * soft.sqrt()
                        }
                        Brush::Flatten {
                            height: to,
                            strength,
                        } => {
                            // A flat middle with a soft rim makes usable plateaus.
                            let rim = ((1.0 - distance) * 3.0).min(1.0);
                            height + (to - height) * strength * rim
                        }
                        Brush::Hills {
                            amount,
                            scale,
                            seed,
                        } => {
                            let p = at / scale + Vec2::splat(500.0);
                            let shape = noise(p, seed) * 0.6
                                + noise(p * 2.1, seed ^ 7) * 0.28
                                + noise(p * 4.3, seed ^ 19) * 0.12;
                            height + amount * shape * ((1.0 - distance) * 3.0).min(1.0)
                        }
                        Brush::Paint { ground: cover } => {
                            ground[index] = cover as u8;
                            continue;
                        }
                    };
                    heights[index] = (next / STEP).round().clamp(-30_000.0, 30_000.0) as i16;
                }
            }
        }
        self.heights = heights.into();
        self.ground = ground.into();
        Ok(())
    }

    /// Two triangles per cell, wound to face up.
    pub fn triangles(&self) -> Vec<[Vec3; 3]> {
        let mut out = Vec::with_capacity(2 * (self.resolution as usize - 1).pow(2));
        for z in 0..self.resolution - 1 {
            for x in 0..self.resolution - 1 {
                let [a, b, c, d] =
                    [(x, z), (x + 1, z), (x, z + 1), (x + 1, z + 1)].map(|(x, z)| self.point(x, z));
                out.push([a, c, b]);
                out.push([b, c, d]);
            }
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Plant {
    Grass,
    Flowers,
    Bush,
    Tree,
    Pine,
    Rock,
}

impl Plant {
    /// Radius and height of what characters bump into, if anything.
    pub fn trunk(self) -> Option<(f32, f32)> {
        match self {
            Self::Tree => Some((0.18, 2.4)),
            Self::Pine => Some((0.16, 2.0)),
            Self::Rock => Some((0.45, 0.6)),
            Self::Grass | Self::Flowers | Self::Bush => None,
        }
    }
}

/// Plants or rocks spread over a terrain, or over the object's own unit square.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scatter {
    pub plant: Plant,
    /// How many per 100 square units.
    pub density: f32,
    pub scale: f32,
    pub seed: u32,
    /// Only on this ground. Otherwise anywhere it would naturally grow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ground: Option<Ground>,
}

impl Default for Scatter {
    fn default() -> Self {
        Self {
            plant: Plant::Grass,
            density: 60.0,
            scale: 1.0,
            seed: 1,
            ground: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprout {
    pub position: Vec3,
    /// Radians around the vertical.
    pub turn: f32,
    pub scale: f32,
    /// Random value in 0..=1 for color variety.
    pub tint: f32,
}

impl Scatter {
    pub(crate) fn valid(self) -> bool {
        (0.0..=1000.0).contains(&self.density) && (0.05..=20.0).contains(&self.scale)
    }

    /// The same places every time for the same settings.
    pub fn sprouts(self, terrain: Option<&Terrain>, extent: Vec2) -> Vec<Sprout> {
        let extent = terrain.map_or(extent, |terrain| Vec2::splat(terrain.size));
        let wanted = (extent.x * extent.y / 100.0 * self.density) as usize;
        let count = wanted.min(MAX_SCATTER);
        // Low-discrepancy points avoid the clumps and holes of pure chance.
        let shift = Vec2::new(hash(1, 0, self.seed), hash(2, 0, self.seed));
        (0..count)
            .filter_map(|i| {
                let unit = Vec2::new(
                    (shift.x + i as f32 * 0.754_877_7).fract(),
                    (shift.y + i as f32 * 0.569_840_3).fract(),
                );
                let random = |k: i32| hash(i as i32, k, self.seed);
                let jitter = Vec2::new(random(3), random(4)) - Vec2::splat(0.5);
                let spacing = (extent.x * extent.y / count as f32).sqrt();
                let at = (unit - Vec2::splat(0.5)) * extent + jitter * spacing * 0.7;
                let at = at.clamp(extent * -0.495, extent * 0.495);
                let (height, up) = terrain.map_or((0.0, Vec3::Y), |terrain| terrain.surface(at));
                if let Some(terrain) = terrain {
                    let ground = terrain.ground(at);
                    let grows = match (self.ground, self.plant) {
                        (Some(only), _) => ground == only,
                        // Bare earth stays clear, for paths and starting places.
                        (None, Plant::Rock) => ground != Ground::Dirt,
                        (None, _) => {
                            matches!(ground, Ground::Natural | Ground::Grass) && up.y > 0.8
                        }
                    };
                    if !grows {
                        return None;
                    }
                }
                Some(Sprout {
                    position: Vec3::new(at.x, height, at.y),
                    turn: random(5) * std::f32::consts::TAU,
                    scale: self.scale * (0.7 + 0.6 * random(6)),
                    tint: random(7),
                })
            })
            .collect()
    }
}

mod packed_heights {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    use std::sync::Arc;

    pub fn serialize<S: Serializer>(values: &Arc<[i16]>, to: S) -> Result<S::Ok, S::Error> {
        let bytes: Vec<u8> = values.iter().flat_map(|v| v.to_le_bytes()).collect();
        to.serialize_str(&base64::encode(bytes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<[i16]>, D::Error> {
        let bytes = base64::decode(String::deserialize(from)?).map_err(D::Error::custom)?;
        Ok(bytes
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect())
    }
}

mod packed_ground {
    use serde::{de::Error, Deserialize, Deserializer, Serializer};
    use std::sync::Arc;

    pub fn serialize<S: Serializer>(values: &Arc<[u8]>, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&base64::encode(values))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Arc<[u8]>, D::Error> {
        base64::decode(String::deserialize(from)?)
            .map(Into::into)
            .map_err(D::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dab(at: [f32; 2], radius: f32, brush: Brush) -> Stroke {
        Stroke { at, radius, brush }
    }

    #[test]
    fn new_ground_types_round_trip_and_preserve_packed_ids() {
        for (ground, packed) in [
            (Ground::Gravel, 6),
            (Ground::Clay, 7),
            (Ground::Moss, 8),
            (Ground::Ice, 9),
            (Ground::Silt, 10),
            (Ground::Basalt, 11),
        ] {
            let mut terrain = Terrain::flat(20.0, 9);
            terrain
                .sculpt(&[dab([0.0, 0.0], 10.0, Brush::Paint { ground })])
                .unwrap();
            assert_eq!(terrain.ground[40], packed);
            let restored: Terrain =
                serde_json::from_str(&serde_json::to_string(&terrain).unwrap()).unwrap();
            assert_eq!(restored.ground(Vec2::ZERO), ground);
        }
    }

    #[test]
    fn sculpting_shapes_the_ground_and_survives_saving() {
        let mut land = Terrain::flat(40.0, 41);
        land.sculpt(&[
            dab([0.0, 0.0], 10.0, Brush::Raise { amount: 5.0 }),
            dab(
                [12.0, 0.0],
                6.0,
                Brush::Flatten {
                    height: -2.0,
                    strength: 1.0,
                },
            ),
            dab(
                [0.0, 0.0],
                4.0,
                Brush::Paint {
                    ground: Ground::Snow,
                },
            ),
        ])
        .unwrap();
        assert!((land.surface(Vec2::ZERO).0 - 5.0).abs() < 0.02);
        assert!((land.surface(Vec2::new(13.0, 0.0)).0 + 2.0).abs() < 0.02);
        assert_eq!(land.surface(Vec2::new(-18.0, -18.0)), (0.0, Vec3::Y));
        assert_eq!(land.ground(Vec2::ZERO), Ground::Snow);
        assert_eq!(land.ground(Vec2::new(9.0, 9.0)), Ground::Natural);
        let text = serde_json::to_string(&land).unwrap();
        let back: Terrain = serde_json::from_str(&text).unwrap();
        assert_eq!(back, land);
        assert!(back.validate().is_ok());
        assert!(land
            .triangles()
            .iter()
            .all(|[a, b, c]| (*b - *a).cross(*c - *a).y > 0.0));
        assert!(land.normal(20, 20).y > 0.9);
        assert!(land
            .sculpt(&[dab([0.0; 2], f32::NAN, Brush::Smooth { strength: 1.0 })])
            .is_err());
    }

    #[test]
    fn plants_grow_on_the_surface_where_they_belong() {
        let mut land = Terrain::flat(40.0, 41);
        land.sculpt(&[
            dab(
                [0.0, 0.0],
                60.0,
                Brush::Hills {
                    amount: 3.0,
                    scale: 12.0,
                    seed: 4,
                },
            ),
            dab(
                [0.0, 0.0],
                8.0,
                Brush::Paint {
                    ground: Ground::Dirt,
                },
            ),
        ])
        .unwrap();
        let grass = Scatter::default();
        let sprouts = grass.sprouts(Some(&land), Vec2::ONE);
        assert!(sprouts.len() > 500);
        assert_eq!(sprouts, grass.sprouts(Some(&land), Vec2::ONE));
        for sprout in &sprouts {
            let at = Vec2::new(sprout.position.x, sprout.position.z);
            assert!((land.surface(at).0 - sprout.position.y).abs() < 1e-3);
            assert_ne!(land.ground(at), Ground::Dirt);
        }
        let dense = Scatter {
            density: 1000.0,
            ..grass
        };
        assert!(dense.sprouts(None, Vec2::splat(500.0)).len() == MAX_SCATTER);
    }
}
