//! How far a running audio export (a song or its stems) has got, shared between its worker
//! thread and the notifications, and the way to stop it.

use std::ops::ControlFlow;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use gscore_audio::RenderStep;

/// A whole file in [`AudioProgress`]'s counts.
const WHOLE: u32 = 1_000_000;

/// Shared by the worker (which writes it) and the window (which shows it and may cancel).
#[derive(Debug, Default)]
pub(crate) struct AudioProgress {
    /// How much of each file is rendered, in millionths. Several are rendered at once.
    /// Unset until the files are known.
    files: OnceLock<Vec<AtomicU32>>,
    encoding: AtomicBool,
    cancel: AtomicBool,
}

// The browser build has no audio export.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
impl AudioProgress {
    /// The export writes `files` files, which start now.
    pub(crate) fn start(&self, files: usize) {
        let _ = self
            .files
            .set((0..files).map(|_| AtomicU32::new(0)).collect());
    }

    /// Takes a step of file `file`'s render (from 0); breaks once the export was cancelled.
    pub(crate) fn step(&self, file: usize, step: RenderStep) -> ControlFlow<()> {
        match step {
            RenderStep::Rendering { done, total } => {
                let share = done.min(total) as f64 / total.max(1) as f64;
                self.set(file, (share * f64::from(WHOLE)) as u32);
            }
            RenderStep::Encoding => self.encoding.store(true, Ordering::Relaxed),
        }
        if self.cancelled() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }

    /// File `file` is written.
    pub(crate) fn finish(&self, file: usize) {
        self.set(file, WHOLE);
    }

    fn set(&self, file: usize, share: u32) {
        if let Some(place) = self.files.get().and_then(|files| files.get(file)) {
            place.store(share, Ordering::Relaxed);
        }
    }

    /// Asks the worker to stop at its next step.
    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// The share of the whole export done, over all its files. `None` where it cannot be
    /// told: while the SoundFont loads and while a finished song is encoded.
    pub(crate) fn fraction(&self) -> Option<f32> {
        let files = self.files.get().filter(|files| !files.is_empty())?;
        if self.encoding.load(Ordering::Relaxed) {
            return None;
        }
        let done: f64 = files
            .iter()
            .map(|file| f64::from(file.load(Ordering::Relaxed)))
            .sum();
        Some((done / (f64::from(WHOLE) * files.len() as f64)) as f32)
    }

    /// What the export is doing, in a few words.
    pub(crate) fn detail(&self) -> String {
        let Some(files) = self.files.get() else {
            return "Loading the SoundFont…".to_owned();
        };
        let Some(fraction) = self.fraction() else {
            return "Encoding the file…".to_owned();
        };
        let percent = (fraction * 100.0) as u32;
        if files.len() == 1 {
            return format!("{percent} %");
        }
        let written = files
            .iter()
            .filter(|file| file.load(Ordering::Relaxed) == WHOLE)
            .count();
        format!("{percent} %, {written} of {} files done", files.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_counts_over_all_files_and_a_cancel_stops_the_render() {
        let progress = AudioProgress::default();
        assert_eq!(progress.fraction(), None);
        assert_eq!(progress.detail(), "Loading the SoundFont…");
        progress.start(4);
        let half = RenderStep::Rendering { done: 5, total: 10 };
        progress.finish(2);
        assert_eq!(progress.step(0, half), ControlFlow::Continue(()));
        assert_eq!(progress.fraction(), Some(0.375));
        assert_eq!(progress.detail(), "37 %, 1 of 4 files done");
        assert!(progress.step(0, RenderStep::Encoding).is_continue());
        assert_eq!(progress.fraction(), None);
        progress.cancel();
        assert!(progress.step(0, half).is_break());
    }
}
