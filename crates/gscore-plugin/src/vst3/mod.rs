//! VST3 hosting (M24 step 6, owner 2026-11-29).
//!
//! UNSAFE EXCEPTION (design note `docs/milestones/m24-design-plugin-hosting.md`, owner approved
//! 2026-11-29): every call into a VST3 plugin goes through a COM interface, and the generated
//! bindings are raw pointers and virtual tables. Opening the library, creating objects, calling
//! them and implementing the host's own COM objects cannot be written in safe Rust. Each file under
//! `src/vst3/` says so at the top; every `unsafe` block keeps its `SAFETY` comment, and a plugin
//! that crashes is contained by the host process.
//!
//! The interfaces come from the `vst3` crate (coupler-rs, MIT OR Apache-2.0): the
//! bindings only. The VST 3 SDK itself is MIT since 3.8 (2025). Everything that is a host
//! decision (buses, parameter changes, state, the editor's window) is ours here.

#![allow(unsafe_code)]

#[cfg(target_os = "macos")]
mod cocoa;
mod effect;
mod host;
mod module;
#[cfg(any(windows, target_os = "macos"))]
mod native;
#[cfg(not(any(unix, windows)))]
mod no_editor;
mod stream;
#[cfg(windows)]
mod win32;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11;

/// The editor's window on this platform.
#[cfg(any(windows, target_os = "macos"))]
use native::Editor;
#[cfg(all(unix, not(target_os = "macos")))]
use x11::Editor;

pub(crate) use effect::{Effect, Processor};
pub(crate) use module::Module;

use std::ffi::c_void;

use vst3::ComPtr;
use vst3::Steinberg::IPlugView;
use vst3::Steinberg::Vst::{IEditController, IEditControllerTrait, ParamValue, String128};
use vst3::Steinberg::{char8, int64, kResultOk, tresult};

/// The longest state blob a plugin may write or read (64 MiB, as for CLAP).
const MAX_STATE: usize = 64 << 20;
/// A plugin's parameter changes carried with one block; more are dropped.
const MAX_PENDING: usize = 256;

/// The plugin's editor as the host makes it.
#[cfg(any(unix, windows))]
const VIEW_NAME: &[u8] = b"editor\0";

/// The plugin's view, made by its controller ("editor").
#[cfg(any(unix, windows))]
fn create_view(controller: &ComPtr<IEditController>) -> Option<ComPtr<IPlugView>> {
    // SAFETY: the controller is live; `VIEW_NAME` is a zero-terminated id string.
    let raw = unsafe { controller.createView(VIEW_NAME.as_ptr() as *const i8) };
    // SAFETY: a non-null answer is a view with one reference for us.
    unsafe { ComPtr::from_raw(raw) }
}

/// Whether a VST3 call succeeded (`kResultOk` is 0; some plugins answer `kResultTrue`).
fn ok(result: tresult) -> bool {
    result >= kResultOk
}

/// The bytes of a fixed-size VST3 C string (`char8`), up to its first zero, as text.
fn c_string(bytes: &[char8]) -> String {
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    let bytes: Vec<u8> = bytes
        .get(..end)
        .unwrap_or_default()
        .iter()
        .map(|&byte| byte as u8)
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The text of a fixed-size UTF-16 VST3 string, up to its first zero.
fn w_string(chars: &[u16]) -> String {
    let end = chars.iter().position(|&c| c == 0).unwrap_or(chars.len());
    String::from_utf16_lossy(chars.get(..end).unwrap_or_default())
}

/// Writes `text` into a VST3 UTF-16 string buffer, zero-terminated and cut to fit.
///
/// SAFETY: `target` must be null or point to a writable `String128` for the call.
unsafe fn write_string(target: *mut String128, text: &str) {
    if target.is_null() {
        return;
    }
    // SAFETY: the caller promises a writable `String128`.
    let slots = unsafe { &mut *target };
    let mut index = 0_usize;
    for character in text.encode_utf16() {
        if index.saturating_add(1) >= slots.len() {
            break;
        }
        if let Some(slot) = slots.get_mut(index) {
            *slot = character;
            index = index.saturating_add(1);
        } else {
            break;
        }
    }
    if let Some(slot) = slots.get_mut(index) {
        *slot = 0;
    }
}

/// A parameter id and the normalized value it takes from the next block.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pending {
    pub(crate) id: u32,
    pub(crate) value: f64,
}

impl Pending {
    /// The value in range; a value that is not a number is dropped.
    pub(crate) fn checked(id: u32, value: ParamValue) -> Option<Self> {
        value.is_finite().then(|| Self {
            id,
            value: value.clamp(0.0, 1.0),
        })
    }
}

/// Copies `bytes` into a byte buffer given as a void pointer.
///
/// SAFETY: `destination` must be null or writable for `bytes.len()` bytes.
unsafe fn write_bytes(destination: *mut c_void, bytes: &[u8]) -> usize {
    if destination.is_null() || bytes.is_empty() {
        return 0;
    }
    // SAFETY: the caller promises room for `bytes.len()` bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), destination as *mut u8, bytes.len());
    }
    bytes.len()
}

/// Reads `len` bytes from a byte buffer given as a void pointer.
///
/// SAFETY: `source` must be null or readable for `len` bytes.
unsafe fn read_bytes(source: *const c_void, len: usize) -> Vec<u8> {
    if source.is_null() || len == 0 {
        return Vec::new();
    }
    // SAFETY: the caller promises `len` readable bytes.
    unsafe { std::slice::from_raw_parts(source as *const u8, len) }.to_vec()
}

/// A zeroed `Copy` struct of the interface, to pass as an out parameter.
fn zeroed<T: Copy>() -> T {
    // SAFETY: every VST3 info struct is plain old data; all-zero is its empty value.
    unsafe { std::mem::zeroed() }
}

/// A sample count as VST3's `int32`, saturating.
fn samples_i32(frames: usize) -> i32 {
    i32::try_from(frames).unwrap_or(i32::MAX)
}

/// An `int64` position from a length, saturating.
fn length_i64(len: usize) -> int64 {
    int64::try_from(len).unwrap_or(int64::MAX)
}
