//! The live audio input in a browser (M28 step 6): the tuner's microphone. There is no
//! monitoring here and no input choice: the browser's default microphone is asked for
//! once the user clicks Use microphone in the tuner (never by itself), and it stays open
//! only while the tuner listens. A lost microphone is asked for again every two seconds.

use gscore_audio::Microphone;
use gscore_audio::input_reading::Meter;

use super::GuitarScoreApp;
use crate::AudioInputSettings;

/// Seconds between attempts to open a lost microphone again.
const RECONNECT_EVERY: f64 = 2.0;

/// The microphone's state between frames.
#[derive(Debug, Default)]
pub(super) struct LiveInput {
    session: Option<Microphone>,
    /// The user allowed the tuner to ask for the microphone this session.
    allowed: bool,
    lost: Option<(f64, String)>,
    error: Option<String>,
    fresh: Option<Meter>,
    /// Shown in place of the desktop's monitor failures; the browser never monitors.
    pub(super) monitor_error: Option<String>,
    tuner_seen: bool,
}

/// What the tuner needs to show about the input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum InputState {
    /// The microphone was not asked for yet (Use microphone).
    NoDevice,
    /// The desktop's Input strip mute; never in a browser.
    #[allow(dead_code)]
    Muted,
    /// Asking, opening, or open.
    Open,
    /// Waiting for a lost microphone to come back.
    Lost,
    /// Refused or unusable: waits for Retry.
    Failed,
}

impl LiveInput {
    fn due(&self, now: f64) -> bool {
        self.allowed
            && self.session.is_none()
            && self.error.is_none()
            && self
                .lost
                .as_ref()
                .is_none_or(|(at, _)| now - at >= RECONNECT_EVERY)
    }

    /// The tuner is shown listening this frame (a browser has no passthrough).
    pub(super) fn tuner_listening(&mut self, _passthrough: bool) {
        self.tuner_seen = true;
    }

    /// Asks for the microphone from now on (the tuner's Use microphone button).
    pub(super) fn allow(&mut self) {
        self.allowed = true;
        self.retry();
    }

    /// Whether the microphone was allowed this session (the tuner then opens listening).
    pub(super) fn allowed(&self) -> bool {
        self.allowed
    }

    pub(super) fn fresh(&self) -> Option<Meter> {
        self.fresh
    }

    pub(super) fn state(&self, _settings: &AudioInputSettings) -> InputState {
        if !self.allowed {
            InputState::NoDevice
        } else if self.error.is_some() {
            InputState::Failed
        } else if self.lost.is_some() {
            InputState::Lost
        } else {
            InputState::Open
        }
    }

    pub(super) fn problem(&self) -> Option<&str> {
        self.error
            .as_deref()
            .or(self.lost.as_ref().map(|(_, why)| why.as_str()))
    }

    pub(super) fn listening(&self) -> bool {
        self.session.is_some() && self.lost.is_none()
    }

    pub(super) fn retry(&mut self) {
        self.error = None;
        self.lost = None;
    }

    /// The open microphone's name and rate.
    pub(super) fn info(&self) -> Option<(String, u32)> {
        self.session.as_ref().and_then(Microphone::info)
    }
}

impl GuitarScoreApp {
    /// Each frame: asks for, polls, asks again for or lets go of the microphone.
    pub(super) fn poll_live_input(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let reference = self.settings.audio_input.reference_a;
        let live = &mut self.live_input;
        let wanted = std::mem::take(&mut live.tuner_seen);
        live.fresh = None;
        if !wanted {
            // Closed tuner: the browser's recording indicator goes off.
            live.session = None;
            live.lost = None;
            return;
        }
        if live.due(now) {
            publish_problem(None);
            match Microphone::start(reference) {
                Ok(microphone) => live.session = Some(microphone),
                Err(stopped) => {
                    publish_problem(Some(&stopped.message));
                    if stopped.lost {
                        live.lost = Some((now, stopped.message));
                    } else {
                        live.error = Some(stopped.message);
                    }
                }
            }
        }
        let Some(microphone) = &mut live.session else {
            if live.lost.is_some() {
                ctx.request_repaint_after_secs(RECONNECT_EVERY as f32);
            }
            return;
        };
        ctx.request_repaint_after_secs(0.033);
        match microphone.poll() {
            Ok(Some(meter)) => {
                live.lost = None;
                live.fresh = Some(meter);
                publish(Some(meter));
            }
            Ok(None) => {}
            Err(stopped) => {
                live.session = None;
                publish(None);
                publish_problem(Some(&stopped.message));
                if stopped.lost {
                    live.lost = Some((now, stopped.message));
                } else {
                    live.error = Some(stopped.message);
                }
            }
        }
    }
}

/// The newest reading as `globalThis.guitarscoreTunerReading` (`{ note, cents, peak }`),
/// for the browser smoke test: the tuner draws on a canvas it cannot read.
fn publish(meter: Option<Meter>) {
    let value = meter.map_or(wasm_bindgen::JsValue::NULL, |meter| {
        let object = js_sys::Object::new();
        let set = |key: &str, value: f64| {
            let _ = js_sys::Reflect::set(&object, &key.into(), &value.into());
        };
        set("peak", f64::from(meter.peak));
        if let Some(reading) = meter.reading {
            set("note", f64::from(reading.note));
            set("cents", f64::from(reading.cents));
            set("frequency", f64::from(reading.frequency));
        }
        object.into()
    });
    let _ = js_sys::Reflect::set(&js_sys::global(), &"guitarscoreTunerReading".into(), &value);
}

/// Why the microphone is not open, as `globalThis.guitarscoreTunerProblem` (a string, or
/// null), for the browser smoke test's refused-permission case.
fn publish_problem(problem: Option<&str>) {
    let value = problem.map_or(wasm_bindgen::JsValue::NULL, wasm_bindgen::JsValue::from);
    let _ = js_sys::Reflect::set(&js_sys::global(), &"guitarscoreTunerProblem".into(), &value);
}
