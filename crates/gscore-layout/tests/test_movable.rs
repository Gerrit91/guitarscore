//! Marks that can be moved by hand: each is found with its beat, and stands where it was put.

#![allow(clippy::panic, clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod common;

use common::{TESTDATA, layout, open};
use gscore_layout::{ColorToken, DrawOp, Layout, MovableMark, Point, SystemPlace};
use gscore_model::{
    BeatMark, MarkKind, MarkPlace, MeasureIndex, ScaleScope, Song, StaffLine, SystemBreak,
    TrackIndex, TrackStaves,
};

fn holds(mark: &MovableMark, at: Point) -> bool {
    let rect = mark.rect;
    (rect.origin.x - 0.01..=rect.origin.x + rect.width + 0.01).contains(&at.x)
        && (rect.origin.y - 0.01..=rect.origin.y + rect.height + 0.01).contains(&at.y)
}

fn corner(mark: &MovableMark) -> Point {
    Point::new(mark.rect.origin.x, mark.rect.origin.y + mark.rect.height)
}

fn system_of<'a>(page: &'a Layout, mark: &MovableMark) -> &'a SystemPlace {
    let places = page.staff_places(mark.at.track, mark.at.staff).unwrap();
    let line = places.measure(mark.at.measure).unwrap().system;
    places.systems.get(line).unwrap()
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
                let usual = mark.usual;
                let place = mark.place_at(Point::new(usual.x + 1.3, usual.y - 7.0));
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
                assert_eq!(own.usual, mark.usual, "{what}");
                let stands =
                    |own: &MovableMark| assert_eq!(own.place_at(corner(own)), place, "{what}");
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
    let place = mark.place_at(Point::new(mark.usual.x - 0.5, mark.usual.y + 3.0));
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
                    let place = MarkPlace {
                        x,
                        ..mark.place_at(corner(mark))
                    };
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
                        let natural = (mark.usual.x, mark.usual.x + mark.rect.width);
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
                let system = system_of(&page, mark);
                let tab = (system.tab_top, system.tab_bottom());
                let notation = system.notation_top.map(|top| (top, top + 4.0));
                let on_tab =
                    !matches!(mark.mark.kind, MarkKind::HammerStaff | MarkKind::GraceStaff);
                let (top, end) = match notation {
                    Some(notation) if !BeatMark::of_note(mark.mark.kind) => (notation.0, tab.1),
                    Some(notation) if !on_tab => notation,
                    _ => tab,
                };
                assert!(mark.down.0 < top - 5.9, "{path} {mark:?}");
                assert!(mark.down.1 > end + 5.9, "{path} {mark:?}");
                kinds.insert((mark.mark.kind, notation.is_some()));
            }
        }
    }
    assert!(kinds.contains(&(MarkKind::Dynamic, true)), "{kinds:?}");
    assert!(kinds.contains(&(MarkKind::HammerTab, true)), "{kinds:?}");
}

/// A mark keeps its distance to the line it was put next to when the other staff is hidden.
/// Hidden with its own staff it is at its usual place, and back when that is shown again.
#[test]
fn a_moved_mark_stays_with_its_staff_line() {
    let show = |song: &mut Song, track, notation, tab| {
        let track = TrackIndex::new(track);
        let staves = match (notation, tab) {
            (true, false) => TrackStaves::NOTATION_ONLY,
            (false, true) => TrackStaves::TAB_ONLY,
            _ => TrackStaves::NOTATION_AND_TAB,
        };
        let _ = song.set_track_staves(track, staves).unwrap();
    };
    let mut lines = std::collections::BTreeSet::new();
    for path in TESTDATA {
        let imported = open(path);
        for track in 0..imported.track_count() {
            if imported
                .track(TrackIndex::new(track))
                .unwrap()
                .is_percussion()
            {
                continue;
            }
            let mut both = imported.clone();
            show(&mut both, track, true, true);
            let page = layout(&both, track);
            let beats = |mark: &&MovableMark| !BeatMark::of_note(mark.mark.kind);
            for mark in page.movable.iter().filter(beats).take(3) {
                let system = system_of(&page, mark);
                let notation = system.notation_top.unwrap();
                let high = mark.rect.height;
                for (line, low) in [
                    (StaffLine::NotationTop, notation - 1.5),
                    (StaffLine::NotationBottom, notation + 4.5 + high),
                    (StaffLine::TabTop, system.tab_top - 0.5),
                    (StaffLine::TabBottom, system.tab_bottom() + 1.5 + high),
                ] {
                    let place = mark.place_at(Point::new(mark.usual.x + 0.5, low));
                    let what = format!("{:?} at {line:?} in {path}", mark.mark);
                    // Between two staves close together the other line may be nearer.
                    if place.line != line {
                        assert!(system.tab_top - notation < 2.0 * high + 9.0, "{what}");
                        continue;
                    }
                    lines.insert((mark.mark.kind, line));
                    let mut song = both.clone();
                    let _ = song
                        .set_mark_place(mark.at, mark.mark, Some(place))
                        .unwrap();
                    let moved = layout(&song, track);
                    let of_tab = matches!(line, StaffLine::TabTop | StaffLine::TabBottom);
                    for (notation, tab) in [(false, true), (true, false), (true, true)] {
                        show(&mut song, track, notation, tab);
                        let page = layout(&song, track);
                        let same = |own: &&MovableMark| own.at == mark.at && own.mark == mark.mark;
                        let Some(own) = page.movable.iter().find(same) else {
                            panic!("{what} is gone");
                        };
                        if if of_tab { tab } else { notation } {
                            assert!(own.moved, "{what}");
                            let now = system_of(&page, own);
                            let at = match line {
                                StaffLine::NotationTop => now.notation_top.unwrap(),
                                StaffLine::NotationBottom => now.notation_top.unwrap() + 4.0,
                                StaffLine::TabTop => now.tab_top,
                                StaffLine::TabBottom => now.tab_bottom(),
                            };
                            let under = corner(own).y - at;
                            assert!((under - f32::from(place.y) / 100.0).abs() < 0.01, "{what}");
                        } else {
                            assert!(!own.moved, "{what}");
                            assert_eq!(corner(own), own.usual, "{what}");
                        }
                    }
                    assert_eq!(layout(&song, track), moved, "{what}");
                }
            }
        }
    }
    for line in StaffLine::ALL {
        assert!(lines.contains(&(MarkKind::Dynamic, line)), "{lines:?}");
    }
}
