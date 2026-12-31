//! Project tasks for GuitarScore, run as `cargo xtask <task>` (alias in `.cargo/config.toml`).
//!
//! The command line comes from clap: every task is a variant of [`Task`], its doc comment is
//! its help, and [`run`] dispatches it. `web`'s options are clap arguments of their own
//! (in `web.rs`); `mac-app` keeps its parser and gets its arguments from the typed fields;
//! `tones` forwards its arguments to the `tones` example, which parses and documents them.

mod cdp;
mod cmd;
mod gtk;
mod layers;
mod mac_app;
mod pictures;
mod release_key;
mod runner;
mod sounds;
mod source_scan;
mod suites;
mod tones;
mod unsafe_check;
mod wasm;
mod web;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

/// Project tasks for GuitarScore: the checks, builds and tools of the repository.
#[derive(Debug, Parser)]
#[command(
    name = "xtask",
    bin_name = "cargo xtask",
    version,
    about = "Project tasks for GuitarScore",
    subcommand_required = true,
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

/// What `cargo xtask` was asked to do.
#[derive(Debug, Subcommand)]
enum Task {
    /// Check crate layering, restricted dependencies and workspace lints
    ///
    /// Checks that every workspace crate is registered in the layer table, depends only on
    /// workspace crates in lower layers, uses the restricted GUI, audio, plugin and Guitar
    /// Pro crates only where the design notes allow, opts into the workspace lints, and that
    /// the core crates build for wasm32-unknown-unknown.
    Layers {
        /// Skip the wasm32-unknown-unknown build check
        #[arg(long)]
        skip_wasm: bool,
    },
    /// Run the full definition of done: fmt, clippy, test, layers
    ///
    /// Runs the steps from AGENTS.md section 6 in order, stopping at the first failing one
    /// (the tests all run, `--no-fail-fast`). On Linux, outside CI, the tests run as the CI
    /// runner does: no sound card, no SoundFont, no settings.
    Ci {
        /// Skip the wasm32-unknown-unknown build check
        #[arg(long)]
        skip_wasm: bool,
        /// Run the tests plainly, without the sandbox that hides devices and settings
        #[arg(long)]
        no_sandbox: bool,
    },
    /// Run the workspace's tests as `ci` does, several suites at a time
    Test {
        /// How many suites run at a time (default: three eighths of the cores)
        #[arg(long)]
        jobs: Option<usize>,
        /// Run the tests plainly, without the sandbox that hides devices and settings
        #[arg(long)]
        no_sandbox: bool,
    },
    /// Write down how cargo starts a test program (cargo calls this for `test`)
    #[command(name = suites::RECORD, hide = true)]
    RecordTest {
        folder: PathBuf,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        program: Vec<String>,
    },
    /// Time opening, layout and editing in a release build and check the budgets
    ///
    /// Times opening, layout and editing in a release build and checks the performance
    /// budgets, then the modelled strings and the whole sound engine on a busy song. The
    /// files are the arguments, else those in GSCORE_BENCH_FILES (separated by ':'), else
    /// the files in testdata/basic.
    Bench {
        /// The scores to benchmark (default: GSCORE_BENCH_FILES, else testdata/basic)
        #[arg(value_name = "FILE")]
        files: Vec<String>,
    },
    /// Import a saved tone into the built-in tone library
    ///
    /// Imports a saved tone from the settings into the built-in tone library
    /// (crates/gscore-app/data/tones.json) and maps it to a General MIDI program.
    /// `cargo xtask tones help` lists the commands.
    Tones {
        /// Arguments for the `tones` example (`cargo xtask tones help` for the commands)
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Put the recorded drum kits or SoundFonts into assets/ (not in this repository)
    ///
    /// Downloads the files `assets/sounds.txt` names from ghcr.io/gerrit91/guitarscore-sounds,
    /// unless they are there already, and checks them.
    Sounds {
        /// Which: a file or a folder of the list, such as soundfonts/FluidR3_GM.sf2
        #[arg(value_name = "NAME", default_value = sounds::DRUM_KITS)]
        names: Vec<String>,
        /// Take them from this folder instead of downloading them
        #[arg(long, value_name = "DIR")]
        from: Option<PathBuf>,
    },
    /// Build the browser app (WebAssembly) and assemble the static site
    ///
    /// Builds the browser app (WebAssembly) and assembles the static site (index.html,
    /// guitarscore.js, guitarscore_bg.wasm, assets/, manifest.json, sw.js) in dist/web.
    /// Ships GeneralUser GS 2.0.3 (downloaded once, checked, compressed with ffmpeg) unless
    /// --soundfont PATH (shipped as it is) or --no-soundfont is given.
    Web {
        #[command(flatten)]
        options: web::Options,
    },
    /// Take the pictures of the README and the manual again
    ///
    /// Opens made-up songs in the app, offscreen, and writes the pictures in docs/media that
    /// look different from before (the pictures example of gscore-app).
    Pictures {
        /// Only these, such as `palette` (default: all)
        #[arg(value_name = "NAME")]
        names: Vec<String>,
        /// Write nothing; fail if a picture is outdated
        #[arg(long)]
        check: bool,
    },
    /// Audit saves of GP7 files in testdata, reference recordings and the private corpus
    ///
    /// Saves the GP7 files in the default folders (or PATH) again and fails if a save
    /// loses something that has no verdict yet (`gscore-cli audit`; the verdicts are in
    /// gscore-io's audit).
    Corpus {
        /// Files or folders to audit (default: testdata, reference recordings and corpus)
        #[arg(value_name = "PATH")]
        paths: Vec<String>,
    },
    /// (Linux) Build and run the app in the GTK host
    ///
    /// Builds `gscore-gtk` and the app, then runs the app in the GTK window. `--shot`
    /// saves the window as a PNG and quits; `--headless` runs under a private headless
    /// compositor (no window on the desktop); `--no-gtk` starts the eframe fallback.
    /// Everything after `--` goes to the app.
    Gtk {
        /// Save the window as `OUT.png:SECONDS` and quit
        #[arg(long, value_name = "OUT.png:SECONDS")]
        shot: Option<String>,
        /// Start the eframe fallback instead of the GTK host
        #[arg(long)]
        no_gtk: bool,
        /// Run under a private headless compositor (no window on the desktop)
        #[arg(long)]
        headless: bool,
        /// Build and run the release profile
        #[arg(long)]
        release: bool,
        /// Emit a synthetic Space key after startup and check that the app saw it
        #[arg(long)]
        keys: bool,
        /// Arguments for the app (after `--`)
        #[arg(last = true, value_name = "ARGS")]
        args: Vec<String>,
    },
    /// (macOS) Build the app for Apple Silicon and Intel as OUT/GuitarScore.app
    ///
    /// Builds the app for Apple Silicon and Intel and puts it together as
    /// OUT/GuitarScore.app, signed ad hoc.
    MacApp {
        /// Where to put GuitarScore.app
        out: PathBuf,
        /// The version in Info.plist (a leading `v` is dropped)
        #[arg(long, value_name = "V", default_value = "0.0.0")]
        version: String,
        /// The SoundFont to bundle as FluidR3_GM.sf2
        #[arg(long, value_name = "FILE")]
        soundfont: Option<PathBuf>,
    },
    /// Make the key pair that signs releases (the app checks updates with it)
    ///
    /// Writes a new minisign (Ed25519) secret key to OUT (never overwriting a file) and
    /// prints its public key and what to do with both: the secret becomes the
    /// GSCORE_RELEASE_KEY secret of the release workflow, the public key goes into the app.
    ReleaseKey {
        /// Where to write the secret key
        #[arg(default_value = "guitarscore-release.key")]
        out: PathBuf,
    },
    /// Sign a release's SHA256SUMS with the key in GSCORE_RELEASE_KEY
    ///
    /// Writes FILE.minisig. Refuses a key whose public half the app does not list
    /// (crates/gscore-update/src/signature.rs).
    Sign {
        /// The file to sign (the release's SHA256SUMS)
        file: PathBuf,
    },
}

/// Error type of every task: a message for the person running it.
type TaskResult = Result<(), String>;

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            // clap prints help to stdout and errors to stderr.
            let _ = err.print();
            return ExitCode::from(u8::try_from(err.exit_code()).unwrap_or(1));
        }
    };
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("xtask: error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(cli: Cli) -> TaskResult {
    if let Task::RecordTest { folder, program } = &cli.task {
        return suites::record(folder, program);
    }
    let root = workspace_root()?;
    match cli.task {
        Task::Layers { skip_wasm } => layers::run(&root, skip_wasm),
        Task::Ci {
            skip_wasm,
            no_sandbox,
        } => ci(
            &root,
            CiOptions {
                skip_wasm,
                no_sandbox,
            },
        ),
        Task::Test { jobs, no_sandbox } => runner::test(&root, !no_sandbox, jobs),
        Task::RecordTest { folder, program } => suites::record(&folder, &program),
        Task::Bench { files } => bench(&root, &files),
        Task::Tones { args } => tones::run(&root, &args),
        Task::Sounds { names, from } => {
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            sounds::install(&root, &names, from.as_deref())
        }
        Task::Web { options } => web::run(&root, options),
        Task::Pictures { names, check } => pictures::run(&root, &names, check),
        Task::Corpus { paths } => corpus(&root, &paths),
        Task::ReleaseKey { out } => release_key::release_key(&out),
        Task::Sign { file } => release_key::sign(&root, &file),
        Task::Gtk {
            shot,
            no_gtk,
            headless,
            release,
            keys,
            args,
        } => {
            let mut options = Vec::new();
            if let Some(shot) = shot {
                options.push("--shot".to_owned());
                options.push(shot);
            }
            if no_gtk {
                options.push("--no-gtk".to_owned());
            }
            if headless {
                options.push("--headless".to_owned());
            }
            if release {
                options.push("--release".to_owned());
            }
            if keys {
                options.push("--keys".to_owned());
            }
            if !args.is_empty() {
                options.push("--".to_owned());
                options.extend(args);
            }
            gtk::run(&root, &options)
        }
        Task::MacApp {
            out,
            version,
            soundfont,
        } => {
            // `mac_app` keeps its own parser and takes an argument vector.
            let mut args = vec![out.to_string_lossy().into_owned(), "--version".to_owned()];
            args.push(version);
            if let Some(soundfont) = soundfont {
                args.push("--soundfont".to_owned());
                args.push(soundfont.to_string_lossy().into_owned());
            }
            mac_app::run(&root, &args)
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct CiOptions {
    skip_wasm: bool,
    no_sandbox: bool,
}

/// The workspace root is the parent of this crate's directory.
fn workspace_root() -> Result<PathBuf, String> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map(PathBuf::from)
        .ok_or_else(|| format!("{} has no parent directory", manifest_dir.display()))
}

/// The definition of done from AGENTS.md section 6, in order, stopping at the first failing
/// step (the tests all run, `--no-fail-fast`). On Linux, outside CI, the tests run as the
/// CI runner does (see [`runner`]), so a green run here is a green run there.
fn ci(root: &std::path::Path, options: CiOptions) -> TaskResult {
    let steps: &[&[&str]] = &[
        &["fmt", "--all", "--", "--check"],
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
        // The GTK host is a cdylib: clippy lints it, but only a real build checks the
        // final link (EGL, GTK and WebKit symbols). On Windows/macOS the crate builds
        // empty, so this stays a cheap no-op there.
        &[
            "build",
            "--package",
            "gscore-gtk",
            "--package",
            "gscore-gtk-loader",
        ],
    ];
    for step in steps {
        println!("==> cargo {}", step.join(" "));
        cmd::run_status(&cmd::cargo(), step, root)?;
    }
    runner::test(root, !options.no_sandbox, None)?;
    println!("==> cargo xtask layers");
    layers::run(root, options.skip_wasm)?;
    runner::warn_if_target_is_large(root);
    Ok(())
}

/// `gscore-cli audit --check` over `testdata/`, the reference recordings and the private
/// `corpus/` (if there is one), or over the given files and folders: saving any of them
/// must lose nothing that has no verdict yet.
fn corpus(root: &std::path::Path, paths: &[String]) -> TaskResult {
    let mut args: Vec<String> = [
        "run",
        "--quiet",
        "--release",
        "--package",
        "gscore-cli",
        "--",
        "audit",
        "--check",
    ]
    .iter()
    .map(|arg| (*arg).to_owned())
    .collect();
    if paths.is_empty() {
        args.push("testdata".to_owned());
        if root.join("docs/reference-recordings").is_dir() {
            args.push("docs/reference-recordings".to_owned());
        }
        if root.join("corpus").is_dir() {
            args.push("corpus".to_owned());
        }
    } else {
        args.extend(paths.iter().cloned());
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    cmd::run_status(&cmd::cargo(), &args, root)
}

/// `gscore-cli bench --check` in a release build on the given files, the files in
/// `GSCORE_BENCH_FILES`, or the test files; then the whole engine's benchmark
/// (`gscore-audio`'s `engine_bench` example).
fn bench(root: &std::path::Path, files: &[String]) -> TaskResult {
    let mut files: Vec<String> = files.to_vec();
    if files.is_empty()
        && let Some(listed) = std::env::var_os("GSCORE_BENCH_FILES")
    {
        files = std::env::split_paths(&listed)
            .map(|p| p.to_string_lossy().into_owned())
            .filter(|p| !p.is_empty())
            .collect();
    }
    if files.is_empty() {
        let dir = root.join("testdata/basic");
        let entries = std::fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        files = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "gp"))
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        files.sort();
    }
    let mut args = vec![
        "run",
        "--release",
        "--quiet",
        "--package",
        "gscore-cli",
        "--",
        "bench",
        "--check",
    ];
    args.extend(files.iter().map(String::as_str));
    // A missed budget does not keep the engine's numbers back.
    let songs = cmd::run_status(&cmd::cargo(), &args, root);
    // The whole sound engine on a busy song (an example, as it needs the test SoundFont).
    let engine = cmd::run_status(
        &cmd::cargo(),
        &[
            "run",
            "--release",
            "--quiet",
            "--package",
            "gscore-audio",
            "--example",
            "engine_bench",
            "--",
            "--check",
        ],
        root,
    );
    songs.and(engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flags_reach_their_tasks() {
        let cli = Cli::try_parse_from(["cargo xtask", "layers", "--skip-wasm"]).unwrap();
        assert!(matches!(cli.task, Task::Layers { skip_wasm: true }));

        let cli =
            Cli::try_parse_from(["cargo xtask", "ci", "--skip-wasm", "--no-sandbox"]).unwrap();
        assert!(matches!(
            cli.task,
            Task::Ci {
                skip_wasm: true,
                no_sandbox: true
            }
        ));

        let cli = Cli::try_parse_from(["cargo xtask", "bench", "a.gp", "b.gp"]).unwrap();
        assert!(matches!(cli.task, Task::Bench { files } if files == ["a.gp", "b.gp"]));

        let cli = Cli::try_parse_from(["cargo xtask", "corpus", "testdata"]).unwrap();
        assert!(matches!(cli.task, Task::Corpus { paths } if paths == ["testdata"]));
    }

    #[test]
    fn tones_forwards_every_argument() {
        let cli = Cli::try_parse_from(["cargo xtask", "tones", "help"]).unwrap();
        assert!(matches!(cli.task, Task::Tones { args } if args == ["help"]));

        let cli =
            Cli::try_parse_from(["cargo xtask", "tones", "mix", "--own-volumes", "a.gp"]).unwrap();
        assert!(
            matches!(cli.task, Task::Tones { args } if args == ["mix", "--own-volumes", "a.gp"])
        );
    }
}
