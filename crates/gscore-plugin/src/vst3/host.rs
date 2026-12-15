//! What GuitarScore answers when a VST3 plugin calls the host: the host application it is
//! initialized with, and the component handler its controller edits through. Requests are
//! noted in flags that the owner ([`crate::vst3::Effect`]) acts on later, on its own thread.
//!
//! UNSAFE EXCEPTION (docs/milestones/m24-design-plugin-hosting.md): these are the plugin's COM
//! interfaces.

#![allow(unsafe_code)]

use crate::log::plog;
use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use vst3::Steinberg::Vst::{
    IAttributeList,
    IAttributeList_::AttrID,
    IAttributeListTrait, IComponentHandler, IComponentHandler2, IComponentHandler2Trait,
    IComponentHandlerTrait, IHostApplication, IHostApplicationTrait, IMessage, IMessageTrait,
    ParamID, ParamValue,
    RestartFlags_::{
        kIoChanged, kLatencyChanged, kParamTitlesChanged, kParamValuesChanged, kReloadComponent,
    },
};
use vst3::Steinberg::Vst::{String128, TChar};
use vst3::Steinberg::{FUnknown, TBool, TUID, kInvalidArgument, kResultFalse, kResultOk, tresult};
use vst3::{Class, ComWrapper, Interface};

use super::write_string;

/// What a plugin asked for while GuitarScore was not looking, and what its editor changed.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    /// Deactivate and activate it again.
    pub(crate) restart: AtomicBool,
    /// Its parameters' list or ranges changed: read them again.
    pub(crate) params_changed: AtomicBool,
    /// Its latency changed: read it again.
    pub(crate) latency_changed: AtomicBool,
    /// Its settings changed (it was edited in its own window).
    pub(crate) dirty: AtomicBool,
    /// Values the plugin's editor set, not taken by the app yet.
    pub(crate) edits: Mutex<Vec<(u32, f64)>>,
}

/// The host application object every VST3 plugin is initialized with.
#[derive(Debug)]
pub(crate) struct HostApp;

impl Class for HostApp {
    type Interfaces = (IHostApplication,);
}

impl IHostApplicationTrait for HostApp {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        // SAFETY: the interface gives a writable string buffer.
        unsafe { write_string(name, crate::HOST_NAME) };
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        cid: *mut TUID,
        _iid: *mut TUID,
        object: *mut *mut c_void,
    ) -> tresult {
        // A plugin's editor asks the host for message objects to talk to its controller
        // (DPF and VSTGUI both do). The id it passes is the interface id of `IMessage`.
        if cid.is_null() || object.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: the interface gives a 16-byte class id pointer.
        let cid = unsafe { std::slice::from_raw_parts(cid as *const u8, 16) };
        plog!(
            "vst3 plugin asks the host for an object: {} ({})",
            cid.iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>(),
            if cid == IMessage::IID.as_slice() {
                "IMessage"
            } else if cid == IAttributeList::IID.as_slice() {
                "IAttributeList"
            } else {
                "not made"
            }
        );
        // Attribute lists too: a plugin may build one for itself.
        if cid == IAttributeList::IID.as_slice() {
            let list = ComWrapper::new(AttributeList::default());
            let Some(pointer) = list.to_com_ptr::<IAttributeList>() else {
                return kResultFalse;
            };
            // SAFETY: the interface gives a writable out pointer; the reference is ours.
            unsafe { *object = pointer.into_raw() as *mut c_void };
            return kResultOk;
        }
        if cid != IMessage::IID.as_slice() {
            // SAFETY: the interface gives a writable out pointer: nothing made.
            unsafe { *object = std::ptr::null_mut() };
            return kResultFalse;
        }
        let message = ComWrapper::new(HostMessage::new());
        let Some(pointer) = message.to_com_ptr::<IMessage>() else {
            return kResultFalse;
        };
        // SAFETY: the interface gives a writable out pointer; the reference is ours to give.
        unsafe { *object = pointer.into_raw() as *mut c_void };
        kResultOk
    }
}

/// A value in a host message's attribute list.
enum Value {
    Int(i64),
    Float(f64),
    String(String),
    Binary(Vec<u8>),
}

/// The attribute list of a host message: what a plugin's editor sets on its way to the
/// controller, and what the controller reads.
#[derive(Default)]
struct AttributeList {
    values: Mutex<BTreeMap<String, Value>>,
}

impl Class for AttributeList {
    type Interfaces = (IAttributeList,);
}

/// The attribute's name as text (an empty key for a null id).
fn key(id: AttrID) -> String {
    if id.is_null() {
        return String::new();
    }
    // SAFETY: the interface gives a zero-terminated string id.
    unsafe { CStr::from_ptr(id) }.to_string_lossy().into_owned()
}

impl IAttributeListTrait for AttributeList {
    unsafe fn setInt(&self, id: AttrID, value: i64) -> tresult {
        let Ok(mut values) = self.values.lock() else {
            return kResultFalse;
        };
        values.insert(key(id), Value::Int(value));
        kResultOk
    }

    unsafe fn getInt(&self, id: AttrID, value: *mut i64) -> tresult {
        if value.is_null() {
            return kInvalidArgument;
        }
        let Ok(values) = self.values.lock() else {
            return kResultFalse;
        };
        match values.get(&key(id)) {
            Some(Value::Int(held)) => {
                // SAFETY: the interface gives a writable out pointer.
                unsafe { *value = *held };
                kResultOk
            }
            _ => kResultFalse,
        }
    }

    unsafe fn setFloat(&self, id: AttrID, value: f64) -> tresult {
        if !value.is_finite() {
            return kInvalidArgument;
        }
        let Ok(mut values) = self.values.lock() else {
            return kResultFalse;
        };
        values.insert(key(id), Value::Float(value));
        kResultOk
    }

    unsafe fn getFloat(&self, id: AttrID, value: *mut f64) -> tresult {
        if value.is_null() {
            return kInvalidArgument;
        }
        let Ok(values) = self.values.lock() else {
            return kResultFalse;
        };
        match values.get(&key(id)) {
            Some(Value::Float(held)) => {
                // SAFETY: the interface gives a writable out pointer.
                unsafe { *value = *held };
                kResultOk
            }
            _ => kResultFalse,
        }
    }

    unsafe fn setString(&self, id: AttrID, text: *const TChar) -> tresult {
        if text.is_null() {
            return kInvalidArgument;
        }
        let mut characters = Vec::new();
        for index in 0..4096_usize {
            // SAFETY: the interface gives a zero-terminated UTF-16 string.
            let character = unsafe { *text.add(index) };
            if character == 0 {
                break;
            }
            characters.push(character);
        }
        let Ok(mut values) = self.values.lock() else {
            return kResultFalse;
        };
        values.insert(
            key(id),
            Value::String(String::from_utf16_lossy(&characters)),
        );
        kResultOk
    }

    unsafe fn getString(&self, id: AttrID, text: *mut TChar, size_in_bytes: u32) -> tresult {
        if text.is_null() || size_in_bytes < 2 {
            return kInvalidArgument;
        }
        let Ok(values) = self.values.lock() else {
            return kResultFalse;
        };
        let Some(Value::String(held)) = values.get(&key(id)) else {
            return kResultFalse;
        };
        let capacity = usize::try_from(size_in_bytes).unwrap_or(0) / 2;
        let mut written = 0_usize;
        for character in held.encode_utf16() {
            if written.saturating_add(1) >= capacity {
                break;
            }
            // SAFETY: `capacity` characters fit in the caller's buffer.
            unsafe { *text.add(written) = character };
            written = written.saturating_add(1);
        }
        // SAFETY: one slot is left for the terminator (capacity >= 1).
        unsafe { *text.add(written) = 0 };
        kResultOk
    }

    unsafe fn setBinary(&self, id: AttrID, data: *const c_void, size_in_bytes: u32) -> tresult {
        let size = usize::try_from(size_in_bytes).unwrap_or(0);
        if data.is_null() || size > (1 << 20) {
            return kInvalidArgument;
        }
        // SAFETY: the interface gives `size` readable bytes.
        let bytes = unsafe { std::slice::from_raw_parts(data as *const u8, size) }.to_vec();
        let Ok(mut values) = self.values.lock() else {
            return kResultFalse;
        };
        values.insert(key(id), Value::Binary(bytes));
        kResultOk
    }

    unsafe fn getBinary(
        &self,
        id: AttrID,
        data: *mut *const c_void,
        size_in_bytes: *mut u32,
    ) -> tresult {
        if data.is_null() || size_in_bytes.is_null() {
            return kInvalidArgument;
        }
        let Ok(values) = self.values.lock() else {
            return kResultFalse;
        };
        let Some(Value::Binary(held)) = values.get(&key(id)) else {
            return kResultFalse;
        };
        // SAFETY: the interface gives writable out pointers; the bytes stay alive in the
        // map while the message lives, and the plugin reads them before returning.
        unsafe {
            *data = held.as_ptr() as *const c_void;
            *size_in_bytes = u32::try_from(held.len()).unwrap_or(u32::MAX);
        }
        kResultOk
    }
}

/// A host message a plugin's editor sends to its controller.
struct HostMessage {
    id: Mutex<CString>,
    attributes: ComWrapper<AttributeList>,
}

impl HostMessage {
    fn new() -> Self {
        Self {
            id: Mutex::new(CString::new("").unwrap_or_default()),
            attributes: ComWrapper::new(AttributeList::default()),
        }
    }
}

impl Class for HostMessage {
    type Interfaces = (IMessage,);
}

impl IMessageTrait for HostMessage {
    unsafe fn getMessageID(&self) -> *const i8 {
        self.id
            .lock()
            .map(|id| id.as_ptr())
            .unwrap_or(std::ptr::null())
    }

    unsafe fn setMessageID(&self, id: *const i8) {
        if id.is_null() {
            return;
        }
        // SAFETY: the interface gives a zero-terminated message id.
        let text = unsafe { CStr::from_ptr(id) };
        if let Ok(mut held) = self.id.lock() {
            *held = text.to_owned();
        }
    }

    unsafe fn getAttributes(&self) -> *mut IAttributeList {
        // A borrowed pointer: the attribute list lives in this message, and the plugin does
        // not release what `getAttributes` hands it.
        self.attributes
            .as_com_ref::<IAttributeList>()
            .map(|reference| reference.as_ptr())
            .unwrap_or(std::ptr::null_mut())
    }
}

/// The host's component handler: parameter edits from the plugin's own editor, and its
/// restart requests.
#[derive(Debug)]
pub(crate) struct Handler {
    pub(crate) shared: Arc<Shared>,
}

impl Class for Handler {
    type Interfaces = (IComponentHandler, IComponentHandler2);
}

/// How many knob changes the host log keeps (the first ones of a host process).
const LOGGED_EDITS: usize = 30;

/// Whether this is one of the first [`LOGGED_EDITS`] edit calls of the process.
fn log_edit() -> bool {
    static EDITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    crate::log::enabled() && EDITS.fetch_add(1, Ordering::Relaxed) < LOGGED_EDITS
}

impl IComponentHandlerTrait for Handler {
    unsafe fn beginEdit(&self, id: ParamID) -> tresult {
        if log_edit() {
            plog!("vst3 plugin: beginEdit {id}");
        }
        kResultOk
    }

    unsafe fn performEdit(&self, id: ParamID, value: ParamValue) -> tresult {
        if log_edit() {
            plog!("vst3 plugin: performEdit {id} = {value}");
        }
        if value.is_finite() {
            let value = value.clamp(0.0, 1.0);
            let mut edits = self
                .shared
                .edits
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if edits.len() < 4096 {
                edits.push((id, value));
            }
            self.shared.dirty.store(true, Ordering::Release);
        }
        kResultOk
    }

    unsafe fn endEdit(&self, id: ParamID) -> tresult {
        if log_edit() {
            plog!("vst3 plugin: endEdit {id}");
        }
        kResultOk
    }

    unsafe fn restartComponent(&self, flags: i32) -> tresult {
        plog!("vst3 plugin: restartComponent {flags:#x}");
        if flags & kLatencyChanged != 0 {
            self.shared.latency_changed.store(true, Ordering::Release);
        }
        if flags & (kParamValuesChanged | kParamTitlesChanged) != 0 {
            self.shared.params_changed.store(true, Ordering::Release);
        }
        if flags & (kIoChanged | kLatencyChanged | kReloadComponent) != 0 {
            // The plugin needs its sound made again around it (buses, latency, reload).
            // Not for changed note expressions: they are only to be read again, and
            // Padshop asks so with every preset (2026-12-02: each a restart, its sound
            // cut off); established hosts restart only on these flags.
            self.shared.restart.store(true, Ordering::Release);
        }
        kResultOk
    }
}

impl IComponentHandler2Trait for Handler {
    unsafe fn setDirty(&self, state: TBool) -> tresult {
        if log_edit() {
            plog!("vst3 plugin: setDirty {state}");
        }
        if state != 0 {
            self.shared.dirty.store(true, Ordering::Release);
        }
        kResultOk
    }

    unsafe fn requestOpenEditor(&self, _name: *const i8) -> tresult {
        plog!("vst3 plugin: requestOpenEditor");
        // The user opens the editor from GuitarScore, where the block says it has one.
        kResultOk
    }

    unsafe fn startGroupEdit(&self) -> tresult {
        kResultOk
    }

    unsafe fn finishGroupEdit(&self) -> tresult {
        kResultOk
    }
}

/// A host application object, boxed for `IPluginBase::initialize`, and the pointer to give.
pub(crate) fn host_context() -> (ComWrapper<HostApp>, *mut FUnknown) {
    let app = ComWrapper::new(HostApp);
    let pointer = app
        .as_com_ref::<FUnknown>()
        .map(|reference| reference.as_ptr())
        .unwrap_or(std::ptr::null_mut());
    (app, pointer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unnecessary_cast)] // The bindings' enum types differ between platforms.
    fn only_a_reload_new_buses_or_latency_restart_the_plugin() {
        use vst3::Steinberg::Vst::RestartFlags_::kNoteExpressionChanged;
        let shared = Arc::new(Shared::default());
        let handler = Handler {
            shared: Arc::clone(&shared),
        };
        // Changed note expressions are only read again (Padshop asks with every preset).
        // SAFETY: a plain call on the host's own handler.
        let _ = unsafe { handler.restartComponent(kNoteExpressionChanged as i32) };
        assert!(!shared.restart.load(Ordering::Acquire));
        for flag in [kIoChanged, kLatencyChanged, kReloadComponent] {
            shared.restart.store(false, Ordering::Release);
            // SAFETY: as above.
            let _ = unsafe { handler.restartComponent(flag as i32) };
            assert!(shared.restart.load(Ordering::Acquire), "{flag:#x}");
        }
    }
}
