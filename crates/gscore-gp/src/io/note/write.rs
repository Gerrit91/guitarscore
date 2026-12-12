//! Guitar Pro reading and writing: note write.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use super::*;
use crate::io::*;

pub(super) fn write_notes(
    song: &Song,
    data: &mut Vec<u8>,
    beat: &Beat,
    strings: &[(i8, i8)],
    version: &(u8, u8, u8),
) -> GpResult<()> {
    let mut string_flags: u8 = 0;
    for note in &beat.notes {
        // GuitarScore fix: strings beyond 7 (an 8-string guitar from GP7) overflowed
        // the shift; the binary formats cannot store them.
        string_flags |= string_bit(note.string).ok_or(GpError::InvalidValue {
            context: "string number (GP3-5 store strings 1 to 7)",
            value: i64::from(note.string),
        })?;
    }
    write_byte(data, string_flags);
    let mut notes = beat.notes.clone();
    notes.sort_by_key(|k| k.string);
    for note in &notes {
        if version.0 == 3 {
            song.write_note_v3(data, note)?;
        } else if version.0 == 4 {
            song.write_note_v4(data, note, strings, version)?;
        } else if version.0 == 5 {
            song.write_note_v5(data, note, strings, version)?;
        }
    }
    Ok(())
}

pub(super) fn write_note_v3(song: &Song, data: &mut Vec<u8>, note: &Note) -> GpResult<()> {
    let flags: u8 = pack_note_flags(song, note, &(3, 0, 0));
    write_byte(data, flags);
    if (flags & 0x20) == 0x20 {
        write_byte(data, from_note_type(&note.kind));
    }
    if (flags & 0x01) == 0x01 {
        write_signed_byte(
            data,
            note.duration.ok_or(GpError::MissingState {
                field: "note duration",
            })?,
        );
        write_signed_byte(
            data,
            note.tuplet.ok_or(GpError::MissingState {
                field: "note tuplet",
            })?,
        );
    }
    if (flags & 0x10) == 0x10 {
        write_signed_byte(data, pack_velocity(note.velocity)?);
    }
    if (flags & 0x20) == 0x20 {
        if note.kind != NoteType::Rest {
            write_signed_byte(data, note.value.to_i8_gp("note value")?);
        } else {
            write_signed_byte(data, 0);
        }
    }
    if (flags & 0x08) == 0x08 {
        song.write_note_effects_v3(data, note)?;
    }
    Ok(())
}

pub(super) fn write_note_v4(
    song: &Song,
    data: &mut Vec<u8>,
    note: &Note,
    strings: &[(i8, i8)],
    version: &(u8, u8, u8),
) -> GpResult<()> {
    let flags: u8 = pack_note_flags(song, note, version);
    write_byte(data, flags);
    if (flags & 0x20) == 0x20 {
        write_byte(data, from_note_type(&note.kind));
    }
    if (flags & 0x01) == 0x01 {
        write_signed_byte(
            data,
            note.duration.ok_or(GpError::MissingState {
                field: "note duration",
            })?,
        );
        write_signed_byte(
            data,
            note.tuplet.ok_or(GpError::MissingState {
                field: "note tuplet",
            })?,
        );
    }
    if (flags & 0x10) == 0x10 {
        write_signed_byte(data, pack_velocity(note.velocity)?);
    }
    if (flags & 0x20) == 0x20 {
        if note.kind != NoteType::Rest {
            write_signed_byte(data, note.value.to_i8_gp("note value")?);
        } else {
            write_signed_byte(data, 0);
        }
    }
    if (flags & 0x80) == 0x80 {
        write_signed_byte(data, from_fingering(&note.effect.left_hand_finger));
        write_signed_byte(data, from_fingering(&note.effect.right_hand_finger));
    }
    if (flags & 0x08) == 0x08 {
        if version.0 == 3 {
            song.write_note_effects_v3(data, note)?;
        } else {
            song.write_note_effects(data, note, strings, version)?;
        }
    }
    Ok(())
}

pub(super) fn write_note_v5(
    song: &Song,
    data: &mut Vec<u8>,
    note: &Note,
    strings: &[(i8, i8)],
    version: &(u8, u8, u8),
) -> GpResult<()> {
    let flags: u8 = pack_note_flags(song, note, version);
    write_byte(data, flags);
    if (flags & 0x20) == 0x20 {
        write_byte(data, from_note_type(&note.kind));
    }
    if (flags & 0x10) == 0x10 {
        write_signed_byte(data, pack_velocity(note.velocity)?);
    }
    if (flags & 0x20) == 0x20 {
        if note.kind != NoteType::Tie {
            write_signed_byte(data, note.value.to_i8_gp("note value")?);
        } else {
            write_signed_byte(data, 0);
        }
    }
    if (flags & 0x80) == 0x80 {
        write_signed_byte(data, from_fingering(&note.effect.left_hand_finger));
        write_signed_byte(data, from_fingering(&note.effect.right_hand_finger));
    }
    if (flags & 0x01) == 0x01 {
        write_f64(data, note.duration_percent.to_f64_gp("duration percent")?);
    }
    let mut flags2 = 0u8;
    if note.swap_accidentals {
        flags2 |= 0x02;
    }
    write_byte(data, flags2);
    if (flags & 0x08) == 0x08 {
        song.write_note_effects(data, note, strings, version)?;
    }
    Ok(())
}

pub(super) fn pack_note_flags(_song: &Song, note: &Note, version: &(u8, u8, u8)) -> u8 {
    let mut flags: u8 = 0u8;
    if note.duration.is_some() && note.tuplet.is_some() {
        flags |= 0x01;
    }
    if note.effect.heavy_accentuated_note {
        flags |= 0x02;
    }
    if note.effect.ghost_note {
        flags |= 0x04;
    }
    if !note.effect.is_default() {
        flags |= 0x08;
    }
    if note.velocity != DEFAULT_VELOCITY {
        flags |= 0x10;
    }
    flags |= 0x20;
    if version.0 > 3 {
        if note.effect.accentuated_note {
            flags |= 0x40;
        }
        if note.effect.is_fingering() {
            flags |= 0x80;
        }
    }
    if version.0 >= 5 && (note.duration_percent - 1.0).abs() > 1e-3 {
        flags |= 0x01;
    }
    flags
}

pub(super) fn write_note_effects_v3(song: &Song, data: &mut Vec<u8>, note: &Note) -> GpResult<()> {
    use crate::io::SongEffectOps;
    let mut flags1 = 0u8;
    if note.effect.is_bend() {
        flags1 |= 0x01;
    }
    if note.effect.hammer {
        flags1 |= 0x02;
    }
    if note.effect.slides.contains(&SlideType::ShiftSlideTo)
        || note.effect.slides.contains(&SlideType::LegatoSlideTo)
    {
        flags1 |= 0x04;
    }
    if note.effect.let_ring {
        flags1 |= 0x08;
    }
    if note.effect.is_grace() {
        flags1 |= 0x10;
    }
    write_byte(data, flags1);
    if (flags1 & 0x01) == 0x01 {
        song.write_bend(data, &note.effect.bend)?;
    }
    if (flags1 & 0x10) == 0x10 {
        song.write_grace(data, &note.effect.grace)?;
    }
    Ok(())
}

pub(super) fn write_note_effects(
    song: &Song,
    data: &mut Vec<u8>,
    note: &Note,
    strings: &[(i8, i8)],
    version: &(u8, u8, u8),
) -> GpResult<()> {
    use crate::io::SongEffectOps;
    let mut flags1 = 0i8;
    if note.effect.is_bend() {
        flags1 |= 0x01;
    }
    if note.effect.hammer {
        flags1 |= 0x02;
    }
    if note.effect.let_ring {
        flags1 |= 0x08;
    }
    if note.effect.is_grace() {
        flags1 |= 0x10;
    }
    write_signed_byte(data, flags1);

    let mut flags2 = 0i8;
    if note.effect.staccato {
        flags2 |= 0x01;
    }
    if note.effect.palm_mute {
        flags2 |= 0x02;
    }
    if note.effect.is_tremollo_picking() {
        flags2 |= 0x04;
    }
    if !note.effect.slides.is_empty() {
        flags2 |= 0x08;
    }
    if note.effect.is_harmonic() {
        flags2 |= 0x10;
    }
    if note.effect.is_trill() {
        flags2 |= 0x20;
    }
    if note.effect.vibrato {
        flags2 |= 0x40;
    }
    write_signed_byte(data, flags2);

    if (flags1 & 0x01) == 0x01 {
        song.write_bend(data, &note.effect.bend)?;
    }
    if (flags1 & 0x10) == 0x10 {
        if version.0 < 5 {
            song.write_grace(data, &note.effect.grace)?;
        } else {
            song.write_grace_v5(data, &note.effect.grace)?;
        }
    }
    if (flags2 & 0x04) == 0x04
        && let Some(tp) = &note.effect.tremolo_picking
    {
        let duration_val = tp.duration.value.to_u8_gp("tremolo picking duration")?;
        let encoded = match duration_val {
            DURATION_EIGHTH => 1,
            DURATION_SIXTEENTH => 2,
            DURATION_THIRTY_SECOND => 3,
            _ => {
                return Err(GpError::WriteError(format!(
                    "Invalid tremolo picking duration: {}",
                    duration_val
                )));
            }
        };
        write_signed_byte(data, encoded);
    }
    if (flags2 & 0x08) == 0x08 {
        if version.0 < 5 {
            write_signed_byte(data, note.effect.slides.first().map_or(0, from_slide_type));
        } else {
            song.write_slides_v5(data, &note.effect.slides);
        }
    }
    if (flags2 & 0x10) == 0x10 {
        if version.0 < 5 {
            song.write_harmonic(data, note, strings)?;
        } else {
            song.write_harmonic_v5(data, note, strings)?;
        }
    }
    if (flags2 & 0x20) == 0x20 {
        let t =
            note.effect.trill.as_ref().ok_or_else(|| {
                GpError::WriteError("Trill flag set but no trill data".to_string())
            })?;
        write_signed_byte(data, t.fret);
        // GP3-5 know three trill speeds. A slower one (GP6/GP7 write quarter and eighth
        // trills) is written as the slowest, a faster one as the fastest; the save's re-read
        // reports the change. Refusing the whole export for it lost the song.
        let encoded = trill_speed(t.duration.value);
        write_signed_byte(data, encoded);
    }
    Ok(())
}

/// A trill's speed as GP3-5 store it: 1 for sixteenths, 2 for thirty-seconds, 3 for
/// sixty-fourths, the nearest of them for any other note value.
fn trill_speed(value: u16) -> i8 {
    match value {
        0..=16 => 1,
        17..=32 => 2,
        _ => 3,
    }
}

#[cfg(test)]
mod trill_tests {
    use super::trill_speed;

    #[test]
    fn a_trill_speed_gp5_lacks_is_written_as_the_nearest() {
        assert_eq!(trill_speed(4), 1, "a quarter trill as sixteenths");
        assert_eq!(trill_speed(8), 1);
        assert_eq!(trill_speed(16), 1);
        assert_eq!(trill_speed(32), 2);
        assert_eq!(trill_speed(64), 3);
        assert_eq!(trill_speed(128), 3);
    }
}
