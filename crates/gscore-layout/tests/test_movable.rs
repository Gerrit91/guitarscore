//! Marks that can be moved by hand: each is found with its beat, and stands where it was put.

#![allow(clippy::panic, clippy::unwrap_used, clippy::arithmetic_side_effects)]

mod common;

use common::build::Build;
use common::{TESTDATA, layout, open};
use gscore_layout::{ColorToken, DrawOp, Layout, MarkEnd, MovableMark, Point, SystemPlace};
use gscore_model::{
    BeatEffect, BeatMark, MarkKind, MarkPlace, NoteEffect, ScaleScope, SlapKind, SlideKind, Song,
    StaffLine, TrackIndex, TrackStaves, testing::GUITAR_6,
};

fn holds(mark: &MovableMark, at: Point) -> bool {
    let rect = mark.rect;
    (rect.origin.x - 0.01..=rect.origin.x + rect.width + 0.01).contains(&at.x)
        && (rect.origin.y - 0.01..=rect.origin.y + rect.height + 0.01).contains(&at.y)
}

fn corner(mark: &MovableMark) -> Point {
    mark.corner
}

fn find<'a>(page: &'a Layout, mark: &MovableMark) -> &'a MovableMark {
    let same = |own: &&MovableMark| own.at == mark.at && own.mark == mark.mark;
    page.movable.iter().find(same).unwrap()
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
        MarkKind::SlurTab,
        MarkKind::SlurStaff,
        MarkKind::GraceSlurTab,
        MarkKind::GraceSlurStaff,
        MarkKind::LegatoTab,
        MarkKind::LegatoStaff,
        MarkKind::PalmMute,
        MarkKind::LetRing,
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
                let place = mark.place_at(Point::new(usual.x + 1.3, usual.y - 5.0));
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
                // A line's dashes are drawn anew.
                let line = matches!(mark.mark.kind, MarkKind::PalmMute | MarkKind::LetRing);
                if line {
                    let _ = song
                        .set_measure_scale(ScaleScope::Song, mark.at.measure, Some(1.6))
                        .unwrap();
                    stands(&find(&layout(&song, track)));
                    continue;
                }
                assert_eq!(after.ops.len(), before.ops.len(), "{what}");
                let changed = |op: &(&DrawOp, &DrawOp)| op.0 != op.1;
                let count = before.ops.iter().zip(&after.ops).filter(changed).count();
                assert!(count > 0, "{what}");
                // The others are drawn with several lines.
                let single = matches!(mark.mark.kind, MarkKind::Text | MarkKind::Dynamic);
                let circled = mark.mark.kind == MarkKind::StringNumber;
                if single || (BeatMark::of_note(mark.mark.kind) && !circled) {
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
            for x in [-30_000, 30_000] {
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
                let one = gscore_model::LineRules {
                    bars: Some(gscore_model::LineBars::Number(1)),
                    ..gscore_model::LineRules::default()
                };
                let scope = gscore_model::LineScope::Track(TrackIndex::new(track));
                let _ = other.set_line_rules(scope, Some(one)).unwrap();
                for page in [&put, &layout(&other, track)] {
                    for mark in &page.movable {
                        let Some(bar) = page
                            .staff_places(mark.at.track, mark.at.staff)
                            .and_then(|places| places.measure(mark.at.measure))
                        else {
                            panic!("{path}: no bar");
                        };
                        let natural = (mark.usual.x, mark.usual.x + mark.rect.width);
                        // One over several bars has all of them.
                        let places = page.staff_places(mark.at.track, mark.at.staff).unwrap();
                        let mut bars = places.measures.iter();
                        let last = bars
                            .find(|own| own.system == bar.system && own.right > natural.1 - 0.01)
                            .filter(|own| own.measure > bar.measure)
                            .unwrap_or(bar);
                        let left = mark.rect.origin.x;
                        let right = left + mark.rect.width;
                        let what = format!("{:?} in {path}: {left} {right}", mark.mark);
                        assert!(left > bar.left.min(natural.0) - 0.01, "{what}");
                        assert!(right < last.right.max(natural.1) + 0.01, "{what}");
                        // All the way to the bar's edge it was moved to.
                        tried += 1;
                        let edge = if x < 0 {
                            left - bar.left
                        } else {
                            right - bar.right
                        };
                        kept_in += usize::from(edge.abs() < 0.02);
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
                let on_tab = !matches!(
                    mark.mark.kind,
                    MarkKind::HammerStaff
                        | MarkKind::GraceStaff
                        | MarkKind::SlurStaff
                        | MarkKind::GraceSlurStaff
                        | MarkKind::LegatoStaff
                        | MarkKind::TrillStaff
                        | MarkKind::OrnamentStaff
                        | MarkKind::TapStaff
                        | MarkKind::BrushStaff
                        | MarkKind::TupletStaff
                        | MarkKind::StringNumber
                        | MarkKind::FingerLeft
                        | MarkKind::FingerRight
                        | MarkKind::Accent
                        | MarkKind::Staccato
                );
                let (top, end) = match notation {
                    Some(notation) if !BeatMark::of_one_staff(mark.mark.kind) => {
                        (notation.0, tab.1)
                    }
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

/// A place is measured from the staff line the mark was put next to, and is for the staves
/// shown then: with others the page is the one of a song without moved marks, and the mark is
/// back when they are shown again.
#[test]
fn a_moved_mark_is_moved_for_the_staves_shown_only() {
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
            let beats = |mark: &&MovableMark| !BeatMark::of_one_staff(mark.mark.kind);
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
                    assert!((corner(find(&moved, mark)).y - low).abs() < 0.01, "{what}");
                    let mut plain = both.clone();
                    for (notation, tab) in [(false, true), (true, false)] {
                        show(&mut song, track, notation, tab);
                        show(&mut plain, track, notation, tab);
                        assert_eq!(layout(&song, track), layout(&plain, track), "{what}");
                    }
                    show(&mut song, track, true, true);
                    assert_eq!(layout(&song, track), moved, "{what}");
                }
            }
        }
    }
    for line in StaffLine::ALL {
        assert!(lines.contains(&(MarkKind::Dynamic, line)), "{lines:?}");
    }
}

/// A hammer-on into the next bar, and a legato slide into the one after it.
fn slurs_over_a_barline() -> Song {
    let mut build = Build::new(&[GUITAR_6], 3);
    build.note(0, 3, 2, 5).note(1, 0, 2, 7);
    build.note(1, 3, 3, 5).note(2, 0, 3, 9);
    build.note_effect(0, 3, 2, NoteEffect::Hammer(true));
    build.note_effect(1, 3, 3, NoteEffect::Slide(SlideKind::LegatoSlideTo, true));
    build.song
}

/// The letter of a tapped, slapped or popped beat is a mark, with either staff alone too.
#[test]
fn the_letters_of_tapped_and_slapped_beats_can_be_moved() {
    let mut build = Build::new(&[GUITAR_6], 1);
    let kinds = [SlapKind::Tapping, SlapKind::Slapping, SlapKind::Popping];
    for (beat, kind) in kinds.into_iter().enumerate() {
        build.note(0, beat, 2, 5);
        build.beat_effect(0, beat, BeatEffect::Slap(Some(kind)));
    }
    let mut song = build.song;
    for staves in [
        TrackStaves::NOTATION_AND_TAB,
        TrackStaves::TAB_ONLY,
        TrackStaves::NOTATION_ONLY,
    ] {
        let _ = song.set_track_staves(TrackIndex::new(0), staves).unwrap();
        let page = layout(&song, 0);
        let slap = |mark: &&MovableMark| mark.mark.kind == MarkKind::Slap;
        let marks: Vec<_> = page.movable.iter().filter(slap).collect();
        let beats: Vec<usize> = marks.iter().map(|mark| mark.at.beat.get()).collect();
        assert_eq!(beats, [0, 1, 2], "{staves:?}");
        for mark in marks {
            let to = Point::new(mark.usual.x + 0.4, mark.usual.y - 1.0);
            let place = mark.place_at(to);
            let mut song = song.clone();
            let _ = song
                .set_mark_place(mark.at, mark.mark, Some(place))
                .unwrap();
            let own = find(&layout(&song, 0), mark).corner;
            assert!((own.x - to.x).abs() < 0.01 && (own.y - to.y).abs() < 0.01);
        }
    }
}

/// The ends of a slur and of a line are moved on their own: the other end stays, nothing else
/// on the page changes, and they come back with the mark.
#[test]
fn the_ends_of_slurs_and_lines_are_moved_on_their_own() {
    let near = |a: Point, b: Point| (a.x - b.x).abs() < 0.02 && (a.y - b.y).abs() < 0.02;
    let mut tried = std::collections::BTreeMap::<(MarkKind, bool), usize>::new();
    let songs = TESTDATA.iter().map(|&path| (path, open(path)));
    for (path, imported) in songs.chain([("across the barline", slurs_over_a_barline())]) {
        for track in 0..imported.track_count() {
            let before = layout(&imported, track);
            for mark in &before.movable {
                assert_eq!(mark.ends.is_some(), BeatMark::has_ends(mark.mark.kind));
                let Some([start, end]) = mark.ends else {
                    assert_eq!(mark.place_with_end(MarkEnd::End, mark.usual), None);
                    continue;
                };
                let places = before.staff_places(mark.at.track, mark.at.staff).unwrap();
                let long = end.x > places.measure(mark.at.measure).unwrap().right;
                let count = tried.entry((mark.mark.kind, long)).or_default();
                *count += 1;
                if *count > 3 {
                    continue;
                }
                let level = matches!(mark.mark.kind, MarkKind::PalmMute | MarkKind::LetRing);
                let what = format!("{:?} in {path}", mark.mark);
                let mut song = imported.clone();
                let mut put = |page: &Layout, which, to| {
                    let place = find(page, mark).place_with_end(which, to).unwrap();
                    let _ = song
                        .set_mark_place(mark.at, mark.mark, Some(place))
                        .unwrap();
                    layout(&song, track)
                };
                let to = Point::new(end.x - 0.2, if level { end.y } else { end.y - 1.0 });
                let page = put(&before, MarkEnd::End, to);
                let own = find(&page, mark);
                let [first, last] = own.ends.unwrap();
                assert!(near(first, start), "{what}: {first:?} {start:?}");
                // One no longer than its label and a dash has no room to get shorter.
                let least = if mark.mark.kind == MarkKind::LetRing {
                    4.6
                } else {
                    3.5
                };
                let short = end.x - start.x < least;
                assert!(near(last, to) || short, "{what}: {last:?} {to:?}");
                assert!((last.y - to.y).abs() < 0.02, "{what}");
                assert!(own.moved && near(own.corner, mark.corner), "{what}");
                // The whole mark moves with its end where it is on it.
                let by = Point::new(own.usual.x, own.usual.y - 1.0);
                let whole = own.place_at(by);
                assert_eq!(whole.ends, own.place_at(own.corner).ends, "{what}");
                // Dragged as far as it goes, it never turns around.
                let page = put(&page, MarkEnd::End, Point::new(-500.0, end.y));
                let [first, last] = find(&page, mark).ends.unwrap();
                assert!(near(first, start) && last.x > first.x - 0.01, "{what}");
                let page = put(&page, MarkEnd::Start, Point::new(5000.0, start.y));
                let [first, last] = find(&page, mark).ends.unwrap();
                assert!(last.x > first.x - 0.01, "{what}");
                let _ = song.set_mark_place(mark.at, mark.mark, None).unwrap();
                assert_eq!(layout(&song, track).ops, before.ops, "{what}");
            }
        }
    }
    println!("{tried:?}");
    for kind in [
        MarkKind::SlurTab,
        MarkKind::SlurStaff,
        MarkKind::PalmMute,
        MarkKind::LetRing,
    ] {
        assert!(tried.contains_key(&(kind, true)), "{kind:?}: {tried:?}");
    }
}

/// A line over several bars is one mark: moved, it has one height in all of them and one label.
#[test]
fn a_line_over_barlines_is_one_mark() {
    let mut tried = 0;
    for path in TESTDATA {
        let imported = open(path);
        for track in 0..imported.track_count() {
            let before = layout(&imported, track);
            for mark in &before.movable {
                let line = matches!(mark.mark.kind, MarkKind::PalmMute | MarkKind::LetRing);
                let places = before.staff_places(mark.at.track, mark.at.staff).unwrap();
                let bar = places.measure(mark.at.measure).unwrap();
                let Some([start, end]) = mark.ends.filter(|_| line) else {
                    continue;
                };
                if end.x < bar.right + 1.0 || tried > 12 {
                    continue;
                }
                tried += 1;
                let mut song = imported.clone();
                let place = mark.place_at(Point::new(mark.usual.x, mark.usual.y + 2.0));
                let _ = song
                    .set_mark_place(mark.at, mark.mark, Some(place))
                    .unwrap();
                let dashes = |page: &Layout, y: f32| {
                    let mut covered = 0.0;
                    for op in &page.ops {
                        if let DrawOp::Line { from, to, .. } = op
                            && (from.y - y).abs() < 0.01
                            && (to.y - y).abs() < 0.01
                            && from.x > start.x
                            && to.x < end.x + 0.01
                        {
                            covered += to.x - from.x;
                        }
                    }
                    covered
                };
                let after = layout(&song, track);
                let what = format!("{:?} of {:?} in {path}", mark.mark, mark.at);
                let (usual, moved) = (dashes(&before, start.y), dashes(&after, start.y + 2.0));
                assert!(
                    usual > 2.0 && (usual - moved).abs() < 2.0,
                    "{what}: {usual} {moved}"
                );
                assert!(dashes(&after, start.y) < 0.01, "{what}");
            }
        }
    }
    assert!(tried > 2, "{tried}");
}
