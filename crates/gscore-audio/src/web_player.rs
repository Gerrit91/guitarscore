//! Playback in a browser: the synthesizer runs in an `AudioWorklet` on the Web Audio
//! thread. This is the `Player` the app talks to; it creates the worklet node and forwards
//! commands through its message port.
//!
//! The worklet is a separate wasm module (`crates/gscore-worklet`, built by `cargo xtask
//! web`) because an AudioWorklet cannot share the app's instance. The song crosses as the
//! wire format in `gscore_play::encode_sequence`.
//!
//! The browser may hold audio back until the user interacts with the page; Play is a key
//! press, so resuming the context there is allowed. The SoundFont is fetched from
//! `assets/soundfonts/default.sf2`; while it loads the player reports
//! [`WebPlayer::is_loading`] (the worklet keeps a Play pressed meanwhile), and a site
//! without one reports why playback is unavailable. Editing works either way.

use std::cell::Cell;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gscore_play::{MidiEvent, PlayError, PlayState, Player, Sequence, encode_sequence};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{AudioContext, AudioWorkletNode, AudioWorkletNodeOptions, MessageEvent, MessagePort};

use gscore_guitar::ChainSpec;

use crate::web_clock::{Report, WebClock};
use crate::web_soundfont;

/// How long a play, pause or stop counts before the worklet reported it, ms: past it, the
/// worklet's own state counts again (a command that could not be carried out).
const PENDING_AT_MOST: f64 = 1_000.0;
/// The most the output's latency is taken to be, seconds (more is a broken timestamp).
const MAX_LATENCY: f64 = 0.5;
use crate::{ChainKnobs, SoundMessage};

/// What the worklet reports back.
#[derive(Debug)]
struct Shared {
    position: RefCell<u64>,
    /// How often a loop has started over.
    passes: Cell<u64>,
    state: RefCell<PlayState>,
    /// The last report while playing, for the cursor between reports.
    clock: RefCell<WebClock>,
    /// The state the last play, pause or stop asked for and when (`performance.now()`,
    /// ms): until the worklet reports it (or [`PENDING_AT_MOST`] passed), that is the state,
    /// so the screen follows a Play at once instead of a report later.
    requested: Cell<Option<(PlayState, f64)>>,
    error: RefCell<Option<String>>,
    /// The SoundFont is still being fetched or loaded into the worklet.
    loading: Cell<bool>,
    /// Bytes downloaded and the announced size, for the toolbar's bar.
    progress: Cell<Option<(u64, u64)>>,
    /// How far the worklet is in preparing the downloaded SoundFont (0 to 1) and what it
    /// does now, once it reports it.
    preparing: RefCell<Option<(f32, String)>>,
    /// The manifest's name for the loaded font.
    soundfont_name: RefCell<Option<String>>,
    /// The recorded drum kits asked for: each is fetched once.
    kits: RefCell<Vec<gscore_play::RecordedKit>>,
    /// The node must stay alive, or the browser disconnects it.
    node: RefCell<Option<AudioWorkletNode>>,
    port: RefCell<Option<MessagePort>>,
    /// Messages sent before the worklet was ready, with the buffers to transfer.
    queue: RefCell<Vec<(JsValue, Option<js_sys::Array>)>>,
}

impl Default for Shared {
    fn default() -> Self {
        Shared {
            position: RefCell::new(0),
            passes: Cell::new(0),
            state: RefCell::new(PlayState::Stopped),
            clock: RefCell::new(WebClock::default()),
            requested: Cell::new(None),
            error: RefCell::new(None),
            loading: Cell::new(true),
            progress: Cell::new(None),
            preparing: RefCell::new(None),
            soundfont_name: RefCell::new(None),
            kits: RefCell::new(Vec::new()),
            node: RefCell::new(None),
            port: RefCell::new(None),
            queue: RefCell::new(Vec::new()),
        }
    }
}

impl Shared {
    fn report(&self, error: String) {
        self.loading.set(false);
        *self.state.borrow_mut() = PlayState::Stopped;
        *self.error.borrow_mut() = Some(error);
    }

    fn post(&self, message: JsValue) {
        self.post_with_transfer(message, None);
    }

    /// Posts `message`, moving `transfer` instead of copying it (a SoundFont of several MB).
    fn post_with_transfer(&self, message: JsValue, transfer: Option<js_sys::Array>) {
        match self.port.borrow().as_ref() {
            Some(port) => {
                if let Some(transfer) = transfer {
                    let _ = port.post_message_with_transferable(&message, transfer.as_ref());
                } else {
                    let _ = port.post_message(&message);
                }
            }
            None => self.queue.borrow_mut().push((message, transfer)),
        }
    }
}

/// Plays sequences through the browser's AudioWorklet synthesizer.
#[derive(Debug)]
pub struct WebPlayer {
    shared: Rc<Shared>,
    context: AudioContext,
    sequence: Option<Arc<Sequence>>,
}

impl WebPlayer {
    /// Starts the browser audio output. The worklet module and an optional SoundFont load
    /// in the background; commands sent meanwhile wait in order.
    pub fn start() -> Result<Self, PlayError> {
        let context = AudioContext::new()
            .map_err(|_| PlayError::Device("the browser blocked audio output".to_owned()))?;
        // The page resumes it inside a tap or key press (`web/index.html`): iOS Safari lets
        // audio start only there, and the app's frame runs a moment after the tap.
        let _ = js_sys::Reflect::set(&js_sys::global(), &"guitarscoreAudio".into(), &context);
        let shared = Rc::new(Shared::default());
        let player = WebPlayer {
            shared: Rc::clone(&shared),
            context: context.clone(),
            sequence: None,
        };
        start_worklet(context, shared);
        Ok(player)
    }

    /// Why playback is unavailable, if it is.
    pub fn error(&self) -> Option<String> {
        self.shared.error.borrow().clone()
    }

    /// Whether the worklet's SoundFont is still loading (fetched, then parsed in the
    /// worklet). Commands sent meanwhile take effect once it is loaded.
    pub fn is_loading(&self) -> bool {
        self.shared.loading.get()
    }

    /// Bytes downloaded and the announced size, while the SoundFont loads.
    pub fn load_progress(&self) -> Option<(u64, u64)> {
        self.shared.progress.get()
    }

    /// How far the worklet is in preparing the downloaded SoundFont (0 to 1) and what it
    /// does now; `None` before it starts.
    pub fn prepare_progress(&self) -> Option<(f32, String)> {
        self.shared.preparing.borrow().clone()
    }

    /// The loaded SoundFont's name, for the About window.
    pub fn soundfont_name(&self) -> Option<String> {
        self.shared.soundfont_name.borrow().clone()
    }

    /// A short description of the audio output, for the toolbar.
    pub fn device(&self) -> Option<String> {
        Some("Browser audio (AudioWorklet)".to_owned())
    }

    fn send(&self, message: JsValue) {
        self.shared.post(message);
    }

    /// Sends `message` to the worklet's synthesizer (a string model, a chain, a bus, ...).
    /// What is sent before the SoundFont has loaded waits there and is applied in order.
    fn sound(&self, message: &SoundMessage) -> Result<(), PlayError> {
        if let Some(error) = self.error() {
            return Err(PlayError::Device(error));
        }
        let bytes = crate::encode_sound(message);
        let array = js_sys::Uint8Array::from(&bytes[..]);
        let posted = object("sound");
        set(&posted, "bytes", &array.buffer().into());
        self.send(posted.into());
        Ok(())
    }

    /// Takes `state` as the state until the worklet reports it; the reports from before
    /// are forgotten (a new stretch of playing starts).
    fn request(&self, state: PlayState) {
        if self.error().is_none() {
            self.shared.requested.set(Some((state, performance_now())));
            self.shared.clock.borrow_mut().forget();
        }
    }

    fn command(&self, name: &str, value: Option<f64>) -> Result<(), PlayError> {
        if let Some(error) = self.error() {
            return Err(PlayError::Device(error));
        }
        let message = object("command");
        set(&message, "name", &JsValue::from_str(name));
        if let Some(value) = value {
            set(&message, "value", &JsValue::from_f64(value));
        }
        self.send(message.into());
        Ok(())
    }

    fn load_sequence(&mut self, sequence: Arc<Sequence>, replace: bool) -> Result<(), PlayError> {
        if let Some(error) = self.error() {
            return Err(PlayError::Device(error));
        }
        let bytes = encode_sequence(&sequence);
        let array = js_sys::Uint8Array::from(&bytes[..]);
        let message = object(if replace { "replace" } else { "sequence" });
        set(&message, "bytes", &array.buffer().into());
        self.send(message.into());
        self.sequence = Some(sequence);
        Ok(())
    }
}

/// Creates the audio graph off the UI thread's stack and flushes what waited for it.
fn start_worklet(context: AudioContext, shared: Rc<Shared>) {
    wasm_bindgen_futures::spawn_local(async move {
        let result = async {
            let worklet = context
                .audio_worklet()
                .map_err(|_| "the browser has no AudioWorklet".to_owned())?;
            let added = worklet
                .add_module("worklet.js")
                .map_err(|_| "cannot start the AudioWorklet".to_owned())?;
            JsFuture::from(added)
                .await
                .map_err(|_| "the AudioWorklet module did not load".to_owned())?;
            // A source with a stereo output. Left to its defaults the node has one input,
            // and its output takes the channel count of that (unconnected) input: one. The
            // right channel was then dropped, so a track lost level the further right it
            // was panned.
            let options = AudioWorkletNodeOptions::new();
            options.set_number_of_inputs(0);
            options.set_number_of_outputs(1);
            let channels = js_sys::Array::of1(&JsValue::from_f64(2.0));
            options.set_output_channel_count(&channels);
            let node = AudioWorkletNode::new_with_options(&context, "gscore-synth", &options)
                .map_err(|_| "cannot create the synthesizer node".to_owned())?;
            let port = node
                .port()
                .map_err(|_| "the synthesizer node has no port".to_owned())?;
            let handler = {
                let shared = Rc::clone(&shared);
                Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
                    handle_message(&shared, event.data());
                })
            };
            port.set_onmessage(Some(handler.as_ref().unchecked_ref()));
            // The handler lives as long as the node; the browser keeps it.
            handler.forget();
            let destination = context.destination();
            node.connect_with_audio_node(&destination)
                .map_err(|_| "cannot connect the synthesizer to the speakers".to_owned())?;
            *shared.port.borrow_mut() = Some(port.clone());
            *shared.node.borrow_mut() = Some(node);
            // An AudioWorklet cannot fetch: compile the module here and send it first, so
            // the worklet can create the synthesizer before any queued command arrives.
            match load_worklet_module().await {
                Ok(module) => shared.post(module),
                Err(error) => {
                    shared.report(error);
                    return Ok(());
                }
            }
            for (message, transfer) in shared.queue.borrow_mut().drain(..) {
                if let Some(transfer) = transfer {
                    let _ = port.post_message_with_transferable(&message, transfer.as_ref());
                } else {
                    let _ = port.post_message(&message);
                }
            }
            Ok::<(), String>(())
        }
        .await;
        if let Err(error) = result {
            shared.report(error);
            return;
        }
        // Without a SoundFont there is no sound: the reason is reported on Play.
        if let Err(error) = fetch_soundfont(&shared).await {
            shared.report(error);
        }
    });
}

/// Fetches the worklet's wasm module and compiles it on this thread; the worklet gets the
/// compiled `WebAssembly.Module` (an AudioWorklet cannot fetch).
async fn load_worklet_module() -> Result<JsValue, String> {
    let window = web_sys::window().ok_or_else(|| "there is no browser window".to_owned())?;
    let fetched = JsFuture::from(window.fetch_with_str("worklet_synth_bg.wasm"))
        .await
        .map_err(|_| "cannot fetch the browser synthesizer".to_owned())?;
    let response: web_sys::Response = fetched.unchecked_into();
    if !response.ok() {
        return Err("the browser synthesizer module is missing from the site".to_owned());
    }
    let buffer = response
        .array_buffer()
        .map_err(|_| "cannot read the browser synthesizer".to_owned())?;
    let buffer = JsFuture::from(buffer)
        .await
        .map_err(|_| "cannot read the browser synthesizer".to_owned())?;
    let compiled = js_sys::WebAssembly::compile(&buffer);
    let module = JsFuture::from(compiled)
        .await
        .map_err(|_| "the browser synthesizer failed to compile".to_owned())?;
    let message = object("module");
    set(&message, "module", &module);
    Ok(message.into())
}

/// Fetches the site's SoundFont (with progress) and hands it to the worklet, which
/// answers `loaded`. The bytes are transferred, not copied: a structured clone would copy
/// megabytes on the UI thread.
async fn fetch_soundfont(shared: &Shared) -> Result<(), String> {
    let loaded = web_soundfont::download(|done, total| {
        shared.progress.set(Some((done, total)));
    })
    .await?;
    *shared.soundfont_name.borrow_mut() = Some(loaded.name.clone());
    let buffer = loaded.bytes.buffer();
    let message = object("soundfont");
    set(&message, "bytes", &buffer);
    shared.post_with_transfer(message.into(), Some(js_sys::Array::of1(&buffer)));
    Ok(())
}

/// Fetches `kit` unless that was done, and hands it to the worklet.
fn fetch_drum_kit(shared: &Rc<Shared>, kit: gscore_play::RecordedKit) {
    if shared.kits.borrow().contains(&kit) {
        return;
    }
    shared.kits.borrow_mut().push(kit);
    let shared = Rc::clone(shared);
    wasm_bindgen_futures::spawn_local(async move {
        match web_soundfont::download_drum_kit(kit.file_name()).await {
            Ok(bytes) => {
                let buffer = bytes.buffer();
                let message = object("drum-kit");
                set(&message, "kit", &JsValue::from_str(kit.id()));
                set(&message, "bytes", &buffer);
                shared.post_with_transfer(message.into(), Some(js_sys::Array::of1(&buffer)));
            }
            Err(error) => {
                log::warn!(target: "gscore_audio::drum_kit", "{}: {error}", kit.name());
                // Asked again (another track, another song), it is tried again.
                shared.kits.borrow_mut().retain(|asked| *asked != kit);
            }
        }
    });
}

fn handle_message(shared: &Shared, data: JsValue) {
    let Some(object) = data.dyn_ref::<js_sys::Object>() else {
        return;
    };
    let kind = get(object, "type").and_then(|value| value.as_string());
    match kind.as_deref() {
        Some("status") => {
            if let Some(position) = get(object, "position").and_then(|value| value.as_f64()) {
                let position = if position.is_finite() && position > 0.0 {
                    u64::try_from(position as u128).unwrap_or(u64::MAX)
                } else {
                    0
                };
                *shared.position.borrow_mut() = position;
                let number = |key: &str| {
                    get(object, key)
                        .and_then(|value| value.as_f64())
                        .filter(|value| value.is_finite() && *value >= 0.0)
                };
                if let (Some(time), Some(rate)) = (number("time"), number("rate")) {
                    let from = number("from")
                        .map_or(0, |from| u64::try_from(from as u128).unwrap_or(u64::MAX));
                    shared.clock.borrow_mut().report(Report {
                        position,
                        time,
                        rate,
                        from,
                    });
                }
            }
            if let Some(passes) = get(object, "passes").and_then(|value| value.as_f64()) {
                shared.passes.set(passes.max(0.0) as u64);
            }
            let state = get(object, "state").and_then(|value| value.as_f64());
            let state = match state {
                Some(1.0) => PlayState::Playing,
                Some(2.0) => PlayState::Paused,
                _ => PlayState::Stopped,
            };
            *shared.state.borrow_mut() = state;
            if shared
                .requested
                .get()
                .is_some_and(|(requested, _)| requested == state)
            {
                shared.requested.set(None);
            }
        }
        Some("preparing") => {
            if let Some(fraction) = get(object, "fraction")
                .and_then(|value| value.as_f64())
                .filter(|value| value.is_finite())
            {
                let step = get(object, "step")
                    .and_then(|value| value.as_string())
                    .unwrap_or_default();
                *shared.preparing.borrow_mut() = Some((fraction.clamp(0.0, 1.0) as f32, step));
            }
        }
        Some("drum-kit-error") => {
            if let Some(id) = get(object, "kit").and_then(|value| value.as_string())
                && let Some(kit) = gscore_play::RecordedKit::from_id(&id)
            {
                shared.kits.borrow_mut().retain(|asked| *asked != kit);
                let reason = get(object, "message")
                    .and_then(|value| value.as_string())
                    .unwrap_or_default();
                log::warn!(target: "gscore_audio::drum_kit", "{}: {reason}", kit.name());
            }
        }
        Some("drum-kit") => {
            // For the page's own checks (`cargo xtask web --smoke`).
            if let Some(kit) = get(object, "kit") {
                let _ = js_sys::Reflect::set(&js_sys::global(), &"guitarscoreDrumKit".into(), &kit);
            }
        }
        Some("loaded") => {
            shared.loading.set(false);
            if let Some((_, total)) = shared.progress.get() {
                shared.progress.set(Some((total, total)));
            }
        }
        Some("error") => {
            let message = get(object, "message")
                .and_then(|value| value.as_string())
                .unwrap_or_else(|| "the browser synthesizer failed".to_owned());
            shared.report(message);
        }
        _ => {}
    }
}

/// The page's clock, ms (`performance.now()`), or 0 without one.
fn performance_now() -> f64 {
    let global = js_sys::global();
    js_sys::Reflect::get(&global, &"performance".into())
        .ok()
        .and_then(|performance| {
            let now = js_sys::Reflect::get(&performance, &"now".into()).ok()?;
            let now = now.dyn_ref::<js_sys::Function>()?;
            now.call0(&performance).ok()?.as_f64()
        })
        .filter(|ms| ms.is_finite())
        .unwrap_or(0.0)
}

/// The audio context's time being heard now, seconds: from the output's own timestamp
/// (`getOutputTimestamp`, carried on to this moment) where the browser gives a usable one,
/// otherwise the context's time less its reported output latency.
fn heard_time(context: &AudioContext) -> f64 {
    let current = context.current_time();
    let field = |object: &JsValue, key: &str| {
        js_sys::Reflect::get(object, &key.into())
            .ok()
            .and_then(|value| value.as_f64())
            .filter(|value| value.is_finite())
    };
    let stamp = js_sys::Reflect::get(context, &"getOutputTimestamp".into())
        .ok()
        .and_then(|method| method.dyn_into::<js_sys::Function>().ok())
        .and_then(|method| method.call0(context).ok());
    if let Some(stamp) = stamp
        && let (Some(time), Some(at)) = (
            field(&stamp, "contextTime"),
            field(&stamp, "performanceTime"),
        )
        && time > 0.0
        && at > 0.0
    {
        let heard = time + (performance_now() - at) / 1000.0;
        // Never ahead of the rendering, nor implausibly far behind it.
        if heard <= current + 0.01 && heard >= current - MAX_LATENCY {
            return heard;
        }
    }
    let latency = field(context, "outputLatency")
        .filter(|latency| *latency > 0.0)
        .or_else(|| field(context, "baseLatency"))
        .unwrap_or(0.0)
        .clamp(0.0, MAX_LATENCY);
    current - latency
}

fn object(kind: &str) -> js_sys::Object {
    let object = js_sys::Object::new();
    set(&object, "type", &JsValue::from_str(kind));
    object
}

fn set(object: &js_sys::Object, key: &str, value: &JsValue) {
    let _ = js_sys::Reflect::set(object, &JsValue::from_str(key), value);
}

fn get(object: &js_sys::Object, key: &str) -> Option<JsValue> {
    js_sys::Reflect::get(object, &JsValue::from_str(key)).ok()
}

impl Drop for WebPlayer {
    /// A dropped player (a failed one is started afresh) closes its audio context:
    /// browsers allow only a few at a time.
    fn drop(&mut self) {
        if let Some(port) = self.shared.port.borrow_mut().take() {
            port.set_onmessage(None);
        }
        if let Some(node) = self.shared.node.borrow_mut().take() {
            let _ = node.disconnect();
        }
        let _ = self.context.close();
    }
}

impl Player for WebPlayer {
    fn load(&mut self, sequence: Arc<Sequence>) -> Result<(), PlayError> {
        self.load_sequence(sequence, false)
    }

    fn play(&mut self) -> Result<(), PlayError> {
        self.request(PlayState::Playing);
        // Allowed here: Play is a key press, the browser's gesture requirement.
        let context = self.context.clone();
        wasm_bindgen_futures::spawn_local(async move {
            if let Ok(promise) = context.resume() {
                let _ = JsFuture::from(promise).await;
            }
        });
        self.command("play", None)
    }

    fn pause(&mut self) -> Result<(), PlayError> {
        self.request(PlayState::Paused);
        self.command("pause", None)
    }

    fn stop(&mut self) -> Result<(), PlayError> {
        self.request(PlayState::Stopped);
        *self.shared.position.borrow_mut() = 0;
        self.command("stop", None)
    }

    fn seek(&mut self, tick: u64) -> Result<(), PlayError> {
        // Shown at once; the worklet's next report carries on from there.
        self.shared.clock.borrow_mut().forget();
        *self.shared.position.borrow_mut() = tick;
        self.command("seek", Some(tick as f64))
    }

    fn set_tempo_scale(&mut self, scale: f32) -> Result<(), PlayError> {
        self.command("tempo", Some(f64::from(scale)))
    }

    fn set_loop(&mut self, looped: Option<(u64, u64)>) -> Result<(), PlayError> {
        if let Some(error) = self.error() {
            return Err(PlayError::Device(error));
        }
        // An empty range plays on.
        let (start, end) = looped.unwrap_or_default();
        let message = object("loop");
        set(&message, "start", &JsValue::from_f64(start as f64));
        set(&message, "end", &JsValue::from_f64(end as f64));
        self.send(message.into());
        Ok(())
    }

    fn loop_passes(&self) -> u64 {
        self.shared.passes.get()
    }

    fn send_event(&mut self, event: MidiEvent) -> Result<(), PlayError> {
        let message = object("midi");
        for (name, byte) in ["status", "data1", "data2"].into_iter().zip(event.bytes()) {
            set(&message, name, &JsValue::from_f64(f64::from(byte)));
        }
        self.send(message.into());
        Ok(())
    }

    fn replace(&mut self, sequence: Arc<Sequence>) -> Result<(), PlayError> {
        self.load_sequence(sequence, true)
    }

    fn position(&self) -> u64 {
        *self.shared.position.borrow()
    }

    /// What is heard now: carried on from the worklet's last report to the context time
    /// the speakers play, so the cursor glides between reports and keeps behind the
    /// rendering by the output's latency (a Bluetooth headset's few hundred ms too).
    fn display_position(&self) -> u64 {
        if self.state() != PlayState::Playing {
            return self.position();
        }
        let heard = heard_time(&self.context);
        self.shared
            .clock
            .borrow()
            .now(heard)
            .unwrap_or_else(|| self.position())
    }

    fn state(&self) -> PlayState {
        if let Some((requested, at)) = self.shared.requested.get()
            && performance_now() - at < PENDING_AT_MOST
        {
            return requested;
        }
        *self.shared.state.borrow()
    }
}

/// The sound of the song, as [`crate::SynthPlayer`] takes it on the desktop: the same
/// calls, sent to the worklet's synthesizer as [`crate::SoundMessage`]s. A chain is
/// prepared there, on the audio thread (a browser gives the worklet no other).
impl WebPlayer {
    /// Makes the modelled strings of `kind` sound as `model`.
    pub fn set_string_model(
        &self,
        kind: gscore_play::StringKind,
        model: gscore_guitar::StringModel,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::StringModel(kind, model))
    }

    /// Gives `track` its own string model (`None`: its kind's again).
    pub fn set_track_model(
        &self,
        track: usize,
        model: Option<gscore_guitar::StringModel>,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::TrackModel(track, model))
    }

    /// Gives `track` the effect chain `spec` with `knobs`; an empty chain removes it.
    pub fn set_chain(
        &self,
        track: usize,
        spec: ChainSpec,
        knobs: ChainKnobs,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::Chain(track, spec, knobs))
    }

    /// New knob values for the effect chain of `track`.
    pub fn set_chain_settings(&self, track: usize, knobs: ChainKnobs) -> Result<(), PlayError> {
        self.sound(&SoundMessage::ChainSettings(track, knobs))
    }

    /// Gives the master the chain `spec` with `knobs`.
    pub fn set_master_chain(&self, spec: ChainSpec, knobs: ChainKnobs) -> Result<(), PlayError> {
        self.sound(&SoundMessage::MasterChain(spec, knobs))
    }

    /// New knob values for the master's chain.
    pub fn set_master_chain_settings(&self, knobs: ChainKnobs) -> Result<(), PlayError> {
        self.sound(&SoundMessage::MasterChainSettings(knobs))
    }

    /// Gives the recording the effects `spec` with `knobs`.
    pub fn set_recording_chain(&self, spec: ChainSpec, knobs: ChainKnobs) -> Result<(), PlayError> {
        self.sound(&SoundMessage::RecordingChain(spec, knobs))
    }

    /// New knob values for the recording's effects.
    pub fn set_recording_chain_settings(&self, knobs: ChainKnobs) -> Result<(), PlayError> {
        self.sound(&SoundMessage::RecordingChainSettings(knobs))
    }

    /// Gives `part` of the song's drum track `track` the chain `spec` with `knobs`.
    pub fn set_part_chain(
        &self,
        track: usize,
        part: usize,
        spec: ChainSpec,
        knobs: ChainKnobs,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::PartChain(track, part, spec, knobs))
    }

    /// New knob values for `part` of the song's drum track `track`.
    pub fn set_part_chain_settings(
        &self,
        track: usize,
        part: usize,
        knobs: ChainKnobs,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::PartChainSettings(track, part, knobs))
    }

    /// The mixing level of `part` of the song's drum track `track` (0-127, 127 unity).
    pub fn set_part_level(&self, track: usize, part: usize, level: u8) -> Result<(), PlayError> {
        self.sound(&SoundMessage::PartLevel(track, part, level))
    }

    /// The pan of `part` of the song's drum track `track` (0 left, 64 centre, 127 right).
    pub fn set_part_pan(&self, track: usize, part: usize, pan: u8) -> Result<(), PlayError> {
        self.sound(&SoundMessage::PartPan(track, part, pan))
    }

    /// Mutes or unmutes `part` of the song's drum track `track`.
    pub fn set_part_mute(&self, track: usize, part: usize, muted: bool) -> Result<(), PlayError> {
        self.sound(&SoundMessage::PartMute(track, part, muted))
    }

    /// Soloes or un-soloes `part` of the song's drum track `track`.
    pub fn set_part_solo(&self, track: usize, part: usize, soloed: bool) -> Result<(), PlayError> {
        self.sound(&SoundMessage::PartSolo(track, part, soloed))
    }

    /// Gives `bus` the chain `spec` with `knobs`, its level (0-127) and mute.
    pub fn set_bus(
        &self,
        bus: crate::Bus,
        spec: ChainSpec,
        knobs: ChainKnobs,
        level: u8,
        muted: bool,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::Bus(bus, spec, knobs, level, muted))
    }

    /// New knob values, level and mute for `bus`.
    pub fn set_bus_settings(
        &self,
        bus: crate::Bus,
        knobs: ChainKnobs,
        level: u8,
        muted: bool,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::BusSettings(bus, knobs, level, muted))
    }

    /// Plays `clip` along with the song (M27; `None`: no recording). Its samples are copied
    /// once into a buffer that moves to the worklet.
    pub fn set_recording(&self, clip: Option<&crate::Clip>) {
        let posted = object("recording");
        if let Some(clip) = clip {
            let samples = js_sys::Int16Array::from(&clip.samples()[..]);
            let buffer = samples.buffer();
            set(&posted, "rate", &JsValue::from(clip.sample_rate()));
            let channels = u32::try_from(clip.channels()).unwrap_or(0);
            set(&posted, "channels", &JsValue::from(channels));
            set(&posted, "samples", &buffer);
            self.shared
                .post_with_transfer(posted.into(), Some(js_sys::Array::of1(&buffer)));
        } else {
            self.send(posted.into());
        }
    }

    /// How the recording is heard: its level (0 to 1), how far into the piece it starts
    /// (microseconds), whether the song's tracks are silent meanwhile and how far it is
    /// transposed (semitones).
    pub fn set_recording_mix(&self, gain: f32, lead_micros: u64, tracks_silent: bool, pitch: f32) {
        let posted = object("recording-mix");
        set(&posted, "gain", &JsValue::from(gain));
        // Exact up to 2^53 µs (285 years).
        set(&posted, "lead", &JsValue::from(lead_micros as f64));
        set(&posted, "silent", &JsValue::from(tracks_silent));
        set(&posted, "pitch", &JsValue::from(pitch));
        self.send(posted.into());
    }

    /// The song's track `track` sends `value` (0-127) into the compressor bus.
    pub fn set_comp_send(&self, track: usize, value: u8) -> Result<(), PlayError> {
        self.sound(&SoundMessage::CompSend(track, value))
    }

    /// Sets the input trim of the song's track `track`, in dB, before its chain.
    pub fn set_trim(&self, track: usize, db: f32) -> Result<(), PlayError> {
        self.sound(&SoundMessage::Trim(track, db))
    }

    /// Gives the drum kit `track` its room (the engine builds the same short room the
    /// desktop's does; `spec` and `knobs` are ignored).
    pub fn set_track_room(
        &self,
        track: usize,
        spec: ChainSpec,
        knobs: ChainKnobs,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::DrumRoom(track, spec, knobs))
    }

    /// New knob values for the drum kit `track`'s room.
    pub fn set_track_room_settings(
        &self,
        track: usize,
        knobs: ChainKnobs,
    ) -> Result<(), PlayError> {
        self.sound(&SoundMessage::DrumRoomSettings(track, knobs))
    }

    /// The drum track `track` is played as `drums` says (`None`: by the SoundFont, as
    /// written). A recorded kit is fetched when a track first asks for it; until it is read
    /// the SoundFont plays.
    pub fn set_drum_kit(
        &self,
        track: usize,
        drums: Option<gscore_play::DrumPlaying>,
    ) -> Result<(), PlayError> {
        if let Some(kit) = drums.and_then(|drums| drums.kit) {
            fetch_drum_kit(&self.shared, kit);
        }
        self.sound(&SoundMessage::DrumKit(track, drums))
    }

    /// The drum kit `track`'s own send into its room (0-127).
    pub fn set_track_room_send(&self, track: usize, value: u8) -> Result<(), PlayError> {
        self.sound(&SoundMessage::TrackRoomSend(track, value))
    }

    /// A drum part's send into its kit's room (0-127).
    pub fn set_part_room(&self, track: usize, part: usize, value: u8) -> Result<(), PlayError> {
        self.sound(&SoundMessage::PartRoom(track, part, value))
    }
}
