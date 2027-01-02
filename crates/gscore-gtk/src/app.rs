//! The GTK 4 window: a `GtkOverlay` with the `GtkGLArea` egui draws into and the hidden
//! WebKitGTK view over the Video window, the app's input and window commands, and the
//! shared startup/shutdown.
//!
//! A template from `gtk-egui-area` 0.3.0 (MIT, ilya-zlobintsev; see `THIRD_PARTY.md`)
//! fixed for egui 0.37, this app's window commands and the EGL loader. The eframe window
//! stays the fallback when this library is missing or the app is started with
//! `GSCORE_NO_GTK=1`.

use std::cell::RefCell;
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gtk4::prelude::*;
use gtk4::{gdk, glib};

use gscore_app::{GuitarScoreApp, startup};

use crate::host::GtkHost;
use crate::input;

/// One entry of the input queue.
enum Queued {
    Event(egui::Event),
    /// A paste whose text is not here yet; `asked` once the clipboard is being read.
    Paste {
        number: u64,
        asked: bool,
    },
}

/// What the GTK signal handlers collect between frames.
pub(crate) struct Input {
    events: VecDeque<Queued>,
    /// The number of the last paste, to tell its answer from another's.
    pastes: u64,
    pub(crate) dropped: Vec<PathBuf>,
    pub(crate) modifiers: egui::Modifiers,
    pub(crate) pointer: Option<egui::Pos2>,
    pub(crate) held: HashSet<u32>,
    /// The trackpad's scrolling, which goes on after the fingers lifted.
    pub(crate) coast: crate::coast::Coast,
    pub(crate) focused: bool,
    /// The user asked the window to close; the app answers with Close or CancelClose.
    pub(crate) close_requested: bool,
    /// The app answered Close: let GTK's next close request destroy the window.
    pub(crate) allow_close: bool,
    pub(crate) cursor: Option<egui::CursorIcon>,
    /// Asks the window for a frame. Every event that arrives between frames goes through
    /// [`Input::push`], which calls this: GTK does not redraw a `GtkGLArea` by itself, so
    /// without it a key press would wait for egui's next scheduled repaint (or forever).
    wake: Option<Rc<dyn Fn()>>,
}

impl Input {
    /// Pushes an event and asks for the frame that will hand it to egui.
    pub(crate) fn push(&mut self, event: egui::Event) {
        self.events.push_back(Queued::Event(event));
        self.wake();
    }

    /// Queues a paste. GTK hands out the clipboard's text later, so the paste keeps its
    /// place: what is pressed after it (a Tab to the next field) waits behind it.
    pub(crate) fn push_paste(&mut self) {
        self.pastes = self.pastes.wrapping_add(1);
        self.events.push_back(Queued::Paste {
            number: self.pastes,
            asked: false,
        });
        self.wake();
    }

    /// The events the next frame handles: all up to a paste still without its text.
    pub(crate) fn take_events(&mut self) -> Vec<egui::Event> {
        let mut events = Vec::new();
        while let Some(queued) = self.events.pop_front() {
            match queued {
                Queued::Event(event) => events.push(event),
                paste @ Queued::Paste { .. } => {
                    self.events.push_front(paste);
                    break;
                }
            }
        }
        events
    }

    /// The paste to read the clipboard for now: the first in the queue, once. A copy
    /// before it was handled in an earlier frame, so the clipboard is up to date.
    pub(crate) fn paste_to_read(&mut self) -> Option<u64> {
        match self.events.front_mut() {
            Some(Queued::Paste { number, asked }) if !*asked => {
                *asked = true;
                Some(*number)
            }
            _ => None,
        }
    }

    /// Puts the clipboard's text in the place of paste `number`; without text the paste
    /// is dropped. Text that comes after the paste was given up is still pasted.
    pub(crate) fn finish_paste(&mut self, number: u64, text: Option<String>) {
        let place = self.events.iter().position(
            |queued| matches!(queued, Queued::Paste { number: waiting, .. } if *waiting == number),
        );
        let paste = text.map(|text| Queued::Event(egui::Event::Paste(text)));
        match (place.and_then(|place| self.events.get_mut(place)), paste) {
            (Some(waiting), Some(paste)) => *waiting = paste,
            (None, Some(paste)) => self.events.push_back(paste),
            (Some(_), None) => {
                if let Some(place) = place {
                    self.events.remove(place);
                }
            }
            (None, None) => return,
        }
        self.wake();
    }

    /// Queues a dropped file and asks for the frame that opens it.
    pub(crate) fn push_dropped(&mut self, path: PathBuf) {
        self.dropped.push(path);
        self.wake();
    }

    /// Sets what asks for a frame (the GL area, once it exists).
    pub(crate) fn set_wake(&mut self, wake: Rc<dyn Fn()>) {
        self.wake = Some(wake);
    }

    pub(crate) fn wake(&self) {
        if let Some(wake) = &self.wake {
            wake();
        }
    }
}

impl Default for Input {
    fn default() -> Self {
        Self {
            events: VecDeque::new(),
            pastes: 0,
            dropped: Vec::new(),
            modifiers: egui::Modifiers::NONE,
            pointer: None,
            held: HashSet::new(),
            coast: crate::coast::Coast::default(),
            focused: true,
            close_requested: false,
            allow_close: false,
            cursor: None,
            wake: None,
        }
    }
}

/// The window's egui side: context, app, painter and the GL objects that must outlive it.
struct AppState {
    ctx: egui::Context,
    app: Option<GuitarScoreApp>,
    host: GtkHost,
    painter: Option<egui_glow::Painter>,
    /// The EGL library the GL function pointers point into.
    egl: Option<libloading::Library>,
    im: gtk4::IMMulticontext,
    start: Instant,
    max_texture_side: usize,
    /// The earliest of the repaints egui asked for, so timeouts do not pile up.
    next_repaint: Option<Instant>,
    input: Rc<RefCell<Input>>,
}

/// A file dropped on the window.
#[derive(Debug)]
struct NativeFile {
    path: PathBuf,
}

impl egui::DroppedFile for NativeFile {
    fn path(&self) -> &Path {
        &self.path
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.path).map_err(|error| error.to_string())
    }
}

/// Runs the app in a GTK window; the process exits with the returned code.
pub(crate) fn run() -> i32 {
    // GTK first: without a display (or GTK 4 itself) the eframe window is still tried.
    if gtk4::init().is_err() {
        eprintln!("guitarscore: GTK 4 cannot open a display; using the eframe window");
        return 78;
    }
    glib::set_prgname(Some("guitarscore"));

    let logger = startup::install_logging();
    let asked = startup::parse_command_line_or_exit(std::env::args_os().skip(1));
    let shares_window = asked.shares_window();
    let startup::CommandLine {
        file,
        diff,
        merge,
        automation,
        ..
    } = asked;
    startup::attach_logging(logger, file.as_deref());
    let backend = gdk::Display::default()
        .map(|display| display.name().to_string())
        .unwrap_or_else(|| "no display".to_owned());
    log::info!(
        target: startup::LOG_TARGET,
        "window backend: GTK {}.{}.{} ({backend}), egui_glow",
        gtk4::major_version(),
        gtk4::minor_version(),
        gtk4::micro_version()
    );
    log::info!(
        target: startup::LOG_TARGET,
        "video: WebKitGTK {}.{}.{} view over the egui Video window (H.264 needs GStreamer's \
         gst-libav)",
        webkit6::functions::major_version(),
        webkit6::functions::minor_version(),
        webkit6::functions::micro_version()
    );
    let mut automation = match automation {
        Some(asked) => match startup::Automation::start(asked) {
            Ok(automation) => Some(automation),
            Err(message) => {
                eprintln!("guitarscore: {message}");
                return 1;
            }
        },
        None => None,
    };
    let automation_connection = automation
        .as_ref()
        .and_then(startup::Automation::connection_path)
        .map(Path::to_path_buf);
    let (settings_store, settings, problem) = startup::load_settings();
    let startup = startup::Startup::new(file, diff, merge, settings_store, settings, problem)
        .sharing_window(shares_window);

    let application = gtk4::Application::builder().build();
    // `connect_activate` may run again (a second launch); the app is built once.
    let startup = Rc::new(RefCell::new(Some(startup)));
    let automation = Rc::new(RefCell::new(automation.take()));
    let window = Rc::new(RefCell::new(None::<Rc<RefCell<AppState>>>));
    application.connect_activate({
        let window = window.clone();
        move |application| {
            if let Some(existing) = window.borrow().as_ref() {
                existing.borrow().host.window().present();
                return;
            }
            if let Some(state) = build(application, &startup, &automation) {
                *window.borrow_mut() = Some(state);
            }
        }
    });
    // `run_with_args` keeps GTK out of our command line (clap already read it) and off
    // the file names it would otherwise treat as files to open itself.
    let code = application.run_with_args::<&str>(&[]);
    if let Some(state) = window.borrow_mut().take()
        && let Some(mut app) = state.borrow_mut().app.take()
    {
        app.shutdown();
    }
    startup::shutdown(automation_connection.as_deref());
    i32::from(code.get())
}

/// Builds the window, the area, the app and every signal handler. Returns `None` when the
/// app was already built (a second activation).
fn build(
    application: &gtk4::Application,
    startup: &Rc<RefCell<Option<startup::Startup>>>,
    automation: &Rc<RefCell<Option<startup::Automation>>>,
) -> Option<Rc<RefCell<AppState>>> {
    let window_state = startup.borrow().as_ref().and_then(|s| s.settings().window);

    let window = gtk4::ApplicationWindow::builder()
        .application(application)
        .title("GuitarScore")
        .default_width(1100)
        .default_height(800)
        .build();
    // The app draws its own title bar (song title, window buttons) and no frame.
    window.set_decorated(false);
    window.set_size_request(400, 300);
    let width = window_state.map_or(1100, |state| {
        state.width.round().clamp(1.0, 100_000.0) as i32
    });
    let height = window_state.map_or(800, |state| {
        state.height.round().clamp(1.0, 100_000.0) as i32
    });
    window.set_default_size(width, height);
    window.set_icon_name(Some("guitarscore"));
    gtk4::Window::set_default_icon_name("guitarscore");

    let area = gtk4::GLArea::new();
    area.set_hexpand(true);
    area.set_vexpand(true);
    area.set_focusable(true);
    area.set_can_focus(true);
    // The WebKit view (the Video window's picture) sits in an overlay above the egui GL
    // area, as in the browser; it is hidden until a video is linked and shown.
    let overlay = gtk4::Overlay::new();
    overlay.set_child(Some(&area));
    let video = crate::video::WebKitVideo::new(&area);
    video.attach(&overlay);
    window.set_child(Some(&overlay));

    let input = Rc::new(RefCell::new(Input::default()));
    {
        // A weak area: the input is held by the area's controllers, so a strong reference
        // here would keep the window (and its GL resources) alive after it closes.
        let area = area.downgrade();
        input.borrow_mut().set_wake(Rc::new(move || {
            if let Some(area) = area.upgrade() {
                area.queue_render();
            }
        }));
    }

    // The IM context gives us dead keys, compose sequences and candidate windows.
    let im = gtk4::IMMulticontext::new();
    im.set_client_widget(Some(&area));
    im.set_use_preedit(true);
    area.connect_notify_local(Some("has-focus"), {
        let im = im.clone();
        move |area, _property| {
            if area.has_focus() {
                im.focus_in();
            } else {
                im.focus_out();
            }
        }
    });
    // Committed text is handed to the key handler, which puts it right after the `Key`
    // event (the keymap reads the two together); the IM is fed in the capture phase.
    let im_commit: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    im.connect_commit({
        let im_commit = Rc::clone(&im_commit);
        move |_im, text| {
            *im_commit.borrow_mut() = Some(text.to_string());
        }
    });
    im.connect_preedit_changed({
        let input = input.clone();
        move |im| {
            let (text, _attributes, _cursor) = im.preedit_string();
            input
                .borrow_mut()
                .push(egui::Event::Ime(egui::ImeEvent::Preedit {
                    text: text.to_string(),
                    active_range_chars: None,
                }));
        }
    });

    let ctx = egui::Context::default();
    let startup = startup.borrow_mut().take()?;
    let mut app = startup.build(&ctx);
    // The WebKit view is the app's video player from now on; the eframe fallback has none,
    // and its Video window says so.
    app.set_video_player(Some(Box::new(video)));
    if let Some(automation) = automation.borrow_mut().take() {
        automation.attach(&mut app);
    }
    // A window that is minimized or on another workspace draws nothing, so it cannot come
    // forward from a frame of the app.
    app.set_raise_window(Box::new(|activation| {
        glib::source::idle_add_once(move || raise_main_window(activation.as_deref()));
    }));

    let state = Rc::new(RefCell::new(AppState {
        ctx: ctx.clone(),
        app: Some(app),
        host: GtkHost::new(window.clone()),
        painter: None,
        egl: None,
        im: im.clone(),
        start: Instant::now(),
        max_texture_side: 2048,
        next_repaint: None,
        input: input.clone(),
    }));

    // Repaints egui asks for, from any thread: wake the main context, which owns the area.
    set_wake_area(&area);
    ctx.set_request_repaint_callback(|_info| {
        glib::source::idle_add_once(wake_main_area);
    });

    area.connect_realize({
        let state = state.clone();
        move |area| realize(area, &state)
    });
    area.connect_unrealize({
        let state = state.clone();
        move |area| unrealize(area, &state)
    });
    area.connect_render({
        let state = state.clone();
        let window = window.clone();
        move |area, _context| {
            render(area, &window, &state);
            glib::Propagation::Stop
        }
    });
    area.connect_resize(|area, _width, _height| area.queue_render());
    area.connect_notify_local(Some("scale-factor"), |area, _property| area.queue_render());

    input::install_keys(&area, &input, &im, &im_commit);
    input::install_pointer(&area, &input);
    input::install_drops(&area, &input);
    input::install_focus(&window, &input);

    window.connect_close_request({
        let state = state.clone();
        let input = input.clone();
        let area = area.clone();
        move |window| {
            if input.borrow().allow_close {
                log::info!(
                    target: "gscore_gtk::close",
                    "the window closes: the app allowed it after asking about unsaved changes"
                );
                return glib::Propagation::Proceed;
            }
            input.borrow_mut().close_requested = true;
            log::info!(
                target: "gscore_gtk::close",
                "the window asks to close: asking the app about unsaved changes first"
            );
            // The app answers at once, also while the window is minimized or hidden.
            run_logic_only(&state, window, &input);
            area.queue_render();
            glib::Propagation::Stop
        }
    });

    window.present();
    area.grab_focus();
    // Focus is sometimes settled only after the window is mapped (and after maximizing);
    // without it the GL area receives no key events.
    glib::idle_add_local_once({
        let area = area.clone();
        move || {
            area.grab_focus();
        }
    });
    window.connect_notify_local(Some("is-active"), {
        let area = area.clone();
        move |window, _property| {
            if window.is_active() {
                area.grab_focus();
            }
        }
    });
    if window_state.is_some_and(|state| state.fullscreen) {
        window.fullscreen();
    } else if window_state.is_none_or(|state| state.maximized) {
        window.maximize();
    }

    shot_mode(&window);
    Some(state)
}

fn realize(area: &gtk4::GLArea, state: &Rc<RefCell<AppState>>) {
    area.make_current();
    if let Some(error) = area.error() {
        eprintln!("guitarscore: the GL area failed: {error}");
        return;
    }
    let loaded = match crate::egl::load() {
        Ok(loaded) => loaded,
        Err(error) => {
            eprintln!("guitarscore: {error}");
            return;
        }
    };
    let max_texture_side = crate::egl::max_texture_side(&loaded.gl);
    let gl = Arc::new(loaded.gl);
    match egui_glow::Painter::new(gl, "", None, false) {
        Ok(painter) => {
            let mut state = state.borrow_mut();
            state.painter = Some(painter);
            state.egl = Some(loaded._library);
            state.max_texture_side = max_texture_side;
        }
        Err(error) => eprintln!("guitarscore: the egui painter could not start: {error}"),
    }
}

fn unrealize(_area: &gtk4::GLArea, state: &Rc<RefCell<AppState>>) {
    let mut state = state.borrow_mut();
    if let Some(mut painter) = state.painter.take() {
        painter.destroy();
    }
    state.egl = None;
}

/// One egui frame into the GL area, then egui's output commands.
fn render(area: &gtk4::GLArea, window: &gtk4::ApplicationWindow, state: &Rc<RefCell<AppState>>) {
    if area.error().is_some() || state.borrow().painter.is_none() {
        return;
    }
    let scale = area.scale_factor() as f32;
    let size = egui::vec2(area.width() as f32, area.height() as f32);
    if !(size.x > 0.0 && size.y > 0.0) {
        return;
    }
    state.borrow_mut().next_repaint = None;

    let (mut output, primitives, pixels_per_point) = {
        let mut state_ref = state.borrow_mut();
        let state = &mut *state_ref;
        let Some(app) = state.app.as_mut() else {
            return;
        };
        let host = &mut state.host;
        let ctx = state.ctx.clone();
        let mut raw = build_raw_input(
            state.start,
            state.max_texture_side,
            window,
            &state.input,
            scale,
            ctx.zoom_factor(),
            size,
            true,
        );
        app.raw_input_hook(&ctx, &mut raw);
        let mut output = ctx.run_ui(raw, |ui| {
            // `logic` reads this pass's input (the close request, focus, keys), as eframe
            // calls it inside the pass too.
            app.logic(ui.ctx());
            app.frame(ui, host);
        });
        let pixels_per_point = output.pixels_per_point;
        let primitives = ctx.tessellate(std::mem::take(&mut output.shapes), pixels_per_point);
        (output, primitives, pixels_per_point)
    };

    let pixels = [
        (size.x * scale).round().clamp(1.0, 100_000.0) as u32,
        (size.y * scale).round().clamp(1.0, 100_000.0) as u32,
    ];
    {
        let mut state = state.borrow_mut();
        let background = state
            .ctx
            .global_style()
            .visuals
            .panel_fill
            .to_normalized_gamma_f32();
        if let Some(painter) = state.painter.as_mut() {
            painter.clear(pixels, background);
            painter.paint_and_update_textures(
                pixels,
                pixels_per_point,
                &primitives,
                &mut output.textures_delta,
            );
        }
    }
    apply_platform_output(
        &output.platform_output,
        area,
        window,
        state,
        pixels_per_point,
    );
    let commands = output
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map(|viewport| viewport.commands.clone())
        .unwrap_or_default();
    apply_viewport_commands(window, &state.borrow().input, &commands);
    // After this frame's copy reached the clipboard.
    input::read_paste(area, &state.borrow().input);
    let delay = output
        .viewport_output
        .get(&egui::ViewportId::ROOT)
        .map_or(Duration::from_secs(1), |viewport| viewport.repaint_delay);
    let delay = if state.borrow().input.borrow().coast.is_going() {
        Duration::ZERO
    } else {
        delay
    };
    schedule_repaint(area, state, delay);
}

/// Builds this frame's [`egui::RawInput`] from the window and the collected events.
///
/// GTK measures in its own (logical) pixels; egui in points, which the interface size
/// (`zoom`, egui's zoom factor) makes larger: a point is `zoom` GTK pixels. The window's
/// size and every position are divided by it, or clicks miss what they aim at once the
/// interface is not at 100 %.
#[allow(clippy::too_many_arguments)]
fn build_raw_input(
    start: Instant,
    max_texture_side: usize,
    window: &gtk4::ApplicationWindow,
    input: &Rc<RefCell<Input>>,
    scale: f32,
    zoom: f32,
    size: egui::Vec2,
    take_input: bool,
) -> egui::RawInput {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    let size = size / zoom;
    let mut input = input.borrow_mut();
    if take_input && let Some(scroll) = input.coast.step(Instant::now()) {
        input.events.extend(scroll.map(Queued::Event));
    }
    let (events, dropped) = if take_input {
        (
            input
                .take_events()
                .into_iter()
                .map(|event| in_points(event, zoom))
                .collect(),
            std::mem::take(&mut input.dropped)
                .into_iter()
                .map(|path| Arc::new(NativeFile { path }) as egui::DroppedFileHandle)
                .collect(),
        )
    } else {
        (Vec::new(), Vec::new())
    };
    let state = toplevel_state(window);
    let mut viewport = egui::ViewportInfo {
        native_pixels_per_point: Some(scale),
        inner_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        // GTK 4 does not tell a toplevel's position (Wayland never has one; on X11 it is
        // not exposed by the Rust bindings). The size and the mode are still remembered.
        outer_rect: None,
        monitor_size: None,
        minimized: Some(state.contains(gdk::ToplevelState::MINIMIZED)),
        maximized: Some(state.contains(gdk::ToplevelState::MAXIMIZED)),
        fullscreen: Some(state.contains(gdk::ToplevelState::FULLSCREEN)),
        focused: Some(window.is_active()),
        ..egui::ViewportInfo::default()
    };
    if input.close_requested {
        viewport.events.push(egui::ViewportEvent::Close);
    }
    egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
        max_texture_side: Some(max_texture_side),
        time: Some(start.elapsed().as_secs_f64()),
        events,
        dropped_files: dropped,
        focused: window.is_active(),
        viewports: std::iter::once((egui::ViewportId::ROOT, viewport)).collect(),
        ..egui::RawInput::default()
    }
}

/// `event` with its positions (and a wheel's scroll in points) from GTK pixels into egui
/// points at interface size `zoom`.
fn in_points(event: egui::Event, zoom: f32) -> egui::Event {
    let point = |pos: egui::Pos2| (pos.to_vec2() / zoom).to_pos2();
    match event {
        egui::Event::PointerMoved(pos) => egui::Event::PointerMoved(point(pos)),
        egui::Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        } => egui::Event::PointerButton {
            pos: point(pos),
            button,
            pressed,
            modifiers,
        },
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase,
            modifiers,
            source,
        } => egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: delta / zoom,
            phase,
            modifiers,
            source,
        },
        other => other,
    }
}

/// Applies `PlatformOutput`: clipboard, links, the cursor and the IME cursor's place.
fn apply_platform_output(
    output: &egui::PlatformOutput,
    area: &gtk4::GLArea,
    window: &gtk4::ApplicationWindow,
    state: &Rc<RefCell<AppState>>,
    pixels_per_point: f32,
) {
    for command in &output.commands {
        match command {
            egui::OutputCommand::CopyText(text) => {
                if !text.is_empty() {
                    area.clipboard().set_text(text);
                }
            }
            egui::OutputCommand::TextSelectionSettled(text) => {
                if !text.is_empty() {
                    area.primary_clipboard().set_text(text);
                }
            }
            egui::OutputCommand::OpenUrl(open) => {
                gtk4::UriLauncher::new(&open.url).launch(
                    Some(window),
                    gdk::gio::Cancellable::NONE,
                    |_result| {},
                );
            }
            _ => {}
        }
    }
    let cursor = output.cursor_icon;
    {
        let input = state.borrow().input.clone();
        let mut input = input.borrow_mut();
        if input.cursor != Some(cursor) {
            input.cursor = Some(cursor);
            area.set_cursor_from_name(Some(input::cursor_name(cursor)));
        }
    }
    if let Some(ime_output) = &output.ime {
        let ime = state.borrow().im.clone();
        let rect = ime_output.cursor_rect;
        // Points into GTK's widget pixels: the interface size, not the screen's scale
        // (GTK scales its own pixels).
        let zoom = pixels_per_point / (area.scale_factor() as f32).max(1.0);
        let x = (rect.min.x * zoom).round() as i32;
        let y = (rect.min.y * zoom).round() as i32;
        let width = ((rect.max.x - rect.min.x) * zoom).ceil() as i32;
        let height = ((rect.max.y - rect.min.y) * zoom).ceil() as i32;
        ime.set_cursor_location(&gdk::Rectangle::new(x, y, width, height));
    }
}

/// Applies one frame's `ViewportCommand`s to the GTK window.
fn apply_viewport_commands(
    window: &gtk4::ApplicationWindow,
    input: &Rc<RefCell<Input>>,
    commands: &[egui::ViewportCommand],
) {
    for command in commands {
        match command {
            egui::ViewportCommand::Close => {
                log::info!(
                    target: "gscore_gtk::close",
                    "the app answered Close: destroying the window"
                );
                {
                    let mut input = input.borrow_mut();
                    input.close_requested = false;
                    input.allow_close = true;
                }
                // Destroy from the main loop, not from inside the GL render.
                let window = window.clone();
                glib::source::idle_add_local_once(move || window.close());
            }
            egui::ViewportCommand::CancelClose => {
                log::info!(
                    target: "gscore_gtk::close",
                    "the app answered CancelClose: keeping the window open"
                );
                input.borrow_mut().close_requested = false;
            }
            egui::ViewportCommand::Title(title) => window.set_title(Some(title)),
            egui::ViewportCommand::Fullscreen(on) => {
                if *on {
                    window.fullscreen();
                } else {
                    window.unfullscreen();
                }
            }
            egui::ViewportCommand::Minimized(on) => {
                if *on {
                    window.minimize();
                } else {
                    window.present();
                }
            }
            egui::ViewportCommand::Maximized(on) => {
                if *on {
                    window.maximize();
                } else {
                    window.unmaximize();
                }
            }
            egui::ViewportCommand::Visible(on) => {
                if *on {
                    window.present();
                } else {
                    window.set_visible(false);
                }
            }
            egui::ViewportCommand::Focus => window.present(),
            egui::ViewportCommand::StartDrag => begin_move(window, input.borrow().pointer),
            egui::ViewportCommand::BeginResize(direction) => {
                begin_resize(window, *direction, input.borrow().pointer)
            }
            egui::ViewportCommand::Screenshot(callback) => {
                if let Some(image) = screenshot_image(window) {
                    callback.clone().complete(Arc::new(image));
                } else {
                    log::warn!(
                        target: startup::LOG_TARGET,
                        "the window could not be captured for a screenshot"
                    );
                }
            }
            _ => {}
        }
    }
}

/// The whole window (the egui GL area and any web view over it) as an egui image, for the
/// automation channel's `screenshot` request.
fn screenshot_image(window: &gtk4::ApplicationWindow) -> Option<egui::ColorImage> {
    use gdk4::prelude::TextureExtManual as _;

    let width = window.width();
    let height = window.height();
    if width <= 0 || height <= 0 {
        return None;
    }
    let paintable = gtk4::WidgetPaintable::new(Some(window));
    let snapshot = gtk4::Snapshot::new();
    paintable.snapshot(&snapshot, f64::from(width), f64::from(height));
    let node = snapshot.to_node()?;
    let renderer = window.renderer()?;
    let texture = renderer.render_texture(&node, None);
    let texture_width = usize::try_from(texture.width()).ok()?;
    let texture_height = usize::try_from(texture.height()).ok()?;
    let stride = texture_width.checked_mul(4)?;
    let len = stride.checked_mul(texture_height)?;
    let mut bgra = vec![0_u8; len];
    // `download` asserts on a wrong size; the checks above keep it inside the bounds.
    texture.download(&mut bgra, stride);
    // GdkTexture downloads ARGB32 premultiplied (BGRA on little-endian); egui wants RGBA.
    let mut rgba = Vec::with_capacity(len);
    for pixel in bgra.as_chunks::<4>().0 {
        let &[blue, green, red, alpha] = pixel;
        rgba.extend_from_slice(&[red, green, blue, alpha]);
    }
    Some(egui::ColorImage::from_rgba_premultiplied(
        [texture_width, texture_height],
        &rgba,
    ))
}

/// Runs the app's `logic` without drawing (a close request while minimized or hidden).
fn run_logic_only(
    state: &Rc<RefCell<AppState>>,
    window: &gtk4::ApplicationWindow,
    input: &Rc<RefCell<Input>>,
) {
    let mut state = state.borrow_mut();
    let state = &mut *state;
    let Some(app) = state.app.as_mut() else {
        return;
    };
    let ctx = state.ctx.clone();
    let raw = build_raw_input(
        state.start,
        state.max_texture_side,
        window,
        input,
        1.0,
        ctx.zoom_factor(),
        egui::vec2(window.width().max(1) as f32, window.height().max(1) as f32),
        false,
    );
    let output = ctx.run_logic(&raw, |ctx| app.logic(ctx));
    let commands = output
        .viewport_commands
        .get(&egui::ViewportId::ROOT)
        .cloned()
        .unwrap_or_default();
    apply_viewport_commands(window, input, &commands);
}

fn begin_move(window: &gtk4::ApplicationWindow, pointer: Option<egui::Pos2>) {
    let Some(toplevel) = toplevel(window) else {
        return;
    };
    let Some(device) = pointer_device(window) else {
        return;
    };
    let (x, y) = pointer.map_or((0.0, 0.0), |p| (f64::from(p.x), f64::from(p.y)));
    toplevel.begin_move(&device, 1, x, y, gdk::CURRENT_TIME);
}

fn begin_resize(
    window: &gtk4::ApplicationWindow,
    direction: egui::ResizeDirection,
    pointer: Option<egui::Pos2>,
) {
    let Some(toplevel) = toplevel(window) else {
        return;
    };
    let edge = match direction {
        egui::ResizeDirection::North => gdk::SurfaceEdge::North,
        egui::ResizeDirection::South => gdk::SurfaceEdge::South,
        egui::ResizeDirection::East => gdk::SurfaceEdge::East,
        egui::ResizeDirection::West => gdk::SurfaceEdge::West,
        egui::ResizeDirection::NorthEast => gdk::SurfaceEdge::NorthEast,
        egui::ResizeDirection::SouthEast => gdk::SurfaceEdge::SouthEast,
        egui::ResizeDirection::NorthWest => gdk::SurfaceEdge::NorthWest,
        egui::ResizeDirection::SouthWest => gdk::SurfaceEdge::SouthWest,
    };
    let device = pointer_device(window);
    let (x, y) = pointer.map_or((0.0, 0.0), |p| (f64::from(p.x), f64::from(p.y)));
    toplevel.begin_resize(edge, device.as_ref(), 1, x, y, gdk::CURRENT_TIME);
}

/// The primary pointer device of the window's seat (drag and resize commands).
fn pointer_device(window: &gtk4::ApplicationWindow) -> Option<gdk::Device> {
    let display = WidgetExt::display(window);
    let seat = DisplayExt::default_seat(&display)?;
    SeatExt::pointer(&seat)
}

fn toplevel(window: &gtk4::ApplicationWindow) -> Option<gdk::Toplevel> {
    window
        .surface()
        .and_then(|surface| surface.dynamic_cast::<gdk::Toplevel>().ok())
}

fn toplevel_state(window: &gtk4::ApplicationWindow) -> gdk::ToplevelState {
    toplevel(window).map_or_else(gdk::ToplevelState::empty, |toplevel| toplevel.state())
}

/// Schedules the next frame; timeouts that a newer, earlier one overtakes are cheap no-ops.
fn schedule_repaint(area: &gtk4::GLArea, state: &Rc<RefCell<AppState>>, delay: Duration) {
    let now = Instant::now();
    let deadline = now.checked_add(delay).unwrap_or(now);
    {
        let mut state = state.borrow_mut();
        if state.next_repaint.is_some_and(|next| next <= deadline) {
            return;
        }
        state.next_repaint = Some(deadline);
    }
    let area = area.clone();
    glib::timeout_add_local_once(delay, move || area.queue_render());
}

thread_local! {
    /// The area the repaint callback wakes. Set on the main thread; the idle source the
    /// callback adds runs there and looks it up (the callback itself must be `Send`).
    static WAKE_AREA: RefCell<Option<glib::WeakRef<gtk4::GLArea>>> = const { RefCell::new(None) };
}

fn set_wake_area(area: &gtk4::GLArea) {
    WAKE_AREA.with(|slot| *slot.borrow_mut() = Some(area.downgrade()));
}

/// Brings the window forward for a later start of the program, with the desktop's permission
/// for it, if that start had one.
fn raise_main_window(activation: Option<&str>) {
    WAKE_AREA.with(|slot| {
        let area = slot.borrow().as_ref().and_then(glib::WeakRef::upgrade);
        let Some(area) = area else { return };
        if let Some(window) = area.root().and_downcast::<gtk4::Window>() {
            if let Some(activation) = activation {
                window.set_startup_id(activation);
            }
            window.present();
        }
        area.queue_render();
    });
}

fn wake_main_area() {
    WAKE_AREA.with(|slot| {
        if let Some(area) = slot.borrow().as_ref().and_then(glib::WeakRef::upgrade) {
            area.queue_render();
        }
    });
}

/// `GSCORE_GTK_SHOT=OUT.png:SECONDS`: save the window as a PNG and quit (a check without a
/// screen; see `cargo xtask gtk --shot`). Not used by the app itself.
fn shot_mode(window: &gtk4::ApplicationWindow) {
    let Ok(spec) = std::env::var("GSCORE_GTK_SHOT") else {
        return;
    };
    let (out, seconds) = spec.rsplit_once(':').unwrap_or((spec.as_str(), "20"));
    let out = out.to_owned();
    let seconds = seconds.parse::<u64>().unwrap_or(20);
    let started = Instant::now();
    let tries = Rc::new(RefCell::new(0_u32));
    glib::timeout_add_local(Duration::from_millis(500), {
        let window = window.clone();
        move || {
            if started.elapsed().as_secs() < seconds {
                return glib::ControlFlow::Continue;
            }
            let paintable = gtk4::WidgetPaintable::new(Some(&window));
            let width = window.width();
            let height = window.height();
            let snapshot = gtk4::Snapshot::new();
            paintable.snapshot(&snapshot, f64::from(width), f64::from(height));
            let saved = match (snapshot.to_node(), window.renderer()) {
                (Some(node), Some(renderer)) => {
                    let texture = renderer.render_texture(&node, None);
                    texture.save_to_png(&out).is_ok()
                }
                _ => false,
            };
            if !saved {
                let mut tries = tries.borrow_mut();
                if *tries < 20 {
                    *tries += 1;
                    return glib::ControlFlow::Continue;
                }
            }
            log::info!(
                target: startup::LOG_TARGET,
                "GTK shot: {} ({})",
                out,
                if saved { "saved" } else { "failed" }
            );
            window.close();
            glib::ControlFlow::Break
        }
    });
}

#[cfg(test)]
mod tests {
    use super::in_points;

    /// At 125 % interface size a GTK pixel is 0.8 points: a click at GTK (250, 100) is at
    /// (200, 80) in egui, where the widget it aims at is.
    #[test]
    fn positions_follow_the_interface_size() {
        let click = egui::Event::PointerButton {
            pos: egui::pos2(250.0, 100.0),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        let egui::Event::PointerButton { pos, .. } = in_points(click, 1.25) else {
            panic!("still a click");
        };
        assert_eq!(pos, egui::pos2(200.0, 80.0));
        let moved = in_points(egui::Event::PointerMoved(egui::pos2(50.0, 25.0)), 0.5);
        assert_eq!(moved, egui::Event::PointerMoved(egui::pos2(100.0, 50.0)));
        // At 100 % nothing changes; key events never do.
        let key = egui::Event::Text("a".to_owned());
        assert_eq!(in_points(key.clone(), 1.25), key);
    }
}
