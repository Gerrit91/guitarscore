//! The app's log writer: craft-platform's filter, formatting and rotation, with a smaller
//! per-file cap than its 16 MiB default. A long-running session rotates the file itself when
//! it reaches [`MAX_FILE_BYTES`], so the folder (this file plus the two older runs) stays
//! around 12 MiB.
//!
//! Native only: the browser has no log file. The writer is deliberately small and never
//! panics, like the crash-report hook.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use craft_platform::logs::{
    Filter, LogFile, LogNames, MAX_PENDING, format_line, rotate, timestamp,
};
use web_time::SystemTime;

/// Each `gscore.log` stops at this size.
const MAX_FILE_BYTES: u64 = 4 * 1024 * 1024;

/// The installed app log.
pub struct Log {
    names: LogNames,
    filter: Filter,
    stderr: bool,
    /// Bytes one file may hold before the writer rotates it.
    max_bytes: u64,
    /// The thread that installed the logger, shown as `main` (Rust does not name it).
    main: std::thread::ThreadId,
    state: Mutex<State>,
}

/// What the writer holds between records.
struct State {
    /// The log folder once it is known; `None` keeps records in `pending` (or drops them).
    dir: Option<PathBuf>,
    /// The open file and the owner lock that keeps another instance from rotating it away.
    file: Option<LogFile>,
    /// Bytes written to `file`.
    written: u64,
    /// Records logged before the folder was attached.
    pending: Vec<String>,
}

/// Installs the app logger and returns it, or `None` when another logger was installed first.
pub fn install() -> Option<&'static Log> {
    static LOG: OnceLock<Log> = OnceLock::new();
    let names = LogNames::new("gscore");
    let spec = std::env::var("RUST_LOG")
        .ok()
        .filter(|spec| !spec.trim().is_empty());
    let filter = Filter::parse(spec.as_deref().unwrap_or(&names.default_filter()));
    let max_level = filter.max();
    let log = LOG.get_or_init(|| Log {
        names,
        filter,
        stderr: true,
        max_bytes: MAX_FILE_BYTES,
        main: std::thread::current().id(),
        state: Mutex::new(State {
            dir: None,
            file: None,
            written: 0,
            pending: Vec::new(),
        }),
    });
    log::set_logger(log).ok()?;
    log::set_max_level(max_level);
    Some(log)
}

impl Log {
    /// Rotates the logs in `dir` and sends records to the fresh file; returns its path.
    pub fn attach_dir(&self, dir: &Path) -> Result<PathBuf, String> {
        let file =
            rotate(dir, self.names).map_err(|error| format!("{}: {error}", dir.display()))?;
        let path = file.path.clone();
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.dir = Some(dir.to_path_buf());
        state.file = Some(file);
        state.written = 0;
        let pending = std::mem::take(&mut state.pending);
        for line in pending {
            self.write_locked(&mut state, &line);
        }
        Ok(path)
    }

    /// No log file this run: records stay on standard error only.
    pub fn stderr_only(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.dir = None;
        state.file = None;
        state.written = 0;
        state.pending.clear();
    }

    /// Writes one formatted line, rotating first when the current file is full.
    fn write_locked(&self, state: &mut State, line: &str) {
        let Some(dir) = state.dir.clone() else {
            if state.pending.len() < MAX_PENDING {
                state.pending.push(line.to_owned());
            }
            return;
        };
        if state.file.is_none() {
            match rotate(&dir, self.names) {
                Ok(file) => {
                    state.file = Some(file);
                    state.written = 0;
                }
                Err(_) => return,
            }
        }
        let len = u64::try_from(line.len()).unwrap_or(u64::MAX);
        if state.written > 0 && state.written.saturating_add(len) > self.max_bytes {
            // Release this run's file and owner lock first: `rotate` would otherwise take
            // our own held lock for another instance and write an instance log instead.
            state.file = None;
            state.written = 0;
            match rotate(&dir, self.names) {
                Ok(file) => {
                    state.file = Some(file);
                }
                Err(_) => return,
            }
        }
        let Some(file) = &mut state.file else {
            return;
        };
        if file.file.write_all(line.as_bytes()).is_ok() {
            state.written = state.written.saturating_add(len);
        } else {
            // A full disk (or a removed folder) must not take the app down: try a fresh
            // file on the next record.
            state.file = None;
        }
    }
}

impl std::fmt::Debug for Log {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Log")
            .field("max_bytes", &self.max_bytes)
            .finish_non_exhaustive()
    }
}

impl log::Log for Log {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        metadata.level() <= self.filter.level_for(metadata.target())
    }

    fn log(&self, record: &log::Record<'_>) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let thread = std::thread::current();
        // Rust does not name the main thread; a thread spawned without a name has none to
        // show either. The main one is `main`, the others their names or ids, so the old
        // `?` (the same for every unnamed thread) is gone.
        let name = if thread.id() == self.main {
            "main".to_owned()
        } else {
            thread
                .name()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("{:?}", thread.id()))
        };
        let line = format_line(
            &timestamp(SystemTime::now()),
            record.level(),
            &name,
            record.target(),
            &record.args().to_string(),
        );
        if self.stderr {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        self.write_locked(&mut state, &line);
    }

    fn flush(&self) {}
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn test_log(max_bytes: u64) -> Log {
        Log {
            names: LogNames::new("gscore"),
            filter: Filter::parse("debug"),
            stderr: false,
            max_bytes,
            main: std::thread::current().id(),
            state: Mutex::new(State {
                dir: None,
                file: None,
                written: 0,
                pending: Vec::new(),
            }),
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gscore-logging-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn log_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
            .filter(|name| name.starts_with("gscore") && name.ends_with(".log"))
            .collect();
        names.sort();
        names
    }

    #[test]
    fn the_file_rotates_at_the_cap_and_keeps_two_older_runs() {
        let dir = temp_dir("rotate");
        let log = test_log(40);
        log.attach_dir(&dir).unwrap();
        let mut state = log.state.lock().unwrap();
        for _ in 0..10 {
            log.write_locked(&mut state, "0123456789\n");
        }
        drop(state);
        let names = log_names(&dir);
        assert!(names.len() <= 3, "{names:?}");
        assert!(!names.iter().any(|name| name.contains(".3.")), "{names:?}");
        let current = std::fs::metadata(dir.join("gscore.log")).unwrap().len();
        assert!(current <= 40, "{current} bytes");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn records_written_before_the_folder_is_known_go_into_the_first_file() {
        let dir = temp_dir("pending");
        let log = test_log(4096);
        let mut state = log.state.lock().unwrap();
        log.write_locked(&mut state, "before the file\n");
        assert_eq!(state.pending.len(), 1);
        drop(state);
        log.attach_dir(&dir).unwrap();
        let text = std::fs::read_to_string(dir.join("gscore.log")).unwrap();
        assert!(text.contains("before the file"), "{text:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}
