//! Finding and downloading the browser build's SoundFont, with progress.
//!
//! The site writes `assets/soundfonts/soundfont.json` (by `cargo xtask web`):
//! `{"url": "...", "name": "...", "bytes": N, "sha256": "..."}`. The URL is versioned, so a
//! new font is a new file. A site assembled by hand may still put `default.sf2` there;
//! without either, playback has no sound and says so.
//!
//! The body is read as a stream so the toolbar can show real progress: a 5 MB font over a
//! slow connection must not look stuck. The chunks stay JavaScript arrays and are joined
//! there: copied into the app's wasm memory, the font would grow it for good
//! (wasm memory never shrinks), only to be copied out again for the worklet.

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::{ReadableStreamDefaultReader, Response};

/// The manifest written by the build.
pub(crate) const MANIFEST_URL: &str = "assets/soundfonts/soundfont.json";
/// Each recorded drum kit's file on the site, written by the build.
const DRUM_KITS_URL: &str = "assets/drum-kits/drum-kits.json";
/// A SoundFont a hand-assembled site may provide instead.
pub(crate) const FALLBACK_URL: &str = "assets/soundfonts/default.sf2";
/// A damaged manifest cannot make the browser allocate without bound.
const MAX_SOUNDFONT_BYTES: u64 = 64 * 1024 * 1024;

/// A downloaded SoundFont and what the manifest called it.
pub(crate) struct Loaded {
    /// The file's bytes, in a JavaScript array whose buffer can be transferred.
    pub(crate) bytes: js_sys::Uint8Array,
    /// The name to show ("GeneralUser GS 2.0.3"), or "SoundFont".
    pub(crate) name: String,
}

/// Downloads the site's SoundFont, calling `progress(done, total)` as bytes arrive.
pub(crate) async fn download(mut progress: impl FnMut(u64, u64)) -> Result<Loaded, String> {
    let (url, name, announced) = manifest()
        .await
        .unwrap_or_else(|| (FALLBACK_URL.to_owned(), "SoundFont".to_owned(), 0));
    // The manifest names a file next to itself. A hand-written site may give a full URL.
    let url = if url.contains('/') {
        url
    } else {
        format!("assets/soundfonts/{url}")
    };
    let bytes = download_file(&url, announced, &mut progress).await?;
    Ok(Loaded { bytes, name })
}

/// Downloads the recorded drum kit `file` (`MuldjordKit.gsdk`), whose name on the site
/// (`drum-kits.json`) carries its version.
pub(crate) async fn download_drum_kit(file: &str) -> Result<js_sys::Uint8Array, String> {
    let kits = json(DRUM_KITS_URL)
        .await
        .ok_or("the site has no drum kits")?;
    let url = kits
        .dyn_ref::<js_sys::Object>()
        .and_then(|kits| field(kits, file)?.as_string())
        .ok_or_else(|| format!("the site does not have {file}"))?;
    download_file(&format!("assets/drum-kits/{url}"), 0, &mut |_, _| {}).await
}

/// Downloads `url`, of `announced` bytes (0: unknown).
async fn download_file(
    url: &str,
    announced: u64,
    progress: &mut impl FnMut(u64, u64),
) -> Result<js_sys::Uint8Array, String> {
    let response = fetch(url).await?;
    let total = if announced > 0 {
        announced
    } else {
        content_length(&response).unwrap_or(0)
    };
    if total > MAX_SOUNDFONT_BYTES {
        return Err(format!("the file is too large ({total} bytes)"));
    }
    progress(0, total);
    read_body(&response, total, progress).await
}

/// The JSON at `url`.
async fn json(url: &str) -> Option<JsValue> {
    let response = fetch(url).await.ok()?;
    JsFuture::from(response.json().ok()?).await.ok()
}

/// The manifest's URL, name and size, if the site has a valid one.
async fn manifest() -> Option<(String, String, u64)> {
    let value = json(MANIFEST_URL).await?;
    let object = value.dyn_ref::<js_sys::Object>()?;
    let url = field(object, "url")?.as_string()?;
    let name = field(object, "name")
        .and_then(|value| value.as_string())
        .unwrap_or_else(|| "SoundFont".to_owned());
    let bytes = field(object, "bytes")
        .and_then(|value| value.as_f64())
        .filter(|bytes| bytes.is_finite() && *bytes > 0.0)
        .map(|bytes| u64::try_from(bytes as u128).unwrap_or(0))
        .unwrap_or(0);
    (!url.is_empty()).then_some((url, name, bytes))
}

async fn fetch(url: &str) -> Result<Response, String> {
    let window = web_sys::window().ok_or_else(|| "there is no browser window".to_owned())?;
    let fetched = JsFuture::from(window.fetch_with_str(url))
        .await
        .map_err(|_| format!("cannot fetch {url}"))?;
    let response: Response = fetched.unchecked_into();
    if !response.ok() {
        return Err(format!("the site does not have {url}"));
    }
    Ok(response)
}

fn content_length(response: &Response) -> Option<u64> {
    response
        .headers()
        .get("content-length")
        .ok()
        .flatten()
        .and_then(|value| value.parse::<u64>().ok())
}

/// Reads the response body in chunks, reporting progress. A body that pauses (a slow
/// network) simply waits; there is no timer in a wasm task.
async fn read_body(
    response: &Response,
    total: u64,
    progress: &mut impl FnMut(u64, u64),
) -> Result<js_sys::Uint8Array, String> {
    let Some(body) = response.body() else {
        return Err("the download has no body".to_owned());
    };
    let reader: ReadableStreamDefaultReader = body
        .get_reader()
        .dyn_into()
        .map_err(|_| "cannot read the download".to_owned())?;
    let chunks = js_sys::Array::new();
    let mut length: u32 = 0;
    loop {
        let chunk = JsFuture::from(reader.read())
            .await
            .map_err(|_| "the download failed".to_owned())?;
        let object = chunk
            .dyn_ref::<js_sys::Object>()
            .ok_or_else(|| "the download sent nonsense".to_owned())?;
        if field(object, "done")
            .and_then(|done| done.as_bool())
            .unwrap_or(false)
        {
            break;
        }
        let value = field(object, "value").ok_or_else(|| "the download sent no data".to_owned())?;
        let array: js_sys::Uint8Array = value
            .dyn_into()
            .map_err(|_| "the download sent nonsense".to_owned())?;
        length = length.saturating_add(array.length());
        if u64::from(length) > MAX_SOUNDFONT_BYTES {
            return Err("the file is too large".to_owned());
        }
        chunks.push(&array);
        progress(u64::from(length), total);
    }
    if length == 0 {
        return Err("the file is empty".to_owned());
    }
    // One array of the whole file, joined on the JavaScript side.
    let bytes = js_sys::Uint8Array::new_with_length(length);
    let mut offset: u32 = 0;
    for chunk in chunks.iter() {
        let chunk: js_sys::Uint8Array = chunk.unchecked_into();
        bytes.set(&chunk, offset);
        offset = offset.saturating_add(chunk.length());
    }
    Ok(bytes)
}

fn field(object: &js_sys::Object, key: &str) -> Option<JsValue> {
    js_sys::Reflect::get(object, &JsValue::from_str(key)).ok()
}
