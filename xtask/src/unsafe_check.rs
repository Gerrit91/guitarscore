//! The workspace's exceptions to `unsafe_code = "forbid"` (project decisions, 2026-11-26,
//! 2026-12-05 and 2026-12-10; `docs/milestones/m24-design-plugin-hosting.md`,
//! `docs/milestones/m27-plan-gtk-video.md` and
//! `gscore-win-console`'s crate documentation).
//!
//! `gscore-plugin` loads native plugin libraries; `gscore-gtk` and `gscore-gtk-loader` are
//! the GTK integration (EGL loading, raw-window-handle conversions, `dlopen`);
//! `gscore-win-console` lets the Windows GUI app reach its starting terminal. They cannot
//! take `[workspace.lints]` as they are (a `forbid` cannot be allowed locally), so they
//! copy them with `unsafe_code = "deny"`. This module checks that each copy matches the
//! workspace's table in every other entry, and that `unsafe_code` is allowed only in the
//! files the design notes name, in no other file of any crate.

use std::path::Path;

/// The exception crates and the only files (relative to each crate) that may allow
/// `unsafe_code`.
pub(crate) const UNSAFE_CRATES: &[(&str, &[&str])] = &[
    (
        "gscore-plugin",
        &[
            "src/clap/library.rs",
            "src/clap/editor.rs",
            "src/pump.rs",
            "src/vst3/mod.rs",
            "src/vst3/effect.rs",
            "src/vst3/host.rs",
            "src/vst3/module.rs",
            "src/vst3/stream.rs",
            "src/vst3/x11.rs",
            "src/vst3/native.rs",
            "src/vst3/win32.rs",
            "src/vst3/cocoa.rs",
            "examples/test_plugin.rs",
            "examples/test_crash_plugin.rs",
            "examples/test_vst3.rs",
            "examples/test_synth.rs",
        ],
    ),
    // The GTK host: the EGL loader, the C entry point and raw-window-handle conversions.
    ("gscore-gtk", &["src/lib.rs", "src/egl.rs", "src/host.rs"]),
    // The small safe wrapper over `libloading`.
    ("gscore-gtk-loader", &["src/lib.rs"]),
    // The Windows GUI app borrowing its starting terminal: `AttachConsole` and the std handles.
    ("gscore-win-console", &["src/lib.rs"]),
];

/// Whether `name` is one of the crates that copies the lints instead of taking them.
pub(crate) fn is_exception_crate(name: &str) -> bool {
    UNSAFE_CRATES
        .iter()
        .any(|(crate_name, _)| *crate_name == name)
}

fn files_of(name: &str) -> Option<&'static [&'static str]> {
    UNSAFE_CRATES
        .iter()
        .find(|(crate_name, _)| *crate_name == name)
        .map(|(_, files)| *files)
}

/// Every exception crate's lints match the workspace's, `unsafe_code` = "deny" aside.
pub(crate) fn check_lints(root: &Path) -> Vec<String> {
    let read = |path: &Path| {
        std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))
    };
    let workspace_path = root.join("Cargo.toml");
    let workspace = match read(&workspace_path) {
        Ok(workspace) => workspace,
        Err(e) => return vec![e],
    };
    let mut errors = Vec::new();
    for (name, _) in UNSAFE_CRATES {
        let crate_path = root.join("crates").join(name).join("Cargo.toml");
        let manifest = match read(&crate_path) {
            Ok(manifest) => manifest,
            Err(e) => {
                errors.push(e);
                continue;
            }
        };
        for (ours, theirs) in [
            ("workspace.lints.rust", "lints.rust"),
            ("workspace.lints.clippy", "lints.clippy"),
        ] {
            let wanted = entries(&workspace, ours);
            let have = entries(&manifest, theirs);
            if wanted.is_empty() {
                errors.push(format!("{}: no [{ours}] table", workspace_path.display()));
            }
            for (key, value) in &wanted {
                let expected = if key == "unsafe_code" {
                    "\"deny\""
                } else {
                    value.as_str()
                };
                match have.iter().find(|(k, _)| k == key) {
                    Some((_, v)) if v == expected => {}
                    Some((_, v)) => errors.push(format!(
                        "{}: [{theirs}] {key} = {v}, but must be {expected} (it copies the \
                         workspace's lints; see the crate's design note)",
                        crate_path.display()
                    )),
                    None => errors.push(format!(
                        "{}: [{theirs}] lacks {key} = {expected} (it copies the workspace's \
                         lints; see the crate's design note)",
                        crate_path.display()
                    )),
                }
            }
        }
    }
    errors
}

/// No file allows `unsafe_code` except the files [`UNSAFE_CRATES`] names.
pub(crate) fn check_sources(root: &Path, members: &[String]) -> Vec<String> {
    let mut errors = Vec::new();
    for member in members {
        let dir = if member == "xtask" {
            root.join("xtask")
        } else {
            root.join("crates").join(member)
        };
        let mut files = Vec::new();
        for sub in ["src", "tests", "benches", "examples", "build.rs"] {
            collect(&dir.join(sub), 0, &mut files);
        }
        let allowed_files = files_of(member);
        for file in files {
            let Ok(text) = std::fs::read_to_string(&file) else {
                errors.push(format!("cannot read {}", file.display()));
                continue;
            };
            let relative = file
                .strip_prefix(&dir)
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            let allowed = allowed_files.is_some_and(|files| files.contains(&relative.as_str()));
            for line_no in allows_unsafe(&text) {
                if !allowed {
                    let names = allowed_files.unwrap_or_default().join(", ");
                    errors.push(format!(
                        "{}:{line_no}: `unsafe_code` may only be allowed in {}'s {} (see its \
                         design note)",
                        file.display(),
                        member,
                        names
                    ));
                }
            }
        }
    }
    errors
}

/// `key = value` lines of the TOML table `[table]`, comments and blanks skipped.
fn entries(manifest: &str, table: &str) -> Vec<(String, String)> {
    let header = format!("[{table}]");
    let mut inside = false;
    let mut found = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == header;
            continue;
        }
        if !inside || line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            let value = value.split(" #").next().unwrap_or_default();
            found.push((key.trim().to_owned(), value.trim().to_owned()));
        }
    }
    found
}

/// 1-based numbers of non-comment lines with an attribute allowing `unsafe_code`.
fn allows_unsafe(source: &str) -> Vec<usize> {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| {
            let code = line.split("//").next().unwrap_or_default().replace(' ', "");
            ["allow(", "expect(", "warn("]
                .iter()
                .any(|attr| code.contains(attr) && code.contains("unsafe_code"))
        })
        .map(|(index, _)| index.saturating_add(1))
        .collect()
}

fn collect(path: &Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
    if depth > 16 {
        return;
    }
    if path.is_file() {
        if path.extension().is_some_and(|e| e == "rs") {
            out.push(path.to_owned());
        }
        return;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        collect(&entry.path(), depth.saturating_add(1), out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_tables_entries() {
        let toml = "[a]\nx = 1\n[lints.rust]\n# c\nunsafe_code = \"deny\" # why\nfoo = { level = \"warn\" }\n[b]\ny = 2\n";
        assert_eq!(
            entries(toml, "lints.rust"),
            [
                ("unsafe_code".to_owned(), "\"deny\"".to_owned()),
                ("foo".to_owned(), "{ level = \"warn\" }".to_owned())
            ]
        );
    }

    #[test]
    fn finds_attributes_allowing_unsafe() {
        let src = "#![allow(unsafe_code)]\n// #[allow(unsafe_code)]\n#[allow(dead_code)]\n#[allow( unsafe_code )]\n";
        assert_eq!(allows_unsafe(src), [1, 4]);
    }

    #[test]
    fn the_workspace_follows_the_rule() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        assert_eq!(check_lints(root), Vec::<String>::new());
    }
}
