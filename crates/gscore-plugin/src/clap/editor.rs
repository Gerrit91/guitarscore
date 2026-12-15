//! A plugin's own editor (M24 step 4): the plugin opens it as a floating window of its
//! own (X11 on Linux, through XWayland on a Wayland desktop; Win32 and Cocoa elsewhere), so
//! the host draws nothing and needs no window system code. The host keeps the editor alive
//! by running the timers and file descriptors the plugin registers ([`Effect::tick`]),
//! on the plugin's main thread.

use std::ffi::CString;
use std::sync::atomic::Ordering;
use std::time::Instant;

use clack_extensions::gui::{GuiApiType, GuiConfiguration, PluginGui};
use clack_extensions::timer::TimerId;

use crate::PluginError;
use crate::clap::Effect;

/// The window system a floating editor uses here.
/// How long the host looks for a parentless editor's window to keep it above the app (a
/// plugin may map its window a moment after `show`), and how often.
const KEEP_ABOVE_FOR: std::time::Duration = std::time::Duration::from_secs(2);
const KEEP_ABOVE_EVERY: std::time::Duration = std::time::Duration::from_millis(200);

fn api() -> GuiApiType<'static> {
    if cfg!(windows) {
        GuiApiType::WIN32
    } else if cfg!(target_os = "macos") {
        GuiApiType::COCOA
    } else {
        GuiApiType::X11
    }
}

fn floating() -> GuiConfiguration<'static> {
    GuiConfiguration {
        api_type: api(),
        is_floating: true,
    }
}

/// Makes the floating editor a transient of the app's window `parent`, so it stays above
/// it. macOS has no window id that would mean anything in this process: nothing happens.
// UNSAFE EXCEPTION (docs/milestones/m24-design-plugin-hosting.md): clack marks `set_transient`
// unsafe because the window must stay valid while the editor exists, which it cannot check.
#[allow(unsafe_code)]
fn set_transient(
    gui: &PluginGui,
    handle: &clack_host::prelude::PluginMainThreadHandle,
    parent: u64,
) -> Result<(), clack_extensions::gui::GuiError> {
    #[cfg(windows)]
    let window = {
        // An integer turned into a pointer is safe; it is never dereferenced here.
        let hwnd = usize::try_from(parent).unwrap_or(0) as *mut std::ffi::c_void;
        // SAFETY: an HWND is a handle the system checks on every use, not memory of
        // ours; a window that is gone makes the plugin's calls fail, nothing worse.
        unsafe { clack_extensions::gui::Window::from_win32_hwnd(hwnd) }
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let window = clack_extensions::gui::Window::from_x11_handle(
        std::ffi::c_ulong::try_from(parent).unwrap_or(0),
    );
    #[cfg(target_os = "macos")]
    {
        let _ = (gui, handle, parent);
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        // SAFETY: the window is an X11 window id or an HWND, numbers the window system
        // checks on every use (not memory of ours). The app's window outlives the editor
        // in practice; if it closes first, the window system answers the plugin's calls
        // with an error, which cannot corrupt this process.
        unsafe { gui.set_transient(handle, window) }
    }
}

impl Effect {
    fn gui(&self) -> Option<PluginGui> {
        self.instance
            .access_shared_handler(|h| h.gui.get().copied().flatten())
    }

    /// Shows the editor again (its window raised in most plugins): "bring it to front".
    pub(crate) fn show_editor(&mut self) {
        if let Some(gui) = self.gui() {
            let handle = self.instance.plugin_handle();
            let _ = gui.show(&handle);
        }
    }

    /// Whether the plugin has an editor that can float in a window of its own here.
    pub(crate) fn has_editor(&mut self) -> bool {
        let Some(gui) = self.gui() else {
            return false;
        };
        gui.is_api_supported(&self.instance.plugin_handle(), floating())
    }

    /// Opens the plugin's editor in a floating window titled `title`, at `scale` (the
    /// display's scale, 1 for none; a plugin may ignore it). With `parent`, the app's
    /// native window (an X11 window id on Linux, an `HWND` on Windows), the editor is
    /// made its transient: the window manager keeps it above the app and moves it along.
    pub(crate) fn open_editor(
        &mut self,
        title: &str,
        scale: f64,
        parent: Option<u64>,
    ) -> Result<(), PluginError> {
        let id = self.id().to_owned();
        let fail = move |reason: &str| PluginError::Unsupported {
            id: id.clone(),
            reason: reason.to_owned(),
        };
        let gui = self.gui().ok_or_else(|| fail("it has no editor"))?;
        if !self.has_editor() {
            return Err(fail("its editor cannot open in a window of its own here"));
        }
        self.instance
            .access_shared_handler(|h| h.editor_closed.store(false, Ordering::Release));
        let handle = self.instance.plugin_handle();
        gui.create(&handle, floating())
            .map_err(|_| fail("its editor could not be created"))?;
        if scale.is_finite() && scale > 0.0 {
            // Some plugins size themselves from the screen instead: not an error.
            let _ = gui.set_scale(&handle, scale);
        }
        if let Ok(title) = CString::new(title.replace('\0', "")) {
            gui.suggest_title(&handle, &title);
        }
        if let Some(parent) = parent {
            // A plugin that cannot do it still opens its editor, floating on its own.
            let _ = set_transient(&gui, &handle, parent);
        }
        if gui.show(&handle).is_err() {
            gui.destroy(&handle);
            return Err(fail("its editor could not be shown"));
        }
        // Without a parent (a Wayland app) its window is kept above the others instead,
        // once it is there (see `tick`).
        if parent.is_none() {
            let now = Instant::now();
            let first = now.checked_sub(KEEP_ABOVE_EVERY).unwrap_or(now);
            self.keep_above = Some((now + KEEP_ABOVE_FOR, first));
        }
        Ok(())
    }

    /// Closes the editor (nothing if it is not open).
    pub(crate) fn close_editor(&mut self) {
        if let Some(gui) = self.gui() {
            let handle = self.instance.plugin_handle();
            let _ = gui.hide(&handle);
            gui.destroy(&handle);
        }
    }

    /// Runs the plugin's due timers and lets it read its file descriptors (its editor's
    /// window events). Call it often (every 10 to 20 ms) on the effect's thread. Returns
    /// true once when the user closed the editor's window (`open`: whether it was open).
    pub(crate) fn tick(&mut self, open: bool) -> bool {
        let now = Instant::now();
        if let Some((until, last)) = self.keep_above
            && now.duration_since(last) >= KEEP_ABOVE_EVERY
        {
            #[cfg(all(unix, not(target_os = "macos")))]
            let found = crate::above::keep_own_windows_above() > 0;
            #[cfg(not(all(unix, not(target_os = "macos"))))]
            let found = true;
            self.keep_above = (!found && now < until).then_some((until, now));
        }
        let due: Vec<u32> = self.instance.access_handler(|main| {
            let mut timers = main.timers.borrow_mut();
            timers
                .iter_mut()
                .filter(|timer| timer.due <= now)
                .map(|timer| {
                    timer.due = now + timer.period;
                    timer.id
                })
                .collect()
        });
        let timer = self
            .instance
            .access_shared_handler(|h| h.timer.get().copied().flatten());
        if let Some(timer) = timer {
            let handle = self.instance.plugin_handle();
            for id in due {
                timer.on_timer(&handle, TimerId(id));
            }
        }
        #[cfg(unix)]
        {
            use clack_extensions::posix_fd::FdFlags;
            // Without a poll of our own (std has none), each file descriptor is offered
            // every tick: plugins read their window system's connection without waiting.
            let fds: Vec<i32> = self
                .instance
                .access_handler(|main| main.fds.borrow().clone());
            let posix = self
                .instance
                .access_shared_handler(|h| h.posix_fd.get().copied().flatten());
            if let Some(posix) = posix {
                let handle = self.instance.plugin_handle();
                for fd in fds {
                    posix.on_fd(&handle, fd, FdFlags::READ);
                }
            }
        }
        let closed = self
            .instance
            .access_shared_handler(|h| h.editor_closed.swap(false, Ordering::AcqRel));
        if closed && open {
            // The user closed the window: the editor's resources go too.
            if let Some(gui) = self.gui() {
                gui.destroy(&self.instance.plugin_handle());
            }
            return true;
        }
        false
    }
}
