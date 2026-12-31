//! Import of Guitar Pro bytes into a `Song`.

use gscore_gp::Song as GpSong;
use gscore_model::{Song, interop};

use crate::contain::contain;
use crate::error::IoError;
use crate::format::{FileFormat, detect_format};
use crate::midi::MidiImport;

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

/// Parses Guitar Pro bytes (GP3, GP4, GP5, GPX or GP7+), a TuxGuitar file, a Standard
/// MIDI File (M26) or MusicXML, detected from the content.
///
/// Malformed input yields an error, never a panic: the parser runs inside `catch_unwind`,
/// and songs that break the model's invariants are rejected.
pub fn import_guitar_pro_from_bytes(bytes: &[u8]) -> Result<Imported, IoError> {
    if bytes.len() > MAX_INPUT_BYTES {
        log::warn!(
            target: "gscore_io::import",
            "refusing a {} byte file: the limit is {MAX_INPUT_BYTES}",
            bytes.len()
        );
        return Err(IoError::UnsupportedFormat(format!(
            "file is {} bytes; the limit is {MAX_INPUT_BYTES}",
            bytes.len()
        )));
    }
    let format = detect_format(bytes).inspect_err(|error| {
        log::warn!(
            target: "gscore_io::import",
            "cannot detect the format of {} bytes: {error}",
            bytes.len()
        );
    })?;
    log::debug!(
        target: "gscore_io::import",
        "reading {} bytes as {format}",
        bytes.len()
    );
    // These may not say on which strings they are played.
    if matches!(format, FileFormat::Midi | FileFormat::MusicXml) {
        let read = MidiImport::read(bytes);
        return read
            .and_then(|read| read.song(read.proposed()))
            .inspect_err(|error| {
                log::warn!(target: "gscore_io::import", "{format}: {error}");
            });
    }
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
            FileFormat::MusicXml => gp_song.read_musicxml(bytes),
        };
        result.map(|()| gp_song)
    })
    .inspect_err(|error| {
        log::warn!(target: "gscore_io::import", "{format}: {error}");
    })?;
    let song = interop::from_gp(gp_song).map_err(|error| {
        log::warn!(
            target: "gscore_io::import",
            "{format}: the song breaks the model's invariants: {error}"
        );
        IoError::InvalidSong(error)
    })?;
    log::info!(
        target: "gscore_io::import",
        "{format}: {} track(s), {} measure(s)",
        song.track_count(),
        song.measure_count()
    );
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

    /// A format-0 MIDI file: program 0 (piano), one C7 (96) an eighth long.
    const KEYBOARD_MIDI: &[u8] = &[
        b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, 1, 0xE0, // 480 ticks per quarter
        b'M', b'T', b'r', b'k', 0, 0, 0, 16, //
        0, 0xC0, 0, // program 0
        0, 0x90, 96, 100, // note on C7
        0x81, 0x70, 0x80, 96, 64, // note off after 240 ticks
        0, 0xFF, 0x2F, 0,
    ];

    #[test]
    fn a_keyboard_midi_track_keeps_its_pitches_and_shows_notation_only() {
        use gscore_model::{BeatIndex, BeatPosition, MeasureIndex, StaffIndex, VoiceIndex};
        let imported = import_guitar_pro_from_bytes(KEYBOARD_MIDI).expect("a MIDI file opens");
        assert_eq!(imported.format, FileFormat::Midi);
        let song = &imported.song;
        let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
        assert_eq!(track.instrument_kind(), gscore_model::InstrumentKind::Other);
        assert!(!track.staves().flags().1, "no tablature staff for a piano");
        // Guitar Pro is told that it is a piano.
        let file = crate::export_to_bytes(song, FileFormat::Gp).expect("saved");
        let mut read = GpSong::default();
        read.read_gp(&file).expect("read again");
        let kind = read.tracks[0].instrument_type.as_deref();
        assert_eq!(kind, Some("acousticPiano"));
        let note = song
            .beat(BeatPosition {
                staff: StaffIndex::new(0),
                track: gscore_model::TrackIndex::new(0),
                measure: MeasureIndex::new(0),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            })
            .unwrap()
            .notes()
            .next()
            .expect("the note");
        assert_eq!(
            track.written_pitch(&note).unwrap().get(),
            96,
            "C7 keeps its pitch"
        );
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
