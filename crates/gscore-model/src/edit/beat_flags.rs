//! Whole-beat and whole-note switches the edit palette uses: making a beat a rest and
//! tying a note to the one before it.

use std::sync::atomic::{AtomicU64, Ordering};

use gscore_gp::{BeatStatus, NoteType};

use super::{Change, ChangeKind};
use crate::Fret;
use crate::error::ModelError;
use crate::position::{BeatIndex, BeatPosition, MeasureIndex, StringNumber};
use crate::song::Song;
use crate::views::NoteKind;

/// Distinguishes the notes one tie action added, so untying takes back that action alone
/// and leaves a chain an earlier tie made in place.
static NEXT_TIE_CHAIN: AtomicU64 = AtomicU64::new(1);

/// An id no note has used before, for one tie action.
fn new_tie_chain() -> u64 {
    let id = NEXT_TIE_CHAIN.fetch_add(1, Ordering::Relaxed);
    if id == 0 {
        // After a wrap: 1 is as good as any id no current note uses.
        1
    } else {
        id
    }
}

impl Song {
    /// Sets the text written above the beat (Guitar Pro's beat text); an empty text removes
    /// it. The text is what is shown, not a section title.
    pub fn set_beat_text(&mut self, at: BeatPosition, text: &str) -> Result<Change, ModelError> {
        if text.chars().count() > crate::techniques::MAX_BEAT_TEXT_CHARS {
            return Err(ModelError::Invalid(format!(
                "the beat text is longer than {} characters",
                crate::techniques::MAX_BEAT_TEXT_CHARS
            )));
        }
        let previous = self
            .beat(at)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no such beat")))?
            .text()
            .to_owned();
        let text = text.to_owned();
        self.edit_measure_at(at, move |measure| {
            beat_mut(measure, at)?.text = text;
            Ok(Change {
                kind: ChangeKind::BeatText { at, previous },
            })
        })
    }

    /// Makes the beat a grace beat (its notes are ornaments for the next beat and take no
    /// time, Guitar Pro's `<GraceNotes>`), or an ordinary beat again. A placeholder beat
    /// cannot be one.
    pub fn set_grace_beat(&mut self, at: BeatPosition, grace: bool) -> Result<Change, ModelError> {
        let beat = self
            .beat(at)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no such beat")))?;
        if beat.kind() == crate::views::BeatKind::Empty {
            return Err(ModelError::Invalid(format!(
                "{at}: a placeholder beat cannot be a grace beat"
            )));
        }
        let previous = beat.is_grace();
        self.edit_measure_at(at, |measure| {
            let beat = beat_mut(measure, at)?;
            beat.grace = grace;
            let notes = beat.notes.iter_mut();
            let graces = notes
                .map(|note| {
                    let own = note.effect.grace.clone();
                    if grace != previous {
                        note.effect.grace = None;
                    }
                    own
                })
                .collect();
            Ok(Change {
                kind: ChangeKind::GraceBeat {
                    at,
                    previous,
                    graces,
                },
            })
        })
    }

    /// Makes the beat a rest: its notes go and its status becomes a rest. The length and
    /// the beat's own effects stay. Undo puts the notes back.
    pub fn set_beat_rest(&mut self, at: BeatPosition) -> Result<Change, ModelError> {
        let previous_status = self
            .beat(at)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no such beat")))?
            .inner
            .status
            .clone();
        self.edit_measure_at(at, |measure| {
            let beat = beat_mut(measure, at)?;
            let notes = std::mem::take(&mut beat.notes);
            beat.status = BeatStatus::Rest;
            Ok(Change {
                kind: ChangeKind::BeatNotes {
                    at,
                    previous_status,
                    notes,
                },
            })
        })
    }

    /// Makes the note on `string` a dead (muted, "x") note, or a normal note again.
    pub fn set_note_dead(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        dead: bool,
    ) -> Result<Change, ModelError> {
        self.edit_measure_at(at, |measure| {
            let beat = beat_mut(measure, at)?;
            let note = beat
                .notes
                .iter_mut()
                .find(|note| u8::try_from(note.string).ok() == Some(string.get()))
                .ok_or_else(|| ModelError::Invalid(format!("{at} has no {string}")))?;
            let previous = note.kind.clone();
            note.kind = if dead {
                NoteType::Dead
            } else {
                NoteType::Normal
            };
            Ok(Change {
                kind: ChangeKind::NoteDead {
                    at,
                    string,
                    previous,
                },
            })
        })
    }

    /// Whether every note of the beat that can continue a note on its own string is
    /// already tied. `None` when the beat has no note to tie.
    ///
    /// Each string reaches back to its own last note: a chord whose strings were played at
    /// different earlier beats gets one tie per string, some longer than others, as Guitar
    /// Pro does.
    pub fn beat_tie_state(&self, at: BeatPosition) -> Option<bool> {
        let beat = self.beat(at)?;
        // An empty beat (a new bar's rest) can be tied: clicking makes it a tie chord.
        if beat.notes().next().is_none() {
            return last_notes_before(self, at, None).map(|_| false);
        }
        let mut found = false;
        let mut all_tied = true;
        // A string of the last chord the beat does not hold yet: tying makes it a tie.
        if let Some((_, chord)) = last_notes_before(self, at, None)
            && chord
                .iter()
                .any(|(string, _)| !beat.notes().any(|note| note.string().ok() == Some(*string)))
        {
            found = true;
            all_tied = false;
        }
        for note in beat.notes() {
            if note.kind() == NoteKind::Tie {
                found = true;
                continue;
            }
            let Ok(string) = note.string() else {
                continue;
            };
            // A note with nothing before it on its string has no tie to make.
            if last_notes_before(self, at, Some(string)).is_some() {
                found = true;
                all_tied = false;
            }
        }
        found.then_some(all_tied)
    }

    /// Holds the last chord through the beat: every string of that chord gets a tie note
    /// (a note the beat has on it becomes the tie), and the beat's notes on other strings
    /// are tied to their own strings' last notes, all across rests and barlines. Untying
    /// removes those ties.
    pub fn set_beat_tie(&mut self, at: BeatPosition, tie: bool) -> Result<Change, ModelError> {
        if !tie {
            return self.remove_beat_tie(at);
        }
        // The notes the beat is to tie: every string of the last chord (each may reach
        // further back than that chord), and the beat's own notes on other strings.
        let mut strings: Vec<StringNumber> = last_notes_before(self, at, None)
            .map(|(_, notes)| notes.iter().map(|(string, _)| *string).collect())
            .unwrap_or_default();
        if let Some(beat) = self.beat(at) {
            for string in beat.notes().filter_map(|note| note.string().ok()) {
                if !strings.contains(&string) {
                    strings.push(string);
                }
            }
        }
        let chain = new_tie_chain();
        let mut changes = Vec::new();
        let mut any = false;
        for string in strings {
            match self.tie_beat_string(at, string, chain) {
                Ok(part) => {
                    any |= !part.is_empty();
                    changes.extend(part);
                }
                Err(error) => {
                    self.undo_all(&changes);
                    return Err(error);
                }
            }
        }
        if !any {
            // A beat whose ties are already there (created where no earlier note is) has
            // nothing to tie; report it as done so `enabled` and `apply` agree.
            if self
                .beat(at)
                .is_some_and(|beat| beat.notes().any(|note| note.kind() == NoteKind::Tie))
            {
                return Ok(Change::batch(Vec::new()));
            }
            return Err(ModelError::Invalid(format!(
                "{at}: no note to tie to an earlier beat"
            )));
        }
        Ok(Change::batch(changes))
    }

    /// Ties one string of the beat to its own last note before the beat, filling the rests
    /// in between with ties. Empty when that string has no earlier note.
    fn tie_beat_string(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        chain: u64,
    ) -> Result<Vec<Change>, ModelError> {
        let Some((from, notes)) = last_notes_before(self, at, Some(string)) else {
            return Ok(Vec::new());
        };
        let Some((_, fret)) = notes.first().copied() else {
            return Ok(Vec::new());
        };
        let mut changes = self.fill_tie_gap(from, at, &[(string, fret)], chain)?;
        if let Err(error) = self.tie_target(at, string, fret, chain, &mut changes) {
            self.undo_all(&changes);
            return Err(error);
        }
        Ok(changes)
    }

    /// Ties or creates the target note of a tie action, recording what it changed in
    /// `changes`.
    fn tie_target(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        fret: Fret,
        chain: u64,
        changes: &mut Vec<Change>,
    ) -> Result<(), ModelError> {
        let existing = self
            .beat(at)
            .and_then(|beat| beat.notes().find(|note| note.string().ok() == Some(string)));
        match existing {
            Some(note) if note.kind() == NoteKind::Tie => Ok(()),
            Some(_) => {
                let tied = self.set_note_tie_kind(at, string, true)?;
                changes.push(tied);
                self.set_tie_chain(at, string, chain, false)
            }
            None => {
                let created = self.set_note(at, string, fret)?;
                changes.push(created);
                self.set_tie_chain(at, string, chain, true)?;
                let tied = self.set_note_tie_kind(at, string, true)?;
                changes.push(tied);
                Ok(())
            }
        }
    }

    /// Ties the note on `string` to the last note on that string before it (or removes the
    /// tie). Rests and barlines in between do not stop it: as in Guitar Pro, the beats in
    /// between get the note as ties too, so it is held all the way. A note that does not
    /// exist yet is created with the earlier note's fret.
    pub fn set_note_tie(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        tie: bool,
    ) -> Result<Change, ModelError> {
        if !tie {
            return self.untie_note(at, string);
        }
        let exists = self
            .beat(at)
            .is_some_and(|beat| beat.notes().any(|note| note.string().ok() == Some(string)));
        let earlier = last_notes_before(self, at, Some(string));
        // A note with nothing before it can still be marked as a (dangling) tie: whether
        // that makes musical sense is the user's call.
        if exists && earlier.is_none() {
            return self.set_note_tie_kind(at, string, true);
        }
        let chain = new_tie_chain();
        match self.tie_note(at, string, chain) {
            Ok(changes) if !changes.is_empty() => Ok(Change::batch(changes)),
            Ok(_) if exists => Ok(Change::batch(Vec::new())),
            Ok(_) => Err(ModelError::Invalid(format!(
                "{at}: no earlier note on {string} to tie to"
            ))),
            Err(error) => Err(error),
        }
    }

    /// Ties one note to its own last note before the beat.
    fn tie_note(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        chain: u64,
    ) -> Result<Vec<Change>, ModelError> {
        let Some((from, notes)) = last_notes_before(self, at, Some(string)) else {
            return Ok(Vec::new());
        };
        let Some((_, fret)) = notes.first().copied() else {
            return Ok(Vec::new());
        };
        let mut changes = self.fill_tie_gap(from, at, &[(string, fret)], chain)?;
        if let Err(error) = self.tie_target(at, string, fret, chain, &mut changes) {
            self.undo_all(&changes);
            return Err(error);
        }
        Ok(changes)
    }

    /// Whether the note on `string` is tied, or `Some(false)` when it does not exist yet
    /// but an earlier beat plays that string (so a tie can create it).
    pub fn note_tie_state(&self, at: BeatPosition, string: StringNumber) -> Option<bool> {
        if let Some(note) = self
            .beat(at)
            .and_then(|beat| beat.notes().find(|note| note.string().ok() == Some(string)))
        {
            return Some(note.kind() == NoteKind::Tie);
        }
        notes_before(self, at, Some(string)).map(|_| false)
    }

    /// Unties one note: takes back the rests and tied notes its tie action filled in, then
    /// removes the tied note itself (when the tie created it) or makes it normal again.
    fn untie_note(&mut self, at: BeatPosition, string: StringNumber) -> Result<Change, ModelError> {
        let Some(note) = self
            .beat(at)
            .and_then(|beat| beat.notes().find(|note| note.string().ok() == Some(string)))
        else {
            return Err(ModelError::Invalid(format!("{at}: no note on {string}")));
        };
        if note.kind() != NoteKind::Tie {
            return self.set_note_tie_kind(at, string, false);
        }
        let chain = note.tie_chain();
        let filled = note.is_tie_filled();
        let mut changes = Vec::new();
        if chain != 0 {
            for position in self.filled_ties_before(at, string, chain) {
                match self.clear_note(position, string) {
                    Ok(change) => changes.push(change),
                    Err(error) => {
                        self.undo_all(&changes);
                        return Err(error);
                    }
                }
            }
        }
        let here = if filled && chain != 0 {
            self.clear_note(at, string)
        } else {
            self.set_note_tie_kind(at, string, false)
        };
        match here {
            Ok(change) => {
                changes.push(change);
                Ok(Change::batch(changes))
            }
            Err(error) => {
                self.undo_all(&changes);
                Err(error)
            }
        }
    }

    /// Removes the note on `string` of the beat at `at` together with the notes tied to it
    /// (the held rest of that note, later on the same string in the same voice, across
    /// barlines). Without the note they would hold nothing. Each beat left without a note
    /// becomes a rest; one undo brings them all back.
    pub fn clear_note_and_ties(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
    ) -> Result<Change, ModelError> {
        let tied = self.ties_after(at, string);
        let mut changes = vec![self.clear_note(at, string)?];
        for position in tied {
            match self.clear_note(position, string) {
                Ok(change) => changes.push(change),
                Err(error) => {
                    self.undo_all(&changes);
                    return Err(error);
                }
            }
        }
        Ok(Change::batch(changes))
    }

    /// The beats after `at` whose note on `string` is tied back to it: walking forward in
    /// the voice until the first note on that string that is not a tie. Beats that do not
    /// play the string (a chord on other strings, a rest) are passed over, as
    /// [`Self::filled_ties_before`] passes over them backwards.
    fn ties_after(&self, at: BeatPosition, string: StringNumber) -> Vec<BeatPosition> {
        let Some(staff) = self.staff(at.track, at.staff) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut measure = at.measure.get();
        let mut from = at.beat.get().saturating_add(1);
        while let Some(view) = staff.measure(MeasureIndex::new(measure)) {
            if let Some(voice) = view.voice(at.voice) {
                for index in from..voice.beats().len() {
                    let Some(beat) = voice.beat(BeatIndex::new(index)) else {
                        continue;
                    };
                    let Some(note) = beat
                        .notes()
                        .find(|note| note.string().ok().is_some_and(|found| found == string))
                    else {
                        continue;
                    };
                    if note.kind() != NoteKind::Tie {
                        return found;
                    }
                    found.push(BeatPosition {
                        measure: MeasureIndex::new(measure),
                        beat: BeatIndex::new(index),
                        ..at
                    });
                }
            }
            measure = measure.saturating_add(1);
            from = 0;
        }
        found
    }

    /// Removes every tie of the beat, each back to the rests its own tie action filled.
    fn remove_beat_tie(&mut self, at: BeatPosition) -> Result<Change, ModelError> {
        let strings: Vec<StringNumber> = self
            .beat(at)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no such beat")))?
            .notes()
            .filter(|note| note.kind() == NoteKind::Tie)
            .filter_map(|note| note.string().ok())
            .collect();
        if strings.is_empty() {
            return Err(ModelError::Invalid(format!("{at}: no tie to remove")));
        }
        let mut changes = Vec::new();
        for string in strings {
            match self.untie_note(at, string) {
                Ok(change) => changes.push(change),
                Err(error) => {
                    self.undo_all(&changes);
                    return Err(error);
                }
            }
        }
        Ok(Change::batch(changes))
    }

    /// The beats before `at` whose note on `string` belongs to tie action `chain`, walking
    /// back until the note the tie started from (a note that is not a tie). Rests and beats
    /// of other strings in between are passed over, so a grace beat or an unrelated note
    /// does not hide the filled notes.
    fn filled_ties_before(
        &self,
        at: BeatPosition,
        string: StringNumber,
        chain: u64,
    ) -> Vec<BeatPosition> {
        let Some(staff) = self.staff(at.track, at.staff) else {
            return Vec::new();
        };
        let mut found = Vec::new();
        let mut measure = at.measure.get();
        let mut before = Some(at.beat.get());
        while let Some(view) = staff.measure(MeasureIndex::new(measure)) {
            if let Some(voice) = view.voice(at.voice) {
                let count = before.map_or(voice.beats().len(), |before| {
                    voice.beats().len().min(before)
                });
                for index in (0..count).rev() {
                    let Some(beat) = voice.beat(BeatIndex::new(index)) else {
                        continue;
                    };
                    let Some(note) = beat
                        .notes()
                        .find(|note| note.string().ok().is_some_and(|found| found == string))
                    else {
                        continue;
                    };
                    if note.kind() != NoteKind::Tie {
                        return found;
                    }
                    if note.tie_chain() == chain && note.is_tie_filled() {
                        found.push(BeatPosition {
                            measure: MeasureIndex::new(measure),
                            beat: BeatIndex::new(index),
                            ..at
                        });
                    }
                }
            }
            let Some(previous) = measure.checked_sub(1) else {
                break;
            };
            measure = previous;
            before = None;
        }
        found
    }

    /// Fills the beats between `from` and `at` (both left out) in their voice with tied
    /// notes: each of `notes` that a beat does not play yet becomes a tie there, so a note
    /// tied from far back is held through the rests and bars in between, as Guitar Pro
    /// writes it (one chain of ties, never a tie across a rest). Grace beats are passed over.
    /// The notes carry `chain`, so untying removes exactly what this tie action filled.
    fn fill_tie_gap(
        &mut self,
        from: BeatPosition,
        at: BeatPosition,
        notes: &[(StringNumber, Fret)],
        chain: u64,
    ) -> Result<Vec<Change>, ModelError> {
        let mut gap = Vec::new();
        if let Some(staff) = self.staff(at.track, at.staff) {
            for measure in from.measure.get()..=at.measure.get() {
                let Some(voice) = staff
                    .measure(MeasureIndex::new(measure))
                    .and_then(|view| view.voice(at.voice))
                else {
                    continue;
                };
                let first = if measure == from.measure.get() {
                    from.beat.get().saturating_add(1)
                } else {
                    0
                };
                let end = if measure == at.measure.get() {
                    voice.beats().len().min(at.beat.get())
                } else {
                    voice.beats().len()
                };
                for index in first..end {
                    let Some(beat) = voice.beat(BeatIndex::new(index)) else {
                        continue;
                    };
                    if beat.is_grace() {
                        continue;
                    }
                    let position = BeatPosition {
                        measure: MeasureIndex::new(measure),
                        beat: BeatIndex::new(index),
                        ..at
                    };
                    for &(string, fret) in notes {
                        if !beat.notes().any(|note| note.string().ok() == Some(string)) {
                            gap.push((position, string, fret));
                        }
                    }
                }
            }
        }
        let mut changes = Vec::with_capacity(gap.len().saturating_mul(2));
        for (position, string, fret) in gap {
            let step = self.set_note(position, string, fret).and_then(|created| {
                changes.push(created);
                self.set_tie_chain(position, string, chain, true)?;
                self.set_note_tie_kind(position, string, true)
            });
            match step {
                Ok(tied) => changes.push(tied),
                Err(error) => {
                    self.undo_all(&changes);
                    return Err(error);
                }
            }
        }
        Ok(changes)
    }

    /// Marks which tie action made the note on `string`, and whether the action created it.
    fn set_tie_chain(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        chain: u64,
        filled: bool,
    ) -> Result<(), ModelError> {
        self.edit_measure_at(at, |measure| {
            let beat = beat_mut(measure, at)?;
            let note = beat
                .notes
                .iter_mut()
                .find(|note| u8::try_from(note.string).ok() == Some(string.get()))
                .ok_or_else(|| ModelError::Invalid(format!("{at} has no {string}")))?;
            note.tie_chain = chain;
            note.tie_filled = filled;
            Ok(())
        })
    }

    /// Takes back `changes`, last first: an edit that failed halfway leaves nothing behind.
    pub(super) fn undo_all(&mut self, changes: &[Change]) {
        for change in changes.iter().rev() {
            // Each was just applied, so it reverts; nothing better is left to do otherwise.
            let _ = self.revert(change);
        }
    }

    /// Restore a copied tie on an existing note without extending it back through
    /// unrelated beats before the pasted range.
    pub fn paste_tie(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
    ) -> Result<Change, ModelError> {
        self.set_note_tie_kind(at, string, true)
    }

    /// Sets the tie kind of a note that exists. Untying also forgets the tie action that
    /// marked it.
    fn set_note_tie_kind(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        tie: bool,
    ) -> Result<Change, ModelError> {
        self.edit_measure_at(at, |measure| {
            let beat = beat_mut(measure, at)?;
            let note = beat
                .notes
                .iter_mut()
                .find(|note| u8::try_from(note.string).ok() == Some(string.get()))
                .ok_or_else(|| ModelError::Invalid(format!("{at} has no {string}")))?;
            let previous = note.kind.clone();
            let previous_chain = note.tie_chain;
            let previous_filled = note.tie_filled;
            note.kind = if tie { NoteType::Tie } else { NoteType::Normal };
            if !tie {
                note.tie_chain = 0;
                note.tie_filled = false;
            }
            Ok(Change {
                kind: ChangeKind::NoteTie {
                    at,
                    string,
                    previous,
                    previous_chain,
                    previous_filled,
                },
            })
        })
    }
}

/// The notes of the last beat before `at` in the same voice that plays `string` (when one
/// is given) or that plays any note. Rests, empty placeholders and barlines in between are
/// skipped: a tie reaches the last note however far back it is, and the beats in between
/// are filled with ties ([`Song::fill_tie_gap`]). `None` when no earlier beat plays it.
fn notes_before(
    song: &Song,
    at: BeatPosition,
    string: Option<StringNumber>,
) -> Option<Vec<(StringNumber, Fret)>> {
    last_notes_before(song, at, string).map(|(_, notes)| notes)
}

/// [`notes_before`] with the position of the beat that plays them.
fn last_notes_before(
    song: &Song,
    at: BeatPosition,
    string: Option<StringNumber>,
) -> Option<(BeatPosition, Vec<(StringNumber, Fret)>)> {
    let staff = song.staff(at.track, at.staff)?;
    let mut measure = at.measure.get();
    // In the cursor's own measure only the beats before the cursor count; in earlier
    // measures every beat does.
    let mut before = Some(at.beat.get());
    loop {
        // A measure that does not exist ends the search: a hostile measure index must not
        // walk down to zero beat by beat.
        let view = staff.measure(MeasureIndex::new(measure))?;
        if let Some(voice) = view.voice(at.voice) {
            let count = before.map_or(voice.beats().len(), |before| {
                voice.beats().len().min(before)
            });
            for index in (0..count).rev() {
                let Some(beat) = voice.beat(BeatIndex::new(index)) else {
                    continue;
                };
                if beat.kind() == crate::views::BeatKind::Empty {
                    continue;
                }
                let notes: Vec<(StringNumber, Fret)> = beat
                    .notes()
                    .filter(|note| {
                        note.string()
                            .ok()
                            .is_some_and(|found| string.is_none_or(|wanted| found == wanted))
                    })
                    .filter_map(|note| Some((note.string().ok()?, note.fret().ok()?)))
                    .collect();
                if !notes.is_empty() {
                    let found = BeatPosition {
                        measure: MeasureIndex::new(measure),
                        beat: BeatIndex::new(index),
                        ..at
                    };
                    return Some((found, notes));
                }
            }
        }
        measure = measure.checked_sub(1)?;
        before = None;
    }
}

/// The beat at `at` in a measure being edited.
pub(super) fn beat_mut(
    measure: &mut gscore_gp::Measure,
    at: BeatPosition,
) -> Result<&mut gscore_gp::Beat, ModelError> {
    let voices = measure.voices.len();
    let voice = measure
        .voices
        .get_mut(at.voice.get())
        .ok_or_else(|| ModelError::Invalid(format!("{at}: the measure has {voices} voice(s)")))?;
    let beats = voice.beats.len();
    voice
        .beats
        .get_mut(at.beat.get())
        .ok_or_else(|| ModelError::Invalid(format!("{at}: the voice has {beats} beat(s)")))
}
