//! Reusable static 3D collision queries. These are geometry queries, not a
//! rigid-body solver; the caller owns collider lifetimes and simulation steps.
//!
//! ```
//! use aurora_engine::physics3d::{Aabb3, BoxCollider3D, CollisionIndex3D};
//! use aurora_engine::physics_query::QueryFilter;
//! use glam::Vec3;
//! let world = CollisionIndex3D::build(vec![BoxCollider3D {
//!     id: 9, layers: 1, sensor: false,
//!     bounds: Aabb3::new(Vec3::new(4., -1., -1.), Vec3::new(5., 1., 1.)),
//! }]).unwrap();
//! let moving = Aabb3::new(Vec3::splat(-0.5), Vec3::splat(0.5));
//! let hit = world.sweep_aabb(moving, Vec3::X * 10., QueryFilter::default()).result.unwrap();
//! assert_eq!(hit.id, 9);
//! assert!((hit.fraction - 0.35).abs() < 1e-12);
//! assert_eq!(hit.normal, -Vec3::X);
//! ```
use crate::physics_query::{QueryFilter, QueryResult, QueryStats};
use glam::{DVec3, Vec3};
use std::{collections::HashSet, ops::Range};

/// Ordered world-space axis-aligned bounds. Invalid inputs are rejected by
/// the index and query entry points; touching boundaries count as contact.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb3 {
    pub min: Vec3,
    pub max: Vec3,
}
impl Aabb3 {
    pub const fn new(min: Vec3, max: Vec3) -> Self {
        Self { min, max }
    }
    pub fn is_valid(self) -> bool {
        self.min.is_finite() && self.max.is_finite() && self.min.cmple(self.max).all()
    }
    pub fn intersects(self, other: Self) -> bool {
        self.is_valid() && other.is_valid() && self.intersects_valid(other)
    }
    fn intersects_valid(self, other: Self) -> bool {
        self.min.cmple(other.max).all() && other.min.cmple(self.max).all()
    }
    fn center(self) -> DVec3 {
        (self.min.as_dvec3() + self.max.as_dvec3()) * 0.5
    }
    fn half_extent(self) -> DVec3 {
        (self.max.as_dvec3() - self.min.as_dvec3()) * 0.5
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoxCollider3D {
    pub id: u64,
    pub bounds: Aabb3,
    pub layers: u32,
    pub sensor: bool,
}
impl BoxCollider3D {
    fn matches(self, filter: QueryFilter) -> bool {
        self.layers & filter.layers != 0
            && (filter.include_sensors || !self.sensor)
            && filter.exclude_id != Some(self.id)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CastHit3D {
    pub id: u64,
    /// Normalized travel, including both endpoints. Kept in f64 to preserve
    /// nearest ordering even for very long, thin, or near-parallel queries.
    pub fraction: f64,
    /// Point or swept box center at contact (not the surface contact point).
    pub position: Vec3,
    /// Entry face normal, zero for casts starting inside or on the boundary.
    pub normal: Vec3,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IndexError3D {
    DuplicateId(u64),
    InvalidBounds(u64),
}
impl std::fmt::Display for IndexError3D {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateId(id) => write!(f, "duplicate 3D collider ID {id}"),
            Self::InvalidBounds(id) => write!(f, "invalid bounds for 3D collider {id}"),
        }
    }
}
impl std::error::Error for IndexError3D {}

struct Node {
    bounds: Aabb3,
    layers: u32,
    solid_layers: u32,
    leaf: Range<usize>,
    end: usize,
}
impl Node {
    fn matches(&self, filter: QueryFilter) -> bool {
        (if filter.include_sensors {
            self.layers
        } else {
            self.solid_layers
        }) & filter.layers
            != 0
    }
}

/// Immutable median-split BVH. Build once for a static level or rebuild
/// after editing geometry. Querying a ray/box creates no heap allocations.
#[derive(Default)]
pub struct CollisionIndex3D {
    nodes: Vec<Node>,
    colliders: Vec<BoxCollider3D>,
}
impl CollisionIndex3D {
    pub fn build(mut colliders: Vec<BoxCollider3D>) -> Result<Self, IndexError3D> {
        let mut ids = HashSet::with_capacity(colliders.len());
        for c in &colliders {
            if !c.bounds.is_valid() {
                return Err(IndexError3D::InvalidBounds(c.id));
            }
            if !ids.insert(c.id) {
                return Err(IndexError3D::DuplicateId(c.id));
            }
        }
        let mut nodes = Vec::new();
        if !colliders.is_empty() {
            grow(&mut colliders, 0, &mut nodes);
        }
        Ok(Self { nodes, colliders })
    }
    pub fn len(&self) -> usize {
        self.colliders.len()
    }
    pub fn is_empty(&self) -> bool {
        self.colliders.is_empty()
    }

    /// Return stable ascending IDs; sensors are opt-in and self-ID can be excluded.
    pub fn overlap(&self, area: Aabb3, filter: QueryFilter) -> QueryResult<Vec<u64>> {
        let mut result = Vec::new();
        let mut stats = QueryStats::default();
        if area.is_valid() {
            let mut i = 0;
            while let Some(n) = self.nodes.get(i) {
                stats.node_tests += 1;
                if !n.matches(filter) || !area.intersects_valid(n.bounds) {
                    i = n.end;
                    continue;
                }
                for c in &self.colliders[n.leaf.clone()] {
                    if c.matches(filter) {
                        stats.collider_tests += 1;
                        if area.intersects_valid(c.bounds) {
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

    /// Closest hit along `origin + displacement * t`, t in [0,1]. Equal
    /// fractions resolve to the smallest stable collider ID.
    pub fn cast_segment(
        &self,
        origin: Vec3,
        displacement: Vec3,
        filter: QueryFilter,
    ) -> QueryResult<Option<CastHit3D>> {
        self.cast(
            origin.as_dvec3(),
            displacement.as_dvec3(),
            DVec3::ZERO,
            filter,
        )
    }

    /// All intersected collider bounds, ordered by entry fraction and then
    /// stable ID. Useful as a broadphase for exact mesh/triangle picking;
    /// callers can stop narrow-phase work once entry exceeds their best hit.
    pub fn segment_candidates(
        &self,
        origin: Vec3,
        displacement: Vec3,
        filter: QueryFilter,
    ) -> QueryResult<Vec<CastHit3D>> {
        let mut result = Vec::new();
        let mut stats = QueryStats::default();
        let p = origin.as_dvec3();
        let d = displacement.as_dvec3();
        if p.is_finite() && d.is_finite() && (p + d).as_vec3().is_finite() {
            let mut i = 0;
            while let Some(n) = self.nodes.get(i) {
                stats.node_tests += 1;
                if !n.matches(filter) || clip(n.bounds, p, d, DVec3::ZERO).is_none() {
                    i = n.end;
                    continue;
                }
                for c in &self.colliders[n.leaf.clone()] {
                    if !c.matches(filter) {
                        continue;
                    }
                    stats.collider_tests += 1;
                    if let Some((fraction, normal)) = clip(c.bounds, p, d, DVec3::ZERO) {
                        result.push(CastHit3D {
                            id: c.id,
                            fraction,
                            normal,
                            position: (p + d * fraction).as_vec3(),
                        });
                    }
                }
                i += 1;
            }
        }
        result.sort_unstable_by(|a, b| a.fraction.total_cmp(&b.fraction).then(a.id.cmp(&b.id)));
        QueryResult { result, stats }
    }

    /// Exact straight-line continuous translation of an axis-aligned box.
    /// Does not rotate the box or model dynamic response, sloped surfaces or
    /// triangle-level collisions. Invalid inputs return no hit and zero tests.
    pub fn sweep_aabb(
        &self,
        moving: Aabb3,
        displacement: Vec3,
        filter: QueryFilter,
    ) -> QueryResult<Option<CastHit3D>> {
        if !moving.is_valid() {
            return QueryResult {
                result: None,
                stats: QueryStats::default(),
            };
        }
        self.cast(
            moving.center(),
            displacement.as_dvec3(),
            moving.half_extent(),
            filter,
        )
    }

    fn cast(
        &self,
        origin: DVec3,
        delta: DVec3,
        half: DVec3,
        filter: QueryFilter,
    ) -> QueryResult<Option<CastHit3D>> {
        let mut result: Option<CastHit3D> = None;
        let mut stats = QueryStats::default();
        if origin.is_finite() && delta.is_finite() && (origin + delta).as_vec3().is_finite() {
            let mut i = 0;
            while let Some(n) = self.nodes.get(i) {
                stats.node_tests += 1;
                let crosses = n.matches(filter)
                    && clip(n.bounds, origin, delta, half)
                        .is_some_and(|(t, _)| result.is_none_or(|best| t <= best.fraction));
                if !crosses {
                    i = n.end;
                    continue;
                }
                for c in &self.colliders[n.leaf.clone()] {
                    if !c.matches(filter) {
                        continue;
                    }
                    stats.collider_tests += 1;
                    if let Some((fraction, normal)) = clip(c.bounds, origin, delta, half) {
                        if result.is_none_or(|best| {
                            fraction < best.fraction
                                || (fraction == best.fraction && c.id < best.id)
                        }) {
                            result = Some(CastHit3D {
                                id: c.id,
                                fraction,
                                normal,
                                position: (origin + delta * fraction).as_vec3(),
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

// Slab clipping in f64 avoids overflowing f32 bounds expansion and preserves
// small nonzero displacements. The parallel branch is deliberately exact.
fn clip(bounds: Aabb3, origin: DVec3, delta: DVec3, half: DVec3) -> Option<(f64, Vec3)> {
    let lo = bounds.min.as_dvec3() - half;
    let hi = bounds.max.as_dvec3() + half;
    let (mut enter, mut exit) = (0.0_f64, 1.0_f64);
    let mut normal = Vec3::ZERO;
    for axis in 0..3 {
        let d = delta[axis];
        let p = origin[axis];
        if d == 0.0 {
            if p < lo[axis] || p > hi[axis] {
                return None;
            }
            continue;
        }
        let a = (lo[axis] - p) / d;
        let b = (hi[axis] - p) / d;
        let t0 = a.min(b);
        let t1 = a.max(b);
        if t0 > enter {
            enter = t0;
            normal = Vec3::ZERO;
            normal[axis] = if d > 0.0 { -1.0 } else { 1.0 };
        }
        exit = exit.min(t1);
        if enter > exit {
            return None;
        }
    }
    Some((enter, normal))
}

fn grow(items: &mut [BoxCollider3D], first: usize, nodes: &mut Vec<Node>) {
    let mut bounds = items[0].bounds;
    let (mut layers, mut solid_layers) = (0, 0);
    for c in items.iter() {
        bounds.min = bounds.min.min(c.bounds.min);
        bounds.max = bounds.max.max(c.bounds.max);
        layers |= c.layers;
        if !c.sensor {
            solid_layers |= c.layers;
        }
    }
    let idx = nodes.len();
    nodes.push(Node {
        bounds,
        layers,
        solid_layers,
        leaf: 0..0,
        end: 0,
    });
    if items.len() <= 4 {
        nodes[idx].leaf = first..first + items.len();
    } else {
        let size = bounds.max.as_dvec3() - bounds.min.as_dvec3();
        let mut axis = 0;
        for candidate in 1..3 {
            if size[candidate] > size[axis] {
                axis = candidate;
            }
        }
        let mid = items.len() / 2;
        items.select_nth_unstable_by(mid, |a, b| {
            a.bounds.center()[axis]
                .total_cmp(&b.bounds.center()[axis])
                .then_with(|| a.id.cmp(&b.id))
        });
        let (a, b) = items.split_at_mut(mid);
        grow(a, first, nodes);
        grow(b, first + mid, nodes);
    }
    nodes[idx].end = nodes.len();
}

/// Double-sided, non-degenerate triangle/segment hit useful for precise mesh
/// picking after broadphase. Barycentrics follow the supplied vertex order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriangleHit3D {
    pub fraction: f64,
    pub position: Vec3,
    pub barycentric: DVec3,
    pub normal: Vec3,
    pub front_face: bool,
}
/// No result for coplanar, zero-length, non-finite or degenerate input.
/// Edge/vertex intersections count. Normal follows triangle winding.
pub fn cast_triangle(
    origin: Vec3,
    displacement: Vec3,
    vertices: [Vec3; 3],
) -> Option<TriangleHit3D> {
    if !origin.is_finite()
        || !displacement.is_finite()
        || !(origin + displacement).is_finite()
        || vertices.iter().any(|v| !v.is_finite())
    {
        return None;
    }
    let p = origin.as_dvec3();
    let d = displacement.as_dvec3();
    let a = vertices[0].as_dvec3();
    let e1 = vertices[1].as_dvec3() - a;
    let e2 = vertices[2].as_dvec3() - a;
    let h = d.cross(e2);
    let determinant = e1.dot(h);
    let scale = e1.length() * e2.length() * d.length();
    if scale == 0.0 || determinant.abs() <= scale * (16.0 * f64::EPSILON) {
        return None;
    }
    let inv = 1.0 / determinant;
    let s = p - a;
    let u = s.dot(h) * inv;
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    let t = e2.dot(q) * inv;
    let eps = 32.0 * f64::EPSILON;
    if u < -eps || v < -eps || u + v > 1.0 + eps || t < -eps || t > 1.0 + eps {
        return None;
    }
    let t = t.clamp(0.0, 1.0);
    let bary = DVec3::new(1.0 - u - v, u, v).max(DVec3::ZERO);
    let bary = bary / bary.element_sum();
    Some(TriangleHit3D {
        fraction: t,
        position: (p + d * t).as_vec3(),
        barycentric: bary,
        normal: e1.cross(e2).normalize().as_vec3(),
        front_face: determinant > 0.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(id: u64, min: Vec3) -> BoxCollider3D {
        BoxCollider3D {
            id,
            bounds: Aabb3::new(min, min + Vec3::ONE),
            layers: 1,
            sensor: false,
        }
    }
    fn index(c: Vec<BoxCollider3D>) -> CollisionIndex3D {
        CollisionIndex3D::build(c).unwrap()
    }
    fn full() -> QueryFilter {
        QueryFilter::default()
    }

    #[test]
    fn nearest_hits_from_every_axis_and_grazing_edges() {
        let tree = index(vec![cube(3, Vec3::ZERO)]);
        for axis in 0..3 {
            for sign in [-1., 1.] {
                let mut start = Vec3::splat(0.5);
                let mut motion = Vec3::ZERO;
                start[axis] += sign * 2.5;
                motion[axis] = -sign * 4.;
                let hit = tree.cast_segment(start, motion, full()).result.unwrap();
                assert_eq!(hit.id, 3);
                assert_eq!(hit.fraction, 0.5);
                let mut n = Vec3::ZERO;
                n[axis] = sign;
                assert_eq!(hit.normal, n);
            }
        }
        let start = Vec3::new(-1., 1., 0.);
        assert_eq!(
            tree.cast_segment(start, Vec3::X, full())
                .result
                .unwrap()
                .fraction,
            1.
        );
        assert!(tree
            .cast_segment(start + Vec3::Y * 0.001, Vec3::X * 3., full())
            .result
            .is_none());
        assert_eq!(
            tree.cast_segment(Vec3::splat(0.5), Vec3::ZERO, full())
                .result
                .unwrap()
                .normal,
            Vec3::ZERO
        );
        assert!(tree
            .cast_segment(Vec3::splat(2.), Vec3::ZERO, full())
            .result
            .is_none());
        assert_eq!(
            tree.cast_segment(Vec3::new(1., 0.5, 0.5), Vec3::X, full())
                .result
                .unwrap()
                .fraction,
            0.
        );
    }

    #[test]
    fn fast_boxes_do_not_tunnel_and_faces_are_inclusive() {
        let c = BoxCollider3D {
            bounds: Aabb3::new(Vec3::new(40., 0., 0.), Vec3::new(40.001, 1., 1.)),
            ..cube(1, Vec3::ZERO)
        };
        let tree = index(vec![c]);
        let moving = Aabb3::new(Vec3::new(-0.5, 0.5, 0.5), Vec3::new(0.5, 1., 1.));
        let hit = tree
            .sweep_aabb(moving, Vec3::X * 1000., full())
            .result
            .unwrap();
        assert!((hit.fraction - 0.0395).abs() < 1e-12);
        assert_eq!(hit.position, Vec3::new(39.5, 0.75, 0.75));
        assert_eq!(hit.normal, -Vec3::X);
        let moved_up = Aabb3::new(moving.min + Vec3::Y, moving.max + Vec3::Y);
        assert!(tree
            .sweep_aabb(moved_up, Vec3::X * 1000., full())
            .result
            .is_none());
        // The query expands the source by its actual half-extents, not its bounding sphere.
        let flat = Aabb3::new(Vec3::new(-0.5, 2., -50.), Vec3::new(0.5, 2.01, 50.));
        assert!(tree
            .sweep_aabb(flat, Vec3::X * 1000., full())
            .result
            .is_none());
    }

    #[test]
    fn filters_ids_and_invalid_bounds_fail_closed() {
        let trigger = BoxCollider3D {
            sensor: true,
            ..cube(1, Vec3::new(0., 0., 0.))
        };
        let other = BoxCollider3D {
            layers: 2,
            ..cube(2, Vec3::new(1., 0., 0.))
        };
        let mut cs = vec![
            cube(9, Vec3::new(2., 0., 0.)),
            trigger,
            other,
            cube(3, Vec3::new(2., 0., 0.)),
        ];
        let start = Vec3::new(-1., 0.5, 0.5);
        let delta = 5. * Vec3::X;
        let f = QueryFilter {
            layers: 1,
            ..full()
        };
        for _ in 0..2 {
            let tree = index(cs.clone());
            let id = |f| tree.cast_segment(start, delta, f).result.unwrap().id;
            assert_eq!(id(f), 3);
            assert_eq!(
                id(QueryFilter {
                    exclude_id: Some(3),
                    ..f
                }),
                9
            );
            assert_eq!(
                id(QueryFilter {
                    include_sensors: true,
                    ..f
                }),
                1
            );
            assert_eq!(id(QueryFilter { layers: 2, ..f }), 2);
            assert_eq!(
                tree.overlap(Aabb3::new(Vec3::ZERO, Vec3::splat(5.)), f)
                    .result,
                [3, 9]
            );
            let bad = tree.cast_segment(Vec3::splat(f32::NAN), delta, f);
            assert!(bad.result.is_none());
            assert_eq!(bad.stats, QueryStats::default());
            let bad = tree.sweep_aabb(Aabb3::new(Vec3::ONE, Vec3::ZERO), delta, f);
            assert!(bad.result.is_none());
            assert_eq!(bad.stats, QueryStats::default());
            cs.reverse();
        }
        assert!(matches!(
            CollisionIndex3D::build(vec![trigger, trigger]),
            Err(IndexError3D::DuplicateId(1))
        ));
        let invalid = BoxCollider3D {
            bounds: Aabb3::new(Vec3::ONE, Vec3::ZERO),
            ..trigger
        };
        assert!(matches!(
            CollisionIndex3D::build(vec![invalid]),
            Err(IndexError3D::InvalidBounds(1))
        ));
        let empty = index(vec![]);
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
        assert!(empty
            .cast_segment(Vec3::ZERO, Vec3::X, full())
            .result
            .is_none());
    }

    #[test]
    fn extreme_coordinates_and_tiny_nonzero_axis_are_not_rounded_away() {
        let tiny = cube(1, Vec3::ZERO);
        let tree = index(vec![tiny]);
        let hit = tree
            .cast_segment(
                Vec3::new(-1e-20, 0.5, 0.5),
                Vec3::new(2e-20, 0., 0.),
                full(),
            )
            .result
            .unwrap();
        assert_eq!(hit.fraction, 0.5);
        let huge = BoxCollider3D {
            bounds: Aabb3::new(Vec3::splat(-f32::MAX), Vec3::splat(f32::MAX)),
            ..tiny
        };
        let tree = index(vec![huge]);
        assert_eq!(
            tree.sweep_aabb(huge.bounds, Vec3::ZERO, full())
                .result
                .unwrap()
                .fraction,
            0.
        );
        assert!(tree
            .cast_segment(Vec3::splat(f32::MAX), Vec3::splat(f32::MAX), full())
            .result
            .is_none());
    }

    #[test]
    fn ordered_candidates_support_narrow_phase_through_nearer_empty_bounds() {
        let tree = index(vec![
            cube(9, Vec3::new(4., 0., 0.)),
            cube(5, Vec3::new(1., 0., 0.)),
            cube(2, Vec3::new(1., 0., 0.)),
        ]);
        let p = Vec3::new(0., 0.5, 0.5);
        let d = Vec3::X * 6.;
        let candidates = tree.segment_candidates(p, d, full());
        assert_eq!(
            candidates.result.iter().map(|h| h.id).collect::<Vec<_>>(),
            [2, 5, 9]
        );
        assert_eq!(
            candidates.result[0],
            tree.cast_segment(p, d, full()).result.unwrap()
        );
        assert_eq!(
            candidates
                .result
                .iter()
                .map(|h| h.fraction)
                .collect::<Vec<_>>(),
            [1. / 6., 1. / 6., 4. / 6.]
        );
        assert!(tree
            .segment_candidates(Vec3::splat(f32::NAN), d, full())
            .result
            .is_empty());
        let candidates = tree.segment_candidates(
            p,
            d,
            QueryFilter {
                exclude_id: Some(2),
                ..full()
            },
        );
        assert_eq!(
            candidates.result.iter().map(|h| h.id).collect::<Vec<_>>(),
            [5, 9]
        );
    }

    #[test]
    fn triangle_hit_is_precise_double_sided_and_rejects_invalid_faces() {
        let tri = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let hit = cast_triangle(Vec3::new(0.25, 0.25, 2.), -Vec3::Z * 4., tri).unwrap();
        assert_eq!(hit.fraction, 0.5);
        assert_eq!(hit.position, Vec3::new(0.25, 0.25, 0.));
        assert_eq!(hit.barycentric, DVec3::new(0.5, 0.25, 0.25));
        assert_eq!(hit.normal, Vec3::Z);
        assert!(hit.front_face);
        let back = cast_triangle(Vec3::new(0.5, 0.5, -1.), Vec3::Z, tri).unwrap();
        assert_eq!(back.fraction, 1.);
        assert!(!back.front_face);
        assert_eq!(back.barycentric, DVec3::new(0., 0.5, 0.5));
        assert!(cast_triangle(Vec3::new(0.51, 0.5, -1.), Vec3::Z, tri).is_none());
        assert!(cast_triangle(Vec3::ZERO, Vec3::X, tri).is_none());
        assert!(cast_triangle(Vec3::Z, -Vec3::Z, [Vec3::ZERO; 3]).is_none());
        assert!(cast_triangle(Vec3::Z, Vec3::splat(f32::NAN), tri).is_none());
    }

    fn rng(s: &mut u64) -> f32 {
        *s = s.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((*s >> 40) as u32) as f32 / (1u32 << 24) as f32
    }
    fn point(s: &mut u64, scale: f32) -> Vec3 {
        Vec3::new(rng(s), rng(s), rng(s)) * scale
    }

    #[test]
    fn indexed_random_queries_match_full_scan_and_prune_dense_fixture() {
        let mut seed = 42;
        let cs: Vec<_> = (0..512)
            .map(|id| {
                let min = point(&mut seed, 32.);
                BoxCollider3D {
                    id,
                    bounds: Aabb3::new(min, min + Vec3::splat(0.15) + point(&mut seed, 2.)),
                    layers: 1 << (id % 3),
                    sensor: id % 7 == 0,
                }
            })
            .collect();
        let tree = index(cs.clone());
        for n in 0..512 {
            let p = point(&mut seed, 36.) - Vec3::splat(2.);
            let delta = point(&mut seed, 24.) - Vec3::splat(12.);
            let h = if n % 2 == 0 {
                Vec3::ZERO
            } else {
                Vec3::splat(0.2) + point(&mut seed, 0.5)
            };
            let area = Aabb3::new(p - h, p + h);
            let f = QueryFilter {
                layers: (n % 7 + 1) as u32,
                include_sensors: n % 3 == 0,
                exclude_id: Some(n),
            };
            let (center, half) = (area.center(), area.half_extent());
            let reference = cs
                .iter()
                .filter(|c| c.matches(f))
                .filter_map(|c| {
                    clip(c.bounds, center, delta.as_dvec3(), half)
                        .map(|(t, normal)| (t, c.id, normal))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            let actual = tree
                .sweep_aabb(area, delta, f)
                .result
                .map(|hit| (hit.fraction, hit.id, hit.normal));
            assert_eq!(actual, reference);
            let mut candidates: Vec<_> = cs
                .iter()
                .filter(|c| c.matches(f))
                .filter_map(|c| {
                    clip(c.bounds, p.as_dvec3(), delta.as_dvec3(), DVec3::ZERO)
                        .map(|(t, _)| (t, c.id))
                })
                .collect();
            candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            assert_eq!(
                tree.segment_candidates(p, delta, f)
                    .result
                    .into_iter()
                    .map(|hit| (hit.fraction, hit.id))
                    .collect::<Vec<_>>(),
                candidates
            );
            let mut overlap: Vec<_> = cs
                .iter()
                .filter(|c| c.matches(f) && c.bounds.intersects(area))
                .map(|c| c.id)
                .collect();
            overlap.sort_unstable();
            assert_eq!(tree.overlap(area, f).result, overlap);
        }
        let cs = (0..32)
            .flat_map(|x| {
                (0..32).flat_map(move |y| {
                    (0..8).map(move |z| {
                        cube(
                            (x * 32 * 8 + y * 8 + z) as u64,
                            Vec3::new(x as f32, y as f32, z as f32) * 4.,
                        )
                    })
                })
            })
            .collect();
        let tree = index(cs);
        let area = Aabb3::new(Vec3::splat(-0.1), Vec3::splat(1.1));
        let overlap = tree.overlap(area, full());
        let cast = tree.cast_segment(Vec3::new(-1., 0.5, 0.5), Vec3::new(2., 0., 0.), full());
        assert_eq!(overlap.result, [0]);
        assert_eq!(cast.result.unwrap().id, 0);
        assert!(overlap.stats.collider_tests <= 16 && cast.stats.collider_tests <= 16);
        eprintln!(
            "{} colliders, overlap {:?}, cast {:?}",
            tree.len(),
            overlap.stats,
            cast.stats
        );
    }
}
