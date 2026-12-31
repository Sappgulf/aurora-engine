//! Rules, combat, sound, and animation components. All of them are plain data
//! interpreted by the player, so the editor and agents share one vocabulary.
use crate::Id;
use serde::{Deserialize, Serialize};

pub const MAX_RULES: usize = 32;
const MAX_STEPS: usize = 16;
const MAX_TEXT: usize = 80;

/// "When this happens, and these hold, do that."
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub when: Event,
    /// Every condition must hold.
    #[serde(default, rename = "if", skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<Condition>,
    #[serde(rename = "do")]
    pub actions: Vec<Action>,
    /// Run at most one time per play.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub once: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    /// Play begins.
    Start,
    /// The player enters or leaves this object's volume.
    Enter,
    Exit,
    /// The player presses the use key close to this object.
    Use,
    /// Every `seconds`.
    Timer {
        seconds: f32,
    },
    /// Another rule sent this signal.
    Signal {
        name: String,
    },
    /// This object's health reached zero.
    Defeated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Comparison {
    Equal,
    NotEqual,
    AtLeast,
    AtMost,
}

/// Compares a variable, which is zero until something sets it. `score`,
/// `health`, and `collected` are built in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Condition {
    pub variable: String,
    pub is: Comparison,
    pub value: f32,
}

impl Condition {
    pub fn holds(&self, current: f32) -> bool {
        match self.is {
            Comparison::Equal => (current - self.value).abs() < 1e-4,
            Comparison::NotEqual => (current - self.value).abs() >= 1e-4,
            Comparison::AtLeast => current >= self.value,
            Comparison::AtMost => current <= self.value,
        }
    }
}

/// `target` names objects in the same scene or prefab; every match is affected.
/// Without one, the action applies to the object that owns the rule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Set {
        variable: String,
        value: f32,
    },
    Add {
        variable: String,
        value: f32,
    },
    Message {
        text: String,
    },
    Signal {
        name: String,
    },
    Show {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    Hide {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
    },
    /// Glide by `offset` from the authored place. Zero returns there.
    Move {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<String>,
        offset: [f32; 3],
        seconds: f32,
    },
    /// Put the player at an object.
    Teleport {
        target: String,
    },
    /// Hurt or, with a negative amount, heal the player.
    Damage {
        amount: f32,
    },
    /// Respawn here from now on, and remember progress between sessions.
    Checkpoint,
    PlaySound {
        sound: SoundKind,
    },
    Win {
        #[serde(default)]
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scene: Option<Id>,
    },
    Lose {
        #[serde(default)]
        text: String,
    },
}

impl Action {
    pub fn target_mut(&mut self) -> Option<&mut String> {
        match self {
            Self::Show { target } | Self::Hide { target } | Self::Move { target, .. } => {
                target.as_mut()
            }
            Self::Teleport { target } => Some(target),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Health {
    pub max: f32,
}

impl Default for Health {
    fn default() -> Self {
        Self { max: 3.0 }
    }
}

/// Walks toward the player when close enough, and hurts on contact.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Enemy {
    pub speed: f32,
    /// Distance at which it notices the player.
    pub sight: f32,
    pub damage: f32,
    pub height: f32,
}

impl Default for Enemy {
    fn default() -> Self {
        Self {
            speed: 2.6,
            sight: 9.0,
            damage: 1.0,
            height: 1.4,
        }
    }
}

/// Built-in synthesized sounds, so a project needs no audio files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoundKind {
    Coin,
    Jump,
    Launch,
    Hurt,
    Hit,
    Door,
    Click,
    Win,
    Lose,
    Fire,
    Wind,
    Water,
    Hum,
    CalmMusic,
    AdventureMusic,
}

impl SoundKind {
    /// Ambience and music repeat without a seam.
    pub fn loops(self) -> bool {
        self >= Self::Fire
    }
}

/// Continuous sound during Play.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Sound {
    pub kind: SoundKind,
    /// Imported audio file to play instead of `kind`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<Id>,
    pub volume: f32,
    /// Distance at which it fades out. Zero plays everywhere at one volume.
    pub range: f32,
}

impl Default for Sound {
    fn default() -> Self {
        Self {
            kind: SoundKind::Fire,
            file: None,
            volume: 0.6,
            range: 12.0,
        }
    }
}

/// Plays an imported model's animations. Clips left empty are matched by name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Animator {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub idle: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub walk: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub run: String,
    #[serde(skip_serializing_if = "default_threshold")]
    pub run_threshold: f32,
    #[serde(skip_serializing_if = "default_fade")]
    pub fade: f32,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub jump: String,
    pub speed: f32,
}

fn default_threshold(value: &f32) -> bool {
    *value == Animator::default().run_threshold
}
fn default_fade(value: &f32) -> bool {
    *value == Animator::default().fade
}

impl Default for Animator {
    fn default() -> Self {
        Self {
            idle: String::new(),
            walk: String::new(),
            run: String::new(),
            run_threshold: 3.2,
            fade: 0.18,
            jump: String::new(),
            speed: 1.0,
        }
    }
}

fn text(value: &str) -> bool {
    value.chars().count() <= MAX_TEXT && !value.chars().any(char::is_control)
}

fn named(value: &str) -> bool {
    !value.trim().is_empty() && text(value)
}

pub(crate) fn validate_rules(rules: &[Rule]) -> Result<(), String> {
    if rules.len() > MAX_RULES {
        return Err(format!("An object supports up to {MAX_RULES} rules"));
    }
    for (index, rule) in rules.iter().enumerate() {
        validate_rule(rule).map_err(|error| format!("Rule {}: {error}", index + 1))?;
    }
    Ok(())
}

fn validate_rule(rule: &Rule) -> Result<(), &'static str> {
    if rule.actions.is_empty() {
        return Err("needs at least one action");
    }
    if rule.actions.len() > MAX_STEPS || rule.conditions.len() > MAX_STEPS {
        return Err("supports up to 16 conditions and 16 actions");
    }
    match &rule.when {
        Event::Timer { seconds } if !(0.1..=3600.0).contains(seconds) => {
            return Err("timers run every 0.1 to 3600 seconds");
        }
        Event::Signal { name } if !named(name) => return Err("the signal needs a name"),
        _ => {}
    }
    if rule
        .conditions
        .iter()
        .any(|condition| !named(&condition.variable) || !condition.value.is_finite())
    {
        return Err("a condition needs a variable name and a finite value");
    }
    for action in &rule.actions {
        let valid = match action {
            Action::Set { variable, value } | Action::Add { variable, value } => {
                named(variable) && value.is_finite()
            }
            Action::Message { text } => named(text),
            Action::Signal { name } => named(name),
            Action::Show { target } | Action::Hide { target } => {
                target.as_deref().is_none_or(named)
            }
            Action::Move {
                target,
                offset,
                seconds,
            } => {
                target.as_deref().is_none_or(named)
                    && offset.iter().all(|v| v.is_finite() && v.abs() <= 1000.0)
                    && (0.0..=600.0).contains(seconds)
            }
            Action::Teleport { target } => named(target),
            Action::Damage { amount } => amount.is_finite() && amount.abs() <= 10_000.0,
            Action::Win { text: label, .. } | Action::Lose { text: label } => text(label),
            Action::Checkpoint | Action::PlaySound { .. } => true,
        };
        if !valid {
            return Err("an action has a missing name or an out-of-range value");
        }
    }
    Ok(())
}

impl Health {
    pub(crate) fn valid(self) -> bool {
        (0.1..=10_000.0).contains(&self.max)
    }
}

impl Enemy {
    pub(crate) fn valid(self) -> bool {
        (0.0..=50.0).contains(&self.speed)
            && (0.0..=500.0).contains(&self.sight)
            && (0.0..=10_000.0).contains(&self.damage)
            && (0.4..=20.0).contains(&self.height)
    }
}

impl Sound {
    pub(crate) fn valid(self) -> bool {
        (0.0..=1.0).contains(&self.volume) && (0.0..=1000.0).contains(&self.range)
    }
}

impl Animator {
    pub(crate) fn valid(&self) -> bool {
        [&self.idle, &self.walk, &self.run, &self.jump]
            .into_iter()
            .all(|name| text(name))
            && (0.0..=10.0).contains(&self.speed)
            && (0.0..=2.0).contains(&self.fade)
            && (0.0..=100.0).contains(&self.run_threshold)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animator_preserves_old_files_and_bounds_transition_settings() {
        let old = serde_json::json!({"speed":1.0,"walk":"Stride"});
        let mut actor: Animator = serde_json::from_value(old.clone()).unwrap();
        assert_eq!(serde_json::to_value(&actor).unwrap(), old);
        actor.run = "Sprint".into();
        actor.run_threshold = 5.0;
        actor.fade = 0.0;
        assert!(actor.valid());
        assert_eq!(
            serde_json::from_value::<Animator>(serde_json::to_value(&actor).unwrap()).unwrap(),
            actor
        );
        actor.fade = 2.1;
        assert!(!actor.valid());
        actor.fade = 0.5;
        actor.run_threshold = -1.0;
        assert!(!actor.valid());
        actor.run_threshold = 1.0;
        actor.run = "a".repeat(81);
        assert!(!actor.valid());
    }

    #[test]
    fn rules_read_like_sentences_and_reject_nonsense() {
        let source = r#"[{"when":{"event":"enter"},
            "if":[{"variable":"score","is":"at_least","value":3}],
            "do":[{"action":"move","target":"Door","offset":[0,3,0],"seconds":1},
                  {"action":"play_sound","sound":"door"}],"once":true}]"#;
        let rules: Vec<Rule> = serde_json::from_str(source).unwrap();
        assert!(validate_rules(&rules).is_ok());
        assert!(rules[0].conditions[0].holds(3.0) && !rules[0].conditions[0].holds(2.0));
        let again = serde_json::to_string(&rules).unwrap();
        assert_eq!(serde_json::from_str::<Vec<Rule>>(&again).unwrap(), rules);

        let mut empty = rules.clone();
        empty[0].actions.clear();
        assert!(validate_rules(&empty).unwrap_err().starts_with("Rule 1"));
        let mut fast = rules;
        fast[0].when = Event::Timer { seconds: 0.0 };
        assert!(validate_rules(&fast).is_err());
        let typo = r#"[{"when":{"event":"enter"},"do":[{"action":"explode"}]}]"#;
        assert!(serde_json::from_str::<Vec<Rule>>(typo).is_err());
    }

    #[test]
    fn only_ambience_and_music_loop() {
        assert!(SoundKind::Fire.loops() && SoundKind::AdventureMusic.loops());
        assert!(!SoundKind::Lose.loops() && !SoundKind::Coin.loops());
    }
}
