//! Project tasks for GuitarScore, run as `cargo xtask <task>` (alias in `.cargo/config.toml`).

mod cdp;
mod cmd;
mod gtk;
mod layers;
mod mac_app;
mod runner;
mod source_scan;
mod tones;
mod unsafe_check;
mod wasm;
mod web;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
Usage: cargo xtask <task> [options]

Tasks:
  layers [--skip-wasm]  Check crate layering, restricted dependencies, workspace lints,
                        and that the core crates build for wasm32-unknown-unknown
  ci [--skip-wasm] [--no-sandbox]
                        Run the full definition-of-done: fmt, clippy, test, layers (on
                        Linux the tests run as on the CI runner: no sound card, no
                        SoundFont, no settings; --no-sandbox runs them plainly)
  bench [FILE...]       Time opening, layout and editing in a release build and check the
                        performance budgets. Files: the arguments, else GSCORE_BENCH_FILES
                        (separated by ':'), else the files in testdata/basic. Then the
                        modelled strings and the whole sound engine on a busy song
  tones <command> [...] Import a saved tone from the settings into the built-in tone
                        library (crates/gscore-app/data/tones.json) and map it to a
                        General MIDI program. `cargo xtask tones help` for the commands
  web [--out DIR] [--debug] [--no-wasm-opt] [--smoke]
      [--soundfont PATH | --no-soundfont]
                        Build the browser app (WebAssembly) and assemble the static site
                        (index.html, guitarscore.js, guitarscore_bg.wasm, assets/,
                        manifest.json, sw.js) in dist/web. Ships GeneralUser GS 2.0.3
                        (downloaded once, checked, compressed with ffmpeg) unless
                        --soundfont PATH (shipped as it is) or
                        --no-soundfont is given; --smoke checks it in headless Chromium
  corpus [PATH...]      Save the GP7 files in testdata/ and corpus/ (or PATH) again and
                        fail if a save loses something that has no verdict yet
                        (`gscore-cli audit`; the verdicts are in gscore-io's audit)
  gtk [--shot OUT.png:SECONDS] [--no-gtk] [--headless] [--release] [-- ARGS...]
                        (Linux) Build the GTK host and the app, then run the app in GTK;
                        --shot saves the window as a PNG and quits, --headless runs under
                        a private headless compositor (no window on the desktop), --no-gtk
                        starts the eframe fallback, --release uses the release profile
  mac-app OUT [--version V] [--soundfont FILE]
                        (macOS) Build for Apple Silicon and Intel and put the app
                        together as OUT/GuitarScore.app, signed ad hoc";

/// Error type of every task: a message for the person running it.
type TaskResult = Result<(), String>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("xtask: error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> TaskResult {
    let root = workspace_root()?;
    let (task, rest) = match args.split_first() {
        Some((task, rest)) => (task.as_str(), rest),
        None => return Err(format!("no task given\n\n{USAGE}")),
    };
    match task {
        "layers" => layers::run(&root, parse_skip_wasm(rest)?),
        "ci" => ci(&root, parse_ci(rest)?),
        "bench" => bench(&root, rest),
        "tones" => tones::run(&root, rest),
        "web" => web::run(&root, rest),
        "corpus" => corpus(&root, rest),
        "gtk" => gtk::run(&root, rest),
        "mac-app" => mac_app::run(&root, rest),
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("unknown task `{other}`\n\n{USAGE}")),
    }
}

/// Parses the only option the tasks take. Anything else is an error, never ignored.
/// `ci`'s flags: `--skip-wasm` and `--no-sandbox`, in any order.
fn parse_ci(args: &[String]) -> Result<CiOptions, String> {
    let mut options = CiOptions::default();
    for arg in args {
        match arg.as_str() {
            "--skip-wasm" => options.skip_wasm = true,
            "--no-sandbox" => options.no_sandbox = true,
            _ => return Err(format!("unexpected argument {arg:?}\n\n{USAGE}")),
        }
    }
    Ok(options)
}

#[derive(Debug, Default, Clone, Copy)]
struct CiOptions {
    skip_wasm: bool,
    no_sandbox: bool,
}

fn parse_skip_wasm(args: &[String]) -> Result<bool, String> {
    match args {
        [] => Ok(false),
        [flag] if flag == "--skip-wasm" => Ok(true),
        other => Err(format!("unexpected arguments {other:?}\n\n{USAGE}")),
    }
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
    ];
    for step in steps {
        println!("==> cargo {}", step.join(" "));
        cmd::run_status(&cmd::cargo(), step, root)?;
    }
    runner::test(root, !options.no_sandbox)?;
    println!("==> cargo xtask layers");
    layers::run(root, options.skip_wasm)?;
    runner::warn_if_target_is_large(root);
    Ok(())
}

/// `gscore-cli audit --check` in a release build over `testdata/` and the private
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
    cmd::run_status(&cmd::cargo(), &args, root)?;
    // The whole sound engine on a busy song (an example, as it needs the test SoundFont).
    cmd::run_status(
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
    )
}
