//! The plugin host's own log, for finding out what a plugin does on a machine we cannot
//! test on (2026-12-02: Padshop silent and EZdrummer's editor not opening on Windows only).
//! Off unless `GSCORE_PLUGIN_LOG` is set: `1` writes `guitarscore-plugin-host.log` in the
//! system's temporary folder, any other value is the file to write. Every host process
//! appends its lines (with its process id), so the app's and each plugin's go together.
//! Not for the audio thread's every block: callers there log the first blocks only.

use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock, PoisonError};

/// The log file, opened on the first line (`None`: logging is off or it cannot be opened).
fn file() -> Option<&'static Mutex<std::fs::File>> {
    static FILE: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
    FILE.get_or_init(|| {
        let path = path()?;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
            .map(Mutex::new)
    })
    .as_ref()
}

/// Where the log goes, if it is on.
pub fn path() -> Option<PathBuf> {
    let value = std::env::var_os("GSCORE_PLUGIN_LOG")?;
    if value.is_empty() || value == "0" {
        return None;
    }
    Some(if value == "1" {
        std::env::temp_dir().join("guitarscore-plugin-host.log")
    } else {
        PathBuf::from(value)
    })
}

/// Whether lines are written (cheap after the first call).
pub fn enabled() -> bool {
    file().is_some()
}

/// Writes one line: the time, the process, `line`.
pub fn line(line: &str) {
    let Some(file) = file() else {
        return;
    };
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |since| since.as_secs_f64());
    let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
    let _ = writeln!(file, "{seconds:.3} pid {} {line}", std::process::id());
}

/// [`line`] with `format!` arguments, built only while the log is on.
macro_rules! plog {
    ($($arg:tt)*) => {
        if $crate::log::enabled() {
            $crate::log::line(&format!($($arg)*));
        }
    };
}
pub(crate) use plog;
