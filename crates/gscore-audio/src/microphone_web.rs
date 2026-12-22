//! The tuner's microphone in a browser: `getUserMedia` into an `AnalyserNode` (through a
//! channel splitter when one channel is chosen), whose newest samples the UI thread reads
//! about every 32 ms and gives to the same pitch detector as the desktop. Nothing is
//! recorded or sent anywhere, and nothing is heard: the analyser is not connected to the
//! output. [`MicrophoneList`] lists the browser's audio inputs for the settings.

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    AnalyserNode, AudioContext, AudioContextState, MediaDevices, MediaStream,
    MediaStreamAudioSourceNode, MediaStreamConstraints, MediaStreamTrack, MediaStreamTrackState,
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
    info: MicrophoneInfo,
}

/// What the browser opened, which may differ from what was asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MicrophoneInfo {
    /// The input's name (empty names read "Microphone").
    pub label: String,
    /// The `deviceId` the browser opened, if it says.
    pub device: Option<String>,
    /// The input's sample rate, in hertz.
    pub rate: u32,
    /// The channels the browser gives.
    pub channels: u32,
    /// The chosen input was not there: the browser opened its default one.
    pub fell_back: bool,
    /// The chosen channel is beyond [`MicrophoneInfo::channels`]: all are mixed.
    pub mixed: bool,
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

/// A browser microphone (the chosen one, or the browser's default), analysed for the
/// tuner while it lives. Dropping it stops the input (the browser's recording indicator
/// goes off).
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
    /// Asks the browser for the input `device` (a `deviceId` from [`MicrophoneList`];
    /// `None`, or one that is gone: the browser's default) with its voice processing off
    /// (echo cancellation, noise suppression and automatic gain would bend the pitch and
    /// the level). `channel`: one-based, or 0 to mix all. The answer arrives later:
    /// [`Microphone::poll`] reports it.
    pub fn start(reference: f32, device: Option<&str>, channel: u16) -> Result<Self, Stopped> {
        if !(415.0..=466.0).contains(&reference) {
            return Err(Stopped::fatal("Check the reference A in the tuner."));
        }
        let devices = media_devices()?;
        let audio = js_sys::Object::new();
        for key in ["echoCancellation", "noiseSuppression", "autoGainControl"] {
            let _ = js_sys::Reflect::set(&audio, &key.into(), &JsValue::FALSE);
        }
        // `ideal`: a device that is gone opens the default one instead of failing.
        if let Some(device) = device {
            let _ = js_sys::Reflect::set(&audio, &"deviceId".into(), &ideal(device.into()));
        }
        // One channel of an interface: the browser is asked for all up to it (at least
        // two, or channel 1 of a stereo input would come mixed).
        if channel > 0 {
            let count = f64::from(channel.max(2));
            let _ = js_sys::Reflect::set(&audio, &"channelCount".into(), &ideal(count.into()));
        }
        let wanted = device.map(str::to_owned);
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
                    Ok(stream) => open(stream, wanted.as_deref(), channel),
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

    /// What the browser opened, once it is open.
    pub fn info(&self) -> Option<MicrophoneInfo> {
        match &*self.phase.borrow() {
            Phase::Open(open) => Some(open.info.clone()),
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

/// The page's `navigator.mediaDevices`, or why there is none.
fn media_devices() -> Result<MediaDevices, Stopped> {
    web_sys::window()
        .and_then(|window| window.navigator().media_devices().ok())
        .ok_or_else(|| {
            Stopped::fatal(
                "This browser offers no microphone to this page (it needs a secure https \
                 address).",
            )
        })
}

/// `{ ideal: value }`, a constraint the browser meets if it can.
fn ideal(value: JsValue) -> JsValue {
    let object = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&object, &"ideal".into(), &value);
    object.into()
}

/// The nodes for `stream`, asked for as `wanted` and `channel`: a context at the device's
/// rate, the source, a splitter for one channel and an analyser wide enough for the
/// detector's window.
fn open(stream: MediaStream, wanted: Option<&str>, channel: u16) -> Phase {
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
    let track = stream
        .get_audio_tracks()
        .iter()
        .find_map(|track| track.dyn_into::<MediaStreamTrack>().ok());
    let settings = track.as_ref().map(MediaStreamTrack::get_settings);
    let device = settings
        .as_ref()
        .and_then(web_sys::MediaTrackSettings::get_device_id)
        .filter(|opened| !opened.is_empty());
    // A browser that does not say which device it opened is taken at its word.
    let fell_back =
        wanted.is_some_and(|wanted| device.as_deref().is_some_and(|opened| opened != wanted));
    let mut channels = 0;
    let mut mixed = false;
    let nodes = context
        .create_media_stream_source(&stream)
        .and_then(|source| {
            channels = settings
                .as_ref()
                .and_then(web_sys::MediaTrackSettings::get_channel_count)
                .and_then(|count| u32::try_from(count).ok())
                .filter(|&count| count > 0)
                .unwrap_or_else(|| source.channel_count());
            let analyser = context.create_analyser()?;
            analyser.set_fft_size(size.next_power_of_two() as u32);
            let chosen = u32::from(channel);
            if chosen == 0 || chosen > channels {
                mixed = chosen > channels;
                source.connect_with_audio_node(&analyser)?;
            } else {
                let splitter = context.create_channel_splitter_with_number_of_outputs(channels)?;
                source.connect_with_audio_node(&splitter)?;
                splitter.connect_with_audio_node_and_output(&analyser, chosen - 1)?;
            }
            Ok((source, analyser))
        });
    let Ok((source, analyser)) = nodes else {
        stop(&stream);
        let _ = context.close();
        return Phase::Failed(Stopped::fatal(
            "The browser could not analyse the microphone.",
        ));
    };
    let label = track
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
        info: MicrophoneInfo {
            label,
            device,
            rate,
            channels,
            fell_back,
            mixed,
        },
    })
}

/// One of the browser's audio inputs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BrowserInput {
    /// The browser's `deviceId` for this page (kept across visits while the site may use
    /// the microphone).
    pub id: String,
    pub name: String,
}

/// What a listing found: the named inputs, and whether the browser hid some names (it
/// names inputs only once the page may use the microphone).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BrowserInputs {
    pub inputs: Vec<BrowserInput>,
    pub hidden: bool,
}

/// The browser's audio inputs, listed by `enumerateDevices` (which never asks for the
/// microphone). The answer arrives later: [`MicrophoneList::poll`] reports it once.
#[derive(Debug)]
pub struct MicrophoneList {
    answer: Rc<RefCell<Option<Result<BrowserInputs, String>>>>,
}

impl MicrophoneList {
    pub fn start() -> Result<Self, String> {
        let devices = media_devices().map_err(|stopped| stopped.message)?;
        let promise = devices
            .enumerate_devices()
            .map_err(|_| "The browser did not list its audio inputs.".to_owned())?;
        let answer = Rc::new(RefCell::new(None));
        let filled = Rc::clone(&answer);
        wasm_bindgen_futures::spawn_local(async move {
            let found = match JsFuture::from(promise).await {
                Ok(list) => Ok(inputs(&list)),
                Err(_) => Err("The browser did not list its audio inputs.".to_owned()),
            };
            *filled.borrow_mut() = Some(found);
        });
        Ok(MicrophoneList { answer })
    }

    /// The listing, once (`None` while the browser has not answered, and afterwards).
    pub fn poll(&self) -> Option<Result<BrowserInputs, String>> {
        self.answer.borrow_mut().take()
    }
}

/// The audio inputs among `enumerateDevices`' answer. Read field by field, so a plain
/// object list (the smoke test's) reads too. Chrome's "default" and "communications"
/// stand for other entries: the default is the settings' own "Browser default".
fn inputs(list: &JsValue) -> BrowserInputs {
    let text = |entry: &JsValue, key: &str| {
        js_sys::Reflect::get(entry, &key.into())
            .ok()
            .and_then(|value| value.as_string())
            .unwrap_or_default()
    };
    let mut found = BrowserInputs::default();
    for entry in js_sys::Array::from(list).iter() {
        if text(&entry, "kind") != "audioinput" {
            continue;
        }
        let id = text(&entry, "deviceId");
        if id == "default" || id == "communications" {
            continue;
        }
        let name = text(&entry, "label");
        if id.is_empty() || name.is_empty() {
            found.hidden = true;
            continue;
        }
        found.inputs.push(BrowserInput { id, name });
    }
    found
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
