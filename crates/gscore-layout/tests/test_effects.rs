//! Beat effects (pick and brush strokes, tapping, slapping and popping, fade-ins) and the
//! notes' articulations are drawn: on the tab, on the notation staff, and on a notation
//! staff shown without a tab.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{ColorToken, DrawOp, Fonts, Glyph, Layout, LayoutOptions, layout_track};
use gscore_model::testing::{TestNote, song_with_notes};
use gscore_model::{
    AccentKind, BeatEffect, BeatIndex, BeatPosition, Harmonic, HarmonicKind, Legato, LineScope,
    MeasureIndex, NoteEffect, SlapKind, SlideKind, Song, StringNumber, Stroke, StrokeDirection,
    TrackIndex, TrackStaves, VoiceIndex,
};

fn at(beat: usize) -> BeatPosition {
    BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

/// Eight eighth notes, each with effects of its own:
/// 0 a down pick stroke on a chord with a down brush and an accent;
/// 1 an up pick stroke, staccato, vibrato; 2 tapping, ghost note; 3 slapping, heavy accent,
/// trill;
/// 4 popping, tremolo picking, natural harmonic; 5 a fade-in, a hammer-on to 6;
/// 6 a shift slide to 7; 7 an up brush, a slide out downwards.
fn effects_song() -> Song {
    let chord = [
        TestNote::new(1, 0),
        TestNote::new(2, 1),
        TestNote::new(3, 2),
    ];
    let single = [TestNote::new(2, 3)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![
        (8, &chord),
        (8, &single),
        (8, &single),
        (8, &single),
        (8, &single),
        (8, &single),
        (8, &single),
        (8, &chord),
    ];
    let mut song = song_with_notes(&beats).unwrap();
    let beat = |song: &mut Song, index: usize, effect: BeatEffect| {
        let _change = song.set_beat_effect(at(index), effect).unwrap();
    };
    beat(
        &mut song,
        0,
        BeatEffect::PickStroke(Some(StrokeDirection::Down)),
    );
    beat(
        &mut song,
        0,
        BeatEffect::BrushStroke(Some(Stroke::brush(StrokeDirection::Down))),
    );
    beat(
        &mut song,
        1,
        BeatEffect::PickStroke(Some(StrokeDirection::Up)),
    );
    beat(&mut song, 2, BeatEffect::Slap(Some(SlapKind::Tapping)));
    beat(&mut song, 3, BeatEffect::Slap(Some(SlapKind::Slapping)));
    beat(&mut song, 4, BeatEffect::Slap(Some(SlapKind::Popping)));
    beat(&mut song, 5, BeatEffect::FadeIn(true));
    beat(
        &mut song,
        7,
        BeatEffect::BrushStroke(Some(Stroke::brush(StrokeDirection::Up))),
    );
    let note = |song: &mut Song, index: usize, on: u8, effect: NoteEffect| {
        let _change = song.set_note_effect(at(index), string(on), effect).unwrap();
    };
    note(
        &mut song,
        0,
        1,
        NoteEffect::Accent(Some(AccentKind::Normal)),
    );
    note(&mut song, 1, 2, NoteEffect::Staccato(true));
    note(
        &mut song,
        1,
        2,
        NoteEffect::Vibrato(Some(gscore_model::Vibrato::Slight)),
    );
    note(
        &mut song,
        3,
        2,
        NoteEffect::Trill(Some(gscore_model::Trill {
            fret: Some(4),
            speed: gscore_model::TrillSpeed::ThirtySecond,
        })),
    );
    note(&mut song, 2, 2, NoteEffect::Ghost(true));
    note(&mut song, 3, 2, NoteEffect::Accent(Some(AccentKind::Heavy)));
    note(
        &mut song,
        4,
        2,
        NoteEffect::TremoloPicking(Some(gscore_model::TremoloSpeed::Eighth)),
    );
    note(
        &mut song,
        4,
        2,
        NoteEffect::Harmonic(Some(Harmonic {
            kind: HarmonicKind::Natural,
            node: None,
        })),
    );
    note(&mut song, 5, 2, NoteEffect::Hammer(true));
    note(
        &mut song,
        6,
        2,
        NoteEffect::Slide(SlideKind::ShiftSlideTo, true),
    );
    note(
        &mut song,
        7,
        2,
        NoteEffect::Slide(SlideKind::OutDownwards, true),
    );
    song
}

fn layout_with(song: &Song, staves: TrackStaves) -> Layout {
    let mut song = song.clone();
    let _change = song.set_track_staves(TrackIndex::new(0), staves).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let layout =
        layout_track(&song, TrackIndex::new(0), &LayoutOptions::default(), &fonts).unwrap();
    // `GSCORE_EFFECTS_SVG=<dir>` writes the pages, to look at them.
    if let Some(dir) = std::env::var_os("GSCORE_EFFECTS_SVG") {
        let svg = gscore_layout::to_svg(
            &layout,
            &gscore_layout::Theme::LIGHT,
            LayoutOptions::default().staff_space_mm,
        );
        let path = std::path::Path::new(&dir).join(format!("effects_{staves:?}.svg"));
        std::fs::write(path, svg).unwrap();
    }
    layout
}

fn glyph_count(layout: &Layout, wanted: Glyph) -> usize {
    layout
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Glyph { glyph, .. } if *glyph == wanted))
        .count()
}

fn texts(layout: &Layout) -> Vec<String> {
    layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Arrowheads: the brush arrows (the only triangles in this song).
fn arrowheads(layout: &Layout) -> usize {
    layout
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Polygon { points, .. } if points.len() == 3))
        .count()
}

#[test]
fn beat_effects_are_drawn_on_the_tab() {
    let layout = layout_with(&effects_song(), TrackStaves::TAB_ONLY);
    assert_eq!(glyph_count(&layout, Glyph::DownStroke), 1);
    assert_eq!(glyph_count(&layout, Glyph::UpStroke), 1);
    let texts = texts(&layout);
    for letter in ["T", "S", "P"] {
        assert!(texts.iter().any(|t| t == letter), "{letter} in {texts:?}");
    }
    assert_eq!(arrowheads(&layout), 2, "two brush arrows");
    // Without notation the accents stand above the tab, as large as by the noteheads.
    for glyph in [Glyph::AccentAbove, Glyph::MarcatoBelow] {
        assert!(
            layout.ops.iter().any(|op| matches!(
                op,
                DrawOp::Glyph { glyph: g, scale, .. } if *g == glyph && *scale == 1.0
            )),
            "{glyph:?}"
        );
    }
}

#[test]
fn the_notation_staff_shows_the_articulations() {
    let layout = layout_with(&effects_song(), TrackStaves::NOTATION_AND_TAB);
    assert_eq!(
        glyph_count(&layout, Glyph::AccentAbove) + glyph_count(&layout, Glyph::AccentBelow),
        1
    );
    assert_eq!(
        glyph_count(&layout, Glyph::MarcatoAbove) + glyph_count(&layout, Glyph::MarcatoBelow),
        1
    );
    assert_eq!(
        glyph_count(&layout, Glyph::StaccatoAbove) + glyph_count(&layout, Glyph::StaccatoBelow),
        1
    );
    assert_eq!(
        glyph_count(&layout, Glyph::ParenthesisLeft),
        1,
        "ghost note"
    );
    assert_eq!(glyph_count(&layout, Glyph::ParenthesisRight), 1);
    // A natural harmonic has a filled diamond in short notes.
    assert_eq!(glyph_count(&layout, Glyph::NoteheadDiamond), 1);
    assert_eq!(glyph_count(&layout, Glyph::NoteheadHarmonic), 0);
    // An eighth-speed tremolo writes one stroke through the stem.
    assert_eq!(glyph_count(&layout, Glyph::Tremolo1), 1, "on the stem only");
    assert_eq!(glyph_count(&layout, Glyph::Tremolo3), 0);
    // The pick strokes stay in the beat lane above the tab; Guitar Pro draws the brush
    // arrows on the tab only, not on the notation staff above it.
    assert_eq!(glyph_count(&layout, Glyph::DownStroke), 1);
    assert_eq!(arrowheads(&layout), 2, "the brush arrows on the tab");
}

#[test]
fn a_notation_only_staff_keeps_the_beat_effects() {
    let layout = layout_with(&effects_song(), TrackStaves::NOTATION_ONLY);
    assert_eq!(glyph_count(&layout, Glyph::DownStroke), 1);
    assert_eq!(glyph_count(&layout, Glyph::UpStroke), 1);
    let texts = texts(&layout);
    for letter in ["T", "S", "P"] {
        assert!(texts.iter().any(|t| t == letter), "{letter} in {texts:?}");
    }
    assert_eq!(
        arrowheads(&layout),
        2,
        "the brush arrows on the notation staff"
    );
    // The pick strokes sit above the notation staff, not where the tab would be.
    let staff_top = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::DownStroke,
                at,
                ..
            } => Some(at.y),
            _ => None,
        })
        .next()
        .unwrap();
    let first_head = layout
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::NoteheadBlack,
                at,
                ..
            } => Some(at.y),
            _ => None,
        })
        .unwrap();
    assert!(staff_top < first_head, "{staff_top} above {first_head}");
}

#[test]
fn articulations_sit_opposite_the_stem() {
    // A low note has its stem up: its accent goes below the head.
    let low = [TestNote::new(6, 3)];
    let high = [TestNote::new(1, 12)];
    let mut song = song_with_notes(&[(4, &low), (4, &high)]).unwrap();
    for (beat, on) in [(0, 6), (1, 1)] {
        let _change = song
            .set_note_effect(
                at(beat),
                string(on),
                NoteEffect::Accent(Some(AccentKind::Normal)),
            )
            .unwrap();
    }
    let layout = layout_with(&song, TrackStaves::NOTATION_AND_TAB);
    assert_eq!(glyph_count(&layout, Glyph::AccentBelow), 1);
    assert_eq!(glyph_count(&layout, Glyph::AccentAbove), 1);
    // Neither touches its notehead, though both notes stand outside the staff.
    let font = Fonts::bundled().unwrap().music;
    let ink = |wanted: Glyph| -> Vec<(f32, f32)> {
        let bbox = font.bbox(wanted);
        layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Glyph { glyph, at, .. } if *glyph == wanted => {
                    Some((at.y - bbox.y_max, at.y - bbox.y_min))
                }
                _ => None,
            })
            .collect()
    };
    let heads = ink(Glyph::NoteheadBlack);
    let (_, low_bottom) = heads[0];
    let (high_top, _) = heads[1];
    assert!(ink(Glyph::AccentBelow)[0].0 - low_bottom > 0.3);
    assert!(high_top - ink(Glyph::AccentAbove)[0].1 > 0.3);
}

#[test]
fn a_legato_beat_run_gets_a_slur_on_the_notation_staff() {
    let note = [TestNote::new(2, 3)];
    let mut song = song_with_notes(&[(4, &note), (4, &note), (4, &note)]).unwrap();
    let curves = |song: &Song| {
        layout_with(song, TrackStaves::NOTATION_ONLY)
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Curve { .. } | DrawOp::Slur { .. }))
            .count()
    };
    let before = curves(&song);
    for (beat, origin, destination) in [(0, true, false), (1, true, true), (2, false, true)] {
        let legato = Legato {
            origin,
            destination,
        };
        let _change = song
            .set_beat_effect(at(beat), BeatEffect::Legato(Some(legato)))
            .unwrap();
    }
    assert_eq!(curves(&song), before + 1, "one slur over the run");
}

/// Two bars: fret 5 on string 1 on the last beat of bar 1 (with `effect`), fret 7 on the
/// first beat of bar 2.
fn cross_bar_song(effect: NoteEffect) -> Song {
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
    let at = |measure: usize, beat: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let _change = song
        .set_note(at(0, 3), string(1), gscore_model::Fret::new(5).unwrap())
        .unwrap();
    let _change = song
        .set_note(at(1, 0), string(1), gscore_model::Fret::new(7).unwrap())
        .unwrap();
    let _change = song.set_note_effect(at(0, 3), string(1), effect).unwrap();
    song
}

/// A shift slide from the last note of a bar to the first note of the next: the line
/// crosses the barline with it, as Guitar Pro draws it.
#[test]
fn a_shift_slide_crosses_the_barline() {
    let song = cross_bar_song(NoteEffect::Slide(SlideKind::ShiftSlideTo, true));
    for (staves, drawn) in [
        (TrackStaves::TAB_ONLY, 1),
        (TrackStaves::NOTATION_ONLY, 1),
        (TrackStaves::NOTATION_AND_TAB, 2),
    ] {
        let layout = layout_with(&song, staves);
        let boundary = layout.places.measures[1].left;
        // The staff's own lines belong to one measure each; only the slide crosses.
        let crossing = layout.ops.iter().filter(|op| {
            matches!(op, DrawOp::Line { from, to, .. }
                if from.x < boundary && to.x > boundary && from.y != to.y)
        });
        assert_eq!(
            crossing.count(),
            drawn,
            "the slide is drawn across the barline on {staves:?}"
        );
    }
}

/// A hammer-on's slur crosses the barline as a slide's line does.
#[test]
fn a_hammer_on_crosses_the_barline() {
    let song = cross_bar_song(NoteEffect::Hammer(true));
    let layout = layout_with(&song, TrackStaves::TAB_ONLY);
    let boundary = layout.places.measures[1].left;
    let crossing = layout.ops.iter().any(|op| {
        matches!(op, DrawOp::Curve { from, to, .. } | DrawOp::Slur { from, to, .. }
            if from.x < boundary && to.x > boundary)
    });
    assert!(crossing, "the hammer's slur is drawn across the barline");
}

/// A slide that reaches across a system break stops at the barline and starts again after
/// it, as a tie does: no line runs between the two systems.
#[test]
fn a_shift_slide_across_a_system_break_is_split_into_fragments() {
    let mut song = cross_bar_song(NoteEffect::Slide(SlideKind::ShiftSlideTo, true));
    let _change = song
        .set_line_bars(
            LineScope::Track(TrackIndex::new(0)),
            MeasureIndex::new(0),
            0,
            Some(1),
        )
        .unwrap();
    let layout = layout_with(&song, TrackStaves::TAB_ONLY);
    assert_eq!(layout.places.systems.len(), 2);
    // Two short slanted ticks beside the notes, one at each side of the break (slanted, so
    // they are seen against the string line); no line runs between the two systems.
    let fragments = |from: f32, to: f32| {
        layout
            .ops
            .iter()
            .filter(|op| {
                matches!(op, DrawOp::Line { from: start, to: end, .. }
                    if (end.x - start.x).abs() > 0.1
                        && (end.x - start.x).abs() < 1.3
                        && (end.y - start.y).abs() > 0.05
                        && start.x >= from
                        && end.x <= to)
            })
            .count()
    };
    assert_eq!(fragments(0.0, layout.width), 2, "one fragment per side");
    let second_top = layout.places.systems[1].top;
    let crosses = layout.ops.iter().any(|op| {
        matches!(op, DrawOp::Line { from, to, .. }
            if from.y.min(to.y) < second_top - 2.0 && from.y.max(to.y) > second_top - 2.0)
    });
    assert!(!crosses, "nothing is drawn between the two systems");
}

/// A vibrato over a note bent up (and one right after it) stands above the bend's arrow
/// and its label, not through them.
#[test]
fn a_vibrato_over_a_bend_stands_above_the_bends_label() {
    let note = [TestNote::new(1, 12)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let effect = |song: &mut Song, index: usize, effect: NoteEffect| {
        let _change = song.set_note_effect(at(index), string(1), effect).unwrap();
    };
    effect(
        &mut song,
        0,
        NoteEffect::Bend(Some(gscore_model::BendShape::up(4).unwrap())),
    );
    for beat in [0, 1] {
        effect(
            &mut song,
            beat,
            NoteEffect::Vibrato(Some(gscore_model::Vibrato::Wide)),
        );
    }
    let fonts = Fonts::bundled().unwrap();
    let laid = layout_track(&song, TrackIndex::new(0), &LayoutOptions::default(), &fonts).unwrap();
    let label = laid
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Text { text, at, .. } if text == "full" => Some(at.y),
            _ => None,
        })
        .expect("the bend's label");
    // The vibrato's strokes: the wide wiggle's slanted lines, of its own thickness.
    let lowest_wiggle = laid
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from,
                to,
                thickness,
                ..
            } if (*thickness - 0.22).abs() < 0.01 && from.y != to.y && from.x != to.x => {
                Some(from.y.max(to.y))
            }
            _ => None,
        })
        .fold(f32::NEG_INFINITY, f32::max);
    assert!(lowest_wiggle.is_finite(), "the vibrato is drawn");
    // The label's letters stand on its baseline, about 0.7 high.
    assert!(
        lowest_wiggle < label - 0.8,
        "vibrato down to {lowest_wiggle}, label at {label}"
    );
}

/// A run of hammer-ons and pull-offs is one slur on the tab too, bowing the way the
/// notation staff's slur does (away from the stems), as Guitar Pro writes it: above high
/// notes, whose stems point down, and below low ones.
#[test]
fn the_tab_slur_of_a_hammer_run_follows_the_notation_staff() {
    for (string_number, fret, above) in [(1, 5, true), (5, 3, false)] {
        let notes = [
            [TestNote::new(string_number, fret)],
            [TestNote::new(string_number, fret + 2)],
            [TestNote::new(string_number, fret)],
        ];
        let beats: Vec<(u16, &[TestNote<'_>])> = notes.iter().map(|n| (4, &n[..])).collect();
        let mut song = song_with_notes(&beats).unwrap();
        for index in 0..2 {
            let _change = song
                .set_note_effect(at(index), string(string_number), NoteEffect::Hammer(true))
                .unwrap();
        }
        let layout = layout_with(&song, TrackStaves::NOTATION_AND_TAB);
        // How each slur bows: negative up, positive down.
        let bows: Vec<f32> = layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Slur { from, control1, .. } => Some(control1.y - from.y),
                _ => None,
            })
            .collect();
        assert_eq!(bows.len(), 2, "one slur on each staff: {bows:?}");
        assert!(
            bows.iter().all(|&bow| (bow < 0.0) == above),
            "string {string_number}: {bows:?}"
        );
    }
}

/// The H and P letters stand clear above a slur that bows up, on the notation staff and on
/// the tab (where a slur on the top string rises into the letters' row), over each letter's
/// whole width.
#[test]
fn hammer_letters_stand_clear_of_their_slurs() {
    let notes = [
        [TestNote::new(1, 17)],
        [TestNote::new(1, 15)],
        [TestNote::new(1, 12)],
    ];
    let beats: Vec<(u16, &[TestNote<'_>])> = notes.iter().map(|n| (8, &n[..])).collect();
    let mut song = song_with_notes(&beats).unwrap();
    for index in 0..2 {
        let _change = song
            .set_note_effect(at(index), string(1), NoteEffect::Hammer(true))
            .unwrap();
    }
    let layout = layout_with(&song, TrackStaves::NOTATION_AND_TAB);
    let outline: Vec<gscore_layout::Point> = layout
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Slur { .. }))
        .flat_map(DrawOp::slur_outline)
        .collect();
    let letters: Vec<gscore_layout::Point> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, at, .. } if text == "P" => Some(*at),
            _ => None,
        })
        .collect();
    assert_eq!(letters.len(), 4, "two letters on each staff");
    for letter in &letters {
        // The slur's ink under the letter lies below its baseline, with air.
        let under: Vec<_> = outline
            .iter()
            .filter(|point| (point.x - letter.x).abs() < 0.45 && (point.y - letter.y).abs() < 3.0)
            .collect();
        assert!(!under.is_empty(), "a slur under the letter at {letter:?}");
        for point in under {
            assert!(
                point.y > letter.y + 0.2,
                "letter at {letter:?}, slur at {point:?}"
            );
        }
    }
}

/// A vibrato held over tied notes is one wiggle from the struck note over its ties, as in
/// Guitar Pro, not a short piece per note (or none over the ties).
#[test]
fn a_vibrato_reaches_over_the_tied_notes() {
    let note = [TestNote::new(1, 12)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    for index in 1..4 {
        let _change = song.set_note_tie(at(index), string(1), true).unwrap();
    }
    for index in 0..4 {
        let _change = song
            .set_note_effect(
                at(index),
                string(1),
                NoteEffect::Vibrato(Some(gscore_model::Vibrato::Slight)),
            )
            .unwrap();
    }
    let layout = layout_with(&song, TrackStaves::NOTATION_AND_TAB);
    // The wiggle's pieces, in order: each starts where the one before ends.
    let mut pieces: Vec<(f32, f32)> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Curve {
                from,
                to,
                thickness,
                ..
            } if (*thickness - 0.22).abs() < 1e-3 => Some((from.x, to.x)),
            _ => None,
        })
        .collect();
    pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(!pieces.is_empty(), "a vibrato is drawn");
    for pair in pieces.windows(2) {
        assert!(
            (pair[1].0 - pair[0].1).abs() < 1e-3,
            "one unbroken wiggle: {pair:?}"
        );
    }
    let last_head = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph { glyph, at, .. } if *glyph == Glyph::NoteheadBlack => Some(at.x),
            _ => None,
        })
        .fold(f32::MIN, f32::max);
    let end = pieces.last().map_or(0.0, |piece| piece.1);
    assert!(
        end > last_head,
        "over the last tied note: ends {end}, note at {last_head}"
    );
}

/// A high first note of a bar stands right of the bar's number, so the number stays
/// readable (a three-digit one too).
#[test]
fn a_high_first_note_leaves_the_bar_number_free() {
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 101).unwrap();
    let second = BeatPosition {
        measure: MeasureIndex::new(100),
        ..at(0)
    };
    // A high A, on a ledger line over the staff.
    let _change = song
        .set_note(second, string(1), gscore_model::Fret::new(17).unwrap())
        .unwrap();
    let layout = layout_with(&song, TrackStaves::NOTATION_ONLY);
    let number = layout
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Text { text, at, size, .. } if text == "101" => Some((*at, *size)),
            _ => None,
        })
        .expect("the bar's number");
    let head = layout
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::NoteheadWhole | Glyph::NoteheadBlack,
                at,
                ..
            } => Some(*at),
            _ => None,
        })
        .expect("the note");
    // A digit is about 0.6 of the size wide; the head starts after the number, with air.
    let number_right = number.0.x + 3.0 * 0.6 * number.1;
    assert!(
        head.x > number_right + 0.3,
        "number ends {number_right}, head at {head:?}"
    );
}

/// Bends as Guitar Pro writes them on the notation staff: a bend held into a tied note
/// writes that note at the bent pitch in parentheses, its release ends on a small note at
/// the note's own pitch, and a plain bend ends on a small note at the bent pitch before
/// the next note.
#[test]
fn bends_are_written_as_guitar_pro_writes_them() {
    let note = [TestNote::new(1, 12)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let effect = |song: &mut Song, index: usize, effect: NoteEffect| {
        let _change = song.set_note_effect(at(index), string(1), effect).unwrap();
    };
    let up = || NoteEffect::Bend(Some(gscore_model::BendShape::up(4).unwrap()));
    effect(&mut song, 0, up());
    let _change = song.set_note_tie(at(1), string(1), true).unwrap();
    let release = gscore_model::BendShape::new(
        gscore_model::BendKind::Release,
        vec![
            gscore_model::BendPoint {
                position: 0,
                value: 4,
            },
            gscore_model::BendPoint {
                position: gscore_model::BEND_MAX_POSITION,
                value: 0,
            },
        ],
    )
    .unwrap();
    effect(&mut song, 1, NoteEffect::Bend(Some(release)));
    effect(&mut song, 2, up());
    let notation = layout_with(&song, TrackStaves::NOTATION_ONLY);
    // Only the tied note is in parentheses.
    assert_eq!(glyph_count(&notation, Glyph::ParenthesisLeft), 1);
    assert_eq!(glyph_count(&notation, Glyph::ParenthesisRight), 1);
    // Each head's x, y and scale.
    type Head = (f32, f32, f32);
    let heads: Vec<Head> = notation
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph, at, scale, ..
            } if *glyph == Glyph::NoteheadBlack => Some((at.x, at.y, *scale)),
            _ => None,
        })
        .collect();
    let (mut normal, mut small): (Vec<Head>, Vec<Head>) =
        heads.iter().partition(|(_, _, scale)| *scale >= 1.0);
    assert_eq!(normal.len(), 4, "the four notes: {heads:?}");
    assert_eq!(
        small.len(),
        2,
        "the release's and the plain bend's: {heads:?}"
    );
    normal.sort_by(|a, b| a.0.total_cmp(&b.0));
    // The tied note stands a whole step (one staff step here) above the note bent into it.
    assert!(
        normal[1].1 < normal[0].1,
        "the tied note at the bent pitch: {normal:?}"
    );
    // The release's small note is at the note's own pitch, before the plain bend's note;
    // the plain bend's is at the bent pitch, before the last note.
    small.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert!(
        (small[0].1 - normal[0].1).abs() < 0.01,
        "{small:?} {normal:?}"
    );
    assert!(small[0].0 > normal[1].0 && small[0].0 < normal[2].0);
    assert!(small[1].1 < normal[2].1 && small[1].0 > normal[2].0 && small[1].0 < normal[3].0);
    // The tab keeps its own bend arrows and has no parentheses.
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    assert_eq!(glyph_count(&tab, Glyph::ParenthesisLeft), 0);
}

/// A run of hammer-ons and pull-offs on one string is one slur on the notation staff, with
/// an H or a P over each step, as Guitar Pro writes it.
#[test]
fn a_hammer_and_pull_run_is_one_slur_with_its_letters() {
    let notes = [
        [TestNote::new(1, 5)],
        [TestNote::new(1, 7)],
        [TestNote::new(1, 5)],
        [TestNote::new(1, 3)],
    ];
    let beats: Vec<(u16, &[TestNote<'_>])> = notes.iter().map(|n| (4, &n[..])).collect();
    let mut song = song_with_notes(&beats).unwrap();
    for index in 0..3 {
        let _change = song
            .set_note_effect(at(index), string(1), NoteEffect::Hammer(true))
            .unwrap();
    }
    let layout = layout_with(&song, TrackStaves::NOTATION_ONLY);
    let slurs = layout
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Slur { .. }))
        .count();
    assert_eq!(slurs, 1, "one slur over the run");
    let letters: Vec<String> = texts(&layout)
        .into_iter()
        .filter(|text| text == "H" || text == "P")
        .collect();
    assert_eq!(letters, ["H", "P", "P"]);
}

/// A shift slide whose next note on the string is not on the next bar's first beat goes
/// nowhere there: across a system break only the fragment leaving the note is drawn, not
/// one before the far note.
#[test]
fn a_slide_to_a_far_note_after_a_system_break_only_leaves_its_note() {
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
    let place = |measure: usize, beat: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let fret = |value: u8| gscore_model::Fret::new(value).unwrap();
    let _change = song.set_note(place(0, 3), string(1), fret(5)).unwrap();
    // The next bar starts on another string; string 1 plays again on its third beat.
    let _change = song.set_note(place(1, 0), string(3), fret(2)).unwrap();
    let _change = song.set_note(place(1, 2), string(1), fret(7)).unwrap();
    let _change = song
        .set_note_effect(
            place(0, 3),
            string(1),
            NoteEffect::Slide(SlideKind::ShiftSlideTo, true),
        )
        .unwrap();
    let _change = song
        .set_line_bars(
            LineScope::Track(TrackIndex::new(0)),
            MeasureIndex::new(0),
            0,
            Some(1),
        )
        .unwrap();
    for staves in [TrackStaves::TAB_ONLY, TrackStaves::NOTATION_ONLY] {
        let layout = layout_with(&song, staves);
        assert_eq!(layout.places.systems.len(), 2);
        let second_top = layout.places.systems[1].top - 4.0;
        let slanted = |op: &&DrawOp| {
            matches!(op, DrawOp::Line { from, to, .. }
                if (to.x - from.x).abs() > 0.1
                    && (to.x - from.x).abs() < 1.5
                    && (to.y - from.y).abs() > 0.05)
        };
        let after = layout
            .ops
            .iter()
            .filter(slanted)
            .filter(|op| matches!(op, DrawOp::Line { from, .. } if from.y > second_top))
            .count();
        let before = layout.ops.iter().filter(slanted).count() - after;
        assert_eq!(before, 1, "the fragment leaving the note on {staves:?}");
        assert_eq!(after, 0, "nothing before the far note on {staves:?}");
    }
}

/// On the tab, a bend that starts while a tied note rings on gets its arrow from that note,
/// and a pre-bend (picked already bent) rises straight up from its number, as Guitar Pro
/// writes them.
#[test]
fn a_bend_on_a_tied_note_and_a_pre_bend_get_their_arrows() {
    let note = [TestNote::new(2, 10)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let _change = song.set_note_tie(at(1), string(2), true).unwrap();
    let up = gscore_model::BendShape::up(4).unwrap();
    let _change = song
        .set_note_effect(at(1), string(2), NoteEffect::Bend(Some(up)))
        .unwrap();
    let held = gscore_model::BendShape::new(
        gscore_model::BendKind::Up,
        vec![
            gscore_model::BendPoint {
                position: 0,
                value: 4,
            },
            gscore_model::BendPoint {
                position: gscore_model::BEND_MAX_POSITION,
                value: 4,
            },
        ],
    )
    .unwrap();
    let _change = song
        .set_note_effect(at(2), string(2), NoteEffect::Bend(Some(held)))
        .unwrap();
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    let labels = texts(&tab).iter().filter(|text| *text == "full").count();
    assert_eq!(labels, 2, "{:?}", texts(&tab));
    // The tied note's bend is a curve; the pre-bend a straight line up.
    let curves = tab
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Curve { .. }))
        .count();
    assert!(curves >= 1, "the tied note's bend");
    let upright = tab.ops.iter().any(|op| {
        matches!(op, DrawOp::Line { from, to, .. }
            if (from.x - to.x).abs() < 0.01 && from.y - to.y > 1.0)
    });
    assert!(upright, "the pre-bend's arrow rises straight up");
}

/// The x of every bend arrowhead's tip and every bend label.
fn bend_arrows(layout: &Layout) -> (Vec<f32>, Vec<String>) {
    let tips = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Polygon { points, .. } if points.len() == 3 => points.first().map(|tip| tip.x),
            _ => None,
        })
        .collect();
    let labels = texts(layout)
        .into_iter()
        .filter(|text| ["1/4", "1/2", "3/4", "full", "1 1/2"].contains(&text.as_str()))
        .collect();
    (tips, labels)
}

/// A bend over a held note (struck at the end of a bar, tied into the next) is one arrow
/// over the whole note: from the struck note's number over the barline, labelled with how
/// far the held note is bent, not one arrow per written note.
#[test]
fn a_bend_over_a_held_note_is_one_arrow_over_the_barline() {
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
    let struck = at(3);
    let tied = BeatPosition {
        measure: MeasureIndex::new(1),
        ..at(0)
    };
    let _change = song
        .set_note(struck, string(2), gscore_model::Fret::new(14).unwrap())
        .unwrap();
    let _change = song.set_note_tie(tied, string(2), true).unwrap();
    let _change = song
        .set_held_bend(
            struck,
            string(2),
            Some(&gscore_model::BendShape::up(4).unwrap()),
        )
        .unwrap();
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    let (tips, labels) = bend_arrows(&tab);
    assert_eq!(labels, vec!["full".to_owned()]);
    assert_eq!(tips.len(), 1, "one arrowhead: {tips:?}");
    let barline = tab.places.measures[1].left;
    assert!(
        tips[0] > barline,
        "the arrow reaches over the barline at {barline}: {tips:?}"
    );
    // With notation too, the tab's arrow is one.
    let both = layout_with(&song, TrackStaves::NOTATION_AND_TAB);
    assert_eq!(bend_arrows(&both).1, vec!["full".to_owned()]);
}

/// Within a bar too: a bend over a quarter tied to a quarter is one arrow to the tied
/// note's end.
#[test]
fn a_bend_over_a_held_note_in_one_bar_is_one_arrow() {
    let note = [TestNote::new(2, 10)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let _change = song.set_note_tie(at(1), string(2), true).unwrap();
    let _change = song
        .set_held_bend(
            at(0),
            string(2),
            Some(&gscore_model::BendShape::up(4).unwrap()),
        )
        .unwrap();
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    let (tips, labels) = bend_arrows(&tab);
    assert_eq!(labels, vec!["full".to_owned()]);
    assert_eq!(tips.len(), 1);
    // It ends before the third beat, past the tied one.
    let third = tab.places.measures[0].beats[2].x;
    let second = tab.places.measures[0].beats[1].x;
    assert!(
        tips[0] > second && tips[0] < third,
        "{second} < {} < {third}",
        tips[0]
    );
}

/// A bend over a held note that reaches its top early rises only that far, then a dashed
/// hold line runs on over the tied note, which shows its number in parentheses.
#[test]
fn a_held_bend_tops_out_then_holds_on_a_dashed_line() {
    let note = [TestNote::new(2, 10)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let _change = song.set_note_tie(at(1), string(2), true).unwrap();
    // Full at a quarter of the held half note, then held.
    let shape = gscore_model::BendShape::new(
        gscore_model::BendKind::Up,
        vec![
            gscore_model::BendPoint {
                position: 0,
                value: 0,
            },
            gscore_model::BendPoint {
                position: 3,
                value: 4,
            },
            gscore_model::BendPoint {
                position: 12,
                value: 4,
            },
        ],
    )
    .unwrap();
    let _change = song.set_held_bend(at(0), string(2), Some(&shape)).unwrap();
    let tab = layout_with(&song, TrackStaves::NOTATION_AND_TAB);
    assert!(
        texts(&tab).contains(&"(10)".to_owned()),
        "the tied note shows its number: {:?}",
        texts(&tab)
    );
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    let (tips, labels) = bend_arrows(&tab);
    assert_eq!(labels, vec!["full".to_owned()]);
    assert_eq!(tips.len(), 1);
    let beats = &tab.places.measures[0].beats;
    let (second, third) = (beats[1].x, beats[2].x);
    assert!(
        tips[0] < second,
        "it tops out in the first quarter: {tips:?}"
    );
    // The hold line: short level dashes from the arrowhead on, past the tied note.
    let tip_y = tab
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Polygon { points, .. } if points.len() == 3 => points.first().map(|p| p.y),
            _ => None,
        })
        .unwrap();
    let dashes: Vec<f32> = tab
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line { from, to, .. }
                if (from.y - tip_y).abs() < 1e-3
                    && (to.y - tip_y).abs() < 1e-3
                    && from.x > tips[0] =>
            {
                Some(to.x)
            }
            _ => None,
        })
        .collect();
    let reach = dashes.iter().copied().fold(f32::MIN, f32::max);
    assert!(
        dashes.len() > 2 && reach > second && reach < third,
        "a dashed hold line over the tied note: {dashes:?}"
    );
}

/// A bend let down gradually over a held note's tied notes (a linear fall) is one arrow
/// up and one line falling over them all, not a drop at every tied note.
#[test]
fn a_fall_over_tied_notes_is_one_falling_line() {
    let song = falling_held_note();
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    let (tips, _) = bend_arrows(&tab);
    assert_eq!(tips.len(), 2, "one arrow up, one down: {tips:?}");
    assert!(texts(&tab).contains(&"2".to_owned()), "{:?}", texts(&tab));
    let beats = &tab.places.measures[0].beats;
    assert!(
        tips[1] > beats[3].x,
        "the fall ends in the last tied note: {tips:?}"
    );
}

/// On the notation staff, each tied note of a fall is written at the pitch it starts at
/// in parentheses, with its accidental, and lines join them down to where it ends.
#[test]
fn a_fall_over_tied_notes_is_written_note_by_note() {
    let song = falling_held_note();
    let layout = layout_with(&song, TrackStaves::NOTATION_AND_TAB);
    let glyphs: Vec<Glyph> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph { glyph, .. } => Some(*glyph),
            _ => None,
        })
        .collect();
    assert!(
        glyphs.contains(&Glyph::Sharp),
        "a bent tied note's sharp: {glyphs:?}"
    );
    assert!(
        glyphs.contains(&Glyph::Natural),
        "back to the note's own pitch: {glyphs:?}"
    );
}

/// A note bent and let down again within itself, then tied on: the tab draws the arrow up
/// and back down, and writes the tied notes as "(10)" with ties, with or without notation.
#[test]
fn ties_after_a_bend_and_release_are_written_in_the_tab() {
    let note = [TestNote::new(2, 10)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    for tied in 1..3 {
        let _change = song.set_note_tie(at(tied), string(2), true).unwrap();
    }
    let point = |position, value| gscore_model::BendPoint { position, value };
    let shape = gscore_model::BendShape::new(
        gscore_model::BendKind::Up,
        vec![
            point(0, 0),
            point(3, 4),
            point(6, 4),
            point(9, 0),
            point(12, 0),
        ],
    )
    .unwrap();
    let _change = song
        .set_note_effect(at(0), string(2), NoteEffect::Bend(Some(shape)))
        .unwrap();
    for staves in [TrackStaves::TAB_ONLY, TrackStaves::NOTATION_AND_TAB] {
        let tab = layout_with(&song, staves);
        let written = texts(&tab).iter().filter(|text| *text == "(10)").count();
        assert_eq!(written, 2, "{staves:?}: {:?}", texts(&tab));
        let curves = tab
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Curve { .. }))
            .count();
        // The bend's rise and fall, and two ties.
        assert!(curves >= 4, "{staves:?}: {curves} curves");
    }
    let (tips, _) = bend_arrows(&layout_with(&song, TrackStaves::TAB_ONLY));
    assert_eq!(tips.len(), 2, "up and back down: {tips:?}");
}

/// A pre-bend released after the note is struck: the tab draws the arrow straight up and
/// the line falling from its tip; the notation writes the note where it sounds when
/// struck, bent, in parentheses with its accidental, and a small note where it is let
/// down to, with a natural. The next pre-bent note shows its sharp again.
#[test]
fn a_prebend_release_shows_its_way_down() {
    let note = [TestNote::new(1, 17)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let point = |position, value| gscore_model::BendPoint { position, value };
    let shape = gscore_model::BendShape::new(
        gscore_model::BendKind::Up,
        vec![point(0, 2), point(4, 2), point(8, 0), point(12, 0)],
    )
    .unwrap();
    for beat in 0..2 {
        let _change = song
            .set_note_effect(at(beat), string(1), NoteEffect::Bend(Some(shape.clone())))
            .unwrap();
    }
    let (tips, labels) = bend_arrows(&layout_with(&song, TrackStaves::TAB_ONLY));
    assert_eq!(tips.len(), 4, "up and down, twice: {tips:?}");
    assert_eq!(labels, vec!["1/2".to_owned(), "1/2".to_owned()]);
    let layout = layout_with(&song, TrackStaves::NOTATION_AND_TAB);
    let glyphs: Vec<Glyph> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph { glyph, .. } => Some(*glyph),
            _ => None,
        })
        .collect();
    let count = |wanted: Glyph| glyphs.iter().filter(|g| **g == wanted).count();
    assert_eq!(
        count(Glyph::Sharp),
        2,
        "each pre-bent note's sharp: {glyphs:?}"
    );
    assert_eq!(
        count(Glyph::Natural),
        2,
        "each let down to A natural: {glyphs:?}"
    );
    assert!(
        count(Glyph::ParenthesisLeft) >= 2,
        "written bent in parentheses"
    );
}

/// A bend piece of one written note, moving evenly from `from` to `to` quarter tones.
fn bend_piece(kind: gscore_model::BendKind, from: i16, to: i16) -> NoteEffect {
    let point = |position, value: i16| gscore_model::BendPoint {
        position,
        value: value.try_into().unwrap(),
    };
    let points = vec![point(0, from), point(gscore_model::BEND_MAX_POSITION, to)];
    NoteEffect::Bend(Some(gscore_model::BendShape::new(kind, points).unwrap()))
}

/// The arrowhead tips, and the start and end of the level dashes at the first tip's height.
fn hold_line(layout: &Layout) -> (Vec<gscore_layout::Point>, f32, f32) {
    let tips: Vec<gscore_layout::Point> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Polygon { points, .. } if points.len() == 3 => points.first().copied(),
            _ => None,
        })
        .collect();
    let tip = tips.first().copied().unwrap();
    let (mut start, mut end) = (f32::MAX, f32::MIN);
    for op in &layout.ops {
        if let DrawOp::Line { from, to, .. } = op
            && (from.y - tip.y).abs() < 1e-3
            && (to.y - tip.y).abs() < 1e-3
        {
            start = start.min(from.x);
            end = end.max(to.x);
        }
    }
    (tips, start, end)
}

/// A pre-bend held over a tied note is one bend: the arrow straight up from the number,
/// labelled once, and the hold line from its tip on over the tied note.
#[test]
fn a_held_prebend_joins_its_hold_line_to_the_arrow() {
    use gscore_model::BendKind::Up;
    let note = [TestNote::new(2, 13)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let _change = song.set_note_tie(at(1), string(2), true).unwrap();
    for beat in 0..2 {
        let _change = song
            .set_note_effect(at(beat), string(2), bend_piece(Up, 4, 4))
            .unwrap();
    }
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    assert_eq!(bend_arrows(&tab).1, vec!["full".to_owned()]);
    let (tips, start, end) = hold_line(&tab);
    assert_eq!(tips.len(), 1, "one arrowhead: {tips:?}");
    let beats = &tab.places.measures[0].beats;
    assert!((tips[0].x - beats[0].x).abs() < 0.01, "straight up");
    assert!(
        start > tips[0].x && start - tips[0].x < 0.5,
        "the hold line starts at the tip {}: {start}",
        tips[0].x
    );
    assert!(
        end > beats[1].x && end < beats[2].x,
        "it ends past the tied note, before the next: {end}"
    );
}

/// Over a barline too, the hold line of a pre-bend runs on from the arrow's tip.
#[test]
fn a_prebend_held_over_the_barline_is_one_arrow() {
    use gscore_model::BendKind::Up;
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
    let struck = at(3);
    let tied = BeatPosition {
        measure: MeasureIndex::new(1),
        ..at(0)
    };
    let _change = song
        .set_note(struck, string(2), gscore_model::Fret::new(13).unwrap())
        .unwrap();
    let _change = song.set_note_tie(tied, string(2), true).unwrap();
    for position in [struck, tied] {
        let _change = song
            .set_note_effect(position, string(2), bend_piece(Up, 4, 4))
            .unwrap();
    }
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    assert_eq!(bend_arrows(&tab).1, vec!["full".to_owned()]);
    let (tips, start, end) = hold_line(&tab);
    assert_eq!(tips.len(), 1, "one arrowhead: {tips:?}");
    let struck_x = tab.places.measures[0].beats[3].x;
    assert!((tips[0].x - struck_x).abs() < 0.01, "straight up");
    assert!(start > tips[0].x && start - tips[0].x < 0.5, "{start}");
    assert!(
        end > tab.places.measures[1].beats[0].x,
        "it reaches over the tied note: {end}"
    );
}

/// A pre-bend held, then let down on the note tied to it: the hold line runs from the
/// arrow's tip to the tied note, and one line falls from there.
#[test]
fn a_prebend_let_down_on_a_tied_note_holds_until_there() {
    use gscore_model::BendKind::{Release, Up};
    let note = [TestNote::new(2, 13)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(2, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let _change = song.set_note_tie(at(1), string(2), true).unwrap();
    let _change = song
        .set_note_effect(at(0), string(2), bend_piece(Up, 4, 4))
        .unwrap();
    let _change = song
        .set_note_effect(at(1), string(2), bend_piece(Release, 4, 0))
        .unwrap();
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    assert_eq!(bend_arrows(&tab).1, vec!["full".to_owned()]);
    let (tips, start, end) = hold_line(&tab);
    assert_eq!(tips.len(), 2, "up and back down: {tips:?}");
    let tied_x = tab.places.measures[0].beats[1].x;
    assert!(start > tips[0].x && start - tips[0].x < 0.5, "{start}");
    assert!(end <= tied_x + 0.01, "held until {tied_x}: {end}");
    assert!(tips[1].x > tied_x, "let down over the tied note: {tips:?}");
}

/// A whole note of fret 10 on string 2, struck and tied over three quarters, bent up to
/// 2 steps at once and let down evenly to the end.
fn falling_held_note() -> Song {
    let note = [TestNote::new(2, 10)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    for tied in 1..4 {
        let _change = song.set_note_tie(at(tied), string(2), true).unwrap();
    }
    let point = |position, value| gscore_model::BendPoint { position, value };
    let shape = gscore_model::BendShape::new(
        gscore_model::BendKind::Up,
        vec![point(0, 0), point(1, 8), point(12, 0)],
    )
    .unwrap();
    let _change = song.set_held_bend(at(0), string(2), Some(&shape)).unwrap();
    song
}

/// On the notation staff, a tied note that holds a bend is written where it sounds, at
/// the bent pitch in parentheses, with the bend's line to it and no tie.
#[test]
fn a_tied_note_holding_a_bend_is_written_bent_in_parentheses() {
    let note = [TestNote::new(2, 10)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note), (4, &note), (4, &note)];
    let mut song = song_with_notes(&beats).unwrap();
    let _change = song.set_note_tie(at(1), string(2), true).unwrap();
    let _change = song
        .set_note_effect(
            at(0),
            string(2),
            NoteEffect::Bend(Some(gscore_model::BendShape::up(4).unwrap())),
        )
        .unwrap();
    let layout = layout_with(&song, TrackStaves::NOTATION_ONLY);
    let parens = layout
        .ops
        .iter()
        .filter(|op| {
            matches!(
                op,
                DrawOp::Glyph {
                    glyph: Glyph::ParenthesisLeft,
                    ..
                }
            )
        })
        .count();
    assert_eq!(parens, 1, "the tied note in parentheses");
    let heads: Vec<(f32, f32)> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::NoteheadBlack,
                at,
                scale,
                ..
            } if (*scale - 1.0).abs() < 1e-6 => Some((at.x, at.y)),
            _ => None,
        })
        .collect();
    assert_eq!(heads.len(), 3, "{heads:?}");
    // A whole step up: one staff step higher (a smaller y) than the struck note.
    assert!(heads[1].1 < heads[0].1 - 0.2, "{heads:?}");
    // No small bent note squeezed in before it: the bend's line reaches it.
    let small = layout
        .ops
        .iter()
        .filter(|op| {
            matches!(op, DrawOp::Glyph { glyph: Glyph::NoteheadBlack, scale, .. } if *scale < 0.99)
        })
        .count();
    assert_eq!(small, 0);
}

/// A bend of a quarter tone is labelled as a quarter step.
#[test]
fn a_quarter_tone_bend_reads_one_quarter() {
    let note = [TestNote::new(2, 10).with_bend(1)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &note)];
    let song = song_with_notes(&beats).unwrap();
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    assert_eq!(bend_arrows(&tab).1, vec!["1/4".to_owned()]);
}

/// A bar that starts on a note high over the staff writes its number above that note, so
/// the two never touch.
#[test]
fn the_bar_number_stands_over_a_high_first_note() {
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
    let second = BeatPosition {
        measure: MeasureIndex::new(1),
        ..at(0)
    };
    // A high C, two ledger lines over the staff.
    let _change = song
        .set_note(second, string(1), gscore_model::Fret::new(20).unwrap())
        .unwrap();
    let layout = layout_with(&song, TrackStaves::NOTATION_ONLY);
    let number = layout
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Text { text, at, .. } if text == "2" => Some(*at),
            _ => None,
        })
        .expect("the bar's number");
    let head = layout
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::NoteheadWhole | Glyph::NoteheadBlack,
                at,
                ..
            } => Some(*at),
            _ => None,
        })
        .expect("the note");
    assert!(
        number.y < head.y - 0.5,
        "number at {number:?}, head at {head:?}"
    );
}

/// A bend lasts as long as its own note: on the notation staff its small note stands
/// before the next beat, also when that beat is on another string.
#[test]
fn a_bend_ends_before_the_next_beat_on_another_string() {
    let low = [TestNote::new(2, 15)];
    let high = [TestNote::new(1, 17)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &low), (4, &high), (4, &low), (4, &high)];
    let mut song = song_with_notes(&beats).unwrap();
    let up = gscore_model::BendShape::up(4).unwrap();
    let _change = song
        .set_note_effect(at(0), string(2), NoteEffect::Bend(Some(up)))
        .unwrap();
    let notation = layout_with(&song, TrackStaves::NOTATION_ONLY);
    // Each head's x and scale.
    type Head = (f32, f32);
    let (mut normal, small): (Vec<Head>, Vec<Head>) = notation
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::NoteheadBlack,
                at,
                scale,
                ..
            } => Some((at.x, *scale)),
            _ => None,
        })
        .partition(|(_, scale)| *scale >= 1.0);
    normal.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(small.len(), 1, "the bend's small note");
    let target = small[0].0;
    assert!(
        target > normal[0].0 && target < normal[1].0,
        "between the bent note and the next beat: {target} in {normal:?}"
    );
}

#[test]
fn let_ring_under_a_notation_only_staff_clears_the_low_notes() {
    // Low E eighths (three ledger lines under the treble staff) let ring: without a tab,
    // the row goes under the staff, and lower than the notes.
    let low = [TestNote::new(6, 0)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(8, &low); 8];
    let mut song = song_with_notes(&beats).unwrap();
    for beat in 0..8 {
        let _change = song
            .set_note_effect(at(beat), string(6), NoteEffect::LetRing(true))
            .unwrap();
    }
    let layout = layout_with(&song, TrackStaves::NOTATION_ONLY);
    let fonts = Fonts::bundled().unwrap();
    // The notes' glyphs (the clef, the noteheads on their ledger lines); the song's
    // opening dynamic goes under the row, so it is checked apart.
    let glyphs: Vec<DrawOp> = layout
        .ops
        .iter()
        .filter(
            |op| matches!(op, DrawOp::Glyph { glyph, .. } if !matches!(glyph, Glyph::Dynamic(_))),
        )
        .cloned()
        .collect();
    let dynamic = layout.ops.iter().find_map(|op| match op {
        DrawOp::Glyph {
            glyph: Glyph::Dynamic(_),
            at,
            ..
        } => Some(at.y),
        _ => None,
    });
    let (_, lowest_glyph) = gscore_layout::ops_span(&glyphs, &fonts.music).unwrap();
    let (baseline, size) = layout
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Text { text, at, size, .. } if text == "let ring" => Some((at.y, *size)),
            _ => None,
        })
        .expect("a let ring label");
    let label_top = baseline - size * 0.75;
    assert!(
        label_top > lowest_glyph,
        "the label's top {label_top} is below the lowest note {lowest_glyph}"
    );
    if let Some(dynamic) = dynamic {
        assert!(
            dynamic > baseline,
            "the dynamic {dynamic} goes under the row {baseline}"
        );
    }
}

/// Where the wah signs stand: their baselines, from the left.
fn wah_signs(layout: &Layout) -> Vec<(Glyph, f32)> {
    let sign = |op: &DrawOp| match op {
        DrawOp::Glyph {
            glyph: glyph @ (Glyph::WahOpen | Glyph::WahClosed),
            at,
            ..
        } => Some((*glyph, at.y)),
        _ => None,
    };
    layout.ops.iter().filter_map(sign).collect()
}

#[test]
fn wah_signs_stand_over_a_bars_other_beat_signs() {
    use gscore_model::Wah;
    let quarter = [TestNote::new(3, 5)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &quarter); 4];
    let mut plain = song_with_notes(&beats).unwrap();
    for (index, wah) in [(0, Wah::Open), (1, Wah::Closed), (3, Wah::Open)] {
        let _ = plain
            .set_beat_effect(at(index), BeatEffect::Wah(Some(wah)))
            .unwrap();
    }
    let mut picked = plain.clone();
    let _ = picked
        .set_beat_effect(at(1), BeatEffect::PickStroke(Some(StrokeDirection::Down)))
        .unwrap();
    for staves in [
        TrackStaves::TAB_ONLY,
        TrackStaves::NOTATION_AND_TAB,
        TrackStaves::NOTATION_ONLY,
    ] {
        let signs = wah_signs(&layout_with(&plain, staves));
        let glyphs: Vec<Glyph> = signs.iter().map(|(glyph, _)| *glyph).collect();
        assert_eq!(glyphs, [Glyph::WahOpen, Glyph::WahClosed, Glyph::WahOpen]);

        // With a pick stroke in the bar they share a row above it.
        let layout = layout_with(&picked, staves);
        let signs = wah_signs(&layout);
        let stroke = layout.ops.iter().find_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::DownStroke,
                at,
                ..
            } => Some(at.y),
            _ => None,
        });
        for (_, y) in signs {
            assert!(y < stroke.unwrap() - 0.9, "{y} over {stroke:?}");
        }
    }
}

/// The barre signs and the dashed lines' ends of a layout, as (label, x, y).
fn barre_labels(layout: &Layout) -> Vec<(String, f32, f32)> {
    let label = |op: &DrawOp| match op {
        DrawOp::Text { text, at, .. } if text.starts_with("B ") || text.starts_with("1/2B ") => {
            Some((text.clone(), at.x, at.y))
        }
        _ => None,
    };
    layout.ops.iter().filter_map(label).collect()
}

#[test]
fn a_barre_is_named_once_over_all_the_beats_it_is_held_for() {
    use gscore_model::Barre;
    let quarter = [TestNote::new(3, 5)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &quarter); 4];
    let mut song = song_with_notes(&beats).unwrap();
    let plain = song.clone();
    let barre = |fret, half| BeatEffect::Barre(Some(Barre { fret, half }));
    for (index, effect) in [
        (0, barre(5, false)),
        (1, barre(5, false)),
        (3, barre(7, true)),
    ] {
        let _ = song.set_beat_effect(at(index), effect).unwrap();
    }
    for staves in [
        TrackStaves::TAB_ONLY,
        TrackStaves::NOTATION_AND_TAB,
        TrackStaves::NOTATION_ONLY,
    ] {
        let layout = layout_with(&song, staves);
        let labels = barre_labels(&layout);
        let texts: Vec<&str> = labels.iter().map(|(text, _, _)| text.as_str()).collect();
        assert_eq!(texts, ["B V", "1/2B VII"]);
        assert!(labels[0].1 < labels[1].1, "{labels:?}");
        assert_eq!(labels[0].2, labels[1].2);
        assert!(barre_labels(&layout_with(&plain, staves)).is_empty());
        // The line ends with a hook at the last held note, well before the next beat.
        let y = labels[0].2;
        let hooks: Vec<f32> = layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Line { from, to, .. }
                    if from.x == to.x && from.y < to.y && from.y > y - 1.0 && to.y <= y + 0.1 =>
                {
                    Some(from.x)
                }
                _ => None,
            })
            .collect();
        let frets: Vec<f32> = layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Text { text, at, .. } if text == "5" => Some(at.x),
                _ => None,
            })
            .collect();
        assert_eq!(hooks.len(), 1, "one line: the second barre has one note");
        if let [_, second, third, _] = frets[..] {
            assert!(hooks[0] > second && hooks[0] < (second + third) / 2.0);
        }
    }
}

#[test]
fn a_golpe_stands_over_the_staff_for_a_finger_and_under_it_for_the_thumb() {
    use gscore_model::Golpe;
    let quarter = [TestNote::new(3, 5)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &quarter); 4];
    for staves in [TrackStaves::TAB_ONLY, TrackStaves::NOTATION_ONLY] {
        let sign = |golpe| {
            let mut song = song_with_notes(&beats).unwrap();
            let _ = song
                .set_beat_effect(at(1), BeatEffect::Golpe(Some(golpe)))
                .unwrap();
            let layout = layout_with(&song, staves);
            let staff = layout.ops.iter().filter_map(|op| match op {
                DrawOp::Line {
                    from,
                    to,
                    color: ColorToken::Staff,
                    ..
                } if (from.y - to.y).abs() < 0.01 => Some(from.y),
                _ => None,
            });
            let (top, bottom) = staff.fold((f32::MAX, f32::MIN), |(top, bottom), y| {
                (top.min(y), bottom.max(y))
            });
            let sign = layout.ops.iter().find_map(|op| match op {
                DrawOp::Glyph {
                    glyph: Glyph::Golpe,
                    at,
                    ..
                } => Some(at.y),
                _ => None,
            });
            (top, bottom, sign.unwrap())
        };
        let (top, _, finger) = sign(Golpe::Finger);
        assert!(finger < top, "{finger} over {top}");
        let (_, bottom, thumb) = sign(Golpe::Thumb);
        assert!(thumb > bottom, "{thumb} under {bottom}");
    }
}

#[test]
fn mordents_and_turns_stand_over_their_note() {
    use gscore_model::Ornament;
    let quarter = [TestNote::new(3, 5)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &quarter); 4];
    let mut song = song_with_notes(&beats).unwrap();
    for (index, ornament) in Ornament::ALL.into_iter().enumerate() {
        let _ = song
            .set_note_effect(at(index), string(3), NoteEffect::Ornament(Some(ornament)))
            .unwrap();
    }
    let signs = [
        Glyph::UpperMordent,
        Glyph::LowerMordent,
        Glyph::Turn,
        Glyph::InvertedTurn,
    ];
    for (staves, times) in [
        (TrackStaves::TAB_ONLY, 1),
        (TrackStaves::NOTATION_ONLY, 1),
        (TrackStaves::NOTATION_AND_TAB, 2),
    ] {
        let layout = layout_with(&song, staves);
        for sign in signs {
            let drawn = layout
                .ops
                .iter()
                .filter(|op| matches!(op, DrawOp::Glyph { glyph, .. } if *glyph == sign));
            assert_eq!(drawn.count(), times, "{sign:?}");
        }
    }
}

#[test]
fn a_slashed_beat_is_one_slash_among_other_beats() {
    let chord = [TestNote::new(1, 5), TestNote::new(2, 7)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &chord); 4];
    // Thick strokes that rise to the right: the slashes.
    let slashes = |layout: &Layout| {
        layout
            .ops
            .iter()
            .filter(|op| {
                matches!(op, DrawOp::Line { from, to, color: ColorToken::Notation, thickness }
                    if from.y > to.y + 0.5 && to.x > from.x + 0.5 && *thickness > 0.2)
            })
            .count()
    };
    let glyphs = |layout: &Layout, wanted: Glyph| {
        layout
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Glyph { glyph, .. } if *glyph == wanted))
            .count()
    };
    let numbers = |layout: &Layout| {
        layout
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Text { text, .. } if text == "5" || text == "7"))
            .count()
    };
    let mut song = song_with_notes(&beats).unwrap();
    for beat in [1, 2] {
        let _ = song
            .set_beat_effect(at(beat), BeatEffect::Slashed(true))
            .unwrap();
    }
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    assert_eq!((numbers(&tab), slashes(&tab)), (4, 2), "tab");
    let notation = layout_with(&song, TrackStaves::NOTATION_ONLY);
    let heads = glyphs(&notation, Glyph::NoteheadBlack);
    assert_eq!((heads, slashes(&notation)), (4, 2), "notation");
    // The notes are still there.
    let _ = song
        .set_beat_effect(at(1), BeatEffect::Slashed(false))
        .unwrap();
    let tab = layout_with(&song, TrackStaves::TAB_ONLY);
    assert_eq!((numbers(&tab), slashes(&tab)), (6, 1));
}

#[test]
fn a_held_pedal_is_drawn_under_the_lowest_staff_from_line_to_line() {
    use gscore_model::{PedalSpan, PedalSpot, testing};
    let track = TrackIndex::new(0);
    let pedal = |song: &mut Song, from: (usize, f32), to: (usize, f32)| {
        let span = PedalSpan {
            start: PedalSpot::new(from.0, from.1),
            end: PedalSpot::new(to.0, to.1),
        };
        let _ = song.set_pedal(track, span, true).unwrap();
    };
    let of = |layout: &Layout, wanted: Glyph| -> Vec<(f32, f32)> {
        let ops = layout.ops.iter().filter_map(|op| match op {
            DrawOp::Glyph { glyph, at, .. } if *glyph == wanted => Some((at.x, at.y)),
            _ => None,
        });
        ops.collect()
    };
    let mut song = testing::song(&[testing::GUITAR_6], 3).unwrap();
    let _ = song
        .set_line_bars(LineScope::Track(track), MeasureIndex::new(0), 0, Some(1))
        .unwrap();
    let plain = layout_with(&song, TrackStaves::TAB_ONLY);
    // Pressed anew in the middle of the first bar, then held into the next line.
    pedal(&mut song, (0, 0.0), (0, 0.5));
    pedal(&mut song, (0, 0.5), (2, 0.0));
    let layout = layout_with(&song, TrackStaves::TAB_ONLY);
    let (down, up) = (of(&layout, Glyph::PedalDown), of(&layout, Glyph::PedalUp));
    assert_eq!((down.len(), up.len()), (2, 2));
    let (first, again) = (down.first().unwrap(), down.last().unwrap());
    let (lifted, last) = (up.first().unwrap(), up.last().unwrap());
    assert!(first.0 < lifted.0 && lifted.0 < again.0, "{down:?} {up:?}");
    assert_eq!(first.1, again.1, "one row");
    assert!(last.1 > again.1, "the next line");
    // The row has room of its own.
    assert!(layout.height > plain.height);

    // A piano's pedal is under its bass staff alone.
    let mut piano = testing::song_with_two_staves().unwrap();
    pedal(&mut piano, (0, 0.0), (0, 1.0));
    let layout = layout_track(
        &piano,
        track,
        &LayoutOptions::default(),
        &Fonts::bundled().unwrap(),
    )
    .unwrap();
    assert_eq!(of(&layout, Glyph::PedalDown).len(), 1);
}

#[test]
fn a_timer_is_written_before_the_text_of_its_beat() {
    let note = [TestNote::new(1, 5)];
    let mut song = song_with_notes(&[(4, &note[..]); 4]).unwrap();
    let _ = song.set_beat_text(at(1), "Verse").unwrap();
    for beat in [1, 2] {
        let _ = song
            .set_beat_effect(at(beat), BeatEffect::Timer(true))
            .unwrap();
    }
    let place = |beat| (at(0).measure, song.beat_onset(at(beat)).unwrap().unwrap());
    let options = LayoutOptions::default().with_timers([(1, 59), (2, 61)].map(|(beat, time)| {
        let (measure, onset) = place(beat);
        (measure, onset, time)
    }));
    let layout = layout_track(
        &song,
        TrackIndex::new(0),
        &options,
        &Fonts::bundled().unwrap(),
    )
    .unwrap();
    for wanted in ["0:59  Verse", "1:01"] {
        let written = |op: &DrawOp| matches!(op, DrawOp::Text { text, .. } if text == wanted);
        assert!(layout.ops.iter().any(written), "{wanted}");
    }
}

#[test]
fn rasgueados_in_a_row_share_one_sign() {
    let quarter = [TestNote::new(3, 5)];
    let beats: Vec<(u16, &[TestNote<'_>])> = vec![(4, &quarter); 4];
    let mut song = song_with_notes(&beats).unwrap();
    // The pattern may change on the way: the sign is the same.
    for (index, pattern) in [
        (0, gscore_model::Rasgueado::Ii),
        (1, gscore_model::Rasgueado::Amii),
        (3, gscore_model::Rasgueado::Plain),
    ] {
        let effect = BeatEffect::Rasgueado(Some(pattern));
        let _ = song.set_beat_effect(at(index), effect).unwrap();
    }
    for staves in [TrackStaves::TAB_ONLY, TrackStaves::NOTATION_ONLY] {
        let layout = layout_with(&song, staves);
        let signs = layout
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Text { text, .. } if text == "rasg."));
        assert_eq!(signs.count(), 2);
    }
}

/// Harmonics on both staves: a natural one is a diamond at the pitch heard, filled from a
/// quarter on; one touched above a fretted note is that note with an open diamond at the
/// touch point. Each has its string number and, unless natural, its kind and where
/// it is touched; the tab has a frame around a natural and a pinched one.
#[test]
fn harmonics_show_where_the_string_is_touched() {
    let drawn = |value: u8, fret: u8, harmonic: Harmonic| {
        let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).unwrap();
        let at = BeatPosition {
            track: TrackIndex::new(0),
            staff: gscore_model::StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let fret = gscore_model::Fret::new(fret).unwrap();
        let _ = song.set_note(at, string(3), fret).unwrap();
        let length = gscore_model::NoteValue::new(value.into(), 0, None).unwrap();
        let _ = song.set_duration(at, length).unwrap();
        let _ = song
            .set_note_effect(at, string(3), NoteEffect::Harmonic(Some(harmonic)))
            .unwrap();
        let layout = common::layout(&song, 0);
        let mut heads: Vec<(Glyph, f32)> = Vec::new();
        let mut numbers: Vec<String> = Vec::new();
        let mut labels: Vec<String> = Vec::new();
        let (mut circled, mut frames) = (0, 0);
        for op in &layout.ops {
            match op {
                DrawOp::Glyph { glyph, at, .. }
                    if matches!(
                        glyph,
                        Glyph::NoteheadDiamond
                            | Glyph::NoteheadHarmonic
                            | Glyph::NoteheadTriangle
                            | Glyph::NoteheadTriangleOpen
                            | Glyph::NoteheadBlack
                            | Glyph::NoteheadHalf
                    ) =>
                {
                    heads.push((*glyph, at.y));
                }
                DrawOp::Text { text, color, .. } if *color == ColorToken::FretNumber => {
                    numbers.push(text.clone());
                }
                DrawOp::Polygon { color, .. } if *color == ColorToken::FretNumber => frames += 1,
                DrawOp::Mark(_) => {}
                DrawOp::Text { text, .. } if text == "3" => circled += 1,
                DrawOp::Text { text, .. } if text.contains(".H.") => labels.push(text.clone()),
                _ => {}
            }
        }
        assert_eq!((circled, frames), (1, 1), "{harmonic:?}");
        let touched = harmonic.node.unwrap_or_default();
        let label = match harmonic.kind {
            HarmonicKind::Natural => None,
            HarmonicKind::Artificial => Some(format!("A.H. {touched}")),
            HarmonicKind::Tapped => Some(format!("T.H. {touched}")),
            HarmonicKind::Pinch => Some(format!("P.H. {touched}")),
            HarmonicKind::Semi => Some(format!("S.H. {touched}")),
        };
        assert_eq!(labels.first(), label.as_ref());
        assert!(labels.len() <= 1, "{labels:?}");
        heads.sort_by(|a, b| b.1.total_cmp(&a.1));
        // Half spaces from the lowest head up to the others.
        let low = heads[0].1;
        let heads: Vec<(Glyph, i32)> = heads
            .into_iter()
            .map(|(glyph, y)| (glyph, ((low - y) * 2.0).round() as i32))
            .collect();
        (heads, numbers)
    };
    let of = |kind, node| Harmonic { kind, node };
    let natural = of(HarmonicKind::Natural, None);
    assert_eq!(
        drawn(4, 12, natural),
        (vec![(Glyph::NoteheadDiamond, 0)], vec!["12".to_owned()])
    );
    assert_eq!(
        drawn(2, 12, natural).0,
        vec![(Glyph::NoteheadHarmonic, 0)],
        "open for a half note"
    );
    // A pinched one is the fretted note as a triangle, without a touch point.
    for kind in [HarmonicKind::Pinch, HarmonicKind::Semi] {
        let pinched = (vec![(Glyph::NoteheadTriangle, 0)], vec!["5".to_owned()]);
        assert_eq!(drawn(4, 5, of(kind, Some(17))), pinched, "{kind:?}");
        let open = vec![(Glyph::NoteheadTriangleOpen, 0)];
        assert_eq!(drawn(2, 5, of(kind, Some(17))).0, open, "{kind:?}");
    }
    // C on the G string, touched a fourth (F) and a fifth (G) above.
    for (kind, node, steps) in [
        (HarmonicKind::Artificial, 10, 3),
        (HarmonicKind::Tapped, 12, 4),
    ] {
        let (heads, numbers) = drawn(4, 5, of(kind, Some(node)));
        let expected = vec![(Glyph::NoteheadBlack, 0), (Glyph::NoteheadHarmonic, steps)];
        assert_eq!(heads, expected, "{kind:?}");
        assert_eq!(numbers, ["5"], "the label names the fret touched");
    }
}

/// A chord's string numbers stand in one stack, the highest string on top, above a low chord
/// and below a high one, however far apart its notes are.
#[test]
fn a_chords_string_numbers_stand_in_one_stack_in_order() {
    let stack = |frets: &[(u8, u8)]| {
        let notes: Vec<_> = frets
            .iter()
            .map(|&(string, fret)| TestNote::new(string, fret))
            .collect();
        let mut song = song_with_notes(&[(4, &notes)]).unwrap();
        for &(on, _) in frets {
            let harmonic = Harmonic {
                kind: HarmonicKind::Natural,
                node: None,
            };
            let effect = NoteEffect::Harmonic(Some(harmonic));
            let _ = song.set_note_effect(at(0), string(on), effect).unwrap();
        }
        let layout = common::layout(&song, 0);
        let lines = layout.ops.iter().filter_map(|op| match op {
            DrawOp::Line { from, color, .. } if *color == ColorToken::Staff => Some(from.y),
            _ => None,
        });
        let staff = lines.reduce(f32::min);
        let mut numbers: Vec<(String, gscore_layout::Point)> = layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Text {
                    text,
                    at,
                    color: ColorToken::Notation,
                    ..
                } if text.parse::<u8>().is_ok() => Some((text.clone(), *at)),
                _ => None,
            })
            .collect();
        numbers.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        let x = numbers[0].1.x;
        assert!(numbers.iter().all(|(_, at)| (at.x - x).abs() < 0.01));
        for pair in numbers.windows(2) {
            assert!(pair[1].1.y - pair[0].1.y < 2.0, "side by side: {numbers:?}");
        }
        let above = numbers[0].1.y < staff.unwrap();
        let order: Vec<String> = numbers.into_iter().map(|(text, _)| text).collect();
        (order.join(" "), above)
    };
    assert_eq!(stack(&[(1, 12), (6, 12)]).0, "1 6");
    assert_eq!(
        stack(&[(1, 12), (2, 12), (3, 12)]),
        ("1 2 3".to_owned(), false)
    );
    assert_eq!(stack(&[(5, 12), (6, 12)]), ("5 6".to_owned(), true));
}

/// Harmonics on neighbouring strings share one outline: every frame is filled before any is
/// hollowed out, so no line runs through a number. Beside a plain number a frame is flat
/// enough to stay off it.
#[test]
fn frames_on_neighbouring_strings_join_and_stay_off_plain_numbers() {
    /// The color and height of each frame's polygons, in drawing order.
    fn frames(harmonics: &[u8]) -> Vec<(bool, f32)> {
        let notes = [TestNote::new(2, 12), TestNote::new(3, 12)];
        let mut song = song_with_notes(&[(4, &notes)]).unwrap();
        for &on in harmonics {
            let harmonic = Harmonic {
                kind: HarmonicKind::Natural,
                node: None,
            };
            let effect = NoteEffect::Harmonic(Some(harmonic));
            let _ = song.set_note_effect(at(0), string(on), effect).unwrap();
        }
        let layout = common::layout(&song, 0);
        let polygons = layout.ops.iter().filter_map(|op| match op {
            DrawOp::Polygon { points, color } => {
                let ys = || points.iter().map(|point| point.y);
                let height = ys().fold(f32::MIN, f32::max) - ys().fold(f32::MAX, f32::min);
                Some((*color == ColorToken::Paper, height))
            }
            _ => None,
        });
        polygons.collect()
    }
    let joined = frames(&[2, 3]);
    let order: Vec<bool> = joined.iter().map(|(paper, _)| *paper).collect();
    assert_eq!(order, [false, false, true, true]);
    // Taller than the 1.5 spaces between two strings: they reach into each other.
    assert!(joined[0].1 > 2.0);
    let alone = frames(&[3]);
    assert_eq!(alone.len(), 2);
    assert!(alone[0].1 < 2.0, "its tip stays off the 12 above");
}

/// The staff line stops close to a triangle's sides, not as far out as its foot.
#[test]
fn the_staff_line_runs_up_to_a_triangle() {
    let notes = [TestNote::new(3, 7)];
    let mut song = song_with_notes(&[(4, &notes)]).unwrap();
    let harmonic = Harmonic {
        kind: HarmonicKind::Pinch,
        node: None,
    };
    let effect = NoteEffect::Harmonic(Some(harmonic));
    let _ = song.set_note_effect(at(0), string(3), effect).unwrap();
    let layout = common::layout(&song, 0);
    let (left, right) = layout
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Polygon { points, .. } if points.len() == 3 => {
                let xs = || points.iter().map(|point| point.x);
                Some((xs().fold(f32::MAX, f32::min), xs().fold(f32::MIN, f32::max)))
            }
            _ => None,
        })
        .expect("a triangle");
    let middle = f32::midpoint(left, right);
    let gap = layout.ops.iter().find_map(|op| match op {
        DrawOp::Rect { rect, color } if *color == ColorToken::Paper => {
            let center = rect.origin.x + rect.width / 2.0;
            ((center - middle).abs() < 0.01).then_some(rect.width)
        }
        _ => None,
    });
    let gap = gap.expect("paper behind the triangle");
    assert!(gap < (right - left) * 0.8, "{gap} of {}", right - left);
}

/// A hammer-on's slur starts over a harmonic's diamond, not in it.
#[test]
fn a_slur_clears_a_harmonics_frame() {
    let mut song =
        song_with_notes(&[(4, &[TestNote::new(3, 5)]), (4, &[TestNote::new(3, 7)])]).unwrap();
    let harmonic = Harmonic {
        kind: HarmonicKind::Artificial,
        node: Some(17),
    };
    for effect in [
        NoteEffect::Hammer(true),
        NoteEffect::Harmonic(Some(harmonic)),
    ] {
        let _ = song.set_note_effect(at(0), string(3), effect).unwrap();
    }
    let layout = common::layout(&song, 0);
    let tip = layout
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Polygon { points, color } if *color == ColorToken::FretNumber => {
                points.iter().map(|point| point.y).reduce(f32::min)
            }
            _ => None,
        })
        .expect("a diamond");
    let start = layout.ops.iter().find_map(|op| match op {
        DrawOp::Curve { from, .. } => Some(from.y),
        _ => None,
    });
    assert!(start.expect("a slur") < tip, "{start:?} over {tip}");
}

/// A pinch harmonic's triangle has three equal sides around one digit, also when a plain
/// number on the next string makes it lower.
#[test]
fn a_triangle_around_one_digit_is_equilateral() {
    for chord in [
        &[TestNote::new(3, 7)][..],
        &[TestNote::new(2, 8), TestNote::new(3, 7)],
    ] {
        let mut song = song_with_notes(&[(4, chord)]).unwrap();
        let harmonic = Harmonic {
            kind: HarmonicKind::Pinch,
            node: None,
        };
        let effect = NoteEffect::Harmonic(Some(harmonic));
        let _ = song.set_note_effect(at(0), string(3), effect).unwrap();
        let layout = common::layout(&song, 0);
        let corners = layout.ops.iter().find_map(|op| match op {
            DrawOp::Polygon { points, .. } if points.len() == 3 => Some(points.clone()),
            _ => None,
        });
        let corners = corners.expect("a triangle");
        let side =
            |a: usize, b: usize| (corners[a].x - corners[b].x).hypot(corners[a].y - corners[b].y);
        assert!((side(0, 1) - side(2, 0)).abs() < 0.01, "{corners:?}");
        assert!((side(0, 1) - side(1, 2)).abs() < 0.01, "{corners:?}");
    }
}
