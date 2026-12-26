//! Beat edits: length, insertion and removal.

use gscore_gp::{Beat as GpBeat, BeatStatus, Measure as GpMeasure, Voice as GpVoice};

use super::{Change, ChangeKind, beat_in, voice_in};
use crate::duration::NoteValue;
use crate::error::ModelError;
use crate::position::BeatPosition;
use crate::song::Song;

/// Sets the length of an existing beat.
pub(super) fn set_duration(
    song: &mut Song,
    at: BeatPosition,
    length: NoteValue,
) -> Result<Change, ModelError> {
    song.edit_measure_at(at, |measure| {
        let beat = beat_in(measure, at)?;
        if beat.status == BeatStatus::Empty {
            // Guitar Pro stores placeholders in unused voices and the writer drops them; a
            // length change would disappear on save.
            return Err(ModelError::Invalid(format!(
                "{at}: cannot set the length of a placeholder beat"
            )));
        }
        let previous = beat.duration.clone();
        beat.duration = length.to_gp();
        Ok(Change {
            kind: ChangeKind::DurationSet { at, previous },
        })
    })
}

/// Inserts a rest beat before `at.beat`.
pub(super) fn insert(
    song: &mut Song,
    at: BeatPosition,
    length: NoteValue,
) -> Result<Change, ModelError> {
    song.edit_measure_at(at, |measure| {
        let (voice, created_voice) = voice_in_or_create(measure, at)?;
        let index = at.beat.get();
        if index > voice.beats.len() {
            return Err(ModelError::Invalid(format!(
                "{at}: the voice has {} beat(s)",
                voice.beats.len()
            )));
        }
        // A beat put inside a crescendo or decrescendo belongs to it: the hairpin goes on.
        let hairpin_of = |beat: Option<&GpBeat>| beat.and_then(|beat| beat.kept.hairpin.clone());
        let before = hairpin_of(index.checked_sub(1).and_then(|i| voice.beats.get(i)));
        let after = hairpin_of(voice.beats.get(index));
        let mut beat = GpBeat {
            duration: length.to_gp(),
            status: BeatStatus::Rest,
            ..GpBeat::default()
        };
        beat.kept.hairpin = before.filter(|before| Some(before) == after.as_ref());
        voice.beats.insert(index, beat);
        Ok(Change {
            kind: ChangeKind::BeatInserted {
                at,
                created_voice,
                count: 1,
                retained: 0,
            },
        })
    })
}

/// Removes the beat at `at.beat`.
pub(super) fn delete(song: &mut Song, at: BeatPosition) -> Result<Change, ModelError> {
    song.edit_measure_at(at, |measure| {
        let voice = voice_in(measure, at)?;
        let index = at.beat.get();
        if index >= voice.beats.len() {
            return Err(ModelError::Invalid(format!(
                "{at}: the voice has {} beat(s)",
                voice.beats.len()
            )));
        }
        let beat = voice.beats.remove(index);
        Ok(Change {
            kind: ChangeKind::BeatRemoved {
                at,
                beat: Box::new(beat),
            },
        })
    })
}

/// The voice at `at`, creating voice 1 of a measure that has no voices (GP7 empty bars
/// import that way), so a beat can be inserted into it. Also returns whether it created the
/// voice, so undo can remove it again.
/// Most voices a measure gets from editing (Guitar Pro 7 has four; GP3-5 keep two).
pub(super) const MAX_VOICES: usize = 4;

pub(super) fn voice_in_or_create(
    measure: &mut GpMeasure,
    at: BeatPosition,
) -> Result<(&mut GpVoice, Option<usize>), ModelError> {
    // A voice the measure does not have yet (up to the 4th, as Guitar Pro 7 has) is
    // created at its first beat, with empty voices before it if needed. The first created
    // index is returned, so undo can remove them all again.
    let index = at.voice.get();
    let first = measure.voices.len();
    let created = index >= first && at.beat.get() == 0 && index < MAX_VOICES;
    if created {
        measure
            .voices
            .resize_with(index.saturating_add(1), GpVoice::default);
    }
    voice_in(measure, at).map(|voice| (voice, created.then_some(first)))
}
