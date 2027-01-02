//! A tab: one open song together with the view state that belongs to it alone — the shown
//! track, the measure selection, and the panel drafts. What is shared between tabs (theme,
//! zoom, which panels are visible) stays on the app.

use crate::SystemTime;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gscore_edit::Cursor;
use gscore_model::{BeatIndex, BeatPosition, MeasureIndex, TrackIndex, TrackStaves, VoiceIndex};

use crate::document::Document;
use crate::state::{MeasureSelection, ScoreView};

use super::diff::DiffTab;
use super::edit_palette::EditPaletteState;
use super::grid::MixerState;
use super::merge::MergeTab;
use super::song_state::{Buses, TrackSound};
use super::track_panel::TrackPanelState;

/// A tab's identity for as long as it is open. Unlike its index, it does not change when
/// another tab closes, so work that finishes later (a save, a question) finds the right tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct TabId(u64);

impl TabId {
    /// Its number (unique while the app runs), for names outside the app.
    #[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
    pub(crate) fn number(self) -> u64 {
        self.0
    }

    /// The tab id `number`, for tests that need one without a tab.
    #[cfg(test)]
    pub(crate) fn for_tests(number: u64) -> Self {
        TabId(number)
    }
}

/// One open song and the view state that belongs to it.
/// GuitarScore's own sound state of a document, read from its JSON payloads once.
#[derive(Debug, Default)]
pub(super) struct SongSound {
    /// Each track's state, by track index.
    pub(super) tracks: Vec<TrackSound>,
    /// The song's own buses.
    pub(super) buses: Buses,
}

impl SongSound {
    pub(super) fn performer(&self, track: usize) -> &str {
        self.tracks.get(track).map_or("", |state| &state.performer)
    }
}

/// A tab's sound state, with the revision it was read at and whether it is a diff's old
/// song's (see `Tab::sound_song`).
type SoundCache = ((u64, u8), Rc<SongSound>);

#[derive(Debug)]
pub(super) struct Tab {
    pub(super) id: TabId,
    pub(super) document: Document,
    /// The document's file as it was when opened or last saved here, for the "changed on
    /// disk" question before a save (`None`: not known, nothing is asked).
    pub(super) disk: Option<crate::tasks::DiskStamp>,
    /// Restored after a crash, and another program wrote the file since then: `disk` is
    /// already the other program's.
    pub(super) overtaken: bool,
    /// The person was told that the sync points no longer fit the score; not again before
    /// the next sync.
    pub(super) sync_problem_told: bool,
    /// The shown track (0-based).
    pub(super) track: usize,
    /// The selected measure range in the song grid, if any.
    pub(super) selection: Option<MeasureSelection>,
    /// A bar the song grid scrolls to on its next frame, if it is out of sight (a section
    /// chosen in the Song tab's list).
    pub(super) grid_reveal: Option<usize>,
    /// The cursor's bar the song grid last followed: when the cursor goes to another bar
    /// (a click in the score, the arrow keys), the grid scrolls it into sight.
    pub(super) grid_followed: Option<usize>,
    /// The song grid's open automation lanes, in the order they are drawn.
    pub(super) lanes: Vec<super::grid::lane::OpenLane>,
    /// The one of them unfolded for editing, if any.
    pub(super) unfolded: Option<super::grid::lane::OpenLane>,
    /// Only the cursor's voice is heard of its track; not saved, a help for listening.
    pub(super) one_voice: bool,
    /// One tempo in quarters per minute heard for the whole song instead of its written
    /// tempo changes; not saved, not an edit, for this tab only.
    pub(super) fixed_tempo: Option<u32>,
    /// The point of a lane being typed, if any.
    pub(super) lane_point: Option<super::grid::lane_point::PointForm>,
    /// The open table of a lane's points.
    pub(super) point_table: Option<super::grid::lane_table::PointTable>,
    /// How many edits could be redone after the last one: more than before means it was an
    /// undo, and the lanes follow their tracks back.
    pub(super) redo_depth: usize,
    /// The user was told that this song's score hides the dynamics they enter.
    pub(super) told_dynamics_hidden: bool,
    /// The right panel's state: the shown track, and the name being typed.
    pub(super) track_panel: TrackPanelState,
    /// The left panel's state: the chosen note length and header fields.
    pub(super) edit_palette: EditPaletteState,
    /// Where a drag on the page started, while selecting beats.
    pub(super) drag_anchor: Option<Cursor>,
    /// The selection whose end is being dragged; its anchor is the end that stays.
    pub(super) drag_edge: Option<gscore_edit::Selection>,
    /// Step entry's press on the standard notation that moved: still that note.
    pub(super) held_note: Option<super::voices::Spot>,
    /// The fret being dragged on the tablature in step entry.
    pub(super) fret_drag: Option<super::ghost::FretDrag>,
    /// The selected bars carried with the mouse in the score.
    pub(super) bar_drag: Option<super::bar_drag::BarDrag>,
    /// Beat hit when opening the menu, even if the cursor stayed in a selection.
    pub(super) menu_beat: Option<BeatPosition>,
    /// Guitar Pro's design mode on the page: the drag in progress between frames.
    pub(super) design: super::design::DesignState,
    /// The cursor and selection the edit palette showed when playback started. While the
    /// song plays, the palette keeps showing those notes instead of following the playing
    /// cursor, whose constantly changing tiles are distracting.
    pub(super) palette_anchor: Option<(Cursor, Option<gscore_edit::Selection>)>,
    /// Where playback started from a stop (the cursor on the first played beat, and the
    /// selection then), for going back there on Stop; kept over pauses.
    pub(super) play_origin: Option<PlayOrigin>,
    /// By track: the built-in or saved tone a track's tone was dialed in from (its name),
    /// so a changed tone shows as "Lead (changed)" in the Sound chain window and the track
    /// panel. Kept while the song is open.
    pub(super) tone_basis: std::collections::BTreeMap<usize, String>,
    /// By track: the built-in or saved tone last chosen from a list, so its row is the one
    /// marked while the track plays it, even when other tones have the same settings (many
    /// built-in tones were imported from saved ones). Kept while the song is open.
    pub(super) tone_choice: std::collections::BTreeMap<usize, super::tone_picker::PickerChoice>,
    /// The cursor and revision the view last scrolled to, to scroll only on a change.
    pub(super) shown_cursor: Option<(Cursor, u64)>,
    /// How the page was seen last, and the tracks on it with their staves.
    pub(super) shown_look: Option<(ScoreView, Vec<(TrackIndex, TrackStaves)>)>,
    /// What a pinch or Ctrl+wheel over the page holds under the pointer.
    pub(super) zoom_anchor: Option<super::page_zoom::ZoomAnchor>,
    /// Whether the cursor's beat was in view when the page was last drawn.
    pub(super) cursor_in_view: bool,
    /// Where the cursor's beat was drawn last, on the screen.
    pub(super) cursor_on_screen: Option<egui::Rect>,
    /// Whether the score showed an edit being chosen in the command palette.
    pub(super) previewed: bool,
    /// Where the selected notes (or the cursor's bar) were drawn last, as far as in view.
    pub(super) notes_on_screen: Option<egui::Rect>,
    /// The song's bar count when the page was last drawn (`None` before the first frame):
    /// when it grows, the empty bar the cursor lands on was just added.
    pub(super) seen_bars: Option<usize>,
    /// Whether the tracks shown have more than one voice, as last looked at.
    pub(super) voices: super::voices::Seen,
    /// A bar just added (inserted, appended, pasted) that the cursor is still in: it stays
    /// out of a multi-bar rest until the cursor leaves it, so it can be filled. Any other
    /// empty bar stays folded in its rest, also under the cursor.
    pub(super) fresh_bar: Option<MeasureIndex>,
    /// A bar was clicked in the song grid: the view turns to the cursor as playback turns
    /// it (its line to the top), even when the cursor was already there.
    pub(super) turn_to_cursor: bool,
    /// The song grid was clicked last (not the page): Shift with the arrows, Home and End
    /// selects whole bars there instead of beats in the score.
    pub(super) grid_keys: bool,
    /// Shift+Up/Down in the grid: the track the selection started in and which way the
    /// keys left it (-1 up, 1 down: every track; 0: that one track). `None` once the
    /// pointer changes the selection.
    pub(super) grid_rows: Option<(usize, isize)>,
    /// In the page view: the cursor's page and the page count (1-based), for the status bar.
    pub(super) page_info: Option<(usize, usize)>,
    /// The song's lines, while pages are shown.
    pub(super) lines: Vec<gscore_layout::ArrangedLine>,
    /// The file was last saved by another program, which may have lines of its own: once the
    /// score is drawn, the bell tells it.
    pub(super) foreign_lines: bool,
    /// The view goes to the cursor's line, as the first in it, once.
    pub(super) line_to_top: bool,
    /// The bars on the shown pages that the layout arranger leaves too little room.
    pub(super) crowded: Vec<gscore_layout::CrowdedBars>,
    /// The place last handed to the recovery journal, so an unchanged one is not sent
    /// again ([`Tab::record_place`]).
    pub(super) recorded_place: Option<crate::settings::FilePosition>,
    /// A song text of the score's header being typed in place (the title, the artist, a
    /// credit).
    pub(super) song_text: Option<super::page::SongTextEdit>,
    /// State of the mixer view between frames (the decibel field being typed).
    pub(super) mixer: MixerState,
    /// Wall-clock time when each history entry was first seen, by the entry's stable id.
    pub(super) history_stamps: HashMap<u64, SystemTime>,
    /// The window of a new track or of a track's properties, while it is open.
    pub(super) track_window: Option<super::track_window::TrackWindow>,
    /// Which tracks the score shows besides the cursor's.
    pub(super) score: super::score_view::ScoreTracks,
    /// Whether the last frame had a selection of more than one beat: a new one turns
    /// Loop on.
    pub(super) had_loop_selection: bool,
    /// The document's sound state and the editor revision it was read at. Playback, the
    /// mixer and the Sound chain window read it every frame; parsing every track's
    /// payload each time would be wasted work, and the revision changes with every edit
    /// and undo.
    sound: RefCell<Option<SoundCache>>,
    /// By track: the sound the track panel and sound chain window edit (0 is the track's
    /// own). Choosing one does not change what plays where.
    pub(super) sound_selection: std::collections::BTreeMap<usize, usize>,
    /// The song with the tone under the pointer, which only playback is given.
    pub(super) tried: Option<Box<super::tone_hover::TriedSong>>,
    /// The sound is read from `tried` now.
    pub(super) trying: bool,
    /// By track: the sound it is pinned to (the Sound section's speaker), so it plays only
    /// that sound and ignores the song's switches. For this session only, not the file.
    pub(super) sound_pins: std::collections::BTreeMap<usize, usize>,
    /// The diff data, when this tab compares two songs (M29 step 2). The document holds
    /// the new song read-only; no edit, save or playback touches a diff tab.
    pub(super) diff: Option<Box<DiffTab>>,
    /// The merge data, when this tab is a three-way merge view (M29 step 3). The document
    /// holds the merged song read-only; Save writes it to the merge output path.
    pub(super) merge: Option<Box<MergeTab>>,
    /// Whether this song's Video window was hidden when another tab was last chosen
    /// (`None` before its first look, which goes by the song's saved levels), and whether
    /// the video's sound did that (`VideoView::by_sound`).
    pub(super) video_hidden: Option<(bool, Option<bool>)>,
}

impl Tab {
    /// The measures a loop plays, and what the song grid shows as selected: the grid's
    /// measure selection, or the measures a selection made in the score spans (in the
    /// selected track, for a beat selection).
    pub(super) fn loop_measures(&self) -> Option<MeasureSelection> {
        self.selection.or_else(|| {
            self.document
                .editor()
                .selection()
                .map(|selection| MeasureSelection {
                    anchor: selection.first_measure().get(),
                    focus: selection.last_measure().get(),
                    track: match selection {
                        gscore_edit::Selection::Measures { track, .. } => {
                            track.map(|track| track.get())
                        }
                        gscore_edit::Selection::Beats { track, .. } => Some(track.get()),
                    },
                })
        })
    }

    /// The tick range a loop plays, first and last tick: the selected beats when a beat
    /// selection does not cover whole bars (so a half-bar riff loops as the riff, not its
    /// bar), otherwise the selected bars, in the same measure-range sense as before.
    pub(super) fn loop_range(
        &self,
        song: &gscore_model::Song,
        timeline: &gscore_play::Timeline,
    ) -> Option<(u64, u64)> {
        if self.selection.is_none()
            && let Some(gscore_edit::Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                focus,
            }) = self.document.editor().selection()
        {
            let first = anchor.min(focus);
            let last = anchor.max(focus);
            if !covers_whole_bars(song, track, staff, voice, first, last) {
                let spot = |spot: gscore_edit::BeatSpot| BeatPosition {
                    staff,
                    track,
                    measure: spot.measure,
                    voice,
                    beat: spot.beat,
                };
                let start = timeline.tick_of(song, spot(first))?;
                // The beat after the selection begins where it ends; past the voice's last
                // beat, that is the measure's end.
                let after = gscore_edit::BeatSpot {
                    measure: last.measure,
                    beat: BeatIndex::new(last.beat.get().checked_add(1)?),
                };
                let end = timeline.tick_of(song, spot(after))?;
                return (end > start).then_some((start, end));
            }
        }
        let measures = self.loop_measures()?;
        timeline.measure_range(measures.start(), measures.end())
    }

    /// Where a loop starts: the first selected beat, or the first beat of the first
    /// selected bar.
    pub(super) fn loop_first(&self) -> Option<BeatPosition> {
        if self.selection.is_none()
            && let Some(gscore_edit::Selection::Beats {
                track,
                staff,
                voice,
                anchor,
                focus,
            }) = self.document.editor().selection()
        {
            let first = anchor.min(focus);
            return Some(BeatPosition {
                staff,
                track,
                measure: first.measure,
                voice,
                beat: first.beat,
            });
        }
        let measures = self.loop_measures()?;
        let cursor = self.document.editor().cursor();
        Some(BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: cursor.track,
            measure: MeasureIndex::new(measures.start()),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        })
    }

    /// The tracks the score shows, top to bottom (the cursor's among them).
    pub(super) fn shown_tracks(&self) -> Vec<usize> {
        self.score.tracks(self.document.song(), self.track)
    }

    /// What the score shows: on screen with the cursor's track kept (`cursor_shown`), or
    /// printed exactly as chosen.
    pub(super) fn shown_score(&self, cursor_shown: bool) -> super::score_view::ShownScore {
        self.score
            .resolve(self.document.song(), self.track, cursor_shown)
    }

    /// Whether another program changed the document's file since it was opened or saved
    /// here: a save asks first.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn changed_on_disk(&self) -> bool {
        let path = self.document.path();
        (self.overtaken && path.exists())
            || self
                .disk
                .is_some_and(|stamp| crate::tasks::changed_on_disk(path, stamp))
    }

    /// A tab with `document` under an existing identity: a crash recovery restored into
    /// the tab the file is already open in, so one path never has two tabs.
    pub(super) fn replacing(id: TabId, document: Document) -> Self {
        Tab::new(id.0, document)
    }

    /// A tab for `document` with the id number `id`, showing its first track and nothing
    /// selected.
    pub(super) fn new(id: u64, document: Document) -> Self {
        Tab {
            id: TabId(id),
            document,
            disk: None,
            overtaken: false,
            track: 0,
            selection: None,
            grid_reveal: None,
            grid_followed: None,
            lanes: Vec::new(),
            unfolded: None,
            one_voice: false,
            fixed_tempo: None,
            lane_point: None,
            point_table: None,
            redo_depth: 0,
            told_dynamics_hidden: false,
            track_panel: TrackPanelState::default(),
            edit_palette: EditPaletteState::default(),
            drag_anchor: None,
            drag_edge: None,
            held_note: None,
            fret_drag: None,
            bar_drag: None,
            menu_beat: None,
            design: super::design::DesignState::default(),
            palette_anchor: None,
            sync_problem_told: false,
            play_origin: None,
            tone_basis: std::collections::BTreeMap::new(),
            tone_choice: std::collections::BTreeMap::new(),
            shown_cursor: None,
            shown_look: None,
            zoom_anchor: None,
            cursor_in_view: false,
            cursor_on_screen: None,
            previewed: false,
            notes_on_screen: None,
            seen_bars: None,
            voices: super::voices::Seen::default(),
            fresh_bar: None,
            turn_to_cursor: false,
            grid_keys: false,
            grid_rows: None,
            page_info: None,
            lines: Vec::new(),
            foreign_lines: false,
            line_to_top: false,
            crowded: Vec::new(),
            recorded_place: None,
            song_text: None,
            mixer: MixerState::default(),
            history_stamps: HashMap::new(),
            track_window: None,
            score: super::score_view::ScoreTracks::default(),
            had_loop_selection: false,
            sound: RefCell::new(None),
            sound_selection: std::collections::BTreeMap::new(),
            tried: None,
            trying: false,
            sound_pins: std::collections::BTreeMap::new(),
            diff: None,
            merge: None,
            video_hidden: None,
        }
    }

    /// A tab for `document` (the new song, read-only) with its diff.
    pub(super) fn new_diff(id: u64, document: Document, diff: Box<DiffTab>) -> Self {
        let mut tab = Tab::new(id, document);
        tab.diff = Some(diff);
        tab
    }

    /// A tab for `document` (the merged song, read-only) with its merge state.
    pub(super) fn new_merge(id: u64, document: Document, merge: Box<MergeTab>) -> Self {
        let mut tab = Tab::new(id, document);
        tab.merge = Some(merge);
        tab
    }

    /// The tab's title: the diff/merge title for those tabs, else the document's.
    pub(super) fn display_title(&self) -> String {
        if let Some(merge) = &self.merge {
            return merge.title();
        }
        match &self.diff {
            Some(diff) => diff.title(),
            None => self.document.display_title(),
        }
    }

    /// Whether this tab is a read-only diff.
    pub(super) fn is_diff(&self) -> bool {
        self.diff.is_some()
    }

    /// Whether this tab is a merge view.
    pub(super) fn is_merge(&self) -> bool {
        self.merge.as_ref().is_some_and(|merge| !merge.is_editing())
    }

    /// Whether the song's linked recording and video belong to this tab's view: not in a
    /// diff or a merge, which only compare songs and play the bars they show.
    pub(super) fn shows_media(&self) -> bool {
        !self.is_diff() && !self.is_merge()
    }

    /// Whether this merge tab holds a bar being edited for an own version (the normal
    /// editor shows it, with the merge's banner on top).
    pub(super) fn is_merge_edit(&self) -> bool {
        self.merge.as_ref().is_some_and(|merge| merge.is_editing())
    }

    /// The song whose sound playback is given: the document's, except in a diff tab whose
    /// old side was played last (its bars are heard with the old song's tones).
    pub(super) fn sound_song(&self) -> &gscore_model::Song {
        if self.trying
            && let Some(tried) = self.tried.as_deref()
        {
            return &tried.song;
        }
        if let Some(diff) = self.diff.as_deref()
            && diff.heard_old
        {
            return &diff.old_song;
        }
        if let Some(merge) = self.merge.as_deref()
            && let Some(mine) = merge.heard
        {
            return merge.side_song(mine);
        }
        self.document.song()
    }

    /// Which song the sound comes from (see [`Self::sound_song`]): 0 the document's, 1 a
    /// diff's old song, 2 a merge's mine, 3 its theirs.
    pub(super) fn sound_side(&self) -> u8 {
        if self.trying && self.tried.is_some() {
            return 4;
        }
        if self.diff.as_deref().is_some_and(|diff| diff.heard_old) {
            return 1;
        }
        match self.merge.as_deref().and_then(|merge| merge.heard) {
            Some(true) => 2,
            Some(false) => 3,
            None => 0,
        }
    }

    /// Reads the sound state again the next time.
    pub(super) fn forget_sound(&self) {
        *self.sound.borrow_mut() = None;
    }

    /// The sound state of [`Self::sound_song`], read again only after the song changed.
    pub(super) fn sound(&self) -> Rc<SongSound> {
        let revision = (self.document.editor().revision(), self.sound_side());
        if let Some((at, sound)) = self.sound.borrow().as_ref()
            && *at == revision
        {
            return Rc::clone(sound);
        }
        let song = self.sound_song();
        let sound = Rc::new(SongSound {
            tracks: (0..song.track_count())
                .map(|track| TrackSound::of_song(song, track))
                .collect(),
            buses: Buses::of_song(song),
        });
        *self.sound.borrow_mut() = Some((revision, Rc::clone(&sound)));
        sound
    }

    /// The sound state of `track` (its defaults when it has none or does not exist).
    pub(super) fn track_sound(&self, track: usize) -> TrackSound {
        self.track_sounds(track)
            .sound(self.selected_sound(track))
            .unwrap_or_default()
    }

    /// All of `track`'s sounds (its further sounds included).
    pub(super) fn track_sounds(&self, track: usize) -> TrackSound {
        self.sound().tracks.get(track).cloned().unwrap_or_default()
    }

    /// The sound of `track` the sound controls edit (0 is the track's own).
    pub(super) fn selected_sound(&self, track: usize) -> usize {
        let count = self.track_sounds(track).sound_count();
        self.sound_selection
            .get(&track)
            .copied()
            .unwrap_or(0)
            .min(count.saturating_sub(1))
    }

    /// The sound `track` is pinned to, if it is pinned to one the song still has.
    pub(super) fn pinned_sound(&self, track: usize) -> Option<usize> {
        let count = self.document.song().sound_count(TrackIndex::new(track));
        self.sound_pins
            .get(&track)
            .copied()
            .filter(|&sound| sound < count)
    }

    /// Chooses the sound of `track` the sound controls edit.
    pub(super) fn set_selected_sound(&mut self, track: usize, sound: usize) {
        self.sound_selection.insert(track, sound);
    }

    /// Whether more than one beat is selected (beats in the score, or bars in the grid or
    /// the score): what Loop turns on for.
    pub(super) fn has_loop_selection(&self) -> bool {
        if self.selection.is_some() {
            return true;
        }
        match self.document.editor().selection() {
            Some(gscore_edit::Selection::Beats { anchor, focus, .. }) => anchor != focus,
            Some(gscore_edit::Selection::Measures { .. }) => true,
            None => false,
        }
    }
}

/// Whether the selected beats `first` to `last` cover whole bars: they start no later than
/// the first playable beat of the first bar and end no earlier than the last playable beat
/// of the last bar. A loop of whole bars keeps its measure range, repeats included.
fn covers_whole_bars(
    song: &gscore_model::Song,
    track: TrackIndex,
    staff: gscore_model::StaffIndex,
    voice: VoiceIndex,
    first: gscore_edit::BeatSpot,
    last: gscore_edit::BeatSpot,
) -> bool {
    let Some(staff_view) = song.staff(track, staff) else {
        return true;
    };
    let playable = |measure: MeasureIndex| {
        let view = staff_view.measure(measure)?.voice(voice)?;
        let mut first = None;
        let mut last = None;
        for (index, beat) in view.beats().enumerate() {
            if beat.kind() == gscore_model::BeatKind::Empty || beat.is_grace() {
                continue;
            }
            first.get_or_insert(index);
            last = Some(index);
        }
        first.zip(last)
    };
    match (playable(first.measure), playable(last.measure)) {
        (Some((start, _)), Some((_, end))) => first.beat.get() <= start && last.beat.get() >= end,
        _ => true,
    }
}

/// Where playback started: what Stop goes back to when the setting asks for it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PlayOrigin {
    /// The cursor on the first played beat.
    pub(super) cursor: Cursor,
    /// The score's selection then.
    pub(super) selection: Option<gscore_edit::Selection>,
    /// The grid's selection then.
    pub(super) measures: Option<MeasureSelection>,
    /// Whether the player was seen playing since: until then a stop at the song's end is
    /// the last run's (the audio thread has not taken the new Play yet).
    pub(super) played: bool,
}
