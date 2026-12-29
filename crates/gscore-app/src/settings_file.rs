//! The settings file (M26), kept by `craft-settings`: `config.toml` in the settings folder.
//!
//! What the store gives over the JSON file it replaces
//! (`docs/milestones/m26-evaluation-craft-libs.md`):
//! - a value that does not fit is reset alone (and reported); the rest is kept;
//! - a file that is not TOML is moved aside (`config.broken-<time>.toml`), never overwritten,
//!   and `config.toml.bak` holds the version before the last save;
//! - a file written by a newer build opens read-only, so an older build never overwrites it;
//! - keys this build does not know, and comments, survive a save;
//! - two running instances merge their changes (rules in [`merge_rule`]);
//! - `GUITARSCORE_CONFIG_DIR` names another folder, and set but empty keeps the settings in
//!   memory only (tests, and agents driving the app, never touch the user's);
//! - saves are debounced and retried; the app ticks the store every frame.
//!
//! On the first start the old `settings.json` is imported (and left in place, so an older
//! build still finds it), with the same per-value repair.

use std::path::PathBuf;

use craft_settings::document::MergeRule;
use craft_settings::migrate::LegacyInput;
use craft_settings::{LegacyFile, Location, OpenOptions, SectionError};

use crate::settings::Settings;

/// The store that keeps the settings file.
pub type SettingsStore = craft_settings::SettingsStore<Settings>;

impl craft_settings::Settings for Settings {
    const APP_ID: &'static str = gscore_session::APP_ID;
    const SCHEMA_VERSION: u32 = 1;

    fn merge_rule(path: &[&str]) -> MergeRule {
        merge_rule(path)
    }
}

/// How another instance's changes merge with ours when both saved: the recent files as a
/// most-recently-used list, the saved tones and shapes by name (one saved in either
/// instance is kept), the window and the open tabs whole (they are one instance's).
fn merge_rule(path: &[&str]) -> MergeRule {
    match path {
        ["recent_files"] => MergeRule::Recent {
            cap: crate::settings::MAX_RECENT_FILES,
            key: |value| value.as_str().map(str::to_owned),
        },
        // In the order pinned, not the newest first; `sanitize` keeps to the most there may be.
        ["pinned_recent_files"] => MergeRule::Entries {
            key: |value| value.as_str().map(str::to_owned),
        },
        ["recent_commands"] => MergeRule::Recent {
            cap: crate::settings::MAX_RECENT_COMMANDS,
            key: |value| value.as_str().map(str::to_owned),
        },
        ["window"] | ["open_files"] | ["active_file"] => MergeRule::Whole,
        ["string_presets"] => MergeRule::Entries {
            key: |value| {
                let table = value.as_inline_table()?;
                let kind = table
                    .get("kind")
                    .and_then(|kind| kind.as_str())
                    .unwrap_or("");
                let name = table.get("name")?.as_str()?;
                Some(format!("{kind}/{name}"))
            },
        },
        ["bend_presets"] | ["whammy_presets"] => MergeRule::Entries {
            key: |value| {
                let name = value.as_inline_table()?.get("name")?.as_str()?;
                Some(name.to_owned())
            },
        },
        _ => MergeRule::ByKey,
    }
}

/// The old settings file and keymap file, imported when there is no `config.toml` yet.
#[cfg(not(target_arch = "wasm32"))]
fn legacy_paths(dir: Option<&std::path::Path>) -> Vec<PathBuf> {
    dir.map(|dir| {
        vec![
            dir.join(gscore_session::LEGACY_SETTINGS_FILE),
            dir.join(gscore_session::LEGACY_KEYMAP_FILE),
        ]
    })
    .unwrap_or_default()
}

/// The browser kept the settings as JSON under one `localStorage` key.
#[cfg(target_arch = "wasm32")]
fn legacy_paths(_dir: Option<&std::path::Path>) -> Vec<PathBuf> {
    vec![PathBuf::from(gscore_session::LEGACY_WEB_SETTINGS_KEY)]
}

/// Where the store keeps `config.toml`: the rules of `craft-settings` on the desktop; in a
/// browser a key prefix in `localStorage`.
fn location() -> Location {
    if cfg!(target_arch = "wasm32") {
        Location::Dir(PathBuf::from(gscore_session::APP_ID))
    } else {
        Location::Auto
    }
}

/// The options the app opens its settings with.
fn options() -> OpenOptions<Settings> {
    options_at(location(), gscore_session::default_config_dir().as_deref())
}

/// The options for settings at `location`, importing the old file from `legacy_dir`.
fn options_at(location: Location, legacy_dir: Option<&std::path::Path>) -> OpenOptions<Settings> {
    OpenOptions::new(location).legacy(vec![LegacyFile {
        paths: legacy_paths(legacy_dir),
        parse: parse_legacy,
    }])
}

/// Opens the settings: the store, and what to tell the user about it, if anything.
pub fn open() -> (SettingsStore, Option<String>) {
    let (store, report) = SettingsStore::open_with(options());
    (store, report_text(&report))
}

/// A settings store that reads and writes nothing (tests).
pub(crate) fn in_memory() -> SettingsStore {
    SettingsStore::open(Location::Memory).0
}

/// What the user is told about the settings file at startup, if anything.
fn report_text(report: &craft_settings::LoadReport) -> Option<String> {
    let mut lines = Vec::new();
    if let Some(warning) = &report.warning {
        lines.push(warning.clone());
    }
    if let Some(moved) = &report.broken_moved_to {
        lines.push(format!(
            "The settings file was damaged and the defaults are used; it was kept as {}.",
            moved.display()
        ));
    } else if let Some(damaged) = &report.damaged {
        lines.push(format!(
            "The settings file {} is damaged; the defaults are used.",
            damaged.display()
        ));
    }
    if !report.section_errors.is_empty() {
        let keys: Vec<&str> = report
            .section_errors
            .iter()
            .map(|error| error.section.as_str())
            .collect();
        lines.push(format!(
            "Settings that could not be read were reset to their defaults: {}.",
            keys.join(", ")
        ));
    }
    if let Some(why) = &report.read_only {
        lines.push(format!("The settings will not be saved: {why}."));
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Reads the old `settings.json`, value by value: a value that does not fit is reset to its
/// default and reported, as `config.toml` values are. Not JSON at all: not imported. The
/// old shortcuts (a keymap file, the one in the settings folder or the one the settings
/// named, and the shortcut editor's changes) become the `shortcuts` overrides.
fn parse_legacy(inputs: &[LegacyInput<'_>]) -> Result<(Settings, Vec<SectionError>), String> {
    let json = match inputs.first() {
        Some(Ok(Some(bytes))) => Some(
            serde_json::from_slice::<serde_json::Value>(bytes)
                .map_err(|error| format!("the old settings file is not JSON: {error}"))?,
        ),
        _ => None,
    };
    let keymap_file = match inputs.get(1) {
        Some(Ok(Some(bytes))) => Some(String::from_utf8_lossy(bytes).into_owned()),
        _ => None,
    };
    let Some(mut value) = json else {
        let Some(file) = keymap_file else {
            return Err("no old settings file".to_owned());
        };
        // Only a keymap file: the rest are the defaults.
        let mut errors = Vec::new();
        let settings = Settings {
            shortcuts: legacy_shortcuts(Some(&file), &[], &mut errors),
            ..Settings::default()
        };
        return Ok((settings, errors));
    };
    let mut errors = Vec::new();
    // The old shortcut fields are read here, not kept as unknown keys of `config.toml`.
    let (changed, keymap_path) = match value.as_object_mut() {
        Some(object) => (
            object.remove("shortcut_overrides"),
            object.remove("keymap_path"),
        ),
        None => (None, None),
    };
    let changed = old_overrides(changed);
    let mut file = keymap_file;
    if let Some(path) = keymap_path.as_ref().and_then(serde_json::Value::as_str) {
        file = read_keymap_file(std::path::Path::new(path), &mut errors).or(file);
    }
    let document = toml_document(without_nulls(value))?;
    let (mut settings, more) =
        craft_settings::document::deserialize_sections::<Settings>(&document);
    errors.extend(more);
    settings.shortcuts = legacy_shortcuts(file.as_deref(), &changed, &mut errors);
    Ok((settings, errors))
}

/// The shortcut editor's changes in the old settings: `[{ action, keys }]`.
fn old_overrides(value: Option<serde_json::Value>) -> Vec<(String, Vec<String>)> {
    let Some(serde_json::Value::Array(items)) = value else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let action = item.get("action")?.as_str()?.to_owned();
            let keys = item
                .get("keys")?
                .as_array()?
                .iter()
                .filter_map(|key| key.as_str().map(str::to_owned))
                .collect();
            Some((action, keys))
        })
        .collect()
}

/// A keymap file the old settings named (outside the settings folder).
#[cfg(not(target_arch = "wasm32"))]
fn read_keymap_file(path: &std::path::Path, errors: &mut Vec<SectionError>) -> Option<String> {
    match gscore_session::read_legacy_keymap(path) {
        Ok(text) => text,
        Err(message) => {
            errors.push(SectionError {
                section: "shortcuts".to_owned(),
                message,
            });
            None
        }
    }
}

/// A browser has no keymap files.
#[cfg(target_arch = "wasm32")]
fn read_keymap_file(_path: &std::path::Path, _errors: &mut Vec<SectionError>) -> Option<String> {
    None
}

/// The old shortcuts as overrides; what could not be used is reported under `shortcuts`.
fn legacy_shortcuts(
    file: Option<&str>,
    changed: &[(String, Vec<String>)],
    errors: &mut Vec<SectionError>,
) -> gscore_edit::Overrides {
    let (overrides, problems) = gscore_edit::import_legacy(file, changed);
    if !problems.is_empty() {
        errors.push(SectionError {
            section: "shortcuts".to_owned(),
            message: problems.join("; "),
        });
    }
    overrides
}

/// The JSON value as a TOML document (TOML has no null: a null field is left out, which
/// reads as its default, as `None` does).
fn toml_document(value: serde_json::Value) -> Result<craft_settings::DocumentMut, String> {
    toml_edit::ser::to_document(&value)
        .map_err(|error| format!("the old settings file cannot be converted: {error}"))
}

/// `value` with every null object field left out (and nulls in arrays dropped).
fn without_nulls(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .filter(|(_, value)| !value.is_null())
                .map(|(key, value)| (key, without_nulls(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .into_iter()
                .filter(|value| !value.is_null())
                .map(without_nulls)
                .collect(),
        ),
        other => other,
    }
}

#[cfg(test)]
#[path = "settings_file_tests.rs"]
mod tests;
