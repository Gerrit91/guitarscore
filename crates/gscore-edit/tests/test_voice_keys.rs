//! The voice keys: choosing a voice, moving a note to one, swapping and multivoice.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use gscore_edit::{Action, ActionId, BeatSpot, Outcome, Selection, TabEditor};
use gscore_model::testing::{self, TestNote};
use gscore_model::{BeatIndex, MeasureIndex, TrackIndex, VoiceIndex};

fn editor() -> TabEditor {
    let both = [TestNote::new(6, 3), TestNote::new(1, 5)];
    let high = [TestNote::new(1, 7)];
    let song = testing::song_with_notes(&[(4, &both), (4, &high), (4, &both), (4, &high)]).unwrap();
    TabEditor::new(song, TrackIndex::new(0))
}

fn go(editor: &mut TabEditor, beat: usize, string: u8) {
    let mut cursor = editor.cursor();
    cursor.beat = BeatIndex::new(beat);
    cursor.string = string;
    editor.set_cursor(cursor);
}

/// Strings and frets of a voice's beats.
fn voice(editor: &TabEditor, voice: usize) -> Vec<Vec<(u8, u16)>> {
    let track = editor.song().track(TrackIndex::new(0)).unwrap();
    let bar = track.measure(MeasureIndex::new(0)).unwrap();
    let Some(voice) = bar.voice(VoiceIndex::new(voice)) else {
        return Vec::new();
    };
    let notes = |beat: gscore_model::BeatView<'_>| {
        let notes = beat.notes();
        let notes = notes.map(|note| {
            let fret = note.fret().unwrap().get();
            (note.string().unwrap().get(), fret.into())
        });
        notes.collect()
    };
    voice.beats().map(notes).collect()
}

#[test]
fn one_note_after_the_other_goes_to_the_second_voice() {
    let mut editor = editor();
    let to_two = Action::Plain(ActionId::MoveToVoiceTwo);
    for beat in [0, 2] {
        go(&mut editor, beat, 6);
        assert_eq!(editor.perform(to_two, 0).unwrap(), Outcome::Edited);
        // The cursor stays in its voice, ready for the next note.
        let cursor = editor.cursor();
        assert_eq!((cursor.voice.get(), cursor.beat.get()), (0, beat));
    }
    assert_eq!(
        voice(&editor, 1),
        [vec![(6, 3)], vec![], vec![(6, 3)], vec![]]
    );
    // No note there any more: the edit says so and changes nothing.
    assert!(editor.perform(to_two, 0).is_err());
    let _ = editor.undo().unwrap();
    let _ = editor.undo().unwrap();
    assert!(voice(&editor, 1).is_empty());
    assert_eq!(voice(&editor, 0)[2].len(), 2);
}

#[test]
fn choosing_a_voice_keeps_the_time() {
    let mut editor = editor();
    go(&mut editor, 3, 1);
    let to_two = Action::Plain(ActionId::MoveToVoiceTwo);
    let _ = editor.perform(to_two, 0).unwrap();
    // Voice 2 is a half and a quarter rest and the note.
    let voice_two = Action::Plain(ActionId::VoiceTwo);
    assert_eq!(editor.perform(voice_two, 0).unwrap(), Outcome::Moved);
    let cursor = editor.cursor();
    assert_eq!((cursor.voice.get(), cursor.beat.get()), (1, 2));
    assert_eq!(editor.perform(voice_two, 0).unwrap(), Outcome::Nothing);
    let _ = editor
        .perform(Action::Plain(ActionId::VoiceOne), 0)
        .unwrap();
    assert_eq!(editor.cursor().beat.get(), 3);
}

#[test]
fn selected_beats_are_moved_and_stay_selected() {
    let mut editor = editor();
    let spot = |beat| BeatSpot {
        measure: MeasureIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    let selection = Selection::Beats {
        track: TrackIndex::new(0),
        staff: gscore_model::StaffIndex::new(0),
        voice: VoiceIndex::new(0),
        anchor: spot(2),
        focus: spot(3),
    };
    go(&mut editor, 3, 1);
    editor.set_selection(Some(selection));
    let action = Action::Plain(ActionId::MoveToVoiceThree);
    let _ = editor.perform(action, 0).unwrap();
    assert_eq!(voice(&editor, 2).last().unwrap(), &[(1, 7)]);
    // Both beats became one half rest.
    let Some(Selection::Beats { anchor, focus, .. }) = editor.selection() else {
        panic!("the selection is gone");
    };
    assert_eq!((anchor.beat.get(), focus.beat.get()), (2, 2));
}

#[test]
fn swap_and_multivoice_are_undone() {
    let mut editor = editor();
    let before = voice(&editor, 0);
    let swap = Action::Plain(ActionId::SwapWithVoiceTwo);
    let _ = editor.perform(swap, 0).unwrap();
    assert_eq!(voice(&editor, 1), before);
    let _ = editor.undo().unwrap();
    assert_eq!(voice(&editor, 0), before);
    let own = Action::Plain(ActionId::SwapWithVoiceOne);
    assert!(editor.perform(own, 0).is_err());
    let all = Action::Plain(ActionId::ToggleMultivoice);
    let _ = editor.perform(all, 0).unwrap();
    assert!(editor.song().multi_voice());
    let _ = editor.undo().unwrap();
    assert!(!editor.song().multi_voice());
}

#[test]
fn a_swap_of_two_empty_voices_names_the_bar() {
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
    let mut editor = TabEditor::new(song, gscore_model::TrackIndex::new(0));
    let swap = Action::Plain(ActionId::SwapWithVoiceThree);
    let refused = editor.perform(swap, 0).unwrap_err().to_string();
    assert_eq!(refused, "neither voice 1 nor voice 3 has notes in bar 1");
}
