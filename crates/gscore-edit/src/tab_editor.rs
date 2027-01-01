//! [`TabEditor`]: interactive editing at a cursor. It turns [`Action`]s (from keys or menus)
//! into model commands on its [`Editor`], keeps the cursor inside the song, and remembers
//! where each edit happened so undo and redo put the cursor back there.
//!
//! Time comes in as milliseconds from the caller (`now_ms`), never from the system clock,
//! so this stays usable on every target and testable without waiting.

use gscore_model::{
    BeatIndex, BeatKind, BeatPosition, Fret, MeasureIndex, ModelError, NoteKind, NoteValue, Song,
    TrackIndex,
};

use crate::action::{Action, ActionId};
use crate::command::{Command, Recorded};
use crate::cursor::Cursor;
use crate::editor::{EditError, Editor};
use crate::multi_cursor::Places;
use crate::selection::{Clip, Selection};
use crate::staff_line::Settle;

/// How long after a fret digit a second digit still joins it (`1` then `2` is fret 12).
pub const FRET_DIGIT_WINDOW_MS: u64 = 500;
/// Highest fret that can be typed (two digits).
pub(crate) const MAX_TYPED_FRET: u8 = 99;
/// Note value of a new beat when there is no beat to copy it from: a quarter.
const DEFAULT_ENTRY_VALUE: u16 = 4;

/// What an action did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Nothing (for example, moving left at the start of the song).
    Nothing,
    /// The cursor moved; the song is unchanged.
    Moved,
    /// The song changed (and possibly the cursor).
    Edited,
    /// The action is for the application: playback or saving.
    Request(Request),
}

/// Actions the editor passes on to the application.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Request {
    /// Start or pause playback.
    PlayPause,
    /// Stop playback.
    Stop,
    /// Save the file.
    Save,
    /// Paste the copied bars before or after the selection: the app asks which.
    PasteAround,
    /// Extend the beat selection to the line above (`down` false) or below: the beat at
    /// the same place on the neighbouring system of the page, which only the app's layout
    /// knows. It answers with [`TabEditor::extend_selection_to_spot`].
    SelectLine {
        /// Whether to the line below.
        down: bool,
    },
}

/// Where the cursor goes on from a beat.
#[derive(Debug, Clone)]
pub(crate) enum Advance {
    /// It only moves.
    Move(Cursor),
    /// The song needs an edit first (a beat or a measure added at the end).
    Edit(Command, Cursor),
}

/// A fret digit that a second digit may still extend.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PendingDigit {
    pub(crate) cursor: Cursor,
    pub(crate) value: u8,
    pub(crate) time_ms: u64,
}

/// A song being edited at a cursor, with undo and redo.
#[derive(Debug)]
pub struct TabEditor {
    pub(crate) editor: Editor,
    pub(crate) cursor: Cursor,
    /// The other cursors, while there are several (see [`crate::multi_cursor`]).
    pub(crate) others: Vec<Cursor>,
    /// Whether the several cursors take their whole beats.
    pub(crate) whole_beats: bool,
    pub(crate) pending: Option<PendingDigit>,
    /// Whether step entry is on: entering a note moves the cursor on (M23).
    pub(crate) step_entry: bool,
    /// The beat step entry entered last, which a chord note or a correction still changes.
    pub(crate) step: Option<crate::step_entry::Step>,
    /// The cursor's line on standard notation (see [`crate::staff_line`]).
    pub(crate) staff_line: crate::staff_line::StaffLine,
    /// The fret typed last, for step entry's clicks on the tablature.
    pub(crate) typed_fret: Option<Fret>,
    /// Where the cursors were before each undoable edit, parallel to the editor's history.
    undo_cursors: Vec<Places>,
    /// Where the cursors go when each undone edit is redone.
    redo_cursors: Vec<Places>,
    /// Counts changes to the song; a new value means layouts and sequences are stale.
    pub(crate) revision: u64,
    /// The note value new beats get when there is no beat to take it from.
    pub(crate) entry_value: NoteValue,
    /// The command the last edit ran (or undid or redid), for the app to tell a live mixer
    /// change from an edit that invalidates playback.
    pub(crate) last_command: Option<Command>,
    /// The selected beats or measures, if any.
    pub(crate) selection: Option<Selection>,
    /// The beats selected one by one that became the bars of `selection`, and those bars.
    pub(crate) beats_of_bars: Option<(Selection, Selection)>,
    /// What was last copied or cut.
    pub(crate) clipboard: Clip,
    /// What changed the song since [`TabEditor::take_applied`] was last called, in order:
    /// commands (marked when merged into the undo step before), `undo` and `redo`. The
    /// recovery journal records these; replaying them with [`TabEditor::replay`] gives the
    /// same song and the same undo history.
    applied: Vec<Recorded>,
}

impl TabEditor {
    /// Edits `song` with the cursor at the start of `track`.
    pub fn new(song: Song, track: TrackIndex) -> Self {
        let mut cursor = Cursor::start(track);
        cursor.clamp(&song);
        TabEditor {
            editor: Editor::new(song),
            cursor,
            others: Vec::new(),
            whole_beats: false,
            pending: None,
            step_entry: false,
            step: None,
            staff_line: Default::default(),
            typed_fret: None,
            undo_cursors: Vec::new(),
            redo_cursors: Vec::new(),
            revision: 0,
            entry_value: default_entry_value(),
            last_command: None,
            selection: None,
            beats_of_bars: None,
            clipboard: Clip::default(),
            applied: Vec::new(),
        }
    }

    /// Takes the commands applied since the last call (see [`TabEditor::replay`]).
    pub fn take_applied(&mut self) -> Vec<Recorded> {
        std::mem::take(&mut self.applied)
    }

    /// Applies one recorded command again (from the recovery journal): `undo`, `redo`, or
    /// an edit, with the cursor at the edit, merged into the undo step before it if it was
    /// then. It is recorded again, like any edit.
    pub fn replay(&mut self, entry: impl Into<Recorded>) -> Result<Outcome, EditError> {
        let Recorded { command, merged } = entry.into();
        self.pending = None;
        match command {
            Command::Undo => self.undo(),
            Command::Redo => self.redo(),
            command => {
                let mut cursor = self.cursor;
                if let Some(at) = command.position() {
                    cursor.track = at.track;
                    cursor.measure = at.measure;
                    cursor.voice = at.voice;
                    cursor.beat = at.beat;
                } else if let Some(measure) = command.measure() {
                    cursor.measure = measure;
                    cursor.beat = BeatIndex::new(0);
                }
                cursor.clamp(self.editor.song());
                self.keep_one_cursor();
                self.cursor = cursor;
                self.execute(command, cursor, merged)
            }
        }
    }

    /// The song as edited so far.
    pub fn song(&self) -> &Song {
        self.editor.song()
    }

    /// The cursor.
    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    /// The note value a new beat gets when there is none at the cursor (the palette's
    /// chosen length).
    pub fn set_entry_value(&mut self, value: NoteValue) {
        self.entry_value = value;
    }

    /// The note value a beat created in an empty measure gets.
    pub fn new_beat_value(&self) -> NoteValue {
        self.entry_value
    }

    /// How many undo steps the history holds.
    pub fn undo_depth(&self) -> usize {
        self.editor.undo_depth()
    }

    /// Moves the cursor (for example to a clicked note); it is kept inside the song. Several
    /// cursors become this one.
    pub fn set_cursor(&mut self, cursor: Cursor) {
        self.keep_one_cursor();
        self.pending = None;
        self.step = None;
        self.cursor = cursor;
        self.cursor.clamp(self.editor.song());
        self.settle_line(Settle::Beat);
    }

    /// Shows another track: the cursor keeps its measure and moves to that track.
    pub fn set_track(&mut self, track: TrackIndex) {
        if track != self.cursor.track {
            let measure = self.cursor.measure;
            self.set_cursor(Cursor {
                measure,
                ..Cursor::start(track)
            });
        }
    }

    /// Counts changes to the song: it differs whenever the song may have changed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Identifies the song's content as the history reached it: undoing back to a state
    /// gives the mark it had then ([`crate::Editor::content_mark`]). Whether the song is
    /// unsaved is a comparison with the mark taken when it was saved.
    pub fn content_mark(&self) -> u64 {
        self.editor.content_mark()
    }

    /// The command the last edit ran (or the command undone or redone), if any.
    pub fn last_command(&self) -> Option<&Command> {
        self.last_command.as_ref()
    }

    /// Whether there is an edit to undo.
    pub fn can_undo(&self) -> bool {
        self.editor.can_undo()
    }

    /// Whether there is an edit to redo.
    pub fn can_redo(&self) -> bool {
        self.editor.can_redo()
    }

    /// The history rows that can be undone, oldest first.
    pub fn undo_history(&self) -> Vec<crate::HistoryEntry> {
        self.editor.undo_history()
    }

    /// The history rows that can be redone, in the order they would be redone.
    pub fn redo_history(&self) -> Vec<crate::HistoryEntry> {
        self.editor.redo_history()
    }

    /// The stable ids of the undo entries, oldest first.
    pub fn undo_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.editor.undo_entries().map(|(id, _)| id)
    }

    /// The stable ids of the redo entries, in the order they would be redone.
    pub fn redo_ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.editor.redo_entries().map(|(id, _)| id)
    }

    /// Number of edits that can be redone.
    pub fn redo_depth(&self) -> usize {
        self.editor.redo_depth()
    }

    /// Marks the end of a slider drag: the next command starts a new undo entry.
    pub fn break_merge(&mut self) {
        self.editor.break_merge();
    }

    /// Lets the next command continue the undo entry before it (see [`Editor::join_previous`]).
    pub fn join_previous(&mut self) {
        self.editor.join_previous();
    }

    /// The id of the last undo entry (see [`Editor::last_undo_id`]).
    pub fn last_undo_id(&self) -> Option<u64> {
        self.editor.last_undo_id()
    }

    /// Runs `command` at the cursor (for example from a panel or menu), keeping undo and
    /// the cursor. An error leaves the song unchanged.
    pub fn execute_command(&mut self, command: Command) -> Result<Outcome, EditError> {
        self.execute_command_merged(command, false)
    }

    /// Like [`TabEditor::execute_command`]; with `merge`, a volume or pan change continues
    /// the previous undo entry (callers pass `true` only within one slider drag).
    pub fn execute_command_merged(
        &mut self,
        command: Command,
        merge: bool,
    ) -> Result<Outcome, EditError> {
        let outcome = self.run_command(command, merge);
        self.settle_line(Settle::Note);
        outcome
    }

    fn run_command(&mut self, command: Command, merge: bool) -> Result<Outcome, EditError> {
        let mut after = self.cursors();
        command.cursors_after(self.song(), &mut after);
        if command.changes_voices() {
            return self.execute_voices(command, merge);
        }
        let own = after.first().copied().unwrap_or(self.cursor);
        let outcome = self.execute(command, own, merge)?;
        self.move_others(after.into_iter().skip(1).collect());
        Ok(outcome)
    }

    /// Runs `action` at the cursor. `now_ms` is any monotonic clock in milliseconds; it
    /// decides whether a fret digit joins the one before. An error leaves the song unchanged.
    pub fn perform(&mut self, action: Action, now_ms: u64) -> Result<Outcome, EditError> {
        if self.on_notation() {
            self.last_command = None;
            if let Some(outcome) = self.perform_on_staff(action)? {
                self.pending = None;
                return Ok(outcome);
            }
        }
        let before = self.cursor.position();
        let outcome = self.perform_action(action, now_ms);
        if matches!(action, Action::Digit(_) | Action::ChordDigit(_)) && outcome.is_ok() {
            self.keep_typed_fret();
        }
        let undone = matches!(action, Action::Plain(ActionId::Undo | ActionId::Redo));
        let went = self.cursor.position() != before && !undone && self.stepped_note().is_none();
        self.settle_line(if went { Settle::Beat } else { Settle::Note });
        outcome
    }

    /// Remembers the fret a digit just made.
    fn keep_typed_fret(&mut self) {
        let written = match &self.last_command {
            Some(Command::SetFret { fret, .. }) => Some(*fret),
            _ => None,
        };
        let open = self.open_fret().and_then(|fret| Fret::new(fret).ok());
        if let Some(fret) = open.or(written) {
            self.typed_fret = Some(fret);
        }
    }

    fn perform_action(&mut self, action: Action, now_ms: u64) -> Result<Outcome, EditError> {
        // Anything but another digit ends a fret number.
        let pending = self.pending.take();
        self.last_command = None;
        let mut closed = false;
        if self.step_entry {
            match self.perform_step(action, now_ms)? {
                crate::step_entry::Handled::Done(outcome) => return Ok(outcome),
                crate::step_entry::Handled::Continue { moved } => closed = moved,
            }
        }
        if self.has_several_cursors()
            && let Some(outcome) = self.perform_at_cursors(action, now_ms, pending)?
        {
            return Ok(outcome);
        }
        let outcome = self.perform_plain(action, now_ms, pending)?;
        Ok(match outcome {
            Outcome::Nothing if closed => Outcome::Moved,
            outcome => outcome,
        })
    }

    /// [`TabEditor::perform`] for every action step entry does not handle itself.
    fn perform_plain(
        &mut self,
        action: Action,
        now_ms: u64,
        pending: Option<PendingDigit>,
    ) -> Result<Outcome, EditError> {
        let id = match action {
            Action::Digit(digit) => return self.enter_digit(digit, now_ms, pending),
            // Step entry's own keys do nothing outside it.
            Action::ChordDigit(_) | Action::Note { .. } => return Ok(Outcome::Nothing),
            Action::Plain(id) => id,
        };
        if let Some(voice) = id.voice_action() {
            return self.perform_voice(voice);
        }
        let song = self.editor.song();
        // A plain cursor move ends the selection.
        let cursor_move = matches!(
            id,
            ActionId::CursorLeft
                | ActionId::CursorRight
                | ActionId::CursorUpString
                | ActionId::CursorDownString
                | ActionId::CursorLineUp
                | ActionId::CursorLineDown
                | ActionId::PreviousMeasure
                | ActionId::NextMeasure
                | ActionId::CursorHome
                | ActionId::CursorEnd
                | ActionId::CursorMeasureStart
                | ActionId::CursorMeasureEnd
        );
        let deselected = cursor_move && self.selection.take().is_some();
        let moved = |moved: bool| {
            if moved || deselected {
                Outcome::Moved
            } else {
                Outcome::Nothing
            }
        };
        match id {
            ActionId::CursorLeft => Ok(moved(self.cursor.left(song))),
            ActionId::CursorRight => self.cursor_right(),
            ActionId::CursorUpString | ActionId::CursorLineUp => Ok(moved(self.cursor.up(song))),
            ActionId::CursorDownString | ActionId::CursorLineDown => {
                Ok(moved(self.cursor.down(song)))
            }
            // A line has a pitch only on standard notation.
            ActionId::EnterNote => Ok(Outcome::Nothing),
            ActionId::PreviousMeasure => Ok(moved(self.cursor.to_measure(song, false))),
            ActionId::NextMeasure => Ok(moved(self.cursor.to_measure(song, true))),
            ActionId::PreviousSection => Ok(moved(self.cursor.to_section(song, false))),
            ActionId::NextSection => Ok(moved(self.cursor.to_section(song, true))),
            ActionId::CursorHome => Ok(moved(self.cursor.start_of_track(song))),
            ActionId::CursorEnd => Ok(moved(self.cursor.end_of_track(song))),
            ActionId::CursorMeasureStart => Ok(moved(self.cursor.start_of_measure(song))),
            ActionId::CursorMeasureEnd => Ok(moved(self.cursor.end_of_measure(song))),
            ActionId::SelectAll => {
                self.selection = Some(Selection::Measures {
                    anchor: MeasureIndex::new(0),
                    focus: MeasureIndex::new(song.measure_count().saturating_sub(1)),
                    track: None,
                });
                Ok(Outcome::Moved)
            }
            ActionId::SelectLeft => Ok(self.extend_selection(false)),
            ActionId::SelectRight => Ok(self.extend_selection(true)),
            ActionId::SelectHome => Ok(self.extend_selection_to(true)),
            ActionId::SelectEnd => Ok(self.extend_selection_to(false)),
            ActionId::SelectBeat => Ok(self.select_beat()),
            // With nothing selected, the first Shift+Up/Down selects the cursor's whole
            // beat; only the next ones go a line up or down.
            ActionId::SelectLineUp | ActionId::SelectLineDown if self.selection.is_none() => {
                Ok(self.select_beat())
            }
            ActionId::SelectLineUp => Ok(Outcome::Request(Request::SelectLine { down: false })),
            ActionId::SelectLineDown => Ok(Outcome::Request(Request::SelectLine { down: true })),
            ActionId::EnterFret => Ok(Outcome::Nothing),
            // With a selection, Delete and clear clear every selected note at once.
            ActionId::ClearNote | ActionId::Delete | ActionId::DeleteBeat
                if let Some(selection) = self.selection =>
            {
                self.clear_selection(selection)
            }
            ActionId::ClearNote => {
                let string = self.string()?;
                let at = self.cursor.position();
                self.execute(Command::ClearNote { at, string }, self.cursor, false)
            }
            ActionId::DurationShorter => self.change_duration(true),
            ActionId::DurationLonger => self.change_duration(false),
            ActionId::InsertBeat => {
                let duration = self.current_value();
                let at = self.cursor.position();
                self.execute(Command::InsertBeat { at, duration }, self.cursor, false)
            }
            ActionId::Delete => {
                // A note under the cursor is what is deleted; the whole beat (the chord)
                // only when the cursor's string has none, so a specific note can go alone.
                let at = self.cursor.position();
                let string = self.string()?;
                let has_note = song.beat(at).is_some_and(|beat| {
                    !beat.is_grace()
                        && beat.notes().any(|note| {
                            note.kind() != NoteKind::Rest
                                && matches!(note.string(), Ok(at) if at == string)
                        })
                });
                if has_note {
                    self.execute(Command::ClearNote { at, string }, self.cursor, false)
                } else {
                    self.execute(Command::DeleteBeat { at }, self.cursor, false)
                }
            }
            ActionId::DeleteBeat => {
                let at = self.cursor.position();
                self.execute(Command::DeleteBeat { at }, self.cursor, false)
            }
            ActionId::InsertMeasure => {
                let measure = self.cursor.measure;
                let after = Cursor {
                    beat: BeatIndex::new(0),
                    ..self.cursor
                };
                self.execute(Command::InsertMeasure { measure }, after, false)
            }
            ActionId::DeleteMeasure => self.delete_selected_measures(),
            ActionId::TransposeUpSemitone => self.transpose(1),
            ActionId::TransposeDownSemitone => self.transpose(-1),
            ActionId::TransposeUpOctave => self.transpose(12),
            ActionId::TransposeDownOctave => self.transpose(-12),
            ActionId::ToggleTransposition => self.toggle_transposition(),
            ActionId::Copy => self.copy_selection(),
            ActionId::CopyAllTracks => self.copy_selection_all_tracks(),
            ActionId::Cut => self.cut_selection(),
            ActionId::Paste => self.paste_clipboard(),
            ActionId::PasteAround => Ok(Outcome::Request(Request::PasteAround)),
            ActionId::Undo => self.undo(),
            ActionId::Redo => self.redo(),
            ActionId::PlayPause => Ok(Outcome::Request(Request::PlayPause)),
            ActionId::Stop => Ok(Outcome::Request(Request::Stop)),
            ActionId::Save => Ok(Outcome::Request(Request::Save)),
            // View actions: the app handles them before the editor, which has no view.
            ActionId::ZoomIn
            | ActionId::ZoomOut
            | ActionId::ZoomReset
            | ActionId::ScrollPageUp
            | ActionId::ScrollPageDown
            | ActionId::ToggleFullscreen
            | ActionId::ToggleMixer
            | ActionId::SoundAutomation
            | ActionId::ToggleDesignMode
            | ActionId::ResetDesign
            | ActionId::AddTrack
            | ActionId::TogglePracticeView
            | ActionId::ToggleMultitrack
            | ActionId::ShowHistory
            | ActionId::NewSong
            | ActionId::OpenFile
            | ActionId::SaveAs
            | ActionId::Print
            | ActionId::SaveAll
            | ActionId::OpenSettings
            | ActionId::CommandPalette
            | ActionId::CloseTab
            | ActionId::CloseAll
            | ActionId::NextTab
            | ActionId::PreviousTab
            | ActionId::PreviousTrack
            | ActionId::NextTrack
            | ActionId::PlayFromStart
            | ActionId::Quit => Ok(Outcome::Nothing),
            ActionId::ToggleStepEntry => Ok(self.set_step_entry(!self.step_entry)),
            // Step entry's own actions, outside step entry.
            ActionId::LeaveStepEntry
            | ActionId::StepNote
            | ActionId::StepChordNote
            | ActionId::EnterChordFret
            | ActionId::StepRest
            | ActionId::StepSemitoneUp
            | ActionId::StepSemitoneDown
            | ActionId::StepOctaveUp
            | ActionId::StepOctaveDown
            | ActionId::StepStringUp
            | ActionId::StepStringDown => Ok(Outcome::Nothing),
            // Palette actions: the app runs them like a click on the palette tile.
            ActionId::NoteWhole
            | ActionId::NoteHalf
            | ActionId::NoteQuarter
            | ActionId::NoteEighth
            | ActionId::NoteSixteenth
            | ActionId::NoteThirtySecond
            | ActionId::NoteSixtyFourth
            | ActionId::ToggleDot
            | ActionId::ToggleDoubleDot
            | ActionId::TupletThree
            | ActionId::TupletFive
            | ActionId::TupletSeven
            | ActionId::TupletSix
            | ActionId::TupletOther
            | ActionId::MakeRest
            | ActionId::ToggleTie
            | ActionId::TieBeat
            | ActionId::VoiceOne
            | ActionId::VoiceTwo
            | ActionId::VoiceThree
            | ActionId::VoiceFour
            | ActionId::MoveToVoiceOne
            | ActionId::MoveToVoiceTwo
            | ActionId::MoveToVoiceThree
            | ActionId::MoveToVoiceFour
            | ActionId::SwapWithVoiceOne
            | ActionId::SwapWithVoiceTwo
            | ActionId::SwapWithVoiceThree
            | ActionId::SwapWithVoiceFour
            | ActionId::ToggleMultivoice
            | ActionId::NoteToHigherString
            | ActionId::NoteToLowerString
            | ActionId::FretToHigherString
            | ActionId::FretToLowerString
            | ActionId::EditBeatText
            | ActionId::EditSection
            | ActionId::KeySignature
            | ActionId::TimeSignature
            | ActionId::Fermata
            | ActionId::EditLyrics
            | ActionId::EditChordDiagram
            | ActionId::EditLeftFinger
            | ActionId::EditRightFinger
            | ActionId::ToggleDeadNote
            | ActionId::ToggleGhostNote
            | ActionId::ToggleHammer
            | ActionId::ToggleShiftSlide
            | ActionId::ToggleLegatoSlide
            | ActionId::ToggleSlideInBelow
            | ActionId::ToggleSlideInAbove
            | ActionId::ToggleSlideOutDown
            | ActionId::ToggleSlideOutUp
            | ActionId::ToggleBend
            | ActionId::ToggleVibrato
            | ActionId::ToggleWideVibrato
            | ActionId::ToggleAccent
            | ActionId::ToggleHeavyAccent
            | ActionId::ToggleStaccato
            | ActionId::TogglePalmMute
            | ActionId::ToggleLetRing
            | ActionId::ToggleTrill
            | ActionId::ToggleTremoloPicking
            | ActionId::GraceNote
            | ActionId::ToggleNaturalHarmonic
            | ActionId::ToggleArtificialHarmonic
            | ActionId::ToggleTappedHarmonic
            | ActionId::TogglePinchHarmonic
            | ActionId::ToggleSemiHarmonic
            | ActionId::TogglePickDown
            | ActionId::TogglePickUp
            | ActionId::ToggleBrushDown
            | ActionId::ToggleBrushUp
            | ActionId::ToggleTapping
            | ActionId::ToggleSlapping
            | ActionId::TogglePopping
            | ActionId::ToggleFadeIn
            | ActionId::ToggleFadeOut
            | ActionId::ToggleVolumeSwell
            | ActionId::ToggleCrescendo
            | ActionId::ToggleDecrescendo
            | ActionId::ToggleOttava
            | ActionId::ToggleOttavaBassa
            | ActionId::ToggleQuindicesima
            | ActionId::ToggleQuindicesimaBassa
            | ActionId::ToggleWhammy
            | ActionId::ToggleLegato
            | ActionId::ToggleBeatVibrato
            | ActionId::ToggleArpeggioDown
            | ActionId::ToggleArpeggioUp
            | ActionId::ToggleDeadSlapped
            | ActionId::ToggleRasgueado
            | ActionId::ToggleWahOpen
            | ActionId::ToggleWahClosed
            | ActionId::ToggleUpperMordent
            | ActionId::ToggleLowerMordent
            | ActionId::ToggleTurn
            | ActionId::ToggleInvertedTurn
            | ActionId::ToggleGolpeFinger
            | ActionId::ToggleGolpeThumb
            | ActionId::EditBarre
            | ActionId::ToggleSustainPedal
            | ActionId::ToggleTimer
            | ActionId::HighlightYellow
            | ActionId::HighlightOrange
            | ActionId::HighlightRed
            | ActionId::HighlightGreen
            | ActionId::HighlightBlue
            | ActionId::HighlightPurple
            | ActionId::RemoveHighlight
            | ActionId::ToggleHighlightsShown
            | ActionId::ToggleSlashed
            | ActionId::ToggleStemUp
            | ActionId::ToggleStemDown
            | ActionId::ToggleBeamJoin
            | ActionId::ToggleBeamSplit
            | ActionId::ToggleBeamSplitSecondary
            | ActionId::ChangeAccidental
            | ActionId::ToggleSharp
            | ActionId::ToggleFlat
            | ActionId::ToggleNatural
            | ActionId::ToggleDoubleSharp
            | ActionId::ToggleDoubleFlat
            | ActionId::ToggleLeftHandTap
            | ActionId::ToggleStringNumber
            | ActionId::TogglePickSlideDown
            | ActionId::TogglePickSlideUp
            | ActionId::TrillOther
            | ActionId::TremoloOther
            | ActionId::PreviousChange
            | ActionId::NextChange => Ok(Outcome::Nothing),
        }
    }

    /// Undoes the last edit and puts the cursor where it happened. It stays where it is for
    /// an edit made somewhere else (the mixer, a text, the design mode).
    pub fn undo(&mut self) -> Result<Outcome, EditError> {
        self.last_command = self.editor.undo()?;
        self.applied.push(Command::Undo.into());
        self.revision = self.revision.wrapping_add(1);
        if let Some(cursor) = self.undo_cursors.pop() {
            self.redo_cursors.push(cursor.clone());
            if !self
                .last_command
                .as_ref()
                .is_some_and(Command::keeps_cursor)
            {
                self.go_to(cursor);
            }
        }
        self.cursor.clamp(self.editor.song());
        self.settle_line(Settle::Note);
        Ok(Outcome::Edited)
    }

    /// Redoes the last undone edit; the cursor as in [`TabEditor::undo`].
    pub fn redo(&mut self) -> Result<Outcome, EditError> {
        self.last_command = self.editor.redo()?;
        self.applied.push(Command::Redo.into());
        self.revision = self.revision.wrapping_add(1);
        if let Some(cursor) = self.redo_cursors.pop() {
            self.undo_cursors.push(cursor.clone());
            if !self
                .last_command
                .as_ref()
                .is_some_and(Command::keeps_cursor)
            {
                self.go_to(cursor);
            }
        }
        self.drop_trimmed_cursors();
        self.cursor.clamp(self.editor.song());
        self.settle_line(Settle::Note);
        Ok(Outcome::Edited)
    }

    /// The editor drops its oldest entries beyond its limits; drop their cursors too.
    fn drop_trimmed_cursors(&mut self) {
        let excess = self
            .undo_cursors
            .len()
            .saturating_sub(self.editor.undo_depth());
        self.undo_cursors.drain(..excess);
    }

    /// Applies `command`; afterwards the cursor goes to `after` (kept inside the song).
    pub(crate) fn execute(
        &mut self,
        command: Command,
        after: Cursor,
        merge: bool,
    ) -> Result<Outcome, EditError> {
        let before = self.places();
        let shape = self.shape();
        let merged = self.editor.execute_with_merge(command.clone(), merge)?;
        self.applied.push(Recorded {
            command: command.clone(),
            merged,
        });
        self.last_command = Some(command);
        self.revision = self.revision.wrapping_add(1);
        // A coalesced mix change (one slider drag) keeps the undo entry it continues, and
        // with it the cursor from before the drag started.
        if !merged {
            self.undo_cursors.push(before);
        }
        self.redo_cursors.clear();
        self.drop_trimmed_cursors();
        // Beats or bars came or went: the other cursors would point at something else.
        if shape != self.shape() {
            self.keep_one_cursor();
        }
        self.cursor = after;
        self.cursor.clamp(self.editor.song());
        Ok(Outcome::Edited)
    }

    pub(crate) fn string(&self) -> Result<gscore_model::StringNumber, EditError> {
        Ok(gscore_model::StringNumber::new(self.cursor.string)?)
    }

    /// Types a fret digit. A digit right after another one at the same place makes a
    /// two-digit fret, replacing the first digit as one undo step.
    fn enter_digit(
        &mut self,
        digit: u8,
        now_ms: u64,
        pending: Option<PendingDigit>,
    ) -> Result<Outcome, EditError> {
        let string = self.string()?;
        let at = self.cursor.position();
        if let Some(previous) = pending
            && previous.cursor == self.cursor
            && now_ms.saturating_sub(previous.time_ms) <= FRET_DIGIT_WINDOW_MS
            && let Some(value) = previous
                .value
                .checked_mul(10)
                .and_then(|v| v.checked_add(digit))
                .filter(|v| *v <= self.max_typed_fret())
        {
            let fret = Fret::new(value)?;
            self.undo()?;
            return self.execute(Command::SetFret { at, string, fret }, self.cursor, false);
        }
        let fret = Fret::new(digit)?;
        if self.editor.song().beat(at).is_none() && self.cursor.beat.get() == 0 {
            // A measure without beats (an empty GP7 bar): the note's beat comes first.
            let duration = self.entry_value;
            self.execute(Command::InsertBeat { at, duration }, self.cursor, false)?;
        }
        let outcome = self.execute(Command::SetFret { at, string, fret }, self.cursor, false)?;
        self.pending = Some(PendingDigit {
            cursor: self.cursor,
            value: digit,
            time_ms: now_ms,
        });
        Ok(outcome)
    }

    /// Next beat. At the end of a measure that is not full yet, a rest beat is added (as
    /// long as the current one, or what still fits); at the end of the last full measure,
    /// a measure is added.
    fn cursor_right(&mut self) -> Result<Outcome, EditError> {
        match self.advance()? {
            Advance::Move(next) => {
                self.cursor = next;
                Ok(Outcome::Moved)
            }
            Advance::Edit(command, next) => self.execute(command, next, false),
        }
    }

    /// Where [`ActionId::CursorRight`] goes from the cursor, and the edit it needs to get
    /// there (a rest beat or a measure added), without doing it.
    pub(crate) fn advance(&self) -> Result<Advance, EditError> {
        self.advance_from(self.cursor)
    }

    /// The same from any `cursor`.
    pub(crate) fn advance_from(&self, cursor: Cursor) -> Result<Advance, EditError> {
        let song = self.editor.song();
        let mut next = cursor;
        if !cursor.at_measure_end(song) {
            next.right(song);
            return Ok(Advance::Move(next));
        }
        let beats = cursor.beats_in(song, cursor.measure);
        if beats > 0
            && let Some(remaining) = self.remaining_in_measure(cursor)?
        {
            let current = self.value_at(cursor.position());
            let duration = if current.duration()? <= remaining {
                current
            } else {
                NoteValue::filling(remaining)?
                    .first()
                    .copied()
                    .unwrap_or(current)
            };
            let at = BeatPosition {
                beat: BeatIndex::new(beats),
                ..cursor.position()
            };
            let after = Cursor {
                beat: BeatIndex::new(beats),
                ..cursor
            };
            return Ok(Advance::Edit(Command::InsertBeat { at, duration }, after));
        }
        if cursor.in_last_measure(song) {
            let measure = MeasureIndex::new(song.measure_count());
            let after = Cursor {
                measure,
                beat: BeatIndex::new(0),
                ..cursor
            };
            return Ok(Advance::Edit(Command::InsertMeasure { measure }, after));
        }
        next.right(song);
        Ok(Advance::Move(next))
    }

    /// Deletes the bars a measure or beat selection covers (else the cursor's bar) from
    /// every track, as one undo step. At least one bar stays. The cursor goes where the
    /// first removed bar was.
    fn delete_selected_measures(&mut self) -> Result<Outcome, EditError> {
        let count = self.editor.song().measure_count();
        if count <= 1 {
            return Err(EditError::Unsupported(
                "cannot delete the only measure".to_owned(),
            ));
        }
        let (first, last) = match self.selection {
            Some(Selection::Measures { anchor, focus, .. }) => {
                (anchor.min(focus), anchor.max(focus))
            }
            Some(Selection::Beats { anchor, focus, .. }) => {
                (anchor.min(focus).measure, anchor.max(focus).measure)
            }
            None => (self.cursor.measure, self.cursor.measure),
        };
        let first = first.get().min(count.saturating_sub(1));
        let last = last.get().min(count.saturating_sub(1));
        // The single-bar command keeps the song's last bar; a selection covering every bar
        // leaves the first one.
        let delete = (last.saturating_sub(first).saturating_add(1)).min(count.saturating_sub(1));
        if delete == 0 {
            return Ok(Outcome::Nothing);
        }
        // Delete from the end so the earlier indices stay valid.
        let commands: Vec<Command> = (0..delete)
            .map(|offset| Command::DeleteMeasure {
                measure: MeasureIndex::new(last.saturating_sub(offset)),
            })
            .collect();
        let after = Cursor {
            measure: MeasureIndex::new(first.min(count.saturating_sub(delete).saturating_sub(1))),
            beat: BeatIndex::new(0),
            ..self.cursor
        };
        let outcome = self.execute(Command::Batch { commands }, after, false)?;
        self.selection = None;
        Ok(outcome)
    }

    /// Transposes what the song sounds like by `semitones` (one undo step); the written
    /// notes stay as they are.
    fn transpose(&mut self, semitones: i32) -> Result<Outcome, EditError> {
        self.execute(Command::TransposeSong { semitones }, self.cursor, false)
    }

    /// Switches the song's transposition on or off (one undo step; the value is kept).
    fn toggle_transposition(&mut self) -> Result<Outcome, EditError> {
        let active = !self.editor.song().transpose_active();
        self.execute(Command::SetTransposeActive { active }, self.cursor, false)
    }

    /// What is missing from `cursor`'s voice to fill its measure, if anything.
    fn remaining_in_measure(
        &self,
        cursor: Cursor,
    ) -> Result<Option<gscore_model::Duration>, ModelError> {
        let song = self.editor.song();
        let Some(measure) = song
            .staff(cursor.track, cursor.staff)
            .and_then(|t| t.measure(cursor.measure))
        else {
            return Ok(None);
        };
        let Some(voice) = measure.voice(cursor.voice) else {
            return Ok(None);
        };
        let length = measure.time_signature()?.measure_length();
        let filled = voice.total_duration()?;
        if filled >= length {
            return Ok(None);
        }
        Ok(Some(length.checked_sub(filled)?))
    }

    /// The note value of the beat at the cursor, or the entry value.
    pub(crate) fn current_value(&self) -> NoteValue {
        self.value_at(self.cursor.position())
    }

    /// The note value of the beat at `at`, or the entry value.
    pub(crate) fn value_at(&self, at: BeatPosition) -> NoteValue {
        self.editor
            .song()
            .beat(at)
            .filter(|beat| beat.kind() != BeatKind::Empty && !beat.is_grace())
            .and_then(|beat| beat.note_value().ok())
            .unwrap_or(self.entry_value)
    }

    /// Halves (`shorter`) or doubles the beat's note value, keeping dots and tuplet.
    fn change_duration(&mut self, shorter: bool) -> Result<Outcome, EditError> {
        let at = self.cursor.position();
        let Some(duration) = self.changed_duration(at, shorter)? else {
            return Ok(Outcome::Nothing);
        };
        let outcome = self.execute(Command::SetDuration { at, duration }, self.cursor, false)?;
        self.entry_value = duration;
        Ok(outcome)
    }

    /// The beat's note value halved or doubled; `None` where there is none to change to.
    pub(crate) fn changed_duration(
        &self,
        at: BeatPosition,
        shorter: bool,
    ) -> Result<Option<NoteValue>, EditError> {
        let Some(beat) = self.editor.song().beat(at) else {
            return Ok(None);
        };
        if beat.kind() == BeatKind::Empty || beat.is_grace() {
            return Ok(None);
        }
        let current = beat.note_value()?;
        let value = if shorter {
            current.value().checked_mul(2)
        } else {
            (current.value() > 1).then(|| current.value() / 2)
        };
        Ok(value.and_then(|v| NoteValue::new(v, current.dots(), current.tuplet()).ok()))
    }
}

/// A quarter note.
#[allow(clippy::expect_used)]
fn default_entry_value() -> NoteValue {
    NoteValue::new(DEFAULT_ENTRY_VALUE, 0, None).expect("a plain quarter note is valid")
}
