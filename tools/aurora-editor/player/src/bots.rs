//! Play-test bots: they explore the running game by trying many short moves
//! from the most promising moments found so far, then report what a person
//! would run into. The method is a small version of Go-Explore.
use super::*;
use aurora_engine::screen_space::{Billboard, BillboardLook};
use aurora_project::{Action, Event, TriggerAction};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const STEP: f32 = 1.0 / 60.0;
/// Real time per frame spent simulating, so the editor stays responsive.
const FRAME_MS: f64 = 9.0;
/// Size of the places that bots tell apart.
const CELL: f32 = 1.5;
const MAX_LEGS: usize = 40_000;

/// Repeatable random numbers. The simulation can still diverge between runs.
struct Dice(u64);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
    fn pick(&mut self, count: usize) -> usize {
        ((self.roll() * count as f32) as usize).min(count.saturating_sub(1))
    }
}

/// Two runs in the same place that achieved the same count as one.
#[derive(Clone, PartialEq, Eq, Hash)]
struct Key {
    cell: [i32; 3],
    collected: usize,
    used: usize,
    /// Where moving platforms are in their cycle, so waiting for one counts.
    phase: u8,
    variables: Vec<(String, i32)>,
}

/// A stretch of input held for a number of steps.
#[derive(Clone, Copy)]
struct Leg {
    before: Option<usize>,
    walk: Vec2,
    jump: bool,
    interact: bool,
    steps: u16,
}

struct Moment {
    simulation: Simulation,
    time: f32,
    leg: Option<usize>,
    tries: u32,
    progress: f32,
}

struct Heat {
    position: Vec3,
    visits: u32,
}

/// Something worth walking to.
struct Target {
    part: usize,
    id: Id,
    name: String,
    collectible: bool,
    goal: bool,
}

pub struct Bots {
    revision: u64,
    scene: Id,
    seed: u16,
    dice: Dice,
    /// Simulated seconds to spend.
    budget: f32,
    spent: f32,
    moments: Vec<Moment>,
    /// Places seen, with the best time to get there.
    known: HashMap<Key, f32>,
    legs: Vec<Leg>,
    capacity: usize,
    targets: Vec<Target>,
    found: BTreeSet<usize>,
    heat: BTreeMap<[i32; 3], Heat>,
    deaths: Vec<Vec3>,
    losses: u32,
    runs: u32,
    /// Final leg and seconds of the quickest finish.
    finish: Option<(usize, f32)>,
    /// Final leg, collected count, and seconds of the fullest run.
    best: Option<(usize, usize, f32)>,
    has_goal: bool,
    /// Where the goal is, and how far the player starts from it.
    aim: Option<(Vec3, f32)>,
    /// Seconds for the slowest platform to come around.
    cycle: Option<f32>,
    pub visible: bool,
}

fn cell(at: Vec3) -> [i32; 3] {
    (at / CELL).floor().as_ivec3().to_array()
}

impl Bots {
    pub fn new(player: &Player, minutes: f32, seed: u16) -> Result<Self, String> {
        if seed == 0 {
            return Err("Bot seed must be between 1 and 65535".into());
        }
        let editor = &player.editor;
        let scene = editor.scene();
        let world = scene.world_transforms(0.0, None);
        let parts = editor.project().evaluate(scene, &world, 0.0);
        let simulation = Simulation::new(&parts, |id| player.models.triangles(id));
        if !simulation.has_player() {
            return Err("Add a player to the scene first, so there is something to test".into());
        }
        let targets = parts
            .iter()
            .enumerate()
            .filter_map(|(part, item)| {
                let components = &item.item.components;
                let action = components.trigger.as_ref().map(|trigger| trigger.action);
                let ruled = components.rules.iter().any(|rule| {
                    matches!(rule.when, Event::Use | Event::Enter)
                        && !rule.actions.iter().any(|action| {
                            matches!(action, Action::Damage { .. } | Action::Lose { .. })
                        })
                });
                (matches!(action, Some(TriggerAction::Collect | TriggerAction::Goal)) || ruled)
                    .then(|| Target {
                        part,
                        id: item.owner,
                        name: item.item.name.clone(),
                        collectible: action == Some(TriggerAction::Collect),
                        goal: action == Some(TriggerAction::Goal),
                    })
            })
            .collect::<Vec<Target>>();
        // Winning can also be the outcome of any rule.
        let has_goal = targets.iter().any(|target| target.goal)
            || parts.iter().any(|item| {
                let mut rules = item.item.components.rules.iter();
                rules.any(|rule| rule.actions.iter().any(|a| matches!(a, Action::Win { .. })))
            });
        let aim = targets
            .iter()
            .find(|target| target.goal)
            .and_then(|target| {
                let at = parts[target.part].matrix.w_axis.truncate();
                let (start, _) = simulation.player()?;
                Some((at, at.distance(start).max(1.0)))
            });
        let cycle = parts
            .iter()
            .filter_map(|part| part.item.components.motion.as_ref())
            .map(|motion| motion.period)
            .reduce(f32::max);
        Ok(Self {
            aim,
            cycle,
            revision: editor.revision(),
            scene: scene.id,
            seed,
            dice: Dice(u64::from(seed).wrapping_mul(0x9E37_79B9_7F4A_7C15)),
            budget: minutes * 60.0,
            spent: 0.0,
            // Copies of big scenes take more memory, so keep fewer of them.
            capacity: (40_000 / (parts.len() + 40)).clamp(40, 500),
            moments: vec![Moment {
                simulation,
                time: 0.0,
                leg: None,
                tries: 0,
                progress: 0.0,
            }],
            known: HashMap::new(),
            legs: Vec::new(),
            targets,
            found: BTreeSet::new(),
            heat: BTreeMap::new(),
            deaths: Vec::new(),
            losses: 0,
            runs: 0,
            finish: None,
            best: None,
            has_goal,
            visible: true,
        })
    }

    pub fn running(&self) -> bool {
        self.spent < self.budget && self.legs.len() < MAX_LEGS
    }

    pub fn fits(&self, editor: &Editor) -> bool {
        self.revision == editor.revision() && self.scene == editor.scene().id
    }

    /// Explores for a few milliseconds.
    pub fn work(&mut self, editor: &Editor) {
        let start = now_ms();
        while self.running() && now_ms() - start < FRAME_MS {
            self.explore(editor);
        }
        if !self.running() {
            // Only the report and the recorded input are needed from here on.
            self.moments = Vec::new();
            self.known = HashMap::new();
        }
    }

    fn choose(&mut self) -> usize {
        let mut best = (0, f32::MIN);
        for _ in 0..12 {
            let at = self.dice.pick(self.moments.len());
            let moment = &self.moments[at];
            let luck = self.dice.roll() * 1.6;
            // Places that few runs have passed are where the level goes on.
            let visits = moment
                .simulation
                .player()
                .and_then(|(at, _)| self.heat.get(&cell(at)))
                .map_or(0, |heat| heat.visits);
            let score = moment.progress * 2.0
                - (moment.tries as f32).sqrt() * 0.9
                - (visits as f32).ln_1p() * 0.6
                + luck;
            if score > best.1 {
                best = (at, score);
            }
        }
        best.0
    }

    /// Tries one short move from a promising moment.
    fn explore(&mut self, editor: &Editor) {
        let from = self.choose();
        self.moments[from].tries += 1;
        let mut simulation = self.moments[from].simulation.clone();
        let mut time = self.moments[from].time;
        let mut leg = self.moments[from].leg;
        let project = editor.project();
        let Some(scene) = project.scene(self.scene) else {
            self.budget = 0.0;
            return;
        };
        self.runs += 1;
        let deaths = simulation.deaths.len();
        // A run is a few legs long, so jumps and turns combine.
        let legs = 1 + self.dice.pick(4);
        let mut heading = self.dice.roll() * std::f32::consts::TAU;
        if self.dice.roll() < 0.6 {
            let world = scene.world_transforms(time, None);
            let parts = project.evaluate(scene, &world, time);
            if let Some(toward) = self.nearest(&simulation, &parts) {
                heading = toward + (self.dice.roll() - 0.5) * 0.7;
            }
        }
        for _ in 0..legs {
            heading += (self.dice.roll() - 0.5) * 1.1;
            let way = Vec3::new(heading.sin(), 0.0, heading.cos());
            let right = Vec3::new(simulation.yaw.cos(), 0.0, -simulation.yaw.sin());
            let forward = Vec3::new(-simulation.yaw.sin(), 0.0, -simulation.yaw.cos());
            // Waiting pays off next to moving platforms.
            let still = self.dice.roll() < 0.07;
            let walk = if still {
                Vec2::ZERO
            } else {
                Vec2::new(way.dot(right), way.dot(forward))
            };
            let next = Leg {
                before: leg,
                walk,
                jump: !still && self.dice.roll() < 0.4,
                interact: simulation.prompt && self.dice.roll() < 0.7,
                steps: 14 + (self.dice.roll() * if still { 120.0 } else { 40.0 }) as u16,
            };
            let mut ran = 0;
            for step in 0..next.steps {
                time += STEP;
                let world = scene.world_transforms(time, None);
                let parts = project.evaluate(scene, &world, time);
                let first = step == 0;
                simulation.step(
                    STEP,
                    &parts,
                    Controls {
                        walk: next.walk,
                        jump: next.jump && first,
                        interact: next.interact && first,
                    },
                );
                ran += 1;
                if simulation.goal.is_some() || simulation.deaths.len() > deaths {
                    break;
                }
            }
            self.spent += f32::from(ran) * STEP;
            self.legs.push(Leg { steps: ran, ..next });
            leg = Some(self.legs.len() - 1);
            simulation.cues.clear();
            if !self.note(&simulation, time, self.legs.len() - 1, deaths) {
                return;
            }
        }
        self.keep(simulation, time, leg);
    }

    /// Direction to something still worth reaching.
    fn nearest(&mut self, simulation: &Simulation, parts: &[Evaluated<'_>]) -> Option<f32> {
        let (at, _) = simulation.player()?;
        let mut near: Vec<_> = self
            .targets
            .iter()
            .filter(|target| {
                !simulation.is_gone(target.part) && !simulation.is_used_up(target.part)
            })
            .filter_map(|target| {
                let place = parts.get(target.part)?.matrix.w_axis.truncate();
                let away = (place - at) * Vec3::new(1.0, 0.4, 1.0);
                // What no bot has reached yet is more interesting.
                let known = f32::from(u8::from(self.found.contains(&target.part)));
                (away.length() > 0.6).then_some((
                    away.length() + known * 6.0,
                    place - at,
                    target.goal,
                ))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Mostly what is close, but also straight for the goal or anything else,
        // or a trail of extras would hold everyone back.
        let mood = self.dice.roll();
        let goal = near.iter().position(|(_, _, goal)| *goal);
        let choice = match goal {
            Some(goal) if mood < 0.3 => goal,
            _ if mood < 0.5 => self.dice.pick(near.len()),
            _ => self.dice.pick(near.len().min(3)),
        };
        near.get(choice).map(|(_, way, _)| way.x.atan2(way.z))
    }

    /// Records what a run did. Returns whether it can go on.
    fn note(&mut self, simulation: &Simulation, time: f32, leg: usize, deaths: usize) -> bool {
        if simulation.deaths.len() > deaths {
            self.deaths.push(simulation.deaths[deaths]);
            return false;
        }
        let Some((at, _)) = simulation.player() else {
            return false;
        };
        let heat = self.heat.entry(cell(at)).or_insert(Heat {
            position: at,
            visits: 0,
        });
        heat.visits += 1;
        let collected = simulation.collected();
        for target in &self.targets {
            if target.collectible && simulation.is_gone(target.part) {
                self.found.insert(target.part);
            }
        }
        if collected > 0
            && self.best.is_none_or(|(_, count, seconds)| {
                collected > count || collected == count && time < seconds
            })
        {
            self.best = Some((leg, collected, time));
        }
        match &simulation.goal {
            Some(goal) if goal.lost => {
                self.losses += 1;
                false
            }
            Some(_) => {
                if self.finish.is_none_or(|(_, seconds)| time < seconds) {
                    self.finish = Some((leg, time));
                }
                false
            }
            None => true,
        }
    }

    fn keep(&mut self, simulation: Simulation, time: f32, leg: Option<usize>) {
        let Some((at, true)) = simulation.player() else {
            return;
        };
        let collected = simulation.collected();
        let key = Key {
            cell: cell(at),
            collected,
            used: simulation.used_up(),
            phase: self
                .cycle
                .map_or(0, |cycle| ((time / cycle).fract() * 4.0) as u8),
            variables: simulation
                .variables
                .iter()
                .map(|(name, value)| (name.clone(), (value * 10.0) as i32))
                .collect(),
        };
        // Coming back later to a known place teaches nothing.
        if self
            .known
            .get(&key)
            .is_some_and(|&seconds| seconds <= time + 1.0)
        {
            return;
        }
        let changed = simulation.variables.values().filter(|v| **v != 0.0).count();
        let progress = (collected + changed + simulation.used_up()) as f32 - time * 0.004
            + self
                .aim
                .map_or(0.0, |(goal, far)| (1.0 - at.distance(goal) / far) * 2.5);
        self.known.insert(key, time);
        let moment = Moment {
            simulation,
            time,
            leg,
            tries: 0,
            progress,
        };
        if self.moments.len() < self.capacity {
            self.moments.push(moment);
            return;
        }
        // Replace the most used up of a few, but never the start.
        let worn = (0..8)
            .map(|_| 1 + self.dice.pick(self.moments.len() - 1))
            .max_by_key(|&at| {
                let moment = &self.moments[at];
                moment.tries as i64 * 4 - (moment.progress * 6.0) as i64
            });
        if let Some(at) = worn {
            self.moments[at] = moment;
        }
    }

    /// Input of the quickest finish, or else of the fullest run.
    pub fn recording(&self) -> Option<VecDeque<Controls>> {
        let last = self
            .finish
            .map(|(leg, _)| leg)
            .or(self.best.map(|(leg, _, _)| leg))?;
        let mut order = Vec::new();
        let mut at = Some(last);
        while let Some(leg) = at {
            order.push(leg);
            at = self.legs[leg].before;
        }
        let mut controls = VecDeque::new();
        for leg in order.into_iter().rev().map(|leg| self.legs[leg]) {
            for step in 0..leg.steps {
                controls.push_back(Controls {
                    walk: leg.walk,
                    jump: leg.jump && step == 0,
                    interact: leg.interact && step == 0,
                });
            }
        }
        Some(controls)
    }

    /// Places where runs ended badly, most frequent first.
    fn danger(&self) -> Vec<(Vec3, u32)> {
        let mut spots: BTreeMap<[i32; 3], (Vec3, u32)> = BTreeMap::new();
        for &at in &self.deaths {
            let spot = spots.entry(cell(at * 0.5)).or_insert((at, 0));
            spot.1 += 1;
        }
        let mut spots: Vec<_> = spots.into_values().collect();
        spots.sort_by_key(|spot| std::cmp::Reverse(spot.1));
        spots
    }

    pub fn report(&self) -> Value {
        let all = self.targets.iter().filter(|target| target.collectible);
        let missed: Vec<_> = all
            .clone()
            .filter(|target| !self.found.contains(&target.part))
            .take(30)
            .map(|target| json!({ "id": target.id, "name": target.name }))
            .collect();
        let has_goal = self.has_goal;
        let round = |v: f32| (v * 10.0).round() / 10.0;
        json!({
            "running": self.running(), "progress": (self.spent / self.budget).min(1.0),
            "minutes": round(self.spent / 60.0), "runs": self.runs, "seed": self.seed,
            "has_goal": has_goal,
            "finished": self.finish.is_some(),
            "fastest_seconds": self.finish.map(|(_, seconds)| round(seconds)),
            "most_collected": self.best.map_or(0, |(_, count, _)| count),
            "collectibles": all.count(), "never_collected": missed,
            "deaths": self.deaths.len(), "losses": self.losses,
            "danger": self.danger().iter().take(6)
                .map(|(at, count)| json!({ "position": at.to_array().map(round), "deaths": count }))
                .collect::<Vec<_>>(),
            "places_explored": self.heat.len(),
            "can_watch": self.finish.is_some() || self.best.is_some(),
            "visible": self.visible,
        })
    }

    /// Where bots went, from cool to hot, and where they died.
    pub fn draw(&self, viewport: &Viewport, renderer: &mut Renderer, vp: Mat4, size: Vec2) {
        let most = self
            .heat
            .values()
            .map(|heat| heat.visits)
            .max()
            .unwrap_or(1) as f32;
        for heat in self.heat.values() {
            let hot = (heat.visits as f32).ln_1p() / most.ln_1p();
            let cool =
                Vec3::new(0.05, 0.35, 1.0).lerp(Vec3::new(0.1, 0.9, 0.3), (hot * 2.0).min(1.0));
            let color = cool.lerp(Vec3::new(1.0, 0.35, 0.03), (hot * 2.0 - 1.0).max(0.0));
            renderer.queue_billboard(Billboard {
                position: heat.position - Vec3::Y * 0.5,
                radius: CELL * 0.62,
                color: (color * 1.1).to_array(),
                opacity: 0.25 + 0.4 * hot,
                look: BillboardLook::Glow,
                seed: 0.0,
                turn: 0.0,
            });
        }
        for (at, _) in self.danger().iter().take(40) {
            viewport.draw_marker(renderer, vp, size, *at, Color::rgb(1.0, 0.16, 0.14));
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Request {
    /// Simulated minutes to explore. Starts a new test.
    minutes: Option<f32>,
    seed: Option<u16>,
    watch: bool,
    visible: Option<bool>,
    clear: bool,
}

impl Player {
    pub fn command_bots(&mut self, args: &Value) -> Result<(), String> {
        let request: Request =
            serde_json::from_value(args.clone()).map_err(|error| error.to_string())?;
        if request.clear {
            self.bots = None;
        }
        if let Some(minutes) = request.minutes {
            if !(0.1..=60.0).contains(&minutes) {
                return Err("Test between 0.1 and 60 simulated minutes".into());
            }
            let bots = Bots::new(self, minutes, request.seed.unwrap_or(1))?;
            if self.playing {
                self.reset_play();
                self.playing = false;
            }
            self.bots = Some(bots);
        }
        if let Some(visible) = request.visible {
            self.bots.as_mut().ok_or("No playtest yet")?.visible = visible;
        }
        if request.watch {
            let bots = self.bots.as_ref().ok_or("No playtest yet")?;
            if !bots.fits(&self.editor) {
                return Err("The scene changed since this playtest; run it again".into());
            }
            let recording = bots
                .recording()
                .ok_or("No bot finished or collected anything")?;
            self.reset_play();
            self.playing = true;
            self.play.replay = recording;
        }
        Ok(())
    }

    /// Lets the bots continue, and drops results that no longer apply.
    pub fn update_bots(&mut self) {
        let Some(bots) = &mut self.bots else {
            return;
        };
        if !bots.fits(&self.editor) {
            self.bots = None;
        } else if bots.running() && !self.playing {
            bots.work(&self.editor);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::simulation::tests::{entity, ground, hero, scene, CUBE};

    fn test(entities: &[String], minutes: f32) -> (Player, Bots) {
        let project = scene(&entities.join(","));
        let player = Player::new(project, true);
        let mut bots = Bots::new(&player, minutes, 1).unwrap();
        while bots.running() {
            bots.work(&player.editor);
        }
        (player, bots)
    }

    #[test]
    fn seeded_tests_repeat_and_invalid_requests_preserve_the_run() {
        let mut player = Player::new(scene(&[ground(), hero([0.0, 1.0, 0.0])].join(",")), true);
        let mut start = |args: Value| {
            player.command_bots(&args).unwrap();
            let bots = player.bots.as_mut().unwrap();
            let seed = bots.report()["seed"].as_u64().unwrap();
            (seed, bots.dice.roll(), bots.dice.roll())
        };
        let original = start(json!({"minutes":1}));
        assert_eq!(original, start(json!({"minutes":1,"seed":1})));
        let other = start(json!({"minutes":1,"seed":65535}));
        assert_ne!(original.1, other.1);
        assert_eq!(other, start(json!({"minutes":1,"seed":65535})));
        for bad in [0, -1, 65536] {
            assert!(player
                .command_bots(&json!({"minutes":1,"seed":bad}))
                .is_err());
            assert_eq!(player.bots.as_ref().unwrap().seed, 65535);
        }
    }

    #[test]
    fn bots_finish_a_level_and_their_input_replays_exactly() {
        let gem = format!(r#"{CUBE},"trigger":{{"action":"collect"}}"#);
        let sealed = entity(8, "null", [0.0, 14.0, 0.0], [1.0; 3], &gem);
        let goal = r#""trigger":{"action":"goal","message":"Done"}"#;
        let (player, bots) = test(
            &[
                ground(),
                hero([0.0, 1.0, 0.0]),
                // A wall in the way, too tall to jump over.
                entity(4, "null", [0.0, 1.5, -3.0], [6.0, 3.0, 1.0], CUBE),
                entity(5, "null", [3.0, 0.9, 1.0], [1.0; 3], &gem),
                sealed,
                entity(6, "null", [0.0, 0.9, -8.0], [1.5; 3], goal),
            ],
            6.0,
        );
        let report = bots.report();
        assert_eq!(report["finished"], true, "{report}");
        assert_eq!(report["never_collected"][0]["id"], 8);
        assert_eq!(report["never_collected"].as_array().unwrap().len(), 1);

        let project = player.editor.project();
        let shown = player.editor.scene();
        let parts = |time| project.evaluate(shown, &shown.world_transforms(time, None), time);
        let mut simulation = Simulation::new(&parts(0.0), |_| None);
        let mut time = 0.0;
        for controls in bots.recording().unwrap() {
            assert!(simulation.goal.is_none());
            time += STEP;
            simulation.step(STEP, &parts(time), controls);
        }
        assert!(simulation.goal.is_some_and(|goal| !goal.lost));
        assert!((time - bots.finish.unwrap().1).abs() < 0.01);
    }

    #[test]
    fn bots_report_where_players_die() {
        let pit = entity(
            4,
            "null",
            [0.0, 0.5, -4.0],
            [40.0, 1.0, 2.0],
            r#""trigger":{"action":"respawn"}"#,
        );
        let goal = entity(
            5,
            "null",
            [0.0, 1.0, -9.0],
            [1.0; 3],
            r#""trigger":{"action":"goal"}"#,
        );
        let (_, bots) = test(&[ground(), hero([0.0, 1.0, 0.0]), pit, goal], 1.0);
        let report = bots.report();
        assert!(report["deaths"].as_u64().unwrap() > 3, "{report}");
        let z = report["danger"][0]["position"][2].as_f64().unwrap();
        assert!((-5.5..-2.5).contains(&z), "{report}");
    }

    /// Slow: `cargo test --release -p aurora-scene sample -- --ignored --nocapture`
    #[test]
    #[ignore = "plays the sample for hours of game time"]
    fn bots_finish_the_sample_game() {
        let sample = PLAYGROUND.replace("$explorer", &base64::encode(EXPLORER));
        let mut finished = 0;
        for seed in 1..=6 {
            let player = Player::new(Project::parse(&sample).unwrap(), true);
            let mut bots = Bots::new(&player, 40.0, seed).unwrap();
            while bots.running() && bots.finish.is_none() {
                bots.work(&player.editor);
            }
            println!(
                "{seed}: {:?} after {:.0} min",
                bots.finish,
                bots.spent / 60.0
            );
            finished += usize::from(bots.finish.is_some());
        }
        assert!(finished >= 5, "{finished} of 6");
    }
}
