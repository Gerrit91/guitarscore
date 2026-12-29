//! Second-voice notation and ties across barlines.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{
    ColorToken, DrawOp, Fonts, Glyph, Layout, LayoutOptions, Rgb, Theme, layout_track,
};
use gscore_model::{
    BeatIndex, BeatPosition, Fret, LineScope, MeasureIndex, NoteValue, StringNumber, TrackIndex,
    VoiceIndex, testing,
};

fn at(measure: usize, beat: usize, voice: usize) -> BeatPosition {
    BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(voice),
        beat: BeatIndex::new(beat),
    }
}

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

/// The positions of a glyph in the layout.
fn glyphs(layout: &Layout, glyph: Glyph) -> Vec<(f32, f32)> {
    layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: drawn, at, ..
            } if *drawn == glyph => Some((at.x, at.y)),
            _ => None,
        })
        .collect()
}

/// The tie curves that cross `x`.
fn crossing_curves(layout: &Layout, x: f32) -> usize {
    layout
        .ops
        .iter()
        .filter(|op| match op {
            DrawOp::Curve { from, to, .. } | DrawOp::Slur { from, to, .. } => {
                from.x < x && to.x > x
            }
            _ => false,
        })
        .count()
}

#[test]
fn a_second_voice_is_written_on_the_notation_staff() {
    let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let _ = song
        .set_note(at(0, 0, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .insert_beat(at(0, 0, 1), NoteValue::new(4, 0, None).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(0, 0, 1), string(6), Fret::new(3).unwrap())
        .unwrap();
    let laid = common::layout(&song, 0);
    // Both voices have a quarter note; both are drawn.
    let heads = glyphs(&laid, Glyph::NoteheadBlack);
    assert_eq!(heads.len(), 2);
    assert_ne!(
        heads[0].1, heads[1].1,
        "the voices are at different pitches"
    );
    // They do not collide, so they share the column's center.
    assert!((heads[0].0 - heads[1].0).abs() < 0.01);
}

#[test]
fn colliding_voices_stand_side_by_side() {
    let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    // The same written pitch (A4) on two strings.
    let _ = song
        .set_note(at(0, 0, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .insert_beat(at(0, 0, 1), NoteValue::new(4, 0, None).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(0, 0, 1), string(2), Fret::new(10).unwrap())
        .unwrap();
    let laid = common::layout(&song, 0);
    let heads = glyphs(&laid, Glyph::NoteheadBlack);
    assert_eq!(heads.len(), 2);
    let shift = (heads[1].0 - heads[0].0).abs();
    assert!(
        (1.18..=1.4).contains(&shift),
        "the second voice's head is beside the first's (got {shift})"
    );
}

#[test]
fn a_tie_across_a_barline_is_drawn_on_both_staves() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    // A quarter note on the last beat of bar 1, tied to the first beat of bar 2.
    let _ = song
        .set_note(at(0, 3, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(1, 0, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    let _ = song.set_note_tie(at(1, 0, 0), string(1), true).unwrap();
    let laid = common::layout(&song, 0);
    let boundary = laid.places.measures[1].left;
    // One tie on the notation staff, one on the tab.
    assert_eq!(crossing_curves(&laid, boundary), 2);
}

#[test]
fn a_tie_across_a_system_break_is_split_into_fragments() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let _ = song
        .set_note(at(0, 3, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(1, 0, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    let _ = song.set_note_tie(at(1, 0, 0), string(1), true).unwrap();
    let _ = song
        .set_line_bars(
            LineScope::Track(TrackIndex::new(0)),
            MeasureIndex::new(0),
            0,
            Some(1),
        )
        .unwrap();
    let laid = common::layout(&song, 0);
    assert_eq!(laid.places.systems.len(), 2);
    // No curve runs from one system to the other (down to the next line).
    let second_top = laid.places.systems[1].top;
    assert!(!laid.ops.iter().any(
        |op| matches!(op, DrawOp::Curve { from, to, .. } | DrawOp::Slur { from, to, .. }
        if from.y.min(to.y) < second_top - 10.0 && from.y.max(to.y) > second_top - 2.0)
    ));
    // Each staff has an outgoing fragment on the first system and an incoming one on the
    // second.
    let first = &laid.places.measures[0];
    let second = &laid.places.measures[1];
    let outgoing = laid
        .ops
        .iter()
        .filter(|op| {
            matches!(op, DrawOp::Curve { from, to, .. } | DrawOp::Slur { from, to, .. }
                if from.x >= first.content && to.x <= first.right)
        })
        .count();
    let incoming = laid
        .ops
        .iter()
        .filter(|op| {
            // The incoming arc starts in the room before the bar (the tie's own).
            matches!(op, DrawOp::Curve { from, to, .. } | DrawOp::Slur { from, to, .. }
                if from.x >= second.left - 2.0 && to.x <= second.content + 2.0
                    && from.y > laid.places.systems[1].top - 2.0)
        })
        .count();
    assert!(outgoing >= 2, "an outgoing tie fragment per staff");
    assert!(incoming >= 2, "an incoming tie fragment per staff");
}

/// The first bar of a line, when a tie arrives there, starts further right: the incoming
/// arcs end before the notehead and before the fret number, not through them.
#[test]
fn a_tie_into_a_new_line_gets_room_before_the_note() {
    let song_with = |tied: bool| {
        let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
        for (measure, beat) in [(0, 3), (1, 0)] {
            let _ = song
                .set_note(at(measure, beat, 0), string(1), Fret::new(5).unwrap())
                .unwrap();
        }
        let _ = song.set_note_tie(at(1, 0, 0), string(1), tied).unwrap();
        let _ = song
            .set_line_bars(
                LineScope::Track(TrackIndex::new(0)),
                MeasureIndex::new(0),
                0,
                Some(1),
            )
            .unwrap();
        common::layout(&song, 0)
    };
    let tied = song_with(true);
    let plain = song_with(false);
    let start = |laid: &Layout| laid.places.measures[1].left;
    assert!(start(&tied) > start(&plain) + 1.0);
    // The tab's tied fret is written in parentheses; the arc ends left of it.
    let fret_x = tied
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Text { text, at, .. } if text == "(5)" => Some(at.x),
            _ => None,
        })
        .expect("the tied fret");
    let second = &tied.places.measures[1];
    let incoming: Vec<f32> = tied
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Curve { from, to, .. } | DrawOp::Slur { from, to, .. }
                if to.x > second.left - 2.0
                    && to.x < second.right
                    && from.y > tied.places.systems[1].top - 2.0 =>
            {
                Some(to.x.max(from.x))
            }
            _ => None,
        })
        .collect();
    assert!(incoming.len() >= 2, "an incoming arc per staff");
    for end in incoming {
        assert!(
            end < fret_x - 0.5,
            "an arc ends at {end}, the fret is at {fret_x}"
        );
    }
}

#[test]
fn a_tie_from_an_earlier_bar_writes_its_fret_without_a_curve() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let _ = song
        .set_note(at(0, 3, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    // Two bars later, in the middle of the bar: no tie curve can reach it.
    let _ = song
        .set_note(at(1, 2, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    let _ = song.set_note_tie(at(1, 2, 0), string(1), true).unwrap();
    let laid = common::layout(&song, 0);
    assert!(
        laid.ops
            .iter()
            .any(|op| matches!(op, DrawOp::Text { text, .. } if text == "(5)")),
        "a tie continuation with no curve shows its fret"
    );
}

#[test]
fn a_tie_across_a_rest_in_a_bar_stays_hidden_under_its_curve() {
    let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let _ = song
        .set_note(at(0, 0, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(0, 2, 0), string(1), Fret::new(5).unwrap())
        .unwrap();
    // The tab's link reaches from the first note to the tied one across the rest.
    let _ = song.set_note_tie(at(0, 2, 0), string(1), true).unwrap();
    let laid = common::layout(&song, 0);
    assert!(
        !laid
            .ops
            .iter()
            .any(|op| matches!(op, DrawOp::Text { text, .. } if text == "(5)")),
        "the curve joining them already shows the tie"
    );
}

#[test]
fn a_tie_in_the_second_voice_crosses_the_barline() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    // Voice 2: a whole note in bar 1, tied to the first beat of bar 2.
    let _ = song
        .insert_beat(at(0, 0, 1), NoteValue::new(1, 0, None).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(0, 0, 1), string(6), Fret::new(3).unwrap())
        .unwrap();
    let _ = song
        .insert_beat(at(1, 0, 1), NoteValue::new(1, 0, None).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(1, 0, 1), string(6), Fret::new(3).unwrap())
        .unwrap();
    let _ = song.set_note_tie(at(1, 0, 1), string(6), true).unwrap();
    let laid = common::layout(&song, 0);
    let boundary = laid.places.measures[1].left;
    assert!(
        crossing_curves(&laid, boundary) >= 1,
        "the second voice's tie continues across the barline"
    );
}

/// The ink of every drawing operation, the paper and staff lines left out.
fn inks(layout: &Layout) -> Vec<ColorToken> {
    let ink = |op: &DrawOp| match op {
        DrawOp::Mark(_) => panic!("a finished layout has no tags"),
        DrawOp::Line { color, .. }
        | DrawOp::Rect { color, .. }
        | DrawOp::Polygon { color, .. }
        | DrawOp::Curve { color, .. }
        | DrawOp::Slur { color, .. }
        | DrawOp::Glyph { color, .. }
        | DrawOp::Text { color, .. }
        | DrawOp::VerticalText { color, .. } => *color,
    };
    layout.ops.iter().map(ink).collect()
}

#[test]
fn marking_the_voices_changes_their_ink_and_moves_nothing() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let quarter = NoteValue::new(4, 0, None).unwrap();
    for measure in 0..2 {
        let _ = song
            .set_note(at(measure, 0, 0), string(1), Fret::new(5).unwrap())
            .unwrap();
        let _ = song.insert_beat(at(measure, 0, 1), quarter).unwrap();
        let _ = song
            .set_note(at(measure, 0, 1), string(6), Fret::new(3).unwrap())
            .unwrap();
    }
    let fonts = Fonts::bundled().unwrap();
    let plain = LayoutOptions::default();
    let marked = LayoutOptions {
        mark_voices: true,
        ..plain.clone()
    };
    let track = TrackIndex::new(0);
    let before = layout_track(&song, track, &plain, &fonts).unwrap();
    let after = layout_track(&song, track, &marked, &fonts).unwrap();
    assert_eq!(before.places, after.places);
    for theme in Theme::ALL {
        // The usual inks: the same picture.
        let colors = |layout: &Layout| -> Vec<_> {
            inks(layout)
                .into_iter()
                .map(|ink| theme.color(ink))
                .collect()
        };
        assert_eq!(colors(&before), colors(&after));
    }
    let has = |layout: &Layout, ink| inks(layout).contains(&ink);
    for voice in 0..2 {
        assert!(has(&after, ColorToken::VoiceFret(voice)));
        assert!(has(&after, ColorToken::VoiceNotation(voice)));
        assert!(!has(&before, ColorToken::VoiceFret(voice)));
    }
    assert!(
        !has(&after, ColorToken::FretNumber),
        "every fret has a voice"
    );
    let gray = Rgb(150, 150, 150);
    let first_gray = Theme {
        voices: [Some(gray), None, None, None],
        ..Theme::LIGHT
    };
    assert_eq!(first_gray.color(ColorToken::VoiceFret(0)), gray);
    assert_eq!(
        first_gray.color(ColorToken::VoiceFret(1)),
        Theme::LIGHT.fret_number
    );
}

#[test]
fn the_dynamics_written_are_those_of_the_voice_asked_for() {
    use gscore_model::{BeatEffect, Dynamic, Hairpin};
    let mut song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 1).unwrap();
    let quarter = NoteValue::new(4, 0, None).unwrap();
    for beat in 0..4 {
        let _ = song.insert_beat(at(0, beat, 1), quarter).unwrap();
    }
    for (voice, fret, dynamic) in [(0, 5, Dynamic::F), (1, 3, Dynamic::Pp)] {
        for beat in 0..4 {
            let place = at(0, beat, voice);
            let line = string(if voice == 0 { 1 } else { 6 });
            let _ = song
                .set_note(place, line, Fret::new(fret).unwrap())
                .unwrap();
            let _ = song.set_dynamic(place, dynamic).unwrap();
        }
    }
    let other = BeatPosition {
        track: TrackIndex::new(1),
        ..at(0, 0, 0)
    };
    let _ = song
        .set_note(other, string(1), Fret::new(1).unwrap())
        .unwrap();
    let _ = song.set_dynamic(other, Dynamic::Fff).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let laid_out = |song: &gscore_model::Song, track: usize, voice: Option<usize>| {
        let options = LayoutOptions {
            dynamics_of: voice.map(VoiceIndex::new),
            ..LayoutOptions::default()
        };
        layout_track(song, TrackIndex::new(track), &options, &fonts).unwrap()
    };
    let written = |track: usize, voice: Option<usize>| -> Vec<Dynamic> {
        let layout = laid_out(&song, track, voice);
        let signs = layout.ops.iter().filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::Dynamic(dynamic),
                ..
            } => Some(*dynamic),
            _ => None,
        });
        signs.collect()
    };
    assert_eq!(written(0, None), [Dynamic::F]);
    assert_eq!(written(0, Some(0)), [Dynamic::F]);
    assert_eq!(written(0, Some(1)), [Dynamic::Pp]);
    // Nobody wrote a third voice: the first one's, as in a track with one voice only.
    assert_eq!(written(0, Some(2)), [Dynamic::F]);
    assert_eq!(written(1, Some(1)), [Dynamic::Fff]);
    // A crescendo of the second voice is a wedge there only.
    let mut louder = song.clone();
    for beat in 0..3 {
        let crescendo = BeatEffect::Hairpin(Some(Hairpin::Crescendo));
        let _ = louder.set_beat_effect(at(0, beat, 1), crescendo).unwrap();
    }
    let lines = |song: &gscore_model::Song, voice| laid_out(song, 0, Some(voice)).ops.len();
    assert_eq!(lines(&louder, 0), lines(&song, 0));
    assert!(lines(&louder, 1) > lines(&song, 1));
}

#[test]
fn a_pickup_bar_is_as_wide_as_its_notes() {
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    // One quarter in the first bar, without the rests after it.
    for _ in 0..3 {
        let _ = song.delete_beat(at(0, 1, 0)).unwrap();
    }
    for measure in 0..2 {
        let _ = song
            .set_note(at(measure, 0, 0), string(1), Fret::new(5).unwrap())
            .unwrap();
    }
    let fonts = Fonts::bundled().unwrap();
    let options = LayoutOptions {
        single_line: true,
        ..LayoutOptions::default()
    };
    // Where the second bar starts, with the cached bars of the page before.
    let mut cache = gscore_layout::LayoutCache::default();
    let mut second = |song: &gscore_model::Song| {
        let layout = cache
            .layout(song, TrackIndex::new(0), &options, &fonts)
            .unwrap();
        layout.places.measures[1].left
    };
    let whole = second(&song);
    let _ = song.set_pickup(true).unwrap();
    let short = second(&song);
    assert!(short < whole - 1.0, "{short} {whole}");
    let _ = song.set_pickup(false).unwrap();
    assert!((second(&song) - whole).abs() < 0.001);
}
