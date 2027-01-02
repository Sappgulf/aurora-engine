//! Everything around a running game: controls, menus, sound, HUD, and saved
//! progress. The simulation itself knows nothing about any of these.
use super::*;
use crate::simulation::Saved;
use aurora_engine::save::{SaveEnvelope, SaveStore};
use aurora_engine::soundscape::{hear, LoopVoice, Soundscape};
use aurora_engine::TouchPoint;
use aurora_project::{Sound, SoundKind};

fn toast_seconds(text: &str) -> f32 {
    (1.5 + text.chars().count() as f32 / 17.0).clamp(2.5, 7.0)
}
const SAVE_VERSION: u32 = 1;
/// Imported sounds are registered after the built-in ones.
const FILE_SOUNDS: u64 = 1000;
/// Thumb travel for full speed, in pixels.
const STICK: f32 = 56.0;

const PLAIN: Color = Color::rgb(0.9, 0.93, 0.96);
const ACCENT: Color = Color::rgb(1.0, 0.82, 0.42);

/// Input an agent queued for the player, held for `seconds`.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Drive {
    /// Right and forward, each -1..=1.
    pub walk: [f32; 2],
    pub jump: bool,
    /// Use what is within reach.
    pub interact: bool,
    /// Degrees turned over the whole step. Positive turns right and looks up.
    pub turn: [f32; 2],
    pub seconds: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Running,
    Title,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Start,
    Continue,
    Resume,
    Restart,
    Pause,
    Jump,
    Use,
    SkipIntro,
}

#[derive(Clone, Copy, Debug)]
pub struct Intro {
    pub elapsed: f64,
    duration: f64,
}
impl Intro {
    fn remaining(self) -> f64 {
        (self.duration - self.elapsed).max(0.0)
    }
}

/// Everything that exists only while playing.
#[derive(Default)]
pub struct Play {
    pub simulation: Option<Simulation>,
    /// Scene reached through a goal, when it is not the edited one.
    pub scene: Option<Id>,
    pub script: VecDeque<Drive>,
    /// Exact input of a play-test bot being shown.
    pub replay: VecDeque<Controls>,
    pub toast: Option<(String, f32)>,
    pub finished: Option<String>,
    pub seconds: f32,
    pub stage: Stage,
    pub intro: Option<Intro>,
    /// Hold gameplay controls neutral until intro/skip inputs are released.
    pub intro_handoff: bool,
    /// Carried into the scene that is about to begin.
    arriving: Option<simulation::Progress>,
    resuming: Option<Saved>,
    /// Buttons drawn in the latest frame, as centre and half size.
    buttons: Vec<(Vec2, Vec2, Choice)>,
    tapped: Vec<Choice>,
}

impl Play {
    pub fn score(&self) -> u32 {
        self.simulation.as_ref().map_or(0, |sim| sim.points)
    }
}

#[derive(Serialize, Deserialize)]
struct Progress {
    scene: Id,
    state: Saved,
}

fn hit(buttons: &[(Vec2, Vec2, Choice)], at: Vec2) -> Option<Choice> {
    buttons
        .iter()
        .find(|(center, half, _)| (at - *center).abs().cmple(*half).all())
        .map(|entry| entry.2)
}

// Input and the exported title screen must see the same linked characters
// as the simulation. Project validation rules out nested prefab instances.
fn has_player(project: &Project, scene: &Scene) -> bool {
    project.scene_has_player(scene)
}

impl Player {
    pub fn queue_drive(&mut self, args: &Value) -> Result<(), String> {
        let steps: Vec<Drive> =
            serde_json::from_value(args.clone()).map_err(|error| error.to_string())?;
        if !self.playing {
            return Err("Start Play first".into());
        }
        let scene = shown_scene(&self.editor, self.play.scene);
        if !has_player(self.editor.project(), scene) {
            return Err("The scene has no object with a player component".into());
        }
        if self.play.intro.is_some()
            || (self.play.simulation.is_none()
                && scene.intro_seconds.is_some()
                && self.play.resuming.is_none())
        {
            return Err("Gameplay intro is pending. Finish or explicitly skip it first".into());
        }
        let valid = steps.len() <= 64
            && steps.iter().all(|step| {
                (0.0..=20.0).contains(&step.seconds)
                    && step.walk.iter().all(|v| (-1.0..=1.0).contains(v))
                    && step.turn.iter().all(|v| (-720.0..=720.0).contains(v))
            })
            && steps.iter().map(|step| step.seconds).sum::<f32>() <= 30.0;
        if !valid {
            return Err("Input is out of range: up to 64 steps and 30 seconds in total".into());
        }
        self.play.script = steps.into();
        self.play.intro_handoff = false;
        self.play.stage = Stage::Running;
        Ok(())
    }

    fn save_store(&self) -> SaveStore<Progress> {
        SaveStore::new("aurora-scene", self.editor.project().name.clone())
    }

    /// Exported games open on a title; the editor's Play starts right away.
    pub fn open_title(&mut self) {
        if !self.authoring && has_player(self.editor.project(), self.editor.scene()) {
            self.play.stage = Stage::Title;
            self.saved = self.save_store().load().ok().flatten().is_some();
        }
    }

    /// Explicit skip has no effect when a scene is paused, at its title or
    /// already controlling the player. The fixture and agent path share this.
    pub fn skip_intro(&mut self) -> Result<(), String> {
        if self.play.stage != Stage::Running || self.play.intro.is_none() {
            return Err("No running gameplay intro to skip".into());
        }
        self.play.intro = None;
        self.play.intro_handoff = true;
        self.play.tapped.clear();
        Ok(())
    }

    pub fn choose(&mut self, choice: Choice) {
        match choice {
            Choice::Start => self.play.stage = Stage::Running,
            Choice::Resume => self.play.stage = Stage::Running,
            Choice::Pause => self.play.stage = Stage::Paused,
            Choice::Restart => self.reset_play(),
            Choice::Continue => {
                if let Ok(Some(save)) = self.save_store().load() {
                    let Progress { scene, state } = save.payload;
                    if self.editor.project().scene(scene).is_some() {
                        self.play = Play {
                            scene: Some(scene),
                            resuming: Some(state),
                            ..Play::default()
                        };
                    }
                }
                self.play.stage = Stage::Running;
            }
            Choice::Jump | Choice::Use if self.play.intro.is_none() && !self.play.intro_handoff => {
                self.play.tapped.push(choice)
            }
            Choice::SkipIntro => {
                let _ = self.skip_intro();
            }
            Choice::Jump | Choice::Use => (),
        }
    }

    /// Menus and pause. Returns whether the game should ignore this input.
    pub fn menu_input(&mut self, input: &Input) -> bool {
        if self
            .play
            .simulation
            .as_ref()
            .is_none_or(|s| !s.has_player())
        {
            return false;
        }
        let mut choice = input
            .touches()
            .iter()
            .filter(|touch| touch.began)
            .find_map(|touch| hit(&self.play.buttons, touch.start));
        if choice.is_none() && input.mouse_pressed(MouseButton::Left) {
            choice = hit(&self.play.buttons, input.mouse_position);
        }
        let accept = input.key_pressed(KeyCode::Space) || input.key_pressed(KeyCode::Enter);
        let pad = |button| {
            input
                .first_pad()
                .is_some_and(|pad| input.pad_button_pressed(pad, button))
        };
        let pause = input.key_pressed(KeyCode::KeyP)
            || (!self.authoring && input.key_pressed(KeyCode::Escape))
            || pad(PadButton::Start);
        let in_intro = self.play.intro.is_some() && self.play.stage == Stage::Running;
        if in_intro && (input.key_pressed(KeyCode::Enter) || pad(PadButton::North)) {
            choice = Some(Choice::SkipIntro);
        }
        if in_intro && matches!(choice, Some(Choice::Jump | Choice::Use)) {
            choice = None;
        }
        choice = choice.or(match self.play.stage {
            Stage::Title if self.saved && input.key_pressed(KeyCode::KeyC) => {
                Some(Choice::Continue)
            }
            Stage::Title if accept || pad(PadButton::South) => Some(Choice::Start),
            Stage::Paused if accept || pause => Some(Choice::Resume),
            Stage::Running if pause && self.play.finished.is_none() => Some(Choice::Pause),
            _ => None,
        });
        if input.key_pressed(KeyCode::KeyM) && !input.control_down() {
            self.muted = !self.muted;
        }
        let held = self.play.stage != Stage::Running;
        if let Some(choice) = choice {
            self.choose(choice);
        }
        held || choice.is_some() || in_intro || self.play.intro_handoff
    }

    /// The thumb steering the player, if any.
    fn stick<'a>(&self, input: &'a Input) -> Option<&'a TouchPoint> {
        let width = self.view_size.x;
        input.touches().iter().find(|touch| {
            touch.start.x < width * 0.45 && hit(&self.play.buttons, touch.start).is_none()
        })
    }

    /// A held skip/touch/jump/steering control must be released before gameplay
    /// can use it. This also covers an intro ending during a multi-step frame.
    fn intro_input_idle(input: &Input) -> bool {
        let keys = [
            KeyCode::Enter,
            KeyCode::Space,
            KeyCode::KeyF,
            KeyCode::KeyW,
            KeyCode::KeyA,
            KeyCode::KeyS,
            KeyCode::KeyD,
            KeyCode::KeyQ,
            KeyCode::KeyE,
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
            KeyCode::ArrowLeft,
            KeyCode::ArrowRight,
        ];
        if keys
            .into_iter()
            .any(|key| input.key_down(key) || input.key_pressed(key))
            || input.mouse_down(MouseButton::Left)
            || input.mouse_down(MouseButton::Right)
            || !input.touches().is_empty()
        {
            return false;
        }
        if let Some(pad) = input.first_pad() {
            if [PadButton::North, PadButton::South, PadButton::West]
                .into_iter()
                .any(|button| {
                    input.pad_button_down(pad, button) || input.pad_button_pressed(pad, button)
                })
                || input.pad_left_stick(pad).length_squared() > 0.01
                || input.pad_right_stick(pad).length_squared() > 0.01
            {
                return false;
            }
        }
        true
    }

    /// What the person, or an agent's queued input, asks of the player.
    pub(super) fn controls(&mut self, input: &Input, dt: f32) -> Controls {
        if self.play.intro_handoff {
            if Self::intro_input_idle(input) {
                self.play.intro_handoff = false;
            }
            return Controls::default();
        }
        if let Some(controls) = self.play.replay.pop_front() {
            return controls;
        }
        let swimming = self
            .play
            .simulation
            .as_ref()
            .is_some_and(Simulation::swimming);
        if let Some(step) = self.play.script.front_mut() {
            let share = (dt / step.seconds.max(dt)).min(1.0);
            let controls = Controls {
                walk: Vec2::from(step.walk),
                jump: if swimming {
                    step.jump
                } else {
                    std::mem::take(&mut step.jump)
                },
                interact: std::mem::take(&mut step.interact),
            };
            // `turn` and `seconds` shrink together, so the rate stays constant.
            let turn = Vec2::from(step.turn) * share;
            step.turn = (Vec2::from(step.turn) - turn).to_array();
            step.seconds -= dt;
            if step.seconds <= dt * 0.5 {
                self.play.script.pop_front();
            }
            if let Some(simulation) = &mut self.play.simulation {
                simulation.look(-turn.x.to_radians(), -turn.y.to_radians());
            }
            return controls;
        }
        let held =
            |keys: [KeyCode; 2]| f32::from(u8::from(keys.iter().any(|&k| input.key_down(k))));
        let mut walk = Vec2::new(
            held([KeyCode::KeyD, KeyCode::ArrowRight]) - held([KeyCode::KeyA, KeyCode::ArrowLeft]),
            held([KeyCode::KeyW, KeyCode::ArrowUp]) - held([KeyCode::KeyS, KeyCode::ArrowDown]),
        );
        let mut jump =
            input.key_pressed(KeyCode::Space) || (swimming && input.key_down(KeyCode::Space));
        let mut interact = input.key_pressed(KeyCode::KeyF);
        let mut turn = held([KeyCode::KeyQ; 2]) - held([KeyCode::KeyE; 2]);
        let mut tilt = 0.0;
        if let Some(pad) = input.first_pad() {
            walk += input.pad_left_stick(pad);
            jump |= input.pad_button_pressed(pad, PadButton::South)
                || (swimming && input.pad_button_down(pad, PadButton::South));
            interact |= input.pad_button_pressed(pad, PadButton::West);
            let look = input.pad_right_stick(pad);
            turn -= look.x;
            tilt -= look.y;
        }
        if input.control_down() {
            walk = Vec2::ZERO;
        }
        if let Some(touch) = self.stick(input) {
            let push = (touch.position - touch.start) / STICK;
            walk += Vec2::new(push.x, -push.y);
        }
        if swimming {
            jump |= input
                .touches()
                .iter()
                .any(|touch| hit(&self.play.buttons, touch.start) == Some(Choice::Jump))
                || (input.mouse_down(MouseButton::Left)
                    && hit(&self.play.buttons, input.mouse_position) == Some(Choice::Jump));
        }
        for choice in std::mem::take(&mut self.play.tapped) {
            jump |= choice == Choice::Jump;
            interact |= choice == Choice::Use;
        }
        if let Some(simulation) = &mut self.play.simulation {
            simulation.look(turn * 2.4 * dt, tilt * 1.8 * dt);
        }
        Controls {
            walk,
            jump,
            interact,
        }
    }

    pub fn look_around(&mut self, input: &Input) {
        // A recording only works with the view it was made with.
        if self.play.intro.is_some() || self.play.intro_handoff || !self.play.replay.is_empty() {
            return;
        }
        let mut moved = Vec2::ZERO;
        // Browsers also report the first finger as a mouse.
        if input.touches().is_empty()
            && (input.mouse_down(MouseButton::Left) || input.mouse_down(MouseButton::Right))
        {
            moved = input.mouse_delta;
        }
        let stick = self.stick(input).map(|touch| touch.id);
        for touch in input.touches() {
            if Some(touch.id) != stick && hit(&self.play.buttons, touch.start).is_none() {
                moved += touch.delta * 1.4;
            }
        }
        if let Some(simulation) = &mut self.play.simulation {
            simulation.look(-moved.x * 0.005, moved.y * 0.005);
        }
    }

    /// Builds the simulation for the shown scene, continuing the current one
    /// when only the document changed.
    pub fn prepare_simulation(&mut self) {
        let scene = shown_scene(&self.editor, self.play.scene);
        let world = scene.world_transforms(self.time, None);
        let parts = self.editor.project().evaluate(scene, &world, self.time);
        let mut next = Simulation::new(&parts, |id| self.models.triangles(id));
        // Runs once on entering a new authored scene, not on ordinary live
        // edits. Continuing a save or replaying bot controls skips the intro.
        if self.play.simulation.is_none()
            && self.play.resuming.is_none()
            && self.play.replay.is_empty()
        {
            self.play.intro = scene.intro_seconds.map(|duration| Intro {
                elapsed: 0.0,
                duration: f64::from(duration),
            });
        } else if let Some(intro) = &mut self.play.intro {
            if let Some(duration) = scene
                .intro_seconds
                .map(f64::from)
                .filter(|duration| *duration > intro.elapsed)
            {
                intro.duration = duration;
            } else {
                self.play.intro = None;
                self.play.intro_handoff = true;
            }
        }
        if let Some(progress) = self.play.arriving.take() {
            next.restore(progress);
        }
        if let Some(saved) = self.play.resuming.take() {
            next.resume(saved);
        }
        if let Some(old) = &self.play.simulation {
            next.continue_from(old);
        }
        self.play.simulation = Some(next);
    }

    pub fn advance(&mut self, input: &Input, dt: f32) {
        if let Some(intro) = &mut self.play.intro {
            intro.elapsed = (intro.elapsed + f64::from(dt)).min(intro.duration);
            if intro.remaining() <= f64::EPSILON {
                let _ = self.skip_intro();
            }
            return;
        }
        self.play.seconds += dt;
        let controls = self.controls(input, dt);
        let scene = shown_scene(&self.editor, self.play.scene);
        let world = scene.world_transforms(self.time, None);
        let parts = self.editor.project().evaluate(scene, &world, self.time);
        let Some(simulation) = &mut self.play.simulation else {
            return;
        };
        // The world keeps going after the end, but nobody plays in it.
        let controls = if self.play.finished.is_some() {
            Controls::default()
        } else {
            controls
        };
        simulation.step(dt, &parts, controls);
        if let Some(message) = simulation.message.take() {
            let seconds = toast_seconds(&message);
            self.play.toast = Some((message, seconds));
        }
        if let Some((_, left)) = &mut self.play.toast {
            *left -= dt;
            if *left <= 0.0 {
                self.play.toast = None;
            }
        }
        let save = std::mem::take(&mut simulation.save).then(|| Progress {
            scene: scene.id,
            state: simulation.saved(),
        });
        let goal = simulation.goal.take();
        if let Some(progress) = save.filter(|_| !self.authoring) {
            let stored = self
                .save_store()
                .save(&SaveEnvelope::new(SAVE_VERSION, progress));
            if let Err(error) = stored {
                self.error = Some(format!("Progress was not saved: {error}"));
            }
        }
        let Some(goal) = goal.filter(|_| self.play.finished.is_none()) else {
            return;
        };
        let next = goal
            .scene
            .filter(|&id| self.editor.project().scene(id).is_some());
        if let Some(next) = next {
            let arriving = self.play.simulation.as_ref().map(Simulation::progress);
            self.time = 0.0;
            let seconds = toast_seconds(&goal.message);
            self.play = Play {
                scene: Some(next),
                arriving,
                toast: (!goal.message.is_empty()).then_some((goal.message, seconds)),
                ..Play::default()
            };
        } else {
            let default = if goal.lost { "Game over" } else { "Finished" };
            self.play.finished = Some(if goal.message.is_empty() {
                default.to_owned()
            } else {
                goal.message
            });
            if !self.authoring {
                let _ = self.save_store().clear();
            }
        }
    }

    /// What happened so far in Play, for the editor and for agents.
    pub fn play_state(&self) -> Option<Value> {
        let simulation = self.play.simulation.as_ref().filter(|_| self.playing)?;
        let player = simulation.player().map(|(position, grounded)| {
            json!({ "position": position.to_array(), "grounded": grounded,
                "yaw": -simulation.yaw.to_degrees() })
        });
        Some(json!({
            "scene": shown_scene(&self.editor, self.play.scene).id,
            "seconds": self.play.seconds, "score": self.play.score(),
            "intro": self.play.intro.map(|intro| json!({"elapsed":intro.elapsed,"remaining":intro.remaining(),"duration":intro.duration})),
            "intro_handoff": self.play.intro_handoff,
            "collected": simulation.collected(), "collectibles": simulation.collectibles,
            "message": self.play.toast.as_ref().map(|(message, _)| message),
            "finished": self.play.finished, "player": player,
            "health": simulation.health.map(|(now, max)| [now, max]),
            "variables": simulation.variables, "deaths": simulation.deaths.len(),
            "enemies": simulation.enemies(), "can_use": simulation.prompt,
            "paused": self.play.stage != Stage::Running,
            "swimming": simulation.swimming(),
            "in_waterfall": simulation.in_waterfall(),
            "dynamic_bodies": simulation.dynamic_bodies(),
            "driving": !self.play.script.is_empty() || !self.play.replay.is_empty(),
        }))
    }

    /// Plays this frame's sounds and keeps looping ones in step with the view.
    pub fn sync_sounds(
        &mut self,
        eye: Vec3,
        forward: Vec3,
        emitters: &[(u64, Vec3, Sound)],
        volume: f32,
    ) {
        let cues = self
            .play
            .simulation
            .as_mut()
            .map(|simulation| std::mem::take(&mut simulation.cues))
            .unwrap_or_default();
        self.sounds.set_muted(self.muted);
        let quiet = !self.playing || self.play.stage != Stage::Running;
        if quiet {
            self.sounds.set_loops(&[]);
            return;
        }
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        for cue in cues {
            let (gain, pan) = cue.at.map_or((1.0, 0.0), |at| hear(eye, right, at, 45.0));
            prepare(&mut self.sounds, self.editor.project(), cue.sound, None);
            self.sounds.play(cue.sound as u64, gain * volume * 0.8, pan);
        }
        let mut voices = Vec::new();
        for &(id, at, sound) in emitters {
            let (gain, pan) = hear(eye, right, at, sound.range);
            if gain <= 0.0 || voices.len() >= 24 {
                continue;
            }
            voices.push(LoopVoice {
                id,
                sound: prepare(
                    &mut self.sounds,
                    self.editor.project(),
                    sound.kind,
                    sound.file,
                ),
                gain: gain * sound.volume * volume,
                pan,
            });
        }
        self.sounds.set_loops(&voices);
    }

    fn button(
        &mut self,
        renderer: &mut Renderer,
        text: &str,
        at: Vec2,
        pixel: f32,
        choice: Choice,
    ) {
        self.viewport.draw_text(renderer, text, at, pixel, PLAIN);
        let half = Vec2::new(text.chars().count() as f32 * 6.0, 7.0) * pixel * 0.5;
        // Generous enough for a thumb.
        let half = (half + Vec2::splat(pixel * 5.0)).max(Vec2::splat(24.0));
        self.play.buttons.push((at, half, choice));
    }

    pub fn draw_hud(&mut self, renderer: &mut Renderer, size: Vec2, input: &Input, vp: Mat4) {
        self.play.buttons.clear();
        let Some(simulation) = self.play.simulation.as_ref().filter(|s| s.has_player()) else {
            return;
        };
        let touch = input.uses_touch();
        let pixel = if size.x < 700.0 { 2.0 } else { 3.0 };
        let middle = Vec2::new(size.x * 0.5, size.y * 0.3);
        let line = Vec2::Y * pixel * 22.0;
        if self.play.stage == Stage::Title {
            let name = &self.editor.project().name;
            let title_bottom =
                self.viewport
                    .draw_caption(renderer, name, middle, pixel * 1.95, ACCENT);
            let first = Vec2::new(middle.x, title_bottom + (size.y * 0.1).clamp(26.0, 48.0));
            let start = if touch {
                "TAP TO PLAY"
            } else {
                "SPACE TO PLAY"
            };
            self.button(renderer, start, first, pixel, Choice::Start);
            if self.saved {
                let text = if touch { "CONTINUE" } else { "C TO CONTINUE" };
                self.button(
                    renderer,
                    text,
                    first + Vec2::Y * (size.y * 0.16).clamp(38.0, 68.0),
                    pixel,
                    Choice::Continue,
                );
            }
            return;
        }
        if let Some(intro) = self
            .play
            .intro
            .filter(|_| self.play.stage == Stage::Running)
        {
            let scene = shown_scene(&self.editor, self.play.scene);
            let remaining = format!("{}  ·  {:.0}s", scene.name, intro.remaining().ceil());
            self.viewport.draw_caption(
                renderer,
                &remaining,
                Vec2::new(size.x * 0.5, pixel * 15.0),
                pixel,
                PLAIN,
            );
            let label = if touch {
                "SKIP INTRO"
            } else {
                "SKIP INTRO (ENTER / Y)"
            };
            self.button(
                renderer,
                label,
                Vec2::new(size.x * 0.5, size.y * 0.82),
                pixel,
                Choice::SkipIntro,
            );
            if touch {
                self.button(
                    renderer,
                    "II",
                    Vec2::new(size.x - 34.0, 24.0),
                    2.0,
                    Choice::Pause,
                );
            }
            return;
        }
        let state = (simulation.collectibles > 0 || self.play.score() > 0).then(|| {
            let (score, found, all) = (
                self.play.score(),
                simulation.collected(),
                simulation.collectibles,
            );
            if all > 0 {
                format!("Collected {found}/{all}  ·  Score {score}")
            } else {
                format!("Score {score}")
            }
        });
        let health = simulation.health;
        let prompt = simulation.prompt && self.play.finished.is_none();
        let bars: Vec<_> = simulation.foes().collect();
        for (at, share) in bars {
            self.viewport.draw_bar(renderer, vp, size, at, share);
        }
        if let Some(text) = state {
            let at = Vec2::new(size.x * 0.5, pixel * 15.0);
            self.viewport
                .draw_caption(renderer, &text, at, pixel * 0.8, PLAIN);
        }
        if let Some((now, max)) = health {
            let at = Vec2::new(pixel * 8.0, pixel * 11.0);
            self.viewport.draw_health(renderer, at, pixel, now, max);
        }
        if self.play.stage == Stage::Paused {
            self.viewport
                .draw_text(renderer, "PAUSED", middle, pixel * 1.5, ACCENT);
            self.button(
                renderer,
                "RESUME",
                middle + line * 1.8,
                pixel,
                Choice::Resume,
            );
            self.button(
                renderer,
                "RESTART",
                middle + line * 3.0,
                pixel,
                Choice::Restart,
            );
            return;
        }
        if let Some(message) = self.play.finished.clone() {
            let bottom =
                self.viewport
                    .draw_caption(renderer, &message, middle, pixel * 1.45, ACCENT);
            let text = if touch {
                "PLAY AGAIN"
            } else {
                "PRESS R TO RESTART"
            };
            self.button(
                renderer,
                text,
                Vec2::new(middle.x, bottom + 34.0),
                pixel * 0.8,
                Choice::Restart,
            );
            return;
        }
        if self.play.intro_handoff {
            self.viewport
                .draw_text(renderer, "RELEASE CONTROLS TO PLAY", middle, pixel, ACCENT);
        }
        if let Some((message, _)) = &self.play.toast {
            self.viewport
                .draw_caption(renderer, message, middle, pixel, PLAIN);
        }
        if simulation.in_waterfall() && simulation.swimming() && !prompt {
            self.viewport.draw_caption(
                renderer,
                "Strong flow · Swim clear of the falls",
                Vec2::new(size.x * 0.5, size.y * 0.67),
                pixel * 0.78,
                ACCENT,
            );
        }
        if touch {
            let corner = Vec2::new(size.x - 62.0, size.y - 66.0);
            self.button(
                renderer,
                if simulation.swimming() {
                    "RISE"
                } else {
                    "JUMP"
                },
                corner,
                3.0,
                Choice::Jump,
            );
            if prompt {
                self.button(renderer, "USE", corner - Vec2::Y * 74.0, 3.0, Choice::Use);
            }
            let at = Vec2::new(size.x - 34.0, 24.0);
            self.button(renderer, "II", at, 2.0, Choice::Pause);
            let (base, thumb) = self
                .stick(input)
                .map_or((Vec2::new(82.0, size.y - 88.0), Vec2::ZERO), |touch| {
                    (touch.start, touch.position - touch.start)
                });
            self.viewport
                .draw_stick(renderer, base, thumb.clamp_length_max(STICK), STICK);
        } else {
            let bottom = Vec2::new(size.x * 0.5, size.y - pixel * 12.0);
            if prompt {
                self.viewport
                    .draw_text(renderer, "F TO USE", bottom, pixel, ACCENT);
            } else if simulation.swimming() && !simulation.in_waterfall() {
                self.viewport.draw_caption(
                    renderer,
                    "Swimming · Hold Space to rise",
                    bottom - Vec2::Y * 12.0,
                    pixel * 0.8,
                    PLAIN,
                );
            } else if !simulation.swimming() && self.play.seconds < 7.0 && self.play.scene.is_none()
            {
                let hint = "WASD MOVE   SPACE JUMP   DRAG OR Q/E LOOK   P PAUSE";
                let fit = (size.x * 0.94 / (hint.len() as f32 * 6.0)).min(pixel * 0.67);
                self.viewport.draw_text(renderer, hint, bottom, fit, PLAIN);
            }
        }
    }
}

/// Registers a sound the first time it is needed.
fn prepare(sounds: &mut Soundscape, project: &Project, kind: SoundKind, file: Option<Id>) -> u64 {
    let imported = file.and_then(|id| project.sounds.iter().find(|sound| sound.id == id));
    let Some(asset) = imported else {
        let key = kind as u64;
        if !sounds.has(key) {
            sounds.load_samples(key, &crate::sounds::synthesize(kind), crate::sounds::RATE);
        }
        return key;
    };
    let key = FILE_SOUNDS + u64::from(asset.id);
    if !sounds.has(key) {
        let loaded = base64::decode(&*asset.data)
            .map_err(|error| error.to_string())
            .and_then(|bytes| sounds.load_file(key, &bytes));
        if loaded.is_err() {
            // Registered as silence, so a bad file is reported once.
            sounds.load_samples(key, &[0.0; 64], crate::sounds::RATE);
        }
    }
    key
}
