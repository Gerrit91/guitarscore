//! `cargo xtask gtk`: build the desktop binary and the GTK host, then run them.
//!
//! `--shot OUT.png:SECONDS` saves the window as a PNG and quits (the app's
//! `GSCORE_GTK_SHOT`, no screenshot tool needed). `--headless` runs the app under a private
//! headless compositor (`dbus-run-session` + `mutter --headless --virtual-monitor`), so no
//! window appears on the person's desktop; its own settings and recovery folders live in a
//! temporary directory and are removed afterwards. `--no-gtk` starts the eframe fallback;
//! `--release` builds the release profile. Everything after `--` goes to `guitarscore`.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{TaskResult, cmd};

/// The virtual monitor of the headless compositor.
const HEADLESS_MONITOR: &str = "1280x800";

pub(crate) fn run(root: &Path, args: &[String]) -> TaskResult {
    let mut shot = None;
    let mut no_gtk = false;
    let mut release = false;
    let mut headless = false;
    let mut keys = false;
    let mut rest = Vec::new();
    let mut arguments = args.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--shot" => {
                shot = Some(
                    arguments
                        .next()
                        .cloned()
                        .ok_or("--shot needs OUT.png:SECONDS")?,
                );
            }
            "--no-gtk" => no_gtk = true,
            "--release" => release = true,
            "--headless" => headless = true,
            "--keys" => keys = true,
            "--" => {
                rest.extend(arguments.by_ref().cloned());
                break;
            }
            other => rest.push(other.to_owned()),
        }
    }

    // The key self-test needs the app to quit on its own: a shot after four seconds is
    // enough for it to emit Space and for the app to act on it.
    if keys && shot.is_none() {
        shot = Some(format!(
            "{}:4",
            std::env::temp_dir().join("gscore-gtk-keys.png").display()
        ));
    }
    let profile = if release { "release" } else { "debug" };
    let mut build = Command::new(cmd::cargo());
    build
        .current_dir(root)
        .args(["build", "-p", "gscore-app", "-p", "gscore-gtk"]);
    if release {
        build.arg("--release");
    }
    let built = build
        .status()
        .map_err(|error| format!("cannot run cargo build: {error}"))?;
    if !built.success() {
        return Err(format!("cargo build failed ({built})"));
    }

    let binary = target_dir(root).join(profile).join("guitarscore");
    if headless {
        run_headless(&binary, shot.as_deref(), no_gtk, keys, &rest)
    } else {
        run_visible(&binary, shot.as_deref(), no_gtk, keys, &rest)
    }
}

/// Cargo's target directory, as `CARGO_TARGET_DIR` (relative to the workspace) or `target/`.
/// The GTK library sits beside the binary, where the loader finds it.
fn target_dir(root: &Path) -> PathBuf {
    let dir =
        std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    if dir.is_absolute() {
        dir
    } else {
        root.join(dir)
    }
}

fn run_visible(
    binary: &Path,
    shot: Option<&str>,
    no_gtk: bool,
    keys: bool,
    rest: &[String],
) -> TaskResult {
    let mut run = Command::new(binary);
    if let Some(shot) = shot {
        run.env("GSCORE_GTK_SHOT", shot);
    }
    if no_gtk {
        run.env("GSCORE_NO_GTK", "1");
    }
    if keys {
        run.env("GSCORE_GTK_KEYTEST", "1");
    }
    // A check looks at a window of its own, not at the one the developer has open.
    if shot.is_some() || keys {
        run.arg("--new-window");
    }
    run.args(rest);
    let started = run
        .status()
        .map_err(|error| format!("cannot run {}: {error}", binary.display()))?;
    if started.success() {
        Ok(())
    } else {
        Err(format!("{} failed ({started})", binary.display()))
    }
}

/// Runs the app under its own headless compositor. The temporary runtime, settings and
/// state folders keep the person's session and files untouched.
fn run_headless(
    binary: &Path,
    shot: Option<&str>,
    no_gtk: bool,
    keys: bool,
    rest: &[String],
) -> TaskResult {
    let temp = std::env::temp_dir().join(format!("gscore-gtk-headless-{}", std::process::id()));
    let runtime = temp.join("runtime");
    let config = temp.join("config");
    let state = temp.join("state");
    for dir in [&runtime, &config, &state] {
        std::fs::create_dir_all(dir)
            .map_err(|error| format!("cannot create {}: {error}", dir.display()))?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&runtime, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("cannot set {}'s permissions: {error}", runtime.display()))?;
    }

    // `dbus-run-session` gives the portal and the compositor their own bus; mutter's
    // Wayland socket appears in our private runtime folder. `"$@"` runs the app and its
    // arguments, and the trap stops the compositor however the app ends.
    let script = "\
set -e
unset DISPLAY WAYLAND_DISPLAY
mutter --headless --virtual-monitor \"$GSCORE_HEADLESS_MONITOR\" &
mutter_pid=$!
trap 'kill \"$mutter_pid\" 2>/dev/null' EXIT
tries=0
while [ ! -S \"$XDG_RUNTIME_DIR/wayland-0\" ] && [ \"$tries\" -lt 50 ]; do
  sleep 0.2
  tries=$((tries + 1))
done
\"$@\"
";
    let mut run = Command::new("dbus-run-session");
    run.arg("--")
        .arg("bash")
        .arg("-c")
        .arg(script)
        .arg("guitarscore");
    run.arg(binary).args(rest);
    run.env("XDG_RUNTIME_DIR", &runtime)
        .env("XDG_CONFIG_HOME", config.join("xdg"))
        .env("GUITARSCORE_CONFIG_DIR", &config)
        .env("XDG_STATE_HOME", &state)
        .env("WAYLAND_DISPLAY", "wayland-0")
        .env("GDK_BACKEND", "wayland")
        .env("LIBGL_ALWAYS_SOFTWARE", "1")
        .env("GSCORE_HEADLESS_MONITOR", HEADLESS_MONITOR)
        .env_remove("DISPLAY");
    if let Some(shot) = shot {
        run.env("GSCORE_GTK_SHOT", shot);
    }
    if no_gtk {
        run.env("GSCORE_NO_GTK", "1");
    }
    if keys {
        run.env("GSCORE_GTK_KEYTEST", "1");
    }
    let started = run
        .status()
        .map_err(|error| format!("cannot run dbus-run-session: {error}"))?;
    let logs = config.join("logs");
    let key_seen = log_contains(&logs, &["key self-test handler", "logical=Some(Space)"]);
    let tab_kept = log_contains(&logs, &["key self-test: emitted Tab, handled=true"]);
    let _ = std::fs::remove_dir_all(&temp);
    if !started.success() {
        return Err(format!("the headless GTK run failed ({started})"));
    }
    if keys && !key_seen {
        return Err("the GTK key self-test did not see Space reach the app".to_owned());
    }
    if keys && !tab_kept {
        return Err("GTK also acts on a Tab the app has taken: it moves the focus away".to_owned());
    }
    eprintln!("gtk: headless run finished (compositor {HEADLESS_MONITOR})");
    Ok(())
}

/// Whether one of the `gscore*.log` files in `dir` contains every `needle`.
fn log_contains(dir: &Path, needles: &[&str]) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return false;
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("gscore"))
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .any(|text| needles.iter().all(|needle| text.contains(needle)))
}
