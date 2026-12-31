//! The merge tab (M29 step 3): a three-way merge of two songs against their base. The
//! right panel is a table of the conflicts; the centre shows the chosen one: for a bar, the
//! bar as mine and theirs have it side by side (a click on a framed beat takes that side)
//! and the merged result below; for anything else, the two values. A small grid of the
//! merged song can be shown at the bottom. Saving writes the merged file safely.

mod auto;
mod bar_view;
mod conflicts;
mod grid;
mod own;
mod sound_view;

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use crate::app::diff::entries::ChangeGroup;
use egui::{Color32, RichText};
use gscore_model::{
    BarOrigin, Choice, MeasureIndex, MergeConflict, Song, TrackIndex, TrackOrigin, TrackStaves,
};
use gscore_sound_state::{MergeChoices, MergedSong, merge_all, merge_all_two};

use super::super::document::Document;
use super::GuitarScoreApp;
use super::icons::{self, Icon};
use super::style;

/// What the merge view asks the merge state to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MergeAction {
    /// Choose the bar column in the grid.
    SelectBar(usize),
    /// Choose a track's cell in the grid: that bar, and its row for that track if there is
    /// one.
    SelectCell {
        bar: usize,
        track: usize,
    },
    /// Show what there is about the track itself (a click on its name in the grid).
    ShowTrack(usize),
    /// Open or close a group of the conflicts (`own`: of the changes merged by themselves).
    FoldGroup {
        own: bool,
        group: ChangeGroup,
        open: bool,
    },
    /// Choose a row of the conflicts table.
    Select(usize),
    /// Open (`open`) or close the details under a conflict row.
    Fold {
        conflict: usize,
        open: bool,
    },
    /// Open or close the details under a conflict row (the Space key).
    ToggleFold {
        conflict: usize,
    },
    /// The next (`true`) or previous row; `wrap` goes round at the ends (F8).
    Step {
        forward: bool,
        wrap: bool,
    },
    /// Decide one conflict.
    Choose {
        conflict: usize,
        choice: Choice,
        /// That beat alone, not every beat of its row.
        beat_only: bool,
    },
    /// Decide every conflict still open the same way.
    TakeRest(Choice),
    /// Take back the last decision (or own version), or do it again.
    Undo,
    Redo,
    /// Edit the chosen conflict's bar (one track) for an own version.
    Edit,
    /// Play the bars a side shows (the shown track, or every track with the band), or
    /// stop them (`None`).
    Play(Option<Heard>),
    /// Move the playing preview to a beat clicked in that side's score.
    Seek {
        heard: Heard,
        spot: crate::app::bar_preview::Spot,
    },
    /// Play every track, or only the one shown.
    Band,
}

/// Which song's bars play, with its own sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Heard {
    Mine,
    Theirs,
    Result,
}

/// The bars of one side playing as an excerpt, kept for the playback cursor.
#[derive(Debug)]
pub(super) struct PlayingBars {
    pub(super) heard: Heard,
    /// The side's song cut down to `start..=end`, as the excerpt was made from it.
    pub(super) song: Song,
    pub(super) track: usize,
    pub(super) start: usize,
    pub(super) end: usize,
}

/// The person's part of a merge state, for Undo and Redo.
#[derive(Debug, Clone)]
struct Snapshot {
    decisions: Vec<(String, Choice)>,
    own: Vec<own::OwnBar>,
}

/// How many steps Undo goes back at most.
const HISTORY: usize = 500;

/// Mine's and theirs' laid out on pages (`None`: the track is not there, or it failed).
type PageLayouts = (
    Option<std::sync::Arc<gscore_layout::Layout>>,
    Option<std::sync::Arc<gscore_layout::Layout>>,
);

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
    /// Started by version control (`--merge`, `--merge-tool`): after a save, the file
    /// still has to be marked resolved there.
    pub(super) from_tool: bool,
    /// The side each conflict has in the result, by position: first the model conflicts,
    /// then the sound conflicts. Mine stands in for a conflict not decided yet.
    pub(super) choices: Vec<Choice>,
    /// The person's decisions, each under its conflict's key ([`MergeTab::key`]), so a
    /// decision stays with its conflict when other choices add or remove bars.
    decisions: Vec<(String, Choice)>,
    /// Earlier states of the decisions and own versions (Undo), and undone ones (Redo).
    history: Vec<Snapshot>,
    future: Vec<Snapshot>,
    pub(super) model_conflicts: usize,
    pub(super) sound_conflicts: usize,
    pub(super) conflicts: Vec<MergeConflict>,
    /// The changes merged by themselves (three-way merges only), listed after the
    /// conflicts: table row `conflicts.len() + i` is `auto[i]`.
    auto: Vec<auto::AutoChange>,
    /// Where each merged bar and track came from on base, mine and theirs.
    pub(super) bar_origins: Vec<BarOrigin>,
    pub(super) track_origins: Vec<TrackOrigin>,
    pub(super) selected_bar: usize,
    pub(super) selected_track: usize,
    /// The chosen row of the conflicts table.
    pub(super) chosen: usize,
    /// The conflicts whose details are folded out under their row, by conflict key.
    unfolded: std::collections::BTreeSet<String>,
    /// The closed groups of the table (`true`: of the changes merged by themselves).
    pub(super) closed: std::collections::BTreeSet<(bool, ChangeGroup)>,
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
    /// The side whose bars play, if any.
    pub(super) playing: Option<Heard>,
    /// The playing bars cut down to that side's preview range, for the playback cursor.
    pub(super) playing_bars: Option<PlayingBars>,
    /// The song whose sound playback has: mine (`Some(true)`), theirs, or the result.
    pub(super) heard: Option<bool>,
    /// The play buttons play every track at the bars shown.
    pub(super) with_band: bool,
    /// The bar being edited, the merged result parked meanwhile.
    editing: Option<own::Editing>,
    /// Mine's and theirs' decoded sound blocks, for the boards of a sound conflict.
    sound_states: std::cell::OnceCell<sound_view::SideStates>,
    /// The sound settings' changes from the original to mine and to theirs.
    sound_diffs:
        std::cell::OnceCell<(gscore_sound_state::SoundDiff, gscore_sound_state::SoundDiff)>,
    /// The first page of mine's and theirs' track for the conflict shown (a line layout
    /// conflict), made when first shown.
    page_layouts: std::cell::RefCell<Option<(usize, PageLayouts)>>,
    /// How much room the notes get on those pages, as in the score.
    note_spacing: gscore_layout::NoteSpacing,
    /// Base to mine and base to theirs, for what each side changed in a bar.
    side_diffs: std::cell::OnceCell<(gscore_model::SongDiff, gscore_model::SongDiff)>,
    /// Theirs to mine, for two versions without an original.
    between: std::cell::OnceCell<gscore_model::SongDiff>,
    /// For each conflict, the first of its table row: a bar's beats are one row.
    leads: Vec<usize>,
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
            from_tool: loaded.output_chosen,
            choices: vec![Choice::Mine; total],
            decisions: Vec::new(),
            history: Vec::new(),
            future: Vec::new(),
            model_conflicts: loaded.model_conflicts.len(),
            sound_conflicts: loaded.sound_conflicts.len(),
            conflicts,
            auto: Vec::new(),
            bar_origins: loaded.bar_origins,
            track_origins: loaded.track_origins,
            selected_bar: 0,
            selected_track: 0,
            chosen: 0,
            unfolded: std::collections::BTreeSet::new(),
            closed: std::collections::BTreeSet::new(),
            reveal_row: Cell::new(false),
            reveal_bar: Cell::new(true),
            grid_scroll: Cell::new(0.0),
            staves: TrackStaves::TAB_ONLY,
            grid_shown: true,
            revision: 0,
            preview: None,
            own: Vec::new(),
            playing: None,
            playing_bars: None,
            heard: None,
            with_band: false,
            editing: None,
            side_diffs: std::cell::OnceCell::new(),
            between: std::cell::OnceCell::new(),
            leads: Vec::new(),
            sound_states: std::cell::OnceCell::new(),
            sound_diffs: std::cell::OnceCell::new(),
            page_layouts: std::cell::RefCell::new(None),
            note_spacing: gscore_layout::NoteSpacing::Normal,
        };
        merge.refresh_auto(&loaded.song);
        let first = merge.table_rows().first().copied().unwrap_or(0);
        merge.select(first, &loaded.song);
        merge
    }

    /// Lists again the table's rows and what the merge took by itself (after a re-merge).
    fn refresh_auto(&mut self, song: &Song) {
        let mut first = std::collections::BTreeMap::new();
        self.leads = self
            .conflicts
            .iter()
            .enumerate()
            .map(|(index, conflict)| match (conflict.kind, conflict.bar) {
                (gscore_model::ConflictKind::Beat, Some(bar)) => {
                    *first.entry((bar, conflict.track)).or_insert(index)
                }
                _ => index,
            })
            .collect();
        self.auto = if self.two_way {
            Vec::new()
        } else {
            auto::collect(
                self.side_diffs(),
                self.sound_diffs(),
                &auto::Origins {
                    bars: &self.bar_origins,
                    tracks: &self.track_origins,
                },
                &self.conflicts,
                song,
            )
        };
    }

    /// How many rows the table has: the conflicts, then the changes merged by themselves.
    pub(super) fn row_count(&self) -> usize {
        self.conflicts.len().saturating_add(self.auto.len())
    }

    /// Where table row `row` is: a conflict, or a change merged by itself.
    pub(super) fn row(&self, row: usize) -> Option<&MergeConflict> {
        self.conflicts
            .get(row)
            .or_else(|| self.auto_row(row).map(|change| &change.place))
    }

    /// The change merged by itself at table row `row`, if it is one.
    fn auto_row(&self, row: usize) -> Option<&auto::AutoChange> {
        row.checked_sub(self.conflicts.len())
            .and_then(|index| self.auto.get(index))
    }

    pub(super) fn title(&self) -> String {
        format!("Merge: {}", self.name)
    }

    pub(super) fn bar_conflicts(&self, bar: usize) -> usize {
        self.conflict_rows()
            .filter(|&row| self.conflicts.get(row).and_then(|c| c.bar) == Some(bar))
            .count()
    }

    pub(super) fn summary(&self) -> String {
        let what = if self.two_way {
            "difference"
        } else {
            "conflict"
        };
        let open = self.open_count();
        match (self.conflict_row_count(), open) {
            (0, _) if self.two_way => "The two songs are the same".to_owned(),
            (0, _) => "No conflicts: both sides' changes were merged".to_owned(),
            (1, 0) => format!("The {what} is decided: ready to save"),
            (count, 0) => format!("All {count} {what}s decided: ready to save"),
            (1, _) => format!("1 {what} to decide"),
            (count, open) if open == count => format!("{count} {what}s to decide"),
            (count, open) => format!("{open} of {count} {what}s still to decide"),
        }
    }

    /// The key a decision of conflict `index` is kept under: for song fields and bar or
    /// track structure (listed first, as many whatever is chosen) its place in the list;
    /// for the rest, the bar and track it is in on mine and theirs and what it is about.
    fn key(&self, index: usize) -> String {
        let Some(conflict) = self.conflicts.get(index) else {
            return format!("#{index}");
        };
        use gscore_model::ConflictKind as Kind;
        if matches!(
            conflict.kind,
            Kind::SongField | Kind::TrackStructure | Kind::BarStructure
        ) {
            return format!("#{index}");
        }
        let bar = conflict
            .bar
            .and_then(|bar| self.bar_origins.get(bar))
            .map(|origin| (origin.mine, origin.theirs));
        let track = conflict
            .track
            .and_then(|track| self.track_origins.get(track))
            .map(|origin| (origin.mine, origin.theirs));
        let what = if conflict.bar.is_some() || conflict.track.is_some() {
            conflict
                .location
                .rsplit_once(": ")
                .map_or("", |(_, what)| what)
        } else {
            conflict.location.as_str()
        };
        format!(
            "{:?}|{bar:?}|{track:?}|{:?}|{:?}|{what}",
            conflict.kind, conflict.voice, conflict.beat
        )
    }

    /// The decision for conflict `index`, if the person made one.
    fn decision(&self, index: usize) -> Option<Choice> {
        let key = self.key(index);
        self.decisions
            .iter()
            .find(|(decided, _)| *decided == key)
            .map(|(_, choice)| *choice)
    }

    /// Whether conflict `index` is decided: a side taken or an own version written.
    pub(super) fn is_decided(&self, index: usize) -> bool {
        self.decision(index).is_some()
            || self
                .conflicts
                .get(index)
                .is_some_and(|conflict| self.own_covers(conflict))
    }

    /// The side conflict `index` was decided for (not for an own version).
    pub(super) fn taken(&self, index: usize) -> Option<Choice> {
        let conflict = self.conflicts.get(index)?;
        if self.own_covers(conflict) {
            return None;
        }
        self.decision(index)
    }

    /// The table row conflict `index` is in, named by the first conflict of that row.
    pub(super) fn lead(&self, index: usize) -> usize {
        self.leads.get(index).copied().unwrap_or(index)
    }

    /// The conflicts of the table row `index` is in: every beat of a bar and track that
    /// differs, else the conflict alone.
    pub(super) fn members(&self, index: usize) -> Vec<usize> {
        let lead = self.lead(index);
        (lead..self.conflicts.len())
            .filter(|&other| self.lead(other) == lead)
            .collect()
    }

    /// The side the whole row of conflict `index` was decided for.
    pub(super) fn row_taken(&self, index: usize) -> Option<Choice> {
        let taken = self.taken(index)?;
        self.members(index)
            .into_iter()
            .all(|member| self.taken(member) == Some(taken))
            .then_some(taken)
    }

    /// Whether every conflict in the row of `index` is decided.
    pub(super) fn is_row_decided(&self, index: usize) -> bool {
        self.members(index)
            .into_iter()
            .all(|member| self.is_decided(member))
    }

    /// The rows of conflicts, each by its first conflict.
    fn conflict_rows(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.conflicts.len()).filter(|&index| self.lead(index) == index)
    }

    /// How many rows of conflicts there are.
    pub(super) fn conflict_row_count(&self) -> usize {
        self.conflict_rows().count()
    }

    /// How many rows of conflicts are still to decide.
    pub(super) fn open_count(&self) -> usize {
        self.conflict_rows()
            .filter(|&index| !self.is_row_decided(index))
            .count()
    }

    /// Decides conflict `index` for `choice`.
    fn decide(&mut self, index: usize, choice: Choice) {
        let key = self.key(index);
        match self
            .decisions
            .iter_mut()
            .find(|(decided, _)| *decided == key)
        {
            Some(slot) => slot.1 = choice,
            None => self.decisions.push((key, choice)),
        }
    }

    /// Keeps the current decisions and own versions for Undo (before a change).
    fn checkpoint(&mut self) {
        self.history.push(Snapshot {
            decisions: self.decisions.clone(),
            own: self.own.clone(),
        });
        if self.history.len() > HISTORY {
            let _ = self.history.remove(0);
        }
        self.future.clear();
    }

    /// Whether Undo and Redo have a step.
    pub(super) fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// The song of `old`er base, mine (`Some(true)`) or theirs.
    pub(super) fn side_song(&self, mine: bool) -> &Song {
        if mine { &self.mine } else { &self.theirs }
    }

    /// The sound settings' changes from the original to mine and to theirs.
    fn base_song(&self) -> &Song {
        &self.base
    }

    fn sound_diffs(&self) -> &(gscore_sound_state::SoundDiff, gscore_sound_state::SoundDiff) {
        self.sound_diffs.get_or_init(|| {
            let (mine, theirs) = self.side_diffs();
            (
                gscore_sound_state::sound_diff(&self.base, &self.mine, &mine.track_pairings()),
                gscore_sound_state::sound_diff(&self.base, &self.theirs, &theirs.track_pairings()),
            )
        })
    }

    /// Mine's and theirs' pages for conflict `index`: the track `track` (of the result),
    /// or the whole score (every track as printed) when `track` is `None`; kept while
    /// that conflict is shown.
    pub(super) fn page_layouts(
        &self,
        index: usize,
        track: Option<usize>,
        fonts: &gscore_layout::Fonts,
    ) -> std::cell::Ref<'_, Option<(usize, PageLayouts)>> {
        if self
            .page_layouts
            .borrow()
            .as_ref()
            .is_none_or(|(shown, _)| *shown != index)
        {
            let origin = track
                .and_then(|track| self.track_origins.get(track).copied())
                .unwrap_or_default();
            let on_pages = |song: &Song, track: Option<usize>| {
                let options = gscore_layout::LayoutOptions::default()
                    .with_page_setup(&song.page_setup())
                    .on_pages()
                    .with_timers(gscore_play::timers(song));
                let options = gscore_layout::LayoutOptions {
                    note_spacing: self.note_spacing,
                    ..options
                };
                if let Some(track) = track {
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
            let layouts = if track.is_some() {
                (
                    on_pages(&self.mine, origin.mine),
                    on_pages(&self.theirs, origin.theirs),
                )
            } else {
                (on_pages(&self.mine, None), on_pages(&self.theirs, None))
            };
            *self.page_layouts.borrow_mut() = Some((index, layouts));
        }
        self.page_layouts.borrow()
    }

    /// Mine's and theirs' decoded sound blocks.
    pub(super) fn sound_states(&self) -> &sound_view::SideStates {
        self.sound_states
            .get_or_init(|| sound_view::side_states(self))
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

    /// Theirs to mine: with two versions only, what mine has more or otherwise is green, what
    /// only theirs has is red.
    pub(super) fn between(&self) -> &gscore_model::SongDiff {
        self.between
            .get_or_init(|| gscore_model::diff(&self.theirs, &self.mine))
    }

    /// Whether conflict `index` has its details folded out under its row.
    pub(super) fn is_unfolded(&self, index: usize) -> bool {
        self.conflicts.get(index).is_some() && self.unfolded.contains(&self.key(index))
    }

    /// The group of table row `row` (`true`: of the changes merged by themselves).
    fn group_of(&self, row: usize) -> Option<(bool, ChangeGroup)> {
        if let Some(change) = self.auto_row(row) {
            // A layout change's place carries the diff's own words, not a conflict's.
            let layout = change.kind == "Layout";
            let group = if layout {
                ChangeGroup::Layout
            } else {
                conflicts::group(&change.place)
            };
            return Some((true, group));
        }
        Some((false, conflicts::group(self.conflicts.get(row)?)))
    }

    /// Whether row `row` is in a closed group.
    fn is_closed(&self, row: usize) -> bool {
        self.group_of(row)
            .is_some_and(|group| self.closed.contains(&group))
    }

    /// The rows of one group, in the order they are listed.
    pub(super) fn group_rows(&self, own: bool, group: ChangeGroup) -> Vec<usize> {
        let mut rows: Vec<usize> = (0..self.row_count())
            .filter(|&row| self.lead(row) == row && self.group_of(row) == Some((own, group)))
            .collect();
        // Bar by bar, as the diff lists them.
        if group == ChangeGroup::Bars {
            rows.sort_by_key(|&row| self.row(row).and_then(|place| place.bar));
        }
        rows
    }

    /// Every row in the order the table shows them: the conflicts group by group, then the
    /// changes merged by themselves.
    fn table_rows(&self) -> Vec<usize> {
        [false, true]
            .into_iter()
            .flat_map(|own| ChangeGroup::ALL.map(|group| self.group_rows(own, group)))
            .flatten()
            .collect()
    }

    /// Highlights the track in the grid, if there is one of that number.
    fn select_track(&mut self, track: usize, song: &Song) {
        if track < song.track_count() {
            self.selected_track = track;
            self.preview = None;
        }
    }

    /// Chooses the first row about the track itself (its settings or its sound, not its
    /// bars), with another click the next one.
    fn show_track(&mut self, track: usize, song: &Song) {
        let mut rows = self.table_rows();
        rows.retain(|&row| {
            self.row(row)
                .is_some_and(|place| place.track == Some(track) && place.bar.is_none())
        });
        let after = rows
            .iter()
            .position(|&row| row == self.chosen)
            .map_or(0, |at| at.saturating_add(1));
        if let Some(&row) = rows.get(after).or_else(|| rows.first()) {
            self.select(row, song);
            self.reveal_row.set(true);
        }
        self.select_track(track, song);
    }

    /// Chooses row `row` of the table, and its bar and track in the grid.
    fn select(&mut self, row: usize, song: &Song) {
        self.chosen = self.lead(row.min(self.row_count().saturating_sub(1)));
        if let Some(group) = self.group_of(self.chosen) {
            self.closed.remove(&group);
        }
        self.reveal_bar.set(true);
        if let Some(conflict) = self.row(self.chosen).cloned() {
            if let Some(bar) = conflict.bar {
                self.selected_bar = bar;
            }
            self.selected_track = preview_track(song, &conflict);
        }
        self.preview = None;
    }

    /// The shown conflict's preview is laid out again (staves or the result changed).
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
        let (score, sound) = choices.split_at(model_count);
        let choices = MergeChoices { score, sound };
        let merged = catch_unwind(AssertUnwindSafe(|| {
            if self.two_way {
                merge_all_two(&self.mine, &self.theirs, choices)
            } else {
                merge_all(&self.base, &self.mine, &self.theirs, choices)
            }
        }))
        .map_err(|_| {
            "The merge failed unexpectedly; the previous merge state was kept. A crash report was written."
                .to_owned()
        })?;
        let MergedSong { score, sound, song } = merged;
        let model_count = score.conflicts.len();
        let sound_count = sound.conflicts.len();
        let conflicts: Vec<MergeConflict> =
            score.conflicts.into_iter().chain(sound.conflicts).collect();
        Ok((
            song,
            conflicts,
            model_count,
            sound_count,
            score.bar_origins,
            score.track_origins,
        ))
    }

    /// Every conflict's side from the decisions (mine for one not decided).
    fn derived_choices(&self) -> Vec<Choice> {
        (0..self.conflicts.len())
            .map(|index| self.decision(index).unwrap_or_default())
            .collect()
    }

    /// Merges again with the decisions. A decision can add or remove conflicts (a bar
    /// kept or dropped), so this repeats until the conflicts stay the same. On failure
    /// the previous state is kept and the message returned.
    fn remerge(&mut self, document: &mut Document) -> Option<String> {
        let previous = (
            self.conflicts.clone(),
            self.model_conflicts,
            self.sound_conflicts,
            self.bar_origins.clone(),
            self.track_origins.clone(),
        );
        let mut song = None;
        for _ in 0..6 {
            let candidate = self.derived_choices();
            let (merged, conflicts, model_count, sound_count, bars, tracks) =
                match self.recompute(&candidate) {
                    Ok(result) => result,
                    Err(error) => {
                        (
                            self.conflicts,
                            self.model_conflicts,
                            self.sound_conflicts,
                            self.bar_origins,
                            self.track_origins,
                        ) = previous;
                        return Some(error);
                    }
                };
            let keys: Vec<String> = (0..self.conflicts.len()).map(|i| self.key(i)).collect();
            self.conflicts = conflicts;
            self.model_conflicts = model_count;
            self.sound_conflicts = sound_count;
            self.bar_origins = bars;
            self.track_origins = tracks;
            let stable = keys.len() == self.conflicts.len()
                && (0..self.conflicts.len()).all(|i| keys.get(i) == Some(&self.key(i)));
            song = Some(merged);
            if stable {
                break;
            }
        }
        self.choices = self.derived_choices();
        self.revision = self.revision.wrapping_add(1);
        self.preview = None;
        let mut song = song?;
        self.refresh_auto(&song);
        self.chosen = self.lead(self.chosen.min(self.row_count().saturating_sub(1)));
        let failed = self.write_own(&mut song);
        if let Some(conflict) = self.row(self.chosen).cloned() {
            self.selected_track = preview_track(&song, &conflict);
        }
        document.replace_read_only_song(song);
        failed
    }

    /// Applies an action; returns a message on failure (the previous state is kept).
    pub(super) fn apply(&mut self, document: &mut Document, action: MergeAction) -> Option<String> {
        match action {
            MergeAction::SelectBar(bar) => {
                let count = document.song().measure_count();
                if count > 0 {
                    self.selected_bar = bar.min(count.saturating_sub(1));
                    // The first conflict (or else change) in that bar becomes the chosen row.
                    if let Some(row) = self.table_rows().into_iter().find(|&row| {
                        self.row(row)
                            .is_some_and(|conflict| conflict.bar == Some(self.selected_bar))
                    }) {
                        self.select(row, document.song());
                    }
                }
                None
            }
            MergeAction::SelectCell { bar, track } => {
                let in_cell = self.table_rows().into_iter().find(|&row| {
                    self.row(row)
                        .is_some_and(|place| (place.bar, place.track) == (Some(bar), Some(track)))
                });
                match in_cell {
                    Some(row) => self.select(row, document.song()),
                    None => {
                        let _ = self.apply(document, MergeAction::SelectBar(bar));
                    }
                }
                self.select_track(track, document.song());
                None
            }
            MergeAction::ShowTrack(track) => {
                self.show_track(track, document.song());
                None
            }
            MergeAction::FoldGroup { own, group, open } => {
                if open {
                    self.closed.remove(&(own, group));
                } else {
                    self.closed.insert((own, group));
                }
                None
            }
            MergeAction::Select(row) => {
                self.select(row, document.song());
                None
            }
            MergeAction::Fold { conflict, open } => {
                if self.conflicts.get(conflict).is_some() {
                    let key = self.key(conflict);
                    if open {
                        self.unfolded.insert(key);
                    } else {
                        self.unfolded.remove(&key);
                    }
                }
                None
            }
            MergeAction::ToggleFold { conflict } => {
                if self.conflicts.get(conflict).is_some() {
                    let key = self.key(conflict);
                    if !self.unfolded.remove(&key) {
                        self.unfolded.insert(key);
                    }
                }
                None
            }
            MergeAction::Step { forward, wrap } => {
                // The arrow keys pass over closed groups; F8 goes into them.
                let mut rows = self.table_rows();
                rows.retain(|&row| wrap || row == self.chosen || !self.is_closed(row));
                let at = rows.iter().position(|&row| row == self.chosen);
                let next = match (at, forward) {
                    (Some(at), true) => rows.get(at.saturating_add(1)),
                    (Some(at), false) => at.checked_sub(1).and_then(|at| rows.get(at)),
                    (None, _) => rows.first(),
                };
                let around = if forward { rows.first() } else { rows.last() };
                let row = next.or(around.filter(|_| wrap)).copied();
                let row = row.or(at.map(|_| self.chosen))?;
                self.select(row, document.song());
                self.reveal_row.set(true);
                None
            }
            MergeAction::Choose {
                conflict,
                choice,
                beat_only,
            } => {
                if conflict >= self.conflicts.len() {
                    return None;
                }
                self.checkpoint();
                let decided = if beat_only {
                    vec![conflict]
                } else {
                    self.members(conflict)
                };
                for member in decided {
                    self.decide(member, choice);
                }
                // Taking a side drops an own version of that bar.
                let own_place = self
                    .conflicts
                    .get(conflict)
                    .filter(|conflict| MergeTab::can_edit(conflict))
                    .and_then(|conflict| conflict.bar.zip(conflict.track));
                if let Some((bar, track)) = own_place {
                    self.drop_own(bar, track);
                }
                self.chosen = self.lead(conflict);
                self.remerge(document)
            }
            MergeAction::TakeRest(choice) => {
                let open: Vec<usize> = (0..self.conflicts.len())
                    .filter(|&index| !self.is_decided(index))
                    .collect();
                if open.is_empty() {
                    return None;
                }
                self.checkpoint();
                for index in open {
                    self.decide(index, choice);
                }
                self.remerge(document)
            }
            MergeAction::Undo | MergeAction::Redo => {
                let (from, to) = if action == MergeAction::Undo {
                    (&mut self.history, &mut self.future)
                } else {
                    (&mut self.future, &mut self.history)
                };
                let snapshot = from.pop()?;
                to.push(Snapshot {
                    decisions: std::mem::replace(&mut self.decisions, snapshot.decisions),
                    own: std::mem::replace(&mut self.own, snapshot.own),
                });
                self.remerge(document)
            }
            MergeAction::Edit => self.begin_edit(document),
            MergeAction::Band => {
                self.with_band = !self.with_band;
                None
            }
            // The app plays (see `play_merge_bars`).
            MergeAction::Play(_) | MergeAction::Seek { .. } => None,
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
            auto: merge
                .auto
                .iter()
                .map(|change| {
                    format!(
                        "{} {} {}",
                        change.from.label(),
                        change.kind,
                        conflicts::place(tab.document.song(), &change.place)
                    )
                })
                .collect(),
            playing: merge.playing.map(|heard| format!("{heard:?}")),
            heard: merge.heard,
            decided: (0..merge.conflicts.len())
                .map(|index| merge.is_decided(index))
                .collect(),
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
        let key_undo = super::toolbar::menu_shortcut(&self.keymap, gscore_edit::ActionId::Undo);
        let key_redo = super::toolbar::menu_shortcut(&self.keymap, gscore_edit::ActionId::Redo);
        let palette = self
            .view
            .theme
            .palette(self.applied_theme.is_some_and(|(_, dark)| dark));
        let music = self.view.music_font;
        let zoom = self.view.zoom();
        let fonts = self.fonts.as_ref().ok();
        let mut do_save = false;
        let mut play = None;
        let mut seek = None;
        // Bars that finished (or were stopped elsewhere) no longer play; playback then
        // gets the result's sound again.
        let sounding = self.playback.excerpt_playing();
        let preview_tick = self.playback.preview_tick();
        let preview_sequence = self.playback.preview_sequence().cloned();
        let flowing = self.settings.flowing_cursor;
        if !sounding
            && let Some(merge) = self
                .tabs
                .get_mut(self.active)
                .and_then(|tab| tab.merge.as_deref_mut())
            && merge.playing.is_some()
        {
            merge.playing = None;
            merge.playing_bars = None;
            merge.heard = None;
        }
        if sounding
            && let Some(merge) = self
                .tabs
                .get(self.active)
                .and_then(|tab| tab.merge.as_deref())
            && merge.playing.is_some()
        {
            let millis = if flowing { 16 } else { 50 };
            ctx.request_repaint_after(std::time::Duration::from_millis(millis));
        }
        {
            let Some(tab) = self.tabs.get_mut(self.active) else {
                return;
            };
            let Some(merge) = tab.merge.as_deref_mut() else {
                return;
            };
            merge.follow_note_spacing(self.view.note_spacing);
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
                        ui.add_space(6.0);
                        ui.add_enabled_ui(merge.can_undo(), |ui| {
                            if icons::button(
                                ui,
                                Icon::Undo,
                                "Undo",
                                &format!("Take back the last decision ({key_undo})"),
                            )
                            .on_disabled_hover_text("Undo\nNo decision was made yet")
                            .clicked()
                            {
                                actions.push(MergeAction::Undo);
                            }
                        });
                        ui.add_enabled_ui(merge.can_redo(), |ui| {
                            if icons::button(
                                ui,
                                Icon::Redo,
                                "Redo",
                                &format!("Make the decision again ({key_redo})"),
                            )
                            .on_disabled_hover_text("Redo\nNo decision was taken back")
                            .clicked()
                            {
                                actions.push(MergeAction::Redo);
                            }
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let hover = if document.merge_output_chosen() {
                                format!(
                                    "Write {} safely (a backup is kept when it exists)",
                                    document.path().display()
                                )
                            } else {
                                "Choose where to save the merged song".to_owned()
                            };
                            let open = merge.open_count();
                            if ui
                                .add_enabled(
                                    open == 0,
                                    egui::Button::new("Save merged file").shortcut_text(&key_save),
                                )
                                .on_hover_text(hover)
                                .on_disabled_hover_text(format!(
                                    "Decide every conflict first: {open} still open"
                                ))
                                .clicked()
                            {
                                do_save = true;
                            }
                        });
                    });
                    ui.horizontal(|ui| {
                        let open = merge.open_count();
                        let color = if open == 0 {
                            Color32::from_rgb(0x63, 0xC2, 0x86)
                        } else {
                            conflicts::OPEN
                        };
                        ui.label(RichText::new(merge.summary()).color(color));
                        if open > 0 {
                            ui.add_space(6.0);
                            for side in [Choice::Mine, Choice::Theirs] {
                                let text =
                                    format!("{} for the rest", conflicts::choice_label(side));
                                if ui
                                    .small_button(text)
                                    .on_hover_text("Decide every conflict still open this way")
                                    .clicked()
                                {
                                    actions.push(MergeAction::TakeRest(side));
                                }
                            }
                        }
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
                    style::on_canvas(ui);
                    let look = bar_view::Look {
                        palette,
                        music,
                        zoom,
                        fonts,
                    };
                    let playback = preview_tick
                        .zip(preview_sequence.as_deref())
                        .map(|(tick, sequence)| (sequence, tick));
                    bar_view::show(
                        ui,
                        merge,
                        document.song(),
                        look,
                        &mut actions,
                        playback,
                        flowing,
                    );
                });
            for action in actions.drain(..) {
                match action {
                    MergeAction::Play(heard) => play = Some(heard),
                    MergeAction::Seek { heard, spot } => seek = Some((heard, spot)),
                    action => {
                        if let Some(error) = merge.apply(document, action) {
                            self.notice = Some(error);
                        }
                    }
                }
            }
        }
        if let Some(heard) = play {
            self.play_merge_bars(heard);
        }
        if let Some((heard, spot)) = seek {
            self.seek_merge_preview(heard, spot);
        }
        if do_save {
            self.save_song(ctx);
        }
    }

    /// Moves the merge's playing excerpt to `spot` (a beat clicked in that side's
    /// preview).
    fn seek_merge_preview(&mut self, heard: Heard, spot: crate::app::bar_preview::Spot) {
        let Some(sequence) = self.playback.preview_sequence().cloned() else {
            return;
        };
        let tick = {
            let Some(tab) = self.tabs.get(self.active) else {
                return;
            };
            let Some(merge) = tab.merge.as_deref() else {
                return;
            };
            let Some(playing) = merge.playing_bars.as_ref() else {
                return;
            };
            if merge.playing != Some(heard) || playing.heard != heard {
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

    /// Plays the bars a side of the chosen row shows, with that side's sound (the shown
    /// track, or every track with the band); `None` stops them.
    fn play_merge_bars(&mut self, heard: Option<Heard>) {
        let Some(heard) = heard else {
            let _ = self.playback.stop();
            let mut was_side = false;
            if let Some(merge) = self
                .tabs
                .get_mut(self.active)
                .and_then(|tab| tab.merge.as_deref_mut())
            {
                merge.playing = None;
                merge.playing_bars = None;
                was_side = merge.heard.take().is_some();
            }
            if was_side {
                self.sync_song_sound();
            }
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let result = tab.document.song();
        let Some(merge) = tab.merge.as_deref_mut() else {
            return;
        };
        let Some((track, start, end)) = merge.shown_bars(heard) else {
            return;
        };
        let song = match heard {
            Heard::Mine => merge.side_song(true),
            Heard::Theirs => merge.side_song(false),
            Heard::Result => result,
        };
        let copy = match super::bar_preview::played_bars(song, start, end) {
            Ok(copy) => copy,
            Err(error) => {
                self.notice = Some(format!("The bars could not be played: {error}"));
                return;
            }
        };
        let excerpt = {
            let only = [TrackIndex::new(track)];
            let tracks = (!merge.with_band).then_some(&only[..]);
            gscore_play::Sequence::new(&copy, tracks).map_err(|error| error.to_string())
        };
        let excerpt = match excerpt {
            Ok(excerpt) => excerpt,
            Err(error) => {
                self.notice = Some(format!("The bars could not be played: {error}"));
                return;
            }
        };
        // The side's own sound first (sent only when playback has another song's).
        let side = match heard {
            Heard::Mine => Some(true),
            Heard::Theirs => Some(false),
            Heard::Result => None,
        };
        let switched = merge.heard != side;
        merge.heard = side;
        merge.playing = Some(heard);
        merge.playing_bars = Some(PlayingBars {
            heard,
            song: copy,
            track,
            start,
            end,
        });
        if switched {
            self.sync_song_sound();
        }
        match self.playback.play_bars(excerpt) {
            Ok(crate::playback::Heard::Skipped(reason)) => {
                self.notice = Some(format!("The bars could not be played: {reason}"));
            }
            Ok(_) => {}
            Err(error) => self.notice = Some(format!("The bars could not be played: {error}")),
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
                    .track(TrackIndex::new(editing.track))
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

/// The track whose preview shows a conflict that names no track: the first track with a
/// note in the conflict's bar (else the first track), so a resting vocal track is skipped.
pub(super) fn preview_track(song: &Song, conflict: &MergeConflict) -> usize {
    if let Some(track) = conflict.track {
        return track;
    }
    let Some(bar) = conflict.bar else {
        return 0;
    };
    (0..song.track_count())
        .find(|&track| {
            song.track(TrackIndex::new(track))
                .and_then(|view| view.measure(MeasureIndex::new(bar)))
                .is_some_and(|measure| measure.has_notes())
        })
        .unwrap_or(0)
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
    /// For each conflict, whether it is decided (a side taken or an own version).
    pub decided: Vec<bool>,
    /// The changes merged by themselves: "Mine Notes Bar 3 · Guitar".
    pub auto: Vec<String>,
    /// The side whose bars play ("Mine", "Theirs", "Result").
    pub playing: Option<String>,
    /// Whose sound playback has: mine (`Some(true)`), theirs, or the result (`None`).
    pub heard: Option<bool>,
    /// For each conflict, whether an own version decides it.
    pub own: Vec<bool>,
}
