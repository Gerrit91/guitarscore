use super::*;
use gscore_model::testing::{self, GUITAR_6, TestNote};

/// A GP8 sync point on `bar` (its first pass) at `seconds` into the audio.
fn gp8(bar: i32, position: f32, seconds: f64, tempos: Option<(f64, f64)>) -> EmbeddedSyncPoint {
    EmbeddedSyncPoint {
        bar,
        position,
        bar_index: bar,
        bar_occurrence: 0,
        modified_tempo: tempos.map(|tempos| tempos.0),
        original_tempo: tempos.map(|tempos| tempos.1),
        frame_offset: Some((seconds * 44_100.0).round() as i64),
    }
}

fn backed(song: &Song, padding: i64, points: &[EmbeddedSyncPoint]) -> Song {
    testing::with_backing_track(
        song,
        vec![0; 16],
        "Content/Assets/take.ogg",
        true,
        padding,
        points,
    )
}

/// Where bar `measure` starts at the written tempo, in microseconds.
fn written(sequence: &Sequence, measure: usize) -> i64 {
    sequence.tempo.micros_at(sequence.measures[measure].start) as i64
}

#[test]
fn a_backing_track_opens_linked_with_its_sync_points() {
    let song = testing::song(&[GUITAR_6], 4).unwrap();
    let song = backed(&song, 0, &[gp8(2, 0.0, 5.0, None), gp8(0, 0.0, 1.0, None)]);
    let state = imported(&song).expect("linked");
    assert_eq!(
        state.source,
        Some(MediaSource::Embedded {
            name: "take.ogg".to_owned()
        })
    );
    assert!(state.enabled);
    let points: Vec<(usize, usize, i64, bool)> = state
        .points
        .iter()
        .map(|point| (point.measure, point.beat, point.media_micros, point.auto))
        .collect();
    assert_eq!(
        points,
        vec![(0, 0, 1_000_000, false), (2, 0, 5_000_000, false)]
    );
    // A song without one opens without media.
    assert!(imported(&testing::song(&[GUITAR_6], 4).unwrap()).is_none());
}

/// Guitar Pro's mixer says whether the audio is heard alone, or not at all.
#[test]
fn a_backing_track_opens_soloed_or_muted_as_the_file_says() {
    let song = testing::song(&[GUITAR_6], 2).unwrap();
    for (state, level) in [
        ("Default", (false, false)),
        ("Solo", (false, true)),
        ("Mute", (true, false)),
    ] {
        let mut gp = gscore_model::interop::as_gp(&backed(&song, 0, &[])).clone();
        gp.gpif_backing_track = Some(format!(
            "<BackingTrack><PlaybackState>{state}</PlaybackState></BackingTrack>"
        ));
        let media = imported(&gscore_model::interop::from_gp(gp).unwrap()).unwrap();
        let recording = media.recording;
        assert_eq!((recording.muted, recording.soloed), level, "{state}");
        assert_eq!(media.heard().song, state != "Solo", "{state}");
    }
}

#[test]
fn the_padding_is_taken_off_and_broken_points_are_left_out() {
    let song = testing::song(&[GUITAR_6], 4).unwrap();
    let mut late = gp8(3, 0.0, 2.0, None);
    late.bar_index = 9; // no such bar
    let mut unframed = gp8(1, 0.0, 3.0, None);
    unframed.frame_offset = None;
    let backwards = gp8(2, 0.0, 0.2, None); // before bar 1 in the recording
    let song = backed(
        &song,
        22_050,
        &[gp8(0, 0.0, 1.0, None), late, unframed, backwards],
    );
    let state = imported(&song).unwrap();
    assert_eq!(state.points.len(), 1);
    assert_eq!(state.points[0].media_micros, 500_000);
}

#[test]
fn a_point_inside_a_bar_goes_to_its_beat() {
    let notes: &[TestNote<'_>] = &[TestNote::new(1, 0)];
    let song = testing::song_with_notes(&[(4, notes), (4, notes), (4, notes), (4, notes)]).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let quarter = sequence.tempo.micros_at(sequence.measures[0].end) as i64 / 4;
    // Half way through the bar: the third quarter, at 2 s.
    let song = backed(&song, 0, &[gp8(0, 0.5, 2.0, None)]);
    let state = imported(&song).unwrap();
    assert_eq!(state.points[0].beat, 2);
    assert_eq!(state.points[0].media_micros, 2_000_000);
    // A little after a beat's start: moved back to it by the written tempo.
    let song = backed(&song, 0, &[gp8(0, 0.3, 2.0, None)]);
    let state = imported(&song).unwrap();
    assert_eq!(state.points[0].beat, 1);
    let into = (0.3 * 4.0 - 1.0) * quarter as f64;
    assert!((state.points[0].media_micros - (2_000_000 - into.round() as i64)).abs() < 2);
}

#[test]
fn the_tempo_after_the_last_point_becomes_a_point_at_the_last_bar() {
    let song = testing::song(&[GUITAR_6], 4).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    let written_bpm = bpm_at(&sequence.tempo, 0);
    // One point, the recording 10 % faster than written.
    let song = backed(
        &song,
        0,
        &[gp8(0, 0.0, 1.0, Some((written_bpm * 1.1, written_bpm)))],
    );
    let state = imported(&song).unwrap();
    assert_eq!(state.points.len(), 2);
    let tail = state.points[1];
    assert_eq!((tail.measure, tail.auto), (3, true));
    let expected = 1_000_000.0 + written(&sequence, 3) as f64 / 1.1;
    assert!(
        (tail.media_micros as f64 - expected).abs() < 2.0,
        "{tail:?}"
    );
}

#[test]
fn saved_sync_points_play_as_ours_and_open_again_the_same() {
    let song = testing::song(&[GUITAR_6], 6).unwrap();
    let song = backed(&song, -4_410, &[gp8(0, 0.0, 1.0, None)]);
    let sequence = Sequence::new(&song, None).unwrap();
    let mut state = imported(&song).unwrap();
    // Corrected here: bar 3 later, bar 5 placed.
    state.points = vec![
        MediaPoint {
            measure: 0,
            beat: 0,
            occurrence: 0,
            media_micros: 1_000_000,
            auto: false,
        },
        MediaPoint {
            measure: 2,
            beat: 0,
            occurrence: 0,
            media_micros: 5_300_000,
            auto: false,
        },
        MediaPoint {
            measure: 4,
            beat: 0,
            occurrence: 0,
            media_micros: 9_100_000,
            auto: true,
        },
    ];
    assert!(same_map(&song, &sequence, &state));
    let saved = song.with_embedded_sync_points(&exported(&song, &state).unwrap());
    let again = imported(&saved).unwrap();
    let times: Vec<(usize, i64)> = again
        .points
        .iter()
        .map(|point| (point.measure, point.media_micros))
        .collect();
    // The tail's tempo is the last segment's, which playback continues anyway: no extra
    // point. Frames are whole 1/44,100 s.
    assert_eq!(times.len(), 3, "{times:?}");
    for ((measure, micros), point) in times.iter().zip(&state.points) {
        assert_eq!(*measure, point.measure);
        assert!(
            (micros - point.media_micros).abs() <= 23,
            "{micros} vs {point:?}"
        );
    }
}

#[test]
fn only_the_songs_own_backing_track_is_written() {
    let song = testing::song(&[GUITAR_6], 4).unwrap();
    let local = MediaState {
        source: Some(MediaSource::Local {
            path: "/tmp/take.wav".to_owned(),
            name: "take.wav".to_owned(),
        }),
        ..MediaState::default()
    };
    // No backing track in the file.
    assert!(exported(&song, &local).is_none());
    // A backing track, but a separate recording linked: the file keeps its own points.
    let song = backed(&song, 0, &[gp8(0, 0.0, 1.0, None)]);
    assert!(exported(&song, &local).is_none());
}
