//! The diff tab (M29 step 2): two songs compared, read-only. The header names the sides
//! and the summary; the grid shows aligned bars from `SongDiff` (inserted bars as gaps on
//! the other side), the chosen bar is laid out old and new with changes marked, and the
//! sound panel lists `SoundDiff` (and Guitar Pro's track field changes) per track.
//!
//! The selected bar is an index into `SongDiff::bars`; next/previous change jumps between
//! bars that are not `Same`. The change actions are keymap actions, so the header buttons
//! always show the user's keys.

mod bar;
mod changes;
mod grid;
mod sound;

use egui::{Color32, RichText};
use gscore_edit::ActionId;
use gscore_model::diff::{BarDiff, BarPair, SongDiff, TrackDiff};
use gscore_model::{FieldChange, Song};
use gscore_sound_state::SoundDiff;

use super::GuitarScoreApp;
use super::style;

/// How the chosen bar's old and new previews are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum DiffNotation {
    /// Tablature only (compact, the default).
    #[default]
    Tablature,
    /// Standard notation only.
    Standard,
    /// Slash notation only.
    Slash,
}

impl DiffNotation {
    /// Every choice, in button order.
    pub(super) const ALL: [DiffNotation; 3] = [
        DiffNotation::Tablature,
        DiffNotation::Standard,
        DiffNotation::Slash,
    ];

    /// The button label.
    pub(super) fn label(self) -> &'static str {
        match self {
            DiffNotation::Tablature => "Tablature",
            DiffNotation::Standard => "Standard notation",
            DiffNotation::Slash => "Slash notation",
        }
    }
}

/// What the grid, the header and the keys ask the diff tab to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DiffAction {
    /// Choose the aligned bar column.
    SelectBar(usize),
    /// Choose the track row (index into `SongDiff::tracks`).
    SelectTrack(usize),
    /// Choose the previous (`false`) or next (`true`) changed bar.
    StepChange(bool),
}

/// How one aligned bar differs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BarStatus {
    /// The old and new bars are identical.
    Same,
    /// Both exist and differ.
    Changed,
    /// Only in the new song.
    Inserted,
    /// Only in the old song.
    Removed,
}

impl BarStatus {
    /// The status of an aligned pair.
    pub(super) fn of(pair: BarPair) -> Self {
        match pair {
            BarPair::Same { .. } => BarStatus::Same,
            BarPair::Changed { .. } => BarStatus::Changed,
            BarPair::Inserted { .. } => BarStatus::Inserted,
            BarPair::Removed { .. } => BarStatus::Removed,
        }
    }

    /// A short name for labels and tooltips.
    pub(super) fn label(self) -> &'static str {
        match self {
            BarStatus::Same => "same",
            BarStatus::Changed => "changed",
            BarStatus::Inserted => "inserted",
            BarStatus::Removed => "removed",
        }
    }

    /// Whether this bar is one next/previous change stops at.
    pub(super) fn is_change(self) -> bool {
        self != BarStatus::Same
    }
}

/// One diff tab's state: both songs' diffs, the chosen bar and track, and the cached bar
/// preview.
#[derive(Debug)]
pub(super) struct DiffTab {
    /// The old song (the new one is the tab's read-only document song).
    pub(super) old_song: Song,
    /// Labels for the old and new sides (defaults: the two file names).
    pub(super) labels: (String, String),
    /// The music diff.
    pub(super) song_diff: SongDiff,
    /// The sound diff.
    pub(super) sound_diff: SoundDiff,
    /// The chosen aligned bar column.
    pub(super) selected_bar: usize,
    /// The chosen track (index into `song_diff.tracks`).
    pub(super) selected_track: usize,
    /// How the chosen bar's previews are drawn.
    pub(super) notation: DiffNotation,
    /// Aligned bar columns that are not `Same`.
    changes: Vec<usize>,
    /// The chosen bar's old/new preview, cached for the bar, track and width it was made.
    preview: Option<bar::BarPreview>,
}

impl DiffTab {
    /// A diff tab for `old_song` and `new_song`, choosing the first changed bar (or bar
    /// one when nothing changed).
    pub(super) fn new(
        old_song: Song,
        labels: (String, String),
        song_diff: SongDiff,
        sound_diff: SoundDiff,
    ) -> Self {
        let changes: Vec<usize> = song_diff
            .bars
            .iter()
            .enumerate()
            .filter_map(|(index, pair)| BarStatus::of(*pair).is_change().then_some(index))
            .collect();
        let selected_bar = changes.first().copied().unwrap_or(0);
        let mut tab = DiffTab {
            old_song,
            labels,
            song_diff,
            sound_diff,
            selected_bar,
            selected_track: 0,
            notation: DiffNotation::default(),
            changes,
            preview: None,
        };
        let tracks = tab.song_diff.tracks.len();
        tab.selected_track = tab.selected_track.clamp(0, tracks.saturating_sub(1));
        tab.choose_changed_track();
        tab
    }

    /// The tab title, shown in the tab strip and window title.
    pub(super) fn title(&self) -> String {
        format!("Diff: {} vs {}", self.labels.0, self.labels.1)
    }

    /// The aligned bar pair at `column`.
    pub(super) fn pair(&self, column: usize) -> Option<BarPair> {
        self.song_diff.bars.0.get(column).copied()
    }

    /// How many aligned bar columns the songs have.
    pub(super) fn bar_count(&self) -> usize {
        self.song_diff.bars.0.len()
    }

    /// Whether there is any bar to jump between.
    pub(super) fn has_bar_changes(&self) -> bool {
        !self.changes.is_empty()
    }

    /// A matched track's bar diff for the pair `(old, new)`, if that bar changed.
    pub(super) fn track_bar_diff(
        &self,
        track_diff: usize,
        old: Option<usize>,
        new: Option<usize>,
    ) -> Option<&BarDiff> {
        let TrackDiff::Matched { bars, .. } = self.song_diff.tracks.get(track_diff)? else {
            return None;
        };
        bars.iter().find(|bar| bar.old == old && bar.new == new)
    }

    /// Whether the aligned bar's header (section, tempo, key, time, repeat, ...) changed.
    pub(super) fn header_changed(&self, column: usize) -> bool {
        let Some(pair) = self.pair(column) else {
            return false;
        };
        let (old, new) = pair_measures(pair);
        self.song_diff
            .headers
            .iter()
            .any(|header| header.old == old && header.new == new && !header.fields.is_empty())
    }

    /// The first track that changed in aligned bar `column`, if any.
    pub(super) fn first_changed_track(&self, column: usize) -> Option<usize> {
        let pair = self.pair(column)?;
        let (old, new) = pair_measures(pair);
        self.song_diff
            .tracks
            .iter()
            .enumerate()
            .find_map(|(index, track)| match track {
                TrackDiff::Added { .. } | TrackDiff::Removed { .. } => Some(index),
                TrackDiff::Matched { .. } => self.track_bar_diff(index, old, new).map(|_| index),
            })
    }

    /// Keeps the selected track a changed one when the chosen bar has changes.
    fn choose_changed_track(&mut self) {
        if let Some(track) = self.first_changed_track(self.selected_bar) {
            self.selected_track = track;
        }
    }

    /// Chooses aligned bar `column` and the first track that changed in it.
    pub(super) fn select_bar(&mut self, column: usize) {
        let count = self.bar_count();
        if count == 0 {
            return;
        }
        self.selected_bar = column.min(count.saturating_sub(1));
        self.choose_changed_track();
    }

    /// Chooses the track `track_diff` (index into `SongDiff::tracks`).
    pub(super) fn select_track(&mut self, track_diff: usize) {
        let count = self.song_diff.tracks.len();
        if count == 0 {
            return;
        }
        self.selected_track = track_diff.min(count.saturating_sub(1));
    }

    /// Chooses the next (`forward`) or previous changed bar, wrapping at the ends. If the
    /// current bar is not a change, forward goes to the first change after it (wrapping).
    pub(super) fn step_change(&mut self, forward: bool) {
        if self.changes.is_empty() {
            return;
        }
        let next = if forward {
            self.changes
                .iter()
                .copied()
                .find(|&index| index > self.selected_bar)
                .unwrap_or_else(|| self.changes.first().copied().unwrap_or(self.selected_bar))
        } else {
            self.changes
                .iter()
                .rev()
                .copied()
                .find(|&index| index < self.selected_bar)
                .unwrap_or_else(|| self.changes.last().copied().unwrap_or(self.selected_bar))
        };
        self.selected_bar = next;
        self.choose_changed_track();
    }

    /// Applies one action from the header or the grid.
    pub(super) fn apply(&mut self, action: DiffAction) {
        match action {
            DiffAction::SelectBar(column) => self.select_bar(column),
            DiffAction::SelectTrack(track) => self.select_track(track),
            DiffAction::StepChange(forward) => self.step_change(forward),
        }
    }

    /// The one-line summary of what changed.
    pub(super) fn summary(&self) -> String {
        summarize(&self.song_diff, &self.sound_diff)
    }

    /// Drops the cached bar preview (after a music font change).
    pub(super) fn clear_preview(&mut self) {
        self.preview = None;
    }
}

/// The old and new measure numbers of an aligned pair, where each exists.
pub(super) fn pair_measures(pair: BarPair) -> (Option<usize>, Option<usize>) {
    match pair {
        BarPair::Same { old, new } | BarPair::Changed { old, new } => (Some(old), Some(new)),
        BarPair::Inserted { new } => (None, Some(new)),
        BarPair::Removed { old } => (Some(old), None),
    }
}

/// `what: before → after`, as the change lines show a field.
pub(super) fn field_line(change: &FieldChange) -> String {
    format!("{}: {} -> {}", change.what, change.before, change.after)
}

/// Whether `sound` has any change at all.
fn sound_has_changes(sound: &SoundDiff) -> bool {
    !sound.buses.is_empty()
        || !sound.master.is_empty()
        || sound.tracks.iter().any(|track| {
            track.added
                || track.removed
                || track.unreadable
                || !track.fields.is_empty()
                || !track.blocks.is_empty()
        })
}

/// The header's one-line summary of the music and sound differences.
pub(super) fn summarize(song: &SongDiff, sound: &SoundDiff) -> String {
    let mut changed = 0_usize;
    let mut inserted = 0_usize;
    let mut removed = 0_usize;
    for pair in song.bars.iter() {
        match BarStatus::of(*pair) {
            BarStatus::Same => {}
            BarStatus::Changed => changed += 1,
            BarStatus::Inserted => inserted += 1,
            BarStatus::Removed => removed += 1,
        }
    }
    let mut parts: Vec<String> = Vec::new();
    if changed > 0 {
        parts.push(format!(
            "{changed} bar{} changed",
            if changed == 1 { "" } else { "s" }
        ));
    }
    if inserted > 0 {
        parts.push(format!(
            "{inserted} bar{} inserted",
            if inserted == 1 { "" } else { "s" }
        ));
    }
    if removed > 0 {
        parts.push(format!(
            "{removed} bar{} removed",
            if removed == 1 { "" } else { "s" }
        ));
    }
    let mut tracks_added = 0_usize;
    let mut tracks_removed = 0_usize;
    let mut tracks_changed = 0_usize;
    for track in &song.tracks {
        match track {
            TrackDiff::Added { .. } => tracks_added += 1,
            TrackDiff::Removed { .. } => tracks_removed += 1,
            TrackDiff::Matched {
                renamed,
                fields,
                sound_changes,
                bars,
                ..
            } => {
                if renamed.is_some()
                    || !fields.is_empty()
                    || !sound_changes.is_empty()
                    || !bars.is_empty()
                {
                    tracks_changed += 1;
                }
            }
        }
    }
    if tracks_added > 0 {
        parts.push(format!(
            "{tracks_added} track{} added",
            if tracks_added == 1 { "" } else { "s" }
        ));
    }
    if tracks_removed > 0 {
        parts.push(format!(
            "{tracks_removed} track{} removed",
            if tracks_removed == 1 { "" } else { "s" }
        ));
    }
    if tracks_changed > 0 {
        parts.push(format!(
            "{tracks_changed} track{} changed",
            if tracks_changed == 1 { "" } else { "s" }
        ));
    }
    if !song.song.is_empty() {
        parts.push("song information changed".to_owned());
    }
    if !song.summaries.is_empty() {
        let count = song.summaries.len();
        parts.push(format!(
            "{count} layout/media change{}",
            if count == 1 { "" } else { "s" }
        ));
    }
    let sound_tracks = sound
        .tracks
        .iter()
        .filter(|track| {
            track.added
                || track.removed
                || track.unreadable
                || !track.fields.is_empty()
                || !track.blocks.is_empty()
        })
        .count();
    if sound_tracks > 0 {
        parts.push(format!(
            "sound changed in {sound_tracks} track{}",
            if sound_tracks == 1 { "" } else { "s" }
        ));
    }
    if !sound.buses.is_empty() || !sound.master.is_empty() {
        parts.push("mixer changed".to_owned());
    }
    if parts.is_empty() && sound_has_changes(sound) {
        parts.push("sound changed".to_owned());
    }
    if parts.is_empty() {
        "No differences".to_owned()
    } else {
        parts.join(" \u{00b7} ")
    }
}

impl GuitarScoreApp {
    /// Starts comparing `old` and `new` in the background; the diff tab opens when both
    /// read.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open_diff(
        &mut self,
        old: std::path::PathBuf,
        new: std::path::PathBuf,
        labels: Option<(String, String)>,
        ctx: &egui::Context,
    ) {
        if let Err(error) = self.tasks.diff(old, new, labels, ctx) {
            self.notice = Some(error);
        }
    }

    /// Opens a finished diff in a new read-only tab.
    pub(super) fn push_diff_tab(&mut self, diffed: crate::tasks::Diffed) {
        let crate::tasks::Diffed {
            old_song,
            new_song,
            new_format,
            new_path,
            labels,
            song_diff,
            sound_diff,
        } = diffed;
        let new_song = *new_song;
        let diff = DiffTab::new(*old_song, labels, song_diff, sound_diff);
        let document = crate::document::Document::read_only(new_path, new_song, new_format);
        self.playback.song_changed();
        self.recent.forget_preview();
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.wrapping_add(1);
        self.tabs
            .push(super::tab::Tab::new_diff(id, document, Box::new(diff)));
        self.active = self.tabs.len().saturating_sub(1);
        self.notice = None;
        self.status = None;
    }

    /// Whether the active tab is a diff tab.
    pub fn is_diff_tab(&self) -> bool {
        self.tabs
            .get(self.active)
            .is_some_and(|tab| tab.diff.is_some())
    }

    /// The active diff tab's title, labels and selected bar (for inspection and tests).
    pub fn diff_info(&self) -> Option<DiffInfo> {
        let diff = self.tabs.get(self.active)?.diff.as_deref()?;
        Some(DiffInfo {
            title: diff.title(),
            labels: diff.labels.clone(),
            selected_bar: diff.selected_bar,
            selected_track: diff.selected_track,
            notation: diff.notation.label().to_owned(),
            bar_count: diff.bar_count(),
            changed_bars: diff.changes.len(),
            summary: diff.summary(),
        })
    }

    /// Shows the active diff tab: header, aligned grid, sound panel and chosen bar.
    pub(super) fn diff_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let key_previous = super::toolbar::menu_shortcut(&self.keymap, ActionId::PreviousChange);
        let key_next = super::toolbar::menu_shortcut(&self.keymap, ActionId::NextChange);
        let palette = self
            .view
            .theme
            .palette(self.applied_theme.is_some_and(|(_, dark)| dark));
        let music = self.view.music_font;
        let zoom = self.view.grid_zoom;
        let fonts = self.fonts.as_ref().ok();
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(diff) = tab.diff.as_deref_mut() else {
            return;
        };
        let new_song = tab.document.song();
        let mut actions = Vec::new();

        egui::Panel::top("diff_header")
            .frame(style::panel_frame(ctx))
            .show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(diff.title()).strong());
                    ui.add_space(8.0);
                    ui.label(RichText::new("Read-only").weak());
                    ui.add_space(8.0);
                    let has_changes = diff.has_bar_changes();
                    if ui
                        .add_enabled(
                            has_changes,
                            egui::Button::new("Previous change").shortcut_text(key_previous),
                        )
                        .on_disabled_hover_text("No changed bars")
                        .clicked()
                    {
                        actions.push(DiffAction::StepChange(false));
                    }
                    if ui
                        .add_enabled(
                            has_changes,
                            egui::Button::new("Next change").shortcut_text(key_next),
                        )
                        .on_disabled_hover_text("No changed bars")
                        .clicked()
                    {
                        actions.push(DiffAction::StepChange(true));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(diff.summary());
                    ui.add_space(10.0);
                    legend_swatch(ui, Color32::from_rgb(0xF2, 0xB2, 0x1B), "changed");
                    legend_swatch(ui, Color32::from_rgb(0x2E, 0xA0, 0x43), "inserted");
                    legend_swatch(ui, Color32::from_rgb(0xD1, 0x3A, 0x43), "removed");
                });
                ui.add_space(4.0);
            });
        for action in actions.drain(..) {
            diff.apply(action);
        }

        egui::Panel::bottom("diff_grid")
            .resizable(true)
            .min_size(90.0)
            .max_size(420.0)
            .default_size(grid::default_height(&diff.song_diff))
            .frame(style::panel_frame(ctx))
            .show(ui, |ui| {
                grid::show(ui, diff, new_song, &mut actions, zoom);
            });
        for action in actions.drain(..) {
            diff.apply(action);
        }

        egui::Panel::right("diff_sound")
            .resizable(true)
            .min_size(220.0)
            .max_size(560.0)
            .default_size(330.0)
            .frame(style::panel_frame(ctx))
            .show(ui, |ui| {
                changes::show(ui, diff, new_song, &mut actions);
            });
        for action in actions.drain(..) {
            diff.apply(action);
        }

        egui::CentralPanel::default()
            .frame(style::canvas_frame(ctx))
            .show(ui, |ui| {
                bar::show(ui, diff, new_song, fonts, palette, music);
            });
    }
}

/// A small coloured square and label in the header's change legend.
fn legend_swatch(ui: &mut egui::Ui, color: Color32, label: &str) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover());
    ui.painter().rect_filled(rect, 1.5, color);
    ui.label(RichText::new(label).weak().size(11.0));
}

/// A read-only snapshot of a diff tab's state, for tests and inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffInfo {
    /// The tab title.
    pub title: String,
    /// The old and new labels.
    pub labels: (String, String),
    /// The chosen aligned bar column (zero-based).
    pub selected_bar: usize,
    /// The chosen track (index into `SongDiff::tracks`).
    pub selected_track: usize,
    /// The preview's notation ("Tablature", "Standard notation" or "Slash notation").
    pub notation: String,
    /// How many aligned bar columns there are.
    pub bar_count: usize,
    /// How many bars changed, were inserted or were removed.
    pub changed_bars: usize,
    /// The one-line summary.
    pub summary: String,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use gscore_model::diff::diff as song_diff;

    #[test]
    fn steps_wrap_through_changed_bars() {
        let mut before =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 3).unwrap();
        let set_fret = |song: &mut Song, measure: usize, fret: u8| {
            let _ = song
                .set_note(
                    gscore_model::BeatPosition {
                        staff: gscore_model::StaffIndex::new(0),
                        track: gscore_model::TrackIndex::new(0),
                        measure: gscore_model::MeasureIndex::new(measure),
                        voice: gscore_model::VoiceIndex::new(0),
                        beat: gscore_model::BeatIndex::new(0),
                    },
                    gscore_model::StringNumber::new(1).unwrap(),
                    gscore_model::Fret::new(fret).unwrap(),
                )
                .unwrap();
        };
        for measure in 0..3 {
            set_fret(&mut before, measure, (measure + 1) as u8);
        }
        let mut after = before.clone();
        set_fret(&mut after, 0, 7);
        set_fret(&mut after, 2, 9);
        let diff = song_diff(&before, &after);
        let mut tab = DiffTab::new(
            before.clone(),
            ("old".to_owned(), "new".to_owned()),
            diff,
            SoundDiff::default(),
        );
        let changes: Vec<usize> = tab.changes.clone();
        assert_eq!(changes, vec![0, 2]);
        assert_eq!(tab.selected_bar, 0);
        tab.step_change(true);
        assert_eq!(tab.selected_bar, 2);
        tab.step_change(true);
        assert_eq!(tab.selected_bar, 0, "wraps to the first change");
        tab.step_change(false);
        assert_eq!(tab.selected_bar, 2, "wraps back to the last change");
    }
}
