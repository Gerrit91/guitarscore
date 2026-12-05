//! `cargo xtask gtk`: build the desktop binary and the GTK host, then run them.
//!
//! `--shot OUT.png:SECONDS` saves the window as a PNG and quits (the app's
//! `GSCORE_GTK_SHOT`, no screenshot tool needed). `--headless` runs the app under a private
//! headless compositor (`dbus-run-session` + `mutter --headless --virtual-monitor`), so no
//! window appears on the person's desktop; its own settings and recovery folders live in a
//! temporary directory and are removed afterwards. `--no-gtk` starts the eframe fallback;
//! `--release` builds the release profile. Everything after `--` goes to `guitarscore`.

use std::path::Path;
use std::process::Command;

use crate::{TaskResult, cmd};

/// The virtual monitor of the headless compositor.
const HEADLESS_MONITOR: &str = "1280x800";

pub(crate) fn run(root: &Path, args: &[String]) -> TaskResult {
    let mut shot = None;
    let mut no_gtk = false;
    let mut release = false;
    let mut headless = false;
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
            "--" => {
                rest.extend(arguments.by_ref().cloned());
                break;
            }
            other => rest.push(other.to_owned()),
        }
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

    let binary = root.join("target").join(profile).join("guitarscore");
    if headless {
        run_headless(&binary, shot.as_deref(), no_gtk, &rest)
    } else {
        run_visible(&binary, shot.as_deref(), no_gtk, &rest)
    }
}

fn run_visible(binary: &Path, shot: Option<&str>, no_gtk: bool, rest: &[String]) -> TaskResult {
    let mut run = Command::new(binary);
    if let Some(shot) = shot {
        run.env("GSCORE_GTK_SHOT", shot);
    }
    if no_gtk {
        run.env("GSCORE_NO_GTK", "1");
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
fn run_headless(binary: &Path, shot: Option<&str>, no_gtk: bool, rest: &[String]) -> TaskResult {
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
    let started = run
        .status()
        .map_err(|error| format!("cannot run dbus-run-session: {error}"))?;
    let _ = std::fs::remove_dir_all(&temp);
    if started.success() {
        eprintln!("gtk: headless run finished (compositor {HEADLESS_MONITOR})");
        Ok(())
    } else {
        Err(format!("the headless GTK run failed ({started})"))
    }
}
