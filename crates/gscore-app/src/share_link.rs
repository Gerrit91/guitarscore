//! Share links in the browser: `#s=<base64url>` carries a compressed song and never reaches
//! the server. The page's own address is the base, so a link made in a local preview only
//! opens in that preview.

use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;

/// The payload of the page's `#s=` fragment, if it has a readable one.
pub(crate) fn fragment() -> Option<Vec<u8>> {
    let window = web_sys::window()?;
    let hash = window.location().hash().ok()?;
    let text = hash.strip_prefix("#s=")?;
    // A URL cannot hold much more than this; do not decode an absurd fragment.
    if text.len() > gscore_io::MAX_SHARE_BYTES.saturating_mul(4).div_ceil(3) {
        return None;
    }
    let payload = crate::base64::decode_url(text);
    // Read once: the address goes back to the page's own, so a reload (or taking a new
    // version) does not open the song a second time.
    if let Ok(history) = window.history() {
        let path = window.location().pathname().unwrap_or_default();
        let search = window.location().search().unwrap_or_default();
        let _ =
            history.replace_state_with_url(&JsValue::NULL, "", Some(&format!("{path}{search}")));
    }
    payload
}

/// The full link for `payload`: the page's address without any fragment, `#s=` and the
/// URL-safe base64 of the payload.
pub(crate) fn url(payload: &[u8]) -> Result<String, String> {
    let window = web_sys::window().ok_or_else(|| "the page has no window".to_owned())?;
    let href = window
        .location()
        .href()
        .map_err(|error| format!("the page's address cannot be read: {}", describe(&error)))?;
    let base = href.split('#').next().unwrap_or(&href);
    Ok(format!("{base}#s={}", crate::base64::encode_url(payload)))
}

/// Copies `text` to the browser's clipboard. The write is asynchronous; a refusal (an
/// insecure page, a browser without the API) reaches the page's console rather than
/// blocking the frame.
pub(crate) fn copy(text: &str) -> Result<(), String> {
    let window = web_sys::window().ok_or_else(|| "the page has no window".to_owned())?;
    let promise = window.navigator().clipboard().write_text(text);
    wasm_bindgen_futures::spawn_local(async move {
        if let Err(error) = JsFuture::from(promise).await {
            let message = format!(
                "GuitarScore: the share link could not be copied: {}",
                describe(&error)
            );
            web_sys::console::warn_1(&JsValue::from_str(&message));
        }
    });
    Ok(())
}

/// A JavaScript value as text, for a message.
fn describe(value: &JsValue) -> String {
    value
        .as_string()
        .or_else(|| {
            value
                .dyn_ref::<js_sys::Error>()
                .map(|error| error.message().into())
        })
        .unwrap_or_else(|| format!("{value:?}"))
}
