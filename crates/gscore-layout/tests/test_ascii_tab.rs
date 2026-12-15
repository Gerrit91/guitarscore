//! The bar-range API of `ascii_tab`, used by the diff renderer. The full `render` output
//! stays unchanged for `dump`.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
#![allow(unused_crate_dependencies)]

mod common;

use gscore_layout::ascii_tab;
use gscore_model::TrackIndex;

#[test]
fn full_range_is_the_render_body_without_the_heading() {
    let song = common::open("basic/note_lengths.gp");
    let track = TrackIndex::new(0);
    let full = ascii_tab::render(&song, Some(track), 80).unwrap();
    let body = full
        .split_once("\n\n")
        .map(|(_, body)| body)
        .expect("the dump has a heading");
    let range = ascii_tab::render_range(&song, track, 0, song.measure_count(), 80).unwrap();
    assert_eq!(range, body);
}

#[test]
fn a_middle_bar_range_has_one_bar_and_no_final_double_bar() {
    let song = common::open("basic/note_lengths.gp");
    let track = TrackIndex::new(0);
    let bar = ascii_tab::render_range(&song, track, 1, 2, 100).unwrap();
    let lines: Vec<&str> = bar.lines().collect();
    assert_eq!(lines.len(), 6, "{bar}");
    for line in &lines {
        assert!(line.ends_with('|'), "{line:?}");
        assert!(!line.ends_with("||"), "{line:?}");
    }
    assert!(!bar.contains("track 1"), "{bar}");
}

#[test]
fn the_song_last_bar_ends_with_a_double_bar() {
    let song = common::open("basic/steel_guitar_dadgad.gp");
    let range = ascii_tab::render_range(&song, TrackIndex::new(0), 0, 1, 100).unwrap();
    assert_eq!(
        range,
        "D |-----------------0----------||\nA |--------------0-------------||\nG |-----------0----------------||\nD |--------0-------------------||\nA |-----0----------------------||\nD |--0-------------------------||\n"
    );
}

#[test]
fn empty_and_out_of_range_ranges_render_nothing_and_bad_tracks_error() {
    let song = common::open("basic/note_lengths.gp");
    let track = TrackIndex::new(0);
    assert_eq!(ascii_tab::render_range(&song, track, 3, 3, 80).unwrap(), "");
    assert_eq!(
        ascii_tab::render_range(&song, track, 100, 200, 80).unwrap(),
        ""
    );
    assert!(ascii_tab::render_range(&song, TrackIndex::new(9), 0, 1, 80).is_err());
}

#[test]
fn a_range_wider_than_the_width_wraps_at_bar_boundaries() {
    let song = common::open("basic/note_lengths.gp");
    let range = ascii_tab::render_range(&song, TrackIndex::new(0), 0, 4, 30).unwrap();
    let systems = range.split("\n\n").count();
    assert!(systems > 1, "{range}");
}
