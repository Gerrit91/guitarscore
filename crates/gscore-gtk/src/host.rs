//! The app's desktop host on GTK: the window id and the file dialogs' parent.
//!
//! `DesktopHost` wants an X11 window id (plugin editors are kept above it) and a window
//! that `craft-dialogs` can parent its dialogs to. GTK's surface gives both on X11 and
//! XWayland; native Wayland has no X11 id, so plugin editors float and dialogs open on
//! their own, exactly as on the eframe window.

#![allow(unsafe_code)]

use std::num::NonZeroU32;

use gtk4::prelude::*;
use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, RawDisplayHandle,
    RawWindowHandle, WindowHandle, XcbDisplayHandle, XcbWindowHandle,
};

use gscore_app::{DesktopHost, Tasks};

/// The app's GTK window, as the backend services the app asks for.
pub(crate) struct GtkHost {
    window: gtk4::ApplicationWindow,
}

impl GtkHost {
    pub(crate) fn new(window: gtk4::ApplicationWindow) -> Self {
        Self { window }
    }

    pub(crate) fn window(&self) -> &gtk4::ApplicationWindow {
        &self.window
    }
}

impl DesktopHost for GtkHost {
    fn native_window_id(&self) -> Option<u64> {
        x11_xid(&self.window).map(u64::from)
    }

    fn show_file_dialogs(&mut self, tasks: &mut Tasks) {
        let parent = DialogParent {
            window: &self.window,
        };
        tasks.show_dialogs(Some(&parent));
    }
}

/// The X11 window id of a GTK toplevel, when it is an X11 surface.
pub(crate) fn x11_xid(window: &gtk4::ApplicationWindow) -> Option<u32> {
    let surface = window.surface()?;
    let x11 = surface.downcast::<gdk4_x11::X11Surface>().ok()?;
    u32::try_from(x11.xid()).ok().filter(|id| *id != 0)
}

/// The window `craft-dialogs` parents a dialog to.
struct DialogParent<'a> {
    window: &'a gtk4::ApplicationWindow,
}

impl HasWindowHandle for DialogParent<'_> {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        let xid = x11_xid(self.window).ok_or(HandleError::NotSupported)?;
        let window = NonZeroU32::new(xid).ok_or(HandleError::NotSupported)?;
        let handle = XcbWindowHandle::new(window);
        // SAFETY: the X11 window lives as long as this borrow (the GTK window owns it);
        // the handle only borrows the number, no pointer outlives the call.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Xcb(handle)) })
    }
}

impl HasDisplayHandle for DialogParent<'_> {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        // Without an X11 surface there is no X11 display to name: an unavailable parent
        // makes craft-dialogs float the dialog, which is what native Wayland needs.
        x11_xid(self.window).ok_or(HandleError::NotSupported)?;
        let handle = XcbDisplayHandle::new(None, 0);
        // SAFETY: a display handle without a connection pointer is what
        // `XcbDisplayHandle` documents for "the default display"; nothing is borrowed.
        Ok(unsafe { DisplayHandle::borrow_raw(RawDisplayHandle::Xcb(handle)) })
    }
}
