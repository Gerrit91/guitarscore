//! The browser build's stand-in for the sync strip (M27): it decodes no recordings yet
//! (M27 step 4), so the grid's master row shows none and no waveform place is clicked.

use super::GuitarScoreApp;

/// A linked recording in the master row: never one in the browser.
pub(super) enum MasterWave {}

impl GuitarScoreApp {
    /// The exact place last clicked on the waveform: none without a strip.
    pub(super) fn clicked_tick(&self) -> Option<u64> {
        None
    }

    /// What the grid's master row shows of a linked recording: nothing yet.
    pub(super) fn master_wave(&mut self) -> Option<MasterWave> {
        None
    }
}
