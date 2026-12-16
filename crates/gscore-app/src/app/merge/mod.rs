//! The merge tab (M29 step 3): a three-way merge of two songs against their base. The
//! right panel is a table of the conflicts; the centre shows the chosen one: for a bar, the
//! bar as mine and theirs have it side by side (a click on a framed beat takes that side)
//! and the merged result below; for anything else, the two values. A small grid of the
//! merged song can be shown at the bottom. Saving writes the merged file safely.

mod bar_view;
mod conflicts;
mod grid;
mod own;

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use egui::{Color32, RichText};
use gscore_model::{BarOrigin, Choice, MergeConflict, Song, TrackOrigin, TrackStaves};
use gscore_sound_state::merge::{merge_all, merge_all_two};

use super::super::document::Document;
use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::style;

/// What the merge view asks the merge state to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MergeAction {
    /// Choose the bar column in the grid.
    SelectBar(usize),
    /// Choose the track row in the grid.
    SelectTrack(usize),
    /// Choose a row of the conflicts table.
    Select(usize),
    /// The next (`true`) or previous row; `wrap` goes round at the ends (F8).
    Step { forward: bool, wrap: bool },
    /// Decide one conflict.
    Choose { conflict: usize, choice: Choice },
    /// Decide every conflict of the shown bar and track the same way.
    TakeBar(Choice),
    /// Edit the chosen conflict's bar (one track) for an own version.
    Edit,
}

/// One merge tab's state: the three source songs, every conflict and choice, and the
/// output path.
#[derive(Debug)]
pub(super) struct MergeTab {
    base: Song,
    mine: Song,
    theirs: Song,
    /// Name shown in messages ("song.gp").
    pub(super) name: String,
    /// Mine's and theirs' names (file names or tab titles).
    pub(super) labels: (String, String),
    /// Merged without the original version: every difference is a conflict.
    pub(super) two_way: bool,
    /// Choices for all conflicts: first the model conflicts, then the sound conflicts.
    pub(super) choices: Vec<Choice>,
    pub(super) model_conflicts: usize,
    pub(super) sound_conflicts: usize,
    pub(super) conflicts: Vec<MergeConflict>,
    /// Where each merged bar and track came from on base, mine and theirs.
    pub(super) bar_origins: Vec<BarOrigin>,
    pub(super) track_origins: Vec<TrackOrigin>,
    pub(super) selected_bar: usize,
    pub(super) selected_track: usize,
    /// The chosen row of the conflicts table.
    pub(super) chosen: usize,
    /// The chosen row changed by a key: the table scrolls it into view.
    pub(super) reveal_row: Cell<bool>,
    /// The chosen conflict changed: the grid scrolls its bar and track into view.
    pub(super) reveal_bar: Cell<bool>,
    /// How far the grid is scrolled to the right (for tests).
    pub(super) grid_scroll: Cell<f32>,
    /// The staves the previews show.
    pub(super) staves: TrackStaves,
    /// Whether the grid of the merged song is shown at the bottom.
    pub(super) grid_shown: bool,
    /// Counts the merges, so a preview of an older result is drawn again.
    pub(super) revision: u64,
    /// The chosen conflict's previews, laid out once.
    preview: Option<bar_view::MergePreview>,
    /// The person's own versions of bars, written into every merge result.
    own: Vec<own::OwnBar>,
    /// The bar being edited, the merged result parked meanwhile.
    editing: Option<own::Editing>,
    /// Base to mine and base to theirs, for what each side changed in a bar.
    side_diffs: std::cell::OnceCell<(gscore_model::SongDiff, gscore_model::SongDiff)>,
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
        let mut merge = MergeTab {
            base: *loaded.base,
            mine: *loaded.mine,
            theirs: *loaded.theirs,
            name: loaded.name,
            labels: loaded.labels,
            two_way: loaded.two_way,
            choices: vec![Choice::Mine; total],
            model_conflicts: loaded.model_conflicts.len(),
            sound_conflicts: loaded.sound_conflicts.len(),
            conflicts,
            bar_origins: loaded.bar_origins,
            track_origins: loaded.track_origins,
            selected_bar: 0,
            selected_track: 0,
            chosen: 0,
            reveal_row: Cell::new(false),
            reveal_bar: Cell::new(true),
            grid_scroll: Cell::new(0.0),
            staves: TrackStaves::TAB_ONLY,
            grid_shown: true,
            revision: 0,
            preview: None,
            own: Vec::new(),
            editing: None,
            side_diffs: std::cell::OnceCell::new(),
        };
        merge.select(0);
        merge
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
        match (self.conflicts.len(), self.two_way) {
            (0, false) => "No conflicts: both sides' changes were merged".to_owned(),
            (0, true) => "The two songs are the same".to_owned(),
            (1, false) => "1 conflict: choose mine or theirs".to_owned(),
            (1, true) => "1 difference: choose mine or theirs".to_owned(),
            (count, false) => format!("{count} conflicts: choose mine or theirs for each"),
            (count, true) => format!("{count} differences: choose mine or theirs for each"),
        }
    }

    /// The song of `old`er base, mine (`Some(true)`) or theirs.
    pub(super) fn side_song(&self, mine: bool) -> &Song {
        if mine { &self.mine } else { &self.theirs }
    }

    /// Base to mine and base to theirs.
    pub(super) fn side_diffs(&self) -> &(gscore_model::SongDiff, gscore_model::SongDiff) {
        self.side_diffs.get_or_init(|| {
            (
                gscore_model::diff(&self.base, &self.mine),
                gscore_model::diff(&self.base, &self.theirs),
            )
        })
    }

    /// Chooses row `row` of the table, and its bar and track in the grid.
    fn select(&mut self, row: usize) {
        self.chosen = row.min(self.conflicts.len().saturating_sub(1));
        self.reveal_bar.set(true);
        if let Some(conflict) = self.conflicts.get(self.chosen) {
            if let Some(bar) = conflict.bar {
                self.selected_bar = bar;
            }
            if let Some(track) = conflict.track {
                self.selected_track = track;
            }
        }
        self.preview = None;
    }

    /// The shown conflict's preview is laid out again (staves or the result changed).
    pub(super) fn clear_preview(&mut self) {
        self.preview = None;
    }

    #[allow(clippy::type_complexity)]
    fn recompute(
        &self,
        choices: &[Choice],
    ) -> Result<
        (
            Song,
            Vec<MergeConflict>,
            usize,
            usize,
            Vec<BarOrigin>,
            Vec<TrackOrigin>,
        ),
        String,
    > {
        let model_count = self.model_conflicts.min(choices.len());
        let model_choices: Vec<Choice> = choices.iter().take(model_count).copied().collect();
        let sound_choices: Vec<Choice> = choices.iter().skip(model_count).copied().collect();
        let merged = catch_unwind(AssertUnwindSafe(|| {
            if self.two_way {
                merge_all_two(&self.mine, &self.theirs, &model_choices, &sound_choices)
            } else {
                merge_all(
                    &self.base,
                    &self.mine,
                    &self.theirs,
                    &model_choices,
                    &sound_choices,
                )
            }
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
        Ok((
            song,
            conflicts,
            model_count,
            sound_count,
            model.bar_origins,
            model.track_origins,
        ))
    }

    /// Merges again with `candidate` choices; on success they become the tab's.
    fn remerge(&mut self, document: &mut Document, candidate: Vec<Choice>) -> Option<String> {
        match self.recompute(&candidate) {
            Ok((song, conflicts, model_count, sound_count, bars, tracks)) => {
                self.choices = candidate;
                self.conflicts = conflicts;
                self.model_conflicts = model_count;
                self.sound_conflicts = sound_count;
                self.bar_origins = bars;
                self.track_origins = tracks;
                self.revision = self.revision.wrapping_add(1);
                self.preview = None;
                self.chosen = self.chosen.min(self.conflicts.len().saturating_sub(1));
                let mut song = song;
                let failed = self.write_own(&mut song);
                document.replace_read_only_song(song);
                failed
            }
            Err(error) => Some(error),
        }
    }

    /// Applies an action; returns a message on failure (the previous state is kept).
    pub(super) fn apply(&mut self, document: &mut Document, action: MergeAction) -> Option<String> {
        match action {
            MergeAction::SelectBar(bar) => {
                let count = document.song().measure_count();
                if count > 0 {
                    self.selected_bar = bar.min(count.saturating_sub(1));
                    // The first conflict in that bar becomes the chosen row.
                    if let Some(row) = self
                        .conflicts
                        .iter()
                        .position(|conflict| conflict.bar == Some(self.selected_bar))
                    {
                        self.select(row);
                    }
                }
                None
            }
            MergeAction::SelectTrack(track) => {
                let count = document.song().track_count();
                if count > 0 {
                    self.selected_track = track.min(count.saturating_sub(1));
                    self.preview = None;
                }
                None
            }
            MergeAction::Select(row) => {
                self.select(row);
                None
            }
            MergeAction::Step { forward, wrap } => {
                let count = self.conflicts.len();
                if count == 0 {
                    return None;
                }
                let row = match (forward, wrap) {
                    (true, _) if self.chosen.saturating_add(1) < count => self.chosen + 1,
                    (true, true) => 0,
                    (true, false) => self.chosen,
                    (false, _) if self.chosen > 0 => self.chosen - 1,
                    (false, true) => count - 1,
                    (false, false) => 0,
                };
                self.select(row);
                self.reveal_row.set(true);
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
                // Taking a side drops an own version of that bar.
                if let Some((Some(bar), Some(track))) = self
                    .conflicts
                    .get(conflict)
                    .map(|conflict| (conflict.bar, conflict.track))
                {
                    self.drop_own(bar, track);
                }
                self.chosen = conflict;
                self.remerge(document, candidate)
            }
            MergeAction::TakeBar(choice) => {
                let (bar, track) = (self.selected_bar, self.selected_track);
                let mut candidate = self.choices.clone();
                let mut any = false;
                for (index, conflict) in self.conflicts.iter().enumerate() {
                    if conflict.bar == Some(bar) && conflict.track.is_none_or(|row| row == track) {
                        if let Some(slot) = candidate.get_mut(index) {
                            *slot = choice;
                        }
                        any = true;
                    }
                }
                if !any {
                    return None;
                }
                self.drop_own(bar, track);
                self.remerge(document, candidate)
            }
            MergeAction::Edit => self.begin_edit(document),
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
        let name = loaded.name.clone();
        let output_path = loaded.output_path.clone();
        let output_chosen = loaded.output_chosen;
        let song = *loaded.song.clone();
        let merge = MergeTab::new(loaded);
        let document = Document::merge_result(output_path, song, output_chosen);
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
        let tab = self.tabs.get(self.active)?;
        let merge = tab.merge.as_deref()?;
        Some(MergeInfo {
            title: merge.title(),
            output_path: tab.document.path().to_path_buf(),
            output_chosen: tab.document.merge_output_chosen(),
            two_way: merge.two_way,
            labels: merge.labels.clone(),
            conflicts: merge.conflicts.clone(),
            choices: merge.choices.clone(),
            selected_bar: merge.selected_bar,
            selected_track: merge.selected_track,
            chosen: merge.chosen,
            grid_scroll: merge.grid_scroll.get(),
            editing: merge.is_editing(),
            own: merge
                .conflicts
                .iter()
                .map(|conflict| merge.own_covers(conflict))
                .collect(),
        })
    }

    /// The merge view: the header (Save, staves, grid), the conflicts table on the right,
    /// the chosen conflict in the centre and the merged song's grid at the bottom.
    pub(super) fn merge_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let key_save = super::toolbar::menu_shortcut(&self.keymap, gscore_edit::ActionId::Save);
        let palette = self
            .view
            .theme
            .palette(self.applied_theme.is_some_and(|(_, dark)| dark));
        let music = self.view.music_font;
        let zoom = self.view.zoom();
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
                .frame(style::panel_frame(ctx).inner_margin(egui::Margin::symmetric(12, 6)))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(merge.title()).strong());
                        ui.add_space(12.0);
                        if super::diff::staff_switches(ui, &mut merge.staves) {
                            merge.clear_preview();
                        }
                        ui.add_space(6.0);
                        if icons::toggle_button(
                            ui,
                            Icon::Grid,
                            "Show the grid",
                            "Show the merged song's grid at the bottom",
                            merge.grid_shown,
                        )
                        .clicked()
                        {
                            merge.grid_shown = !merge.grid_shown;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let hover = if document.merge_output_chosen() {
                                format!(
                                    "Write {} safely (a backup is kept when it exists)",
                                    document.path().display()
                                )
                            } else {
                                "Choose where to save the merged song".to_owned()
                            };
                            if ui
                                .add(egui::Button::new("Save merged file").shortcut_text(&key_save))
                                .on_hover_text(hover)
                                .clicked()
                            {
                                do_save = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        let count = merge.conflict_count();
                        let color = if count == 0 {
                            Color32::from_rgb(0x63, 0xC2, 0x86)
                        } else {
                            Color32::from_rgb(0xE6, 0xAE, 0x4B)
                        };
                        ui.label(RichText::new(merge.summary()).color(color));
                        ui.add_space(10.0);
                        let (mine, theirs) = &merge.labels;
                        let sides = if merge.two_way {
                            format!("Mine: {mine} \u{00b7} Theirs: {theirs} \u{00b7} no original")
                        } else {
                            format!("Mine: {mine} \u{00b7} Theirs: {theirs}")
                        };
                        ui.label(RichText::new(sides).weak());
                        ui.add_space(10.0);
                        if document.merge_output_chosen() {
                            let path = document.path();
                            ui.label(
                                RichText::new(format!(
                                    "Output: {}",
                                    crate::tasks::file_label(path)
                                ))
                                .weak(),
                            )
                            .on_hover_text(path.display().to_string());
                        } else {
                            ui.label(RichText::new("Output: chosen when saving").weak());
                        }
                    });
                });

            if merge.grid_shown {
                egui::Panel::bottom("merge_grid")
                    .resizable(true)
                    .min_size(60.0)
                    .max_size(420.0)
                    .default_size(grid::default_height(document.song()).min(130.0))
                    .frame(style::panel_frame(ctx))
                    .show(ui, |ui| {
                        grid::show(ui, merge, document.song(), &mut actions);
                    });
                for action in actions.drain(..) {
                    if let Some(error) = merge.apply(document, action) {
                        self.notice = Some(error);
                    }
                }
            }

            egui::Panel::right("merge_conflicts")
                .resizable(true)
                .min_size(220.0)
                .max_size(620.0)
                .default_size(330.0)
                .frame(style::panel_frame(ctx))
                .show(ui, |ui| {
                    conflicts::show(ui, merge, document.song(), &mut actions);
                });
            for action in actions.drain(..) {
                if let Some(error) = merge.apply(document, action) {
                    self.notice = Some(error);
                }
            }

            egui::CentralPanel::default()
                .frame(style::canvas_frame(ctx))
                .show(ui, |ui| {
                    let look = bar_view::Look {
                        palette,
                        music,
                        zoom,
                        fonts,
                    };
                    bar_view::show(ui, merge, document.song(), look, &mut actions);
                });
            for action in actions.drain(..) {
                if let Some(error) = merge.apply(document, action) {
                    self.notice = Some(error);
                }
            }
        }
        if do_save {
            self.save_song(ctx);
        }
    }

    /// The banner over the editor while a merge's bar is edited: what is edited, Discard
    /// and Save, and mine's and theirs' bar for reference.
    pub(super) fn merge_edit_banner(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let key_save = super::toolbar::menu_shortcut(&self.keymap, gscore_edit::ActionId::Save);
        let palette = self
            .view
            .theme
            .palette(self.applied_theme.is_some_and(|(_, dark)| dark));
        let music = self.view.music_font;
        let zoom = self.view.zoom();
        let fonts = self.fonts.as_ref().ok();
        let mut finish = None;
        {
            let Some(tab) = self.tabs.get_mut(self.active) else {
                return;
            };
            let Some(merge) = tab.merge.as_deref_mut() else {
                return;
            };
            let Some((bar, track)) = merge.editing.as_ref().map(|editing| {
                let track_name = editing
                    .result()
                    .song()
                    .track(gscore_model::TrackIndex::new(editing.track))
                    .map(|view| view.name().to_owned())
                    .filter(|name| !name.trim().is_empty())
                    .unwrap_or_else(|| format!("Track {}", editing.track.saturating_add(1)));
                (editing.bar, track_name)
            }) else {
                return;
            };
            egui::Panel::top("merge_edit")
                .frame(style::panel_frame(ctx).inner_margin(egui::Margin::symmetric(12, 8)))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!(
                                "Your own version of bar {} \u{00b7} {track}",
                                bar.saturating_add(1)
                            ))
                            .strong(),
                        );
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new(
                                "Edit the bar below. Save makes it this conflict's choice; \
                                 Discard goes back to the merge unchanged.",
                            )
                            .weak(),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(egui::Button::new("Save").shortcut_text(&key_save))
                                .on_hover_text("Keep this bar as your own version")
                                .clicked()
                            {
                                finish = Some(true);
                            }
                            if ui
                                .button("Discard")
                                .on_hover_text("Go back to the merge without this edit")
                                .clicked()
                            {
                                finish = Some(false);
                            }
                        });
                    });
                    if fonts.is_some() {
                        ui.add_space(4.0);
                        let look = bar_view::Look {
                            palette,
                            music,
                            zoom,
                            fonts,
                        };
                        bar_view::edit_sides(ui, merge, look);
                    }
                });
        }
        if let Some(save) = finish {
            self.finish_merge_edit(save);
        }
    }

    /// Ends the active merge tab's bar edit: Save keeps it as the conflict's own version,
    /// Discard drops it; either way the merge view is back.
    pub fn finish_merge_edit(&mut self, save: bool) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(merge) = tab.merge.as_deref_mut() else {
            return;
        };
        if let Some(error) = merge.finish_edit(&mut tab.document, save) {
            self.notice = Some(error);
        }
    }

    /// Applies `action` to the active merge tab (keys: arrows, F8).
    pub(super) fn apply_merge_action(&mut self, action: MergeAction) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(merge) = tab.merge.as_deref_mut() else {
            return;
        };
        if let Some(error) = merge.apply(&mut tab.document, action) {
            self.notice = Some(error);
        }
    }

    /// Ends every merge tab's bar edit, keeping a changed bar as its own version: before
    /// closing, quitting or saving, so neither a question nor a save ever meets the bar
    /// alone instead of the merged result.
    pub(super) fn end_merge_edits(&mut self) {
        for tab in &mut self.tabs {
            let Some(merge) = tab.merge.as_deref_mut() else {
                continue;
            };
            if merge.is_editing()
                && let Some(error) = merge.finish_edit(&mut tab.document, true)
            {
                self.notice = Some(error);
            }
        }
    }

    /// The chosen conflict of the active merge tab, if it is one.
    pub(super) fn merge_chosen(&self) -> Option<usize> {
        let merge = self.tabs.get(self.active)?.merge.as_deref()?;
        (merge.chosen < merge.conflicts.len()).then_some(merge.chosen)
    }
}

/// A read-only snapshot of a merge tab's state, for tests.
#[derive(Debug, Clone, PartialEq)]
pub struct MergeInfo {
    pub title: String,
    /// Where Save writes, or (not `output_chosen`) what Save as suggests.
    pub output_path: PathBuf,
    pub output_chosen: bool,
    pub two_way: bool,
    /// Mine's and theirs' names.
    pub labels: (String, String),
    pub conflicts: Vec<MergeConflict>,
    pub choices: Vec<Choice>,
    pub selected_bar: usize,
    pub selected_track: usize,
    /// The chosen row of the conflicts table.
    pub chosen: usize,
    /// How far the grid is scrolled to the right, in points.
    pub grid_scroll: f32,
    /// Whether a bar is being edited for an own version.
    pub editing: bool,
    /// For each conflict, whether an own version decides it.
    pub own: Vec<bool>,
}
