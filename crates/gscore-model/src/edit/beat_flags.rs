//! Whole-beat and whole-note switches the edit palette uses: making a beat a rest and
//! tying a note to the one before it.

use std::collections::HashSet;

use gscore_gp::{BeatStatus, Note as GpNote, NoteType};

use super::{Change, ChangeKind};
use crate::Fret;
use crate::error::ModelError;
use crate::position::{BeatIndex, BeatPosition, MeasureIndex, StringNumber};
use crate::song::Song;
use crate::views::NoteKind;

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
                kind: ChangeKind::BeatRest {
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

    /// The notes of the last beat before `at` in the same voice that has notes: their
    /// strings. Rests, empty placeholders and barlines in between do not stop the search,
    /// as in Guitar Pro, where a tie reaches back to the last note however far it is.
    fn tieable_strings(&self, at: BeatPosition) -> Option<HashSet<u8>> {
        let notes = notes_before(self, at, None)?;
        let strings: HashSet<u8> = notes.iter().map(|(string, _)| string.get()).collect();
        (!strings.is_empty()).then_some(strings)
    }

    /// Whether every note of the beat that can continue the last chord before it is
    /// already tied. `None` when the beat has no note to tie.
    pub fn beat_tie_state(&self, at: BeatPosition) -> Option<bool> {
        let beat = self.beat(at)?;
        // An empty beat (a new bar's rest) can be tied: clicking makes it a tie chord.
        if beat.notes().next().is_none() {
            return self.tieable_strings(at).map(|_| false);
        }
        let strings = self.tieable_strings(at);
        // A tie whose origin is further back than the last chord still counts, so the tile
        // can remove it; a normal note counts only where the last chord plays its string.
        let mut found = false;
        let mut all_tied = true;
        for note in beat.notes() {
            if note.kind() == NoteKind::Tie {
                found = true;
                continue;
            }
            let (Some(strings), Ok(string)) = (&strings, note.string()) else {
                continue;
            };
            if !strings.contains(&string.get()) {
                continue;
            }
            found = true;
            all_tied = false;
        }
        found.then_some(all_tied)
    }

    /// Ties every note of the beat to the note on its string in the last chord before it
    /// (across rests and barlines), or removes those ties. A chord gets one tie per string
    /// that the last one plays.
    pub fn set_beat_tie(&mut self, at: BeatPosition, tie: bool) -> Result<Change, ModelError> {
        let strings = match self.tieable_strings(at) {
            Some(strings) => strings,
            // Untying needs no earlier chord: the tie may reach back further.
            None if !tie => HashSet::new(),
            None => {
                // A beat whose ties are already there (created where no earlier note is)
                // has nothing to tie; report it as done so `enabled` and `apply` agree.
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
        };
        // Removing ties when the beat has none is a no-op the command reports as such, so
        // `enabled` and `apply` agree.
        if !tie
            && !self
                .beat(at)
                .is_some_and(|beat| beat.notes().any(|note| note.kind() == NoteKind::Tie))
        {
            return Err(ModelError::Invalid(format!("{at}: no tie to remove")));
        }
        // What the last chord before `at` plays: an empty beat (however many rests or bars
        // before) gets those notes as ties, which extends the notes of that chord.
        let previous_notes: Vec<(StringNumber, Fret)> =
            notes_before(self, at, None).unwrap_or_default();
        let velocity = self.dynamic_at(at).raw_velocity();
        self.edit_measure_at(at, |measure| {
            let beat = beat_mut(measure, at)?;
            let previous_status = beat.status.clone();
            let mut changes = Vec::new();
            if tie && beat.notes.is_empty() {
                beat.status = BeatStatus::Normal;
                for (string, fret) in &previous_notes {
                    let gp_string = i8::try_from(string.get()).map_err(|_| {
                        ModelError::Invalid(format!("{at}: {string} is out of range"))
                    })?;
                    beat.notes.push(GpNote {
                        string: gp_string,
                        value: i16::from(fret.get()),
                        kind: NoteType::Tie,
                        velocity,
                        ..GpNote::default()
                    });
                    changes.push(Change {
                        kind: ChangeKind::NoteSet {
                            at,
                            string: *string,
                            previous: None,
                            previous_status: previous_status.clone(),
                        },
                    });
                }
            } else {
                for note in &mut beat.notes {
                    let Some(string) = u8::try_from(note.string)
                        .ok()
                        .and_then(|number| StringNumber::new(number).ok())
                    else {
                        continue;
                    };
                    let previous = note.kind.clone();
                    let wanted = if tie {
                        // Tying reaches the last chord's strings; another string has no
                        // note to continue.
                        if !strings.contains(&string.get()) {
                            continue;
                        }
                        NoteType::Tie
                    } else {
                        // Untying removes every tie of the beat, wherever it reaches back
                        // to; other notes of the beat stay as they are.
                        if previous != NoteType::Tie {
                            continue;
                        }
                        NoteType::Normal
                    };
                    if previous == wanted {
                        continue;
                    }
                    note.kind = wanted;
                    changes.push(Change {
                        kind: ChangeKind::NoteTie {
                            at,
                            string,
                            previous,
                        },
                    });
                }
            }
            Ok(Change::batch(changes))
        })
    }

    /// Ties the note on `string` to the last note on that string before it (or removes the
    /// tie): rests and barlines in between do not matter, as in Guitar Pro. A tie needs the
    /// note to exist; whether it makes musical sense is the user's call.
    pub fn set_note_tie(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        tie: bool,
    ) -> Result<Change, ModelError> {
        let exists = self
            .beat(at)
            .is_some_and(|beat| beat.notes().any(|note| note.string().ok() == Some(string)));
        // An empty beat: the note comes from the last note before it on the string, so
        // clicking Tie extends that note to here.
        if tie && !exists {
            let fret = notes_before(self, at, Some(string))
                .and_then(|notes| notes.first().map(|(_, fret)| *fret))
                .ok_or_else(|| {
                    ModelError::Invalid(format!("{at}: no earlier note on {string} to tie to"))
                })?;
            let created = self.set_note(at, string, fret)?;
            let tied = self.set_note_tie_kind(at, string, true)?;
            return Ok(Change::batch(vec![created, tied]));
        }
        self.set_note_tie_kind(at, string, tie)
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

    /// Sets the tie kind of a note that exists.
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
            note.kind = if tie { NoteType::Tie } else { NoteType::Normal };
            Ok(Change {
                kind: ChangeKind::NoteTie {
                    at,
                    string,
                    previous,
                },
            })
        })
    }
}

/// The notes of the last beat before `at` in the same voice that plays `string` (when one
/// is given) or that plays any note. Rests, empty placeholders and barlines in between are
/// skipped, as Guitar Pro does for a tie: it reaches the last note however far back it is.
/// `None` when no earlier beat plays it.
fn notes_before(
    song: &Song,
    at: BeatPosition,
    string: Option<StringNumber>,
) -> Option<Vec<(StringNumber, Fret)>> {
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
                    return Some(notes);
                }
            }
        }
        measure = measure.checked_sub(1)?;
        before = None;
    }
}

/// The beat at `at` in a measure being edited.
fn beat_mut(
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
