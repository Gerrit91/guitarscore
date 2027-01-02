//! A passage moved to another pitch: by semitones, or by steps of the key's scale, as a
//! harmony is written (a third up). The chord names over it can move along.

use std::collections::BTreeMap;

use gscore_gp::{Note as GpNote, SpelledPitch};

use super::strings::Place;
use super::transpose::{MAX_TRANSPOSE, Neck, NoteMove, move_beat, transpose_key};
use super::{Change, beat_in};
use crate::chord_name::{jazz_chord_name, note, note_name};
use crate::chord_notes::ChordNotes;
use crate::chord_shapes::{ShapeFilter, chord_shapes};
use crate::error::ModelError;
use crate::instrument::InstrumentKind;
use crate::position::{
    BeatIndex, BeatPosition, MeasureIndex, Pitch, StaffIndex, StringNumber, TrackIndex, VoiceIndex,
};
use crate::song::Song;
use crate::techniques::ChordDiagram;
use crate::views::NoteKind;

/// The major scale in semitones over its tonic. (The minor scale of a key signature has the
/// same notes.)
const SCALE: [i32; 7] = [0, 2, 4, 5, 7, 9, 11];

/// The highest fret a chord's shape is slid to as it is; further up it is played another way.
const HIGHEST_SLID: i32 = 15;

/// How far a passage moves; up above 0, down below.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransposeBy {
    /// Every note as far.
    Semitones(i32),
    /// Along the scale of each bar's key: 2 is a third, major or minor as it comes. A note
    /// that is not in the scale keeps its distance to the scale's note below it.
    Steps(i32),
}

impl TransposeBy {
    /// The most steps of a scale: an octave.
    pub const MAX_STEPS: i32 = 7;

    /// Whether it moves anything, and no further than an octave.
    pub fn is_valid(self) -> bool {
        let (distance, most) = match self {
            TransposeBy::Semitones(distance) => (distance, MAX_TRANSPOSE),
            TransposeBy::Steps(distance) => (distance, Self::MAX_STEPS),
        };
        distance != 0 && distance.unsigned_abs() <= most.unsigned_abs()
    }

    /// How many semitones a note of `pitch` moves in `key` (sharps, flats below 0).
    pub fn semitones(self, pitch: i32, key: i8) -> i32 {
        let steps = match self {
            TransposeBy::Semitones(semitones) => return semitones,
            TransposeBy::Steps(steps) => steps,
        };
        let (degree, _) = degree(pitch, key);
        let to = degree.saturating_add(steps);
        let on_scale = |degree: i32| {
            let index = usize::try_from(degree.rem_euclid(7)).unwrap_or(0);
            let over = SCALE.get(index).copied().unwrap_or(0);
            degree.div_euclid(7).saturating_mul(12).saturating_add(over)
        };
        on_scale(to).saturating_sub(on_scale(degree))
    }
}

/// The degree of the scale of `key` that `pitch` is on or next above, 0 the tonic, and how
/// far it is above it.
fn degree(pitch: i32, key: i8) -> (i32, i32) {
    let tonic = i32::from(key).saturating_mul(7).rem_euclid(12);
    let above = pitch.saturating_sub(tonic).rem_euclid(12);
    (0..)
        .zip(SCALE)
        .take_while(|(_, own)| *own <= above)
        .last()
        .map_or((0, 0), |(degree, own)| (degree, above.saturating_sub(own)))
}

/// What of a passage moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PassageParts {
    /// The notes alone, as for a second voice over the same chords.
    Notes,
    /// The chord names alone; their diagrams keep their frets, as the notes under them do
    /// when the strings are tuned to another pitch.
    ChordNames,
    /// The notes, and the chords with their diagrams.
    Both,
}

impl Song {
    /// Moves the notes of `beats`, the chords shown over them or both. The notes find their
    /// places on the strings, on their own where they can; the grace notes before a beat go
    /// with it, and so do notes tied to one of it. A chord whose name says no chord stays.
    /// Drum kits stay as they are. Nothing changes when a note would leave the strings.
    pub fn transpose_passage(
        &mut self,
        beats: &[BeatPosition],
        by: TransposeBy,
        parts: PassageParts,
    ) -> Result<Change, ModelError> {
        if !by.is_valid() {
            return Err(ModelError::Invalid(
                "a passage moves by up to an octave: 12 semitones or 7 steps of the scale"
                    .to_owned(),
            ));
        }
        let diagrams = match parts {
            PassageParts::Notes => Vec::new(),
            PassageParts::ChordNames => self.moved_chords(beats, by, false),
            PassageParts::Both => self.moved_chords(beats, by, true),
        };
        let mut changes = Vec::new();
        if parts != PassageParts::ChordNames {
            let moved = self.moved_notes(beats, by)?;
            if !moved.is_empty() {
                changes.push(self.replace_notes(moved)?);
            }
        }
        for (at, diagram) in diagrams {
            let previous = self.beat(at).and_then(|beat| beat.chord_diagram());
            let stored = diagram.to_gp();
            let set = diagram.validate().and_then(|()| {
                self.edit_measure_at(at, move |measure| {
                    beat_in(measure, at)?.chord_diagram = Some(stored);
                    Ok(Change::chord_diagram(at, previous))
                })
            });
            match set {
                Ok(change) => changes.push(change),
                Err(error) => {
                    self.revert(&Change::batch(changes))?;
                    return Err(error);
                }
            }
        }
        if changes.is_empty() {
            return Err(ModelError::Invalid(
                match parts {
                    PassageParts::ChordNames => "there are no chord names to move",
                    _ => "there are no notes to move",
                }
                .to_owned(),
            ));
        }
        Ok(Change::batch(changes))
    }

    /// Moves the note at `at` on `string`, with the notes tied to it, by `semitones`. It keeps
    /// its effects and finds its place on the strings beside the chord's other notes, on its
    /// own string where it can. The key signature decides how it is written.
    pub fn move_note(
        &mut self,
        at: BeatPosition,
        string: StringNumber,
        semitones: i32,
    ) -> Result<Change, ModelError> {
        let by = TransposeBy::Semitones(semitones);
        if !by.is_valid() {
            return Err(ModelError::Invalid(
                "a note moves by 1 to 12 semitones up or down".to_owned(),
            ));
        }
        if self.note_on(at, string).is_none() {
            return Err(ModelError::Invalid(format!("{at}: no note on {string}")));
        }
        let moved = self.moved_places(&[(at, string)], by)?;
        if moved.is_empty() {
            return Err(ModelError::Invalid(format!(
                "{at}: the note on {string} has no pitch to move"
            )));
        }
        self.replace_notes(moved)
    }

    /// Moves the notes of `beats` alone.
    pub(super) fn move_notes_of(
        &mut self,
        beats: &[BeatPosition],
        by: TransposeBy,
    ) -> Result<Change, ModelError> {
        let moved = self.moved_notes(beats, by)?;
        self.replace_notes(moved)
    }

    /// Every beat of `track`'s first `staves` staves.
    pub(super) fn beats_of(&self, track: TrackIndex, staves: usize) -> Vec<BeatPosition> {
        let mut beats = Vec::new();
        for staff in (0..staves).map(StaffIndex::new) {
            let Some(view) = self.staff(track, staff) else {
                continue;
            };
            for (measure, bar) in view.measures().enumerate() {
                for (voice, own) in bar.voices().enumerate() {
                    beats.extend((0..own.beats().len()).map(|beat| BeatPosition {
                        track,
                        staff,
                        measure: MeasureIndex::new(measure),
                        voice: VoiceIndex::new(voice),
                        beat: BeatIndex::new(beat),
                    }));
                }
            }
        }
        beats
    }

    /// The beats that change when the notes of `beats` move, with their notes after it.
    fn moved_notes(
        &self,
        beats: &[BeatPosition],
        by: TransposeBy,
    ) -> Result<Vec<(BeatPosition, Vec<GpNote>)>, ModelError> {
        let mut places: Vec<Place> = Vec::new();
        for &at in beats {
            let mut here = Some(at);
            while let Some(own) = here {
                let notes = self.beat(own).into_iter().flat_map(|beat| beat.notes());
                places.extend(notes.filter_map(|note| Some((own, note.string().ok()?))));
                // The grace notes before it are its own.
                here = self
                    .beat_before(own)
                    .filter(|before| self.beat(*before).is_some_and(|beat| beat.is_grace()));
            }
        }
        self.moved_places(&places, by)
    }

    /// The beats that change when the notes at `places` move, with their notes after it.
    fn moved_places(
        &self,
        places: &[Place],
        by: TransposeBy,
    ) -> Result<Vec<(BeatPosition, Vec<GpNote>)>, ModelError> {
        let mut going: BTreeMap<BeatPosition, BTreeMap<i8, i8>> = BTreeMap::new();
        for (at, string) in self.notes_with(places, false) {
            if let Ok(string) = i8::try_from(string.get()) {
                going.entry(at).or_default().insert(string, string);
            }
        }
        // A tie continues on the same string, in the key of its attack.
        let mut went = BTreeMap::new();
        let mut moved = Vec::new();
        for (at, mut strings) in going {
            let Some(notes) = self.written_notes(at) else {
                continue;
            };
            let Some(track) = self.staff(at.track, at.staff) else {
                continue;
            };
            if track.is_percussion() {
                continue;
            }
            let line = |string: i8| (at.track, at.staff, at.voice, string);
            for (string, wanted) in &mut strings {
                let number = u8::try_from(*string).ok().map(StringNumber::new);
                let Some(Ok(number)) = number else {
                    continue;
                };
                let tied = self
                    .note_on(at, number)
                    .is_some_and(|note| note.kind() == NoteKind::Tie);
                if (tied || self.led_from(at, number).is_some())
                    && let Some(&(there, _)) = went.get(&line(*string))
                {
                    *wanted = there;
                }
            }
            let key = self.key_signature(at.measure).map_or(0, |own| own.key);
            let key_of = |note: &GpNote| {
                if note.kind == gscore_gp::NoteType::Tie {
                    went.get(&line(note.string)).map_or(key, |&(_, key)| key)
                } else {
                    key
                }
            };
            let (open, capo) = self.written_strings(at.track, at.staff);
            let neck = Neck {
                strings: open,
                capo,
                last: track.fret_count().into(),
                fingerings: track.instrument_kind() == InstrumentKind::Strings,
            };
            let how = NoteMove {
                going: Some(&strings),
                by: &|note, pitch| by.semitones(pitch, key_of(note)),
            };
            let after = move_beat(notes, &neck, &how)
                .map_err(|why| ModelError::Invalid(format!("{at}: {why}")))?;
            let Some(after) = after else {
                continue;
            };
            let destinations = notes
                .iter()
                .zip(&after)
                .map(|(before, after)| (line(before.string), (after.string, key_of(before))))
                .collect::<Vec<_>>();
            went.extend(destinations);
            moved.push((at, after));
        }
        Ok(moved)
    }

    fn written_notes(&self, at: BeatPosition) -> Option<&[GpNote]> {
        let track = self.inner().tracks.get(at.track.get())?;
        let measures = match at.staff.get().checked_sub(1) {
            None => &track.measures,
            Some(further) => &track.staves.get(further)?.measures,
        };
        let voice = measures.get(at.measure.get())?.voices.get(at.voice.get())?;
        voice.beats.get(at.beat.get()).map(|beat| &*beat.notes)
    }

    /// The strings of a staff as they are stored, and its capo.
    fn written_strings(&self, track: TrackIndex, staff: StaffIndex) -> (&[(i8, i8)], i32) {
        let Some(track) = self.inner().tracks.get(track.get()) else {
            return (&[], 0);
        };
        match staff.get().checked_sub(1) {
            None => (&track.strings, track.offset),
            Some(further) => track
                .staves
                .get(further)
                .map_or((&[], 0), |own| (&*own.strings, own.offset)),
        }
    }

    /// The chords shown at `beats` after the move; with `shapes` their diagrams too.
    fn moved_chords(
        &self,
        beats: &[BeatPosition],
        by: TransposeBy,
        shapes: bool,
    ) -> Vec<(BeatPosition, ChordDiagram)> {
        let mut moved = Vec::new();
        for &at in beats {
            let shown = self.beat(at).and_then(|beat| beat.chord_diagram());
            let (Some(shown), Some(track)) = (shown, self.staff(at.track, at.staff)) else {
                continue;
            };
            if track.is_percussion() {
                continue;
            }
            let key = self.key_signature(at.measure);
            let (key, minor) = key.map_or((0, false), |own| (own.key, own.minor));
            let Some(chord) = moved_chord(&shown.name, key, minor, by) else {
                continue;
            };
            let mut diagram = if shapes {
                let mut open = track.tuning().ok().flatten().unwrap_or_default();
                open.sort_by_key(|own| std::cmp::Reverse(own.string));
                let open: Vec<Pitch> = open.iter().map(|own| own.pitch).collect();
                moved_diagram(&shown, &chord, &open, track.fret_count())
            } else {
                shown
            };
            diagram.name = chord.name;
            moved.push((at, diagram));
        }
        moved
    }
}

/// A chord after the move.
struct MovedChord {
    name: String,
    notes: ChordNotes,
    /// How far its root went.
    root_by: i32,
    /// It is the same kind of chord.
    same_kind: bool,
}

/// The chord named `text` moved in a bar of this key; `None` when that names no chord. By
/// semitones it stays the kind of chord it is, written as it was. Along the scale it becomes
/// the chord on that degree (from C, Em a third up), if all its notes are in the scale.
fn moved_chord(text: &str, key: i8, minor: bool, by: TransposeBy) -> Option<MovedChord> {
    let text = text.trim();
    let old = ChordNotes::parse(text)?;
    let (_, body) = note(text)?;
    let body = match (old.bass, body.rsplit_once('/')) {
        (Some(_), Some((body, _))) => body.trim_end(),
        _ => body,
    };
    let class = |pitch: i32| u8::try_from(pitch.rem_euclid(12)).unwrap_or(0);
    let moved = |pitch: i32| pitch.saturating_add(by.semitones(pitch, key));
    let old_root = i32::from(old.root);
    let root = moved(old_root);
    let notes = old.notes();
    let sounding = |above: u8| old_root.saturating_add(above.into());
    let on_scale = |above: &u8| degree(sounding(*above), key).1 == 0;
    let kind: Vec<u8> = if notes.iter().all(on_scale) {
        let above = |own: &u8| class(moved(sounding(*own)).saturating_sub(root));
        notes.iter().map(above).collect()
    } else {
        notes.clone()
    };
    let same_kind = kind == notes;
    let mut chord = if same_kind {
        let mut chord = old;
        chord.root = class(root);
        chord
    } else {
        ChordNotes::of_notes(class(root), &kind)
    };
    let key = match by {
        TransposeBy::Semitones(semitones) => transpose_key(key, minor, semitones).0,
        TransposeBy::Steps(_) => key,
    };
    let kind_sign = if same_kind {
        body.to_owned()
    } else {
        let plain = chord.name();
        let jazz = text.contains(['-', '^', '\u{394}', '\u{2206}', '\u{f8}', '\u{b0}']);
        let name = if jazz { jazz_chord_name(&plain) } else { plain };
        note(&name).map(|(_, rest)| rest.to_owned())?
    };
    chord.bass = old.bass.map(|bass| class(moved(bass.into())));
    let mut name = spelled(chord.root, key);
    name.push_str(&kind_sign);
    if let Some(bass) = chord.bass {
        name.push('/');
        name.push_str(&spelled(bass, key));
    }
    Some(MovedChord {
        name,
        notes: chord,
        root_by: root.saturating_sub(old_root),
        same_kind,
    })
}

/// A chord's note as `key` writes it, with no double accidental.
fn spelled(class: u8, key: i8) -> String {
    let own = SpelledPitch::in_key(i32::from(class).saturating_add(60), key, false);
    if matches!(own.accidental.as_str(), "" | "#" | "b") {
        format!("{}{}", own.step, own.accidental)
    } else {
        note_name(class).to_owned()
    }
}

/// The diagram `old` for the moved `chord`: the same shape further up or down the neck when it
/// has no open string and stays the kind it is, else the easiest there is on the strings
/// `open`, the lowest first. Without one it is a name alone.
fn moved_diagram(old: &ChordDiagram, chord: &MovedChord, open: &[Pitch], last: u8) -> ChordDiagram {
    let shape = old.shape();
    if shape.iter().all(|fret| *fret < 0) {
        return old.clone();
    }
    let highest = HIGHEST_SLID.min(last.into());
    let slid: Option<Vec<i8>> = shape
        .iter()
        .map(|&fret| {
            if fret < 0 {
                return Some(fret);
            }
            let there = i32::from(fret).saturating_add(chord.root_by);
            (fret > 0 && (1..=highest).contains(&there))
                .then(|| i8::try_from(there).ok())
                .flatten()
        })
        .collect();
    let mut diagram = if let Some(slid) = slid.filter(|_| chord.same_kind) {
        let mut diagram = ChordDiagram::of_shape("", &slid);
        // The hand stays as it is.
        diagram.fingers.clone_from(&old.fingers);
        diagram
    } else {
        let fits = open.len() == shape.len();
        let shapes = fits.then(|| chord_shapes(&chord.notes, &ShapeFilter::default(), open, last));
        match shapes.and_then(|shapes| shapes.into_iter().next()) {
            Some(shape) => ChordDiagram::of_shape("", &shape),
            None => ChordDiagram {
                frets: (0..old.string_count).map(|string| (string, -1)).collect(),
                fingers: Vec::new(),
                base_fret: 0,
                ..old.clone()
            },
        }
    };
    diagram.fret_count = diagram.fret_count.max(old.fret_count);
    diagram.show_fingers = old.show_fingers && !diagram.fingers.is_empty();
    diagram.hide_grid = old.hide_grid;
    diagram.hide_name = old.hide_name;
    diagram
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;
    use crate::effects::{NoteEffect, SlideKind};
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

    /// String and fret of every note, by beat.
    fn placed(song: &Song) -> Vec<Vec<(u8, u8)>> {
        (0..4)
            .map(|beat| {
                let beat = song.beat(at(beat)).unwrap();
                let notes = beat.notes();
                notes
                    .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
                    .collect()
            })
            .collect()
    }

    fn chord(text: &str, key: i8, by: TransposeBy) -> String {
        moved_chord(text, key, false, by).unwrap().name
    }

    #[test]
    fn steps_follow_the_scale() {
        // C major: C D E F G A B a third up.
        let third = |pitch, key| TransposeBy::Steps(2).semitones(pitch, key);
        let c_major = [60, 62, 64, 65, 67, 69, 71].map(|pitch| third(pitch, 0));
        assert_eq!(c_major, [4, 3, 3, 4, 4, 3, 3]);
        // In D major the C is sharp, and D moves to F sharp.
        assert_eq!((third(62, 2), third(61, 2)), (4, 3));
        // F sharp in C is beside the scale and keeps to the F.
        assert_eq!(third(66, 0), 4);
        let down = |pitch| TransposeBy::Steps(-2).semitones(pitch, 0);
        assert_eq!((down(60), down(64)), (-3, -4));
        for pitch in 40..80 {
            for key in -7..=7 {
                assert_eq!(TransposeBy::Steps(7).semitones(pitch, key), 12);
                assert_eq!(TransposeBy::Steps(-7).semitones(pitch, key), -12);
            }
        }
        assert!(!TransposeBy::Steps(0).is_valid() && !TransposeBy::Steps(8).is_valid());
    }

    #[test]
    fn a_passage_moves_and_the_rest_stays() {
        // On the B string: C D E, then F beside the passage.
        let mut song = song(&[&[(2, 1)], &[(2, 3)], &[(2, 5)], &[(2, 6)]]);
        let before = song.clone();
        let passage = [at(0), at(1), at(2)];
        let change = song
            .transpose_passage(&passage, TransposeBy::Steps(2), PassageParts::Both)
            .unwrap();
        assert_eq!(placed(&song), [[(2, 5)], [(2, 6)], [(2, 8)], [(2, 6)]]);
        song.revert(&change).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
    }

    #[test]
    fn a_tie_uses_the_key_where_the_note_started() {
        let mut song = crate::testing::song(&[crate::testing::GUITAR_6], 2).unwrap();
        let second = BeatPosition {
            measure: MeasureIndex::new(1),
            ..at(0)
        };
        let string = StringNumber::new(2).unwrap();
        for beat in [at(0), second] {
            let _ = song
                .set_note(beat, string, crate::Fret::new(5).unwrap())
                .unwrap();
        }
        let _ = song.set_note_tie(second, string, true).unwrap();
        let _ = song.set_key_signature(second.measure, 2, false).unwrap();
        let before = song.clone();
        let change = song
            .transpose_passage(&[second], TransposeBy::Steps(1), PassageParts::Notes)
            .unwrap();
        for beat in [at(0), second] {
            assert_eq!(song.note_on(beat, string).unwrap().fret().unwrap().get(), 6);
        }
        song.revert(&change).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
    }

    #[test]
    fn a_drum_tracks_chord_names_stay_in_place() {
        let mut song = song(&[&[(1, 1)]]);
        let _ = song.set_track_drums(at(0).track, true).unwrap();
        let _ = song
            .set_chord_diagram(at(0), Some(&ChordDiagram::new("C")))
            .unwrap();
        let before = song.clone();
        assert!(
            song.transpose_passage(&[at(0)], TransposeBy::Semitones(2), PassageParts::Both)
                .is_err()
        );
        assert!(crate::differences(&before, &song).is_empty());
    }

    #[test]
    fn tied_notes_move_along_and_slurred_ones_stay_on_their_string() {
        let mut song = song(&[&[(1, 5)], &[(1, 5)], &[(1, 0)], &[(1, 2)]]);
        let first = StringNumber::new(1).unwrap();
        let _ = song.set_note_tie(at(1), first, true).unwrap();
        let slide = NoteEffect::Slide(SlideKind::LegatoSlideTo, true);
        let _ = song.set_note_effect(at(2), first, slide).unwrap();
        // The tied note is asked for: the one it holds goes too.
        let two = TransposeBy::Semitones(2);
        let _ = song
            .transpose_passage(&[at(1)], two, PassageParts::Notes)
            .unwrap();
        assert_eq!(placed(&song)[..2], [[(1, 7)], [(1, 7)]]);
        // The open string cannot go down on its own string; the note slid to follows it.
        let down = TransposeBy::Semitones(-2);
        let _ = song
            .transpose_passage(&[at(2), at(3)], down, PassageParts::Notes)
            .unwrap();
        assert_eq!(placed(&song)[2..], [[(2, 3)], [(2, 5)]]);
    }

    #[test]
    fn nothing_changes_when_a_note_would_leave_the_neck() {
        let mut song = song(&[&[(1, 5)], &[(1, 23)], &[(6, 1)], &[(6, 3)]]);
        let before = song.clone();
        let mut fails = |beats: &[BeatPosition], by| {
            let error = song.transpose_passage(beats, by, PassageParts::Both);
            let error = error.unwrap_err().to_string();
            assert!(crate::differences(&before, &song).is_empty());
            error
        };
        assert!(fails(&[at(0), at(1)], TransposeBy::Steps(2)).contains("leave the strings"));
        assert!(fails(&[at(3), at(2)], TransposeBy::Semitones(-3)).contains("leave the strings"));
        assert!(fails(&[at(0)], TransposeBy::Semitones(13)).contains("octave"));
        assert!(fails(&[], TransposeBy::Semitones(1)).contains("no notes"));
    }

    #[test]
    fn chord_names_are_written_as_they_were_in_the_new_key() {
        let up = |text, key, by| chord(text, key, TransposeBy::Semitones(by));
        assert_eq!(up("Am7", 0, 2), "Bm7");
        assert_eq!(up("C", 0, 3), "Eb");
        assert_eq!(up("C", 0, 2), "D");
        assert_eq!(up("E/G#", 4, -1), "Eb/G");
        assert_eq!(up("Amin7", 0, 3), "Cmin7");
        assert_eq!(up("A-7", 0, 2), "B-7");
        assert_eq!(up("C6/9", 0, 2), "D6/9");
        assert_eq!(up("G7(b9,b13)/F", 0, 2), "A7(b9,b13)/G");
        assert!(moved_chord("Riff", 0, false, TransposeBy::Semitones(1)).is_none());
        assert!(moved_chord("N.C.", 0, false, TransposeBy::Semitones(1)).is_none());
    }

    #[test]
    fn along_the_scale_a_chord_becomes_the_one_on_its_degree() {
        let third = |text| chord(text, 0, TransposeBy::Steps(2));
        assert_eq!(third("C"), "Em");
        assert_eq!(third("Am"), "C");
        assert_eq!(third("G"), "Bdim");
        assert_eq!(third("Cmaj7"), "Em7");
        assert_eq!(third("C/G"), "Em/B");
        // With notes beside the scale it stays its kind.
        assert_eq!(third("C7"), "E7");
    }

    #[test]
    fn diagrams_slide_or_find_another_shape() {
        let mut song = song(&[&[(1, 1)], &[(1, 1)], &[(1, 1)], &[(1, 1)]]);
        let barre = ChordDiagram::of_shape("F", &[1, 3, 3, 2, 1, 1]);
        let open = ChordDiagram::of_shape("C", &[-1, 3, 2, 0, 1, 0]);
        let _ = song.set_chord_diagram(at(0), Some(&barre)).unwrap();
        let _ = song.set_chord_diagram(at(1), Some(&open)).unwrap();
        let mut named = ChordDiagram::new("Am");
        named.show_fingers = false;
        let _ = song.set_chord_diagram(at(2), Some(&named)).unwrap();
        let before = song.clone();
        let beats = [at(0), at(1), at(2)];
        let two = TransposeBy::Semitones(2);
        let change = song
            .transpose_passage(&beats, two, PassageParts::Both)
            .unwrap();
        let shown = |song: &Song, beat| song.beat(at(beat)).unwrap().chord_diagram().unwrap();
        let own = |song: &Song, beat| (shown(song, beat).name, shown(song, beat).shape());
        assert_eq!(own(&song, 0), ("G".to_owned(), vec![3, 5, 5, 4, 3, 3]));
        assert_eq!(shown(&song, 0).fingers, barre.fingers);
        assert_eq!(own(&song, 1), ("D".to_owned(), vec![-1, -1, 0, 2, 3, 2]));
        assert_eq!(own(&song, 2), ("Bm".to_owned(), vec![-1; 6]));
        assert_eq!(placed(&song)[0], [(1, 3)]);
        song.revert(&change).unwrap();
        assert!(crate::differences(&before, &song).is_empty());
        // The names alone: frets and notes stay.
        let _ = song
            .transpose_passage(&beats, two, PassageParts::ChordNames)
            .unwrap();
        assert_eq!(own(&song, 1), ("D".to_owned(), open.shape()));
        assert_eq!(placed(&song), placed(&before));
        // The notes alone: the chords stay.
        let mut song = before.clone();
        let _ = song
            .transpose_passage(&beats, two, PassageParts::Notes)
            .unwrap();
        assert_eq!(own(&song, 0), own(&before, 0));
    }
}
