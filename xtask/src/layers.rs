//! `cargo xtask layers`: enforces the crate architecture from AGENTS.md section 5.
//!
//! Checks, collecting every violation before failing:
//! 1. every workspace crate is registered in [`LAYERS`];
//! 2. a crate depends only on workspace crates in strictly lower layers;
//! 3. restricted crates (GUI, audio devices, `gscore-gp`) are used only where allowed;
//! 4. every crate opts into `[workspace.lints]`, the core crates avoid std APIs that do not
//!    work on wasm, `gscore-app` keeps the eframe integrations it needs (`links`), and
//!    restricted modules (`gscore_model::interop`) are used only where allowed (see
//!    [`crate::source_scan`]);
//! 5. `unsafe_code` is allowed only where the design note says (see
//!    [`crate::unsafe_check`]);
//! 6. the core crates build for `wasm32-unknown-unknown` (see [`crate::wasm`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::{TaskResult, cmd, source_scan, unsafe_check, wasm};

/// Layer of every workspace crate, lowest first. Register new crates here.
pub(crate) const LAYERS: &[(&str, u8)] = &[
    ("gscore-version", 0),
    ("gscore-gp", 0),
    ("gscore-model", 1),
    ("gscore-io", 2),
    ("gscore-layout", 2),
    ("gscore-play", 2),
    ("gscore-guitar", 2),
    ("gscore-plugin", 2),
    ("gscore-automation", 2),
    ("gscore-gtk-loader", 1),
    ("gscore-win-console", 0),
    ("gscore-edit", 3),
    ("gscore-audio", 3),
    ("gscore-sound-state", 3),
    ("gscore-worklet", 4),
    ("gscore-session", 4),
    ("gscore-update", 3),
    ("gscore-cli", 5),
    ("gscore-app", 5),
    // The GTK host depends on the app (and GTK); the eframe binary is still the fallback.
    ("gscore-gtk", 6),
];

/// Core crates that must compile for `wasm32-unknown-unknown` and stay free of fs/thread/time.
pub(crate) const WASM_CRATES: &[&str] = &[
    "gscore-gp",
    "gscore-model",
    "gscore-io",
    "gscore-layout",
    "gscore-play",
    "gscore-guitar",
    "gscore-edit",
    "gscore-sound-state",
];

/// Crates the browser build compiles too, without the fs/thread ban (device crates are
/// `cfg`-gated there): the synth and its effects, and the AudioWorklet wrapper.
pub(crate) const WASM_AUDIO_CRATES: &[&str] = &["gscore-audio", "gscore-worklet"];

/// Workspace members that are tools, not part of the layered application.
const TOOLS: &[&str] = &["xtask"];

/// Crates that only the listed workspace crates may depend on directly:
/// (allowed crates, restricted dependencies).
const RESTRICTED: &[(&[&str], &[&str])] = &[
    (&["gscore-app"], &["eframe", "winit", "rfd"]),
    (&["gscore-app", "gscore-gtk"], &["egui"]),
    (
        &["gscore-audio"],
        &["cpal", "midir", "rustysynth", "lewton"],
    ),
    // Native plugin hosting: the one crate allowed `unsafe`
    // (docs/milestones/m24-design-plugin-hosting.md).
    (
        &["gscore-plugin", "gscore-gtk", "gscore-gtk-loader"],
        &[
            "clack-host",
            "clack-extensions",
            "clack-plugin",
            "libloading",
            "vst3",
            "libc",
            "x11rb",
        ],
    ),
    // The GTK 4 host (docs/milestones/m27-plan-gtk-video.md phase 3): only `gscore-gtk` draws egui
    // in GTK and lays WebKitGTK's view over the Video window (phase 4).
    (
        &["gscore-gtk"],
        &["gtk4", "gdk4", "gdk4-x11", "webkit6", "egui_glow"],
    ),
    // Windows/macOS video: only the app hosts the system web view (WebView2/WKWebView) as
    // a child of eframe's window; Linux uses `gscore-gtk` instead.
    (&["gscore-app"], &["wry"]),
    // Guitar Pro file internals: the model wraps them, gscore-io is the safe entry point.
    (&["gscore-model", "gscore-io"], &["gscore-gp"]),
];

/// GUI crates that no crate below `gscore-app` may reach, even transitively.
const GUI_CRATES: &[&str] = &["egui", "eframe", "winit", "rfd", "wry"];

/// Crates that may use the GUI crates above directly: the app and its GTK host.
const GUI_HOSTS: &[&str] = &["gscore-app", "gscore-gtk"];

/// Dependency names (direct, and full transitive closure) of one crate.
#[derive(Debug, Default)]
struct Deps {
    direct: BTreeSet<String>,
    transitive: BTreeSet<String>,
}

pub(crate) fn run(root: &Path, skip_wasm: bool) -> TaskResult {
    let members = workspace_members(root)?;
    let mut deps = BTreeMap::new();
    for member in &members {
        deps.insert(member.clone(), crate_deps(root, member)?);
    }

    let mut errors = check_graph(&members, &deps);
    // The exception crates copy the workspace's lints instead (`unsafe_check`).
    let layered: Vec<String> = members
        .iter()
        .filter(|m| !unsafe_check::is_exception_crate(m))
        .cloned()
        .collect();
    errors.extend(source_scan::check_manifests(root, &layered));
    errors.extend(unsafe_check::check_lints(root));
    errors.extend(source_scan::check_gui_integrations(root));
    errors.extend(source_scan::check_wasm_std_usage(root, WASM_CRATES));
    // Tools (xtask) mention restricted modules in their own test data; skip them.
    let app_members: Vec<String> = members
        .iter()
        .filter(|m| !TOOLS.contains(&m.as_str()))
        .cloned()
        .collect();
    errors.extend(source_scan::check_restricted_modules(root, &app_members));
    errors.extend(unsafe_check::check_sources(root, &app_members));
    if !errors.is_empty() {
        return Err(format!(
            "layers check found {} problem(s):\n  - {}",
            errors.len(),
            errors.join("\n  - ")
        ));
    }
    println!("layers: dependency graph, lints and std usage OK");

    wasm::check(root, WASM_CRATES, skip_wasm)?;
    // The desktop device crates are `cfg`-gated out, so the synth (and every effect it
    // sequences) must also build for the AudioWorklet.
    wasm::check(root, WASM_AUDIO_CRATES, skip_wasm)
}

fn layer_of(name: &str) -> Option<u8> {
    LAYERS
        .iter()
        .find(|(crate_name, _)| *crate_name == name)
        .map(|(_, layer)| *layer)
}

/// Pure check of the dependency graph; returns one message per violation.
fn check_graph(members: &[String], deps: &BTreeMap<String, Deps>) -> Vec<String> {
    let mut errors = Vec::new();
    for member in members {
        if TOOLS.contains(&member.as_str()) {
            continue;
        }
        let Some(layer) = layer_of(member) else {
            errors.push(format!(
                "`{member}` is not registered in LAYERS (xtask/src/layers.rs)"
            ));
            continue;
        };
        let Some(member_deps) = deps.get(member) else {
            continue;
        };
        for dep in &member_deps.direct {
            if TOOLS.contains(&dep.as_str()) {
                errors.push(format!("`{member}` depends on the tool crate `{dep}`"));
            }
            if let Some(dep_layer) = layer_of(dep)
                && dep_layer >= layer
            {
                errors.push(format!(
                    "`{member}` (layer {layer}) depends on `{dep}` (layer {dep_layer}); \
                     only lower layers are allowed"
                ));
            }
            for (allowed, restricted) in RESTRICTED {
                if restricted.contains(&dep.as_str()) && !allowed.contains(&member.as_str()) {
                    errors.push(format!(
                        "`{member}` uses `{dep}`, which only {} may use",
                        allowed.join(", ")
                    ));
                }
            }
        }
        if !GUI_HOSTS.contains(&member.as_str()) {
            for gui in GUI_CRATES {
                if member_deps.transitive.contains(*gui) {
                    errors.push(format!(
                        "`{member}` pulls in the GUI crate `{gui}` (only gscore-app and \
                         gscore-gtk may)"
                    ));
                }
            }
        }
    }
    errors
}

/// Names of all workspace members.
fn workspace_members(root: &Path) -> Result<Vec<String>, String> {
    let out = cmd::run_capture(
        &cmd::cargo(),
        &[
            "tree",
            "--workspace",
            "--depth",
            "0",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ],
        root,
    )?;
    let members: BTreeSet<String> = package_names(&out).collect();
    Ok(members.into_iter().collect())
}

/// Normal and build dependencies of `member` on every target platform.
fn crate_deps(root: &Path, member: &str) -> Result<Deps, String> {
    let tree = |depth: Option<&str>| -> Result<BTreeSet<String>, String> {
        let mut args = vec![
            "tree",
            "--package",
            member,
            "--edges",
            "normal,build",
            "--target",
            "all",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ];
        if let Some(depth) = depth {
            args.extend(["--depth", depth]);
        }
        let out = cmd::run_capture(&cmd::cargo(), &args, root)?;
        // The first line is the package itself.
        Ok(package_names(&out).skip(1).collect())
    };
    Ok(Deps {
        direct: tree(Some("1"))?,
        transitive: tree(None)?,
    })
}

/// Package names from `cargo tree --prefix none --format {p}` output
/// (lines like `gscore-model v0.1.0 (/path)`; repeated subtrees end in `(*)`).
fn package_names(output: &str) -> impl Iterator<Item = String> + '_ {
    output
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn graph(edges: &[(&str, &[&str])]) -> (Vec<String>, BTreeMap<String, Deps>) {
        let members = edges.iter().map(|(m, _)| m.to_string()).collect();
        let deps = edges
            .iter()
            .map(|(m, ds)| {
                let set: BTreeSet<String> = ds.iter().map(|d| d.to_string()).collect();
                (
                    m.to_string(),
                    Deps {
                        direct: set.clone(),
                        transitive: set,
                    },
                )
            })
            .collect();
        (members, deps)
    }

    #[test]
    fn accepts_downward_dependencies() {
        let (m, d) = graph(&[
            ("gscore-model", &[]),
            ("gscore-io", &["gscore-model", "zip"]),
            ("gscore-app", &["gscore-io", "egui"]),
            ("xtask", &[]),
        ]);
        assert_eq!(check_graph(&m, &d), Vec::<String>::new());
    }

    #[test]
    fn rejects_same_layer_and_upward_dependencies() {
        let (m, d) = graph(&[
            ("gscore-model", &["gscore-io"]),
            ("gscore-app", &["gscore-cli"]),
        ]);
        assert_eq!(check_graph(&m, &d).len(), 2);
    }

    #[test]
    fn rejects_unregistered_crates_and_restricted_deps() {
        let (m, d) = graph(&[("gscore-new", &[]), ("gscore-play", &["cpal", "egui"])]);
        // unregistered; cpal and egui not allowed in play; egui reached below app
        assert_eq!(check_graph(&m, &d).len(), 4);
    }

    #[test]
    fn parses_cargo_tree_output() {
        let out = "gscore-io v0.1.0 (/x)\nzip v9.0.5 (https://y#z)\n\nserde v1.0.0 (*)\n";
        let names: Vec<String> = package_names(out).collect();
        assert_eq!(names, ["gscore-io", "zip", "serde"]);
    }
}
