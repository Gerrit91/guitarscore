//! The Cocoa window a VST3 editor is embedded in on macOS (`native.rs` has the editor).
//!
//! UNSAFE EXCEPTION (docs/milestones/m24-design-plugin-hosting.md, owner approved 2026-11-30): the
//! view attaches to a raw `NSView` pointer, and the plug frame reaches the window through a pointer
//! it keeps while the editor is open.

#![allow(unsafe_code)]

use std::ffi::c_void;

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly as _};
use objc2_app_kit::{
    NSApplication, NSBackingStoreType, NSFloatingWindowLevel, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use vst3::ComPtr;
use vst3::Steinberg::{FIDString, IPlugView, kPlatformTypeNSView};

/// The view attaches to an `NSView` here.
pub(super) const PLATFORM_TYPE: FIDString = kPlatformTypeNSView;
/// The window system's name, for messages.
pub(super) const NAME: &str = "Cocoa";

/// The window, as the plug frame keeps it to resize it: the `NSWindow`'s address, used
/// only on the main thread and only while the editor (which owns the window) is open.
#[derive(Debug, Clone, Copy)]
pub(super) struct WindowRef(usize);

/// An editor's top-level window.
#[derive(Debug)]
pub(super) struct Window {
    window: Retained<NSWindow>,
}

/// macOS scales views by itself (points, not pixels): VST3 asks hosts not to set a scale
/// factor there.
pub(super) fn set_scale(_view: &ComPtr<IPlugView>, _scale: f64) {}

/// Resizes the window so its inside is `width` × `height` points.
pub(super) fn resize(window: WindowRef, width: i32, height: i32) {
    if MainThreadMarker::new().is_none() || window.0 == 0 {
        return;
    }
    // SAFETY: the address is the editor's `NSWindow`, which the editor keeps alive until
    // it clears the plug frame's copy (before the window goes); we are on the main thread,
    // where AppKit may be called.
    let window = unsafe { &*(window.0 as *const NSWindow) };
    window.setContentSize(NSSize::new(f64::from(width), f64::from(height)));
}

impl Window {
    /// A window titled `title` whose inside is `width` × `height` points. macOS has no
    /// window of the app to own it (another process): it floats above the others instead.
    pub(super) fn open(
        title: &str,
        width: i32,
        height: i32,
        resizable: bool,
        _parent: Option<u64>,
    ) -> Result<Self, String> {
        let main = MainThreadMarker::new()
            .ok_or_else(|| "editors open on the host's main thread only".to_owned())?;
        let mut style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable;
        if resizable {
            style |= NSWindowStyleMask::Resizable;
        }
        let frame = NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(f64::from(width), f64::from(height)),
        );
        // SAFETY: a new window from its designated initializer, on the main thread.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: the window is ours; closing it only orders it out, and `Retained` keeps
        // it until the editor drops it.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(&title.replace('\0', "")));
        window.setLevel(NSFloatingWindowLevel);
        window.center();
        if window.contentView().is_none() {
            return Err("its editor's window has no view".to_owned());
        }
        Ok(Self { window })
    }

    /// The window for the plug frame.
    pub(super) fn reference(&self) -> WindowRef {
        WindowRef(Retained::as_ptr(&self.window) as usize)
    }

    /// The handle the view attaches to: the window's content view.
    pub(super) fn handle(&self) -> *mut c_void {
        self.window
            .contentView()
            .map_or(std::ptr::null_mut(), |view| {
                Retained::as_ptr(&view) as *mut c_void
            })
    }

    /// Nothing to follow: the view's size is told after the user resized (`native.rs`).
    pub(super) fn follow(&self, _view: &ComPtr<IPlugView>) {}

    /// Shows the window (restored if minimized), brings it to the front and the host
    /// process to the foreground, so the editor takes the keyboard.
    pub(super) fn show(&self) {
        if self.window.isMiniaturized() {
            self.window.deminiaturize(None);
        }
        self.window.makeKeyAndOrderFront(None);
        let app = NSApplication::sharedApplication(self.window.mtm());
        #[allow(deprecated)] // `activate` (its successor) needs macOS 14.
        app.activateIgnoringOtherApps(true);
    }

    /// Whether the user closed the window (it is then neither on screen nor in the Dock).
    pub(super) fn closed_by_user(&self) -> bool {
        !self.window.isVisible() && !self.window.isMiniaturized()
    }

    /// The size of the window's inside, in points.
    pub(super) fn client_size(&self) -> Option<(i32, i32)> {
        let size = self.window.contentView()?.frame().size;
        Some((size.width.round() as i32, size.height.round() as i32))
    }

    /// Closes the window (the view was removed from it first).
    pub(super) fn destroy(self) {
        self.window.close();
    }
}
