//! The cursor on standard notation: it is on a line or space of the staff instead of a
//! string, and notes are entered there by pitch. Which of the two it is depends on the staff
//! that was clicked; a track without tablature has only this one. The string and the fret
//! of a note entered this way come from the [fingering](crate::fingering), so the tablature
//! says the same.
//!
//! The cursor keeps its string: that of the note on its line or, where there is none, one the
//! beat does not use. So what acts on "the note at the cursor" needs to know nothing of this.

use gscore_model::{
    Accidental, BeatIndex, BeatKind, BeatPosition, Duration, Fret, InstrumentKind, NoteEffect,
    NoteKind, NoteValue, StaffIndex, StringNumber, TrackView,
};

use crate::action::{Action, ActionId};
use crate::command::Command;
use crate::cursor::Cursor;
use crate::editor::EditError;
use crate::fingering::{FingeringError, Neck, Place, hand_before};
use crate::tab_editor::{Outcome, TabEditor};

/// The line of the written middle C, where a grand staff is divided. A guitar sounds an octave
/// lower there.
const MIDDLE_C_LINE: i32 = 28;
/// The pitch of middle C.
const MIDDLE_C: u8 = 60;
/// The pitches the cursor goes to: a piano's.
const PITCHES: std::ops::RangeInclusive<u8> = 21..=108;
/// How high above its strings a keyboard's note may be stored: they are stand-ins.
const KEYBOARD_FRETS: u8 = 60;

/// Where the cursor is on standard notation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StaffCursor {
    /// The line or space, as a step of the written scale (C4 is 28, see
    /// [`TrackView::written_step`]).
    pub step: i32,
    /// The string of the note that is there, if there is one.
    pub string: Option<StringNumber>,
}

/// What the editor keeps of it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct StaffLine {
    /// The notation staff was chosen, of a track that shows the tablature too.
    chosen: bool,
    /// The cursor's line, while it is on the notation staff.
    step: Option<i32>,
}

/// How the cursor finds its line after something happened.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Settle {
    /// It was put there.
    Step(i32),
    /// An edit: on the note of its string, or the one entered last.
    Note,
    /// It went to another beat: to the note nearest to its line.
    Beat,
}

impl TabEditor {
    /// Whether the cursor is on standard notation (never one of several cursors).
    pub fn on_notation(&self) -> bool {
        if self.has_several_cursors() {
            return false;
        }
        let staff = self.song().staff(self.cursor.track, self.cursor.staff);
        staff.is_some_and(|staff| {
            has_lines(staff) && (self.staff_line.chosen || !staff.staves().tablature())
        })
    }

    /// Where the cursor is on standard notation; `None` while it is on the tablature.
    pub fn staff_cursor(&self) -> Option<StaffCursor> {
        if !self.on_notation() {
            return None;
        }
        let step = self.staff_line.step.unwrap_or_else(|| self.usual_step());
        let own =
            |(at, string): &(i32, StringNumber)| *at == step && string.get() == self.cursor.string;
        let heads = self.heads(self.cursor.position());
        let there = heads.iter().find(|head| own(head));
        let there = there.or_else(|| heads.iter().find(|(at, _)| *at == step));
        Some(StaffCursor {
            step,
            string: there.map(|(_, string)| *string),
        })
    }

    /// The written name of the note at the cursor or, where none is, of the one its line
    /// stands for.
    pub fn staff_cursor_name(&self) -> Option<String> {
        let here = self.staff_cursor()?;
        let staff = self.song().staff(self.cursor.track, self.cursor.staff)?;
        let beat = self.song().beat(self.cursor.position());
        let own = here.string.zip(beat).and_then(|(string, beat)| {
            let note = beat
                .notes()
                .find(|note| note.string().ok() == Some(string))?;
            Some(staff.spelling(&note, self.key())?.accidental)
        });
        Some(staff.step_name(here.step, self.key(), own))
    }

    /// Whether the keyboard writes to the standard notation or the tablature, where a track
    /// shows both.
    pub fn choose_notation(&mut self, notation: bool) {
        if self.staff_line.chosen != notation {
            self.staff_line.chosen = notation;
            self.settle_line(Settle::Note);
        }
    }

    /// Puts the cursor on the notation staff: on `step` of the beat at `cursor`.
    pub fn set_cursor_on_staff(&mut self, cursor: Cursor, step: i32) {
        self.staff_line.chosen = true;
        self.set_cursor(cursor);
        self.settle_line(Settle::Step(step));
    }

    /// The length a note written into the beat at `at` gets: the beat's own, or step entry's
    /// where the beat has no notes yet.
    pub fn length_written_at(&self, at: BeatPosition) -> NoteValue {
        let beat = self.song().beat(at);
        let own = beat.filter(|_| !self.step_entry || !self.notes_at(at).is_empty());
        own.and_then(|beat| beat.note_value().ok())
            .unwrap_or(self.entry_value)
    }

    /// The fret a click on the tablature writes in step entry: the one typed or dragged last,
    /// the open string before that. `None` on a drum kit, whose numbers are its sounds, until
    /// one was typed.
    pub fn next_fret(&self, at: Cursor) -> Option<Fret> {
        let staff = self.song().staff(at.track, at.staff);
        let drums = staff.is_none_or(|staff| staff.is_percussion());
        self.typed_fret.or((!drums).then_some(Fret::OPEN))
    }

    /// The fret of the note on the cursor's string, if one is there.
    pub fn fret_at(&self, at: Cursor) -> Option<Fret> {
        let notes = self.notes_at(at.position());
        let own = notes.iter().find(|note| note.string.get() == at.string);
        own.map(|note| note.fret)
    }

    /// Writes `fret` on the string of `cursor`, as step entry's drag on the tablature does
    /// when it is let go. The next click writes it too. A note there gets the new fret.
    pub fn write_fret(&mut self, cursor: Cursor, fret: Fret) -> Result<Outcome, EditError> {
        self.typed_fret = Some(fret);
        if self.fret_at(cursor) == Some(fret) {
            self.close_step();
            self.choose_notation(false);
            self.set_cursor(cursor);
            return Ok(Outcome::Moved);
        }
        self.click_string(cursor)
    }

    /// Step entry's click on the notation staff: writes a note on `step` of the beat at
    /// `cursor`. A beat with notes gets it as one more of its chord; a note that is there
    /// already goes out again. The cursor stays on the beat: the pointer says where the next
    /// note goes, and only notes from the keyboard or MIDI need it to move on.
    pub fn click_staff(&mut self, cursor: Cursor, step: i32) -> Result<Outcome, EditError> {
        self.last_command = None;
        self.close_step();
        self.set_cursor_on_staff(cursor, step);
        match self.staff_cursor().and_then(|own| own.string) {
            Some(string) => self.take_out(string, Settle::Step(step)),
            None => {
                let at = self.cursor;
                let outcome = self.enter_note()?;
                self.stay_on(at);
                Ok(outcome)
            }
        }
    }

    /// Back to the beat a click wrote a note into. What comes after it is there already.
    fn stay_on(&mut self, beat: Cursor) {
        self.cursor = Cursor {
            string: self.cursor.string,
            ..beat
        };
        self.cursor.clamp(self.editor.song());
        self.settle_line(Settle::Note);
    }

    /// Step entry's click on the tablature: writes [`Self::next_fret`] on the string of
    /// `cursor`, as [`Self::click_staff`] writes a note. Without one the cursor just goes there.
    pub fn click_string(&mut self, cursor: Cursor) -> Result<Outcome, EditError> {
        self.last_command = None;
        self.close_step();
        self.staff_line.chosen = false;
        self.set_cursor(cursor);
        let Some(fret) = self.next_fret(self.cursor) else {
            return Ok(Outcome::Moved);
        };
        let place = Place {
            string: self.string()?,
            fret,
        };
        let notes = self.notes_at(self.cursor.position());
        if notes.contains(&place) {
            return self.take_out(place.string, Settle::Note);
        }
        let at = self.cursor;
        let outcome = if notes.is_empty() {
            self.enter_places(vec![place], false)?
        } else {
            self.set_fret(place)?
        };
        self.stay_on(at);
        Ok(outcome)
    }

    /// What `action` does on standard notation, where that differs from the tablature.
    pub(crate) fn perform_on_staff(
        &mut self,
        action: Action,
    ) -> Result<Option<Outcome>, EditError> {
        let outcome = match action {
            Action::Plain(ActionId::EnterNote) => self.enter_note()?,
            Action::Plain(id) if let Some((up, with_note)) = vertical(id) => {
                self.close_step();
                self.step = None;
                if self.selection.take().is_some() {
                    // As on the tablature: the selection ends first.
                    Outcome::Moved
                } else {
                    self.go_vertically(up, with_note)?
                }
            }
            Action::Digit(_) | Action::ChordDigit(_) => {
                let tablature = self
                    .song()
                    .staff(self.cursor.track, self.cursor.staff)
                    .is_some_and(|staff| staff.staves().tablature());
                return Err(EditError::Unsupported(
                    if tablature {
                        "Frets are typed on the tablature: click it first."
                    } else {
                        "Frets are typed on the tablature, which this track does not show."
                    }
                    .to_owned(),
                ));
            }
            _ => return Ok(None),
        };
        Ok(Some(outcome))
    }

    /// Writes the note of the cursor's line. In step entry a beat without notes gets the
    /// entry length and the cursor moves on.
    fn enter_note(&mut self) -> Result<Outcome, EditError> {
        let Some(StaffCursor { step, string: None }) = self.staff_cursor() else {
            return Ok(Outcome::Nothing);
        };
        let at = self.cursor.position();
        let place = self.place_on(step)?;
        let outcome = if self.step_entry && self.notes_at(at).is_empty() {
            let outcome = self.enter_places(vec![place], false)?;
            self.settle_line(Settle::Note);
            outcome
        } else {
            let outcome = self.set_fret(place)?;
            self.settle_line(Settle::Step(step));
            outcome
        };
        Ok(outcome)
    }

    /// Puts a note into the cursor's beat, which keeps its length.
    fn set_fret(&mut self, place: Place) -> Result<Outcome, EditError> {
        let at = self.cursor.position();
        self.step = None;
        let note = Command::SetFret {
            at,
            string: place.string,
            fret: place.fret,
        };
        let command = if self.song().beat(at).is_none() {
            // A measure without beats (an empty GP7 bar): the note's beat comes first.
            let duration = self.entry_value;
            Command::Batch {
                commands: vec![Command::InsertBeat { at, duration }, note],
            }
        } else {
            note
        };
        self.execute(command, self.cursor, false)
    }

    fn take_out(&mut self, string: StringNumber, settle: Settle) -> Result<Outcome, EditError> {
        self.step = None;
        let at = self.cursor.position();
        let outcome = self.execute(Command::ClearNote { at, string }, self.cursor, false)?;
        self.settle_line(settle);
        Ok(outcome)
    }

    /// One line or space up or down: the note at the cursor or, without one or without
    /// `with_note`, the cursor alone.
    fn go_vertically(&mut self, up: bool, with_note: bool) -> Result<Outcome, EditError> {
        let Some(here) = self.staff_cursor() else {
            return Ok(Outcome::Nothing);
        };
        let by = if up { 1 } else { -1 };
        match here.string.filter(|_| with_note) {
            Some(string) => self.move_note(here.step, string, by),
            None => Ok(self.move_line(here.step.saturating_add(by), up)),
        }
    }

    fn move_note(
        &mut self,
        from: i32,
        string: StringNumber,
        by: i32,
    ) -> Result<Outcome, EditError> {
        let at = self.cursor.position();
        let song = self.song();
        let key = self.key();
        // Past the chord's other notes: two of them on one line would look like one.
        let heads = self.heads(at);
        let mut step = from.saturating_add(by);
        while heads.iter().any(|(other, _)| *other == step) {
            step = step.saturating_add(by);
        }
        let staff = song.staff(at.track, at.staff);
        let octave = song.octave_at(at);
        let to = staff.and_then(|staff| staff.pitch_on_step(step, key, octave));
        let pitch = staff.zip(song.beat(at)).and_then(|(staff, beat)| {
            let note = beat.notes().find(|note| note.string().ok() == Some(string));
            staff.written_pitch(&note?).ok()
        });
        let (Some(to), Some(pitch)) = (to, pitch) else {
            return Ok(Outcome::Nothing);
        };
        let command = match i32::from(to.get()).saturating_sub(i32::from(pitch.get())) {
            // The same key on a piano, written on the next line (E sharp to F).
            0 => Command::SetNoteEffect {
                at,
                string,
                effect: NoteEffect::Accidental(None::<Accidental>),
            },
            semitones => Command::MoveNote {
                at,
                string,
                semitones,
            },
        };
        let outcome = self.execute(command, self.cursor, false)?;
        self.settle_line(Settle::Step(step));
        Ok(outcome)
    }

    /// The cursor alone goes to `step`. On a grand staff middle C is the way to the other
    /// staff, as the notes are divided there.
    fn move_line(&mut self, step: i32, up: bool) -> Outcome {
        let key = self.key();
        let song = self.editor.song();
        let track = song.track(self.cursor.track);
        let staff = song.staff(self.cursor.track, self.cursor.staff);
        let octave = song.octave_at(self.cursor.position());
        let pitch = staff.and_then(|staff| staff.pitch_on_step(step, key, octave));
        if !pitch.is_some_and(|pitch| PITCHES.contains(&pitch.get())) {
            return Outcome::Nothing;
        }
        let staves = track.map_or(1, |track| track.staff_count());
        let own = self.cursor.staff.get();
        let other = if up {
            own.checked_sub(1).filter(|_| step >= MIDDLE_C_LINE)
        } else {
            let below = own.saturating_add(1);
            (below < staves && step < MIDDLE_C_LINE).then_some(below)
        };
        if let Some(other) = other {
            let onset = onset_of(song, self.cursor);
            self.cursor.staff = StaffIndex::new(other);
            self.cursor.beat = beat_at(song, self.cursor, onset);
            self.cursor.clamp(song);
        }
        self.settle_line(Settle::Step(step));
        Outcome::Moved
    }

    /// Puts the cursor on a line and its string beside it (see the module's own words).
    pub(crate) fn settle_line(&mut self, how: Settle) {
        if !self.on_notation() {
            self.staff_line.step = None;
            return;
        }
        let at = self.cursor.position();
        let heads = self.heads(at);
        let line = self.staff_line.step.unwrap_or_else(|| self.usual_step());
        let nearest = || {
            let away = |(step, _): &&(i32, StringNumber)| step.abs_diff(line);
            heads.iter().min_by_key(away).map(|(step, _)| *step)
        };
        let step = match how {
            Settle::Step(step) => step,
            Settle::Note => on_string(&heads, self.cursor.string)
                .or_else(|| self.stepped_line())
                .unwrap_or(line),
            Settle::Beat => nearest().unwrap_or(line),
        };
        self.staff_line.step = Some(step);
        if on_string(&heads, self.cursor.string) == Some(step) {
            return;
        }
        let there = heads.iter().find(|(own, _)| *own == step);
        let string = there.map(|(_, string)| *string).or_else(|| {
            let place = self.place_on(step).ok().map(|place| place.string);
            place.or_else(|| self.free_string())
        });
        if let Some(string) = string {
            self.cursor.string = string.get();
        }
    }

    /// A string the cursor's beat has no note on.
    fn free_string(&self) -> Option<StringNumber> {
        let at = self.cursor.position();
        let count = self.song().staff(at.track, at.staff)?.string_count();
        let taken = self.notes_at(at);
        (1..=u8::try_from(count).ok()?)
            .filter_map(|string| StringNumber::new(string).ok())
            .find(|string| taken.iter().all(|note| note.string != *string))
    }

    /// The line of the note step entry entered last.
    fn stepped_line(&self) -> Option<i32> {
        let (at, string) = self.stepped_note()?;
        on_string(&self.heads(at), string.get())
    }

    /// Where a note on `step` goes: beside the notes the cursor's beat has.
    fn place_on(&self, step: i32) -> Result<Place, EditError> {
        let song = self.song();
        let at = self.cursor.position();
        let staff = song
            .staff(at.track, at.staff)
            .ok_or(FingeringError::NoStrings)?;
        let pitch = staff
            .pitch_on_step(step, self.key(), song.octave_at(at))
            .ok_or(FingeringError::NoStrings)?;
        let neck = written_neck(staff)?;
        let beside = self.notes_at(at);
        Ok(neck.place_note(pitch.get(), hand_before(song, &self.cursor), &beside)?)
    }

    /// The notes of a beat; none for a rest.
    fn notes_at(&self, at: BeatPosition) -> Vec<Place> {
        let beat = self.song().beat(at);
        let beat = beat.filter(|beat| beat.kind() == BeatKind::Normal);
        let notes = beat.into_iter().flat_map(|beat| beat.notes());
        notes
            .filter(|note| note.kind() != NoteKind::Rest)
            .filter_map(|note| {
                let string = note.string().ok()?;
                // A keyboard's note under its string holds the string all the same.
                let fret = note.fret().unwrap_or(Fret::OPEN);
                Some(Place { string, fret })
            })
            .collect()
    }

    /// The lines a beat's notes are on, with their strings.
    fn heads(&self, at: BeatPosition) -> Vec<(i32, StringNumber)> {
        let song = self.song();
        let key = song.key_signature(at.measure).map_or(0, |own| own.key);
        let Some((staff, beat)) = song.staff(at.track, at.staff).zip(song.beat(at)) else {
            return Vec::new();
        };
        if beat.kind() != BeatKind::Normal {
            return Vec::new();
        }
        let octave = song.octave_at(at);
        beat.notes()
            .filter(|note| note.kind() != NoteKind::Rest)
            .filter_map(|note| {
                let step = staff.written_step(&note, key, octave)?;
                Some((step, note.string().ok()?))
            })
            .collect()
    }

    /// The song's key in the cursor's bar.
    fn key(&self) -> i8 {
        let signature = self.song().key_signature(self.cursor.measure);
        signature.map_or(0, |signature| signature.key)
    }

    /// The line the cursor starts on: near the notes before it.
    fn usual_step(&self) -> i32 {
        let song = self.song();
        let key = self.key();
        let staff = song.staff(self.cursor.track, self.cursor.staff);
        let near = staff
            .and_then(|staff| written_neck(staff).ok())
            .map_or(i16::from(MIDDLE_C), |neck| self.reference_pitch(&neck));
        let octave = song.octave_at(self.cursor.position());
        let away = |step: &i32| {
            let pitch = staff.and_then(|staff| staff.pitch_on_step(*step, key, octave));
            pitch.map_or(u16::MAX, |pitch| i16::from(pitch.get()).abs_diff(near))
        };
        (0..70).min_by_key(away).unwrap_or(28)
    }
}

/// Whether `id` goes up or down (true: up), and whether it takes the note along.
fn vertical(id: ActionId) -> Option<(bool, bool)> {
    Some(match id {
        ActionId::CursorUpString => (true, true),
        ActionId::CursorDownString => (false, true),
        ActionId::CursorLineUp => (true, false),
        ActionId::CursorLineDown => (false, false),
        _ => return None,
    })
}

fn on_string(heads: &[(i32, StringNumber)], string: u8) -> Option<i32> {
    let own = heads.iter().find(|(_, own)| own.get() == string);
    own.map(|(step, _)| *step)
}

/// Whether `staff` shows standard notation whose lines are pitches: a drum's are not.
fn has_lines(staff: TrackView<'_>) -> bool {
    !staff.is_percussion() && staff.staves().notation() && written_neck(staff).is_ok()
}

/// The strings of `staff` with the pitches they are written at. A keyboard or a voice has
/// stand-in strings without an end.
fn written_neck(staff: TrackView<'_>) -> Result<Neck, FingeringError> {
    let tuning = staff.note_tuning().ok().flatten();
    let strings: Vec<_> = tuning
        .into_iter()
        .flatten()
        .filter_map(|own| {
            let open = staff.written_pitch_at(own.string, Fret::OPEN).ok()?;
            Some((own.string, open.get()))
        })
        .collect();
    if strings.is_empty() {
        return Err(FingeringError::NoStrings);
    }
    let frets = if staff.instrument_kind() == InstrumentKind::Strings {
        staff.fret_count()
    } else {
        KEYBOARD_FRETS
    };
    Ok(Neck::new(strings, frets))
}

/// When the cursor's beat starts in its bar.
fn onset_of(song: &gscore_model::Song, cursor: Cursor) -> Duration {
    starts(song, cursor)
        .into_iter()
        .find(|(beat, _)| *beat == cursor.beat)
        .map_or(Duration::ZERO, |(_, onset)| onset)
}

/// The beat of the cursor's voice that sounds at `onset`.
fn beat_at(song: &gscore_model::Song, cursor: Cursor, onset: Duration) -> BeatIndex {
    starts(song, cursor)
        .into_iter()
        .take_while(|(_, start)| *start <= onset)
        .last()
        .map_or(BeatIndex::new(0), |(beat, _)| beat)
}

/// The beats of the cursor's voice in its bar with their starts, without grace notes.
fn starts(song: &gscore_model::Song, cursor: Cursor) -> Vec<(BeatIndex, Duration)> {
    let staff = song.staff(cursor.track, cursor.staff);
    let bar = staff.and_then(|staff| staff.measure(cursor.measure));
    let voice = bar.and_then(|bar| bar.voice(cursor.voice));
    let mut at = Duration::ZERO;
    let mut starts = Vec::new();
    for beat in voice.iter().flat_map(|voice| voice.beats()) {
        if beat.is_grace() {
            continue;
        }
        starts.push((beat.index(), at));
        let end = beat.duration().and_then(|length| at.checked_add(length));
        let Ok(end) = end else {
            break;
        };
        at = end;
    }
    starts
}
