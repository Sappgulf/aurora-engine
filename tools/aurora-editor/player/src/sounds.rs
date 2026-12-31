//! Synthesizes the built-in sounds, so projects need no audio files.
use aurora_project::SoundKind;
use std::f32::consts::TAU;

pub const RATE: u32 = 22_050;

struct Noise(u32);
impl Noise {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

fn buffer(seconds: f32) -> Vec<f32> {
    vec![0.0; (seconds * RATE as f32) as usize]
}

/// Adds a decaying tone gliding between two pitches. Writes wrap around, so
/// tails of looping tracks ring into their beginning.
fn tone(out: &mut [f32], start: f32, seconds: f32, pitch: [f32; 2], volume: f32, warmth: f32) {
    let first = (start * RATE as f32) as usize;
    let count = (seconds * RATE as f32) as usize;
    let mut turn = 0.0_f32;
    for i in 0..count {
        let t = i as f32 / count as f32;
        turn = (turn + (pitch[0] + (pitch[1] - pitch[0]) * t) / RATE as f32).fract();
        let wave = (turn * TAU).sin() + warmth * (turn * 2.0 * TAU).sin() * 0.5;
        let attack = (i as f32 / (RATE as f32 * 0.008)).min(1.0);
        let release = (1.0 - t).powf(1.8);
        let length = out.len();
        out[(first + i) % length] += wave * attack * release * volume;
    }
}

/// Filtered noise that repeats without a seam.
fn wash(seconds: f32, seed: u32, smooth: f32, shape: impl Fn(f32) -> f32) -> Vec<f32> {
    let length = (seconds * RATE as f32) as usize;
    let blend = length / 8;
    let mut noise = Noise(seed);
    let mut level = 0.0;
    let raw: Vec<f32> = (0..length + blend)
        .map(|_| {
            level += (noise.next() - level) * smooth;
            level
        })
        .collect();
    (0..length)
        .map(|i| {
            let mix = (i as f32 / blend as f32).min(1.0);
            let sample = raw[i] * mix.sqrt()
                + raw.get(length + i).copied().unwrap_or(0.0) * (1.0 - mix).sqrt();
            sample * shape(i as f32 / length as f32)
        })
        .collect()
}

fn burst(seconds: f32, seed: u32, smooth: f32, volume: f32) -> Vec<f32> {
    let mut noise = Noise(seed);
    let mut level = 0.0;
    let mut out = buffer(seconds);
    let count = out.len() as f32;
    for (i, sample) in out.iter_mut().enumerate() {
        level += (noise.next() - level) * smooth;
        *sample = level * (1.0 - i as f32 / count).powi(3) * volume;
    }
    out
}

fn midi(note: i32) -> f32 {
    440.0 * 2.0_f32.powf((note - 69) as f32 / 12.0)
}

/// Chords, bass, and an arpeggio over eight bars.
fn music(beat: f32, chords: [[i32; 3]; 8], drums: bool) -> Vec<f32> {
    let bar = beat * 4.0;
    let mut out = buffer(bar * 8.0);
    for (at, chord) in chords.into_iter().enumerate() {
        let start = at as f32 * bar;
        for note in chord {
            tone(&mut out, start, bar * 1.25, [midi(note); 2], 0.055, 0.3);
        }
        let bass = midi(chord[0] - 24);
        for half in 0..if drums { 4 } else { 1 } {
            tone(
                &mut out,
                start + half as f32 * beat,
                bar * 0.6,
                [bass; 2],
                0.13,
                0.6,
            );
        }
        for step in 0..8 {
            // Leaving gaps keeps a short loop from sounding mechanical.
            if !drums && (step + at) % 3 == 1 {
                continue;
            }
            let note = chord[[0, 1, 2, 1, 2, 0, 1, 2][(step + at) % 8]] + 12;
            let volume = if step % 4 == 0 { 0.08 } else { 0.05 };
            tone(
                &mut out,
                start + step as f32 * beat * 0.5,
                beat * 1.3,
                [midi(note); 2],
                volume,
                0.15,
            );
        }
        if drums {
            for step in 0..4 {
                let from = ((start + step as f32 * beat) * RATE as f32) as usize;
                let hit = if step % 2 == 0 {
                    let mut kick = buffer(0.16);
                    tone(&mut kick, 0.0, 0.16, [130.0, 42.0], 0.3, 0.0);
                    kick
                } else {
                    burst(0.12, 77, 0.7, 0.12)
                };
                let length = out.len();
                for (i, sample) in hit.into_iter().enumerate() {
                    out[(from + i) % length] += sample;
                }
            }
        }
    }
    out
}

pub fn synthesize(kind: SoundKind) -> Vec<f32> {
    let mut out;
    match kind {
        SoundKind::Coin => {
            out = buffer(0.42);
            tone(&mut out, 0.0, 0.1, [988.0; 2], 0.35, 0.4);
            tone(&mut out, 0.075, 0.34, [1319.0; 2], 0.35, 0.4);
        }
        SoundKind::Jump => {
            out = buffer(0.2);
            tone(&mut out, 0.0, 0.2, [260.0, 560.0], 0.28, 0.3);
        }
        SoundKind::Launch => {
            out = buffer(0.5);
            tone(&mut out, 0.0, 0.5, [170.0, 980.0], 0.32, 0.5);
        }
        SoundKind::Hurt => {
            out = burst(0.3, 11, 0.3, 0.7);
            tone(&mut out, 0.0, 0.28, [300.0, 95.0], 0.4, 0.8);
        }
        SoundKind::Hit => {
            out = burst(0.18, 23, 0.5, 0.7);
            tone(&mut out, 0.0, 0.16, [190.0, 60.0], 0.5, 0.2);
        }
        SoundKind::Door => {
            out = burst(0.7, 5, 0.08, 1.6);
            tone(&mut out, 0.0, 0.65, [70.0, 105.0], 0.3, 1.0);
        }
        SoundKind::Click => {
            out = burst(0.05, 9, 0.9, 0.35);
            tone(&mut out, 0.0, 0.05, [1500.0, 900.0], 0.2, 0.0);
        }
        SoundKind::Win => {
            out = buffer(1.5);
            for (at, note) in [72, 76, 79, 84].into_iter().enumerate() {
                let long = if at == 3 { 1.0 } else { 0.4 };
                tone(&mut out, at as f32 * 0.13, long, [midi(note); 2], 0.24, 0.5);
            }
        }
        SoundKind::Lose => {
            out = buffer(1.5);
            for (at, note) in [67, 63, 60, 55].into_iter().enumerate() {
                tone(
                    &mut out,
                    at as f32 * 0.22,
                    0.6,
                    [midi(note), midi(note) * 0.97],
                    0.26,
                    0.6,
                );
            }
        }
        SoundKind::Fire => {
            out = wash(3.0, 3, 0.05, |_| 1.9);
            let mut noise = Noise(41);
            let length = out.len();
            for _ in 0..46 {
                let at = ((noise.next() * 0.5 + 0.5) * length as f32) as usize;
                let volume = 0.15 + 0.35 * noise.next().abs();
                for (i, sample) in burst(0.018, at as u32 + 1, 0.8, volume)
                    .into_iter()
                    .enumerate()
                {
                    out[(at + i) % length] += sample;
                }
            }
        }
        SoundKind::Wind => {
            out = wash(6.0, 7, 0.022, |t| 2.8 * (0.62 + 0.38 * (t * TAU).sin()));
        }
        SoundKind::Water => {
            out = wash(4.0, 13, 0.2, |t| 0.75 * (0.8 + 0.2 * (t * TAU * 3.0).sin()));
        }
        SoundKind::Hum => {
            // Whole cycles per loop, so it repeats exactly.
            out = buffer(2.0);
            for (i, sample) in out.iter_mut().enumerate() {
                let t = i as f32 / RATE as f32;
                *sample = 0.2 * (t * 55.0 * TAU).sin()
                    + 0.12 * (t * 110.0 * TAU).sin() * (0.75 + 0.25 * (t * TAU).sin())
                    + 0.05 * (t * 165.5 * TAU).sin();
            }
        }
        SoundKind::CalmMusic => {
            out = music(
                0.72,
                [
                    [60, 64, 67],
                    [57, 60, 64],
                    [65, 69, 72],
                    [55, 59, 62],
                    [60, 64, 67],
                    [64, 67, 71],
                    [65, 69, 72],
                    [55, 59, 65],
                ],
                false,
            );
        }
        SoundKind::AdventureMusic => {
            out = music(
                0.42,
                [
                    [62, 65, 69],
                    [58, 62, 65],
                    [60, 64, 67],
                    [57, 60, 64],
                    [62, 65, 69],
                    [65, 69, 72],
                    [58, 62, 65],
                    [57, 61, 64],
                ],
                true,
            );
        }
    }
    for sample in &mut out {
        // Rounds off peaks where voices add up instead of clipping them.
        *sample = sample.tanh();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_audible_and_loops_have_no_click() {
        use SoundKind::*;
        for kind in [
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
        ] {
            let samples = synthesize(kind);
            let peak = samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
            assert!((0.1..=1.0).contains(&peak), "{kind:?} peaks at {peak}");
            let step = samples
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .fold(0.0, f32::max);
            if kind.loops() {
                let seam = (samples[0] - samples[samples.len() - 1]).abs();
                assert!(
                    seam <= step * 1.01,
                    "{kind:?} jumps {seam} at its seam, {step} inside"
                );
            } else {
                assert!(samples.last().unwrap().abs() < 0.02, "{kind:?} is cut off");
            }
        }
    }
}
