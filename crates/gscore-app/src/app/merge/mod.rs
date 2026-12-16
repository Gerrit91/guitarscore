//! The merge tab (M29 step 3): a three-way merge of two songs against their base. The
//! merged bar grid marks bars with conflicts; the right panel lists every conflict with
//! Mine/Theirs choices and Take my bar; the central view shows the chosen bar with its
//! conflict beats marked. Saving writes the merged file safely (with a `.bak`).

mod bar_view;
mod grid;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use egui::{Color32, RichText};
use gscore_model::{Choice, ConflictKind, MergeConflict, Song};
use gscore_session::{FileFormat, SaveOptions};
use gscore_sound_state::merge::merge_all;

use super::super::document::Document;
use super::GuitarScoreApp;
use super::style;

/// What the merge view asks the merge state to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MergeAction {
    SelectBar(usize),
    SelectTrack(usize),
    Choose { conflict: usize, choice: Choice },
    TakeMyBar,
}

/// One merge tab's state: the three source songs, every conflict and choice, and the
/// output path.
#[derive(Debug)]
pub(super) struct MergeTab {
    base: Song,
    mine: Song,
    theirs: Song,
    pub(super) output_path: PathBuf,
    /// Name shown in messages ("song.gp").
    pub(super) name: String,
    /// Choices for all conflicts: first the model conflicts, then the sound conflicts.
    pub(super) choices: Vec<Choice>,
    pub(super) model_conflicts: usize,
    pub(super) sound_conflicts: usize,
    pub(super) conflicts: Vec<MergeConflict>,
    pub(super) selected_bar: usize,
    pub(super) selected_track: usize,
}

impl MergeTab {
    pub(super) fn new(loaded: crate::tasks::MergedLoad) -> Self {
        let total = loaded
            .model_conflicts
            .len()
            .saturating_add(loaded.sound_conflicts.len());
        let conflicts: Vec<MergeConflict> = loaded
            .model_conflicts
            .iter()
            .chain(loaded.sound_conflicts.iter())
            .cloned()
            .collect();
        let first_bar = conflicts
            .iter()
            .find_map(|conflict| conflict.bar)
            .unwrap_or(0);
        let first_track = conflicts
            .iter()
            .find(|conflict| conflict.bar == Some(first_bar))
            .and_then(|conflict| conflict.track)
            .unwrap_or(0);
        MergeTab {
            base: *loaded.base,
            mine: *loaded.mine,
            theirs: *loaded.theirs,
            output_path: loaded.output_path,
            name: loaded.name,
            choices: vec![Choice::Mine; total],
            model_conflicts: loaded.model_conflicts.len(),
            sound_conflicts: loaded.sound_conflicts.len(),
            conflicts,
            selected_bar: first_bar,
            selected_track: first_track,
        }
    }

    pub(super) fn title(&self) -> String {
        format!("Merge: {}", self.name)
    }

    pub(super) fn conflict_count(&self) -> usize {
        self.conflicts.len()
    }

    pub(super) fn bar_conflicts(&self, bar: usize) -> usize {
        self.conflicts
            .iter()
            .filter(|conflict| conflict.bar == Some(bar))
            .count()
    }

    pub(super) fn summary(&self) -> String {
        if self.conflicts.is_empty() {
            "No conflicts: both sides' changes were merged".to_owned()
        } else {
            format!(
                "{} conflict(s) — choose Mine or Theirs per conflict, or take my bar",
                self.conflicts.len()
            )
        }
    }

    fn recompute(
        &self,
        choices: &[Choice],
    ) -> Result<(Song, Vec<MergeConflict>, usize, usize), String> {
        let model_count = self.model_conflicts.min(choices.len());
        let model_choices: Vec<Choice> = choices.iter().take(model_count).copied().collect();
        let sound_choices: Vec<Choice> = choices.iter().skip(model_count).copied().collect();
        let merged = catch_unwind(AssertUnwindSafe(|| {
            merge_all(
                &self.base,
                &self.mine,
                &self.theirs,
                &model_choices,
                &sound_choices,
            )
        }))
        .map_err(|_| {
            "The merge failed unexpectedly; the previous merge state was kept. A crash report was written."
                .to_owned()
        })?;
        let (model, sound, song) = merged;
        let model_count = model.conflicts.len();
        let sound_count = sound.conflicts.len();
        let conflicts: Vec<MergeConflict> =
            model.conflicts.into_iter().chain(sound.conflicts).collect();
        Ok((song, conflicts, model_count, sound_count))
    }

    /// Applies an action; returns a message on failure (the previous state is kept).
    pub(super) fn apply(&mut self, document: &mut Document, action: MergeAction) -> Option<String> {
        match action {
            MergeAction::SelectBar(bar) => {
                let count = document.song().measure_count();
                if count > 0 {
                    self.selected_bar = bar.min(count.saturating_sub(1));
                    if let Some(track) = self
                        .conflicts
                        .iter()
                        .find(|conflict| conflict.bar == Some(self.selected_bar))
                        .and_then(|conflict| conflict.track)
                    {
                        self.selected_track = track;
                    }
                }
                None
            }
            MergeAction::SelectTrack(track) => {
                let count = document.song().track_count();
                if count > 0 {
                    self.selected_track = track.min(count.saturating_sub(1));
                }
                None
            }
            MergeAction::Choose { conflict, choice } => {
                if conflict >= self.choices.len() {
                    return None;
                }
                let mut candidate = self.choices.clone();
                if let Some(slot) = candidate.get_mut(conflict) {
                    *slot = choice;
                }
                match self.recompute(&candidate) {
                    Ok((song, conflicts, model_count, sound_count)) => {
                        self.choices = candidate;
                        self.conflicts = conflicts;
                        self.model_conflicts = model_count;
                        self.sound_conflicts = sound_count;
                        document.replace_read_only_song(song);
                        if let Some(selected) = self.conflicts.get(conflict) {
                            if let Some(bar) = selected.bar {
                                self.selected_bar = bar;
                            }
                            if let Some(track) = selected.track {
                                self.selected_track = track;
                            }
                        }
                        None
                    }
                    Err(error) => Some(error),
                }
            }
            MergeAction::TakeMyBar => {
                let bar = self.selected_bar;
                let mut candidate = self.choices.clone();
                let mut any = false;
                for (index, conflict) in self.conflicts.iter().enumerate() {
                    if conflict.bar == Some(bar) {
                        if let Some(slot) = candidate.get_mut(index) {
                            *slot = Choice::Mine;
                        }
                        any = true;
                    }
                }
                if !any {
                    return None;
                }
                match self.recompute(&candidate) {
                    Ok((song, conflicts, model_count, sound_count)) => {
                        self.choices = candidate;
                        self.conflicts = conflicts;
                        self.model_conflicts = model_count;
                        self.sound_conflicts = sound_count;
                        document.replace_read_only_song(song);
                        None
                    }
                    Err(error) => Some(error),
                }
            }
        }
    }
}

impl GuitarScoreApp {
    /// Opens the merge view from the command line (`--merge` / `--merge-tool`).
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_merge(
        &mut self,
        base: PathBuf,
        mine: PathBuf,
        theirs: PathBuf,
        output: PathBuf,
        ctx: &egui::Context,
    ) {
        if let Err(error) = self.tasks.merge(base, mine, theirs, output, ctx) {
            self.notice = Some(error);
        }
    }

    pub(super) fn push_merge_tab(&mut self, loaded: crate::tasks::MergedLoad) {
        let mine_path = loaded.mine_path.clone();
        let name = loaded.name.clone();
        let output_path = loaded.output_path.clone();
        let song = *loaded.song.clone();
        let merge = MergeTab::new(loaded);
        let document = Document::read_only(output_path, song, FileFormat::Gp);
        let _ = mine_path;
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.wrapping_add(1);
        self.tabs
            .push(super::tab::Tab::new_merge(id, document, Box::new(merge)));
        self.active = self.tabs.len().saturating_sub(1);
        self.notice = None;
        self.status = Some(format!("Opened merge of {name}"));
    }

    pub fn is_merge_tab(&self) -> bool {
        self.tabs
            .get(self.active)
            .is_some_and(|tab| tab.merge.is_some())
    }

    /// The active merge tab's state, for tests and inspection.
    pub fn merge_info(&self) -> Option<MergeInfo> {
        let merge = self.tabs.get(self.active)?.merge.as_deref()?;
        Some(MergeInfo {
            title: merge.title(),
            output_path: merge.output_path.clone(),
            conflicts: merge.conflicts.clone(),
            choices: merge.choices.clone(),
            selected_bar: merge.selected_bar,
            selected_track: merge.selected_track,
        })
    }

    /// Saves the merged song to its output path, safely with a backup and read-back check.
    pub(super) fn save_merged(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(merge) = tab.merge.as_deref() else {
            return;
        };
        if tab.document.is_dirty() {
            // Read-only merge documents are never dirty; nothing to guard further.
        }
        let song = tab.document.song().clone();
        let output = merge.output_path.clone();
        let options = SaveOptions {
            format: FileFormat::Gp,
            allow_losses: false,
        };
        let saved = catch_unwind(AssertUnwindSafe(|| {
            gscore_session::save(&song, &output, options)
        }));
        match saved {
            Ok(Ok(report)) => {
                let backup = report
                    .backup
                    .as_ref()
                    .map(|path| format!("; previous file in {}", path.display()))
                    .unwrap_or_default();
                self.status = Some(format!(
                    "Saved merged song to {}{backup}",
                    report.path.display()
                ));
                self.notice = None;
            }
            Ok(Err(error)) => {
                self.notice = Some(format!("The merged file was not saved: {error}"));
            }
            Err(_) => {
                self.notice = Some(
                    "Saving the merged file failed unexpectedly; the file was left unchanged. A \
                     crash report was written."
                        .to_owned(),
                );
            }
        }
        ctx.request_repaint();
    }

    /// The merge view: header with Save, merged grid, conflict list and bar preview.
    pub(super) fn merge_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let key_save = super::toolbar::menu_shortcut(&self.keymap, gscore_edit::ActionId::Save);
        let palette = self
            .view
            .theme
            .palette(self.applied_theme.is_some_and(|(_, dark)| dark));
        let music = self.view.music_font;
        let fonts = self.fonts.as_ref().ok();
        let mut do_save = false;
        {
            let Some(tab) = self.tabs.get_mut(self.active) else {
                return;
            };
            let Some(merge) = tab.merge.as_deref_mut() else {
                return;
            };
            let document = &mut tab.document;
            let mut actions: Vec<MergeAction> = Vec::new();

            egui::Panel::top("merge_header")
                .frame(style::panel_frame(ctx))
                .show(ui, |ui| {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(merge.title()).strong());
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Read-only view · Save writes the merged file").weak(),
                        );
                        ui.add_space(8.0);
                        if ui
                            .add(egui::Button::new("Save merged file").shortcut_text(key_save))
                            .on_hover_text(format!(
                                "Write {} safely (a backup is kept when it exists)",
                                merge.output_path.display()
                            ))
                            .clicked()
                        {
                            do_save = true;
                        }
                    });
                    ui.horizontal_wrapped(|ui| {
                        let count = merge.conflict_count();
                        let color = if count == 0 {
                            Color32::from_rgb(0x63, 0xC2, 0x86)
                        } else {
                            Color32::from_rgb(0xE6, 0xAE, 0x4B)
                        };
                        ui.label(RichText::new(merge.summary()).color(color));
                        ui.add_space(10.0);
                        let output_name = merge.output_path.file_name().map_or_else(
                            || merge.output_path.display().to_string(),
                            |name| name.to_string_lossy().into_owned(),
                        );
                        ui.label(RichText::new(format!("Output: {output_name}")).weak())
                            .on_hover_text(merge.output_path.display().to_string());
                    });
                    ui.add_space(4.0);
                });

            egui::Panel::bottom("merge_grid")
                .resizable(true)
                .min_size(90.0)
                .max_size(420.0)
                .default_size(grid::default_height(document.song()))
                .frame(style::panel_frame(ctx))
                .show(ui, |ui| {
                    grid::show(ui, merge, document.song(), &mut actions);
                });
            for action in actions.drain(..) {
                if let Some(error) = merge.apply(document, action) {
                    self.notice = Some(error);
                }
            }

            egui::Panel::right("merge_conflicts")
                .resizable(true)
                .min_size(260.0)
                .max_size(620.0)
                .default_size(380.0)
                .frame(style::panel_frame(ctx))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin::symmetric(10, 8))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(RichText::new("Conflicts").strong());
                                        if ui
                                            .add_enabled(
                                                merge.bar_conflicts(merge.selected_bar) > 0,
                                                egui::Button::new("Take my bar"),
                                            )
                                            .on_hover_text(
                                                "Resolve every conflict in the selected bar to mine",
                                            )
                                            .clicked()
                                        {
                                            actions.push(MergeAction::TakeMyBar);
                                        }
                                    });
                                    ui.add_space(4.0);
                                    if merge.conflicts.is_empty() {
                                        ui.label(
                                            RichText::new("No conflicts — ready to save.").weak(),
                                        );
                                    }
                                    for (index, conflict) in merge.conflicts.iter().enumerate() {
                                        ui.separator();
                                        let selected = merge
                                            .conflicts
                                            .get(index)
                                            .is_some_and(|conflict| {
                                                conflict.bar == Some(merge.selected_bar)
                                            });
                                        let title = format!(
                                            "{}. {} [{}]",
                                            index.saturating_add(1),
                                            conflict.location,
                                            kind_label(conflict.kind)
                                        );
                                        let title = RichText::new(title).strong();
                                        if ui
                                            .selectable_label(selected, title)
                                            .on_hover_text("Show this conflict in the grid and bar view")
                                            .clicked()
                                        {
                                            if let Some(bar) = conflict.bar {
                                                actions.push(MergeAction::SelectBar(bar));
                                            }
                                            if let Some(track) = conflict.track {
                                                actions.push(MergeAction::SelectTrack(track));
                                            }
                                        }
                                        ui.label(RichText::new(&conflict.detail).weak());
                                        let current = merge
                                            .choices
                                            .get(index)
                                            .copied()
                                            .unwrap_or(Choice::Mine);
                                        ui.horizontal(|ui| {
                                            if merge_choice_button(
                                                ui,
                                                current == Choice::Mine,
                                                "Mine",
                                                &format!(
                                                    "Mine for conflict {index} {}",
                                                    conflict.location
                                                ),
                                            ) {
                                                actions.push(MergeAction::Choose {
                                                    conflict: index,
                                                    choice: Choice::Mine,
                                                });
                                            }
                                            if merge_choice_button(
                                                ui,
                                                current == Choice::Theirs,
                                                "Theirs",
                                                &format!(
                                                    "Theirs for conflict {index} {}",
                                                    conflict.location
                                                ),
                                            ) {
                                                actions.push(MergeAction::Choose {
                                                    conflict: index,
                                                    choice: Choice::Theirs,
                                                });
                                            }
                                        });
                                    }
                                });
                        });
                });
            for action in actions.drain(..) {
                if let Some(error) = merge.apply(document, action) {
                    self.notice = Some(error);
                }
            }

            egui::CentralPanel::default()
                .frame(style::canvas_frame(ctx))
                .show(ui, |ui| {
                    let mut central_actions = Vec::new();
                    bar_view::show(
                        ui,
                        merge,
                        document.song(),
                        fonts,
                        palette,
                        music,
                        &mut central_actions,
                    );
                    for action in central_actions {
                        if let Some(error) = merge.apply(document, action) {
                            self.notice = Some(error);
                        }
                    }
                });
        }
        if do_save {
            self.save_merged(ctx);
        }
    }
}

fn kind_label(kind: ConflictKind) -> &'static str {
    match kind {
        ConflictKind::SongField => "song",
        ConflictKind::BarHeader => "bar header",
        ConflictKind::BarRhythm => "bar rhythm",
        ConflictKind::Beat => "beat",
        ConflictKind::BarStructure => "bar",
        ConflictKind::TrackStructure => "track",
        ConflictKind::TrackField => "track field",
        ConflictKind::SoundTrack => "sound",
        ConflictKind::Buses => "mixer buses",
        ConflictKind::Master => "master chain",
        ConflictKind::SoundBlock => "sound block",
    }
}

fn merge_choice_button(ui: &mut egui::Ui, selected: bool, text: &str, accessible: &str) -> bool {
    let response = ui.selectable_label(selected, text);
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(accessible);
        node.set_role(egui::Role::Button);
    });
    response.clicked()
}

/// A read-only snapshot of a merge tab's state, for tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeInfo {
    pub title: String,
    pub output_path: PathBuf,
    pub conflicts: Vec<MergeConflict>,
    pub choices: Vec<Choice>,
    pub selected_bar: usize,
    pub selected_track: usize,
}
