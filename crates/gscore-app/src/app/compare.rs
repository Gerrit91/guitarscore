//! File › Compare with…: a file chooser, then the chosen song (the old side) against the
//! open tab's song as it is now (the new side, unsaved edits included) in a read-only diff
//! tab. The diff's switch button swaps the sides.

#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;

use super::GuitarScoreApp;

impl GuitarScoreApp {
    /// Whether the open tab holds a song to compare (not a diff or a merge).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // no Compare with in the browser
    pub(super) fn can_compare(&self) -> bool {
        self.tabs
            .get(self.active)
            .is_some_and(|tab| !tab.is_diff() && !tab.is_merge())
    }

    /// File › Compare with…: asks for the song to compare the open song with.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn pick_song_to_compare(&mut self, ctx: &egui::Context) {
        if !self.can_compare() {
            return;
        }
        if let Err(error) = self.tasks.pick_compare_file(ctx) {
            self.notice = Some(error);
        }
    }

    /// Diffs the open tab's song as it is now (new) against the song at `old`, in a new
    /// read-only diff tab (what File › Compare with… does once a file is chosen).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn compare_open_tab_with(&mut self, old: PathBuf, ctx: &egui::Context) {
        if !self.can_compare() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        // With the song's own sound state, as a save would write it.
        let (song, _) = self.song_with_state_checked(tab);
        let mut label = tab
            .document
            .reopen_path()
            .map_or_else(|| tab.display_title(), crate::tasks::file_label);
        if tab.document.is_dirty() {
            label.push_str(" (unsaved)");
        }
        let new = (
            song,
            tab.document.path().to_path_buf(),
            tab.document.format(),
        );
        let labels = (crate::tasks::file_label(&old), label);
        if let Err(error) = self.tasks.compare_with(old, new, labels, ctx) {
            self.notice = Some(error);
        }
    }
}
