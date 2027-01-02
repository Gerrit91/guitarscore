//! Native startup and shutdown shared by the desktop runners.
//!
//! The eframe binary (`main.rs`) and, later, a GTK host prepare and start the app the same
//! way: install the log and the panic hook, parse the command line, read the settings,
//! start the automation channel, then build the [`GuitarScoreApp`] with its egui context on
//! the UI thread. Keeping that here means a second runner does not repeat (and drift from)
//! the settings, SoundFont, desktop-entry and recovery setup.
//!
//! Native only: the browser starts through [`crate::web`].

use std::path::{Path, PathBuf};

use clap::Parser;

use crate::{GuitarScoreApp, Settings, SettingsStore};

/// The log target of `main`'s records: the binary is `guitarscore`, which the default
/// filter (`gscore*=info`) does not cover.
pub const LOG_TARGET: &str = "gscore_app";

/// What the command line asked for (M26). `guitarscore [FILE] [--control [ADDR]]`, or
/// `guitarscore --diff OLD NEW [--labels A B]` (also as two files) to compare two songs.
#[derive(Debug, Default)]
pub struct CommandLine {
    /// The song to open, if one was named.
    pub file: Option<PathBuf>,
    /// The two songs to compare, when a diff was asked for.
    pub diff: Option<DiffAsked>,
    /// The three songs (and output) to merge, when a merge was asked for.
    pub merge: Option<MergeAsked>,
    /// The automation channel, when `--control` asked for one.
    pub automation: Option<AutomationAsked>,
    /// Whether `--new-window` asked for a window of its own.
    pub new_window: bool,
}

impl CommandLine {
    /// Whether this start goes to the window that is open. A comparison or a merge has its own:
    /// Subversion and Git wait for it to close.
    pub fn shares_window(&self) -> bool {
        !self.new_window && self.diff.is_none() && self.merge.is_none() && self.automation.is_none()
    }
}

/// Hands the file named in `args` (the arguments after the program name) to the window that is
/// open already, or only brings that forward. Whether it did: this start is done then. Call it
/// before anything opens a window.
pub fn went_to_open_window(args: impl Iterator<Item = std::ffi::OsString>) -> bool {
    // Bad arguments, `--help` and the like are answered later, as always.
    parse_command_line(args).is_ok_and(|asked| {
        asked.shares_window() && crate::single_window::hand_over(asked.file.as_deref())
    })
}

/// A merge requested on the command line: base, mine, theirs and the output path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeAsked {
    /// The common base song.
    pub base: PathBuf,
    /// Our song (conflicts keep its side).
    pub mine: PathBuf,
    /// Their song.
    pub theirs: PathBuf,
    /// Where the merged file is written.
    pub output: PathBuf,
}

/// A diff requested on the command line: two files and their optional labels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffAsked {
    /// The old song.
    pub old: PathBuf,
    /// The new song.
    pub new: PathBuf,
    /// The labels to show for them, when `--labels A B` was given.
    pub labels: Option<(String, String)>,
}

/// The automation channel's command-line options.
#[derive(Debug, Default)]
pub struct AutomationAsked {
    addr: Option<String>,
    token: Option<String>,
    connection_file: Option<PathBuf>,
}

// The command line clap reads; [`CommandLine`] is built from it.
//
// `--control` takes an optional address. A word after it that is not an address stays the
// file to open (as before); the value is therefore parsed here rather than by clap.
#[derive(Debug, Parser)]
#[command(
    name = "guitarscore",
    version = gscore_version::VERSION,
    about = "GuitarScore: a guitar tablature editor",
    after_help = "The automation channel is a development tool; release builds do not listen."
)]
struct CliArgs {
    /// The Guitar Pro file to open, or two files to compare (`OLD NEW`)
    #[arg(value_name = "FILE")]
    files: Vec<PathBuf>,
    /// Compare two songs in a read-only diff tab
    #[arg(long, value_names = ["OLD", "NEW"], num_args = 2)]
    diff: Option<Vec<PathBuf>>,
    /// Labels shown for the old and new songs of a diff
    #[arg(long, value_names = ["OLD", "NEW"], num_args = 2)]
    labels: Option<Vec<String>>,
    /// One label, given twice, as Subversion's `--diff-cmd guitarscore` passes them
    #[arg(
        short = 'L',
        long = "label",
        value_name = "LABEL",
        conflicts_with = "labels"
    )]
    label: Vec<String>,
    /// Accepted with two files, as Subversion passes it; changes nothing
    #[arg(short = 'u', long)]
    unified: bool,
    /// Three-way merge BASE MINE THEIRS in a merge tab
    #[arg(long, value_names = ["BASE", "MINE", "THEIRS"], num_args = 3)]
    merge: Option<Vec<PathBuf>>,
    /// TortoiseSVN Merge Tool's BASE THEIRS MINE MERGED in a merge tab
    #[arg(long = "merge-tool", value_names = ["BASE", "THEIRS", "MINE", "MERGED"], num_args = 4)]
    merge_tool: Option<Vec<PathBuf>>,
    /// Where --merge writes the merged song (default: MINE)
    #[arg(short = 'o', long, value_name = "OUT")]
    output: Option<PathBuf>,
    /// Open a window of its own, not a tab in the window that is open
    #[arg(long)]
    new_window: bool,
    /// Start the automation channel (development builds only), optionally at ADDR
    #[arg(long, value_name = "ADDR", num_args = 0..=1, default_missing_value = "")]
    control: Option<String>,
    /// The automation channel's token
    #[arg(long, value_name = "TOKEN", requires = "control")]
    control_token: Option<String>,
    /// Where to write the automation connection file
    #[arg(long, value_name = "FILE", requires = "control")]
    control_file: Option<PathBuf>,
}

/// Parses the arguments after the program name.
pub fn parse_command_line(
    args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<CommandLine, String> {
    let cli = CliArgs::try_parse_from(program_and(args)).map_err(|error| error.to_string())?;
    CommandLine::from_cli(cli)
}

/// Parses the arguments after the program name and exits as clap asks: 0 after `--help` or
/// `--version`, 2 after a bad argument or a value that needs one.
pub fn parse_command_line_or_exit(args: impl Iterator<Item = std::ffi::OsString>) -> CommandLine {
    let cli = match CliArgs::try_parse_from(program_and(args)) {
        Ok(cli) => cli,
        Err(error) => error.exit(),
    };
    match CommandLine::from_cli(cli) {
        Ok(parsed) => parsed,
        Err(message) => {
            eprintln!("guitarscore: {message}");
            std::process::exit(2);
        }
    }
}

fn program_and(
    args: impl Iterator<Item = std::ffi::OsString>,
) -> impl Iterator<Item = std::ffi::OsString> {
    std::iter::once(std::ffi::OsString::from("guitarscore")).chain(args)
}

impl CommandLine {
    fn from_cli(cli: CliArgs) -> Result<Self, String> {
        let CliArgs {
            mut files,
            diff,
            labels,
            label,
            unified,
            merge,
            merge_tool,
            output,
            control,
            control_token,
            control_file,
            new_window,
        } = cli;
        let mut address = control;
        // `--control song.gp`: a non-address after `--control` is the file, as before.
        if let Some(value) = address.as_deref()
            && !value.is_empty()
            && value.parse::<std::net::SocketAddr>().is_err()
        {
            if !files.is_empty() || diff.is_some() {
                return Err("--control needs an address such as 127.0.0.1:4317".to_owned());
            }
            files.push(PathBuf::from(value));
            // `--control` itself was given: the default address.
            address = Some(String::new());
        }
        if address.is_none() && (control_token.is_some() || control_file.is_some()) {
            return Err("--control-token and --control-file need --control".to_owned());
        }
        let labels = match labels {
            Some(pair) if pair.len() == 2 => {
                let mut pair = pair.into_iter();
                match (pair.next(), pair.next()) {
                    (Some(old), Some(new)) => Some((old, new)),
                    _ => None,
                }
            }
            Some(_) => return Err("--labels takes two labels: OLD NEW".to_owned()),
            None => match label.as_slice() {
                [] => None,
                // Subversion puts a tab between the name and the revision.
                [old, new] => Some((old.replace('\t', " "), new.replace('\t', " "))),
                _ => return Err("-L is given twice: -L OLD -L NEW".to_owned()),
            },
        };
        let pair = match (diff, files.as_slice()) {
            (Some(pair), []) => match pair.as_slice() {
                [old, new] => Some((old.clone(), new.clone())),
                _ => return Err("--diff takes two files: OLD NEW".to_owned()),
            },
            (Some(_), _) => {
                return Err("--diff takes two files; do not also name a file or --diff".to_owned());
            }
            (None, [old, new]) => Some((old.clone(), new.clone())),
            (None, files) if files.len() > 2 => {
                return Err("too many files: name one file, or two to compare".to_owned());
            }
            (None, _) => None,
        };
        if labels.is_some() && pair.is_none() {
            return Err("--labels needs two files to compare (or --diff OLD NEW)".to_owned());
        }
        if unified && pair.is_none() {
            return Err("-u needs two files to compare".to_owned());
        }
        let mut diff = pair.map(|(old, new)| DiffAsked { old, new, labels });
        let merge = match (merge, merge_tool) {
            (Some(_), Some(_)) => {
                return Err("give --merge or --merge-tool, not both".to_owned());
            }
            (Some(triple), None) => match triple.as_slice() {
                [base, mine, theirs] => {
                    if !files.is_empty() || diff.is_some() {
                        return Err(
                            "--merge takes BASE MINE THEIRS; do not also name other files"
                                .to_owned(),
                        );
                    }
                    Some(MergeAsked {
                        base: base.clone(),
                        mine: mine.clone(),
                        theirs: theirs.clone(),
                        output: output.clone().unwrap_or_else(|| mine.clone()),
                    })
                }
                _ => return Err("--merge takes BASE MINE THEIRS".to_owned()),
            },
            (None, Some(quad)) => match quad.as_slice() {
                [base, theirs, mine, merged] => {
                    if !files.is_empty() || diff.is_some() {
                        return Err(
                            "--merge-tool takes BASE THEIRS MINE MERGED; do not also name other files"
                                .to_owned(),
                        );
                    }
                    if output.is_some() {
                        return Err(
                            "--merge-tool takes the merged path as its fourth argument".to_owned()
                        );
                    }
                    Some(MergeAsked {
                        base: base.clone(),
                        mine: mine.clone(),
                        theirs: theirs.clone(),
                        output: merged.clone(),
                    })
                }
                _ => return Err("--merge-tool takes BASE THEIRS MINE MERGED".to_owned()),
            },
            (None, None) => {
                if output.is_some() {
                    return Err("--output needs --merge".to_owned());
                }
                None
            }
        };
        if merge.is_some() {
            if !files.is_empty() {
                return Err("--merge cannot be combined with a file to open".to_owned());
            }
            diff = None;
        }
        let file = if diff.is_none() && merge.is_none() {
            files.pop()
        } else {
            None
        };
        let automation = address.map(|addr| AutomationAsked {
            addr: (!addr.is_empty()).then_some(addr),
            token: control_token,
            connection_file: control_file,
        });
        Ok(CommandLine {
            file,
            diff,
            merge,
            automation,
            new_window,
        })
    }
}

/// Installs the app log and the native panic hook; call once, first, so a bad command line
/// and a failure before the window opens are logged too. Returns the logger to attach a
/// file to with [`attach_logging`] once the command line is known.
pub fn install_logging() -> Option<&'static crate::logging::Log> {
    // The app's log (M26): what eframe, winit and wgpu report (a GPU fallback, a lost
    // device) and our own warnings, to stderr and, once the arguments are read, to a file
    // a bug report can attach. `RUST_LOG` changes the levels (default: `warn,gscore*=info`).
    let logger = crate::logging::install();
    if let Some(dir) = gscore_session::default_crash_dir() {
        gscore_session::install_panic_hook(dir);
    }
    logger
}

/// Attaches the log file (when there is a log folder) and says where the app keeps its
/// files. Call after [`parse_command_line`] and before the window opens.
pub fn attach_logging(logger: Option<&crate::logging::Log>, file: Option<&Path>) {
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
    if let Some(file) = file {
        log::info!(
            target: LOG_TARGET,
            "file from the command line: {}",
            file.display()
        );
    }
}

/// Reads the settings and reports a file that could not be read as a whole. What the app
/// remembers between runs: theme, zoom, panels, window, recent files, keymap file and
/// autosave interval (`config.toml`; a value that does not fit is reset alone, a broken
/// file kept aside).
pub fn load_settings() -> (SettingsStore, Settings, Option<String>) {
    let (settings_store, settings_problem) = crate::open_settings();
    if let Some(path) = settings_store.path() {
        log::info!(target: LOG_TARGET, "settings file: {}", path.display());
    }
    if let Some(problem) = &settings_problem {
        log::warn!(target: LOG_TARGET, "settings: {problem}");
    }
    let mut settings: Settings = settings_store.get().clone();
    settings.sanitize();
    (settings_store, settings, settings_problem)
}

/// A started automation channel, waiting for the app to answer from its frames.
#[derive(Debug)]
pub struct Automation {
    link: gscore_automation::Link,
    connection_path: Option<PathBuf>,
}

impl Automation {
    /// Listens as asked, publishes the connection file and says where it listens.
    pub fn start(asked: AutomationAsked) -> Result<Self, String> {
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

    /// The connection file published, for [`shutdown`] to remove once the app ends.
    pub fn connection_path(&self) -> Option<&Path> {
        self.connection_path.as_deref()
    }

    /// Hands the channel to the app, which answers from its frames (M26).
    pub fn attach(self, app: &mut GuitarScoreApp) {
        app.attach_control(self.link, self.connection_path);
    }
}

/// What a desktop runner prepares before the app is built: the settings, the song to open
/// and the problems to tell the user about. Use [`Self::settings`] for the window (size,
/// fullscreen, position) and then [`Self::build`] once the egui context exists.
#[derive(Debug)]
pub struct Startup {
    file: Option<PathBuf>,
    diff: Option<DiffAsked>,
    merge: Option<MergeAsked>,
    settings_store: SettingsStore,
    settings: Settings,
    problem: Option<String>,
    shares_window: bool,
}

impl Startup {
    /// Prepares the app's state from what [`load_settings`] read and the file (or diff or
    /// merge) named on the command line.
    pub fn new(
        file: Option<PathBuf>,
        diff: Option<DiffAsked>,
        merge: Option<MergeAsked>,
        settings_store: SettingsStore,
        settings: Settings,
        problem: Option<String>,
    ) -> Self {
        Self {
            file,
            diff,
            merge,
            settings_store,
            settings,
            problem,
            shares_window: false,
        }
    }

    /// Whether later starts open their files in this window
    /// ([`CommandLine::shares_window`]).
    pub fn sharing_window(self, shares_window: bool) -> Self {
        Self {
            shares_window,
            ..self
        }
    }

    /// The settings to size and place the window with.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Builds the app on the UI thread (its egui context must exist).
    pub fn build(self, ctx: &egui::Context) -> GuitarScoreApp {
        let Startup {
            file,
            diff,
            merge,
            settings_store,
            settings,
            problem,
            shares_window,
        } = self;
        // An update that did not finish (or a new build that never confirmed itself) is
        // dealt with before the window opens. On Windows a rollback needs the helper,
        // because a running image cannot be replaced: the helper waits for this process
        // to end, so this one exits now.
        let update_recovery = update_recovery();
        // Shortcuts changed in the app live in the settings and apply over the built-in
        // keymap; an unusable one is skipped and shown.
        let mut keymap = crate::Keymap::default();
        let keymap_problem = settings.apply_shortcuts(&mut keymap).err();
        if let Some(problem) = &keymap_problem {
            log::warn!(target: LOG_TARGET, "shortcuts: {problem}");
        }
        // Edits are journaled for crash recovery (AGENTS.md "Never lose work").
        let recovery = gscore_session::default_recovery_dir();
        // The built-in synthesizer plays with the chosen (or found) SoundFont; if the user
        // chose MIDI, that port is used instead.
        let audio = (
            settings.prefer_synth,
            settings.soundfont_path.clone(),
            settings.midi_port.clone(),
        );
        let requests = crate::app::StartupRequests {
            diff: diff.map(|asked| crate::app::DiffRequest {
                old: asked.old,
                new: asked.new,
                labels: asked.labels,
            }),
            merge: merge.map(|asked| crate::app::MergeRequest {
                base: asked.base,
                mine: asked.mine,
                theirs: asked.theirs,
                output: asked.output,
            }),
        };
        let mut app = GuitarScoreApp::with_settings_and_diff(
            ctx,
            file,
            requests,
            keymap,
            recovery,
            settings,
            Some(settings_store),
        );
        if shares_window {
            app.share_window(ctx);
        }
        app.set_templates_folder(
            gscore_session::default_config_dir().map(|folder| folder.join("templates")),
        );
        // Asks once whether to look for updates daily (nothing is sent before a yes).
        app.enable_automatic_update_check();
        // A release build or AppImage on Linux offers (once) to add itself to the
        // applications menu, and keeps an entry it added pointing at itself. A build from a
        // source checkout leaves the menu alone.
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
        if let Some(problem) = problem.or(keymap_problem) {
            app.set_notice(problem);
        }
        let (update_notice, update_health) = update_recovery;
        app.set_update_recovery(update_notice, update_health);
        // A saved SoundFont that moved with the app (an update, a moved folder) is found
        // again without a word; only one that is really gone is reported.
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
        app
    }
}

/// The process-level shutdown after the window closed: lets the plugin hosts stop with the
/// app (none outlives it) and removes the automation connection file, so `gscore-cli mcp`
/// does not try a dead port. The app's own [`GuitarScoreApp::shutdown`] (settings flush,
/// recovery close) runs before this, from the window's exit.
pub fn shutdown(automation_connection: Option<&Path>) {
    gscore_plugin::remote::wait_for_stopping_hosts(std::time::Duration::from_secs(4));
    if let Some(path) = automation_connection {
        gscore_automation::connection::remove(path, std::process::id());
    }
}

/// What an interrupted update left, and what this start did with it.
///
/// A probation start returns the journal to confirm once the window has stayed up; a
/// rollback returns a notice for the user. On Windows a rollback that needs the helper
/// spawns it and exits this process, because its own image cannot be replaced while it
/// runs.
#[cfg(not(target_arch = "wasm32"))]
fn update_recovery() -> (Option<String>, Option<(PathBuf, gscore_update::Hold)>) {
    let Ok(exe) = std::env::current_exe() else {
        return (None, None);
    };
    let layout = gscore_update::detect(
        &exe,
        &gscore_update::Env::current(),
        gscore_update::Target::current(),
        gscore_version::RELEASE,
        &gscore_update::RealProbe,
    );
    let Some(journal) = gscore_update::journal_path(&layout) else {
        return (None, None);
    };
    match gscore_update::recover_at_startup(&journal, gscore_version::VERSION) {
        Ok(
            gscore_update::Recovery::None
            | gscore_update::Recovery::InUse
            | gscore_update::Recovery::Cleaned,
        ) => (None, None),
        Ok(gscore_update::Recovery::Probation { journal, hold }) => (None, Some((journal, hold))),
        Ok(gscore_update::Recovery::RolledBack) => (
            Some(
                "The last update did not start, so the previous version was restored. \
                 You can try the update again."
                    .to_owned(),
            ),
            None,
        ),
        Ok(gscore_update::Recovery::RollbackAfterExit { journal }) => {
            #[cfg(windows)]
            {
                if let Some(folder) = exe.parent()
                    && let Ok(stdin) =
                        gscore_update::spawn_helper(&journal, &folder.join("gscore-cli.exe"), true)
                {
                    // The helper waits until this process (and its stdin) is gone. It
                    // restores the previous build and starts it.
                    std::mem::forget(stdin);
                    std::process::exit(0);
                }
            }
            #[cfg(not(windows))]
            let _ = journal;
            (
                Some(
                    "An interrupted update needs the helper to restore the previous \
                     version; start GuitarScore again."
                        .to_owned(),
                ),
                None,
            )
        }
        Err(error) => (
            Some(format!(
                "An interrupted update could not be checked: {error}. The files are kept \
                 beside the app."
            )),
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn parse(args: &[&str]) -> Result<CommandLine, String> {
        parse_command_line(args.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn a_plain_file_is_the_file_to_open() {
        let parsed = parse(&["song.gp"]).unwrap();
        assert_eq!(parsed.file.as_deref(), Some(Path::new("song.gp")));
        assert!(parsed.automation.is_none());
    }

    #[test]
    fn a_song_goes_to_the_open_window_and_a_comparison_does_not() {
        let shares = |args: &[&str]| parse(args).unwrap().shares_window();
        assert!(shares(&[]));
        assert!(shares(&["song.gp"]));
        assert!(!shares(&["--new-window", "song.gp"]));
        assert!(!shares(&["old.gp", "new.gp"]));
        assert!(!shares(&["--merge", "base.gp", "mine.gp", "theirs.gp"]));
        assert!(!shares(&["--control"]));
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
        assert_eq!(parsed.file.as_deref(), Some(Path::new("song.gp")));
    }

    #[test]
    fn a_file_name_after_control_stays_a_file_name() {
        let parsed = parse(&["--control", "song.gp"]).unwrap();
        assert!(parsed.automation.unwrap().addr.is_none());
        assert_eq!(parsed.file.as_deref(), Some(Path::new("song.gp")));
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
            Some(Path::new("/tmp/control.json"))
        );
    }

    #[test]
    fn bad_arguments_are_refused() {
        assert!(parse(&["--control-token", "x"]).is_err());
        assert!(parse(&["--bogus"]).is_err());
        assert!(parse(&["one.gp", "two.gp", "three.gp"]).is_err());
        assert!(parse(&["--labels", "a", "b"]).is_err());
        assert!(parse(&["--diff", "one.gp", "two.gp", "three.gp"]).is_err());
        assert!(parse(&["--diff", "one.gp", "two.gp", "extra.gp"]).is_err());
        assert!(parse(&["--merge", "a.gp", "b.gp"]).is_err());
        assert!(parse(&["--merge", "a.gp", "b.gp", "c.gp", "d.gp"]).is_err());
        assert!(parse(&["--merge", "a.gp", "b.gp", "c.gp", "--diff", "x.gp", "y.gp"]).is_err());
        assert!(parse(&["--merge-tool", "a.gp", "b.gp", "c.gp"]).is_err());
        assert!(parse(&["-o", "out.gp"]).is_err());
        assert!(parse(&["--control-token"]).is_err());
    }

    #[test]
    fn diff_takes_two_files_and_optional_labels() {
        let parsed = parse(&["--diff", "old.gp", "new.gp"]).unwrap();
        assert!(parsed.file.is_none());
        let diff = parsed.diff.unwrap();
        assert_eq!(diff.old, Path::new("old.gp"));
        assert_eq!(diff.new, Path::new("new.gp"));
        assert!(diff.labels.is_none());

        let parsed = parse(&["--diff", "old.gp", "new.gp", "--labels", "before", "after"]).unwrap();
        let diff = parsed.diff.unwrap();
        assert_eq!(diff.labels, Some(("before".to_owned(), "after".to_owned())));

        // TortoiseSVN's parameter form: two files and labels without --diff.
        let parsed = parse(&["old.gp", "new.gp", "--labels", "base", "mine"]).unwrap();
        let diff = parsed.diff.unwrap();
        assert_eq!(diff.old, Path::new("old.gp"));
        assert_eq!(diff.labels.as_ref().map(|l| l.0.as_str()), Some("base"));
        assert!(parsed.file.is_none());
    }

    #[test]
    fn subversions_diff_cmd_form_compares_two_files() {
        let (old, new) = ("song.gp\t(revision 63)", "song.gp\t(working copy)");
        let parsed = parse(&["-u", "-L", old, "-L", new, "/tmp/svn-a1", "song.gp"]).unwrap();
        assert!(parsed.file.is_none());
        let diff = parsed.diff.unwrap();
        assert_eq!(diff.old, Path::new("/tmp/svn-a1"));
        assert_eq!(diff.new, Path::new("song.gp"));
        let labels = diff.labels.unwrap();
        assert_eq!(labels.0, "song.gp (revision 63)");
        assert_eq!(labels.1, "song.gp (working copy)");

        assert!(parse(&["-u", "song.gp"]).is_err());
        assert!(parse(&["-L", "a", "old.gp", "new.gp"]).is_err());
        assert!(parse(&["-L", "a", "-L", "b", "song.gp"]).is_err());
        assert!(
            parse(&[
                "-L", "a", "-L", "b", "--labels", "a", "b", "old.gp", "new.gp"
            ])
            .is_err()
        );
    }

    #[test]
    fn merge_and_merge_tool_take_their_three_or_four_paths() {
        let parsed = parse(&["--merge", "base.gp", "mine.gp", "theirs.gp"]).unwrap();
        let merge = parsed.merge.unwrap();
        assert_eq!(merge.base, Path::new("base.gp"));
        assert_eq!(merge.mine, Path::new("mine.gp"));
        assert_eq!(merge.theirs, Path::new("theirs.gp"));
        assert_eq!(merge.output, Path::new("mine.gp"));
        assert!(parsed.file.is_none());

        let parsed =
            parse(&["--merge", "base.gp", "mine.gp", "theirs.gp", "-o", "out.gp"]).unwrap();
        let merge = parsed.merge.unwrap();
        assert_eq!(merge.output, Path::new("out.gp"));

        // TortoiseSVN Merge Tool's order: base, theirs, mine, merged.
        let parsed = parse(&[
            "--merge-tool",
            "base.gp",
            "theirs.gp",
            "mine.gp",
            "merged.gp",
        ])
        .unwrap();
        let merge = parsed.merge.unwrap();
        assert_eq!(merge.base, Path::new("base.gp"));
        assert_eq!(merge.theirs, Path::new("theirs.gp"));
        assert_eq!(merge.mine, Path::new("mine.gp"));
        assert_eq!(merge.output, Path::new("merged.gp"));
    }

    #[test]
    fn a_double_dash_takes_everything_after_it_as_files() {
        let parsed = parse(&["--", "--weird-name.gp"]).unwrap();
        assert_eq!(parsed.file.as_deref(), Some(Path::new("--weird-name.gp")));
    }
}
