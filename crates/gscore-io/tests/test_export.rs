//! Export to the older Guitar Pro formats: what is written reads back, and what those
//! formats cannot hold never shifts the rest of the file.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
#![allow(unused_crate_dependencies)]

use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};

/// Every note of the first track as (bar, voice, beat, string, fret).
fn notes(song: &gscore_model::Song) -> Vec<(usize, usize, usize, u8, u8)> {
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
fn artificial_harmonics_keep_their_touch_point_in_older_formats() {
    // GP3 to GP5 store an artificial harmonic as the note it sounds and an octave, not as
    // a touch point; the score showed "?" for the node of every one read from them, and a
    // touch point set in the app was saved as an octave whatever it was.
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/basic/note_lengths.gp5");
    let mut gp = gscore_gp::Song::default();
    gp.read_gp5(&std::fs::read(path).unwrap()).unwrap();
    // An octave, an octave and a fifth, two octaves: as an edit leaves them, with only
    // the touch point.
    let touches = [12, 19, 24];
    let beats = &mut gp.tracks[0].measures[1].voices[0].beats;
    for (beat, touch) in beats.iter_mut().zip(touches) {
        beat.notes[0].effect.harmonic = Some(gscore_gp::HarmonicEffect {
            kind: gscore_gp::HarmonicType::Artificial,
            fret: Some(touch),
            ..gscore_gp::HarmonicEffect::default()
        });
    }
    // GP4 has a code for each of the three; GP5 writes the note and octave.
    for version in [(5, 1, 0), (4, 0, 6)] {
        let bytes = gp.write(version, None).unwrap();
        let mut back = gscore_gp::Song::default();
        match version.0 {
            5 => back.read_gp5(&bytes),
            _ => back.read_gp4(&bytes),
        }
        .unwrap_or_else(|error| panic!("{version:?}: {error}"));
        let read: Vec<Option<i8>> = back.tracks[0].measures[1].voices[0]
            .beats
            .iter()
            .map(|beat| beat.notes[0].effect.harmonic.as_ref().and_then(|h| h.fret))
            .collect();
        assert_eq!(read, touches.map(Some), "{version:?}");
        // Saved again, the file is the same (nothing drifts on each save).
        assert_eq!(back.write(version, None).unwrap(), bytes, "{version:?}");
    }
    // In the model the node is the fret where the harmonic is touched.
    let bytes = gp.write((5, 1, 0), None).unwrap();
    let song = import_guitar_pro_from_bytes(&bytes).unwrap().song;
    let nodes: Vec<Option<u8>> = song
        .track(gscore_model::TrackIndex::new(0))
        .unwrap()
        .measures()
        .nth(1)
        .unwrap()
        .voices()
        .next()
        .unwrap()
        .beats()
        .map(|beat| beat.notes().next().unwrap().harmonic().unwrap().node)
        .collect();
    let frets: Vec<u8> = notes(&song)
        .iter()
        .filter(|note| note.0 == 1 && note.1 == 0)
        .map(|note| note.4)
        .collect();
    let expected: Vec<Option<u8>> = frets
        .iter()
        .zip(touches)
        .map(|(fret, touch)| Some(fret + u8::try_from(touch).unwrap()))
        .collect();
    assert_eq!(nodes, expected);
}

/// A chosen accidental comes back from GP7, and from GP5 where it is the other single one
/// (GP5 only says that a sharp and a flat are swapped).
#[test]
fn a_chosen_accidental_reads_back() {
    use gscore_model::{Accidental, BeatIndex, BeatPosition, MeasureIndex, NoteEffect};
    use gscore_model::{Fret, StaffIndex, TrackIndex, VoiceIndex};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/basic/note_lengths.gp");
    let mut song = import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .song;
    let at = BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let first = |song: &gscore_model::Song| {
        let beat = song.beat(at).unwrap();
        let note = beat.notes().next().unwrap();
        let track = song.track(TrackIndex::new(0)).unwrap();
        let pitch = track.written_pitch(&note).unwrap().get();
        let spelling = track.spelling(&note, 0).unwrap();
        (note.string().unwrap(), pitch, spelling.accidental)
    };
    let mut swapped = 0;
    for fret in 0..12 {
        let string = first(&song).0;
        let _ = song.set_note(at, string, Fret::new(fret).unwrap()).unwrap();
        let (_, pitch, usual) = first(&song);
        for accidental in Accidental::choices(i32::from(pitch)) {
            let effect = NoteEffect::Accidental(Some(accidental));
            let _ = song.set_note_effect(at, string, effect).unwrap();
            let expected = (string, pitch, accidental);
            assert_eq!(first(&song), expected);
            let read = |format| {
                let bytes = export_to_bytes(&song, format).unwrap();
                import_guitar_pro_from_bytes(&bytes).unwrap().song
            };
            assert_eq!(first(&read(FileFormat::Gp)), expected);
            if (usual, accidental) == (Accidental::Sharp, Accidental::Flat) {
                assert_eq!(first(&read(FileFormat::Gp5)), expected);
                swapped += 1;
            }
        }
    }
    assert_eq!(swapped, 5, "the black keys of an octave");
}

#[test]
fn a_sustain_pedal_reads_back() {
    use gscore_model::{PedalSpan, PedalSpot, TrackIndex};
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/basic/note_lengths.gp");
    let mut song = import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .song;
    let track = TrackIndex::new(0);
    // Pressed anew where the first one is lifted.
    for (from, to) in [((0, 0.0), (0, 0.5)), ((0, 0.5), (1, 1.0))] {
        let span = PedalSpan {
            start: PedalSpot::new(from.0, from.1),
            end: PedalSpot::new(to.0, to.1),
        };
        let _ = song.set_pedal(track, span, true).unwrap();
    }
    let bytes = export_to_bytes(&song, FileFormat::Gp).unwrap();
    let read = import_guitar_pro_from_bytes(&bytes).unwrap().song;
    assert_eq!(read.pedal_spans(track), song.pedal_spans(track));
    assert_eq!(read.pedal_spans(track).len(), 2);
}

#[test]
fn every_rasgueado_pattern_reads_back() {
    use gscore_model::{
        BeatEffect, BeatIndex, BeatPosition, MeasureIndex, Rasgueado, StaffIndex, TrackIndex,
        VoiceIndex,
    };
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/basic/note_lengths.gp");
    let mut song = import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .song;
    let at = BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let read = |song: &gscore_model::Song, format| {
        let bytes = export_to_bytes(song, format).unwrap();
        let back = import_guitar_pro_from_bytes(&bytes).unwrap().song;
        back.beat(at).unwrap().rasgueado()
    };
    let every = Rasgueado::PATTERNS.into_iter().chain([Rasgueado::Plain]);
    for pattern in every {
        let effect = BeatEffect::Rasgueado(Some(pattern));
        let _ = song.set_beat_effect(at, effect).unwrap();
        assert_eq!(read(&song, FileFormat::Gp), Some(pattern));
        // Guitar Pro 5 has the sign only.
        assert_eq!(read(&song, FileFormat::Gp5), Some(Rasgueado::Plain));
    }
}

#[test]
fn a_tempos_label_reads_back_wherever_it_stands() {
    use gscore_model::MeasureIndex;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/basic/note_lengths.gp");
    let mut song = import_guitar_pro_from_bytes(&std::fs::read(path).unwrap())
        .unwrap()
        .song;
    // At the song's start, at a bar's start, on a beat and where no beat starts.
    let places = [(0, 0.0), (1, 0.0), (1, 0.5), (1, 0.437)];
    for (bar, position) in places {
        let at = MeasureIndex::new(bar);
        let _ = song.set_tempo_point(at, position, 77, true).unwrap();
        let label = format!("poco <rit.> {bar} & {position}");
        let hidden = position == 0.437;
        let _ = song.set_tempo_sign(at, position, &label, hidden).unwrap();
    }
    let bytes = export_to_bytes(&song, FileFormat::Gp).unwrap();
    let read = import_guitar_pro_from_bytes(&bytes).unwrap().song;
    assert_eq!(read.tempo_changes(), song.tempo_changes());
    assert_eq!(read.tempo_label(), "poco <rit.> 0 & 0");
    let labels = read.tempo_changes().into_iter();
    let labels = labels.filter(|change| !change.label.is_empty());
    assert!(labels.count() >= places.len() - 1);
}

/// Two points right beside each other are a jump on one beat: a Guitar Pro 7 file keeps both,
/// before a bar line as well as inside a bar.
#[test]
fn both_points_of_a_jump_are_kept() {
    use gscore_model::{MeasureIndex, MixPoint, MixTarget, TrackIndex};

    let bytes = include_bytes!("../../../testdata/basic/note_lengths.gp");
    let mut song = import_guitar_pro_from_bytes(bytes).unwrap().song;
    let places = [(2, 0.998), (3, 0.0), (5, 0.498), (5, 0.5)];
    for (number, (bar, position)) in (0_u8..).zip(places) {
        let bar = MeasureIndex::new(bar);
        let point = MixPoint {
            position,
            target: MixTarget::Volume,
            value: 40 + number * 20,
            gradual: true,
        };
        let _ = song.set_mix_point(TrackIndex::new(0), bar, point).unwrap();
        let _ = song.set_master_point(bar, point).unwrap();
        let tempo = 100 + u32::from(number) * 20;
        let _ = song.set_tempo_point(bar, position, tempo, true).unwrap();
    }
    let read = |song: &gscore_model::Song| {
        let place = |position: f32| (position * 1000.0).round();
        let track: Vec<_> = (0..8)
            .flat_map(|bar| {
                let points = song.mix_points(TrackIndex::new(0), MeasureIndex::new(bar));
                points.into_iter().map(move |p| (bar, p))
            })
            .map(|(bar, p)| (bar, place(p.position), p.value, p.gradual))
            .collect();
        let master: Vec<_> = song
            .master_points(MixTarget::Volume)
            .iter()
            .map(|(bar, p)| (bar.get(), place(p.position), p.value, p.gradual))
            .collect();
        let tempos: Vec<_> = song
            .tempo_changes()
            .iter()
            .filter(|c| (1..8).contains(&c.measure.get()))
            .map(|c| (c.measure.get(), c.place, c.tempo, c.gradual))
            .collect();
        (track, master, tempos)
    };
    let before = read(&song);
    assert_eq!(
        [before.0.len(), before.1.len(), before.2.len()],
        [4; 3],
        "{before:?}"
    );
    let saved = export_to_bytes(&song, FileFormat::Gp).unwrap();
    let back = import_guitar_pro_from_bytes(&saved).unwrap().song;
    assert_eq!(read(&back), before);
}
