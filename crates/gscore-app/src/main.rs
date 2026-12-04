//! `guitarscore [FILE]`: the desktop application. The browser build starts through
//! [`gscore_app::web`] instead (an empty `main` keeps the binary target valid on wasm).

// The lint checks each target separately; the dependencies are used by the library target.
#![allow(unused_crate_dependencies)]

#[cfg(target_arch = "wasm32")]
fn main() {}

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use std::process::ExitCode;

#[cfg(not(target_arch = "wasm32"))]
use gscore_app::{APP_ICON, GuitarScoreApp, Settings};

#[cfg(not(target_arch = "wasm32"))]
mod logging;

/// The log target of `main`'s records: the binary is `guitarscore`, which the default
/// filter (`gscore*=info`) does not cover.
#[cfg(not(target_arch = "wasm32"))]
const LOG_TARGET: &str = "gscore_app";

#[cfg(not(target_arch = "wasm32"))]
fn main() -> ExitCode {
    // One of the video player's Chromium processes (renderer, network …): the app's own
    // program started again by Chromium. Before anything else, as Chromium requires.
    if let Some(code) = gscore_web::run_helper_process() {
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    // Started by GuitarScore itself to run one plugin apart from the app (M24): no window,
    // no settings, just the requests on stdin.
    if std::env::args_os().nth(1).as_deref() == Some(gscore_plugin::remote::HOST_FLAG.as_ref()) {
        let input = std::io::BufReader::new(std::io::stdin());
        let output = std::io::BufWriter::new(std::io::stdout());
        let code = gscore_plugin::serve(input, output);
        return ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    // The app's log (M26): what eframe, winit and wgpu report (a GPU fallback, a lost
    // device) and our own warnings, to stderr and, once the arguments are read, to a file a
    // bug report can attach. `RUST_LOG` changes the levels (default: `warn,gscore*=info`).
    let logger = logging::install();
    if let Some(dir) = gscore_session::default_crash_dir() {
        gscore_session::install_panic_hook(dir);
    }
    let options = match CommandLine::parse(std::env::args_os().skip(1)) {
        Ok(options) => options,
        Err(message) => {
            eprintln!("guitarscore: {message}");
            return ExitCode::from(2);
        }
    };
    if let Some(logger) = logger {
        match gscore_session::default_log_dir() {
            Some(dir) => match logger.attach_dir(&dir) {
                Ok(path) => log::info!(
                    target: LOG_TARGET,
                    "GuitarScore {}, log file {}",
                    gscore_version::VERSION,
                    path.display()
                ),
                Err(error) => log::warn!(target: LOG_TARGET, "no log file: {error}"),
            },
            None => logger.stderr_only(),
        }
    }
    log::info!(
        target: LOG_TARGET,
        "GuitarScore {} on {} {} (pid {}, {:?})",
        gscore_version::VERSION,
        std::env::consts::OS,
        std::env::consts::ARCH,
        std::process::id(),
        std::env::current_exe().ok()
    );
    match gscore_session::default_config_dir() {
        Some(dir) => log::info!(target: LOG_TARGET, "settings folder: {}", dir.display()),
        None => log::warn!(target: LOG_TARGET, "no settings folder; nothing is remembered"),
    }
    match gscore_session::default_recovery_dir() {
        Some(dir) => log::info!(target: LOG_TARGET, "recovery folder: {}", dir.display()),
        None => log::warn!(
            target: LOG_TARGET,
            "no recovery folder; unsaved edits are not protected"
        ),
    }
    let file = options.file;
    if let Some(file) = &file {
        log::info!(
            target: LOG_TARGET,
            "file from the command line: {}",
            file.display()
        );
    }
    // The automation channel (M26): a development tool, never in a release build, and
    // never listening unless asked for.
    let mut automation = match options.automation {
        Some(asked) => match Automation::start(asked) {
            Ok(automation) => Some(automation),
            Err(message) => {
                eprintln!("guitarscore: {message}");
                return ExitCode::FAILURE;
            }
        },
        None => None,
    };
    // What the app remembers between runs: theme, zoom, panels, window, recent files,
    // keymap file and autosave interval (`config.toml`; a value that does not fit is reset
    // alone, a broken file kept aside).
    let (settings_store, settings_problem) = gscore_app::open_settings();
    if let Some(path) = settings_store.path() {
        log::info!(
            target: LOG_TARGET,
            "settings file: {}",
            path.display()
        );
    }
    if let Some(problem) = &settings_problem {
        log::warn!(target: LOG_TARGET, "settings: {problem}");
    }
    let mut settings: Settings = settings_store.get().clone();
    settings.sanitize();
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
        ..eframe::NativeOptions::default()
    };
    let automation_connection = automation
        .as_ref()
        .and_then(|automation| automation.connection_path.clone());
    let started = eframe::run_native(
        "GuitarScore",
        options,
        Box::new(move |cc| {
            // Shortcuts changed in the app live in the settings and apply over the built-in
            // keymap; an unusable one is skipped and shown.
            let mut keymap = gscore_app::Keymap::default();
            let keymap_problem = settings.apply_shortcuts(&mut keymap).err();
            if let Some(problem) = &keymap_problem {
                log::warn!(target: LOG_TARGET, "shortcuts: {problem}");
            }
            // Edits are journaled for crash recovery (AGENTS.md "Never lose work").
            let recovery = gscore_session::default_recovery_dir();
            let audio = (
                settings.prefer_synth,
                settings.soundfont_path.clone(),
                settings.midi_port.clone(),
            );
            let mut app = GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                file,
                keymap,
                recovery,
                settings,
                Some(settings_store),
            );
            // Asks once whether to look for updates daily (nothing is sent before a yes).
            app.enable_automatic_update_check();
            // A release build or AppImage on Linux offers (once) to add itself to the
            // applications menu, and keeps an entry it added pointing at itself. A build
            // from a source checkout leaves the menu alone.
            #[cfg(target_os = "linux")]
            if gscore_version::RELEASE || std::env::var_os("APPIMAGE").is_some() {
                app.enable_desktop_entry();
            }
            // A release build on Linux or Windows offers, in Settings › Editor, to open the
            // Guitar Pro files (and keeps an association it wrote pointing at itself).
            #[cfg(any(target_os = "linux", windows))]
            if gscore_version::RELEASE || std::env::var_os("APPIMAGE").is_some() {
                app.enable_file_association();
            }
            if let Some(problem) = settings_problem.or(keymap_problem) {
                app.set_notice(problem);
            }
            // The built-in synthesizer plays with the chosen (or found) SoundFont; if the
            // user chose MIDI, that port is used instead.
            // A saved SoundFont that moved with the app (an update, a moved folder) is
            // found again without a word; only one that is really gone is reported.
            if audio.0 {
                let soundfont = match audio.1 {
                    Some(saved) => {
                        log::info!(
                            target: LOG_TARGET,
                            "saved SoundFont: {}",
                            saved.display()
                        );
                        let resolved = gscore_audio::resolve_saved_soundfont(&saved);
                        if let Some(problem) = resolved.problem {
                            app.set_notice(problem);
                        }
                        resolved.path
                    }
                    None => gscore_audio::find_soundfont(),
                };
                match &soundfont {
                    Some(soundfont) => {
                        log::info!(
                            target: LOG_TARGET,
                            "playing with the SoundFont {}",
                            soundfont.display()
                        );
                    }
                    None => log::warn!(
                        target: LOG_TARGET,
                        "no SoundFont found; playing without sound until one is chosen"
                    ),
                }
                if let Some(soundfont) = soundfont {
                    app.playback_mut().use_soundfont(soundfont);
                }
            } else {
                log::info!(
                    target: LOG_TARGET,
                    "playing through MIDI output {:?}",
                    audio.2
                );
                app.playback_mut().choose_port(audio.2);
            }
            // The automation channel (M26) starts answering from the first frame.
            if let Some(automation) = automation.take() {
                app.attach_control(automation.link, automation.connection_path);
            }
            Ok(Box::new(app))
        }),
    );
    // The window is closed and the app dropped: its plugin hosts stop together; none
    // outlives the app (at most a few seconds, however many plugins played).
    gscore_plugin::remote::wait_for_stopping_hosts(std::time::Duration::from_secs(4));
    // The video player's Chromium, if it was started (its page went with the app).
    gscore_web::shut_down();
    // A stale connection file would make `gscore-cli mcp` try a dead port.
    if let Some(path) = automation_connection {
        gscore_automation::connection::remove(&path, std::process::id());
    }
    match started {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // To the log file too (the logger also writes stderr): a start from a desktop
            // menu has no terminal to show it.
            log::error!(target: LOG_TARGET, "cannot start GuitarScore: {error}");
            ExitCode::FAILURE
        }
    }
}

/// What the command line asked for (M26). `guitarscore [FILE] [--control [ADDR]]`.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default)]
struct CommandLine {
    file: Option<PathBuf>,
    automation: Option<AutomationAsked>,
}

/// The automation channel's command-line options.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default)]
struct AutomationAsked {
    addr: Option<String>,
    token: Option<String>,
    connection_file: Option<PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
impl CommandLine {
    /// Parses the arguments after the program name.
    fn parse(args: impl Iterator<Item = std::ffi::OsString>) -> Result<Self, String> {
        let mut parsed = CommandLine::default();
        let mut automation = AutomationAsked::default();
        let mut control = false;
        let mut args = args.peekable();
        while let Some(arg) = args.next() {
            let text = arg.to_string_lossy();
            if text == "--" {
                for file in args.by_ref() {
                    if parsed.file.is_some() {
                        return Err(format!("unexpected argument {}", file.to_string_lossy()));
                    }
                    parsed.file = Some(PathBuf::from(file));
                }
                break;
            }
            let (flag, inline) = match text.split_once('=') {
                Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_owned())),
                _ => (text.as_ref(), None),
            };
            match flag {
                "--control" => {
                    control = true;
                    automation.addr = inline.clone();
                    // `--control ADDR` is accepted when the next word is an address (a
                    // file name after it stays a file name).
                    if automation.addr.is_none()
                        && let Some(next) = args.peek()
                    {
                        let next = next.to_string_lossy();
                        if next.parse::<std::net::SocketAddr>().is_ok() {
                            automation.addr = Some(next.into_owned());
                            let _ = args.next();
                        }
                    }
                }
                "--control-token" => {
                    automation.token = Some(Self::value_of(
                        &mut args,
                        inline.as_deref(),
                        "--control-token",
                    )?);
                }
                "--control-file" => {
                    automation.connection_file = Some(PathBuf::from(Self::value_of(
                        &mut args,
                        inline.as_deref(),
                        "--control-file",
                    )?));
                }
                "--help" | "-h" => {
                    return Err(
                        "usage: guitarscore [FILE]\n       \
                         guitarscore --control [ADDR] [--control-token TOKEN] [--control-file FILE]\n"
                            .to_owned(),
                    );
                }
                other if other.starts_with('-') => {
                    return Err(format!("unknown option {other}"));
                }
                _ => {
                    if parsed.file.is_none() {
                        parsed.file = Some(PathBuf::from(arg));
                    } else {
                        return Err(format!("unexpected argument {text}"));
                    }
                }
            }
        }
        if control {
            parsed.automation = Some(automation);
        } else if automation.token.is_some() || automation.connection_file.is_some() {
            return Err("--control-token and --control-file need --control".to_owned());
        }
        Ok(parsed)
    }

    /// A flag's value: `--flag=value` or the next argument.
    fn value_of(
        args: &mut std::iter::Peekable<impl Iterator<Item = std::ffi::OsString>>,
        inline: Option<&str>,
        name: &str,
    ) -> Result<String, String> {
        if let Some(value) = inline {
            return Ok(value.to_owned());
        }
        match args.next() {
            Some(value) if !value.to_string_lossy().starts_with('-') => {
                Ok(value.to_string_lossy().into_owned())
            }
            _ => Err(format!("{name} needs a value")),
        }
    }
}

/// A started automation channel, waiting for the app to answer from its frames.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
struct Automation {
    link: gscore_automation::Link,
    connection_path: Option<PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
impl Automation {
    /// Listens as asked, publishes the connection file and says where it listens.
    fn start(asked: AutomationAsked) -> Result<Self, String> {
        // Development only (AGENTS.md, M26): a release build never opens a control port,
        // whatever the command line says.
        if gscore_version::RELEASE {
            log::warn!(target: LOG_TARGET, "refusing --control in a release build");
            return Err(
                "the automation channel is a development tool; release builds do not \
                 listen. Build GuitarScore from source to use --control."
                    .to_owned(),
            );
        }
        let addr: std::net::SocketAddr = asked
            .addr
            .as_deref()
            .unwrap_or("127.0.0.1:4317")
            .parse()
            .map_err(|e| format!("--control needs an address such as 127.0.0.1:4317: {e}"))?;
        let token = asked
            .token
            .or_else(|| {
                std::env::var("GSCORE_CONTROL_TOKEN")
                    .ok()
                    .filter(|token| !token.is_empty())
            })
            .unwrap_or_else(gscore_automation::token::generate);
        let link = gscore_automation::Link::start(addr, token, gscore_version::VERSION)?;
        let connection_path = asked
            .connection_file
            .or_else(gscore_session::default_control_path);
        let mut published = false;
        if let Some(path) = connection_path.as_deref() {
            match gscore_automation::connection::write(
                path,
                &link.connection(std::process::id(), gscore_version::VERSION),
            ) {
                Ok(()) => published = true,
                Err(error) => eprintln!("guitarscore: {error}"),
            }
        }
        if published {
            if let Some(path) = connection_path.as_deref() {
                log::info!(
                    target: LOG_TARGET,
                    "automation: listening on {} (token and port in {})",
                    link.addr(),
                    path.display()
                );
                eprintln!(
                    "automation: listening on {} (token and port in {})",
                    link.addr(),
                    path.display()
                );
            }
        } else {
            eprintln!(
                "automation: listening on {} with token {}",
                link.addr(),
                link.token()
            );
        }
        Ok(Automation {
            link,
            connection_path,
        })
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn parse(args: &[&str]) -> Result<CommandLine, String> {
        CommandLine::parse(args.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn a_plain_file_is_the_file_to_open() {
        let parsed = parse(&["song.gp"]).unwrap();
        assert_eq!(
            parsed.file.as_deref(),
            Some(std::path::Path::new("song.gp"))
        );
        assert!(parsed.automation.is_none());
    }

    #[test]
    fn control_takes_an_optional_address() {
        let parsed = parse(&["--control"]).unwrap();
        assert!(parsed.automation.is_some());
        assert!(parsed.automation.unwrap().addr.is_none());

        let parsed = parse(&["--control", "127.0.0.1:9000"]).unwrap();
        assert_eq!(
            parsed.automation.unwrap().addr.as_deref(),
            Some("127.0.0.1:9000")
        );

        let parsed = parse(&["song.gp", "--control=127.0.0.1:9001"]).unwrap();
        let asked = parsed.automation.unwrap();
        assert_eq!(asked.addr.as_deref(), Some("127.0.0.1:9001"));
        assert_eq!(
            parsed.file.as_deref(),
            Some(std::path::Path::new("song.gp"))
        );
    }

    #[test]
    fn a_file_name_after_control_stays_a_file_name() {
        let parsed = parse(&["--control", "song.gp"]).unwrap();
        assert!(parsed.automation.unwrap().addr.is_none());
        assert_eq!(
            parsed.file.as_deref(),
            Some(std::path::Path::new("song.gp"))
        );
    }

    #[test]
    fn the_token_and_connection_file_are_parsed() {
        let parsed = parse(&[
            "--control",
            "--control-token=0123456789abcdef",
            "--control-file",
            "/tmp/control.json",
        ])
        .unwrap();
        let asked = parsed.automation.unwrap();
        assert_eq!(asked.token.as_deref(), Some("0123456789abcdef"));
        assert_eq!(
            asked.connection_file.as_deref(),
            Some(std::path::Path::new("/tmp/control.json"))
        );
    }

    #[test]
    fn bad_arguments_are_refused() {
        assert!(parse(&["--control-token", "x"]).is_err());
        assert!(parse(&["--bogus"]).is_err());
        assert!(parse(&["one.gp", "two.gp"]).is_err());
        assert!(parse(&["--control-token"]).is_err());
    }

    #[test]
    fn a_double_dash_takes_everything_after_it_as_files() {
        let parsed = parse(&["--", "--weird-name.gp"]).unwrap();
        assert_eq!(
            parsed.file.as_deref(),
            Some(std::path::Path::new("--weird-name.gp"))
        );
    }
}
