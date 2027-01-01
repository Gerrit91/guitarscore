//! The colors behind highlighted beats and notes.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

use gscore_layout::{ColorToken, DrawOp, Fonts, Glyph, Layout, LayoutOptions, Rect, layout_track};
use gscore_model::testing::{TestNote, song_with_notes};
use gscore_model::{
    BeatEffect, BeatIndex, BeatPosition, Highlight, MeasureIndex, NoteEffect, Song, StaffIndex,
    StringNumber, TrackIndex, TrackStaves, VoiceIndex,
};

const TRACK: TrackIndex = TrackIndex::new(0);

fn at(beat: usize) -> BeatPosition {
    BeatPosition {
        staff: StaffIndex::new(0),
        track: TRACK,
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

/// A bar of four chords.
fn song() -> Song {
    let chord = [TestNote::new(2, 5), TestNote::new(3, 2)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &chord); 4];
    song_with_notes(&beats).unwrap()
}

fn highlight(song: &mut Song, beats: &[usize], color: Highlight) {
    for beat in beats {
        let effect = BeatEffect::Highlight(Some(color));
        let _ = song.set_beat_effect(at(*beat), effect).unwrap();
    }
}

fn layout(song: &mut Song, staves: TrackStaves, highlights: bool) -> Layout {
    let _ = song.set_track_staves(TRACK, staves).unwrap();
    let options = LayoutOptions {
        highlights,
        ..LayoutOptions::default()
    };
    layout_track(song, TRACK, &options, &Fonts::bundled().unwrap()).unwrap()
}

/// The colored areas with their borders, which all come before everything else.
fn colors(layout: &Layout) -> Vec<(Rect, Highlight)> {
    let mut found = Vec::new();
    for five in layout.ops.chunks(5) {
        let [
            DrawOp::Rect {
                rect,
                color: ColorToken::Highlight(color),
            },
            border @ ..,
        ] = five
        else {
            break;
        };
        assert_eq!(border.len(), 4);
        let edge = ColorToken::HighlightEdge(*color);
        let is_edge = |op: &DrawOp| matches!(op, DrawOp::Line { color, .. } if *color == edge);
        assert!(border.iter().all(is_edge), "a side each");
        found.push((*rect, *color));
    }
    found
}

/// Notes far above and below the staff, with accidentals, and seconds beside each other.
#[test]
fn a_band_reaches_around_all_of_its_notes() {
    let high = [TestNote::new(1, 22), TestNote::new(2, 20)];
    let low = [TestNote::new(6, 1)];
    let second = [
        TestNote::new(1, 1),
        TestNote::new(2, 5),
        TestNote::new(3, 6),
    ];
    for staves in [
        TrackStaves::TAB_ONLY,
        TrackStaves::NOTATION_ONLY,
        TrackStaves::NOTATION_AND_TAB,
    ] {
        for beat in 0..3 {
            let beats: Vec<(u16, &[TestNote<'_>])> =
                vec![(4, &high), (4, &low), (4, &second), (4, &[])];
            let mut song = song_with_notes(&beats).unwrap();
            highlight(&mut song, &[beat], Highlight::Blue);
            let drawn = layout(&mut song, staves, true);
            let (band, _) = colors(&drawn)[0];
            let place = drawn.places.measure(MeasureIndex::new(0)).unwrap();
            let middle = place.beats[beat].x;
            let mut heads = 0;
            for op in &drawn.ops {
                let DrawOp::Glyph { glyph, at, .. } = op else {
                    continue;
                };
                let accidental = matches!(glyph, Glyph::Sharp | Glyph::Flat);
                let head = matches!(glyph, Glyph::NoteheadBlack);
                // An accidental stands left of its own beat.
                let mut beats = place.beats.iter().map(|beat| beat.x);
                let own = if accidental {
                    beats.find(|x| *x > at.x)
                } else {
                    beats.min_by(|a, b| (a - at.x).abs().total_cmp(&(b - at.x).abs()))
                };
                if !(accidental || head) || own != Some(middle) {
                    continue;
                }
                heads += 1;
                let right = at.x + if head { 1.18 } else { 0.9 };
                assert!(at.x >= band.origin.x && right <= band.origin.x + band.width);
                assert!(at.y - 0.5 >= band.origin.y);
                assert!(at.y + 0.5 <= band.origin.y + band.height);
            }
            assert!(heads > 0 || staves == TrackStaves::TAB_ONLY);
        }
    }
}

#[test]
fn neighbouring_beats_share_a_band_and_a_whole_bar_reaches_its_barlines() {
    for staves in [TrackStaves::TAB_ONLY, TrackStaves::NOTATION_ONLY] {
        let mut song = song();
        highlight(&mut song, &[1, 2], Highlight::Yellow);
        highlight(&mut song, &[3], Highlight::Blue);
        let drawn = layout(&mut song, staves, true);
        let bands = colors(&drawn);
        let found: Vec<Highlight> = bands.iter().map(|(_, color)| *color).collect();
        assert_eq!(found, [Highlight::Yellow, Highlight::Blue]);
        assert!(bands[0].0.width > bands[1].0.width);
        let bar = drawn.places.measure(MeasureIndex::new(0)).unwrap();
        assert!(bands[0].0.origin.x > bar.left);

        highlight(&mut song, &[0, 1, 2, 3], Highlight::Green);
        let drawn = layout(&mut song, staves, true);
        let bands = colors(&drawn);
        let bar = drawn.places.measure(MeasureIndex::new(0)).unwrap();
        assert_eq!(bands.len(), 1);
        assert!((bands[0].0.origin.x - bar.left).abs() < 0.01);
        assert!((bands[0].0.width - (bar.right - bar.left)).abs() < 0.01);
    }
}

#[test]
fn one_note_of_a_chord_has_its_own_color_over_the_beats() {
    for staves in [TrackStaves::TAB_ONLY, TrackStaves::NOTATION_ONLY] {
        let mut song = song();
        highlight(&mut song, &[1], Highlight::Yellow);
        let string = StringNumber::new(3).unwrap();
        let effect = NoteEffect::Highlight(Some(Highlight::Red));
        let _ = song.set_note_effect(at(1), string, effect).unwrap();
        let drawn = layout(&mut song, staves, true);
        let colors = colors(&drawn);
        assert_eq!(colors.len(), 2);
        let ((band, yellow), (note, red)) = (colors[0], colors[1]);
        assert_eq!((yellow, red), (Highlight::Yellow, Highlight::Red));
        assert!(note.height < band.height / 2.0);
        assert!(note.origin.y > band.origin.y);
        assert!(note.origin.y + note.height < band.origin.y + band.height);
    }
}

#[test]
fn the_paper_behind_a_fret_takes_the_color() {
    let papers = |drawn: &Layout, token: ColorToken| {
        let ops = drawn.ops.iter();
        let is = |op: &&DrawOp| matches!(op, DrawOp::Rect { color, .. } if *color == token);
        ops.filter(is).count()
    };
    let mut song = song();
    let plain = layout(&mut song, TrackStaves::TAB_ONLY, true);
    let before = papers(&plain, ColorToken::Paper);
    highlight(&mut song, &[1], Highlight::Yellow);
    let drawn = layout(&mut song, TrackStaves::TAB_ONLY, true);
    assert_eq!(papers(&drawn, ColorToken::Paper) + 2, before);
    let yellow = ColorToken::Highlight(Highlight::Yellow);
    assert_eq!(papers(&drawn, yellow), 3, "the band and two frets");
}

#[test]
fn hidden_highlights_leave_the_page_as_it_was() {
    let mut song = song();
    let plain = layout(&mut song, TrackStaves::TAB_ONLY, true);
    highlight(&mut song, &[0, 1], Highlight::Purple);
    let effect = NoteEffect::Highlight(Some(Highlight::Red));
    let _ = song
        .set_note_effect(at(2), StringNumber::new(2).unwrap(), effect)
        .unwrap();
    let hidden = layout(&mut song, TrackStaves::TAB_ONLY, false);
    assert_eq!(hidden.ops, plain.ops);
}

/// Beams far over and under the staff, over notes whose own stems would be short or point the
/// other way, and the rhythm beside a tab without notation.
#[test]
fn a_band_reaches_around_stems_and_beams() {
    let high = [TestNote::new(1, 22)];
    let low = [TestNote::new(6, 1)];
    let middle = [TestNote::new(3, 7)];
    let pairs: [[&[TestNote<'_>]; 2]; 4] = [
        [&high, &high],
        [&low, &low],
        [&middle, &low],
        [&high, &middle],
    ];
    for staves in [
        TrackStaves::TAB_ONLY,
        TrackStaves::NOTATION_ONLY,
        TrackStaves::NOTATION_AND_TAB,
    ] {
        for (value, count) in [(8, 2), (32, 8)] {
            for pair in pairs {
                let beats: Vec<(u16, &[TestNote<'_>])> =
                    (0..count).map(|beat| (value, pair[beat % 2])).collect();
                let mut song = song_with_notes(&beats).unwrap();
                let all: Vec<usize> = (0..count).collect();
                highlight(&mut song, &all, Highlight::Green);
                let drawn = layout(&mut song, staves, true);
                let (band, _) = colors(&drawn)[0];
                let (top, bottom) = (band.origin.y, band.origin.y + band.height);
                let (left, right) = (band.origin.x, band.origin.x + band.width);
                let mut beams = 0;
                for op in &drawn.ops {
                    let DrawOp::Rect {
                        rect,
                        color: ColorToken::Notation,
                    } = op
                    else {
                        continue;
                    };
                    beams += 1;
                    assert!(
                        rect.origin.y > top && rect.origin.y + rect.height < bottom,
                        "{staves:?} {value}: beam {rect:?}, band {band:?}"
                    );
                    assert!(rect.origin.x >= left && rect.origin.x + rect.width <= right);
                }
                assert!(beams > 0, "{staves:?}");
            }
        }
    }
}
