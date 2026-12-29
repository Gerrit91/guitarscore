//! Notes moved to the string beside theirs: every effect stays, and either the pitch, on
//! another fret, or the fret, at another pitch.

use std::collections::{BTreeMap, BTreeSet};

use gscore_gp::{HarmonicType, Note as GpNote, NoteType};

use super::beat_flags::beat_mut;
use super::{Change, ChangeKind};
use crate::effects::SlideKind;
use crate::error::ModelError;
use crate::instrument::InstrumentKind;
use crate::position::{BeatPosition, StringNumber};
use crate::song::Song;
use crate::views::{NoteKind, NoteView};

/// A note by its beat and string.
pub(super) type Place = (BeatPosition, StringNumber);

/// How notes go to the string beside theirs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StringStep {
    /// To the higher-sounding string, or to the lower one.
    pub higher: bool,
    /// The fret stays and the pitch changes, instead of the other way round.
    pub keep_fret: bool,
}

impl StringStep {
    /// To the higher-sounding string at the same pitch.
    pub const HIGHER: Self = StringStep {
        higher: true,
        keep_fret: false,
    };
    /// To the lower-sounding string at the same pitch.
    pub const LOWER: Self = StringStep {
        higher: false,
        keep_fret: false,
    };

    /// The same way on the same fret.
    #[must_use]
    pub const fn on_same_fret(self) -> Self {
        StringStep {
            keep_fret: true,
            ..self
        }
    }
}

impl Song {
    /// Moves `notes` to the string beside theirs, to the fret with the same pitch or, as
    /// `step` says, to the same fret. Notes that belong together stay together: those a note
    /// is tied to, and those a hammer-on, pull-off or slide joins it with, move along, so
    /// nothing is lost. A dead note keeps its fret. Every note goes that can: one that cannot
    /// be played there stays with those joined to it, and so does one whose string another
    /// note keeps. When none can go, the error says why.
    pub fn move_to_string(
        &mut self,
        notes: &[Place],
        step: StringStep,
    ) -> Result<Change, ModelError> {
        let moved = self.string_move(notes, step)?;
        self.replace_notes(moved)
    }

    /// Gives each beat its new notes, all of them or none.
    pub(super) fn replace_notes(
        &mut self,
        moved: Vec<(BeatPosition, Vec<GpNote>)>,
    ) -> Result<Change, ModelError> {
        let mut previous = Vec::with_capacity(moved.len());
        for (at, notes) in moved {
            let edited = self.edit_measure_at(at, |measure| {
                Ok(std::mem::replace(&mut beat_mut(measure, at)?.notes, notes))
            });
            match edited {
                Ok(before) => previous.push((at, before)),
                Err(error) => {
                    self.revert(&Change {
                        kind: ChangeKind::NotesTransposed { previous },
                    })?;
                    return Err(error);
                }
            }
        }
        Ok(Change {
            kind: ChangeKind::NotesTransposed { previous },
        })
    }

    /// Why [`Self::move_to_string`] would fail, if it would.
    pub fn string_move_problem(&self, notes: &[Place], step: StringStep) -> Option<ModelError> {
        self.string_move(notes, step).err()
    }

    /// The beats a string move changes, with their notes after it.
    fn string_move(
        &self,
        notes: &[Place],
        step: StringStep,
    ) -> Result<Vec<(BeatPosition, Vec<GpNote>)>, ModelError> {
        let mut beats: BTreeMap<BeatPosition, BTreeSet<i8>> = BTreeMap::new();
        let mut going = self.notes_to_move(notes, step);
        if going.is_empty() {
            // All of them, to learn what is in the way.
            going = self.joined_notes(notes);
        }
        for (at, string) in going {
            let own = beats.entry(at).or_default();
            own.insert(i8::try_from(string.get()).unwrap_or(i8::MAX));
        }
        if beats.is_empty() {
            return Err(ModelError::Invalid("there is no note to move".to_owned()));
        }
        beats
            .into_iter()
            .map(|(at, strings)| {
                let moved = self.beat_on_other_strings(at, &strings, step);
                let why = |why| ModelError::Invalid(format!("bar {}: {why}", bar(at)));
                Ok((at, moved.map_err(why)?))
            })
            .collect()
    }

    /// Those of `notes` that a string move takes along, with the ones joined to them.
    pub fn notes_to_move(&self, notes: &[Place], step: StringStep) -> Vec<Place> {
        let mut known: BTreeSet<Place> = BTreeSet::new();
        let mut groups: Vec<Vec<Place>> = Vec::new();
        for &place in notes {
            if !known.contains(&place) {
                let group = self.joined_notes(&[place]);
                known.extend(&group);
                groups.push(group);
            }
        }
        // By itself each could go, if the string is free by then.
        groups.retain(|group| {
            group.iter().all(|&(at, string)| {
                let own = i8::try_from(string.get()).unwrap_or(i8::MAX);
                self.notes_on_other_strings(at, &BTreeSet::from([own]), step)
                    .is_ok()
            })
        });
        // A note that stays keeps the one behind it, and that one the next.
        loop {
            let going: BTreeSet<Place> = groups.iter().flatten().copied().collect();
            let before = groups.len();
            groups.retain(|group| {
                group.iter().all(|&(at, string)| {
                    let next = if step.higher {
                        string.get().checked_sub(1)
                    } else {
                        string.get().checked_add(1)
                    };
                    let next = next.and_then(|next| StringNumber::new(next).ok());
                    next.is_some_and(|next| {
                        self.note_on(at, next).is_none() || going.contains(&(at, next))
                    })
                })
            });
            if groups.len() == before {
                return groups.concat();
            }
        }
    }

    /// The notes of the beat at `at` with those on `strings` moved one string over, which must
    /// be free.
    fn beat_on_other_strings(
        &self,
        at: BeatPosition,
        strings: &BTreeSet<i8>,
        step: StringStep,
    ) -> Result<Vec<GpNote>, String> {
        let notes = self.notes_on_other_strings(at, strings, step)?;
        let mut taken = BTreeSet::new();
        match notes.iter().find(|note| !taken.insert(note.string)) {
            Some(note) => Err(format!("string {} has another note there", note.string)),
            None => Ok(notes),
        }
    }

    /// The same, whether or not the strings are free.
    fn notes_on_other_strings(
        &self,
        at: BeatPosition,
        strings: &BTreeSet<i8>,
        step: StringStep,
    ) -> Result<Vec<GpNote>, String> {
        let missing = || "there is no such beat".to_owned();
        let track = self.staff(at.track, at.staff).ok_or_else(missing)?;
        if track.instrument_kind() != InstrumentKind::Strings {
            return Err("only notes of a guitar or bass have strings to move to".to_owned());
        }
        let last = i32::from(track.fret_count());
        let beat = self.beat(at).ok_or_else(missing)?;
        let tuning = track.tuning().map_err(|error| error.to_string())?;
        let tuning = tuning.ok_or("this track has no tuning")?;
        let open = |string: i8| {
            let mut tuning = tuning.iter();
            let open = tuning.find(|own| i8::try_from(own.string.get()) == Ok(string));
            open.map(|own| i32::from(own.pitch.get()))
        };
        let mut notes = beat.inner.notes.clone();
        for note in notes
            .iter_mut()
            .filter(|note| strings.contains(&note.string))
        {
            let from = note.string;
            let to = from.saturating_add(if step.higher { -1 } else { 1 });
            let (Some(old), Some(new)) = (open(from), open(to)) else {
                let edge = if step.higher { "highest" } else { "lowest" };
                return Err(format!("string {from} is the {edge} one"));
            };
            note.string = to;
            if step.keep_fret {
                // Another pitch: the spelling was the old one's.
                note.gpif_pitch = None;
                note.swap_accidentals = false;
            } else {
                place_on(note, from, old.saturating_sub(new), last)?;
            }
        }
        Ok(notes)
    }

    /// `notes` with every note a tie, a hammer-on, a pull-off or a slide joins them to.
    pub fn joined_notes(&self, notes: &[Place]) -> Vec<Place> {
        self.notes_with(notes, true)
    }

    /// `notes` with every note tied to them and, when `slurred`, those a hammer-on, a
    /// pull-off or a slide joins them to.
    pub(super) fn notes_with(&self, notes: &[Place], slurred: bool) -> Vec<Place> {
        let mut all: Vec<Place> = Vec::new();
        let mut known = BTreeSet::new();
        let mut open = notes.to_vec();
        while let Some((at, string)) = open.pop() {
            let Some(own) = self.note_on(at, string) else {
                continue;
            };
            if !known.insert((at, string)) {
                continue;
            }
            all.push((at, string));
            if own.kind() == NoteKind::Tie {
                // Over beats without the string, as a tie holds over them.
                let mut before = self.beat_before(at);
                while let Some(here) = before
                    && self.note_on(here, string).is_none()
                {
                    before = self.beat_before(here);
                }
                open.extend(before.map(|at| (at, string)));
            }
            if slurred {
                open.extend(self.led_to(at, string).map(|at| (at, string)));
                open.extend(self.led_from(at, string).map(|at| (at, string)));
            }
            let mut after = self.beat_after(at);
            while let Some(here) = after {
                match self.note_on(here, string) {
                    None => after = self.beat_after(here),
                    Some(note) => {
                        if note.kind() == NoteKind::Tie {
                            open.push((here, string));
                        }
                        break;
                    }
                }
            }
        }
        all
    }

    /// The beat of the note that the one on `string` at `at` leads to: with a hammer-on or a
    /// pull-off in the next beat, with a slide the next one on the string, also after a rest
    /// (as it is played), up to the end of the next bar.
    fn led_to(&self, at: BeatPosition, string: StringNumber) -> Option<BeatPosition> {
        let own = self.note_on(at, string)?;
        if !joins_next(&own) {
            return None;
        }
        let last = at.measure.get().saturating_add(1);
        let mut after = self.beat_after(at);
        while let Some(here) = after.filter(|here| here.measure.get() <= last) {
            if self.note_on(here, string).is_some() {
                return Some(here);
            }
            if !slides_on(&own) {
                return None;
            }
            after = self.beat_after(here);
        }
        None
    }

    /// The beat of the note that leads to the one on `string` at `at` (see
    /// [`Self::led_to`]).
    pub(super) fn led_from(&self, at: BeatPosition, string: StringNumber) -> Option<BeatPosition> {
        let first = at.measure.get().saturating_sub(1);
        let mut before = self.beat_before(at);
        while let Some(here) = before.filter(|here| here.measure.get() >= first) {
            if self.note_on(here, string).is_some() {
                return (self.led_to(here, string) == Some(at)).then_some(here);
            }
            before = self.beat_before(here);
        }
        None
    }

    pub(super) fn note_on(&self, at: BeatPosition, string: StringNumber) -> Option<NoteView<'_>> {
        let mut notes = self.beat(at)?.notes();
        notes.find(|note| note.string().ok() == Some(string))
    }
}

/// Sets the fret of `note`, now on `note.string` and before on `from`, for the same pitch:
/// `step` semitones lie between the open strings, the neck has `last` frets. The error says
/// why the note cannot be played there.
pub(super) fn place_on(note: &mut GpNote, from: i8, step: i32, last: i32) -> Result<(), String> {
    let to = note.string;
    if note.kind == NoteType::Dead || to == from {
        return Ok(());
    }
    let harmonic = note.effect.harmonic.as_ref();
    if harmonic.is_some_and(|harmonic| harmonic.kind == HarmonicType::Natural) {
        return Err(format!(
            "the natural harmonic on string {from} sounds only there"
        ));
    }
    let fret = |fret: i32| {
        let there = fret.saturating_add(step);
        if there < 0 {
            Err(format!(
                "fret {fret} of string {from} is too low to be played on string {to} at the \
                 same pitch"
            ))
        } else if there > last.max(fret) {
            Err(format!(
                "fret {fret} of string {from} would be fret {there} on string {to}; \
                 the neck has {last}"
            ))
        } else {
            Ok(there)
        }
    };
    note.value = i16::try_from(fret(note.value.into())?).unwrap_or(note.value);
    if let Some(grace) = &mut note.effect.grace
        && !grace.is_dead
    {
        grace.fret = i8::try_from(fret(grace.fret.into())?).unwrap_or(grace.fret);
    }
    if let Some(trill) = &mut note.effect.trill {
        trill.fret = i8::try_from(fret(trill.fret.into())?).unwrap_or(trill.fret);
    }
    // The spelling is that of the pitch, which stays.
    if let Some(kept) = note.gpif_pitch.as_deref_mut() {
        let step = i16::try_from(step).unwrap_or(0);
        kept.string = kept.string.saturating_add(from).saturating_sub(to);
        kept.fret = kept.fret.saturating_add(step);
        kept.open = kept.open.map(|open| open.saturating_sub(step));
    }
    Ok(())
}

/// Whether `note` leads to the next one on its string: a hammer-on, a pull-off or a slide.
fn joins_next(note: &NoteView<'_>) -> bool {
    note.is_hammer() || slides_on(note)
}

/// Whether `note` slides to the next one on its string.
fn slides_on(note: &NoteView<'_>) -> bool {
    let mut slides = note.slides();
    slides.any(|slide| matches!(slide, SlideKind::ShiftSlideTo | SlideKind::LegatoSlideTo))
}

fn bar(at: BeatPosition) -> usize {
    at.measure.get().saturating_add(1)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::effects::{BendShape, NoteEffect};
    use crate::position::{BeatIndex, MeasureIndex, StaffIndex, TrackIndex, VoiceIndex};
    use crate::testing::{TestNote, song_with_notes};

    fn at(beat: usize) -> BeatPosition {
        BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        }
    }

    fn string(number: u8) -> StringNumber {
        StringNumber::new(number).unwrap()
    }

    /// String and fret of every note, by beat.
    fn placed(song: &Song) -> Vec<Vec<(u8, u8)>> {
        let measure = song.track(TrackIndex::new(0)).unwrap();
        let measure = measure.measure(MeasureIndex::new(0)).unwrap();
        let voice = measure.voice(VoiceIndex::new(0)).unwrap();
        let place = |note: NoteView<'_>| (note.string().unwrap().get(), note.fret().unwrap().get());
        let beats = voice.beats();
        beats
            .map(|beat| beat.notes().map(place).collect())
            .collect()
    }

    /// A quarter for each of `notes`.
    fn song(notes: &[&[(u8, u8)]]) -> Song {
        let notes: Vec<Vec<TestNote<'_>>> = notes
            .iter()
            .map(|beat| beat.iter().map(|&(s, f)| TestNote::new(s, f)).collect())
            .collect();
        let beats: Vec<(u16, &[TestNote<'_>])> =
            notes.iter().map(|beat| (4, beat.as_slice())).collect();
        song_with_notes(&beats).unwrap()
    }

    #[test]
    fn a_note_keeps_its_pitch_and_effects_and_undo_brings_it_back() {
        let mut song = song(&[&[(3, 7)], &[(3, 9)]]);
        let bend = NoteEffect::Bend(Some(BendShape::up(4).unwrap()));
        let _ = song.set_note_effect(at(0), string(3), bend).unwrap();
        let before = song.clone();
        let change = song
            .move_to_string(&[(at(0), string(3))], StringStep::HIGHER)
            .unwrap();
        // G string, seventh fret: the B string's third.
        assert_eq!(placed(&song), [[(2, 3)], [(3, 9)]]);
        let beat = song.beat(at(0)).unwrap();
        assert!(beat.notes().next().unwrap().bend_shape().is_some());
        song.revert(&change).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
        let _ = song
            .move_to_string(&[(at(0), string(3))], StringStep::LOWER)
            .unwrap();
        assert_eq!(placed(&song)[0], [(4, 12)]);
    }

    #[test]
    fn joined_notes_move_along() {
        let mut song = song(&[&[(3, 5)], &[(3, 7)], &[(3, 9)], &[(3, 9)]]);
        let hammer = NoteEffect::Hammer(true);
        let _ = song.set_note_effect(at(0), string(3), hammer).unwrap();
        let _ = song.set_note_tie(at(3), string(3), true).unwrap();
        // The second of a hammer-on takes the first with it.
        let _ = song
            .move_to_string(&[(at(1), string(3))], StringStep::LOWER)
            .unwrap();
        assert_eq!(placed(&song), [[(4, 10)], [(4, 12)], [(3, 9)], [(3, 9)]]);
        assert!(
            song.beat(at(0))
                .unwrap()
                .notes()
                .next()
                .unwrap()
                .is_hammer()
        );
        // A tied note takes the one it holds.
        let _ = song
            .move_to_string(&[(at(3), string(3))], StringStep::HIGHER)
            .unwrap();
        assert_eq!(placed(&song)[2..], [[(2, 5)], [(2, 5)]]);
        let slide = NoteEffect::Slide(SlideKind::LegatoSlideTo, true);
        let _ = song.set_note_effect(at(0), string(4), slide).unwrap();
        let _ = song
            .move_to_string(&[(at(0), string(4))], StringStep::HIGHER)
            .unwrap();
        assert_eq!(placed(&song)[..2], [[(3, 5)], [(3, 7)]]);
    }

    #[test]
    fn a_slide_joins_the_next_note_also_after_a_rest() {
        let mut song = song(&[&[(3, 5)], &[], &[(3, 7)], &[(3, 9)]]);
        let slide = NoteEffect::Slide(SlideKind::ShiftSlideTo, true);
        let _ = song.set_note_effect(at(0), string(3), slide).unwrap();
        let _ = song
            .move_to_string(&[(at(2), string(3))], StringStep::LOWER)
            .unwrap();
        assert_eq!(
            placed(&song),
            [vec![(4, 10)], vec![], vec![(4, 12)], vec![(3, 9)]]
        );
        // A hammer-on does not reach over the rest.
        let hammer = NoteEffect::Hammer(true);
        let _ = song.set_note_effect(at(0), string(4), slide_off()).unwrap();
        let _ = song.set_note_effect(at(0), string(4), hammer).unwrap();
        let _ = song
            .move_to_string(&[(at(0), string(4))], StringStep::HIGHER)
            .unwrap();
        assert_eq!(placed(&song)[2], [(4, 12)]);
    }

    fn slide_off() -> NoteEffect {
        NoteEffect::Slide(SlideKind::ShiftSlideTo, false)
    }

    #[test]
    fn a_chord_moves_as_a_whole_and_a_taken_string_stops_a_single_note() {
        let mut song = song(&[&[(6, 5), (5, 7), (4, 7)]]);
        let before = song.clone();
        let why = |problem: Option<ModelError>| problem.unwrap().to_string();
        let one = [(at(0), string(6))];
        assert!(why(song.string_move_problem(&one, StringStep::HIGHER)).contains("another note"));
        let whole = [6, 5, 4].map(|number| (at(0), string(number)));
        let _ = song.move_to_string(&whole, StringStep::HIGHER).unwrap();
        assert_eq!(placed(&song), [[(5, 0), (4, 2), (3, 2)]]);
        // Now its lowest fret is too low, so all of it stays.
        let whole = [5, 4, 3].map(|number| (at(0), string(number)));
        let shown = song.clone();
        assert!(song.move_to_string(&whole, StringStep::HIGHER).is_err());
        assert!(crate::differences(&shown, &song).is_empty());
        let _ = song.move_to_string(&whole, StringStep::LOWER).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
    }

    #[test]
    fn the_edges_of_the_neck_are_named() {
        let song = song(&[&[(1, 3)], &[(6, 3)], &[(5, 22)], &[(3, 12)]]);
        let why = |beat, number, higher| {
            let step = if higher {
                StringStep::HIGHER
            } else {
                StringStep::LOWER
            };
            let problem = song.string_move_problem(&[(at(beat), string(number))], step);
            problem.unwrap().to_string()
        };
        assert!(why(0, 1, true).contains("highest"));
        assert!(why(1, 6, false).contains("lowest"));
        assert!(why(2, 5, false).contains("neck has 24"));
        assert!(why(1, 6, true).contains("too low"));
        assert!(song.string_move_problem(&[], StringStep::HIGHER).is_some());
        assert!(
            song.string_move_problem(&[(at(3), string(3))], StringStep::HIGHER)
                .is_none()
        );
    }

    #[test]
    fn notes_move_on_their_fret_when_asked() {
        // A riff with an open string: at the same pitch it cannot go up at all.
        let mut song = song(&[&[(6, 0), (5, 2)], &[(6, 3)], &[(6, 5)], &[(6, 5)]]);
        let hammer = NoteEffect::Hammer(true);
        let _ = song.set_note_effect(at(1), string(6), hammer).unwrap();
        let _ = song.set_note_tie(at(3), string(6), true).unwrap();
        let before = song.clone();
        let step = StringStep::HIGHER.on_same_fret();
        let riff = [(at(0), string(6)), (at(0), string(5)), (at(1), string(6))];
        assert!(
            song.string_move_problem(&riff, StringStep::HIGHER)
                .is_some()
        );
        let pitch = |song: &Song| {
            let track = song.track(TrackIndex::new(0)).unwrap();
            let beat = song.beat(at(1)).unwrap();
            let note = beat.notes().next().unwrap();
            track.sounding_pitch(&note).unwrap().get()
        };
        let low = pitch(&song);
        let change = song.move_to_string(&riff, step).unwrap();
        // What the hammer-on and the tie join came along.
        assert_eq!(
            placed(&song),
            [
                vec![(5, 0), (4, 2)],
                vec![(5, 3)],
                vec![(5, 5)],
                vec![(5, 5)]
            ]
        );
        assert_eq!(pitch(&song), low + 5);
        song.revert(&change).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
        // The edges and a taken string hold here too.
        let down = StringStep::LOWER.on_same_fret();
        assert!(song.string_move_problem(&riff, down).is_some());
        let one = [(at(0), string(6))];
        assert!(song.string_move_problem(&one, step).is_some());
    }

    #[test]
    fn each_note_goes_as_far_as_it_can() {
        let up = StringStep::HIGHER.on_same_fret();
        // Two strings of a chord and a bass: the top note is there already and keeps the
        // one behind it; the bass and the next beat go on.
        let mut song = song(&[&[(1, 1), (2, 2), (4, 4)], &[(2, 5)], &[(3, 0)], &[(3, 7)]]);
        let all = [(0, 1), (0, 2), (0, 4), (1, 2)].map(|(beat, s)| (at(beat), string(s)));
        let _ = song.move_to_string(&all, up).unwrap();
        assert_eq!(
            placed(&song)[..2],
            [vec![(1, 1), (2, 2), (3, 4)], vec![(1, 5)]]
        );
        let all = [(0, 1), (0, 2), (0, 3), (1, 1)].map(|(beat, s)| (at(beat), string(s)));
        assert!(
            song.string_move_problem(&all, up).is_some(),
            "all are there"
        );
        // At the same pitch the open string stays, unless a slide joins it with one.
        let both = [(at(2), string(3)), (at(3), string(3))];
        let mut joined = song.clone();
        let _ = song.move_to_string(&both, StringStep::HIGHER).unwrap();
        assert_eq!(placed(&song)[2..], [[(3, 0)], [(2, 3)]]);
        let slide = NoteEffect::Slide(SlideKind::LegatoSlideTo, true);
        let _ = joined.set_note_effect(at(2), string(3), slide).unwrap();
        assert!(
            joined
                .string_move_problem(&both, StringStep::HIGHER)
                .is_some()
        );
    }
}
