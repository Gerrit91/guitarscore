//! Loading OpenGL through EGL for the GLArea.
//!
//! GTK 4 makes its GL contexts with EGL on Wayland and X11. `libEGL.so.1` hands out the
//! GL functions of the context that is current on this thread, so the area must have
//! called `make_current` first. The `epoxy` crate does not build (a yanked dependency), so
//! the loader is a few lines of `libloading` (the approved unsafe exception,
//! `docs/milestones/m27-plan-gtk-video.md`).

#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_void};

use egui_glow::glow;
use egui_glow::glow::HasContext;

/// A loaded EGL library and the GL context it provided.
pub(crate) struct Loaded {
    /// The GL function table of the area's current context.
    pub(crate) gl: glow::Context,
    /// Kept loaded: the function pointers point into it.
    pub(crate) _library: libloading::Library,
}

type GetProcAddress = unsafe extern "C" fn(*const c_char) -> *const c_void;

/// Loads `libEGL.so.1`, asks it for `eglGetProcAddress` and builds a `glow::Context` from
/// the current GLArea context.
pub(crate) fn load() -> Result<Loaded, String> {
    // SAFETY: loading the system's EGL library runs its initializers; every failure is
    // returned, and the caller keeps drawing without egui when there is none.
    let library = unsafe { libloading::Library::new("libEGL.so.1") }
        .map_err(|error| format!("cannot load libEGL.so.1: {error}"))?;
    // SAFETY: `eglGetProcAddress` is part of EGL 1.0 with this signature.
    let get: GetProcAddress = unsafe { library.get(b"eglGetProcAddress\0") }
        .map(|symbol| *symbol)
        .map_err(|error| format!("libEGL.so.1 has no eglGetProcAddress: {error}"))?;
    // SAFETY: the loader returns GL functions of the GLArea's current context. A name
    // that cannot be passed as a C string is unknown to EGL anyway; a null answer makes
    // egui's painter fail rather than panic.
    let gl = unsafe {
        glow::Context::from_loader_function(|name| match CString::new(name) {
            Ok(name) => get(name.as_ptr()),
            Err(_) => std::ptr::null(),
        })
    };
    Ok(Loaded {
        gl,
        _library: library,
    })
}

/// The largest texture side the GL driver allows (egui's font atlas needs it).
pub(crate) fn max_texture_side(gl: &glow::Context) -> usize {
    // SAFETY: `get_parameter_i32` is a plain GL query on the current context; glow marks
    // it unsafe because a GL call needs a current context, which `realize` has made.
    let side = unsafe { gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE) };
    usize::try_from(side)
        .ok()
        .filter(|side| *side > 0)
        .unwrap_or(2048)
}
