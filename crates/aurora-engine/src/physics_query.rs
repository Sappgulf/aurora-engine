//! Spatial queries over a snapshot of static 2D box colliders. Build once per
//! level (or after editing collision geometry), then share across queries.
//! Unlike the platform character controller, these boxes have no one-way rules.
//!
//! ```
//! use aurora_engine::{collision::Aabb, physics_query::*};
//! use glam::Vec2;
//! let wall = BoxCollider { id: 7, layers: 1, sensor: false,
//!     bounds: Aabb::new(Vec2::new(4., -3.), Vec2::new(5., 3.)) };
//! let world = CollisionIndex2D::build(vec![wall]).unwrap();
//! let player = Aabb::from_center_size(Vec2::ZERO, Vec2::splat(2.));
//! let query = world.sweep_aabb(player, Vec2::new(10., 0.), QueryFilter::default());
//! let hit = query.result.unwrap();
//! assert_eq!(hit.id, 7);
//! assert!((hit.fraction - 0.3).abs() < 1e-6); // stop at center x=3, not 4
//! ```
use crate::{collision::Aabb, physics2d::segment_box};
use glam::Vec2;
use std::{collections::HashSet, ops::Range};

/// Stable IDs are caller-assigned, e.g. a project entity ID. A collider matches
/// when at least one of its layer bits is included in the query mask.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxCollider {
    pub id: u64,
    pub bounds: Aabb,
    pub layers: u32,
    pub sensor: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryFilter {
    pub layers: u32,
    pub include_sensors: bool,
    pub exclude_id: Option<u64>,
}

impl Default for QueryFilter {
    fn default() -> Self {
        Self {
            layers: u32::MAX,
            include_sensors: false,
            exclude_id: None,
        }
    }
}

impl QueryFilter {
    fn matches(self, c: &BoxCollider) -> bool {
        self.layers & c.layers != 0
            && (self.include_sensors || !c.sensor)
            && self.exclude_id != Some(c.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastHit2D {
    pub id: u64,
    /// Normalized travel, from 0 at the start to 1 at the requested endpoint.
    pub fraction: f32,
    /// Position of the moving point, or *center* of the swept box at impact.
    pub position: Vec2,
    pub normal: Vec2,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct QueryStats {
    pub node_tests: usize,
    pub collider_tests: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueryResult<T> {
    pub result: T,
    pub stats: QueryStats,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndexError {
    DuplicateId(u64),
    InvalidBounds(u64),
}

impl std::fmt::Display for IndexError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateId(id) => write!(f, "duplicate 2D collider ID {id}"),
            Self::InvalidBounds(id) => write!(f, "invalid bounds for 2D collider {id}"),
        }
    }
}
impl std::error::Error for IndexError {}

struct Node {
    bounds: Aabb,
    layers: u32,
    solid_layers: u32,
    /// End of this subtree in depth-first storage. No traversal stack or
    /// per-query allocations for casts, even in completely overlapping scenes.
    end: usize,
    leaf: Range<usize>,
}

#[derive(Default)]
pub struct CollisionIndex2D {
    nodes: Vec<Node>,
    colliders: Vec<BoxCollider>,
}

fn valid(bounds: Aabb) -> bool {
    bounds.min.is_finite() && bounds.max.is_finite() && bounds.min.cmple(bounds.max).all()
}

fn midpoint(b: Aabb) -> Vec2 {
    b.min * 0.5 + b.max * 0.5
}

impl CollisionIndex2D {
    /// Reorders the owned snapshot into a median-split BVH. Empty input is valid.
    pub fn build(mut colliders: Vec<BoxCollider>) -> Result<Self, IndexError> {
        let mut ids = HashSet::with_capacity(colliders.len());
        for c in &colliders {
            if !valid(c.bounds) {
                return Err(IndexError::InvalidBounds(c.id));
            }
            if !ids.insert(c.id) {
                return Err(IndexError::DuplicateId(c.id));
            }
        }
        let mut nodes = Vec::new();
        if !colliders.is_empty() {
            branch(&mut colliders, 0, &mut nodes);
        }
        Ok(Self { nodes, colliders })
    }

    pub fn len(&self) -> usize {
        self.colliders.len()
    }
    pub fn is_empty(&self) -> bool {
        self.colliders.is_empty()
    }

    /// Inclusive intersection. Touching an edge counts. Result IDs are sorted
    /// independently of insertion order and BVH construction order.
    pub fn overlap(&self, area: Aabb, filter: QueryFilter) -> QueryResult<Vec<u64>> {
        let mut result = Vec::new();
        let mut stats = QueryStats::default();
        if valid(area) {
            let mut i = 0;
            while let Some(n) = self.nodes.get(i) {
                stats.node_tests += 1;
                if !n.matches(filter) || !area.intersects(n.bounds) {
                    i = n.end;
                    continue;
                }
                for c in &self.colliders[n.leaf.clone()] {
                    if filter.matches(c) {
                        stats.collider_tests += 1;
                        if area.intersects(c.bounds) {
                            result.push(c.id);
                        }
                    }
                }
                i += 1;
            }
        }
        result.sort_unstable();
        QueryResult { result, stats }
    }

    /// Find the first solid along origin + t × displacement, including both
    /// endpoints. For coincident contacts, the lower collider ID wins.
    /// Zero-length or initially overlapping casts report fraction 0.
    pub fn cast_segment(
        &self,
        origin: Vec2,
        displacement: Vec2,
        filter: QueryFilter,
    ) -> QueryResult<Option<CastHit2D>> {
        self.cast(origin, displacement, Vec2::ZERO, filter)
    }

    /// Continuous translation of a nonrotating box. Intersects *expanded*
    /// world bounds, so fast motion cannot tunnel through a thin collider.
    /// Invalid/non-finite inputs return no hit and zero tests.
    pub fn sweep_aabb(
        &self,
        moving: Aabb,
        displacement: Vec2,
        filter: QueryFilter,
    ) -> QueryResult<Option<CastHit2D>> {
        if !valid(moving) {
            return QueryResult {
                result: None,
                stats: QueryStats::default(),
            };
        }
        self.cast(
            midpoint(moving),
            displacement,
            moving.max * 0.5 - moving.min * 0.5,
            filter,
        )
    }

    fn cast(
        &self,
        origin: Vec2,
        delta: Vec2,
        half: Vec2,
        filter: QueryFilter,
    ) -> QueryResult<Option<CastHit2D>> {
        let mut result: Option<CastHit2D> = None;
        let mut stats = QueryStats::default();
        if origin.is_finite() && delta.is_finite() && (origin + delta).is_finite() {
            let expand = |b: Aabb| Aabb {
                min: b.min - half,
                max: b.max + half,
            };
            let mut i = 0;
            while let Some(n) = self.nodes.get(i) {
                stats.node_tests += 1;
                let crosses = n.matches(filter)
                    && segment_box(expand(n.bounds), origin, delta)
                        .is_some_and(|(t, _)| result.is_none_or(|best| t <= best.fraction));
                if !crosses {
                    i = n.end;
                    continue;
                }
                for c in &self.colliders[n.leaf.clone()] {
                    if !filter.matches(c) {
                        continue;
                    }
                    stats.collider_tests += 1;
                    if let Some((fraction, normal)) = segment_box(expand(c.bounds), origin, delta) {
                        if result.is_none_or(|best| {
                            fraction < best.fraction
                                || (fraction == best.fraction && c.id < best.id)
                        }) {
                            result = Some(CastHit2D {
                                id: c.id,
                                fraction,
                                normal,
                                position: origin + delta * fraction,
                            });
                        }
                    }
                }
                i += 1;
            }
        }
        QueryResult { result, stats }
    }
}

impl Node {
    fn matches(&self, f: QueryFilter) -> bool {
        (if f.include_sensors {
            self.layers
        } else {
            self.solid_layers
        }) & f.layers
            != 0
    }
}

fn branch(items: &mut [BoxCollider], first: usize, nodes: &mut Vec<Node>) {
    let mut bounds = items[0].bounds;
    let (mut layers, mut solid_layers) = (0, 0);
    for item in items.iter() {
        bounds.min = bounds.min.min(item.bounds.min);
        bounds.max = bounds.max.max(item.bounds.max);
        layers |= item.layers;
        if !item.sensor {
            solid_layers |= item.layers;
        }
    }
    let idx = nodes.len();
    nodes.push(Node {
        bounds,
        layers,
        solid_layers,
        end: 0,
        leaf: 0..0,
    });
    if items.len() <= 4 {
        nodes[idx].leaf = first..first + items.len();
    } else {
        let size = bounds.size();
        let axis = usize::from(size.y > size.x);
        let mid = items.len() / 2;
        items.select_nth_unstable_by(mid, |a, b| {
            midpoint(a.bounds)[axis]
                .total_cmp(&midpoint(b.bounds)[axis])
                .then_with(|| a.id.cmp(&b.id))
        });
        let (a, b) = items.split_at_mut(mid);
        branch(a, first, nodes);
        branch(b, first + mid, nodes);
    }
    nodes[idx].end = nodes.len();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(id: u64, x: f32, y: f32) -> BoxCollider {
        BoxCollider {
            id,
            layers: 1,
            sensor: false,
            bounds: Aabb::new(Vec2::new(x, y), Vec2::new(x + 1., y + 1.)),
        }
    }

    #[test]
    fn masks_sensors_self_and_stable_ties() {
        let mut trigger = square(7, 1., 0.);
        trigger.sensor = true;
        let mut other = square(8, 2., 0.);
        other.layers = 2;
        let mut colliders = vec![
            square(40, 3., 0.),
            trigger,
            square(30, 3., 0.),
            other,
            square(50, 9., 0.),
        ];
        for _ in 0..2 {
            let i = CollisionIndex2D::build(colliders.clone()).unwrap();
            let filter = QueryFilter {
                layers: 1,
                ..Default::default()
            };
            let cast = |f| {
                i.cast_segment(Vec2::new(0., 0.5), Vec2::X * 10., f)
                    .result
                    .unwrap()
                    .id
            };
            assert_eq!(cast(filter), 30);
            assert_eq!(
                cast(QueryFilter {
                    exclude_id: Some(30),
                    ..filter
                }),
                40
            );
            assert_eq!(
                cast(QueryFilter {
                    include_sensors: true,
                    ..filter
                }),
                7
            );
            assert_eq!(
                cast(QueryFilter {
                    layers: 2,
                    ..filter
                }),
                8
            );
            assert_eq!(
                i.overlap(Aabb::new(Vec2::ZERO, Vec2::splat(20.)), filter)
                    .result,
                [30, 40, 50]
            );
            colliders.reverse();
        }
    }

    #[test]
    fn continuous_box_hits_thin_wall_in_both_directions() {
        let mut wall = square(6, 10., -1.);
        wall.bounds.max = Vec2::new(10.001, 1.);
        let i = CollisionIndex2D::build(vec![wall]).unwrap();
        for (origin, speed, expected, normal) in
            [(0., 1000., 9., -Vec2::X), (40., -1000., 11.001, Vec2::X)]
        {
            let b = Aabb::from_center_size(Vec2::X * origin, Vec2::splat(2.));
            let hit = i
                .sweep_aabb(b, Vec2::X * speed, QueryFilter::default())
                .result
                .unwrap();
            assert_eq!(hit.normal, normal);
            assert!((hit.position.x - expected).abs() < 1e-4);
        }
        let hit = i
            .cast_segment(Vec2::new(10., 0.), Vec2::ZERO, QueryFilter::default())
            .result
            .unwrap();
        assert_eq!(hit.fraction, 0.);
        assert_eq!(hit.normal, -Vec2::X);
        assert!(i
            .cast_segment(Vec2::ZERO, Vec2::X * 9.99, QueryFilter::default())
            .result
            .is_none());
        assert!(i
            .cast_segment(Vec2::ZERO, Vec2::X * 10., QueryFilter::default())
            .result
            .is_some());
    }

    #[test]
    fn empty_duplicate_invalid_and_zero_masks() {
        let a = square(3, 0., 0.);
        assert!(CollisionIndex2D::default().is_empty());
        assert_eq!(
            CollisionIndex2D::build(vec![a, a]).err(),
            Some(IndexError::DuplicateId(3))
        );
        for min in [Vec2::splat(f32::NAN), Vec2::splat(2.)] {
            let bad = Aabb {
                min,
                max: Vec2::ONE,
            };
            assert_eq!(
                CollisionIndex2D::build(vec![BoxCollider { bounds: bad, ..a }]).err(),
                Some(IndexError::InvalidBounds(3))
            );
            let i = CollisionIndex2D::build(vec![a]).unwrap();
            assert_eq!(
                i.sweep_aabb(bad, Vec2::ZERO, QueryFilter::default()).stats,
                QueryStats::default()
            );
            assert!(i
                .overlap(
                    a.bounds,
                    QueryFilter {
                        layers: 0,
                        ..Default::default()
                    }
                )
                .result
                .is_empty());
        }
    }

    fn grid(count: usize) -> Vec<BoxCollider> {
        (0..count)
            .map(|n| {
                let mut c = square(n as u64, (n % 64) as f32 * 4., (n / 64) as f32 * 4.);
                c.layers = 1 << (n % 5);
                c.sensor = n % 7 == 0;
                c
            })
            .collect()
    }

    #[test]
    fn sparse_queries_prune_a_4096_box_level() {
        let w = CollisionIndex2D::build(grid(4096)).unwrap();
        let f = QueryFilter {
            include_sensors: true,
            ..Default::default()
        };
        let query = w.cast_segment(Vec2::new(-2., 0.5), Vec2::X * 5., f);
        assert_eq!(query.result.unwrap().id, 0);
        let area = w.overlap(Aabb::new(Vec2::splat(99.9), Vec2::splat(101.)), f);
        assert_eq!(area.result, [1625]);
        for stats in [query.stats, area.stats] {
            assert!(
                stats.node_tests <= 40 && stats.collider_tests <= 8,
                "{stats:?}"
            );
        }
        println!(
            "4096 colliders: cast {:?}, overlap {:?}",
            query.stats, area.stats
        );
    }

    #[test]
    fn indexed_casts_and_overlaps_agree_with_linear_reference() {
        let all = grid(777);
        let index = CollisionIndex2D::build(all.clone()).unwrap();
        let mut seed = 1927u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / 16777216.
        };
        for pass in 0..384 {
            let center = Vec2::new(next() * 260. - 5., next() * 56. - 4.);
            let size = Vec2::new(next() * 8., next() * 8.);
            let moving = Aabb::from_center_size(center, size);
            let delta = Vec2::new(next() * 128. - 64., next() * 80. - 40.);
            let f = QueryFilter {
                layers: 1 << (pass % 5),
                include_sensors: pass % 3 != 0,
                exclude_id: Some(pass),
            };
            let overlap = index.overlap(moving, f);
            let want: Vec<u64> = all
                .iter()
                .filter(|c| f.matches(c) && moving.intersects(c.bounds))
                .map(|c| c.id)
                .collect();
            assert_eq!(overlap.result, want);
            let half = moving.max * 0.5 - moving.min * 0.5;
            let start = midpoint(moving);
            let want = all
                .iter()
                .filter(|c| f.matches(c))
                .filter_map(|c| {
                    let bounds = Aabb {
                        min: c.bounds.min - half,
                        max: c.bounds.max + half,
                    };
                    segment_box(bounds, start, delta).map(|(t, n)| (t, c.id, n))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let hit = index
                .sweep_aabb(moving, delta, f)
                .result
                .map(|h| (h.fraction, h.id, h.normal));
            assert_eq!(hit, want, "query {pass}");
        }
    }
}
