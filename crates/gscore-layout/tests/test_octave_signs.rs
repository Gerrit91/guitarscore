//! Octave signs: one line over all the beats they are for, and notes written lower or higher
//! under them.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{ColorToken, DrawOp, Glyph, Layout};
use gscore_model::{
    BeatEffect, BeatIndex, BeatPosition, MeasureIndex, OctaveSign, Song, StaffIndex, TrackIndex,
    TrackStaves, VoiceIndex, testing,
};

const SPACE: f32 = 1.0;

fn at(measure: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

/// Two bars of quarters on string 1, higher in the second bar, the beats `signed` (counted
/// over both bars) under `sign`.
fn song(sign: OctaveSign, signed: std::ops::Range<usize>) -> Song {
    let notes: Vec<_> = (0..8)
        .map(|beat| (beat / 4, beat % 4, 1, if beat == 6 { 17 } else { 12 }))
        .collect();
    let mut song = common::with_notes(testing::song(&[testing::GUITAR_6], 2).unwrap(), &notes);
    for beat in signed {
        let _ = song
            .set_beat_effect(at(beat / 4, beat % 4), BeatEffect::Octave(Some(sign)))
            .unwrap();
    }
    song
}

/// Where a text stands.
fn labels_at(layout: &Layout, label: &str) -> Vec<(f32, f32)> {
    let at = |op: &DrawOp| match op {
        DrawOp::Text { text, at, .. } if text == label => Some((at.x, at.y)),
        _ => None,
    };
    layout.ops.iter().filter_map(at).collect()
}

fn labels(layout: &Layout, label: &str) -> usize {
    let is = |op: &&DrawOp| matches!(op, DrawOp::Text { text, .. } if text == label);
    layout.ops.iter().filter(is).count()
}

/// A line: left, right and height of a level one; place, start and end of an upright one.
type Line = (f32, f32, f32);

/// The lines of the annotations: level ones and upright ones.
fn lines(layout: &Layout) -> (Vec<Line>, Vec<Line>) {
    let (mut level, mut upright) = (Vec::new(), Vec::new());
    for op in &layout.ops {
        if let DrawOp::Line {
            from,
            to,
            color: ColorToken::Annotation,
            ..
        } = op
        {
            if (from.y - to.y).abs() < 0.001 {
                level.push((from.x, to.x, from.y));
            } else {
                upright.push((from.x, from.y, to.y));
            }
        }
    }
    (level, upright)
}

fn heads(layout: &Layout) -> Vec<(f32, f32)> {
    let mut heads: Vec<_> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::NoteheadBlack,
                at,
                ..
            } => Some((at.x, at.y)),
            _ => None,
        })
        .collect();
    heads.sort_by(|a, b| a.0.total_cmp(&b.0));
    heads
}

fn staff_top(layout: &Layout) -> f32 {
    layout.places.systems[0].notation_top.unwrap()
}

#[test]
fn one_line_goes_over_all_the_beats_and_the_barline() {
    for sign in OctaveSign::ALL {
        let laid = common::layout(&song(sign, 1..7), 0);
        let (level, upright) = lines(&laid);
        assert_eq!(labels(&laid, sign.label()), 1, "{sign:?}");
        // One hook at the end, towards the notes.
        assert_eq!(upright.len(), 1, "{sign:?}: {upright:?}");
        let (end, from, to) = upright[0];
        assert_eq!(to < from, sign.below(), "{sign:?}");
        // One height, also where only the second bar has the high note.
        assert!(level.iter().all(|line| (line.2 - from).abs() < 0.001));
        // From the second note to past the seventh, before the eighth.
        let heads = heads(&laid);
        assert_eq!(heads.len(), 8);
        let start = level.iter().map(|line| line.0).fold(f32::MAX, f32::min);
        assert!(heads[0].0 < start && start < heads[2].0);
        assert!(heads[6].0 < end && end < heads[7].0);
        // No gap at the barline.
        let mut level = level;
        level.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!(level.windows(2).all(|pair| pair[1].0 - pair[0].1 < SPACE));
    }
}

#[test]
fn beats_apart_and_other_signs_get_a_line_of_their_own() {
    let mut song = song(OctaveSign::Ottava, 0..2);
    let more = [
        (3, OctaveSign::Ottava),
        (4, OctaveSign::Quindicesima),
        (5, OctaveSign::Quindicesima),
    ];
    for (beat, sign) in more {
        let _ = song
            .set_beat_effect(at(beat / 4, beat % 4), BeatEffect::Octave(Some(sign)))
            .unwrap();
    }
    let laid = common::layout(&song, 0);
    assert_eq!((labels(&laid, "8va"), labels(&laid, "15ma")), (2, 1));
    // One beat alone may have no room for a line.
    assert!(lines(&laid).1.len() >= 2);
}

#[test]
fn notes_are_written_the_other_way_and_the_tab_stays() {
    let plain = common::layout(&song(OctaveSign::Ottava, 0..0), 0);
    let frets = |layout: &Layout| labels(layout, "12");
    for (sign, down) in [
        (OctaveSign::Ottava, 3.5),
        (OctaveSign::OttavaBassa, -3.5),
        (OctaveSign::Quindicesima, 7.0),
        (OctaveSign::QuindicesimaBassa, -7.0),
    ] {
        let laid = common::layout(&song(sign, 1..7), 0);
        let (before, after) = (heads(&plain), heads(&laid));
        for (beat, (before, after)) in before.iter().zip(&after).enumerate() {
            let moved = (after.1 - staff_top(&laid)) - (before.1 - staff_top(&plain));
            let expected = if (1..7).contains(&beat) { down } else { 0.0 };
            assert!((moved - expected).abs() < 0.01, "{sign:?} {beat}: {moved}");
        }
        assert_eq!(frets(&laid), frets(&plain));
    }
}

#[test]
fn a_grace_note_is_written_under_the_sign_of_its_beat() {
    let mut song = testing::song_with_grace_beat().unwrap();
    let heads = |song: &Song| {
        let laid = common::layout(song, 0);
        let black = heads(&laid);
        (black[0].1 - staff_top(&laid), black[1].1 - staff_top(&laid))
    };
    let before = heads(&song);
    let _ = song
        .set_beat_effect(at(0, 1), BeatEffect::Octave(Some(OctaveSign::Ottava)))
        .unwrap();
    assert_eq!(song.octave_at(at(0, 0)), Some(OctaveSign::Ottava));
    let after = heads(&song);
    assert!((after.0 - before.0 - 3.5).abs() < 0.01);
    assert!((after.1 - before.1 - 3.5).abs() < 0.01);
}

#[test]
fn bar_numbers_stand_clear_over_the_sign() {
    // Up to the barline, over it, and from the first beat on; on the staff alone too.
    for signed in [1..4, 2..6, 4..7, 0..8] {
        for tab in [true, false] {
            let mut song = song(OctaveSign::Ottava, signed.clone());
            if !tab {
                let _ = song
                    .set_track_staves(TrackIndex::new(0), TrackStaves::NOTATION_ONLY)
                    .unwrap();
            }
            let laid = common::layout(&song, 0);
            let (level, upright) = lines(&laid);
            let (_, line, hook) = upright[0];
            let sign = labels_at(&laid, "8va")[0].0;
            let (left, right) = level.iter().fold((sign, sign), |(left, right), own| {
                (left.min(own.0), right.max(own.1))
            });
            for number in ["1", "2"] {
                let (x, y) = *labels_at(&laid, number).first().unwrap();
                let beside = x > right + 0.3 || x + 0.7 < left - 0.3;
                let clear = y < line - 0.3 || y - 0.9 > hook + 0.3;
                assert!(
                    beside || clear,
                    "{signed:?} {number}: {x} {y}, {left}-{right} {line}"
                );
            }
        }
    }
}
