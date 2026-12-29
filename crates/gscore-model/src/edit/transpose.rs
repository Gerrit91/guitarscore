//! Transposing. Two things can move: what the song *sounds* like (Guitar Pro's per-track
//! transpose, which leaves every written note and the tablature as they are), and the notes
//! themselves, moved on the fretboard so the tablature shows the new pitches ("change the
//! fingerings").
//!
//! The transposition is stored in the file's `<Transpose>` block, so Guitar Pro plays a
//! transposed song the same way. The on/off switch the toolbar offers is a listening aid:
//! it is not saved and leaves the written transposition alone.

use std::collections::BTreeMap;

use gscore_gp::Note as GpNote;

use super::transpose_passage::TransposeBy;
use super::{Change, ChangeKind};
use crate::error::ModelError;
use crate::instrument::InstrumentKind;
use crate::position::{BeatPosition, MeasureIndex, Pitch, StringNumber, TrackIndex};
use crate::song::Song;
use crate::views::{NoteKind, TrackView};

/// How far GuitarScore transposes a track: one octave either way. (A file may store more;
/// playback follows what it stores.)
pub const MAX_TRANSPOSE: i32 = 12;

/// Most places tried while fingering one beat's notes onto separate strings.
const MAX_FINGERING_STEPS: usize = 10_000;

impl Song {
    /// What the song's tracks are transposed by (see [`TrackView::transposition`]), when
    /// they all agree; `None` when they differ or the song has no pitched track.
    pub fn transposition(&self) -> Option<i32> {
        let mut common: Option<i32> = None;
        for track in self.tracks().filter(|track| !track.is_percussion()) {
            let value = track.transposition();
            match common {
                None => common = Some(value),
                Some(previous) if previous != value => return None,
                Some(_) => {}
            }
        }
        common
    }

    /// Whether some track that is not a drum kit is transposed (by any amount; the
    /// tracks need not agree, unlike [`Self::transposition`]).
    pub fn is_transposed(&self) -> bool {
        self.tracks()
            .any(|track| !track.is_percussion() && track.transposition() != 0)
    }

    /// Whether the transposition is applied when the song plays. It is switched on with
    /// [`Self::set_transpose_active`]; it is a listening aid (A/B) and not part of the file.
    pub fn transpose_active(&self) -> bool {
        self.transpose_active
    }

    /// Switches the transposition on or off without changing it: off, the song sounds as
    /// written; on again, it sounds transposed. Not part of the song file.
    pub fn set_transpose_active(&mut self, active: bool) -> Result<Change, ModelError> {
        if active == self.transpose_active {
            return Err(ModelError::Invalid(format!(
                "the transposition is already {}",
                if active { "on" } else { "off" }
            )));
        }
        let previous = std::mem::replace(&mut self.transpose_active, active);
        Ok(Change {
            kind: ChangeKind::TransposeActive { previous },
        })
    }

    /// Whether [`Self::transpose_by`] would change anything: some track that is not a drum
    /// kit still has room left in the direction of `semitones`.
    pub fn can_transpose(&self, semitones: i32) -> bool {
        self.tracks().any(|track| transposable(&track, semitones))
    }

    /// Transposes what every track sounds like by `semitones` (1 to [`MAX_TRANSPOSE`] up or
    /// down), keeping each track within an octave of its written pitch; when that leaves no
    /// room, the edit fails and changes nothing. Drum kits have no pitch and stay as they
    /// are. Its [`Change`] puts every track's transposition back on undo.
    pub fn transpose_by(&mut self, semitones: i32) -> Result<Change, ModelError> {
        check_step(semitones)?;
        if !self.can_transpose(semitones) {
            return Err(no_room(semitones));
        }
        let previous_active = self.transpose_active;
        self.transpose_active = true;
        self.edit_track_settings(|inner| {
            let mut previous = Vec::new();
            for (index, track) in inner.tracks.iter_mut().enumerate() {
                let written = stored(track);
                let total = clamp_step(written, semitones);
                if total == written || track.percussion_track {
                    continue;
                }
                previous.push((TrackIndex::new(index), written));
                track.transpose_sound = total;
            }
            Ok(Change {
                kind: ChangeKind::SongTranspose {
                    previous,
                    previous_active,
                },
            })
        })
    }

    /// Whether [`Self::transpose_track_by`] would change anything.
    pub fn can_transpose_track(&self, at: TrackIndex, semitones: i32) -> bool {
        self.track(at)
            .is_some_and(|track| transposable(&track, semitones))
    }

    /// Transposes what one track sounds like, like [`Self::transpose_by`].
    pub fn transpose_track_by(
        &mut self,
        at: TrackIndex,
        semitones: i32,
    ) -> Result<Change, ModelError> {
        check_step(semitones)?;
        if !self.can_transpose_track(at, semitones) {
            return Err(no_room(semitones));
        }
        let previous_active = self.transpose_active;
        self.transpose_active = true;
        self.edit_track_settings(|inner| {
            let track = inner
                .tracks
                .get_mut(at.get())
                .ok_or_else(|| ModelError::Invalid(format!("{at}: the song has no such track")))?;
            let before = stored(track);
            let total = clamp_step(before, semitones);
            track.transpose_sound = total;
            Ok(Change {
                kind: ChangeKind::SongTranspose {
                    previous: vec![(at, before)],
                    previous_active,
                },
            })
        })
    }

    /// Sets what `at` sounds like relative to what is written (for loading a song whose
    /// app keeps the setting); a value outside [`MAX_TRANSPOSE`] or a drum kit is refused.
    /// It switches the transposition on, so the song plays as it was saved.
    pub fn transpose_track_to(
        &mut self,
        at: TrackIndex,
        semitones: i32,
    ) -> Result<Change, ModelError> {
        if semitones == 0 {
            return Err(ModelError::Invalid("no transposition".to_owned()));
        }
        if !(-MAX_TRANSPOSE..=MAX_TRANSPOSE).contains(&semitones) {
            return Err(ModelError::Invalid(format!(
                "transposing by {semitones} semitones (1 to {MAX_TRANSPOSE} up or down)"
            )));
        }
        let previous_active = self.transpose_active;
        let change = self.edit_track_settings(|inner| {
            let track = inner
                .tracks
                .get_mut(at.get())
                .ok_or_else(|| ModelError::Invalid(format!("{at}: the song has no such track")))?;
            if track.percussion_track {
                return Err(ModelError::Invalid(format!("{at}: a drum kit")));
            }
            let before = stored(track);
            track.transpose_sound = semitones;
            Ok(Change {
                kind: ChangeKind::SongTranspose {
                    previous: vec![(at, before)],
                    previous_active,
                },
            })
        })?;
        self.transpose_active = true;
        Ok(change)
    }

    /// Whether [`Self::transpose_to`] would change anything.
    pub fn can_transpose_to(&self, semitones: i32) -> bool {
        (-MAX_TRANSPOSE..=MAX_TRANSPOSE).contains(&semitones)
            && self
                .tracks()
                .any(|track| !track.is_percussion() && track.transposition() != semitones)
    }

    /// Sets what every track sounds like relative to what is written (the number typed in
    /// the toolbar): a whole-song transposition like [`Self::transpose_by`], but absolute.
    pub fn transpose_to(&mut self, semitones: i32) -> Result<Change, ModelError> {
        if !(-MAX_TRANSPOSE..=MAX_TRANSPOSE).contains(&semitones) {
            return Err(ModelError::Invalid(format!(
                "transposing by {semitones} semitones (1 to {MAX_TRANSPOSE} up or down)"
            )));
        }
        if !self.can_transpose_to(semitones) {
            return Err(ModelError::Invalid(
                "the song is already transposed that far".to_owned(),
            ));
        }
        let previous_active = self.transpose_active;
        self.transpose_active = semitones != 0;
        self.edit_track_settings(|inner| {
            let mut previous = Vec::new();
            for (index, track) in inner.tracks.iter_mut().enumerate() {
                if track.percussion_track {
                    continue;
                }
                let before = stored(track);
                if before == semitones {
                    continue;
                }
                previous.push((TrackIndex::new(index), before));
                track.transpose_sound = semitones;
            }
            Ok(Change {
                kind: ChangeKind::SongTranspose {
                    previous,
                    previous_active,
                },
            })
        })
    }

    /// Whether [`Self::transpose_notes`] would move any note.
    pub fn can_transpose_notes(&self, scope: Option<TrackIndex>, semitones: i32) -> bool {
        if semitones == 0 || !(-MAX_TRANSPOSE..=MAX_TRANSPOSE).contains(&semitones) {
            return false;
        }
        match scope {
            Some(at) => self
                .track(at)
                .is_some_and(|track| track.has_movable_notes()),
            None => self.tracks().any(|track| track.has_movable_notes()),
        }
    }

    /// Moves the notes of `scope` (the whole song, or one track) `semitones` higher or
    /// lower and re-fingers them onto the track's strings, so the tablature shows the new
    /// pitches. Drum kits stay as they are; a note that would leave the strings (below the
    /// lowest open string, or above the highest fret) makes the edit fail unchanged.
    pub fn transpose_notes(
        &mut self,
        scope: Option<TrackIndex>,
        semitones: i32,
    ) -> Result<Change, ModelError> {
        check_step(semitones)?;
        if let Some(at) = scope
            && at.get() >= self.track_count()
        {
            return Err(ModelError::Invalid(format!(
                "{at}: the song has no such track"
            )));
        }
        if !self.can_transpose_notes(scope, semitones) {
            return Err(ModelError::Invalid("there are no notes to move".to_owned()));
        }
        let tracks = self.tracks().enumerate();
        let beats: Vec<BeatPosition> = tracks
            .map(|(index, track)| (TrackIndex::new(index), track))
            .filter(|(at, track)| scope.is_none_or(|own| own == *at) && !track.is_percussion())
            .flat_map(|(at, track)| self.beats_of(at, track.staff_count()))
            .collect();
        self.move_notes_of(&beats, TransposeBy::Semitones(semitones))
    }

    /// Whether [`Self::transpose_tunings`] would transpose anything: a string instrument
    /// whose tuning still has room in the direction of `semitones`, a track whose notes
    /// would move, or a key signature that would change.
    pub fn can_transpose_tunings(&self, scope: Option<TrackIndex>, semitones: i32) -> bool {
        if check_step(semitones).is_err() {
            return false;
        }
        if let Some(at) = scope
            && at.get() >= self.track_count()
        {
            return false;
        }
        let mut candidate = self.clone();
        candidate
            .transpose_tunings_in_place(scope, semitones)
            .is_ok_and(|changes| !changes.is_empty())
    }

    /// Changes every instrument's open strings by `semitones` (the whole song, or one
    /// track): a guitar goes from E standard to Eb standard, say, and the same frets keep
    /// sounding the same melody, an interval lower or higher. The fret numbers and the
    /// tablature do not change. Tracks with no real tuning (voice, piano, synth) have their
    /// notes moved instead, and drum kits are left alone. For the whole song the key
    /// signatures move with it, so the notation is written in the new key.
    ///
    /// Any listening transposition (the toolbar's tuning fork) is switched off for the
    /// tracks this touches: the real change replaces it. One undoable edit.
    pub fn transpose_tunings(
        &mut self,
        scope: Option<TrackIndex>,
        semitones: i32,
    ) -> Result<Change, ModelError> {
        check_step(semitones)?;
        if let Some(at) = scope
            && at.get() >= self.track_count()
        {
            return Err(ModelError::Invalid(format!(
                "{at}: the song has no such track"
            )));
        }
        // The whole edit runs on a copy, so a tuning that would leave MIDI's range leaves
        // the song untouched.
        let mut candidate = self.clone();
        let changes = candidate.transpose_tunings_in_place(scope, semitones)?;
        if changes.is_empty() {
            return Err(ModelError::Invalid(
                "there is nothing to transpose here".to_owned(),
            ));
        }
        *self = candidate;
        Ok(Change::batch(changes))
    }

    /// [`Self::transpose_tunings`] on this song, returning the changes for undo; a failed
    /// edit may leave `self` partly changed, so callers work on a copy.
    fn transpose_tunings_in_place(
        &mut self,
        scope: Option<TrackIndex>,
        semitones: i32,
    ) -> Result<Vec<Change>, ModelError> {
        let indices: Vec<usize> = match scope {
            Some(at) => vec![at.get()],
            None => (0..self.track_count()).collect(),
        };
        // Decide first whether the edit can work, then apply it.
        let mut retune: Vec<(TrackIndex, Vec<(StringNumber, Pitch)>)> = Vec::new();
        let mut move_notes: Vec<TrackIndex> = Vec::new();
        for index in indices {
            let at = TrackIndex::new(index);
            let Some(track) = self.track(at) else {
                continue;
            };
            if track.is_percussion() {
                continue;
            }
            if track.instrument_kind() == InstrumentKind::Strings
                && let Some(strings) = track.tuning()?
            {
                let mut shifted = Vec::with_capacity(strings.len());
                for tuning in strings {
                    let new = i32::from(tuning.pitch.get()).saturating_add(semitones);
                    let pitch = u8::try_from(new)
                        .ok()
                        .and_then(|new| Pitch::new(new).ok())
                        .ok_or_else(|| {
                            ModelError::Invalid(format!(
                                "{at}: {} is at {new}, outside MIDI's range",
                                tuning.string
                            ))
                        })?;
                    shifted.push((tuning.string, pitch));
                }
                // Every written note must still sit within MIDI's range when it sounds.
                for note in track
                    .measures()
                    .flat_map(|measure| measure.voices())
                    .flat_map(|voice| voice.beats())
                    .flat_map(|beat| beat.notes())
                {
                    if note.kind() == NoteKind::Dead {
                        continue;
                    }
                    // A note on a string the staff does not have (a file issue) has no pitch
                    // to check; the retune leaves it as it is.
                    let Ok(written) = track.written_pitch(&note) else {
                        continue;
                    };
                    let sounding = i32::from(written.get()).saturating_add(semitones);
                    if !(0..=127).contains(&sounding) {
                        return Err(ModelError::Invalid(format!(
                            "{at}: a note would leave MIDI's range when transposed"
                        )));
                    }
                }
                retune.push((at, shifted));
            } else if track.instrument_kind() != InstrumentKind::Strings
                && self.can_transpose_notes(Some(at), semitones)
            {
                move_notes.push(at);
            }
        }
        if retune.is_empty() && move_notes.is_empty() {
            return Err(ModelError::Invalid(
                "there is nothing to transpose here".to_owned(),
            ));
        }
        let mut changes = Vec::new();
        for (at, strings) in &retune {
            for &(string, pitch) in strings {
                changes.push(self.set_track_string_pitch(*at, string, pitch)?);
            }
        }
        for at in &move_notes {
            changes.push(self.transpose_notes(Some(*at), semitones)?);
        }
        // The whole song's key signatures move too, so the notation stays spelled in the
        // key it sounds in. One track alone cannot move a song-wide signature.
        if scope.is_none() {
            // The change points first, from the keys as they are now: a signature this
            // edit already moved must not be moved again when its measure is reached.
            let mut points = Vec::new();
            let mut previous: Option<(i8, bool)> = None;
            for index in 0..self.measure_count() {
                let Some(signature) = self.key_signature(MeasureIndex::new(index)) else {
                    continue;
                };
                let current = (signature.key, signature.minor);
                if previous == Some(current) {
                    continue;
                }
                previous = Some(current);
                points.push((index, signature.key, signature.minor));
            }
            for (index, key, minor) in points {
                let transposed = transpose_key(key, minor, semitones);
                if transposed != (key, minor) {
                    let (key, minor) = transposed;
                    changes.push(self.set_key_signature(MeasureIndex::new(index), key, minor)?);
                }
            }
        }
        // The fork's listening offset would be added to the real change: fold it away.
        let mut previous = Vec::new();
        for at in retune
            .iter()
            .map(|(at, _)| *at)
            .chain(move_notes.iter().copied())
        {
            if let Some(track) = self.track(at) {
                let offset = track.transposition();
                if offset != 0 {
                    previous.push((at, offset));
                }
            }
        }
        if !previous.is_empty() || self.transpose_active {
            let previous_active = self.transpose_active;
            let values = previous.clone();
            changes.push(self.edit_track_settings(|inner| {
                for &(at, _) in &values {
                    if let Some(track) = inner.tracks.get_mut(at.get()) {
                        track.transpose_sound = 0;
                    }
                }
                Ok(Change {
                    kind: ChangeKind::SongTranspose {
                        previous: values.clone(),
                        previous_active,
                    },
                })
            })?);
            // With nothing transposed any more the A/B switch has nothing to switch.
            if self.tracks().all(|track| track.transposition() == 0) {
                self.transpose_active = false;
            }
        }
        Ok(changes)
    }
}

impl TrackView<'_> {
    /// Whether this track has notes that [`Song::transpose_notes`] would move: it is not a
    /// drum kit and some note sits on one of its strings.
    pub(crate) fn has_movable_notes(&self) -> bool {
        if self.is_percussion() {
            return false;
        }
        let strings = self.string_count();
        self.measures().any(|measure| {
            measure.voices().any(|voice| {
                voice.beats().any(|beat| {
                    beat.notes().any(|note| {
                        let on_string = note
                            .string()
                            .is_ok_and(|string| usize::from(string.get()) <= strings);
                        on_string && note.kind() != NoteKind::Dead
                    })
                })
            })
        })
    }
}

/// A step that can be excluded or included in a transposition: 1 to 12 semitones either way.
fn check_step(semitones: i32) -> Result<(), ModelError> {
    if semitones == 0 || !(-MAX_TRANSPOSE..=MAX_TRANSPOSE).contains(&semitones) {
        return Err(ModelError::Invalid(format!(
            "transposing by {semitones} semitones (1 to {MAX_TRANSPOSE} up or down)"
        )));
    }
    Ok(())
}

/// Why nothing could be transposed any further in the direction of `semitones`.
fn no_room(semitones: i32) -> ModelError {
    let direction = if semitones > 0 { "up" } else { "down" };
    ModelError::Invalid(format!(
        "the song is already transposed {direction} as far as it goes ({MAX_TRANSPOSE} \
         semitones)"
    ))
}

/// Whether `track` can be transposed by `semitones` (a drum kit never can).
fn transposable(track: &TrackView<'_>, semitones: i32) -> bool {
    if track.is_percussion() || semitones == 0 {
        return false;
    }
    clamp_step(track.transposition(), semitones) != track.transposition()
}

/// `written` moved by `semitones`, kept within [`MAX_TRANSPOSE`]. A file may store more:
/// such a track only moves back towards that range, never further out.
fn clamp_step(written: i32, semitones: i32) -> i32 {
    written
        .saturating_add(semitones)
        .clamp(written.min(-MAX_TRANSPOSE), written.max(MAX_TRANSPOSE))
}

/// The tonic's pitch class of each key signature, from -7 to 7 accidentals.
const MAJOR_TONIC: [u8; 15] = [11, 6, 1, 8, 3, 10, 5, 0, 7, 2, 9, 4, 11, 6, 1];
const MINOR_TONIC: [u8; 15] = [8, 3, 10, 5, 0, 7, 2, 9, 4, 11, 6, 1, 8, 3, 10];

/// The accidentals a key on each pitch class is written with, choosing the spelling with
/// the fewest accidentals (-7 to 7).
const MAJOR_KEY: [i8; 12] = [0, -5, 2, -3, 4, -1, -6, 1, -4, 3, -2, 5];
const MINOR_KEY: [i8; 12] = [-3, 4, -1, -6, 1, -4, 3, -2, 5, 0, -5, 2];

/// The key `semitones` higher or lower (E major down one is Eb major, E minor down one is
/// Eb minor), keeping the mode and choosing a spelling within seven accidentals.
pub(super) fn transpose_key(key: i8, minor: bool, semitones: i32) -> (i8, bool) {
    let tonics = if minor { MINOR_TONIC } else { MAJOR_TONIC };
    let Some(&tonic) = usize::try_from(key.saturating_add(7))
        .ok()
        .and_then(|index| tonics.get(index))
    else {
        return (key, minor);
    };
    let pitch = (i32::from(tonic).saturating_add(semitones)).rem_euclid(12);
    let keys = if minor { MINOR_KEY } else { MAJOR_KEY };
    let Some(&transposed) = usize::try_from(pitch)
        .ok()
        .and_then(|index| keys.get(index))
    else {
        return (key, minor);
    };
    (transposed, minor)
}

/// The transposition a track stores, as playback reads it ([`TrackView::transposition`]),
/// so undo puts back exactly what was there.
fn stored(track: &gscore_gp::Track) -> i32 {
    track.transpose_sound.clamp(
        -crate::views::MAX_TRACK_TRANSPOSE,
        crate::views::MAX_TRACK_TRANSPOSE,
    )
}

/// Where a moved note goes: its string and fret, and whether a natural harmonic becomes
/// an artificial one (touched `node` frets above the new fret).
#[derive(Clone, Copy)]
struct Placement {
    string: i8,
    open: i8,
    fret: i32,
    artificial_node: Option<i8>,
}

/// The strings of a staff the notes are placed on.
pub(super) struct Neck<'a> {
    /// The strings by their number, with their open pitch.
    pub strings: &'a [(i8, i8)],
    pub capo: i32,
    /// The highest fret a note may move to.
    pub last: i32,
    /// Notes find another string; on a keyboard's or a voice's stand-in strings only the
    /// fret moves.
    pub fingerings: bool,
}

/// How a beat's notes move.
pub(super) struct NoteMove<'a> {
    /// The strings whose notes move, each with the string its note should be on after it if
    /// it can; `None`: every note, on its own string if it can.
    pub going: Option<&'a BTreeMap<i8, i8>>,
    /// How many semitones this note moves at the given pitch.
    pub by: &'a dyn Fn(&GpNote, i32) -> i32,
}

/// The notes of one beat moved, or `None` when none of them moves (drum sounds, dead notes,
/// notes on a string the staff does not have stay as they are). The notes are fingered
/// together, so no two of them end up on the same string. The error says why they cannot be
/// moved.
pub(super) fn move_beat(
    notes: &[GpNote],
    neck: &Neck<'_>,
    how: &NoteMove<'_>,
) -> Result<Option<Vec<GpNote>>, String> {
    let movable = |note: &GpNote| {
        note.kind != gscore_gp::NoteType::Dead
            && !(note.value < 0 && neck.fingerings)
            && open_pitch(neck.strings, note.string).is_some()
            && how
                .going
                .is_none_or(|going| going.contains_key(&note.string))
    };
    // The pitch of a fret on the note's string, and how far that moves.
    let step_at = |note: &GpNote, fret: i32| {
        let open = open_pitch(neck.strings, note.string).map_or(0, i32::from);
        (how.by)(note, open.saturating_add(neck.capo).saturating_add(fret))
    };
    let step = |note: &GpNote| step_at(note, sounding_fret(note));
    let Some(first) = notes.iter().find(|note| movable(note)) else {
        return Ok(None);
    };
    let first_step = step(first);
    let mut moved = notes.to_vec();
    if !neck.fingerings {
        // A keyboard's or a voice's stand-in strings: the fret moves with the pitch.
        for note in moved.iter_mut().filter(|note| movable(note)) {
            let fret = i32::from(note.value).saturating_add(step(note));
            note.value =
                i16::try_from(fret).map_err(|_| format!("the fret {fret} is out of range"))?;
            forget_spelling(note);
        }
        return Ok(Some(moved));
    }
    // The strings of the notes that stay are taken; each moving note gets the places that
    // can hold its new pitch, best first, and the first set of distinct strings wins.
    let mut taken: Vec<i8> = notes
        .iter()
        .filter(|note| !movable(note))
        .map(|note| note.string)
        .collect();
    let wanted = |note: &GpNote| {
        let going = how.going.and_then(|going| going.get(&note.string));
        going.copied().unwrap_or(note.string)
    };
    let mut options = Vec::new();
    for (index, note) in notes.iter().enumerate().filter(|(_, note)| movable(note)) {
        let semitones = step(note);
        let places = placements(note, neck, semitones, wanted(note));
        if places.is_empty() {
            return Err(format!(
                "string {}, fret {} cannot go {} semitones {}: it would leave the strings",
                note.string,
                note.value,
                semitones.abs(),
                if semitones > 0 { "up" } else { "down" }
            ));
        }
        options.push((index, places));
    }
    // Notes that can stay on their own string claim it first; the others move around them.
    options.sort_by_key(|(index, places)| {
        let own = notes.get(*index).map(wanted);
        places.first().map(|place| Some(place.string)) != Some(own)
    });
    let mut chosen = Vec::with_capacity(options.len());
    let mut budget = MAX_FINGERING_STEPS;
    if !assign(&options, &mut taken, &mut chosen, &mut budget) {
        return Err(format!(
            "its notes cannot all go {} semitones {} on separate strings",
            first_step.abs(),
            if first_step > 0 { "up" } else { "down" }
        ));
    }
    for (&(index, _), place) in options.iter().zip(chosen) {
        let (Some(note), Some(old)) = (moved.get_mut(index), notes.get(index)) else {
            continue;
        };
        let Some(old_open) = open_pitch(neck.strings, old.string) else {
            continue;
        };
        note.string = place.string;
        note.value = i16::try_from(place.fret).unwrap_or(note.value);
        forget_spelling(note);
        if let (Some(node), Some(harmonic)) = (place.artificial_node, &mut note.effect.harmonic) {
            harmonic.kind = gscore_gp::HarmonicType::Artificial;
            harmonic.fret = Some(node);
        }
        // A grace note and a trill's other note are played on the main note's string: their
        // pitch moves by its own step, their fret by that less the step between the two
        // open strings.
        let strings = i32::from(place.open).saturating_sub(i32::from(old_open));
        let beside = |fret: i8, what: &str| {
            let there = i32::from(fret)
                .saturating_add(step_at(old, fret.into()))
                .saturating_sub(strings);
            i8::try_from(there)
                .ok()
                .filter(|there| *there >= 0)
                .ok_or_else(|| format!("the {what}'s fret {there} would leave the strings"))
        };
        if let Some(grace) = &mut note.effect.grace {
            grace.fret = beside(grace.fret, "grace note")?;
        }
        if let Some(trill) = &mut note.effect.trill
            && trill.fret >= 0
        {
            trill.fret = beside(trill.fret, "trill")?;
        }
    }
    Ok(Some(moved))
}

/// The fret a note sounds as: a natural harmonic sounds its node's interval over the open
/// string.
fn sounding_fret(note: &GpNote) -> i32 {
    natural_node(note)
        .and_then(crate::playback::harmonic_interval)
        .map_or(i32::from(note.value), i32::from)
}

/// The fret a natural harmonic is touched at.
fn natural_node(note: &GpNote) -> Option<u8> {
    let harmonic = note.effect.harmonic.as_ref()?;
    (harmonic.kind == gscore_gp::HarmonicType::Natural)
        .then(|| u8::try_from(note.value).ok())
        .flatten()
        .filter(|&node| crate::playback::harmonic_interval(node).is_some())
}

/// Another pitch: the spelling was the old one's.
fn forget_spelling(note: &mut GpNote) {
    note.gpif_pitch = None;
    note.swap_accidentals = false;
}

/// Gives every note of `options` one of its places on a string not yet `taken`, the
/// earliest possible for the first note, then the next; `false` when there is no way
/// (or the search takes more than `budget` steps).
fn assign(
    options: &[(usize, Vec<Placement>)],
    taken: &mut Vec<i8>,
    chosen: &mut Vec<Placement>,
    budget: &mut usize,
) -> bool {
    let Some(((_, places), rest)) = options.split_first() else {
        return true;
    };
    for place in places {
        if taken.contains(&place.string) {
            continue;
        }
        let Some(left) = budget.checked_sub(1) else {
            return false;
        };
        *budget = left;
        taken.push(place.string);
        chosen.push(*place);
        if assign(rest, taken, chosen, budget) {
            return true;
        }
        let _ = taken.pop();
        let _ = chosen.pop();
    }
    false
}

/// Where `note` moved by `semitones` can be played, best first: the string `wanted`, then the
/// closest (ties to the higher string, then the lower fret). A natural harmonic sounds
/// over its open string, so it keeps its node on a string whose open note is the moved
/// one; elsewhere it becomes an artificial harmonic with the same node above the fret.
fn placements(note: &GpNote, neck: &Neck<'_>, semitones: i32, wanted: i8) -> Vec<Placement> {
    let &Neck {
        strings,
        capo,
        last,
        ..
    } = neck;
    // A note beyond the neck in the file is not worse there.
    let last = last.max(note.value.into());
    let Some(open) = open_pitch(strings, note.string) else {
        return Vec::new();
    };
    let natural_node = natural_node(note);
    // The pitch to play: the open string (with capo) plus the fret, or for a natural
    // harmonic the open string alone, its node coming on top.
    let fretted = natural_node.map_or(i32::from(note.value), |_| 0);
    let target = i32::from(open)
        .saturating_add(capo)
        .saturating_add(fretted)
        .saturating_add(semitones);
    let mut places: Vec<(u8, i32, i8, Placement)> = Vec::new();
    for &(number, string_open) in strings.iter().filter(|&&(number, _)| number >= 1) {
        let fret = target
            .saturating_sub(i32::from(string_open))
            .saturating_sub(capo);
        if !(0..=last).contains(&fret) {
            continue;
        }
        let distance = number.abs_diff(wanted);
        let place = |fret, artificial_node| Placement {
            string: number,
            open: string_open,
            fret,
            artificial_node,
        };
        match natural_node {
            None => places.push((distance, fret, number, place(fret, None))),
            Some(node) if fret == 0 => {
                places.push((distance, -1, number, place(i32::from(node), None)));
            }
            Some(node) => {
                let Ok(offset) = i8::try_from(node) else {
                    continue;
                };
                if fret.saturating_add(i32::from(node)) <= last {
                    // After every natural place: an artificial harmonic is harder to play.
                    let rank = distance.saturating_add(u8::MAX / 2);
                    places.push((rank, fret, number, place(fret, Some(offset))));
                }
            }
        }
    }
    places.sort_by_key(|&(distance, fret, number, _)| (distance, fret, number));
    places.into_iter().map(|(_, _, _, place)| place).collect()
}

/// The open pitch of `string` (1-based) among `strings`, if the staff has it.
fn open_pitch(strings: &[(i8, i8)], string: i8) -> Option<i8> {
    strings
        .iter()
        .find(|(number, _)| *number == string)
        .map(|&(_, pitch)| pitch)
}

#[cfg(test)]
mod key_tests {
    use super::transpose_key;

    #[test]
    fn a_key_moves_by_the_interval_and_keeps_its_mode() {
        assert_eq!(
            transpose_key(4, false, -1),
            (-3, false),
            "E major to Eb major"
        );
        assert_eq!(
            transpose_key(1, true, -1),
            (-6, true),
            "E minor to Eb minor"
        );
        assert_eq!(transpose_key(0, false, 2), (2, false), "C major to D major");
        assert_eq!(transpose_key(5, false, 1), (0, false), "B major to C major");
        assert_eq!(
            transpose_key(6, false, -6),
            (0, false),
            "F# major to C major"
        );
        assert_eq!(transpose_key(0, true, 3), (-3, true), "A minor to C minor");
        assert_eq!(
            transpose_key(4, false, 12),
            (4, false),
            "an octave changes nothing"
        );
        assert_eq!(
            transpose_key(-7, false, 7),
            (-6, false),
            "Cb major up a fifth is Gb major"
        );
    }
}
