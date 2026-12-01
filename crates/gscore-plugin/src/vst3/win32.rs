//! The Win32 window a VST3 editor is embedded in on Windows (`native.rs` has the editor).
//!
//! UNSAFE EXCEPTION (docs/plugin-hosting.md, owner approved 2026-11-30): Win32 windows are
//! made and driven through foreign calls without a safe binding, and the window procedure
//! is a callback the system calls.

#![allow(unsafe_code)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Once;

use vst3::ComPtr;
use vst3::Steinberg::{
    FIDString, IPlugView, IPlugViewContentScaleSupport, IPlugViewContentScaleSupportTrait,
    IPlugViewTrait, ViewRect, kPlatformTypeHWND,
};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_UNAWARE, SetThreadDpiAwarenessContext,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CS_HREDRAW, CS_VREDRAW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW,
    DestroyWindow, GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetWindowLongW, IDC_ARROW, IsIconic,
    IsWindow, LoadCursorW, RegisterClassExW, SIZE_MINIMIZED, SW_RESTORE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow, WM_CLOSE, WM_SIZE,
    WNDCLASSEXW, WS_CAPTION, WS_CLIPCHILDREN, WS_EX_APPWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU, WS_THICKFRAME,
};

/// The view attaches to an `HWND` here.
pub(super) const PLATFORM_TYPE: FIDString = kPlatformTypeHWND;
/// The window system's name, for messages.
pub(super) const NAME: &str = "Win32";

/// The window class of every editor window (UTF-16, zero-terminated).
const CLASS: &[u16] = &[
    b'G' as u16,
    b'S' as u16,
    b'c' as u16,
    b'o' as u16,
    b'r' as u16,
    b'e' as u16,
    b'V' as u16,
    b'S' as u16,
    b'T' as u16,
    b'3' as u16,
    0,
];

thread_local! {
    /// Windows whose close button was pressed, not yet seen by their editor.
    static CLOSE_ASKED: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// The view in each window, told its new size while the user drags the frame (the
    /// host's tick does not run during that drag).
    static VIEWS: RefCell<Vec<(usize, ComPtr<IPlugView>)>> = const { RefCell::new(Vec::new()) };
}

/// The window, as the plug frame keeps it to resize it (an `HWND` as a number: a handle the
/// system checks on every use, not memory of ours).
#[derive(Debug, Clone, Copy)]
pub(super) struct WindowRef(usize);

/// An editor's top-level window.
#[derive(Debug)]
pub(super) struct Window {
    hwnd: usize,
}

fn hwnd(id: usize) -> HWND {
    id as HWND
}

/// The windows made on this thread while it lives are scaled by Windows (drawn as 96-dpi
/// ones, then stretched as a picture): for an editor that cannot scale itself. Not the
/// GDI-scaled setting: it scales only GDI's drawing, and TrueVerb's (OpenGL or DirectX)
/// stayed at 100 % in a corner of its 175 % window (2026-12-01). Dropping it gives the
/// thread back its own setting.
#[derive(Debug)]
pub(super) struct ScaledByWindows(DPI_AWARENESS_CONTEXT);

impl ScaledByWindows {
    /// For the editor `view` on a screen of `scale`: `None` when the view scales itself
    /// (it is told the scale) or the screen is not scaled. Such an editor (TrueVerb, a
    /// Waves plugin) drew at 100 % on a 175 % screen; Cubase has Windows scale it too.
    pub(super) fn for_view(view: &ComPtr<IPlugView>, scale: f64) -> Option<Self> {
        if scale.is_nan() || scale <= 1.0 || view.cast::<IPlugViewContentScaleSupport>().is_some() {
            return None;
        }
        // SAFETY: a plain call with a predefined context; it touches no memory of ours.
        let previous = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE) };
        // Null: the system refused (an older Windows); nothing to give back.
        (!previous.is_null()).then_some(Self(previous))
    }
}

impl Drop for ScaledByWindows {
    fn drop(&mut self) {
        // SAFETY: gives the thread back the context it had (one the system returned).
        let _ = unsafe { SetThreadDpiAwarenessContext(self.0) };
    }
}

/// Tells the view the screen's scale (Windows is the platform this call is for).
pub(super) fn set_scale(view: &ComPtr<IPlugView>, scale: f64) {
    if scale.is_finite()
        && scale > 0.0
        && let Some(scale_support) = view.cast::<IPlugViewContentScaleSupport>()
    {
        // SAFETY: the view is live; the call only sets a scale factor.
        let _ = unsafe { scale_support.setContentScaleFactor(scale as f32) };
    }
}

/// Resizes the window so its inside is `width` × `height` pixels.
pub(super) fn resize(window: WindowRef, width: i32, height: i32) {
    let handle = hwnd(window.0);
    // SAFETY: the handle is checked by the system on every call; a window that is gone
    // makes the calls fail.
    unsafe {
        if IsWindow(handle) == 0 {
            return;
        }
        let style = GetWindowLongW(handle, GWL_STYLE) as u32;
        let ex_style = GetWindowLongW(handle, GWL_EXSTYLE) as u32;
        let (outer_width, outer_height) = outer_size(width, height, style, ex_style);
        SetWindowPos(
            handle,
            std::ptr::null_mut(),
            0,
            0,
            outer_width,
            outer_height,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

/// The window's outer size for an inside of `width` × `height`.
fn outer_size(width: i32, height: i32, style: u32, ex_style: u32) -> (i32, i32) {
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    // SAFETY: `rect` is writable; the call only adds the frame's size to it.
    if unsafe { AdjustWindowRectEx(&mut rect, style, 0, ex_style) } == 0 {
        return (width, height);
    }
    (
        rect.right.saturating_sub(rect.left),
        rect.bottom.saturating_sub(rect.top),
    )
}

/// The window procedure: the close button only asks the editor to close (it closes the
/// view before the window goes), and a new size goes to the view at once.
unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_CLOSE => {
            CLOSE_ASKED.with(|asked| {
                if let Ok(mut asked) = asked.try_borrow_mut() {
                    asked.push(window as usize);
                }
            });
            return 0;
        }
        WM_SIZE if wparam != SIZE_MINIMIZED as usize => {
            let view = VIEWS.with(|views| {
                views.try_borrow().ok().and_then(|views| {
                    views
                        .iter()
                        .find(|(id, _)| *id == window as usize)
                        .map(|(_, view)| ComPtr::clone(view))
                })
            });
            if let Some(view) = view {
                let mut rect = ViewRect {
                    left: 0,
                    top: 0,
                    right: i32::from((lparam & 0xffff) as u16),
                    bottom: i32::from(((lparam >> 16) & 0xffff) as u16),
                };
                // SAFETY: the view is live (kept in `VIEWS` until its window goes) and
                // `rect` is writable.
                let _ = unsafe { view.onSize(&mut rect) };
            }
        }
        _ => {}
    }
    // SAFETY: every other message gets the system's default handling, with its arguments.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// Registers the editors' window class, once.
fn register_class() {
    static REGISTERED: Once = Once::new();
    REGISTERED.call_once(|| {
        // SAFETY: plain calls; the class name is a static zero-terminated UTF-16 string and
        // the window procedure lives as long as the program.
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(window_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: GetModuleHandleW(std::ptr::null()),
                hIcon: std::ptr::null_mut(),
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                // Black until the plugin draws, as the X11 window.
                hbrBackground: GetStockObject(BLACK_BRUSH),
                lpszMenuName: std::ptr::null(),
                lpszClassName: CLASS.as_ptr(),
                hIconSm: std::ptr::null_mut(),
            };
            let _ = RegisterClassExW(&class);
        }
    });
}

impl Window {
    /// A window titled `title` whose inside is `width` × `height` pixels, owned by the
    /// app's window `parent` when given (so it stays above the app).
    pub(super) fn open(
        title: &str,
        width: i32,
        height: i32,
        resizable: bool,
        parent: Option<u64>,
    ) -> Result<Self, String> {
        register_class();
        let mut style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
        if resizable {
            style |= WS_THICKFRAME | WS_MAXIMIZEBOX;
        }
        let ex_style = WS_EX_APPWINDOW;
        let (outer_width, outer_height) = outer_size(width, height, style, ex_style);
        let title: Vec<u16> = title
            .replace('\0', "")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let owner = parent
            .and_then(|id| usize::try_from(id).ok())
            .map_or(std::ptr::null_mut(), hwnd);
        // SAFETY: the class is registered; the strings are zero-terminated UTF-16 that live
        // for the call; the owner is a handle the system checks (null for none).
        let handle = unsafe {
            CreateWindowExW(
                ex_style,
                CLASS.as_ptr(),
                title.as_ptr(),
                style,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                outer_width,
                outer_height,
                owner,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        if handle.is_null() {
            return Err("its editor's window could not be made".to_owned());
        }
        Ok(Self {
            hwnd: handle as usize,
        })
    }

    /// The window for the plug frame.
    pub(super) fn reference(&self) -> WindowRef {
        WindowRef(self.hwnd)
    }

    /// The handle the view attaches to.
    pub(super) fn handle(&self) -> *mut c_void {
        hwnd(self.hwnd)
    }

    /// The view the window tells its new sizes to while the user drags its frame.
    pub(super) fn follow(&self, view: &ComPtr<IPlugView>) {
        VIEWS.with(|views| {
            if let Ok(mut views) = views.try_borrow_mut() {
                views.push((self.hwnd, ComPtr::clone(view)));
            }
        });
    }

    /// Shows the window (restored if minimized) and brings it to the front.
    pub(super) fn show(&self) {
        let handle = hwnd(self.hwnd);
        // SAFETY: the handle is checked by the system on every call.
        unsafe {
            let command = if IsIconic(handle) != 0 {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            ShowWindow(handle, command);
            SetForegroundWindow(handle);
        }
    }

    /// Whether the user pressed the close button since the last look.
    pub(super) fn closed_by_user(&self) -> bool {
        CLOSE_ASKED.with(|asked| {
            let Ok(mut asked) = asked.try_borrow_mut() else {
                return false;
            };
            let before = asked.len();
            asked.retain(|id| *id != self.hwnd);
            asked.len() != before
        })
    }

    /// The size of the window's inside, in pixels (none while minimized).
    pub(super) fn client_size(&self) -> Option<(i32, i32)> {
        let handle = hwnd(self.hwnd);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: `rect` is writable; the handle is checked by the system.
        unsafe {
            if IsIconic(handle) != 0 || GetClientRect(handle, &mut rect) == 0 {
                return None;
            }
        }
        Some((
            rect.right.saturating_sub(rect.left),
            rect.bottom.saturating_sub(rect.top),
        ))
    }

    /// Destroys the window (the view was removed from it first).
    pub(super) fn destroy(self) {
        VIEWS.with(|views| {
            if let Ok(mut views) = views.try_borrow_mut() {
                views.retain(|(id, _)| *id != self.hwnd);
            }
        });
        let _ = self.closed_by_user();
        // SAFETY: the window is ours and made on this thread; the system checks the handle.
        unsafe {
            DestroyWindow(hwnd(self.hwnd));
        }
    }
}
