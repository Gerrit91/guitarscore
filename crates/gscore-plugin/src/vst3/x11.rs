//! A VST3 plugin's editor, embedded in an X11 window the host owns (through XWayland on a
//! Wayland desktop; the app itself stays native Wayland).
//!
//! UNSAFE EXCEPTION (docs/plugin-hosting.md, owner approved 2026-11-29): the editor is a
//! COM `IPlugView` embedded through a raw window id, the host implements `IPlugFrame` and
//! `IRunLoop` for the plugin, and X11 has no safe binding for every call used here.

#![allow(unsafe_code)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vst3::Steinberg::Linux::{
    FileDescriptor, IEventHandler, IEventHandlerTrait, IRunLoop, IRunLoopTrait, ITimerHandler,
    ITimerHandlerTrait, TimerInterval,
};
use vst3::Steinberg::Vst::{IEditController, IEditControllerTrait};
use vst3::Steinberg::{
    IPlugFrame, IPlugFrameTrait, IPlugView, IPlugViewContentScaleSupport,
    IPlugViewContentScaleSupportTrait, IPlugViewTrait, ViewRect,
};
use vst3::Steinberg::{kPlatformTypeX11EmbedWindowID, kResultTrue, tresult};
use vst3::{Class, ComPtr, ComRef, ComWrapper};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt as _, CreateWindowAux,
    EventMask, PropMode, StackMode, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::PluginError;

use super::Effect;
use super::{ok, zeroed};

/// The plugin's editor as the host makes it.
const VIEW_NAME: &[u8] = b"editor\0";
/// Editor windows stay within what a screen can show.
const MAX_SIZE: i32 = 8192;
/// The most handlers a plugin may register on the run loop.
const MAX_HOOKS: usize = 64;
/// A timer asking for less than this gets this (the host ticks every 10 ms).
const MIN_TIMER: Duration = Duration::from_millis(10);

/// The editor's X11 atoms.
#[derive(Debug, Clone, Copy)]
struct Atoms {
    wm_protocols: Atom,
    wm_delete_window: Atom,
    net_wm_state: Atom,
    net_wm_state_above: Atom,
    net_wm_name: Atom,
    utf8_string: Atom,
}

/// An editor window and the plugin's view in it. Lives on the host's main thread.
pub(super) struct Editor {
    connection: Arc<RustConnection>,
    window: Window,
    view: ComPtr<IPlugView>,
    /// Keeps the plug frame (which the view may hold) alive while the editor is open.
    _frame: ComPtr<IPlugFrame>,
    /// The plugin's run-loop handlers (its X11 connection's events, its redraw timers).
    run_loop: Arc<RunLoop>,
    atoms: Atoms,
    width: u16,
    height: u16,
}

impl std::fmt::Debug for Editor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Editor")
            .field("window", &self.window)
            .field("width", &self.width)
            .field("height", &self.height)
            .finish()
    }
}

impl Effect {
    /// Whether the plugin has an editor for X11 here.
    pub(crate) fn has_editor(&mut self) -> bool {
        let Some(view) = create_view(&self.controller) else {
            return false;
        };
        // SAFETY: the view is live; the call only asks about a platform type.
        ok(unsafe { view.isPlatformTypeSupported(kPlatformTypeX11EmbedWindowID) })
    }

    /// Opens the plugin's editor in an X11 window titled `title`, kept above the app's
    /// window when its id is known (`parent`).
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
        let view = create_view(&self.controller).ok_or_else(|| fail("it has no editor".into()))?;
        // SAFETY: the view is live; the call only asks about a platform type.
        if !ok(unsafe { view.isPlatformTypeSupported(kPlatformTypeX11EmbedWindowID) }) {
            return Err(fail(
                "its editor cannot be embedded in an X11 window here".into(),
            ));
        }
        let mut rect: ViewRect = zeroed();
        // SAFETY: `rect` is writable and the view is live.
        if !ok(unsafe { view.getSize(&mut rect) }) {
            return Err(fail("its editor has no size".into()));
        }
        let width = rect.right.saturating_sub(rect.left).clamp(1, MAX_SIZE);
        let height = rect.bottom.saturating_sub(rect.top).clamp(1, MAX_SIZE);
        let (connection, screen) =
            x11rb::connect(None).map_err(|e| fail(format!("there is no X server: {e}")))?;
        let connection = Arc::new(connection);
        let atoms = Atoms::new(&connection).map_err(|e| fail(e.to_string()))?;
        let root = connection
            .setup()
            .roots
            .get(screen)
            .map(|screen| screen.root)
            .ok_or_else(|| fail("the X server has no screen".into()))?;
        let window = connection.generate_id().map_err(|e| fail(e.to_string()))?;
        let screen_info = connection
            .setup()
            .roots
            .get(screen)
            .ok_or_else(|| fail("the X server has no screen".into()))?;
        let auxiliary = CreateWindowAux::new()
            .background_pixel(screen_info.black_pixel)
            .event_mask(
                EventMask::EXPOSURE
                    | EventMask::STRUCTURE_NOTIFY
                    | EventMask::FOCUS_CHANGE
                    | EventMask::KEY_PRESS
                    | EventMask::KEY_RELEASE,
            );
        connection
            .create_window(
                screen_info.root_depth,
                window,
                root,
                0,
                0,
                u16::try_from(width).unwrap_or(1),
                u16::try_from(height).unwrap_or(1),
                0,
                WindowClass::INPUT_OUTPUT,
                screen_info.root_visual,
                &auxiliary,
            )
            .map_err(|e| fail(e.to_string()))?;
        set_title(&connection, window, &atoms, title).map_err(|e| fail(e.to_string()))?;
        connection
            .change_property32(
                PropMode::REPLACE,
                window,
                atoms.wm_protocols,
                AtomEnum::ATOM,
                &[atoms.wm_delete_window],
            )
            .map_err(|e| fail(e.to_string()))?;
        if let Some(parent) = parent.filter(|id| *id != 0) {
            let _ = connection.change_property32(
                PropMode::REPLACE,
                window,
                AtomEnum::WM_TRANSIENT_FOR,
                AtomEnum::WINDOW,
                &[window_of(parent)],
            );
        }
        keep_above(&connection, root, window, &atoms, true);
        let run_loop = Arc::new(RunLoop::default());
        let frame_wrapper = ComWrapper::new(PlugFrame {
            connection: Arc::clone(&connection),
            window,
            run_loop: Arc::clone(&run_loop),
            closed: AtomicBool::new(false),
        });
        let frame = frame_wrapper
            .to_com_ptr::<IPlugFrame>()
            .ok_or_else(|| fail("the host's plug frame could not be made".into()))?;
        // SAFETY: the frame is live and outlives the view; the view may keep a reference.
        if !ok(unsafe { view.setFrame(frame.as_ptr()) }) {
            let _ = connection.destroy_window(window);
            return Err(fail("it refused the host's plug frame".into()));
        }
        // SAFETY: the view is live and the window exists; the pointer is an X11 window id,
        // which the plugin checks on every use (it is not memory of ours).
        if !ok(unsafe {
            view.attached(
                window as usize as *mut c_void,
                kPlatformTypeX11EmbedWindowID,
            )
        }) {
            let _ = connection.destroy_window(window);
            return Err(fail("its editor could not attach to a window".into()));
        }
        if scale.is_finite()
            && scale > 0.0
            && let Some(scale_support) = view.cast::<IPlugViewContentScaleSupport>()
        {
            // SAFETY: the view is live; the call only sets a scale factor.
            let _ = unsafe { scale_support.setContentScaleFactor(scale as f32) };
        }
        connection
            .map_window(window)
            .map_err(|e| fail(e.to_string()))?;
        let _ = connection.flush();
        // SAFETY: the view is live; the editor now has the focus.
        let _ = unsafe { view.onFocus(1) };
        self.editor = Some(Editor {
            connection,
            window,
            view,
            _frame: frame,
            run_loop,
            atoms,
            width: u16::try_from(width).unwrap_or(1),
            height: u16::try_from(height).unwrap_or(1),
        });
        Ok(())
    }

    /// Shows the editor's window again ("bring it to front").
    pub(crate) fn show_editor(&mut self) {
        if let Some(editor) = &mut self.editor {
            editor.show();
        }
    }

    /// Closes the editor (nothing if it is not open).
    pub(crate) fn close_editor(&mut self) {
        if let Some(editor) = self.editor.take() {
            editor.close();
        }
    }

    /// Runs the X11 events, the plugin's timers and file descriptors. Returns true once when
    /// the user closed the window.
    pub(crate) fn tick(&mut self, open: bool) -> bool {
        if !open {
            return false;
        }
        let Some(editor) = &mut self.editor else {
            return false;
        };
        if editor.tick() {
            let editor = self.editor.take();
            if let Some(editor) = editor {
                editor.close();
            }
            return true;
        }
        false
    }
}

impl Editor {
    fn show(&mut self) {
        let _ = self.connection.map_window(self.window);
        let _ = self.connection.configure_window(
            self.window,
            &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
        );
        let _ = self.connection.flush();
        // SAFETY: the view is live.
        let _ = unsafe { self.view.onFocus(1) };
    }

    /// Processes X11 events and runs the plugin's timers; true when the window should close.
    fn tick(&mut self) -> bool {
        loop {
            match self.connection.poll_for_event() {
                Ok(Some(event)) => {
                    if self.handle(&event) {
                        return true;
                    }
                }
                Ok(None) => break,
                Err(_) => return true,
            }
        }
        self.run_loop.tick()
    }

    fn handle(&mut self, event: &Event) -> bool {
        match event {
            Event::ClientMessage(message) => {
                if message.window == self.window
                    && message.type_ == self.atoms.wm_protocols
                    && message.data.as_data32().first() == Some(&self.atoms.wm_delete_window)
                {
                    return true;
                }
            }
            Event::ConfigureNotify(configure) if configure.window == self.window => {
                self.width = configure.width;
                self.height = configure.height;
                let mut rect = ViewRect {
                    left: 0,
                    top: 0,
                    right: i32::from(configure.width),
                    bottom: i32::from(configure.height),
                };
                // SAFETY: the view is live and `rect` is writable.
                let _ = unsafe { self.view.onSize(&mut rect) };
            }
            Event::FocusIn(focus) if focus.event == self.window => {
                // SAFETY: the view is live.
                let _ = unsafe { self.view.onFocus(1) };
            }
            Event::FocusOut(focus) if focus.event == self.window => {
                // SAFETY: the view is live.
                let _ = unsafe { self.view.onFocus(0) };
            }
            _ => {}
        }
        false
    }

    pub(super) fn close(self) {
        // SAFETY: the view is live; detaching releases what it made in the window.
        unsafe {
            let _ = self.view.removed();
            let _ = self.view.setFrame(std::ptr::null_mut());
        }
        let _ = self.connection.destroy_window(self.window);
        let _ = self.connection.flush();
    }
}

/// A top-level X11 window for the plugin's view and its size.
impl Atoms {
    fn new(connection: &RustConnection) -> Result<Self, String> {
        let atom = |name: &[u8]| -> Result<Atom, String> {
            let cookie = connection
                .intern_atom(false, name)
                .map_err(|error| error.to_string())?;
            let reply = cookie.reply().map_err(|error| error.to_string())?;
            Ok(reply.atom)
        };
        Ok(Self {
            wm_protocols: atom(b"WM_PROTOCOLS")?,
            wm_delete_window: atom(b"WM_DELETE_WINDOW")?,
            net_wm_state: atom(b"_NET_WM_STATE")?,
            net_wm_state_above: atom(b"_NET_WM_STATE_ABOVE")?,
            net_wm_name: atom(b"_NET_WM_NAME")?,
            utf8_string: atom(b"UTF8_STRING")?,
        })
    }
}

/// Sets the window's title (both the legacy and the Unicode name).
fn set_title(
    connection: &RustConnection,
    window: Window,
    atoms: &Atoms,
    title: &str,
) -> Result<(), x11rb::errors::ConnectionError> {
    let title = title.replace('\0', "");
    connection.change_property8(
        PropMode::REPLACE,
        window,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        title.as_bytes(),
    )?;
    connection.change_property8(
        PropMode::REPLACE,
        window,
        atoms.net_wm_name,
        atoms.utf8_string,
        title.as_bytes(),
    )?;
    Ok(())
}

/// Asks the window manager to keep the window above others (or stop doing so).
fn keep_above(
    connection: &RustConnection,
    root: Window,
    window: Window,
    atoms: &Atoms,
    above: bool,
) {
    let action = u32::from(above); // 0 remove, 1 add
    let event = ClientMessageEvent::new(
        32,
        window,
        atoms.net_wm_state,
        [action, atoms.net_wm_state_above, 0, 1, 0],
    );
    let _ = connection.send_event(
        false,
        root,
        EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
        event,
    );
    let _ = connection.flush();
}

/// An X11 window id from the app (a `u64` in the wire message).
fn window_of(id: u64) -> u32 {
    u32::try_from(id).unwrap_or(0)
}

/// The plugin's view, made by its controller ("editor").
fn create_view(controller: &ComPtr<IEditController>) -> Option<ComPtr<IPlugView>> {
    // SAFETY: the controller is live; `VIEW_NAME` is a zero-terminated id string.
    let raw = unsafe { controller.createView(VIEW_NAME.as_ptr() as *const i8) };
    // SAFETY: a non-null answer is a view with one reference for us.
    unsafe { ComPtr::from_raw(raw) }
}

/// The host's plug frame: resizes the window, and is also the run loop the plugin asks for.
struct PlugFrame {
    connection: Arc<RustConnection>,
    window: Window,
    run_loop: Arc<RunLoop>,
    closed: AtomicBool,
}

impl std::fmt::Debug for PlugFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlugFrame")
            .field("window", &self.window)
            .finish()
    }
}

impl Class for PlugFrame {
    type Interfaces = (IPlugFrame, IRunLoop);
}

impl IPlugFrameTrait for PlugFrame {
    unsafe fn resizeView(&self, view: *mut IPlugView, new_size: *mut ViewRect) -> tresult {
        if new_size.is_null() {
            return kResultTrue;
        }
        // SAFETY: the interface gives a writable `ViewRect` while it calls us.
        let new_size = unsafe { *new_size };
        let width = new_size
            .right
            .saturating_sub(new_size.left)
            .clamp(1, MAX_SIZE);
        let height = new_size
            .bottom
            .saturating_sub(new_size.top)
            .clamp(1, MAX_SIZE);
        let _ = self.connection.configure_window(
            self.window,
            &ConfigureWindowAux::new()
                .width(u32::try_from(width).unwrap_or(1))
                .height(u32::try_from(height).unwrap_or(1)),
        );
        let _ = self.connection.flush();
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

impl IRunLoopTrait for PlugFrame {
    unsafe fn registerEventHandler(
        &self,
        handler: *mut IEventHandler,
        fd: FileDescriptor,
    ) -> tresult {
        if handler.is_null() {
            return kResultTrue;
        }
        // SAFETY: the plugin passes its own live handler and wants it kept until it
        // unregisters; `to_com_ptr` adds the reference that keeps it alive.
        let Some(reference) = (unsafe { ComRef::from_raw(handler) }) else {
            return kResultTrue;
        };
        let handler = reference.to_com_ptr();
        self.run_loop.register_handler(fd, handler)
    }

    unsafe fn unregisterEventHandler(&self, handler: *mut IEventHandler) -> tresult {
        self.run_loop.unregister_handler(handler);
        kResultTrue
    }

    unsafe fn registerTimer(
        &self,
        handler: *mut ITimerHandler,
        milliseconds: TimerInterval,
    ) -> tresult {
        if handler.is_null() {
            return kResultTrue;
        }
        // SAFETY: the plugin passes its own live timer handler.
        let Some(reference) = (unsafe { ComRef::from_raw(handler) }) else {
            return kResultTrue;
        };
        let handler = reference.to_com_ptr();
        self.run_loop.register_timer(milliseconds, handler)
    }

    unsafe fn unregisterTimer(&self, handler: *mut ITimerHandler) -> tresult {
        self.run_loop.unregister_timer(handler);
        kResultTrue
    }
}

impl Drop for PlugFrame {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}

/// A timer the plugin registered.
struct Timer {
    interval: Duration,
    due: Instant,
    handler: ComPtr<ITimerHandler>,
}

/// The plugin's file descriptors and timers (its X11 connection and its redraws).
#[derive(Default)]
struct RunLoop {
    handlers: Mutex<Vec<(FileDescriptor, ComPtr<IEventHandler>)>>,
    timers: Mutex<Vec<Timer>>,
}

impl RunLoop {
    fn register_handler(&self, fd: FileDescriptor, handler: ComPtr<IEventHandler>) -> tresult {
        let Ok(mut handlers) = self.handlers.lock() else {
            return kResultTrue;
        };
        if handlers.len() < MAX_HOOKS && !handlers.iter().any(|(held, _)| *held == fd) {
            handlers.push((fd, handler));
        }
        kResultTrue
    }

    fn unregister_handler(&self, handler: *mut IEventHandler) {
        if let Ok(mut handlers) = self.handlers.lock() {
            handlers.retain(|(_, held)| !std::ptr::eq(held.as_ptr(), handler));
        }
    }

    fn register_timer(
        &self,
        milliseconds: TimerInterval,
        handler: ComPtr<ITimerHandler>,
    ) -> tresult {
        let Ok(mut timers) = self.timers.lock() else {
            return kResultTrue;
        };
        if timers.len() >= MAX_HOOKS {
            return kResultTrue;
        }
        let interval = Duration::from_millis(milliseconds).max(MIN_TIMER);
        timers.push(Timer {
            interval,
            due: Instant::now()
                .checked_add(interval)
                .unwrap_or_else(Instant::now),
            handler,
        });
        kResultTrue
    }

    fn unregister_timer(&self, handler: *mut ITimerHandler) {
        if let Ok(mut timers) = self.timers.lock() {
            timers.retain(|timer| !std::ptr::eq(timer.handler.as_ptr(), handler));
        }
    }

    /// Calls the due timers and the handlers whose descriptor is ready. True never (kept for
    /// a future close request from a plugin).
    fn tick(&self) -> bool {
        let now = Instant::now();
        let due: Vec<ComPtr<ITimerHandler>> = match self.timers.lock() {
            Ok(mut timers) => timers
                .iter_mut()
                .filter(|timer| timer.due <= now)
                .map(|timer| {
                    timer.due = now.checked_add(timer.interval).unwrap_or(now);
                    ComPtr::clone(&timer.handler)
                })
                .collect(),
            Err(_) => Vec::new(),
        };
        for handler in due {
            // SAFETY: the handler is a live plugin object, kept by the run loop.
            unsafe { handler.onTimer() };
        }
        let ready: Vec<(FileDescriptor, ComPtr<IEventHandler>)> = match self.handlers.lock() {
            Ok(handlers) => {
                let mut descriptors: Vec<libc::pollfd> = handlers
                    .iter()
                    .map(|(fd, _)| libc::pollfd {
                        fd: *fd,
                        events: libc::POLLIN,
                        revents: 0,
                    })
                    .collect();
                if descriptors.is_empty() {
                    return false;
                }
                // SAFETY: `descriptors` has `len` entries; poll only writes `revents` into
                // them and does not keep the pointer.
                let count = unsafe {
                    libc::poll(
                        descriptors.as_mut_ptr(),
                        libc::nfds_t::try_from(descriptors.len()).unwrap_or(0),
                        0,
                    )
                };
                if count <= 0 {
                    return false;
                }
                descriptors
                    .iter()
                    .zip(handlers.iter())
                    .filter(|(descriptor, _)| descriptor.revents != 0)
                    .map(|(_, (fd, handler))| (*fd, ComPtr::clone(handler)))
                    .collect()
            }
            Err(_) => return false,
        };
        for (fd, handler) in ready {
            // SAFETY: the handler is live and the descriptor was the one it registered.
            unsafe { handler.onFDIsSet(fd) };
        }
        false
    }
}
