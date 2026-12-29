//! The layout arranger's rules on whole songs.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::{CrowdedBars, Fonts, Layout, LayoutOptions, layout_tracks};
use gscore_model::testing::{self, GUITAR_6};
use gscore_model::{
    BeatIndex, BeatPosition, Fret, LineBars, LineRules, LineScope, MeasureIndex, SectionStart,
    Song, StaffIndex, StringNumber, TrackColor, TrackIndex, VoiceIndex,
};

fn rules(bars: Option<u8>, even_grid: bool) -> LineRules {
    LineRules {
        bars: Some(bars.map_or(LineBars::Auto, LineBars::Number)),
        even_grid: Some(even_grid),
        ..LineRules::default()
    }
}

/// A song of `bars` bars with a note in each, but for `rests`.
fn song(tracks: usize, bars: usize, rests: std::ops::Range<usize>) -> Song {
    let mut song = testing::song(&vec![GUITAR_6; tracks], bars).unwrap();
    for track in 0..tracks {
        for bar in (0..bars).filter(|bar| !rests.contains(bar)) {
            let at = BeatPosition {
                staff: StaffIndex::new(0),
                track: TrackIndex::new(track),
                measure: MeasureIndex::new(bar),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            };
            let (string, fret) = (StringNumber::new(1).unwrap(), Fret::new(3).unwrap());
            let _ = song.set_note(at, string, fret).unwrap();
        }
    }
    song
}

fn laid_out(song: &Song, change: impl FnOnce(&mut LayoutOptions)) -> Layout {
    let tracks: Vec<TrackIndex> = song.tracks().map(|track| track.index()).collect();
    let mut options = LayoutOptions {
        multi_bar_rests: true,
        ..LayoutOptions::default().on_pages()
    };
    change(&mut options);
    let fonts = Fonts::bundled().unwrap();
    layout_tracks(song, &tracks, tracks[0], &options, &fonts).unwrap()
}

/// Whose rules the lines of `song` with all its tracks follow.
fn scope_of(song: &Song) -> LineScope {
    match song.track_count() {
        1 => LineScope::Track(TrackIndex::new(0)),
        _ => LineScope::Song,
    }
}

/// The first bar of every line.
fn starts(layout: &Layout) -> Vec<usize> {
    let mut found: Vec<(usize, usize)> = Vec::new();
    for place in &layout.places.measures {
        if found.last().is_none_or(|last| last.0 != place.system) {
            found.push((place.system, place.measure.get()));
        }
    }
    found.into_iter().map(|(_, bar)| bar).collect()
}

#[test]
fn the_lines_follow_the_rules_instead_of_line_breaks() {
    for tracks in [1, 3] {
        let mut song = song(tracks, 12, 0..0);
        let _ = song
            .set_bars_per_system(TrackIndex::new(0), Some(2))
            .unwrap();
        let file = laid_out(&song, |_| {});
        // The screen has no paper to arrange.
        let on_screen =
            |song: &Song| laid_out(song, |options| options.ignore_bars_per_system = true);
        let screen = on_screen(&song);
        let _ = song
            .set_line_rules(scope_of(&song), Some(rules(Some(5), false)))
            .unwrap();
        assert_eq!(starts(&laid_out(&song, |_| {})), [0, 5]);
        assert_eq!(on_screen(&song), screen);
        // Turned off, the file's own lines are back.
        let _ = song.set_line_rules(scope_of(&song), None).unwrap();
        assert_eq!(laid_out(&song, |_| {}), file);
    }
}

#[test]
fn a_section_may_start_a_page() {
    let mut song = song(1, 8, 0..0);
    let solo = MeasureIndex::new(5);
    let _ = song.set_section(solo, "Solo", TrackColor::new(1)).unwrap();
    let own = LineRules {
        start: Some(SectionStart::Page),
        ..rules(Some(2), false)
    };
    let _ = song
        .set_section_line_rules(scope_of(&song), solo, own)
        .unwrap();
    let _ = song
        .set_line_rules(scope_of(&song), Some(rules(Some(4), false)))
        .unwrap();
    let layout = laid_out(&song, |_| {});
    assert_eq!(starts(&layout), [0, 5]);
    assert_eq!(layout.pages.len(), 2);
}

#[test]
fn an_even_grid_puts_the_bar_lines_below_each_other() {
    for tracks in [1, 2] {
        let mut song = song(tracks, 11, 0..0);
        // One bar is denser than the others.
        let at = |beat| BeatPosition {
            staff: StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(5),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        for beat in 0..4 {
            let (string, fret) = (StringNumber::new(2).unwrap(), Fret::new(12).unwrap());
            let _ = song.set_note(at(beat), string, fret);
        }
        let _ = song
            .set_line_rules(scope_of(&song), Some(rules(Some(4), true)))
            .unwrap();
        let layout = laid_out(&song, |_| {});
        assert_eq!(starts(&layout), [0, 4, 8]);
        let bars = &layout.places.measures;
        for bar in 4..11 {
            if bar >= 8 {
                // The three left over fill their line.
                continue;
            }
            assert!(
                (bars[bar].right - bars[bar % 4].right).abs() < 0.05,
                "bar {bar} ends at {}, not {}",
                bars[bar].right,
                bars[bar % 4].right
            );
        }
    }
}

#[test]
fn writing_in_a_rest_leaves_the_lines_alone() {
    // 3 bars, 5 bars' rest, 4 bars.
    for (bars, even) in [
        (Some(8), false),
        (Some(8), true),
        (Some(4), false),
        (None, false),
    ] {
        let mut song = song(1, 12, 3..8);
        let _ = song
            .set_line_rules(scope_of(&song), Some(rules(bars, even)))
            .unwrap();
        let lines = starts(&laid_out(&song, |_| {}));
        for bar in 0..12 {
            let open = laid_out(&song, |options| {
                options.editing_measure = Some(MeasureIndex::new(bar));
            });
            assert_eq!(starts(&open), lines, "{bars:?}, cursor in bar {bar}");
            assert!(open.crowded.is_empty());
        }
    }
}

#[test]
fn a_view_is_laid_out_by_its_own_rules() {
    let mut song = song(2, 12, 0..0);
    let (first, second) = (TrackIndex::new(0), TrackIndex::new(1));
    let four = rules(Some(4), false);
    let _ = song.set_line_rules(LineScope::Song, Some(four)).unwrap();
    let six = rules(Some(6), false);
    let own = LineScope::Track(second);
    let _ = song.set_line_rules(own, Some(six)).unwrap();
    let fonts = Fonts::bundled().unwrap();
    let lines = |tracks: &[TrackIndex], line_scope: Option<LineScope>| {
        let options = LayoutOptions {
            line_scope,
            ..LayoutOptions::default().on_pages()
        };
        starts(&layout_tracks(&song, tracks, tracks[0], &options, &fonts).unwrap())
    };
    // A track alone does not follow the rules of all tracks.
    assert_ne!(lines(&[first], None), [0, 4, 8]);
    assert_eq!(lines(&[second], None), [0, 6]);
    assert_eq!(lines(&[first, second], None), [0, 4, 8]);
    // A score view without rules of its own follows the song's.
    assert_eq!(lines(&[first, second], Some(LineScope::View(0))), [0, 4, 8]);
}

/// Every song file of the test data.
fn files() -> Vec<std::path::PathBuf> {
    let mut folders = vec![std::path::PathBuf::from("../../testdata")];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .is_some_and(|own| own.to_string_lossy().starts_with("gp"))
            {
                files.push(path);
            }
        }
    }
    files
}

/// Checks that the lines of the file can be taken over, and gives how many views had any.
fn takes_over(song: &Song, what: &str) -> usize {
    let mut views = 0;
    for scope in [LineScope::Song].into_iter().chain(song.line_views()) {
        let Some(lines) = song.file_lines(scope) else {
            continue;
        };
        let mut song = song.clone();
        let before = song.clone();
        let change = song.take_file_lines(scope).unwrap();
        let tracks: Vec<TrackIndex> = match scope {
            LineScope::Track(track) => vec![track],
            _ => song.tracks().map(|track| track.index()).collect(),
        };
        if scope == LineScope::Song && tracks.len() == 1 {
            continue;
        }
        let options = LayoutOptions {
            multi_bar_rests: true,
            ..LayoutOptions::default().on_pages()
        };
        let fonts = Fonts::bundled().unwrap();
        let layout = layout_tracks(&song, &tracks, tracks[0], &options, &fonts).unwrap();
        let shown: Vec<_> = layout
            .lines
            .iter()
            .map(|own| own.measures.clone())
            .collect();
        assert_eq!(shown, lines, "{what} {scope:?}");
        views += 1;
        song.revert(&change).unwrap();
        let sections = |song: &Song| song.arranged_sections(scope);
        assert_eq!(
            sections(&song),
            sections(&before),
            "{what} {scope:?}: undone"
        );
        assert_eq!(song.line_rules(scope), before.line_rules(scope));
    }
    views
}

#[test]
fn the_lines_of_a_file_can_be_taken_over() {
    let mut views = 0;
    for path in files() {
        let bytes = std::fs::read(&path).unwrap();
        let Ok(found) = gscore_io::import_guitar_pro_from_bytes(&bytes) else {
            continue;
        };
        let song = found.song;
        views += takes_over(&song, &path.display().to_string());
    }
    assert!(views > 5, "{views}");
}

#[test]
fn uneven_lines_sections_within_a_line_and_rests_are_taken_over() {
    let line = |bar: usize| MeasureIndex::new(bar);
    for (tracks, rests) in [(1, 0..0), (2, 0..0), (1, 6..14), (2, 6..14)] {
        let mut song = song(tracks, 24, rests);
        for (bar, name) in [(4, "Verse"), (10, "Bridge"), (18, "Solo")] {
            let _ = song
                .set_section(line(bar), name, TrackColor::new(1))
                .unwrap();
        }
        // The bridge starts within a line.
        for bar in [4, 7, 12, 15, 18, 22] {
            for track in 0..tracks {
                let kind = gscore_model::SystemBreak::Line;
                let _ = song
                    .set_system_break(TrackIndex::new(track), line(bar), kind)
                    .unwrap();
            }
            let _ = song.set_score_line_break(line(bar), true).unwrap();
        }
        assert!(takes_over(&song, "made here") > 0);
    }
}

/// Notes that touch are named, not their whole line; a line that is only squeezed names none.
#[test]
fn only_notes_that_touch_are_crowded() {
    let mut song = common::open("basic/ornaments.gp");
    let scope = scope_of(&song);
    let mut lay_out = |bars| {
        let _ = song
            .set_line_rules(scope, Some(rules(Some(bars), true)))
            .unwrap();
        laid_out(&song, |_| {})
    };
    let roomy = lay_out(4);
    assert_eq!((roomy.crowded, roomy.crowded_notes), (vec![], vec![]));
    // Bar 5 has eight wide numbers with slides, the bars around it have room.
    let tight = lay_out(8);
    let bar = CrowdedBars {
        measures: 4..5,
        fewer: false,
    };
    assert_eq!(tight.crowded, [bar]);
    let place = tight.places.measure(MeasureIndex::new(4)).unwrap();
    for notes in &tight.crowded_notes {
        assert_eq!(notes.measure, place.measure);
        assert!(place.left < notes.left && notes.left < notes.right);
    }
}
