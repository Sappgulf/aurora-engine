//! Reusable real-time-strategy simulation primitives.
//!
//! These types deliberately own gameplay intent without referencing renderer
//! objects: selection, orders, formation destinations, navigation, and fog can
//! therefore run deterministically in fixed update and be saved or tested.

use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};

use glam::{IVec2, Vec2};

use crate::Aabb;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlacementError {
    OutsideBuildArea,
    TooFarFromPower,
    Obstructed,
}

#[derive(Debug, Clone)]
pub struct PlacementRules {
    pub build_area: Aabb,
    pub power_sources: Vec<Vec2>,
    pub obstructions: Vec<(Vec2, f32)>,
    pub max_power_distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlobId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBlob {
    pub id: BlobId,
    pub center: Vec2,
    pub radius: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MotionBlock {
    pub id: BlockId,
    pub bounds: Aabb,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FlubberId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlubberBlob {
    pub id: FlubberId,
    pub position: Vec2,
    pub velocity: Vec2,
    pub radius: f32,
    /// Directional stretch from the neutral shape. Positive stretch values pull
    /// the blob outward; the update loop applies a mass-spring relaxation.
    pub stretch: Vec2,
    /// Rate of change for stretch deformation.
    pub stretch_velocity: Vec2,
    pub rest_radius: f32,
    /// Maximum stretch length in world units before clamping.
    pub max_stretch: f32,
    /// Spring constant restoring the blob toward its neutral shape.
    pub elasticity: f32,
    /// Passive damping factor that keeps oscillation under control.
    pub damping: f32,
    /// Velocity inversion on bounce, where 1.0 is perfectly elastic and 0.0 is
    /// fully absorbed.
    pub restitution: f32,
    /// Physical mass scalar for impulse mapping.
    pub mass: f32,
    /// Upper speed clamp before clamping against explicit restitution and drag.
    pub speed_cap: f32,
    /// Minimum impulse magnitude that can trigger a deterministic split.
    pub split_threshold: f32,
}

impl FlubberBlob {
    pub const fn new(id: FlubberId, position: Vec2, radius: f32) -> Self {
        let rest_radius = radius.max(1.0);
        Self {
            id,
            position,
            velocity: Vec2::ZERO,
            radius: rest_radius,
            stretch: Vec2::ZERO,
            stretch_velocity: Vec2::ZERO,
            rest_radius,
            max_stretch: rest_radius * 3.0,
            elasticity: 24.0,
            damping: 20.0,
            restitution: 0.46,
            mass: 1.0,
            speed_cap: 4200.0,
            split_threshold: 3600.0,
        }
    }

    fn effective_radius(self) -> f32 {
        self.radius + self.stretch.length().min(self.max_stretch)
    }

    fn apply_slap(&mut self, impulse: Vec2) {
        let mass = self.mass.max(0.001);
        let impulse = if impulse.is_finite() {
            impulse
        } else {
            Vec2::ZERO
        };
        self.velocity += impulse / mass;
        // Split the impact between rigid motion and local deformation so the
        // blob feels both velocity and visible squash.
        self.stretch_velocity += impulse / (mass * 2.1);
        self.stretch += impulse * 0.005 / mass;
    }
}

impl PlacementRules {
    pub fn validate(&self, position: Vec2, radius: f32) -> Result<(), PlacementError> {
        let radius = radius.max(0.0);
        if position.x - radius < self.build_area.min.x
            || position.x + radius > self.build_area.max.x
            || position.y - radius < self.build_area.min.y
            || position.y + radius > self.build_area.max.y
        {
            return Err(PlacementError::OutsideBuildArea);
        }
        if !self.power_sources.is_empty()
            && !self
                .power_sources
                .iter()
                .any(|source| source.distance(position) <= self.max_power_distance.max(0.0))
        {
            return Err(PlacementError::TooFarFromPower);
        }
        if self
            .obstructions
            .iter()
            .any(|(center, obstruction_radius)| {
                center.distance(position) < radius + obstruction_radius.max(0.0)
            })
        {
            return Err(PlacementError::Obstructed);
        }
        Ok(())
    }
}

/// Converts between authored world coordinates and a rectangular tactical map.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MinimapTransform {
    pub world: Aabb,
    pub panel: Aabb,
}

impl MinimapTransform {
    pub fn world_to_panel(self, position: Vec2) -> Vec2 {
        let world_size = self.world.size().max(Vec2::splat(f32::EPSILON));
        let normalized = ((position - self.world.min) / world_size).clamp(Vec2::ZERO, Vec2::ONE);
        self.panel.min + normalized * self.panel.size()
    }

    pub fn panel_to_world(self, position: Vec2) -> Option<Vec2> {
        if position.x < self.panel.min.x
            || position.x > self.panel.max.x
            || position.y < self.panel.min.y
            || position.y > self.panel.max.y
        {
            return None;
        }
        let normalized =
            (position - self.panel.min) / self.panel.size().max(Vec2::splat(f32::EPSILON));
        Some(self.world.min + normalized * self.world.size())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ProductId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProductionRecipe {
    pub product: ProductId,
    pub cost: u32,
    pub build_millis: u32,
}

impl ProductionRecipe {
    pub const fn new(product: ProductId, cost: u32, build_millis: u32) -> Self {
        Self {
            product,
            cost,
            build_millis,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueError {
    InsufficientResources,
    Full,
}

/// Admission failures for the supply-aware production path. This is kept
/// separate from [`QueueError`] so existing games that exhaustively match the
/// original queue API remain source-compatible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupplyQueueError {
    InsufficientResources,
    InsufficientSupply,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResourceBank {
    amount: u32,
}

impl ResourceBank {
    pub const fn new(amount: u32) -> Self {
        Self { amount }
    }

    pub const fn amount(self) -> u32 {
        self.amount
    }

    pub fn credit(&mut self, amount: u32) {
        self.amount = self.amount.saturating_add(amount);
    }

    pub fn spend(&mut self, amount: u32) -> bool {
        if self.amount < amount {
            return false;
        }
        self.amount -= amount;
        true
    }
}

/// A deterministic two-channel resource wallet for RTS economies. `primary`
/// is the common construction currency; `secondary` is intentionally generic
/// so games can name it salvage, gas, flux, or another strategic material.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResourceSet {
    pub primary: u32,
    pub secondary: u32,
}

impl ResourceSet {
    pub const fn new(primary: u32, secondary: u32) -> Self {
        Self { primary, secondary }
    }

    pub const fn can_afford(self, cost: ResourceCost) -> bool {
        self.primary >= cost.primary && self.secondary >= cost.secondary
    }

    pub fn credit(&mut self, amount: ResourceCost) {
        self.primary = self.primary.saturating_add(amount.primary);
        self.secondary = self.secondary.saturating_add(amount.secondary);
    }

    pub fn spend(&mut self, cost: ResourceCost) -> bool {
        if !self.can_afford(cost) {
            return false;
        }
        self.primary -= cost.primary;
        self.secondary -= cost.secondary;
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ResourceCost {
    pub primary: u32,
    pub secondary: u32,
}

impl ResourceCost {
    pub const fn new(primary: u32, secondary: u32) -> Self {
        Self { primary, secondary }
    }
}

/// Supply is reserved when a unit enters a production queue, preventing a
/// player from over-queuing units and discovering the cap only on deployment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SupplyLedger {
    used: u32,
    capacity: u32,
}

impl SupplyLedger {
    pub const fn new(capacity: u32) -> Self {
        Self { used: 0, capacity }
    }

    pub const fn used(self) -> u32 {
        self.used
    }

    pub const fn capacity(self) -> u32 {
        self.capacity
    }

    pub const fn available(self) -> u32 {
        self.capacity.saturating_sub(self.used)
    }

    pub fn set_capacity(&mut self, capacity: u32) {
        self.capacity = capacity;
    }

    pub fn try_add(&mut self, amount: u32) -> bool {
        if self.available() < amount {
            return false;
        }
        self.used += amount;
        true
    }

    pub fn release(&mut self, amount: u32) {
        self.used = self.used.saturating_sub(amount);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TechId(pub u16);

/// A compact, data-driven prerequisite graph. Vectors keep iteration order
/// stable for deterministic replays and save migration.
#[derive(Debug, Clone, Default)]
pub struct TechGraph {
    unlocked: Vec<TechId>,
    prerequisites: Vec<(TechId, Vec<TechId>)>,
}

impl TechGraph {
    pub fn define(&mut self, tech: TechId, prerequisites: impl Into<Vec<TechId>>) {
        if let Some(entry) = self
            .prerequisites
            .iter_mut()
            .find(|(defined, _)| *defined == tech)
        {
            entry.1 = prerequisites.into();
        } else {
            self.prerequisites.push((tech, prerequisites.into()));
        }
    }

    pub fn is_unlocked(&self, tech: TechId) -> bool {
        self.unlocked.contains(&tech)
    }

    pub fn can_unlock(&self, tech: TechId) -> bool {
        !self.is_unlocked(tech)
            && self
                .prerequisites
                .iter()
                .find(|(defined, _)| *defined == tech)
                .is_none_or(|(_, requirements)| {
                    requirements
                        .iter()
                        .all(|requirement| self.is_unlocked(*requirement))
                })
    }

    pub fn unlock(&mut self, tech: TechId) -> bool {
        if !self.can_unlock(tech) {
            return false;
        }
        self.unlocked.push(tech);
        true
    }

    pub fn unlocked(&self) -> &[TechId] {
        &self.unlocked
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DamageType {
    #[default]
    Normal,
    Concussive,
    Explosive,
    Energy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ArmorClass {
    Small,
    #[default]
    Medium,
    Large,
    Structure,
}

impl DamageType {
    pub const fn multiplier(self, armor_class: ArmorClass) -> f32 {
        match (self, armor_class) {
            (Self::Concussive, ArmorClass::Medium) => 0.5,
            (Self::Concussive, ArmorClass::Large) => 0.25,
            (Self::Concussive, ArmorClass::Structure) => 0.35,
            (Self::Explosive, ArmorClass::Small) => 0.5,
            (Self::Explosive, ArmorClass::Medium) => 0.75,
            (Self::Explosive, ArmorClass::Structure) => 0.75,
            _ => 1.0,
        }
    }
}

/// Renderer-independent combat tuning for an RTS unit.
///
/// The profile deliberately contains both weapon and defensive values so a
/// single [`RtsUnit`] can be handed to [`RtsCombatResolver`] without an
/// additional parallel lookup table. `damage` is one pulse of damage, not
/// DPS; `attack_period` controls the time between pulses. A zero or negative
/// period is treated as a one-shot-per-update weapon by the resolver.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CombatProfile {
    pub damage: f32,
    pub attack_period: f32,
    pub range: f32,
    pub damage_type: DamageType,
    pub armor_class: ArmorClass,
    pub armor: f32,
}

impl CombatProfile {
    pub const fn new(
        damage: f32,
        attack_period: f32,
        range: f32,
        damage_type: DamageType,
        armor_class: ArmorClass,
    ) -> Self {
        Self {
            damage,
            attack_period,
            range,
            damage_type,
            armor_class,
            armor: 0.0,
        }
    }

    /// Returns a copy with a flat damage-reduction value in the 0..1 range.
    pub const fn with_armor(mut self, armor: f32) -> Self {
        self.armor = armor;
        self
    }

    fn normalized(self) -> Self {
        Self {
            damage: if self.damage.is_finite() {
                self.damage.max(0.0)
            } else {
                0.0
            },
            attack_period: if self.attack_period.is_finite() {
                self.attack_period.max(0.0)
            } else {
                0.0
            },
            range: if self.range.is_finite() {
                self.range.max(0.0)
            } else {
                0.0
            },
            damage_type: self.damage_type,
            armor_class: self.armor_class,
            armor: if self.armor.is_finite() {
                self.armor.clamp(0.0, 1.0)
            } else {
                0.0
            },
        }
    }
}

impl Default for CombatProfile {
    fn default() -> Self {
        Self::new(0.0, 1.0, 0.0, DamageType::Normal, ArmorClass::Medium)
    }
}

/// One resolved combat pulse emitted by [`RtsCombatResolver::update`].
///
/// Events are returned in stable attacker-ID order, which lets a game drive
/// hit reactions, audio, floating damage numbers, and replay traces without
/// reaching into the resolver's internal cooldown state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CombatEvent {
    pub attacker: UnitId,
    pub target: UnitId,
    pub damage: f32,
    pub target_killed: bool,
}

/// Deterministic fixed-step resolver for explicit [`UnitOrder::Attack`]
/// commands.
///
/// Movement and target acquisition stay in [`RtsWorld`] and [`SimpleAggroAi`]
/// (when a game uses it); this resolver owns the part that was historically
/// duplicated in each game: range checks, attack cadence, armor/damage-type
/// multipliers, terrain cover, and health mutation. Profiles live on the
/// units, so workers, scouts, siege units, and structures can each have a
/// distinct combat identity without engine-specific enums.
#[derive(Debug, Clone, Default)]
pub struct RtsCombatResolver {
    cooldowns: HashMap<UnitId, f32>,
}

impl RtsCombatResolver {
    pub fn new() -> Self {
        Self::default()
    }

    /// Remaining attack cooldown for a unit in seconds.
    pub fn cooldown(&self, id: UnitId) -> f32 {
        self.cooldowns.get(&id).copied().unwrap_or(0.0).max(0.0)
    }

    /// Clears any cadence state for `id`, useful when a unit is removed from
    /// a scene and its ID is later recycled by a game-level entity pool.
    pub fn reset(&mut self, id: UnitId) {
        self.cooldowns.remove(&id);
    }

    /// Resolves one fixed-step combat update.
    ///
    /// Every attack samples the world at the beginning of the update. This
    /// makes simultaneous volleys deterministic: two units can both fire at
    /// a target that started the tick alive, even if the first pulse is lethal.
    /// The health mutations are then applied in attacker-ID order. Terrain is
    /// optional; when zones overlap, [`TerrainZone::resolve_at`] supplies the
    /// same stable priority used by minimap and authoring tools.
    pub fn update(
        &mut self,
        world: &mut RtsWorld,
        dt: f32,
        terrain: &[TerrainZone],
    ) -> Vec<CombatEvent> {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let mut snapshot: Vec<(UnitId, FactionId, Vec2, bool, f32, CombatProfile)> = world
            .units()
            .iter()
            .map(|unit| {
                (
                    unit.id,
                    unit.faction,
                    unit.position,
                    unit.alive(),
                    unit.health,
                    unit.combat.normalized(),
                )
            })
            .collect();
        snapshot.sort_by_key(|(id, _, _, _, _, _)| id.0);

        let alive_ids: HashSet<UnitId> = snapshot
            .iter()
            .filter(|(_, _, _, alive, _, _)| *alive)
            .map(|(id, _, _, _, _, _)| *id)
            .collect();
        self.cooldowns.retain(|id, _| alive_ids.contains(id));
        for cooldown in self.cooldowns.values_mut() {
            *cooldown = (*cooldown - dt).max(0.0);
        }

        let find_unit = |id: UnitId| snapshot.iter().find(|unit| unit.0 == id);
        let mut events = Vec::new();
        for &(attacker_id, attacker_faction, attacker_position, attacker_alive, _, attacker) in
            &snapshot
        {
            if !attacker_alive || attacker.damage <= 0.0 || attacker.range <= 0.0 {
                continue;
            }
            let UnitOrder::Attack(target_id) = world
                .unit(attacker_id)
                .map(|unit| unit.order)
                .unwrap_or(UnitOrder::Idle)
            else {
                continue;
            };
            let Some((_, target_faction, target_position, target_alive, _, target)) =
                find_unit(target_id)
            else {
                continue;
            };
            if !*target_alive || *target_faction == attacker_faction {
                continue;
            }
            if attacker_position.distance(*target_position) > attacker.range {
                continue;
            }
            if self.cooldown(attacker_id) > f32::EPSILON {
                continue;
            }

            let attacker_elevation = TerrainZone::resolve_at(attacker_position, terrain)
                .map(|(_, zone)| zone.elevation)
                .unwrap_or(0);
            let terrain_multiplier = TerrainZone::resolve_at(*target_position, terrain)
                .map(|(_, zone)| zone.damage_multiplier(attacker_elevation))
                .unwrap_or(1.0);
            let damage = (attacker.damage
                * attacker.damage_type.multiplier(target.armor_class)
                * (1.0 - target.armor)
                * terrain_multiplier)
                .max(0.0);
            self.cooldowns.insert(attacker_id, attacker.attack_period);
            events.push(CombatEvent {
                attacker: attacker_id,
                target: target_id,
                damage,
                target_killed: false,
            });
        }

        for event in &mut events {
            let Some(target) = world.unit_mut(event.target) else {
                continue;
            };
            if !target.alive() {
                event.target_killed = true;
                continue;
            }
            target.health = (target.health - event.damage).max(0.0);
            event.target_killed = !target.alive();
        }
        events
    }
}

/// Maximum cover fraction recognized by the tactical resolver.
pub const TERRAIN_MAX_COVER: f32 = 0.3;

/// Cover at or above this threshold is a meaningful covered pocket for
/// tactical overlays and map-authoring previews.
pub const TERRAIN_COVER_THRESHOLD: f32 = 0.2;

/// Coarse strategic classification used by minimaps, terrain overlays, and
/// authoring tools. The class intentionally stays independent of art assets:
/// callers can choose their own palette or iconography for each class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TerrainClass {
    Open,
    Covered,
    HighGround,
    FortifiedHighGround,
}

impl TerrainClass {
    pub const fn has_cover(self) -> bool {
        matches!(self, Self::Covered | Self::FortifiedHighGround)
    }

    pub const fn is_high_ground(self) -> bool {
        matches!(self, Self::HighGround | Self::FortifiedHighGround)
    }
}

/// Stable, renderer-neutral terrain data for a minimap marker or context
/// chip. Keeping cover as an integer percent makes this payload cheap to
/// compare, serialize, and display in native and browser builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TerrainReadout {
    pub class: TerrainClass,
    pub elevation: i8,
    pub cover_percent: u8,
}

impl TerrainReadout {
    pub const fn has_cover(self) -> bool {
        self.class.has_cover()
    }

    pub const fn is_high_ground(self) -> bool {
        self.class.is_high_ground()
    }
}

/// Authored strategic map metadata used by combat and future visibility or
/// movement rules. `cover` is a 0..1 fraction; the engine clamps it to the
/// [`TERRAIN_MAX_COVER`] contract when classifying or resolving damage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainZone {
    pub bounds: Aabb,
    pub elevation: i8,
    pub cover: f32,
}

impl TerrainZone {
    pub const fn new(bounds: Aabb, elevation: i8, cover: f32) -> Self {
        Self {
            bounds,
            elevation,
            cover,
        }
    }

    pub fn contains(self, position: Vec2) -> bool {
        self.bounds.contains_point(position)
    }

    /// Returns a finite cover value suitable for rendering or combat.
    ///
    /// Mission validators reject malformed values, but keeping this guard in
    /// the engine prevents editor previews or runtime-authored maps from
    /// turning a NaN/oversized cover value into non-deterministic colors or
    /// damage.
    pub fn normalized_cover(self) -> f32 {
        if self.cover.is_finite() {
            self.cover.clamp(0.0, TERRAIN_MAX_COVER)
        } else {
            0.0
        }
    }

    /// Classifies this zone for a compact strategic overlay or authoring UI.
    pub fn classification(self) -> TerrainClass {
        match (
            self.elevation > 0,
            self.normalized_cover() >= TERRAIN_COVER_THRESHOLD,
        ) {
            (false, false) => TerrainClass::Open,
            (false, true) => TerrainClass::Covered,
            (true, false) => TerrainClass::HighGround,
            (true, true) => TerrainClass::FortifiedHighGround,
        }
    }

    /// Produces the compact payload used by tactical overlays and context
    /// chips without exposing the zone's world-space bounds.
    pub fn readout(self) -> TerrainReadout {
        TerrainReadout {
            class: self.classification(),
            elevation: self.elevation,
            cover_percent: (self.normalized_cover() * 100.0).round() as u8,
        }
    }

    /// Returns a stable priority for resolving overlapping authored zones.
    ///
    /// Elevation is the primary tactical discriminator, followed by cover.
    /// Cover is quantized to thousandths so callers can compare priorities
    /// without relying on floating-point ordering or NaN behavior.
    pub fn priority_key(self) -> (i16, u16) {
        (
            i16::from(self.elevation),
            (self.normalized_cover() * 1_000.0).round() as u16,
        )
    }

    /// Resolves the strongest authored zone at a world position.
    ///
    /// The returned index lets renderers/editor tools keep a stable link to
    /// the original authoring entry. Higher elevation wins, then stronger
    /// cover; equal-priority zones keep the lowest authored index so adding a
    /// later decorative band cannot silently change an existing result.
    pub fn resolve_at(position: Vec2, zones: &[Self]) -> Option<(usize, Self)> {
        zones
            .iter()
            .copied()
            .enumerate()
            .filter(|(_, zone)| zone.contains(position))
            .max_by(|(left_index, left), (right_index, right)| {
                left.priority_key()
                    .cmp(&right.priority_key())
                    .then_with(|| right_index.cmp(left_index))
            })
    }

    /// Resolves only the compact terrain payload needed by a HUD or minimap.
    pub fn resolve_readout_at(position: Vec2, zones: &[Self]) -> Option<(usize, TerrainReadout)> {
        Self::resolve_at(position, zones).map(|(index, zone)| (index, zone.readout()))
    }

    pub fn damage_multiplier(self, attacker_elevation: i8) -> f32 {
        let high_ground = if attacker_elevation < self.elevation {
            0.7
        } else {
            1.0
        };
        high_ground * (1.0 - self.normalized_cover())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProductionItem {
    pub product: ProductId,
    pub remaining_seconds: f32,
    pub total_seconds: f32,
}

impl ProductionItem {
    pub fn progress(self) -> f32 {
        if self.total_seconds <= f32::EPSILON {
            1.0
        } else {
            (1.0 - self.remaining_seconds / self.total_seconds).clamp(0.0, 1.0)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ProductionReservation {
    resource_cost: u32,
    supply_cost: u32,
}

/// Failure reasons for cancelling a production item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProductionCancelError {
    InvalidIndex,
    SupplyLedgerRequired,
}

/// Stable result returned after a production item is cancelled. The game can
/// use this receipt for HUD feedback without reconstructing queue metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProductionCancelReceipt {
    pub product: ProductId,
    pub refunded_resources: u32,
    pub released_supply: u32,
}

#[derive(Debug, Clone)]
pub struct ProductionQueue {
    items: VecDeque<ProductionItem>,
    reservations: VecDeque<ProductionReservation>,
    capacity: usize,
}

impl ProductionQueue {
    pub fn new(capacity: usize) -> Self {
        Self {
            items: VecDeque::new(),
            reservations: VecDeque::new(),
            capacity: capacity.max(1),
        }
    }

    pub fn items(&self) -> &VecDeque<ProductionItem> {
        &self.items
    }

    pub fn enqueue(
        &mut self,
        recipe: ProductionRecipe,
        resources: &mut ResourceBank,
    ) -> Result<(), QueueError> {
        if self.items.len() >= self.capacity {
            return Err(QueueError::Full);
        }
        if !resources.spend(recipe.cost) {
            return Err(QueueError::InsufficientResources);
        }
        self.push_recipe(recipe, 0);
        Ok(())
    }

    /// Enqueues a unit while atomically spending resources and reserving its
    /// supply. Supply is reserved at queue admission, matching RTS behavior:
    /// a player cannot over-queue units and discover the cap only on spawn.
    /// Existing [`Self::enqueue`] remains available for games without supply.
    pub fn enqueue_with_supply(
        &mut self,
        recipe: ProductionRecipe,
        resources: &mut ResourceBank,
        supply: &mut SupplyLedger,
        supply_cost: u32,
    ) -> Result<(), SupplyQueueError> {
        if self.items.len() >= self.capacity {
            return Err(SupplyQueueError::Full);
        }
        if resources.amount() < recipe.cost {
            return Err(SupplyQueueError::InsufficientResources);
        }
        if supply.available() < supply_cost {
            return Err(SupplyQueueError::InsufficientSupply);
        }

        // The preflight checks above make these operations infallible in the
        // single-threaded simulation, while the rollback keeps the contract
        // correct even if a future ResourceBank/SupplyLedger implementation
        // adds additional admission rules.
        if !supply.try_add(supply_cost) {
            return Err(SupplyQueueError::InsufficientSupply);
        }
        if !resources.spend(recipe.cost) {
            supply.release(supply_cost);
            return Err(SupplyQueueError::InsufficientResources);
        }
        self.push_recipe(recipe, supply_cost);
        Ok(())
    }

    fn push_recipe(&mut self, recipe: ProductionRecipe, supply_cost: u32) {
        let seconds = recipe.build_millis as f32 / 1000.0;
        self.items.push_back(ProductionItem {
            product: recipe.product,
            remaining_seconds: seconds,
            total_seconds: seconds,
        });
        self.reservations.push_back(ProductionReservation {
            resource_cost: recipe.cost,
            supply_cost,
        });
    }

    /// Cancels a legacy production item and refunds the requested percentage
    /// of its original resource cost. Supply-backed items must use
    /// [`Self::cancel_with_supply`] so a reserved cap cannot leak.
    pub fn cancel(
        &mut self,
        index: usize,
        resources: &mut ResourceBank,
        refund_percent: u8,
    ) -> Result<ProductionCancelReceipt, ProductionCancelError> {
        self.cancel_internal(index, resources, None, refund_percent)
    }

    /// Cancels a supply-aware production item, refunds its deterministic cost
    /// percentage, and releases the reserved supply in the same operation.
    pub fn cancel_with_supply(
        &mut self,
        index: usize,
        resources: &mut ResourceBank,
        supply: &mut SupplyLedger,
        refund_percent: u8,
    ) -> Result<ProductionCancelReceipt, ProductionCancelError> {
        self.cancel_internal(index, resources, Some(supply), refund_percent)
    }

    fn cancel_internal(
        &mut self,
        index: usize,
        resources: &mut ResourceBank,
        mut supply: Option<&mut SupplyLedger>,
        refund_percent: u8,
    ) -> Result<ProductionCancelReceipt, ProductionCancelError> {
        let Some(reservation) = self.reservations.get(index).copied() else {
            return Err(ProductionCancelError::InvalidIndex);
        };
        if reservation.supply_cost > 0 && supply.is_none() {
            return Err(ProductionCancelError::SupplyLedgerRequired);
        }

        let Some(item) = self.items.remove(index) else {
            return Err(ProductionCancelError::InvalidIndex);
        };
        let Some(reservation) = self.reservations.remove(index) else {
            // The two deques are kept in lockstep by the queue's private
            // helpers. Treat a broken invariant as an invalid cancellation
            // rather than refunding against an unknown cost.
            self.items.insert(index, item);
            self.reservations.insert(index, reservation);
            return Err(ProductionCancelError::InvalidIndex);
        };
        let refund_percent = u64::from(refund_percent.min(100));
        let refunded_resources = ((u64::from(reservation.resource_cost) * refund_percent) / 100)
            .min(u64::from(u32::MAX)) as u32;
        resources.credit(refunded_resources);
        if let Some(supply) = supply.as_mut() {
            supply.release(reservation.supply_cost);
        }
        Ok(ProductionCancelReceipt {
            product: item.product,
            refunded_resources,
            released_supply: reservation.supply_cost,
        })
    }

    /// Advances only the front item and returns all products completed this tick.
    pub fn update(&mut self, mut dt: f32) -> Vec<ProductId> {
        let mut completed = Vec::new();
        dt = dt.max(0.0);
        while dt > 0.0 {
            let Some(front) = self.items.front_mut() else {
                break;
            };
            if front.remaining_seconds > dt {
                front.remaining_seconds -= dt;
                break;
            }
            dt -= front.remaining_seconds.max(0.0);
            if let Some(item) = self.items.pop_front() {
                self.reservations.pop_front();
                completed.push(item.product);
            }
        }
        completed
    }
}

impl Default for ProductionQueue {
    fn default() -> Self {
        Self::new(5)
    }
}

/// Stable identifier for a structure or infrastructure build job. Games can
/// map this to a structure kind without making the engine know about their
/// content roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BuildId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuildRecipe {
    pub build: BuildId,
    pub build_seconds: f32,
}

impl BuildRecipe {
    pub const fn new(build: BuildId, build_seconds: f32) -> Self {
        Self {
            build,
            build_seconds,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildQueueError {
    Full,
}

#[derive(Debug, Clone)]
struct SpatialUnitIndex {
    cell_size: f32,
    buckets: HashMap<(i32, i32), Vec<UnitId>>,
    alive_units: HashSet<UnitId>,
}

impl SpatialUnitIndex {
    fn new(cell_size: f32) -> Self {
        Self {
            cell_size: cell_size.max(1.0),
            buckets: HashMap::new(),
            alive_units: HashSet::new(),
        }
    }

    fn build(&mut self, units: &[RtsUnit]) {
        self.buckets.clear();
        self.alive_units.clear();

        for unit in units {
            if !unit.alive() || !unit.position.is_finite() {
                continue;
            }
            let cell = self.cell(unit.position);
            self.buckets.entry(cell).or_default().push(unit.id);
            self.alive_units.insert(unit.id);
        }

        for bucket in self.buckets.values_mut() {
            bucket.sort_by_key(|id| id.0);
        }
    }

    fn cell(&self, position: Vec2) -> (i32, i32) {
        let scaled = position / self.cell_size;
        (scaled.x.floor() as i32, scaled.y.floor() as i32)
    }

    fn query_aabb_ids(&self, bounds: Aabb) -> Vec<UnitId> {
        let min_cell = self.cell(bounds.min);
        let max_cell = self.cell(bounds.max);

        if min_cell > max_cell {
            return Vec::new();
        }

        let mut ids = Vec::new();
        for y in min_cell.1..=max_cell.1 {
            for x in min_cell.0..=max_cell.0 {
                if let Some(bucket) = self.buckets.get(&(x, y)) {
                    ids.extend_from_slice(bucket);
                }
            }
        }
        ids
    }

    fn query_cell_ids(&self, position: Vec2, radius: f32) -> Vec<UnitId> {
        let mut ids = Vec::new();
        self.query_cell_ids_into(position, radius, &mut ids);
        ids
    }

    fn query_cell_ids_into(&self, position: Vec2, radius: f32, ids: &mut Vec<UnitId>) {
        ids.clear();
        if !position.is_finite() || radius.is_nan() {
            return;
        }

        let radius = radius.max(0.0);
        if radius.is_infinite() {
            ids.extend(self.alive_units.iter().copied());
            ids.sort_by_key(|id| id.0);
            return;
        }

        let min = position - Vec2::splat(radius);
        let max = position + Vec2::splat(radius);
        let min_cell = self.cell(min);
        let max_cell = self.cell(max);

        if min_cell > max_cell {
            return;
        }

        for y in min_cell.1..=max_cell.1 {
            for x in min_cell.0..=max_cell.0 {
                if let Some(bucket) = self.buckets.get(&(x, y)) {
                    ids.extend_from_slice(bucket);
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuildItem {
    pub build: BuildId,
    pub remaining_seconds: f32,
    pub total_seconds: f32,
}

impl BuildItem {
    pub fn progress(self) -> f32 {
        if self.total_seconds <= f32::EPSILON {
            1.0
        } else {
            (1.0 - self.remaining_seconds / self.total_seconds).clamp(0.0, 1.0)
        }
    }
}

/// A deterministic, renderer-free queue for infrastructure jobs. Unlike
/// [`ProductionQueue`], it intentionally does not own a resource wallet:
/// games can validate power, tech, and multi-resource costs before enqueueing
/// a build while sharing the same bounded timing semantics.
#[derive(Debug, Clone)]
pub struct BuildQueue {
    items: VecDeque<BuildItem>,
    capacity: usize,
}

impl BuildQueue {
    pub fn new(capacity: usize) -> Self {
        Self {
            items: VecDeque::new(),
            capacity: capacity.max(1),
        }
    }

    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn items(&self) -> &VecDeque<BuildItem> {
        &self.items
    }

    pub fn front(&self) -> Option<&BuildItem> {
        self.items.front()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn is_full(&self) -> bool {
        self.items.len() >= self.capacity
    }

    pub fn enqueue(&mut self, recipe: BuildRecipe) -> Result<(), BuildQueueError> {
        if self.is_full() {
            return Err(BuildQueueError::Full);
        }
        let seconds = recipe.build_seconds.max(0.0);
        self.items.push_back(BuildItem {
            build: recipe.build,
            remaining_seconds: seconds,
            total_seconds: seconds,
        });
        Ok(())
    }

    /// Advances only the front job and returns every build completed during
    /// this tick. Any elapsed time beyond one completion carries into the
    /// next queued job, keeping large fixed-step updates deterministic.
    pub fn update(&mut self, mut dt: f32) -> Vec<BuildId> {
        let mut completed = Vec::new();
        dt = dt.max(0.0);
        while let Some(front) = self.items.front_mut() {
            if front.remaining_seconds > dt {
                front.remaining_seconds -= dt;
                break;
            }
            dt -= front.remaining_seconds.max(0.0);
            if let Some(item) = self.items.pop_front() {
                completed.push(item.build);
            }
        }
        completed
    }
}

impl Default for BuildQueue {
    fn default() -> Self {
        Self::new(3)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PowerNodeId(pub u16);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerNode {
    pub id: PowerNodeId,
    pub supply: u32,
    pub demand: u32,
    pub online: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PowerGrid {
    nodes: Vec<PowerNode>,
    links: Vec<(PowerNodeId, PowerNodeId)>,
}

impl PowerGrid {
    pub fn add_node(&mut self, node: PowerNode) {
        if let Some(existing) = self
            .nodes
            .iter_mut()
            .find(|existing| existing.id == node.id)
        {
            *existing = node;
        } else {
            self.nodes.push(node);
        }
    }

    pub fn set_online(&mut self, id: PowerNodeId, online: bool) {
        if let Some(node) = self.nodes.iter_mut().find(|node| node.id == id) {
            node.online = online;
        }
    }

    pub fn link(&mut self, a: PowerNodeId, b: PowerNodeId) {
        if a != b
            && !self
                .links
                .iter()
                .any(|&(left, right)| (left == a && right == b) || (left == b && right == a))
        {
            self.links.push((a, b));
        }
    }

    pub fn is_powered(&self, id: PowerNodeId) -> bool {
        let Some(start) = self.nodes.iter().find(|node| node.id == id && node.online) else {
            return false;
        };
        let mut frontier = VecDeque::from([start.id]);
        let mut visited = Vec::new();
        while let Some(current) = frontier.pop_front() {
            if visited.contains(&current) {
                continue;
            }
            let Some(node) = self
                .nodes
                .iter()
                .find(|node| node.id == current && node.online)
            else {
                continue;
            };
            visited.push(node.id);
            for &(a, b) in &self.links {
                if a == current && !visited.contains(&b) {
                    frontier.push_back(b);
                } else if b == current && !visited.contains(&a) {
                    frontier.push_back(a);
                }
            }
        }
        let (supply, demand) = visited.iter().fold((0_u32, 0_u32), |totals, id| {
            let node = self.nodes.iter().find(|node| node.id == *id).unwrap();
            (
                totals.0.saturating_add(node.supply),
                totals.1.saturating_add(node.demand),
            )
        });
        supply > 0 && supply >= demand
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UnitId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtsSpawnError {
    UnitIdExhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FactionId(pub u8);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UnitOrder {
    Idle,
    Move(Vec2),
    AttackMove(Vec2),
    Attack(UnitId),
    Patrol(Vec2, Vec2),
    Follow(UnitId),
    Interact(Vec2),
    Hold,
}

#[derive(Debug, Clone)]
pub struct RtsUnit {
    pub id: UnitId,
    pub faction: FactionId,
    pub position: Vec2,
    pub velocity: Vec2,
    pub radius: f32,
    /// Optional center-to-center firing distance for explicit `Attack`
    /// orders. A zero value preserves the legacy behavior of walking all the
    /// way to the target, which keeps non-combat users source-compatible.
    /// Combat games should set this to their weapon range (or a small margin
    /// below it) so units stop at a readable firing line instead of stacking
    /// on the target's origin.
    pub engagement_range: f32,
    pub speed: f32,
    /// Maximum acceleration and deceleration in world units per second squared.
    ///
    /// A larger value feels snappier; smaller values produce smoother RTS
    /// strafing and coasted turns.
    pub acceleration: f32,
    /// Deceleration used for arrival damping once a target is in stopping
    /// range.
    pub deceleration: f32,
    /// Optional per-unit speed multiplier for temporary boosts, stutters, or
    /// role-based speed tuning. A value <= 0.0 means frozen movement.
    pub speed_scale: f32,
    /// Steering gain applied to the acceleration ramp. Lower values make turns
    /// and corrections feel heavier; higher values feel sharper/"insaner".
    pub steering: f32,
    /// Influence radius for unit separation steering. Zero disables this unit.
    pub separation_radius: f32,
    /// Strength in world units per second for separation impulses.
    pub separation_strength: f32,
    pub health: f32,
    pub max_health: f32,
    /// Weapon and armor tuning consumed by [`RtsCombatResolver`]. Games that
    /// already own a bespoke combat system can leave this at its zero-damage
    /// default and continue using the movement/selection APIs unchanged.
    pub combat: CombatProfile,
    pub order: UnitOrder,
    pub queued_orders: VecDeque<UnitOrder>,
    /// Consecutive update ticks without measurable progress toward the active
    /// movement order. [`RtsWorld::update`] completes a wedged leg best-effort
    /// once this crosses the stall limit so queued routes keep flowing. The
    /// counter is transient simulation bookkeeping, never part of state-hash
    /// contracts.
    pub stall_ticks: u32,
}

impl RtsUnit {
    pub fn new(id: UnitId, faction: FactionId, position: Vec2) -> Self {
        Self {
            id,
            faction,
            position,
            velocity: Vec2::ZERO,
            radius: 28.0,
            engagement_range: 0.0,
            speed: 180.0,
            acceleration: 3_000.0,
            deceleration: 4_500.0,
            speed_scale: 1.0,
            steering: 1.0,
            separation_radius: 0.0,
            separation_strength: 0.0,
            health: 100.0,
            max_health: 100.0,
            combat: CombatProfile::default(),
            order: UnitOrder::Idle,
            queued_orders: VecDeque::new(),
            stall_ticks: 0,
        }
    }

    pub fn alive(&self) -> bool {
        self.health > 0.0
    }
}

#[derive(Debug, Clone, Default)]
pub struct Selection {
    ids: Vec<UnitId>,
}

impl Selection {
    pub fn ids(&self) -> &[UnitId] {
        &self.ids
    }

    pub fn contains(&self, id: UnitId) -> bool {
        self.ids.contains(&id)
    }

    pub fn clear(&mut self) {
        self.ids.clear();
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionBox {
    pub start: Vec2,
    pub current: Vec2,
    pub active: bool,
}

impl SelectionBox {
    pub fn begin(world: Vec2) -> Self {
        Self {
            start: world,
            current: world,
            active: true,
        }
    }

    pub fn update(&mut self, world: Vec2) {
        self.current = world;
    }

    pub fn bounds(self) -> Aabb {
        Aabb::new(self.start, self.current)
    }
}

#[derive(Debug, Clone)]
pub struct RtsWorld {
    units: Vec<RtsUnit>,
    blobs: Vec<MotionBlob>,
    blocks: Vec<MotionBlock>,
    flubbers: Vec<FlubberBlob>,
    next_blob_id: u32,
    next_flubber_id: u32,
    next_block_id: u32,
    selection: Selection,
    control_groups: [Vec<UnitId>; 10],
    next_id: u32,
    spatial_index: RefCell<SpatialUnitIndex>,
    spatial_dirty: Cell<bool>,
}

impl Default for RtsWorld {
    fn default() -> Self {
        Self {
            units: Vec::new(),
            blobs: Vec::new(),
            blocks: Vec::new(),
            flubbers: Vec::new(),
            next_blob_id: 0,
            next_flubber_id: 0,
            next_block_id: 0,
            selection: Selection::default(),
            control_groups: std::array::from_fn(|_| Vec::new()),
            next_id: 0,
            spatial_index: RefCell::new(SpatialUnitIndex::new(Self::UNIT_SPATIAL_CELL_SIZE)),
            spatial_dirty: Cell::new(true),
        }
    }
}

impl RtsWorld {
    const UNIT_SPATIAL_CELL_SIZE: f32 = 160.0;
    const POINT_SELECT_SEARCH_RADIUS: f32 = 320.0;
    const BOUNDS_SELECT_PADDING: f32 = 192.0;

    pub fn spawn(&mut self, faction: FactionId, position: Vec2) -> UnitId {
        self.try_spawn(faction, position)
            .expect("RTS unit ID allocator exhausted")
    }

    pub fn try_spawn(
        &mut self,
        faction: FactionId,
        position: Vec2,
    ) -> Result<UnitId, RtsSpawnError> {
        let position = if position.is_finite() {
            position
        } else {
            Vec2::ZERO
        };
        let id = (self.next_id != u32::MAX).then_some(UnitId(self.next_id));
        let id = id.ok_or(RtsSpawnError::UnitIdExhausted)?;
        self.next_id = self
            .next_id
            .checked_add(1)
            .ok_or(RtsSpawnError::UnitIdExhausted)?;
        self.units.push(RtsUnit::new(id, faction, position));
        self.spatial_dirty.set(true);
        Ok(id)
    }

    pub fn add_blob_obstacle(&mut self, center: Vec2, radius: f32) -> Option<BlobId> {
        if !center.is_finite() || !radius.is_finite() {
            return None;
        }
        let id = BlobId(self.next_blob_id);
        self.next_blob_id = self.next_blob_id.checked_add(1)?;
        self.blobs.push(MotionBlob {
            id,
            center,
            radius: radius.max(0.0),
        });
        Some(id)
    }

    pub fn blob_obstacles(&self) -> &[MotionBlob] {
        &self.blobs
    }

    pub fn remove_blob_obstacle(&mut self, id: BlobId) -> bool {
        let before = self.blobs.len();
        self.blobs.retain(|blob| blob.id != id);
        before != self.blobs.len()
    }

    pub fn remove_blob_obstacle_at(&mut self, point: Vec2, radius_scale: f32) -> Option<BlobId> {
        if !point.is_finite() || !radius_scale.is_finite() {
            return None;
        }
        let mut best = None;
        let mut best_distance = f32::INFINITY;
        let mut best_index = 0usize;
        let scale = radius_scale.max(0.0);

        for (index, blob) in self.blobs.iter().enumerate() {
            if !blob.center.is_finite() {
                continue;
            }
            let threshold = blob.radius * (1.0 + scale);
            let delta = blob.center - point;
            let distance_sq = delta.length_squared();
            if distance_sq <= threshold * threshold && distance_sq < best_distance {
                best_distance = distance_sq;
                best = Some(blob.id);
                best_index = index;
            }
        }

        best.inspect(|_| {
            self.blobs.swap_remove(best_index);
        })
    }

    pub fn add_block_obstacle(&mut self, bounds: Aabb) -> Option<BlockId> {
        if !bounds.min.is_finite() || !bounds.max.is_finite() {
            return None;
        }
        let id = BlockId(self.next_block_id);
        self.next_block_id = self.next_block_id.checked_add(1)?;
        self.blocks.push(MotionBlock { id, bounds });
        Some(id)
    }

    pub fn block_obstacles(&self) -> &[MotionBlock] {
        &self.blocks
    }

    pub fn remove_block_obstacle(&mut self, id: BlockId) -> bool {
        let before = self.blocks.len();
        self.blocks.retain(|block| block.id != id);
        before != self.blocks.len()
    }

    pub fn remove_block_obstacle_at(&mut self, point: Vec2) -> Option<BlockId> {
        if !point.is_finite() {
            return None;
        }
        let mut best = None;
        let mut best_area = f32::INFINITY;
        let mut best_index = 0usize;
        for (index, block) in self.blocks.iter().enumerate() {
            if !block.bounds.min.is_finite() || !block.bounds.max.is_finite() {
                continue;
            }
            if block.bounds.contains_point(point) {
                let area = block.bounds.size().length_squared();
                if area < best_area {
                    best_area = area;
                    best = Some(block.id);
                    best_index = index;
                }
            }
        }
        best.inspect(|_| {
            self.blocks.swap_remove(best_index);
        })
    }

    pub fn clear_motion_obstacles(&mut self) {
        self.blobs.clear();
        self.blocks.clear();
    }

    pub fn add_flubber(&mut self, position: Vec2, radius: f32) -> Option<FlubberId> {
        if !position.is_finite() || !radius.is_finite() {
            return None;
        }
        let id = FlubberId(self.next_flubber_id);
        self.next_flubber_id = self.next_flubber_id.checked_add(1)?;
        self.flubbers.push(FlubberBlob::new(id, position, radius));
        Some(id)
    }

    pub fn split_flubber(
        &mut self,
        id: FlubberId,
        impulse: Vec2,
    ) -> Option<(FlubberId, FlubberId)> {
        let index = self.flubbers.iter().position(|flubber| flubber.id == id)?;
        let source = self.flubbers[index];
        if source.radius < 24.0 || !source.position.is_finite() {
            return None;
        }

        let split_radius = (source.radius * source.radius * 0.5).sqrt();
        if !split_radius.is_finite() || split_radius < 6.0 {
            return None;
        }

        let first_id = FlubberId(self.next_flubber_id);
        self.next_flubber_id = self.next_flubber_id.checked_add(1)?;
        let second_id = FlubberId(self.next_flubber_id);
        self.next_flubber_id = self.next_flubber_id.checked_add(1)?;

        let mut direction = if impulse.length_squared() > f32::EPSILON {
            impulse / impulse.length()
        } else {
            source.velocity
        };
        if !direction.is_finite() || direction.length_squared() <= f32::EPSILON {
            direction = Vec2::Y;
        }

        let split_offset = split_radius + 2.0;
        let split_impulse = (source.velocity + direction * 80.0) * 0.9;
        let mut left = FlubberBlob::new(
            first_id,
            source.position + direction * split_offset,
            split_radius,
        );
        let mut right = FlubberBlob::new(
            second_id,
            source.position - direction * split_offset,
            split_radius,
        );

        left.mass = source.mass * 0.5;
        right.mass = source.mass * 0.5;
        left.velocity = source.velocity - split_impulse;
        right.velocity = source.velocity + split_impulse;
        left.stretch = source.stretch * 0.4;
        right.stretch = source.stretch * 0.4;
        left.stretch_velocity = source.stretch_velocity * 0.3;
        right.stretch_velocity = source.stretch_velocity * 0.3;
        left.elasticity = source.elasticity;
        right.elasticity = source.elasticity;
        left.damping = source.damping;
        right.damping = source.damping;
        left.restitution = source.restitution;
        right.restitution = source.restitution;
        left.speed_cap = source.speed_cap;
        right.speed_cap = source.speed_cap;
        left.split_threshold = source.split_threshold;
        right.split_threshold = source.split_threshold;
        left.radius = split_radius.max(1.0);
        right.radius = split_radius.max(1.0);
        left.rest_radius = split_radius.max(1.0);
        right.rest_radius = split_radius.max(1.0);
        left.max_stretch = split_radius * 3.0;
        right.max_stretch = split_radius * 3.0;

        self.flubbers[index] = left;
        self.flubbers.push(right);
        Some((first_id, second_id))
    }

    pub fn remove_flubber(&mut self, id: FlubberId) -> bool {
        let before = self.flubbers.len();
        self.flubbers.retain(|flubber| flubber.id != id);
        before != self.flubbers.len()
    }

    pub fn flubbers(&self) -> &[FlubberBlob] {
        &self.flubbers
    }

    pub fn flubber(&self, id: FlubberId) -> Option<&FlubberBlob> {
        self.flubbers.iter().find(|flubber| flubber.id == id)
    }

    pub fn flubber_mut(&mut self, id: FlubberId) -> Option<&mut FlubberBlob> {
        self.flubbers.iter_mut().find(|flubber| flubber.id == id)
    }

    pub fn slap_flubber(&mut self, id: FlubberId, impulse: Vec2) -> bool {
        let (split, split_impulse) = {
            let Some(flubber) = self.flubber_mut(id) else {
                return false;
            };
            let impulse_magnitude = if impulse.is_finite() {
                impulse.length()
            } else {
                0.0
            };
            let should_split = flubber.radius > 26.0 && impulse_magnitude > flubber.split_threshold;
            let split_impulse = if should_split { impulse } else { Vec2::ZERO };
            flubber.apply_slap(if impulse.is_finite() {
                impulse
            } else {
                Vec2::ZERO
            });
            (should_split, split_impulse)
        };
        if split {
            let _ = self.split_flubber(id, split_impulse);
        }
        true
    }

    pub fn slap_flubber_at(
        &mut self,
        point: Vec2,
        radius: f32,
        impulse_magnitude: f32,
    ) -> Option<FlubberId> {
        if !point.is_finite() {
            return None;
        }
        let radius = radius.max(0.0);
        let impulse_magnitude = impulse_magnitude.max(0.0);
        if radius == 0.0 || impulse_magnitude == 0.0 {
            return None;
        }

        let mut best = None;
        let mut best_distance = f32::INFINITY;
        let mut best_index = 0_usize;

        for (index, flubber) in self.flubbers.iter().enumerate() {
            if !flubber.position.is_finite() {
                continue;
            }
            let delta = flubber.position - point;
            let distance_sq = delta.length_squared();
            if distance_sq <= radius * radius && distance_sq < best_distance {
                best_distance = distance_sq;
                best = Some(flubber.id);
                best_index = index;
            }
        }

        let id = best?;
        let flubber = self.flubbers.get(best_index).copied()?;

        let mut direction = flubber.position - point;
        if direction.length_squared() <= f32::EPSILON {
            direction = Vec2::Y;
        } else {
            direction /= direction.length();
        }
        let impulse = direction * impulse_magnitude;
        if !self.slap_flubber(id, impulse) {
            return None;
        }
        Some(id)
    }

    pub fn can_place_building(
        &self,
        rules: &PlacementRules,
        position: Vec2,
        radius: f32,
    ) -> Result<(), PlacementError> {
        rules.validate(position, radius)?;

        if !position.is_finite() {
            return Err(PlacementError::Obstructed);
        }

        let radius = radius.max(0.0);
        for unit in self.units.iter().filter(|unit| unit.alive()) {
            if unit.position.is_finite()
                && unit.position.distance(position) <= radius + unit.radius.max(0.0)
            {
                return Err(PlacementError::Obstructed);
            }
        }

        if Self::is_position_in_blobs(position, radius, &self.blobs)
            || Self::is_position_in_blocks(position, radius, &self.blocks)
        {
            return Err(PlacementError::Obstructed);
        }

        Ok(())
    }

    fn is_position_in_blobs(position: Vec2, radius: f32, blobs: &[MotionBlob]) -> bool {
        let radius = radius.max(0.0);
        blobs
            .iter()
            .any(|blob| position.distance(blob.center) <= radius + blob.radius.max(0.0))
    }

    fn is_position_in_blocks(position: Vec2, radius: f32, blocks: &[MotionBlock]) -> bool {
        let radius = radius.max(0.0);
        blocks
            .iter()
            .any(|block| block.bounds.inflated(radius).contains_point(position))
    }

    fn block_penetration_push(position: Vec2, radius: f32, block: MotionBlock) -> Vec2 {
        let bounds = block.bounds.inflated(radius.max(0.0));
        if !Self::point_in_aabb(bounds, position) {
            return Vec2::ZERO;
        }
        let left = position.x - bounds.min.x;
        let right = bounds.max.x - position.x;
        let bottom = position.y - bounds.min.y;
        let top = bounds.max.y - position.y;
        let min_distance = left.min(right).min(bottom).min(top);
        if min_distance == left {
            Vec2::new(-left, 0.0)
        } else if min_distance == right {
            Vec2::new(right, 0.0)
        } else if min_distance == bottom {
            Vec2::new(0.0, -bottom)
        } else {
            Vec2::new(0.0, top)
        }
    }

    fn resolve_motion_obstacle_push(
        mut position: Vec2,
        radius: f32,
        blobs: &[MotionBlob],
        blocks: &[MotionBlock],
    ) -> Vec2 {
        let radius = radius.max(0.0);
        for _ in 0..4 {
            let mut resolved = Vec2::ZERO;
            for blob in blobs {
                let mut away = position - blob.center;
                let threshold = radius + blob.radius.max(0.0);
                let distance = away.length();
                if distance < threshold {
                    if distance <= f32::EPSILON {
                        away = Vec2::X;
                    } else {
                        away /= distance;
                    }
                    resolved += away * (threshold - distance).max(0.0);
                }
            }
            for block in blocks {
                resolved += Self::block_penetration_push(position, radius, *block);
            }
            if resolved.length_squared() <= f32::EPSILON {
                break;
            }
            position += resolved;
        }
        position
    }

    fn separation_impulse(
        id: UnitId,
        position: Vec2,
        radius: f32,
        separation_radius: f32,
        separation_strength: f32,
        neighbors: &[(UnitId, Vec2, f32)],
    ) -> Vec2 {
        if !(separation_strength.is_finite() && separation_strength > 0.0) {
            return Vec2::ZERO;
        }
        let separation_radius = separation_radius.max(0.0);
        let radius = radius.max(0.0);
        if separation_radius <= 0.0 {
            return Vec2::ZERO;
        }

        let mut impulse = Vec2::ZERO;
        for &(other_id, other_position, other_radius) in neighbors {
            if other_id == id {
                continue;
            }
            let to_unit = position - other_position;
            let mut distance = to_unit.length();
            let other_radius = other_radius.max(0.0);
            let safe_distance = separation_radius + radius + other_radius;
            if distance >= safe_distance || distance <= f32::EPSILON {
                if distance <= f32::EPSILON {
                    continue;
                }
                continue;
            }
            distance = distance.max(f32::EPSILON);
            let overlap = (safe_distance - distance) / safe_distance;
            impulse += to_unit / distance * (separation_strength * overlap);
        }
        impulse
    }

    fn obstacle_repulsion(
        position: Vec2,
        radius: f32,
        blobs: &[MotionBlob],
        blocks: &[MotionBlock],
        separation_radius: f32,
        strength: f32,
    ) -> Vec2 {
        if !(strength.is_finite() && strength > 0.0) {
            return Vec2::ZERO;
        }
        let radius = radius.max(0.0);
        let separation_radius = separation_radius.max(0.0);
        let mut impulse = Vec2::ZERO;
        for blob in blobs {
            let mut away = position - blob.center;
            let clear = radius + blob.radius.max(0.0);
            let distance = away.length();
            if distance < clear + separation_radius {
                if distance <= f32::EPSILON {
                    away = Vec2::Y;
                } else {
                    away /= distance;
                }
                let falloff = ((clear + separation_radius) - distance)
                    / (clear + separation_radius.max(f32::EPSILON));
                impulse += away * (strength * falloff);
            }
        }
        for block in blocks {
            let expanded = block.bounds.inflated(radius + separation_radius);
            if !Self::point_in_aabb(expanded, position) {
                continue;
            }
            let push = Self::block_penetration_push(position, radius + separation_radius, *block);
            let push_length = push.length();
            if push_length <= f32::EPSILON {
                continue;
            }
            impulse += push.normalize() * (strength * push_length);
        }
        impulse
    }

    fn update_flubbers(
        flubbers: &mut Vec<FlubberBlob>,
        dt: f32,
        blobs: &[MotionBlob],
        blocks: &[MotionBlock],
    ) -> bool {
        let dt = dt.max(0.0);
        let mut moved = false;

        for flubber in flubbers.iter_mut() {
            let previous_position = flubber.position;
            if !flubber.position.is_finite() {
                flubber.position = Vec2::ZERO;
                flubber.velocity = Vec2::ZERO;
                flubber.stretch = Vec2::ZERO;
                flubber.stretch_velocity = Vec2::ZERO;
                continue;
            }

            let stretch_force = -flubber.stretch * flubber.elasticity;
            let damping_force = -flubber.stretch_velocity * flubber.damping;
            flubber.stretch_velocity += (stretch_force + damping_force) * dt;

            let damp = (1.0 - flubber.damping * dt * 0.06).clamp(0.0, 1.0);
            flubber.velocity *= damp;
            flubber.stretch_velocity *= damp;

            flubber.stretch += flubber.stretch_velocity * dt;
            let stretch_len = flubber.stretch.length();
            if stretch_len > flubber.max_stretch {
                flubber.stretch = flubber.stretch / stretch_len * flubber.max_stretch;
            }

            flubber.velocity += -flubber.stretch * (flubber.elasticity * 0.22) * dt;

            let effective_radius = flubber.effective_radius().max(1.0);
            let repulsion = Self::obstacle_repulsion(
                flubber.position,
                flubber.radius,
                blobs,
                blocks,
                36.0,
                flubber.elasticity,
            ) * 0.5;
            let mut desired_velocity = flubber.velocity + repulsion;

            let speed_cap = flubber.speed_cap.max(1.0);
            let speed = desired_velocity.length();
            if speed > speed_cap {
                desired_velocity = desired_velocity / speed * speed_cap;
            }

            let next_position = flubber.position + desired_velocity * dt;
            let resolved_position =
                Self::resolve_motion_obstacle_push(next_position, effective_radius, blobs, blocks);

            if resolved_position != next_position {
                flubber.velocity = -desired_velocity * flubber.restitution;
            } else {
                flubber.velocity = desired_velocity;
            }

            flubber.position = resolved_position;
            if flubber.position != previous_position {
                moved = true;
            }
        }

        let mut i = 0_usize;
        while i < flubbers.len() {
            let mut j = i + 1;
            while j < flubbers.len() {
                let mut merged = None;
                {
                    let (left, right) = flubbers.split_at_mut(j);
                    let a = &mut left[i];
                    let b = &mut right[0];

                    let delta = b.position - a.position;
                    let distance = delta.length();
                    let minimum_distance = a.effective_radius() + b.effective_radius();
                    if distance >= minimum_distance
                        || distance <= f32::EPSILON
                        || !minimum_distance.is_finite()
                    {
                        j += 1;
                        continue;
                    }

                    let overlap = (minimum_distance - distance).max(0.0);
                    if overlap <= 0.0 || !distance.is_finite() {
                        j += 1;
                        continue;
                    }

                    let normal = if distance <= f32::EPSILON {
                        Vec2::Y
                    } else {
                        delta / distance
                    };
                    let relative_velocity = b.velocity - a.velocity;
                    let approach_speed = relative_velocity.dot(normal);
                    let push_a = if (a.mass + b.mass) > 0.0 {
                        b.mass / (a.mass + b.mass)
                    } else {
                        0.5
                    };
                    let push_b = 1.0 - push_a;

                    if overlap > minimum_distance * 0.45 && approach_speed.abs() <= 100.0 {
                        merged = Some(Self::merge_flubbers(*a, *b));
                    } else {
                        let correction = normal * overlap;
                        a.position -= correction * push_a;
                        b.position += correction * push_b;

                        if approach_speed < 0.0 {
                            let inv_mass = 1.0 / (a.mass.max(0.001)) + 1.0 / (b.mass.max(0.001));
                            let restitution = (a.restitution + b.restitution) * 0.5;
                            let impulse_scalar = if inv_mass > 0.0 {
                                (-(1.0 + restitution) * approach_speed) / inv_mass
                            } else {
                                0.0
                            };
                            let impulse = normal * impulse_scalar;
                            a.velocity -= impulse / a.mass.max(0.001);
                            b.velocity += impulse / b.mass.max(0.001);
                        }

                        let lateral = Vec2::new(-normal.y, normal.x);
                        let lateral_speed = relative_velocity.dot(lateral);
                        let tangent_impulse = lateral * (lateral_speed * 0.12);
                        a.velocity += tangent_impulse;
                        b.velocity -= tangent_impulse;

                        a.stretch += -normal * (overlap * 0.15);
                        b.stretch += normal * (overlap * 0.15);
                        moved = true;
                    }
                }

                if let Some(merged_blob) = merged {
                    flubbers[i] = merged_blob;
                    flubbers.swap_remove(j);
                    moved = true;
                } else {
                    j += 1;
                }
            }
            i += 1;
        }

        for flubber in flubbers.iter_mut() {
            let speed_cap = flubber.speed_cap.max(1.0);
            let speed = flubber.velocity.length();
            if speed > speed_cap {
                flubber.velocity = flubber.velocity / speed * speed_cap;
            }
        }
        moved
    }

    fn merge_flubbers(left: FlubberBlob, right: FlubberBlob) -> FlubberBlob {
        let total_mass = left.mass.max(0.001) + right.mass.max(0.001);
        let left_share = left.mass.max(0.001) / total_mass;
        let right_share = right.mass.max(0.001) / total_mass;
        let merged_radius = (left.radius * left.radius + right.radius * right.radius)
            .sqrt()
            .max(1.0);
        let mut merged = FlubberBlob::new(
            left.id,
            left.position * left_share + right.position * right_share,
            merged_radius,
        );
        merged.mass = total_mass;
        merged.radius = merged_radius;
        merged.rest_radius = merged_radius;
        merged.max_stretch = merged_radius * 3.0;
        merged.velocity = left.velocity * left_share + right.velocity * right_share;
        merged.stretch = left.stretch * left_share + right.stretch * right_share;
        merged.stretch_velocity =
            left.stretch_velocity * left_share + right.stretch_velocity * right_share;
        merged.elasticity = (left.elasticity + right.elasticity) * 0.5;
        merged.damping = (left.damping + right.damping) * 0.5;
        merged.restitution = (left.restitution + right.restitution) * 0.5;
        merged.speed_cap = left.speed_cap.max(right.speed_cap);
        merged.split_threshold = (left.split_threshold + right.split_threshold) * 0.5;
        merged
    }

    fn point_in_aabb(bounds: Aabb, position: Vec2) -> bool {
        position.x >= bounds.min.x
            && position.x <= bounds.max.x
            && position.y >= bounds.min.y
            && position.y <= bounds.max.y
    }

    pub fn units(&self) -> &[RtsUnit] {
        &self.units
    }

    pub fn units_mut(&mut self) -> &mut [RtsUnit] {
        self.spatial_dirty.set(true);
        &mut self.units
    }

    pub fn unit(&self, id: UnitId) -> Option<&RtsUnit> {
        self.units.iter().find(|unit| unit.id == id)
    }

    pub fn unit_mut(&mut self, id: UnitId) -> Option<&mut RtsUnit> {
        if let Some(unit) = self.units.iter_mut().find(|unit| unit.id == id) {
            self.spatial_dirty.set(true);
            return Some(unit);
        }
        None
    }

    fn rebuild_spatial_index_if_dirty(&self) {
        if !self.spatial_dirty.get() {
            return;
        }
        let mut index = self.spatial_index.borrow_mut();
        index.build(&self.units);
        self.spatial_dirty.set(false);
    }

    /// Finds the most critically damaged living ally in range.
    ///
    /// Candidates are ranked by remaining health percentage, then by stable
    /// unit ID so support behavior remains deterministic across platforms.
    pub fn most_damaged_ally_in_range(
        &self,
        origin: UnitId,
        faction: FactionId,
        range: f32,
    ) -> Option<UnitId> {
        let origin_position = self.unit(origin)?.position;
        let range = range.max(0.0);
        let range_sq = range * range;
        self.rebuild_spatial_index_if_dirty();
        let candidates = {
            let index = self.spatial_index.borrow();
            index.query_cell_ids(origin_position, range)
        };

        candidates
            .into_iter()
            .filter_map(|id| {
                let unit = self.unit(id)?;
                ((unit.id != origin)
                    && unit.faction == faction
                    && unit.alive()
                    && unit.max_health > 0.0
                    && unit.health < unit.max_health
                    && unit.position.distance_squared(origin_position) <= range_sq)
                    .then_some(unit.id)
            })
            .min_by(|left, right| {
                let left_unit = self.unit(*left).unwrap();
                let right_unit = self.unit(*right).unwrap();
                (left_unit.health / left_unit.max_health)
                    .total_cmp(&(right_unit.health / right_unit.max_health))
                    .then_with(|| left_unit.id.0.cmp(&right_unit.id.0))
            })
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn clear_selection(&mut self) {
        self.selection.clear();
    }

    /// Units currently assigned to `slot` (regardless of whether they're
    /// still alive/friendly — see [`RtsWorld::recall_control_group`] for the
    /// filtered version used to actually select them).
    pub fn control_group(&self, slot: usize) -> &[UnitId] {
        self.control_groups
            .get(slot)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn assign_control_group(&mut self, slot: usize) -> bool {
        let Some(group) = self.control_groups.get_mut(slot) else {
            return false;
        };
        *group = self.selection.ids.clone();
        true
    }

    pub fn recall_control_group(&mut self, slot: usize, faction: FactionId) -> bool {
        let Some(group) = self.control_groups.get(slot) else {
            return false;
        };
        self.selection.ids = group
            .iter()
            .copied()
            .filter(|id| {
                self.units
                    .iter()
                    .any(|unit| unit.id == *id && unit.faction == faction && unit.alive())
            })
            .collect();
        !self.selection.ids.is_empty()
    }

    pub fn select_point(&mut self, point: Vec2, faction: FactionId, additive: bool) {
        if !additive {
            self.selection.clear();
        }
        self.rebuild_spatial_index_if_dirty();
        let mut candidates = {
            let index = self.spatial_index.borrow();
            index.query_cell_ids(point, Self::POINT_SELECT_SEARCH_RADIUS)
        };
        if candidates.is_empty() {
            let index = self.spatial_index.borrow();
            candidates = index.query_cell_ids(point, f32::INFINITY);
        }
        let selected = candidates
            .into_iter()
            .filter_map(|id| self.unit(id))
            .filter(|unit| unit.alive() && unit.faction == faction)
            .filter_map(|unit| {
                let radius = unit.radius.max(0.0) * 1.35;
                let distance_sq = unit.position.distance_squared(point);
                let radius_sq = radius * radius;
                (distance_sq <= radius_sq).then_some((unit.id, distance_sq))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1).then_with(|| a.0 .0.cmp(&b.0 .0)))
            .map(|(id, _)| id);
        if let Some(id) = selected {
            self.add_selected(id);
        }
    }

    /// Adds a caller-selected set of living units from one faction to the
    /// current selection. Games use this for semantic selection gestures such
    /// as Ctrl-clicking a unit type; the engine still validates ownership and
    /// liveness so stale presentation IDs cannot leak into orders.
    ///
    /// Returning the number of accepted IDs gives a UI a cheap way to report
    /// an empty result without inspecting the private selection buffer.
    pub fn select_ids(&mut self, ids: &[UnitId], faction: FactionId, additive: bool) -> usize {
        if !additive {
            self.selection.clear();
        }
        let mut accepted = 0;
        for id in ids.iter().copied() {
            let valid = self
                .unit(id)
                .is_some_and(|unit| unit.alive() && unit.faction == faction);
            if valid && !self.selection.contains(id) {
                self.add_selected(id);
                accepted += 1;
            }
        }
        accepted
    }

    pub fn select_bounds(&mut self, bounds: Aabb, faction: FactionId, additive: bool) {
        if !additive {
            self.selection.clear();
        }
        self.rebuild_spatial_index_if_dirty();
        let padded = Aabb::new(
            bounds.min - Vec2::splat(Self::BOUNDS_SELECT_PADDING),
            bounds.max + Vec2::splat(Self::BOUNDS_SELECT_PADDING),
        );
        let candidates = {
            let index = self.spatial_index.borrow();
            index.query_aabb_ids(padded)
        };
        let ids: Vec<UnitId> = candidates
            .into_iter()
            .filter_map(|id| self.unit(id))
            .filter(|unit| {
                unit.alive()
                    && unit.faction == faction
                    // Marquee selection is footprint-aware: a unit whose
                    // visible body overlaps the drag box is selectable even
                    // when its center is just outside the box.
                    && Aabb::from_center_size(
                        unit.position,
                        Vec2::splat(unit.radius.max(0.0) * 2.0),
                    )
                    .intersects(bounds)
            })
            .map(|unit| unit.id)
            .collect();
        for id in ids {
            self.add_selected(id);
        }
    }

    fn add_selected(&mut self, id: UnitId) {
        if !self.selection.contains(id) {
            self.selection.ids.push(id);
        }
    }

    /// Issue a move command with deterministic square-spiral formation slots.
    pub fn issue_move(&mut self, destination: Vec2, spacing: f32) {
        for (id, target) in self.formation_destinations(destination, spacing) {
            if let Some(unit) = self.unit_mut(id) {
                unit.order = UnitOrder::Move(target);
                unit.queued_orders.clear();
            }
        }
    }

    pub fn queue_move(&mut self, destination: Vec2, spacing: f32) {
        for (id, target) in self.formation_destinations(destination, spacing) {
            if let Some(unit) = self.unit_mut(id) {
                let order = UnitOrder::Move(target);
                if matches!(unit.order, UnitOrder::Idle) {
                    unit.order = order;
                } else {
                    unit.queued_orders.push_back(order);
                }
            }
        }
    }

    pub fn issue_attack_move(&mut self, destination: Vec2, append: bool) {
        self.issue_attack_move_with_spacing(destination, self.default_formation_spacing(), append);
    }

    /// Issues an attack-move while preserving squad cohesion with deterministic
    /// formation slots. Use this when a game has authored spacing; the simpler
    /// [`Self::issue_attack_move`] derives spacing from the selected units.
    pub fn issue_attack_move_with_spacing(
        &mut self,
        destination: Vec2,
        spacing: f32,
        append: bool,
    ) {
        for (id, target) in self.formation_destinations(destination, spacing) {
            if let Some(unit) = self.unit_mut(id) {
                if append && !matches!(unit.order, UnitOrder::Idle) {
                    unit.queued_orders.push_back(UnitOrder::AttackMove(target));
                } else {
                    unit.order = UnitOrder::AttackMove(target);
                    unit.queued_orders.clear();
                }
            }
        }
    }

    fn default_formation_spacing(&self) -> f32 {
        let max_radius = self
            .selection
            .ids
            .iter()
            .filter_map(|id| self.unit(*id).map(|unit| unit.radius.max(0.0)))
            .fold(0.0, f32::max);
        (max_radius * 2.5).max(1.0)
    }

    fn formation_destinations(&self, destination: Vec2, spacing: f32) -> Vec<(UnitId, Vec2)> {
        let ids = &self.selection.ids;
        let width = (ids.len() as f32).sqrt().ceil().max(1.0) as usize;
        let rows = ids.len().div_ceil(width);
        let spacing = spacing.max(0.0);
        ids.iter()
            .copied()
            .enumerate()
            .map(|(index, id)| {
                let column = index % width;
                let row = index / width;
                let centered = Vec2::new(
                    column as f32 - (width.saturating_sub(1)) as f32 * 0.5,
                    row as f32 - rows.saturating_sub(1) as f32 * 0.5,
                );
                (id, destination + centered * spacing)
            })
            .collect()
    }

    pub fn issue_patrol(&mut self, destination: Vec2, append: bool) {
        let ids = self.selection.ids.clone();
        for id in ids {
            let Some(unit) = self.unit(id) else {
                continue;
            };
            let start = unit.position;
            if let Some(unit) = self.unit_mut(id) {
                let order = UnitOrder::Patrol(start, destination);
                if append && !matches!(unit.order, UnitOrder::Idle) {
                    unit.queued_orders.push_back(order);
                } else {
                    unit.order = order;
                    unit.queued_orders.clear();
                }
            }
        }
    }

    pub fn issue_follow(&mut self, target: UnitId, append: bool) {
        let ids = self.selection.ids.clone();
        for id in ids {
            if id == target {
                continue;
            }
            if let Some(unit) = self.unit_mut(id) {
                if append && !matches!(unit.order, UnitOrder::Idle) {
                    unit.queued_orders.push_back(UnitOrder::Follow(target));
                } else {
                    unit.order = UnitOrder::Follow(target);
                    unit.queued_orders.clear();
                }
            }
        }
    }

    pub fn start_next_queued_order(&mut self, id: UnitId) -> bool {
        let Some(unit) = self.unit_mut(id) else {
            return false;
        };
        let Some(order) = unit.queued_orders.pop_front() else {
            return false;
        };
        unit.order = order;
        true
    }

    /// Issues an explicit attack order to every selected unit.
    ///
    /// With `append` enabled this behaves like a shift-click attack command:
    /// units that are already busy keep their current order and attack the
    /// target after their existing queue. Idle units begin attacking
    /// immediately. A non-appended command replaces both the active order and
    /// any queued work, matching the rest of the imperative `issue_*` APIs.
    pub fn issue_attack_order(&mut self, target: UnitId, append: bool) {
        let ids = self.selection.ids.clone();
        for id in ids {
            if let Some(unit) = self.unit_mut(id) {
                let order = UnitOrder::Attack(target);
                if append && !matches!(unit.order, UnitOrder::Idle) {
                    unit.queued_orders.push_back(order);
                } else {
                    unit.order = order;
                    unit.queued_orders.clear();
                }
            }
        }
    }

    /// Replaces the selected units' current work with an explicit attack.
    /// Kept as the source-compatible shorthand for the pre-append API.
    pub fn issue_attack(&mut self, target: UnitId) {
        self.issue_attack_order(target, false);
    }

    pub fn issue_hold(&mut self) {
        let ids = self.selection.ids.clone();
        for id in ids {
            if let Some(unit) = self.unit_mut(id) {
                unit.order = UnitOrder::Hold;
                unit.velocity = Vec2::ZERO;
                unit.queued_orders.clear();
            }
        }
    }

    /// Cancels all work for the currently selected living units.
    ///
    /// Unlike [`Self::issue_hold`], this is a true stop command: it returns
    /// units to [`UnitOrder::Idle`], drops every queued order, and clears any
    /// residual velocity in the same deterministic pass. Selection can outlive
    /// a unit (for example, when it dies between input frames), so stale or
    /// dead IDs are ignored rather than mutating an invalid combatant.
    pub fn issue_stop(&mut self) {
        let ids = self.selection.ids.clone();
        for id in ids {
            let Some(unit) = self.unit_mut(id) else {
                continue;
            };
            if !unit.alive() {
                continue;
            }
            unit.order = UnitOrder::Idle;
            unit.queued_orders.clear();
            unit.velocity = Vec2::ZERO;
        }
    }

    /// Tuning command: scale movement speed for every selected unit.
    pub fn issue_speed_scale(&mut self, speed_scale: f32) {
        let speed_scale = speed_scale.max(0.0);
        let ids = self.selection.ids.clone();
        for id in ids {
            if let Some(unit) = self.unit_mut(id) {
                unit.speed_scale = speed_scale;
            }
        }
    }

    /// Tuning command: adjust steering responsiveness for every selected unit.
    pub fn issue_steering(&mut self, steering: f32) {
        let steering = steering.max(0.0);
        let ids = self.selection.ids.clone();
        for id in ids {
            if let Some(unit) = self.unit_mut(id) {
                unit.steering = steering;
            }
        }
    }

    /// Tuning command: adjust unit-to-unit separation profile for selected units.
    pub fn issue_separation_profile(&mut self, radius: f32, strength: f32) {
        let radius = radius.max(0.0);
        let strength = strength.max(0.0);
        let ids = self.selection.ids.clone();
        for id in ids {
            if let Some(unit) = self.unit_mut(id) {
                unit.separation_radius = radius;
                unit.separation_strength = strength;
            }
        }
    }

    pub fn update(&mut self, dt: f32) {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        // Disjoint field borrows replace per-tick obstacle clones: the
        // flubber pass mutates `flubbers` while reading `blobs`/`blocks`,
        // and the unit loop below mutates `units` the same way.
        let flubbers_moved =
            Self::update_flubbers(&mut self.flubbers, dt, &self.blobs, &self.blocks);
        self.rebuild_spatial_index_if_dirty();
        let mut neighbor_snapshot = HashMap::new();
        let mut neighbor_order = HashMap::new();
        let mut max_snapshot_radius = 0.0_f32;
        for (order, unit) in self.units.iter().enumerate() {
            if !unit.alive() || !unit.position.is_finite() {
                continue;
            }
            let radius = unit.radius.max(0.0);
            neighbor_snapshot.insert(unit.id, (unit.position, radius));
            neighbor_order.insert(unit.id, order);
            if radius.is_finite() {
                max_snapshot_radius = max_snapshot_radius.max(radius);
            } else if radius.is_infinite() {
                max_snapshot_radius = f32::INFINITY;
            }
        }
        let blob_obstacles = &self.blobs;
        let block_obstacles = &self.blocks;
        let units = &mut self.units;
        let mut candidate_ids = Vec::new();
        let mut local_neighbors = Vec::new();
        let mut moved = false;
        for unit in units {
            let previous_position = unit.position;
            if !unit.alive() {
                unit.velocity = Vec2::ZERO;
                continue;
            }
            if !unit.position.is_finite() {
                unit.position = Vec2::ZERO;
                unit.velocity = Vec2::ZERO;
                continue;
            }
            candidate_ids.clear();
            let query_radius =
                unit.radius.max(0.0) + unit.separation_radius.max(0.0) + max_snapshot_radius;
            {
                let index = self.spatial_index.borrow();
                index.query_cell_ids_into(unit.position, query_radius, &mut candidate_ids);
            }
            candidate_ids
                .sort_unstable_by_key(|id| neighbor_order.get(id).copied().unwrap_or(usize::MAX));
            local_neighbors.clear();
            local_neighbors.extend(candidate_ids.iter().filter_map(|id| {
                neighbor_snapshot
                    .get(id)
                    .map(|(position, radius)| (*id, *position, *radius))
            }));
            let target = match unit.order {
                UnitOrder::Move(target)
                | UnitOrder::AttackMove(target)
                | UnitOrder::Interact(target) => Some(target),
                UnitOrder::Attack(id) | UnitOrder::Follow(id) => {
                    neighbor_snapshot.get(&id).map(|(position, _)| *position)
                }
                UnitOrder::Patrol(first, _) => Some(first),
                UnitOrder::Idle | UnitOrder::Hold => None,
            };
            // Orders that reference a destroyed or removed unit must not
            // strand a worker in a permanently busy state. Advance one
            // queued order immediately; the next update will validate that
            // order too if it is another stale target reference.
            if matches!(unit.order, UnitOrder::Attack(_) | UnitOrder::Follow(_)) && target.is_none()
            {
                unit.velocity = Vec2::ZERO;
                unit.stall_ticks = 0;
                unit.order = unit.queued_orders.pop_front().unwrap_or(UnitOrder::Idle);
                continue;
            }
            let Some(target) = target else {
                unit.velocity = Vec2::ZERO;
                unit.stall_ticks = 0;
                continue;
            };
            if !target.is_finite() {
                unit.velocity = Vec2::ZERO;
                unit.stall_ticks = 0;
                continue;
            }
            let offset = target - unit.position;
            let distance = offset.length();
            let radius = unit.radius.max(0.0);
            let arrival_radius = radius * 0.35;
            let steering = unit.steering.max(0.0);
            let speed_scale = unit.speed_scale.max(0.0);
            let speed = unit.speed.max(0.0) * speed_scale;
            if !distance.is_finite() || !speed.is_finite() || speed <= 0.0 {
                unit.velocity = Vec2::ZERO;
                continue;
            }
            let direction = if distance > f32::EPSILON {
                offset / distance
            } else {
                Vec2::ZERO
            };
            let engagement_range = match unit.order {
                UnitOrder::Attack(_) => unit.engagement_range.max(0.0),
                _ => 0.0,
            };
            let stop_distance = if engagement_range > arrival_radius {
                engagement_range
            } else {
                arrival_radius
            };
            let remaining_to_stop = (distance - stop_distance).max(0.0);
            let deceleration = if unit.deceleration.is_finite() && unit.deceleration > 0.0 {
                unit.deceleration
            } else {
                1.0
            };
            let speed_cap = speed * speed / (2.0 * deceleration);
            let target_speed = if remaining_to_stop < speed_cap {
                if speed_cap > 0.0 {
                    speed * (remaining_to_stop / speed_cap)
                } else {
                    0.0
                }
            } else {
                speed
            }
            .min(speed);
            let mut desired_velocity = if distance.is_finite() {
                direction * target_speed
            } else {
                Vec2::ZERO
            };
            desired_velocity += Self::separation_impulse(
                unit.id,
                unit.position,
                radius,
                unit.separation_radius.max(0.0),
                unit.separation_strength.max(0.0),
                &local_neighbors,
            ) * (1.0 + steering);
            desired_velocity += Self::obstacle_repulsion(
                unit.position,
                radius,
                blob_obstacles,
                block_obstacles,
                18.0,
                unit.separation_strength.max(0.0) + steering,
            );
            let steering_cap = speed * (1.0 + steering * 0.5);
            let desired_speed_len = desired_velocity.length();
            if desired_speed_len > steering_cap {
                desired_velocity = desired_velocity / desired_speed_len * steering_cap;
            }
            if desired_velocity.is_finite() {
                let accel = if unit.acceleration.is_finite() && unit.acceleration > 0.0 {
                    unit.acceleration * (1.0 + steering)
                } else {
                    0.0
                };
                let dv = desired_velocity - unit.velocity;
                let dv_len = dv.length();
                if dv_len <= f32::EPSILON || accel <= f32::EPSILON {
                    unit.velocity = desired_velocity;
                } else {
                    let dv_step = (accel * dt).min(dv_len);
                    unit.velocity += dv / dv_len * dv_step;
                }
            } else {
                unit.velocity = Vec2::ZERO;
            }
            if remaining_to_stop <= f32::EPSILON || remaining_to_stop <= unit.velocity.length() * dt
            {
                if engagement_range > arrival_radius {
                    if distance > engagement_range && distance > f32::EPSILON {
                        // Place the unit exactly on the near edge of its firing
                        // envelope. The order remains Attack, so a later target
                        // or retarget can advance naturally.
                        unit.position = target - offset / distance * engagement_range;
                    }
                } else {
                    unit.position = target;
                }
                unit.velocity = Vec2::ZERO;
                match unit.order {
                    UnitOrder::Move(_) | UnitOrder::AttackMove(_) | UnitOrder::Interact(_)
                        if engagement_range <= arrival_radius =>
                    {
                        unit.order = unit.queued_orders.pop_front().unwrap_or(UnitOrder::Idle);
                    }
                    UnitOrder::Patrol(first, second) => {
                        unit.order = UnitOrder::Patrol(second, first);
                    }
                    _ => {}
                }
            } else {
                let next_position = unit.position + unit.velocity * dt;
                let resolved_position = Self::resolve_motion_obstacle_push(
                    next_position,
                    radius,
                    blob_obstacles,
                    block_obstacles,
                );
                if resolved_position != next_position {
                    unit.velocity *= 0.25;
                }
                unit.position = resolved_position;
            }
            // Best-effort arrival for wedged movers. A unit pinned against
            // geometry can make no positional progress, so its leg can never
            // complete through the normal arrival branch and its queued
            // route dies silently. After MOTION_STALL_TICKS consecutive
            // stalled steps the leg ends where the unit stands. Movement
            // outside a move-family order (combat stance pushes, patrol
            // swaps) is untouched.
            const MOTION_STALL_TICKS: u32 = 45;
            const MOTION_STALL_EPSILON: f32 = 0.01;
            let moved_this_step = unit.position.distance(previous_position);
            let movement_order = matches!(
                unit.order,
                UnitOrder::Move(_) | UnitOrder::AttackMove(_) | UnitOrder::Interact(_)
            );
            if movement_order && moved_this_step <= MOTION_STALL_EPSILON && distance > stop_distance
            {
                unit.stall_ticks += 1;
                if unit.stall_ticks >= MOTION_STALL_TICKS {
                    unit.stall_ticks = 0;
                    unit.velocity = Vec2::ZERO;
                    unit.order = unit.queued_orders.pop_front().unwrap_or(UnitOrder::Idle);
                }
            } else {
                unit.stall_ticks = 0;
            }
            if unit.position != previous_position {
                moved = true;
            }
        }
        moved |= flubbers_moved;
        if moved {
            self.spatial_dirty.set(true);
        }
    }
}

#[derive(Debug, Clone)]
pub struct NavGrid {
    width: usize,
    height: usize,
    origin: Vec2,
    cell_size: f32,
    blocked: Vec<bool>,
    version: u64,
}

/// Reusable A* storage and workload counters for a batch of tactical orders.
#[derive(Debug, Default)]
pub struct NavSearch {
    frontier: BinaryHeap<SearchState>,
    came_from: Vec<Option<IVec2>>,
    costs: Vec<f32>,
    pub queries: u64,
    pub expanded_cells: u64,
}

#[derive(Debug, Clone, Copy)]
struct SearchState {
    estimated: f32,
    cost: f32,
    cell: IVec2,
}

impl PartialEq for SearchState {
    fn eq(&self, other: &Self) -> bool {
        self.estimated == other.estimated && self.cost == other.cost && self.cell == other.cell
    }
}
impl Eq for SearchState {}
impl PartialOrd for SearchState {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for SearchState {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reverse for min-heap behavior (BinaryHeap pops max first).
        other
            .estimated
            .partial_cmp(&self.estimated)
            .unwrap_or(Ordering::Equal)
            .then_with(|| {
                other
                    .cost
                    .partial_cmp(&self.cost)
                    .unwrap_or(Ordering::Equal)
            })
            .then_with(|| self.cell.y.cmp(&other.cell.y))
            .then_with(|| self.cell.x.cmp(&other.cell.x))
    }
}

impl NavGrid {
    pub fn new(width: usize, height: usize, origin: Vec2, cell_size: f32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            origin,
            cell_size: cell_size.max(1.0),
            blocked: vec![false; width.max(1) * height.max(1)],
            version: 0,
        }
    }

    pub fn world_to_cell(&self, world: Vec2) -> IVec2 {
        if !world.x.is_finite() || !world.y.is_finite() {
            return IVec2::ZERO;
        }
        ((world - self.origin) / self.cell_size).floor().as_ivec2()
    }

    pub fn world_to_cell_clamped(&self, world: Vec2) -> IVec2 {
        self.clamp_cell(self.world_to_cell(world))
    }

    pub fn snap_to_cell_center(&self, world: Vec2) -> Vec2 {
        self.cell_center(self.world_to_cell_clamped(world))
    }

    pub fn cell_center(&self, cell: IVec2) -> Vec2 {
        self.origin + (cell.as_vec2() + Vec2::splat(0.5)) * self.cell_size
    }

    pub fn set_blocked_many<I: IntoIterator<Item = IVec2>>(&mut self, cells: I, blocked: bool) {
        let mut changed = false;
        for cell in cells {
            if let Some(index) = self.index(cell) {
                if self.blocked[index] == blocked {
                    continue;
                }
                self.blocked[index] = blocked;
                changed = true;
            }
        }
        if changed {
            self.version = self.version.saturating_add(1);
        }
    }

    pub fn set_blocked(&mut self, cell: IVec2, blocked: bool) {
        if let Some(index) = self.index(cell) {
            if self.blocked[index] == blocked {
                return;
            }
            self.blocked[index] = blocked;
            self.version = self.version.saturating_add(1);
        }
    }

    pub fn set_blocked_rect(&mut self, first: IVec2, second: IVec2, blocked: bool) {
        let min_x = first.x.min(second.x);
        let max_x = first.x.max(second.x);
        let min_y = first.y.min(second.y);
        let max_y = first.y.max(second.y);
        let mut changed = false;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                if let Some(index) = self.index(IVec2::new(x, y)) {
                    if self.blocked[index] == blocked {
                        continue;
                    }
                    self.blocked[index] = blocked;
                    changed = true;
                }
            }
        }
        if changed {
            self.version = self.version.saturating_add(1);
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn is_blocked_at(&self, world: Vec2) -> bool {
        if !world.x.is_finite() || !world.y.is_finite() {
            return false;
        }
        self.index(self.world_to_cell(world))
            .map(|index| self.blocked[index])
            .unwrap_or(false)
    }

    /// Samples a straight line between two world points and reports whether
    /// any sampled point falls in a blocked cell. Used to decide whether a
    /// direct approach needs to fall back to `find_path`.
    pub fn segment_blocked(&self, start: Vec2, end: Vec2) -> bool {
        if !start.x.is_finite() || !start.y.is_finite() || !end.x.is_finite() || !end.y.is_finite()
        {
            return false;
        }
        let distance = start.distance(end);
        if distance <= f32::EPSILON {
            return self.is_blocked_at(start);
        }
        let step_size = (self.cell_size * 0.5).max(f32::EPSILON);
        let steps = (distance / step_size).ceil().max(1.0) as u32;
        (0..=steps).any(|step| self.is_blocked_at(start.lerp(end, step as f32 / steps as f32)))
    }

    pub fn find_path(&self, start_world: Vec2, goal_world: Vec2) -> Vec<Vec2> {
        self.find_path_with(start_world, goal_world, &mut NavSearch::default())
    }

    /// Computes the same route while recycling search buffers between orders.
    pub fn find_path_with(
        &self,
        start_world: Vec2,
        goal_world: Vec2,
        scratch: &mut NavSearch,
    ) -> Vec<Vec2> {
        scratch.queries = scratch.queries.saturating_add(1);
        if !start_world.x.is_finite()
            || !start_world.y.is_finite()
            || !goal_world.x.is_finite()
            || !goal_world.y.is_finite()
        {
            return Vec::new();
        }
        let start = self.world_to_cell(start_world);
        let goal = self.world_to_cell(goal_world);
        // Painted footprints can overshoot their real geometry by up to a
        // cell (see `mark_obstacles`), so a unit standing beside a structure
        // often starts on a painted-but-walkable cell. Snapping the *start*
        // keeps those requests routable. A blocked *goal* is resolved by the
        // search itself (approximate-goal expansion below), which finds the
        // truly reachable open cell with the lowest arrival cost instead of
        // trusting geometric proximity across obstacle belts.
        const SNAP_SEARCH_RADIUS: u32 = 6;
        let Some(start) = self.nearest_open_cell(start, SNAP_SEARCH_RADIUS) else {
            return Vec::new();
        };
        let Some(start_index) = self.index(start) else {
            return Vec::new();
        };
        let Some(goal_index) = self.index(goal) else {
            return Vec::new();
        };
        let goal_cell_open = !self.blocked[goal_index];
        // Fallback searches may roam this many cells beyond the goal before
        // they stop expanding, bounding the belt-crossing detours.
        const APPROX_GOAL_SPAN: i32 = (SNAP_SEARCH_RADIUS as i32) * 2;

        fn heuristic(a: IVec2, b: IVec2) -> f32 {
            let dx = (a.x - b.x).abs() as f32;
            let dy = (a.y - b.y).abs() as f32;
            let (dx, dy) = if dx < dy { (dx, dy) } else { (dy, dx) };
            (std::f32::consts::SQRT_2 - 2.0) * dx + (dx + dy)
        }

        let NavSearch {
            frontier,
            came_from,
            costs: cost_so_far,
            expanded_cells,
            ..
        } = scratch;
        frontier.clear();
        came_from.clear();
        came_from.resize(self.blocked.len(), None);
        cost_so_far.clear();
        cost_so_far.resize(self.blocked.len(), f32::INFINITY);
        came_from[start_index] = Some(start);
        cost_so_far[start_index] = 0.0;
        frontier.push(SearchState {
            estimated: heuristic(start, goal),
            cost: 0.0,
            cell: start,
        });

        let neighbors: [(IVec2, f32); 8] = [
            (IVec2::new(1, 0), 1.0),
            (IVec2::new(-1, 0), 1.0),
            (IVec2::new(0, 1), 1.0),
            (IVec2::new(0, -1), 1.0),
            (IVec2::new(1, 1), std::f32::consts::SQRT_2),
            (IVec2::new(1, -1), std::f32::consts::SQRT_2),
            (IVec2::new(-1, 1), std::f32::consts::SQRT_2),
            (IVec2::new(-1, -1), std::f32::consts::SQRT_2),
        ];
        // When the goal cell itself is blocked, the search does not know a
        // concrete destination. Every settled open cell near the goal is a
        // terminal candidate scored by arrival cost plus the remaining
        // straight-line distance to the requested world point. The best
        // candidate (deterministic tie-break) becomes the route end.
        let mut approx_goal: Option<(f32, IVec2)> = None;
        while let Some(SearchState {
            estimated: _,
            cost,
            cell,
        }) = frontier.pop()
        {
            let Some(cell_index) = self.index(cell) else {
                continue;
            };
            if cost > cost_so_far[cell_index] || approx_goal.is_some_and(|(best, _)| cost > best) {
                continue;
            }
            *expanded_cells = expanded_cells.saturating_add(1);
            if cell == goal && goal_cell_open {
                break;
            }
            if !goal_cell_open {
                let offset = cell - goal;
                let chebyshev = offset.x.abs().max(offset.y.abs());
                // Exploration stays global so detours around obstacle belts
                // remain reachable; only terminal candidacy is local.
                if chebyshev <= APPROX_GOAL_SPAN {
                    let total = cost + self.cell_center(cell).distance(goal_world);
                    let better = match approx_goal {
                        None => true,
                        Some((best_total, best_cell)) => {
                            total < best_total
                                || (total == best_total
                                    && (cell.y, cell.x) < (best_cell.y, best_cell.x))
                        }
                    };
                    if better {
                        approx_goal = Some((total, cell));
                    }
                }
            }
            for (offset, step_cost) in neighbors {
                let neighbor = cell + offset;
                let Some(neighbor_index) = self.index(neighbor) else {
                    continue;
                };
                if self.blocked[neighbor_index] {
                    continue;
                }
                if offset.x != 0 && offset.y != 0 {
                    let side_a = cell + IVec2::new(offset.x, 0);
                    let side_b = cell + IVec2::new(0, offset.y);
                    let Some(side_a_index) = self.index(side_a) else {
                        continue;
                    };
                    let Some(side_b_index) = self.index(side_b) else {
                        continue;
                    };
                    if self.blocked[side_a_index] || self.blocked[side_b_index] {
                        continue;
                    }
                }
                let next_cost = cost + step_cost;
                if next_cost >= cost_so_far[neighbor_index]
                    || approx_goal.is_some_and(|(best, _)| next_cost > best)
                {
                    continue;
                }
                cost_so_far[neighbor_index] = next_cost;
                came_from[neighbor_index] = Some(cell);
                frontier.push(SearchState {
                    cost: next_cost,
                    estimated: next_cost + heuristic(neighbor, goal),
                    cell: neighbor,
                });
            }
        }
        let end_cell = if goal_cell_open {
            if came_from[goal_index].is_none() {
                return Vec::new();
            }
            goal
        } else {
            match approx_goal {
                Some((_, cell)) => cell,
                None => return Vec::new(),
            }
        };
        let mut cells = vec![end_cell];
        let mut current = end_cell;
        while current != start {
            let Some(previous) = came_from[self.index(current).unwrap()] else {
                return Vec::new();
            };
            current = previous;
            cells.push(current);
        }
        cells.reverse();
        let cell_waypoints: Vec<Vec2> = cells
            .into_iter()
            .skip(1)
            .map(|cell| self.cell_center(cell))
            .collect();

        // Collapse the raw cell-center route into the longest visible segments.
        // Consecutive A* waypoints are adjacent (corner-cut prevention
        // guarantees mutual visibility), so scanning candidates from the end
        // and taking the first visible one yields the same furthest-visible
        // waypoint as a full ascending scan, in O(w) instead of O(w²) segment
        // probes on open routes.
        let mut path = Vec::with_capacity(cell_waypoints.len() + 1);
        let mut anchor = start_world;
        let mut next = 0;
        while next < cell_waypoints.len() {
            let mut furthest = next;
            for candidate in (next..cell_waypoints.len()).rev() {
                if !self.segment_blocked(anchor, cell_waypoints[candidate]) {
                    furthest = candidate;
                    break;
                }
            }
            let waypoint = cell_waypoints[furthest];
            path.push(waypoint);
            anchor = waypoint;
            next = furthest + 1;
        }

        // Cell centers are only an intermediate navigation representation;
        // a route must always hand its caller a reachable terminal.
        // Open-goal requests finish exactly on the requested point. Should
        // geometry make the last leg impassable, movers complete wedged legs
        // best-effort instead of wedging forever, so the explicit terminal
        // stays safe. Blocked-goal requests (structure footprints painting
        // the cell) finish on the reachable cell the search selected.
        if goal_cell_open {
            if path.last().copied() != Some(goal_world) {
                path.push(goal_world);
            }
        } else {
            let final_anchor = *path.last().unwrap_or(&start_world);
            let end_center = self.cell_center(end_cell);
            if path.last().copied() != Some(end_center)
                && !self.segment_blocked(final_anchor, end_center)
            {
                path.push(end_center);
            }
        }
        path
    }

    fn index(&self, cell: IVec2) -> Option<usize> {
        if cell.x < 0
            || cell.y < 0
            || cell.x as usize >= self.width
            || cell.y as usize >= self.height
        {
            return None;
        }
        Some(cell.y as usize * self.width + cell.x as usize)
    }

    fn clamp_cell(&self, cell: IVec2) -> IVec2 {
        let max_x = (self.width as i32) - 1;
        let max_y = (self.height as i32) - 1;
        IVec2::new(cell.x.clamp(0, max_x), cell.y.clamp(0, max_y))
    }

    /// Finds the closest unblocked cell to `cell` by scanning outward in
    /// expanding Chebyshev rings with a fixed iteration order. The ring
    /// order is deliberate: results stay bit-stable across calls, which the
    /// semantic trace replay contract depends on.
    fn nearest_open_cell(&self, cell: IVec2, radius: u32) -> Option<IVec2> {
        if self.index(cell).is_some_and(|index| !self.blocked[index]) {
            return Some(cell);
        }
        for ring in 1..=radius as i32 {
            // Deterministic scan: fixed y band then x per edge.
            for dy in -ring..=ring {
                for dx in [-ring, ring] {
                    let candidate = cell + IVec2::new(dx, dy);
                    if let Some(index) = self.index(candidate) {
                        if !self.blocked[index] {
                            return Some(candidate);
                        }
                    }
                }
            }
            for dx in (-ring + 1)..=(ring - 1) {
                for dy in [-ring, ring] {
                    let candidate = cell + IVec2::new(dx, dy);
                    if let Some(index) = self.index(candidate) {
                        if !self.blocked[index] {
                            return Some(candidate);
                        }
                    }
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FogState {
    #[default]
    Hidden,
    Explored,
    Visible,
}

#[derive(Debug, Clone)]
pub struct FogOfWar {
    width: usize,
    height: usize,
    origin: Vec2,
    cell_size: f32,
    cells: Vec<FogState>,
    visible: Vec<usize>,
}

impl FogOfWar {
    pub fn new(width: usize, height: usize, origin: Vec2, cell_size: f32) -> Self {
        Self {
            width: width.max(1),
            height: height.max(1),
            origin,
            cell_size: cell_size.max(1.0),
            cells: vec![FogState::Hidden; width.max(1) * height.max(1)],
            visible: Vec::new(),
        }
    }

    pub fn begin_frame(&mut self) {
        for index in self.visible.drain(..) {
            self.cells[index] = FogState::Explored;
        }
    }

    pub fn visible_cell_count(&self) -> usize {
        self.visible.len()
    }

    pub fn reveal(&mut self, world: Vec2, radius: f32) {
        if !world.is_finite() || !radius.is_finite() {
            return;
        }
        let center = ((world - self.origin) / self.cell_size).floor().as_ivec2();
        let center_x = i64::from(center.x);
        let center_y = i64::from(center.y);
        let radius = i64::from((radius.max(0.0) / self.cell_size).ceil() as i32);
        let radius_squared = radius * radius;
        let first_y = (center_y - radius).max(0);
        let last_y = (center_y + radius).min(self.height as i64 - 1);
        for y in first_y..=last_y {
            let dy = y - center_y;
            let row_radius = ((radius_squared - dy * dy) as f64).sqrt() as i64;
            let first_x = (center_x - row_radius).max(0);
            let last_x = (center_x + row_radius).min(self.width as i64 - 1);
            let row = y as usize * self.width;
            for x in first_x..=last_x {
                let index = row + x as usize;
                if self.cells[index] != FogState::Visible {
                    self.cells[index] = FogState::Visible;
                    self.visible.push(index);
                }
            }
        }
    }

    pub fn state_at(&self, world: Vec2) -> FogState {
        let cell = ((world - self.origin) / self.cell_size).floor().as_ivec2();
        if cell.x < 0
            || cell.y < 0
            || cell.x as usize >= self.width
            || cell.y as usize >= self.height
        {
            return FogState::Hidden;
        }
        self.cells[cell.y as usize * self.width + cell.x as usize]
    }
}

#[cfg(test)]
mod nav_regression {
    use super::*;
    #[test]
    fn find_path_survives_blocked_start_cells_and_belt_goals() {
        // Replicate MissionSimulation::from_mission's grid for mission 3.
        let map_size = Vec2::new(3600.0, 2200.0);
        let mut nav = NavGrid::new(
            (map_size.x / 40.0).ceil() as usize,
            (map_size.y / 40.0).ceil() as usize,
            -map_size * 0.5,
            40.0,
        );
        let obstacles = vec![
            Aabb::from_center_size(Vec2::new(-500.0, 480.0), Vec2::new(1400.0, 90.0)),
            Aabb::from_center_size(Vec2::new(-500.0, -60.0), Vec2::new(1400.0, 90.0)),
            Aabb::from_center_size(Vec2::new(250.0, 210.0), Vec2::new(90.0, 500.0)),
            Aabb::from_center_size(Vec2::new(650.0, -260.0), Vec2::new(90.0, 400.0)),
            // fabricator footprint added by flubber wave
            Aabb::from_center_size(Vec2::new(-1100.0, 380.0), Vec2::splat(210.0)),
        ];
        crate::mark_obstacles(&mut nav, &obstacles);
        let start = Vec2::new(-980.0, 300.0);
        let goal = Vec2::new(-980.0, -200.0);
        // Paint overshoot from the structure footprint swallows the start
        // cell; routing must still succeed.
        assert!(
            nav.is_blocked_at(start),
            "regression guard: start must be painted"
        );
        assert!(!nav.is_blocked_at(goal));
        let path = nav.find_path(start, goal);
        assert!(
            !path.is_empty(),
            "blocked start cell must not disable routing"
        );
        assert_eq!(
            path.last().copied(),
            Some(goal),
            "open-goal routes terminate exactly on the requested point"
        );
        let deduped = path.len();
        assert_eq!(
            path.iter().filter(|p| **p == goal).count(),
            1,
            "the terminal waypoint appears exactly once"
        );
        let _ = deduped;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placement_rules_report_power_bounds_and_obstructions() {
        let rules = PlacementRules {
            build_area: Aabb::from_center_size(Vec2::ZERO, Vec2::splat(1000.0)),
            power_sources: vec![Vec2::ZERO],
            obstructions: vec![(Vec2::new(100.0, 0.0), 40.0)],
            max_power_distance: 300.0,
        };
        assert_eq!(rules.validate(Vec2::new(0.0, 200.0), 30.0), Ok(()));
        assert_eq!(
            rules.validate(Vec2::new(420.0, 0.0), 30.0),
            Err(PlacementError::TooFarFromPower)
        );
        assert_eq!(
            rules.validate(Vec2::new(100.0, 0.0), 30.0),
            Err(PlacementError::Obstructed)
        );
        assert_eq!(
            rules.validate(Vec2::new(-490.0, 0.0), 30.0),
            Err(PlacementError::OutsideBuildArea)
        );
    }

    #[test]
    fn minimap_transform_round_trips_world_positions() {
        let transform = MinimapTransform {
            world: Aabb::new(Vec2::new(-1000.0, -500.0), Vec2::new(1000.0, 500.0)),
            panel: Aabb::new(Vec2::new(20.0, 30.0), Vec2::new(220.0, 130.0)),
        };
        let world = Vec2::new(250.0, -125.0);
        let panel = transform.world_to_panel(world);
        assert!(transform.panel_to_world(panel).unwrap().distance(world) < 0.01);
        assert_eq!(transform.panel_to_world(Vec2::ZERO), None);
    }

    #[test]
    fn spatial_queries_match_allocating_results_and_ignore_non_finite_inputs() {
        let units = [
            RtsUnit::new(UnitId(0), PLAYER, Vec2::new(1.0, 1.0)),
            RtsUnit::new(UnitId(1), PLAYER, Vec2::new(21.0, 1.0)),
            RtsUnit::new(UnitId(2), PLAYER, Vec2::new(100.0, 100.0)),
            RtsUnit::new(UnitId(3), PLAYER, Vec2::new(f32::NAN, 0.0)),
        ];
        let mut index = SpatialUnitIndex::new(10.0);
        index.build(&units);

        let allocated = index.query_cell_ids(Vec2::new(1.0, 1.0), 25.0);
        let mut reused = vec![UnitId(99)];
        index.query_cell_ids_into(Vec2::new(1.0, 1.0), 25.0, &mut reused);
        assert_eq!(reused, allocated);
        assert!(!reused.contains(&UnitId(3)));

        index.query_cell_ids_into(Vec2::new(f32::NAN, 0.0), 25.0, &mut reused);
        assert!(reused.is_empty());
        index.query_cell_ids_into(Vec2::ZERO, f32::NAN, &mut reused);
        assert!(reused.is_empty());
    }

    #[test]
    fn spatially_indexed_updates_preserve_near_separation_and_far_targets() {
        fn make_world(far_position: Vec2) -> (RtsWorld, [UnitId; 7]) {
            let mut world = RtsWorld::default();
            let mover = world.spawn(PLAYER, Vec2::ZERO);
            // Spawn the right-side neighbor first so spatial cell traversal
            // differs from simulation insertion order.
            let near_right = world.spawn(PLAYER, Vec2::new(120.0, -18.0));
            let near_left = world.spawn(PLAYER, Vec2::new(-120.0, 18.0));
            let far = world.spawn(PLAYER, far_position);
            let attacker = world.spawn(PLAYER, Vec2::new(-1000.0, 0.0));
            let follower = world.spawn(PLAYER, Vec2::new(-900.0, 0.0));
            let target = world.spawn(FactionId(2), Vec2::new(-400.0, 0.0));

            let mover_unit = world.unit_mut(mover).unwrap();
            mover_unit.order = UnitOrder::Move(Vec2::new(250.0, 0.0));
            mover_unit.separation_radius = 180.0;
            mover_unit.separation_strength = 90.0;

            world.unit_mut(attacker).unwrap().order = UnitOrder::Attack(target);
            world.unit_mut(follower).unwrap().order = UnitOrder::Follow(target);

            (
                world,
                [
                    mover, near_right, near_left, far, attacker, follower, target,
                ],
            )
        }

        let (mut left_world, left_ids) = make_world(Vec2::new(-10_000.0, 0.0));
        let (mut right_world, right_ids) = make_world(Vec2::new(10_000.0, 0.0));
        left_world.update(0.25);
        right_world.update(0.25);

        for (left_id, right_id) in [
            (left_ids[0], right_ids[0]),
            (left_ids[4], right_ids[4]),
            (left_ids[5], right_ids[5]),
        ] {
            let left = left_world.unit(left_id).unwrap();
            let right = right_world.unit(right_id).unwrap();
            assert_eq!(left.position, right.position);
            assert_eq!(left.velocity, right.velocity);
        }

        let mover = left_world.unit(left_ids[0]).unwrap();
        assert!(mover.position.x > 0.0);
        assert!(mover.velocity.is_finite());

        let attacker = left_world.unit(left_ids[4]).unwrap();
        assert!(attacker.position.x > -1000.0);
        assert_eq!(attacker.order, UnitOrder::Attack(left_ids[6]));

        let follower = left_world.unit(left_ids[5]).unwrap();
        assert!(follower.position.x > -900.0);
        assert_eq!(follower.order, UnitOrder::Follow(left_ids[6]));
    }

    #[test]
    fn sparse_spatial_queries_keep_candidate_counts_local() {
        let mut units = Vec::with_capacity(4096);
        for index in 0..4096_u32 {
            units.push(RtsUnit::new(
                UnitId(index),
                PLAYER,
                Vec2::new(index as f32 * 1000.0, 0.0),
            ));
        }

        let mut index = SpatialUnitIndex::new(RtsWorld::UNIT_SPATIAL_CELL_SIZE);
        index.build(&units);
        let mut candidates = Vec::new();
        index.query_cell_ids_into(Vec2::ZERO, 64.0, &mut candidates);

        assert_eq!(candidates, [UnitId(0)]);
        assert!(candidates.len() < units.len() / 100);
    }

    const PLAYER: FactionId = FactionId(1);

    #[test]
    fn box_selection_and_formation_orders_are_deterministic() {
        let mut world = RtsWorld::default();
        world.spawn(PLAYER, Vec2::new(-10.0, 0.0));
        world.spawn(PLAYER, Vec2::new(10.0, 0.0));
        world.spawn(FactionId(2), Vec2::ZERO);
        world.select_bounds(
            Aabb::from_center_size(Vec2::ZERO, Vec2::splat(100.0)),
            PLAYER,
            false,
        );
        assert_eq!(world.selection().ids().len(), 2);
        world.issue_move(Vec2::new(200.0, 100.0), 40.0);
        let destinations: Vec<Vec2> = world
            .units()
            .iter()
            .filter_map(|unit| match unit.order {
                UnitOrder::Move(destination) => Some(destination),
                _ => None,
            })
            .collect();
        assert_eq!(
            destinations,
            [Vec2::new(180.0, 100.0), Vec2::new(220.0, 100.0)]
        );
    }

    #[test]
    fn marquee_selection_includes_footprint_overlap_without_nearby_units() {
        let mut world = RtsWorld::default();
        let edge = world.spawn(PLAYER, Vec2::new(20.0, 0.0));
        world.unit_mut(edge).unwrap().radius = 12.0;
        let outside = world.spawn(PLAYER, Vec2::new(26.0, 0.0));
        world.unit_mut(outside).unwrap().radius = 4.0;

        world.select_bounds(
            Aabb::from_center_size(Vec2::ZERO, Vec2::splat(20.0)),
            PLAYER,
            false,
        );

        assert_eq!(world.selection().ids(), &[edge]);
    }

    #[test]
    fn semantic_select_ids_filters_stale_or_hostile_units() {
        let mut world = RtsWorld::default();
        let first = world.spawn(PLAYER, Vec2::ZERO);
        let second = world.spawn(PLAYER, Vec2::X);
        let dead = world.spawn(PLAYER, Vec2::Y);
        let hostile = world.spawn(FactionId(2), Vec2::new(2.0, 0.0));
        world.unit_mut(dead).unwrap().health = 0.0;

        assert_eq!(
            world.select_ids(&[first, second, dead, hostile, first], PLAYER, false),
            2
        );
        assert_eq!(world.selection().ids(), &[first, second]);

        let third = world.spawn(PLAYER, Vec2::new(3.0, 0.0));
        assert_eq!(world.select_ids(&[second, third], PLAYER, true), 1);
        assert_eq!(world.selection().ids(), &[first, second, third]);
    }

    #[test]
    fn attack_move_keeps_selected_units_in_a_deterministic_formation() {
        let mut world = RtsWorld::default();
        world.spawn(PLAYER, Vec2::new(-10.0, 0.0));
        world.spawn(PLAYER, Vec2::new(10.0, 0.0));
        world.select_bounds(
            Aabb::from_center_size(Vec2::ZERO, Vec2::splat(100.0)),
            PLAYER,
            false,
        );

        let destination = Vec2::new(200.0, 100.0);
        world.issue_attack_move_with_spacing(destination, 40.0, false);
        let orders: Vec<UnitOrder> = world.units().iter().map(|unit| unit.order).collect();
        assert_eq!(
            orders,
            [
                UnitOrder::AttackMove(Vec2::new(180.0, 100.0)),
                UnitOrder::AttackMove(Vec2::new(220.0, 100.0)),
            ]
        );

        // The legacy command derives safe spacing from unit radii, so it also
        // keeps a squad apart without requiring a game-specific constant.
        world.issue_attack_move(destination, false);
        let defaults: Vec<Vec2> = world
            .units()
            .iter()
            .filter_map(|unit| match unit.order {
                UnitOrder::AttackMove(target) => Some(target),
                _ => None,
            })
            .collect();
        assert_eq!(defaults, [Vec2::new(165.0, 100.0), Vec2::new(235.0, 100.0)]);
    }

    #[test]
    fn physics_tuning_commands_update_selected_unit_profile() {
        let mut world = RtsWorld::default();
        let unit = world.spawn(PLAYER, Vec2::ZERO);
        world.select_point(Vec2::ZERO, PLAYER, false);

        world.issue_speed_scale(1.75);
        world.issue_steering(2.25);
        world.issue_separation_profile(48.0, 90.0);

        let unit = world.unit(unit).unwrap();
        assert_eq!(unit.speed_scale, 1.75);
        assert_eq!(unit.steering, 2.25);
        assert_eq!(unit.separation_radius, 48.0);
        assert_eq!(unit.separation_strength, 90.0);
    }

    #[test]
    fn placement_checks_account_for_blobs_and_blocks() {
        let mut world = RtsWorld::default();
        let _building = world.spawn(PLAYER, Vec2::new(90.0, 90.0));
        world.add_blob_obstacle(Vec2::new(0.0, 0.0), 20.0);
        world.add_block_obstacle(Aabb::new(Vec2::new(50.0, 50.0), Vec2::new(70.0, 70.0)));

        let rules = PlacementRules {
            build_area: Aabb::from_center_size(Vec2::ZERO, Vec2::splat(200.0)),
            power_sources: vec![Vec2::ZERO],
            obstructions: Vec::new(),
            max_power_distance: 150.0,
        };

        assert_eq!(
            world.can_place_building(&rules, Vec2::new(0.0, 0.0), 10.0),
            Err(PlacementError::Obstructed)
        );
        assert_eq!(
            world.can_place_building(&rules, Vec2::new(60.0, 60.0), 10.0),
            Err(PlacementError::Obstructed)
        );
        assert_eq!(
            world.can_place_building(&rules, Vec2::new(-100.0, -100.0), 10.0),
            Err(PlacementError::OutsideBuildArea)
        );
        // Clearance bookkeeping: the blob (r=20) plus the placed footprint
        // (r=5) require the site more than 25 units from the origin, and the
        // block inflated by the footprint covers x/y in [45, 75].
        assert_eq!(
            world.can_place_building(&rules, Vec2::new(-40.0, -40.0), 5.0),
            Ok(())
        );
    }

    #[test]
    fn navigation_routes_around_blocked_cells() {
        let mut grid = NavGrid::new(5, 3, Vec2::ZERO, 10.0);
        grid.set_blocked(IVec2::new(2, 1), true);
        let goal = Vec2::new(45.0, 15.0);
        let path = grid.find_path(Vec2::new(5.0, 15.0), goal);
        assert!(!path.is_empty());
        assert_eq!(path.last().copied(), Some(goal));
        assert!(path
            .iter()
            .all(|point| grid.world_to_cell(*point) != IVec2::new(2, 1)));
    }

    #[test]
    fn navigation_smooths_clear_cells_without_crossing_blockers() {
        let mut grid = NavGrid::new(7, 5, Vec2::ZERO, 10.0);
        grid.set_blocked(IVec2::new(3, 2), true);
        let start = Vec2::new(5.0, 25.0);
        let goal = Vec2::new(65.0, 25.0);
        let path = grid.find_path(start, goal);

        assert_eq!(path.last().copied(), Some(goal));
        assert!(path.len() <= 3, "smoothed path was {path:?}");
        let mut anchor = start;
        for waypoint in path {
            assert!(!grid.segment_blocked(anchor, waypoint));
            anchor = waypoint;
        }
    }

    #[test]
    fn navigation_supports_diagonal_corner_cutting_prevention() {
        let mut grid = NavGrid::new(4, 4, Vec2::ZERO, 10.0);
        grid.set_blocked(IVec2::new(1, 0), true);
        grid.set_blocked(IVec2::new(0, 1), true);
        let path = grid.find_path(Vec2::new(5.0, 5.0), Vec2::new(25.0, 25.0));
        assert!(
            path.is_empty(),
            "blocked adjacent corner should not allow diagonal corner cutting"
        );

        grid.set_blocked(IVec2::new(1, 0), false);
        let path = grid.find_path(Vec2::new(5.0, 5.0), Vec2::new(25.0, 25.0));
        assert!(
            !path.is_empty(),
            "clearing the corner should reveal a route"
        );
    }

    #[test]
    fn segment_blocked_is_robust_to_non_finite_inputs() {
        let grid = NavGrid::new(8, 8, Vec2::ZERO, 10.0);
        assert!(!grid.segment_blocked(Vec2::NAN, Vec2::new(10.0, 10.0)));
        assert!(!grid.segment_blocked(Vec2::new(10.0, 10.0), Vec2::INFINITY));
        assert!(!grid.segment_blocked(Vec2::INFINITY, Vec2::NEG_INFINITY));
    }

    #[test]
    fn segment_blocked_detects_obstacles_between_endpoints() {
        let mut grid = NavGrid::new(5, 3, Vec2::ZERO, 10.0);
        assert!(!grid.segment_blocked(Vec2::new(5.0, 15.0), Vec2::new(45.0, 15.0)));
        grid.set_blocked(IVec2::new(2, 1), true);
        assert!(grid.segment_blocked(Vec2::new(5.0, 15.0), Vec2::new(45.0, 15.0)));
        assert!(!grid.segment_blocked(Vec2::new(5.0, 5.0), Vec2::new(45.0, 5.0)));
    }

    #[test]
    fn overlapping_fog_reveals_track_cells_once_and_clip_to_map() {
        let mut fog = FogOfWar::new(7, 5, Vec2::ZERO, 10.0);
        fog.reveal(Vec2::new(5.0, 5.0), 20.0);
        assert_eq!(fog.visible_cell_count(), 6);
        fog.reveal(Vec2::new(5.0, 5.0), 20.0);
        assert_eq!(fog.visible_cell_count(), 6);
        fog.reveal(Vec2::splat(f32::NAN), 100.0);
        assert_eq!(fog.visible_cell_count(), 6);
        fog.begin_frame();
        assert_eq!(fog.visible_cell_count(), 0);
        assert_eq!(fog.state_at(Vec2::new(15.0, 15.0)), FogState::Explored);
        assert_eq!(fog.state_at(Vec2::new(25.0, 15.0)), FogState::Hidden);
    }

    #[test]
    fn fog_transitions_from_visible_to_explored() {
        let mut fog = FogOfWar::new(8, 8, Vec2::ZERO, 10.0);
        fog.reveal(Vec2::new(25.0, 25.0), 12.0);
        assert_eq!(fog.state_at(Vec2::new(25.0, 25.0)), FogState::Visible);
        fog.begin_frame();
        assert_eq!(fog.state_at(Vec2::new(25.0, 25.0)), FogState::Explored);
    }

    #[test]
    fn production_spends_once_and_completes_in_queue_order() {
        let mut resources = ResourceBank::new(100);
        let mut queue = ProductionQueue::new(2);
        let scout = ProductionRecipe::new(ProductId(7), 40, 1_000);
        let warden = ProductionRecipe::new(ProductId(9), 60, 2_000);
        assert_eq!(queue.enqueue(scout, &mut resources), Ok(()));
        assert_eq!(queue.enqueue(warden, &mut resources), Ok(()));
        assert_eq!(resources.amount(), 0);
        assert_eq!(queue.update(1.5), [ProductId(7)]);
        assert!((queue.items()[0].progress() - 0.25).abs() < 0.001);
        assert_eq!(queue.update(1.5), [ProductId(9)]);
    }

    #[test]
    fn supply_aware_production_admission_is_atomic() {
        let recipe = ProductionRecipe::new(ProductId(12), 40, 1_000);
        let mut queue = ProductionQueue::new(1);
        let mut resources = ResourceBank::new(50);
        let mut supply = SupplyLedger::new(2);

        assert_eq!(
            queue.enqueue_with_supply(recipe, &mut resources, &mut supply, 2),
            Ok(())
        );
        assert_eq!(resources.amount(), 10);
        assert_eq!(supply.used(), 2);

        // Capacity is checked before either wallet is touched.
        assert_eq!(
            queue.enqueue_with_supply(recipe, &mut resources, &mut supply, 1),
            Err(SupplyQueueError::Full)
        );
        assert_eq!(resources.amount(), 10);
        assert_eq!(supply.used(), 2);

        let mut resource_blocked = ProductionQueue::new(1);
        let mut poor_resources = ResourceBank::new(39);
        let mut open_supply = SupplyLedger::new(2);
        assert_eq!(
            resource_blocked.enqueue_with_supply(recipe, &mut poor_resources, &mut open_supply, 1,),
            Err(SupplyQueueError::InsufficientResources)
        );
        assert_eq!(poor_resources.amount(), 39);
        assert_eq!(open_supply.used(), 0);

        let mut supply_blocked = ProductionQueue::new(1);
        let mut enough_resources = ResourceBank::new(50);
        let mut capped_supply = SupplyLedger::new(1);
        assert_eq!(
            supply_blocked.enqueue_with_supply(
                recipe,
                &mut enough_resources,
                &mut capped_supply,
                2,
            ),
            Err(SupplyQueueError::InsufficientSupply)
        );
        assert_eq!(enough_resources.amount(), 50);
        assert_eq!(capped_supply.used(), 0);
    }

    #[test]
    fn production_cancellation_refunds_metadata_and_releases_supply() {
        let first = ProductionRecipe::new(ProductId(30), 40, 1_000);
        let second = ProductionRecipe::new(ProductId(31), 60, 2_000);
        let mut queue = ProductionQueue::new(2);
        let mut resources = ResourceBank::new(100);
        let mut supply = SupplyLedger::new(3);
        queue.enqueue(first, &mut resources).unwrap();
        queue
            .enqueue_with_supply(second, &mut resources, &mut supply, 2)
            .unwrap();
        assert_eq!(resources.amount(), 0);
        assert_eq!(supply.used(), 2);

        // A supply-backed job cannot be cancelled through the legacy API, so
        // callers cannot accidentally leave the ledger permanently blocked.
        assert_eq!(
            queue.cancel(1, &mut resources, 100),
            Err(ProductionCancelError::SupplyLedgerRequired)
        );
        assert_eq!(resources.amount(), 0);
        assert_eq!(supply.used(), 2);

        let receipt = queue.cancel(0, &mut resources, 75).unwrap();
        assert_eq!(
            receipt,
            ProductionCancelReceipt {
                product: ProductId(30),
                refunded_resources: 30,
                released_supply: 0,
            }
        );
        assert_eq!(resources.amount(), 30);
        assert_eq!(supply.used(), 2);
        assert_eq!(queue.items()[0].product, ProductId(31));

        let receipt = queue
            .cancel_with_supply(0, &mut resources, &mut supply, 150)
            .unwrap();
        assert_eq!(receipt.refunded_resources, 60);
        assert_eq!(receipt.released_supply, 2);
        assert_eq!(resources.amount(), 90);
        assert_eq!(supply.used(), 0);
        assert!(queue.items().is_empty());
        assert_eq!(
            queue.cancel(0, &mut resources, 100),
            Err(ProductionCancelError::InvalidIndex)
        );
        assert_eq!(resources.amount(), 90);
    }

    #[test]
    fn build_queue_carries_elapsed_time_across_structure_jobs() {
        let first = BuildId(10);
        let second = BuildId(11);
        let mut queue = BuildQueue::new(2);
        queue
            .enqueue(BuildRecipe::new(first, 2.0))
            .expect("first build fits");
        queue
            .enqueue(BuildRecipe::new(second, 3.0))
            .expect("second build fits");
        assert_eq!(queue.front().unwrap().progress(), 0.0);
        assert_eq!(queue.update(2.5), [first]);
        assert_eq!(queue.front().unwrap().build, second);
        assert!((queue.front().unwrap().progress() - (0.5 / 3.0)).abs() < 0.001);
        assert_eq!(queue.update(0.5), []);
        assert_eq!(queue.update(2.5), [second]);
        assert!(queue.is_empty());
        assert_eq!(queue.enqueue(BuildRecipe::new(BuildId(12), 1.0)), Ok(()));
    }

    #[test]
    fn build_queue_rejects_jobs_above_capacity() {
        let mut queue = BuildQueue::new(1);
        queue
            .enqueue(BuildRecipe::new(BuildId(20), 1.0))
            .expect("first build fits");
        assert_eq!(
            queue.enqueue(BuildRecipe::new(BuildId(21), 1.0)),
            Err(BuildQueueError::Full)
        );
    }

    #[test]
    fn resource_supply_and_tech_contracts_are_deterministic() {
        let mut resources = ResourceSet::new(100, 2);
        assert!(resources.spend(ResourceCost::new(40, 1)));
        assert_eq!(resources, ResourceSet::new(60, 1));
        assert!(!resources.spend(ResourceCost::new(61, 0)));

        let mut supply = SupplyLedger::new(3);
        assert!(supply.try_add(2));
        assert!(!supply.try_add(2));
        supply.release(1);
        assert_eq!(supply.available(), 2);

        let base = TechId(1);
        let advanced = TechId(2);
        let mut tech = TechGraph::default();
        tech.define(base, Vec::new());
        tech.define(advanced, vec![base]);
        assert!(tech.can_unlock(base));
        assert!(!tech.can_unlock(advanced));
        assert!(tech.unlock(base));
        assert!(tech.unlock(advanced));
    }

    #[test]
    fn tactical_damage_and_cover_preserve_class_counters() {
        assert_eq!(DamageType::Concussive.multiplier(ArmorClass::Large), 0.25);
        assert_eq!(DamageType::Explosive.multiplier(ArmorClass::Small), 0.5);
        let cover = TerrainZone::new(
            Aabb::from_center_size(Vec2::ZERO, Vec2::splat(100.0)),
            1,
            0.2,
        );
        assert!((cover.damage_multiplier(0) - 0.56).abs() < 0.001);
    }

    #[test]
    fn combat_resolver_applies_pulses_and_respects_attack_cooldown() {
        let mut world = RtsWorld::default();
        let attacker = world.spawn(PLAYER, Vec2::ZERO);
        let target = world.spawn(FactionId(2), Vec2::new(80.0, 0.0));
        world.unit_mut(attacker).unwrap().combat =
            CombatProfile::new(30.0, 1.0, 100.0, DamageType::Normal, ArmorClass::Medium);
        world.unit_mut(attacker).unwrap().order = UnitOrder::Attack(target);

        let mut resolver = RtsCombatResolver::new();
        let first = resolver.update(&mut world, 0.1, &[]);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].attacker, attacker);
        assert_eq!(first[0].target, target);
        assert!((first[0].damage - 30.0).abs() < 0.001);
        assert_eq!(world.unit(target).unwrap().health, 70.0);
        assert!((resolver.cooldown(attacker) - 1.0).abs() < 0.001);

        assert!(resolver.update(&mut world, 0.5, &[]).is_empty());
        assert_eq!(world.unit(target).unwrap().health, 70.0);

        let second = resolver.update(&mut world, 0.5, &[]);
        assert_eq!(second.len(), 1);
        assert_eq!(world.unit(target).unwrap().health, 40.0);
    }

    #[test]
    fn combat_resolver_combines_damage_type_armor_and_high_ground_cover() {
        let mut world = RtsWorld::default();
        let attacker = world.spawn(PLAYER, Vec2::new(-120.0, 0.0));
        let target = world.spawn(FactionId(2), Vec2::new(120.0, 0.0));
        world.unit_mut(attacker).unwrap().combat =
            CombatProfile::new(30.0, 1.0, 300.0, DamageType::Explosive, ArmorClass::Medium);
        world.unit_mut(attacker).unwrap().order = UnitOrder::Attack(target);
        world.unit_mut(target).unwrap().combat = CombatProfile::default().with_armor(0.1);

        let target_zone = TerrainZone::new(
            Aabb::from_center_size(Vec2::new(120.0, 0.0), Vec2::splat(80.0)),
            1,
            0.2,
        );
        let mut resolver = RtsCombatResolver::new();
        let events = resolver.update(&mut world, 0.1, &[target_zone]);

        assert_eq!(events.len(), 1);
        // Explosive-vs-medium (0.75), high ground (0.7), cover (0.8), and
        // 10% armor produce a readable deterministic 11.34 damage pulse.
        assert!((events[0].damage - 11.34).abs() < 0.001);
        assert!((world.unit(target).unwrap().health - 88.66).abs() < 0.001);
    }

    #[test]
    fn combat_resolver_ignores_friendly_or_out_of_range_orders() {
        let mut world = RtsWorld::default();
        let attacker = world.spawn(PLAYER, Vec2::ZERO);
        let friendly = world.spawn(PLAYER, Vec2::new(20.0, 0.0));
        let distant = world.spawn(FactionId(2), Vec2::new(500.0, 0.0));
        world.unit_mut(attacker).unwrap().combat =
            CombatProfile::new(20.0, 1.0, 100.0, DamageType::Normal, ArmorClass::Medium);
        let mut resolver = RtsCombatResolver::new();

        world.unit_mut(attacker).unwrap().order = UnitOrder::Attack(friendly);
        assert!(resolver.update(&mut world, 1.0, &[]).is_empty());
        assert_eq!(world.unit(friendly).unwrap().health, 100.0);

        world.unit_mut(attacker).unwrap().order = UnitOrder::Attack(distant);
        assert!(resolver.update(&mut world, 1.0, &[]).is_empty());
        assert_eq!(world.unit(distant).unwrap().health, 100.0);
    }

    #[test]
    fn terrain_classification_is_stable_for_overlay_contracts() {
        let bounds = Aabb::from_center_size(Vec2::ZERO, Vec2::splat(100.0));
        assert_eq!(
            TerrainZone::new(bounds, 0, 0.0).classification(),
            TerrainClass::Open
        );
        assert_eq!(
            TerrainZone::new(bounds, 0, TERRAIN_COVER_THRESHOLD).classification(),
            TerrainClass::Covered
        );
        assert_eq!(
            TerrainZone::new(bounds, 1, TERRAIN_COVER_THRESHOLD - 0.01).classification(),
            TerrainClass::HighGround
        );
        assert_eq!(
            TerrainZone::new(bounds, 1, TERRAIN_MAX_COVER + 1.0).classification(),
            TerrainClass::FortifiedHighGround
        );
        assert!(TerrainClass::FortifiedHighGround.has_cover());
        assert!(TerrainClass::FortifiedHighGround.is_high_ground());

        // Editor-authored malformed values stay finite and render as open
        // terrain until the mission validator reports the authoring error.
        let malformed = TerrainZone::new(bounds, 0, f32::NAN);
        assert_eq!(malformed.normalized_cover(), 0.0);
        assert_eq!(malformed.classification(), TerrainClass::Open);
        assert_eq!(malformed.damage_multiplier(0), 1.0);
    }

    #[test]
    fn terrain_resolver_prefers_strategic_strength_and_keeps_authored_ties() {
        let bounds = Aabb::from_center_size(Vec2::ZERO, Vec2::splat(100.0));
        let zones = [
            TerrainZone::new(bounds, 0, 0.0),
            TerrainZone::new(bounds, 0, TERRAIN_MAX_COVER),
            TerrainZone::new(bounds, 1, 0.0),
            TerrainZone::new(bounds, 1, TERRAIN_COVER_THRESHOLD),
        ];

        let (index, zone) = TerrainZone::resolve_at(Vec2::ZERO, &zones).unwrap();
        assert_eq!(index, 3);
        assert_eq!(zone.classification(), TerrainClass::FortifiedHighGround);
        assert_eq!(TerrainZone::resolve_at(Vec2::new(101.0, 0.0), &zones), None);

        let tied = [
            TerrainZone::new(bounds, 1, TERRAIN_COVER_THRESHOLD),
            TerrainZone::new(bounds, 1, TERRAIN_COVER_THRESHOLD),
        ];
        assert_eq!(TerrainZone::resolve_at(Vec2::ZERO, &tied).unwrap().0, 0);
    }

    #[test]
    fn terrain_readout_is_compact_and_finite_for_hud_consumers() {
        let bounds = Aabb::from_center_size(Vec2::ZERO, Vec2::splat(100.0));
        let zones = [
            TerrainZone::new(bounds, 0, 0.0),
            TerrainZone::new(bounds, 0, TERRAIN_COVER_THRESHOLD),
            TerrainZone::new(bounds, 2, TERRAIN_MAX_COVER),
        ];

        let open = zones[0].readout();
        assert_eq!(
            open,
            TerrainReadout {
                class: TerrainClass::Open,
                elevation: 0,
                cover_percent: 0,
            }
        );
        let covered = zones[1].readout();
        assert_eq!(covered.class, TerrainClass::Covered);
        assert_eq!(covered.cover_percent, 20);
        assert!(covered.has_cover());

        let (index, high) = TerrainZone::resolve_readout_at(Vec2::ZERO, &zones).unwrap();
        assert_eq!(index, 2);
        assert_eq!(high.class, TerrainClass::FortifiedHighGround);
        assert_eq!(high.elevation, 2);
        assert_eq!(high.cover_percent, 30);
        assert!(high.is_high_ground());

        let malformed = TerrainZone::new(bounds, -2, f32::INFINITY).readout();
        assert_eq!(malformed.class, TerrainClass::Open);
        assert_eq!(malformed.elevation, -2);
        assert_eq!(malformed.cover_percent, 0);
    }

    #[test]
    fn queued_orders_start_after_waypoint_arrival() {
        let mut world = RtsWorld::default();
        let id = world.spawn(PLAYER, Vec2::ZERO);
        world.select_point(Vec2::ZERO, PLAYER, false);
        world.issue_move(Vec2::new(50.0, 0.0), 0.0);
        world.queue_move(Vec2::new(100.0, 0.0), 0.0);
        world.unit_mut(id).unwrap().position = Vec2::new(50.0, 0.0);
        world.update(0.0);
        assert!(matches!(
            world.unit(id).unwrap().order,
            UnitOrder::Move(destination) if destination == Vec2::new(100.0, 0.0)
        ));
        assert!(world.unit(id).unwrap().queued_orders.is_empty());
    }

    #[test]
    fn appended_attack_orders_preserve_current_work_and_fifo_order() {
        let mut world = RtsWorld::default();
        let first = world.spawn(PLAYER, Vec2::ZERO);
        let second = world.spawn(PLAYER, Vec2::new(20.0, 0.0));
        let first_target = world.spawn(FactionId(2), Vec2::new(100.0, 0.0));
        let second_target = world.spawn(FactionId(2), Vec2::new(120.0, 0.0));

        world.select_bounds(
            Aabb::from_center_size(Vec2::new(10.0, 0.0), Vec2::splat(80.0)),
            PLAYER,
            false,
        );
        world.issue_move(Vec2::new(60.0, 0.0), 0.0);
        world.issue_attack_order(first_target, true);
        world.issue_attack_order(second_target, true);

        for id in [first, second] {
            let unit = world.unit(id).unwrap();
            assert_eq!(unit.order, UnitOrder::Move(Vec2::new(60.0, 0.0)));
            assert_eq!(
                unit.queued_orders.iter().copied().collect::<Vec<_>>(),
                [
                    UnitOrder::Attack(first_target),
                    UnitOrder::Attack(second_target),
                ]
            );
        }

        // A non-appended command is an immediate replacement and clears the
        // queued attack chain for every selected unit.
        world.issue_attack(second_target);
        for id in [first, second] {
            let unit = world.unit(id).unwrap();
            assert_eq!(unit.order, UnitOrder::Attack(second_target));
            assert!(unit.queued_orders.is_empty());
        }
    }

    #[test]
    fn stop_command_clears_selected_orders_queues_and_velocity() {
        let mut world = RtsWorld::default();
        let first = world.spawn(PLAYER, Vec2::ZERO);
        let second = world.spawn(PLAYER, Vec2::new(20.0, 0.0));
        let target = world.spawn(FactionId(2), Vec2::new(200.0, 0.0));
        assert_eq!(world.select_ids(&[first, second], PLAYER, false), 2);

        world.unit_mut(first).unwrap().order = UnitOrder::Move(Vec2::new(80.0, 0.0));
        world.unit_mut(first).unwrap().velocity = Vec2::new(12.0, -4.0);
        world.unit_mut(first).unwrap().queued_orders.extend([
            UnitOrder::Attack(target),
            UnitOrder::Move(Vec2::new(160.0, 0.0)),
        ]);
        world.unit_mut(second).unwrap().order = UnitOrder::AttackMove(Vec2::X * 90.0);
        world.unit_mut(second).unwrap().velocity = Vec2::new(-8.0, 3.0);
        world
            .unit_mut(second)
            .unwrap()
            .queued_orders
            .push_back(UnitOrder::Follow(first));

        world.issue_stop();

        for id in [first, second] {
            let unit = world.unit(id).unwrap();
            assert_eq!(unit.order, UnitOrder::Idle);
            assert!(unit.queued_orders.is_empty());
            assert_eq!(unit.velocity, Vec2::ZERO);
        }
    }

    #[test]
    fn stop_command_excludes_stale_dead_and_hostile_units() {
        let mut world = RtsWorld::default();
        let living = world.spawn(PLAYER, Vec2::ZERO);
        let stale = world.spawn(PLAYER, Vec2::new(20.0, 0.0));
        let hostile = world.spawn(FactionId(2), Vec2::new(40.0, 0.0));

        // The hostile ID is rejected at selection time. The second friendly
        // unit is selected, then dies before the command arrives, leaving a
        // realistic stale selection entry for the stop path to filter.
        assert_eq!(
            world.select_ids(&[living, stale, hostile], PLAYER, false),
            2
        );
        world.unit_mut(living).unwrap().order = UnitOrder::AttackMove(Vec2::X * 50.0);
        world.unit_mut(living).unwrap().velocity = Vec2::X * 10.0;
        world.unit_mut(stale).unwrap().order = UnitOrder::Move(Vec2::X * 75.0);
        world.unit_mut(stale).unwrap().velocity = Vec2::X * 9.0;
        world.unit_mut(stale).unwrap().health = 0.0;
        world.unit_mut(hostile).unwrap().order = UnitOrder::Attack(living);
        world.unit_mut(hostile).unwrap().velocity = Vec2::X * 11.0;

        world.issue_stop();

        let living_unit = world.unit(living).unwrap();
        assert_eq!(living_unit.order, UnitOrder::Idle);
        assert_eq!(living_unit.velocity, Vec2::ZERO);
        assert!(living_unit.queued_orders.is_empty());

        let stale_unit = world.unit(stale).unwrap();
        assert_eq!(stale_unit.order, UnitOrder::Move(Vec2::X * 75.0));
        assert_eq!(stale_unit.velocity, Vec2::X * 9.0);

        let hostile_unit = world.unit(hostile).unwrap();
        assert_eq!(hostile_unit.order, UnitOrder::Attack(living));
        assert_eq!(hostile_unit.velocity, Vec2::X * 11.0);
    }

    #[test]
    fn stop_command_is_a_noop_with_empty_selection() {
        let mut world = RtsWorld::default();
        let id = world.spawn(PLAYER, Vec2::ZERO);
        world.unit_mut(id).unwrap().order = UnitOrder::Move(Vec2::X * 100.0);
        world.unit_mut(id).unwrap().velocity = Vec2::new(4.0, 2.0);
        world
            .unit_mut(id)
            .unwrap()
            .queued_orders
            .push_back(UnitOrder::Patrol(Vec2::ZERO, Vec2::X * 20.0));

        world.issue_stop();

        let unit = world.unit(id).unwrap();
        assert_eq!(unit.order, UnitOrder::Move(Vec2::X * 100.0));
        assert_eq!(unit.velocity, Vec2::new(4.0, 2.0));
        assert_eq!(unit.queued_orders.len(), 1);
    }

    #[test]
    fn movement_clamps_large_steps_to_destination() {
        let mut world = RtsWorld::default();
        let id = world.spawn(PLAYER, Vec2::ZERO);
        world.select_point(Vec2::ZERO, PLAYER, false);
        let destination = Vec2::new(50.0, 0.0);
        world.issue_move(destination, 0.0);

        // A ten-second tick is intentionally much larger than the travel
        // time. The unit should arrive exactly, not overshoot and oscillate.
        world.update(10.0);

        let unit = world.unit(id).unwrap();
        assert_eq!(unit.position, destination);
        assert_eq!(unit.velocity, Vec2::ZERO);
        assert_eq!(unit.order, UnitOrder::Idle);
    }

    #[test]
    fn attack_orders_hold_at_engagement_range() {
        let mut world = RtsWorld::default();
        let attacker = world.spawn(PLAYER, Vec2::ZERO);
        let target = world.spawn(FactionId(2), Vec2::new(500.0, 0.0));
        world.unit_mut(attacker).unwrap().engagement_range = 100.0;
        world.unit_mut(attacker).unwrap().order = UnitOrder::Attack(target);

        // A large step crosses the firing line. The unit should stop 100
        // world units short of the target and keep its attack order instead
        // of consuming it like a Move command.
        world.update(10.0);

        let unit = world.unit(attacker).unwrap();
        assert_eq!(unit.position, Vec2::new(400.0, 0.0));
        assert_eq!(unit.velocity, Vec2::ZERO);
        assert_eq!(unit.order, UnitOrder::Attack(target));
    }

    #[test]
    fn attack_orders_inside_engagement_range_do_not_snap_or_consume() {
        let mut world = RtsWorld::default();
        let attacker = world.spawn(PLAYER, Vec2::ZERO);
        let target = world.spawn(FactionId(2), Vec2::new(60.0, 0.0));
        world.unit_mut(attacker).unwrap().engagement_range = 100.0;
        world.unit_mut(attacker).unwrap().order = UnitOrder::Attack(target);

        world.update(1.0);

        let unit = world.unit(attacker).unwrap();
        assert_eq!(unit.position, Vec2::ZERO);
        assert_eq!(unit.velocity, Vec2::ZERO);
        assert_eq!(unit.order, UnitOrder::Attack(target));
    }

    #[test]
    fn stale_target_order_advances_to_queued_work() {
        let mut world = RtsWorld::default();
        let attacker = world.spawn(PLAYER, Vec2::ZERO);
        let target = world.spawn(FactionId(2), Vec2::new(100.0, 0.0));
        world.unit_mut(attacker).unwrap().order = UnitOrder::Attack(target);
        world
            .unit_mut(attacker)
            .unwrap()
            .queued_orders
            .push_back(UnitOrder::Move(Vec2::new(40.0, 0.0)));
        world.unit_mut(target).unwrap().health = 0.0;

        world.update(1.0);

        let unit = world.unit(attacker).unwrap();
        assert_eq!(unit.order, UnitOrder::Move(Vec2::new(40.0, 0.0)));
        assert_eq!(unit.velocity, Vec2::ZERO);
    }

    #[test]
    fn disconnected_power_components_resolve_independently() {
        let mut grid = PowerGrid::default();
        grid.add_node(PowerNode {
            id: PowerNodeId(0),
            supply: 3,
            demand: 0,
            online: true,
        });
        grid.add_node(PowerNode {
            id: PowerNodeId(1),
            supply: 0,
            demand: 2,
            online: true,
        });
        grid.add_node(PowerNode {
            id: PowerNodeId(2),
            supply: 0,
            demand: 1,
            online: true,
        });
        grid.link(PowerNodeId(0), PowerNodeId(1));
        assert!(grid.is_powered(PowerNodeId(1)));
        assert!(!grid.is_powered(PowerNodeId(2)));
        grid.link(PowerNodeId(1), PowerNodeId(2));
        assert!(grid.is_powered(PowerNodeId(2)));
    }

    #[test]
    fn control_groups_drop_destroyed_or_hostile_units_on_recall() {
        let mut world = RtsWorld::default();
        let first = world.spawn(PLAYER, Vec2::ZERO);
        world.spawn(PLAYER, Vec2::X);
        world.spawn(FactionId(2), Vec2::Y);
        world.select_bounds(
            Aabb::from_center_size(Vec2::ZERO, Vec2::splat(10.0)),
            PLAYER,
            false,
        );
        assert!(world.assign_control_group(1));
        world.unit_mut(first).unwrap().health = 0.0;
        assert!(world.recall_control_group(1, PLAYER));
        assert_eq!(world.selection().ids().len(), 1);
        assert!(!world.selection().contains(first));
    }

    #[test]
    fn support_targeting_chooses_lowest_health_ratio_deterministically() {
        let mut world = RtsWorld::default();
        let engineer = world.spawn(PLAYER, Vec2::ZERO);
        let first = world.spawn(PLAYER, Vec2::new(20.0, 0.0));
        let second = world.spawn(PLAYER, Vec2::new(30.0, 0.0));
        let enemy = world.spawn(FactionId(2), Vec2::new(10.0, 0.0));
        let distant = world.spawn(PLAYER, Vec2::new(500.0, 0.0));
        world.unit_mut(first).unwrap().health = 50.0;
        world.unit_mut(second).unwrap().health = 25.0;
        world.unit_mut(second).unwrap().max_health = 50.0;
        world.unit_mut(enemy).unwrap().health = 1.0;
        world.unit_mut(distant).unwrap().health = 1.0;

        assert_eq!(
            world.most_damaged_ally_in_range(engineer, PLAYER, 100.0),
            Some(first)
        );

        world.unit_mut(first).unwrap().health = 100.0;
        assert_eq!(
            world.most_damaged_ally_in_range(engineer, PLAYER, 100.0),
            Some(second)
        );
        world.unit_mut(second).unwrap().health = 0.0;
        assert_eq!(
            world.most_damaged_ally_in_range(engineer, PLAYER, 100.0),
            None
        );
    }
}
