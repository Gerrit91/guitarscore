//! User settings files: where they live and how they are read. The app's settings file
//! (`config.toml`) is kept by `craft-settings` in the app; the folder is decided here by the
//! same rules, so the control file sits beside it. A broken file never stops
//! the app: it falls back to the built-in settings and says why.

use std::path::{Path, PathBuf};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// The app's id: its folder in the platform's config directory, and the
/// `GUITARSCORE_CONFIG_DIR` variable's name.
pub const APP_ID: &str = "guitarscore";
/// The keymap file before M26 (shortcuts are in the settings since): imported once.
pub const LEGACY_KEYMAP_FILE: &str = "keymap.txt";
/// The settings file, kept by `craft-settings` (M26).
pub const SETTINGS_FILE: &str = "config.toml";
/// The settings file before `config.toml` (M26): imported once, then left alone.
pub const LEGACY_SETTINGS_FILE: &str = "settings.json";
/// The browser's settings before `config.toml`: a `localStorage` key holding JSON.
pub const LEGACY_WEB_SETTINGS_KEY: &str = "guitarscore.settings";
/// The file a running app with `--control` publishes, so tools find its port and token.
pub const CONTROL_FILE: &str = "control.json";
/// Keymap files larger than this are refused (a keymap is a few hundred bytes).
const MAX_KEYMAP_BYTES: u64 = 256 * 1024;
/// Settings files larger than this are refused.
const MAX_SETTINGS_BYTES: u64 = 1024 * 1024;

/// The per-user settings directory, by `craft-settings`' rules, in order:
///
/// 1. `GUITARSCORE_CONFIG_DIR`: that folder; set but empty: `None` (isolated: nothing is
///    read or written, for tests and agents);
/// 2. a `portable` file next to the executable: `config/` beside it;
/// 3. the platform's folder: `$XDG_CONFIG_HOME/guitarscore` (default
///    `~/.config/guitarscore`), `~/Library/Application Support/guitarscore`,
///    `%APPDATA%\guitarscore`.
pub fn default_config_dir() -> Option<PathBuf> {
    use craft_settings::{Location, Portable, Probe, paths};
    paths::resolve(
        APP_ID,
        &Portable::DEFAULT,
        &Location::Auto,
        &Probe::default(),
    )
    .dir
}

/// Reads a keymap file from before M26, for the one import into the settings: `None` when
/// there is none, an error when it cannot be read or is too large for a keymap.
pub fn read_legacy_keymap(path: &Path) -> Result<Option<String>, String> {
    let size = match std::fs::metadata(path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };
    if size > MAX_KEYMAP_BYTES {
        return Err(format!(
            "{} is too large for a keymap ({size} bytes)",
            path.display()
        ));
    }
    std::fs::read_to_string(path)
        .map(Some)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))
}

/// Where a running app publishes its control channel (M26): next to the settings, so
/// `gscore-cli mcp` finds it without arguments. Written only with `--control`.
pub fn default_control_path() -> Option<PathBuf> {
    default_config_dir().map(|dir| dir.join(CONTROL_FILE))
}

/// A JSON settings file that was read, with the default value if it could not be used.
#[derive(Debug, Clone)]
pub struct LoadedJson<T> {
    /// The file's value, or `T::default()`.
    pub value: T,
    /// The file that was read, if it exists.
    pub path: Option<PathBuf>,
    /// Why the file was not used, for the user.
    pub problem: Option<String>,
}

/// Reads a JSON settings file. A missing file means the defaults without a problem; an
/// unreadable, oversized or invalid one also means the defaults, with the problem described.
/// A broken settings file never stops the app.
pub fn load_json<T: DeserializeOwned + Default>(path: &Path) -> LoadedJson<T> {
    let fallback = |problem: String| LoadedJson {
        value: T::default(),
        path: Some(path.to_path_buf()),
        problem: Some(problem),
    };
    let size = match std::fs::metadata(path) {
        Ok(metadata) => metadata.len(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return LoadedJson {
                value: T::default(),
                path: None,
                problem: None,
            };
        }
        Err(error) => return fallback(format!("cannot read {}: {error}", path.display())),
    };
    if size > MAX_SETTINGS_BYTES {
        return fallback(format!(
            "{} is too large for a settings file ({size} bytes)",
            path.display()
        ));
    }
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) => return fallback(format!("cannot read {}: {error}", path.display())),
    };
    match serde_json::from_slice(&bytes) {
        Ok(value) => LoadedJson {
            value,
            path: Some(path.to_path_buf()),
            problem: None,
        },
        Err(error) => fallback(format!(
            "{} is not a valid settings file, using the defaults: {error}",
            path.display()
        )),
    }
}

/// Writes a JSON settings file through a temporary file and a rename, creating the folder.
/// The file is either the old one or the new one, never half written.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_vec_pretty(value)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let temporary = path.with_extension("json.tmp");
        let mut file = std::fs::File::create(&temporary)?;
        use std::io::Write as _;
        file.write_all(&text)?;
        file.sync_all()?;
        drop(file);
        // Windows cannot rename over an existing file; removing first is fine for settings.
        if std::fs::rename(&temporary, path).is_err() {
            let _ = std::fs::remove_file(path);
            std::fs::rename(&temporary, path)?;
        }
        Ok(())
    };
    write().map_err(|e| format!("cannot write {}: {e}", path.display()))
}
