//! Tests for the structured song diff.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    unused_must_use
)]

use super::*;
use crate::Song;
use crate::test_support::{self, GUITAR_6};
use crate::{
    BeatChange, BeatIndex, BeatPosition, Direction, EmbeddedSyncPoint, Feel, Fermata, Fret,
    MeasureIndex, NoteEffect, Repeat, ScaleScope, ScoreView, SoundEntry, SoundSwitch, StaffIndex,
    StringNumber, SystemBreak, TrackColor, TrackIndex, TrackStaves, ViewTrack, VoiceIndex,
};

fn wrap(inner: gscore_gp::Song) -> Song {
    crate::interop::from_gp(inner).unwrap()
}

fn at(measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

/// A one-track song with one whole note (string 1) per bar at the given frets.
fn bar_song(frets: &[i16]) -> Song {
    let measures = frets
        .iter()
        .map(|&fret| test_support::measure((4, 4), vec![vec![test_support::beat(1, &[(1, fret)])]]))
        .collect();
    wrap(test_support::song(vec![test_support::track(
        "Guitar", GUITAR_6, measures,
    )]))
}

/// A one-track song of `count` filled rests.
fn rest_bars(count: usize) -> Song {
    let measures = (0..count)
        .map(|_| {
            test_support::measure(
                (4, 4),
                vec![vec![
                    test_support::rest(4),
                    test_support::rest(4),
                    test_support::rest(4),
                    test_support::rest(4),
                ]],
            )
        })
        .collect();
    wrap(test_support::song(vec![test_support::track(
        "Guitar", GUITAR_6, measures,
    )]))
}

/// A song with named tracks, each a row of whole notes at the given frets.
fn named_song(tracks: &[(&str, &[i16])]) -> Song {
    let tracks = tracks
        .iter()
        .map(|&(name, frets)| {
            let measures = frets
                .iter()
                .map(|&fret| {
                    test_support::measure((4, 4), vec![vec![test_support::beat(1, &[(1, fret)])]])
                })
                .collect();
            test_support::track(name, GUITAR_6, measures)
        })
        .collect();
    wrap(test_support::song(tracks))
}

/// The matched track diff of a one-track song pair.
fn only_matched(diff: &SongDiff) -> &TrackDiff {
    match diff.tracks.first() {
        Some(track @ TrackDiff::Matched { .. }) => track,
        other => panic!("expected a matched track, got {other:#?}"),
    }
}

#[test]
fn a_song_does_not_differ_from_itself() {
    let song = Song::new_score().unwrap();
    let diff = diff(&song, &song);
    assert!(diff.is_empty(), "{diff:#?}");
    assert!(diff.track_pairings().len() == song.track_count());
}

#[test]
fn fractions_reduce_and_handle_zero_denominators() {
    assert_eq!(
        Fraction::new(2, 4),
        Fraction {
            numerator: 1,
            denominator: 2
        }
    );
    assert_eq!(
        Fraction::new(3, 0),
        Fraction {
            numerator: 0,
            denominator: 1
        }
    );
    assert_eq!(Fraction::new(0, 0).numerator, 0);
}

mod bars;
mod beats;
mod song;
mod summaries;
mod tracks;
