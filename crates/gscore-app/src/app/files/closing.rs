//! Apply save and close actions to tabs and the platform window.

use super::{Dialog, Document, GuitarScoreApp, Tab, TabId, Then};
use crate::app::save_close::Step;
use crate::settings::FilePosition;

fn dirty_tabs(tabs: &[Tab]) -> impl Iterator<Item = TabId> + Clone {
    tabs.iter()
        .filter(|tab| tab.document.is_dirty())
        .map(|tab| tab.id)
}

impl GuitarScoreApp {
    /// Keeps the window open when the window manager asks to close it with unsaved changes,
    /// and asks about each changed tab in turn before letting it close.
    pub(in crate::app) fn handle_close_request(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.request_close(ctx);
        }
    }

    /// Asks about every changed tab in turn, then closes the window. The window manager's
    /// close request, the app's own close button and Quit all come through here: a
    /// `ViewportCommand::Close` closes the window at once, so it must never come before
    /// these questions.
    pub(in crate::app) fn request_close(&mut self, ctx: &egui::Context) {
        if self.save_close.may_close() {
            return;
        }
        self.end_merge_edits();
        let requested = ctx.input(|i| i.viewport().close_requested());
        let first = dirty_tabs(&self.tabs).next();
        log::info!(target: "gscore_app::close", "asked to close ({}), unsaved changes: {}",
            if requested { "the window manager" } else { "the app" }, first.is_some());
        let step = self.save_close.request_window(first, self.dialog.is_some());
        if requested && step != Step::CloseWindow {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.save_close.saving_tab().is_some() {
            self.report_close_during_save();
        }
        let asking = matches!(step, Step::Ask(_));
        self.apply_step(step, ctx);
        if asking {
            // Asked while minimized or hidden: show the window, so the question is seen.
            if ctx.input(|i| i.viewport().minimized == Some(true)) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
        }
    }

    /// Closes the window for good (unsaved changes were asked about). On macOS the app
    /// ends through `NSApplication terminate:` (`craft-quit`) after the exit work: an eframe
    /// window closed there while AppKit's run loop still runs can crash the app (the Touch
    /// Bar observer of the dropped view). Elsewhere the window closes and `on_exit` follows.
    fn close_window(&mut self, ctx: &egui::Context) {
        // An update that waited for the unsaved-change questions goes in now. A failure
        // keeps the window open, with what happened.
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(error) = self.launch_update_if_pending() {
            self.notice = Some(format!("The update could not be installed: {error}"));
            return;
        }
        self.save_close.approve();
        #[cfg(target_os = "macos")]
        {
            self.shutdown();
            if craft_quit::quit() {
                return;
            }
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Makes `document` the active tab.
    pub(in crate::app) fn push_tab(&mut self, document: Document) {
        self.playback.song_changed();
        // Start loading the synthesizer's SoundFont now, not on the first note: it takes
        // seconds, and it does so on its own thread.
        self.playback.preload_synth();
        // The empty workspace's preview page is no longer needed.
        self.recent.forget_preview();
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.wrapping_add(1);
        self.tabs.push(Tab::new(id, document));
        self.active = self.tabs.len() - 1;
    }

    fn report_close_during_save(&mut self) {
        self.status = Some("A save is in progress. Try closing again when it finishes.".to_owned());
    }

    /// Closes `index`, asking first if it has unsaved changes.
    pub(crate) fn close_tab(&mut self, index: usize) {
        self.end_merge_edits();
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        if self.save_close.saving_tab() == Some(tab.id) {
            self.report_close_during_save();
        } else if tab.document.is_dirty() {
            if self.dialog.is_none() {
                self.dialog = Some(Dialog::Unsaved(tab.id));
            }
        } else {
            self.remove_tab(index);
        }
    }

    /// Removes `index` (its changes were saved or discarded). The active tab follows the
    /// one that closed; closing the last tab leaves an empty workspace.
    pub(super) fn remove_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        self.take_tab_out(index);
        // At once, not only at a normal exit: a program that is stopped must not bring a
        // closed tab back at the next start.
        self.save_settings();
    }

    fn take_tab_out(&mut self, index: usize) {
        let was_active = index == self.active;
        // Where the tab was stays remembered for the next time the file opens.
        let remembered = self.tabs.get(index).and_then(|tab| {
            tab.document
                .reopen_path()
                .map(|path| FilePosition::of_tab(path, tab))
        });
        if let Some(position) = remembered {
            self.settings.remember_position(position);
        }
        let tab = self.tabs.remove(index);
        tab.document.close(false);
        if self.tabs.is_empty() {
            self.active = 0;
            self.playback.song_changed();
            return;
        }
        if index < self.active {
            self.active = self.active.saturating_sub(1);
        } else if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        if was_active {
            self.playback.song_changed();
            self.playback.preload_synth();
        }
    }

    /// A successful write only covers the edits present when it started.
    pub(super) fn continue_after_save(&mut self, ctx: &egui::Context) {
        let step = self.save_close.saved(dirty_tabs(&self.tabs));
        self.apply_step(step, ctx);
    }

    pub(super) fn discard_changes(&mut self, id: TabId, ctx: &egui::Context) {
        let step = self.save_close.discard(id, dirty_tabs(&self.tabs));
        self.apply_step(step, ctx);
    }

    fn apply_step(&mut self, step: Step, ctx: &egui::Context) {
        match step {
            Step::Wait => {}
            Step::Ask(id) => self.dialog = Some(Dialog::Unsaved(id)),
            Step::SaveNext => self.save_next(ctx),
            Step::CloseWindow => self.close_window(ctx),
            Step::Remove(id) => {
                if let Some(index) = self.tab_index(id) {
                    self.remove_tab(index);
                    self.close_next();
                }
            }
        }
    }

    /// The ids of the tabs with unsaved changes, in tab order.
    pub(super) fn dirty_tab_ids(&self) -> Vec<TabId> {
        dirty_tabs(&self.tabs).collect()
    }

    /// Saves every tab with unsaved changes, one at a time (asking for a file for a new
    /// song); stops at the first question or failure.
    pub(in crate::app) fn save_all(&mut self, ctx: &egui::Context) {
        if self.save_close.saving_tab().is_some() {
            self.status =
                Some("Another save is still running; try again when it is done".to_owned());
            return;
        }
        self.end_merge_edits();
        self.save_close.pending_saves = self.dirty_tab_ids();
        self.save_next(ctx);
    }

    /// Saves the next dirty tab of Save All, if any.
    fn save_next(&mut self, ctx: &egui::Context) {
        while let Some(id) = self.save_close.pending_saves.first().copied() {
            self.save_close.pending_saves.remove(0);
            let Some(tab) = self.tab_index(id).and_then(|index| self.tabs.get(index)) else {
                continue;
            };
            if !tab.document.is_dirty() {
                continue;
            }
            self.save_tab(id, Some(Then::SaveNext), ctx);
            return;
        }
    }

    /// Closes every tab except `id`, asking about each dirty one in turn.
    pub(in crate::app) fn close_others(&mut self, id: TabId, _ctx: &egui::Context) {
        let ids = self
            .tabs
            .iter()
            .filter(|tab| tab.id != id)
            .map(|tab| tab.id)
            .collect();
        self.begin_close_batch(ids);
    }

    /// Closes the tabs after `id`, asking about each dirty one in turn.
    pub(in crate::app) fn close_right(&mut self, id: TabId, _ctx: &egui::Context) {
        let Some(index) = self.tab_index(id) else {
            return;
        };
        let ids = self
            .tabs
            .iter()
            .skip(index.saturating_add(1))
            .map(|tab| tab.id)
            .collect();
        self.begin_close_batch(ids);
    }

    /// Closes every tab, asking about each dirty one in turn.
    pub(in crate::app) fn close_all(&mut self, _ctx: &egui::Context) {
        self.begin_close_batch(self.tabs.iter().map(|tab| tab.id).collect());
    }

    fn begin_close_batch(&mut self, ids: Vec<TabId>) {
        // Never replace a queue whose answer or save is still outstanding.
        if self.save_close.saving_tab().is_some() {
            self.report_close_during_save();
            return;
        }
        if self.dialog.is_some() {
            return;
        }
        self.save_close.pending_close = ids;
        self.close_next();
    }

    /// Closes the next tab of a multi-tab close, asking first when it is dirty.
    fn close_next(&mut self) {
        self.end_merge_edits();
        while let Some(id) = self.save_close.pending_close.first().copied() {
            self.save_close.pending_close.remove(0);
            let Some(index) = self.tab_index(id) else {
                continue;
            };
            let Some(tab) = self.tabs.get(index) else {
                continue;
            };
            if tab.document.is_dirty() {
                if self.dialog.is_none() && self.save_close.saving_tab().is_none() {
                    self.dialog = Some(Dialog::Unsaved(id));
                }
                return;
            }
            self.remove_tab(index);
        }
    }
}
