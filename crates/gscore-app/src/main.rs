//! `guitarscore [FILE]`: the desktop application. The browser build starts through
//! [`gscore_app::web`] instead (an empty `main` keeps the binary target valid on wasm).
//!
//! The startup work (command line, log, settings, SoundFont, the automation channel) lives
//! in [`gscore_app::startup`], so another desktop runner (the GTK host) starts the same app
//! the same way; this binary only builds eframe's window around it.

// The lint checks each target separately; the dependencies are used by the library target.
#![allow(unused_crate_dependencies)]
// A release build on Windows is a GUI program: a start from Explorer or the Start menu opens
// no empty terminal beside the window. `gscore_win_console` gives a start from a terminal
// its output back. Debug builds keep their own terminal.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
use std::process::ExitCode;

#[cfg(not(target_arch = "wasm32"))]
use gscore_app::{APP_ICON, startup};

#[cfg(not(target_arch = "wasm32"))]
fn main() -> ExitCode {
    // Started by GuitarScore itself to run one plugin apart from the app (M24): no window,
    // no settings, just the requests on stdin.
    if std::env::args_os().nth(1).as_deref() == Some(gscore_plugin::remote::HOST_FLAG.as_ref()) {
        let input = std::io::BufReader::new(std::io::stdin());
        let output = std::io::BufWriter::new(std::io::stdout());
        let code = gscore_plugin::serve(input, output);
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    // Before anything prints: --help, a bad argument and the log reach the terminal the
    // Windows GUI program was started from (the plugin host above talks through pipes).
    #[cfg(windows)]
    gscore_win_console::attach_parent_console();
    // A song opens as a tab in the window that is open already.
    if startup::went_to_open_window(std::env::args_os().skip(1)) {
        return ExitCode::SUCCESS;
    }
    // On Linux the GTK host is tried first: it draws the same app in a GTK 4 window (the
    // future home of the video). A missing library, a missing display or GSCORE_NO_GTK=1
    // leaves the eframe window below; the library runs the whole app itself, including
    // the log, the command line and the settings.
    #[cfg(target_os = "linux")]
    if let gscore_gtk_loader::Outcome::Ran(code) = gscore_gtk_loader::try_run() {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    // The log and the panic hook first, so a bad command line and a failure before the
    // window opens are recorded too; the log file follows once the arguments are read.
    let logger = startup::install_logging();
    // clap prints help, version and bad arguments itself (0 or 2) and exits there.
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
    // Why the GTK host was not used, in the log file a bug report can carry.
    #[cfg(target_os = "linux")]
    if let Some(reason) = gscore_gtk_loader::last_reason() {
        log::info!(target: startup::LOG_TARGET, "using the eframe window: {reason}");
    }
    log::info!(
        target: startup::LOG_TARGET,
        "window backend: eframe (winit, wgpu)"
    );
    // The automation channel (M26): a development tool, never in a release build, and
    // never listening unless asked for.
    let mut automation = match automation {
        Some(asked) => match startup::Automation::start(asked) {
            Ok(automation) => Some(automation),
            Err(message) => {
                eprintln!("guitarscore: {message}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    // A stale connection file would make `gscore-cli mcp` try a dead port.
    let automation_connection = automation
        .as_ref()
        .and_then(startup::Automation::connection_path)
        .map(std::path::Path::to_path_buf);
    // What the app remembers between runs (theme, zoom, panels, window, recent files,
    // keymap file and autosave interval).
    let (settings_store, settings, settings_problem) = startup::load_settings();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("GuitarScore")
        // Matches `packaging/guitarscore.desktop`, so Wayland docks show its icon.
        .with_app_id("guitarscore")
        .with_inner_size([1100.0, 800.0])
        .with_min_inner_size([400.0, 300.0])
        // The app draws its own title bar (song title, window buttons) and no frame.
        .with_decorations(false)
        // It always opens maximized (or full screen, if it was closed that way); the
        // remembered size is for when it is restored down.
        .with_maximized(true);
    // The window and taskbar icon (X11, Windows); a broken image only loses the icon.
    match eframe::icon_data::from_png_bytes(APP_ICON) {
        Ok(icon) => viewport = viewport.with_icon(icon),
        Err(e) => eprintln!("guitarscore: cannot read the app icon: {e}"),
    }
    if let Some(window) = settings.window {
        viewport = viewport
            .with_inner_size(window.size())
            .with_fullscreen(window.fullscreen);
        if let Some(position) = window.position() {
            viewport = viewport.with_position(position);
        }
    }
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport,
        // On Windows the app makes the clipboard events itself (`clipboard_keys`), so
        // Ctrl+Insert and Shift+Insert reach the keymap instead of copying and pasting.
        clipboard_shortcuts: !cfg!(target_os = "windows"),
        ..eframe::NativeOptions::default()
    };
    let startup = startup::Startup::new(
        file,
        diff,
        merge,
        settings_store,
        settings,
        settings_problem,
    )
    .sharing_window(shares_window);
    let started = eframe::run_native(
        "GuitarScore",
        options,
        Box::new(move |cc| {
            let mut app = startup.build(&cc.egui_ctx);
            // Windows/macOS video (M27): the system web view as a child of this window.
            // Without one (an old Windows without WebView2) the app keeps running and the
            // Video window says what is missing. Linux installs its player in the GTK host.
            #[cfg(any(target_os = "windows", target_os = "macos"))]
            if let Some(player) = gscore_app::desktop_video_player(cc) {
                app.set_video_player(Some(player));
            }
            // The automation channel (M26) starts answering from the first frame.
            if let Some(automation) = automation.take() {
                automation.attach(&mut app);
            }
            Ok(Box::new(app))
        }),
    );
    // The window is closed and the app dropped: its plugin hosts stop together; none
    // outlives the app (at most a few seconds, however many plugins played).
    startup::shutdown(automation_connection.as_deref());
    match started {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // To the log file too (the logger also writes stderr): a start from a desktop
            // menu has no terminal to show it.
            log::error!(target: startup::LOG_TARGET, "cannot start GuitarScore: {error}");
            ExitCode::FAILURE
        }
    }
}
