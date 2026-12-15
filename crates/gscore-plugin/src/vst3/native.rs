//! A VST3 plugin's editor on Windows and macOS: the plugin's view embedded in a top-level
//! window the host owns (a Win32 window, `win32.rs`; a Cocoa window, `cocoa.rs`), as the
//! X11 window does on Linux (`x11.rs`). The plugin runs its own timers there (Win32 timers,
//! the Cocoa run loop), so the host gives it no run loop; the host process hands the window
//! system's events on (`crate::pump`).
//!
//! UNSAFE EXCEPTION (docs/milestones/m24-design-plugin-hosting.md, owner approved 2026-11-30): the
//! editor is a COM `IPlugView` attached to a raw native window handle, and the host implements
//! `IPlugFrame` for it.

#![allow(unsafe_code)]

use std::sync::{Arc, Mutex, PoisonError};

use vst3::Steinberg::{
    FIDString, IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewTrait, ViewRect, kResultTrue,
    tresult,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper};

use crate::PluginError;

use super::Effect;
use super::{create_view, ok, zeroed};
use crate::log::plog;

#[cfg(target_os = "macos")]
use super::cocoa as platform;
#[cfg(windows)]
use super::win32 as platform;

use platform::{Window, WindowRef};

/// Editor windows stay within what a screen can show.
const MAX_SIZE: i32 = 8192;

/// The platform type the view is asked to attach to here.
fn platform_type() -> FIDString {
    platform::PLATFORM_TYPE
}

/// What the editor and its plug frame share: the window to resize (gone once the editor
/// closed) and the size the view was last told.
#[derive(Debug, Default)]
struct Shared {
    window: Mutex<Option<WindowRef>>,
    size: Mutex<(i32, i32)>,
}

/// An editor window and the plugin's view in it. Lives on the host's main thread.
pub(super) struct Editor {
    window: Window,
    view: ComPtr<IPlugView>,
    /// Keeps the plug frame (which the view may hold) alive while the editor is open.
    _frame: ComPtr<IPlugFrame>,
    shared: Arc<Shared>,
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Editor")
            .field("window", &self.window)
            .field("shared", &self.shared)
            .finish()
    }
}

impl Effect {
    /// Whether the plugin has an editor for this platform's windows.
    pub(crate) fn has_editor(&mut self) -> bool {
        let Some(view) = create_view(&self.controller) else {
            return false;
        };
        // SAFETY: the view is live; the call only asks about a platform type.
        ok(unsafe { view.isPlatformTypeSupported(platform_type()) })
    }

    /// Opens the plugin's editor in a window titled `title`, kept above the app's window
    /// where the platform allows (`parent`: the app's `HWND` on Windows; macOS has none).
    pub(crate) fn open_editor(
        &mut self,
        title: &str,
        scale: f64,
        parent: Option<u64>,
    ) -> Result<(), PluginError> {
        if self.editor.is_some() {
            self.show_editor();
            return Ok(());
        }
        let fail = |reason: String| PluginError::Unsupported {
            id: self.id.clone(),
            reason,
        };
        plog!("vst3 editor '{title}': scale {scale}, parent {parent:?}");
        let view = create_view(&self.controller).ok_or_else(|| {
            plog!("vst3 editor: the controller made no view");
            fail("it has no editor".into())
        })?;
        // SAFETY: the view is live; the call only asks about a platform type.
        let supported = unsafe { view.isPlatformTypeSupported(platform_type()) };
        plog!(
            "vst3 editor: isPlatformTypeSupported({}) -> {supported}",
            platform::NAME
        );
        if !ok(supported) {
            return Err(fail(format!(
                "its editor cannot be embedded in a {} window",
                platform::NAME
            )));
        }
        // Windows: the view is told the screen's scale before it says its size, so the
        // size already fits it. (macOS scales by itself; the call is not made there.)
        platform::set_scale(&view, scale);
        let mut rect: ViewRect = zeroed();
        // SAFETY: `rect` is writable and the view is live.
        let sized = unsafe { view.getSize(&mut rect) };
        plog!(
            "vst3 editor: getSize -> {sized}: {}x{} at {},{}",
            rect.right - rect.left,
            rect.bottom - rect.top,
            rect.left,
            rect.top
        );
        if !ok(sized) {
            return Err(fail("its editor has no size".into()));
        }
        let width = rect.right.saturating_sub(rect.left).clamp(1, MAX_SIZE);
        let height = rect.bottom.saturating_sub(rect.top).clamp(1, MAX_SIZE);
        // SAFETY: the view is live; the call only asks whether it can be resized.
        let resizable = unsafe { view.canResize() } == kResultTrue;
        let shared = Arc::new(Shared {
            window: Mutex::new(None),
            size: Mutex::new((width, height)),
        });
        let frame = ComWrapper::new(PlugFrame {
            shared: Arc::clone(&shared),
        })
        .to_com_ptr::<IPlugFrame>()
        .ok_or_else(|| fail("the host's plug frame could not be made".into()))?;
        let window = Window::open(title, width, height, resizable, parent).map_err(|why| {
            plog!("vst3 editor: window not made: {why}");
            fail(why)
        })?;
        *shared.window.lock().unwrap_or_else(PoisonError::into_inner) = Some(window.reference());
        // SAFETY: the frame is live and outlives the view; the view may keep a reference.
        let framed = unsafe { view.setFrame(frame.as_ptr()) };
        plog!("vst3 editor: setFrame -> {framed}");
        if !ok(framed) {
            window.destroy();
            return Err(fail("it refused the host's plug frame".into()));
        }
        // SAFETY: the view is live and the window exists until the editor closes (the view
        // is removed first); the handle is the window's own (an `HWND` or an `NSView`).
        let attached = unsafe { view.attached(window.handle(), platform_type()) };
        plog!("vst3 editor: attached -> {attached}");
        if !ok(attached) {
            // SAFETY: the view is live; it lets go of the frame it was given.
            let _ = unsafe { view.setFrame(std::ptr::null_mut()) };
            window.destroy();
            return Err(fail("its editor could not attach to a window".into()));
        }
        window.follow(&view);
        window.show();
        plog!(
            "vst3 editor: shown, {width}x{height}, resizable {resizable}, inside {:?}",
            window.client_size()
        );
        // SAFETY: the view is live; the editor now has the focus.
        let _ = unsafe { view.onFocus(1) };
        self.editor = Some(Editor {
            window,
            view,
            _frame: frame,
            shared,
        });
        Ok(())
    }

    /// Shows the editor's window again ("bring it to front").
    pub(crate) fn show_editor(&mut self) {
        if let Some(editor) = &self.editor {
            editor.window.show();
            // SAFETY: the view is live.
            let _ = unsafe { editor.view.onFocus(1) };
        }
    }

    /// Closes the editor (nothing if it is not open).
    pub(crate) fn close_editor(&mut self) {
        if let Some(editor) = self.editor.take() {
            editor.close();
        }
    }

    /// Tells the view a new size of its window. Returns true once when the user closed the
    /// window. (The window system's events themselves run in `crate::pump`.)
    pub(crate) fn tick(&mut self, open: bool) -> bool {
        if !open {
            return false;
        }
        let Some(editor) = &mut self.editor else {
            return false;
        };
        if editor.window.closed_by_user() {
            if let Some(editor) = self.editor.take() {
                editor.close();
            }
            return true;
        }
        editor.follow_size();
        false
    }
}

impl Editor {
    /// Tells the view its window's size when the user changed it.
    fn follow_size(&self) {
        let Some((width, height)) = self.window.client_size() else {
            return;
        };
        let mut told = self
            .shared
            .size
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *told == (width, height) || width <= 0 || height <= 0 {
            return;
        }
        *told = (width, height);
        drop(told);
        let mut rect = ViewRect {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        // SAFETY: the view is live and `rect` is writable.
        let _ = unsafe { self.view.onSize(&mut rect) };
    }

    pub(super) fn close(self) {
        // The frame must not resize a window that is about to go.
        *self
            .shared
            .window
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        // SAFETY: the view is live; detaching releases what it made in the window, before
        // the window goes.
        unsafe {
            let _ = self.view.removed();
            let _ = self.view.setFrame(std::ptr::null_mut());
        }
        self.window.destroy();
    }
}

/// The host's plug frame: resizes the window when the plugin asks.
struct PlugFrame {
    shared: Arc<Shared>,
}

impl Class for PlugFrame {
    type Interfaces = (IPlugFrame,);
}

impl IPlugFrameTrait for PlugFrame {
    unsafe fn resizeView(&self, view: *mut IPlugView, new_size: *mut ViewRect) -> tresult {
        if new_size.is_null() {
            return kResultTrue;
        }
        // SAFETY: the interface gives a readable `ViewRect` while it calls us.
        let new_size = unsafe { *new_size };
        let width = new_size
            .right
            .saturating_sub(new_size.left)
            .clamp(1, MAX_SIZE);
        let height = new_size
            .bottom
            .saturating_sub(new_size.top)
            .clamp(1, MAX_SIZE);
        plog!("vst3 editor: the plugin asks for {width}x{height}");
        let window = *self
            .shared
            .window
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(window) = window else {
            return kResultTrue;
        };
        platform::resize(window, width, height);
        *self
            .shared
            .size
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = (width, height);
        let mut actual = ViewRect {
            left: 0,
            top: 0,
            right: width,
            bottom: height,
        };
        // SAFETY: the interface gives a live view pointer, borrowed for this call.
        if let Some(view) = unsafe { ComRef::from_raw(view) } {
            // SAFETY: the rect is writable and the view is live.
            let _ = unsafe { view.onSize(&mut actual) };
        }
        kResultTrue
    }
}
