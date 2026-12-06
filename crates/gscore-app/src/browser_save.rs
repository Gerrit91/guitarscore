//! The browser's save dialog through the File System Access API (Chrome, Edge), for saves
//! and exports.
//!
//! The dialog is opened when the person asks to save, in the call of their gesture (a
//! browser only shows it then), and the file it chose is kept by name. The bytes are written
//! when the background save has them: the browser truncates the file and writes it when the
//! stream closes, so a failed save never leaves half a file.
//!
//! A browser without the API (Firefox, Safari), or one that refuses the dialog, saves as
//! before: the file downloads. A dialog the person cancels saves nothing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use js_sys::{Array, Function, Object, Promise, Reflect};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

thread_local! {
    /// The files picked for saving in this page, by the name the app knows them as. A handle
    /// stays usable for the life of the page, so a second Save writes the same file without
    /// asking again.
    static HANDLES: RefCell<HashMap<PathBuf, JsValue>> = RefCell::new(HashMap::new());
}

/// The save dialog for a file named `name` with `extension`, if the browser has one. The
/// call must happen while the person's gesture is still active; any failure to open it is
/// `None`, and the save downloads instead.
pub(crate) fn ask(name: &str, extension: &str, description: &str) -> Option<Promise> {
    let window = web_sys::window()?;
    let picker = Reflect::get(&window, &JsValue::from_str("showSaveFilePicker"))
        .ok()?
        .dyn_into::<Function>()
        .ok()?;
    let options = Object::new();
    set(&options, "suggestedName", &JsValue::from_str(name)).ok()?;
    let accept = Object::new();
    set(
        &accept,
        "application/octet-stream",
        &Array::of1(&JsValue::from_str(&format!(".{extension}"))),
    )
    .ok()?;
    let kind = Object::new();
    set(&kind, "description", &JsValue::from_str(description)).ok()?;
    set(&kind, "accept", &accept).ok()?;
    set(&options, "types", &Array::of1(&kind)).ok()?;
    picker
        .call1(&window, &options)
        .ok()?
        .dyn_into::<Promise>()
        .ok()
}

/// Remembers `handle` as the file the app calls `path`.
pub(crate) fn keep(path: &Path, handle: &JsValue) {
    let _ = HANDLES.with(|handles| {
        handles
            .borrow_mut()
            .insert(path.to_path_buf(), handle.clone())
    });
}

/// The file remembered for `path`, if one was picked.
pub(crate) fn handle(path: &Path) -> Option<JsValue> {
    HANDLES.with(|handles| handles.borrow().get(path).cloned())
}

/// The file remembered for `path`, forgotten: an export asks again each time.
pub(crate) fn take(path: &Path) -> Option<JsValue> {
    HANDLES.with(|handles| handles.borrow_mut().remove(path))
}

/// The name the person gave the file in the dialog (they may rename the suggestion).
pub(crate) fn file_name(handle: &JsValue) -> Option<String> {
    Reflect::get(handle, &JsValue::from_str("name"))
        .ok()
        .and_then(|name| name.as_string())
        .filter(|name| !name.trim().is_empty())
}

/// Whether `error` is the person closing the dialog (no save was asked for), rather than the
/// browser refusing to show it (the save then downloads).
pub(crate) fn cancelled(error: &JsValue) -> bool {
    Reflect::get(error, &JsValue::from_str("name"))
        .ok()
        .and_then(|name| name.as_string())
        .is_some_and(|name| name == "AbortError")
}

/// Writes `bytes` through the picked file's handle.
pub(crate) async fn write(handle: &JsValue, bytes: &[u8]) -> Result<(), String> {
    let writable = await_call(handle, "createWritable", None).await?;
    let data: JsValue = js_sys::Uint8Array::from(bytes).into();
    await_call(&writable, "write", Some(&data)).await?;
    await_call(&writable, "close", None).await?;
    Ok(())
}

/// A property of a JavaScript object, set for a call's options.
fn set(target: &Object, key: &str, value: &JsValue) -> Result<(), JsValue> {
    Reflect::set(target, &JsValue::from_str(key), value).map(|_| ())
}

/// Calls `target.method(arg)` and awaits the promise it answers.
pub(crate) async fn await_call(
    target: &JsValue,
    method: &str,
    arg: Option<&JsValue>,
) -> Result<JsValue, String> {
    let function: Function = Reflect::get(target, &JsValue::from_str(method))
        .map_err(describe)?
        .dyn_into()
        .map_err(|_| format!("the browser's {method} is not a function"))?;
    let value = match arg {
        Some(arg) => function.call1(target, arg),
        None => function.call0(target),
    }
    .map_err(describe)?;
    let promise: Promise = value
        .dyn_into()
        .map_err(|_| format!("the browser's {method} answered no promise"))?;
    JsFuture::from(promise).await.map_err(describe)
}

/// A JavaScript error's text for the person (its message when it is an error).
pub(crate) fn describe(error: JsValue) -> String {
    Reflect::get(&error, &JsValue::from_str("message"))
        .ok()
        .and_then(|message| message.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}
