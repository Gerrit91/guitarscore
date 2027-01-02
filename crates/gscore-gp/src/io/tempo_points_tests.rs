//! Tempo changes within a song, from and to every format.
#![allow(clippy::indexing_slicing, clippy::expect_used)]

use crate::model::{MixTableChange, MixTableItem, Song};

/// Four 4/4 bars of quarter notes with these tempo changes, as a GP5 file has them:
/// `(bar, beat, tempo, how many quarter notes it takes)`.
fn gp5_song(changes: &[(usize, usize, u16, u8)]) -> Song {
    let mut song = Song {
        measure_headers: vec![Default::default(); 4],
        channels: vec![Default::default()],
        ..Default::default()
    };
    let beat = crate::model::Beat {
        status: crate::model::BeatStatus::Rest,
        ..Default::default()
    };
    let voice = crate::model::Voice {
        beats: vec![beat; 4],
        ..Default::default()
    };
    let measure = crate::model::Measure {
        voices: vec![voice],
        ..Default::default()
    };
    song.tracks = vec![crate::model::Track {
        measures: vec![measure; 4],
        ..Default::default()
    }];
    for &(bar, beat, tempo, duration) in changes {
        song.tracks[0].measures[bar].voices[0].beats[beat]
            .effect
            .mix_table_change = Some(MixTableChange {
            tempo: Some(MixTableItem {
                value: tempo,
                duration,
                all_tracks: false,
            }),
            tempo_name: "rit.".to_owned(),
            hide_tempo: true,
            ..Default::default()
        });
    }
    let mut read = Song::default();
    read.read_gp5(&song.write((5, 1, 0), None).expect("written"))
        .expect("read");
    read
}

fn through(song: &Song, version: (u8, u8, u8)) -> Song {
    let mut read = Song::default();
    match version.0 {
        3 => read.read_gp3(&song.write(version, None).expect("written")),
        4 => read.read_gp4(&song.write(version, None).expect("written")),
        5 => read.read_gp5(&song.write(version, None).expect("written")),
        _ => read.read_gp(&song.write_gp().expect("written")),
    }
    .expect("read");
    read
}

/// Every tempo change: its place in quarter notes, its tempo, and whether it is gradual.
fn points(song: &Song) -> Vec<(f64, i32, bool)> {
    let points = song.tempo_points().into_iter().filter(|p| p.tick > 0);
    points
        .map(|point| (point.tick as f64 / 960.0, point.tempo, point.gradual))
        .collect()
}

#[test]
fn a_tempo_change_survives_every_format_wherever_it_is() {
    // At a bar's start, inside a bar, and gradual ones: one that ends on a beat, one that
    // ends at a bar's start.
    let song = gp5_song(&[(1, 0, 90, 0), (1, 2, 100, 0), (2, 1, 60, 2), (3, 0, 150, 4)]);
    let expected = [
        (4.0, 90, false),
        (6.0, 100, false),
        (9.0, 100, true),
        (11.0, 60, false),
        (12.0, 60, true),
        (16.0, 150, false),
    ];
    assert_eq!(points(&song), expected, "read from GP5");
    for version in [(7, 0, 0), (5, 1, 0), (5, 0, 0), (4, 0, 6), (3, 0, 0)] {
        let read = through(&song, version);
        assert_eq!(points(&read), expected, "{version:?}");
        assert_eq!(
            points(&through(&read, (7, 0, 0))),
            expected,
            "{version:?} to 7"
        );
    }
}

#[test]
fn a_tempos_name_and_whether_it_is_hidden_survive() {
    let song = gp5_song(&[(1, 0, 90, 0), (2, 1, 60, 2)]);
    let mut named = song.clone();
    named.gpif_tempo_text = Some("Adagio".to_owned());
    named.tempo_name = "Adagio".to_owned();
    named.hide_tempo = true;
    for version in [(7, 0, 0), (5, 1, 0)] {
        let read = through(&named, version);
        assert_eq!(read.tempo_name, "Adagio", "{version:?}");
        assert_eq!(
            read.gpif_tempo_text.as_deref(),
            Some("Adagio"),
            "{version:?}"
        );
        assert!(read.hide_tempo, "{version:?}");
        let marks: Vec<(String, bool)> = read
            .tempo_points()
            .into_iter()
            .filter(|point| point.tick == 4 * 960 || point.tick == 9 * 960)
            .map(|point| (point.name, point.hidden))
            .collect();
        assert_eq!(marks, vec![("rit.".to_owned(), true); 2], "{version:?}");
    }
}

#[test]
fn a_change_on_the_first_beat_is_the_songs_tempo() {
    let song = gp5_song(&[(0, 0, 75, 0)]);
    assert_eq!(song.tempo, 75);
    assert_eq!(points(&song), []);
}

/// The second number of a GP7 tempo is the note it counts: "80 3" is dotted quarters.
#[test]
fn a_gp7_tempo_counts_the_note_the_file_names() {
    let song = gp5_song(&[(1, 0, 90, 0)]);
    let xml = song.write_gpif().expect("written");
    for (unit, quarters) in [(1, 40), (2, 80), (3, 120), (4, 160), (5, 240)] {
        let written = xml.replace("90 2", &format!("80 {unit}"));
        let mut read = Song::default();
        read.read_gpif_xml(&written).expect("read");
        assert_eq!(points(&read), [(4.0, quarters, false)], "unit {unit}");
    }
}

/// The song's tempo was the last change of the whole first bar.
#[test]
fn a_later_change_in_the_first_bar_is_not_the_songs_tempo() {
    let read = through(&gp5_song(&[(0, 2, 60, 0)]), (7, 0, 0));
    assert_eq!(read.tempo, 120);
    assert_eq!(points(&read), [(2.0, 60, false)]);
}

/// A song from before the changes were moved to the bars, as an old link holds it.
#[test]
fn changes_still_in_the_mix_tables_are_moved_to_where_the_model_has_them() {
    let mut song = gp5_song(&[]);
    let change = |value, duration| {
        let tempo = MixTableItem {
            value,
            duration,
            all_tracks: false,
        };
        let volume = tempo.clone();
        Some(MixTableChange {
            tempo: Some(tempo),
            volume: Some(MixTableItem { value: 4, ..volume }),
            ..Default::default()
        })
    };
    let bars = &mut song.tracks[0].measures;
    bars[1].voices[0].beats[0].effect.mix_table_change = change(90, 0);
    bars[2].voices[0].beats[0].effect.mix_table_change = change(60, 4);
    song.import_mix_tables();
    let expected = [(4.0, 90, false), (8.0, 90, true), (12.0, 60, false)];
    assert_eq!(points(&song), expected);
    assert_eq!(song.tracks[0].measures[1].mix_points.len(), 1);
    // Once is enough.
    let moved = song.clone();
    song.import_mix_tables();
    assert_eq!(song.tempo_points(), moved.tempo_points());
    assert_eq!(song.tracks[0].measures, moved.tracks[0].measures);
}

/// Its end was overwritten by the next change, so it moved towards that one.
#[test]
fn a_gradual_change_reaches_its_tempo_where_the_next_change_starts() {
    let song = gp5_song(&[(1, 0, 60, 2), (1, 2, 90, 1), (1, 3, 150, 1), (2, 0, 70, 0)]);
    let expected = [
        (4.0, 120, true),
        (6.0, 60, true),
        (7.0, 90, true),
        (8.0, 150, false),
        (8.0, 70, false),
    ];
    assert_eq!(points(&song), expected);
    for version in [(7, 0, 0), (5, 1, 0), (4, 0, 6), (3, 0, 0)] {
        assert_eq!(points(&through(&song, version)), expected, "{version:?}");
    }
}

/// Where a gradual change ends and the next starts: one mark when both have that tempo, two
/// when they do not, in a bar and at a bar line, through a save too.
#[test]
fn gradual_changes_one_after_the_other_keep_every_tempo() {
    let marks = |song: &Song| -> Vec<(i64, i32, bool)> {
        // Saved, the song's own tempo is a mark at its start.
        let points = song.tempo_points().into_iter().filter(|p| p.tick > 0);
        points.map(|p| (p.tick, p.tempo, p.gradual)).collect()
    };
    for beat in [0, 2] {
        let at = |quarter: i64| (4 + quarter + i64::try_from(beat).unwrap_or(0)) * 960;
        // To 90 within four quarters, then at once 60, then to 40 within two.
        let next = if beat == 0 { (2, 0) } else { (2, 2) };
        let song = gp5_song(&[(1, beat, 90, 4), (next.0, next.1, 60, 0)]);
        let found = marks(&song);
        assert!(found.contains(&(at(4), 90, false)), "{found:?}");
        assert!(found.contains(&(at(4), 60, false)), "{found:?}");
        assert_eq!(marks(&through(&song, (7, 0, 0))), found, "beat {beat}");

        // To 90 within four quarters, and from there on to 60.
        let song = gp5_song(&[(1, beat, 90, 4), (next.0, next.1, 60, 2)]);
        let found = marks(&song);
        let there: Vec<_> = found.iter().filter(|mark| mark.0 == at(4)).collect();
        assert_eq!(there, [&(at(4), 90, true)], "beat {beat}");
        assert_eq!(marks(&through(&song, (7, 0, 0))), found, "beat {beat}");
    }
}

/// The first track rests for the whole bar: the change goes on a beat of another track that
/// starts there, and two at one place on two beats.
#[test]
fn a_tempo_change_is_written_where_it_is_when_the_first_track_rests() {
    let mut song = gp5_song(&[(1, 2, 90, 0), (2, 1, 70, 2), (2, 3, 60, 0)]);
    let mut resting = song.tracks[0].clone();
    for measure in &mut resting.measures {
        measure.voices[0].beats.truncate(1);
        let beat = &mut measure.voices[0].beats[0];
        beat.duration.value = 1;
        beat.effect.mix_table_change = None;
    }
    song.tracks.insert(0, resting);
    let marks = |song: &Song| -> Vec<(i64, i32, bool)> {
        let points = song.tempo_points().into_iter().filter(|p| p.tick > 0);
        points.map(|p| (p.tick, p.tempo, p.gradual)).collect()
    };
    let written = marks(&song);
    assert!(written.contains(&(6 * 960, 90, false)), "{written:?}");
    assert!(written.contains(&(11 * 960, 70, false)), "{written:?}");
    assert!(written.contains(&(11 * 960, 60, false)), "{written:?}");
    for version in [(3, 0, 0), (4, 0, 6), (5, 1, 0)] {
        assert_eq!(marks(&through(&song, version)), written, "{version:?}");
    }
}

/// At once to 120 and from there gradually to 80: two changes at one place, on two tracks.
#[test]
fn a_gradual_change_from_a_tempo_of_its_own_keeps_it() {
    let mut song = gp5_song(&[(1, 0, 90, 0), (2, 0, 80, 2)]);
    song.measure_headers[2].tempo = 120;
    song.tracks.push(song.tracks[0].clone());
    let marks = |song: &Song| -> Vec<(i64, i32, bool)> {
        let points = song.tempo_points().into_iter().filter(|p| p.tick > 0);
        points.map(|p| (p.tick, p.tempo, p.gradual)).collect()
    };
    let written = marks(&song);
    assert!(written.contains(&(8 * 960, 120, true)), "{written:?}");
    for version in [(3, 0, 0), (4, 0, 6), (5, 1, 0)] {
        assert_eq!(marks(&through(&song, version)), written, "{version:?}");
    }
}
