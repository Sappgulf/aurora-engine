//! Positional one-shots and seamless loops from memory, on native and web.
//!
//! Sounds are registered once under a key, either as samples or as an encoded
//! file, then played any number of times. Loops are declared each frame with
//! [`Soundscape::set_loops`], so callers never track handles.

/// A repeating sound that should be audible this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopVoice {
    /// Identifies the emitter between frames.
    pub id: u64,
    /// Which registered sound it plays.
    pub sound: u64,
    pub gain: f32,
    /// -1 is left, 1 is right.
    pub pan: f32,
}

/// Loudness and stereo position of a sound at `position` for a listener at
/// `ear` whose right-hand side points along `right`. A zero range means the
/// sound is heard everywhere.
pub fn hear(ear: glam::Vec3, right: glam::Vec3, position: glam::Vec3, range: f32) -> (f32, f32) {
    if range <= 0.0 {
        return (1.0, 0.0);
    }
    let offset = position - ear;
    let distance = offset.length();
    let near = (1.0 - distance / range).clamp(0.0, 1.0);
    let pan = offset.normalize_or_zero().dot(right) * (distance / 2.0).min(1.0) * 0.8;
    (near * near, pan.clamp(-1.0, 1.0))
}

#[derive(Default)]
pub struct Soundscape {
    #[cfg(not(target_arch = "wasm32"))]
    inner: native::Backend,
    #[cfg(target_arch = "wasm32")]
    inner: web::Backend,
    muted: bool,
}

impl Soundscape {
    pub fn has(&self, sound: u64) -> bool {
        self.inner.has(sound)
    }

    /// Registers mono samples in -1..=1.
    pub fn load_samples(&mut self, sound: u64, samples: &[f32], rate: u32) {
        self.inner.load_samples(sound, samples, rate);
    }

    /// Registers a WAV, MP3, OGG, or FLAC file. Browsers decode it in the
    /// background, so it may stay silent for a moment.
    pub fn load_file(&mut self, sound: u64, bytes: &[u8]) -> Result<(), String> {
        self.inner.load_file(sound, bytes)
    }

    pub fn unload(&mut self, sound: u64) {
        self.inner.unload(sound);
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
    }

    pub fn play(&mut self, sound: u64, gain: f32, pan: f32) {
        if !self.muted && gain > 0.001 {
            self.inner.play(sound, gain.min(1.0), pan.clamp(-1.0, 1.0));
        }
    }

    /// Starts, updates, and stops loops so exactly `voices` are audible.
    pub fn set_loops(&mut self, voices: &[LoopVoice]) {
        self.inner.set_loops(if self.muted { &[] } else { voices });
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::LoopVoice;
    use rodio::{OutputStream, OutputStreamHandle, Source};
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
    use std::sync::Arc;
    use std::time::Duration;

    #[derive(Clone)]
    struct Clip {
        samples: Arc<[f32]>,
        channels: u16,
        rate: u32,
    }

    #[derive(Default)]
    struct Mix {
        gain: AtomicU32,
        pan: AtomicU32,
        stopped: AtomicBool,
    }

    impl Mix {
        fn set(&self, gain: f32, pan: f32) {
            self.gain.store(gain.to_bits(), Relaxed);
            self.pan.store(pan.to_bits(), Relaxed);
        }
    }

    /// Plays a clip as stereo, easing toward the requested gain and pan.
    struct Voice {
        clip: Clip,
        mix: Arc<Mix>,
        frame: usize,
        right: bool,
        repeat: bool,
        gain: f32,
        pan: f32,
    }

    impl Iterator for Voice {
        type Item = f32;
        fn next(&mut self) -> Option<f32> {
            let channels = usize::from(self.clip.channels);
            let frames = self.clip.samples.len() / channels;
            if self.frame >= frames {
                if !self.repeat || frames == 0 {
                    return None;
                }
                self.frame = 0;
            }
            if !self.right {
                let stopped = self.mix.stopped.load(Relaxed);
                let wanted = if stopped {
                    0.0
                } else {
                    f32::from_bits(self.mix.gain.load(Relaxed))
                };
                self.gain += (wanted - self.gain) * 0.002;
                self.pan += (f32::from_bits(self.mix.pan.load(Relaxed)) - self.pan) * 0.002;
                if stopped && self.gain < 1e-4 {
                    return None;
                }
            }
            let at = self.frame * channels + if self.right { channels.min(2) - 1 } else { 0 };
            let side = if self.right { self.pan } else { -self.pan };
            let sample = self.clip.samples[at] * self.gain * (1.0 + side).min(1.0);
            self.frame += usize::from(self.right);
            self.right = !self.right;
            Some(sample)
        }
    }

    impl Source for Voice {
        fn current_frame_len(&self) -> Option<usize> {
            None
        }
        fn channels(&self) -> u16 {
            2
        }
        fn sample_rate(&self) -> u32 {
            self.clip.rate
        }
        fn total_duration(&self) -> Option<Duration> {
            None
        }
    }

    /// Decoded samples kept for all clips together, 256 MiB. Small files can
    /// expand to any length, so decoding stops here.
    const MAX_SAMPLES: usize = 64 * 1024 * 1024;

    /// Collects samples, or fails once there are more than `room`.
    fn collect_within(samples: impl Iterator<Item = f32>, room: usize) -> Result<Vec<f32>, String> {
        let samples: Vec<f32> = samples.take(room.saturating_add(1)).collect();
        if samples.len() > room {
            return Err("The project's sounds are too long to load".into());
        }
        Ok(samples)
    }

    #[derive(Default)]
    pub struct Backend {
        clips: HashMap<u64, Clip>,
        loops: HashMap<u64, (u64, Arc<Mix>)>,
        /// Opened by the first sound, so silent projects never touch a device.
        output: Option<Option<(OutputStream, OutputStreamHandle)>>,
    }

    impl Backend {
        pub fn has(&self, sound: u64) -> bool {
            self.clips.contains_key(&sound)
        }

        pub fn load_samples(&mut self, sound: u64, samples: &[f32], rate: u32) {
            let clip = Clip {
                samples: samples.into(),
                channels: 1,
                rate,
            };
            self.clips.insert(sound, clip);
        }

        pub fn load_file(&mut self, sound: u64, bytes: &[u8]) -> Result<(), String> {
            let decoder = rodio::Decoder::new(std::io::Cursor::new(bytes.to_vec()))
                .map_err(|error| error.to_string())?;
            let (channels, rate) = (decoder.channels(), decoder.sample_rate());
            let others = self.clips.iter().filter(|(&id, _)| id != sound);
            let used: usize = others.map(|(_, clip)| clip.samples.len()).sum();
            let room = MAX_SAMPLES.saturating_sub(used);
            let clip = Clip {
                samples: collect_within(decoder.convert_samples::<f32>(), room)?.into(),
                channels: channels.max(1),
                rate,
            };
            self.clips.insert(sound, clip);
            Ok(())
        }

        pub fn unload(&mut self, sound: u64) {
            self.clips.remove(&sound);
        }

        fn start(&mut self, sound: u64, gain: f32, pan: f32, repeat: bool) -> Option<Arc<Mix>> {
            let clip = self.clips.get(&sound)?.clone();
            let output = self.output.get_or_insert_with(|| {
                OutputStream::try_default()
                    .map_err(|error| log::warn!("Audio unavailable: {error}"))
                    .ok()
            });
            let (_, handle) = output.as_ref()?;
            let mix = Arc::new(Mix::default());
            mix.set(gain, pan);
            let voice = Voice {
                clip,
                mix: Arc::clone(&mix),
                frame: 0,
                right: false,
                repeat,
                gain: if repeat { 0.0 } else { gain },
                pan,
            };
            handle.play_raw(voice).ok()?;
            Some(mix)
        }

        pub fn play(&mut self, sound: u64, gain: f32, pan: f32) {
            self.start(sound, gain, pan, false);
        }

        pub fn set_loops(&mut self, voices: &[LoopVoice]) {
            self.loops.retain(|id, (sound, mix)| {
                let kept = voices.iter().any(|v| v.id == *id && v.sound == *sound);
                if !kept {
                    mix.stopped.store(true, Relaxed);
                }
                kept
            });
            for voice in voices {
                if let Some((_, mix)) = self.loops.get(&voice.id) {
                    mix.set(voice.gain, voice.pan);
                } else if let Some(mix) = self.start(voice.sound, voice.gain, voice.pan, true) {
                    self.loops.insert(voice.id, (voice.sound, mix));
                }
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn endless_sounds_are_refused() {
            assert!(collect_within(std::iter::repeat(0.5), 1000).is_err());
            let exact = collect_within(std::iter::repeat_n(0.5, 1000), 1000);
            assert_eq!(exact.unwrap().len(), 1000);
        }

        fn voice(repeat: bool, gain: f32, pan: f32) -> Voice {
            let mix = Arc::new(Mix::default());
            mix.set(gain, pan);
            Voice {
                clip: Clip {
                    samples: vec![1.0; 4].into(),
                    channels: 1,
                    rate: 8000,
                },
                mix,
                frame: 0,
                right: false,
                repeat,
                gain,
                pan,
            }
        }

        #[test]
        fn one_shots_end_and_loops_fade_out_when_stopped() {
            let samples: Vec<_> = voice(false, 0.5, 1.0).collect();
            assert_eq!(samples.len(), 8);
            // Hard right silences the left channel only.
            assert_eq!(samples[..2], [0.0, 0.5]);
            let mut looped = voice(true, 1.0, 0.0);
            assert_eq!(looped.by_ref().take(100).count(), 100);
            looped.mix.stopped.store(true, Relaxed);
            let tail: Vec<_> = looped.take(100_000).collect();
            assert!(tail.len() < 20_000 && tail.last().unwrap().abs() < 0.001);
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use super::LoopVoice;
    use std::cell::RefCell;
    use std::collections::{HashMap, HashSet};
    use std::rc::Rc;
    use wasm_bindgen::{closure::Closure, JsCast};
    use web_sys::{AudioBuffer, AudioBufferSourceNode, AudioContext, GainNode, StereoPannerNode};

    struct Playing {
        sound: u64,
        source: AudioBufferSourceNode,
        gain: GainNode,
        pan: StereoPannerNode,
    }

    #[derive(Default)]
    pub struct Backend {
        context: Option<AudioContext>,
        buffers: Rc<RefCell<HashMap<u64, AudioBuffer>>>,
        known: HashSet<u64>,
        loops: HashMap<u64, Playing>,
    }

    impl Backend {
        pub fn has(&self, sound: u64) -> bool {
            self.known.contains(&sound)
        }

        fn context(&mut self) -> Option<AudioContext> {
            if self.context.is_none() {
                self.context = AudioContext::new().ok();
            }
            self.context.clone()
        }

        pub fn load_samples(&mut self, sound: u64, samples: &[f32], rate: u32) {
            self.known.insert(sound);
            let Some(context) = self.context() else {
                return;
            };
            if let Ok(buffer) = context.create_buffer(1, samples.len() as u32, rate as f32) {
                if buffer.copy_to_channel(samples, 0).is_ok() {
                    self.buffers.borrow_mut().insert(sound, buffer);
                }
            }
        }

        pub fn load_file(&mut self, sound: u64, bytes: &[u8]) -> Result<(), String> {
            self.known.insert(sound);
            let context = self.context().ok_or("Audio is unavailable")?;
            let buffers = Rc::clone(&self.buffers);
            let done = Closure::once_into_js(move |buffer: AudioBuffer| {
                buffers.borrow_mut().insert(sound, buffer);
            });
            let failed = Closure::once_into_js(|| log::warn!("A sound file could not be decoded"));
            context
                .decode_audio_data_with_success_callback_and_error_callback(
                    &js_sys::Uint8Array::from(bytes).buffer(),
                    done.unchecked_ref(),
                    failed.unchecked_ref(),
                )
                .map(|_| ())
                .map_err(|_| "The sound file could not be decoded".to_owned())
        }

        pub fn unload(&mut self, sound: u64) {
            self.known.remove(&sound);
            self.buffers.borrow_mut().remove(&sound);
        }

        fn start(&mut self, sound: u64, volume: f32, side: f32, repeat: bool) -> Option<Playing> {
            let buffer = self.buffers.borrow().get(&sound).cloned()?;
            let context = self.context()?;
            // Allowed as soon as the person has clicked or pressed a key.
            if context.state() == web_sys::AudioContextState::Suspended {
                let _ = context.resume();
            }
            let source = context.create_buffer_source().ok()?;
            let gain = context.create_gain().ok()?;
            let pan = context.create_stereo_panner().ok()?;
            source.set_buffer(Some(&buffer));
            source.set_loop(repeat);
            gain.gain().set_value(volume);
            pan.pan().set_value(side);
            source.connect_with_audio_node(&gain).ok()?;
            gain.connect_with_audio_node(&pan).ok()?;
            pan.connect_with_audio_node(&context.destination()).ok()?;
            source.start().ok()?;
            Some(Playing {
                sound,
                source,
                gain,
                pan,
            })
        }

        pub fn play(&mut self, sound: u64, gain: f32, pan: f32) {
            // A suspended context would queue these and play them all at once.
            let waiting = self
                .context
                .as_ref()
                .is_some_and(|context| context.state() != web_sys::AudioContextState::Running);
            if waiting {
                let _ = self.context.as_ref().map(AudioContext::resume);
                return;
            }
            self.start(sound, gain, pan, false);
        }

        pub fn set_loops(&mut self, voices: &[LoopVoice]) {
            self.loops.retain(|id, playing| {
                let kept = voices
                    .iter()
                    .any(|v| v.id == *id && v.sound == playing.sound);
                if !kept {
                    #[allow(deprecated)]
                    let _ = playing.source.stop();
                }
                kept
            });
            if let Some(context) = self.context.as_ref().filter(|_| !voices.is_empty()) {
                if context.state() == web_sys::AudioContextState::Suspended {
                    let _ = context.resume();
                }
            }
            for voice in voices {
                if let Some(playing) = self.loops.get(&voice.id) {
                    playing.gain.gain().set_value(voice.gain);
                    playing.pan.pan().set_value(voice.pan);
                } else if let Some(playing) = self.start(voice.sound, voice.gain, voice.pan, true) {
                    self.loops.insert(voice.id, playing);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn nearby_sounds_are_louder_and_sit_on_their_side() {
        let (near, right) = hear(Vec3::ZERO, Vec3::X, Vec3::X * 2.0, 10.0);
        let (far, left) = hear(Vec3::ZERO, Vec3::X, Vec3::NEG_X * 8.0, 10.0);
        assert!(near > far && right > 0.5 && left < -0.5);
        assert_eq!(hear(Vec3::ZERO, Vec3::X, Vec3::X * 11.0, 10.0).0, 0.0);
        assert_eq!(hear(Vec3::ZERO, Vec3::X, Vec3::X * 500.0, 0.0), (1.0, 0.0));
    }
}
