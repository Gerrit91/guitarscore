//! The cores offline renders may keep busy: all but [`CORES_LEFT`], shared by every render
//! of the process, so several at once (stems, each split into shares) leave the window and
//! playback as much as one does.

use std::num::NonZero;
use std::sync::{Condvar, Mutex, PoisonError};

/// Cores left free, so the window and playback stay smooth meanwhile.
const CORES_LEFT: usize = 2;

/// Turns taken now, and the news that one is given back.
static TAKEN: Mutex<usize> = Mutex::new(0);
static GIVEN_BACK: Condvar = Condvar::new();

/// How many cores renders may keep busy (at least one).
pub(crate) fn spare() -> usize {
    std::thread::available_parallelism()
        .map_or(1, NonZero::get)
        .saturating_sub(CORES_LEFT)
        .max(1)
}

/// A turn on one of the [`spare`] cores. Hold it only while computing: a thread that waits
/// for another one gives it back first, or the two could wait for each other for ever.
#[derive(Debug)]
pub(crate) struct Turn(());

impl Turn {
    /// Waits for a core to be free and takes it.
    pub(crate) fn take() -> Self {
        let spare = spare();
        let taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
        let mut taken = GIVEN_BACK
            .wait_while(taken, |taken| *taken >= spare)
            .unwrap_or_else(PoisonError::into_inner);
        *taken = taken.saturating_add(1);
        Turn(())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut taken = TAKEN.lock().unwrap_or_else(PoisonError::into_inner);
        *taken = taken.saturating_sub(1);
        GIVEN_BACK.notify_one();
    }
}
