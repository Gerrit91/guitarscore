//! The cursor on standard notation: notes entered and moved by line and space, step entry's
//! clicks on either staff, and the strings and frets behind them.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

mod common;

use gscore_edit::{Action, ActionId, Command, Cursor, Outcome, TabEditor, parse_line};
use gscore_model::testing::{self, BASS_4, GUITAR_6, GUITAR_7};
use gscore_model::{BeatIndex, NoteKind, StaffIndex, TrackIndex};

const C4: i32 = 28;
const E4: i32 = C4 + 2;
const B4: i32 = C4 + 6;

fn guitar() -> TabEditor {
    TabEditor::new(testing::song(&[GUITAR_6], 2).unwrap(), TrackIndex::new(0))
}

fn run(editor: &mut TabEditor, line: &str) {
    let command = parse_line(line).unwrap().unwrap();
    editor
        .execute_command(command)
        .unwrap_or_else(|why| panic!("{line}: {why}"));
}

fn plain(editor: &mut TabEditor, id: ActionId) -> Outcome {
    editor
        .perform(Action::Plain(id), 0)
        .unwrap_or_else(|why| panic!("{id}: {why}"))
}

fn beat(beat: usize) -> Cursor {
    Cursor {
        beat: BeatIndex::new(beat),
        ..Cursor::start(TrackIndex::new(0))
    }
}

/// The lines a beat's notes are written on, lowest first.
fn lines(editor: &TabEditor, at: Cursor) -> Vec<i32> {
    let song = editor.song();
    let staff = song.staff(at.track, at.staff).unwrap();
    let key = song.key_signature(at.measure).map_or(0, |own| own.key);
    let octave = song.octave_at(at.position());
    let mut lines: Vec<i32> = song
        .beat(at.position())
        .into_iter()
        .flat_map(|beat| beat.notes())
        .filter(|note| note.kind() != NoteKind::Rest)
        .map(|note| staff.written_step(&note, key, octave).unwrap())
        .collect();
    lines.sort_unstable();
    lines
}

fn places(editor: &TabEditor, at: Cursor) -> Vec<(u8, u8)> {
    let notes = editor.song().beat(at.position()).unwrap();
    let mut notes: Vec<_> = notes
        .notes()
        .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
        .collect();
    notes.sort_unstable();
    notes
}

fn step(editor: &TabEditor) -> i32 {
    editor.staff_cursor().unwrap().step
}

/// What is entered on a line is written on that line, in every key and tuning, for an
/// instrument in another key and in concert tone.
#[test]
fn every_line_gets_the_note_it_stands_for() {
    let transposed = ["", "set_track_written_pitch track=1 semitones=-2 octave=0"];
    for tuning in [GUITAR_6, GUITAR_7, BASS_4] {
        for (key, setting) in (-7..=7).flat_map(|key| transposed.map(|own| (key, own))) {
            let mut editor =
                TabEditor::new(testing::song(&[tuning], 1).unwrap(), TrackIndex::new(0));
            run(
                &mut editor,
                &format!("set_key_signature measure=1 key={key} minor=false"),
            );
            if !setting.is_empty() {
                run(&mut editor, setting);
            }
            let mut written = 0;
            for line in 0..70 {
                editor.set_cursor_on_staff(beat(0), line);
                assert_eq!(step(&editor), line);
                if editor
                    .perform(Action::Plain(ActionId::EnterNote), 0)
                    .is_ok()
                {
                    assert_eq!(lines(&editor, beat(0)), [line], "key {key}, {setting}");
                    assert_eq!(step(&editor), line);
                    written += 1;
                    editor.undo().unwrap();
                }
            }
            assert!(written > 20, "key {key}: {written} lines");
        }
    }
}

#[test]
fn a_note_goes_up_and_down_with_its_effects_and_ties() {
    let mut editor = guitar();
    run(
        &mut editor,
        "set_fret track=1 measure=1 beat=1 string=2 fret=0",
    );
    run(
        &mut editor,
        "set_fret track=1 measure=1 beat=2 string=2 fret=0",
    );
    run(
        &mut editor,
        "set_tie track=1 measure=1 beat=2 string=2 tie=yes",
    );
    run(
        &mut editor,
        "set_note_effect track=1 measure=1 beat=1 string=2 effect=palm_mute value=true",
    );
    // A guitar's open B is written on the middle line.
    editor.set_cursor_on_staff(beat(0), B4);
    let depth = editor.undo_depth();
    assert_eq!(
        plain(&mut editor, ActionId::CursorUpString),
        Outcome::Edited
    );
    assert_eq!(lines(&editor, beat(0)), [B4 + 1]);
    assert_eq!(lines(&editor, beat(1)), [B4 + 1], "the tied note goes too");
    assert_eq!(places(&editor, beat(0)), [(2, 1)]);
    let muted = |editor: &TabEditor| {
        let beat = editor.song().beat(beat(0).position()).unwrap();
        beat.notes().all(|note| note.is_palm_muted())
    };
    assert!(muted(&editor));
    assert_eq!(editor.undo_depth(), depth + 1, "one undo step");
    // Below its open string it goes to the next one, with all it has.
    plain(&mut editor, ActionId::CursorDownString);
    plain(&mut editor, ActionId::CursorDownString);
    assert_eq!(places(&editor, beat(0)), [(3, 2)]);
    assert!(muted(&editor));
    assert_eq!(editor.cursor().string, 3, "the cursor keeps to its note");
    // Undo takes the cursor's line back too.
    editor.undo().unwrap();
    assert_eq!((step(&editor), editor.cursor().string), (B4, 2));
}

#[test]
fn the_cursor_goes_alone_and_enter_adds_to_the_chord() {
    let mut editor = guitar();
    editor.set_cursor_on_staff(beat(0), E4 + 7);
    plain(&mut editor, ActionId::EnterNote);
    assert_eq!(lines(&editor, beat(0)), [E4 + 7]);
    assert_eq!(plain(&mut editor, ActionId::EnterNote), Outcome::Nothing);
    for _ in 0..2 {
        assert_eq!(plain(&mut editor, ActionId::CursorLineDown), Outcome::Moved);
    }
    assert_eq!(lines(&editor, beat(0)), [E4 + 7], "the note stays");
    assert_eq!(editor.staff_cursor().unwrap().string, None);
    plain(&mut editor, ActionId::EnterNote);
    assert_eq!(lines(&editor, beat(0)), [E4 + 5, E4 + 7]);
    // Up: the lower note passes over the higher one, not onto it.
    plain(&mut editor, ActionId::CursorUpString);
    plain(&mut editor, ActionId::CursorUpString);
    assert_eq!(lines(&editor, beat(0)), [E4 + 7, E4 + 8]);
    // Delete takes the note on the cursor's line.
    plain(&mut editor, ActionId::Delete);
    assert_eq!(lines(&editor, beat(0)), [E4 + 7]);
}

#[test]
fn going_to_another_beat_finds_the_nearest_note_or_keeps_the_line() {
    let mut editor = guitar();
    for (at, line) in [(0, B4), (1, B4 + 2)] {
        editor.set_cursor_on_staff(beat(at), line);
        plain(&mut editor, ActionId::EnterNote);
    }
    plain(&mut editor, ActionId::CursorLeft);
    assert_eq!(step(&editor), B4);
    plain(&mut editor, ActionId::CursorRight);
    assert_eq!(step(&editor), B4 + 2);
    // A rest: the note about to be written.
    plain(&mut editor, ActionId::CursorRight);
    assert_eq!(step(&editor), B4 + 2);
    plain(&mut editor, ActionId::CursorUpString);
    assert_eq!((step(&editor), lines(&editor, beat(2)).len()), (B4 + 3, 0));
}

#[test]
fn frets_are_typed_on_the_tablature_alone() {
    let mut editor = guitar();
    editor.set_cursor_on_staff(beat(0), B4);
    let before = editor.revision();
    assert!(editor.perform(Action::Digit(5), 0).is_err());
    assert_eq!(editor.revision(), before);
    assert!(editor.on_notation());
    editor.choose_notation(false);
    assert_eq!(editor.staff_cursor(), None);
    editor.set_cursor(Cursor {
        string: 4,
        ..beat(0)
    });
    editor.perform(Action::Digit(5), 0).unwrap();
    assert_eq!(places(&editor, beat(0)), [(4, 5)]);
    // Up and down go from string to string there, with either key.
    plain(&mut editor, ActionId::CursorUpString);
    plain(&mut editor, ActionId::CursorLineUp);
    assert_eq!(editor.cursor().string, 2);
    assert_eq!(plain(&mut editor, ActionId::EnterNote), Outcome::Nothing);
    // Without the tablature there is only the one way.
    run(&mut editor, "set_track_staves track=1 staves=notation");
    assert!(editor.on_notation());
    run(&mut editor, "set_track_staves track=1 staves=tab");
    editor.choose_notation(true);
    assert!(!editor.on_notation());
}

#[test]
fn a_click_in_step_entry_writes_a_note_and_stays_on_the_beat() {
    let mut editor = guitar();
    editor.set_step_entry(true);
    editor.click_staff(beat(0), B4).unwrap();
    assert_eq!(lines(&editor, beat(0)), [B4]);
    assert_eq!((editor.cursor().beat.get(), step(&editor)), (0, B4));
    assert_eq!(editor.undo_depth(), 1);
    // On a beat with notes: one more of the chord, and again to take it out.
    editor.click_staff(beat(0), B4 + 2).unwrap();
    assert_eq!(lines(&editor, beat(0)), [B4, B4 + 2]);
    assert_eq!(editor.cursor().beat.get(), 0);
    editor.click_staff(beat(0), B4 + 2).unwrap();
    assert_eq!(lines(&editor, beat(0)), [B4]);
    // Clicks alone fill a bar that has only one long rest: the next beat is always there.
    let mut clicked = guitar();
    clicked.set_step_entry(true);
    run(
        &mut clicked,
        "set_duration track=1 measure=1 beat=1 duration=1/1",
    );
    for at in 0..4 {
        clicked.click_staff(beat(at), B4).unwrap();
        assert_eq!(lines(&clicked, beat(at)), [B4]);
        assert_eq!(clicked.cursor().beat.get(), at);
    }
    // Enter is a step: the cursor moves on.
    editor.set_cursor_on_staff(beat(1), B4 + 1);
    plain(&mut editor, ActionId::EnterNote);
    assert_eq!(lines(&editor, beat(1)), [B4 + 1]);
    assert_eq!(editor.cursor().beat.get(), 2);
}

#[test]
fn a_click_on_the_tablature_in_step_entry_writes_the_fret_typed_last() {
    let mut editor = guitar();
    editor.set_step_entry(true);
    let on = |at: usize, string: u8| Cursor { string, ..beat(at) };
    // Nothing typed yet: the open string.
    editor.click_string(on(1, 3)).unwrap();
    assert_eq!(places(&editor, on(1, 1)), [(3, 0)]);
    assert_eq!(editor.cursor(), on(1, 3));
    editor.undo().unwrap();
    editor.set_cursor(on(0, 5));
    editor.perform(Action::Digit(1), 0).unwrap();
    editor.perform(Action::Digit(2), 100).unwrap();
    assert_eq!(editor.next_fret(on(0, 1)).unwrap().get(), 12);
    editor.click_string(on(1, 4)).unwrap();
    assert_eq!(places(&editor, on(0, 1)), [(5, 12)]);
    assert_eq!(places(&editor, on(1, 1)), [(4, 12)]);
    assert_eq!(editor.cursor(), on(1, 4));
    editor.click_string(on(1, 3)).unwrap();
    assert_eq!(editor.cursor(), on(1, 3));
    assert_eq!(places(&editor, on(1, 1)), [(3, 12), (4, 12)]);
    editor.click_string(on(1, 4)).unwrap();
    assert_eq!(places(&editor, on(1, 1)), [(3, 12)]);
}

/// What a drag on the tablature writes: a new note, or another fret for the one there.
#[test]
fn a_dragged_fret_is_written_and_used_by_the_next_click() {
    let mut editor = guitar();
    editor.set_step_entry(true);
    let on = |at: usize, string: u8| Cursor { string, ..beat(at) };
    let fret = |fret| gscore_model::Fret::new(fret).unwrap();
    editor.write_fret(on(0, 3), fret(7)).unwrap();
    editor.write_fret(on(0, 2), fret(8)).unwrap();
    assert_eq!(places(&editor, beat(0)), [(2, 8), (3, 7)]);
    let depth = editor.undo_depth();
    // Another fret for a note, with its effects and beside the chord's other notes.
    run(
        &mut editor,
        "set_note_effect track=1 measure=1 beat=1 string=3 effect=palm_mute value=true",
    );
    editor.write_fret(on(0, 3), fret(5)).unwrap();
    assert_eq!(places(&editor, beat(0)), [(2, 8), (3, 5)]);
    assert_eq!(editor.undo_depth(), depth + 2);
    let song = editor.song().beat(beat(0).position()).unwrap();
    assert!(song.notes().any(|note| note.is_palm_muted()));
    // Dragged back to where it was: nothing changes, and it is not taken out.
    let same = editor.write_fret(on(0, 3), fret(5)).unwrap();
    assert_eq!((same, editor.undo_depth()), (Outcome::Moved, depth + 2));
    editor.click_string(on(1, 4)).unwrap();
    assert_eq!(places(&editor, beat(1)), [(4, 5)]);
}

/// On a grand staff the cursor goes over middle C to the other staff, at the same time.
#[test]
fn middle_c_is_the_way_to_the_other_staff() {
    let mut editor = TabEditor::new(testing::song_with_two_staves().unwrap(), TrackIndex::new(0));
    editor.set_cursor_on_staff(beat(0), C4);
    plain(&mut editor, ActionId::CursorLineDown);
    assert_eq!(editor.cursor().staff, StaffIndex::new(1));
    assert_eq!((step(&editor), editor.cursor().beat.get()), (C4 - 1, 0));
    plain(&mut editor, ActionId::CursorLineUp);
    assert_eq!(editor.cursor().staff, StaffIndex::new(0));
    assert_eq!(step(&editor), C4);
}

/// A guitar sounds an octave below its notes: the written middle C counts, as it does for the
/// notes that are divided there.
#[test]
fn a_guitars_cursor_changes_staves_at_the_written_middle_c() {
    let mut editor = guitar();
    run(&mut editor, "set_grand_staff track=1 on=true");
    editor.set_cursor_on_staff(beat(0), C4 + 9);
    for line in (C4..C4 + 9).rev() {
        plain(&mut editor, ActionId::CursorDownString);
        let staff = editor.cursor().staff.get();
        assert_eq!((step(&editor), staff), (line, 0));
    }
    plain(&mut editor, ActionId::CursorDownString);
    assert_eq!((step(&editor), editor.cursor().staff.get()), (C4 - 1, 1));
    plain(&mut editor, ActionId::CursorDownString);
    plain(&mut editor, ActionId::CursorUpString);
    assert_eq!((step(&editor), editor.cursor().staff.get()), (C4 - 1, 1));
    plain(&mut editor, ActionId::CursorUpString);
    assert_eq!((step(&editor), editor.cursor().staff.get()), (C4, 0));
}

/// Another pitch is written as the key has it, not as the note was spelled before.
#[test]
fn a_note_spelled_by_hand_goes_to_the_next_line() {
    let mut editor = guitar();
    run(
        &mut editor,
        "set_fret track=1 measure=1 beat=1 string=1 fret=2",
    );
    run(
        &mut editor,
        "set_note_effect track=1 measure=1 beat=1 string=1 effect=accidental value=flat",
    );
    let line = lines(&editor, beat(0))[0];
    editor.set_cursor_on_staff(beat(0), line);
    plain(&mut editor, ActionId::CursorUpString);
    assert_eq!(lines(&editor, beat(0)), [line + 1]);
    assert_eq!(places(&editor, beat(0)), [(1, 5)]);
}

#[test]
fn a_command_moves_one_note_and_says_why_it_cannot() {
    let mut editor = guitar();
    run(
        &mut editor,
        "set_fret track=1 measure=1 beat=1 string=6 fret=0",
    );
    let down = parse_line("move_note track=1 measure=1 beat=1 string=6 semitones=-1");
    let down: Command = down.unwrap().unwrap();
    assert!(editor.execute_command(down).is_err());
    run(
        &mut editor,
        "move_note track=1 measure=1 beat=1 string=6 semitones=3",
    );
    assert_eq!(places(&editor, beat(0)), [(6, 3)]);
}

#[test]
fn under_an_octave_sign_the_lines_stand_for_other_notes() {
    for (sign, lower) in [("8va", 7), ("8vb", -7), ("15ma", 14), ("15mb", -14)] {
        let mut editor = guitar();
        run(
            &mut editor,
            "set_fret track=1 measure=1 beat=1 string=1 fret=5",
        );
        let before = lines(&editor, beat(0));
        let fret = places(&editor, beat(0));
        run(
            &mut editor,
            &format!("set_beat_effect track=1 measure=1 beat=1 effect=octave value={sign}"),
        );
        // The same string and fret, written lower under an 8va.
        assert_eq!(places(&editor, beat(0)), fret, "{sign}");
        assert_eq!(lines(&editor, beat(0)), [before[0] - lower], "{sign}");
        // A note entered there is written where the cursor was.
        let line = before[0] - lower - 2;
        editor.set_cursor_on_staff(beat(0), line);
        let _ = plain(&mut editor, ActionId::EnterNote);
        assert_eq!(lines(&editor, beat(0)), [line, line + 2], "{sign}");
        assert_eq!(step(&editor), line, "{sign}");
    }
}
