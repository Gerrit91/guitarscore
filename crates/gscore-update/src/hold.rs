//! Which window is busy with a copy's update: a locked file beside the journal, so a second
//! window neither removes an update that waits for its restart nor takes a new version that
//! is just proving itself for one that failed.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::error::{Error, Result};

/// How long the last window may take to let go after it closed (on Windows a process still
/// has its locks for a moment after its pipes are gone).
const HANDOVER: Duration = Duration::from_secs(5);

/// The update of one copy is this process's until the last clone is dropped. The system
/// lets go of it when the process ends, however it ends.
#[derive(Debug, Clone, Default)]
pub struct Hold(Option<Arc<Held>>);

#[derive(Debug)]
struct Held {
    path: PathBuf,
    /// Locked as long as it is open.
    _file: File,
}

impl Drop for Held {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

impl PartialEq for Hold {
    fn eq(&self, other: &Self) -> bool {
        let path = |hold: &Hold| hold.0.as_ref().map(|held| held.path.clone());
        path(self) == path(other)
    }
}

impl Eq for Hold {}

impl Hold {
    /// Takes the update `journal_path` is about, or `None` while another window has it. In
    /// a folder that cannot lock files nothing is held and the update goes on without.
    pub(crate) fn take(journal_path: &Path) -> Option<Self> {
        let path = journal_path.with_extension("lock");
        let Ok(file) = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
        else {
            return Some(Hold::default());
        };
        match file.try_lock() {
            Ok(()) => Some(Hold(Some(Arc::new(Held { path, _file: file })))),
            Err(TryLockError::WouldBlock) => None,
            Err(TryLockError::Error(_)) => {
                let _ = std::fs::remove_file(&path);
                Some(Hold::default())
            }
        }
    }

    /// [`Hold::take`] for the process that goes on after the last one closed.
    pub(crate) fn take_over(journal_path: &Path) -> Result<Self> {
        let started = Instant::now();
        loop {
            if let Some(hold) = Hold::take(journal_path) {
                return Ok(hold);
            }
            if started.elapsed() >= HANDOVER {
                return Err(busy());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Said when another window has the update.
pub(crate) fn busy() -> Error {
    Error::Journal("another GuitarScore window is busy with an update".to_owned())
}
