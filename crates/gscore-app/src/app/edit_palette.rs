//! The edit palette (the left panel): note lengths, dots and tuplets, rests and ties, the
//! voice, dynamics, the effects matrix, and the measure's tempo, signatures and section
//! marker.
//!
//! Changes are ordinary commands (or one `batch` command for several beats), so every
//! palette click is undoable and recorded in the recovery journal.

use super::chord_editor::Held;
use super::shape_editor::Outcome;
use super::tuplet_dialog::TupletDialog;
use gscore_edit::{ActionId, Command, Cursor, Selection, VoiceAction};
use gscore_model::{
    BeatIndex, BeatPosition, Feel, Fermata, Finger, Hand, MeasureIndex, NoteValue, PedalSpan,
    Repeat, Song, StringStep, SystemBreak, TrackIndex, TrackStaves, TrackView, VoiceIndex,
};

use super::GuitarScoreApp;
use super::edit_dynamics::{self, DynamicsSnapshot};
use super::edit_effects::{BeatState, EffectsState, LyricsPreview, NoteState};
use super::edit_staff::{self, StaffState};
use super::icons;
use super::style;
use super::tiles::{self, Face};
use super::toolbar::key_hint;

/// Note lengths offered, as the `1/value` of a whole note.
const NOTE_VALUES: [u16; 7] = [1, 2, 4, 8, 16, 32, 64];
/// Tuplets with a tile of their own: "in the time of". Every other one is chosen in the
/// tuplet dialog.
const TUPLETS: [(u8, u8); 2] = [(3, 2), (6, 4)];

/// What the palette keeps between frames.
#[derive(Debug)]
pub(super) struct EditPaletteState {
    /// The chosen note value (`1/value`).
    value: u16,
    /// Augmentation dots (0 to 2).
    dots: u8,
    /// The chosen tuplet, if any.
    tuplet: Option<(u8, u8)>,
    /// The tuplet dialog, while it is open.
    tuplet_dialog: Option<TupletDialog>,
    /// The cursor's beat and its length when the palette last took the length over (see
    /// [`EditPaletteState::follow_cursor`]).
    followed: Option<(BeatPosition, NoteValue)>,
    /// The staff tiles and the dialog one of them opened.
    pub(super) staff: StaffState,
    /// A voice chosen this frame, for the caller to move the cursor.
    pending_voice: Option<usize>,
    /// The bend and whammy editors and the effects shown.
    pub(super) effects: EffectsState,
}

impl Default for EditPaletteState {
    fn default() -> Self {
        EditPaletteState {
            value: 4,
            dots: 0,
            tuplet: None,
            tuplet_dialog: None,
            followed: None,
            staff: StaffState::default(),
            pending_voice: None,
            effects: EffectsState::default(),
        }
    }
}

impl EditPaletteState {
    fn duration(&self) -> Option<NoteValue> {
        NoteValue::new(self.value, self.dots, self.tuplet).ok()
    }

    /// Shows the length of the cursor's beat, as Guitar Pro does: when the cursor comes
    /// to another beat, or its beat's length changes (an undo), the palette's value, dots
    /// and tuplet become the beat's. An empty placeholder beat keeps the palette's choice,
    /// so the length chosen for entering notes stays while the cursor steps on.
    fn follow_cursor(&mut self, snapshot: &PaletteSnapshot) {
        let Some(current) = snapshot.cursor_value else {
            return;
        };
        if self.followed == Some(current) {
            return;
        }
        let (_, value) = current;
        self.value = value.value();
        self.dots = value.dots();
        self.tuplet = value.tuplet();
        self.followed = Some(current);
    }

    /// The hand whose fingering window is open, if one is.
    pub(super) fn finger_hand(&self) -> Option<Hand> {
        self.effects.finger_hand()
    }

    /// A finger chosen with a key while a fingering window is open.
    pub(super) fn choose_finger(&mut self, finger: Option<Finger>) {
        self.effects.choose_finger(finger);
    }

    /// Whether an open editor takes the keys (the fingering windows do not).
    pub(super) fn takes_keys(&self) -> bool {
        self.effects.takes_keys()
    }
}

/// The song data the palette shows, taken before the widgets run.
pub(super) struct PaletteSnapshot {
    pub(super) cursor: Cursor,
    pub(super) selection: Option<Selection>,
    /// Every cursor, the main one first, and whether there are several: then the notes
    /// under them are meant (or their whole beats), each by itself and not as a run.
    pub(super) cursors: Vec<Cursor>,
    pub(super) several: bool,
    pub(super) beats: Vec<BeatPosition>,
    /// Each beat's written note value, in the order of `beats` (`None` for a missing beat).
    /// Dot and tuplet choices change this value instead of the palette's, so toggling a
    /// tuplet on and off leaves the notes as they were.
    pub(super) beat_values: Vec<Option<NoteValue>>,
    /// The cursor's beat and its written length, unless it is a placeholder (an empty
    /// beat, or a rest alone in its bar).
    pub(super) cursor_value: Option<(BeatPosition, NoteValue)>,
    /// The selected beats without notes (rests and empty beats).
    pub(super) silent_beats: Vec<BeatPosition>,
    /// The target beats that are rests.
    pub(super) rest_beats: Vec<BeatPosition>,
    /// Whether the last edit made the target beats rests (from the rest tile), so another
    /// click on it undoes that and brings their notes back.
    pub(super) rest_was_last: bool,
    pub(super) measure: MeasureIndex,
    pub(super) tempo: Option<u32>,
    pub(super) time_signature: Option<gscore_model::TimeSignature>,
    pub(super) key: Option<gscore_model::KeySignature>,
    /// The score shows the sounding notes (the page setup's).
    pub(super) concert_tone: bool,
    /// The clef of the cursor's measure (treble for a drum kit).
    pub(super) clef: gscore_model::Clef,
    /// Whether the cursor's measure is in free time.
    pub(super) free_time: bool,
    /// Every measure's bar-repetition (simile) mark in the cursor's track, so a pair is
    /// set and cleared whole.
    pub(super) similes: Vec<Option<gscore_model::SimileMark>>,
    pub(super) section: Option<gscore_model::Section>,
    /// The measure's repeat signs, double barline, break and bars-per-line limit.
    pub(super) repeat: Repeat,
    pub(super) double_bar: bool,
    pub(super) system_break: SystemBreak,
    /// The measure's feel, and the fermata over the cursor's beat.
    pub(super) feel: Feel,
    pub(super) fermata: Option<Fermata>,
    /// When the cursor's beat starts in its measure (whole notes): where a fermata goes.
    pub(super) fermata_at: gscore_model::Duration,
    /// The measure's jumps and codas, and the signs the song's other bars carry.
    pub(super) directions: Vec<gscore_model::Direction>,
    pub(super) directions_elsewhere: Vec<gscore_model::Direction>,
    /// The note on the cursor's string: whether it exists and whether it is a tie.
    pub(super) note_exists: bool,
    pub(super) note_tie: bool,
    /// The places the tie tile changes: the cursor's string, or each of several cursors'.
    pub(super) tie_targets: Vec<(BeatPosition, gscore_model::StringNumber)>,
    /// The note is absent here but an earlier beat plays its string, so a tie can create it
    /// (also across rests and bars).
    pub(super) can_tie_note: bool,
    /// Whether every note of the cursor beat that continues an earlier beat is tied;
    /// `None` when the beat has no note to tie.
    pub(super) beat_tie: Option<bool>,
    /// The cursor beat's text, if it has one.
    pub(super) beat_text: String,
    /// The chord diagram of the beat a diagram goes to (`held.at`), if it has one.
    pub(super) chord: Option<gscore_model::ChordDiagram>,
    /// The track's string count, and the chord the hand holds, for the chord window.
    pub(super) string_count: usize,
    pub(super) held: Held,
    /// The pitches of the track's open strings, the lowest first (none for an instrument
    /// without strings), and its last fret.
    pub(super) open_strings: Vec<gscore_model::Pitch>,
    pub(super) last_fret: u8,
    /// The lyric lines of the cursor's track (every track has its own), for the lyrics
    /// dialog.
    pub(super) lyric_lines: Vec<gscore_model::LyricLine>,
    /// The page layout hides the lyrics.
    pub(super) lyrics_hidden: bool,
    /// The page layout shows chords without their diagrams.
    pub(super) diagrams_hidden: bool,
    /// The kind of instrument, which says how fingers are written.
    pub(super) instrument: gscore_model::InstrumentKind,
    /// The cursor's track, whose lyrics the lyrics dialog edits.
    pub(super) lyric_track: TrackIndex,
    pub(super) lyric_track_name: String,
    /// How many measures the song has (for the lyrics dialog's start).
    pub(super) measure_count: usize,
    /// The cursor note's effects, and the cursor beat's.
    pub(super) note_state: Option<NoteState>,
    /// When the cursor note is held through ties (over barlines): the bend over the whole
    /// held note, and where each tied note starts (shares of its length), for the bend
    /// editor. `None` for a note that is not tied.
    pub(super) held_bend: Option<(Option<gscore_model::BendShape>, Vec<f32>)>,
    pub(super) beat_state: Option<BeatState>,
    /// Every note in the selected beats: where it is and which string.
    pub(super) note_targets: Vec<(BeatPosition, gscore_model::StringNumber)>,
    /// Whether the song is in the multivoice mode.
    pub(super) multi_voice: bool,
    /// Why the cursor's voice cannot be swapped with each voice, if so.
    pub(super) swap_problems: [Option<String>; 4],
    /// What merges every voice after the first, and the voices 2 to 4, into voice 1, each with
    /// why there is nothing to do, if so.
    pub(super) voice_clears: [(Command, Option<String>); 4],
    /// What moves the cursor's note, or the selected notes, to the higher and to the lower
    /// string, at the same pitch and then on the same fret, each with why it cannot be done,
    /// if so.
    pub(super) string_moves: [(Command, Option<String>); 4],
    /// The effects of each of those notes, in the same order.
    pub(super) target_states: Vec<NoteState>,
    /// The effects of each selected beat, in the order of `beats`.
    pub(super) beat_states: Vec<BeatState>,
    /// By track of the selected beats: the stretch they are played over, and whether the
    /// sustain pedal is held down all through it.
    pub(super) pedals: Vec<(TrackIndex, PedalSpan, bool)>,
    /// The cursor's track shows a standard notation staff, the only one whose stems can be
    /// turned: a tab's hang below it, as in Guitar Pro.
    pub(super) stems_turn: bool,
    /// The selected beats' dynamics and the one in effect at the cursor.
    pub(super) dynamics: DynamicsSnapshot,
}

/// A selection of more notes is only checked when it is moved: this runs with every frame.
const CHECKED_NOTES: usize = 64;

impl PaletteSnapshot {
    /// The move to the higher or to the lower string, and why it cannot be done.
    pub(super) fn string_move(&self, step: StringStep) -> &(Command, Option<String>) {
        let [up, down, up_on_fret, down_on_fret] = &self.string_moves;
        match (step.higher, step.keep_fret) {
            (true, false) => up,
            (false, false) => down,
            (true, true) => up_on_fret,
            (false, true) => down_on_fret,
        }
    }

    /// Whether the cursor, one of several or the selection is on a note.
    fn has_notes_to_move(&self) -> bool {
        !self.note_targets.is_empty()
            && (self.selection.is_some() || self.note_exists || self.several)
    }

    /// Why the cursor's voice cannot be swapped with `to`; `None` when it can.
    pub(super) fn swap_problem(&self, to: VoiceIndex) -> Option<&str> {
        self.swap_problems.get(to.get())?.as_deref()
    }

    /// What `editor`'s cursors or its selection are on.
    pub(super) fn of_editor(editor: &gscore_edit::TabEditor) -> Self {
        Self::build(
            editor.song(),
            editor.cursor(),
            editor.selection(),
            Some(editor).filter(|editor| editor.has_several_cursors()),
        )
    }

    /// What the palette acts on in `tab` (see [`palette_position`]).
    pub(super) fn of_tab(playback: &crate::playback::Playback, tab: &super::tab::Tab) -> Self {
        let editor = tab.document.editor();
        let (cursor, selection) = palette_position(playback, tab);
        if cursor == editor.cursor() && selection == editor.selection() {
            Self::of_editor(editor)
        } else {
            Self::of(tab.document.song(), cursor, selection)
        }
    }

    pub(super) fn of(song: &Song, cursor: Cursor, selection: Option<Selection>) -> Self {
        Self::build(song, cursor, selection, None)
    }

    /// The snapshot at `cursor` or `selection`, or at the cursors of `several`.
    fn build(
        song: &Song,
        cursor: Cursor,
        selection: Option<Selection>,
        several: Option<&gscore_edit::TabEditor>,
    ) -> Self {
        let cursors = several.map_or_else(|| vec![cursor], |editor| editor.cursors());
        let beats = match several {
            Some(editor) => {
                let mut beats = editor.cursor_beats();
                beats.retain(|at| song.beat(*at).is_some());
                beats
            }
            None => selected_beats(song, cursor, selection),
        };
        // Of the beats, only the notes on the cursors' strings. The cursor alone means its
        // note, or the whole chord from a string the chord does not use; a selection means
        // all notes of its beats.
        let on_note = || {
            let beat = song.beat(cursor.position());
            beat.is_some_and(|beat| {
                let mut strings = beat.notes().filter_map(|note| note.string().ok());
                strings.any(|string| string.get() == cursor.string)
            })
        };
        let only_strings = match several {
            Some(editor) => !editor.cursors_take_beats(),
            None => selection.is_none() && on_note(),
        };
        let several = several.is_some();
        let meant = |at: BeatPosition, string: gscore_model::StringNumber| {
            !only_strings
                || cursors
                    .iter()
                    .any(|own| own.position() == at && own.string == string.get())
        };
        let measure = cursor.measure;
        let track = song.track(cursor.track);
        let time_signature = track
            .and_then(|track| track.measure(measure))
            .and_then(|measure| measure.time_signature().ok());
        let beat = song.beat(cursor.position());
        let note = beat.as_ref().and_then(|beat| {
            beat.notes()
                .find(|note| note.string().ok().map(|s| s.get()) == Some(cursor.string))
        });
        let state_of = |at: BeatPosition, note: &gscore_model::NoteView<'_>| {
            let staff = song.staff(at.track, at.staff);
            let key = song.key_signature(at.measure).map_or(0, |key| key.key);
            NoteState::of(note, staff.map(|staff| (staff, key)))
        };
        let note_state = note.as_ref().map(|note| state_of(cursor.position(), note));
        let held_bend = gscore_model::StringNumber::new(cursor.string)
            .ok()
            .filter(|_| note.is_some())
            .and_then(|string| {
                let pieces = song.held_note(cursor.position(), string);
                let total: f64 = pieces.iter().map(|piece| piece.length).sum();
                if pieces.len() < 2 || total <= 0.0 {
                    return None;
                }
                let mut offset = 0.0;
                let divisions = pieces
                    .iter()
                    .take(pieces.len().saturating_sub(1))
                    .map(|piece| {
                        offset += piece.length;
                        #[allow(clippy::cast_possible_truncation)]
                        let share = (offset / total) as f32;
                        share
                    })
                    .collect();
                Some((song.held_bend(cursor.position(), string), divisions))
            });
        let beat_state = beat.as_ref().map(BeatState::of);
        let tie_state = |cursor: &Cursor| {
            let string = gscore_model::StringNumber::new(cursor.string).ok()?;
            let tied = song.note_tie_state(cursor.position(), string)?;
            Some(((cursor.position(), string), tied))
        };
        let ties: Vec<_> = cursors.iter().filter_map(tie_state).collect();
        let beat_tie = if several {
            let mut ties = beats.iter().filter_map(|at| song.beat_tie_state(*at));
            let first = ties.next();
            first.map(|first| first && ties.all(|tied| tied))
        } else {
            song.beat_tie_state(cursor.position())
        };
        let beat_text = beat
            .as_ref()
            .map(|beat| beat.text().to_owned())
            .unwrap_or_default();
        let string_count = track.map_or(6, |track| track.string_count()).max(1);
        let last_fret = track.map_or(24, |track| track.fret_count());
        let open_strings: Vec<_> = track
            .filter(|track| track.instrument_kind() == gscore_model::InstrumentKind::Strings)
            .map(|track| {
                let strings = (1..=string_count).rev();
                let open = strings.filter_map(|string| {
                    let string =
                        gscore_model::StringNumber::new(u8::try_from(string).ok()?).ok()?;
                    let fret = gscore_model::Fret::new(0).ok()?;
                    track.sounding_pitch_at(string, fret).ok()
                });
                open.collect()
            })
            .unwrap_or_default();
        let held = Held::of(song, cursor, &beats);
        let lyric_lines = song.lyric_lines(cursor.track);
        let measure_count = song.measure_count();
        let mut note_targets = Vec::new();
        let mut target_states = Vec::new();
        let mut beat_states = Vec::new();
        for at in &beats {
            if let Some(beat) = song.beat(*at) {
                beat_states.push(BeatState::of(&beat));
                for note in beat.notes() {
                    if let Ok(string) = note.string()
                        && meant(*at, string)
                    {
                        note_targets.push((*at, string));
                        target_states.push(state_of(*at, &note));
                    }
                }
            }
        }
        let mut pedals: Vec<(TrackIndex, PedalSpan, bool)> = Vec::new();
        for of_track in beats.chunk_by(|a, b| a.track == b.track && !several) {
            if let Some((at, span)) = of_track
                .first()
                .zip(gscore_edit::pedal_span_of(song, of_track))
            {
                pedals.push((at.track, span, song.pedal_is_held(at.track, span)));
            }
        }
        let string_moves = [
            StringStep::HIGHER,
            StringStep::LOWER,
            StringStep::HIGHER.on_same_fret(),
            StringStep::LOWER.on_same_fret(),
        ]
        .map(|step| {
            let command = if several && !note_targets.is_empty() {
                Command::string_moves(song, &note_targets, step)
            } else {
                Command::string_move(cursor, selection, step)
            };
            let one = selection.is_none() && !several;
            let why = if note_targets.is_empty() || one && note.is_none() {
                Some(super::command_windows::NEEDS_NOTE.to_owned())
            } else if note_targets.len() > CHECKED_NOTES {
                None
            } else if several {
                let problem = song.string_move_problem(&note_targets, step);
                problem.map(|error| error.to_string())
            } else {
                command.string_move_problem(song)
            };
            (command, why)
        });
        let dynamics = DynamicsSnapshot::of(song, &beats);
        let beat_values = beats
            .iter()
            .map(|at| song.beat(*at).and_then(|beat| beat.note_value().ok()))
            .collect();
        let measure_view = track.and_then(|track| track.measure(measure));
        let silent_beats = beats
            .iter()
            .copied()
            .filter(|at| {
                song.beat(*at)
                    .is_some_and(|beat| beat.notes().next().is_none())
            })
            .collect();
        let rest_beats = beats
            .iter()
            .copied()
            .filter(|at| {
                song.beat(*at)
                    .is_some_and(|beat| beat.kind() == gscore_model::BeatKind::Rest)
            })
            .collect();
        // A placeholder takes no length over: an empty beat, or the rest filling a bar
        // alone (a new bar's).
        let alone = song
            .measure_at(cursor.position())
            .and_then(|measure| measure.voice(cursor.voice))
            .is_some_and(|voice| voice.beats().len() == 1);
        // A fermata stands over the cursor's beat.
        let fermata_at = song
            .beat_onset(cursor.position())
            .ok()
            .flatten()
            .unwrap_or(gscore_model::Duration::ZERO);
        let cursor_value = beat
            .as_ref()
            .filter(|beat| match beat.kind() {
                gscore_model::BeatKind::Empty => false,
                gscore_model::BeatKind::Rest => !alone,
                gscore_model::BeatKind::Normal => true,
            })
            .and_then(|beat| beat.note_value().ok())
            .map(|value| (cursor.position(), value));
        PaletteSnapshot {
            cursor,
            cursors,
            several,
            beats,
            beat_values,
            cursor_value,
            silent_beats,
            rest_beats,
            rest_was_last: false,
            measure,
            tempo: song
                .tempo_change(measure)
                .or_else(|| (measure.get() == 0).then(|| song.tempo())),
            time_signature,
            key: song.key_signature(measure),
            concert_tone: song.page_setup().concert_tone,
            clef: track
                .and_then(|track| track.shown_clef(measure))
                .unwrap_or(gscore_model::Clef::Treble),
            free_time: song.free_time(measure).unwrap_or(false),
            similes: track.map_or_else(Vec::new, |track| {
                track
                    .measures()
                    .map(|measure| measure.simile_mark())
                    .collect()
            }),
            section: song.section(measure),
            repeat: song.repeat(measure).unwrap_or_default(),
            double_bar: song.double_bar(measure).unwrap_or(false),
            system_break: measure_view.map_or(SystemBreak::None, |view| view.system_break()),
            feel: song.feel(measure).unwrap_or_default(),
            fermata: song.fermata_at(measure, fermata_at),
            fermata_at,
            directions: song.directions(measure),
            directions_elsewhere: directions_elsewhere(song, measure),
            note_exists: note.is_some() && !several,
            note_tie: !ties.is_empty() && ties.iter().all(|(_, tied)| *tied),
            can_tie_note: !ties.is_empty(),
            tie_targets: if several {
                ties.into_iter().map(|(target, _)| target).collect()
            } else {
                let string = gscore_model::StringNumber::new(cursor.string).ok();
                string
                    .map(|string| (cursor.position(), string))
                    .into_iter()
                    .collect()
            },
            beat_tie,
            beat_text,
            chord: song.beat(held.at).and_then(|beat| beat.chord_diagram()),
            string_count,
            held,
            open_strings,
            last_fret,
            lyric_lines,
            lyrics_hidden: song.page_setup().lyrics == gscore_model::LyricPlace::Hidden,
            diagrams_hidden: !song.page_setup().diagrams,
            instrument: track.map_or(gscore_model::InstrumentKind::Strings, |track| {
                track.instrument_kind()
            }),
            lyric_track: cursor.track,
            lyric_track_name: track.map_or_else(String::new, |track| track.name().to_owned()),
            measure_count,
            note_state,
            held_bend,
            beat_state,
            note_targets,
            multi_voice: song.multi_voice(),
            swap_problems: [0, 1, 2, 3].map(|to| {
                Command::voice_swap(cursor, selection, VoiceIndex::new(to)).voice_problem(song)
            }),
            voice_clears: [None, Some(1), Some(2), Some(3)].map(|voice| {
                let voice = voice.map(VoiceIndex::new);
                let command = Command::voice_clear(song, cursor, selection, voice);
                let why = command.voice_problem(song);
                (command, why)
            }),
            selection,
            string_moves,
            target_states,
            beat_states,
            pedals,
            stems_turn: track.is_some_and(|track| shows_notation(&track, track.staves())),
            dynamics,
        }
    }
}

/// Whether `track` has a standard notation staff when it shows `staves`: drums always do.
fn shows_notation(track: &TrackView<'_>, staves: TrackStaves) -> bool {
    track.is_percussion() || staves.notation()
}

impl PaletteSnapshot {
    /// The same with the staves the score of `tab` shows: a score view has its own.
    pub(super) fn in_score_of(mut self, tab: &super::tab::Tab) -> Self {
        let score = tab.shown_score(true);
        let own = score.staves.iter().find(|(at, _)| *at == self.lyric_track);
        if let Some((at, staves)) = own
            && let Some(track) = tab.document.song().track(*at)
        {
            self.stems_turn = shows_notation(&track, *staves);
        }
        self
    }
}

/// The cursor and selection the palette shows: the playing cursor is ignored, so the
/// palette stays on the note chosen before playback started.
pub(super) fn palette_position(
    playback: &crate::playback::Playback,
    tab: &super::tab::Tab,
) -> (Cursor, Option<Selection>) {
    let current = || {
        (
            tab.document.editor().cursor(),
            tab.document.editor().selection(),
        )
    };
    if playback.state() == gscore_play::PlayState::Playing {
        tab.palette_anchor.unwrap_or_else(current)
    } else {
        current()
    }
}

/// The double barline that goes before a new section: on the bar before the one `command`
/// names, as part of the same undo step. `None` when the bar already had a section (it is
/// only renamed), at the song's start, and where the barline is double or a repeat sign.
pub(super) fn section_barline(song: &Song, command: &Command) -> Option<Command> {
    let Command::SetSection { measure, .. } = command else {
        return None;
    };
    let before = MeasureIndex::new(measure.get().checked_sub(1)?);
    let plain = song.section(*measure).is_none()
        && song.double_bar(before) == Some(false)
        && song.repeat(before)?.end_repeats.is_none()
        && !song.repeat(*measure)?.start;
    plain.then_some(Command::SetDoubleBar {
        measure: before,
        double_bar: true,
    })
}

impl GuitarScoreApp {
    /// The left panel: the edit palette.
    pub(super) fn edit_palette(&mut self, ui: &mut egui::Ui) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let shown_tracks = tab.shown_tracks();
        // The chosen voice's button in the cursor's color, where the page has it too.
        let told_apart = super::voices::told_apart(tab, &shown_tracks);
        let document = &tab.document;
        let mut snapshot = PaletteSnapshot::of_tab(&self.playback, tab).in_score_of(tab);
        let cursor = snapshot.cursor;
        snapshot.rest_was_last = rest_was_last(&snapshot, document.editor().last_command());
        // With several tracks shown, the line breaks are the multitrack layout's.
        snapshot.system_break = super::score_view::shown_break(
            document.song(),
            cursor.track,
            cursor.measure,
            &shown_tracks,
        );

        tab.edit_palette.follow_cursor(&snapshot);
        let step_entry = document.editor().step_entry();
        let mut mode = None;
        let mut commands: Vec<Command> = Vec::new();
        // A beat to play although nothing changed (its dynamic chosen again).
        let mut heard = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let keymap = &self.keymap;
                let hint = |action: ActionId| key_hint(keymap, action);
                let layouts = self.score_views.is_some();
                mode = score_tiles(ui, step_entry, self.view.design_mode, layouts, &hint);
                let open_text = tab.edit_palette.effects.open_text();
                let beat_text = edit_staff::section(
                    ui,
                    &mut tab.edit_palette.staff,
                    open_text,
                    &snapshot,
                    &hint,
                    &mut commands,
                );
                if beat_text == Some(ActionId::EditBeatText) {
                    tab.edit_palette.effects.toggle_beat_text(&snapshot);
                } else if beat_text == Some(ActionId::EditLyrics) {
                    tab.edit_palette.effects.toggle_lyrics(&snapshot);
                }
                style::section(ui, "note_input", "Note input", |ui| {
                    note_length(ui, &mut tab.edit_palette, &snapshot, &hint, &mut commands);
                    beat_buttons(ui, &mut tab.edit_palette, &snapshot, &hint, &mut commands);
                });
                edit_dynamics::section(ui, &snapshot, &hint, &mut commands, &mut heard);
                let palette = &mut tab.edit_palette;
                let voices = VoiceRow {
                    told_apart,
                    chosen: &mut palette.pending_voice,
                    alone: &mut tab.one_voice,
                    highlights: &mut self.view.highlights,
                };
                palette
                    .effects
                    .panel(ui, &snapshot, voices, &hint, &mut commands);
            });
        // New beats past the cursor take the palette's length; a voice choice is a cursor
        // move, which no command expresses. Both are read before the commands run.
        let duration = tab.edit_palette.duration();
        let pending_voice = tab.edit_palette.pending_voice.take();
        // The tile that moves notes to another voice knows one place: at several cursors the
        // editor does it, as for the key.
        let moved = commands.iter().find_map(|command| match command {
            Command::MoveToVoice { to, .. } if snapshot.several => Some(VoiceAction::Move(*to)),
            _ => None,
        });
        let moved = gscore_edit::ACTIONS
            .iter()
            .find(|info| moved.is_some() && info.action.voice_action() == moved);
        if let Some(info) = moved {
            let ctx = ui.ctx().clone();
            self.perform_action(gscore_edit::Action::Plain(info.action), &ctx);
        } else {
            self.apply_commands(commands);
        }
        match mode {
            Some(ModeTile::Switch(id)) => {
                let ctx = ui.ctx().clone();
                self.perform_action(gscore_edit::Action::Plain(id), &ctx);
            }
            Some(ModeTile::Layouts) if self.score_views.is_some() => self.score_views = None,
            Some(ModeTile::Layouts) => self.open_score_views(),
            None => {}
        }
        if let Some(at) = heard {
            self.preview_beat(at);
        }
        if let Some(duration) = duration
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            tab.document.editor_mut().set_entry_value(duration);
        }
        if let Some(voice) = pending_voice {
            self.click_voice(VoiceIndex::new(voice));
        }
    }

    /// Runs a palette action from a key, exactly like a click on its tile.
    pub(super) fn run_palette_action(&mut self, action: ActionId) {
        let Some(snapshot) = self.key_snapshot() else {
            return;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        // Of many notes the snapshot does not know whether any can go.
        if let Some(step) = action.string_step()
            && tab
                .document
                .song()
                .notes_to_move(&snapshot.note_targets, step)
                .is_empty()
        {
            return;
        }
        let commands = run_key(&mut tab.edit_palette, &snapshot, action);
        let duration = tab.edit_palette.duration();
        self.apply_commands(commands);
        if let Some(duration) = duration
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            tab.document.editor_mut().set_entry_value(duration);
        }
    }

    /// The edits a palette action would make now; none for one that opens a window.
    pub(super) fn palette_action_edits(&self, action: ActionId) -> Vec<Command> {
        let (Some(snapshot), Some(tab)) = (self.key_snapshot(), self.tabs.get(self.active)) else {
            return Vec::new();
        };
        // On a copy: the tiles and their windows stay as they are.
        let mut state = EditPaletteState {
            value: tab.edit_palette.value,
            dots: tab.edit_palette.dots,
            tuplet: tab.edit_palette.tuplet,
            followed: tab.edit_palette.followed,
            ..Default::default()
        };
        run_key(&mut state, &snapshot, action)
    }

    /// What a palette action from a key acts on.
    fn key_snapshot(&self) -> Option<PaletteSnapshot> {
        let tab = self.tabs.get(self.active)?;
        let document = &tab.document;
        let mut snapshot = PaletteSnapshot::of_tab(&self.playback, tab).in_score_of(tab);
        snapshot.rest_was_last = rest_was_last(&snapshot, document.editor().last_command());
        Some(snapshot)
    }

    /// The bend or whammy editor, while one is open. It floats over the app, so it shows
    /// even when the palette is hidden or its section folded.
    pub(super) fn show_shape_editors(&mut self, ctx: &egui::Context) {
        if !self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.edit_palette.effects.is_editing())
        {
            return;
        }
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let document = &tab.document;
        let snapshot = PaletteSnapshot::of_tab(&self.playback, tab);
        let mut commands = Vec::new();
        let mut trial = Vec::new();
        let chord_window =
            |settings: &crate::Settings| (settings.jazz_chords, settings.chords_folded);
        let before = chord_window(&self.settings);
        tab.edit_palette.effects.show_editors(
            ctx,
            &snapshot,
            document.song(),
            &mut self.settings,
            &mut commands,
            &mut trial,
        );
        if chord_window(&self.settings) != before {
            self.save_settings();
        }
        self.apply_commands(commands);
        self.listen_to(&trial);
        self.show_lyrics_preview();
    }

    /// Shows the lyrics dialog's text in the score as it is typed, one undo step per line;
    /// Cancel takes the dialog's changes back.
    fn show_lyrics_preview(&mut self) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let Some(preview) = tab.edit_palette.effects.take_lyrics_preview() else {
            return;
        };
        match preview {
            LyricsPreview::Show(command) => {
                let depth = tab.document.editor().undo_depth();
                tab.edit_palette.effects.note_lyrics_undo_start(depth);
                let closing = !tab.edit_palette.effects.lyrics_open();
                self.apply_command(command, true);
                if closing && let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.document.editor_mut().break_merge();
                }
            }
            LyricsPreview::Done => tab.document.editor_mut().break_merge(),
            LyricsPreview::Revert(depth) => {
                // Only the dialog's own steps, newest first: an edit made meanwhile stays.
                while self.tabs.get(self.active).is_some_and(|tab| {
                    tab.document.editor().undo_depth() > depth
                        && matches!(
                            tab.document.editor().last_command(),
                            Some(Command::SetLyricLine { .. })
                        )
                }) {
                    self.apply_command(Command::Undo, false);
                }
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.document.editor_mut().break_merge();
                }
            }
        }
    }

    /// The tuplet dialog, while it is open. OK sets the palette's tuplet and the length of
    /// the selected beats; Remove takes the tuplet off them.
    pub(super) fn show_tuplet_dialog(&mut self, ctx: &egui::Context) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.edit_palette.tuplet_dialog.is_none() {
            return;
        }
        let snapshot = PaletteSnapshot::of_tab(&self.playback, tab);
        let state = &mut tab.edit_palette;
        let Some(dialog) = &mut state.tuplet_dialog else {
            return;
        };
        let tuplet = match dialog.show(ctx) {
            Outcome::Open | Outcome::Listen => return,
            Outcome::Cancel => {
                state.tuplet_dialog = None;
                return;
            }
            Outcome::Apply => dialog.tuplet(),
            Outcome::Remove => None,
        };
        state.tuplet_dialog = None;
        state.tuplet = tuplet;
        let mut commands = Vec::new();
        apply_tuplet(state, &snapshot, &mut commands);
        let duration = state.duration();
        self.apply_commands(commands);
        if let Some(duration) = duration
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            tab.document.editor_mut().set_entry_value(duration);
        }
    }

    /// The staff dialog, while one is open. It floats over the app, so it shows even when
    /// the palette is hidden or its section folded.
    pub(super) fn show_staff_dialogs(&mut self, ctx: &egui::Context) {
        if !self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.edit_palette.staff.is_open())
        {
            return;
        }
        let mut commands = Vec::new();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.edit_palette.staff.show_dialog(ctx, &mut commands);
            let barline = commands
                .iter()
                .find_map(|command| section_barline(tab.document.song(), command));
            commands.extend(barline);
        }
        self.apply_commands(commands);
    }

    /// Applies one command, or a batch for several beats (one undo step).
    pub(super) fn apply_commands(&mut self, mut commands: Vec<Command>) {
        let heard = commands.iter().find_map(super::editing::preview_target);
        self.apply_commands_quietly(&mut commands);
        // An effect or dynamic chosen in the palette is heard on its beat.
        if let Some(at) = heard {
            self.preview_beat(at);
        }
    }

    /// Applies the commands without playing anything.
    fn apply_commands_quietly(&mut self, commands: &mut Vec<Command>) {
        match commands.len() {
            0 => {}
            1 => {
                if let Some(command) = commands.pop() {
                    self.apply_command(command, false);
                }
            }
            _ => self.apply_command(
                Command::Batch {
                    commands: std::mem::take(commands),
                },
                false,
            ),
        }
    }

    /// The start of a selection for playback: its first beat with a note, else its first
    /// beat (for a measure selection, in the shown track). `None` without a selection.
    pub(super) fn selection_start(&self) -> Option<BeatPosition> {
        let document = self.tabs.get(self.active).map(|tab| &tab.document)?;
        let cursor = document.editor().cursor();
        let song = document.song();
        let selection = document.editor().selection()?;
        if let Selection::Measures { track, .. } = selection {
            return Some(BeatPosition {
                staff: gscore_model::StaffIndex::new(0),
                track: track.unwrap_or(cursor.track),
                measure: selection.first_measure(),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            });
        }
        let positions = selection.positions(song);
        positions
            .iter()
            .copied()
            .find(|at| {
                song.beat(*at)
                    .is_some_and(|beat| beat.notes().next().is_some())
            })
            .or_else(|| positions.first().copied())
    }
}

/// Runs a palette action on the tiles' `state`: the edits it makes, or it opens a window.
fn run_key(
    state: &mut EditPaletteState,
    snapshot: &PaletteSnapshot,
    action: ActionId,
) -> Vec<Command> {
    // A key acts on the length the palette shows: the cursor beat's.
    state.follow_cursor(snapshot);
    let value = match action {
        ActionId::NoteWhole => Some(1),
        ActionId::NoteHalf => Some(2),
        ActionId::NoteQuarter => Some(4),
        ActionId::NoteEighth => Some(8),
        ActionId::NoteSixteenth => Some(16),
        ActionId::NoteThirtySecond => Some(32),
        ActionId::NoteSixtyFourth => Some(64),
        _ => None,
    };
    let length = match (value, action) {
        (Some(value), _) => {
            state.value = value;
            Some(LengthChange::Value)
        }
        (None, ActionId::ToggleDot) => {
            toggle_dots(state, 1);
            Some(LengthChange::Dots)
        }
        (None, ActionId::ToggleDoubleDot) => {
            toggle_dots(state, 2);
            Some(LengthChange::Dots)
        }
        (None, ActionId::TupletThree) => {
            toggle_tuplet(state, (3, 2));
            Some(LengthChange::Tuplet)
        }
        (None, ActionId::TupletFive) => {
            toggle_tuplet(state, (5, 4));
            Some(LengthChange::Tuplet)
        }
        (None, ActionId::TupletSeven) => {
            toggle_tuplet(state, (7, 4));
            Some(LengthChange::Tuplet)
        }
        (None, ActionId::TupletSix) => {
            toggle_tuplet(state, (6, 4));
            Some(LengthChange::Tuplet)
        }
        (None, ActionId::TupletOther) => {
            state.tuplet_dialog = Some(TupletDialog::new(state.tuplet));
            None
        }
        _ => None,
    };
    let mut commands = Vec::new();
    if let Some(change) = length {
        match change {
            LengthChange::Value => apply_duration(state, snapshot, &mut commands),
            LengthChange::Dots => apply_dots(state, snapshot, &mut commands),
            LengthChange::Tuplet => apply_tuplet(state, snapshot, &mut commands),
        }
    } else if action == ActionId::MakeRest {
        commands = rest_commands(state, snapshot);
    } else if action == ActionId::ToggleTie {
        commands = tie_commands(snapshot);
    } else if action == ActionId::TieBeat {
        commands = tie_beat_commands(snapshot);
    } else if let Some(step) = action.string_step() {
        // Each note goes as far as it can. When none can, nothing happens; the tile's
        // tooltip says why.
        let (command, why) = snapshot.string_move(step);
        if why.is_none() {
            commands = vec![command.clone()];
        }
    } else if action == ActionId::EditBeatText {
        state.effects.open_beat_text(snapshot);
    } else if action == ActionId::EditSection {
        // Guitar Pro's Edit Section: the dialog starts with the bar's own title and
        // colour, or blank when the bar starts none.
        state
            .staff
            .open_dialog(edit_staff::Dialog::Section, snapshot);
    } else if action == ActionId::KeySignature {
        state.staff.open_dialog(edit_staff::Dialog::Key, snapshot);
    } else if action == ActionId::TimeSignature {
        state.staff.open_dialog(edit_staff::Dialog::Time, snapshot);
    } else if action == ActionId::Fermata {
        state
            .staff
            .open_dialog(edit_staff::Dialog::Fermata, snapshot);
    } else if action == ActionId::EditLyrics {
        state.effects.open_lyrics(snapshot);
    } else if action == ActionId::EditChordDiagram {
        state.effects.open_chord(snapshot);
    } else if action == ActionId::EditLeftFinger {
        state.effects.open_finger(snapshot, Hand::Left);
    } else if action == ActionId::EditRightFinger {
        state.effects.open_finger(snapshot, Hand::Right);
    } else if action == ActionId::ToggleBend {
        // Like a click on the bend or whammy tile: the editor opens.
        state.effects.open_bend(snapshot);
    } else if action == ActionId::ToggleWhammy {
        state.effects.open_whammy(snapshot);
    } else if action == ActionId::GraceNote {
        state.effects.open_grace(snapshot);
    } else if action == ActionId::TrillOther {
        state.effects.open_trill(snapshot);
    } else if action == ActionId::TremoloOther {
        state.effects.open_tremolo(snapshot);
    } else if action == ActionId::EditBarre {
        state.effects.open_barre(snapshot);
    } else if action == ActionId::ToggleRasgueado {
        state.effects.open_rasgueado(snapshot);
    } else if let Some((kind, direction)) =
        super::edit_effects::fx_item(action).and_then(|item| item.fx.stroke_target())
    {
        state.effects.open_stroke(snapshot, kind, direction);
    } else if let Some(item) = super::edit_effects::fx_item(action) {
        commands = super::edit_effects::fx_commands(item.fx, snapshot);
    }
    commands
}

/// Note lengths, dots and tuplets as tiles; choosing one sets the length of the selected
/// beats and of the notes entered next.
fn note_length(
    ui: &mut egui::Ui,
    state: &mut EditPaletteState,
    snapshot: &PaletteSnapshot,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 3.0);
        for value in NOTE_VALUES {
            let label = note_value_label(value);
            let tip = format!(
                "{} note{}",
                note_value_name(value),
                hint(value_action(value))
            );
            let chosen = state.value == value;
            if tiles::tile(ui, note_face(value), chosen, true, &label, &tip).clicked() {
                state.value = value;
                apply_duration(state, snapshot, commands);
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 3.0);
        for (dots, label, tip, action) in [
            (
                1_u8,
                "Dot",
                "Dotted: half as long again",
                ActionId::ToggleDot,
            ),
            (2, "Double dot", "Double dotted", ActionId::ToggleDoubleDot),
        ] {
            let face = dot_face(dots);
            let tip = format!("{tip}{}", hint(action));
            if tiles::tile(ui, face, state.dots == dots, true, label, &tip).clicked() {
                toggle_dots(state, dots);
                apply_dots(state, snapshot, commands);
            }
        }
        ui.add_space(6.0);
        for (enters, times) in TUPLETS {
            let text = enters.to_string();
            let label = tuplet_name(enters, times);
            let tip = format!(
                "{label}: {enters} in the time of {times}{}",
                hint(tuplet_action(enters))
            );
            let on = state.tuplet == Some((enters, times));
            let face = Face::TupletBracket {
                text: &text,
                letters: false,
                more: false,
            };
            if tiles::wide_tile(ui, face, on, true, &label, &tip).clicked() {
                toggle_tuplet(state, (enters, times));
                apply_tuplet(state, snapshot, commands);
            }
        }
        // Any other tuplet: the tile shows it when one is chosen, else "n:m".
        let other = state.tuplet.filter(|tuplet| !TUPLETS.contains(tuplet));
        let text = other.map_or_else(|| "n:m".to_owned(), |(n, m)| format!("{n}:{m}"));
        let face = Face::TupletBracket {
            text: &text,
            letters: other.is_none(),
            more: true,
        };
        let tip = format!(
            "Tuplet…: any number of notes in the time of another{}",
            hint(ActionId::TupletOther)
        );
        let on = other.is_some() || state.tuplet_dialog.is_some();
        if tiles::wide_tile(ui, face, on, true, "Tuplet…", &tip).clicked() {
            state.tuplet_dialog = match state.tuplet_dialog {
                Some(_) => None,
                None => Some(TupletDialog::new(state.tuplet)),
            };
        }
    });
}

/// The palette action of a note value.
fn value_action(value: u16) -> ActionId {
    match value {
        1 => ActionId::NoteWhole,
        2 => ActionId::NoteHalf,
        4 => ActionId::NoteQuarter,
        8 => ActionId::NoteEighth,
        16 => ActionId::NoteSixteenth,
        32 => ActionId::NoteThirtySecond,
        _ => ActionId::NoteSixtyFourth,
    }
}

/// The palette action of a tuplet tile, by how many notes it has.
fn tuplet_action(enters: u8) -> ActionId {
    match enters {
        3 => ActionId::TupletThree,
        _ => ActionId::TupletSix,
    }
}

/// The name of a tuplet tile.
fn tuplet_name(enters: u8, times: u8) -> String {
    match (enters, times) {
        (3, 2) => "Triplet".to_owned(),
        (6, 4) => "Sextuplet".to_owned(),
        _ => format!("{enters}:{times}"),
    }
}

/// A dot choice is a toggle: choosing the chosen one again removes the dots.
fn toggle_dots(state: &mut EditPaletteState, dots: u8) {
    state.dots = if state.dots == dots { 0 } else { dots };
}

/// A tuplet choice is a toggle too.
fn toggle_tuplet(state: &mut EditPaletteState, tuplet: (u8, u8)) {
    state.tuplet = if state.tuplet == Some(tuplet) {
        None
    } else {
        Some(tuplet)
    };
}

/// The commands of the rest tile: every selected beat becomes a rest.
///
/// A beat without notes (a rest, such as the whole rest of a new bar, or an empty beat)
/// becomes a rest of the palette's length; beats with notes keep theirs. Where the cursor
/// has no beat yet (an empty GP7 bar), a rest of the palette's length is entered.
fn rest_commands(state: &EditPaletteState, snapshot: &PaletteSnapshot) -> Vec<Command> {
    let duration = state.duration();
    if snapshot.beats.is_empty() {
        return duration
            .map(|duration| Command::InsertBeat {
                at: snapshot.cursor.position(),
                duration,
            })
            .into_iter()
            .collect();
    }
    // A second click on rests the tile just made brings their notes back.
    if snapshot.rest_was_last && snapshot.rest_beats.len() == snapshot.beats.len() {
        return vec![Command::Undo];
    }
    // Every beat becomes a rest; an empty one (a rest too) takes the chosen length.
    let mut batch = Vec::new();
    for &at in &snapshot.beats {
        batch.push(Command::SetBeatRest { at });
        if snapshot.silent_beats.contains(&at)
            && let Some(duration) = duration
        {
            batch.push(Command::SetDuration { at, duration });
        }
    }
    vec![Command::Batch { commands: batch }]
}

/// Whether `last`, the editor's last command, is the rest tile's batch for exactly the
/// snapshot's beats, and they are all rests now (it was not undone).
pub(super) fn rest_was_last(snapshot: &PaletteSnapshot, last: Option<&Command>) -> bool {
    let Some(Command::Batch { commands }) = last else {
        return false;
    };
    let rested: Vec<BeatPosition> = commands
        .iter()
        .filter_map(|command| match command {
            Command::SetBeatRest { at } => Some(*at),
            _ => None,
        })
        .collect();
    let only_rests = commands.iter().all(|command| {
        matches!(
            command,
            Command::SetBeatRest { .. } | Command::SetDuration { .. }
        )
    });
    only_rests
        && !snapshot.beats.is_empty()
        && rested == snapshot.beats
        && snapshot.rest_beats.len() == snapshot.beats.len()
}

/// The commands of the tie-beat tile: every note of the cursor beat is tied to the
/// previous beat, or those ties are removed.
fn tie_beat_commands(snapshot: &PaletteSnapshot) -> Vec<Command> {
    let Some(all_tied) = snapshot.beat_tie else {
        return Vec::new();
    };
    let tie = |at| Command::SetBeatTie { at, tie: !all_tied };
    if snapshot.several {
        return snapshot.beats.iter().copied().map(tie).collect();
    }
    vec![tie(snapshot.cursor.position())]
}

/// The commands of the tie tile: the note of the cursor, or of each, is tied or untied.
fn tie_commands(snapshot: &PaletteSnapshot) -> Vec<Command> {
    if !snapshot.note_exists && !snapshot.can_tie_note {
        return Vec::new();
    }
    let tie = |&(at, string)| Command::SetTie {
        at,
        string,
        tie: !snapshot.note_tie,
    };
    snapshot.tie_targets.iter().map(tie).collect()
}

/// The tile face of one or two augmentation dots.
pub(super) fn dot_face(dots: u8) -> Face<'static> {
    let text = if dots == 1 {
        "\u{E1E7}"
    } else {
        "\u{E1E7}\u{E1E7}"
    };
    Face::Glyph {
        text,
        size: 38.0,
        baseline: 2.0,
    }
}

/// The rest tile: a quarter rest.
pub(super) const REST_FACE: Face<'static> = Face::Glyph {
    text: "\u{E4E5}",
    size: 22.0,
    baseline: 1.0,
};

/// Every note-input tile's face, for the test that they fit their tiles: the regular
/// tiles, then the wide (tuplet) ones.
/// The navigation signs the song's bars other than `measure` carry.
fn directions_elsewhere(song: &Song, measure: MeasureIndex) -> Vec<gscore_model::Direction> {
    gscore_model::Direction::ALL
        .into_iter()
        .filter(|&direction| {
            (0..song.measure_count())
                .map(MeasureIndex::new)
                .any(|other| other != measure && song.has_direction(other, direction))
        })
        .collect()
}

#[cfg(test)]
pub(super) fn faces() -> (Vec<Face<'static>>, Vec<Face<'static>>) {
    let mut regular: Vec<_> = [1, 2, 4, 8, 16, 32, 64]
        .into_iter()
        .map(note_face)
        .collect();
    regular.extend([
        dot_face(1),
        dot_face(2),
        REST_FACE,
        Face::Tie,
        Face::BeatTie,
        Face::ToString { higher: true },
        Face::ToString { higher: false },
        Face::ToVoice { swap: false },
        Face::ToVoice { swap: true },
    ]);
    let wide = vec![
        Face::TupletBracket {
            text: "3",
            letters: false,
            more: false,
        },
        Face::TupletBracket {
            text: "6",
            letters: false,
            more: false,
        },
        Face::TupletBracket {
            text: "n:m",
            letters: true,
            more: true,
        },
        Face::TupletBracket {
            text: "12:8",
            letters: false,
            more: true,
        },
    ];
    (regular, wide)
}

/// The tile face of a note value: the note from the music font.
pub(super) fn note_face(value: u16) -> Face<'static> {
    // SMuFL "Individual notes", stems up. Longer stems (32nd, 64th) sit a little higher.
    let (text, baseline) = match value {
        1 => ("\u{E1D2}", 2.0),
        2 => ("\u{E1D3}", 9.0),
        4 => ("\u{E1D5}", 9.0),
        8 => ("\u{E1D7}", 9.0),
        16 => ("\u{E1D9}", 9.0),
        32 => ("\u{E1DB}", 10.0),
        _ => ("\u{E1DD}", 12.0),
    };
    Face::Glyph {
        text,
        size: 22.0,
        baseline,
    }
}

/// "Whole", "Half", "Quarter", "8th", ...
fn note_value_name(value: u16) -> String {
    match value {
        1 => "Whole".to_owned(),
        2 => "Half".to_owned(),
        4 => "Quarter".to_owned(),
        _ => format!("{value}th"),
    }
}

/// What a tile of the Score section does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModeTile {
    /// Switches a mode on or off.
    Switch(ActionId),
    /// Opens the views and layouts, or closes them.
    Layouts,
}

/// The first section: what changes how the whole score is worked on, and enters nothing.
fn score_tiles(
    ui: &mut egui::Ui,
    step_entry: bool,
    design_mode: bool,
    layouts: bool,
    hint: &dyn Fn(ActionId) -> String,
) -> Option<ModeTile> {
    let mut clicked = None;
    style::section(ui, "score", "Score", |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(2.0, 3.0);
            let tip = format!(
                "Step entry{}: each note, chord or rest from the keyboard or MIDI moves the \
                 cursor on. A click writes the note under the pointer and stays on the beat: on \
                 standard notation the line's, on the tab the last fret (drag up or down for \
                 another). Letters a-g enter notes by name (capitals add to the chord), digits \
                 type frets (alt+digit for a chord), r a rest",
                hint(ActionId::ToggleStepEntry)
            );
            let face = Face::Icon(icons::Icon::StepEntry);
            if tiles::tile(ui, face, step_entry, true, "Step entry", &tip).clicked() {
                clicked = Some(ModeTile::Switch(ActionId::ToggleStepEntry));
            }
            let tip = format!(
                "Design mode{}: drag a beat or a bar line above the staff to fine-tune the \
                 layout; + and - at the end of a line give it one bar more or fewer, and x puts a \
                 line's layout back",
                hint(ActionId::ToggleDesignMode)
            );
            if tiles::tile(ui, Face::Design, design_mode, true, "Design mode", &tip).clicked() {
                clicked = Some(ModeTile::Switch(ActionId::ToggleDesignMode));
            }
            let tip = "Views and layouts: which tracks each view shows, and how many bars its \
                       lines hold, for the whole song and for each section";
            let label = "Views and layouts";
            if tiles::window_tile(ui, Face::Bars, false, layouts, true, label, tip).clicked() {
                clicked = Some(ModeTile::Layouts);
            }
        });
    });
    clicked
}

/// Rest and tie tiles and the voice choice.
fn beat_buttons(
    ui: &mut egui::Ui,
    state: &mut EditPaletteState,
    snapshot: &PaletteSnapshot,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 3.0);
        let rest = REST_FACE;
        let tip = format!(
            "Rest: the selected beats become rests (click again to get their notes back); \
             in an empty bar, a rest of the chosen length is entered{}",
            hint(ActionId::MakeRest)
        );
        let rests = !snapshot.beats.is_empty() && snapshot.rest_beats.len() == snapshot.beats.len();
        if tiles::tile(ui, rest, rests, true, "Rest", &tip).clicked() {
            commands.extend(rest_commands(state, snapshot));
        }
        // A fermata holds the cursor's beat: next to the rest, which it often sits on.
        if tiles::window_tile(
            ui,
            Face::Fermata,
            snapshot.fermata.is_some(),
            state.staff.shows(edit_staff::Dialog::Fermata),
            true,
            "Fermata",
            "Put a fermata over this beat",
        )
        .clicked()
        {
            state
                .staff
                .toggle_dialog(edit_staff::Dialog::Fermata, snapshot);
        }
        let tip = format!(
            "Tie the note to the last one on its string, across rests and bars{}",
            hint(ActionId::ToggleTie)
        );
        let tie = tiles::tile(
            ui,
            Face::Tie,
            snapshot.note_tie,
            snapshot.note_exists || snapshot.can_tie_note,
            "Tie",
            &tip,
        );
        if tie.clicked() {
            commands.extend(tie_commands(snapshot));
        }
        let tip = format!(
            "Tie beat: tie every note of the beat to the last chord before it{}",
            hint(ActionId::TieBeat)
        );
        let tie_beat = tiles::tile(
            ui,
            Face::BeatTie,
            snapshot.beat_tie == Some(true),
            snapshot.beat_tie.is_some(),
            "Tie beat",
            &tip,
        );
        if tie_beat.clicked() {
            commands.extend(tie_beat_commands(snapshot));
        }
        // Octave signs change where the notes are written: the last of Note input.
        super::edit_effects::octave_tiles(ui, snapshot, hint, commands);
    });
}

/// The tiles that move notes to the string beside theirs, in the Notation section: the pitch
/// stays, only where it is written changes.
pub(super) fn string_tiles(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    highlights: &mut bool,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 3.0);
        for (action, on_fret, step, name) in [
            (
                ActionId::NoteToHigherString,
                ActionId::FretToHigherString,
                StringStep::HIGHER,
                "higher",
            ),
            (
                ActionId::NoteToLowerString,
                ActionId::FretToLowerString,
                StringStep::LOWER,
                "lower",
            ),
        ] {
            let (command, why) = snapshot.string_move(step);
            let mut tip = format!(
                "Move the note, the selected ones or those with a cursor to the {name} string: same pitch, \
                 effects kept, joined notes come along{}",
                hint(action)
            );
            let keys = hint(on_fret);
            if !keys.is_empty() {
                tip.push_str(&format!("\nOn the same fret, at another pitch:{keys}"));
            }
            if let Some(why) = why {
                tip.push('\n');
                tip.push_str(why);
            }
            let face = Face::ToString {
                higher: step.higher,
            };
            let label = format!("Move to the {name} string");
            if tiles::tile(ui, face, false, why.is_none(), &label, &tip).clicked() {
                commands.push(command.clone());
            }
        }
        voice_tiles(ui, snapshot, hint, commands);
        super::edit_effects::highlight_tile(ui, snapshot, highlights, hint, commands);
    });
}

/// What the row of voice buttons shows and changes besides the song.
pub(super) struct VoiceRow<'a> {
    /// The page tells the voices apart: the chosen one's button has the cursor's color.
    pub(super) told_apart: bool,
    /// The voice clicked.
    pub(super) chosen: &'a mut Option<usize>,
    /// Only the chosen voice is heard of its track.
    pub(super) alone: &'a mut bool,
    /// The highlights are shown.
    pub(super) highlights: &'a mut bool,
}

/// The voice the cursor writes into, whether every voice can be edited and whether only the
/// chosen one is heard: the first row of the Notation section. Returns the highlights' switch,
/// for a later row.
pub(super) fn voice_row<'a>(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    row: VoiceRow<'a>,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) -> &'a mut bool {
    let highlights = row.highlights;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let tips = [0, 1, 2, 3].map(|voice: usize| {
            let number = voice.saturating_add(1);
            let action = |wanted: VoiceAction| {
                let mut actions = gscore_edit::ACTIONS.iter();
                let found = actions.find(|info| info.action.voice_action() == Some(wanted));
                found.map_or_else(String::new, |info| hint(info.action))
            };
            let index = VoiceIndex::new(voice);
            let kept = if voice > 1 {
                ". Kept in GP7 files; GP3-5 keep two voices"
            } else {
                ""
            };
            format!(
                "Write in voice {number}{}; click again to select its first bar in this track. \
                 Move notes there{}. Right-click for more{kept}",
                action(VoiceAction::Choose(index)),
                action(VoiceAction::Move(index)),
            )
        });
        let [first, second, third, fourth] = &tips;
        if let Some(voice) = tiles::voice_segments(
            ui,
            &[
                ("1", "Voice 1", first, true),
                ("2", "Voice 2", second, true),
                ("3", "Voice 3", third, true),
                ("4", "Voice 4", fourth, true),
            ],
            snapshot.cursor.voice.get(),
            row.told_apart
                .then(|| super::voices::colors(snapshot.cursor.voice)),
            &mut |ui, voice| voice_menu(ui, snapshot, VoiceIndex::new(voice), hint, commands),
        ) {
            *row.chosen = Some(voice);
        }
        let tip = format!(
            "Multi-voice editing{}: every voice is black and a click takes the note \
                             it is on. Off, only the chosen voice can be edited and the others \
                             are gray. Saved with the song",
            hint(ActionId::ToggleMultivoice)
        );
        if icons::toggle_button(
            ui,
            icons::Icon::Voices,
            "Multi-voice editing",
            &tip,
            snapshot.multi_voice,
        )
        .clicked()
        {
            commands.push(Command::SetMultiVoice {
                on: !snapshot.multi_voice,
            });
        }
        if icons::toggle_button(
            ui,
            icons::Icon::Solo,
            "Hear only this voice",
            "Hear only this voice: of this track, playback plays the chosen \
                             voice alone; the other tracks play as usual. Not saved, and exports \
                             have every voice",
            *row.alone,
        )
        .clicked()
        {
            *row.alone = !*row.alone;
        }
    });
    highlights
}

/// The entries that merge a voice (`None`: every one after the first) into voice 1. Returns
/// the edit of the one clicked.
pub(super) fn clear_voice_entry(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    voice: Option<VoiceIndex>,
) -> Option<Command> {
    let label = voice.map_or_else(
        || "Clear all voices".to_owned(),
        |voice| format!("Clear voice {}", voice.get().saturating_add(1)),
    );
    let (command, why) = snapshot
        .voice_clears
        .get(voice.map_or(0, VoiceIndex::get))?;
    let whole = !matches!(snapshot.selection, Some(Selection::Measures { .. }));
    let tip = format!(
        "{} notes go to voice 1 and {} rests disappear, in {}",
        if voice.is_some() { "Its" } else { "Their" },
        if voice.is_some() { "its" } else { "their" },
        if whole {
            "the whole track"
        } else {
            "the selected bars"
        }
    );
    let entry = ui
        .add_enabled(why.is_none(), egui::Button::new(label))
        .on_hover_text(tip)
        .on_disabled_hover_text(why.as_deref().unwrap_or_default());
    if entry.clicked() {
        ui.close();
        return Some(command.clone());
    }
    None
}

/// The right-click menu of a voice's button: clear it (not the first one) or every voice, then the moves and the
/// swaps it takes part in with the cursor's voice.
fn voice_menu(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    voice: VoiceIndex,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    // The first voice takes the notes of the others.
    if voice.get() > 0 {
        commands.extend(clear_voice_entry(ui, snapshot, Some(voice)));
    }
    commands.extend(clear_voice_entry(ui, snapshot, None));
    let own = snapshot.cursor.voice;
    let taken = |to: VoiceIndex| to != own && (voice == own || to == voice);
    for swap in [false, true] {
        ui.separator();
        voice_entries(ui, snapshot, swap, &taken, hint, commands);
    }
}

/// The entries that move notes from the cursor's voice to the ones `taken`, or swap with them.
fn voice_entries(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    swap: bool,
    taken: &dyn Fn(VoiceIndex) -> bool,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    let (cursor, selection) = (snapshot.cursor, snapshot.selection);
    for info in gscore_edit::ACTIONS {
        let (command, why) = match info.action.voice_action() {
            Some(VoiceAction::Move(to)) if !swap && taken(to) => {
                let why =
                    (!snapshot.has_notes_to_move()).then_some("Put the cursor on a note first");
                (Command::voice_move(cursor, selection, to), why)
            }
            Some(VoiceAction::Swap(to)) if swap && taken(to) => {
                let command = Command::voice_swap(cursor, selection, to);
                (command, snapshot.swap_problem(to))
            }
            _ => continue,
        };
        let keys = hint(info.action);
        let keys = keys.trim().trim_matches(['(', ')']);
        let entry = egui::Button::new(info.action.label()).shortcut_text(keys);
        let row = ui.add_enabled(why.is_none(), entry);
        let row = row.on_disabled_hover_text(why.unwrap_or_default());
        if row.clicked() {
            commands.push(command);
            ui.close();
        }
    }
}

/// The tiles that move notes to another voice and swap two voices; each opens the list of
/// the other voices.
fn voice_tiles(
    ui: &mut egui::Ui,
    snapshot: &PaletteSnapshot,
    hint: &dyn Fn(ActionId) -> String,
    commands: &mut Vec<Command>,
) {
    let own = snapshot.cursor.voice;
    for (swap, label, tip) in [
        (
            false,
            "Move to another voice",
            "Move the note, the selected ones or those with a cursor to another voice: same time and length, \
             joined notes come along",
        ),
        (
            true,
            "Swap two voices",
            "Swap this voice with another one, in this bar or in the selected ones; bars that a \
             tie or slide reaches into are swapped too",
        ),
    ] {
        let face = Face::ToVoice { swap };
        let enabled = swap || snapshot.has_notes_to_move();
        let open = tiles::menu_open(ui);
        let tile = tiles::dialog_tile(ui, face, open, enabled, label, tip);
        egui::Popup::menu(&tile).show(|ui| {
            voice_entries(ui, snapshot, swap, &|to| to != own, hint, commands);
        });
    }
}

/// How a note-length choice changes the selected beats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LengthChange {
    /// The chosen note value replaces every selected beat's value.
    Value,
    /// Dots are added or removed, keeping each beat's value.
    Dots,
    /// A tuplet is added or removed, keeping each beat's value.
    Tuplet,
}

/// Commands that set the chosen length on every selected beat.
fn apply_duration(
    state: &EditPaletteState,
    snapshot: &PaletteSnapshot,
    commands: &mut Vec<Command>,
) {
    let Some(duration) = state.duration() else {
        return;
    };
    for at in &snapshot.beats {
        commands.push(Command::SetDuration { at: *at, duration });
    }
}

/// Commands that change only the dots of the selected beats, keeping every beat's own note
/// value (a dotted quarter stays a quarter when the dot is removed). Beats the palette
/// entered itself fall back to its value.
fn apply_dots(state: &EditPaletteState, snapshot: &PaletteSnapshot, commands: &mut Vec<Command>) {
    let fallback = NoteValue::new(state.value, state.dots, state.tuplet).ok();
    for (index, at) in snapshot.beats.iter().enumerate() {
        let base = snapshot
            .beat_values
            .get(index)
            .copied()
            .flatten()
            .or(fallback);
        let Some(base) = base else {
            continue;
        };
        let Ok(duration) = NoteValue::new(base.value(), state.dots, base.tuplet()) else {
            continue;
        };
        commands.push(Command::SetDuration { at: *at, duration });
    }
}

/// Commands that add or remove the palette's tuplet on the selected beats, keeping every
/// beat's own written value, so taking a triplet off restores the original notes.
fn apply_tuplet(state: &EditPaletteState, snapshot: &PaletteSnapshot, commands: &mut Vec<Command>) {
    let fallback = NoteValue::new(state.value, state.dots, state.tuplet).ok();
    for (index, at) in snapshot.beats.iter().enumerate() {
        let base = snapshot
            .beat_values
            .get(index)
            .copied()
            .flatten()
            .or(fallback);
        let Some(base) = base else {
            continue;
        };
        let Ok(duration) = NoteValue::new(base.value(), base.dots(), state.tuplet) else {
            continue;
        };
        commands.push(Command::SetDuration { at: *at, duration });
    }
}

/// The selected beats: the selection, or the cursor's beat.
fn selected_beats(song: &Song, cursor: Cursor, selection: Option<Selection>) -> Vec<BeatPosition> {
    match selection {
        Some(selection) => selection.positions(song),
        None => song
            .beat(cursor.position())
            .map(|_| cursor.position())
            .into_iter()
            .collect(),
    }
}

/// "1", "1/2", ... for a note value.
fn note_value_label(value: u16) -> String {
    if value == 1 {
        "1".to_owned()
    } else {
        format!("1/{value}")
    }
}
