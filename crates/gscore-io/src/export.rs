//! Export of a `Song` to Guitar Pro bytes.
//!
//! Bytes only: writing files safely (temporary file, atomic rename, backup, re-read and
//! compare) is `gscore-session`'s job (milestone M3).

use gscore_model::{Song, interop};

use crate::contain::contain;
use crate::error::IoError;
use crate::format::FileFormat;

/// Serializes `song` in `format`. The writer runs inside `catch_unwind`, so a writer bug
/// becomes an error, never a crash.
///
/// The Guitar Pro 3-5 writers produce version 3.00, 4.06 and 5.10 files.
pub fn export_to_bytes(song: &Song, format: FileFormat) -> Result<Vec<u8>, IoError> {
    // GP3-5 keep lyrics per measure and GP6/GP7 per beat; write both representations so a
    // conversion between them keeps the words.
    let mut song = song.clone();
    song.synchronize_lyrics();
    let gp = interop::as_gp(&song);
    if matches!(format, FileFormat::Tg | FileFormat::Midi) {
        log::warn!(
            target: "gscore_io::export",
            "refusing to write {format}: it can be read but not written"
        );
        return Err(IoError::UnsupportedFormat(
            "TuxGuitar and MIDI files can be read but not written; save as Guitar Pro 7+ (.gp)"
                .to_owned(),
        ));
    }
    let bytes = contain(format, "writer", || match format {
        FileFormat::Gp => gp.write_gp(),
        FileFormat::Gpx => gp.write_gpx(),
        FileFormat::Gp5 => gp.write((5, 1, 0), None),
        FileFormat::Gp4 => gp.write((4, 0, 6), None),
        FileFormat::Gp3 => gp.write((3, 0, 0), None),
        // Handled above; an error keeps this arm panic-free.
        FileFormat::Tg | FileFormat::Midi => {
            Err("TuxGuitar and MIDI files can be read but not written"
                .to_owned()
                .into())
        }
    })
    .inspect_err(|error| {
        log::warn!(target: "gscore_io::export", "{format}: {error}");
    })?;
    log::debug!(
        target: "gscore_io::export",
        "{format}: wrote {} bytes ({} track(s), {} measure(s))",
        bytes.len(),
        song.track_count(),
        song.measure_count()
    );
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::import_guitar_pro_from_bytes;

    #[test]
    fn a_song_without_tracks_writes_and_reads_back_empty() {
        // The GP3-5 writer used to index the first track and panic (contained here as an
        // error); it now writes an empty song, as the GP6/GP7 writers do.
        for format in [FileFormat::Gp3, FileFormat::Gp4, FileFormat::Gp5] {
            let bytes = export_to_bytes(&Song::default(), format).unwrap();
            let imported = import_guitar_pro_from_bytes(&bytes).unwrap();
            assert_eq!(imported.format, format);
            assert_eq!(imported.song.track_count(), 0, "{format}");
        }
    }

    /// Every note of the first track as (bar, voice, beat, string, fret).
    fn notes(song: &Song) -> Vec<(usize, usize, usize, u8, u8)> {
        let mut found = Vec::new();
        let Some(track) = song.track(gscore_model::TrackIndex::new(0)) else {
            return found;
        };
        for (bar, measure) in track.measures().enumerate() {
            for (voice, notes) in measure.voices().enumerate() {
                for (beat, view) in notes.beats().enumerate() {
                    for note in view.notes() {
                        if let (Ok(string), Ok(fret)) = (note.string(), note.fret()) {
                            found.push((bar, voice, beat, string.get(), fret.get()));
                        }
                    }
                }
            }
        }
        found
    }

    #[test]
    fn a_guitar_pro_7_song_exports_to_older_formats_and_reads_back() {
        // GP7 files have one voice per bar; GP5 readers always read two (review G-1).
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/basic/note_lengths.gp");
        let song = import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
            .unwrap()
            .song;
        for format in [FileFormat::Gp5, FileFormat::Gp4, FileFormat::Gp3] {
            let bytes = export_to_bytes(&song, format).unwrap();
            let back = import_guitar_pro_from_bytes(&bytes)
                .unwrap_or_else(|error| panic!("{format}: {error}"))
                .song;
            assert_eq!(back.measure_count(), song.measure_count(), "{format}");
            assert_eq!(notes(&back), notes(&song), "{format}");
        }
    }

    #[test]
    fn a_tuplet_older_formats_cannot_write_does_not_shift_the_file() {
        // A 2:3 duplet is legal in GP7 but not in GP3-5 (review G-2): the beat loses its
        // tuplet, and everything after it still reads.
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/basic/note_lengths.gp5");
        let mut gp = gscore_gp::Song::default();
        gp.read_gp5(&std::fs::read(path).unwrap()).unwrap();
        let expected = gp.clone();
        let duration = &mut gp.tracks[0].measures[1].voices[0].beats[0].duration;
        duration.tuplet_enters = 2;
        duration.tuplet_times = 3;
        for version in [(5, 1, 0), (4, 0, 6), (3, 0, 0)] {
            let bytes = gp.write(version, None).unwrap();
            let mut back = gscore_gp::Song::default();
            match version.0 {
                5 => back.read_gp5(&bytes),
                4 => back.read_gp4(&bytes),
                _ => back.read_gp3(&bytes),
            }
            .unwrap_or_else(|error| panic!("{version:?}: {error}"));
            let beats = |song: &gscore_gp::Song| -> Vec<(usize, usize)> {
                song.tracks[0]
                    .measures
                    .iter()
                    .map(|measure| {
                        (
                            measure.voices[0].beats.len(),
                            measure.voices[0]
                                .beats
                                .iter()
                                .map(|beat| beat.notes.len())
                                .sum(),
                        )
                    })
                    .collect()
            };
            assert_eq!(beats(&back), beats(&expected), "{version:?}");
            let first = &back.tracks[0].measures[1].voices[0].beats[0].duration;
            assert!(first.is_default_tuplet(), "{version:?}");
        }
    }

    #[test]
    fn exported_bytes_are_detected_as_their_format() {
        let song = Song::default();
        for format in [FileFormat::Gp, FileFormat::Gpx] {
            let bytes = export_to_bytes(&song, format).unwrap();
            let imported = import_guitar_pro_from_bytes(&bytes).unwrap();
            assert_eq!(imported.format, format);
        }
    }
}
