//! Properties every layout must have, whatever the song: no panic, finite coordinates on
//! the page, one fret number per note, one staff line per string.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{
    ColorToken, DrawOp, Fonts, Glyph, Layout, LayoutError, LayoutOptions, Point, layout_track,
};
use gscore_model::testing::{self, BASS_4, GUITAR_6, GUITAR_7, GUITAR_8};
use gscore_model::{BeatKind, MeasureIndex, NoteKind, Song, SystemBreak, TrackIndex};

/// Every point of every operation.
fn points(op: &DrawOp) -> Vec<Point> {
    match op {
        DrawOp::Line { from, to, .. } => vec![*from, *to],
        DrawOp::Rect { rect, .. } => vec![
            rect.origin,
            Point::new(rect.origin.x + rect.width, rect.origin.y + rect.height),
        ],
        DrawOp::Curve {
            from,
            to,
            control1,
            control2,
            ..
        } => vec![*from, *to, *control1, *control2],
        DrawOp::Slur { .. } => op.slur_outline(),
        DrawOp::Polygon { points, .. } => points.clone(),
        DrawOp::Glyph { at, .. } | DrawOp::Text { at, .. } | DrawOp::VerticalText { at, .. } => {
            vec![*at]
        }
        DrawOp::Mark(_) => panic!("a finished layout has no tags"),
    }
}

/// Everything lies on the page and no number is NaN or infinite.
fn assert_on_page(layout: &Layout, what: &str) {
    assert!(
        layout.width.is_finite() && layout.height.is_finite(),
        "{what}"
    );
    for op in &layout.ops {
        for p in points(op) {
            assert!(p.x.is_finite() && p.y.is_finite(), "{what}: {op:?}");
            assert!(
                (0.0..=layout.width).contains(&p.x) && (0.0..=layout.height).contains(&p.y),
                "{what}: {op:?} is off the page ({} x {})",
                layout.width,
                layout.height
            );
        }
    }
}

/// The notes layout should show as fret numbers. A tie continuation is not written within a
/// measure (the origin already carries the note), but one carried into a measure's first
/// column is written as `(7)`.
fn shown_notes(song: &Song, track: usize) -> usize {
    let track = song.track(TrackIndex::new(track)).unwrap();
    let mut count = 0;
    for measure in track.measures() {
        for voice in measure.voices() {
            let mut first = true;
            for beat in voice.beats() {
                if beat.kind() == BeatKind::Empty {
                    continue;
                }
                if beat.kind() == BeatKind::Normal {
                    for note in beat.notes() {
                        match note.kind() {
                            NoteKind::Normal | NoteKind::Dead => count += 1,
                            NoteKind::Tie if first && !beat.is_grace() => count += 1,
                            _ => {}
                        }
                        // An attached grace note is written as a small fret number too.
                        if !beat.is_grace() && note.grace().is_some() {
                            count += 1;
                        }
                    }
                }
                if !beat.is_grace() {
                    first = false;
                }
            }
        }
    }
    count
}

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

fn staff_lines(layout: &Layout) -> usize {
    layout
        .ops
        .iter()
        .filter(|op| {
            matches!(
                op,
                DrawOp::Line {
                    color: ColorToken::Staff,
                    ..
                }
            )
        })
        .count()
}

/// Rows of staff lines (distinct y positions), which is strings times systems.
fn systems(layout: &Layout, strings: usize) -> usize {
    staff_lines(layout) / strings
}

#[test]
fn every_test_file_lays_out_on_the_page_with_one_fret_number_per_note() {
    for file in common::TESTDATA {
        let song = common::open(file);
        for track in 0..song.track_count() {
            let layout = common::layout(&song, track);
            let what = format!("{file} track {}", track + 1);
            assert_on_page(&layout, &what);
            // A drum kit is written on a percussion staff, without fret numbers unless
            // its tablature switch asks for the drum tab.
            let view = song.track(TrackIndex::new(track)).unwrap();
            let plain_kit = view.is_percussion() && !view.staves().tablature();
            let expected = if plain_kit {
                0
            } else {
                shown_notes(&song, track)
            };
            assert_eq!(fret_numbers(&layout), expected, "{what}");
            assert_eq!(
                layout,
                common::layout(&song, track),
                "{what}: not deterministic"
            );
        }
    }
}

#[test]
fn every_string_count_gets_one_line_per_string() {
    for tuning in [BASS_4, GUITAR_6, GUITAR_7, GUITAR_8] {
        let song = testing::song(&[tuning], 3).unwrap();
        let layout = common::layout_tab_only(&song, 0);
        assert_on_page(&layout, &format!("{} strings", tuning.len()));
        assert_eq!(staff_lines(&layout) % tuning.len(), 0);
        assert_eq!(
            systems(&layout, tuning.len()),
            1,
            "three empty measures fit one line"
        );
    }
}

/// The most measures any one line holds.
fn max_per_line(layout: &Layout) -> usize {
    (0..layout.places.systems.len())
        .map(|system| {
            layout
                .places
                .measures
                .iter()
                .filter(|place| place.system == system)
                .count()
        })
        .max()
        .unwrap_or(0)
}

/// B5: the vertical screen view ignores the bars per line so a wide window fills the line; the
/// page view keeps them.
#[test]
fn the_screen_view_fills_a_wide_line_and_the_page_keeps_its_bar_limit() {
    let fonts = Fonts::bundled().unwrap();
    let mut song = testing::song(&[GUITAR_6], 8).unwrap();
    let _ = song
        .set_line_rules(
            gscore_model::LineScope::Track(TrackIndex::new(0)),
            Some(gscore_model::LineRules {
                bars: Some(gscore_model::LineBars::Number(2)),
                ..gscore_model::LineRules::default()
            }),
        )
        .unwrap();
    let layout =
        |options: &LayoutOptions| layout_track(&song, TrackIndex::new(0), options, &fonts).unwrap();

    // The page keeps two bars a line, at A4 and at a wide width alike.
    let a4 = layout(&LayoutOptions::default().on_pages());
    assert_eq!(max_per_line(&a4), 2);
    let wide_page = layout(
        &LayoutOptions {
            page_width: 1000.0,
            ..LayoutOptions::default()
        }
        .on_pages(),
    );
    assert_eq!(max_per_line(&wide_page), 2, "paper keeps the limit");

    // A wide screen fills its line: clearly more bars than the page, on fewer lines.
    let screen = layout(&LayoutOptions {
        page_width: 1000.0,
        ignore_bars_per_system: true,
        ..LayoutOptions::default()
    });
    assert!(
        max_per_line(&screen) > 2,
        "{} bars on the widest line",
        max_per_line(&screen)
    );
    assert!(screen.places.systems.len() < a4.places.systems.len());
    // Without the screen view's word, the limit still holds: only a screen view drops it.
    let limited = layout(&LayoutOptions {
        page_width: 1000.0,
        ..LayoutOptions::default()
    });
    assert_eq!(max_per_line(&limited), 2);
}

#[test]
fn the_screen_view_drops_the_stored_line_breaks_that_make_up_the_file_layout() {
    let fonts = Fonts::bundled().unwrap();
    let mut song = testing::song(&[GUITAR_6], 12).unwrap();
    // GP7 keeps a track's lines as a line break on each line's first bar (its
    // `SystemsLayout`, read into the measures by the importer), not only as a bar count.
    for bar in [3, 6, 9] {
        let _ = song
            .set_system_break(
                TrackIndex::new(0),
                MeasureIndex::new(bar),
                SystemBreak::Line,
            )
            .unwrap();
    }
    let track = gscore_model::LineScope::Track(TrackIndex::new(0));
    let _ = song.take_file_lines(track).unwrap();
    let layout =
        |options: &LayoutOptions| layout_track(&song, TrackIndex::new(0), options, &fonts).unwrap();

    // The page keeps the file's four lines of three bars.
    assert_eq!(
        max_per_line(&layout(&LayoutOptions::default().on_pages())),
        3
    );

    // A wide screen drops those breaks and fills the line with as many bars as fit.
    let screen = LayoutOptions {
        page_width: 1000.0,
        ignore_bars_per_system: true,
        ..LayoutOptions::default()
    };
    assert!(
        max_per_line(&layout(&screen)) > 3,
        "the screen fills its own line instead of keeping the file's three bars"
    );
}

#[test]
fn long_songs_break_into_lines_that_fit_the_page() {
    let song = testing::song(&[GUITAR_6], 200).unwrap();
    let layout = common::layout_tab_only(&song, 0);
    assert_on_page(&layout, "200 measures");
    assert!(systems(&layout, 6) > 10, "{} systems", systems(&layout, 6));
    let right_margin = LayoutOptions::default().page_width - LayoutOptions::default().margin_right;
    for op in &layout.ops {
        if let DrawOp::Line { to, .. } = op {
            assert!(to.x <= right_margin + 1e-3, "{op:?} runs into the margin");
        }
    }
}

#[test]
fn songs_without_tracks_or_measures_are_handled() {
    let fonts = Fonts::bundled().unwrap();
    let options = LayoutOptions::default();
    let missing = layout_track(&testing::empty(), TrackIndex::new(0), &options, &fonts);
    assert_eq!(missing, Err(LayoutError::NoSuchTrack(TrackIndex::new(0))));
    let one = testing::one_measure().unwrap();
    assert!(layout_track(&one, TrackIndex::new(1), &options, &fonts).is_err());

    let no_measures = testing::song(&[GUITAR_6], 0).unwrap();
    let layout = common::layout(&no_measures, 0);
    assert_on_page(&layout, "no measures");
    assert_eq!(staff_lines(&layout), 0, "no measures, no staff");
}

#[test]
fn odd_options_do_not_panic() {
    let fonts = Fonts::bundled().unwrap();
    let song = common::open("basic/note_lengths.gp");
    for options in [
        LayoutOptions {
            page_width: 1.0,
            ..LayoutOptions::default()
        },
        LayoutOptions {
            page_width: 0.0,
            margin_left: 100.0,
            margin_right: 100.0,
            ..LayoutOptions::default()
        },
        LayoutOptions {
            tab_line_spacing: f32::NAN,
            fret_size: f32::INFINITY,
            ..LayoutOptions::default()
        },
        LayoutOptions {
            spacing: gscore_layout::Spacing {
                quarter: -5.0,
                doubling_ratio: 0.0,
                halving_ratio: f32::NAN,
                min_space: f32::NAN,
                min_gap: -1.0,
                barline_padding: f32::NAN,
            },
            ..LayoutOptions::default()
        },
    ] {
        // Nonsense settings may give a nonsense picture, but never a panic.
        let _ = layout_track(&song, TrackIndex::new(0), &options, &fonts);
    }
}

#[test]
fn notes_below_their_string_show_a_negative_number() {
    // A note below its open string shows how far below it is, a
    // damaged one a `?`; a note on a 9th string of a 6-string guitar has no
    // line and is left out. They are listed by the model as issues.
    let song = testing::one_beat_with_raw_notes(&[(1, -7), (2, 5), (3, 300), (9, 3)]).unwrap();
    assert_eq!(song.issues().len(), 3, "{:?}", song.issues());
    let layout = common::layout(&song, 0);
    assert_on_page(&layout, "odd notes");
    let texts: Vec<&str> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text {
                text,
                color: ColorToken::FretNumber,
                ..
            } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, ["-7", "5", "?"]);
}

#[test]
fn bold_fret_numbers_are_drawn_in_the_bold_face() {
    let song = common::with_notes(testing::song(&[GUITAR_6], 1).unwrap(), &[(0, 0, 1, 12)]);
    let fonts = Fonts::bundled().unwrap();
    let regular = layout_track(
        &song,
        TrackIndex::new(0),
        &LayoutOptions {
            notation: false,
            ..LayoutOptions::default()
        },
        &fonts,
    )
    .unwrap();
    let bold = layout_track(
        &song,
        TrackIndex::new(0),
        &LayoutOptions {
            notation: false,
            fret_bold: true,
            ..LayoutOptions::default()
        },
        &fonts,
    )
    .unwrap();
    let faces = |layout: &Layout| -> Vec<(String, gscore_layout::TextFont, f32)> {
        layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Text {
                    text,
                    font,
                    size,
                    color: ColorToken::FretNumber,
                    ..
                } => Some((text.clone(), *font, *size)),
                _ => None,
            })
            .collect()
    };
    assert_eq!(
        faces(&regular),
        [("12".to_owned(), gscore_layout::TextFont::Regular, 1.5)]
    );
    assert_eq!(
        faces(&bold),
        [("12".to_owned(), gscore_layout::TextFont::Bold, 1.5)]
    );
    assert_on_page(&bold, "bold fret numbers");
}

/// A note never sits right against the barline at either end of a measure.
#[test]
fn notes_keep_their_distance_from_barlines() {
    let song = common::with_notes(testing::song(&[GUITAR_6], 1).unwrap(), &[(0, 0, 1, 0)]);
    let layout = common::layout(&song, 0);
    let barlines: Vec<f32> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Line {
                to,
                color: ColorToken::Barline,
                ..
            } => Some(to.x),
            _ => None,
        })
        .collect();
    let notes: Vec<f32> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text {
                at,
                color: ColorToken::FretNumber,
                ..
            } => Some(at.x),
            _ => None,
        })
        .collect();
    assert_eq!(notes.len(), 1, "one note");
    assert!(barlines.len() >= 2, "a start and an end line");
    let padding = LayoutOptions::default().spacing.barline_padding;
    for note in &notes {
        for barline in &barlines {
            assert!(
                (note - barline).abs() >= padding,
                "note at {note} is {:.2} from a barline at {barline} (want {padding})",
                (note - barline).abs()
            );
        }
    }
}

/// The ornaments file must actually show its effects, not just the note grid.
#[test]
fn ornaments_are_drawn_on_the_tab_staff() {
    let song = common::open("basic/ornaments.gp");
    let layout = common::layout(&song, 0);
    assert_on_page(&layout, "ornaments");
    let texts: Vec<&str> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for expected in [
        "(0)",      // ghost note in parentheses
        "7",        // harmonics, in a diamond
        "let ring", // let-ring row
        "full",     // bend amount
        "sl.",      // legato slide
        "H",        // hammer-on
        "P",        // pull-off
        "P.H. 19",  // pinch harmonic
        "-3",       // whammy dive
    ] {
        assert!(texts.contains(&expected), "missing {expected:?}: {texts:?}");
    }
    // Only the ghost note is parenthesized; the tie continuation is not written at all.
    assert_eq!(texts.iter().filter(|text| **text == "(0)").count(), 1);
    let glyph_count = |wanted: Glyph| {
        layout
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Glyph { glyph, .. } if *glyph == wanted))
            .count()
    };
    // With notation, accents and the staccato dot are engraved by the noteheads.
    let either = |above, below| glyph_count(above) + glyph_count(below);
    assert_eq!(either(Glyph::AccentAbove, Glyph::AccentBelow), 1, "accent");
    assert_eq!(
        either(Glyph::MarcatoAbove, Glyph::MarcatoBelow),
        1,
        "heavy accent"
    );
    assert_eq!(
        either(Glyph::StaccatoAbove, Glyph::StaccatoBelow),
        1,
        "staccato"
    );
    // The tab-only layout keeps them on the tab.
    let tab_only = common::layout_tab_only(&song, 0);
    for expected in [Glyph::AccentAbove, Glyph::MarcatoBelow] {
        assert!(
            tab_only
                .ops
                .iter()
                .any(|op| matches!(op, DrawOp::Glyph { glyph, .. } if *glyph == expected)),
            "tab-only {expected:?}"
        );
    }
    assert!(
        layout
            .ops
            .iter()
            .any(|op| matches!(op, DrawOp::Curve { .. })),
        "slurs and bends are curves"
    );
}

#[test]
fn notation_adds_a_five_line_staff_and_one_notehead_per_note() {
    use gscore_layout::Glyph;
    // DADGAD: six open strings as eighths, then a quarter rest; one system.
    let song = common::open("basic/steel_guitar_dadgad.gp");
    let with = common::layout(&song, 0);
    let without = common::layout_tab_only(&song, 0);
    assert_on_page(&with, "notation");
    // Staff lines run across the system; ledger lines (also staff-colored) are short.
    let long_lines = |layout: &Layout| {
        layout
            .ops
            .iter()
            .filter(|op| {
                matches!(op, DrawOp::Line { from, to, color: ColorToken::Staff, .. }
                    if to.x - from.x > 10.0)
            })
            .count()
    };
    assert_eq!(long_lines(&with), long_lines(&without) + 5);
    let glyphs = |layout: &Layout, wanted: Glyph| {
        layout
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Glyph { glyph, .. } if *glyph == wanted))
            .count()
    };
    assert_eq!(glyphs(&with, Glyph::NoteheadBlack), 6);
    assert_eq!(glyphs(&with, Glyph::GClef8vb), 1);
    // The rest is written in the notation only, as in Guitar Pro.
    assert_eq!(glyphs(&with, Glyph::RestQuarter), 1);
    assert_eq!(glyphs(&without, Glyph::RestQuarter), 1);
    // Bass tracks get the bass clef.
    let bass = common::layout(&testing::song(&[BASS_4], 1).unwrap(), 0);
    assert_eq!(glyphs(&bass, Glyph::FClef8vb), 1);
}

/// The staff test file changes clefs through the score: treble, bass, alto, tenor, treble.
#[test]
fn clef_changes_are_read_and_drawn() {
    let song = common::open("basic/staff.gp");
    let layout = common::layout(&song, 0);
    let count = |wanted: Glyph| {
        layout
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Glyph { glyph, .. } if *glyph == wanted))
            .count()
    };
    assert!(count(Glyph::GClef8vb) >= 1, "treble clef");
    assert!(count(Glyph::FClef8vb) >= 1, "bass clef change");
    assert!(
        count(Glyph::CClef8vb) >= 2,
        "alto and tenor clef changes (got {})",
        count(Glyph::CClef8vb)
    );
}

/// The staff file's free-time measure says so, and its time signature is in parentheses.
#[test]
fn free_time_is_written_over_its_measure() {
    let song = common::open("basic/staff.gp");
    let layout = common::layout(&song, 0);
    let texts: Vec<&str> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        texts.iter().filter(|text| **text == "Free time").count() == 1,
        "{texts:?}"
    );
}

/// A run of free-time bars is marked once, where it starts: the bars after it repeat
/// neither "Free time" nor the time signature (each keeps its dashed barline).
#[test]
fn a_run_of_free_time_bars_is_marked_once() {
    use gscore_model::MeasureIndex;
    let count = |song: &Song| {
        let layout = common::layout(song, 0);
        let labels = layout
            .ops
            .iter()
            .filter(|op| matches!(op, DrawOp::Text { text, .. } if text == "Free time"))
            .count();
        let digits = layout
            .ops
            .iter()
            .filter(|op| {
                matches!(
                    op,
                    DrawOp::Glyph {
                        glyph: Glyph::TimeSigDigit(_),
                        ..
                    }
                )
            })
            .count();
        (labels, digits)
    };
    let mut song = common::open("basic/staff.gp");
    let alone = count(&song);
    // Bar 7 is free; bar 8 joins it.
    let _ = song.set_free_time(MeasureIndex::new(7), true).unwrap();
    let run = count(&song);
    assert_eq!(run.0, 1, "one label for the run");
    assert_eq!(run.1, alone.1, "no second time signature inside the run");
}

/// Bar repetitions are read and drawn: the staff file repeats measures 9 to 11.
#[test]
fn simile_marks_are_read_and_drawn() {
    use gscore_model::{MeasureIndex, SimileMark};
    let song = common::open("basic/staff.gp");
    let track = song.track(TrackIndex::new(0)).unwrap();
    assert_eq!(
        track.measure(MeasureIndex::new(8)).unwrap().simile_mark(),
        Some(SimileMark::Simple)
    );
    assert_eq!(
        track.measure(MeasureIndex::new(9)).unwrap().simile_mark(),
        Some(SimileMark::FirstOfDouble)
    );
    assert_eq!(
        track.measure(MeasureIndex::new(10)).unwrap().simile_mark(),
        Some(SimileMark::SecondOfDouble)
    );
    let layout = common::layout(&song, 0);
    let slashes = layout
        .ops
        .iter()
        .filter(
            |op| matches!(op, DrawOp::Line { thickness, .. } if (*thickness - 0.16).abs() < 1e-6),
        )
        .count();
    assert!(
        slashes >= 5,
        "one simple mark and two double marks: {slashes}"
    );
}

/// Octave signs are read from the file and written over/under the staff.
#[test]
fn octave_signs_are_read_and_drawn() {
    let song = common::open("basic/staff.gp");
    let layout = common::layout(&song, 0);
    let texts: Vec<&str> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for sign in ["8va", "8vb", "15ma", "15mb"] {
        assert!(texts.contains(&sign), "missing {sign:?}: {texts:?}");
    }
}

/// The chord diagram of the staff file is read and drawn with its name and shape.
#[test]
fn chord_diagrams_are_read_and_drawn() {
    let song = common::open("basic/staff.gp");
    let diagram = song
        .track(TrackIndex::new(0))
        .unwrap()
        .measures()
        .flat_map(|measure| {
            measure
                .voices()
                .flat_map(|voice| voice.beats())
                .filter_map(|beat| beat.chord_diagram())
        })
        .next()
        .expect("the file has a chord diagram");
    assert_eq!(diagram.name, "Gb7/#11");
    assert_eq!(diagram.string_count, 6);
    assert!(!diagram.frets.is_empty());
    let layout = common::layout(&song, 0);
    let texts: Vec<&str> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"Gb7/#11"), "{texts:?}");
    // Its fingers stand under it, from the lowest string: 2, 3, 4 and 1.
    assert_eq!(diagram.finger(4), Some(gscore_model::Finger::Index));
    for finger in ["1", "2", "3", "4"] {
        assert!(texts.contains(&finger), "{texts:?}");
    }
    // The diagram has its own row: its grid ends above the beat text of the same system
    // ("Octaves"), instead of running into it.
    let baseline = |wanted: &str| {
        layout
            .ops
            .iter()
            .find_map(|op| match op {
                DrawOp::Text { text, at, .. } if text == wanted => Some(at.y),
                _ => None,
            })
            .unwrap()
    };
    let grid_bottom = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            // The dots are the round polygons (arrowheads have three corners).
            DrawOp::Polygon { points, .. } if points.len() > 8 => {
                points.iter().map(|p| p.y).reduce(f32::max)
            }
            _ => None,
        })
        .reduce(f32::max)
        .expect("the diagram's dots");
    assert!(baseline("Gb7/#11") < grid_bottom);
    assert!(grid_bottom + 1.0 < baseline("Octaves") - 1.0);
}

/// The staff file's repeats, alternative endings and key change are read and drawn.
#[test]
fn repeats_endings_and_key_changes_come_from_the_staff_file() {
    use gscore_model::MeasureIndex;
    let song = common::open("basic/staff.gp");
    let first = song.repeat(MeasureIndex::new(0)).unwrap();
    assert!(first.start);
    let second = song.repeat(MeasureIndex::new(1)).unwrap();
    assert_eq!(second.end_repeats, Some(1), "one repeat back to the start");
    assert_eq!(second.endings, 1);
    assert_eq!(
        song.repeat(MeasureIndex::new(2)).unwrap().endings,
        2,
        "the second ending"
    );
    let key = song.key_signature(MeasureIndex::new(2)).unwrap();
    assert_eq!((key.key, key.minor), (-4, true));
    assert!(song.free_time(MeasureIndex::new(6)).unwrap());

    let layout = common::layout(&song, 0);
    let texts: Vec<&str> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for label in ["1.", "2."] {
        assert!(
            texts.contains(&label),
            "missing ending {label:?}: {texts:?}"
        );
    }
    assert!(
        layout.ops.iter().any(|op| matches!(
            op,
            DrawOp::Glyph {
                glyph: Glyph::RepeatDot,
                ..
            }
        )),
        "repeat dots are drawn"
    );
}

/// Time signature changes are laid out: 3/8 in a 4/4 piece.
#[test]
fn time_signature_changes_are_laid_out() {
    use gscore_model::{MeasureIndex, TimeSignature};
    let mut song = testing::song(&[GUITAR_6], 2).unwrap();
    let signature = TimeSignature::new(3, 8).unwrap();
    let _change = song.set_time_signature(MeasureIndex::new(1), 3, 8).unwrap();
    let track = song.track(TrackIndex::new(0)).unwrap();
    assert_eq!(
        track
            .measure(MeasureIndex::new(1))
            .unwrap()
            .time_signature()
            .unwrap(),
        signature
    );
    let layout = common::layout(&song, 0);
    let digits: Vec<u8> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Glyph {
                glyph: Glyph::TimeSigDigit(digit),
                ..
            } => Some(digit.get()),
            _ => None,
        })
        .collect();
    assert!(digits.contains(&3), "the numerator: {digits:?}");
    assert!(digits.contains(&8), "the denominator: {digits:?}");
}

/// A voice track has standard notation: Guitar Pro writes its notes on stand-in strings,
/// negative frets included, which give the pitches.
#[test]
fn a_voice_track_is_written_in_standard_notation() {
    use gscore_layout::Glyph;
    // A whole note on the stand-in low E, 7 below it (A1), and one 5 above (A2).
    let song = testing::voice_with_raw_notes(&[(6, -7), (5, 0)]).unwrap();
    let layout = common::layout(&song, 0);
    let heads = layout
        .ops
        .iter()
        .filter(|op| {
            matches!(
                op,
                DrawOp::Glyph {
                    glyph: Glyph::NoteheadWhole,
                    ..
                }
            )
        })
        .count();
    assert_eq!(heads, 2, "both notes, the negative fret too");
}

/// Stems and beams under a tab: always without standard notation, beside it only where the
/// song asks for them, and never under a track without a tab.
#[test]
fn the_tab_carries_its_rhythm_beside_notation_only_when_asked() {
    use gscore_model::TrackStaves;
    let mut song = common::open("basic/steel_guitar_dadgad.gp");
    let track = TrackIndex::new(0);
    let lines = |song: &Song, tab_rhythm| {
        let options = LayoutOptions {
            tab_rhythm,
            ..LayoutOptions::default()
        };
        let layout = layout_track(song, track, &options, &Fonts::bundled().unwrap()).unwrap();
        let ops = layout.ops.len();
        (ops, layout.height)
    };
    let mut check = |staves, more| {
        let _ = song.set_track_staves(track, staves).unwrap();
        let (hidden, shown) = (lines(&song, false), lines(&song, true));
        assert_eq!(shown.0 > hidden.0, more, "{staves:?}: ink");
        assert_eq!(shown.1 > hidden.1, more, "{staves:?}: room");
    };
    check(TrackStaves::NOTATION_AND_TAB, true);
    check(TrackStaves::TAB_ONLY, false);
    check(TrackStaves::NOTATION_ONLY, false);
}

/// Each voice's rhythm goes to its own side of the tab, and one voice's at most to a side; a
/// voice the track never uses takes no room.
#[test]
fn the_tab_writes_each_voices_rhythm_where_the_song_says() {
    use gscore_layout::{ColorToken, DrawOp};
    use gscore_model::TabRhythm::{self, Above, Below, Hidden};
    use gscore_model::{BeatIndex, BeatPosition, Fret, StaffIndex, StringNumber, VoiceIndex};
    let fonts = Fonts::bundled().unwrap();
    // The stems over and under the tab, and the height.
    let look = |song: &Song, tab_voices: [TabRhythm; 4]| {
        let options = LayoutOptions {
            notation: false,
            tab_voices,
            ..LayoutOptions::default()
        };
        let layout = layout_track(song, TrackIndex::new(0), &options, &fonts).unwrap();
        let place = &layout.places.systems[0];
        let bottom = place.tab_top + 5.0 * place.string_spacing;
        let (mut over, mut under) = (0, 0);
        for op in &layout.ops {
            if let DrawOp::Line {
                from,
                to,
                color: ColorToken::Notation,
                ..
            } = op
                && (from.x - to.x).abs() < 1e-3
            {
                over += usize::from(to.y < place.tab_top - 1.0);
                under += usize::from(to.y > bottom + 1.0);
            }
        }
        (over, under, layout.height)
    };
    let mut song = testing::song(&[GUITAR_6], 1).unwrap();
    let put = |song: &mut Song, voice: usize, beat: usize, string: u8| {
        let at = BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(voice),
            beat: BeatIndex::new(beat),
        };
        let quarter = gscore_model::NoteValue::new(4, 0, None).unwrap();
        let _ = song.insert_beat(at, quarter).unwrap();
        let string = StringNumber::new(string).unwrap();
        let _ = song.set_note(at, string, Fret::new(3).unwrap()).unwrap();
    };
    for beat in 0..4 {
        put(&mut song, 0, beat, 1);
    }
    let one = look(&song, TabRhythm::USUAL);
    assert_eq!((one.0, one.1), (0, 4));
    // The second voice, never used, reserves nothing.
    let above = look(&song, [Above, Below, Hidden, Hidden]);
    assert_eq!((above.0, above.1), (4, 0));
    let hidden = look(&song, [Hidden, Above, Hidden, Hidden]);
    assert_eq!((hidden.0, hidden.1), (0, 0));
    assert!(hidden.2 < one.2 && hidden.2 < above.2);

    for beat in 0..2 {
        put(&mut song, 1, beat, 6);
    }
    let both = look(&song, [Above, Below, Hidden, Hidden]);
    assert_eq!((both.0, both.1), (4, 2));
    assert!(both.2 > above.2);
    // On one side only the first voice's: two would run into each other.
    let same = look(&song, TabRhythm::USUAL);
    assert_eq!((same.0, same.1), (0, 4));
    let second = look(&song, [Hidden, Above, Hidden, Hidden]);
    assert_eq!((second.0, second.1), (2, 0));
}

#[test]
fn the_heading_lists_each_chord_once_when_asked() {
    use gscore_model::{BeatIndex, BeatPosition, ChordDiagram, StaffIndex, VoiceIndex};
    let mut song = testing::song(&[GUITAR_6], 30).unwrap();
    let chord = |index: usize| {
        let fret = i8::try_from(index % 12).unwrap();
        ChordDiagram::of_shape(format!("Chord {index}"), &[fret, -1, -1, 0, -1, -1])
    };
    let put = |song: &mut Song, measure: usize, beat: usize, chord: &ChordDiagram| {
        let at = BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(measure),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        let _ = song.set_chord_diagram(at, Some(chord)).unwrap();
    };
    for measure in [0, 1, 3] {
        put(&mut song, measure, 0, &chord(1));
    }
    put(&mut song, 2, 0, &chord(2));
    let fonts = Fonts::bundled().unwrap();
    let lay = |song: &Song, chord_list| {
        let options = LayoutOptions {
            chord_list,
            ..LayoutOptions::default()
        };
        layout_track(song, TrackIndex::new(0), &options, &fonts).unwrap()
    };
    let names = |layout: &Layout, name: &str| {
        let is = |op: &&DrawOp| matches!(op, DrawOp::Text { text, .. } if text == name);
        layout.ops.iter().filter(is).count()
    };
    let (off, on) = (lay(&song, false), lay(&song, true));
    assert_eq!((names(&off, "Chord 1"), names(&on, "Chord 1")), (3, 4));
    assert_eq!((names(&off, "Chord 2"), names(&on, "Chord 2")), (1, 2));
    let top = |layout: &Layout| layout.places.systems[0].top;
    assert!(top(&on) > top(&off) + 5.0, "the music makes room");

    // Many chords wrap inside the margins, and leave room for the music.
    for index in 0..120 {
        put(&mut song, index / 4, index % 4, &chord(index));
    }
    let (off, on) = (lay(&song, false), lay(&song, true));
    let first = top(&on);
    let right = LayoutOptions::default().page_width - LayoutOptions::default().margin_right;
    let heading = on.ops.iter().flat_map(points);
    let heading: Vec<Point> = heading.filter(|at| at.y < first - 6.0).collect();
    assert!(heading.iter().all(|at| at.x <= right + 0.01));
    assert!(first < top(&off) + 50.0, "{first}");
}

/// The first line starts further right by its indent and ends where the others do; the
/// space between lines grows and shrinks with its setting.
#[test]
fn the_first_line_is_indented_and_lines_stand_as_far_apart_as_asked() {
    let fonts = Fonts::bundled().unwrap();
    let song = testing::song(&[GUITAR_6], 24).unwrap();
    let lay = |indent, space| {
        let setup = gscore_model::PageSetup {
            first_indent_mm: indent,
            line_space_percent: space,
            ..song.page_setup()
        };
        let options = LayoutOptions::default().with_page_setup(&setup).on_pages();
        let layout = layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap();
        assert_on_page(&layout, &format!("indent {indent}, space {space}"));
        layout
    };
    let edges = |layout: &Layout, system: usize| {
        let bars = layout.places.measures.iter();
        let line: Vec<_> = bars.filter(|bar| bar.system == system).collect();
        (line[0].left, line.last().unwrap().right)
    };
    let usual = lay(0, 100);
    let indented = lay(30, 100);
    let (left, right) = edges(&usual, 0);
    let (moved, end) = edges(&indented, 0);
    // 30 mm at 1.5 mm a space.
    assert!((moved - left - 20.0).abs() < 1e-3, "{left} to {moved}");
    assert!((end - right).abs() < 1e-3, "{right} to {end}");
    assert!((edges(&usual, 1).0 - edges(&indented, 1).0).abs() < 1e-3);
    // Too wide an indent leaves half a line.
    let options = LayoutOptions {
        first_indent: 1e6,
        ..LayoutOptions::default().on_pages()
    };
    assert_on_page(
        &layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap(),
        "a huge indent",
    );

    let step = |space| {
        let systems = lay(0, space).places.systems;
        systems[1].top - systems[0].top
    };
    let (none, usual, triple) = (step(0), step(100), step(300));
    assert!((usual - none - 6.0).abs() < 1e-3, "{none}, {usual}");
    assert!((triple - usual - 12.0).abs() < 1e-3, "{usual}, {triple}");
}

/// A chord whose diagram is not shown stands over its beat by its name, in a row as low as
/// one of text.
#[test]
fn a_chord_without_its_diagram_is_its_name() {
    use gscore_model::{BeatIndex, BeatPosition, ChordDiagram, StaffIndex, VoiceIndex};
    let of_song = |diagrams: bool, hide_grid: bool, hide_name: bool| {
        let mut song = testing::song(&[GUITAR_6], 1).unwrap();
        let at = BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(0),
        };
        let chord = ChordDiagram {
            hide_grid,
            hide_name,
            ..ChordDiagram::of_shape("Gm9", &[-1, -1, 7, 8, 8, 10])
        };
        let _ = song.set_chord_diagram(at, Some(&chord)).unwrap();
        let options = LayoutOptions {
            diagrams,
            ..LayoutOptions::default()
        };
        let layout = layout_track(
            &song,
            TrackIndex::new(0),
            &options,
            &Fonts::bundled().unwrap(),
        );
        let layout = layout.unwrap();
        let ops = layout.ops.iter();
        let named = ops
            .clone()
            .any(|op| matches!(op, DrawOp::Text { text, .. } if text == "Gm9"));
        let first = ops
            .clone()
            .any(|op| matches!(op, DrawOp::Text { text, .. } if text == "7fr"));
        (named, first, layout.height)
    };
    let drawn = |hide_grid, hide_name| of_song(true, hide_grid, hide_name);
    let (whole, name, grid) = (drawn(false, false), drawn(true, false), drawn(false, true));
    assert_eq!((whole.0, whole.1), (true, true));
    assert_eq!((name.0, name.1), (true, false));
    assert_eq!((grid.0, grid.1), (false, true));
    assert!(name.2 < whole.2);
    // The page layout hides them all.
    assert_eq!(of_song(false, false, false), name);
}

/// Diagrams on beats close together, and over the barline, move their beats apart.
#[test]
fn chord_diagrams_close_together_do_not_overlap() {
    use gscore_model::{BeatIndex, BeatPosition, ChordDiagram, StaffIndex, VoiceIndex};
    let mut song = common::open("basic/note_lengths.gp");
    let read = song.clone();
    let track = read.track(TrackIndex::new(0)).unwrap();
    let count = |bar: gscore_model::MeasureView<'_>| bar.voices().next().unwrap().beats().count();
    // A bar of short notes: its first two beats and its last one, then the next bar's first.
    let bar = track.measures().find(|bar| count(*bar) >= 8).unwrap();
    let (index, last) = (bar.index().get(), count(bar) - 1);
    let places = [(index, 0), (index, 1), (index, last), (index + 1, 0)];
    for (number, (measure, beat)) in places.into_iter().enumerate() {
        let at = BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: MeasureIndex::new(measure),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        let name = format!("X{number}");
        let chord = ChordDiagram::of_shape(&name, &[-1, -1, 7, 8, 8, 10]);
        let _ = song.set_chord_diagram(at, Some(&chord)).unwrap();
    }
    let options = LayoutOptions {
        page_width: 400.0,
        ..LayoutOptions::default()
    };
    let fonts = Fonts::bundled().unwrap();
    let layout = layout_track(&song, TrackIndex::new(0), &options, &fonts).unwrap();
    let names: Vec<f32> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::Text { text, at, .. } if text.starts_with('X') => Some(at.x),
            _ => None,
        })
        .collect();
    assert_eq!(names.len(), 4);
    // A grid is 4.3 wide, and "7fr" stands beside it.
    for pair in names.windows(2) {
        assert!(pair[1] - pair[0] > 5.5, "{names:?}");
    }
}

/// Two long chord names on beats close together stand beside each other.
#[test]
fn chord_names_close_together_do_not_overlap() {
    use gscore_model::{BeatIndex, BeatPosition, ChordDiagram, StaffIndex, VoiceIndex};
    let mut song = common::open("basic/note_lengths.gp");
    let names = ["D7(#5/b9)", "Gmaj9(#11)", "Bbmaj7/D"];
    let read = song.clone();
    let track = read.track(TrackIndex::new(0)).unwrap();
    let mut bars = track.measures();
    // A bar of short notes.
    let bar = bars.find(|bar| {
        bar.voices()
            .next()
            .is_some_and(|own| own.beats().count() >= 8)
    });
    let bar = bar.unwrap().index();
    for (beat, name) in names.iter().enumerate() {
        let at = BeatPosition {
            track: TrackIndex::new(0),
            staff: StaffIndex::new(0),
            measure: bar,
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        let chord = ChordDiagram {
            hide_grid: true,
            ..ChordDiagram::new(*name)
        };
        let _ = song.set_chord_diagram(at, Some(&chord)).unwrap();
    }
    let fonts = Fonts::bundled().unwrap();
    let layout = layout_track(&song, TrackIndex::new(0), &LayoutOptions::default(), &fonts);
    let layout = layout.unwrap();
    let spans: Vec<(f32, f32)> = names
        .iter()
        .map(|name| {
            let at = layout.ops.iter().find_map(|op| match op {
                DrawOp::Text { text, at, size, .. } if text == name => Some((at.x, *size)),
                _ => None,
            });
            let (x, size) = at.unwrap();
            let half = fonts.text.width(name, size) / 2.0;
            (x - half, x + half)
        })
        .collect();
    assert!(spans.windows(2).all(|two| two[0].1 < two[1].0), "{spans:?}");
}
