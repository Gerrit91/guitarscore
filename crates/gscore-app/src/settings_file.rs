//! The settings file (M26), kept by `craft-settings`: `config.toml` in the settings folder.
//!
//! What the store gives over the JSON file it replaces (`docs/craft-libs.md`):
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

/// The old settings file, imported when there is no `config.toml` yet.
#[cfg(not(target_arch = "wasm32"))]
fn legacy_paths(dir: Option<&std::path::Path>) -> Vec<PathBuf> {
    dir.map(|dir| vec![dir.join(gscore_session::LEGACY_SETTINGS_FILE)])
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
/// default and reported, as `config.toml` values are. Not JSON at all: not imported.
fn parse_legacy(inputs: &[LegacyInput<'_>]) -> Result<(Settings, Vec<SectionError>), String> {
    let Some(Ok(Some(bytes))) = inputs.first() else {
        return Err("no old settings file".to_owned());
    };
    let value: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|error| format!("the old settings file is not JSON: {error}"))?;
    let document = toml_document(without_nulls(value))?;
    Ok(craft_settings::document::deserialize_sections::<Settings>(
        &document,
    ))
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
