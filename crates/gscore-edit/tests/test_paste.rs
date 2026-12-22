//! Cross-track paste boundaries, imported curves and replay of copied ties.
#![allow(unused_crate_dependencies)]

mod common;

use gscore_edit::{Action, ActionId, BeatSpot, Command, Cursor, Selection, TabEditor};
use gscore_model::{
    BeatIndex, BeatPosition, BendPoint, Fret, MeasureIndex, NoteKind, StaffIndex, StringNumber,
    TrackIndex, VoiceIndex, differences,
    testing::{self, GUITAR_6},
};

fn at(track: usize, bar: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(track),
        staff: StaffIndex::new(0),
        voice: VoiceIndex::new(0),
        measure: MeasureIndex::new(bar),
        beat: BeatIndex::new(beat),
    }
}

fn undo(editor: &mut TabEditor, before: &gscore_model::Song) {
    assert_eq!(editor.undo_depth(), 1);
    assert!(editor.perform(Action::Plain(ActionId::Undo), 0).is_ok());
    assert!(differences(before, editor.song()).is_empty());
}

#[test]
fn copied_curves_keep_their_pitch_and_time_or_fail_atomically() {
    for end in [4, 5] {
        let song = testing::coincident_curves(end).unwrap();
        let mut source = TabEditor::new(song, TrackIndex::new(0));
        source.copy_selection().unwrap();
        let before = testing::song(&[GUITAR_6], 1).unwrap();
        let mut editor = TabEditor::new(before.clone(), TrackIndex::new(0));
        editor.set_clipboard(source.clipboard());
        let result = editor.paste_clipboard();
        if end != 4 {
            assert!(result.is_err());
            assert_eq!(editor.undo_depth(), 0);
            assert!(differences(&before, editor.song()).is_empty());
            continue;
        }
        result.unwrap();
        let expected = [
            BendPoint {
                position: 0,
                value: 0,
            },
            BendPoint {
                position: 6,
                value: 4,
            },
        ];
        let beat = editor.song().beat(at(0, 0, 0)).unwrap();
        assert_eq!(
            beat.notes().next().unwrap().bend_shape().unwrap().points,
            expected
        );
        assert_eq!(beat.whammy_shape().unwrap().points, expected);
        assert_eq!(
            source
                .song()
                .beat(at(0, 0, 0))
                .unwrap()
                .whammy_shape()
                .unwrap()
                .points
                .len(),
            3
        );
        undo(&mut editor, &before);
    }
}

#[test]
fn a_copied_tie_cannot_fill_the_gap_back_to_an_unrelated_note() {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 4).unwrap();
    let string = StringNumber::new(1).unwrap();
    let tie = Command::PasteTie {
        at: at(0, 2, 0),
        string,
    };
    assert!(tie.apply(&mut song).is_err());
    let _ = song
        .set_note(at(1, 0, 0), string, Fret::new(3).unwrap())
        .unwrap();
    let _ = song
        .set_note(at(0, 2, 0), string, Fret::new(9).unwrap())
        .unwrap();
    common::apply_then_undo(&song, &tie);
    let _ = tie.apply(&mut song).unwrap();
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    let bar = |track| Selection::Measures {
        track: Some(TrackIndex::new(track)),
        anchor: MeasureIndex::new(2),
        focus: MeasureIndex::new(2),
    };
    editor.set_selection(Some(bar(0)));
    editor.copy_selection().unwrap();
    editor.set_selection(Some(bar(1)));
    editor.paste_clipboard().unwrap();
    let mut expected = song.clone();
    let _ = expected
        .set_note(at(1, 2, 0), string, Fret::new(9).unwrap())
        .unwrap();
    let _ = expected.paste_tie(at(1, 2, 0), string).unwrap();
    assert!(differences(&expected, editor.song()).is_empty());
    undo(&mut editor, &song);
}

#[test]
fn a_pickup_and_a_partial_last_bar_leave_both_neighbors_alone() {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 3).unwrap();
    let string = StringNumber::new(1).unwrap();
    for (pos, fret) in [
        (at(0, 0, 3), 5),
        (at(0, 1, 0), 5),
        (at(0, 2, 0), 7),
        (at(1, 0, 2), 8),
        (at(1, 2, 1), 9),
    ] {
        let _ = song
            .set_note(pos, string, Fret::new(fret).unwrap())
            .unwrap();
    }
    let _ = song.set_note_tie(at(0, 1, 0), string, true).unwrap();
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    let spot = |pos: BeatPosition| BeatSpot {
        measure: pos.measure,
        beat: pos.beat,
    };
    let first = at(0, 0, 3);
    editor.set_selection(Some(Selection::Beats {
        track: first.track,
        staff: first.staff,
        voice: first.voice,
        anchor: spot(at(0, 2, 0)),
        focus: spot(first),
    }));
    editor.copy_selection().unwrap();
    editor.set_selection(None);
    editor.set_cursor(Cursor {
        track: TrackIndex::new(1),
        beat: first.beat,
        ..editor.cursor()
    });
    editor.paste_clipboard().unwrap();
    let saved = common::reloaded(editor.song());
    for result in [editor.song(), &saved] {
        for (m, b, fret, kind) in [
            (0, 2, 8, NoteKind::Normal),
            (0, 3, 5, NoteKind::Normal),
            (1, 0, 5, NoteKind::Tie),
            (2, 0, 7, NoteKind::Normal),
            (2, 1, 9, NoteKind::Normal),
        ] {
            let note = result.beat(at(1, m, b)).unwrap().notes().next().unwrap();
            assert_eq!((note.fret().unwrap().get(), note.kind()), (fret, kind));
        }
    }
    undo(&mut editor, &song);
}
