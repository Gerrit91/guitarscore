//! Note edits on one string of one beat.

use gscore_gp::{Beat as GpBeat, BeatStatus, Measure as GpMeasure, Note as GpNote, NoteType};

use super::{Change, ChangeKind, beat_in};
use crate::error::ModelError;
use crate::position::{BeatPosition, Fret, StringNumber};
use crate::song::Song;

/// Adds or replaces a normal note on `string`.
pub(super) fn set(
    song: &mut Song,
    at: BeatPosition,
    string: StringNumber,
    fret: Fret,
) -> Result<Change, ModelError> {
    let tracks = song.track_count();
    let string_count = song
        .staff(at.track, at.staff)
        .ok_or_else(|| ModelError::Invalid(format!("{at}: the song has {tracks} track(s)")))?
        .string_count();
    if usize::from(string.get()) > string_count {
        return Err(ModelError::Invalid(format!(
            "{at}: {string}, but the track has {string_count} string(s)"
        )));
    }
    let gp_string = i8::try_from(string.get())
        .map_err(|_| ModelError::Invalid(format!("{at}: {string} is out of range")))?;
    // A new note is as loud as the music around it: the dynamic in effect there.
    let velocity = song.dynamic_at(at).raw_velocity();
    song.edit_measure_at(at, |measure| {
        let beat = beat_in(measure, at)?;
        let previous_status = beat.status.clone();
        let previous = replace_or_add(beat, gp_string, fret, velocity).map(Box::new);
        beat.status = BeatStatus::Normal;
        Ok(Change {
            kind: ChangeKind::NoteSet {
                at,
                string,
                previous,
                previous_status,
            },
        })
    })
}

/// Puts `note` on `string`, in place of the note there.
pub(super) fn put(
    measure: &mut GpMeasure,
    at: BeatPosition,
    string: StringNumber,
    note: Option<GpNote>,
) -> Result<Change, ModelError> {
    let beat = beat_in(measure, at)?;
    let gp_string = i8::try_from(string.get()).unwrap_or(i8::MAX);
    let previous = find(beat, gp_string).and_then(|index| beat.notes.get(index).cloned());
    let previous_status = beat.status.clone();
    restore(measure, at, string, note.as_ref())?;
    beat_in(measure, at)?.status = BeatStatus::Normal;
    Ok(Change {
        kind: ChangeKind::NoteSet {
            at,
            string,
            previous: previous.map(Box::new),
            previous_status,
        },
    })
}

/// Removes the note on `string`.
pub(super) fn clear(
    song: &mut Song,
    at: BeatPosition,
    string: StringNumber,
) -> Result<Change, ModelError> {
    let gp_string = i8::try_from(string.get())
        .map_err(|_| ModelError::Invalid(format!("{at}: {string} is out of range")))?;
    song.edit_measure_at(at, |measure| {
        let beat = beat_in(measure, at)?;
        let index = find(beat, gp_string)
            .ok_or_else(|| ModelError::Invalid(format!("{at}: no note on {string}")))?;
        let previous_status = beat.status.clone();
        let note = beat.notes.remove(index);
        // Guitar Pro has no "normal beat without notes": it writes such a beat as a rest.
        if beat.notes.is_empty() && beat.status == BeatStatus::Normal {
            beat.status = BeatStatus::Rest;
        }
        Ok(Change {
            kind: ChangeKind::NoteCleared {
                at,
                index,
                note: Box::new(note),
                previous_status,
            },
        })
    })
}

/// Reverts a note edit: replaces the note on `string`, adds `note` if there was none, or
/// removes the note when `note` is `None`.
pub(super) fn restore(
    measure: &mut GpMeasure,
    at: BeatPosition,
    string: StringNumber,
    note: Option<&GpNote>,
) -> Result<(), ModelError> {
    let gp_string = i8::try_from(string.get())
        .map_err(|_| ModelError::Invalid(format!("{at}: {string} is out of range")))?;
    let beat = beat_in(measure, at)?;
    match note {
        Some(note) => {
            if let Some(index) = find(beat, gp_string)
                && let Some(slot) = beat.notes.get_mut(index)
            {
                *slot = note.clone();
                return Ok(());
            }
            beat.notes.push(note.clone());
            Ok(())
        }
        None => {
            let index = find(beat, gp_string)
                .ok_or_else(|| ModelError::Invalid(format!("{at}: no note on {string}")))?;
            beat.notes.remove(index);
            Ok(())
        }
    }
}

/// Replaces the note on `gp_string`, or adds a normal note played at `velocity`; returns
/// the previous note. A replaced note keeps its own velocity and effects; an added one is
/// tremolo picked with the rest of its beat, as Guitar Pro 7 has it for the whole beat.
fn replace_or_add(beat: &mut GpBeat, gp_string: i8, fret: Fret, velocity: i16) -> Option<GpNote> {
    let value = i16::from(fret.get());
    match find(beat, gp_string).and_then(|index| beat.notes.get_mut(index)) {
        Some(note) => {
            let previous = note.clone();
            note.value = value;
            note.kind = NoteType::Normal;
            Some(previous)
        }
        None => {
            let mut note = GpNote {
                string: gp_string,
                value,
                kind: NoteType::Normal,
                velocity,
                ..GpNote::default()
            };
            note.effect.tremolo_picking = beat
                .notes
                .iter()
                .find_map(|note| note.effect.tremolo_picking.clone());
            beat.notes.push(note);
            None
        }
    }
}

/// Index of the note on `gp_string`.
fn find(beat: &GpBeat, gp_string: i8) -> Option<usize> {
    beat.notes.iter().position(|note| note.string == gp_string)
}
