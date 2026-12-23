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
fn a_late_incompatible_string_rolls_back_the_whole_paste() {
    let mut song = testing::song(&[GUITAR_6, testing::BASS_4], 2).unwrap();
    for (pos, string) in [(at(0, 0, 0), 1), (at(0, 1, 1), 6), (at(1, 1, 1), 2)] {
        let _ = song
            .set_note(
                pos,
                StringNumber::new(string).unwrap(),
                Fret::new(4).unwrap(),
            )
            .unwrap();
    }
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    let bars = |track| Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(1),
        track: Some(TrackIndex::new(track)),
    };
    editor.set_selection(Some(bars(0)));
    editor.copy_selection().unwrap();
    let target = Selection::Measures {
        anchor: MeasureIndex::new(0),
        focus: MeasureIndex::new(0),
        track: Some(TrackIndex::new(1)),
    };
    editor.set_selection(Some(target));
    assert!(editor.paste_clipboard().is_err());
    assert_eq!(editor.selection(), Some(target));
    assert_eq!(editor.undo_depth(), 0);
    assert!(editor.last_command().is_none());
    assert!(differences(&song, editor.song()).is_empty());
}

#[test]
fn a_fourth_voice_crosses_empty_voice_slots_and_replays() {
    let mut song = testing::song(&[GUITAR_6, GUITAR_6], 1).unwrap();
    let pos = BeatPosition {
        voice: VoiceIndex::new(3),
        ..at(0, 0, 0)
    };
    let _ = song.insert_beat(pos, common::note(4)).unwrap();
    let _ = song
        .set_note(pos, StringNumber::new(3).unwrap(), Fret::new(7).unwrap())
        .unwrap();
    let mut editor = TabEditor::new(song.clone(), TrackIndex::new(0));
    editor.set_selection(Some(Selection::Measures {
        anchor: pos.measure,
        focus: pos.measure,
        track: Some(pos.track),
    }));
    editor.copy_selection().unwrap();
    editor.set_selection(None);
    editor.set_track(TrackIndex::new(1));
    editor.paste_clipboard().unwrap();
    let expected = testing::with_copied_voices(&song, pos.track, TrackIndex::new(1), 0..1).unwrap();
    assert!(differences(&expected, editor.song()).is_empty());
    let mut replayed = song.clone();
    let line = editor.last_command().unwrap().to_line();
    let _ = gscore_edit::parse_line(&line)
        .unwrap()
        .unwrap()
        .apply(&mut replayed)
        .unwrap();
    assert!(differences(&expected, &replayed).is_empty());
    undo(&mut editor, &song);
}

#[test]
fn copied_curves_keep_their_pitch_and_time_or_fail_atomically() {
    for (offset, end) in [(6, 4), (6, 0), (6, 5), (2, 3), (6, 49), (13, 4)] {
        let song = testing::imported_curves(offset, end).unwrap();
        let mut source = TabEditor::new(song.clone(), TrackIndex::new(0));
        if end == 49 || offset == 13 {
            assert!(source.cut_selection().is_err());
            assert_eq!(source.undo_depth(), 0);
            assert!(differences(&song, source.song()).is_empty());
            continue;
        }
        source.copy_selection().unwrap();
        let before = testing::song(&[GUITAR_6], 1).unwrap();
        let mut editor = TabEditor::new(before.clone(), TrackIndex::new(0));
        editor.set_clipboard(source.clipboard());
        let result = editor.paste_clipboard();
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
            BendPoint {
                position: offset,
                value: end,
            },
        ];
        let line = editor.last_command().unwrap().to_line();
        let mut replayed = before.clone();
        let _ = gscore_edit::parse_line(&line)
            .unwrap()
            .unwrap()
            .apply(&mut replayed)
            .unwrap();
        for result in [editor.song(), &replayed] {
            let beat = result.beat(at(0, 0, 0)).unwrap();
            assert_eq!(
                beat.notes().next().unwrap().bend_shape().unwrap().points,
                expected
            );
            assert_eq!(beat.whammy_shape().unwrap().points, expected);
        }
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
