//! The window system's events in the plugin host process, for the editors that live there.
//!
//! On Linux every editor reads its own X11 connection (through the plugin's run-loop
//! handlers or file descriptors), so nothing is needed here. On Windows a window answers
//! only when the thread that made it takes its messages from the queue, and on macOS no
//! window works before the process is an `NSApplication` whose events someone sends on.
//! The host process has no event loop of its own (its main thread waits for the app's
//! messages), so [`run`] takes the waiting events each time the host looks after an open
//! editor (every 10 ms), for CLAP's floating editors and the VST3 windows alike.
//!
//! UNSAFE EXCEPTION (docs/milestones/m24-design-plugin-hosting.md, owner approved 2026-11-30): the
//! Win32 message calls and AppKit's run-loop mode are foreign calls without a safe binding.

#![allow(unsafe_code)]

use crate::PluginError;

/// Gets the process ready for editor windows: once, before the first one opens. On macOS
/// it must run on the process's main thread (where the host keeps its plugin).
pub(crate) fn prepare() -> Result<(), PluginError> {
    platform::prepare()
}

/// Windows: tells the system this process draws at the screen's real resolution itself.
/// The host does this first, before a plugin library loads: a plugin reads the setting
/// when it starts (Waves did), and one started before it draws at 100 % on a scaled
/// screen, or is stretched blurry. Elsewhere nothing.
pub(crate) fn scale_aware() {
    #[cfg(windows)]
    platform::scale_aware();
}

/// Hands the window system's waiting events to their windows, without waiting for more.
pub(crate) fn run() {
    platform::run();
}

/// Runs `work` (editor calls) so what the window system lends it is given back afterwards:
/// on macOS an autorelease pool, which a process without AppKit's own event loop must
/// drain itself (or every editor call leaks a little). Elsewhere just `work`.
pub(crate) fn pool<T>(work: impl FnOnce() -> T) -> T {
    platform::pool(work)
}

#[cfg(windows)]
mod platform {
    use std::sync::Once;

    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };

    use crate::PluginError;

    /// The most messages taken in one go, so a flood cannot hold up the host.
    const MAX_MESSAGES: usize = 512;

    pub(super) fn prepare() -> Result<(), PluginError> {
        scale_aware();
        Ok(())
    }

    pub(super) fn scale_aware() {
        static AWARE: Once = Once::new();
        AWARE.call_once(|| {
            // Editors draw at the screen's real resolution and are told its scale (as on
            // Linux), instead of Windows stretching a 96-dpi window. It fails when the
            // process already chose (the app's manifest): that choice stays.
            // SAFETY: a plain call with a predefined context; it touches no memory of ours.
            let _ = unsafe {
                SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)
            };
        });
    }

    pub(super) fn pool<T>(work: impl FnOnce() -> T) -> T {
        work()
    }

    pub(super) fn run() {
        for _ in 0..MAX_MESSAGES {
            // SAFETY: `MSG` is plain old data; all-zero is a valid empty message.
            let mut message: MSG = unsafe { std::mem::zeroed() };
            // SAFETY: `message` is writable; a null window takes every window's messages
            // of this thread, which are the editors' (the host makes no other windows).
            if unsafe { PeekMessageW(&mut message, std::ptr::null_mut(), 0, 0, PM_REMOVE) } == 0 {
                break;
            }
            // SAFETY: `message` is the one just taken from the queue.
            unsafe {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use std::cell::Cell;

    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSEventMask};
    use objc2_foundation::{NSDate, NSDefaultRunLoopMode};

    use crate::PluginError;

    /// The most events sent on in one go, so a flood cannot hold up the host.
    const MAX_EVENTS: usize = 512;

    thread_local! {
        /// Whether `NSApplication` was set up (main thread only).
        static LAUNCHED: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn prepare() -> Result<(), PluginError> {
        let Some(main) = MainThreadMarker::new() else {
            return Err(PluginError::Process(
                "editors open on the host's main thread only".to_owned(),
            ));
        };
        if LAUNCHED.with(Cell::get) {
            return Ok(());
        }
        let app = NSApplication::sharedApplication(main);
        // No Dock icon and no menu bar of its own (the app has both), but its windows may
        // be clicked into and take the keyboard.
        let _ = app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
        app.finishLaunching();
        LAUNCHED.with(|launched| launched.set(true));
        Ok(())
    }

    pub(super) fn pool<T>(work: impl FnOnce() -> T) -> T {
        objc2::rc::autoreleasepool(|_| work())
    }

    pub(super) fn run() {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        if !LAUNCHED.with(Cell::get) {
            return;
        }
        let app = NSApplication::sharedApplication(main);
        let now = NSDate::distantPast();
        // SAFETY: a constant AppKit exports (the default run-loop mode), read only.
        let mode = unsafe { NSDefaultRunLoopMode };
        for _ in 0..MAX_EVENTS {
            let Some(event) = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&now),
                mode,
                true,
            ) else {
                break;
            };
            app.sendEvent(&event);
        }
        app.updateWindows();
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use crate::PluginError;

    /// Nothing to set up: each editor brings its own X11 connection.
    pub(super) fn prepare() -> Result<(), PluginError> {
        Ok(())
    }

    /// Nothing to run: the editors' connections are read through their run loops.
    pub(super) fn run() {}

    /// Nothing lent: just `work`.
    pub(super) fn pool<T>(work: impl FnOnce() -> T) -> T {
        work()
    }
}
