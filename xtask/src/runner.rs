//! The workspace's tests as the CI runner runs them. The runner has no sound card, no
//! SoundFont, no settings and no display; a developer's machine has all of them, so a test
//! that leans on one passes here and fails there (2026-12-02: a plugin-instrument test
//! waited for an audio output that the runner never opens). On Linux, with `bwrap`
//! (bubblewrap) installed and outside CI, the tests run in a sandbox that hides them:
//! `/dev/snd` and the system SoundFont folders are empty, `HOME` and the runtime folder
//! (the PipeWire and PulseAudio sockets, the display) are fresh empty ones. Everything else
//! is the machine's own, read-write as before.

use std::path::Path;
use std::process::Command;

use crate::TaskResult;

/// Folders the sandbox shows empty (those that exist; `/usr/share/sounds` holds the
/// `sf2` folder SoundFonts are looked for in too).
const HIDDEN: [&str; 3] = ["/dev/snd", "/usr/share/soundfonts", "/usr/share/sounds"];

/// Environment variables kept in the sandbox: where cargo and the toolchain live.
const KEPT: [&str; 6] = [
    "PATH",
    "CARGO_HOME",
    "RUSTUP_HOME",
    "RUSTUP_TOOLCHAIN",
    "RUSTFLAGS",
    "LANG",
];

/// Runs `cargo test --workspace --no-fail-fast` in `root`: in the CI-like sandbox when
/// `sandboxed` and it can be made, plainly otherwise.
pub(crate) fn test(root: &Path, sandboxed: bool) -> TaskResult {
    let args = ["test", "--workspace", "--no-fail-fast"];
    if sandboxed && std::env::var_os("CI").is_none() && cfg!(target_os = "linux") && has_bwrap() {
        println!(
            "==> cargo {} (as the CI runner: no sound card, SoundFont or settings)",
            args.join(" ")
        );
        return sandboxed_test(root, &args);
    }
    if sandboxed && std::env::var_os("CI").is_none() && cfg!(target_os = "linux") {
        println!("note: install bubblewrap (`bwrap`) to run the tests as the CI runner does");
    }
    println!("==> cargo {}", args.join(" "));
    crate::cmd::run_status(&crate::cmd::cargo(), &args, root)
}

fn has_bwrap() -> bool {
    Command::new("bwrap")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

fn sandboxed_test(root: &Path, args: &[&str]) -> TaskResult {
    // The usual target folder: a second one doubled the build on disk (14 GB) and filled
    // it. Only the empty home and runtime folders are the sandbox's own.
    let place = root.join("target").join("ci-env");
    let home = place.join("home");
    let runtime = place.join("run");
    for folder in [&home, &runtime] {
        // A fresh one every run: nothing a test wrote last time is found again.
        if folder.exists() {
            std::fs::remove_dir_all(folder)
                .map_err(|e| format!("cannot empty {}: {e}", folder.display()))?;
        }
        std::fs::create_dir_all(folder)
            .map_err(|e| format!("cannot create {}: {e}", folder.display()))?;
    }
    let mut command = Command::new("bwrap");
    command.args(["--dev-bind", "/", "/"]);
    for hidden in HIDDEN.iter().filter(|path| Path::new(path).exists()) {
        command.args(["--tmpfs", hidden]);
    }
    command
        .arg("--chdir")
        .arg(root)
        .arg(crate::cmd::cargo())
        .args(args);
    command.env_clear();
    for name in KEPT {
        if let Some(value) = std::env::var_os(name) {
            command.env(name, value);
        }
    }
    // cargo finds its home through HOME unless told; keep the real one.
    if std::env::var_os("CARGO_HOME").is_none()
        && let Some(real_home) = std::env::var_os("HOME")
    {
        command.env("CARGO_HOME", Path::new(&real_home).join(".cargo"));
    }
    command.env("HOME", &home).env("XDG_RUNTIME_DIR", &runtime);
    // `craft-testkit`'s hostile-input sweeps run every truncation and every mutation by
    // default (about a minute over the readers' test files). The gate runs a tenth of them,
    // as craft-testkit's own gate does; `CRAFT_HOSTILE_DIVISOR=1 cargo test -p gscore-io
    // --test test_testdata` sweeps everything.
    let divisor = std::env::var_os("CRAFT_HOSTILE_DIVISOR").unwrap_or_else(|| "10".into());
    command.env("CRAFT_HOSTILE_DIVISOR", divisor);
    let status = command
        .current_dir(root)
        .status()
        .map_err(|e| format!("cannot run the tests in bwrap: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "the tests failed as the CI runner runs them ({status}); \
             `cargo xtask ci --no-sandbox` runs them on this machine as it is"
        ))
    }
}

/// How large `target` may grow before `cargo xtask ci` says so, bytes (40 GB). Cargo never
/// removes old builds by itself; past this a `cargo clean` gives most of it back.
const TARGET_WARN_BYTES: u64 = 40 * 1_000_000_000;

/// Says so when `root`'s `target` folder holds more than [`TARGET_WARN_BYTES`].
pub(crate) fn warn_if_target_is_large(root: &Path) {
    let size = folder_size(&root.join("target"));
    if size > TARGET_WARN_BYTES {
        println!(
            "note: target/ holds {} GB; `cargo clean` frees it (the next build is a full one)",
            size / 1_000_000_000
        );
    }
}

/// The bytes the files under `folder` hold (links not followed; unreadable entries count 0).
fn folder_size(folder: &Path) -> u64 {
    let mut total = 0_u64;
    let mut pending = vec![folder.to_path_buf()];
    while let Some(current) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&current) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                total = total.saturating_add(entry.metadata().map_or(0, |meta| meta.len()));
            }
        }
    }
    total
}
