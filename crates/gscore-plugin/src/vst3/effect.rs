//! A VST3 plugin used as an effect: its main-thread side ([`Effect`]: component,
//! controller, parameters, settings, buses, activation) and its audio side ([`Processor`]:
//! stereo sound in, stereo sound out).
//!
//! UNSAFE EXCEPTION (docs/milestones/m24-design-plugin-hosting.md): every call into the plugin is a
//! COM call.
//!
//! Threads: an [`Effect`] stays on the thread that made it (the plugin's main thread); the
//! [`Processor`] goes to the audio thread and comes back to [`Effect::deactivate`].

#![allow(unsafe_code)]
// The bindings' enum constants are `u32` on Linux and macOS but `i32` on Windows, so the
// casts to the fields' `int32` are needed on two platforms and redundant on the third.
#![allow(clippy::unnecessary_cast)]

use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use vst3::Steinberg::Vst::{
    AudioBusBuffers, AudioBusBuffers__type0,
    BusDirections_::{kInput, kOutput},
    BusInfo,
    ControllerNumbers_::kPitchBend,
    IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler, IComponentTrait,
    IConnectionPoint, IConnectionPointTrait, IEditController, IEditControllerTrait, IEventList,
    IEventListTrait, IMidiMapping, IMidiMappingTrait, INoteExpressionController,
    INoteExpressionControllerTrait, IParamValueQueue, IParamValueQueueTrait, IParameterChanges,
    IParameterChangesTrait,
    MediaTypes_::{kAudio, kEvent},
    NoteExpressionTypeInfo, ParamID, ParamValue, ParameterInfo,
    ParameterInfo_::ParameterFlags_::{kIsHidden, kIsReadOnly},
    ProcessContext,
    ProcessContext_::StatesAndFlags_::{
        kBarPositionValid, kPlaying, kProjectTimeMusicValid, kTempoValid, kTimeSigValid,
    },
    ProcessData,
    ProcessModes_::{kOffline, kRealtime},
    ProcessSetup, SpeakerArr, String128,
    SymbolicSampleSizes_::kSample32,
};
use vst3::Steinberg::{IPluginBaseTrait, TUID, kInvalidArgument, kResultFalse, kResultOk, tresult};
use vst3::{Class, ComPtr, ComWrapper, Interface};

use crate::log::plog;

// SAFETY: the processor is used by one thread at a time: the host moves it to the audio
// thread and takes it back for deactivation. Its raw channel pointers point into its own
// buffers, which move with it; nothing else ever touches them.
unsafe impl Send for Processor {}

use crate::PluginError;
use crate::effect::{AudioConfig, Param, Requests};
use crate::{MAX_NOTES, Note, NoteKind, Transport};
use vst3::Steinberg::Vst::NoteExpressionTypeIDs_::kTuningTypeID;

use super::host::{Handler, HostApp, Shared, host_context};
use super::module::{Class as ModuleClass, Module};
use super::stream::MemoryStream;
use super::{MAX_PENDING, Pending, ok, samples_i32, w_string, zeroed};

/// A hostile plugin cannot make us allocate buffers without bounds.
const MAX_BUSES: i32 = 128;
const MAX_CHANNELS: i32 = 32;
/// The most parameters listed (a broken controller cannot run away).
const MAX_PARAMS: i32 = 4096;
/// The tag of GuitarScore's VST3 settings blobs (component state, then controller state).
const STATE_MAGIC: &[u8; 4] = b"GV3\0";

/// A plugin made from a VST3 library, used as an effect. Drop it on the thread that made it.
pub(crate) struct Effect {
    pub(super) id: String,
    pub(super) component: ComPtr<IComponent>,
    pub(super) processor: Option<ComPtr<IAudioProcessor>>,
    pub(super) controller: ComPtr<IEditController>,
    /// The handler the controller reports edits and restarts to.
    _handler: ComPtr<IComponentHandler>,
    /// The context it was initialized with (the plugin may keep a reference).
    _host: ComWrapper<HostApp>,
    pub(super) shared: Arc<Shared>,
    /// The controller is an object of its own (terminate it apart from the component).
    separate: bool,
    buses: Buses,
    /// Played by notes: no audio input needed, the event input bus is used.
    instrument: bool,
    /// An instrument without the tuning note expression: the parameter its pitch wheel is
    /// mapped to (its bends go there), if it has one.
    bend_param: Option<ParamID>,
    pub(super) sample_rate: f64,
    pub(super) max_frames: u32,
    #[cfg(any(unix, windows))]
    pub(super) editor: Option<super::Editor>,
    /// Keeps the library loaded while this plugin exists. Last: the library is unloaded
    /// only after every object made from it is gone.
    _module: Module,
}

impl fmt::Debug for Effect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Effect")
            .field("id", &self.id)
            .field("buses", &self.buses)
            .finish_non_exhaustive()
    }
}

/// The channels of each audio bus; only the main one is activated.
#[derive(Debug, Clone, Default)]
struct Buses {
    inputs: Vec<u32>,
    outputs: Vec<u32>,
}

impl Buses {
    fn usable(&self, instrument: bool) -> bool {
        (instrument || self.inputs.first().is_some_and(|&channels| channels > 0))
            && self.outputs.first().is_some_and(|&channels| channels > 0)
    }
}

/// Why a plugin's buses do not fit.
fn unusable(instrument: bool) -> String {
    if instrument {
        "it has no audio output to play a track with".into()
    } else {
        "it has no audio input and output to put in a sound chain".into()
    }
}

impl Effect {
    /// Makes the plugin `id` of `module`. Fails for a plugin without an audio input and
    /// output (an instrument, an analyzer).
    pub(crate) fn new(module: &Module, id: &str) -> Result<Self, PluginError> {
        Self::make(module, id, false)
    }

    /// Makes the plugin `id` of `module` an instrument: notes in through its event bus,
    /// sound out. Fails for a plugin without an audio output.
    pub(crate) fn new_instrument(module: &Module, id: &str) -> Result<Self, PluginError> {
        Self::make(module, id, true)
    }

    fn make(module: &Module, id: &str, instrument: bool) -> Result<Self, PluginError> {
        let start = |reason: String| PluginError::Start {
            id: id.to_owned(),
            reason,
        };
        let class = module
            .class(id)
            .ok_or_else(|| PluginError::NotFound(id.to_owned()))?;
        // The factory has the host before it makes anything (as established hosts do): a
        // plugin may ask it for the host while its component is being made.
        let (host, context) = host_context();
        module.set_host_context(context);
        plog!("vst3 make '{id}': host context set; creating the component");
        let component = component(module, &class).map_err(|why| {
            plog!("vst3 make: no component: {why}");
            start(why)
        })?;
        plog!("vst3 make: component made; initialize");
        // SAFETY: the component is a live VST3 object and `context` points at the host
        // application object kept in `host` (which lives as long as the effect).
        let initialized = unsafe { component.initialize(context) };
        plog!("vst3 make: component initialize -> {initialized}");
        if !ok(initialized) {
            // SAFETY: the component was made; releasing it before initialization completed
            // is what the interface allows.
            unsafe {
                let _ = component.terminate();
            }
            return Err(start("it refused to initialize".into()));
        }
        let shared = Arc::new(Shared::default());
        let handler = ComWrapper::new(Handler {
            shared: Arc::clone(&shared),
        });
        let Some(handler_ptr) = handler.to_com_ptr::<IComponentHandler>() else {
            return Err(start(
                "the host's component handler could not be made".into(),
            ));
        };
        let (controller, separate) = controller_for(module, &component).map_err(|why| {
            plog!("vst3 make: no controller: {why}");
            start(why)
        })?;
        plog!("vst3 make: controller found (separate {separate})");
        if separate {
            // SAFETY: the controller is a live VST3 object and `context` is the host
            // application object, still alive.
            let initialized = unsafe { controller.initialize(context) };
            plog!("vst3 make: controller initialize -> {initialized}");
            if !ok(initialized) {
                // SAFETY: the controller was made; release it.
                unsafe {
                    let _ = controller.terminate();
                }
                return Err(start("its controller refused to initialize".into()));
            }
        }
        // SAFETY: the controller is live and `handler_ptr` is a live handler; the
        // controller may keep a reference of it.
        let handled = unsafe { controller.setComponentHandler(handler_ptr.as_ptr()) };
        plog!("vst3 make: setComponentHandler -> {handled}");
        if !ok(handled) {
            return Err(start(
                "it would not take the host's component handler".into(),
            ));
        }
        if separate {
            // The two halves connected first, then the controller told the component's
            // settings: the SDK's own host and established hosts do it in this order, and a
            // plugin whose halves talk while the settings are set needs the connection
            // (EZdrummer 3 crashed starting, the other way round, 2026-12-02).
            connect(&component, &controller);
            plog!("vst3 make: connected");
            match component_state(&component) {
                Ok(state) => {
                    plog!("vst3 make: component state {} bytes", state.len());
                    if let Some(stream) = MemoryStream::reading(&state).to_com() {
                        // SAFETY: `stream` is a live memory stream, and the controller is live.
                        let synced = unsafe { controller.setComponentState(stream.as_ptr()) };
                        plog!("vst3 make: controller setComponentState -> {synced}");
                    }
                }
                Err(why) => plog!("vst3 make: no component state: {why}"),
            }
        }
        let Some(processor) = component.cast::<IAudioProcessor>() else {
            return Err(PluginError::Unsupported {
                id: id.to_owned(),
                reason: "it has no audio processing".into(),
            });
        };
        let buses = read_buses(&component);
        plog!(
            "vst3 made '{id}': '{}' by '{}', version '{}', features {:?}; instrument \
             {instrument}, separate controller {separate}",
            class.info.name,
            class.info.vendor,
            class.info.version,
            class.info.features
        );
        log_buses(&component, "made");
        log_interfaces(&component, &controller);
        if !buses.usable(instrument) {
            return Err(PluginError::Unsupported {
                id: id.to_owned(),
                reason: unusable(instrument),
            });
        }
        let bend_param = if instrument {
            pitch_wheel_fallback(&controller)
        } else {
            None
        };
        Ok(Self {
            id: id.to_owned(),
            component,
            processor: Some(processor),
            controller,
            _handler: handler_ptr,
            _host: host,
            shared,
            separate,
            buses,
            instrument,
            bend_param,
            sample_rate: 48_000.0,
            max_frames: 64,
            #[cfg(any(unix, windows))]
            editor: None,
            _module: module.clone(),
        })
    }

    /// Starts the plugin for `config`; its sound runs through the [`Processor`] returned.
    pub(crate) fn activate(&mut self, config: AudioConfig) -> Result<Processor, PluginError> {
        let fail = |reason: String| PluginError::Start {
            id: self.id.clone(),
            reason,
        };
        self.sample_rate = f64::from(config.sample_rate.max(1));
        self.max_frames = config.max_frames.clamp(1, 1 << 16);
        // Stereo on the main buses; a plugin that insists on mono keeps it (the processor
        // mixes what it is given into the channels the bus really has).
        let Some(processor) = self.processor.as_ref() else {
            return Err(fail("its audio processing is gone".into()));
        };
        // One arrangement for every bus the plugin has, as VST3 asks: stereo on the main
        // one, the plugin's own on the others (side chains, a drum sampler's outputs per
        // microphone). Only the main ones were given: EZdrummer 3, with many outputs,
        // crashed starting (2026-12-01, an access violation: it read past them).
        let buses = read_buses(&self.component);
        // The buses switched on first, then their arrangements asked for, as established
        // hosts do (the plugin is not active yet, as JUCE plugins need).
        activate_main(&self.component, &buses).map_err(fail)?;
        if self.instrument {
            activate_event_buses(&self.component);
        }
        let mut inputs = arrangements(processor, kInput as i32, buses.inputs.len());
        let mut outputs = arrangements(processor, kOutput as i32, buses.outputs.len());
        plog!(
            "vst3 activate '{}': {} Hz, {} frames; arrangements asked: in {inputs:x?}, out \
             {outputs:x?}",
            self.id,
            config.sample_rate,
            self.max_frames
        );
        // SAFETY: the arrays have exactly the length passed (an empty one is not read), and
        // the processor is live.
        let arranged = unsafe {
            processor.setBusArrangements(
                inputs.as_mut_ptr(),
                i32::try_from(inputs.len()).unwrap_or(0),
                outputs.as_mut_ptr(),
                i32::try_from(outputs.len()).unwrap_or(0),
            )
        };
        plog!("vst3 setBusArrangements -> {arranged}");
        if crate::log::enabled() {
            for (direction, side, count) in [
                (kInput as i32, "in", buses.inputs.len()),
                (kOutput as i32, "out", buses.outputs.len()),
            ] {
                for index in 0..count {
                    let mut arrangement: u64 = 0;
                    let index = i32::try_from(index).unwrap_or(i32::MAX);
                    // SAFETY: `arrangement` is writable, and the processor is live.
                    let result =
                        unsafe { processor.getBusArrangement(direction, index, &mut arrangement) };
                    plog!("vst3 {side} bus {index} arrangement now {arrangement:#x} ({result})");
                }
            }
        }
        self.buses = read_buses(&self.component);
        log_buses(&self.component, "arranged");
        if !self.buses.usable(self.instrument) {
            return Err(PluginError::Unsupported {
                id: self.id.clone(),
                reason: unusable(self.instrument),
            });
        }
        let mut setup = ProcessSetup {
            processMode: kRealtime as i32,
            symbolicSampleSize: kSample32 as i32,
            maxSamplesPerBlock: samples_i32(self.max_frames as usize),
            sampleRate: self.sample_rate,
        };
        // SAFETY: `setup` is a valid setup struct and the processor is live.
        let set_up = unsafe { processor.setupProcessing(&mut setup) };
        plog!("vst3 setupProcessing -> {set_up}");
        if !ok(set_up) {
            deactivate(&self.component);
            return Err(fail("it refused the sound setup".into()));
        }
        // SAFETY: activation follows a successful setup.
        let activated = unsafe { self.component.setActive(1) };
        plog!("vst3 setActive(1) -> {activated}");
        if !ok(activated) {
            return Err(fail("it refused to become active".into()));
        }
        // SAFETY: the processor is active; processing may start.
        let processing = unsafe { processor.setProcessing(1) };
        plog!("vst3 setProcessing(1) -> {processing}");
        self.shared.restart.store(false, Ordering::Release);
        self.shared.latency_changed.store(false, Ordering::Release);
        Ok(self.make_processor(ComPtr::clone(processor)))
    }

    fn make_processor(&self, audio: ComPtr<IAudioProcessor>) -> Processor {
        let mut processor = self.make_processor_inner(audio);
        processor.bend_param = self.bend_param;
        processor
    }

    fn make_processor_inner(&self, audio: ComPtr<IAudioProcessor>) -> Processor {
        let frames = self.max_frames as usize;
        let buffers = |channels: &[u32]| -> Vec<Vec<Vec<f32>>> {
            channels
                .iter()
                .map(|&channels| (0..channels).map(|_| vec![0.0; frames]).collect())
                .collect()
        };
        let inputs = buffers(&self.buses.inputs);
        let outputs = buffers(&self.buses.outputs);
        Processor::new(
            audio,
            ComPtr::clone(&self.component),
            inputs,
            outputs,
            frames,
            self.sample_rate,
            Arc::clone(&self.shared),
        )
    }

    /// Stops the plugin: `processor` must be the one [`Self::activate`] returned.
    pub(crate) fn deactivate(&mut self, processor: Processor) {
        processor.stop();
        deactivate(&self.component);
    }

    /// The plugin's parameters. Values are VST3's normalized 0 to 1.
    pub(crate) fn params(&mut self) -> Vec<Param> {
        // SAFETY: the controller is live; each call only reads one parameter's info.
        let count = unsafe { self.controller.getParameterCount() }.clamp(0, MAX_PARAMS);
        let mut params = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
        for index in 0..count {
            let mut info: ParameterInfo = zeroed();
            // SAFETY: `info` is a writable `ParameterInfo`.
            if !ok(unsafe { self.controller.getParameterInfo(index, &mut info) }) {
                continue;
            }
            let default = if info.defaultNormalizedValue.is_finite() {
                info.defaultNormalizedValue.clamp(0.0, 1.0)
            } else {
                0.0
            };
            params.push(Param {
                id: info.id,
                name: w_string(&info.title),
                module: String::new(),
                min: 0.0,
                max: 1.0,
                default,
                stepped: info.stepCount > 0,
                hidden: info.flags & kIsHidden != 0,
                read_only: info.flags & kIsReadOnly != 0,
            });
        }
        params
    }

    /// A parameter's current value (normalized).
    pub(crate) fn value(&mut self, id: u32) -> Option<f64> {
        // SAFETY: the controller is live; the call only reads the value.
        let value = unsafe { self.controller.getParamNormalized(id) };
        value.is_finite().then(|| value.clamp(0.0, 1.0))
    }

    /// The plugin's own text for `value` of parameter `id` ("-6.0 dB").
    pub(crate) fn value_text(&mut self, id: u32, value: f64) -> Option<String> {
        let value = if value.is_finite() {
            value.clamp(0.0, 1.0)
        } else {
            return None;
        };
        let mut text: String128 = [0; 128];
        // SAFETY: `text` is a writable `String128`, and the controller is live.
        if !ok(unsafe { self.controller.getParamStringByValue(id, value, &mut text) }) {
            return None;
        }
        Some(w_string(&text))
    }

    /// The plugin's settings, tagged for VST3: its component state, then its controller
    /// state. A CLAP blob is never valid here, and an old CLAP blob is unchanged.
    pub(crate) fn save_state(&mut self) -> Result<Vec<u8>, PluginError> {
        let fail = |reason: String| PluginError::State {
            action: "saved",
            reason,
        };
        let component = component_state(&self.component).map_err(fail)?;
        let controller = controller_state(&self.controller).unwrap_or_default();
        if component.len().saturating_add(controller.len()) > super::MAX_STATE {
            return Err(fail("the settings are too large".into()));
        }
        let mut blob = Vec::with_capacity(
            component
                .len()
                .saturating_add(controller.len())
                .saturating_add(8),
        );
        blob.extend_from_slice(STATE_MAGIC);
        blob.extend_from_slice(
            &u32::try_from(component.len())
                .unwrap_or(u32::MAX)
                .to_le_bytes(),
        );
        blob.extend_from_slice(&component);
        blob.extend_from_slice(&controller);
        self.shared.dirty.store(false, Ordering::Release);
        Ok(blob)
    }

    /// Gives the plugin back settings that [`Self::save_state`] made.
    pub(crate) fn load_state(&mut self, blob: &[u8]) -> Result<(), PluginError> {
        let fail = |reason: String| PluginError::State {
            action: "loaded",
            reason,
        };
        if blob.get(..4) != Some(STATE_MAGIC) {
            return Err(fail("these settings are not VST3 settings".into()));
        }
        let Some(length) = blob
            .get(4..8)
            .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
            .map(u32::from_le_bytes)
        else {
            return Err(fail("the settings are damaged".into()));
        };
        let length = usize::try_from(length).unwrap_or(usize::MAX);
        if length > super::MAX_STATE || blob.len() < 8usize.saturating_add(length) {
            return Err(fail("the settings are damaged".into()));
        }
        let component = blob
            .get(8..8usize.saturating_add(length))
            .unwrap_or_default();
        let controller = blob
            .get(8usize.saturating_add(length)..)
            .unwrap_or_default();
        if let Some(stream) = MemoryStream::reading(component).to_com() {
            // SAFETY: `stream` is a live memory stream and the component is live.
            if !ok(unsafe { self.component.setState(stream.as_ptr()) }) {
                return Err(fail("the plugin refused its settings".into()));
            }
        }
        if let Some(stream) = MemoryStream::reading(component).to_com() {
            // SAFETY: as above, for the controller's copy of the component state.
            let _ = unsafe { self.controller.setComponentState(stream.as_ptr()) };
        }
        if !controller.is_empty()
            && let Some(stream) = MemoryStream::reading(controller).to_com()
        {
            // SAFETY: `stream` is a live memory stream and the controller is live.
            if !ok(unsafe { self.controller.setState(stream.as_ptr()) }) {
                return Err(fail("its controller refused its settings".into()));
            }
        }
        self.shared.dirty.store(false, Ordering::Release);
        Ok(())
    }

    /// How many frames late the plugin's sound comes out (to be made up for).
    pub(crate) fn latency(&mut self) -> u32 {
        self.shared.latency_changed.store(false, Ordering::Release);
        // SAFETY: the processor is live; the call only reads the latency.
        self.processor
            .as_ref()
            .map(|processor| unsafe { processor.getLatencySamples() })
            .unwrap_or(0)
    }

    /// Handles what the plugin asked for since the last call. VST3 reports through callbacks
    /// that already set the flags, so this only reads them.
    pub(crate) fn idle(&mut self) -> Requests {
        Requests {
            restart: self.shared.restart.load(Ordering::Acquire),
            changed: self.shared.dirty.load(Ordering::Acquire),
            params_changed: self.shared.params_changed.swap(false, Ordering::AcqRel),
            latency_changed: self.shared.latency_changed.load(Ordering::Acquire),
            log: Vec::new(),
        }
    }

    /// Closes the editor if it is open (called on drop and by the host).
    fn close_editor_if_open(&mut self) {
        #[cfg(any(unix, windows))]
        if let Some(editor) = self.editor.take() {
            editor.close();
        }
    }
}

impl Drop for Effect {
    fn drop(&mut self) {
        self.close_editor_if_open();
        // The plugin's audio processor must be gone before its component terminates
        // (a plugin checks the refcount and warns otherwise).
        self.processor.take();
        deactivate(&self.component);
        if self.separate {
            disconnect(&self.component, &self.controller);
        }
        // SAFETY: the component was initialized; terminate releases what it made.
        unsafe {
            let _ = self.component.terminate();
        }
        if self.separate {
            // SAFETY: a separate controller was initialized above; terminate it.
            unsafe {
                let _ = self.controller.terminate();
            }
        }
    }
}

/// The plugins component object of `class`.
fn component(module: &Module, class: &ModuleClass) -> Result<ComPtr<IComponent>, String> {
    let raw = module.create(class, &IComponent::IID)?;
    // SAFETY: `create` returned a non-null `IComponent` with one reference for us.
    unsafe { ComPtr::from_raw(raw as *mut IComponent) }
        .ok_or_else(|| "the factory returned no component".to_owned())
}

/// The controller: a separate object the component names, or the component itself.
fn controller_for(
    module: &Module,
    component: &ComPtr<IComponent>,
) -> Result<(ComPtr<IEditController>, bool), String> {
    let mut cid: TUID = [0; 16];
    // SAFETY: `cid` is a writable TUID, as the interface requires.
    let result = unsafe { component.getControllerClassId(&mut cid) };
    if ok(result) && cid.iter().any(|&byte| byte != 0) {
        let raw = module.create_by_cid(&cid, &IEditController::IID)?;
        // SAFETY: the factory returned a non-null `IEditController` with one reference.
        let controller = unsafe { ComPtr::from_raw(raw as *mut IEditController) }
            .ok_or_else(|| "the factory returned no controller".to_owned())?;
        return Ok((controller, true));
    }
    let controller = component
        .cast::<IEditController>()
        .ok_or_else(|| "it has no edit controller".to_owned())?;
    Ok((controller, false))
}

/// Connects a component and its separate controller (their `IConnectionPoint`s), both ways
/// as VST3 asks of a host: a JUCE plugin's controller (Surge XT) sets its parameters up
/// only when it is connected to its component itself, and listed none before (2026-11-29).
fn connect(component: &ComPtr<IComponent>, controller: &ComPtr<IEditController>) {
    let (Some(component_point), Some(controller_point)) = (
        component.cast::<IConnectionPoint>(),
        controller.cast::<IConnectionPoint>(),
    ) else {
        return;
    };
    // SAFETY: both objects are live and their connection points are interfaces of them.
    unsafe {
        let _ = component_point.connect(controller_point.as_ptr());
        let _ = controller_point.connect(component_point.as_ptr());
    }
}

/// Undoes [`connect`] before the two are terminated.
fn disconnect(component: &ComPtr<IComponent>, controller: &ComPtr<IEditController>) {
    let (Some(component_point), Some(controller_point)) = (
        component.cast::<IConnectionPoint>(),
        controller.cast::<IConnectionPoint>(),
    ) else {
        return;
    };
    // SAFETY: both objects are live; each was connected to the other in `connect`.
    unsafe {
        let _ = component_point.disconnect(controller_point.as_ptr());
        let _ = controller_point.disconnect(component_point.as_ptr());
    }
}

/// The component's state bytes.
fn component_state(component: &ComPtr<IComponent>) -> Result<Vec<u8>, String> {
    let stream = MemoryStream::empty();
    let pointer = stream
        .to_com()
        .ok_or_else(|| "the state stream could not be made".to_owned())?;
    // SAFETY: `pointer` is a live `IBStream`, and the component is live.
    if !ok(unsafe { component.getState(pointer.as_ptr()) }) {
        return Err("the plugin could not save its settings".into());
    }
    Ok(stream.bytes())
}

/// The controller's own state bytes (empty when it keeps none).
fn controller_state(controller: &ComPtr<IEditController>) -> Result<Vec<u8>, String> {
    let stream = MemoryStream::empty();
    let pointer = stream
        .to_com()
        .ok_or_else(|| "the state stream could not be made".to_owned())?;
    // SAFETY: `pointer` is a live `IBStream`, and the controller is live.
    if !ok(unsafe { controller.getState(pointer.as_ptr()) }) {
        return Ok(Vec::new());
    }
    Ok(stream.bytes())
}

/// The arrangement to ask for on each of `count` buses of `direction`: stereo on the
/// first (the main bus), the plugin's current one on the others (stereo if it says none).
fn arrangements(processor: &ComPtr<IAudioProcessor>, direction: i32, count: usize) -> Vec<u64> {
    (0..count)
        .map(|index| {
            if index == 0 {
                return SpeakerArr::kStereo;
            }
            let mut arrangement: u64 = 0;
            let index = i32::try_from(index).unwrap_or(i32::MAX);
            // SAFETY: `arrangement` is writable, and the processor is live.
            let result = unsafe { processor.getBusArrangement(direction, index, &mut arrangement) };
            if ok(result) {
                arrangement
            } else {
                SpeakerArr::kStereo
            }
        })
        .collect()
}

/// Writes to the host log which of VST3's optional interfaces the plugin offers, what its
/// processor says of itself and how many parameters, units and program lists it has: what
/// a plugin that misbehaves on another machine needs (one log, not many rounds).
fn log_interfaces(component: &ComPtr<IComponent>, controller: &ComPtr<IEditController>) {
    use vst3::Steinberg::Vst::{
        IAudioPresentationLatency, IAutomationState, IEditController2, IKeyswitchController,
        IMidiLearn, IPrefetchableSupport, IProcessContextRequirements,
        IProcessContextRequirementsTrait, IProgramListData, IUnitInfo, IUnitInfoTrait,
        IXmlRepresentationController,
    };
    if !crate::log::enabled() {
        return;
    }
    let component_has = [
        (
            "IConnectionPoint",
            component.cast::<IConnectionPoint>().is_some(),
        ),
        (
            "IAudioPresentationLatency",
            component.cast::<IAudioPresentationLatency>().is_some(),
        ),
        (
            "IProcessContextRequirements",
            component.cast::<IProcessContextRequirements>().is_some(),
        ),
        (
            "IPrefetchableSupport",
            component.cast::<IPrefetchableSupport>().is_some(),
        ),
        (
            "IProgramListData",
            component.cast::<IProgramListData>().is_some(),
        ),
        (
            "IEditController (same object)",
            component.cast::<IEditController>().is_some(),
        ),
    ];
    let controller_has = [
        (
            "IConnectionPoint",
            controller.cast::<IConnectionPoint>().is_some(),
        ),
        (
            "IEditController2",
            controller.cast::<IEditController2>().is_some(),
        ),
        ("IMidiMapping", controller.cast::<IMidiMapping>().is_some()),
        ("IMidiLearn", controller.cast::<IMidiLearn>().is_some()),
        (
            "INoteExpressionController",
            controller.cast::<INoteExpressionController>().is_some(),
        ),
        (
            "IKeyswitchController",
            controller.cast::<IKeyswitchController>().is_some(),
        ),
        ("IUnitInfo", controller.cast::<IUnitInfo>().is_some()),
        (
            "IAutomationState",
            controller.cast::<IAutomationState>().is_some(),
        ),
        (
            "IXmlRepresentationController",
            controller.cast::<IXmlRepresentationController>().is_some(),
        ),
    ];
    let names = |list: &[(&str, bool)]| {
        list.iter()
            .filter(|(_, has)| *has)
            .map(|(name, _)| *name)
            .collect::<Vec<_>>()
            .join(", ")
    };
    plog!("vst3 component offers: {}", names(&component_has));
    plog!("vst3 controller offers: {}", names(&controller_has));
    if let Some(processor) = component.cast::<IAudioProcessor>() {
        use vst3::Steinberg::Vst::SymbolicSampleSizes_::kSample64;
        // SAFETY: the processor is live; these calls only ask.
        let (f32_ok, f64_ok, latency, tail) = unsafe {
            (
                processor.canProcessSampleSize(kSample32 as i32),
                processor.canProcessSampleSize(kSample64 as i32),
                processor.getLatencySamples(),
                processor.getTailSamples(),
            )
        };
        plog!("vst3 processor: 32-bit {f32_ok}, 64-bit {f64_ok}, latency {latency}, tail {tail}");
    }
    if let Some(requirements) = component.cast::<IProcessContextRequirements>() {
        // SAFETY: the component is live; the call only asks.
        let flags = unsafe { requirements.getProcessContextRequirements() };
        plog!("vst3 process context needed: {flags:#x}");
    }
    // SAFETY: the controller is live; these calls only count.
    let params = unsafe { controller.getParameterCount() };
    let (units, lists) = controller.cast::<IUnitInfo>().map_or((0, 0), |units| {
        // SAFETY: the controller is live; these calls only count.
        unsafe { (units.getUnitCount(), units.getProgramListCount()) }
    });
    plog!("vst3 controller: {params} parameters, {units} units, {lists} program lists");
}

/// Writes every bus of the plugin to the host log: audio and event, both sides.
fn log_buses(component: &ComPtr<IComponent>, when: &str) {
    if !crate::log::enabled() {
        return;
    }
    for (media, media_name) in [(kAudio as i32, "audio"), (kEvent as i32, "event")] {
        for (direction, side) in [(kInput as i32, "in"), (kOutput as i32, "out")] {
            // SAFETY: the component is live; `getBusCount` only reads.
            let count = unsafe { component.getBusCount(media, direction) };
            for index in 0..count.clamp(0, MAX_BUSES) {
                let mut info: BusInfo = zeroed();
                // SAFETY: `info` is a writable `BusInfo`.
                let result = unsafe { component.getBusInfo(media, direction, index, &mut info) };
                plog!(
                    "vst3 {when}: {media_name} {side} bus {index}/{count}: result {result}, \
                     {} channels, type {}, flags {:#x}, '{}'",
                    info.channelCount,
                    info.busType,
                    info.flags,
                    w_string(&info.name)
                );
            }
            if count == 0 {
                plog!("vst3 {when}: no {media_name} {side} bus");
            }
        }
    }
}

/// Reads the channel counts of both bus sides.
fn read_buses(component: &ComPtr<IComponent>) -> Buses {
    let side = |direction: i32| -> Vec<u32> {
        // SAFETY: the component is live; `getBusCount` only reads.
        let count = unsafe { component.getBusCount(kAudio as i32, direction) }.clamp(0, MAX_BUSES);
        let mut channels = Vec::with_capacity(usize::try_from(count).unwrap_or(0));
        for index in 0..count {
            let mut info: BusInfo = zeroed();
            // SAFETY: `info` is a writable `BusInfo`.
            let result =
                unsafe { component.getBusInfo(kAudio as i32, direction, index, &mut info) };
            channels.push(if ok(result) {
                u32::try_from(info.channelCount.clamp(0, MAX_CHANNELS)).unwrap_or(0)
            } else {
                0
            });
        }
        channels
    };
    Buses {
        inputs: side(kInput as i32),
        outputs: side(kOutput as i32),
    }
}

/// Activates the main bus of each side and deactivates the rest (side chains, auxiliary
/// buses whose sound GuitarScore does not route).
fn activate_main(component: &ComPtr<IComponent>, buses: &Buses) -> Result<(), String> {
    let activate = |direction: i32, channels: &[u32]| -> Result<(), String> {
        for (index, &count) in channels.iter().enumerate() {
            let active = u8::from(index == 0 && count > 0);
            // SAFETY: the component is live; the bus index is one it reported.
            let result = unsafe {
                component.activateBus(
                    kAudio as i32,
                    direction,
                    i32::try_from(index).unwrap_or(i32::MAX),
                    active,
                )
            };
            if !ok(result) {
                return Err(format!("it refused bus {index}"));
            }
        }
        Ok(())
    };
    activate(kInput as i32, &buses.inputs)?;
    activate(kOutput as i32, &buses.outputs)?;
    Ok(())
}

/// Activates every event bus, in and out (an instrument takes its notes on the first input;
/// a drum sampler may send MIDI out), as established hosts do.
fn activate_event_buses(component: &ComPtr<IComponent>) {
    for direction in [kInput as i32, kOutput as i32] {
        // SAFETY: the component is live; `getBusCount` only reads.
        let count = unsafe { component.getBusCount(kEvent as i32, direction) }.clamp(0, MAX_BUSES);
        for index in 0..count {
            // SAFETY: the component is live; the bus index is one it reported.
            let _ = unsafe { component.activateBus(kEvent as i32, direction, index, 1) };
        }
    }
}

/// Deactivates the component (idempotent).
fn deactivate(component: &ComPtr<IComponent>) {
    // SAFETY: the component is live; deactivating an inactive component is allowed.
    unsafe {
        let _ = component.setActive(0);
    }
}

/// A running plugin: preallocated bus buffers, parameter changes and process data.
pub(crate) struct Processor {
    audio: ComPtr<IAudioProcessor>,
    /// Keeps the component (the object the processor belongs to) alive while playing.
    _component: ComPtr<IComponent>,
    inputs: Vec<Vec<Vec<f32>>>,
    outputs: Vec<Vec<Vec<f32>>>,
    /// The channel pointer arrays `input_buffers`/`output_buffers` point into (kept alive).
    _input_pointers: Vec<Vec<*mut f32>>,
    _output_pointers: Vec<Vec<*mut f32>>,
    input_buffers: Vec<AudioBusBuffers>,
    output_buffers: Vec<AudioBusBuffers>,
    changes: ComWrapper<ParamChanges>,
    /// The queue the plugin writes its own changes into (buffer size, latency, ...).
    output_changes: ComWrapper<ParamChanges>,
    /// The notes of the block being processed (an instrument's).
    events: ComWrapper<EventList>,
    /// What the plugin sends out in a block (a drum sampler's MIDI); not used, but there
    /// to write into: established hosts hand both lists always, and a plugin with an
    /// event output may write without looking (EZdrummer 3 crashed, 2026-12-01).
    output_events: ComWrapper<EventList>,
    context: ProcessContext,
    frames: usize,
    sample_time: i64,
    /// Blocks processed, for the host log (the first ones and every thousandth), and those
    /// with notes logged.
    blocks: u64,
    note_blocks: u64,
    pending: Vec<Pending>,
    offline: bool,
    failed: bool,
    /// Where the song is, told to the plugin in its process context.
    transport: Transport,
    /// Bends go to this parameter (the pitch wheel), not as tuning expressions; and the
    /// wheel is away from its centre.
    bend_param: Option<ParamID>,
    bent: bool,
}

impl fmt::Debug for Processor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Processor")
            .field("frames", &self.frames)
            .field("offline", &self.offline)
            .field("failed", &self.failed)
            .finish_non_exhaustive()
    }
}

impl Processor {
    #[allow(clippy::unnecessary_cast)] // `kPlaying` is `i32` on Windows, `u32` elsewhere.
    fn new(
        audio: ComPtr<IAudioProcessor>,
        component: ComPtr<IComponent>,
        mut inputs: Vec<Vec<Vec<f32>>>,
        mut outputs: Vec<Vec<Vec<f32>>>,
        frames: usize,
        sample_rate: f64,
        _shared: Arc<Shared>,
    ) -> Self {
        let input_pointers: Vec<Vec<*mut f32>> = inputs
            .iter_mut()
            .map(|bus| bus.iter_mut().map(|channel| channel.as_mut_ptr()).collect())
            .collect();
        let output_pointers: Vec<Vec<*mut f32>> = outputs
            .iter_mut()
            .map(|bus| bus.iter_mut().map(|channel| channel.as_mut_ptr()).collect())
            .collect();
        let input_buffers = bus_buffers(&input_pointers);
        let output_buffers = bus_buffers(&output_pointers);
        let mut context: ProcessContext = zeroed();
        context.sampleRate = sample_rate.max(1.0);
        Self {
            audio,
            _component: component,
            inputs,
            outputs,
            _input_pointers: input_pointers,
            _output_pointers: output_pointers,
            input_buffers,
            output_buffers,
            changes: ComWrapper::new(ParamChanges::with_capacity(MAX_PENDING)),
            output_changes: ComWrapper::new(ParamChanges::with_capacity(MAX_PENDING)),
            events: ComWrapper::new(EventList::default()),
            output_events: ComWrapper::new(EventList::default()),
            context,
            frames,
            sample_time: 0,
            blocks: 0,
            note_blocks: 0,
            pending: Vec::with_capacity(MAX_PENDING),
            offline: false,
            failed: false,
            transport: Transport::default(),
            bend_param: None,
            bent: false,
        }
    }

    /// Where the song is from the next block on.
    pub(crate) fn set_transport(&mut self, transport: Transport) {
        self.transport = transport;
    }

    /// Sets parameter `id` to `value` (normalized) from the next block on.
    pub(crate) fn set_param(&mut self, id: u32, value: f64) {
        let Some(pending) = Pending::checked(id, value) else {
            return;
        };
        if let Some(slot) = self.pending.iter_mut().find(|held| held.id == id) {
            slot.value = pending.value;
        } else if self.pending.len() < MAX_PENDING {
            self.pending.push(pending);
        }
    }

    /// Forgets the sound so far (a stop, a jump): the plugin is stopped and started again.
    pub(crate) fn reset(&mut self) {
        if self.failed {
            return;
        }
        // SAFETY: the processor is live; stopping and restarting clears its tails.
        unsafe {
            let _ = self.audio.setProcessing(0);
            let _ = self.audio.setProcessing(1);
        }
        self.sample_time = 0;
        self.context.projectTimeSamples = 0;
        self.context.continousTimeSamples = 0;
    }

    /// Whether the plugin failed while processing: it is bypassed from then on.
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    /// Renders faster than real time (an export): VST3's process mode says `kOffline`.
    pub(crate) fn set_offline(&mut self, offline: bool) {
        self.offline = offline;
    }

    /// The host log's line for a block: the first ten, the first fifty with notes, then
    /// every thousandth.
    fn log_block(&mut self, result: tresult, frames: usize) {
        self.blocks = self.blocks.saturating_add(1);
        let notes = self.events.count.load(Ordering::Acquire) > 0;
        if notes {
            self.note_blocks = self.note_blocks.saturating_add(1);
        }
        let wanted = self.blocks <= 10
            || self.blocks.is_multiple_of(1000)
            || (notes && self.note_blocks <= 50);
        if !wanted {
            return;
        }
        let peaks: Vec<String> = self
            .outputs
            .iter()
            .zip(&self.output_buffers)
            .map(|(bus, buffers)| {
                let peak = bus
                    .iter()
                    .flat_map(|channel| channel.iter().take(frames))
                    .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
                format!(
                    "{}ch peak {peak:.4} silence {:#x}",
                    buffers.numChannels, buffers.silenceFlags
                )
            })
            .collect();
        // The lists are the host's own: their counts only read.
        let (events_in, events_out) = (
            self.events.count.load(Ordering::Acquire),
            self.output_events.count.load(Ordering::Acquire),
        );
        plog!(
            "vst3 block {}: process -> {result}, {frames} frames, events in {events_in} out \
             {events_out}, outputs [{}]",
            self.blocks,
            peaks.join("; ")
        );
    }

    /// Runs `left` and `right` through the plugin, in place, in blocks of `frames`, with
    /// `notes` (sorted by frame, counted from the start of `left`) played in them.
    pub(crate) fn process(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        notes: &[Note],
    ) -> Result<(), PluginError> {
        if self.failed {
            return Ok(());
        }
        // Without the tuning expression a bend moves the pitch wheel's parameter (for the
        // block; MIDI's wheel is the channel's), and a new note after a bend starts with
        // the wheel centred.
        let wheel = self.bend_param.is_some();
        if let Some(id) = self.bend_param {
            let mut moved = None;
            for note in notes {
                match note.kind {
                    NoteKind::Tuning { semitones } => moved = Some(semitones),
                    NoteKind::On { .. } if self.bent && moved.is_none() => moved = Some(0.0),
                    _ => {}
                }
            }
            if let Some(semitones) = moved {
                self.set_param(id, wheel_value(semitones));
                self.bent = semitones.abs() > 1e-3;
            }
        }
        let frames = left.len().min(right.len());
        let mut done = 0;
        while done < frames {
            let n = (frames - done).min(self.frames);
            let end = done.saturating_add(n);
            let (Some(left), Some(right)) = (left.get_mut(done..end), right.get_mut(done..end))
            else {
                break;
            };
            let last = end >= frames;
            self.events.set(
                notes.iter().filter(|note| {
                    let at = note.at as usize;
                    let tuning = matches!(note.kind, NoteKind::Tuning { .. });
                    at >= done && (at < end || last) && !(wheel && tuning)
                }),
                done,
                n,
            );
            if let Err(error) = self.block(left, right) {
                self.failed = true;
                return Err(error);
            }
            done = end;
        }
        Ok(())
    }

    fn block(&mut self, left: &mut [f32], right: &mut [f32]) -> Result<(), PluginError> {
        let n = left.len();
        for (bus, channels) in self.inputs.iter_mut().enumerate() {
            let mono = channels.len() == 1;
            for (index, channel) in channels.iter_mut().enumerate() {
                let Some(samples) = channel.get_mut(..n) else {
                    continue;
                };
                match (bus, index) {
                    (0, 0) if mono => {
                        for ((sample, l), r) in
                            samples.iter_mut().zip(left.iter()).zip(right.iter())
                        {
                            *sample = (l + r) * 0.5;
                        }
                    }
                    (0, 0) => samples.copy_from_slice(left),
                    (0, 1) => samples.copy_from_slice(right),
                    _ => samples.fill(0.0),
                }
            }
        }
        for bus in &mut self.outputs {
            for channel in bus.iter_mut() {
                if let Some(samples) = channel.get_mut(..n) {
                    samples.fill(0.0);
                }
            }
        }
        self.changes.set_pending(&self.pending);
        self.output_changes.reset();
        self.pending.clear();
        self.context.sampleRate = self.context.sampleRate.max(1.0);
        self.context.projectTimeSamples = self.sample_time;
        self.context.continousTimeSamples = self.sample_time;
        // The song's tempo, position and time signature (VST3 counts in quarter notes).
        let transport = self.transport;
        let playing = if transport.playing { kPlaying } else { 0 };
        #[allow(clippy::unnecessary_cast)] // `u32` here, `i32` on Windows.
        let state =
            (playing | kTempoValid | kTimeSigValid | kProjectTimeMusicValid | kBarPositionValid)
                as u32;
        self.context.state = state;
        self.context.tempo = transport.tempo;
        self.context.timeSigNumerator = i32::from(transport.numerator);
        self.context.timeSigDenominator = i32::from(transport.denominator);
        self.context.projectTimeMusic = transport.beats;
        self.context.barPositionMusic = transport.bar_start;
        let inputs = self.input_buffers.as_mut_ptr();
        let outputs = self.output_buffers.as_mut_ptr();
        let parameters = self
            .changes
            .as_com_ref::<IParameterChanges>()
            .map(|reference| reference.as_ptr())
            .unwrap_or(std::ptr::null_mut());
        let output_parameters = self
            .output_changes
            .as_com_ref::<IParameterChanges>()
            .map(|reference| reference.as_ptr())
            .unwrap_or(std::ptr::null_mut());
        // Both lists every block, an empty one too (as established hosts do).
        let events = self
            .events
            .as_com_ref::<IEventList>()
            .map(|reference| reference.as_ptr())
            .unwrap_or(std::ptr::null_mut());
        self.output_events.clear();
        let output_events = self
            .output_events
            .as_com_ref::<IEventList>()
            .map(|reference| reference.as_ptr())
            .unwrap_or(std::ptr::null_mut());
        let context = std::ptr::addr_of_mut!(self.context);
        let mut data = ProcessData {
            processMode: if self.offline {
                kOffline as i32
            } else {
                kRealtime as i32
            },
            symbolicSampleSize: kSample32 as i32,
            numSamples: samples_i32(n),
            numInputs: i32::try_from(self.input_buffers.len()).unwrap_or(i32::MAX),
            numOutputs: i32::try_from(self.output_buffers.len()).unwrap_or(i32::MAX),
            inputs,
            outputs,
            inputParameterChanges: parameters,
            outputParameterChanges: output_parameters,
            inputEvents: events,
            outputEvents: output_events,
            processContext: context,
        };
        // SAFETY: all buffers and the process data live for the call; the pointers were
        // made from them when the processor was activated; the audio processor is live.
        let result = unsafe { self.audio.process(&mut data) };
        if crate::log::enabled() {
            self.log_block(result, n);
        }
        self.sample_time = self
            .sample_time
            .saturating_add(i64::try_from(n).unwrap_or(0));
        if !ok(result) {
            return Err(PluginError::Process(format!(
                "VST3 process failed ({result})"
            )));
        }
        let main = self.outputs.first();
        let first = main.and_then(|bus| bus.first());
        let second = main.and_then(|bus| bus.get(1)).or(first);
        if let (Some(first), Some(second)) = (first, second) {
            left.copy_from_slice(first.get(..n).unwrap_or_default());
            right.copy_from_slice(second.get(..n).unwrap_or_default());
        }
        Ok(())
    }

    /// Stops the plugin's processing (called before the component is deactivated).
    fn stop(&self) {
        // SAFETY: the processor and component are live; stopping an active processor is
        // what the interface expects before `setActive(0)`.
        unsafe {
            let _ = self.audio.setProcessing(0);
        }
    }
}

impl Drop for Processor {
    fn drop(&mut self) {
        // SAFETY: the processor is live; stopping is idempotent.
        unsafe {
            let _ = self.audio.setProcessing(0);
        }
    }
}

/// One `AudioBusBuffers` per bus, pointing at the preallocated channel pointers. Inactive
/// buses (side chains) still get silent buffers: some plugins read every bus they reported
/// whether the host activated it or not.
fn bus_buffers(pointers: &[Vec<*mut f32>]) -> Vec<AudioBusBuffers> {
    pointers
        .iter()
        .map(|channels| AudioBusBuffers {
            numChannels: i32::try_from(channels.len()).unwrap_or(i32::MAX),
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: if channels.is_empty() {
                    std::ptr::null_mut()
                } else {
                    channels.as_ptr() as *mut *mut f32
                },
            },
        })
        .collect()
}

/// The host's `IEventList` for one block: an instrument's notes, preallocated.
struct EventList {
    events: Mutex<Vec<vst3::Steinberg::Vst::Event>>,
    count: AtomicUsize,
}

impl Default for EventList {
    fn default() -> Self {
        Self {
            events: Mutex::new(Vec::with_capacity(MAX_NOTES)),
            count: AtomicUsize::new(0),
        }
    }
}

/// The pitch wheel's range assumed for an instrument without the tuning expression, in
/// semitones each way (MIDI's default; the plugin's own setting decides).
const WHEEL_RANGE: f64 = 2.0;

/// The pitch wheel's parameter value (normalized, 0.5 its centre) for `semitones`.
fn wheel_value(semitones: f32) -> f64 {
    (0.5 + f64::from(semitones) / (2.0 * WHEEL_RANGE)).clamp(0.0, 1.0)
}

/// For an instrument whose controller offers no tuning note expression on its first event
/// bus: the parameter its MIDI mapping gives the pitch wheel, if any.
fn pitch_wheel_fallback(controller: &ComPtr<IEditController>) -> Option<ParamID> {
    if let Some(expressions) = controller.cast::<INoteExpressionController>() {
        // SAFETY: the controller is live; the count only reads.
        let count = unsafe { expressions.getNoteExpressionCount(0, 0) }.clamp(0, 256);
        for index in 0..count {
            let mut info: NoteExpressionTypeInfo = zeroed();
            // SAFETY: `info` is a writable `NoteExpressionTypeInfo`.
            let result = unsafe { expressions.getNoteExpressionInfo(0, 0, index, &mut info) };
            #[allow(clippy::unnecessary_cast)] // u32 here, i32 on Windows
            let tuning = kTuningTypeID as u32;
            if ok(result) && info.typeId == tuning {
                return None;
            }
        }
    }
    let mapping = controller.cast::<IMidiMapping>()?;
    let mut id: ParamID = 0;
    // SAFETY: the controller is live and `id` is a writable parameter id.
    let result = unsafe { mapping.getMidiControllerAssignment(0, 0, kPitchBend as i16, &mut id) };
    ok(result).then_some(id)
}

/// VST3's tuning note expression: normalized, 0.5 the note's own pitch, 0 and 1 120
/// semitones down and up.
fn tuning_value(semitones: f32) -> f64 {
    (0.5 + f64::from(semitones) / 240.0).clamp(0.0, 1.0)
}

impl EventList {
    /// Fills the list with `notes`, their frames moved by `offset` into a block of `frames`.
    /// Allocates nothing (the list's room is made once).
    #[allow(clippy::unnecessary_cast)] // The bindings' enum types differ between platforms.
    fn set<'n>(&self, notes: impl Iterator<Item = &'n Note>, offset: usize, frames: usize) {
        use vst3::Steinberg::Vst::Event_::EventTypes_::{
            kNoteExpressionValueEvent, kNoteOffEvent, kNoteOnEvent,
        };
        use vst3::Steinberg::Vst::{
            Event, Event__type0, NoteExpressionValueEvent, NoteOffEvent, NoteOnEvent,
        };
        let Ok(mut events) = self.events.try_lock() else {
            self.count.store(0, Ordering::Release);
            return;
        };
        events.clear();
        let last = frames.saturating_sub(1);
        for note in notes {
            if events.len() >= MAX_NOTES {
                break;
            }
            let at = (note.at as usize).saturating_sub(offset).min(last);
            // VST3 note ids are `i32`s; -1 means none.
            let id = i32::try_from(note.id & 0x7FFF_FFFF).unwrap_or(0);
            let pitch = i16::from(note.key.min(127));
            let (kind, body) = match note.kind {
                NoteKind::On { velocity } => (
                    kNoteOnEvent,
                    Event__type0 {
                        noteOn: NoteOnEvent {
                            channel: 0,
                            pitch,
                            tuning: 0.0,
                            velocity: velocity.clamp(0.0, 1.0),
                            length: 0,
                            noteId: id,
                        },
                    },
                ),
                NoteKind::Off => (
                    kNoteOffEvent,
                    Event__type0 {
                        noteOff: NoteOffEvent {
                            channel: 0,
                            pitch,
                            velocity: 0.0,
                            noteId: id,
                            tuning: 0.0,
                        },
                    },
                ),
                NoteKind::Tuning { semitones } => (
                    kNoteExpressionValueEvent,
                    Event__type0 {
                        noteExpressionValue: NoteExpressionValueEvent {
                            typeId: kTuningTypeID as u32,
                            noteId: id,
                            value: tuning_value(semitones),
                        },
                    },
                ),
            };
            events.push(Event {
                busIndex: 0,
                sampleOffset: i32::try_from(at).unwrap_or(0),
                ppqPosition: 0.0,
                flags: 0,
                r#type: kind as u16,
                __field0: body,
            });
        }
        self.count.store(events.len(), Ordering::Release);
    }
}

impl EventList {
    /// Empties the list (the output list, before each block). Allocates nothing.
    fn clear(&self) {
        if let Ok(mut events) = self.events.try_lock() {
            events.clear();
        }
        self.count.store(0, Ordering::Release);
    }
}

impl Class for EventList {
    type Interfaces = (IEventList,);
}

impl IEventListTrait for EventList {
    unsafe fn getEventCount(&self) -> i32 {
        i32::try_from(self.count.load(Ordering::Acquire)).unwrap_or(i32::MAX)
    }

    unsafe fn getEvent(&self, index: i32, event: *mut vst3::Steinberg::Vst::Event) -> tresult {
        if event.is_null() {
            return kResultFalse;
        }
        let Ok(events) = self.events.lock() else {
            return kResultFalse;
        };
        let Some(found) = usize::try_from(index)
            .ok()
            .and_then(|index| events.get(index))
        else {
            return kResultFalse;
        };
        // SAFETY: the interface gives a writable event when the pointer is not null.
        unsafe { *event = *found };
        kResultOk
    }

    unsafe fn addEvent(&self, event: *mut vst3::Steinberg::Vst::Event) -> tresult {
        // The plugin's output: kept within the room made once (nothing is allocated on
        // the audio thread), dropped beyond it.
        if event.is_null() {
            return kInvalidArgument;
        }
        let Ok(mut events) = self.events.try_lock() else {
            return kResultFalse;
        };
        if events.len() >= MAX_NOTES {
            return kResultFalse;
        }
        // SAFETY: the interface gives a readable event when the pointer is not null.
        events.push(unsafe { *event });
        self.count.store(events.len(), Ordering::Release);
        kResultOk
    }
}

/// The host's `IParameterChanges` for one block: preallocated queues the plugin reads.
struct ParamChanges {
    queues: Mutex<Vec<ComWrapper<ParamQueue>>>,
    used: AtomicUsize,
    /// How many queues the plugin has added this block (output changes).
    added: AtomicUsize,
}

impl ParamChanges {
    fn with_capacity(capacity: usize) -> Self {
        let queues = (0..capacity)
            .map(|_| ComWrapper::new(ParamQueue::new()))
            .collect();
        Self {
            queues: Mutex::new(queues),
            used: AtomicUsize::new(0),
            added: AtomicUsize::new(0),
        }
    }

    /// Forgets this block's changes (both what the host put in and what the plugin wrote).
    /// Only the queues used last block are touched: the audio thread runs this every block.
    fn reset(&self) {
        let used = self.used.swap(0, Ordering::AcqRel);
        let added = self.added.swap(0, Ordering::AcqRel);
        let count = used.max(added);
        if count == 0 {
            return;
        }
        if let Ok(queues) = self.queues.lock() {
            for queue in queues.iter().take(count) {
                queue.set(0, 0.0);
            }
        }
    }

    /// Fills the first queues with `pending` (allocating nothing: the queues are reused).
    fn set_pending(&self, pending: &[Pending]) {
        let Ok(queues) = self.queues.try_lock() else {
            self.used.store(0, Ordering::Release);
            return;
        };
        let count = pending.len().min(queues.len());
        for (queue, item) in queues.iter().zip(pending.iter()) {
            queue.set(item.id, item.value);
        }
        self.used.store(count, Ordering::Release);
    }
}

impl Class for ParamChanges {
    type Interfaces = (IParameterChanges,);
}

impl IParameterChangesTrait for ParamChanges {
    unsafe fn getParameterCount(&self) -> i32 {
        i32::try_from(self.used.load(Ordering::Acquire)).unwrap_or(i32::MAX)
    }

    unsafe fn getParameterData(&self, index: i32) -> *mut IParamValueQueue {
        let Ok(queues) = self.queues.lock() else {
            return std::ptr::null_mut();
        };
        let Some(index) = usize::try_from(index).ok() else {
            return std::ptr::null_mut();
        };
        queues
            .get(index)
            .and_then(|queue| queue.as_com_ref::<IParamValueQueue>())
            .map(|reference| reference.as_ptr())
            .unwrap_or(std::ptr::null_mut())
    }

    unsafe fn addParameterData(
        &self,
        id: *const ParamID,
        index: *mut i32,
    ) -> *mut IParamValueQueue {
        let Ok(queues) = self.queues.lock() else {
            return std::ptr::null_mut();
        };
        let at = self.added.fetch_add(1, Ordering::AcqRel);
        let Some(queue) = queues.get(at) else {
            return std::ptr::null_mut();
        };
        // SAFETY: the interface gives a readable param id when the pointer is not null.
        let id = if id.is_null() { 0 } else { unsafe { *id } };
        queue.set(id, 0.0);
        if !index.is_null() {
            // SAFETY: the interface gives a writable out pointer for the queue's index.
            unsafe { *index = i32::try_from(at).unwrap_or(i32::MAX) };
        }
        queue
            .as_com_ref::<IParamValueQueue>()
            .map(|reference| reference.as_ptr())
            .unwrap_or(std::ptr::null_mut())
    }
}

/// One parameter's points in a block (the host puts one at the block's start).
struct ParamQueue {
    data: Mutex<Queue>,
}

struct Queue {
    id: ParamID,
    points: Vec<(i32, ParamValue)>,
}

impl ParamQueue {
    fn new() -> Self {
        Self {
            data: Mutex::new(Queue {
                id: 0,
                points: Vec::with_capacity(8),
            }),
        }
    }

    fn set(&self, id: ParamID, value: ParamValue) {
        let Ok(mut data) = self.data.lock() else {
            return;
        };
        data.id = id;
        data.points.clear();
        data.points.push((0, value));
    }
}

impl Class for ParamQueue {
    type Interfaces = (IParamValueQueue,);
}

impl IParamValueQueueTrait for ParamQueue {
    unsafe fn getParameterId(&self) -> ParamID {
        self.data.lock().map(|data| data.id).unwrap_or(0)
    }

    unsafe fn getPointCount(&self) -> i32 {
        self.data
            .lock()
            .map(|data| i32::try_from(data.points.len()).unwrap_or(i32::MAX))
            .unwrap_or(0)
    }

    unsafe fn getPoint(
        &self,
        index: i32,
        sample_offset: *mut i32,
        value: *mut ParamValue,
    ) -> tresult {
        let Ok(data) = self.data.lock() else {
            return kResultFalse;
        };
        let Ok(index) = usize::try_from(index) else {
            return kResultFalse;
        };
        let Some(&(offset, point)) = data.points.get(index) else {
            return kResultFalse;
        };
        if !sample_offset.is_null() {
            // SAFETY: the interface gives a writable out pointer.
            unsafe { *sample_offset = offset };
        }
        if !value.is_null() {
            // SAFETY: the interface gives a writable out pointer.
            unsafe { *value = point };
        }
        kResultOk
    }

    unsafe fn addPoint(&self, sample_offset: i32, value: ParamValue, index: *mut i32) -> tresult {
        let Ok(mut data) = self.data.lock() else {
            return kResultFalse;
        };
        if data.points.len() >= 8 {
            return kResultFalse;
        }
        data.points.push((sample_offset, value));
        if !index.is_null() {
            // SAFETY: the interface gives a writable out pointer.
            unsafe { *index = i32::try_from(data.points.len().saturating_sub(1)).unwrap_or(0) };
        }
        kResultOk
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bend_without_the_tuning_expression_moves_the_pitch_wheel() {
        assert!((wheel_value(0.0) - 0.5).abs() < 1e-9);
        assert!((wheel_value(2.0) - 1.0).abs() < 1e-9);
        assert!((wheel_value(-1.0) - 0.25).abs() < 1e-9);
        // Beyond the wheel's range it stays at its end.
        assert!((wheel_value(7.0) - 1.0).abs() < 1e-9);
    }
}
