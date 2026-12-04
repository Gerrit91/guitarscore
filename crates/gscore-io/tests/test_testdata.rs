//! Import tests over the files in `testdata/`.
//!
//! Expected values come from a Guitar Pro session (`testdata/basic/*.png` and
//! `*.pdf` show the score). The same song is exported as GP7, GP6 and GP5; all must import
//! to the same music. Change expected values only after checking them in Guitar Pro.

// This whole crate is test code: failing loudly (panic, unwrap, indexing) is how tests
// report problems. clippy's in-test allowances only cover `#[test]` functions, not helpers.
#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;

use gscore_io::{FileFormat, Imported, IoError, export_to_bytes, import_guitar_pro_from_bytes};
use gscore_model::{
    BeatKind, Duration, InstrumentKind, MeasureIndex, NoteKind, TrackIndex, VoiceIndex,
};

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

fn read(relative: &str) -> Vec<u8> {
    let path = testdata(relative);
    std::fs::read(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

fn import(relative: &str) -> Imported {
    import_guitar_pro_from_bytes(&read(relative))
        .unwrap_or_else(|e| panic!("cannot import {relative}: {e}"))
}

/// The DADGAD test file, exported by Guitar Pro in each format we read, with what each
/// export is expected to contain beyond the shared music.
struct DadgadExport {
    path: &'static str,
    format: FileFormat,
    /// GP5 exports drop the notes ("notices").
    notes: &'static [&'static str],
    /// Only GP7 stores an instrument name; GP5 has none, GP6 only an instrument id.
    instrument_name: Option<&'static str>,
}

const DADGAD_EXPORTS: [DadgadExport; 3] = [
    DadgadExport {
        path: "basic/steel_guitar_dadgad.gp",
        format: FileFormat::Gp,
        notes: &["Used for testing"],
        instrument_name: Some("Steel Guitar"),
    },
    DadgadExport {
        path: "basic/steel_guitar_dadgad.gpx",
        format: FileFormat::Gpx,
        notes: &["Used for testing"],
        instrument_name: None,
    },
    DadgadExport {
        path: "basic/steel_guitar_dadgad.gp5",
        format: FileFormat::Gp5,
        notes: &[],
        instrument_name: None,
    },
];

#[test]
fn dadgad_song_information() {
    for export in &DADGAD_EXPORTS {
        let imported = import(export.path);
        let path = export.path;
        assert_eq!(imported.format, export.format, "{path}");
        let song = &imported.song;
        assert_eq!(song.title(), "Steel Guitar DADGAD", "{path}");
        assert_eq!(song.subtitle(), "Test Material", "{path}");
        assert_eq!(song.artist(), "GuitarScore", "{path}");
        assert_eq!(song.album(), "Basic Tests", "{path}");
        assert_eq!(song.lyricist(), "Gerrit91", "{path}");
        assert_eq!(song.composer(), "Gerrit91", "{path}");
        assert_eq!(song.copyright(), "Gerrit91", "{path}");
        assert_eq!(song.tab_author(), "Gerrit91", "{path}");
        assert_eq!(song.instructions(), "", "{path}");
        assert_eq!(song.notes().collect::<Vec<_>>(), export.notes, "{path}");
        assert_eq!(song.tempo(), 120, "{path}");
        assert_eq!(song.measure_count(), 1, "{path}");
        assert_eq!(song.track_count(), 1, "{path}");
    }
}

#[test]
fn dadgad_track_instrument_and_tuning() {
    for export in &DADGAD_EXPORTS {
        let path = export.path;
        let imported = import(path);
        let track = imported.song.track(TrackIndex::new(0)).expect("one track");
        assert_eq!(track.name(), "Steel Guitar", "{path}");
        assert_eq!(track.instrument_kind(), InstrumentKind::Strings, "{path}");
        assert_eq!(track.instrument_name(), export.instrument_name, "{path}");
        assert_eq!(track.string_count(), 6, "{path}");

        let tuning = track.tuning().unwrap().expect("a guitar has a tuning");
        let low_to_high: Vec<String> = tuning.iter().rev().map(|s| s.pitch.to_string()).collect();
        assert_eq!(low_to_high, ["D2", "A2", "D3", "G3", "A3", "D4"], "{path}");
        // String 1 is the highest.
        let numbers: Vec<u8> = tuning.iter().map(|s| s.string.get()).collect();
        assert_eq!(numbers, [1, 2, 3, 4, 5, 6], "{path}");
        assert_eq!(
            track.tuning_name().unwrap().as_deref(),
            Some("DADGAD"),
            "{path}"
        );
    }
}

#[test]
fn dadgad_notes_are_the_open_strings_from_low_to_high() {
    for export in &DADGAD_EXPORTS {
        let path = export.path;
        assert_eq!(played_notes(path), expected_dadgad_notes(), "{path}");
        assert_eq!(import(path).song.issues(), [], "{path}");
    }
}

/// (string, open-string pitch) per beat of the first voice; rests as (0, "rest").
fn expected_dadgad_notes() -> Vec<(u8, String)> {
    [
        (6, "D2"),
        (5, "A2"),
        (4, "D3"),
        (3, "G3"),
        (2, "A3"),
        (1, "D4"),
        (0, "rest"),
    ]
    .iter()
    .map(|&(s, p)| (s, p.to_owned()))
    .collect()
}

/// The beats of the first voice of the only measure, checking durations and that every
/// other voice is unused.
fn played_notes(path: &str) -> Vec<(u8, String)> {
    let imported = import(path);
    let track = imported.song.track(TrackIndex::new(0)).expect("one track");
    let tuning = track.tuning().unwrap().expect("tuning");
    let measure = track.measure(MeasureIndex::new(0)).expect("one measure");
    assert_eq!(
        measure.time_signature().unwrap().to_string(),
        "4/4",
        "{path}"
    );
    assert!(measure.voices().skip(1).all(|v| v.is_empty()), "{path}");

    let voice = measure.voice(VoiceIndex::new(0)).expect("first voice");
    let mut played = Vec::new();
    for beat in voice.beats() {
        let at = format!("{path}, {}", beat.index());
        match beat.kind() {
            BeatKind::Normal => {
                assert_eq!(
                    beat.duration().unwrap(),
                    Duration::new(1, 8).unwrap(),
                    "{at}"
                );
                let notes: Vec<_> = beat.notes().collect();
                assert_eq!(notes.len(), 1, "{at}");
                let note = notes[0];
                assert_eq!(note.kind(), NoteKind::Normal, "{at}");
                assert_eq!(note.fret().unwrap().get(), 0, "{at}");
                let string = note.string().unwrap();
                let open = tuning
                    .iter()
                    .find(|s| s.string == string)
                    .expect("note on an existing string");
                played.push((string.get(), open.pitch.to_string()));
            }
            BeatKind::Rest => {
                assert_eq!(
                    beat.duration().unwrap(),
                    Duration::new(1, 4).unwrap(),
                    "{at}"
                );
                played.push((0, "rest".to_owned()));
            }
            BeatKind::Empty => {}
        }
    }
    played
}

/// Every MIDI file Guitar Pro exported for the test songs opens as a song (M26).
#[test]
fn every_midi_export_opens_as_a_song() {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata");
    let mut checked = 0usize;
    let mut pending = vec![folder];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
                continue;
            }
            if path.extension().and_then(|e| e.to_str()) != Some("mid") {
                continue;
            }
            let bytes = std::fs::read(&path).unwrap_or_default();
            let imported = import_guitar_pro_from_bytes(&bytes)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!(imported.format, FileFormat::Midi, "{}", path.display());
            assert!(imported.song.measure_count() >= 1, "{}", path.display());
            assert!(imported.song.track_count() >= 1, "{}", path.display());
            checked += 1;
        }
    }
    assert!(checked >= 6, "found {checked} MIDI files");
}

#[test]
fn corrupt_files_are_rejected_cleanly() {
    let dir = testdata("corrupt");
    let mut checked = 0;
    for entry in std::fs::read_dir(&dir).expect("testdata/corrupt exists") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|e| e == "md") {
            continue;
        }
        let bytes = std::fs::read(&path).expect("readable");
        assert!(
            import_guitar_pro_from_bytes(&bytes).is_err(),
            "{} imported, but should fail",
            path.display()
        );
        checked += 1;
    }
    assert!(checked > 0, "no corrupt test files found");
}

/// Truncated and otherwise damaged copies of a valid file must give `Ok` or `Err`, never a
/// panic, and the parser must not even panic internally (`catch_unwind` is only a safety
/// net). `craft_testkit::hostile::hammer` (M26) makes them: every truncation, then rounds of
/// bit flips, extreme values in either byte order and deletions, each with a time limit, so
/// a reader that hangs fails the test instead of stalling it. A failing case is named with
/// the edits that made it and the input length.
#[test]
fn truncated_and_mutated_files_never_panic() {
    use craft_testkit::hostile::{HammerConfig, hammer};

    for export in &DADGAD_EXPORTS {
        let seed = read(export.path);
        hammer(&HammerConfig::new(export.path, 400), &seed, |data| {
            if let Err(IoError::GuitarProError(msg)) = import_guitar_pro_from_bytes(data)
                && msg.contains("panicked")
            {
                panic!(
                    "the parser panicked (caught) on {} bytes: {msg}",
                    data.len()
                );
            }
        });
    }
}

#[test]
fn a_stroke_speed_and_timing_survive_gp7_and_gp5() {
    use gscore_model::{BeatEffect, BeatPosition, Stroke, StrokeDirection, StrokeKind};
    let mut imported = import("basic/note_lengths.gp");
    let beat = imported
        .song
        .track(TrackIndex::new(0))
        .unwrap()
        .measures()
        .next()
        .unwrap()
        .voices()
        .next()
        .unwrap()
        .beats()
        .find(|beat| beat.kind() == BeatKind::Normal && beat.notes().next().is_some())
        .expect("note_lengths has a note in its first bar");
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: beat.index(),
    };
    let brush = Stroke {
        direction: StrokeDirection::Down,
        speed: 16,
        on_beat: false,
    };
    let arpeggio = Stroke {
        direction: StrokeDirection::Up,
        speed: 32,
        on_beat: true,
    };
    let _ = imported
        .song
        .set_beat_effect(at, BeatEffect::BrushStroke(Some(brush)))
        .unwrap();
    let _ = imported
        .song
        .set_beat_effect(at, BeatEffect::Arpeggio(Some(arpeggio)))
        .unwrap();

    // GP7 keeps both strokes completely.
    let bytes = export_to_bytes(&imported.song, FileFormat::Gp).unwrap();
    let reread = import_guitar_pro_from_bytes(&bytes).unwrap().song;
    let beat = reread.beat(at).expect("the beat is still there");
    assert_eq!(beat.stroke(StrokeKind::Brush), Some(brush));
    assert_eq!(beat.stroke(StrokeKind::Arpeggio), Some(arpeggio));

    // GP5 keeps the brush's speed (GP3-5 store it) but has no arpeggio or timing.
    let bytes = export_to_bytes(&imported.song, FileFormat::Gp5).unwrap();
    let reread = import_guitar_pro_from_bytes(&bytes).unwrap().song;
    let beat = reread.beat(at).expect("the beat is still there");
    assert_eq!(
        beat.stroke(StrokeKind::Brush).map(|stroke| stroke.speed),
        Some(16)
    );
}

/// The staff test file's clefs, free time, simile marks and octave signs survive a GP7 save.
#[test]
fn staff_features_round_trip_through_gp7() {
    use gscore_model::{Clef, MeasureIndex, SimileMark, TrackStaves};
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/staff.gp");
    let imported = import_guitar_pro_from_bytes(&std::fs::read(path).unwrap()).unwrap();
    let mut song = imported.song;
    let track = song.track(TrackIndex::new(0)).unwrap();
    assert_eq!(
        track.measure(MeasureIndex::new(11)).unwrap().clef(),
        Some(Clef::Bass)
    );
    assert_eq!(
        track.measure(MeasureIndex::new(12)).unwrap().clef(),
        Some(Clef::Alto)
    );
    assert_eq!(
        track.measure(MeasureIndex::new(13)).unwrap().clef(),
        Some(Clef::Tenor)
    );
    assert!(song.free_time(MeasureIndex::new(6)).unwrap());
    assert_eq!(
        track.measure(MeasureIndex::new(8)).unwrap().simile_mark(),
        Some(SimileMark::Simple)
    );
    let octaves: Vec<&str> = track
        .measures()
        .flat_map(|measure| measure.voices())
        .flat_map(|voice| voice.beats())
        .filter_map(|beat| beat.octave())
        .map(gscore_model::OctaveSign::label)
        .collect();
    for sign in ["8va", "8vb", "15ma", "15mb"] {
        assert!(octaves.contains(&sign), "missing {sign}: {octaves:?}");
    }

    // Our own slash switch (not GP7's alternative-style bit) survives a save too.
    let _ = song
        .set_track_staves(TrackIndex::new(0), TrackStaves::NOTATION_AND_SLASH)
        .unwrap();
    let bytes = export_to_bytes(&song, FileFormat::Gp).unwrap();
    let reread = import_guitar_pro_from_bytes(&bytes).unwrap().song;
    assert_eq!(
        reread.track(TrackIndex::new(0)).unwrap().staves(),
        TrackStaves::NOTATION_AND_SLASH
    );
    assert_eq!(
        reread
            .track(TrackIndex::new(0))
            .unwrap()
            .measure(MeasureIndex::new(11))
            .unwrap()
            .clef(),
        Some(Clef::Bass)
    );
    assert!(reread.free_time(MeasureIndex::new(6)).unwrap());
    assert_eq!(
        reread
            .track(TrackIndex::new(0))
            .unwrap()
            .measure(MeasureIndex::new(8))
            .unwrap()
            .simile_mark(),
        Some(SimileMark::Simple)
    );
}

/// Tapping, slap and pop survive a GP7 save, as Guitar Pro writes them (`Tapped` on the
/// notes, `Slapped` and `Popped` on the beat).
#[test]
fn slap_pop_and_tapping_round_trip_through_gp7() {
    use gscore_model::{
        BeatEffect, BeatIndex, BeatPosition, MeasureIndex, SlapKind, StaffIndex, VoiceIndex,
    };
    let path = testdata("basic/note_lengths.gp");
    let mut song = import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .song;
    // The first beat of the first four bars.
    let at = |measure: usize| BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let kinds = [SlapKind::Tapping, SlapKind::Slapping, SlapKind::Popping];
    for (beat, kind) in kinds.into_iter().enumerate() {
        let _ = song
            .set_beat_effect(at(beat), BeatEffect::Slap(Some(kind)))
            .unwrap();
    }
    let bytes = export_to_bytes(&song, FileFormat::Gp).unwrap();
    let reread = import_guitar_pro_from_bytes(&bytes).unwrap().song;
    for (beat, kind) in kinds.into_iter().enumerate() {
        assert_eq!(
            reread.beat(at(beat)).unwrap().slap(),
            Some(kind),
            "bar {beat}"
        );
    }
    assert_eq!(reread.beat(at(3)).unwrap().slap(), None);
}

/// Saving a test file as GP7 again gives a file no bigger than Guitar Pro's own: repeated
/// rhythms, notes and beats are written once, as Guitar Pro writes them.
#[test]
fn a_saved_test_file_is_no_bigger_than_guitar_pros() {
    let mut checked = 0;
    for entry in std::fs::read_dir(testdata("basic")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "gp") {
            continue;
        }
        let original = std::fs::read(&path).unwrap();
        let song = import_guitar_pro_from_bytes(&original).unwrap().song;
        let saved = export_to_bytes(&song, FileFormat::Gp).unwrap();
        assert!(
            saved.len() <= original.len(),
            "{}: saved {} bytes, Guitar Pro's file {}",
            path.display(),
            saved.len(),
            original.len()
        );
        checked += 1;
    }
    assert!(checked > 0, "no .gp test files");
}

/// Saving a test file as GP7 again loses nothing that has no verdict (see
/// `gscore_io::audit`; `cargo xtask corpus` runs the same check over more files).
#[test]
fn saving_the_test_files_loses_nothing_unexplained() {
    use gscore_io::audit::{Verdict, gp7_save_losses, verdict};
    let mut checked = 0;
    for entry in std::fs::read_dir(testdata("basic")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|extension| extension != "gp") {
            continue;
        }
        let losses = gp7_save_losses(&std::fs::read(&path).unwrap()).unwrap();
        let new: Vec<&str> = losses
            .iter()
            .filter(|loss| verdict(&loss.key) == Verdict::Unexplained)
            .map(|loss| loss.key.as_str())
            .collect();
        assert!(new.is_empty(), "{}: {new:?}", path.display());
        checked += 1;
    }
    assert!(checked > 0, "no .gp test files");
}
