//! Performance budget for the structured song diff (A7).

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]

use std::time::{Duration, Instant};

use gscore_model::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, Song, StaffIndex, StringNumber, TrackIndex,
    VoiceIndex,
};

fn build_song() -> Song {
    let mut song = Song::new_score().expect("a new score");
    for _ in 1..8 {
        let at = TrackIndex::new(song.track_count());
        let _ = song.insert_track(at).expect("insert a track");
    }
    for _ in 1..300 {
        let at = MeasureIndex::new(song.measure_count());
        let _ = song.insert_measure(at).expect("insert a measure");
    }
    song
}

#[test]
fn two_300_bar_8_track_songs_diff_under_200ms_in_release() {
    let before = build_song();
    let mut after = before.clone();
    let at = BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(299),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let _ = after
        .set_note(
            at,
            StringNumber::new(1).expect("string 1"),
            Fret::new(5).expect("fret 5"),
        )
        .expect("set a note");
    let start = Instant::now();
    let result = gscore_model::diff(&before, &after);
    let elapsed = start.elapsed();
    std::hint::black_box(&result);
    assert!(!result.is_empty());
    let limit = if cfg!(debug_assertions) {
        Duration::from_secs(10)
    } else {
        Duration::from_millis(200)
    };
    assert!(
        elapsed < limit,
        "diffing two 300-bar, 8-track songs took {elapsed:?}, limit {limit:?}"
    );
}
