//! The browser application entry point: `wasm-bindgen` calls [`start`] when the module
//! loads. It finds the canvas, reads the remembered settings from browser storage, and
//! hands the same [`GuitarScoreApp`] the desktop uses to eframe's web runner (WebGL2).
//!
//! Everything native-specific (file dialogs, window state, MIDI ports) is behind
//! `cfg(target_arch = "wasm32")` in the rest of the crate: opening picks a file in the
//! browser, saving downloads it, and the settings live in `localStorage`.

use std::sync::atomic::{AtomicBool, Ordering};

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

use crate::GuitarScoreApp;
use crate::Settings;

/// Whether a song has unsaved edits, as of the last frame.
static UNSAVED: AtomicBool = AtomicBool::new(false);

/// Whether the page has a new build waiting to take over (`guitarscoreUpdateWaiting`, set
/// by `web/index.html`). Taking it tells the page the app offers it (its fallback bar stays
/// hidden).
pub(crate) fn take_update_offer() -> bool {
    let global = js_sys::global();
    let waiting = js_sys::Reflect::get(&global, &"guitarscoreUpdateWaiting".into())
        .ok()
        .and_then(|value| value.as_bool())
        .unwrap_or(false);
    if waiting {
        let _ = js_sys::Reflect::set(&global, &"guitarscoreUpdateWaiting".into(), &false.into());
        let _ = js_sys::Reflect::set(&global, &"guitarscoreUpdateOffered".into(), &"app".into());
    }
    waiting
}

/// Lets the waiting new build take over; the page then reloads into it (asking first if a
/// song has unsaved edits).
pub(crate) fn take_update() {
    let taken = js_sys::Reflect::get(&js_sys::global(), &"guitarscoreTakeUpdate".into());
    if let Ok(function) = taken.and_then(|value| value.dyn_into::<js_sys::Function>()) {
        let _ = function.call0(&JsValue::NULL);
    }
}

/// Tells the page whether a song has unsaved edits (the app calls it every frame).
pub(crate) fn set_unsaved(unsaved: bool) {
    UNSAVED.store(unsaved, Ordering::Relaxed);
}

/// Makes the browser ask before the page is closed or reloaded while a song has unsaved
/// edits. The page keeps a copy of each such song for the next visit
/// (`app/web_rescue.rs`), but only as of the last pause in editing.
fn warn_before_leaving(window: &web_sys::Window) -> Result<(), JsValue> {
    let handler = Closure::<dyn FnMut(web_sys::BeforeUnloadEvent)>::new(
        |event: web_sys::BeforeUnloadEvent| {
            if UNSAVED.load(Ordering::Relaxed) {
                event.prevent_default();
                // Older browsers show the prompt only when a return value is set.
                event.set_return_value("unsaved");
            }
        },
    );
    window.add_event_listener_with_callback("beforeunload", handler.as_ref().unchecked_ref())?;
    // The listener lives as long as the page.
    handler.forget();
    Ok(())
}

/// Logs a panic to the browser console and shows the page's crash screen, which offers
/// the copies of unsaved songs the app handed it (`app/web_rescue.rs`). Panics abort the
/// wasm instance, so this cannot contain one (AGENTS.md "Portability"): it only makes
/// sure the user sees what happened and can keep their work.
fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let message = format!("GuitarScore panicked: {info}");
        web_sys::console::error_1(&JsValue::from_str(&message));
        show_crash_screen(&message);
    }));
}

/// Calls the page's `guitarscoreCrashed(message)` (in `web/index.html`), if it has one.
fn show_crash_screen(message: &str) {
    let crashed = js_sys::Reflect::get(&js_sys::global(), &"guitarscoreCrashed".into());
    if let Ok(function) = crashed.and_then(|value| value.dyn_into::<js_sys::Function>()) {
        let _ = function.call1(&JsValue::NULL, &JsValue::from_str(message));
    }
}

/// Starts the app in the page's `#guitarscore` canvas. The returned promise rejects if the
/// canvas or the graphics context is missing.
#[wasm_bindgen(start)]
pub async fn start() -> Result<(), JsValue> {
    install_panic_hook();
    let window = web_sys::window().ok_or_else(|| JsValue::from_str("no browser window"))?;
    warn_before_leaving(&window)?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let canvas = document
        .get_element_by_id("guitarscore")
        .ok_or_else(|| JsValue::from_str("the page has no #guitarscore canvas"))?
        .dyn_into::<web_sys::HtmlCanvasElement>()
        .map_err(|_| JsValue::from_str("#guitarscore is not a canvas"))?;

    // The settings in the browser's storage (`config.toml` under the app's key prefix;
    // the JSON kept before is imported once). A value that does not fit is reset alone.
    let (settings_store, mut problem) = crate::open_settings();
    let mut settings: Settings = settings_store.get().clone();
    settings.sanitize();
    let mut keymap = crate::Keymap::default();
    if let Err(error) = settings.apply_shortcuts(&mut keymap) {
        problem = Some(match problem {
            Some(earlier) => format!("{earlier}\n{error}"),
            None => error,
        });
    }

    let creator: eframe::AppCreator<'static> = Box::new(move |cc| {
        let mut app = GuitarScoreApp::with_settings(
            &cc.egui_ctx,
            None,
            keymap,
            // The recovery journal is a file journal; the browser keeps copies of unsaved
            // songs in IndexedDB instead (`app/web_rescue.rs`, docs/web.md).
            None,
            settings,
            Some(settings_store),
        );
        // The messages are for problems (one opens their list); the empty page
        // already says how to open a song.
        if let Some(problem) = problem {
            app.set_notice(problem);
        }
        // A share link in the page's `#s=` fragment opens as a new unsaved tab.
        if let Some(payload) = crate::share_link::fragment() {
            match gscore_io::import_shared_bytes(&payload) {
                Ok(imported) => {
                    let title = imported.song.title().trim();
                    let name = if title.is_empty() {
                        "Shared song.gp".to_owned()
                    } else {
                        let safe: String = title
                            .chars()
                            .map(|character| match character {
                                '/' | '\\' | ':' => '-',
                                other => other,
                            })
                            .collect();
                        format!("{safe}.gp")
                    };
                    app.open_shared(std::path::PathBuf::from(name), imported, &cc.egui_ctx);
                }
                Err(error) => {
                    app.set_notice(format!("The shared link could not be opened: {error}"))
                }
            }
        }
        // Start downloading the bundled SoundFont now, not on the first Play: it is about
        // several MB. The AudioContext starts suspended (no user gesture yet); Play resumes it.
        app.playback_mut().preload_synth();
        Ok(Box::new(app))
    });

    eframe::WebRunner::new()
        .start(
            canvas,
            eframe::WebOptions {
                renderer: eframe::Renderer::Glow,
                ..eframe::WebOptions::default()
            },
            creator,
        )
        .await?;
    // The page hides its loading screen once the editor runs; `cargo xtask web --smoke`
    // (a headless browser) waits for the same marker.
    if let Some(body) = document.body() {
        body.set_attribute("data-guitarscore-ready", "true")
            .map_err(|_| JsValue::from_str("cannot mark the page as ready"))?;
    }
    Ok(())
}
