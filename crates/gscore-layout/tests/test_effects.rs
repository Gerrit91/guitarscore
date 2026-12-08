//! Beat effects (pick and brush strokes, tapping, slapping and popping, fade-ins) and the
//! notes' articulations are drawn: on the tab, on the notation staff, and on a notation
//! staff shown without a tab.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{DrawOp, Fonts, Glyph, Layout, LayoutOptions, layout_track};
use gscore_model::testing::{TestNote, song_with_notes};
use gscore_model::{
    AccentKind, BeatEffect, BeatIndex, BeatPosition, Harmonic, HarmonicKind, Legato, MeasureIndex,
    NoteEffect, SlapKind, SlideKind, Song, StringNumber, Stroke, StrokeDirection, SystemBreak,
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
    // Without notation the tab keeps its own accent signs.
    assert!(texts.iter().any(|t| t == ">"));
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
    assert_eq!(glyph_count(&layout, Glyph::NoteheadHarmonic), 1);
    // An eighth-speed tremolo writes one stroke through the stem.
    assert_eq!(glyph_count(&layout, Glyph::Tremolo1), 1, "on the stem only");
    assert_eq!(glyph_count(&layout, Glyph::Tremolo3), 0);
    // The accents moved from the tab to the notation staff.
    assert!(!texts(&layout).iter().any(|t| t == ">" || t == "v"));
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
}

#[test]
fn a_legato_beat_run_gets_a_slur_on_the_notation_staff() {
    let note = [TestNote::new(2, 3)];
    let mut song = song_with_notes(&[(4, &note), (4, &note), (4, &note)]).unwrap();
    let curves = |song: &Song| {
        layout_with(song, TrackStaves::NOTATION_ONLY)
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Curve { .. }))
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
        matches!(op, DrawOp::Curve { from, to, .. }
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
        .set_system_break(TrackIndex::new(0), MeasureIndex::new(1), SystemBreak::Line)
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
