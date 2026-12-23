//! How far a running audio export (a song or its stems) has got, shared between its worker
//! thread and the notifications, and the way to stop it.

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use gscore_audio::RenderStep;

/// Shared by the worker (which writes it) and the window (which shows it and may cancel).
#[derive(Debug, Default)]
pub(crate) struct AudioProgress {
    /// The file being written, counted from 0, and how many there are (0: not known yet).
    file: AtomicUsize,
    files: AtomicUsize,
    /// Frames of this file rendered so far, and in all.
    done: AtomicU64,
    total: AtomicU64,
    encoding: AtomicBool,
    cancel: AtomicBool,
}

// The browser build has no audio export.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
impl AudioProgress {
    /// File `file` (from 0) of `files` starts.
    pub(crate) fn start_file(&self, file: usize, files: usize) {
        self.file.store(file, Ordering::Relaxed);
        self.done.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.encoding.store(false, Ordering::Relaxed);
        self.files.store(files, Ordering::Relaxed);
    }

    /// Takes the render's step; breaks once the export was cancelled.
    pub(crate) fn step(&self, step: RenderStep) -> ControlFlow<()> {
        match step {
            RenderStep::Rendering { done, total } => {
                self.done.store(done, Ordering::Relaxed);
                self.total.store(total, Ordering::Relaxed);
            }
            RenderStep::Encoding => self.encoding.store(true, Ordering::Relaxed),
        }
        if self.cancelled() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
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
        let files = self.files.load(Ordering::Relaxed);
        if files == 0 || self.encoding.load(Ordering::Relaxed) {
            return None;
        }
        let total = self.total.load(Ordering::Relaxed).max(1);
        let done = self.done.load(Ordering::Relaxed).min(total);
        let file = self.file.load(Ordering::Relaxed) as f64;
        Some(((file + done as f64 / total as f64) / files as f64) as f32)
    }

    /// What the export is doing, in a few words.
    pub(crate) fn detail(&self) -> String {
        let files = self.files.load(Ordering::Relaxed);
        if files == 0 {
            return "Loading the SoundFont…".to_owned();
        }
        let Some(fraction) = self.fraction() else {
            return "Encoding the file…".to_owned();
        };
        let percent = (fraction * 100.0) as u32;
        if files == 1 {
            format!("{percent} %")
        } else {
            let file = self.file.load(Ordering::Relaxed).saturating_add(1);
            format!("{percent} %, file {file} of {files}")
        }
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
        progress.start_file(1, 4);
        let half = RenderStep::Rendering { done: 5, total: 10 };
        assert_eq!(progress.step(half), ControlFlow::Continue(()));
        assert_eq!(progress.fraction(), Some(0.375));
        assert_eq!(progress.detail(), "37 %, file 2 of 4");
        assert!(progress.step(RenderStep::Encoding).is_continue());
        assert_eq!(progress.fraction(), None);
        progress.cancel();
        assert!(progress.step(half).is_break());
    }
}
