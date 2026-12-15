//! A memory `IBStream` for VST3 state: a plugin writes its settings into it or reads them
//! back from it.
//!
//! UNSAFE EXCEPTION (docs/milestones/m24-design-plugin-hosting.md): the methods are the plugin's
//! COM interface, called with raw pointers.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::{Arc, Mutex, PoisonError};

use vst3::Steinberg::{IBStream, IBStreamTrait, int32, int64, kResultFalse, kResultOk, tresult};
use vst3::{Class, ComPtr, ComWrapper};

use super::{MAX_STATE, length_i64, read_bytes, write_bytes};

/// Stream seek modes, as `IBStream` numbers them.
const SEEK_SET: int32 = 0;
const SEEK_CUR: int32 = 1;
const SEEK_END: int32 = 2;

/// A plugin's settings in memory. Write it, then take the bytes; or give it bytes to read.
/// Clones share the same bytes, so the wrapper handed to the plugin stays connected to
/// this handle.
#[derive(Debug, Clone)]
pub(crate) struct MemoryStream {
    /// The bytes, and where the next read or write starts.
    inner: Arc<Mutex<(Vec<u8>, usize)>>,
}

impl MemoryStream {
    /// An empty stream to write into.
    pub(crate) fn empty() -> Self {
        Self::of(Vec::new())
    }

    /// A stream over `bytes` to read from.
    pub(crate) fn reading(bytes: &[u8]) -> Self {
        Self::of(bytes.to_vec())
    }

    fn of(bytes: Vec<u8>) -> Self {
        Self {
            inner: Arc::new(Mutex::new((bytes, 0))),
        }
    }

    /// The bytes written to it (or its initial bytes).
    pub(crate) fn bytes(&self) -> Vec<u8> {
        self.inner
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .0
            .clone()
    }

    /// The stream as a COM pointer the plugin may use. The wrapper shares these bytes.
    pub(crate) fn to_com(&self) -> Option<ComPtr<IBStream>> {
        ComWrapper::new(self.clone()).to_com_ptr::<IBStream>()
    }
}

impl Class for MemoryStream {
    type Interfaces = (IBStream,);
}

impl IBStreamTrait for MemoryStream {
    unsafe fn read(
        &self,
        buffer: *mut c_void,
        num_bytes: int32,
        num_bytes_read: *mut int32,
    ) -> tresult {
        let wanted = usize::try_from(num_bytes).unwrap_or(0);
        let mut held = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let (bytes, at) = &mut *held;
        let available = bytes.len().saturating_sub(*at);
        let count = wanted.min(available);
        let start = (*at).min(bytes.len());
        let chunk = bytes
            .get(start..start.saturating_add(count))
            .unwrap_or_default();
        // SAFETY: `count` is never more than the bytes the plugin asked for, and the
        // caller owns room for that many.
        let written = unsafe { write_bytes(buffer, chunk) };
        *at = at.saturating_add(written);
        if !num_bytes_read.is_null() {
            // SAFETY: the interface gives a writable out pointer.
            unsafe { *num_bytes_read = int32::try_from(written).unwrap_or(int32::MAX) };
        }
        kResultOk
    }

    unsafe fn write(
        &self,
        buffer: *mut c_void,
        num_bytes: int32,
        num_bytes_written: *mut int32,
    ) -> tresult {
        let count = usize::try_from(num_bytes).unwrap_or(0);
        if count > MAX_STATE {
            return kResultFalse;
        }
        // SAFETY: the interface gives `count` readable bytes.
        let data = unsafe { read_bytes(buffer, count) };
        let mut held = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let (bytes, at) = &mut *held;
        let end = at.saturating_add(data.len());
        if end > MAX_STATE {
            return kResultFalse;
        }
        if end > bytes.len() {
            bytes.resize(end, 0);
        }
        match bytes.get_mut(*at..end) {
            Some(target) => target.copy_from_slice(&data),
            None => return kResultFalse,
        }
        *at = end;
        if !num_bytes_written.is_null() {
            // SAFETY: the interface gives a writable out pointer.
            unsafe { *num_bytes_written = int32::try_from(data.len()).unwrap_or(int32::MAX) };
        }
        kResultOk
    }

    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let mut held = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        let (bytes, at) = &mut *held;
        let len = length_i64(bytes.len());
        let base = match mode {
            SEEK_SET => 0,
            SEEK_CUR => length_i64(*at),
            SEEK_END => len,
            _ => return kResultFalse,
        };
        let Some(target) = base.checked_add(pos) else {
            return kResultFalse;
        };
        if target < 0 || target > len {
            // Beyond the end is beyond what VST3 plugins ask of a state stream.
            return kResultFalse;
        }
        *at = usize::try_from(target).unwrap_or(usize::MAX);
        if !result.is_null() {
            // SAFETY: the interface gives a writable out pointer.
            unsafe { *result = target };
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        let held = self.inner.lock().unwrap_or_else(PoisonError::into_inner);
        if !pos.is_null() {
            // SAFETY: the interface gives a writable out pointer.
            unsafe { *pos = length_i64(held.1) };
        }
        kResultOk
    }
}
