//! Several cursors: adding and taking them away, and typing, deleting, moving and undoing at
//! all of them.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::indexing_slicing, clippy::arithmetic_side_effects)]
#![allow(unused_crate_dependencies)]

use gscore_edit::{Action, ActionId, BeatSpot, Command, Cursor, Outcome, Selection, TabEditor};
use gscore_model::testing::{self, GUITAR_6};
use gscore_model::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, NoteValue, StringNumber, StringStep, TrackIndex,
    differences,
};

fn spot(measure: usize, beat: usize, string: u8) -> Cursor {
    Cursor {
        measure: MeasureIndex::new(measure),
        beat: BeatIndex::new(beat),
        string,
        ..Cursor::start(TrackIndex::new(0))
    }
}

/// Bars of quarters, each with a note on strings 1 and 3.
fn editor(measures: usize) -> TabEditor {
    let song = testing::song(&[GUITAR_6], measures).unwrap();
    let mut editor = TabEditor::new(song, TrackIndex::new(0));
    for measure in 0..measures {
        for beat in 0..4 {
            let at = spot(measure, beat, 1).position();
            if editor.song().beat(at).is_none() {
                let duration = NoteValue::new(4, 0, None).unwrap();
                editor
                    .execute_command(Command::InsertBeat { at, duration })
                    .unwrap();
            }
            for string in [1, 3] {
                let string = StringNumber::new(string).unwrap();
                let fret = Fret::new(5).unwrap();
                editor
                    .execute_command(Command::SetFret { at, string, fret })
                    .unwrap();
            }
        }
    }
    editor
}

/// An editor with its cursors at `places`, the last one the editor's own.
fn at(places: &[Cursor]) -> TabEditor {
    let mut editor = editor(3);
    editor.set_cursor(places[0]);
    for place in &places[1..] {
        editor.toggle_cursor(*place);
    }
    editor
}

fn plain(editor: &mut TabEditor, id: ActionId) -> Outcome {
    editor
        .perform(Action::Plain(id), 0)
        .unwrap_or_else(|error| panic!("{id}: {error}"))
}

/// The frets of a beat by string, `None` where there is no beat.
fn frets(editor: &TabEditor, at: BeatPosition) -> Option<Vec<(u8, u8)>> {
    let beat = editor.song().beat(at)?;
    let mut notes: Vec<_> = beat
        .notes()
        .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
        .collect();
    notes.sort_unstable();
    Some(notes)
}

fn beats(editor: &TabEditor, measure: usize) -> usize {
    spot(measure, 0, 1).beats_in(editor.song(), MeasureIndex::new(measure))
}

fn sorted(editor: &TabEditor) -> Vec<(usize, usize, u8)> {
    let mut places: Vec<_> = editor
        .cursors()
        .iter()
        .map(|cursor| (cursor.measure.get(), cursor.beat.get(), cursor.string))
        .collect();
    places.sort_unstable();
    places
}

#[test]
fn a_place_is_added_and_taken_away_again() {
    let mut editor = editor(2);
    editor.set_cursor(spot(0, 0, 1));
    editor.set_selection(Some(Selection::Beats {
        track: TrackIndex::new(0),
        staff: editor.cursor().staff,
        voice: editor.cursor().voice,
        anchor: BeatSpot::of(editor.cursor()),
        focus: BeatSpot::of(editor.cursor()),
    }));
    editor.toggle_cursor(spot(1, 2, 3));
    assert_eq!(editor.selection(), None);
    assert_eq!(
        editor.cursor(),
        spot(1, 2, 3),
        "the last one is the editor's"
    );
    editor.toggle_cursor(spot(1, 2, 1));
    assert_eq!(sorted(&editor), [(0, 0, 1), (1, 2, 1), (1, 2, 3)]);
    // Away: one of the others, then the editor's own.
    editor.toggle_cursor(spot(0, 0, 1));
    editor.toggle_cursor(spot(1, 2, 1));
    assert_eq!(editor.cursors(), [spot(1, 2, 3)]);
    // The only one stays.
    editor.toggle_cursor(spot(1, 2, 3));
    assert_eq!(editor.cursors(), [spot(1, 2, 3)]);
    // A click, or a selection, is one place again.
    editor.toggle_cursor(spot(0, 1, 1));
    editor.set_cursor(spot(0, 2, 1));
    assert!(!editor.has_several_cursors());
}

#[test]
fn a_fret_goes_to_every_cursor_and_two_digits_are_one_undo_step() {
    let places = [spot(0, 0, 1), spot(0, 2, 2), spot(2, 3, 3)];
    let mut editor = at(&places);
    let before = editor.song().clone();
    let depth = editor.undo_depth();
    editor.perform(Action::Digit(1), 1_000).unwrap();
    editor.perform(Action::Digit(2), 1_200).unwrap();
    assert_eq!(editor.undo_depth(), depth + 1);
    let now = |place: Cursor| frets(&editor, place.position()).unwrap();
    assert_eq!(now(places[0]), [(1, 12), (3, 5)]);
    assert_eq!(now(places[1]), [(1, 5), (2, 12), (3, 5)]);
    assert_eq!(now(places[2]), [(1, 5), (3, 12)]);
    assert_eq!(editor.cursors().len(), 3);
    // Later, a digit is a fret of its own.
    editor.perform(Action::Digit(7), 5_000).unwrap();
    assert_eq!(frets(&editor, places[0].position()).unwrap()[0], (1, 7));

    editor.undo().unwrap();
    editor.undo().unwrap();
    assert!(differences(&before, editor.song()).is_empty());
    assert_eq!(editor.cursors().len(), 3, "undo keeps the cursors");
    // An older edit was made at one place.
    editor.undo().unwrap();
    assert!(!editor.has_several_cursors());
    // Redo brings them back.
    editor.redo().unwrap();
    editor.redo().unwrap();
    assert_eq!(editor.cursors().len(), 3);
}

#[test]
fn delete_takes_the_notes_picked_and_leaves_the_rest_of_the_chord() {
    let places = [spot(0, 0, 1), spot(1, 1, 3), spot(1, 2, 2)];
    let mut editor = at(&places);
    plain(&mut editor, ActionId::Delete);
    assert_eq!(frets(&editor, places[0].position()).unwrap(), [(3, 5)]);
    assert_eq!(frets(&editor, places[1].position()).unwrap(), [(1, 5)]);
    assert_eq!(
        frets(&editor, places[2].position()).unwrap(),
        [(1, 5), (3, 5)],
        "there was no note on string 2"
    );
    // Once more: nothing there, and the chords' other notes are not what was picked.
    let before = editor.song().clone();
    assert_eq!(plain(&mut editor, ActionId::Delete), Outcome::Nothing);
    assert!(differences(&before, editor.song()).is_empty());
}

#[test]
fn whole_beats_are_cleared_and_written_anew() {
    let places = [spot(0, 0, 1), spot(0, 2, 3), spot(2, 3, 6)];
    for select in [
        ActionId::SelectLineUp,
        ActionId::SelectLineDown,
        ActionId::SelectBeat,
    ] {
        let mut editor = at(&places);
        let before = editor.song().clone();
        assert_eq!(plain(&mut editor, select), Outcome::Moved);
        assert!(editor.cursors_take_beats());
        plain(&mut editor, ActionId::Delete);
        for place in places {
            assert_eq!(frets(&editor, place.position()).unwrap(), []);
        }
        editor.perform(Action::Digit(9), 0).unwrap();
        for place in places {
            let written = frets(&editor, place.position()).unwrap();
            assert_eq!(written, [(place.string, 9)]);
        }
        editor.undo().unwrap();
        editor.undo().unwrap();
        assert!(differences(&before, editor.song()).is_empty());
        // Moving on is about the strings again.
        plain(&mut editor, ActionId::CursorRight);
        assert!(!editor.cursors_take_beats());
    }
}

#[test]
fn rests_and_beats_are_deleted_with_the_cursors_on_what_follows() {
    // Two in one bar: the second one's number changes.
    let places = [spot(0, 0, 1), spot(0, 2, 1), spot(1, 1, 1)];
    let mut editor = at(&places);
    let depth = editor.undo_depth();
    plain(&mut editor, ActionId::DeleteBeat);
    assert_eq!(editor.undo_depth(), depth + 1);
    assert_eq!((beats(&editor, 0), beats(&editor, 1)), (2, 3));
    assert_eq!(sorted(&editor), [(0, 0, 1), (0, 1, 1), (1, 1, 1)]);
    editor.undo().unwrap();
    assert_eq!(sorted(&editor), [(0, 0, 1), (0, 2, 1), (1, 1, 1)]);

    // Cleared to rests, Delete takes the rests, as with one cursor.
    plain(&mut editor, ActionId::SelectBeat);
    plain(&mut editor, ActionId::Delete);
    plain(&mut editor, ActionId::Delete);
    assert_eq!((beats(&editor, 0), beats(&editor, 1)), (2, 3));
    editor.undo().unwrap();

    // Beats are added before each.
    plain(&mut editor, ActionId::InsertBeat);
    assert_eq!((beats(&editor, 0), beats(&editor, 1)), (6, 5));
    assert_eq!(sorted(&editor), [(0, 0, 1), (0, 3, 1), (1, 1, 1)]);
    for place in editor.cursors() {
        assert_eq!(frets(&editor, place.position()).unwrap(), []);
    }
}

#[test]
fn the_cursors_move_together_and_keep_their_places() {
    let mut editor = at(&[spot(0, 0, 2), spot(0, 1, 3), spot(1, 3, 3)]);
    plain(&mut editor, ActionId::CursorRight);
    assert_eq!(sorted(&editor), [(0, 1, 2), (0, 2, 3), (2, 0, 3)]);
    plain(&mut editor, ActionId::CursorUpString);
    assert_eq!(sorted(&editor), [(0, 1, 1), (0, 2, 2), (2, 0, 2)]);
    // One is at the song's start: all stay.
    plain(&mut editor, ActionId::CursorLeft);
    plain(&mut editor, ActionId::CursorLeft);
    assert_eq!(sorted(&editor), [(0, 0, 1), (0, 1, 2), (1, 3, 2)]);
    // Two on the same place are one.
    plain(&mut editor, ActionId::CursorMeasureStart);
    assert_eq!(sorted(&editor), [(0, 0, 1), (0, 0, 2), (1, 0, 2)]);
}

#[test]
fn moving_on_past_the_end_adds_one_bar() {
    let mut editor = at(&[spot(0, 0, 1), spot(2, 3, 1), spot(2, 3, 2)]);
    plain(&mut editor, ActionId::CursorRight);
    assert_eq!(editor.song().measure_count(), 4);
    assert_eq!(sorted(&editor), [(0, 1, 1), (3, 0, 1), (3, 0, 2)]);
    editor.perform(Action::Digit(3), 0).unwrap();
    assert_eq!(
        frets(&editor, spot(3, 0, 1).position()).unwrap(),
        [(1, 3), (2, 3)]
    );
}

#[test]
fn lengths_change_once_for_a_beat() {
    let places = [spot(0, 0, 1), spot(0, 0, 3), spot(1, 2, 1)];
    let mut editor = at(&places);
    plain(&mut editor, ActionId::DurationShorter);
    let value = |place: Cursor| {
        let beat = editor.song().beat(place.position()).unwrap();
        beat.note_value().unwrap().value()
    };
    assert_eq!([value(places[0]), value(places[2])], [8, 8]);
    assert_eq!(value(spot(0, 1, 1)), 4);
}

#[test]
fn what_needs_one_place_says_so_or_goes_back_to_it() {
    let places = [spot(0, 0, 1), spot(1, 1, 3)];
    for id in [
        ActionId::Copy,
        ActionId::Cut,
        ActionId::Paste,
        ActionId::MoveToVoiceTwo,
    ] {
        let mut editor = at(&places);
        let before = editor.song().clone();
        assert!(editor.perform(Action::Plain(id), 0).is_err(), "{id}");
        assert!(differences(&before, editor.song()).is_empty(), "{id}");
        assert_eq!(editor.cursors().len(), 2, "{id}");
    }
    for id in [
        ActionId::SelectRight,
        ActionId::SelectAll,
        ActionId::CursorHome,
    ] {
        let mut editor = at(&places);
        plain(&mut editor, id);
        assert!(!editor.has_several_cursors(), "{id}");
    }
    // An edit from elsewhere that moves the beats: the others would be on something else.
    let mut editor = at(&places);
    let bar = MeasureIndex::new(0);
    editor
        .execute_command(Command::InsertMeasure { measure: bar })
        .unwrap();
    assert!(!editor.has_several_cursors());
    // One that does not, keeps them.
    let mut editor = at(&places);
    editor
        .execute_command(Command::SetTrackVolume {
            track: TrackIndex::new(0),
            volume: 90,
        })
        .unwrap();
    assert!(editor.has_several_cursors());
    // Step entry writes at one place.
    editor.set_step_entry(true);
    editor.toggle_cursor(spot(2, 0, 1));
    assert!(!editor.has_several_cursors());
}

#[test]
fn notes_move_to_another_string_with_their_cursors() {
    let string = |number| StringNumber::new(number).unwrap();
    // Neighbouring strings in one chord, and two notes that a tie joins: each moves once.
    let mut editor = at(&[spot(0, 0, 3), spot(0, 0, 4), spot(1, 0, 3), spot(1, 1, 3)]);
    let places = editor.cursors();
    let fill = Command::SetFret {
        at: spot(0, 0, 4).position(),
        string: string(4),
        fret: Fret::new(7).unwrap(),
    };
    let tie = Command::SetTie {
        at: spot(1, 1, 3).position(),
        string: string(3),
        tie: true,
    };
    editor.execute_command(fill).unwrap();
    editor.execute_command(tie).unwrap();
    let before = editor.song().clone();
    let notes: Vec<_> = places
        .iter()
        .map(|place| (place.position(), string(place.string)))
        .collect();
    for (step, moved) in [
        (StringStep::LOWER, 1_i8),
        (StringStep::HIGHER, -1),
        (StringStep::LOWER.on_same_fret(), 1),
        (StringStep::HIGHER.on_same_fret(), -1),
    ] {
        let command = Command::string_moves(editor.song(), &notes, step);
        editor.execute_command(command).unwrap();
        let mut wanted: Vec<_> = places
            .iter()
            .map(|place| {
                let string = place.string.checked_add_signed(moved).unwrap();
                (place.measure.get(), place.beat.get(), string)
            })
            .collect();
        wanted.sort_unstable();
        assert_eq!(sorted(&editor), wanted);
        for (measure, beat, string) in wanted {
            let there = frets(&editor, spot(measure, beat, 1).position()).unwrap();
            assert!(there.iter().any(|(own, _)| *own == string), "{there:?}");
        }
        editor.undo().unwrap();
        assert!(differences(&before, editor.song()).is_empty());
        assert_eq!(editor.cursors(), places);
    }
}

#[test]
fn up_and_down_go_on_until_every_cursor_is_at_the_edge() {
    let mut editor = at(&[spot(0, 0, 1), spot(0, 1, 3), spot(1, 0, 5)]);
    plain(&mut editor, ActionId::CursorUpString);
    assert_eq!(sorted(&editor), [(0, 0, 1), (0, 1, 2), (1, 0, 4)]);
    for _ in 0..5 {
        assert_eq!(plain(&mut editor, ActionId::CursorUpString), Outcome::Moved);
    }
    assert_eq!(sorted(&editor), [(0, 0, 1), (0, 1, 1), (1, 0, 1)]);
    for _ in 0..7 {
        plain(&mut editor, ActionId::CursorDownString);
    }
    assert_eq!(sorted(&editor), [(0, 0, 6), (0, 1, 6), (1, 0, 6)]);
    // Two in one beat meet and are one from then on.
    let mut editor = at(&[spot(0, 0, 1), spot(0, 0, 2), spot(0, 1, 2)]);
    plain(&mut editor, ActionId::CursorUpString);
    assert_eq!(sorted(&editor), [(0, 0, 1), (0, 1, 1)]);
}
