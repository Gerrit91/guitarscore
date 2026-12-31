//! Another instrument for a track that has notes: other strings, the same pitches.
//!
//! Each note gets the string and fret where it is played best on the new strings. One below them
//! keeps its pitch as a negative fret.

use std::collections::{BTreeMap, BTreeSet};

use gscore_gp::{HarmonicType, Note as GpNote};

use super::grand_staff::{StavesBefore, open_of, refret};
use super::refinger::{NeckArea, Wish};
use super::strings::Place;
use super::{Change, ChangeKind, track_mut};
use crate::error::ModelError;
use crate::instrument::InstrumentKind;
use crate::position::{BeatPosition, Pitch, StaffIndex, StringNumber, TrackIndex};
use crate::song::Song;
use crate::validate::MAX_STRINGS;

impl Song {
    /// Gives the track the open strings `strings`, the lowest first, and the capo `capo`. Its
    /// notes keep their pitch and get new strings and frets.
    ///
    /// It fails for a drum kit, and when more notes sound together than there are strings. A
    /// lower staff with the same strings changes too; one with its own, as a keyboard's, not.
    pub fn set_track_tuning(
        &mut self,
        at: TrackIndex,
        strings: &[Pitch],
        capo: u8,
    ) -> Result<Change, ModelError> {
        let track = self
            .track(at)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no such track")))?;
        if track.is_percussion() {
            return Err(ModelError::Invalid(format!("{at} is a drum kit")));
        }
        let count = strings.len();
        if !(1..=MAX_STRINGS).contains(&count) || capo > 127 {
            return Err(ModelError::Invalid(format!(
                "{count} strings (supported: 1 to {MAX_STRINGS}), capo {capo}"
            )));
        }
        let mut new: Vec<(i8, i8)> = Vec::with_capacity(count);
        for (number, pitch) in (1..).zip(strings.iter().rev()) {
            let pitch = i8::try_from(pitch.get());
            new.push((
                number,
                pitch.map_err(|_| ModelError::Invalid("a string is too high".to_owned()))?,
            ));
        }
        let mut changed = self.clone();
        for staff in self.staves_tuned_alike(at) {
            changed.restring(at, staff, &new, capo)?;
        }
        let track = changed.inner().tracks.get(at.get()).cloned();
        let track = track.ok_or_else(|| ModelError::Invalid(format!("{at}: no such track")))?;
        self.keep_sync_points(|song| {
            let change = song.edit_track_settings(|inner| {
                let own = track_mut(inner, at)?;
                let previous = Box::new(StavesBefore::of(own));
                StavesBefore::of(&track).restore(own);
                Ok(Change {
                    kind: ChangeKind::Staves { at, previous },
                })
            })?;
            song.touch_all_measures();
            Ok(change)
        })
    }

    fn restring(
        &mut self,
        at: TrackIndex,
        staff: StaffIndex,
        new: &[(i8, i8)],
        capo: u8,
    ) -> Result<(), ModelError> {
        let track = self.track(at).and_then(|track| track.on_staff(staff));
        let track = track.ok_or_else(|| ModelError::Invalid(format!("{at}: no such staff")))?;
        let (old, old_capo) = (
            track.staff_data().strings.to_vec(),
            track.staff_data().offset,
        );
        let sounding = |strings: &[(i8, i8)], capo: i32| -> Vec<(i8, i8)> {
            let capo = i8::try_from(capo).unwrap_or(0);
            let strings = strings.iter();
            let strings = strings.map(|(number, pitch)| (*number, pitch.saturating_add(capo)));
            strings.collect()
        };
        let before = sounding(&old, old_capo);
        // The strings that go stay until every note has left them.
        let more = |number: i8| !new.iter().any(|(own, _)| *own == number);
        let mut strings = new.to_vec();
        strings.extend(old.iter().filter(|(number, _)| more(*number)));
        let now = sounding(&strings, capo.into());

        let places = self.staff_notes(at, staff);
        self.sound_as_written(&places)?;
        self.edit_notes(&places, |note| refret(note, &before, &now))?;
        let _ = self.edit_track_settings(|inner| {
            let track = track_mut(inner, at)?;
            let lower = staff.get().checked_sub(1);
            if let Some(lower) = lower.and_then(|lower| track.staves.get_mut(lower)) {
                lower.strings.clone_from(&strings);
                lower.offset = capo.into();
                lower.has_tuning = true;
                lower.tuning_label = None;
            } else {
                track.strings.clone_from(&strings);
                track.offset = capo.into();
                track.has_tuning = true;
                track.tuning_label = None;
            }
            if crate::instrument::classify(track) != InstrumentKind::Strings {
                track.instrument_type = None;
                track.instrument_name = None;
            }
            Ok(Change {
                kind: ChangeKind::TrackCapo { at, previous: 0 },
            })
        })?;
        self.touch_all_measures();

        let numbers = new
            .iter()
            .filter_map(|(number, _)| u8::try_from(*number).ok());
        let area = NeckArea {
            frets: (0, u8::MAX),
            strings: numbers
                .filter_map(|number| StringNumber::new(number).ok())
                .collect(),
        };
        let afresh = true;
        let found = self.search(&places, &Wish { area, afresh });
        let _ = self.replace_notes(found.into_beats())?;
        self.clear_strings(at, staff, new, &now)?;
        let _ = self.edit_track_settings(|inner| {
            let track = track_mut(inner, at)?;
            let lower = staff.get().checked_sub(1);
            match lower.and_then(|lower| track.staves.get_mut(lower)) {
                Some(lower) => lower.strings = new.to_vec(),
                None => track.strings = new.to_vec(),
            }
            Ok(Change {
                kind: ChangeKind::TrackCapo { at, previous: 0 },
            })
        })?;
        Ok(())
    }

    /// Every note of one of the track's staves.
    fn staff_notes(&self, at: TrackIndex, staff: StaffIndex) -> Vec<Place> {
        let mut places = Vec::new();
        let track = self.track(at).and_then(|track| track.on_staff(staff));
        for measure in track.iter().flat_map(|track| track.measures()) {
            for voice in measure.voices() {
                for beat in voice.beats() {
                    let place = BeatPosition {
                        track: at,
                        staff,
                        measure: measure.index(),
                        voice: voice.index(),
                        beat: beat.index(),
                    };
                    let strings = beat.notes().filter_map(|note| note.string().ok());
                    places.extend(strings.map(|string| (place, string)));
                }
            }
        }
        places
    }

    /// Changes each of the notes.
    fn edit_notes(
        &mut self,
        places: &[Place],
        mut edit: impl FnMut(&mut GpNote),
    ) -> Result<(), ModelError> {
        let mut beats: BTreeMap<BeatPosition, Vec<GpNote>> = BTreeMap::new();
        for (at, string) in places {
            let Some(beat) = self.beat(*at) else { continue };
            let notes = beats.entry(*at).or_insert_with(|| beat.inner.notes.clone());
            let own = |note: &&mut GpNote| u8::try_from(note.string).ok() == Some(string.get());
            if let Some(note) = notes.iter_mut().find(own) {
                edit(note);
            }
        }
        self.replace_notes(beats.into_iter().collect()).map(|_| ())
    }

    /// Writes natural harmonics, which sound on their own string alone, as the notes they are
    /// heard as.
    fn sound_as_written(&mut self, places: &[Place]) -> Result<(), ModelError> {
        for (at, string) in places {
            let track = self.track(at.track);
            let track = track.and_then(|track| track.on_staff(at.staff));
            let (Some(track), Some(beat)) = (track, self.beat(*at)) else {
                continue;
            };
            let mut notes = beat.notes();
            let Some(note) = notes.find(|note| note.string().ok() == Some(*string)) else {
                continue;
            };
            let harmonic = note.inner.effect.harmonic.as_ref();
            if harmonic.is_none_or(|own| own.kind != HarmonicType::Natural) {
                continue;
            }
            let Ok(pitch) = track.written_pitch(&note) else {
                continue;
            };
            let data = track.staff_data();
            let open = open_of(data.strings, note.inner.string).unwrap_or(0);
            let fret = i32::from(pitch.get())
                .saturating_sub(open)
                .saturating_sub(data.offset);
            drop(notes);
            self.edit_notes(&[(*at, *string)], |note| {
                note.value = i16::try_from(fret).unwrap_or(note.value);
                note.effect.harmonic = None;
            })?;
        }
        Ok(())
    }

    /// Moves the notes that no string plays (they are below the new ones, or have no string
    /// left) off the strings that go, each with those joined to it.
    fn clear_strings(
        &mut self,
        at: TrackIndex,
        staff: StaffIndex,
        new: &[(i8, i8)],
        sounding: &[(i8, i8)],
    ) -> Result<(), ModelError> {
        let gone = |string: &StringNumber| usize::from(string.get()) > new.len();
        loop {
            let places = self.staff_notes(at, staff);
            let Some(first) = places.iter().find(|(_, string)| gone(string)) else {
                return Ok(());
            };
            let joined = self.joined_notes(&[*first]);
            let mut taken: BTreeSet<i8> = BTreeSet::new();
            let mut lowest = i32::MAX;
            for (place, string) in &joined {
                for note in self.beat(*place).iter().flat_map(|beat| &beat.inner.notes) {
                    if u8::try_from(note.string).ok() == Some(string.get()) {
                        let open = open_of(sounding, note.string).unwrap_or(0);
                        lowest = lowest.min(open.saturating_add(note.value.into()));
                    } else {
                        let _ = taken.insert(note.string);
                    }
                }
            }
            let free = new.iter().filter(|(number, _)| !taken.contains(number));
            let open = |number: i8| open_of(sounding, number).unwrap_or(0);
            // The highest one the notes are above, else the one they are the least below.
            let best = free.max_by_key(|(number, _)| {
                let above = lowest.saturating_sub(open(*number));
                (
                    above >= 0,
                    if above >= 0 {
                        above.saturating_neg()
                    } else {
                        above
                    },
                )
            });
            let Some((to, _)) = best else {
                return Err(ModelError::Invalid(format!(
                    "{}: more notes sound together than the instrument has strings ({})",
                    first.0.measure,
                    new.len()
                )));
            };
            self.edit_notes(&joined, |note| {
                let from = note.string;
                note.string = *to;
                super::grand_staff::move_frets(note, open(from).saturating_sub(open(*to)));
                if let Some(kept) = note.gpif_pitch.as_deref_mut() {
                    kept.string = kept.string.saturating_add(from).saturating_sub(*to);
                }
            })?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{self, TestNote};
    use crate::{MeasureIndex, NoteEffect, SlideKind, differences};

    const BASS: [u8; 4] = [28, 33, 38, 43];

    fn tuned(song: &mut Song, strings: &[u8], capo: u8) -> Result<Change, ModelError> {
        let strings: Vec<Pitch> = strings
            .iter()
            .map(|own| Pitch::new(*own).unwrap())
            .collect();
        song.set_track_tuning(TrackIndex::new(0), &strings, capo)
    }

    /// The pitch, string and fret of every note, beat by beat.
    fn notes(song: &Song) -> Vec<Vec<(u8, u8, i16)>> {
        let track = song.track(TrackIndex::new(0)).unwrap();
        let bar = track.measure(MeasureIndex::new(0)).unwrap();
        let beats = bar.voices().next().unwrap().beats();
        let beats = beats.map(|beat| {
            let mut notes: Vec<_> = beat
                .notes()
                .map(|note| {
                    let pitch = track.written_pitch(&note).unwrap().get();
                    (
                        pitch,
                        note.string().unwrap().get(),
                        note.steps_from_open().unwrap(),
                    )
                })
                .collect();
            notes.sort_unstable();
            notes
        });
        beats.collect()
    }

    fn pitches(song: &Song) -> Vec<Vec<u8>> {
        let beats = notes(song).into_iter();
        let beats = beats.map(|beat| beat.into_iter().map(|(pitch, ..)| pitch).collect());
        beats.collect()
    }

    #[test]
    fn a_guitar_becomes_a_bass_at_the_same_pitch_and_is_undone() {
        let low = [TestNote::new(6, 3)];
        let chord = [TestNote::new(5, 2), TestNote::new(4, 2)];
        let before = testing::song_with_notes(&[(4, &low), (4, &chord), (4, &low)]).unwrap();
        let mut song = before.clone();
        let change = tuned(&mut song, &BASS, 0).unwrap();
        assert_eq!(pitches(&song), pitches(&before));
        for (_, string, fret) in notes(&song).into_iter().flatten() {
            assert!(string <= 4 && (0..=24).contains(&fret));
        }
        assert_eq!(song.track(TrackIndex::new(0)).unwrap().string_count(), 4);
        song.revert(&change).unwrap();
        assert!(differences(&before, &song).is_empty());
    }

    /// The lower staff of a guitar on a grand staff has the guitar's strings, whichever way
    /// they are changed.
    #[test]
    fn a_grand_staffs_lower_strings_follow_the_upper_ones() {
        type Edit = fn(&mut Song) -> Result<Change, ModelError>;
        let at = TrackIndex::new(0);
        let high = [TestNote::new(1, 5)];
        let low = [TestNote::new(5, 3)];
        let mut before = testing::song_with_notes(&[(4, &high), (4, &low)]).unwrap();
        let _ = before.set_grand_staff(at, true).unwrap();
        let edits: [Edit; 6] = [
            |song| {
                let string = StringNumber::new(6).unwrap();
                song.set_track_string_pitch(TrackIndex::new(0), string, Pitch::new(38).unwrap())
            },
            |song| song.set_track_capo(TrackIndex::new(0), 2),
            |song| song.set_track_strings(TrackIndex::new(0), 7),
            |song| song.set_track_strings(TrackIndex::new(0), 5),
            |song| song.set_track_tuning_name(TrackIndex::new(0), "Mine"),
            |song| tuned(song, &BASS, 0),
        ];
        let written = |song: &Song| {
            let track = song.track(at).unwrap();
            let lower = track.on_staff(StaffIndex::new(1)).unwrap();
            let bar = lower.measure(MeasureIndex::new(0)).unwrap();
            let beats: Vec<_> = bar
                .voices()
                .flat_map(|voice| voice.beats().collect::<Vec<_>>())
                .collect();
            let notes = beats
                .iter()
                .flat_map(|beat| beat.notes().collect::<Vec<_>>());
            notes
                .map(|note| lower.written_pitch(&note).unwrap().get())
                .collect::<Vec<_>>()
        };
        for (number, edit) in edits.into_iter().enumerate() {
            let mut song = before.clone();
            let change = edit(&mut song).unwrap();
            let track = &song.inner().tracks[0];
            let lower = &track.staves[0];
            assert_eq!(lower.strings, track.strings, "edit {number}");
            assert_eq!(lower.offset, track.offset, "edit {number}");
            assert_eq!(lower.tuning_label, track.tuning_label, "edit {number}");
            assert!(!differences(&before, &song).is_empty(), "edit {number}");
            if number == 5 {
                assert_eq!(
                    written(&song),
                    written(&before),
                    "the notes keep their pitch"
                );
            }
            song.revert(&change).unwrap();
            assert!(differences(&before, &song).is_empty(), "undo {number}");
        }
        // A string the lower staff plays on cannot go.
        assert!(before.clone().set_track_strings(at, 4).is_err());
    }

    /// A keyboard's lower staff has strings of its own.
    #[test]
    fn a_lower_staff_with_other_strings_keeps_them() {
        let at = TrackIndex::new(0);
        let note = [TestNote::new(1, 5)];
        let mut song = testing::song_with_notes(&[(4, &note)]).unwrap();
        let _ = song.set_grand_staff(at, true).unwrap();
        let own = vec![(1, 43), (2, 38), (3, 33), (4, 28), (5, 23)];
        let _ = song.edit_track_settings(|inner| {
            inner.tracks[0].staves[0].strings.clone_from(&own);
            Ok(())
        });
        let _ = tuned(&mut song, &[38, 45, 50, 55, 59, 64], 0).unwrap();
        assert_eq!(song.inner().tracks[0].staves[0].strings, own);
        let string = StringNumber::new(1).unwrap();
        let _ = song
            .set_track_string_pitch(at, string, Pitch::new(62).unwrap())
            .unwrap();
        assert_eq!(song.inner().tracks[0].staves[0].strings, own);
    }

    #[test]
    fn a_note_below_the_strings_has_a_negative_fret() {
        let low = [TestNote::new(6, 0)];
        let mut song = testing::song_with_notes(&[(4, &low)]).unwrap();
        let before = pitches(&song);
        // A violin: G3 is its lowest string.
        let _ = tuned(&mut song, &[55, 62, 69, 76], 0).unwrap();
        assert_eq!(pitches(&song), before);
        assert_eq!(notes(&song)[0], [(40, 4, -15)]);
    }

    #[test]
    fn a_capo_keeps_the_pitch_too() {
        let note = [TestNote::new(1, 5)];
        let mut song = testing::song_with_notes(&[(4, &note)]).unwrap();
        let before = pitches(&song);
        let _ = tuned(&mut song, &[40, 45, 50, 55, 59, 64], 2).unwrap();
        assert_eq!(pitches(&song), before);
    }

    #[test]
    fn joined_notes_share_their_string() {
        let beats = [[TestNote::new(6, 3)], [TestNote::new(6, 5)]];
        let beats: Vec<(u16, &[TestNote])> = beats.iter().map(|own| (4, &own[..])).collect();
        let mut song = testing::song_with_notes(&beats).unwrap();
        let first = song.track(TrackIndex::new(0)).unwrap();
        assert_eq!(first.string_count(), 6);
        let at = song.staff_notes(TrackIndex::new(0), StaffIndex::new(0))[0];
        let slide = NoteEffect::Slide(SlideKind::LegatoSlideTo, true);
        let _ = song.set_note_effect(at.0, at.1, slide).unwrap();
        let _ = tuned(&mut song, &BASS, 0).unwrap();
        let notes = notes(&song);
        assert_eq!(notes[0][0].1, notes[1][0].1);
    }

    #[test]
    fn a_chord_with_more_notes_than_strings_is_refused() {
        let chord: Vec<TestNote> = (1..=6).map(|string| TestNote::new(string, 2)).collect();
        let before = testing::song_with_notes(&[(4, &chord)]).unwrap();
        let mut song = before.clone();
        assert!(tuned(&mut song, &BASS, 0).is_err());
        assert!(differences(&before, &song).is_empty());
    }
}
