//! The tuner's microphone in a browser: `getUserMedia` into an `AnalyserNode`, whose
//! newest samples the UI thread reads about every 32 ms and gives to the same pitch
//! detector as the desktop. Nothing is recorded or sent anywhere, and nothing is heard:
//! the analyser is not connected to the output.

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AnalyserNode, AudioContext, AudioContextState, MediaStream, MediaStreamAudioSourceNode,
    MediaStreamConstraints, MediaStreamTrack, MediaStreamTrackState,
};

use crate::input_reading::{Meter, Stopped};
use crate::pitch_detector::{self, Reading};

/// How often the analysis runs, in milliseconds (the desktop worker's pace).
const EVERY_MS: f64 = 32.0;
/// The newest stretch the level's peak is taken over, in seconds.
const PEAK_SECONDS: f64 = 0.05;

/// Where the microphone stands.
enum Phase {
    /// The browser is asking for permission (or opening the device).
    Asking,
    Open(Open),
    Failed(Stopped),
    /// The [`Microphone`] was dropped while the browser was still asking.
    Closed,
}

/// An open microphone and the nodes it runs through.
struct Open {
    context: AudioContext,
    source: MediaStreamAudioSourceNode,
    analyser: AnalyserNode,
    stream: MediaStream,
    rate: u32,
    /// Samples the analysis takes (the detector's window for the rate).
    size: usize,
    label: String,
}

impl Open {
    fn close(&self) {
        for track in self.stream.get_tracks().iter() {
            if let Ok(track) = track.dyn_into::<MediaStreamTrack>() {
                track.stop();
            }
        }
        let _ = self.source.disconnect();
        let _ = self.context.close();
    }

    /// Whether the browser ended the input (unplugged, or the permission taken back).
    fn ended(&self) -> bool {
        self.stream.get_audio_tracks().iter().all(|track| {
            track
                .dyn_into::<MediaStreamTrack>()
                .is_ok_and(|track| track.ready_state() == MediaStreamTrackState::Ended)
        })
    }
}

/// The browser's default microphone, analysed for the tuner while it lives. Dropping it
/// stops the input (the browser's recording indicator goes off).
pub struct Microphone {
    phase: Rc<RefCell<Phase>>,
    reference: f32,
    previous: Option<Reading>,
    window: Vec<f32>,
    /// When the analysis last ran, in milliseconds.
    last: f64,
}

impl std::fmt::Debug for Microphone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Microphone")
            .field("reference", &self.reference)
            .finish_non_exhaustive()
    }
}

impl Microphone {
    /// Asks the browser for the microphone, with its voice processing off (echo
    /// cancellation, noise suppression and automatic gain would bend the pitch and the
    /// level). The answer arrives later: [`Microphone::poll`] reports it.
    pub fn start(reference: f32) -> Result<Self, Stopped> {
        if !(415.0..=466.0).contains(&reference) {
            return Err(Stopped::fatal("Check the reference A in the tuner."));
        }
        let devices = web_sys::window()
            .and_then(|window| window.navigator().media_devices().ok())
            .ok_or_else(|| {
                Stopped::fatal(
                    "This browser offers no microphone to this page (it needs a secure \
                     https address).",
                )
            })?;
        let audio = js_sys::Object::new();
        for key in ["echoCancellation", "noiseSuppression", "autoGainControl"] {
            let _ = js_sys::Reflect::set(&audio, &key.into(), &JsValue::FALSE);
        }
        let constraints = MediaStreamConstraints::new();
        constraints.set_audio(&audio);
        constraints.set_video(&JsValue::FALSE);
        let promise = devices
            .get_user_media_with_constraints(&constraints)
            .map_err(|error| explain(&error))?;
        let phase = Rc::new(RefCell::new(Phase::Asking));
        let answer = Rc::clone(&phase);
        wasm_bindgen_futures::spawn_local(async move {
            let next = match JsFuture::from(promise).await {
                Ok(stream) => match stream.dyn_into::<MediaStream>() {
                    Ok(stream) => open(stream),
                    Err(_) => Phase::Failed(Stopped::fatal("The browser gave no audio input.")),
                },
                Err(error) => Phase::Failed(explain(&error)),
            };
            let mut current = answer.borrow_mut();
            if matches!(*current, Phase::Closed) {
                // Dropped while the browser asked: let the device go at once.
                if let Phase::Open(open) = &next {
                    open.close();
                }
            } else {
                *current = next;
            }
        });
        Ok(Microphone {
            phase,
            reference,
            previous: None,
            window: Vec::new(),
            last: f64::NEG_INFINITY,
        })
    }

    /// The newest analysis when one is due, `Ok(None)` between analyses and while the
    /// browser asks, or why the input stopped. `lost`: the same microphone may come back
    /// (unplugged, in use elsewhere); a refusal is not lost.
    pub fn poll(&mut self) -> Result<Option<Meter>, Stopped> {
        let phase = self.phase.borrow();
        let open = match &*phase {
            Phase::Asking | Phase::Closed => return Ok(None),
            Phase::Failed(stopped) => return Err(stopped.clone()),
            Phase::Open(open) => open,
        };
        if open.ended() {
            return Err(Stopped::lost("The microphone went away. Connect it again."));
        }
        if open.context.state() == AudioContextState::Suspended {
            // A page without a recent tap starts its audio suspended.
            let _ = open.context.resume();
            return Ok(None);
        }
        let now = js_sys::Date::now();
        if now - self.last < EVERY_MS {
            return Ok(None);
        }
        self.last = now;
        let length = open.analyser.fft_size() as usize;
        self.window.resize(length, 0.0);
        open.analyser.get_float_time_domain_data(&mut self.window);
        let newest = self
            .window
            .get(length.saturating_sub(open.size)..)
            .unwrap_or_default();
        let recent = (f64::from(open.rate) * PEAK_SECONDS) as usize;
        let peak = newest
            .get(newest.len().saturating_sub(recent)..)
            .unwrap_or_default()
            .iter()
            .fold(0.0_f32, |peak, sample| {
                if sample.is_finite() {
                    peak.max(sample.abs())
                } else {
                    peak
                }
            })
            .min(1.0);
        let reading = pitch_detector::track(newest, open.rate, self.reference, self.previous);
        self.previous = reading;
        Ok(Some(Meter {
            rate: open.rate,
            peak,
            reading,
            dropped: 0,
        }))
    }

    /// The microphone's name and rate, once it is open.
    pub fn info(&self) -> Option<(String, u32)> {
        match &*self.phase.borrow() {
            Phase::Open(open) => Some((open.label.clone(), open.rate)),
            _ => None,
        }
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        let previous = std::mem::replace(&mut *self.phase.borrow_mut(), Phase::Closed);
        if let Phase::Open(open) = previous {
            open.close();
        }
    }
}

/// The nodes for `stream`: a context at the device's rate, the source and an analyser
/// wide enough for the detector's window.
fn open(stream: MediaStream) -> Phase {
    let stop = |stream: &MediaStream| {
        for track in stream.get_tracks().iter() {
            if let Ok(track) = track.dyn_into::<MediaStreamTrack>() {
                track.stop();
            }
        }
    };
    let Ok(context) = AudioContext::new() else {
        stop(&stream);
        return Phase::Failed(Stopped::fatal("The browser blocked audio for the tuner."));
    };
    let rate = context.sample_rate() as u32;
    let Some(size) = pitch_detector::window_size(rate) else {
        stop(&stream);
        let _ = context.close();
        return Phase::Failed(Stopped::fatal(format!(
            "The browser's audio runs at {rate} Hz; the tuner needs 44.1, 48, 88.2 or 96 kHz."
        )));
    };
    let nodes = context
        .create_media_stream_source(&stream)
        .and_then(|source| {
            let analyser = context.create_analyser()?;
            analyser.set_fft_size(size.next_power_of_two() as u32);
            source.connect_with_audio_node(&analyser)?;
            Ok((source, analyser))
        });
    let Ok((source, analyser)) = nodes else {
        stop(&stream);
        let _ = context.close();
        return Phase::Failed(Stopped::fatal(
            "The browser could not analyse the microphone.",
        ));
    };
    let label = stream
        .get_audio_tracks()
        .iter()
        .find_map(|track| track.dyn_into::<MediaStreamTrack>().ok())
        .map(|track| track.label())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| "Microphone".to_owned());
    Phase::Open(Open {
        context,
        source,
        analyser,
        stream,
        rate,
        size,
        label,
    })
}

/// One line for a refused `getUserMedia`, by the `DOMException`'s name.
fn explain(error: &JsValue) -> Stopped {
    let name = js_sys::Reflect::get(error, &"name".into())
        .ok()
        .and_then(|name| name.as_string())
        .unwrap_or_default();
    match name.as_str() {
        "NotAllowedError" | "SecurityError" => Stopped::fatal(
            "Microphone access was refused. Allow it in the browser's site settings, then \
             Retry.",
        ),
        "NotFoundError" | "OverconstrainedError" => {
            Stopped::lost("No microphone found. Connect one; listening starts when it is there.")
        }
        "NotReadableError" | "AbortError" => Stopped::lost(
            "The microphone is in use elsewhere or unavailable. Listening resumes when it is \
             free.",
        ),
        _ => Stopped::fatal("The browser did not open the microphone."),
    }
}
