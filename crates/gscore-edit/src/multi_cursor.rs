//! Several cursors at once: Ctrl+click adds one, and typing a fret, deleting, note lengths
//! and moves then happen at each of them, as one undo step.
//!
//! The [`TabEditor`]'s own cursor is the one placed last; the others are kept beside it, all
//! in its track. Whatever has a meaning for one place only (a selection, a jump to a section,
//! an edit that moves the beats under the cursors) goes back to that one cursor.
//!
//! The cursors can take their whole beats instead of the note on their string (Shift+Up or
//! Down): Delete then clears the beats, and a fret still goes on each cursor's string.

use gscore_model::{
    BeatIndex, BeatPosition, Fret, ModelError, NoteKind, Song, StringNumber, VoiceIndex,
};

use crate::action::{Action, ActionId, VoiceAction};
use crate::command::Command;
use crate::cursor::Cursor;
use crate::editor::EditError;
use crate::selection::{BeatSpot, Selection, graces};
use crate::tab_editor::{Advance, FRET_DIGIT_WINDOW_MS, Outcome, PendingDigit, TabEditor};

/// Where the cursors are: what an undo puts back.
#[derive(Debug, Clone)]
pub struct Places {
    cursor: Cursor,
    others: Vec<Cursor>,
    whole_beats: bool,
}

/// How many beats and bars there are where the cursors are: when it changes, the other
/// cursors no longer point at what was chosen.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Shape {
    tracks: usize,
    measures: usize,
    beats: Vec<usize>,
}

/// `cursor` in the order of the score, the highest string first.
pub(crate) fn order(cursor: &Cursor) -> [usize; 5] {
    let at = cursor.position();
    [
        at.staff.get(),
        at.voice.get(),
        at.measure.get(),
        at.beat.get(),
        usize::from(cursor.string),
    ]
}

/// Whether there is a note on the cursor's string.
fn has_note(song: &Song, cursor: &Cursor) -> bool {
    song.beat(cursor.position()).is_some_and(|beat| {
        !beat.is_grace()
            && beat.notes().any(|note| {
                note.kind() != NoteKind::Rest
                    && note
                        .string()
                        .is_ok_and(|string| string.get() == cursor.string)
            })
    })
}

/// Whether the beat at `at` has notes; `None` where there is no beat to edit.
fn sounds(song: &Song, at: BeatPosition) -> Option<bool> {
    let beat = song.beat(at).filter(|beat| !beat.is_grace())?;
    Some(beat.notes().next().is_some())
}

/// How many of `positions` come before `at` in its bar and voice.
fn before(positions: &[BeatPosition], at: BeatPosition) -> usize {
    let earlier = |other: &&BeatPosition| {
        BeatPosition {
            beat: at.beat,
            ..**other
        } == at
            && other.beat < at.beat
    };
    positions.iter().filter(earlier).count()
}

impl Places {
    /// Puts every cursor where `to` says.
    pub(crate) fn map(&mut self, to: impl Fn(&Cursor) -> Cursor) {
        for cursor in std::iter::once(&mut self.cursor).chain(&mut self.others) {
            *cursor = to(cursor);
        }
    }

    pub(crate) fn cursor(&self) -> Cursor {
        self.cursor
    }
}

impl TabEditor {
    /// Every cursor, the editor's own first.
    pub fn cursors(&self) -> Vec<Cursor> {
        let mut cursors = vec![self.cursor];
        cursors.extend(&self.others);
        cursors
    }

    /// Whether there is more than one cursor.
    pub fn has_several_cursors(&self) -> bool {
        !self.others.is_empty()
    }

    /// Whether the several cursors take their whole beats, not only the notes on their
    /// strings.
    pub fn cursors_take_beats(&self) -> bool {
        self.whole_beats
    }

    /// Whether one of several cursors has `place`: its string, or its beat when the cursors
    /// take whole beats.
    pub fn is_at_a_cursor(&self, place: Cursor) -> bool {
        self.has_several_cursors() && self.cursors().iter().any(|own| self.same(own, &place))
    }

    fn same(&self, a: &Cursor, b: &Cursor) -> bool {
        a.position() == b.position() && (self.whole_beats || a.string == b.string)
    }

    /// Goes back to the editor's own cursor.
    pub fn keep_one_cursor(&mut self) {
        self.others.clear();
        self.whole_beats = false;
    }

    /// Ctrl+click: adds a cursor at `place`, which becomes the editor's own, or takes away
    /// the one that is there. A place in another track, and any in step entry, just moves the
    /// one cursor.
    pub fn toggle_cursor(&mut self, mut place: Cursor) {
        place.clamp(self.song());
        self.selection = None;
        if self.step_entry || place.track != self.cursor.track {
            self.set_cursor(place);
            return;
        }
        self.pending = None;
        self.step = None;
        if let Some(index) = self.others.iter().position(|own| self.same(own, &place)) {
            self.others.remove(index);
        } else if !self.same(&self.cursor, &place) {
            self.others.push(self.cursor);
            self.cursor = place;
        } else if let Some(last) = self.others.pop() {
            self.cursor = last;
        }
        if self.others.is_empty() {
            self.whole_beats = false;
        }
    }

    /// Captures all cursors and whether they act on whole beats.
    pub fn places(&self) -> Places {
        Places {
            cursor: self.cursor,
            others: self.others.clone(),
            whole_beats: self.whole_beats,
        }
    }

    /// Restores cursors after temporary navigation within this document.
    pub fn restore_cursors(&mut self, places: Places) {
        self.go_to(places);
        self.cursor.clamp(self.editor.song());
        self.pending = None;
        self.step = None;
    }

    /// Puts the cursors back where an undone or redone edit was made.
    pub(crate) fn go_to(&mut self, places: Places) {
        self.keep_one_cursor();
        self.cursor = places.cursor;
        if !places.others.is_empty() && !self.step_entry {
            self.selection = None;
            self.others = places.others;
            self.whole_beats = places.whole_beats;
            self.settle();
        }
    }

    /// What tells whether an edit moved the beats the cursors are on; `None` for one cursor.
    pub(crate) fn shape(&self) -> Option<Shape> {
        if self.others.is_empty() {
            return None;
        }
        let song = self.song();
        Some(Shape {
            tracks: song.track_count(),
            measures: song.measure_count(),
            beats: self
                .cursors()
                .iter()
                .map(|cursor| cursor.beats_in(song, cursor.measure))
                .collect(),
        })
    }

    /// Puts the other cursors at `places`, where an edit took their notes; not after an edit
    /// that went back to one cursor.
    pub(crate) fn move_others(&mut self, places: Vec<Cursor>) {
        if self.has_several_cursors() {
            self.others = places;
            self.settle();
        }
    }

    /// Keeps the cursors inside the song, one per place.
    fn settle(&mut self) {
        let song = self.editor.song();
        self.cursor.clamp(song);
        let mut kept = vec![self.cursor];
        for mut cursor in std::mem::take(&mut self.others) {
            cursor.clamp(song);
            if !kept.contains(&cursor) {
                kept.push(cursor);
            }
        }
        kept.remove(0);
        self.others = kept;
        if self.others.is_empty() {
            self.whole_beats = false;
        }
    }

    /// Changes every cursor.
    fn each_cursor(&mut self, change: impl Fn(&mut Cursor)) {
        change(&mut self.cursor);
        self.others.iter_mut().for_each(change);
        self.settle();
    }

    /// The beats the cursors are on, each once, in the order of the score.
    pub fn cursor_beats(&self) -> Vec<BeatPosition> {
        let mut cursors = self.cursors();
        cursors.sort_by_key(order);
        let mut beats: Vec<_> = cursors.iter().map(Cursor::position).collect();
        beats.dedup();
        beats
    }

    /// Runs `action` at several cursors; `None` when it is one that runs as with one cursor
    /// (after going back to one, if it needs that).
    pub(crate) fn perform_at_cursors(
        &mut self,
        action: Action,
        now_ms: u64,
        pending: Option<PendingDigit>,
    ) -> Result<Option<Outcome>, EditError> {
        let id = match action {
            Action::Digit(digit) => return self.digit_at_cursors(digit, now_ms, pending).map(Some),
            Action::ChordDigit(_) | Action::Note { .. } => return Ok(None),
            Action::Plain(id) => id,
        };
        if let Some(VoiceAction::Move(to)) = id.voice_action() {
            let command = self.voice_move_at_cursors(to)?;
            return self.execute_command(command).map(Some);
        }
        let outcome = match id {
            ActionId::CursorLeft => self.move_all(Cursor::left),
            ActionId::CursorUpString | ActionId::CursorLineUp => self.change_strings(Cursor::up),
            ActionId::CursorDownString | ActionId::CursorLineDown => {
                self.change_strings(Cursor::down)
            }
            ActionId::PreviousMeasure => self.move_all(|at, song| at.to_measure(song, false)),
            ActionId::NextMeasure => self.move_all(|at, song| at.to_measure(song, true)),
            ActionId::CursorRight => self.all_right()?,
            ActionId::CursorMeasureStart | ActionId::CursorMeasureEnd => {
                let song = self.song().clone();
                self.whole_beats = false;
                self.each_cursor(|cursor| {
                    if id == ActionId::CursorMeasureStart {
                        cursor.start_of_measure(&song);
                    } else {
                        cursor.end_of_measure(&song);
                    }
                });
                Outcome::Moved
            }
            ActionId::SelectBeat | ActionId::SelectLineUp | ActionId::SelectLineDown => {
                self.whole_beats = true;
                Outcome::Moved
            }
            ActionId::ClearNote | ActionId::Delete | ActionId::DeleteBeat if self.whole_beats => {
                self.clear_beats()?
            }
            ActionId::ClearNote | ActionId::Delete => self.delete_notes()?,
            ActionId::DeleteBeat => self.delete_beats(self.cursor_beats())?,
            ActionId::InsertBeat => self.insert_beats()?,
            ActionId::DurationShorter => self.change_durations(true)?,
            ActionId::DurationLonger => self.change_durations(false)?,
            ActionId::Copy => {
                self.copy_at_cursors()?;
                // The cursors do not move, and the song stays as it is.
                Outcome::Nothing
            }
            ActionId::Cut => self.cut_at_cursors()?,
            ActionId::Paste => self.paste_clipboard()?,
            ActionId::CursorHome
            | ActionId::CursorEnd
            | ActionId::PreviousSection
            | ActionId::NextSection
            | ActionId::SelectAll
            | ActionId::SelectLeft
            | ActionId::SelectRight
            | ActionId::SelectHome
            | ActionId::SelectEnd
            | ActionId::CopyAllTracks
            | ActionId::PasteAround
            | ActionId::InsertMeasure
            | ActionId::DeleteMeasure
            | ActionId::ToggleStepEntry => {
                self.keep_one_cursor();
                return Ok(None);
            }
            // Playback, files, undo and the like do not care where the cursors are.
            _ => return Ok(None),
        };
        Ok(Some(outcome))
    }

    /// Moves every cursor, or none when one of them cannot go: they keep their places to
    /// each other.
    fn move_all(&mut self, step: impl Fn(&mut Cursor, &Song) -> bool) -> Outcome {
        self.whole_beats = false;
        let song = self.editor.song();
        let mut moved = self.cursors();
        if moved.iter_mut().all(|cursor| step(cursor, song)) {
            self.put(moved);
        }
        // Not "nothing", also where they stay: one cursor would leave for the next track.
        Outcome::Moved
    }

    /// Moves every cursor a string up or down; those at the edge wait there for the others.
    /// Cursors that meet on a string of one beat become one.
    fn change_strings(&mut self, step: impl Fn(&mut Cursor, &Song) -> bool) -> Outcome {
        self.whole_beats = false;
        let song = self.editor.song();
        let mut moved = self.cursors();
        for cursor in &mut moved {
            step(cursor, song);
        }
        self.put(moved);
        Outcome::Moved
    }

    fn put(&mut self, cursors: Vec<Cursor>) {
        let mut cursors = cursors.into_iter();
        if let Some(first) = cursors.next() {
            self.cursor = first;
            self.others = cursors.collect();
        }
        self.settle();
    }

    /// Every cursor one beat on, with the beats and the bar that need adding for it.
    fn all_right(&mut self) -> Result<Outcome, EditError> {
        self.whole_beats = false;
        let mut next = Vec::new();
        let mut commands = Vec::new();
        for cursor in self.cursors() {
            next.push(match self.advance_from(cursor)? {
                Advance::Move(to) => to,
                Advance::Edit(command, to) => {
                    if !commands.contains(&command) {
                        commands.push(command);
                    }
                    to
                }
            });
        }
        if commands.is_empty() {
            self.put(next);
            return Ok(Outcome::Moved);
        }
        self.batch(commands)?;
        self.put(next);
        Ok(Outcome::Edited)
    }

    fn batch(&mut self, commands: Vec<Command>) -> Result<Outcome, EditError> {
        if commands.is_empty() {
            return Ok(Outcome::Nothing);
        }
        self.execute(Command::Batch { commands }, self.cursor, false)
    }

    /// Types a fret digit at every cursor, on its string. As with one cursor, a second digit
    /// right after the first makes a two-digit fret and stays one undo step.
    fn digit_at_cursors(
        &mut self,
        digit: u8,
        now_ms: u64,
        pending: Option<PendingDigit>,
    ) -> Result<Outcome, EditError> {
        let joined = pending
            .filter(|previous| {
                previous.cursor == self.cursor
                    && now_ms.saturating_sub(previous.time_ms) <= FRET_DIGIT_WINDOW_MS
            })
            .and_then(|previous| previous.value.checked_mul(10)?.checked_add(digit))
            .filter(|value| *value <= self.max_typed_fret());
        if joined.is_some() {
            self.undo()?;
        }
        let fret = Fret::new(joined.unwrap_or(digit))?;
        let mut cursors = self.cursors();
        cursors.sort_by_key(order);
        let mut commands = Vec::new();
        for cursor in cursors {
            let at = cursor.position();
            if self.song().beat(at).is_none() && at.beat.get() == 0 {
                // A measure without beats: the note's beat comes first.
                let duration = self.entry_value;
                let beat = Command::InsertBeat { at, duration };
                if !commands.contains(&beat) {
                    commands.push(beat);
                }
            }
            let string = StringNumber::new(cursor.string)?;
            commands.push(Command::SetFret { at, string, fret });
        }
        let places = self.places();
        let outcome = self.batch(commands)?;
        self.go_to(places);
        if joined.is_none() {
            self.pending = Some(PendingDigit {
                cursor: self.cursor,
                value: digit,
                time_ms: now_ms,
            });
        }
        Ok(outcome)
    }

    /// Copies what the cursors are on and takes it away; the beats stay as rests.
    fn cut_at_cursors(&mut self) -> Result<Outcome, EditError> {
        self.copy_at_cursors()?;
        if !self.whole_beats {
            let commands = self.notes_cleared()?;
            return self.batch(commands);
        }
        let song = self.song();
        let mut beats = self.cursor_beats();
        beats.retain(|at| sounds(song, *at) == Some(true));
        let commands = beats.iter().rev().flat_map(|&at| graces::cut(song, at));
        let commands = commands.collect();
        // The grace notes of the beats go for good.
        let gone: Vec<_> = beats
            .iter()
            .map(|&at| {
                let start = graces::start(song, at).get();
                (at, at.beat.get().saturating_sub(start))
            })
            .collect();
        self.edit_beats(commands, |at| {
            let before = gone.iter().filter(|(own, _)| {
                own.beat <= at.beat
                    && *own
                        == BeatPosition {
                            beat: own.beat,
                            ..at
                        }
            });
            let before: usize = before.map(|(_, count)| *count).sum();
            at.beat.get().saturating_sub(before)
        })
    }

    /// The commands that delete the notes under the cursors. A note goes together with those
    /// tied to it, which a cursor may be on too.
    fn notes_cleared(&self) -> Result<Vec<Command>, EditError> {
        let mut song = self.song().clone();
        let mut cursors = self.cursors();
        cursors.sort_by_key(order);
        let mut commands = Vec::new();
        for cursor in cursors {
            if has_note(&song, &cursor) {
                let clear = Command::ClearNote {
                    at: cursor.position(),
                    string: StringNumber::new(cursor.string)?,
                };
                let _ = clear.apply(&mut song).map_err(EditError::Model)?;
                commands.push(clear);
            }
        }
        Ok(commands)
    }

    /// The edit that moves the notes under the cursors (all of their beats', when the cursors
    /// take those) to voice `to`.
    pub fn voice_move_at_cursors(&self, to: VoiceIndex) -> Result<Command, EditError> {
        let mut song = self.song().clone();
        let mut cursors = self.cursors();
        cursors.sort_by_key(order);
        if self.whole_beats {
            cursors.dedup_by_key(|cursor| cursor.position());
        }
        cursors.retain(|cursor| cursor.voice != to);
        let mut commands = Vec::new();
        // The last first: the beats before a moved note keep their numbers.
        for cursor in cursors.into_iter().rev() {
            // A note goes with those tied to it, which a cursor may be on too.
            let there = if self.whole_beats {
                sounds(&song, cursor.position()) == Some(true)
            } else {
                has_note(&song, &cursor)
            };
            if !there {
                continue;
            }
            let spot = BeatSpot {
                measure: cursor.measure,
                beat: cursor.beat,
            };
            let beat = self.whole_beats.then_some(Selection::Beats {
                track: cursor.track,
                staff: cursor.staff,
                voice: cursor.voice,
                anchor: spot,
                focus: spot,
            });
            let command = Command::voice_move(cursor, beat, to);
            let _ = command.apply(&mut song).map_err(EditError::Model)?;
            commands.push(command);
        }
        if commands.is_empty() {
            let problem = format!("no note there to move to {to}");
            return Err(EditError::Model(ModelError::Invalid(problem)));
        }
        Ok(Command::Batch { commands })
    }

    /// Deletes the notes under the cursors, and nothing else of their beats. Where none of
    /// the cursors has a note, the rests they are on go, as with one cursor.
    fn delete_notes(&mut self) -> Result<Outcome, EditError> {
        let commands = self.notes_cleared()?;
        if !commands.is_empty() {
            return self.batch(commands);
        }
        let mut rests = self.cursor_beats();
        rests.retain(|at| sounds(self.song(), *at) == Some(false));
        self.delete_beats(rests)
    }

    /// Makes the cursors' beats rests; when they all are, deletes them.
    fn clear_beats(&mut self) -> Result<Outcome, EditError> {
        let beats = self.cursor_beats();
        let commands: Vec<_> = beats
            .iter()
            .filter(|at| sounds(self.song(), **at) == Some(true))
            .map(|&at| Command::SetBeatRest { at })
            .collect();
        if commands.is_empty() {
            return self.delete_beats(beats);
        }
        self.batch(commands)
    }

    /// Deletes `beats` (in the order of the score), the last first so the others keep their
    /// numbers. The cursors stay on what follows.
    fn delete_beats(&mut self, mut beats: Vec<BeatPosition>) -> Result<Outcome, EditError> {
        beats.retain(|at| self.song().beat(*at).is_some());
        let commands = beats.iter().rev().map(|&at| Command::DeleteBeat { at });
        self.edit_beats(commands.collect(), |at| {
            at.beat.get().saturating_sub(before(&beats, at))
        })
    }

    /// Adds a beat before each cursor's, as long as that one; the cursors go to the new ones.
    fn insert_beats(&mut self) -> Result<Outcome, EditError> {
        let beats = self.cursor_beats();
        let mut commands = Vec::new();
        for &at in beats.iter().rev() {
            let duration = self.value_at(at);
            commands.push(Command::InsertBeat { at, duration });
        }
        self.edit_beats(commands, |at| {
            at.beat.get().saturating_add(before(&beats, at))
        })
    }

    /// Runs `commands`, which add or remove beats; each cursor goes to beat `new` of its bar.
    fn edit_beats(
        &mut self,
        commands: Vec<Command>,
        new: impl Fn(BeatPosition) -> usize,
    ) -> Result<Outcome, EditError> {
        let mut places = self.places();
        let outcome = self.batch(commands)?;
        if outcome == Outcome::Edited {
            for cursor in std::iter::once(&mut places.cursor).chain(&mut places.others) {
                cursor.beat = BeatIndex::new(new(cursor.position()));
            }
            self.go_to(places);
        }
        Ok(outcome)
    }

    /// Halves or doubles the length of every cursor's beat.
    fn change_durations(&mut self, shorter: bool) -> Result<Outcome, EditError> {
        let own = self.cursor.position();
        let mut commands = Vec::new();
        let mut entry = None;
        for at in self.cursor_beats() {
            if let Some(duration) = self.changed_duration(at, shorter)? {
                if at == own {
                    entry = Some(duration);
                }
                commands.push(Command::SetDuration { at, duration });
            }
        }
        let outcome = self.batch(commands)?;
        if let Some(duration) = entry {
            self.entry_value = duration;
        }
        Ok(outcome)
    }
}
