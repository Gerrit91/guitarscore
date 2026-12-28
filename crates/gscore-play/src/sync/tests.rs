#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use gscore_model::{BeatIndex, EmbeddedSyncPoint, MeasureIndex, TimeSignature};

use super::*;
use crate::{MeasureSpan, TimedEvent};

fn sequence(tempo: TempoMap, bars: u64) -> Sequence {
    Sequence {
        tracks: Vec::new(),
        events: Vec::<TimedEvent>::new(),
        tempo,
        measures: (0..bars)
            .map(|bar| MeasureSpan {
                measure: MeasureIndex::new(bar as usize),
                start: bar * 4 * u64::from(PPQ),
                end: (bar + 1) * 4 * u64::from(PPQ),
                pause: 0,
                holds: Vec::new(),
                lead: 0,
                signature: TimeSignature::new(4, 4).expect("4/4"),
            })
            .collect(),
        end: bars * 4 * u64::from(PPQ),
        skipped_notes: 0,
        degraded_pitch_bends: 0,
        performance: Default::default(),
    }
}

fn close(actual: u64, expected: u64, tolerance: u64) {
    assert!(
        actual.abs_diff(expected) <= tolerance,
        "{actual} differs from {expected} by more than {tolerance}"
    );
}

#[test]
fn anchors_and_an_initial_offset_convert_both_ways() {
    let sequence = sequence(TempoMap::new(120), 2);
    let sync = MediaSync::from_ticks(
        &sequence,
        &[
            TickAnchor {
                tick: 0,
                media_micros: 2_000_000,
            },
            TickAnchor {
                tick: 4 * u64::from(PPQ),
                media_micros: 4_000_000,
            },
            TickAnchor {
                tick: 8 * u64::from(PPQ),
                media_micros: 10_000_000,
            },
        ],
    )
    .expect("a valid map");
    assert_eq!(sync.media_micros_at(0), 2_000_000);
    assert_eq!(sync.media_micros_at(4 * u64::from(PPQ)), 4_000_000);
    assert_eq!(sync.media_micros_at(8 * u64::from(PPQ)), 10_000_000);
    close(
        sync.tick_at(6_000_000),
        4 * u64::from(PPQ) + 4 * u64::from(PPQ) / 3,
        2,
    );
    // Before the first anchor's media time the score stays at its start.
    assert_eq!(sync.tick_at(0), 0);
}

#[test]
fn written_tempo_changes_and_holds_keep_their_relative_sizes() {
    let mut tempo = TempoMap::new(120);
    tempo.set(2 * u64::from(PPQ), 60);
    tempo.pause(4 * u64::from(PPQ), 500_000);
    let sequence = sequence(tempo, 1);
    // Written duration: 1 s + 2 s + 0.5 s hold. Media duration is twice that.
    let sync = MediaSync::from_ticks(
        &sequence,
        &[
            TickAnchor {
                tick: 0,
                media_micros: 0,
            },
            TickAnchor {
                tick: 4 * u64::from(PPQ),
                media_micros: 7_000_000,
            },
        ],
    )
    .expect("a valid map");
    assert_eq!(sync.media_micros_at(2 * u64::from(PPQ)), 2_000_000);
    assert_eq!(sync.media_micros_at(4 * u64::from(PPQ)), 7_000_000);
    close(sync.tick_at(2_000_000), 2 * u64::from(PPQ), 2);
}

#[test]
fn the_last_segments_tempo_continues_after_the_last_anchor() {
    let sequence = sequence(TempoMap::new(120), 2);
    let sync = MediaSync::from_ticks(
        &sequence,
        &[
            TickAnchor {
                tick: 0,
                media_micros: 0,
            },
            TickAnchor {
                tick: 4 * u64::from(PPQ),
                media_micros: 4_000_000,
            },
        ],
    )
    .expect("a valid map");
    assert_eq!(sync.media_micros_at(8 * u64::from(PPQ)), 8_000_000);
    close(sync.tick_at(8_000_000), 8 * u64::from(PPQ), 2);
}

#[test]
fn a_first_anchor_after_the_score_start_adds_an_implicit_origin() {
    let sequence = sequence(TempoMap::new(120), 2);
    let sync = MediaSync::from_ticks(
        &sequence,
        &[TickAnchor {
            tick: 4 * u64::from(PPQ),
            media_micros: 10_000_000,
        }],
    )
    .expect("a valid map");
    assert_eq!(
        sync.anchors().first(),
        Some(&TickAnchor {
            tick: 0,
            media_micros: 0
        })
    );
    assert_eq!(sync.media_micros_at(0), 0);
    assert_eq!(sync.media_micros_at(4 * u64::from(PPQ)), 10_000_000);
}

#[test]
fn malformed_or_non_monotonic_anchors_are_rejected() {
    let sequence = sequence(TempoMap::new(120), 2);
    for anchors in [
        vec![
            TickAnchor {
                tick: 0,
                media_micros: 0,
            },
            TickAnchor {
                tick: 0,
                media_micros: 1,
            },
        ],
        vec![
            TickAnchor {
                tick: 0,
                media_micros: 2,
            },
            TickAnchor {
                tick: u64::from(PPQ),
                media_micros: 1,
            },
        ],
        vec![TickAnchor {
            tick: sequence.end.saturating_add(1),
            media_micros: 0,
        }],
    ] {
        assert!(MediaSync::from_ticks(&sequence, &anchors).is_err());
    }
}

#[test]
fn gp8_uses_nested_bar_index_occurrence_and_44100_frames() {
    let mut sequence = sequence(TempoMap::new(120), 3);
    // Played order: bar 0 twice, then bar 1.
    sequence.measures[1].measure = MeasureIndex::new(0);
    sequence.measures[2].measure = MeasureIndex::new(1);
    let point = EmbeddedSyncPoint {
        bar: 99, // The nested BarIndex is the master bar used for synchronization.
        position: 0.5,
        bar_index: 0,
        bar_occurrence: 1,
        modified_tempo: Some(90.0),
        original_tempo: Some(120.0),
        frame_offset: Some(44_100),
    };
    let second = EmbeddedSyncPoint {
        bar: 1,
        position: 0.0,
        bar_index: 1,
        bar_occurrence: 0,
        modified_tempo: None,
        original_tempo: None,
        frame_offset: Some(88_200),
    };
    let sync = MediaSync::from_gp8(&sequence, &[point.clone(), second], 0).expect("a valid map");
    assert_eq!(sync.anchors()[1].tick, 6 * u64::from(PPQ));
    assert_eq!(sync.anchors()[1].media_micros, 1_000_000);
    assert_eq!(sync.anchors()[2].tick, 8 * u64::from(PPQ));
    assert_eq!(sync.anchors()[2].media_micros, 2_000_000);

    let padded = MediaSync::from_gp8(&sequence, &[point], 22_050).expect("padding is subtracted");
    assert_eq!(
        padded.anchors().last().map(|anchor| anchor.media_micros),
        Some(500_000)
    );
}

#[test]
fn beat_points_resolve_and_synchronization_retimes_the_sequence() {
    let song =
        gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("a two-bar song");
    let sequence = Sequence::new(&song, None).expect("a sequence");
    let sync = MediaSync::new(
        &song,
        &sequence,
        &[
            SyncPoint {
                measure: MeasureIndex::new(0),
                beat: BeatIndex::new(0),
                occurrence: 0,
                media_micros: 500_000,
            },
            SyncPoint {
                measure: MeasureIndex::new(1),
                beat: BeatIndex::new(2),
                occurrence: 0,
                media_micros: 4_000_000,
            },
        ],
    )
    .expect("a valid map");
    assert_eq!(sync.anchors()[1].tick, 6 * u64::from(PPQ));
    let warped = sync.synchronize(&sequence);
    assert_ne!(warped.tempo, sequence.tempo);
    assert_eq!(warped.tempo.micros_at(6 * u64::from(PPQ)), 4_000_000);
    assert_eq!(warped.performance.tempo, warped.tempo);
}

#[test]
fn missing_beats_and_frames_return_errors() {
    let song = gscore_model::testing::one_measure().expect("a song");
    let sequence = Sequence::new(&song, None).expect("a sequence");
    assert!(
        MediaSync::new(
            &song,
            &sequence,
            &[SyncPoint {
                measure: MeasureIndex::new(0),
                beat: BeatIndex::new(99),
                occurrence: 0,
                media_micros: 0,
            }],
        )
        .is_err()
    );
    let point = EmbeddedSyncPoint {
        bar: 0,
        position: 0.0,
        bar_index: 0,
        bar_occurrence: 0,
        modified_tempo: None,
        original_tempo: None,
        frame_offset: None,
    };
    assert!(MediaSync::from_gp8(&sequence, &[point], 0).is_err());
}

#[test]
fn a_point_on_a_repeated_pass_lands_in_that_pass() {
    let mut song =
        gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("a two-bar song");
    let _ = song
        .set_repeat(
            MeasureIndex::new(0),
            gscore_model::Repeat {
                start: true,
                end_repeats: Some(1),
                endings: 0,
            },
        )
        .expect("bar 1 repeats");
    let sequence = Sequence::new(&song, None).expect("a sequence");
    let bar = 4 * u64::from(PPQ);
    // Played: bar 1, bar 1 again, bar 2.
    assert_eq!(sequence.measures.len(), 3);
    let point = |occurrence, media_micros| SyncPoint {
        measure: MeasureIndex::new(0),
        beat: BeatIndex::new(1),
        occurrence,
        media_micros,
    };
    let sync = MediaSync::new(&song, &sequence, &[point(0, 500_000), point(1, 3_000_000)])
        .expect("both passes exist");
    let ticks: Vec<u64> = sync.anchors().iter().map(|anchor| anchor.tick).collect();
    assert_eq!(ticks, vec![0, bar / 4, bar + bar / 4]);
    // A third pass is not played.
    assert!(MediaSync::new(&song, &sequence, &[point(2, 500_000)]).is_err());
}

#[test]
fn a_recording_is_matched_against_every_track_muted_or_not() {
    let mut song = gscore_model::testing::song(
        &[
            gscore_model::testing::GUITAR_6,
            gscore_model::testing::BASS_4,
        ],
        2,
    )
    .unwrap();
    let _ = song.set_track_mute(TrackIndex::new(0), true).unwrap();
    let _ = song.set_track_solo(TrackIndex::new(1), true).unwrap();
    // The player leaves the muted track out (and only plays the soloed one)...
    assert_eq!(Sequence::new(&song, None).unwrap().tracks.len(), 1);
    // ...the sync hears both, as the recording has them.
    assert_eq!(sync_sequence(&song).unwrap().tracks.len(), 2);
}
