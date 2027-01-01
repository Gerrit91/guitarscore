//! The GuitarScore GTK 4 host, loaded as `libgscore_gtk.so`.
//!
//! `guitarscore` (the desktop binary) tries this library first on Linux; it draws the
//! whole app into a `GtkGLArea` and lays WebKitGTK's YouTube view over the Video window
//! (`docs/milestones/m27-plan-gtk-video.md`). When the library is missing, GTK 4 cannot open a
//! display, or `GSCORE_NO_GTK=1` asks for it, the binary keeps its eframe window exactly as before.
//!
//! The crate builds empty on other platforms: GTK dependencies are Linux-only.

#![cfg(target_os = "linux")]
// UNSAFE EXCEPTION (project decision, 2026-12-05; docs/milestones/m27-plan-gtk-video.md): the EGL
// loader, the raw-window-handle conversions and the C entry point's attribute. `cargo xtask layers`
// checks that this is allowed only in the files the design note names.
#![allow(unsafe_code)]

mod app;
mod coast;
mod egl;
mod host;
mod input;
mod video;

use std::ffi::{c_char, c_int};
use std::sync::OnceLock;

/// The build version this host library was compiled from, for the loader's staleness check
/// (a host built before the app's current commit must not run the newer binary's app).
#[unsafe(no_mangle)]
pub extern "C" fn gscore_gtk_version() -> *const c_char {
    static VERSION: OnceLock<Vec<u8>> = OnceLock::new();
    let bytes = VERSION.get_or_init(|| {
        let mut bytes = gscore_version::VERSION.as_bytes().to_vec();
        bytes.push(0);
        bytes
    });
    bytes.as_ptr().cast()
}

/// Runs the app in a GTK 4 window; 0 is done, 78 means "not usable, use eframe".
///
/// Called by `gscore-gtk-loader` across the C ABI. It never unwinds: a panic is logged and
/// reported as a real failure (`1`).
#[unsafe(no_mangle)]
pub extern "C" fn gscore_gtk_run(argc: c_int, argv: *const *const c_char) -> c_int {
    // The library parses `std::env::args_os()` itself (clap needs the same strings); the C
    // signature exists so the loader can call it like a normal entry point.
    let _ = (argc, argv);
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(app::run)) {
        Ok(code) => code,
        Err(panic) => {
            let message = panic
                .downcast_ref::<&str>()
                .map(|text| (*text).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "a panic with no message".to_owned());
            eprintln!("guitarscore: the GTK host panicked: {message}");
            log::error!(target: gscore_app::startup::LOG_TARGET, "GTK host panic: {message}");
            1
        }
    }
}
