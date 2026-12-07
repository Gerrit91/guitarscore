//! The tuner in a browser build: a sine reference tone from an `OscillatorNode` in the
//! page's Web Audio graph. There is no microphone yet (M28/D); tuning is by ear, as on the
//! desktop. The API is the same [`crate::TunerPlayer`] as the native build.

use std::cell::{Cell, RefCell};

use gscore_play::PlayError;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;
use web_sys::{AudioContext, GainNode, OscillatorNode, OscillatorType};

/// The tone's level: quiet enough under the song, loud enough to tune by.
const TONE_GAIN: f32 = 0.2;
/// The audible range a reference tone may be asked for, in hertz (as the desktop tuner).
const AUDIBLE: std::ops::RangeInclusive<f32> = 20.0..=20_000.0;

/// The sine that is sounding, with the gain it plays through.
#[derive(Debug)]
struct Voice {
    oscillator: OscillatorNode,
    gain: GainNode,
}

/// Plays one reference tone at a time (the tuner), in a browser.
#[derive(Debug)]
pub struct TunerPlayer {
    context: AudioContext,
    voice: RefCell<Option<Voice>>,
    playing: Cell<bool>,
    error: RefCell<Option<String>>,
}

impl TunerPlayer {
    /// Creates the audio context the tone plays through.
    pub fn start() -> Result<Self, PlayError> {
        TunerPlayer::start_on(None)
    }

    /// Like [`TunerPlayer::start`]. The browser chooses its own output, so `device` is
    /// ignored (it is the desktop's output setting).
    pub fn start_on(_device: Option<String>) -> Result<Self, PlayError> {
        let context = AudioContext::new().map_err(|_| {
            PlayError::Device("the browser blocked the tuning tone's audio output".to_owned())
        })?;
        // The page resumes it inside the Play tap or key press (iOS Safari lets audio start
        // only there); the desktop's `globalThis.guitarscoreAudio` is the song's, not this.
        let _ = js_sys::Reflect::set(&js_sys::global(), &"guitarscoreTunerAudio".into(), &context);
        Ok(TunerPlayer {
            context,
            voice: RefCell::new(None),
            playing: Cell::new(false),
            error: RefCell::new(None),
        })
    }

    /// Starts (or retunes) the tone at `frequency` hertz. A new oscillator replaces the
    /// old one, so the frequency is exact (no glide from the previous note).
    pub fn play(&self, frequency: f32) -> Result<(), PlayError> {
        if !(frequency.is_finite() && AUDIBLE.contains(&frequency)) {
            return Err(self.fail(format!("{frequency} Hz is outside the audible range")));
        }
        self.silence();
        let result = self.start_voice(frequency);
        match result {
            Ok(()) => {
                self.playing.set(true);
                *self.error.borrow_mut() = None;
                Ok(())
            }
            Err(error) => Err(self.fail(error)),
        }
    }

    /// Silences the tone.
    pub fn stop(&self) {
        self.silence();
        self.playing.set(false);
    }

    /// Whether the tone should be sounding.
    pub fn is_playing(&self) -> bool {
        self.playing.get()
    }

    /// Why the tone cannot sound, if it cannot.
    pub fn error(&self) -> Option<String> {
        self.error.borrow().clone()
    }

    /// A short name of the output, for the tuner window and the settings.
    pub fn device(&self) -> Option<String> {
        Some("Browser audio".to_owned())
    }

    /// Builds and starts a sine at `frequency`, replacing (and silencing) the old voice.
    fn start_voice(&self, frequency: f32) -> Result<(), String> {
        let oscillator = self
            .context
            .create_oscillator()
            .map_err(|_| "the browser refused the tuning tone".to_owned())?;
        oscillator.set_type(OscillatorType::Sine);
        oscillator.frequency().set_value(frequency);
        let gain = self
            .context
            .create_gain()
            .map_err(|_| "the browser refused the tuning tone's level".to_owned())?;
        gain.gain().set_value(TONE_GAIN);
        oscillator
            .connect_with_audio_node(&gain)
            .map_err(|_| "the tuning tone cannot reach the output".to_owned())?;
        gain.connect_with_audio_node(&self.context.destination())
            .map_err(|_| "the tuning tone cannot reach the speakers".to_owned())?;
        oscillator
            .start()
            .map_err(|_| "the tuning tone could not start".to_owned())?;
        // The tuner's Play button (or Space) is a user gesture: resuming here is allowed.
        let context = self.context.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(promise) = context.resume() {
                let _ = JsFuture::from(promise).await;
            }
        });
        *self.voice.borrow_mut() = Some(Voice { oscillator, gain });
        Ok(())
    }

    /// Stops and disconnects the voice, if one sounds.
    fn silence(&self) {
        if let Some(voice) = self.voice.borrow_mut().take() {
            let _ = voice.oscillator.stop();
            let _ = voice.oscillator.disconnect();
            let _ = voice.gain.disconnect();
        }
    }

    /// Remembers `message` as the reason the tone does not sound and returns it as an
    /// error, so a caller can `Err(self.fail(..))`.
    fn fail(&self, message: impl Into<String>) -> PlayError {
        let message = message.into();
        *self.error.borrow_mut() = Some(message.clone());
        PlayError::Device(message)
    }
}

impl Drop for TunerPlayer {
    /// Closing the tuner closes its audio context (a browser allows only a few).
    fn drop(&mut self) {
        self.silence();
        self.playing.set(false);
        let _ = self.context.close();
        let _ = js_sys::Reflect::set(
            &js_sys::global(),
            &"guitarscoreTunerAudio".into(),
            &JsValue::NULL,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_audible_frequency_is_offered() {
        assert!(AUDIBLE.contains(&440.0));
        assert!(!AUDIBLE.contains(&0.0));
        assert!(!AUDIBLE.contains(&f32::NAN));
        assert!(!AUDIBLE.contains(&f32::INFINITY));
    }
}
