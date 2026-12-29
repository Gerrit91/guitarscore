//! Tests for the page edits: the page setup, line and page breaks, and the bars per line.
//! Each edit changes only what it says, refuses bad values, and undoes exactly.

use crate::interop::from_gp;
use crate::page::{Margins, PageSetup, PaperSize, SystemBreak};
use crate::position::{MeasureIndex, TrackIndex};
use crate::test_support::{GUITAR_6, measure, song as test_song, track};
use crate::{Song, differences, settings_differences};

fn song(measures: usize) -> Song {
    let bars = (0..measures)
        .map(|_| measure((4, 4), vec![vec![]]))
        .collect();
    from_gp(test_song(vec![track("Guitar", GUITAR_6, bars)])).unwrap()
}

fn assert_unchanged(before: &Song, song: &Song) {
    let mut found = differences(before, song);
    found.extend(settings_differences(before, song));
    assert!(found.is_empty(), "{found:?}");
}

fn breaks(song: &Song) -> Vec<SystemBreak> {
    song.track(TrackIndex::new(0))
        .unwrap()
        .measures()
        .map(|measure| measure.system_break())
        .collect()
}

#[test]
fn the_page_setup_is_set_checked_and_undone() {
    let mut song = song(2);
    let before = song.clone();
    assert_eq!(song.page_setup(), PageSetup::default());
    let letter = PageSetup {
        width_mm: 279,
        height_mm: 216,
        margins: Margins {
            top: 20,
            right: 12,
            bottom: 18,
            left: 12,
        },
        scale_percent: 80,
        page_numbers: false,
        copyright: false,
        running_header: true,
        tab_rhythm: true,
        chord_list: true,
        bar_numbers: crate::BarNumbers::EachLine,
        first_indent_mm: 20,
        line_space_percent: 40,
        dynamics: false,
        slide_text: false,
        concert_tone: true,
        standard_reading: true,
        tab_voices: [
            crate::TabRhythm::Above,
            crate::TabRhythm::Below,
            crate::TabRhythm::Hidden,
            crate::TabRhythm::Above,
        ],
    };
    let change = song.set_page_setup(letter).unwrap();
    assert_eq!(song.page_setup(), letter);
    assert!(letter.is_landscape());
    assert_eq!(PaperSize::of(279, 216), Some(PaperSize::Letter));
    assert!(
        !settings_differences(&before, &song).is_empty(),
        "the comparison sees it"
    );
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    for bad in [
        PageSetup {
            width_mm: 10,
            ..PageSetup::default()
        },
        PageSetup {
            height_mm: 5000,
            ..PageSetup::default()
        },
        PageSetup {
            scale_percent: 0,
            ..PageSetup::default()
        },
        PageSetup {
            scale_percent: 300,
            ..PageSetup::default()
        },
        PageSetup {
            margins: Margins {
                left: 100,
                right: 90,
                ..PageSetup::default().margins
            },
            ..PageSetup::default()
        },
        PageSetup {
            margins: Margins {
                top: 250,
                ..PageSetup::default().margins
            },
            ..PageSetup::default()
        },
    ] {
        assert!(song.set_page_setup(bad).is_err(), "{bad:?}");
        assert_unchanged(&before, &song);
    }
}

#[test]
fn odd_page_setups_from_files_are_moved_into_range() {
    let mut gp = test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![vec![]])],
    )]);
    gp.page_setup.page_size.x = 0;
    gp.page_setup.page_size.y = 9000;
    gp.page_setup.page_margin.left = 400;
    gp.page_setup.score_size_proportion = f32::INFINITY;
    let setup = from_gp(gp).unwrap().page_setup();
    setup.check().unwrap();
    assert_eq!((setup.width_mm, setup.height_mm), (70, 1000));
    assert_eq!(setup.margins, PageSetup::default().margins);
    assert_eq!(setup.scale_percent, 100);
}

#[test]
fn line_and_page_breaks_are_set_and_undone() {
    let mut song = song(4);
    let before = song.clone();
    let track = TrackIndex::new(0);
    let line = song
        .set_system_break(track, MeasureIndex::new(2), SystemBreak::Line)
        .unwrap();
    let page = song
        .set_system_break(track, MeasureIndex::new(3), SystemBreak::Page)
        .unwrap();
    assert_eq!(
        breaks(&song),
        [
            SystemBreak::None,
            SystemBreak::None,
            SystemBreak::Line,
            SystemBreak::Page
        ]
    );
    let keep = song
        .set_system_break(track, MeasureIndex::new(1), SystemBreak::Keep)
        .unwrap();
    assert_eq!(breaks(&song)[1], SystemBreak::Keep);
    song.revert(&keep).unwrap();
    // The first measure starts the score; no break there.
    assert!(
        song.set_system_break(track, MeasureIndex::new(0), SystemBreak::Line)
            .is_err()
    );
    assert!(
        song.set_system_break(track, MeasureIndex::new(9), SystemBreak::Line)
            .is_err()
    );
    assert!(
        song.set_system_break(TrackIndex::new(5), MeasureIndex::new(1), SystemBreak::Line)
            .is_err()
    );
    song.revert(&page).unwrap();
    song.revert(&line).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn bars_per_line_are_limited_and_undone() {
    let mut song = song(1);
    let before = song.clone();
    let track = TrackIndex::new(0);
    let change = song.set_bars_per_system(track, Some(4)).unwrap();
    assert_eq!(song.track(track).unwrap().bars_per_system(), Some(4));
    for bad in [Some(0), Some(33)] {
        assert!(song.set_bars_per_system(track, bad).is_err());
    }
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);
}

#[test]
fn lines_from_a_measure_on_hold_as_many_bars_as_asked() {
    use SystemBreak::{Keep, Line, None as Free, Page};
    let mut song = song(12);
    let track = TrackIndex::new(0);
    let _ = song.set_bars_per_system(track, Some(2)).unwrap();
    let _ = song
        .set_system_break(track, MeasureIndex::new(9), Page)
        .unwrap();
    let before = song.clone();
    let from = MeasureIndex::new(4);
    let change = song.set_lines_from(Some(track), from, Some(3)).unwrap();
    // Two a line before it, as the limit had them; the page break counts anew.
    assert_eq!(
        breaks(&song),
        [
            Free, Free, Line, Free, Line, Keep, Keep, Line, Keep, Page, Keep, Keep
        ]
    );
    assert_eq!(song.track(track).unwrap().bars_per_system(), None);
    // And free again from there on; the page break stays.
    let free = song.set_lines_from(Some(track), from, None).unwrap();
    assert_eq!(
        breaks(&song),
        [
            Free, Free, Line, Free, Line, Free, Free, Free, Free, Page, Free, Free
        ]
    );
    song.revert(&free).unwrap();
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    // All tracks together have lines of their own, on the same pages.
    let change = song.set_lines_from(None, from, Some(3)).unwrap();
    assert_eq!(score_starts(&song), [4, 7, 9]);
    assert_eq!(breaks(&song), breaks(&before));
    song.revert(&change).unwrap();
    assert_unchanged(&before, &song);

    // From the start of the song nothing starts a line but the lines after it.
    let _ = song
        .set_lines_from(None, MeasureIndex::new(0), Some(6))
        .unwrap();
    assert_eq!(score_starts(&song), [6, 9]);
    for (track, from, bars) in [
        (0, 12, Some(2)),
        (0, 1, Some(0)),
        (0, 1, Some(33)),
        (7, 1, None),
    ] {
        let (track, from) = (TrackIndex::new(track), MeasureIndex::new(from));
        assert!(song.set_lines_from(Some(track), from, bars).is_err());
    }
}

#[test]
fn the_multitrack_line_breaks_are_set_written_and_undone() {
    let mut song = song(10);
    let before = song.clone();
    assert!(song.score_line_breaks().iter().all(|on| !on));
    let first = song
        .set_score_line_break(MeasureIndex::new(4), true)
        .unwrap();
    let second = song
        .set_score_line_break(MeasureIndex::new(8), true)
        .unwrap();
    // Written as Guitar Pro's systems layout: bars per line.
    assert_eq!(song.inner().score_systems_layout.as_deref(), Some("4 4 2"));
    let starts = song.score_line_breaks();
    assert!(starts[4] && starts[8] && !starts[5]);
    // A track's own breaks are not touched.
    assert_eq!(breaks(&song), breaks(&before));
    assert!(
        !settings_differences(&before, &song).is_empty(),
        "a save check sees them"
    );
    song.revert(&second).unwrap();
    assert_eq!(song.inner().score_systems_layout.as_deref(), Some("4 6"));
    let off = song
        .set_score_line_break(MeasureIndex::new(4), false)
        .unwrap();
    assert_eq!(song.inner().score_systems_layout, None);
    song.revert(&off).unwrap();
    song.revert(&first).unwrap();
    assert_unchanged(&before, &song);
    // The first measure starts the score; a measure past the end does not exist.
    assert!(
        song.set_score_line_break(MeasureIndex::new(0), true)
            .is_err()
    );
    assert!(
        song.set_score_line_break(MeasureIndex::new(0), false)
            .is_ok()
    );
    assert!(
        song.set_score_line_break(MeasureIndex::new(10), true)
            .is_err()
    );
}

/// The measures where the multitrack layout starts a line.
fn score_starts(song: &Song) -> Vec<usize> {
    song.score_line_breaks()
        .iter()
        .enumerate()
        .filter(|&(_, &on)| on)
        .map(|(index, _)| index)
        .collect()
}

/// Ten bars whose multitrack layout starts lines at the fifth and the ninth.
fn song_with_score_breaks() -> Song {
    let mut song = song(10);
    for bar in [4, 8] {
        let _change = song
            .set_score_line_break(MeasureIndex::new(bar), true)
            .unwrap();
    }
    song
}

/// The multitrack line breaks stay on their bars when bars are inserted before, at and
/// after them, and undo brings the layout back.
#[test]
fn the_multitrack_line_breaks_move_with_inserted_measures() {
    let before = song_with_score_breaks();
    for (at, starts) in [
        (0, vec![5, 9]),
        (2, vec![5, 9]),
        // Before the bar that starts a line: the new bar ends the line before it.
        (4, vec![5, 9]),
        (5, vec![4, 9]),
        (10, vec![4, 8]),
    ] {
        let mut song = before.clone();
        let change = song.insert_measure(MeasureIndex::new(at)).unwrap();
        assert_eq!(score_starts(&song), starts, "inserted at {at}");
        song.revert(&change).unwrap();
        assert_unchanged(&before, &song);
    }
}

/// A deleted bar takes its break along, as with a track's own; the others stay on theirs.
#[test]
fn the_multitrack_line_breaks_move_with_deleted_measures() {
    let before = song_with_score_breaks();
    for (at, starts) in [
        (0, vec![3, 7]),
        (4, vec![7]),
        (6, vec![4, 7]),
        (8, vec![4]),
        (9, vec![4, 8]),
    ] {
        let mut song = before.clone();
        let change = song.delete_measure(MeasureIndex::new(at)).unwrap();
        assert_eq!(score_starts(&song), starts, "deleted {at}");
        song.revert(&change).unwrap();
        assert_unchanged(&before, &song);
    }
}

/// Moved bars take their breaks along; one that comes first starts the score anyway.
#[test]
fn the_multitrack_line_breaks_move_with_moved_measures() {
    let before = song_with_score_breaks();
    for (from, count, to, starts) in [
        (4, 2, 0, vec![8]),
        (4, 2, 2, vec![2, 8]),
        (0, 3, 7, vec![1, 5]),
        (8, 1, 3, vec![3, 5]),
    ] {
        let mut song = before.clone();
        let change = song
            .move_measures(MeasureIndex::new(from), count, MeasureIndex::new(to))
            .unwrap();
        assert_eq!(score_starts(&song), starts, "{count} from {from} to {to}");
        song.revert(&change).unwrap();
        assert_unchanged(&before, &song);
    }
}

/// Odd layouts from files (one line for the whole song, counts past its end, no numbers)
/// force no break on a bar added later, and undo gives the file's own text back.
#[test]
fn odd_multitrack_layouts_survive_inserting_and_undo() {
    for (text, starts) in [
        ("10", vec![]),
        ("", vec![]),
        ("4 x 2", vec![5]),
        ("4 4 99", vec![5, 9]),
        ("99999999999999999999", vec![]),
    ] {
        let mut gp = song(10).inner().clone();
        gp.score_systems_layout = Some(text.to_owned());
        let mut song = from_gp(gp).unwrap();
        let change = song.insert_measure(MeasureIndex::new(0)).unwrap();
        assert_eq!(score_starts(&song), starts, "{text:?}");
        let end = song.insert_measure(MeasureIndex::new(11)).unwrap();
        assert_eq!(score_starts(&song), starts, "{text:?}, and one at the end");
        song.revert(&end).unwrap();
        song.revert(&change).unwrap();
        assert_eq!(song.inner().score_systems_layout.as_deref(), Some(text));
    }
}
