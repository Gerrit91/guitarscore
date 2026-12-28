//! The synthesizer that runs inside the browser's AudioWorklet.
//!
//! An AudioWorklet runs on the Web Audio thread and cannot share the app's wasm instance,
//! so this is a second, tiny module: it owns a [`SynthEngine`] and exposes it to
//! `web/worklet.js` through `wasm-bindgen`. The engine is the same pure-Rust code the
//! desktop plays through `cpal`, so techniques (bends, slides, palm mute, ...) sound the
//! same.
//!
//! The worklet gets a song as `gscore_play::encode_sequence` bytes and a SoundFont as
//! bytes. A SoundFont can arrive after a sequence (a fast click on Play while the font
//! still downloads): the sequence, and what was asked meanwhile (play, seek, tempo),
//! wait for the engine.

// The browser's sample rate and tick position cross the JS boundary as `f64`; the casts
// are clamped first and checked where a wrong value would matter.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]

mod late_engine;

use std::sync::Arc;

use wasm_bindgen::prelude::*;

use gscore_audio::{DrumKitLoading, decode_sound};
use gscore_play::{MidiEvent, PlayState, RecordedKit, Sequence, decode_sequence, encode_sequence};

use late_engine::{LateEngine, Request};

/// The synthesizer, as the worklet's JavaScript sees it.
#[wasm_bindgen]
#[derive(Debug)]
pub struct Synth {
    engine: LateEngine,
    /// The recorded drum kits being read, the first one first.
    kits: Vec<DrumKitLoading>,
}

/// How much of a drum kit is read in one block (128 frames, under 3 ms) while the song
/// plays, and while nothing does.
const KIT_PACKETS_PLAYING: usize = 8;
const KIT_PACKETS: usize = 64;

#[wasm_bindgen]
extern "C" {
    /// A JavaScript function the preparing's progress is passed to: how far (0 to 1) and
    /// what it does now.
    #[wasm_bindgen(typescript_type = "(fraction: number, step: string) => void")]
    pub type Progress;

    /// Calls it with `fraction` and `step` (`Function.prototype.call`).
    #[wasm_bindgen(method, js_name = call)]
    fn report(this: &Progress, this_arg: &JsValue, fraction: f64, step: &str);
}

/// A song's bytes, as the worklet gets them.
fn sequence_of(bytes: &[u8]) -> Result<Arc<Sequence>, JsValue> {
    let sequence = decode_sequence(bytes).map_err(|error| JsValue::from_str(&error))?;
    Ok(Arc::new(sequence))
}

/// A tick or a time from JavaScript: 0 for what is no number.
fn whole(value: f64) -> u64 {
    // The cast saturates, and is 0 for NaN.
    value as u64
}

#[wasm_bindgen]
impl Synth {
    /// A silent synthesizer; it makes sound once a SoundFont is loaded.
    #[wasm_bindgen(constructor)]
    pub fn new(sample_rate: f32) -> Result<Synth, JsValue> {
        Ok(Synth {
            engine: LateEngine::new(sample_rate),
            kits: Vec::new(),
        })
    }

    /// Loads a SoundFont (SF2, or SF3: its samples are decoded here) and starts the
    /// engine. Replaces a previous one; the song stays loaded, and what was asked
    /// while it loaded is done now. `progress` is called with how far the two
    /// slow steps are (0 to 1, in steps of a hundredth) and what is done now, for the
    /// page's loading screen: decoding an SF3, then readying the recorded plucks the
    /// engine starts with.
    pub fn load_soundfont(&mut self, bytes: &[u8], progress: &Progress) -> Result<(), JsValue> {
        let mut reported = (0.0, String::new());
        self.engine
            .load_soundfont(bytes, |fraction, step| {
                if fraction - reported.0 >= 0.01 || fraction >= 1.0 || step != reported.1 {
                    reported = (fraction, step.to_owned());
                    progress.report(&JsValue::NULL, f64::from(fraction), step);
                }
            })
            .map_err(|error| JsValue::from_str(&error))
    }

    /// Takes the file of the recorded drum kit `id`, which [`Synth::read_drum_kits`] reads
    /// between the blocks of sound.
    pub fn load_drum_kit(&mut self, id: &str, bytes: Vec<u8>) -> Result<(), JsValue> {
        let kit = RecordedKit::from_id(id).ok_or_else(|| JsValue::from_str("no such drum kit"))?;
        self.kits
            .push(DrumKitLoading::new(kit, bytes).map_err(|e| JsValue::from_str(&e))?);
        Ok(())
    }

    /// Reads on in the drum kits handed over; called before each block. The id of the one
    /// read to its end by it.
    pub fn read_drum_kits(&mut self) -> Result<Option<String>, JsValue> {
        let packets = match self.engine.state() {
            PlayState::Playing => KIT_PACKETS_PLAYING,
            _ => KIT_PACKETS,
        };
        let Some(loading) = self.kits.first_mut() else {
            return Ok(None);
        };
        let kit = loading.kit();
        let step = loading.step(packets);
        if !matches!(step, Ok(false)) {
            self.kits.remove(0);
        }
        let done = step.map_err(|error| JsValue::from_str(&error))?;
        Ok(done.then(|| kit.id().to_owned()))
    }

    /// Loads a song encoded by `gscore_play::encode_sequence`.
    pub fn load_sequence(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.engine.load(sequence_of(bytes)?);
        Ok(())
    }

    /// Swaps in a rebuilt sequence (a live mixer change), keeping the position.
    pub fn replace_sequence(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        self.engine.replace(sequence_of(bytes)?);
        Ok(())
    }

    /// Takes one change to the sound (`gscore_audio::encode_sound`): a string model, a
    /// track's chain, a bus, a drum part. Heard at once, and kept for a later SoundFont.
    pub fn sound(&mut self, bytes: &[u8]) -> Result<(), JsValue> {
        let message = decode_sound(bytes).map_err(|e| JsValue::from_str(&e))?;
        self.engine.sound(message);
        Ok(())
    }

    /// Plays a recording along with the song (M27): 16-bit samples, interleaved when
    /// `channels` is 2, at `sample_rate`. Samples that make no clip (another channel
    /// count, a broken length) take the recording away.
    pub fn set_recording(&mut self, sample_rate: u32, channels: u32, samples: &[i16]) {
        let channels = usize::try_from(channels).unwrap_or(0);
        self.engine.set_recording(gscore_audio::Clip::new(
            sample_rate,
            channels,
            Arc::from(samples),
        ));
    }

    /// Takes the recording away.
    pub fn clear_recording(&mut self) {
        self.engine.set_recording(None);
    }

    /// How the recording is heard: its level (0 to 1), how far into the piece it starts
    /// (microseconds), whether the song's tracks are silent meanwhile and how far it is
    /// transposed (semitones).
    pub fn set_recording_mix(&mut self, gain: f32, lead: f64, tracks_silent: bool, pitch: f32) {
        self.engine
            .set_recording_mix(gain, whole(lead), tracks_silent, pitch);
    }

    /// Sends one MIDI message now: a live volume or pan change. See
    /// `gscore_play::MidiEvent::from_bytes`.
    pub fn send_midi(&mut self, status: u8, data1: u8, data2: u8) -> Result<(), JsValue> {
        let event = MidiEvent::from_bytes([status, data1, data2])
            .ok_or_else(|| JsValue::from_str("unsupported MIDI message"))?;
        self.engine.ask(Request::Midi(event));
        Ok(())
    }

    /// Starts or resumes playback.
    pub fn play(&mut self) {
        self.engine.ask(Request::Play);
    }

    /// Pauses where it is.
    pub fn pause(&mut self) {
        self.engine.ask(Request::Pause);
    }

    /// Stops and returns to the start.
    pub fn stop(&mut self) {
        self.engine.ask(Request::Stop);
    }

    /// Moves to `tick`.
    pub fn seek(&mut self, tick: f64) {
        self.engine.ask(Request::Seek(whole(tick)));
    }

    /// Plays faster or slower than written.
    pub fn set_tempo_scale(&mut self, scale: f32) {
        self.engine.ask(Request::TempoScale(scale));
    }

    /// Plays from tick `start` again whenever `end` is reached; plays on if `end` is not
    /// after `start`.
    pub fn set_loop(&mut self, start: f64, end: f64) {
        let looped = (start >= 0.0 && end > start).then(|| (whole(start), whole(end)));
        self.engine.ask(Request::Loop(looped));
    }

    /// How often a loop has started over.
    pub fn loop_passes(&self) -> f64 {
        self.engine.loop_passes() as f64
    }

    /// Renders `left.len()` frames; the JavaScript arrays are stereo.
    pub fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        self.engine.render(left, right);
    }

    /// The position in ticks.
    pub fn position(&self) -> f64 {
        self.engine.position() as f64
    }

    /// How fast the position moves while playing, in ticks a second (0 when it is not):
    /// the page carries its cursor on from the last report with it.
    pub fn rate(&self) -> f64 {
        self.engine.rate()
    }

    /// Playing (1), paused (2) or stopped (0).
    pub fn state(&self) -> u8 {
        match self.engine.state() {
            PlayState::Playing => 1,
            PlayState::Paused => 2,
            PlayState::Stopped => 0,
        }
    }

    /// The sequence as the worklet received it, for tests.
    pub fn round_trip(bytes: &[u8]) -> Result<Vec<u8>, JsValue> {
        Ok(encode_sequence(&*sequence_of(bytes)?))
    }
}
