//! Import of Guitar Pro bytes into a `Song`.

use gscore_gp::Song as GpSong;
use gscore_model::{Song, interop};

use crate::contain::contain;
use crate::error::IoError;
use crate::format::{FileFormat, detect_format};

/// Largest input accepted, in bytes. Real scores are far smaller (even GP7+ files with
/// embedded audio rarely exceed a few MB); the cap bounds what a hostile file can make the
/// parser allocate.
pub const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

/// A song read from a file, and the format it was stored in.
#[derive(Debug, Clone)]
pub struct Imported {
    /// The song.
    pub song: Song,
    /// The file's format (needed to warn before saving in a different one).
    pub format: FileFormat,
}

/// Parses Guitar Pro bytes (GP3, GP4, GP5, GPX or GP7+), a TuxGuitar file or a Standard
/// MIDI File (M26), detected from the content.
///
/// Malformed input yields an error, never a panic: the parser runs inside `catch_unwind`,
/// and songs that break the model's invariants are rejected.
pub fn import_guitar_pro_from_bytes(bytes: &[u8]) -> Result<Imported, IoError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(IoError::UnsupportedFormat(format!(
            "file is {} bytes; the limit is {MAX_INPUT_BYTES}",
            bytes.len()
        )));
    }
    let format = detect_format(bytes)?;
    let gp_song = contain(format, "parser", || {
        let mut gp_song = GpSong::default();
        let result = match format {
            FileFormat::Gp3 => gp_song.read_gp3(bytes),
            FileFormat::Gp4 => gp_song.read_gp4(bytes),
            FileFormat::Gp5 => gp_song.read_gp5(bytes),
            FileFormat::Gpx => gp_song.read_gpx(bytes),
            FileFormat::Gp => gp_song.read_gp(bytes),
            FileFormat::Tg => gp_song.read_tg(bytes),
            FileFormat::Midi => gp_song.read_midi(bytes),
        };
        result.map(|()| gp_song)
    })?;
    let song = interop::from_gp(gp_song).map_err(IoError::InvalidSong)?;
    Ok(Imported { song, format })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tuxguitar_xml_document_is_imported() {
        let xml = "<TuxGuitarFile><TGSong><name>TG</name><artist>A</artist>\
             <TGChannel><id>1</id><bank>0</bank><program>25</program><name>Guitar</name></TGChannel>\
             <TGMeasureHeader><timeSignature numerator=\"4\" denominator=\"4\"/>\
             <tempo>100</tempo></TGMeasureHeader>\
             <TGTrack><name>G</name><channelId>1</channelId><TGString>64</TGString>\
             <TGString>59</TGString><TGMeasure><clef>treble</clef><keySignature>0</keySignature>\
             <TGBeat><voice empty=\"false\"><duration value=\"4\"/>\
             <note string=\"1\" value=\"3\"/></voice></TGBeat></TGMeasure></TGTrack>\
             </TGSong></TuxGuitarFile>";
        let imported = import_guitar_pro_from_bytes(xml.as_bytes()).expect("read");
        assert_eq!(imported.format, FileFormat::Tg);
        assert_eq!(imported.song.track_count(), 1);
        assert_eq!(imported.song.measure_count(), 1);
    }

    #[test]
    fn a_standard_midi_file_is_imported_as_a_song() {
        // Guitar Pro's own MIDI export of the DADGAD test song (read at compile time: the
        // core crate opens no files).
        let bytes = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../testdata/basic/steel_guitar_dadgad.mid"
        ));
        let imported = import_guitar_pro_from_bytes(bytes).expect("a MIDI file opens");
        assert_eq!(imported.format, FileFormat::Midi);
        assert!(imported.song.track_count() >= 1);
        assert!(imported.song.measure_count() >= 1);
        let notes: usize = (0..imported.song.track_count())
            .filter_map(|track| imported.song.track(gscore_model::TrackIndex::new(track)))
            .map(|track| {
                track
                    .measures()
                    .flat_map(|measure| measure.voices())
                    .flat_map(|voice| voice.beats())
                    .map(|beat| beat.notes().count())
                    .sum::<usize>()
            })
            .sum();
        assert!(notes > 0, "the song's notes came through");
    }

    #[test]
    fn a_powertab_file_gets_an_actionable_error() {
        let error = import_guitar_pro_from_bytes(b"ptab\x04\x00").unwrap_err();
        assert!(error.to_string().contains("PowerTab"), "{error}");
    }

    #[test]
    fn garbage_bytes_are_an_error_not_a_panic() {
        let truncated_headers: [&[u8]; 5] = [
            b"PK\x03\x04",
            b"PK\x03\x04garbage-after-zip-magic",
            b"BCFZ\xff\xff\xff\xff",
            b"BCFS",
            b"\x18FICHIER GUITAR PRO v5.00",
        ];
        for bytes in [&[][..], &[0xFF; 3][..], b"FICHIER GUITAR PRO v5.00"]
            .into_iter()
            .chain(truncated_headers)
        {
            assert!(import_guitar_pro_from_bytes(bytes).is_err(), "{bytes:?}");
        }
    }
}
