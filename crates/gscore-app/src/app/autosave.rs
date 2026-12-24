//! Auto save (opt-in, Settings › Editor): a song with a `.gp` file is saved once it has
//! had unsaved changes for the chosen number of minutes, as Save does. Auto save never
//! asks: a song a save would ask about (changed by another program, details Guitar Pro 7
//! cannot store) is skipped and the user told; a song without a `.gp` file is left to the
//! crash recovery.

// The browser saves by downloading: auto save is the desktop's only.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::collections::HashMap;

use super::GuitarScoreApp;
use super::tab::TabId;

/// The fewest and most minutes auto save can wait.
pub(crate) const MINUTES: std::ops::RangeInclusive<u32> = 1..=120;

/// Auto save's memory between frames.
#[derive(Debug, Default)]
pub(super) struct AutoSave {
    /// When (egui time, seconds) each tab last started having unsaved changes, or was last
    /// tried.
    since: HashMap<TabId, f64>,
    /// The save running now was started by auto save, for this tab: its questions are not
    /// asked.
    pub(super) saving: Option<TabId>,
}

impl GuitarScoreApp {
    /// Saves the songs that are due, once a frame; `now` is egui's time in seconds.
    pub(super) fn auto_save(&mut self, now: f64, ctx: &egui::Context) {
        if !self.settings.save_automatically {
            self.auto_saving.since.clear();
            return;
        }
        let wait = f64::from(
            self.settings
                .save_automatically_minutes
                .clamp(*MINUTES.start(), *MINUTES.end()),
        ) * 60.0;
        // The clock of each song with unsaved changes; a saved or closed one is forgotten.
        let dirty: Vec<TabId> = self
            .tabs
            .iter()
            // A merge is saved by the person once its conflicts are resolved, never on a
            // timer.
            .filter(|tab| {
                tab.document.is_dirty()
                    && !tab.document.is_merge_result()
                    && !tab.document.is_merge_edit()
            })
            .map(|tab| tab.id)
            .collect();
        self.auto_saving.since.retain(|id, _| dirty.contains(id));
        for id in &dirty {
            let _ = self.auto_saving.since.entry(*id).or_insert(now);
        }
        // The next song due wakes the app then, also with nothing else to draw.
        if let Some(first) = self.auto_saving.since.values().copied().reduce(f64::min) {
            let left = (first + wait - now).max(1.0);
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        // One save at a time, and never under a question or a file dialog.
        if self.save_close.saving_tab().is_some()
            || self.dialog.is_some()
            || self.tasks.dialog_open()
        {
            return;
        }
        let due = dirty.iter().copied().find(|id| {
            self.auto_saving
                .since
                .get(id)
                .is_some_and(|since| now - since >= wait)
        });
        let Some(id) = due else {
            return;
        };
        // Tried now, saved or not: a skipped song is tried again after another wait.
        let _ = self.auto_saving.since.insert(id, now);
        let Some(tab) = self.tab_index(id).and_then(|index| self.tabs.get(index)) else {
            return;
        };
        // A song with a real `.gp` file only (a new or shared song's path is only a name).
        if !tab.document.saves_in_place() || tab.document.reopen_path().is_none() {
            return;
        }
        let path = tab.document.path().to_path_buf();
        #[cfg(not(target_arch = "wasm32"))]
        if tab
            .disk
            .is_some_and(|stamp| crate::tasks::changed_on_disk(&path, stamp))
        {
            self.notice = Some(format!(
                "Not saved automatically: another program changed {} since it was opened. \
                 Save asks what to do.",
                file_name(&path)
            ));
            return;
        }
        if self.save_close.begin(id, None) {
            self.auto_saving.saving = Some(id);
            self.start_save(path, false, ctx);
        }
    }

    /// An automatic save would ask (`why`): it is called off and the user told instead.
    pub(super) fn auto_save_skipped(&mut self, why: &str) {
        let name = self
            .auto_saving
            .saving
            .take()
            .and_then(|id| self.tab_index(id))
            .and_then(|index| self.tabs.get(index))
            .map(|tab| file_name(tab.document.path()))
            .unwrap_or_default();
        self.notice = Some(format!(
            "Not saved automatically: {name} {why}. Save asks what to do."
        ));
        self.abandon_save();
    }
}

/// The file name of `path`, for a message.
fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::document::Document;

    /// An app with one song in `dir/song.gp` (written), and one new song without a file;
    /// both with an unsaved edit, auto save on after `minutes`.
    fn app_with_songs(dir: &std::path::Path, minutes: u32) -> (GuitarScoreApp, PathBuf) {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join("song.gp");
        std::fs::write(&path, b"as opened").unwrap();
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            gscore_edit::Keymap::default(),
            None,
            crate::settings::Settings::default(),
            None,
        );
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).unwrap();
        app.push_tab(Document::new(
            path.clone(),
            song.clone(),
            gscore_session::FileFormat::Gp,
        ));
        app.tabs.last_mut().unwrap().disk = crate::tasks::DiskStamp::at(&path);
        app.push_tab(Document::unsaved(
            PathBuf::from("Untitled.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        for tab in &mut app.tabs {
            tab.document
                .editor_mut()
                .perform(gscore_edit::Action::Digit(5), 0)
                .unwrap();
        }
        app.settings.save_automatically = true;
        app.settings.save_automatically_minutes = minutes;
        (app, path)
    }

    fn finish(app: &mut GuitarScoreApp, ctx: &egui::Context) {
        while app.tasks.busy() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            app.handle_events(ctx);
        }
    }

    #[test]
    fn a_song_with_a_file_is_saved_once_its_changes_are_old_enough() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("gscore-autosave-{}", std::process::id()));
        let (mut app, path) = app_with_songs(&dir, 2);
        // The clocks start at the first frame that sees the changes.
        app.auto_save(1000.0, &ctx);
        app.auto_save(1000.0 + 119.0, &ctx);
        assert!(!app.tasks.busy(), "not yet");
        app.auto_save(1000.0 + 120.0, &ctx);
        assert!(app.tasks.busy(), "due after two minutes");
        finish(&mut app, &ctx);
        assert!(app.dialog.is_none());
        assert!(!app.tabs[0].document.is_dirty(), "saved");
        assert_ne!(std::fs::read(&path).unwrap(), b"as opened");
        assert!(
            app.status
                .as_deref()
                .is_some_and(|s| s.ends_with("automatically"))
        );
        // The new song has no file: it waits for Save, without a question.
        app.auto_save(2000.0, &ctx);
        assert!(!app.tasks.busy());
        assert!(app.dialog.is_none());
        assert!(app.tabs[1].document.is_dirty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_song_another_program_changed_is_skipped_with_a_message() {
        let ctx = egui::Context::default();
        let dir =
            std::env::temp_dir().join(format!("gscore-autosave-changed-{}", std::process::id()));
        let (mut app, path) = app_with_songs(&dir, 1);
        std::fs::write(&path, b"changed elsewhere, longer").unwrap();
        app.auto_save(0.0, &ctx);
        app.auto_save(60.0, &ctx);
        assert!(!app.tasks.busy());
        assert!(app.dialog.is_none(), "auto save never asks");
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.contains("another program"))
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"changed elsewhere, longer");
        // Tried again only after another wait.
        app.notice = None;
        app.auto_save(61.0, &ctx);
        assert!(app.notice.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn off_by_default_nothing_is_saved() {
        let ctx = egui::Context::default();
        let dir = std::env::temp_dir().join(format!("gscore-autosave-off-{}", std::process::id()));
        let (mut app, path) = app_with_songs(&dir, 1);
        app.settings.save_automatically = crate::settings::Settings::default().save_automatically;
        app.auto_save(0.0, &ctx);
        app.auto_save(10_000.0, &ctx);
        assert!(!app.tasks.busy());
        assert_eq!(std::fs::read(&path).unwrap(), b"as opened");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
