//! Rules, health, and enemies.
use super::*;
use aurora_project::{Action, Enemy, Event, Rule};
use rapier3d::parry::query::distance;

/// Rules can trigger each other through signals; this bounds one step's work.
const MAX_CHAIN: usize = 256;
/// Events handled in one step, whether or not a rule hears them.
const MAX_HAPPENINGS: usize = 1024;
/// How close counts as touching a solid object, and as within reach.
const TOUCH: f32 = 0.08;
const REACH: f32 = 1.3;
/// Seconds without damage after being hurt.
const SHIELD: f32 = 1.0;
/// How long an enemy keeps looking after losing sight of the player.
const MEMORY: f32 = 2.5;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Happening {
    Start,
    Enter,
    Exit,
    Use,
    Signal(String),
    Defeated,
}

#[derive(Clone)]
pub(super) struct Script {
    pub(super) part: usize,
    rule: Rule,
    clock: f32,
    pub(super) done: bool,
}

/// Where rules notice the player.
#[derive(Clone)]
pub(super) struct Volume {
    part: usize,
    shape: SharedShape,
    offset: Isometry<f32>,
    usable: bool,
    touching: bool,
}

/// An object on its way to a new offset from its authored place.
#[derive(Clone)]
pub(super) struct Glide {
    from: Vec3,
    to: Vec3,
    elapsed: f32,
    seconds: f32,
}

impl Glide {
    fn offset(&self) -> Vec3 {
        let t = (self.elapsed / self.seconds.max(1e-3)).min(1.0);
        self.from.lerp(self.to, t * t * (3.0 - 2.0 * t))
    }
}

#[derive(Clone)]
pub(super) struct Foe {
    pub(super) actor: usize,
    pub(super) shape: SharedShape,
    config: Enemy,
    health: f32,
    full: f32,
    velocity: Vec3,
    facing: f32,
    cooldown: f32,
    memory: f32,
    seen: Vec3,
    /// Side it prefers when walking around something.
    side: f32,
}

impl Foe {
    pub(super) fn new(actor: usize, part: &Evaluated<'_>) -> Self {
        let config = part.item.components.enemy.unwrap_or_default();
        let health = part.item.components.health.map_or(1.0, |health| health.max);
        let forward = Pose::of(part.matrix).rotation * Vec3::NEG_Z;
        Self {
            actor,
            shape: character_shape(config.height),
            config,
            health,
            full: health,
            velocity: Vec3::ZERO,
            facing: (-forward.x).atan2(-forward.z),
            cooldown: 0.0,
            memory: 0.0,
            seen: Vec3::ZERO,
            side: if actor.is_multiple_of(2) { 1.0 } else { -1.0 },
        }
    }
}

/// Objects called `name` that a rule on `part` can reach: first within its own
/// prefab instance, then anywhere in the scene.
fn named(keys: &[(Id, Id)], names: &[String], part: usize, name: &str) -> Vec<usize> {
    let (owner, id) = keys[part];
    let find = |inside: bool| -> Vec<usize> {
        (0..keys.len())
            .filter(|&at| {
                names[at] == name
                    && if inside {
                        keys[at].0 == owner
                    } else {
                        keys[at].0 == keys[at].1
                    }
            })
            .collect()
    };
    let nearby = if owner == id { Vec::new() } else { find(true) };
    if nearby.is_empty() {
        find(false)
    } else {
        nearby
    }
}

pub(super) fn sliding(
    parts: &[Evaluated<'_>],
    keys: &[(Id, Id)],
    names: &[String],
) -> BTreeSet<usize> {
    let mut found = BTreeSet::new();
    for (at, part) in parts.iter().enumerate() {
        for action in part
            .item
            .components
            .rules
            .iter()
            .flat_map(|rule| &rule.actions)
        {
            match action {
                Action::Move { target: None, .. } => {
                    found.insert(at);
                }
                Action::Move {
                    target: Some(name), ..
                } => found.extend(named(keys, names, at, name)),
                _ => {}
            }
        }
    }
    found
}

pub(super) fn scripts(
    parts: &[Evaluated<'_>],
    shape: impl Fn(&Evaluated<'_>) -> Option<(SharedShape, Isometry<f32>)>,
) -> (Vec<Script>, Vec<Volume>) {
    let mut scripts = Vec::new();
    let mut volumes = Vec::new();
    for (at, part) in parts.iter().enumerate() {
        let rules = &part.item.components.rules;
        scripts.extend(rules.iter().map(|rule| Script {
            part: at,
            rule: rule.clone(),
            clock: 0.0,
            done: false,
        }));
        let usable = rules.iter().any(|rule| rule.when == Event::Use);
        let spatial = usable
            || rules
                .iter()
                .any(|r| matches!(r.when, Event::Enter | Event::Exit));
        if let Some((shape, offset)) = spatial.then(|| shape(part)).flatten() {
            volumes.push(Volume {
                part: at,
                shape,
                offset,
                usable,
                touching: false,
            });
        }
    }
    (scripts, volumes)
}

impl Simulation {
    pub(super) fn cue(&mut self, sound: SoundKind, at: Option<Vec3>) {
        self.cues.push(Cue { sound, at });
    }

    pub(super) fn advance_glides(&mut self, dt: f32) {
        for glide in self.glides.values_mut() {
            glide.elapsed = (glide.elapsed + dt).min(glide.seconds);
        }
    }

    /// The authored parts with everything rules have moved in its new place.
    pub(super) fn slide<'a, 'p>(&self, parts: &'a [Evaluated<'p>]) -> Cow<'a, [Evaluated<'p>]> {
        if self.glides.is_empty() {
            return Cow::Borrowed(parts);
        }
        let mut moved = parts.to_vec();
        for (at, part) in moved.iter_mut().enumerate() {
            let shift: Vec3 = std::iter::successors(Some(at), |&at| self.parents[at])
                .filter_map(|at| {
                    let offset = self.glides.get(&at)?.offset();
                    Some(self.parents[at].map_or(offset, |parent| {
                        parts[parent].matrix.transform_vector3(offset)
                    }))
                })
                .sum();
            part.matrix = Mat4::from_translation(shift) * part.matrix;
        }
        Cow::Owned(moved)
    }

    /// Matches collision to what is still in the scene.
    pub(super) fn refresh_solids(&mut self) {
        for (at, handle) in std::mem::take(&mut self.solids) {
            let solid = !self.is_gone(at);
            if let Some(collider) = self.colliders.get_mut(handle) {
                if collider.is_enabled() != solid {
                    collider.set_enabled(solid);
                }
            }
            self.solids.push((at, handle));
        }
        self.queries.update(&self.colliders);
        self.stale_queries = true;
    }

    fn variable(&self, name: &str) -> f32 {
        match name {
            "score" => self.points as f32,
            "collected" => self.collected.len() as f32,
            "health" => self.health.map_or(0.0, |(now, _)| now),
            _ => self.variables.get(name).copied().unwrap_or(0.0),
        }
    }

    fn set_variable(&mut self, name: &str, value: f32) {
        match name {
            "score" => self.points = value.max(0.0) as u32,
            "health" => {
                let change = self.variable("health") - value;
                self.hurt(change, true);
            }
            "collected" => {}
            _ => {
                let value = value.clamp(-1e9, 1e9);
                self.variables.insert(name.to_owned(), value);
            }
        }
    }

    /// Hurts the player, or heals with a negative amount.
    fn hurt(&mut self, amount: f32, certain: bool) {
        let Some(avatar) = &self.avatar else { return };
        if amount > 0.0 {
            if self.shield > 0.0 && !certain {
                return;
            }
            self.shield = SHIELD;
            let at = self.actors[avatar.actor].current.position;
            self.cue(SoundKind::Hurt, Some(at));
        }
        match &mut self.health {
            Some((now, max)) => {
                *now = (*now - amount).min(*max);
                if *now <= 0.0 {
                    self.die();
                }
            }
            // Without a health component one hit is enough.
            None if amount > 0.0 => self.die(),
            None => {}
        }
    }

    /// Back to the last checkpoint with full health.
    pub(super) fn die(&mut self) {
        let Some(actor) = self.avatar.as_ref().map(|avatar| avatar.actor) else {
            return;
        };
        self.deaths.push(self.actors[actor].current.position);
        self.happenings
            .push((Some(self.actors[actor].part), Happening::Defeated));
        if let Some((now, max)) = &mut self.health {
            *now = *max;
        }
        self.shield = SHIELD;
        self.respawn(actor);
        // Enemies go home too, or they would wait where the player returns.
        for at in 0..self.foes.len() {
            self.foes[at].memory = 0.0;
            self.foes[at].velocity = Vec3::ZERO;
            self.respawn(self.foes[at].actor);
        }
    }

    pub(super) fn move_foes(&mut self, dt: f32) {
        self.shield = (self.shield - dt).max(0.0);
        let Some((player, _)) = self.player() else {
            return;
        };
        for at in 0..self.foes.len() {
            let part = self.actors[self.foes[at].actor].part;
            if !self.is_gone(part) {
                self.move_foe(at, dt, player);
                self.fight(at);
            }
        }
    }

    fn move_foe(&mut self, at: usize, dt: f32, player: Vec3) {
        let foe = &self.foes[at];
        let actor = &self.actors[foe.actor];
        let position = actor.current.position;
        let height = foe.config.height;
        let target_body = self
            .avatar
            .as_ref()
            .map(|avatar| self.actors[avatar.actor].body);
        let own = actor.body;
        let not_character = |_: ColliderHandle, collider: &Collider| {
            collider.parent() != target_body && collider.parent() != Some(own)
        };
        let filter = QueryFilter::default().predicate(&not_character);
        let clear = |from: Vec3, direction: Vec3, reach: f32| {
            let ray = Ray::new(Point::from(vector(from)), vector(direction));
            self.queries
                .cast_ray(&self.bodies, &self.colliders, &ray, reach, true, filter)
                .is_none()
        };
        let toward = player - position;
        let sees = toward.length() < foe.config.sight
            && clear(
                position + Vec3::Y * height * 0.35,
                toward.normalize_or_zero(),
                toward.length(),
            );
        let memory = if sees {
            MEMORY
        } else {
            (foe.memory - dt).max(0.0)
        };
        let seen = if sees { player } else { foe.seen };
        let (goal, speed) = if memory > 0.0 {
            (seen, foe.config.speed)
        } else {
            (actor.start.position, foe.config.speed * 0.5)
        };
        let heading = (goal - position) * Vec3::new(1.0, 0.0, 1.0);
        let mut side = foe.side;
        let mut wanted = Vec3::ZERO;
        if heading.length() > 0.25 {
            // Take the straightest way that is neither blocked nor a drop.
            let look = height * 0.6 + 0.4;
            let open = |angle: f32| {
                let way = Quat::from_rotation_y(angle) * heading.normalize();
                let knee = position - Vec3::Y * height * 0.15;
                let ahead = position + way * look;
                (clear(knee, way, look.min(heading.length()))
                    && !clear(ahead, Vec3::NEG_Y, height * 0.5 + 1.2))
                .then_some(way)
            };
            // Commit to one side, and turn around only when it is closed.
            let way = [side, -side].into_iter().find_map(|side| {
                [0.0_f32, 0.4, 0.8, 1.2, 1.57, 1.95]
                    .into_iter()
                    .find_map(|angle| open(angle * side).map(|way| (way, side)))
            });
            if let Some((way, chosen)) = way {
                wanted = way * speed;
                side = chosen;
            }
        }
        let grip = 1.0 - (-dt * 10.0).exp();
        let mut velocity = foe.velocity.lerp(wanted, grip);
        velocity.y = foe.velocity.y - PLAYER_GRAVITY * dt;
        let controller = KinematicCharacterController {
            offset: CharacterLength::Absolute(0.02),
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Relative(0.2),
                min_width: CharacterLength::Absolute(0.15),
                include_dynamic_bodies: false,
            }),
            snap_to_ground: Some(CharacterLength::Relative(0.15)),
            ..KinematicCharacterController::default()
        };
        let moved = controller.move_shape(
            dt,
            &RigidBodySet::new(),
            &self.colliders,
            &self.queries,
            foe.shape.as_ref(),
            &Isometry::translation(position.x, position.y, position.z),
            vector(velocity * dt),
            QueryFilter::default().exclude_rigid_body(own),
            |_| {},
        );
        if moved.grounded {
            velocity.y = 0.0;
        }
        let mut facing = foe.facing;
        if wanted.length() > 0.1 {
            let turn = ((-wanted.x).atan2(-wanted.z) - facing + std::f32::consts::PI)
                .rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            facing += turn * (1.0 - (-8.0 * dt).exp());
        }
        let next = Pose {
            position: position + moved.translation.into_glam(),
            rotation: Quat::from_rotation_y(facing),
        };
        let foe = &mut self.foes[at];
        (foe.velocity, foe.facing, foe.memory, foe.seen, foe.side) =
            (velocity, facing, memory, seen, side);
        foe.cooldown = (foe.cooldown - dt).max(0.0);
        self.actors[foe.actor].current = next;
        self.bodies[own].set_next_kinematic_position(next.isometry());
    }

    /// Landing on an enemy hurts it. Any other contact hurts the player.
    fn fight(&mut self, at: usize) {
        let Some(avatar) = &self.avatar else { return };
        let foe = &self.foes[at];
        let (hero, enemy) = (
            self.actors[avatar.actor].current,
            self.actors[foe.actor].current,
        );
        let gap = distance(
            &hero.isometry(),
            avatar.shape.as_ref(),
            &enemy.isometry(),
            foe.shape.as_ref(),
        );
        if gap.is_ok_and(|gap| gap > 0.1) || foe.cooldown > 0.0 {
            return;
        }
        let above = (avatar.config.height + foe.config.height) * 0.5;
        let part = self.actors[foe.actor].part;
        if hero.position.y - enemy.position.y > above * 0.7 && avatar.velocity.y <= 0.01 {
            self.cue(SoundKind::Hit, Some(enemy.position));
            let foe = &mut self.foes[at];
            foe.health -= 1.0;
            foe.cooldown = 0.35;
            if foe.health <= 0.0 {
                self.defeated.insert(part);
                self.happenings.push((Some(part), Happening::Defeated));
                self.refresh_solids();
            }
            if let Some(avatar) = &mut self.avatar {
                avatar.velocity.y = (2.0 * PLAYER_GRAVITY).sqrt();
                avatar.grounded = false;
                avatar.since_ground = f32::INFINITY;
            }
        } else if foe.config.damage > 0.0 && self.shield <= 0.0 {
            let damage = foe.config.damage;
            self.foes[at].cooldown = 0.6;
            let away =
                ((hero.position - enemy.position) * Vec3::new(1.0, 0.0, 1.0)).normalize_or(Vec3::Z);
            if let Some(avatar) = &mut self.avatar {
                avatar.velocity = away * 9.0 + Vec3::Y * 5.0;
                avatar.grounded = false;
            }
            self.hurt(damage, false);
        }
    }

    fn gap_to(&self, volume: &Volume, parts: &[Evaluated<'_>]) -> f32 {
        let Some(avatar) = &self.avatar else {
            return f32::INFINITY;
        };
        let pose = Pose::of(self.place(volume.part, parts, 1.0)).isometry() * volume.offset;
        let player = self.actors[avatar.actor].current.isometry();
        distance(&player, avatar.shape.as_ref(), &pose, volume.shape.as_ref())
            .unwrap_or(f32::INFINITY)
    }

    pub(super) fn run_rules(&mut self, dt: f32, parts: &[Evaluated<'_>], interact: bool) {
        self.prompt = false;
        if !self.started {
            self.started = true;
            self.happenings.push((None, Happening::Start));
        }
        let mut nearest: Option<(f32, usize)> = None;
        for at in 0..self.volumes.len() {
            let part = self.volumes[at].part;
            let gap = if self.is_gone(part) {
                f32::INFINITY
            } else {
                self.gap_to(&self.volumes[at], parts)
            };
            let volume = &mut self.volumes[at];
            let touching = gap <= TOUCH;
            if touching != volume.touching {
                volume.touching = touching;
                let happening = if touching {
                    Happening::Enter
                } else {
                    Happening::Exit
                };
                self.happenings.push((Some(part), happening));
            }
            let volume = &self.volumes[at];
            if volume.usable && gap <= REACH && nearest.is_none_or(|(best, _)| gap < best) {
                // Used-up one-time rules no longer offer themselves.
                let ready = self.scripts.iter().any(|script| {
                    script.part == part && !script.done && script.rule.when == Event::Use
                });
                if ready {
                    nearest = Some((gap, part));
                }
            }
        }
        if let Some((_, part)) = nearest {
            self.prompt = true;
            if interact {
                self.happenings.push((Some(part), Happening::Use));
            }
        }
        let mut ready = Vec::new();
        for at in 0..self.scripts.len() {
            if let Event::Timer { seconds } = self.scripts[at].rule.when {
                if self.is_gone(self.scripts[at].part) {
                    continue;
                }
                let script = &mut self.scripts[at];
                script.clock += dt;
                if script.clock >= seconds {
                    script.clock -= seconds;
                    ready.push(at);
                }
            }
        }
        let (mut ran, mut heard) = (0, 0);
        loop {
            for at in std::mem::take(&mut ready) {
                ran += 1;
                if ran > MAX_CHAIN || heard > MAX_HAPPENINGS {
                    self.happenings.clear();
                    self.message = Some("Too many rules set each other off".into());
                    return;
                }
                self.run_script(at, parts);
            }
            if self.happenings.is_empty() {
                return;
            }
            for (part, happening) in std::mem::take(&mut self.happenings) {
                heard += 1;
                // Queue no more than it takes to notice the limit.
                let room = (MAX_CHAIN + 1).saturating_sub(ran + ready.len());
                if room == 0 || heard > MAX_HAPPENINGS {
                    break;
                }
                let hearing = self.scripts.iter().enumerate().filter_map(|(at, script)| {
                    let hears = part.is_none_or(|part| part == script.part)
                        && match (&script.rule.when, &happening) {
                            (Event::Start, Happening::Start)
                            | (Event::Enter, Happening::Enter)
                            | (Event::Exit, Happening::Exit)
                            | (Event::Use, Happening::Use)
                            | (Event::Defeated, Happening::Defeated) => true,
                            (Event::Signal { name }, Happening::Signal(sent)) => name == sent,
                            _ => false,
                        };
                    hears.then_some(at)
                });
                ready.extend(hearing.take(room));
            }
        }
    }

    fn run_script(&mut self, at: usize, parts: &[Evaluated<'_>]) {
        let script = &self.scripts[at];
        let holds = |rule: &Rule| {
            rule.conditions
                .iter()
                .all(|condition| condition.holds(self.variable(&condition.variable)))
        };
        if script.done || !holds(&script.rule) {
            return;
        }
        let part = script.part;
        let (actions, once) = (script.rule.actions.clone(), script.rule.once);
        self.scripts[at].done = once;
        for action in actions {
            self.act(part, action, parts);
        }
    }

    fn act(&mut self, part: usize, action: Action, parts: &[Evaluated<'_>]) {
        let targets = |target: Option<String>| match target {
            Some(name) => named(&self.keys, &self.names, part, &name),
            None => vec![part],
        };
        match action {
            Action::Set { variable, value } => self.set_variable(&variable, value),
            Action::Add { variable, value } => {
                let value = self.variable(&variable) + value;
                self.set_variable(&variable, value);
            }
            Action::Message { text } => self.message = Some(text),
            Action::Signal { name } => self.happenings.push((None, Happening::Signal(name))),
            Action::Show { target } => {
                for at in targets(target) {
                    self.hidden.remove(&at);
                }
                self.refresh_solids();
            }
            Action::Hide { target } => {
                let found = targets(target);
                self.hidden.extend(found);
                self.refresh_solids();
            }
            Action::Move {
                target,
                offset,
                seconds,
            } => {
                for at in targets(target) {
                    let from = self.glides.get(&at).map_or(Vec3::ZERO, Glide::offset);
                    let glide = Glide {
                        from,
                        to: offset.into(),
                        elapsed: 0.0,
                        seconds,
                    };
                    self.glides.insert(at, glide);
                }
            }
            Action::Teleport { target } => {
                let place = targets(Some(target))
                    .first()
                    .map(|&at| self.place(at, parts, 1.0));
                if let (Some(place), Some(avatar)) = (place, &mut self.avatar) {
                    avatar.velocity = Vec3::ZERO;
                    let actor = &mut self.actors[avatar.actor];
                    actor.current.position = place.w_axis.truncate();
                    actor.previous = actor.current;
                    self.bodies[actor.body].set_position(actor.current.isometry(), true);
                }
            }
            Action::Damage { amount } => self.hurt(amount, false),
            Action::Checkpoint => {
                if let Some(avatar) = &self.avatar {
                    self.spawn = Some(self.actors[avatar.actor].current);
                    self.save = true;
                }
            }
            Action::PlaySound { sound } => {
                let at = self.place(part, parts, 1.0).w_axis.truncate();
                self.cue(sound, Some(at));
            }
            Action::Win { text, scene } => self.end(scene, text, false),
            Action::Lose { text } => self.end(None, text, true),
        }
    }

    fn end(&mut self, scene: Option<Id>, message: String, lost: bool) {
        if self.goal.is_none() {
            self.goal = Some(Goal {
                scene,
                message,
                lost,
            });
            self.cue(
                if lost {
                    SoundKind::Lose
                } else {
                    SoundKind::Win
                },
                None,
            );
        }
    }

    pub fn enemies(&self) -> usize {
        self.foes
            .iter()
            .filter(|foe| !self.is_gone(self.actors[foe.actor].part))
            .count()
    }

    pub fn saved(&self) -> Saved {
        let keys = |set: &BTreeSet<usize>| set.iter().map(|&at| self.keys[at]).collect();
        Saved {
            progress: self.progress(),
            spawn: self.spawn.map(|pose| (pose.position.to_array(), self.yaw)),
            collected: keys(&self.collected),
            defeated: keys(&self.defeated),
            hidden: keys(&self.hidden),
            moved: self
                .glides
                .iter()
                .map(|(&at, glide)| (self.keys[at], glide.to.to_array()))
                .collect(),
            done: (0..self.scripts.len())
                .filter(|&at| self.scripts[at].done)
                .collect(),
        }
    }

    pub fn resume(&mut self, saved: Saved) {
        let place: BTreeMap<_, _> = self
            .keys
            .iter()
            .enumerate()
            .map(|(at, key)| (*key, at))
            .collect();
        let set = |keys: Vec<(Id, Id)>| {
            keys.iter()
                .filter_map(|key| place.get(key).copied())
                .collect()
        };
        self.collected = set(saved.collected);
        self.defeated = set(saved.defeated);
        self.hidden = set(saved.hidden);
        for (key, to) in saved.moved {
            if let Some(&at) = place.get(&key) {
                let to = Vec3::from(to);
                self.glides.insert(
                    at,
                    Glide {
                        from: to,
                        to,
                        elapsed: 0.0,
                        seconds: 0.0,
                    },
                );
            }
        }
        for at in saved.done {
            if let Some(script) = self.scripts.get_mut(at) {
                script.done = true;
            }
        }
        self.restore(saved.progress);
        if let (Some((position, yaw)), Some(avatar)) = (saved.spawn, &mut self.avatar) {
            let pose = Pose {
                position: position.into(),
                rotation: Quat::from_rotation_y(yaw),
            };
            avatar.facing = yaw;
            self.yaw = yaw;
            self.spawn = Some(pose);
            let actor = avatar.actor;
            self.respawn(actor);
        }
        self.refresh_solids();
    }

    /// Current health of an enemy, for its health bar.
    pub fn foes(&self) -> impl Iterator<Item = (Vec3, f32)> + '_ {
        self.foes.iter().filter_map(|foe| {
            let actor = &self.actors[foe.actor];
            let hurt = foe.health < foe.full && !self.is_gone(actor.part);
            let top = actor.current.position + Vec3::Y * (foe.config.height * 0.5 + 0.3);
            hurt.then_some((top, foe.health / foe.full))
        })
    }

    /// How the character that controls a part is moving.
    pub fn gait(&self, key: (Id, Id)) -> Gait {
        let Some(at) = self.keys.iter().position(|&known| known == key) else {
            return Gait::Idle;
        };
        let (velocity, airborne) = match (&self.avatar, self.owners[at]) {
            (Some(avatar), Some(actor)) if avatar.actor == actor => {
                (avatar.velocity, avatar.since_ground > JUMP_GRACE)
            }
            (_, Some(actor)) => match self.foes.iter().find(|foe| foe.actor == actor) {
                Some(foe) => (foe.velocity, foe.velocity.y < -3.0),
                None => return Gait::Idle,
            },
            _ => return Gait::Idle,
        };
        let speed = Vec2::new(velocity.x, velocity.z).length();
        if airborne {
            Gait::Air
        } else if speed > 0.35 {
            Gait::Walk(speed)
        } else {
            Gait::Idle
        }
    }

    /// Continues `old` after its document changed, so a level can be edited
    /// while it is being played. New objects start as authored.
    pub fn continue_from(&mut self, old: &Self) {
        let place: BTreeMap<_, _> = self
            .keys
            .iter()
            .enumerate()
            .map(|(at, key)| (*key, at))
            .collect();
        let now = |at: usize| place.get(&old.keys[at]).copied();
        let set = |old: &BTreeSet<usize>| old.iter().filter_map(|&at| now(at)).collect();
        self.collected = set(&old.collected);
        self.defeated = set(&old.defeated);
        self.hidden = set(&old.hidden);
        self.glides = old
            .glides
            .iter()
            .filter_map(|(&at, glide)| Some((now(at)?, glide.clone())))
            .collect();
        for actor in &mut self.actors {
            let key = self.keys[actor.part];
            let Some(before) = old.actors.iter().find(|other| old.keys[other.part] == key) else {
                continue;
            };
            // Something the edit itself moved belongs where it was put.
            let moved = before.start.position.distance(actor.start.position) > 1e-3
                || before.start.rotation.angle_between(actor.start.rotation) > 1e-2;
            if moved {
                continue;
            }
            (actor.previous, actor.current) = (before.previous, before.current);
            let body = &mut self.bodies[actor.body];
            body.set_position(actor.current.isometry(), true);
            if let Some(before) = old.bodies.get(before.body).filter(|_| body.is_dynamic()) {
                body.set_linvel(*before.linvel(), true);
                body.set_angvel(*before.angvel(), true);
            }
        }
        if let (Some(avatar), Some(before)) = (&mut self.avatar, &old.avatar) {
            avatar.velocity = before.velocity;
            avatar.grounded = before.grounded;
            avatar.facing = before.facing;
            (self.yaw, self.pitch) = (old.yaw, old.pitch);
        }
        for foe in &mut self.foes {
            let key = self.keys[self.actors[foe.actor].part];
            let before = old
                .foes
                .iter()
                .find(|other| old.keys[old.actors[other.actor].part] == key);
            if let Some(before) = before {
                foe.health = (before.health / before.full * foe.full).max(0.1);
            }
        }
        for script in &mut self.scripts {
            let key = self.keys[script.part];
            let before = old
                .scripts
                .iter()
                .find(|other| old.keys[other.part] == key && other.rule == script.rule);
            if let Some(before) = before {
                (script.clock, script.done) = (before.clock, before.done);
            }
        }
        for volume in &mut self.volumes {
            let key = self.keys[volume.part];
            volume.touching = old
                .volumes
                .iter()
                .any(|other| old.keys[other.part] == key && other.touching);
        }
        self.started = old.started;
        self.spawn = old.spawn;
        self.deaths.clone_from(&old.deaths);
        self.restore(old.progress());
        self.refresh_solids();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::*;
    use super::*;

    fn ruled(rules: &str) -> String {
        format!(r#""rules":[{rules}]"#)
    }

    fn named_entity(id: u32, name: &str, at: [f32; 3], scale: [f32; 3], parts: &str) -> String {
        entity(id, "null", at, scale, parts).replace(&format!("Object {id}"), name)
    }

    fn still(seconds: f32, run: &mut Run) {
        run.step(seconds, Controls::default());
    }

    #[test]
    fn a_locked_door_opens_with_enough_keys_and_lets_the_player_through() {
        let key = |id, z| {
            let rule = r#"{"when":{"event":"enter"},"do":[{"action":"add","variable":"keys","value":1},
                {"action":"hide"}],"once":true}"#;
            entity(
                id,
                "null",
                [0.0, 0.9, z],
                [0.5; 3],
                &format!(r#""body":{{"kind":"none"}},{}"#, ruled(rule)),
            )
        };
        let plate = |need: u32| {
            let rule = format!(
                r#"{{"when":{{"event":"enter"}},"if":[{{"variable":"keys","is":"at_least","value":{need}}}],
                "do":[{{"action":"move","target":"Door","offset":[0,4,0],"seconds":0.4}},
                {{"action":"play_sound","sound":"door"}},{{"action":"message","text":"Open"}}]}}"#
            );
            // A solid plate notices being stood on.
            entity(
                6,
                "null",
                [0.0, 0.01, -5.0],
                [3.0, 0.02, 1.0],
                &format!("{CUBE},{}", ruled(&rule)),
            )
        };
        let door = named_entity(7, "Door", [0.0, 1.5, -8.0], [6.0, 3.0, 0.5], CUBE);
        for (need, passes) in [(2, true), (3, false)] {
            let mut run = Run::new(&[
                ground(),
                hero([0.0, 1.0, 0.0]),
                key(4, -1.5),
                key(5, -3.0),
                plate(need),
                door.clone(),
            ]);
            run.step(3.0, forward());
            assert_eq!(run.simulation.variables["keys"], 2.0);
            assert!(run.place(4).is_none());
            assert_eq!(run.player().z < -9.0, passes, "{}", run.player());
            assert_eq!(
                run.simulation
                    .cues
                    .iter()
                    .any(|cue| cue.sound == SoundKind::Door),
                passes
            );
        }
    }

    #[test]
    fn switches_need_the_use_key_and_signals_reach_other_objects() {
        let switch =
            r#"{"when":{"event":"use"},"do":[{"action":"signal","name":"power"}],"once":true}"#;
        let lamp = r#"{"when":{"event":"start"},"do":[{"action":"hide"}]},
            {"when":{"event":"signal","name":"power"},"do":[{"action":"show"}]}"#;
        let mut run = Run::new(&[
            ground(),
            hero([0.0, 1.0, 0.0]),
            entity(
                4,
                "null",
                [0.0, 1.0, -1.5],
                [0.6, 2.0, 0.6],
                &format!("{CUBE},{}", ruled(switch)),
            ),
            entity(
                5,
                "null",
                [5.0, 1.0, 0.0],
                [1.0; 3],
                &format!("{CUBE},{}", ruled(lamp)),
            ),
        ]);
        still(0.3, &mut run);
        assert!(run.simulation.prompt && run.place(5).is_none());
        run.step(
            STEP,
            Controls {
                interact: true,
                ..Controls::default()
            },
        );
        still(STEP, &mut run);
        assert!(run.place(5).is_some());
        assert!(
            !run.simulation.prompt,
            "a used-up switch stops offering itself"
        );
    }

    #[test]
    fn timers_repeat_and_endless_signal_loops_are_stopped() {
        let tick = r#"{"when":{"event":"timer","seconds":0.5},"do":[{"action":"add","variable":"ticks","value":1}]}"#;
        let mut run = Run::new(&[entity(4, "null", [0.0; 3], [1.0; 3], &ruled(tick))]);
        still(2.2, &mut run);
        assert_eq!(run.simulation.variables["ticks"], 4.0);
        let echo = r#"{"when":{"event":"start"},"do":[{"action":"signal","name":"a"}]},
            {"when":{"event":"signal","name":"a"},"do":[{"action":"signal","name":"a"}]}"#;
        let mut run = Run::new(&[entity(4, "null", [0.0; 3], [1.0; 3], &ruled(echo))]);
        still(STEP * 2.0, &mut run);
        assert!(run
            .simulation
            .message
            .as_deref()
            .unwrap()
            .contains("Too many rules"));
    }

    #[test]
    fn health_checkpoints_and_saved_progress() {
        let hero = entity(
            3,
            "null",
            [0.0, 1.0, 0.0],
            [1.0; 3],
            r#""player":{},"health":{"max":2}"#,
        );
        let unseen = r#""body":{"kind":"none"}"#;
        let flag = r#"{"when":{"event":"enter"},"do":[{"action":"checkpoint"},{"action":"set","variable":"stage","value":2}]}"#;
        let spikes = r#"{"when":{"event":"enter"},"do":[{"action":"damage","amount":1}]}"#;
        let level = [
            ground(),
            hero,
            entity(
                4,
                "null",
                [0.0, 0.9, -4.0],
                [1.0; 3],
                &format!("{unseen},{}", ruled(flag)),
            ),
            entity(
                5,
                "null",
                [0.0, 0.9, -7.0],
                [1.0; 3],
                &format!("{unseen},{}", ruled(spikes)),
            ),
        ];
        let mut run = Run::new(&level);
        run.step(1.6, forward());
        assert_eq!(run.simulation.health, Some((1.0, 2.0)));
        assert!(run.simulation.save);
        run.simulation.hurt(1.0, true);
        assert_eq!(run.simulation.health, Some((2.0, 2.0)));
        assert_eq!(run.simulation.deaths.len(), 1);
        assert!(
            (-5.0..-3.0).contains(&run.player().z),
            "back at the checkpoint"
        );

        let text = serde_json::to_string(&run.simulation.saved()).unwrap();
        let mut later = Run::new(&level);
        later
            .simulation
            .resume(serde_json::from_str(&text).unwrap());
        assert!((-5.0..-3.0).contains(&later.player().z));
        assert_eq!(later.simulation.variables["stage"], 2.0);
    }

    fn guard(z: f32, extra: &str) -> String {
        entity(
            8,
            "null",
            [0.0, 0.75, z],
            [1.0; 3],
            &format!(r#""enemy":{{"speed":3}}{extra}"#),
        )
    }

    #[test]
    fn enemies_chase_around_walls_and_hurt_until_stomped() {
        let wall = entity(4, "null", [0.0, 1.0, -4.0], [3.0, 2.0, 0.4], CUBE);
        let mut run = Run::new(&[ground(), hero([0.0, 1.0, 0.0]), guard(-7.0, ""), wall]);
        still(1.0, &mut run);
        assert!(
            (run.place(8).unwrap().z + 7.0).abs() < 0.2,
            "cannot see through walls"
        );
        // Once it has seen the player it walks around the wall.
        run.simulation.foes[0].memory = 60.0;
        still(6.0, &mut run);
        assert!(!run.simulation.deaths.is_empty());

        let defeated = format!(
            ",{}",
            ruled(
                r#"{"when":{"event":"defeated"},"do":[{"action":"add","variable":"score","value":50}]}"#
            )
        );
        let mut run = Run::new(&[ground(), hero([0.0, 5.0, -3.0]), guard(-3.0, &defeated)]);
        still(1.2, &mut run);
        assert_eq!((run.simulation.enemies(), run.simulation.points), (0, 50));
        assert!(run.simulation.deaths.is_empty());
    }

    #[test]
    fn enemies_do_not_walk_off_ledges() {
        let island = |id, z| entity(id, "null", [0.0, -0.5, z], [6.0, 1.0, 6.0], CUBE);
        let mut run = Run::new(&[
            island(2, 0.0),
            island(4, -9.0),
            hero([0.0, 1.0, 0.0]),
            guard(-8.0, ""),
        ]);
        still(5.0, &mut run);
        let guard = run.place(8).unwrap();
        assert!(guard.y > 0.5 && guard.z < -5.5, "{guard}");
    }

    #[test]
    fn rules_that_multiply_are_stopped() {
        // Each signal sets off every rule, and each rule sends sixteen more.
        let send = [r#"{"action":"signal","name":"a"}"#; 16].join(",");
        let echo = format!(r#"{{"when":{{"event":"signal","name":"a"}},"do":[{send}]}}"#);
        let begin = format!(r#"{{"when":{{"event":"start"}},"do":[{send}]}}"#);
        let rules = ruled(&[vec![begin], vec![echo; 31]].concat().join(","));
        let mut run = Run::new(&[
            ground(),
            hero([0.0, 1.0, 0.0]),
            entity(4, "null", [5.0; 3], [1.0; 3], &rules),
        ]);
        still(STEP, &mut run);
        assert!(run
            .simulation
            .message
            .as_deref()
            .is_some_and(|text| text.contains("Too many")));
        assert!(run.simulation.happenings.is_empty());
    }

    #[test]
    fn an_opened_gate_stays_open_when_the_level_is_edited() {
        let gate = format!(
            "{CUBE},{}",
            ruled(r#"{"when":{"event":"use"},"do":[{"action":"hide"}],"once":true}"#)
        );
        let mut run = Run::new(&[
            ground(),
            hero([0.0, 0.92, 4.0]),
            entity(4, "null", [0.0, 1.5, 0.0], [3.0, 3.0, 0.4], &gate),
        ]);
        let ahead = Controls {
            walk: Vec2::new(0.0, 1.0),
            ..Controls::default()
        };
        run.step(0.9, ahead);
        run.step(
            STEP,
            Controls {
                interact: true,
                ..Controls::default()
            },
        );
        still(0.3, &mut run);
        assert_eq!(run.simulation.used_up(), 1);
        let mut next = Simulation::new(&Run::parts(&run.project, run.time), |_| None);
        next.continue_from(&run.simulation);
        run.simulation = next;
        run.step(1.5, ahead);
        assert!(run.player().z < -2.0, "{}", run.player());
    }

    #[test]
    fn editing_while_playing_keeps_the_game_going() {
        let gem = format!(r#"{CUBE},"trigger":{{"action":"collect","points":5}}"#);
        let mut level = vec![
            ground(),
            hero([0.0, 1.0, 0.0]),
            entity(4, "null", [0.0, 0.9, -2.0], [1.0; 3], &gem),
        ];
        let mut run = Run::new(&level);
        run.step(1.0, forward());
        let before = run.player();
        level.push(entity(9, "null", [0.0, 1.0, -9.0], [10.0, 4.0, 1.0], CUBE));
        let mut next = Run::new(&level);
        next.simulation.continue_from(&run.simulation);
        assert_eq!(next.player(), before);
        assert_eq!(
            (next.simulation.points, next.simulation.collected()),
            (5, 1)
        );
        next.step(3.0, forward());
        assert!(next.player().z > -8.6, "the new wall is solid");
    }
}
