//! Several tracks in one score (M21): stacked staves, beats lined up across tracks, shared
//! line breaks, the multitrack view's own breaks, places per track, and the cache.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::float_cmp
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{
    ColorToken, DrawOp, EmptyStaves, Fonts, Glyph, Layout, LayoutCache, LayoutOptions, Point,
    layout_track, layout_tracks, name_room,
};
use gscore_model::{MeasureIndex, Song, TrackIndex, TrackStaves};

fn all_tracks(song: &Song) -> Vec<TrackIndex> {
    song.tracks().map(|track| track.index()).collect()
}

fn layout_all(song: &Song, options: &LayoutOptions) -> Layout {
    let tracks = all_tracks(song);
    layout_tracks(
        song,
        &tracks,
        tracks[0],
        options,
        &Fonts::bundled().unwrap(),
    )
    .unwrap()
}

#[test]
fn every_track_gets_its_places_in_the_order_given() {
    let song = common::open("basic/multi_staff.gp");
    let layout = layout_all(&song, &LayoutOptions::default());
    let shown: Vec<TrackIndex> = layout.tracks.iter().map(|t| t.track).collect();
    assert_eq!(shown, all_tracks(&song));
    // The primary track's places are the top-level ones.
    assert_eq!(layout.places, layout.tracks[0].places);
    // Every track has the same systems and measures, stacked top to bottom.
    let systems = layout.tracks[0].places.systems.len();
    assert!(systems > 1);
    for track in &layout.tracks {
        assert_eq!(track.places.systems.len(), systems);
        assert_eq!(track.places.measures.len(), song.measure_count());
    }
    for system in 0..systems {
        for pair in layout.tracks.windows(2) {
            let upper = &pair[0].places.systems[system];
            let lower = &pair[1].places.systems[system];
            assert!(
                lower.top > upper.tab_bottom() + 2.0,
                "system {system}: track {} starts above track {}'s bottom",
                pair[1].track,
                pair[0].track
            );
        }
    }
}

#[test]
fn measures_and_beats_line_up_across_tracks() {
    let song = common::open("basic/multi_staff.gp");
    let layout = layout_all(&song, &LayoutOptions::default());
    let first = &layout.tracks[0].places;
    for track in &layout.tracks[1..] {
        for (a, b) in first.measures.iter().zip(&track.places.measures) {
            assert_eq!(a.system, b.system, "{}", a.measure);
            assert!((a.left - b.left).abs() < 1e-3, "{}", a.measure);
            assert!((a.right - b.right).abs() < 1e-3, "{}", a.measure);
        }
    }
    // Bar 1: the clean guitar and the rhythm guitar both play eight eighths, and the
    // drums' beats fall on the same eighths: their columns are at the same x.
    let xs = |track: usize| -> Vec<f32> {
        layout.tracks[track].places.measures[0]
            .beats
            .iter()
            .map(|beat| beat.x)
            .collect()
    };
    let (clean, rhythm) = (xs(0), xs(1));
    assert_eq!(clean.len(), 8);
    for (a, b) in clean.iter().zip(&rhythm) {
        assert!((a - b).abs() < 1e-3, "{clean:?} vs {rhythm:?}");
    }
    for x in xs(5) {
        assert!(
            clean.iter().any(|c| (c - x).abs() < 1e-3),
            "a drum beat at {x} is between the guitar's columns {clean:?}"
        );
    }
}

#[test]
fn several_tracks_break_where_the_multitrack_layout_allows() {
    let song = common::open("basic/multi_staff.gp");
    // Guitar Pro's multitrack layout is "4 4 2": no line runs across bar 5 or bar 9.
    let breaks = song.score_line_breaks();
    assert!(breaks[4] && breaks[8]);
    let layout = layout_all(&song, &LayoutOptions::default());
    let places = &layout.tracks[0].places;
    let system_of = |measure: usize| places.measure(MeasureIndex::new(measure)).unwrap().system;
    assert_ne!(system_of(3), system_of(4));
    assert_ne!(system_of(7), system_of(8));
}

/// Taken over from the file, several tracks together have the smallest bars-per-line limit any
/// of them has; tracks without one do not count, and the screen view ignores it.
#[test]
fn several_tracks_take_the_smallest_bars_per_line() {
    let tunings = [gscore_model::testing::GUITAR_6; 3];
    let mut song = gscore_model::testing::song(&tunings, 12).unwrap();
    let longest_line = |song: &Song, options: &LayoutOptions| -> usize {
        let layout = layout_all(song, options);
        let mut bars = vec![0; layout.places.systems.len()];
        for measure in &layout.places.measures {
            bars[measure.system] += 1;
        }
        bars.into_iter().max().unwrap()
    };
    let page = LayoutOptions::default();
    let free = longest_line(&song, &page);
    assert!(free > 3, "{free} bars fit on a line");
    let _change = song
        .set_bars_per_system(TrackIndex::new(1), Some(3))
        .unwrap();
    let _ = song.take_file_lines(gscore_model::LineScope::Song).unwrap();
    assert_eq!(longest_line(&song, &page), 3);
    let _change = song
        .set_bars_per_system(TrackIndex::new(2), Some(2))
        .unwrap();
    let _ = song.take_file_lines(gscore_model::LineScope::Song).unwrap();
    assert_eq!(longest_line(&song, &page), 2);
    let screen = LayoutOptions {
        ignore_bars_per_system: true,
        ..LayoutOptions::default()
    };
    assert!(longest_line(&song, &screen) > 3);
}

/// Several tracks are joined by one bracket from the first staff to the last in every
/// system, in place of each track's own; a brace stands left of it. A single row left in a
/// system has none.
#[test]
fn one_bracket_joins_all_tracks_of_a_system() {
    let wings = |layout: &Layout, wanted: Glyph| -> Vec<Point> {
        layout
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::Glyph { glyph, at, .. } if *glyph == wanted => Some(*at),
                _ => None,
            })
            .collect()
    };
    let song = common::open("basic/multi_staff.gp");
    let layout = layout_all(&song, &LayoutOptions::default());
    let (tops, bottoms) = (
        wings(&layout, Glyph::BracketTop),
        wings(&layout, Glyph::BracketBottom),
    );
    let systems = layout.places.systems.len();
    assert_eq!((tops.len(), bottoms.len()), (systems, systems));
    let last = layout.tracks.last().unwrap();
    for system in 0..systems {
        let first_top = layout.tracks[0].places.systems[system].top;
        let last_bottom = last.places.systems[system].tab_bottom();
        assert!((tops[system].y - first_top).abs() < 0.01, "system {system}");
        assert!(
            (bottoms[system].y - last_bottom).abs() < 0.01,
            "system {system}: {} vs {last_bottom}",
            bottoms[system].y
        );
    }

    let piano = gscore_model::testing::song_with_two_staves().unwrap();
    let layout = layout_all(&piano, &LayoutOptions::default());
    let bracket = wings(&layout, Glyph::BracketTop);
    // Its two halves meet at the tip.
    let brace: Vec<Point> = (layout.ops.iter())
        .filter_map(|op| match op {
            DrawOp::Slur {
                to,
                color: ColorToken::Barline,
                ..
            } => Some(*to),
            _ => None,
        })
        .collect();
    assert_eq!((bracket.len(), brace.len()), (1, 2));
    assert!(
        brace[0].x < bracket[0].x,
        "the brace stands outside: {brace:?} {bracket:?}"
    );

    // Two tracks of one row each, both resting: after the first system only the primary
    // one is left, a single row without a bracket.
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6; 2], 24).unwrap();
    for track in 0..2 {
        let _change = song
            .set_track_staves(TrackIndex::new(track), TrackStaves::TAB_ONLY)
            .unwrap();
    }
    let shown = layout_all(&song, &LayoutOptions::default());
    let systems = shown.places.systems.len();
    assert!(systems > 1);
    assert_eq!(wings(&shown, Glyph::BracketTop).len(), systems);
    let hidden = LayoutOptions {
        empty_staves: EmptyStaves::HiddenButPrimary,
        ..LayoutOptions::default()
    };
    assert_eq!(
        wings(&layout_all(&song, &hidden), Glyph::BracketTop).len(),
        1
    );
}

/// A left margin of [`name_room`] holds the bracket, a brace and the track names, with
/// little to spare; a single track needs room for its brace alone.
#[test]
fn the_name_room_holds_all_that_stands_left_of_the_staves() {
    let fonts = Fonts::bundled().unwrap();
    for song in [
        common::open("basic/multi_staff.gp"),
        gscore_model::testing::song_with_two_staves().unwrap(),
    ] {
        let tracks = all_tracks(&song);
        let braced = song.track(tracks[0]).unwrap().staff_count() > 1;
        assert_eq!(name_room(&song, &tracks[..1]) > 0.0, braced);
        let room = name_room(&song, &tracks);
        let options = LayoutOptions {
            margin_left: room,
            ..LayoutOptions::default()
        };
        // Names read upwards, their letters left of the baseline.
        let leftmost = layout_all(&song, &options)
            .ops
            .iter()
            .filter_map(|op| match op {
                DrawOp::VerticalText { at, size, .. } => Some(at.x - size),
                DrawOp::Glyph {
                    glyph, at, scale, ..
                } => Some(at.x + fonts.music.bbox(*glyph).x_min * scale),
                _ => None,
            })
            .fold(f32::MAX, f32::min);
        assert!((-0.001..1.2).contains(&leftmost), "{leftmost} of {room}");
    }
}

#[test]
fn a_point_on_a_staff_finds_that_track() {
    let song = common::open("basic/multi_staff.gp");
    let layout = layout_all(&song, &LayoutOptions::default());
    for track in &layout.tracks {
        let system = &track.places.systems[0];
        let measure = &track.places.measures[0];
        let point = Point::new(
            (measure.left + measure.right) / 2.0,
            (system.top + system.tab_bottom()) / 2.0,
        );
        let (found, hit) = layout.hit(point).unwrap();
        assert_eq!(found, track.track);
        assert_eq!(hit.measure, MeasureIndex::new(0));
    }
}

#[test]
fn only_the_top_track_carries_the_measure_numbers_and_sections() {
    let song = common::open("basic/multi_staff.gp");
    let options = LayoutOptions::default();
    // Section names, and measure numbers (in their own size, unlike fret numbers).
    let texts = |layout: &Layout, wanted: &str| {
        layout
            .ops
            .iter()
            .filter(|op| {
                matches!(op, DrawOp::Text { text, size, .. }
                    if text == wanted
                        && (text.parse::<u32>().is_err() || *size == options.measure_number_size))
            })
            .count()
    };
    let all = layout_all(&song, &options);
    let one = layout_track(
        &song,
        TrackIndex::new(0),
        &options,
        &Fonts::bundled().unwrap(),
    )
    .unwrap();
    assert_eq!(texts(&all, "Intro"), texts(&one, "Intro"));
    assert_eq!(texts(&all, "Opening Theme"), 1);
    // The measure number "2" stands once per score, not once per track.
    assert_eq!(texts(&all, "2"), texts(&one, "2"));
}

#[test]
fn one_track_through_the_multitrack_entry_is_the_single_track_layout() {
    let song = common::open("basic/multi_staff.gp");
    let options = LayoutOptions::default();
    let fonts = Fonts::bundled().unwrap();
    let track = TrackIndex::new(2);
    let one = layout_track(&song, track, &options, &fonts).unwrap();
    let same = layout_tracks(&song, &[track], track, &options, &fonts).unwrap();
    assert_eq!(one, same);
}

#[test]
fn the_cache_keeps_every_shown_track_and_gives_the_same_layout() {
    let song = common::open("basic/multi_staff.gp");
    let options = LayoutOptions::default().on_pages();
    let fonts = Fonts::bundled().unwrap();
    let tracks = all_tracks(&song);
    let mut cache = LayoutCache::default();
    let first = cache
        .layout_tracks(&song, &tracks, tracks[0], &options, &fonts)
        .unwrap();
    assert_eq!(cache.laid_out(), tracks.len() * song.measure_count());
    assert_eq!(
        first,
        layout_tracks(&song, &tracks, tracks[0], &options, &fonts).unwrap()
    );
    // Back to one track and to all again: nothing is laid out afresh.
    cache.layout(&song, tracks[1], &options, &fonts).unwrap();
    assert_eq!(cache.laid_out(), 0);
    cache
        .layout_tracks(&song, &tracks, tracks[3], &options, &fonts)
        .unwrap();
    assert_eq!(cache.laid_out(), 0);
}

#[test]
fn a_missing_track_or_none_is_an_error() {
    let song = common::open("basic/multi_staff.gp");
    let options = LayoutOptions::default();
    let fonts = Fonts::bundled().unwrap();
    assert!(layout_tracks(&song, &[], TrackIndex::new(0), &options, &fonts).is_err());
    let missing = [TrackIndex::new(0), TrackIndex::new(99)];
    assert!(layout_tracks(&song, &missing, TrackIndex::new(0), &options, &fonts).is_err());
}

/// How many of each system's tracks are drawn: tracks with measure places there.
fn drawn_per_system(layout: &Layout) -> Vec<usize> {
    let systems = layout.tracks[0].places.systems.len();
    (0..systems)
        .map(|system| {
            layout
                .tracks
                .iter()
                .filter(|t| t.places.measures.iter().any(|m| m.system == system))
                .count()
        })
        .collect()
}

#[test]
fn empty_staves_are_left_out_after_the_first_system() {
    let song = common::open("basic/multi_staff.gp");
    let fonts = Fonts::bundled().unwrap();
    let tracks = all_tracks(&song);
    let shown = layout_all(&song, &LayoutOptions::default());
    let hidden_options = LayoutOptions {
        empty_staves: EmptyStaves::Hidden,
        ..LayoutOptions::default()
    };
    let hidden = layout_tracks(&song, &tracks, tracks[0], &hidden_options, &fonts).unwrap();
    assert!(drawn_per_system(&shown).iter().all(|&count| count == 6));
    let counts = drawn_per_system(&hidden);
    // The first system shows every track; bars 5-8 have no clean or rhythm guitar.
    assert_eq!(counts[0], 6);
    assert!(counts.iter().any(|&count| count < 6), "{counts:?}");
    assert!(hidden.height < shown.height, "hiding saves room");
    // Every track keeps one place per system, so system numbers stay in step.
    for track in &hidden.tracks {
        assert_eq!(track.places.systems.len(), counts.len());
    }
    // The system's marks go to the topmost track still drawn.
    let sections = hidden
        .ops
        .iter()
        .filter(|op| matches!(op, DrawOp::Text { text, .. } if text == "Opening Theme"))
        .count();
    assert_eq!(sections, 1);
    // A point where a hidden track would be finds a drawn one.
    let bar5 = MeasureIndex::new(4);
    let clean = hidden.places_of(tracks[0]).unwrap();
    assert!(
        clean.measure(bar5).is_none(),
        "the clean guitar is hidden at bar 5"
    );
    let crunch = hidden.places_of(tracks[2]).unwrap();
    let place = crunch.measure(bar5).unwrap();
    let system = &crunch.systems[place.system];
    let (track, _) = hidden
        .hit(Point::new(place.content, system.tab_bottom()))
        .unwrap();
    assert_eq!(track, tracks[2]);
}

#[test]
fn the_primary_track_is_kept_when_asked() {
    let song = common::open("basic/multi_staff.gp");
    let fonts = Fonts::bundled().unwrap();
    let tracks = all_tracks(&song);
    let options = LayoutOptions {
        empty_staves: EmptyStaves::HiddenButPrimary,
        ..LayoutOptions::default()
    };
    let layout = layout_tracks(&song, &tracks, tracks[0], &options, &fonts).unwrap();
    // The cursor's track (the clean guitar) has every measure, even its empty ones.
    assert_eq!(layout.places.measures.len(), song.measure_count());
    assert!(layout.places.measure(MeasureIndex::new(4)).is_some());
    // Another empty track is still left out.
    let rhythm = layout.places_of(tracks[1]).unwrap();
    assert!(rhythm.measure(MeasureIndex::new(4)).is_none());
}

#[test]
fn a_bar_repeat_sign_is_not_an_empty_staff() {
    // Two guitars: the first plays bar 1 and repeats it with % signs; the second rests.
    let mut song = gscore_model::testing::song(
        &[
            gscore_model::testing::GUITAR_6,
            gscore_model::testing::GUITAR_6,
        ],
        40,
    )
    .unwrap();
    let first = gscore_model::BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(0),
    };
    let _ = song
        .set_note(
            first,
            gscore_model::StringNumber::new(1).unwrap(),
            gscore_model::Fret::new(3).unwrap(),
        )
        .unwrap();
    for measure in 1..40 {
        let _ = song
            .set_simile_mark(
                TrackIndex::new(0),
                MeasureIndex::new(measure),
                Some(gscore_model::SimileMark::Simple),
            )
            .unwrap();
    }
    let fonts = Fonts::bundled().unwrap();
    let tracks = all_tracks(&song);
    let options = LayoutOptions {
        empty_staves: EmptyStaves::Hidden,
        ..LayoutOptions::default()
    };
    let hidden = layout_tracks(&song, &tracks, tracks[0], &options, &fonts).unwrap();
    let counts = drawn_per_system(&hidden);
    assert!(counts.len() > 1, "{counts:?}");
    // Every later system keeps the repeating guitar and leaves out the resting one.
    assert!(counts.iter().skip(1).all(|&count| count == 1), "{counts:?}");
    let repeating = hidden.places_of(tracks[0]).unwrap();
    assert!(repeating.measure(MeasureIndex::new(39)).is_some());
}

#[test]
fn a_system_where_every_track_rests_keeps_its_first_track() {
    let song = gscore_model::testing::song(
        &[
            gscore_model::testing::GUITAR_6,
            gscore_model::testing::GUITAR_6,
        ],
        40,
    )
    .unwrap();
    let fonts = Fonts::bundled().unwrap();
    let tracks = all_tracks(&song);
    let options = LayoutOptions {
        empty_staves: EmptyStaves::Hidden,
        ..LayoutOptions::default()
    };
    let hidden = layout_tracks(&song, &tracks, tracks[0], &options, &fonts).unwrap();
    let counts = drawn_per_system(&hidden);
    assert!(counts.iter().skip(1).all(|&count| count == 1), "{counts:?}");
    // Every bar is still on the page.
    let first = hidden.places_of(tracks[0]).unwrap();
    assert!((0..40).all(|bar| first.measure(MeasureIndex::new(bar)).is_some()));
}

/// With several tracks, each track's short name stands before every system, turned to read
/// upwards along its staves, whole (it used to be cut to the margin's width: "el.gui…").
#[test]
fn short_names_read_upwards_before_each_tracks_staves() {
    let song = common::open("basic/multi_staff.gp");
    let layout = layout_all(&song, &LayoutOptions::default());
    let names: Vec<(&str, Point)> = layout
        .ops
        .iter()
        .filter_map(|op| match op {
            DrawOp::VerticalText { text, at, .. } => Some((text.as_str(), *at)),
            _ => None,
        })
        .collect();
    let systems = layout.places.systems.len();
    assert_eq!(names.len(), systems * song.track_count(), "{names:?}");
    let short: Vec<&str> = names
        .iter()
        .take(song.track_count())
        .map(|(n, _)| *n)
        .collect();
    assert_eq!(
        short,
        [
            "el.guit.", "el.guit.", "el.guit.", "el.guit.", "el.bs.", "drm."
        ]
    );
    // Each stands left of the system's first bar, level with its own track's staves.
    for (track, places) in layout.tracks.iter().enumerate() {
        let system = &places.places.systems[0];
        let first_bar = places.places.measures[0].left;
        let (_, at) = names[track];
        assert!(at.x < first_bar, "{track}: {at:?}");
        assert!(
            at.y > system.top && at.y < system.tab_bottom() + 0.01,
            "{track}: {at:?} not within {}..{}",
            system.top,
            system.tab_bottom()
        );
    }
    assert!(
        !layout
            .ops
            .iter()
            .any(|op| matches!(op, DrawOp::Text { text, .. } if text.contains('…'))),
        "no name is cut"
    );
}
