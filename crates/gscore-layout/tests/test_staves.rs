//! A track's staves switch: notation and tab, tab only, or notation only.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{ColorToken, DrawOp, Fonts, Glyph, Layout, LayoutOptions, Point, layout_track};
use gscore_model::testing::{self, GUITAR_6};
use gscore_model::{Fret, MeasureIndex, Song, StringNumber, TrackIndex, TrackStaves};

fn song_with(staves: TrackStaves) -> Song {
    let mut song = testing::song(&[GUITAR_6], 2).unwrap();
    let at = gscore_model::BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(0),
    };
    let _note = song
        .set_note(at, StringNumber::new(2).unwrap(), Fret::new(5).unwrap())
        .unwrap();
    let _staves = song.set_track_staves(TrackIndex::new(0), staves).unwrap();
    song
}

fn layout(staves: TrackStaves) -> Layout {
    let song = song_with(staves);
    let fonts = Fonts::bundled().unwrap();
    layout_track(&song, TrackIndex::new(0), &LayoutOptions::default(), &fonts).unwrap()
}

/// Fret numbers on the page.
fn fret_numbers(layout: &Layout) -> usize {
    layout
        .ops
        .iter()
        .filter(|op| {
            matches!(
                op,
                DrawOp::Text {
                    color: ColorToken::FretNumber,
                    ..
                }
            )
        })
        .count()
}

#[test]
fn each_choice_shows_its_staves() {
    let both = layout(TrackStaves::NOTATION_AND_TAB);
    let tab = layout(TrackStaves::TAB_ONLY);
    let notation = layout(TrackStaves::NOTATION_ONLY);

    assert!(fret_numbers(&both) > 0);
    assert_eq!(fret_numbers(&tab), fret_numbers(&both));
    assert_eq!(fret_numbers(&notation), 0, "no tablature at all");
    // Each single staff takes less room than both.
    assert!(tab.height < both.height);
    assert!(notation.height < both.height);

    // With notation only, the cursor rows lie on the notation staff.
    let system = &notation.places.systems[0];
    assert!((system.tab_top - system.top).abs() < 1e-4);
    assert_eq!(system.strings, 6);
    let both_system = &both.places.systems[0];
    assert!(system.tab_bottom() < both_system.tab_top);
}

/// A tie within a measure draws its curve on the slash staff too.
#[test]
fn slash_notation_shows_a_tie_within_the_measure() {
    let mut song = testing::song(&[GUITAR_6], 1).unwrap();
    let at = |beat| gscore_model::BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(beat),
    };
    let _ = song
        .set_note(at(0), StringNumber::new(1).unwrap(), Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(1), StringNumber::new(1).unwrap(), Fret::new(5).unwrap())
        .unwrap();
    let _ = song
        .set_note_tie(at(1), StringNumber::new(1).unwrap(), true)
        .unwrap();
    let _ = song.set_track_staves(TrackIndex::new(0), TrackStaves::SLASH_ONLY);
    let laid = slash_layout(&song);
    let curves = laid
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Curve { .. } | DrawOp::Slur { .. }))
        .count();
    assert!(curves >= 1, "the tied slashes are joined by a curve");
}

/// A tie across a barline reaches the next measure's first slash.
#[test]
fn slash_notation_shows_a_tie_across_a_barline() {
    let mut song = testing::song(&[GUITAR_6], 2).unwrap();
    let at = |measure, beat| gscore_model::BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(beat),
    };
    let _ = song
        .set_note(
            at(0, 3),
            StringNumber::new(1).unwrap(),
            Fret::new(5).unwrap(),
        )
        .unwrap();
    let _ = song
        .set_note(
            at(1, 0),
            StringNumber::new(1).unwrap(),
            Fret::new(5).unwrap(),
        )
        .unwrap();
    let _ = song
        .set_note_tie(at(1, 0), StringNumber::new(1).unwrap(), true)
        .unwrap();
    let _ = song.set_track_staves(TrackIndex::new(0), TrackStaves::SLASH_ONLY);
    let laid = slash_layout(&song);
    let boundary = laid.places.measures[1].left;
    let crossing = laid
        .ops
        .iter()
        .filter(|op| match op {
            DrawOp::Curve { from, to, .. } | DrawOp::Slur { from, to, .. } => {
                from.x < boundary && to.x > boundary
            }
            _ => false,
        })
        .count();
    assert!(
        crossing >= 1,
        "the tie crosses the barline on the slash staff"
    );
}

fn slash_layout(song: &Song) -> Layout {
    let fonts = Fonts::bundled().unwrap();
    layout_track(song, TrackIndex::new(0), &LayoutOptions::default(), &fonts).unwrap()
}

/// A tab-only staff still shows the tuplets the notation staff would carry.
#[test]
fn tab_only_shows_tuplet_numbers() {
    let song = common::open("basic/note_lengths.gp");
    let layout = common::layout_tab_only(&song, 0);
    let texts: Vec<&str> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    // One bracket per run of the same tuplet, as the notation staff writes them: the
    // three quarter triplets of bar 7 cross a beat and still get one. Each number is
    // also a measure number.
    for tuplet in ["3", "5", "6", "7"] {
        let count = texts.iter().filter(|&&text| text == tuplet).count();
        assert_eq!(
            count, 2,
            "tuplet {tuplet:?} once in the tab (and its measure number): {texts:?}"
        );
    }
}

/// The stems of the rhythm under a tab (vertical notation lines ending below a system's
/// tab): (x, top, bottom).
fn rhythm_stems(layout: &Layout) -> Vec<(f32, f32, f32)> {
    layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                from,
                to,
                color: ColorToken::Notation,
                ..
            } if (from.x - to.x).abs() < 1e-6 => {
                let (top, bottom) = (from.y.min(to.y), from.y.max(to.y));
                layout
                    .places
                    .systems
                    .iter()
                    .any(|system| {
                        bottom > system.tab_bottom() + 1.0
                            && bottom < system.tab_bottom() + 6.0
                            && top > system.tab_top
                    })
                    .then_some((from.x, top, bottom))
            }
            _ => None,
        })
        .collect()
}

/// A tab without notation writes the rhythm under it, as Guitar Pro does: a stem per
/// beat (shorter for a half note, none for a whole note), beams, flags and dots; the
/// tuplet numbers move below it. With notation, the tab carries none.
#[test]
fn tab_only_shows_the_rhythm_under_the_tab() {
    let song = common::open("basic/note_lengths.gp");
    let tab = common::layout_tab_only(&song, 0);
    let stems = rhythm_stems(&tab);
    let in_measure = |index: usize| -> Vec<(f32, f32, f32)> {
        let place = &tab.places.measures[index];
        let bottom = tab.places.systems[place.system].tab_bottom();
        stems
            .iter()
            .copied()
            .filter(|(x, _, end)| {
                *x > place.left && *x < place.right && *end > bottom && *end < bottom + 6.0
            })
            .collect()
    };
    // Bar 1, a whole note: no stem.
    assert!(in_measure(0).is_empty(), "{:?}", in_measure(0));
    // Bar 2, a half and two quarters: the half's stem is short, below the tab, and ends
    // with the others; a quarter's reaches up to just under its fret number (the open
    // fourth string, inside the tab), as Guitar Pro draws it.
    let bar2 = in_measure(1);
    assert_eq!(bar2.len(), 3, "{bar2:?}");
    let system = &tab.places.systems[tab.places.measures[1].system];
    assert!(bar2[0].1 > system.tab_bottom());
    assert!((bar2[0].2 - bar2[1].2).abs() < 1e-4);
    let fourth_line = system.tab_top + 3.0 * system.string_spacing;
    assert!(
        bar2[1].1 > fourth_line && bar2[1].1 < fourth_line + system.string_spacing,
        "{:?} from line {fourth_line}",
        bar2[1]
    );
    // Beams (eighths and shorter), a flag (the lone dotted eighth) and dots.
    let below_a_tab = |y: f32| {
        tab.places
            .systems
            .iter()
            .any(|system| y > system.tab_bottom() && y < system.tab_bottom() + 6.0)
    };
    let beams = tab
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Rect { rect, color: ColorToken::Notation } if below_a_tab(rect.origin.y)))
        .count();
    assert!(beams > 10, "{beams} beams");
    let glyph_below = |wanted: fn(&Glyph) -> bool| {
        tab.ops.iter().any(|op| {
            matches!(op, DrawOp::Glyph { glyph, at, .. } if wanted(glyph) && below_a_tab(at.y))
        })
    };
    assert!(glyph_below(|glyph| matches!(glyph, Glyph::Flag(_))));
    assert!(glyph_below(|glyph| *glyph == Glyph::AugmentationDot));
    // The tuplet numbers are below the stems of their system.
    let tuplet = tab
        .ops
        .iter()
        .find_map(|op| match op {
            // Bold: not the measure number 5.
            DrawOp::Text {
                text,
                at,
                font: gscore_layout::TextFont::Bold,
                ..
            } if text == "5" => Some(at.y),
            _ => None,
        })
        .unwrap();
    let stems_of_its_system = stems
        .iter()
        .filter(|(_, top, _)| (*top - tuplet).abs() < 8.0)
        .map(|(_, _, bottom)| *bottom)
        .fold(f32::MIN, f32::max);
    assert!(
        stems_of_its_system > f32::MIN && tuplet > stems_of_its_system,
        "{tuplet} {stems_of_its_system}"
    );

    // With notation, the notation staff carries the rhythm and the tab none.
    let both = common::layout(&song, 0);
    assert!(rhythm_stems(&both).is_empty());
}

/// A single staff shown as several rows (standard notation and TAB) is joined by a bracket
/// at the system's start (a thick bar with a curved wing at each end); one row gets none.
#[test]
fn a_staff_shown_as_notation_and_tab_gets_a_bracket() {
    // The bracket's bar (its two ends) and where its wings stand.
    type Bracket = (Vec<(Point, Point)>, Vec<(Glyph, Point)>);
    let bracket = |layout: &Layout| -> Bracket {
        // A thick barline is as thick as the bar, but stands inside the measures.
        let first_left = layout.places.measures[0].left;
        let bars = layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Line {
                    from,
                    to,
                    thickness,
                    color: ColorToken::Barline,
                } if (*thickness - 0.5).abs() < 1e-6
                    && (from.x - to.x).abs() < 1e-6
                    && from.x < first_left =>
                {
                    Some((*from, *to))
                }
                _ => None,
            })
            .collect();
        let wings = layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Glyph {
                    glyph: glyph @ (Glyph::BracketTop | Glyph::BracketBottom),
                    at,
                    ..
                } => Some((*glyph, *at)),
                _ => None,
            })
            .collect();
        (bars, wings)
    };
    let both = layout(TrackStaves::NOTATION_AND_TAB);
    let (bars, wings) = bracket(&both);
    let systems = both.places.systems.len();
    assert_eq!(bars.len(), systems, "one bar per system: {bars:?}");
    assert_eq!(wings.len(), 2 * systems, "two wings per system: {wings:?}");
    let (from, to) = bars[0];
    assert!(to.y - from.y > 8.0, "the bar spans both rows");
    // The wings sit at the bar's ends, starting at its left edge.
    let (top, top_at) = wings[0];
    let (bottom, bottom_at) = wings[1];
    assert_eq!((top, bottom), (Glyph::BracketTop, Glyph::BracketBottom));
    assert!((top_at.y - from.y).abs() < 1e-6 && (bottom_at.y - to.y).abs() < 1e-6);
    assert!((top_at.x - (from.x - 0.25)).abs() < 1e-6);
    // The bar stands left of the line that joins the rows.
    let joining = both.ops.iter().any(|op| {
        matches!(op, DrawOp::Line { from: start, to: end, color: ColorToken::Barline, .. }
            if (start.x - end.x).abs() < 1e-6
                && start.x > from.x + 0.25
                && (start.y - from.y).abs() < 1e-6
                && (end.y - to.y).abs() < 1e-6)
    });
    assert!(joining, "the joining line stands right of the bracket");
    // One row alone has no bracket.
    for staves in [TrackStaves::TAB_ONLY, TrackStaves::NOTATION_ONLY] {
        let (bars, wings) = bracket(&layout(staves));
        assert!(bars.is_empty() && wings.is_empty());
    }
}

/// Slash notation is a staff of its own: rhythm slashes on one line, without a clef, and
/// it combines with the other two staves as the top one, joined to them at the start.
#[test]
fn slash_notation_is_a_staff_of_its_own_and_combines() {
    let is_slash = |op: &DrawOp| matches!(op, DrawOp::Line { thickness, .. } if (*thickness - 0.24).abs() < 1e-6);
    let slash = layout(TrackStaves::SLASH_ONLY);
    assert_eq!(fret_numbers(&slash), 0, "no tablature");
    assert!(
        !slash.ops.iter().any(|op| matches!(
            op,
            DrawOp::Glyph {
                glyph: Glyph::GClef | Glyph::GClef8vb,
                ..
            }
        )),
        "the slash staff has no clef"
    );
    assert!(slash.ops.iter().any(is_slash), "a rhythm slash is drawn");

    let tab_and_slash = layout(TrackStaves::TAB_AND_SLASH);
    assert!(fret_numbers(&tab_and_slash) > 0, "the tablature stays");
    assert!(tab_and_slash.height > slash.height);

    let all = layout(TrackStaves::ALL_STAVES);
    assert!(fret_numbers(&all) > 0);
    assert!(all.height > tab_and_slash.height, "notation adds a staff");
    // The slashes are above the notation's clef, and the tab's numbers below it.
    let lowest_slash = all
        .ops
        .iter()
        .filter(|op| is_slash(op))
        .filter_map(|op| match op {
            DrawOp::Line { from, to, .. } => Some(from.y.max(to.y)),
            _ => None,
        })
        .fold(f32::MIN, f32::max);
    let clef = all
        .ops
        .iter()
        .find_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::GClef8vb,
                at,
                ..
            } => Some(at.y),
            _ => None,
        })
        .unwrap();
    assert!(lowest_slash < clef - 4.0, "the slash staff is on top");
    // One line at the system's start joins the slash staff to the tab below.
    let lowest_fret = all
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text {
                at,
                color: ColorToken::FretNumber,
                ..
            } => Some(at.y),
            _ => None,
        })
        .fold(f32::MIN, f32::max);
    let start = all.ops.iter().find(|op| {
        matches!(op, DrawOp::Line { from, to, color: ColorToken::Barline, .. }
            if (from.x - to.x).abs() < 1e-3
                && from.y.min(to.y) < lowest_slash - 1.0
                && from.y.max(to.y) > lowest_fret)
    });
    assert!(
        start.is_some(),
        "a line joins the slash staff to the others"
    );
}

/// The horizontal screen view puts every measure on one line and widens the page to it.
#[test]
fn a_single_line_layout_is_wider_than_the_page() {
    let song = common::open("basic/note_lengths.gp");
    let fonts = Fonts::bundled().unwrap();
    let endless = |single_line| {
        let options = LayoutOptions {
            single_line,
            ..LayoutOptions::default()
        };
        layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap()
    };
    let broken = endless(false);
    let one_line = endless(true);
    assert!(broken.places.systems.len() > 1, "the score wraps normally");
    assert_eq!(one_line.places.systems.len(), 1, "everything on one line");
    assert!(
        one_line.width > broken.width,
        "the line is as wide as the whole score: {} vs {}",
        one_line.width,
        broken.width
    );
}

/// The layout reports the marks a click can open an editor for: the header's tempo and
/// tunings, the section names and the first bar's time signature.
#[test]
fn the_layout_reports_its_clickable_marks() {
    use gscore_layout::ScoreMarkKind;

    let song = common::open("basic/multi_staff.gp");
    let fonts = Fonts::bundled().unwrap();
    let layout =
        layout_track(&song, TrackIndex::new(0), &LayoutOptions::default(), &fonts).unwrap();
    let has = |kind: ScoreMarkKind| layout.marks.iter().any(|mark| mark.kind == kind);
    let first = MeasureIndex::new(0);
    assert!(has(ScoreMarkKind::Tempo { measure: first }));
    assert!(has(ScoreMarkKind::Section { measure: first }));
    assert!(has(ScoreMarkKind::Section {
        measure: MeasureIndex::new(4)
    }));
    assert!(has(ScoreMarkKind::TimeSignature { measure: first }));
    assert!(has(ScoreMarkKind::Tuning {
        track: TrackIndex::new(0)
    }));
    // Every mark has a box, and a point in it finds the mark again.
    for mark in &layout.marks {
        assert!(mark.rect.width > 0.0 && mark.rect.height > 0.0, "{mark:?}");
        let middle = Point::new(
            mark.rect.origin.x + mark.rect.width / 2.0,
            mark.rect.origin.y + mark.rect.height / 2.0,
        );
        assert!(layout.mark_at(middle).is_some());
    }
    // A point beside the page's marks finds none.
    assert_eq!(layout.mark_at(Point::new(-5.0, -5.0)), None);
}

/// A drum track is written on a percussion staff; its tablature switch adds a drum tab
/// below it that carries each hit's MIDI drum note.
#[test]
fn a_drum_track_gets_a_tablature_from_its_tablature_switch() {
    let mut song = common::open("basic/multi_staff.gp");
    let fonts = Fonts::bundled().unwrap();
    let drums = song
        .tracks()
        .find(|track| track.is_percussion())
        .expect("a drum track")
        .index();
    let fret_numbers = |song: &Song| -> Vec<String> {
        layout_track(song, drums, &LayoutOptions::default(), &fonts)
            .unwrap()
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Text {
                    text,
                    color: ColorToken::FretNumber,
                    ..
                } => Some(text.clone()),
                _ => None,
            })
            .collect()
    };
    // The file's kit shows its percussion staff alone.
    assert!(!song.track(drums).unwrap().staves().tablature());
    assert!(fret_numbers(&song).is_empty(), "no tab as the file has it");
    let _ = song
        .set_track_staves(drums, TrackStaves::NOTATION_AND_TAB)
        .unwrap();
    let numbers = fret_numbers(&song);
    // The closed hi-hat (42) and the bass drum (35) of the first bar.
    assert!(numbers.iter().any(|number| number == "42"), "{numbers:?}");
    assert!(numbers.iter().any(|number| number == "35"), "{numbers:?}");
}

/// The song's key signature does not reach the percussion staff: no key signature and no
/// natural signs before the drums its sharps would alter.
#[test]
fn a_drum_staff_takes_no_accidentals_from_the_key() {
    let mut song = common::open("basic/multi_staff.gp");
    let fonts = Fonts::bundled().unwrap();
    let drums = song
        .tracks()
        .find(|track| track.is_percussion())
        .expect("a drum track")
        .index();
    // Seven sharps alter every letter.
    let _ = song
        .set_key_signature(MeasureIndex::new(0), 7, false)
        .unwrap();
    let layout = layout_track(&song, drums, &LayoutOptions::default(), &fonts).unwrap();
    let accidentals: Vec<Glyph> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph { glyph, .. }
                if matches!(glyph, Glyph::Natural | Glyph::Sharp | Glyph::Flat) =>
            {
                Some(*glyph)
            }
            _ => None,
        })
        .collect();
    assert!(accidentals.is_empty(), "{accidentals:?}");
}

/// A score view chooses a track's staves in the options; the track keeps its own, and the
/// cache lays the track out again when the choice changes.
#[test]
fn a_views_staves_override_the_tracks_own_also_through_the_cache() {
    let song = song_with(TrackStaves::NOTATION_AND_TAB);
    let fonts = Fonts::bundled().unwrap();
    let track = TrackIndex::new(0);
    let with = |staves: Option<TrackStaves>| LayoutOptions {
        track_staves: staves.map(|staves| (track, staves)).into_iter().collect(),
        ..LayoutOptions::default()
    };
    let own = layout_track(&song, track, &with(None), &fonts).unwrap();
    let notation = layout_track(
        &song,
        track,
        &with(Some(TrackStaves::NOTATION_ONLY)),
        &fonts,
    )
    .unwrap();
    assert!(fret_numbers(&own) > 0);
    assert_eq!(fret_numbers(&notation), 0, "the view shows no tab");
    assert_eq!(
        song.track(track).unwrap().staves(),
        TrackStaves::NOTATION_AND_TAB,
        "the track keeps its own"
    );

    let mut cache = gscore_layout::LayoutCache::default();
    let cached = |cache: &mut gscore_layout::LayoutCache, staves| {
        cache
            .layout_tracks(&song, &[track], track, &with(staves), &fonts)
            .unwrap()
    };
    // Each choice through one cache draws what a fresh layout of that choice draws.
    for staves in [
        Some(TrackStaves::TAB_ONLY),
        Some(TrackStaves::NOTATION_ONLY),
        None,
        Some(TrackStaves::SLASH_ONLY),
        Some(TrackStaves::NOTATION_ONLY),
    ] {
        let fresh = layout_track(&song, track, &with(staves), &fonts).unwrap();
        assert_eq!(cached(&mut cache, staves).ops, fresh.ops, "{staves:?}");
    }
}
