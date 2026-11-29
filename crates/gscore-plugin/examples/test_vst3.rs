//! GuitarScore's test VST3 plugin: a gain effect with one parameter ("Gain", 0 to 1
//! normalized, plain 0 to 2), settings (the gain) and a fixed latency, so VST3 hosting can
//! be tested without any plugin installed. Built by `cargo test` as a cdylib example, never
//! shipped.
//!
//! UNSAFE EXCEPTION (owner's approval for VST3, design note `docs/plugin-hosting.md`): a
//! VST3 library must export `GetPluginFactory` and its module entry points unmangled, and
//! every plugin method is a COM vtable call. The symbols are declared at the bottom; the
//! COM classes use the `vst3` crate's wrappers.
#![allow(unsafe_code)]
// A test fixture that mirrors the VST3 ABI: its unsafe calls are the plugin's own
// interface implementation, not application code. Every other `unsafe` file keeps its
// SAFETY comments (docs/plugin-hosting.md).
#![allow(clippy::undocumented_unsafe_blocks, unsafe_op_in_unsafe_fn)]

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
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use vst3::Steinberg::Vst::{
    AudioBusBuffers, BusDirections_::kInput, BusInfo, BusTypes_::kMain, IAudioProcessor,
    IAudioProcessorTrait, IComponent, IComponentHandler, IComponentTrait, IEditController,
    IEditControllerTrait, IParamValueQueueTrait, IParameterChangesTrait, MediaTypes_::kAudio,
    ParamID, ParamValue, ParameterInfo, ParameterInfo_::ParameterFlags_::kCanAutomate, ProcessData,
    ProcessSetup, RoutingInfo, SpeakerArr, String128, SymbolicSampleSizes_::kSample32,
};
use vst3::Steinberg::{
    FIDString, FUnknown, IBStream, IBStreamTrait, IPlugView, IPluginBaseTrait, IPluginFactory,
    IPluginFactoryTrait, PClassInfo, PFactoryInfo, TBool, TUID, kInvalidArgument, kNoInterface,
    kNotImplemented, kResultFalse, kResultOk, kResultTrue, tresult,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, Interface};

/// The plugin's class id (any 16 bytes, stable for the tests).
const CLASS_ID: TUID = [
    b'T' as i8, b'G' as i8, b'a' as i8, b'i' as i8, b'n' as i8, 0x56, 0x53, 0x54, 0x33, 0, 0, 0, 0,
    0, 0, 1,
];
/// The gain parameter's id.
const GAIN: ParamID = 1;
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

/// The factory the library exports: one class, our test plugin.
struct TestFactory;

impl Class for TestFactory {
    type Interfaces = (IPluginFactory,);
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
        1
    }

    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        if index != 0 || info.is_null() {
            return kInvalidArgument;
        }
        let info = unsafe { &mut *info };
        info.cid = CLASS_ID;
        info.cardinality = 2_147_483_647; // kManyInstances
        write_c_string(&mut info.category, "Audio Module Class");
        write_c_string(&mut info.name, "GuitarScore Test VST3 Gain");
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
        let expected: [u8; 16] = CLASS_ID.map(|byte| byte as u8);
        if cid != expected {
            return kNoInterface;
        }
        let iid = unsafe { std::slice::from_raw_parts(iid as *const u8, 16) };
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
        .to_com_ptr::<IPluginFactory>()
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
