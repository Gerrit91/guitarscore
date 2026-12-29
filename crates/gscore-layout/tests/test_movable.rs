//! Marks that can be moved by hand: each is found with its beat, and stands where it was put.

#![allow(clippy::panic, clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod common;

use common::{TESTDATA, layout, open};
use gscore_layout::{ColorToken, DrawOp, Layout, MovableMark};
use gscore_model::{
    BeatMark, MarkKind, MarkPlace, MeasureIndex, ScaleScope, SystemBreak, TrackIndex,
};

fn holds(mark: &MovableMark, at: gscore_layout::Point) -> bool {
    let rect = mark.rect;
    (rect.origin.x - 0.01..=rect.origin.x + rect.width + 0.01).contains(&at.x)
        && (rect.origin.y - 0.01..=rect.origin.y + rect.height + 0.01).contains(&at.y)
}

/// Every H, P, "sl." and dynamic of every test file, on every track, can be moved.
#[test]
fn every_letter_and_dynamic_is_found_with_its_beat() {
    let mut kinds = std::collections::BTreeMap::<MarkKind, usize>::new();
    for path in TESTDATA {
        let imported = open(path);
        let song = imported;
        for track in 0..song.track_count() {
            let page = layout(&song, track);
            for mark in &page.movable {
                *kinds.entry(mark.mark.kind).or_default() += 1;
                assert!(song.has_mark(mark.at, mark.mark), "{}", path);
                assert!(!mark.moved);
            }
            for op in &page.ops {
                let (what, at) = match op {
                    DrawOp::Text {
                        text, at, color, ..
                    } if (matches!(text.as_str(), "H" | "P") && *color == ColorToken::Notation)
                        || text == "sl." =>
                    {
                        (text.clone(), *at)
                    }
                    DrawOp::Glyph {
                        glyph: gscore_layout::Glyph::Dynamic(dynamic),
                        at,
                        ..
                    } => (format!("{dynamic:?}"), *at),
                    _ => continue,
                };
                assert!(
                    page.movable.iter().any(|mark| holds(mark, at)),
                    "{} track {track}: {what} at {at:?} belongs to no beat",
                    path
                );
            }
        }
    }
    println!("{kinds:?}");
    for kind in [
        MarkKind::HammerTab,
        MarkKind::HammerStaff,
        MarkKind::Slide,
        MarkKind::Bend,
        MarkKind::Text,
        MarkKind::Dynamic,
        MarkKind::Chord,
    ] {
        assert!(kinds.contains_key(&kind), "no {kind:?} in the test files");
    }
}

/// Moving a mark moves it alone; it stays at its height and with its note in a wider bar.
#[test]
fn a_moved_mark_stands_where_it_was_put() {
    let mut tried = std::collections::BTreeSet::new();
    for path in TESTDATA {
        let imported = open(path);
        for track in 0..imported.track_count() {
            let before = layout(&imported, track);
            for mark in &before.movable {
                if !tried.insert(mark.mark.kind) {
                    continue;
                }
                let mut song = imported.clone();
                let place = MarkPlace { x: 130, y: -700 };
                let _ = song
                    .set_mark_place(mark.at, mark.mark, Some(place))
                    .unwrap();
                let find = |layout: &Layout| {
                    *layout
                        .movable
                        .iter()
                        .find(|own| own.at == mark.at && own.mark == mark.mark)
                        .unwrap()
                };
                let after = layout(&song, track);
                let own = find(&after);
                let what = format!("{:?} in {}", mark.mark, path);
                assert!(own.moved, "{what}");
                assert_eq!(own.origin, mark.origin, "{what}");
                let stands = |own: &MovableMark| {
                    let bottom = own.rect.origin.y + own.rect.height;
                    let across = own.rect.origin.x - own.origin.x;
                    let wanted = 1.3_f32.clamp(own.across.0, own.across.1);
                    assert!((across - wanted).abs() < 0.01, "{what}");
                    assert!((bottom - own.origin.y + 7.0).abs() < 0.01, "{what}");
                };
                stands(&own);
                assert_eq!(after.ops.len(), before.ops.len(), "{what}");
                let changed = |op: &(&DrawOp, &DrawOp)| op.0 != op.1;
                let count = before.ops.iter().zip(&after.ops).filter(changed).count();
                assert!(count > 0, "{what}");
                if !matches!(mark.mark.kind, MarkKind::Chord) {
                    assert!(count <= 2, "{what}: {count} operations moved");
                }
                let _ = song
                    .set_measure_scale(ScaleScope::Song, mark.at.measure, Some(1.6))
                    .unwrap();
                stands(&find(&layout(&song, track)));
            }
        }
    }
    assert!(tried.len() >= 8, "{tried:?}");
}

#[test]
fn a_moved_mark_is_the_files_own_song_again_when_put_back() {
    let path = "basic/ornaments.gp5";
    let mut song = open(path);
    let before = layout(&song, 0);
    let Some(mark) = before.movable.first().copied() else {
        panic!("no mark in {}", path);
    };
    let place = MarkPlace { x: -50, y: 300 };
    let _ = song
        .set_mark_place(mark.at, mark.mark, Some(place))
        .unwrap();
    assert_ne!(layout(&song, 0).ops, before.ops);
    let _ = song.set_mark_place(mark.at, mark.mark, None).unwrap();
    assert_eq!(layout(&song, 0), before);
}

/// A mark put over the clef of a line's first bar, or past a bar's end, stays inside its own
/// bar when that bar comes to stand elsewhere, and is where it was when the bar comes back.
#[test]
fn a_moved_mark_never_leaves_its_bar() {
    let mut tried = 0;
    let mut kept_in = 0;
    for path in TESTDATA {
        let imported = open(path);
        for track in 0..imported.track_count() {
            let before = layout(&imported, track);
            for x in [-4000, 4000] {
                let mut song = imported.clone();
                for mark in &before.movable {
                    let place = MarkPlace { x, y: -300 };
                    let _ = song
                        .set_mark_place(mark.at, mark.mark, Some(place))
                        .unwrap();
                }
                let put = layout(&song, track);
                // Every bar on a line of its own, then all as before.
                let mut other = song.clone();
                for measure in (1..song.measure_count()).map(MeasureIndex::new) {
                    let _ = other
                        .set_system_break(TrackIndex::new(track), measure, SystemBreak::Line)
                        .unwrap();
                }
                for page in [&put, &layout(&other, track)] {
                    for mark in &page.movable {
                        let Some(bar) = page
                            .staff_places(mark.at.track, mark.at.staff)
                            .and_then(|places| places.measure(mark.at.measure))
                        else {
                            panic!("{path}: no bar");
                        };
                        let natural = (mark.origin.x, mark.origin.x + mark.rect.width);
                        let left = mark.rect.origin.x;
                        let right = left + mark.rect.width;
                        let what = format!("{:?} in {path}: {left} {right}", mark.mark);
                        assert!(left > bar.left.min(natural.0) - 0.01, "{what}");
                        assert!(right < bar.right.max(natural.1) + 0.01, "{what}");
                        assert!((left - natural.0).abs() < 5.01, "{what}");
                        tried += 1;
                        kept_in += usize::from((left - natural.0).abs() < 4.99);
                    }
                }
            }
        }
    }
    assert!(tried > 100 && kept_in > 20, "{tried} {kept_in}");
}

/// A note's mark can go above and below its own staff, a beat's above and below them all.
#[test]
fn a_mark_reaches_both_sides_of_its_staves() {
    let mut kinds = std::collections::BTreeSet::new();
    for path in TESTDATA {
        let song = open(path);
        for track in 0..song.track_count() {
            let page = layout(&song, track);
            for mark in &page.movable {
                let places = page.staff_places(mark.at.track, mark.at.staff).unwrap();
                let line = places.measure(mark.at.measure).unwrap().system;
                let system = places.systems.get(line).unwrap();
                let first = mark.origin.y + mark.down.0;
                let last = mark.origin.y + mark.down.1;
                let (top, end) = if !BeatMark::of_note(mark.mark.kind) {
                    (system.top, system.tab_bottom())
                } else if mark.origin.y > system.tab_top - 0.05 {
                    (system.tab_top, system.tab_bottom())
                } else {
                    (system.top, system.top + 4.0)
                };
                assert!(first < top - 5.9, "{path} {mark:?}");
                assert!(last > end + 5.9, "{path} {mark:?}");
                kinds.insert((mark.mark.kind, system.tab_top - system.top > 1.0));
            }
        }
    }
    assert!(kinds.contains(&(MarkKind::Dynamic, true)), "{kinds:?}");
    assert!(kinds.contains(&(MarkKind::HammerTab, true)), "{kinds:?}");
}
