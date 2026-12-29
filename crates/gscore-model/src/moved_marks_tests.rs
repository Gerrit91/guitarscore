//! A moved mark stays while its own notes do, and goes back when they change.

#![allow(clippy::unwrap_used)]

use super::*;
use crate::duration::NoteValue;
use crate::interop::{as_gp, from_gp};
use crate::position::{BeatIndex, Fret, VoiceIndex};
use crate::test_support::{GUITAR_6, beat, measure, song as test_song, track};
use crate::{Change, TrackStaves};

/// Four quarters: 5 hammered on to 7 on string 3, then two others. The bar after has one note.
fn song() -> Song {
    let mut hammered = beat(4, &[(3, 5)]);
    hammered.notes[0].effect.hammer = true;
    hammered.text = "Slowly".to_owned();
    let bar = vec![
        hammered,
        beat(4, &[(3, 7)]),
        beat(4, &[(2, 5)]),
        beat(4, &[(1, 8)]),
    ];
    let next = vec![beat(1, &[(1, 3)])];
    from_gp(test_song(vec![track(
        "Guitar",
        GUITAR_6,
        vec![measure((4, 4), vec![bar]), measure((4, 4), vec![next])],
    )]))
    .unwrap()
}

fn at(beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(0),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn string(number: u8) -> StringNumber {
    StringNumber::new(number).unwrap()
}

fn fret(number: u8) -> Fret {
    Fret::new(number).unwrap()
}

const PLACE: MarkPlace = MarkPlace {
    x: 50,
    y: -300,
    line: StaffLine::TabTop,
};

fn letter() -> BeatMark {
    BeatMark {
        kind: MarkKind::HammerTab,
        string: Some(string(3)),
    }
}

fn moved() -> Song {
    let mut song = song();
    let _ = song.set_mark_place(at(0), letter(), Some(PLACE)).unwrap();
    assert_eq!(song.mark_place(at(0), letter()), Some(PLACE));
    song
}

#[test]
fn another_fret_or_another_beat_keeps_the_place() {
    let mut song = moved();
    let _ = song.set_note(at(1), string(3), fret(9)).unwrap();
    let _ = song.set_note(at(3), string(1), fret(1)).unwrap();
    let _ = song.set_note(at(3), string(2), fret(1)).unwrap();
    let _ = song.set_note(at(0), string(3), fret(4)).unwrap();
    assert_eq!(song.mark_place(at(0), letter()), Some(PLACE));
}

#[test]
fn other_strings_or_another_length_put_the_mark_back_and_undo_brings_it() {
    let half = NoteValue::new(2, 0, None).unwrap();
    type Edit = Box<dyn Fn(&mut Song) -> Change>;
    let edits: [(&str, Edit); 5] = [
        (
            "a chord under the first note",
            Box::new(|song| song.set_note(at(0), string(5), fret(3)).unwrap()),
        ),
        (
            "the second note gone",
            Box::new(|song| song.clear_note(at(1), string(3)).unwrap()),
        ),
        (
            "the first note gone",
            Box::new(|song| song.clear_note(at(0), string(3)).unwrap()),
        ),
        (
            "a longer first note",
            Box::new(move |song| song.set_duration(at(0), half).unwrap()),
        ),
        (
            "a longer second note",
            Box::new(move |song| song.set_duration(at(1), half).unwrap()),
        ),
    ];
    for (name, edit) in edits {
        let mut song = moved();
        let change = edit(&mut song);
        assert_eq!(song.mark_place(at(0), letter()), None, "{name}");
        assert!(song.moved_marks(at(0)).is_empty(), "{name}");
        song.revert(&change).unwrap();
        assert_eq!(
            song.mark_place(at(0), letter()),
            Some(PLACE),
            "{name}, undone"
        );
    }
}

#[test]
fn a_text_is_the_first_beats_own() {
    let mut song = song();
    let text = BeatMark {
        kind: MarkKind::Text,
        string: None,
    };
    let _ = song.set_mark_place(at(0), text, Some(PLACE)).unwrap();
    // The second note is not its business.
    let _ = song.clear_note(at(1), string(3)).unwrap();
    assert_eq!(song.mark_place(at(0), text), Some(PLACE));
    let found = song.staff_moved_marks(TrackIndex::new(0), StaffIndex::new(0));
    assert_eq!(found, [(at(0), text, PLACE)]);
}

#[test]
fn a_mark_that_is_not_there_or_goes_too_far_is_refused() {
    let mut song = song();
    let before = as_gp(&song).clone();
    assert!(song.set_mark_place(at(1), letter(), Some(PLACE)).is_err());
    let far = MarkPlace {
        x: 0,
        y: 4001,
        line: StaffLine::TabTop,
    };
    assert!(song.set_mark_place(at(0), letter(), Some(far)).is_err());
    assert_eq!(as_gp(&song), &before);
}

#[test]
fn placing_and_putting_back_undo_exactly() {
    let mut song = song();
    let before = as_gp(&song).clone();
    let placed = song.set_mark_place(at(0), letter(), Some(PLACE)).unwrap();
    let back = song.set_mark_place(at(0), letter(), None).unwrap();
    assert_eq!(as_gp(&song), &before);
    song.revert(&back).unwrap();
    assert_eq!(song.mark_place(at(0), letter()), Some(PLACE));
    song.revert(&placed).unwrap();
    assert_eq!(as_gp(&song), &before);
}

#[test]
fn a_bars_print_tells_its_notes() {
    let mut song = song();
    let prints = |song: &Song| song.bar_prints(TrackIndex::new(0), StaffIndex::new(0));
    let before = prints(&song);
    assert_eq!(before.len(), 2);
    assert_ne!(before[0], before[1]);
    let _ = song.set_mark_place(at(0), letter(), Some(PLACE)).unwrap();
    assert_eq!(prints(&song), before, "a moved mark is not music");
    let _ = song.set_note(at(2), string(2), fret(6)).unwrap();
    let after = prints(&song);
    assert_ne!(after[0], before[0]);
    assert_eq!(after[1], before[1]);
}

/// A mark has a place at the tab and one at the notation: moving it, or putting it back, while
/// one of them is hidden leaves the hidden one alone.
#[test]
fn moving_a_mark_leaves_its_place_at_a_hidden_staff() {
    let track = TrackIndex::new(0);
    let mut song = song();
    let show = |song: &mut Song, staves| {
        let _ = song.set_track_staves(track, staves).unwrap();
    };
    let mark = BeatMark {
        kind: MarkKind::Dynamic,
        string: None,
    };
    let at_line = |line, y| MarkPlace { x: 0, y, line };
    let tab = at_line(StaffLine::TabBottom, 200);
    let notation = at_line(StaffLine::NotationTop, -300);
    show(&mut song, TrackStaves::NOTATION_AND_TAB);
    let _ = song.set_mark_place(at(0), mark, Some(tab)).unwrap();

    show(&mut song, TrackStaves::NOTATION_ONLY);
    assert_eq!(song.mark_place(at(0), mark), None);
    let moved = song.set_mark_place(at(0), mark, Some(notation)).unwrap();
    assert_eq!(song.mark_place(at(0), mark), Some(notation));
    for staves in [TrackStaves::NOTATION_AND_TAB, TrackStaves::TAB_ONLY] {
        show(&mut song, staves);
        assert_eq!(song.mark_place(at(0), mark), Some(tab), "{staves:?}");
    }
    // Put back at the notation, it still has its place at the tab.
    show(&mut song, TrackStaves::NOTATION_ONLY);
    let back = song.set_mark_place(at(0), mark, None).unwrap();
    assert_eq!(song.mark_places(at(0), mark), [tab]);
    song.revert(&back).unwrap();
    assert_eq!(song.mark_places(at(0), mark), [tab, notation]);
    song.revert(&moved).unwrap();
    assert_eq!(song.mark_places(at(0), mark), [tab]);

    // With both shown it is one mark at one place, wherever it was before.
    let _ = song.set_mark_place(at(0), mark, Some(notation)).unwrap();
    show(&mut song, TrackStaves::NOTATION_AND_TAB);
    let _ = song.set_mark_place(at(0), mark, Some(notation)).unwrap();
    assert_eq!(song.mark_places(at(0), mark), [notation]);
    let _ = song.add_mark_place(at(0), mark, tab).unwrap();
    assert_eq!(song.mark_places(at(0), mark), [notation, tab]);
    show(&mut song, TrackStaves::TAB_ONLY);
    let _ = song.clear_mark_places(at(0), mark).unwrap();
    assert!(song.mark_places(at(0), mark).is_empty());
}
