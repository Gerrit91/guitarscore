//! The diff tab (M29 step 2): two songs compared, read-only. The header names the sides
//! and the summary; the grid shows aligned bars from `SongDiff` (inserted bars as gaps on
//! the other side), the chosen bar is laid out old and new with changes marked, and the
//! sound panel lists `SoundDiff` (and Guitar Pro's track field changes) per track.
//!
//! The selected bar is an index into `SongDiff::bars`; next/previous change jumps between
//! bars that are not `Same`. The change actions are keymap actions, so the header buttons
//! always show the user's keys.

pub(in crate::app) mod bar;
mod changes;
pub(in crate::app) mod count;
pub(in crate::app) mod detail;
pub(in crate::app) mod entries;
mod grid;

use egui::RichText;
use entries::ChangeEntry;
use gscore_edit::ActionId;
use gscore_model::diff::{BarDiff, BarPair, SongDiff, TrackDiff};
use gscore_model::{FieldChange, Song, TrackIndex, TrackStaves};
use gscore_sound_state::{SongState, SoundDiff};

use super::GuitarScoreApp;
use super::icons::Icon;
use super::style;

/// What the grid, the header and the keys ask the diff tab to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DiffAction {
    /// Choose the aligned bar column.
    SelectBar(usize),
    /// Choose the track row (index into `SongDiff::tracks`).
    SelectTrack(usize),
    /// Show what changed of the track itself (index into `SongDiff::tracks`).
    ShowTrack(usize),
    /// Choose the previous (`false`) or next (`true`) changed bar.
    StepChange(bool),
    /// Choose an entry of the Changes panel (a bar, the song, a track, a sound, ...).
    Choose(ChangeEntry),
    /// Unfold (`true`) or fold the details of the bar column in the Changes panel.
    Fold(usize, bool),
    /// Open (`true`) or close a group of the Changes panel.
    FoldGroup(entries::ChangeGroup, bool),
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

/// The old and the new song laid out on pages.
type PageLayouts = (
    Option<std::sync::Arc<gscore_layout::Layout>>,
    Option<std::sync::Arc<gscore_layout::Layout>>,
);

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
    /// The staves the chosen bar's previews show (standard notation, tablature, slash
    /// notation: switched on and off like a track's, at least one on).
    pub(super) staves: TrackStaves,
    /// Aligned bar columns that are not `Same`.
    changes: Vec<usize>,
    /// The chosen bar changed since the grid last drew: it scrolls the bar into view
    /// (a bar chosen in the Changes panel or by Next change may be off screen).
    pub(super) reveal_bar: std::cell::Cell<bool>,
    /// The chosen entry of the Changes panel: a bar shows its old/new preview in the
    /// centre, any other entry its old/new comparison.
    pub(super) chosen: ChangeEntry,
    /// The chosen entry changed by a key: the Changes panel scrolls its row into view.
    pub(super) reveal_entry: std::cell::Cell<bool>,
    /// The bars whose details are unfolded in the Changes panel.
    pub(super) unfolded: std::collections::BTreeSet<usize>,
    /// The groups of the Changes panel that are closed.
    pub(super) closed: std::collections::BTreeSet<entries::ChangeGroup>,
    /// Both songs' decoded sound settings, read once when a sound entry is first shown.
    sound_states: std::cell::OnceCell<(Option<SongState>, Option<SongState>)>,
    /// The old and the new song laid out on their pages, for the layout change's page
    /// previews: the key is the track previewed (`usize::MAX` for every track); made when
    /// first shown.
    page_layouts: std::cell::RefCell<Option<(usize, PageLayouts)>>,
    /// How much room the notes get on those pages, as in the score.
    note_spacing: gscore_layout::NoteSpacing,
    /// The old side's bars were played last: playback has the old song's sound (see
    /// `Tab::sound_song`) until they end.
    pub(super) heard_old: bool,
    /// Which side's bars play (old `true`), while they do.
    pub(super) playing: Option<bool>,
    /// The playing bars cut down to the side's preview range, for the playback cursor.
    pub(super) playing_bars: Option<PlayingBars>,
    /// Play every track at the shown bars, not only the shown one.
    pub(super) with_band: bool,
    /// The chosen bar's old/new preview, cached for the bar, track and width it was made.
    preview: Option<bar::BarPreview>,
}

/// The bars of one side playing as an excerpt, kept for the playback cursor.
#[derive(Debug)]
pub(super) struct PlayingBars {
    /// Old side (`true`) or new side.
    pub(super) old: bool,
    /// The side's song cut down to `start..=end`, as the excerpt was made from it.
    pub(super) song: Song,
    pub(super) track: usize,
    pub(super) start: usize,
    pub(super) end: usize,
}

impl DiffTab {
    /// A diff tab for `old_song` and `new_song`, choosing the first changed bar, else the
    /// first other change (or bar one when nothing changed).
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
            staves: TrackStaves::TAB_ONLY,
            changes,
            preview: None,
            reveal_bar: std::cell::Cell::new(true),
            chosen: ChangeEntry::Bar(selected_bar),
            reveal_entry: std::cell::Cell::new(false),
            unfolded: std::collections::BTreeSet::new(),
            closed: std::collections::BTreeSet::new(),
            sound_states: std::cell::OnceCell::new(),
            page_layouts: std::cell::RefCell::new(None),
            note_spacing: gscore_layout::NoteSpacing::Normal,
            heard_old: false,
            playing: None,
            playing_bars: None,
            with_band: false,
        };
        let tracks = tab.song_diff.tracks.len();
        tab.selected_track = tab.selected_track.clamp(0, tracks.saturating_sub(1));
        tab.choose_changed_track();
        // No bar changed: open on what did, not on two equal staves.
        if !tab.has_bar_changes()
            && let Some(&first) = entries::entries(&tab).first()
        {
            tab.choose(first);
        }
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
        self.chosen = ChangeEntry::Bar(self.selected_bar);
        self.reveal_bar.set(true);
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

    /// Chooses the next (`forward`) or previous row of the Changes panel (Previous/Next
    /// change), wrapping at the ends, and scrolls it into view. With an unchanged bar
    /// chosen, the nearest changed bar on that side.
    pub(super) fn step_change(&mut self, forward: bool) {
        let list = entries::entries(self);
        if list.is_empty() {
            return;
        }
        let at = list.iter().position(|entry| *entry == self.chosen);
        let next = match at {
            Some(at) if forward => list.get(at.saturating_add(1)).or(list.first()),
            Some(at) => at
                .checked_sub(1)
                .and_then(|at| list.get(at))
                .or(list.last()),
            // An unlisted (unchanged) bar is chosen: the nearest change on that side.
            None if forward => list
                .iter()
                .find(|entry| matches!(entry, ChangeEntry::Bar(c) if *c > self.selected_bar))
                .or(list.first()),
            None => list
                .iter()
                .rev()
                .find(|entry| matches!(entry, ChangeEntry::Bar(c) if *c < self.selected_bar))
                .or(list.last()),
        };
        if let Some(&next) = next {
            self.closed.remove(&next.group());
            self.choose(next);
            self.reveal_entry.set(true);
        }
    }

    /// Applies one action from the header or the grid.
    pub(super) fn apply(&mut self, action: DiffAction) {
        match action {
            DiffAction::SelectBar(column) => self.select_bar(column),
            DiffAction::SelectTrack(track) => self.select_track(track),
            DiffAction::ShowTrack(track) => self.show_track(track),
            DiffAction::StepChange(forward) => self.step_change(forward),
            DiffAction::Choose(entry) => self.choose(entry),
            DiffAction::Fold(column, open) => {
                if open {
                    self.unfolded.insert(column);
                } else {
                    self.unfolded.remove(&column);
                }
            }
            DiffAction::FoldGroup(group, open) => {
                if open {
                    self.closed.remove(&group);
                } else {
                    self.closed.insert(group);
                }
            }
        }
    }

    /// Chooses an entry of the Changes panel; a bar is chosen as a click in the grid
    /// would, a track entry also chooses that track's row.
    pub(super) fn choose(&mut self, entry: ChangeEntry) {
        match entry {
            ChangeEntry::Bar(column) => self.select_bar(column),
            ChangeEntry::Track(track) => {
                self.select_track(track);
                self.chosen = entry;
            }
            _ => self.chosen = entry,
        }
    }

    /// Chooses the track and shows what changed of it (a click on its name in the grid): its
    /// row of the Changes panel, and with another click its sound's. A track without such
    /// changes shows the chosen bar in that track.
    fn show_track(&mut self, track: usize) {
        self.select_track(track);
        let list = entries::of_track(self, track);
        let after = list
            .iter()
            .position(|entry| *entry == self.chosen)
            .map_or(0, |at| at.saturating_add(1));
        match list.get(after).or_else(|| list.first()) {
            Some(&entry) => {
                self.closed.remove(&entry.group());
                self.chosen = entry;
                self.reveal_entry.set(true);
            }
            None => self.chosen = ChangeEntry::Bar(self.selected_bar),
        }
    }

    /// Chooses the entry before (`false`) or after (`true`) the chosen one in the Changes
    /// panel (the arrow keys), staying at the ends and passing over closed groups. With an
    /// unlisted bar chosen (an unchanged one), the nearest listed bar on that side.
    pub(super) fn step_entry(&mut self, forward: bool) {
        let mut list = entries::entries(self);
        list.retain(|entry| *entry == self.chosen || !self.closed.contains(&entry.group()));
        let at = list.iter().position(|entry| *entry == self.chosen);
        let next = match (at, forward) {
            (Some(at), true) => list.get(at.saturating_add(1)).copied(),
            (Some(at), false) => at.checked_sub(1).and_then(|at| list.get(at)).copied(),
            (None, true) => list
                .iter()
                .copied()
                .find(|entry| matches!(entry, ChangeEntry::Bar(c) if *c > self.selected_bar))
                .or_else(|| list.first().copied()),
            (None, false) => list
                .iter()
                .rev()
                .copied()
                .find(|entry| matches!(entry, ChangeEntry::Bar(c) if *c < self.selected_bar))
                .or_else(|| list.first().copied()),
        };
        if let Some(next) = next {
            self.choose(next);
            self.reveal_entry.set(true);
        }
    }

    /// The old and the new song's decoded sound settings (`None`: none, or unreadable).
    pub(super) fn sound_states(&self, new_song: &Song) -> (Option<&SongState>, Option<&SongState>) {
        let (old, new) = self.sound_states.get_or_init(|| {
            (
                SongState::of_song(&self.old_song).ok().flatten(),
                SongState::of_song(new_song).ok().flatten(),
            )
        });
        (old.as_ref(), new.as_ref())
    }

    /// The old and the new song laid out on their pages, as printed (`None`: it could not be
    /// laid out).
    pub(super) fn page_layouts(
        &self,
        new_song: &Song,
        fonts: &gscore_layout::Fonts,
        track: Option<usize>,
    ) -> PageLayouts {
        let key = track.unwrap_or(usize::MAX);
        let stale = self
            .page_layouts
            .borrow()
            .as_ref()
            .is_none_or(|(shown, _)| *shown != key);
        if stale {
            let on_pages = |song: &Song| {
                let options = gscore_layout::LayoutOptions::default()
                    .with_page_setup(&song.page_setup())
                    .on_pages()
                    .with_timers(gscore_play::timers(song));
                let options = gscore_layout::LayoutOptions {
                    note_spacing: self.note_spacing,
                    ..options
                };
                if let Some(track) = track {
                    if track >= song.track_count() {
                        return None;
                    }
                    gscore_layout::LayoutCache::default()
                        .layout(song, TrackIndex::new(track), &options, fonts)
                        .ok()
                        .map(std::sync::Arc::new)
                } else if song.track_count() == 0 {
                    None
                } else {
                    let tracks: Vec<TrackIndex> =
                        (0..song.track_count()).map(TrackIndex::new).collect();
                    gscore_layout::LayoutCache::default()
                        .layout_tracks(song, &tracks, TrackIndex::new(0), &options, fonts)
                        .ok()
                        .map(std::sync::Arc::new)
                }
            };
            let layouts = (on_pages(&self.old_song), on_pages(new_song));
            *self.page_layouts.borrow_mut() = Some((key, layouts));
        }
        self.page_layouts
            .borrow()
            .as_ref()
            .map(|(_, layouts)| layouts.clone())
            .unwrap_or((None, None))
    }

    /// Unfolds (`true`) or folds the chosen bar's details in the Changes panel.
    pub(super) fn fold_chosen(&mut self, open: bool) {
        if let ChangeEntry::Bar(column) = self.chosen {
            if open {
                self.unfolded.insert(column);
            } else {
                self.unfolded.remove(&column);
            }
        }
    }

    /// Opens or closes the chosen bar's details in the Changes panel (the Space key).
    pub(super) fn toggle_chosen_fold(&mut self) {
        if let ChangeEntry::Bar(column) = self.chosen
            && !self.unfolded.remove(&column)
        {
            self.unfolded.insert(column);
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

    /// The pages shown give the notes as much room as the score does.
    pub(super) fn follow_note_spacing(&mut self, spacing: gscore_layout::NoteSpacing) {
        if self.note_spacing != spacing {
            self.note_spacing = spacing;
            *self.page_layouts.borrow_mut() = None;
        }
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
pub(in crate::app) fn field_line(change: &FieldChange) -> String {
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

/// The header's one-line summary of the music and sound differences (after the +/−
/// counts).
pub(super) fn summarize(song: &SongDiff, sound: &SoundDiff) -> String {
    // The bars as one number: the +/− counts in front of the summary say what changed.
    let bars = song
        .bars
        .iter()
        .filter(|pair| BarStatus::of(**pair).is_change())
        .count();
    let mut parts: Vec<String> = Vec::new();
    if bars > 0 {
        parts.push(format!("{bars} bar{}", if bars == 1 { "" } else { "s" }));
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
        // Start loading the synthesizer now, so the first play of a side's bars starts at
        // once (as opening a song does).
        self.playback.preload_synth();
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

    /// Chooses aligned bar `column` in the active diff tab, as a click in its grid would
    /// (for tests and inspection).
    pub fn diff_select_bar(&mut self, column: usize) {
        if let Some(diff) = self
            .tabs
            .get_mut(self.active)
            .and_then(|tab| tab.diff.as_deref_mut())
        {
            diff.select_bar(column);
        }
    }

    /// The active diff tab's title, labels and selected bar (for inspection and tests).
    pub fn diff_info(&self) -> Option<DiffInfo> {
        let diff = self.tabs.get(self.active)?.diff.as_deref()?;
        Some(DiffInfo {
            title: diff.title(),
            labels: diff.labels.clone(),
            selected_bar: diff.selected_bar,
            selected_track: diff.selected_track,
            notation: staves_label(diff.staves),
            bar_count: diff.bar_count(),
            changed_bars: diff.changes.len(),
            summary: diff.summary(),
            counts: count::total(diff).text(),
            playing: diff.playing,
            sound_from_old: diff.heard_old,
            chosen: {
                let tab = self.tabs.get(self.active)?;
                let (kind, what) = entries::columns(diff, tab.document.song(), diff.chosen);
                format!("{kind} {what}")
            },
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
        // The bottom bar first, as in an editing tab: the files compared, and the zoom of
        // the old/new previews (the app's score zoom).
        egui::Panel::bottom("diff_status")
            .frame(style::chrome_frame(ctx, 3))
            .show(ui, |ui| self.diff_status_bar(ui));
        let preview_zoom = self.view.zoom();
        let fonts = self.fonts.as_ref().ok();
        let mut ask_merge = false;
        let mut bar_play = None;
        let mut swap = false;
        // A side's bars that finished (or were stopped elsewhere) no longer play; the
        // playback then gets the new song's sound again.
        let sounding = self.playback.excerpt_playing();
        let preview_tick = self.playback.preview_tick();
        let preview_sequence = self.playback.preview_sequence().cloned();
        let flowing = self.settings.flowing_cursor;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(diff) = tab.diff.as_deref_mut() else {
            return;
        };
        diff.follow_note_spacing(self.view.note_spacing);
        if !sounding && diff.playing.is_some() {
            diff.playing = None;
            diff.playing_bars = None;
            diff.heard_old = false;
        }
        if diff.playing.is_some() && sounding {
            // Keep the playback cursor gliding through the bars.
            let millis = if flowing { 16 } else { 50 };
            ctx.request_repaint_after(std::time::Duration::from_millis(millis));
        }
        let new_song = tab.document.song();
        let mut actions = Vec::new();

        egui::Panel::top("diff_header")
            .frame(style::panel_frame(ctx).inner_margin(egui::Margin::symmetric(12, 6)))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(diff.title()).strong());
                    swap = super::icons::button(
                        ui,
                        Icon::Swap,
                        "Switch sides",
                        "Switch sides: the old song becomes the new one and the new the old",
                    )
                    .clicked();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Read-only").weak());
                    ui.add_space(12.0);
                    if staff_switches(ui, &mut diff.staves) {
                        diff.clear_preview();
                    }
                    // On the right: the +/− counts of the whole diff, then the steps
                    // through the changed bars (right to left, so Next is outermost).
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let has_changes = diff.has_bar_changes();
                        if step_button(ui, Icon::Redo, "Next change", &key_next, has_changes) {
                            actions.push(DiffAction::StepChange(true));
                        }
                        if step_button(
                            ui,
                            Icon::Undo,
                            "Previous change",
                            &key_previous,
                            has_changes,
                        ) {
                            actions.push(DiffAction::StepChange(false));
                        }
                        ui.add_space(10.0);
                        // This row runs right to left: the counts' last part first.
                        count::total(diff).show_right_to_left(ui, true);
                        ui.add_space(10.0);
                        if ui
                            .button("Merge\u{2026}")
                            .on_hover_text("Merge these two songs into one")
                            .clicked()
                        {
                            ask_merge = true;
                        }
                    });
                });
                ui.label(diff.summary());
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
                style::on_canvas(ui);
                match diff.chosen {
                    ChangeEntry::Bar(_) => {
                        let playback = preview_tick
                            .zip(preview_sequence.as_deref())
                            .map(|(tick, sequence)| (sequence, tick));
                        bar_play = bar::show(
                            ui,
                            diff,
                            new_song,
                            fonts,
                            palette,
                            music,
                            preview_zoom,
                            playback,
                            flowing,
                        );
                    }
                    entry => detail::show(
                        ui,
                        diff,
                        new_song,
                        entry,
                        fonts.map(|fonts| (fonts, music)),
                        preview_zoom,
                    ),
                }
            });
        if ask_merge && self.dialog.is_none() {
            self.dialog = Some(super::files::Dialog::MergeHow);
        }
        if let Some(play) = bar_play {
            self.play_diff_bars(play);
        }
        if swap {
            self.swap_diff_sides();
        }
    }

    /// Diffs the active diff tab's songs again the other way round (old ⇄ new), in the same
    /// place of the tab strip; the chosen staves and "With band" stay.
    pub(super) fn swap_diff_sides(&mut self) {
        let _ = self.playback.stop();
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(diff) = tab.diff.as_deref() else {
            return;
        };
        let diffed = crate::tasks::Diffed::of(
            tab.document.song().clone(),
            diff.old_song.clone(),
            tab.document.format(),
            tab.document.path().to_path_buf(),
            (diff.labels.1.clone(), diff.labels.0.clone()),
        );
        let (staves, with_band) = (diff.staves, diff.with_band);
        let crate::tasks::Diffed {
            old_song,
            new_song,
            new_format,
            new_path,
            labels,
            song_diff,
            sound_diff,
        } = *diffed;
        let mut swapped = DiffTab::new(*old_song, labels, song_diff, sound_diff);
        swapped.staves = staves;
        swapped.with_band = with_band;
        let document = crate::document::Document::read_only(new_path, *new_song, new_format);
        // A tab of its own id: what was cached for the old one (its sound) is not reused.
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.wrapping_add(1);
        if let Some(slot) = self.tabs.get_mut(self.active) {
            *slot = super::tab::Tab::new_diff(id, document, Box::new(swapped));
        }
        self.playback.song_changed();
    }

    /// Plays the bars one side of the diff shows (the shown track, or every track with
    /// "With band"), with that side's sound; moves them to a clicked beat; or stops them.
    fn play_diff_bars(&mut self, play: bar::BarPlay) {
        if let bar::BarPlay::Seek { old, spot } = play {
            self.seek_diff_preview(old, spot);
            return;
        }
        let bar::BarPlay::Play { old } = play else {
            let _ = self.playback.stop();
            let mut was_old = false;
            if let Some(diff) = self
                .tabs
                .get_mut(self.active)
                .and_then(|tab| tab.diff.as_deref_mut())
            {
                diff.playing = None;
                diff.playing_bars = None;
                was_old = std::mem::take(&mut diff.heard_old);
            }
            // Back to the new song's sound (only sent when it was the old one).
            if was_old {
                self.sync_song_sound();
            }
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let new_song = tab.document.song();
        let Some(diff) = tab.diff.as_deref_mut() else {
            return;
        };
        let Some(preview) = diff.preview.as_ref() else {
            return;
        };
        let side = if old { &preview.old } else { &preview.new };
        let Some((track, start, end)) = side.bars else {
            return;
        };
        let song = if old { &diff.old_song } else { new_song };
        let copy = match crate::app::bar_preview::played_bars(song, start, end) {
            Ok(copy) => copy,
            Err(error) => {
                self.notice = Some(format!("The bars could not be played: {error}"));
                return;
            }
        };
        let excerpt = {
            let only = [TrackIndex::new(track)];
            let tracks = (!diff.with_band).then_some(&only[..]);
            gscore_play::Sequence::new(&copy, tracks).map_err(|error| error.to_string())
        };
        let excerpt = match excerpt {
            Ok(excerpt) => excerpt,
            Err(error) => {
                self.notice = Some(format!("The bars could not be played: {error}"));
                return;
            }
        };
        // The side's own sound first: its tones, engines and mix reach playback (sent only
        // when the side's sound is not the one playback has).
        let switched = diff.heard_old != old;
        diff.heard_old = old;
        diff.playing = Some(old);
        diff.playing_bars = Some(PlayingBars {
            old,
            song: copy,
            track,
            start,
            end,
        });
        if switched {
            self.sync_song_sound();
        }
        let heard = self.playback.play_bars(excerpt);
        match heard {
            Ok(crate::playback::Heard::Skipped(reason)) => {
                self.notice = Some(format!("The bars could not be played: {reason}"));
            }
            Ok(_) => {}
            Err(error) => self.notice = Some(format!("The bars could not be played: {error}")),
        }
    }

    /// Moves the diff's playing excerpt to `spot` (a beat clicked in the playing side's
    /// preview).
    fn seek_diff_preview(&mut self, old: bool, spot: crate::app::bar_preview::Spot) {
        let Some(sequence) = self.playback.preview_sequence().cloned() else {
            return;
        };
        let tick = {
            let Some(tab) = self.tabs.get(self.active) else {
                return;
            };
            let Some(diff) = tab.diff.as_deref() else {
                return;
            };
            let Some(playing) = diff.playing_bars.as_ref() else {
                return;
            };
            if diff.playing != Some(old) || playing.old != old {
                return;
            }
            crate::app::bar_preview::spot_tick(&sequence, &playing.song, playing.track, spot)
        };
        let Some(tick) = tick else {
            return;
        };
        if let Err(error) = self.playback.seek_preview(tick) {
            self.notice = Some(format!("The playback could not move there: {error}"));
        }
    }

    /// The diff tab's bottom bar: the two sides compared (their labels: the file names, or
    /// what version control named them), and the zoom on the right.
    fn diff_status_bar(&mut self, ui: &mut egui::Ui) {
        let labels = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.diff.as_deref().map(|diff| diff.labels.clone()));
        ui.horizontal(|ui| {
            if let Some((old, new)) = &labels {
                ui.label(old);
                ui.label(RichText::new("vs").weak());
                ui.label(new);
            }
            if self.tasks.busy() {
                ui.add(egui::Spinner::new().size(14.0))
                    .on_hover_text("Working\u{2026}");
            }
            if let Some(status) = &self.status {
                ui.separator();
                ui.label(status);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.status_zoom(ui);
            });
        });
    }

    /// The active diff's two songs as a merge's sides: mine is the new side (the open
    /// tab's song, for a diff from Compare with), theirs the old one. Save as suggests the
    /// new side's file.
    #[cfg(not(target_arch = "wasm32"))]
    fn diff_merge_sides(&self) -> Option<crate::tasks::MergeSides> {
        let tab = self.tabs.get(self.active)?;
        let diff = tab.diff.as_deref()?;
        Some(crate::tasks::MergeSides {
            mine: tab.document.song().clone(),
            theirs: diff.old_song.clone(),
            output: tab.document.path().to_path_buf(),
            labels: (diff.labels.1.clone(), diff.labels.0.clone()),
        })
    }

    /// Merges the active diff's two songs: against the original version in the file
    /// `original`, or, without one, with every difference a choice. The merge view opens;
    /// where it is saved is chosen at the first save.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn merge_diff(&mut self, original: Option<std::path::PathBuf>, ctx: &egui::Context) {
        let Some(sides) = self.diff_merge_sides() else {
            return;
        };
        if let Err(error) = self.tasks.merge_sides(original, sides, ctx) {
            self.notice = Some(error);
        }
    }

    /// The question after Merge…: two versions only, or with the original version.
    pub(in crate::app) fn merge_how_dialog(&mut self, ctx: &egui::Context) {
        let (mine, theirs) = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.diff.as_deref())
            .map(|diff| (diff.labels.1.clone(), diff.labels.0.clone()))
            .unwrap_or_default();
        let reply = super::alert::alert(
            ctx,
            "Merge",
            super::alert::AlertIcon::Merge,
            &format!("Merge \u{201c}{mine}\u{201d} and \u{201c}{theirs}\u{201d}"),
            |ui| {
                ui.label("Two versions only: every difference between them is a choice for you.");
                ui.add_space(4.0);
                ui.label(
                    "With the original version: choose the file both started from. Changes \
                     only one side made are taken by themselves; only places both changed \
                     are choices.",
                );
            },
            &[
                super::alert::Answer {
                    text: "Cancel",
                    main: false,
                },
                super::alert::Answer {
                    text: "With the original version\u{2026}",
                    main: false,
                },
                super::alert::Answer {
                    text: "Two versions only",
                    main: true,
                },
            ],
        );
        match reply {
            super::alert::Reply::Answer(1) => {
                self.dialog = None;
                self.pick_merge_original(ctx);
            }
            super::alert::Reply::Answer(2) => {
                self.dialog = None;
                self.merge_two_versions(ctx);
            }
            super::alert::Reply::Answer(_) | super::alert::Reply::Closed => self.dialog = None,
            super::alert::Reply::Open => {}
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn merge_two_versions(&mut self, ctx: &egui::Context) {
        self.merge_diff(None, ctx);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn pick_merge_original(&mut self, ctx: &egui::Context) {
        let Some(sides) = self.diff_merge_sides() else {
            return;
        };
        if let Err(error) = self.tasks.pick_merge_original(sides, ctx) {
            self.notice = Some(error);
        }
    }

    #[cfg(target_arch = "wasm32")]
    fn merge_two_versions(&mut self, _ctx: &egui::Context) {
        self.notice = Some("Merging is not available in the browser".to_owned());
    }

    #[cfg(target_arch = "wasm32")]
    fn pick_merge_original(&mut self, _ctx: &egui::Context) {
        self.notice = Some("Merging is not available in the browser".to_owned());
    }
}

/// A header button with an icon before its text and the keymap's shortcut after it; true
/// when clicked.
fn step_button(ui: &mut egui::Ui, icon: Icon, text: &str, key: &str, enabled: bool) -> bool {
    const ICON: f32 = 14.0;
    let button = egui::Button::new(format!("      {text}")).shortcut_text(key);
    let response = ui
        .add_enabled(enabled, button)
        .on_disabled_hover_text("No changed bars");
    // The spaces only make room for the icon; screen readers get the words and the key.
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_label(format!("{text} {key}"));
    });
    let color = if enabled {
        ui.style().interact(&response).fg_stroke.color
    } else {
        ui.visuals().weak_text_color()
    };
    let rect = egui::Rect::from_center_size(
        egui::pos2(
            response.rect.left() + ui.spacing().button_padding.x + ICON / 2.0,
            response.rect.center().y,
        ),
        egui::vec2(ICON, ICON),
    );
    super::icons::paint(ui.painter(), rect, color, icon);
    response.clicked()
}

/// The preview's staves as the app's own staff tiles: standard notation, tablature and
/// slash notation, each switched on and off, at least one always on.
/// The header's staff tiles (the track panel's): standard notation, tablature and slash
/// notation on and off, at least one on. Returns whether `staves` changed.
pub(in crate::app) fn staff_switches(ui: &mut egui::Ui, staves_shown: &mut TrackStaves) -> bool {
    let mut changed = false;
    use super::track_panel::look::{NOTATION_FACE, SLASH_FACE, TABLATURE_FACE};
    let staves = *staves_shown;
    let count = staves.count();
    ui.spacing_mut().item_spacing.x = 2.0;
    for (face, label, tip, on, toggle) in [
        (
            NOTATION_FACE,
            "Standard notation",
            "Show standard notation",
            staves.notation(),
            TrackStaves::with_notation as fn(TrackStaves, bool) -> TrackStaves,
        ),
        (
            TABLATURE_FACE,
            "Tablature",
            "Show the tablature",
            staves.tablature(),
            TrackStaves::with_tablature,
        ),
        (
            SLASH_FACE,
            "Slash notation",
            "Show rhythm slashes instead of pitches",
            staves.slash(),
            TrackStaves::with_slash,
        ),
    ] {
        let last_one = on && count == 1;
        let tip = if last_one {
            format!("{tip}\nAt least one staff must stay on")
        } else {
            tip.to_owned()
        };
        let response = super::tiles::tile(ui, face, on, !last_one, label, &tip);
        if response.clicked() && !last_one {
            let next = toggle(staves, !on);
            if next != staves {
                *staves_shown = next;
                changed = true;
            }
        }
    }
    changed
}

/// The staves shown, for inspection and tests ("Standard notation + Tablature").
fn staves_label(staves: TrackStaves) -> String {
    let mut parts = Vec::new();
    if staves.notation() {
        parts.push("Standard notation");
    }
    if staves.tablature() {
        parts.push("Tablature");
    }
    if staves.slash() {
        parts.push("Slash notation");
    }
    parts.join(" + ")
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
    /// The staves the preview shows ("Standard notation + Tablature", ...).
    pub notation: String,
    /// How many aligned bar columns there are.
    pub bar_count: usize,
    /// How many bars changed, were inserted or were removed.
    pub changed_bars: usize,
    /// The one-line summary.
    pub summary: String,
    /// The chosen entry of the Changes panel, as its row reads ("Bar 3", "Sound Track 1:
    /// Clean Guitar").
    pub chosen: String,
    /// The "+N −M" line counts.
    pub counts: String,
    /// Which side's bars play: `Some(true)` the old side's, `Some(false)` the new side's.
    pub playing: Option<bool>,
    /// Whether playback has the old song's sound (its bars were played last).
    pub sound_from_old: bool,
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
                        track: TrackIndex::new(0),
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
