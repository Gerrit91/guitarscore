//! GuitarScore's test VST3 plugins: a gain effect with one parameter ("Gain", 0 to 1
//! normalized, plain 0 to 2), settings (the gain) and a fixed latency; and a synthesizer
//! (a sine per note, no audio input, an event bus, the tuning note expression) whose
//! controller is a separate object that lists its parameter ("Level") only once the host
//! connected it to its component, as JUCE's do. So VST3 hosting can be tested without any
//! plugin installed. Built by `cargo test` as a cdylib example, never shipped.
//!
//! UNSAFE EXCEPTION (project decision for VST3, design note
//! `docs/milestones/m24-design-plugin-hosting.md`): a VST3 library must export `GetPluginFactory`
//! and its module entry points unmangled, and every plugin method is a COM vtable call. The symbols
//! are declared at the bottom; the COM classes use the `vst3` crate's wrappers.
#![allow(unsafe_code)]
// A test fixture that mirrors the VST3 ABI: its unsafe calls are the plugin's own
// interface implementation, not application code. Every other `unsafe` file keeps its
// SAFETY comments (docs/milestones/m24-design-plugin-hosting.md).
#![allow(clippy::undocumented_unsafe_blocks, unsafe_op_in_unsafe_fn)]
// The bindings' enum constants are `u32` on Linux and macOS but `i32` on Windows, so the
// casts to the fields' `int32` are needed on two platforms and redundant on the third.
#![allow(clippy::unnecessary_cast)]

// An example sees all of its package's dependencies; the plugin uses only some of them.
use clack_extensions as _;
use clack_host as _;
use gscore_plugin as _;
#[cfg(all(unix, not(target_os = "macos")))]
use libc as _;
use libloading as _;
use thiserror as _;
#[cfg(all(unix, not(target_os = "macos")))]
use x11rb as _;

use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use vst3::Steinberg::Vst::{
    AudioBusBuffers,
    BusDirections_::kInput,
    BusInfo,
    BusTypes_::kMain,
    Event,
    Event_::EventTypes_::{kNoteExpressionValueEvent, kNoteOffEvent, kNoteOnEvent},
    IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler, IComponentTrait,
    IConnectionPoint, IConnectionPointTrait, IEditController, IEditControllerTrait,
    IEventListTrait, IMessage, IParamValueQueueTrait, IParameterChangesTrait,
    MediaTypes_::kAudio,
    NoteExpressionTypeIDs_::kTuningTypeID,
    ParamID, ParamValue, ParameterInfo,
    ParameterInfo_::ParameterFlags_::kCanAutomate,
    ProcessData, ProcessSetup, RoutingInfo, SpeakerArr, String128,
    SymbolicSampleSizes_::kSample32,
};
use vst3::Steinberg::{
    FIDString, FUnknown, IBStream, IBStreamTrait, IPlugView, IPluginBaseTrait, IPluginFactory,
    IPluginFactory2, IPluginFactory2Trait, IPluginFactoryTrait, PClassInfo, PClassInfo2,
    PFactoryInfo, TBool, TUID, kInvalidArgument, kNoInterface, kNotImplemented, kResultFalse,
    kResultOk, kResultTrue, tresult,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Interface};

/// The plugin's class id (any 16 bytes, stable for the tests).
const CLASS_ID: TUID = [
    b'T' as i8, b'G' as i8, b'a' as i8, b'i' as i8, b'n' as i8, 0x56, 0x53, 0x54, 0x33, 0, 0, 0, 0,
    0, 0, 1,
];
/// The synthesizer's class id, and its separate controller's.
const SYNTH_ID: TUID = [
    b'T' as i8, b'S' as i8, b'y' as i8, b'n' as i8, b't' as i8, 0x56, 0x53, 0x54, 0x33, 0, 0, 0, 0,
    0, 0, 2,
];
const SYNTH_CONTROLLER_ID: TUID = [
    b'T' as i8, b'S' as i8, b'y' as i8, b'n' as i8, b'C' as i8, 0x56, 0x53, 0x54, 0x33, 0, 0, 0, 0,
    0, 0, 3,
];
/// The gain parameter's id.
const GAIN: ParamID = 1;
/// The synthesizer's level parameter's id.
const LEVEL: ParamID = 2;
/// Notes the synthesizer sounds at once.
const VOICES: usize = 16;
/// The latency it reports, in frames.
const LATENCY: u32 = 64;

/// The test plugin: a single component (its own controller) that multiplies by the gain.
struct TestPlugin {
    /// The gain, plain value 0 to 2, as `f64` bits.
    gain: AtomicU64,
    active: AtomicBool,
    processing: AtomicBool,
    sample_rate: AtomicU64,
}

impl TestPlugin {
    fn new() -> Self {
        Self {
            gain: AtomicU64::new(1.0_f64.to_bits()),
            active: AtomicBool::new(false),
            processing: AtomicBool::new(false),
            sample_rate: AtomicU64::new(48_000.0_f64.to_bits()),
        }
    }

    fn plain(&self) -> f64 {
        f64::from_bits(self.gain.load(Ordering::Acquire)).clamp(0.0, 2.0)
    }

    fn set_plain(&self, plain: f64) {
        let plain = if plain.is_finite() {
            plain.clamp(0.0, 2.0)
        } else {
            1.0
        };
        self.gain.store(plain.to_bits(), Ordering::Release);
    }

    fn normalized(&self) -> f64 {
        self.plain() / 2.0
    }

    fn set_normalized(&self, normalized: f64) {
        let normalized = if normalized.is_finite() {
            normalized.clamp(0.0, 1.0)
        } else {
            0.5
        };
        self.set_plain(normalized * 2.0);
    }
}

impl Class for TestPlugin {
    type Interfaces = (IComponent, IAudioProcessor, IEditController);
}

impl IPluginBaseTrait for TestPlugin {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IComponentTrait for TestPlugin {
    unsafe fn getControllerClassId(&self, _class_id: *mut TUID) -> tresult {
        // A single-component plugin: the controller is this object.
        kResultFalse
    }

    unsafe fn setIoMode(&self, _mode: i32) -> tresult {
        kNotImplemented
    }

    unsafe fn getBusCount(&self, media_type: i32, _direction: i32) -> i32 {
        if media_type == kAudio as i32 { 1 } else { 0 }
    }

    unsafe fn getBusInfo(
        &self,
        media_type: i32,
        direction: i32,
        index: i32,
        bus: *mut BusInfo,
    ) -> tresult {
        if media_type != kAudio as i32 || index != 0 || bus.is_null() {
            return kInvalidArgument;
        }
        let bus = unsafe { &mut *bus };
        bus.mediaType = kAudio as i32;
        bus.direction = direction;
        bus.channelCount = 2;
        write_utf16(
            &mut bus.name,
            if direction == kInput as i32 {
                "Input"
            } else {
                "Output"
            },
        );
        bus.busType = kMain as i32;
        bus.flags = 1; // kDefaultActive
        kResultOk
    }

    unsafe fn getRoutingInfo(
        &self,
        _in_info: *mut RoutingInfo,
        _out_info: *mut RoutingInfo,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        _media_type: i32,
        _direction: i32,
        _index: i32,
        _state: TBool,
    ) -> tresult {
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        self.active.store(state != 0, Ordering::Release);
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        if state.is_null() {
            return kInvalidArgument;
        }
        let Some(stream) = (unsafe { ComRef::from_raw(state) }) else {
            return kInvalidArgument;
        };
        let mut bytes = [0_u8; 8];
        let mut read = 0;
        // SAFETY: `stream` is the live stream the interface gave, and `bytes` is writable.
        let result = unsafe { stream.read(bytes.as_mut_ptr() as *mut c_void, 8, &mut read) };
        if result != kResultOk || read != 8 {
            return kInvalidArgument;
        }
        self.set_plain(f64::from_le_bytes(bytes));
        kResultOk
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        if state.is_null() {
            return kInvalidArgument;
        }
        let Some(stream) = (unsafe { ComRef::from_raw(state) }) else {
            return kInvalidArgument;
        };
        let bytes = self.plain().to_le_bytes();
        let mut written = 0;
        // SAFETY: `stream` is live and `bytes` is readable.
        let result = unsafe { stream.write(bytes.as_ptr() as *mut c_void, 8, &mut written) };
        if result == kResultOk && written == 8 {
            kResultOk
        } else {
            kResultFalse
        }
    }
}

impl IAudioProcessorTrait for TestPlugin {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut u64,
        num_inputs: i32,
        outputs: *mut u64,
        num_outputs: i32,
    ) -> tresult {
        if num_inputs != 1 || num_outputs != 1 || inputs.is_null() || outputs.is_null() {
            return kResultFalse;
        }
        let (Some(input), Some(output)) = (unsafe { inputs.as_ref() }, unsafe { outputs.as_ref() })
        else {
            return kResultFalse;
        };
        if *input == SpeakerArr::kStereo && *output == SpeakerArr::kStereo {
            kResultOk
        } else {
            kResultFalse
        }
    }

    unsafe fn getBusArrangement(
        &self,
        _direction: i32,
        _index: i32,
        arrangement: *mut u64,
    ) -> tresult {
        if arrangement.is_null() {
            return kInvalidArgument;
        }
        unsafe { *arrangement = SpeakerArr::kStereo };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if size == kSample32 as i32 {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        LATENCY
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if setup.is_null() {
            return kInvalidArgument;
        }
        let setup = unsafe { &*setup };
        self.sample_rate
            .store(setup.sampleRate.to_bits(), Ordering::Release);
        kResultOk
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        self.processing.store(state != 0, Ordering::Release);
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        if data.is_null() || !self.active.load(Ordering::Acquire) {
            return kResultFalse;
        }
        let data = unsafe { &mut *data };
        if data.symbolicSampleSize != kSample32 as i32
            || data.numSamples < 0
            || data.numInputs < 1
            || data.numOutputs < 1
        {
            return kResultFalse;
        }
        let frames = usize::try_from(data.numSamples).unwrap_or(0).min(1 << 16);
        // The host's parameter changes reach the sound through this block.
        if !data.inputParameterChanges.is_null()
            && let Some(changes) = (unsafe { ComRef::from_raw(data.inputParameterChanges) })
        {
            for index in 0..changes.getParameterCount() {
                let queue = changes.getParameterData(index);
                let Some(queue) = (queue.is_null().then_some(()).is_none())
                    .then(|| unsafe { ComRef::from_raw(queue) })
                    .flatten()
                else {
                    continue;
                };
                if queue.getParameterId() != GAIN || queue.getPointCount() == 0 {
                    continue;
                }
                let mut offset = 0;
                let mut value = 0.0;
                // The newest point in the block is the value to play from.
                if queue.getPoint(
                    queue.getPointCount().saturating_sub(1),
                    &mut offset,
                    &mut value,
                ) == kResultOk
                {
                    self.set_normalized(value);
                }
            }
        }
        let gain = self.plain() as f32;
        let Some(input) = (unsafe { data.inputs.as_ref() }) else {
            return kResultFalse;
        };
        let Some(output) = (unsafe { data.outputs.as_ref() }) else {
            return kResultFalse;
        };
        unsafe {
            copy_bus(input, output, frames, gain);
        }
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> u32 {
        0
    }
}

impl IEditControllerTrait for TestPlugin {
    unsafe fn setComponentState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        unsafe { <Self as IComponentTrait>::setState(self, state) }
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        unsafe { <Self as IComponentTrait>::getState(self, state) }
    }

    unsafe fn getParameterCount(&self) -> i32 {
        1
    }

    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        let info = unsafe { &mut *info };
        info.id = GAIN;
        write_utf16(&mut info.title, "Gain");
        write_utf16(&mut info.shortTitle, "Gain");
        write_utf16(&mut info.units, "x");
        info.stepCount = 0;
        info.defaultNormalizedValue = 0.5;
        info.unitId = 0;
        info.flags = kCanAutomate;
        kResultOk
    }

    unsafe fn getParamStringByValue(
        &self,
        id: ParamID,
        value_normalized: ParamValue,
        string: *mut String128,
    ) -> tresult {
        if id != GAIN || string.is_null() {
            return kInvalidArgument;
        }
        write_utf16(
            unsafe { &mut *string },
            &format!("{:.2}x", value_normalized * 2.0),
        );
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        _id: ParamID,
        _string: *mut u16,
        _value_normalized: *mut ParamValue,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn normalizedParamToPlain(&self, _id: ParamID, normalized: ParamValue) -> ParamValue {
        normalized * 2.0
    }

    unsafe fn plainParamToNormalized(&self, _id: ParamID, plain: ParamValue) -> ParamValue {
        plain / 2.0
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        if id == GAIN { self.normalized() } else { 0.0 }
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        if id != GAIN {
            return kInvalidArgument;
        }
        self.set_normalized(value);
        kResultOk
    }

    unsafe fn setComponentHandler(&self, _handler: *mut IComponentHandler) -> tresult {
        kResultOk
    }

    unsafe fn createView(&self, _name: FIDString) -> *mut IPlugView {
        // No editor: the tests check the parameter view and the sound.
        std::ptr::null_mut()
    }
}

/// Copies `input` into `output`, multiplied by `gain`, for the test plugin's stereo buses.
///
/// SAFETY: `input` and `output` come from the host's `ProcessData` for this block; their
/// channel arrays and every channel's `frames` samples are readable or writable for the
/// block, as the VST3 interface promises.
unsafe fn copy_bus(
    input: *const AudioBusBuffers,
    output: *const AudioBusBuffers,
    frames: usize,
    gain: f32,
) {
    if input.is_null() || output.is_null() || frames == 0 {
        return;
    }
    // SAFETY: the pointers are the host's live bus descriptions for this block.
    let (input, output) = unsafe { (&*input, &*output) };
    let input_channels = usize::try_from(input.numChannels.max(0)).unwrap_or(0);
    let output_channels = usize::try_from(output.numChannels.max(0)).unwrap_or(0);
    if output_channels == 0 {
        return;
    }
    for channel in 0..output_channels {
        // SAFETY: the channel arrays have `numChannels` entries, as VST3 promises.
        let out = unsafe { *output.__field0.channelBuffers32.add(channel) };
        if out.is_null() {
            continue;
        }
        let source = if channel < input_channels {
            // SAFETY: as above; a null channel is handled below.
            unsafe { *input.__field0.channelBuffers32.add(channel) }
        } else if input_channels == 1 {
            // A mono input feeds every output channel.
            unsafe { *input.__field0.channelBuffers32 }
        } else {
            std::ptr::null_mut()
        };
        // SAFETY: the host gives each channel `frames` samples for this block.
        let output_samples = unsafe { std::slice::from_raw_parts_mut(out, frames) };
        if source.is_null() {
            output_samples.fill(0.0);
            continue;
        }
        // SAFETY: as above, for the input channel.
        let input_samples = unsafe { std::slice::from_raw_parts(source, frames) };
        for (out, input) in output_samples.iter_mut().zip(input_samples.iter()) {
            *out = *input * gain;
        }
    }
}

/// One sounding note of the test synthesizer.
#[derive(Clone, Copy)]
struct Voice {
    id: i32,
    pitch: i16,
    velocity: f32,
    /// Semitones from its pitch (the tuning note expression).
    tuning: f64,
    phase: f64,
}

/// What the synthesizer's audio side keeps between blocks.
struct SynthState {
    voices: [Option<Voice>; VOICES],
    rate: f64,
    level: f64,
}

/// The test synthesizer's component: notes in on its event bus, a sine per note out.
struct TestSynth {
    state: Mutex<SynthState>,
    active: AtomicBool,
    /// Whether the host gave an arrangement for each of its output buses (it will not
    /// start without: a drum sampler with outputs per microphone read past the host's one,
    /// EZdrummer 3, 2026-12-01).
    arranged: AtomicBool,
}

/// The synth's output buses: the main one and two per-microphone ones (off by default).
const SYNTH_OUTPUTS: i32 = 3;

impl TestSynth {
    fn new() -> Self {
        Self {
            state: Mutex::new(SynthState {
                voices: [None; VOICES],
                rate: 48_000.0,
                level: 0.5,
            }),
            active: AtomicBool::new(false),
            arranged: AtomicBool::new(false),
        }
    }
}

impl SynthState {
    fn handle(&mut self, event: &Event) {
        if event.r#type == kNoteOnEvent as u16 {
            let on = unsafe { event.__field0.noteOn };
            if let Some(slot) = self.voices.iter_mut().find(|voice| voice.is_none()) {
                *slot = Some(Voice {
                    id: on.noteId,
                    pitch: on.pitch,
                    velocity: on.velocity,
                    tuning: 0.0,
                    phase: 0.0,
                });
            }
        } else if event.r#type == kNoteOffEvent as u16 {
            let off = unsafe { event.__field0.noteOff };
            for slot in &mut self.voices {
                if slot.is_some_and(|voice| {
                    if off.noteId >= 0 {
                        voice.id == off.noteId
                    } else {
                        voice.pitch == off.pitch
                    }
                }) {
                    *slot = None;
                }
            }
        } else if event.r#type == kNoteExpressionValueEvent as u16 {
            let expression = unsafe { event.__field0.noteExpressionValue };
            #[allow(clippy::unnecessary_cast)] // u32 here, i32 on Windows
            let tuning = kTuningTypeID as u32;
            if expression.typeId == tuning {
                for voice in self.voices.iter_mut().flatten() {
                    if voice.id == expression.noteId {
                        // Normalized: 0.5 is the note's own pitch, 0 and 1 120 semitones away.
                        voice.tuning = (expression.value - 0.5) * 240.0;
                    }
                }
            }
        }
    }

    fn frame(&mut self) -> f32 {
        let mut sum = 0.0;
        for voice in self.voices.iter_mut().flatten() {
            let hz = 440.0 * ((f64::from(voice.pitch) + voice.tuning - 69.0) / 12.0).exp2();
            sum += (voice.phase * std::f64::consts::TAU).sin()
                * f64::from(voice.velocity)
                * self.level;
            voice.phase = (voice.phase + hz / self.rate).fract();
        }
        sum as f32
    }
}

impl Class for TestSynth {
    type Interfaces = (IComponent, IAudioProcessor, IConnectionPoint);
}

impl IPluginBaseTrait for TestSynth {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IConnectionPointTrait for TestSynth {
    unsafe fn connect(&self, _other: *mut IConnectionPoint) -> tresult {
        kResultOk
    }

    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        kResultOk
    }

    unsafe fn notify(&self, _message: *mut IMessage) -> tresult {
        kResultOk
    }
}

impl IComponentTrait for TestSynth {
    unsafe fn getControllerClassId(&self, class_id: *mut TUID) -> tresult {
        if class_id.is_null() {
            return kInvalidArgument;
        }
        unsafe { *class_id = SYNTH_CONTROLLER_ID };
        kResultOk
    }

    unsafe fn setIoMode(&self, _mode: i32) -> tresult {
        kNotImplemented
    }

    unsafe fn getBusCount(&self, media_type: i32, direction: i32) -> i32 {
        // Three stereo outputs, one event input and one event output (a drum sampler's
        // MIDI); no audio input.
        match (media_type == kAudio as i32, direction == kInput as i32) {
            (true, false) => SYNTH_OUTPUTS,
            (false, _) => 1,
            _ => 0,
        }
    }

    unsafe fn getBusInfo(
        &self,
        media_type: i32,
        direction: i32,
        index: i32,
        bus: *mut BusInfo,
    ) -> tresult {
        let audio = media_type == kAudio as i32;
        let buses = if audio { SYNTH_OUTPUTS } else { 1 };
        if !(0..buses).contains(&index) || bus.is_null() {
            return kInvalidArgument;
        }
        let input = direction == kInput as i32;
        if audio && input {
            return kInvalidArgument;
        }
        let bus = unsafe { &mut *bus };
        bus.mediaType = media_type;
        bus.direction = direction;
        bus.channelCount = if audio { 2 } else { 16 };
        write_utf16(
            &mut bus.name,
            match (audio, input) {
                (true, _) => "Output",
                (false, true) => "Notes",
                (false, false) => "MIDI out",
            },
        );
        // The main bus is on by default; the per-microphone ones are auxiliary and off.
        bus.busType = if index == 0 { kMain as i32 } else { 1 }; // 1: kAux
        bus.flags = u32::from(index == 0); // kDefaultActive
        kResultOk
    }

    unsafe fn getRoutingInfo(
        &self,
        _in_info: *mut RoutingInfo,
        _out_info: *mut RoutingInfo,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        _media_type: i32,
        _direction: i32,
        _index: i32,
        _state: TBool,
    ) -> tresult {
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        if state != 0 && !self.arranged.load(Ordering::Acquire) {
            return kResultFalse;
        }
        self.active.store(state != 0, Ordering::Release);
        kResultOk
    }

    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }
}

impl IAudioProcessorTrait for TestSynth {
    unsafe fn setBusArrangements(
        &self,
        _inputs: *mut u64,
        num_inputs: i32,
        outputs: *mut u64,
        num_outputs: i32,
    ) -> tresult {
        // One arrangement per output bus, as VST3 asks (a real plugin reads them all).
        let arranged = num_inputs == 0
            && num_outputs == SYNTH_OUTPUTS
            && !outputs.is_null()
            && (0..SYNTH_OUTPUTS as usize)
                .all(|bus| unsafe { *outputs.add(bus) } == SpeakerArr::kStereo);
        self.arranged.store(arranged, Ordering::Release);
        if arranged { kResultOk } else { kResultFalse }
    }

    unsafe fn getBusArrangement(
        &self,
        _direction: i32,
        _index: i32,
        arrangement: *mut u64,
    ) -> tresult {
        if arrangement.is_null() {
            return kInvalidArgument;
        }
        unsafe { *arrangement = SpeakerArr::kStereo };
        kResultOk
    }

    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if size == kSample32 as i32 {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        0
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if setup.is_null() {
            return kInvalidArgument;
        }
        if let Ok(mut state) = self.state.lock() {
            state.rate = unsafe { (*setup).sampleRate }.max(1.0);
        }
        kResultOk
    }

    unsafe fn setProcessing(&self, state: TBool) -> tresult {
        if state == 0
            && let Ok(mut synth) = self.state.lock()
        {
            synth.voices = [None; VOICES];
        }
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        if data.is_null() || !self.active.load(Ordering::Acquire) {
            return kResultFalse;
        }
        let data = unsafe { &mut *data };
        if data.symbolicSampleSize != kSample32 as i32 || data.numSamples < 0 || data.numOutputs < 1
        {
            return kResultFalse;
        }
        // Like a plugin that writes its MIDI out without looking: both event lists must be
        // there in every block, even without notes (EZdrummer 3 crashed without; established
        // hosts always give them).
        if data.inputEvents.is_null() || data.outputEvents.is_null() {
            return kResultFalse;
        }
        let Ok(mut state) = self.state.lock() else {
            return kResultFalse;
        };
        let frames = usize::try_from(data.numSamples).unwrap_or(0).min(1 << 16);
        if !data.inputParameterChanges.is_null()
            && let Some(changes) = (unsafe { ComRef::from_raw(data.inputParameterChanges) })
        {
            for index in 0..unsafe { changes.getParameterCount() } {
                let queue = unsafe { changes.getParameterData(index) };
                let Some(queue) = (unsafe { ComRef::from_raw(queue) }) else {
                    continue;
                };
                let count = unsafe { queue.getPointCount() };
                if unsafe { queue.getParameterId() } != LEVEL || count == 0 {
                    continue;
                }
                let (mut offset, mut value) = (0, 0.0);
                if unsafe { queue.getPoint(count - 1, &mut offset, &mut value) } == kResultOk {
                    state.level = value.clamp(0.0, 1.0);
                }
            }
        }
        let mut events: Vec<Event> = Vec::new();
        if let Some(list) = unsafe { ComRef::from_raw(data.inputEvents) } {
            for index in 0..unsafe { list.getEventCount() } {
                let mut event: Event = unsafe { std::mem::zeroed() };
                if unsafe { list.getEvent(index, &mut event) } == kResultOk {
                    events.push(event);
                }
            }
        }
        let Some(output) = (unsafe { data.outputs.as_ref() }) else {
            return kResultFalse;
        };
        let channels = usize::try_from(output.numChannels.max(0)).unwrap_or(0);
        let mut next = 0;
        for frame in 0..frames {
            while let Some(event) = events.get(next) {
                if usize::try_from(event.sampleOffset).unwrap_or(0) > frame {
                    break;
                }
                state.handle(event);
                next += 1;
            }
            let sample = state.frame();
            for channel in 0..channels {
                let out = unsafe { *output.__field0.channelBuffers32.add(channel) };
                if !out.is_null() {
                    unsafe { *out.add(frame) = sample };
                }
            }
        }
        for event in events.get(next..).unwrap_or_default() {
            state.handle(event);
        }
        kResultOk
    }

    unsafe fn getTailSamples(&self) -> u32 {
        0
    }
}

/// The synthesizer's separate controller. As a JUCE plugin's, it knows its parameters
/// only once the host connected it to its component.
struct SynthController {
    connected: AtomicBool,
    level: AtomicU64,
}

impl SynthController {
    fn new() -> Self {
        Self {
            connected: AtomicBool::new(false),
            level: AtomicU64::new(0.5_f64.to_bits()),
        }
    }
}

impl Class for SynthController {
    type Interfaces = (IEditController, IConnectionPoint);
}

impl IPluginBaseTrait for SynthController {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IConnectionPointTrait for SynthController {
    unsafe fn connect(&self, other: *mut IConnectionPoint) -> tresult {
        self.connected.store(!other.is_null(), Ordering::Release);
        kResultOk
    }

    unsafe fn disconnect(&self, _other: *mut IConnectionPoint) -> tresult {
        self.connected.store(false, Ordering::Release);
        kResultOk
    }

    unsafe fn notify(&self, _message: *mut IMessage) -> tresult {
        kResultOk
    }
}

impl IEditControllerTrait for SynthController {
    unsafe fn setComponentState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getParameterCount(&self) -> i32 {
        i32::from(self.connected.load(Ordering::Acquire))
    }

    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        if index != 0 || info.is_null() || !self.connected.load(Ordering::Acquire) {
            return kInvalidArgument;
        }
        let info = unsafe { &mut *info };
        info.id = LEVEL;
        write_utf16(&mut info.title, "Level");
        write_utf16(&mut info.shortTitle, "Level");
        write_utf16(&mut info.units, "");
        info.stepCount = 0;
        info.defaultNormalizedValue = 0.5;
        info.unitId = 0;
        info.flags = kCanAutomate;
        kResultOk
    }

    unsafe fn getParamStringByValue(
        &self,
        id: ParamID,
        value_normalized: ParamValue,
        string: *mut String128,
    ) -> tresult {
        if id != LEVEL || string.is_null() {
            return kInvalidArgument;
        }
        write_utf16(unsafe { &mut *string }, &format!("{value_normalized:.2}"));
        kResultOk
    }

    unsafe fn getParamValueByString(
        &self,
        _id: ParamID,
        _string: *mut u16,
        _value_normalized: *mut ParamValue,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn normalizedParamToPlain(&self, _id: ParamID, normalized: ParamValue) -> ParamValue {
        normalized
    }

    unsafe fn plainParamToNormalized(&self, _id: ParamID, plain: ParamValue) -> ParamValue {
        plain
    }

    unsafe fn getParamNormalized(&self, id: ParamID) -> ParamValue {
        if id == LEVEL {
            f64::from_bits(self.level.load(Ordering::Acquire))
        } else {
            0.0
        }
    }

    unsafe fn setParamNormalized(&self, id: ParamID, value: ParamValue) -> tresult {
        if id != LEVEL {
            return kInvalidArgument;
        }
        self.level
            .store(value.clamp(0.0, 1.0).to_bits(), Ordering::Release);
        kResultOk
    }

    unsafe fn setComponentHandler(&self, _handler: *mut IComponentHandler) -> tresult {
        kResultOk
    }

    unsafe fn createView(&self, _name: FIDString) -> *mut IPlugView {
        std::ptr::null_mut()
    }
}

/// Hands out `object` as the interface `iid` asks for, or none.
fn give<C: Class>(object: ComWrapper<C>, iid: &[u8]) -> Option<*mut c_void> {
    macro_rules! try_as {
        ($($interface:ty),*) => {
            $(
                if iid == <$interface as Interface>::IID.as_slice() {
                    return object.to_com_ptr::<$interface>().map(|p| p.into_raw() as *mut c_void);
                }
            )*
        };
    }
    try_as!(
        IComponent,
        IAudioProcessor,
        IEditController,
        IConnectionPoint,
        FUnknown
    );
    None
}

/// Writes UTF-16 into a fixed VST3 string.
fn write_utf16(target: &mut [u16], text: &str) {
    let mut index = 0_usize;
    for character in text.encode_utf16() {
        if index.saturating_add(1) >= target.len() {
            break;
        }
        if let Some(slot) = target.get_mut(index) {
            *slot = character;
            index = index.saturating_add(1);
        }
    }
    if let Some(slot) = target.get_mut(index) {
        *slot = 0;
    }
}

/// The factory the library exports: the gain effect, the synthesizer and its controller.
struct TestFactory;

impl Class for TestFactory {
    type Interfaces = (IPluginFactory2,);
}

/// Each class: its id, category, name and sub-categories.
const CLASSES: [(TUID, &str, &str, &str); 3] = [
    (
        CLASS_ID,
        "Audio Module Class",
        "GuitarScore Test VST3 Gain",
        "Fx",
    ),
    (
        SYNTH_ID,
        "Audio Module Class",
        "GuitarScore Test VST3 Synth",
        "Instrument|Synth",
    ),
    (
        SYNTH_CONTROLLER_ID,
        "Component Controller Class",
        "GuitarScore Test VST3 Synth Controller",
        "",
    ),
];

impl IPluginFactory2Trait for TestFactory {
    unsafe fn getClassInfo2(&self, index: i32, info: *mut PClassInfo2) -> tresult {
        let Some(&(cid, category, name, sub)) = usize::try_from(index)
            .ok()
            .and_then(|index| CLASSES.get(index))
        else {
            return kInvalidArgument;
        };
        if info.is_null() {
            return kInvalidArgument;
        }
        let info = unsafe { &mut *info };
        info.cid = cid;
        info.cardinality = 2_147_483_647; // kManyInstances
        write_c_string(&mut info.category, category);
        write_c_string(&mut info.name, name);
        info.classFlags = 0;
        write_c_string(&mut info.subCategories, sub);
        write_c_string(&mut info.vendor, "GuitarScore");
        write_c_string(&mut info.version, "1.0.0");
        write_c_string(&mut info.sdkVersion, "VST 3.8.0");
        kResultOk
    }
}

impl IPluginFactoryTrait for TestFactory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        let info = unsafe { &mut *info };
        write_c_string(&mut info.vendor, "GuitarScore");
        write_c_string(&mut info.url, "https://github.com/Gerrit91/guitarscore");
        write_c_string(&mut info.email, "");
        info.flags = 16; // kUnicode
        kResultOk
    }

    unsafe fn countClasses(&self) -> i32 {
        CLASSES.len() as i32
    }

    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        let Some(&(cid, category, name, _)) = usize::try_from(index)
            .ok()
            .and_then(|index| CLASSES.get(index))
        else {
            return kInvalidArgument;
        };
        if info.is_null() {
            return kInvalidArgument;
        }
        let info = unsafe { &mut *info };
        info.cid = cid;
        info.cardinality = 2_147_483_647; // kManyInstances
        write_c_string(&mut info.category, category);
        write_c_string(&mut info.name, name);
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        object: *mut *mut c_void,
    ) -> tresult {
        if cid.is_null() || iid.is_null() || object.is_null() {
            return kInvalidArgument;
        }
        let cid = unsafe { std::slice::from_raw_parts(cid as *const u8, 16) };
        let iid = unsafe { std::slice::from_raw_parts(iid as *const u8, 16) };
        let id = |class: TUID| class.map(|byte| byte as u8);
        let made = if cid == id(SYNTH_ID) {
            Some(give(ComWrapper::new(TestSynth::new()), iid))
        } else if cid == id(SYNTH_CONTROLLER_ID) {
            Some(give(ComWrapper::new(SynthController::new()), iid))
        } else {
            None
        };
        if let Some(made) = made {
            return match made {
                Some(pointer) => {
                    unsafe { *object = pointer };
                    kResultOk
                }
                None => kNoInterface,
            };
        }
        if cid != id(CLASS_ID) {
            return kNoInterface;
        }
        let plugin = ComWrapper::new(TestPlugin::new());
        let raw = if iid == IComponent::IID.as_slice() {
            plugin
                .to_com_ptr::<IComponent>()
                .map(|pointer| pointer.into_raw() as *mut c_void)
        } else if iid == IAudioProcessor::IID.as_slice() {
            plugin
                .to_com_ptr::<IAudioProcessor>()
                .map(|pointer| pointer.into_raw() as *mut c_void)
        } else if iid == IEditController::IID.as_slice() {
            plugin
                .to_com_ptr::<IEditController>()
                .map(|pointer| pointer.into_raw() as *mut c_void)
        } else if iid == FUnknown::IID.as_slice() {
            plugin
                .to_com_ptr::<FUnknown>()
                .map(|pointer| pointer.into_raw() as *mut c_void)
        } else {
            None
        };
        match raw {
            Some(pointer) => {
                unsafe { *object = pointer };
                kResultOk
            }
            None => kNoInterface,
        }
    }
}

/// Writes a C string into a fixed `char8` array.
fn write_c_string(target: &mut [i8], text: &str) {
    let bytes = text.as_bytes();
    let length = target.len();
    for (index, slot) in target.iter_mut().enumerate() {
        if index.saturating_add(1) == length {
            *slot = 0;
            return;
        }
        *slot = bytes.get(index).copied().unwrap_or(0) as i8;
    }
}

// The exported entry points: a VST3 library's symbols, unmangled.

/// The library's plugin factory.
#[unsafe(no_mangle)]
pub extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(TestFactory)
        .to_com_ptr::<IPluginFactory2>()
        .and_then(|factory| factory.cast::<IPluginFactory>())
        .map(ComPtr::into_raw)
        .unwrap_or(std::ptr::null_mut())
}

/// Linux's module entry point.
#[unsafe(no_mangle)]
pub extern "C" fn ModuleEntry(_handle: *mut c_void) -> bool {
    true
}

/// Linux's module exit point.
#[unsafe(no_mangle)]
pub extern "C" fn ModuleExit() -> bool {
    true
}

/// Windows' init function.
#[unsafe(no_mangle)]
pub extern "system" fn InitDll() -> bool {
    true
}

/// Windows' exit function.
#[unsafe(no_mangle)]
pub extern "system" fn ExitDll() -> bool {
    true
}
