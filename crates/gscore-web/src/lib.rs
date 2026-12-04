//! A web page inside the app (M27): the Chromium Embedded Framework (CEF) renders the page
//! off screen into pixels the app draws in a window of its own, and takes the pointer's
//! moves, clicks and wheel from it. The app uses it for YouTube's embedded player, which
//! plays only in a browser engine; bundling Chromium makes it the same on every system,
//! with nothing for the user to install (owner's decision, 2026-12-04).
//!
//! CEF runs a few helper processes (renderer, GPU, audio, network). They are the app's
//! own program started again: [`run_helper_process`] must be the first call in `main`,
//! and returns the exit code when this process is such a helper.
//!
//! Everything else runs on the app's main thread: [`WebView::open`] starts CEF the first
//! time, [`pump`] does CEF's pending work and is called once a frame, and the page's
//! console lines come back through [`WebView::take_console`] (the page talks to the app
//! that way; the app talks to the page with [`WebView::run_script`]).
//!
//! The CEF files (`libcef`, its `.pak` and `.dat` files, `locales/`) lie beside the
//! program in a release; in a development build they are where the `cef` crate put its
//! download ([`cef_dir`]).
//!
//! `unsafe` here: the painted frame comes as a pointer and a size (the design note's
//! exception, see `xtask/src/unsafe_check.rs`); the wrapper macros of the `cef` crate expand
//! to `unsafe` code of their own.

#![allow(unsafe_code)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use cef::{args::Args, *};

/// The folder of the CEF files this build was made with (a development build finds them
/// there when they are not beside the program).
const BUILD_CEF_DIR: &str = env!("GSCORE_CEF_DIR");

/// The folder the CEF files are in: beside the program (a release), else the build's
/// (Linux and Windows; on macOS they are in the app's bundle).
pub fn cef_dir() -> PathBuf {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    match beside {
        Some(dir) if dir.join(LIBRARY).is_file() => dir,
        _ => PathBuf::from(BUILD_CEF_DIR),
    }
}

#[cfg(target_os = "windows")]
const LIBRARY: &str = "libcef.dll";
#[cfg(target_os = "macos")]
const LIBRARY: &str = "Chromium Embedded Framework.framework/Chromium Embedded Framework";
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const LIBRARY: &str = "libcef.so";

/// macOS: CEF is a framework inside the app's bundle, loaded at run time before any CEF
/// call: `GuitarScore.app/Contents/Frameworks/` from the app, three folders up from a
/// helper (`… /Frameworks/GuitarScore Helper.app/Contents/MacOS/`). The helpers are apps
/// of their own there, which Chromium finds by their names.
#[cfg(target_os = "macos")]
fn load_framework(helper: bool) -> Result<(), String> {
    static LOADED: Mutex<Option<bool>> = Mutex::new(None);
    let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(ok) = *loaded {
        return if ok {
            Ok(())
        } else {
            Err("the video player's files could not be loaded".to_owned())
        };
    }
    let exe = std::env::current_exe().map_err(|e| format!("no program path: {e}"))?;
    let frameworks = exe
        .parent()
        .map(|dir| dir.join(if helper { "../../.." } else { "../Frameworks" }))
        .ok_or("no program folder")?;
    if !frameworks.join(LIBRARY).is_file() {
        return Err(format!(
            "the video player's files are missing ({}; the app runs from its bundle only)",
            frameworks.display()
        ));
    }
    let loader = cef::library_loader::LibraryLoader::new(&exe, helper);
    let ok = loader.load();
    // Loaded for the whole run (the loader unloads it when dropped).
    std::mem::forget(loader);
    *loaded = Some(ok);
    if ok {
        Ok(())
    } else {
        Err("the video player's files could not be loaded".to_owned())
    }
}

/// The switches every CEF process gets.
fn add_switches(command_line: &mut CommandLine) {
    for switch in [
        // The app starts and pauses the video itself, without a click in the page.
        ("autoplay-policy", Some("no-user-gesture-required")),
        // No keyring prompt on Linux for the page's cookies.
        ("password-store", Some("basic")),
        ("use-mock-keychain", None),
        ("noerrdialogs", None),
        ("hide-crash-restore-bubble", None),
        // The page is drawn into pixels the app shows: no GPU process of CEF's own (it
        // would fight the app's for the GPU on some drivers).
        ("disable-gpu", None),
        ("disable-gpu-compositing", None),
    ] {
        match switch {
            (name, Some(value)) => {
                command_line.append_switch_with_value(Some(&name.into()), Some(&value.into()));
            }
            (name, None) => command_line.append_switch(Some(&name.into())),
        }
    }
}

#[derive(Clone)]
struct AppState;

wrap_app! {
    struct AppBuilder {
        state: AppState,
    }

    impl App {
        fn on_before_command_line_processing(
            &self,
            _process_type: Option<&CefString>,
            command_line: Option<&mut CommandLine>,
        ) {
            if let Some(command_line) = command_line {
                add_switches(command_line);
            }
        }
    }
}

fn app() -> App {
    AppBuilder::new(AppState)
}

/// Runs this process as one of CEF's helpers if it is one (the `--type=` switch CEF gives
/// them): returns its exit code then, `None` for the app itself.
pub fn run_helper_process() -> Option<i32> {
    let is_helper = std::env::args().any(|arg| arg.starts_with("--type="));
    if !is_helper {
        return None;
    }
    #[cfg(target_os = "macos")]
    if load_framework(true).is_err() {
        return Some(1);
    }
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
    let args = Args::new();
    let mut app = app();
    let code = execute_process(
        Some(args.as_main_args()),
        Some(&mut app),
        std::ptr::null_mut(),
    );
    Some(code.max(0))
}

/// CEF, once started (it cannot be started twice in one process).
static STARTED: Mutex<Option<Result<(), String>>> = Mutex::new(None);

/// Starts CEF in this process (the first time; later calls return the first outcome).
/// `cache`: the folder the page's cookies and cache go to.
fn start(cache: Option<&Path>) -> Result<(), String> {
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(outcome) = started.as_ref() {
        return outcome.clone();
    }
    let outcome = (|| {
        let text = |path: &Path| CefString::from(path.to_string_lossy().as_ref());
        let mut settings = Settings {
            no_sandbox: 1,
            windowless_rendering_enabled: 1,
            external_message_pump: 1,
            locale: "en-US".into(),
            log_severity: LogSeverity::WARNING,
            persist_session_cookies: 1,
            ..Default::default()
        };
        // macOS: the framework holds the resources, and the helper apps beside it are
        // found by their names.
        #[cfg(target_os = "macos")]
        load_framework(false)?;
        #[cfg(not(target_os = "macos"))]
        {
            let dir = cef_dir();
            if !dir.join(LIBRARY).is_file() {
                return Err(format!(
                    "the video player's files are missing ({})",
                    dir.display()
                ));
            }
            // Chromium's helper processes are this program started again.
            let exe = std::env::current_exe().map_err(|e| format!("no program path: {e}"))?;
            settings.browser_subprocess_path = text(&exe);
            settings.resources_dir_path = text(&dir);
            settings.locales_dir_path = text(&dir.join("locales"));
        }
        let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);
        if let Some(cache) = cache {
            let _ = std::fs::create_dir_all(cache);
            settings.root_cache_path = text(cache);
            settings.cache_path = text(cache);
            settings.log_file = text(&cache.join("cef.log"));
        }
        let args = Args::new();
        let mut app = app();
        if initialize(
            Some(args.as_main_args()),
            Some(&settings),
            Some(&mut app),
            std::ptr::null_mut(),
        ) != 1
        {
            return Err("the video player did not start".to_owned());
        }
        Ok(())
    })();
    *started = Some(outcome.clone());
    outcome
}

/// Does CEF's pending work (call once a frame from the main thread while a page is open).
pub fn pump() {
    if matches!(
        *STARTED.lock().unwrap_or_else(PoisonError::into_inner),
        Some(Ok(()))
    ) {
        do_message_loop_work();
    }
}

/// Stops CEF (when the app ends, after every page is closed).
pub fn shut_down() {
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(*started, Some(Ok(()))) {
        shutdown();
        *started = Some(Err("the video player was stopped".to_owned()));
    }
}

/// The page as last painted: `width` × `height` pixels, 4 bytes each (red, green, blue,
/// alpha, premultiplied), row by row.
#[derive(Debug, Clone, Default)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Arc<Vec<u8>>,
    /// Counts the paints: a new number is a new picture.
    pub serial: u64,
}

/// What the handlers share with the view.
#[derive(Debug, Default)]
struct Shared {
    /// The view's size in logical pixels, and pixels per logical pixel.
    size: (i32, i32),
    scale: f32,
    frame: Picture,
    console: Vec<String>,
}

type SharedRef = Arc<Mutex<Shared>>;

fn lock(shared: &SharedRef) -> std::sync::MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Clone)]
struct Painter(SharedRef);

wrap_render_handler! {
    struct RenderHandlerBuilder {
        painter: Painter,
    }

    impl RenderHandler {
        fn view_rect(&self, _browser: Option<&mut Browser>, rect: Option<&mut Rect>) {
            if let Some(rect) = rect {
                let (width, height) = lock(&self.painter.0).size;
                rect.x = 0;
                rect.y = 0;
                rect.width = width.max(1);
                rect.height = height.max(1);
            }
        }

        fn screen_info(
            &self,
            _browser: Option<&mut Browser>,
            screen_info: Option<&mut ScreenInfo>,
        ) -> ::std::os::raw::c_int {
            match screen_info {
                Some(info) => {
                    info.device_scale_factor = lock(&self.painter.0).scale.max(0.5);
                    1
                }
                None => 0,
            }
        }

        fn on_paint(
            &self,
            _browser: Option<&mut Browser>,
            type_: PaintElementType,
            _dirty_rects: Option<&[Rect]>,
            buffer: *const u8,
            width: ::std::os::raw::c_int,
            height: ::std::os::raw::c_int,
        ) {
            if type_ != PaintElementType::VIEW || buffer.is_null() {
                return;
            }
            let (Ok(width), Ok(height)) = (usize::try_from(width), usize::try_from(height)) else {
                return;
            };
            let Some(length) = width.checked_mul(height).and_then(|n| n.checked_mul(4)) else {
                return;
            };
            // SAFETY: CEF hands a buffer of `width` × `height` BGRA pixels, valid for the
            // call; it is copied before returning.
            let bgra = unsafe { std::slice::from_raw_parts(buffer, length) };
            // Turned into the order the app's textures take, here, while CEF paints.
            let mut pixels = Vec::with_capacity(length);
            for &[b, g, r, a] in bgra.as_chunks::<4>().0 {
                pixels.extend_from_slice(&[r, g, b, a]);
            }
            let mut shared = lock(&self.painter.0);
            let serial = shared.frame.serial.wrapping_add(1);
            shared.frame = Picture {
                width,
                height,
                rgba: Arc::new(pixels),
                serial,
            };
        }
    }
}

#[derive(Clone)]
struct Console(SharedRef);

wrap_display_handler! {
    struct DisplayHandlerBuilder {
        console: Console,
    }

    impl DisplayHandler {
        fn on_console_message(
            &self,
            _browser: Option<&mut Browser>,
            _level: LogSeverity,
            message: Option<&CefString>,
            _source: Option<&CefString>,
            _line: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            if let Some(message) = message {
                let mut shared = lock(&self.console.0);
                // A page that logs without end is not kept without end.
                if shared.console.len() < 10_000 {
                    shared.console.push(message.to_string());
                }
            }
            // Handled: not written to CEF's own log.
            1
        }
    }
}

/// Where the page may go: the address it was opened at (its origin), and `https` sites
/// of the hosts given (a host and its subdomains).
#[derive(Debug, Clone)]
struct Allowed {
    origin: String,
    hosts: Vec<String>,
}

impl Allowed {
    fn new(url: &str, hosts: &[&str]) -> Self {
        Self {
            origin: origin(url).unwrap_or_default(),
            hosts: hosts.iter().map(|host| host.to_ascii_lowercase()).collect(),
        }
    }

    /// Whether the page may load `url` (a navigation of the page or of a frame in it).
    fn allows(&self, url: &str) -> bool {
        let Some(origin) = origin(url) else {
            // `about:blank` and the like: no address to go to.
            return url == "about:blank" || url.starts_with("about:srcdoc");
        };
        if !self.origin.is_empty() && origin == self.origin {
            return true;
        }
        let Some(host) = origin.strip_prefix("https://") else {
            return false;
        };
        // A port is allowed only as https's own.
        let host = host.strip_suffix(":443").unwrap_or(host);
        self.hosts.iter().any(|allowed| {
            host == allowed
                || host
                    .strip_suffix(allowed.as_str())
                    .is_some_and(|sub| sub.ends_with('.'))
        })
    }
}

/// `scheme://host[:port]` of an `http` or `https` address, lowercased; `None` for any other
/// scheme (`file:`, `data:`, `javascript:` …) or an address with user info.
fn origin(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return None;
    }
    Some(format!("{scheme}://{}", authority.to_ascii_lowercase()))
}

wrap_request_handler! {
    struct RequestHandlerBuilder {
        allowed: Allowed,
    }

    impl RequestHandler {
        // Every navigation outside the allowed sites is cancelled: a page that came from
        // somewhere (a link in it, a redirect) cannot take the window anywhere else.
        fn on_before_browse(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            request: Option<&mut Request>,
            _user_gesture: ::std::os::raw::c_int,
            _is_redirect: ::std::os::raw::c_int,
        ) -> ::std::os::raw::c_int {
            let Some(request) = request else {
                return 1;
            };
            let url = CefString::from(&request.url()).to_string();
            let allowed = self.allowed.allows(&url);
            if !allowed {
                log::info!(target: "gscore_web", "not opened: {}", origin(&url).unwrap_or(url));
            }
            i32::from(!allowed)
        }
    }
}

#[derive(Clone)]
struct NoPopups;

wrap_life_span_handler! {
    struct LifeSpanHandlerBuilder {
        no_popups: NoPopups,
    }

    impl LifeSpanHandler {
        // A link that opens a new window (YouTube's logo, "Watch on YouTube") opens none:
        // the page is the app's player.
        #[allow(clippy::too_many_arguments)]
        fn on_before_popup(
            &self,
            _browser: Option<&mut Browser>,
            _frame: Option<&mut Frame>,
            _popup_id: ::std::os::raw::c_int,
            _target_url: Option<&CefString>,
            _target_frame_name: Option<&CefString>,
            _target_disposition: WindowOpenDisposition,
            _user_gesture: ::std::os::raw::c_int,
            _popup_features: Option<&PopupFeatures>,
            _window_info: Option<&mut WindowInfo>,
            _client: Option<&mut Option<Client>>,
            _settings: Option<&mut BrowserSettings>,
            _extra_info: Option<&mut Option<DictionaryValue>>,
            _no_javascript_access: Option<&mut ::std::os::raw::c_int>,
        ) -> ::std::os::raw::c_int {
            1
        }
    }
}

wrap_client! {
    struct ClientBuilder {
        render: RenderHandler,
        display: DisplayHandler,
        life_span: LifeSpanHandler,
        request: RequestHandler,
    }

    impl Client {
        fn render_handler(&self) -> Option<RenderHandler> {
            Some(self.render.clone())
        }

        fn display_handler(&self) -> Option<DisplayHandler> {
            Some(self.display.clone())
        }

        fn life_span_handler(&self) -> Option<LifeSpanHandler> {
            Some(self.life_span.clone())
        }

        fn request_handler(&self) -> Option<RequestHandler> {
            Some(self.request.clone())
        }
    }
}

/// A mouse button for [`WebView::click`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Middle,
    Right,
}

/// The keys held with a pointer event or key.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Modifiers {
    /// CEF's event flags.
    fn flags(self) -> u32 {
        u32::from(self.shift) << 1 | u32::from(self.ctrl) << 2 | u32::from(self.alt) << 3
    }
}

/// A key for [`WebView::key`]: the ones a form needs besides typed text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Backspace,
    Tab,
    Enter,
    Escape,
    Space,
    PageUp,
    PageDown,
    End,
    Home,
    Left,
    Up,
    Right,
    Down,
    Delete,
    /// A letter or digit (with Ctrl: select all, copy, paste …).
    Char(char),
}

impl Key {
    /// The Windows virtual key code, which CEF takes on every system.
    fn code(self) -> i32 {
        match self {
            Key::Backspace => 0x08,
            Key::Tab => 0x09,
            Key::Enter => 0x0D,
            Key::Escape => 0x1B,
            Key::Space => 0x20,
            Key::PageUp => 0x21,
            Key::PageDown => 0x22,
            Key::End => 0x23,
            Key::Home => 0x24,
            Key::Left => 0x25,
            Key::Up => 0x26,
            Key::Right => 0x27,
            Key::Down => 0x28,
            Key::Delete => 0x2E,
            Key::Char(c) => i32::try_from(u32::from(c.to_ascii_uppercase())).unwrap_or(0),
        }
    }
}

/// One page, rendered off screen.
pub struct WebView {
    browser: Browser,
    shared: SharedRef,
}

impl std::fmt::Debug for WebView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebView").finish_non_exhaustive()
    }
}

impl WebView {
    /// Opens `url` in a page of `size` logical pixels; the page and its frames may then go
    /// only to `url`'s own origin and to `https` sites of `hosts` (and their subdomains), at `scale` pixels per logical pixel,
    /// starting CEF first if it is not yet (its cookies and cache in `cache`).
    pub fn open(
        url: &str,
        hosts: &[&str],
        size: (u32, u32),
        scale: f32,
        cache: Option<&Path>,
    ) -> Result<Self, String> {
        let allowed = Allowed::new(url, hosts);
        if !allowed.allows(url) {
            return Err(format!("the page {url} is not allowed"));
        }
        start(cache)?;
        let shared: SharedRef = Arc::new(Mutex::new(Shared {
            size: logical(size),
            scale,
            ..Shared::default()
        }));
        let window = WindowInfo {
            windowless_rendering_enabled: 1,
            ..Default::default()
        };
        let settings = BrowserSettings {
            windowless_frame_rate: 60,
            ..Default::default()
        };
        let mut client = ClientBuilder::new(
            RenderHandlerBuilder::new(Painter(Arc::clone(&shared))),
            DisplayHandlerBuilder::new(Console(Arc::clone(&shared))),
            LifeSpanHandlerBuilder::new(NoPopups),
            RequestHandlerBuilder::new(allowed),
        );
        let browser = browser_host_create_browser_sync(
            Some(&window),
            Some(&mut client),
            Some(&url.into()),
            Some(&settings),
            None,
            None,
        )
        .ok_or_else(|| "the video player could not open the page".to_owned())?;
        Ok(Self { browser, shared })
    }

    /// The page as last painted.
    pub fn picture(&self) -> Picture {
        lock(&self.shared).frame.clone()
    }

    /// The page's console lines since the last call.
    pub fn take_console(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.shared).console)
    }

    /// The page is `size` logical pixels now, at `scale` pixels per logical pixel.
    pub fn resize(&self, size: (u32, u32), scale: f32) {
        let mut shared = lock(&self.shared);
        let size = logical(size);
        let changed_scale = (shared.scale - scale).abs() > f32::EPSILON;
        if shared.size == size && !changed_scale {
            return;
        }
        shared.size = size;
        shared.scale = scale;
        drop(shared);
        if let Some(host) = self.browser.host() {
            if changed_scale {
                host.notify_screen_info_changed();
            }
            host.was_resized();
        }
    }

    /// Runs `code` in the page.
    pub fn run_script(&self, code: &str) {
        if let Some(frame) = self.browser.main_frame() {
            frame.execute_java_script(Some(&code.into()), Some(&"".into()), 0);
        }
    }

    /// Loads `url` in the page.
    pub fn load(&self, url: &str) {
        if let Some(frame) = self.browser.main_frame() {
            frame.load_url(Some(&url.into()));
        }
    }

    /// The pointer moved to (`x`, `y`) in the page (logical pixels); `left`: it left it.
    pub fn pointer_moved(&self, (x, y): (i32, i32), left: bool) {
        if let Some(host) = self.browser.host() {
            host.send_mouse_move_event(Some(&MouseEvent { x, y, modifiers: 0 }), i32::from(left));
        }
    }

    /// `button` went down (or `up`) at (`x`, `y`), the `clicks`th time in a row (2: a
    /// double click).
    pub fn click(&self, (x, y): (i32, i32), button: Button, up: bool, clicks: i32) {
        let button = match button {
            Button::Left => MouseButtonType::LEFT,
            Button::Middle => MouseButtonType::MIDDLE,
            Button::Right => MouseButtonType::RIGHT,
        };
        if let Some(host) = self.browser.host() {
            host.send_mouse_click_event(
                Some(&MouseEvent { x, y, modifiers: 0 }),
                button,
                i32::from(up),
                clicks.max(1),
            );
        }
    }

    /// `key` went down (or `up`). Enter and Tab also type their character, as a browser's
    /// window does.
    pub fn key(&self, key: Key, up: bool, modifiers: Modifiers) {
        let Some(host) = self.browser.host() else {
            return;
        };
        let event = KeyEvent {
            type_: if up {
                KeyEventType::KEYUP
            } else {
                KeyEventType::RAWKEYDOWN
            },
            modifiers: modifiers.flags(),
            windows_key_code: key.code(),
            native_key_code: key.code(),
            ..Default::default()
        };
        host.send_key_event(Some(&event));
        let typed = match key {
            Key::Enter => Some('\r'),
            Key::Tab => Some('\t'),
            _ => None,
        };
        if let (false, Some(c)) = (up, typed) {
            self.send_char(c, modifiers);
        }
    }

    /// `text` typed.
    pub fn type_text(&self, text: &str) {
        for c in text.chars() {
            self.send_char(c, Modifiers::default());
        }
    }

    fn send_char(&self, c: char, modifiers: Modifiers) {
        let Some(host) = self.browser.host() else {
            return;
        };
        let mut units = [0_u16; 2];
        for unit in c.encode_utf16(&mut units).iter() {
            let event = KeyEvent {
                type_: KeyEventType::CHAR,
                modifiers: modifiers.flags(),
                windows_key_code: i32::from(*unit),
                character: *unit,
                unmodified_character: *unit,
                ..Default::default()
            };
            host.send_key_event(Some(&event));
        }
    }

    /// The page has the keys (or not).
    pub fn focus(&self, focused: bool) {
        if let Some(host) = self.browser.host() {
            host.set_focus(i32::from(focused));
        }
    }

    /// The page is not seen (or is again): it stops painting meanwhile.
    pub fn set_hidden(&self, hidden: bool) {
        if let Some(host) = self.browser.host() {
            host.was_hidden(i32::from(hidden));
        }
    }

    /// The wheel turned by (`dx`, `dy`) pixels over (`x`, `y`).
    pub fn wheel(&self, (x, y): (i32, i32), (dx, dy): (i32, i32)) {
        if let Some(host) = self.browser.host() {
            host.send_mouse_wheel_event(Some(&MouseEvent { x, y, modifiers: 0 }), dx, dy);
        }
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        if let Some(host) = self.browser.host() {
            host.close_browser(1);
        }
    }
}

/// A size in logical pixels as CEF takes it (at least 1 × 1).
fn logical((width, height): (u32, u32)) -> (i32, i32) {
    (
        i32::try_from(width).unwrap_or(i32::MAX).max(1),
        i32::try_from(height).unwrap_or(i32::MAX).max(1),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_goes_only_where_it_is_allowed() {
        let allowed = Allowed::new("http://127.0.0.1:4711/?v=x", &["youtube.com", "google.com"]);
        for url in [
            "http://127.0.0.1:4711/?v=aB3_dE5-gH7",
            "https://www.youtube.com/embed/aB3_dE5-gH7",
            "https://youtube.com/",
            "https://accounts.google.com/signin",
            "HTTPS://WWW.YOUTUBE.COM:443/x",
            "about:blank",
        ] {
            assert!(allowed.allows(url), "{url}");
        }
        for url in [
            "http://127.0.0.1:4712/",
            "http://www.youtube.com/",
            "https://evil.example/",
            "https://youtube.com.evil.example/",
            "https://notyoutube.com/",
            "https://youtube.com@evil.example/",
            "https://www.youtube.com:8443/",
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,x",
            "chrome://settings",
        ] {
            assert!(!allowed.allows(url), "{url}");
        }
    }
}
