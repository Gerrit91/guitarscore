//! What the app needs from the desktop window it runs in, and the eframe adapter.
//!
//! The app is drawn by a window backend (eframe/winit today, the GTK host later). The
//! backend hands this trait's implementation to [`super::GuitarScoreApp::frame`], so the
//! app can ask for the native window id plugin editors are kept above and have the file
//! dialogs shown as children of the app's window, without knowing the backend.

use crate::tasks::Tasks;

/// The desktop services the app's frame needs from the window backend.
///
/// Deliberately small. A backend with a video view installs it with
/// [`super::GuitarScoreApp::set_video_player`] at startup; a host with nothing else to offer
/// leaves the default [`native_window_id`](DesktopHost::native_window_id) behaviour alone.
pub trait DesktopHost {
    /// The native id another process can keep a window above: an X11 window's id, or a
    /// Win32 `HWND`. `None` where there is none to give (a Wayland surface, a macOS view,
    /// tests), and always in the browser.
    fn native_window_id(&self) -> Option<u64>;

    /// Shows the file dialogs waiting this frame (`Tasks::show_dialogs`), parented to the
    /// app's window so the desktop keeps them in front. Tests have no window and float
    /// them on their own.
    fn show_file_dialogs(&mut self, tasks: &mut Tasks);
}

/// The desktop host of an eframe window: `eframe::Frame` is the app's window.
pub(crate) struct EframeHost<'a> {
    frame: &'a mut eframe::Frame,
}

impl<'a> EframeHost<'a> {
    /// Wraps the frame eframe handed the app for this frame.
    pub(crate) fn new(frame: &'a mut eframe::Frame) -> Self {
        Self { frame }
    }
}

impl DesktopHost for EframeHost<'_> {
    fn native_window_id(&self) -> Option<u64> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use raw_window_handle::HasWindowHandle as _;
            self.frame
                .window_handle()
                .ok()
                .and_then(|handle| native_window_id(handle.as_raw()))
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    fn show_file_dialogs(&mut self, tasks: &mut Tasks) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            use raw_window_handle::HasWindowHandle as _;
            let window = self.frame.window_handle().is_ok().then_some(&*self.frame);
            tasks.show_dialogs(window);
        }
        #[cfg(target_arch = "wasm32")]
        let _ = (&self.frame, tasks);
    }
}

/// The native id another process can keep a window above: an X11 window's id, or a
/// Win32 `HWND`. A Wayland surface has none (the plugin editor then floats on its own),
/// nor has a macOS view (a pointer, meaningless in the plugin's process).
#[cfg(not(target_arch = "wasm32"))]
// An X11 window id is a `c_ulong`: `u64` on Linux, `u32` on Windows.
#[allow(clippy::useless_conversion)]
fn native_window_id(raw: raw_window_handle::RawWindowHandle) -> Option<u64> {
    use raw_window_handle::RawWindowHandle;
    match raw {
        RawWindowHandle::Xlib(handle) => Some(u64::from(handle.window)).filter(|id| *id != 0),
        RawWindowHandle::Xcb(handle) => Some(u64::from(handle.window.get())),
        RawWindowHandle::Win32(handle) => u64::try_from(handle.hwnd.get()).ok(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A host with no window, as tests and the browser have.
    struct FakeHost {
        id: Option<u64>,
        /// The frames this host served, to show that the app's frame ran.
        frames: usize,
    }

    impl DesktopHost for FakeHost {
        fn native_window_id(&self) -> Option<u64> {
            self.id
        }

        fn show_file_dialogs(&mut self, tasks: &mut Tasks) {
            self.frames = self.frames.saturating_add(1);
            #[cfg(not(target_arch = "wasm32"))]
            tasks.show_dialogs(None::<&eframe::Frame>);
            #[cfg(target_arch = "wasm32")]
            let _ = tasks;
        }
    }

    #[test]
    fn a_host_without_a_window_still_serves_the_frame() {
        let mut host = FakeHost {
            id: None,
            frames: 0,
        };
        assert_eq!(host.native_window_id(), None);
        let mut tasks = Tasks::default();
        // Nothing waits, so this shows nothing; it must not panic.
        host.show_file_dialogs(&mut tasks);
        assert_eq!(host.frames, 1);
    }

    /// The app's frame runs with a host that is not eframe's window (the GTK host's
    /// shape), driven here through kittest's eframe harness only to supply a root `ui`.
    #[test]
    fn the_app_frame_runs_with_a_fake_host() {
        use crate::GuitarScoreApp;

        struct FakeHostApp {
            app: GuitarScoreApp,
            host: FakeHost,
        }

        impl eframe::App for FakeHostApp {
            fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
                self.app.frame(ui, &mut self.host);
            }
        }

        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(800.0, 600.0))
            .build_eframe(|cc| FakeHostApp {
                app: GuitarScoreApp::new(&cc.egui_ctx, None),
                host: FakeHost {
                    id: None,
                    frames: 0,
                },
            });
        harness.run();
        assert!(
            harness.state().host.frames > 0,
            "the frame ran and asked the host about its window"
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn plugin_editors_get_the_windows_id_other_processes_can_use() {
        use raw_window_handle::{
            RawWindowHandle, WaylandWindowHandle, Win32WindowHandle, XcbWindowHandle,
            XlibWindowHandle,
        };
        use std::num::{NonZeroIsize, NonZeroU32};
        use std::ptr::NonNull;
        assert_eq!(
            native_window_id(RawWindowHandle::Xlib(XlibWindowHandle::new(0x360_0007))),
            Some(0x360_0007)
        );
        assert_eq!(
            native_window_id(RawWindowHandle::Xlib(XlibWindowHandle::new(0))),
            None
        );
        let xcb = XcbWindowHandle::new(NonZeroU32::new(42).expect("not zero"));
        assert_eq!(native_window_id(RawWindowHandle::Xcb(xcb)), Some(42));
        let hwnd = Win32WindowHandle::new(NonZeroIsize::new(0x1234).expect("not zero"));
        assert_eq!(native_window_id(RawWindowHandle::Win32(hwnd)), Some(0x1234));
        // A Wayland surface is a pointer into this process: nothing to hand over.
        let mut surface = 0_u8;
        let wayland = WaylandWindowHandle::new(NonNull::from(&mut surface).cast());
        assert_eq!(native_window_id(RawWindowHandle::Wayland(wayland)), None);
    }
}
