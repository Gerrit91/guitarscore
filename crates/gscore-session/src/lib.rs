//! The open document and everything that keeps the user's work safe on disk: opening files,
//! crash reports (a panic hook that logs diagnostics to a file), safe saving, the user's
//! settings files, and the recovery journal with crash recovery (AGENTS.md
//! "Never lose work").

// The files and locks are dropped on purpose before a rename or a removal (Windows will
// not rename or delete an open file). In the browser `std::fs::File` is a stub without a
// destructor, so there clippy sees the drops as doing nothing.
#![cfg_attr(target_arch = "wasm32", allow(clippy::drop_non_drop))]

mod batch;
mod config;
mod crash_report;
mod export;
mod open;
mod recovery;
mod save;
mod sound_list;
#[cfg(target_arch = "wasm32")]
mod web;

pub use batch::{
    BatchError, BatchOptions, BatchOutcome, BatchSummary, Conversion, ConvertError,
    READ_EXTENSIONS, convert_all, convert_file, run_batch,
};
pub use config::{
    APP_ID, CONTROL_FILE, LEGACY_KEYMAP_FILE, LEGACY_SETTINGS_FILE, LEGACY_WEB_SETTINGS_KEY,
    LoadedJson, SETTINGS_FILE, default_config_dir, default_control_path, load_json,
    read_legacy_keymap, save_json,
};
pub use crash_report::{default_crash_dir, default_log_dir, install_panic_hook};
pub use export::{ExportReport, export, export_bytes};
pub use gscore_io::FileFormat;
pub use open::{
    OpenError, open, open_bytes, open_with_bytes, open_with_progress, read_with_progress,
};
pub use recovery::{
    FoundSession, Journal, Recovered, RecoveryOptions, SNAPSHOT_EVERY, SNAPSHOT_INTERVAL,
    default_recovery_dir, discard, find_sessions, recover, recover_with,
};
pub use save::{
    Backup, SAVE_FORMATS, SaveError, SaveOptions, SaveReport, backup_path, save, save_bytes,
    save_with_backup,
};
pub use sound_list::with_sound_settings;
#[cfg(target_arch = "wasm32")]
pub use web::{WebKey, load_web_json, save_web_json};
