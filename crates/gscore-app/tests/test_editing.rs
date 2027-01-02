//! Editing in the app, driven by key events as egui delivers them: the cursor, fret entry
//! (including characters that need Shift on some layouts), undo, saving, and the question
//! about unsaved changes.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::{GuitarScoreApp, MeasureSelection};
use gscore_model::{
    BeatIndex, BeatPosition, Fade, Finger, Hand, MeasureIndex, NoteView, Rasgueado, StringNumber,
    StrokeDirection, TrackIndex, VoiceIndex,
};

mod common;

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

/// A private copy of a test file, so saving does not touch `testdata/`.
fn scratch_copy(name: &str, test: &str) -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("gscore-app-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join(name);
    std::fs::copy(testdata(&format!("basic/{name}")), &file).unwrap();
    (dir, file)
}

/// Runs frames until background jobs are done.
fn settle(harness: &mut Harness<'static, GuitarScoreApp>) {
    let started = Instant::now();
    harness.step();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
}

fn app_with(file: &Path) -> Harness<'static, GuitarScoreApp> {
    let file = file.to_path_buf();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        // Scrolling to the cursor animates over a few frames.
        .with_max_steps(64)
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    settle(&mut harness);
    harness
}

/// What a keyboard sends for the key that types `text` with `modifiers` held: the key
/// press, then the text (none with Ctrl or Cmd held).
fn key_events(text: &str, modifiers: Modifiers) -> Vec<Event> {
    let key = Key::from_name(text).expect("a key for the character");
    let mut events = vec![Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }];
    if !modifiers.command && !modifiers.ctrl {
        events.push(Event::Text(text.to_owned()));
    }
    events
}

/// A typed character, as the layout produced it, with the modifiers held for it.
fn type_char(harness: &mut Harness<'static, GuitarScoreApp>, text: &str, modifiers: Modifiers) {
    for event in key_events(text, modifiers) {
        harness.event(event);
    }
    harness.run();
}

/// Types `text` and runs a single frame (no waiting for timed repaints).
fn type_one_frame(harness: &mut Harness<'static, GuitarScoreApp>, text: &str) {
    for event in key_events(text, Modifiers::NONE) {
        harness.event(event);
    }
    harness.step();
}

fn press(harness: &mut Harness<'static, GuitarScoreApp>, key: Key) {
    harness.key_press(key);
    harness.run();
}

/// The fret on `string` at the cursor.
fn fret_at_cursor(app: &GuitarScoreApp, string: u8) -> Option<u8> {
    let document = app.document()?;
    let beat = document
        .song()
        .beat(document.editor().cursor().position())?;
    beat.notes()
        .find(|n| n.string().ok() == StringNumber::new(string).ok())
        .and_then(|n| n.fret().ok())
        .map(|f| f.get())
}

/// Puts the cursor on `beat` of `measure`, on `string`.
fn put_cursor(
    harness: &mut Harness<'static, GuitarScoreApp>,
    measure: usize,
    beat: usize,
    string: u8,
) {
    let document = harness.state_mut().document_mut().unwrap();
    let cursor = document.editor().cursor();
    document.editor_mut().set_cursor(gscore_edit::Cursor {
        measure: MeasureIndex::new(measure),
        beat: BeatIndex::new(beat),
        string,
        ..cursor
    });
}

/// The notes on a beat as (string, fret), highest string first.
/// Selects beats `from` to `to` of `measure` in the first track's voice 1, as a drag in
/// the score would.
fn select_beats(
    harness: &mut Harness<'static, GuitarScoreApp>,
    measure: usize,
    from: usize,
    to: usize,
) {
    let spot = |beat: usize| gscore_edit::BeatSpot {
        measure: MeasureIndex::new(measure),
        beat: BeatIndex::new(beat),
    };
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Beats {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            voice: VoiceIndex::new(0),
            anchor: spot(from),
            focus: spot(to),
        }));
}

/// Drops the selection, as a click elsewhere in the score does.
fn deselect(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_selection(None);
}

fn notes_at(
    harness: &Harness<'static, GuitarScoreApp>,
    measure: usize,
    beat: usize,
) -> Vec<(u8, u8)> {
    let document = harness.state().document().unwrap();
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    document.song().beat(at).map_or_else(Vec::new, |beat| {
        beat.notes()
            .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
            .collect()
    })
}

#[test]
fn delete_takes_the_note_under_the_cursor_alone_or_the_whole_beat() {
    let mut harness = app_with(&testdata("basic/advanced_ornaments.gp"));
    // The first bar starts with a four-note chord.
    let chord = notes_at(&harness, 0, 0);
    assert_eq!(chord.len(), 4, "{chord:?}");
    // On one of the chord's strings, Delete takes that note and leaves the others.
    put_cursor(&mut harness, 0, 0, 3);
    press(&mut harness, Key::Delete);
    let after = notes_at(&harness, 0, 0);
    assert_eq!(after.len(), 3, "{after:?}");
    assert!(
        !after.iter().any(|(string, _)| *string == 3),
        "only string 3 went: {after:?}"
    );
    // Undo brings the note back (the model may list the notes in another order).
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    let mut restored = notes_at(&harness, 0, 0);
    restored.sort_unstable();
    let mut original = chord.clone();
    original.sort_unstable();
    assert_eq!(restored, original);
    // On a string the chord does not hold, there is no note to take: Delete removes the
    // whole beat (the chord).
    put_cursor(&mut harness, 0, 0, 6);
    press(&mut harness, Key::Delete);
    assert_ne!(notes_at(&harness, 0, 0), chord, "the chord went");
}

#[test]
fn keys_move_the_cursor_enter_frets_and_undo() {
    let (dir, file) = scratch_copy("note_lengths.gp", "keys");
    let mut harness = app_with(&file);
    // Measure 1 is one whole note, so Right goes on to measure 2.
    press(&mut harness, Key::ArrowRight);
    press(&mut harness, Key::ArrowDown);
    let cursor = harness.state().document().unwrap().editor().cursor();
    assert_eq!(
        (cursor.measure.get(), cursor.beat.get(), cursor.string),
        (1, 0, 2)
    );
    harness.get_by_label("Measure 2, beat 1, string 2");

    // AZERTY: the digit 7 needs Shift; the typed character is what counts.
    type_char(&mut harness, "7", Modifiers::SHIFT);
    assert_eq!(fret_at_cursor(harness.state(), 2), Some(7));
    assert!(harness.state().document().unwrap().is_dirty());
    harness.get_by_label("note_lengths.gp (changed)");

    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_ne!(fret_at_cursor(harness.state(), 2), Some(7));
    assert_eq!(harness.state().notice(), None);

    // Ctrl+Shift+Z redoes, as Ctrl+Y does.
    type_char(&mut harness, "7", Modifiers::SHIFT);
    assert_eq!(fret_at_cursor(harness.state(), 2), Some(7));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_ne!(fret_at_cursor(harness.state(), 2), Some(7));
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z);
    harness.run();
    assert_eq!(fret_at_cursor(harness.state(), 2), Some(7));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();

    // A character no key is bound to does nothing; neither does a space typed as text.
    type_char(&mut harness, "q", Modifiers::NONE);
    assert_eq!(harness.state().notice(), None);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn undoing_back_to_the_saved_state_makes_the_song_saved_again() {
    let (dir, file) = scratch_copy("steel_guitar_dadgad.gp", "undo_saved");
    let mut harness = app_with(&file);
    let dirty = |h: &Harness<'static, GuitarScoreApp>| h.state().document().unwrap().is_dirty();
    // Opened, an edit, undone: as opened.
    type_char(&mut harness, "5", Modifiers::NONE);
    assert!(dirty(&harness));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(!dirty(&harness), "undone back to the opened song");
    harness.get_by_label("steel_guitar_dadgad.gp");
    // Redone: changed again.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    harness.run();
    assert!(dirty(&harness), "redone");

    // Saved with that edit; another edit and its undo end at the saved state.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut harness);
    assert_eq!(harness.state().notice(), None);
    assert!(!dirty(&harness), "saved");
    press(&mut harness, Key::ArrowRight);
    type_char(&mut harness, "7", Modifiers::NONE);
    assert!(dirty(&harness));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(!dirty(&harness), "back at the saved state");
    // One more undo goes behind the save: that differs from the file.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(
        dirty(&harness),
        "the state before the save is not what is on disk"
    );
    // Closing now asks; redone to the saved state, it closes at once.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    harness.run();
    assert!(!dirty(&harness));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::W);
    harness.run();
    assert!(!harness.state().has_dialog(), "nothing to ask about");
    assert_eq!(harness.state().tab_count(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn plus_typed_with_or_without_shift_shortens_the_note() {
    let (dir, file) = scratch_copy("note_lengths.gp", "plus");
    let mut harness = app_with(&file);
    let value = |h: &Harness<'static, GuitarScoreApp>| {
        let document = h.state().document().unwrap();
        let beat = document
            .song()
            .beat(document.editor().cursor().position())
            .unwrap();
        beat.note_value().unwrap().value()
    };
    let before = value(&harness);
    // QWERTY: Shift+`=` types `+`; QWERTZ: the `+` key without Shift.
    type_char(&mut harness, "+", Modifiers::SHIFT);
    assert_eq!(value(&harness), before * 2);
    type_char(&mut harness, "+", Modifiers::NONE);
    assert_eq!(value(&harness), before * 4);
    type_char(&mut harness, "-", Modifiers::NONE);
    assert_eq!(value(&harness), before * 2);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ctrl_w_closes_the_active_tab_after_asking_about_changes() {
    let (dir, file) = scratch_copy("note_lengths.gp", "close_tab");
    let mut harness = app_with(&file);
    // A change: ctrl+w asks first, and Cancel keeps the tab open.
    type_char(&mut harness, "3", Modifiers::NONE);
    assert!(harness.state().document().unwrap().is_dirty());
    harness.key_press_modifiers(Modifiers::COMMAND, Key::W);
    harness.run();
    assert!(harness.state().has_dialog());
    assert_eq!(harness.state().tab_count(), 1);
    harness.get_by_label("Cancel").click();
    harness.run();
    assert_eq!(harness.state().tab_count(), 1);

    // Discarding the change closes the tab, leaving an empty workspace.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::W);
    harness.run();
    harness.get_by_label("Discard changes").click();
    harness.run();
    assert_eq!(harness.state().tab_count(), 0);
    assert!(harness.state().document().is_none());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn ctrl_s_saves_a_gp_file_in_place_with_a_backup() {
    let (dir, file) = scratch_copy("steel_guitar_dadgad.gp", "save");
    // The test file was not written by GuitarScore, so its first save keeps it.
    let original = std::fs::read(&file).unwrap();
    let mut harness = app_with(&file);
    type_char(&mut harness, "9", Modifiers::NONE);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut harness);
    let app = harness.state();
    assert_eq!(app.notice(), None);
    assert!(!app.document().unwrap().is_dirty());
    assert!(
        app.status()
            .unwrap()
            .starts_with("Saved steel_guitar_dadgad.gp")
    );
    let backup = dir.join("steel_guitar_dadgad.gp.bak");
    assert_eq!(std::fs::read(&backup).unwrap(), original);

    let saved = gscore_session::open(&file).unwrap().song;
    let beat = saved
        .beat(app.document().unwrap().editor().cursor().position())
        .unwrap();
    assert!(
        beat.notes()
            .any(|n| n.fret().ok().map(|f| f.get()) == Some(9))
    );

    // Now the file is GuitarScore's own: the next save makes no backup and leaves the
    // one of the other program's version alone.
    type_char(&mut harness, "7", Modifiers::NONE);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::S);
    settle(&mut harness);
    let status = harness.state().status().unwrap().to_owned();
    assert!(
        status.starts_with("Saved steel_guitar_dadgad.gp"),
        "{status}"
    );
    assert!(!status.contains(".bak"), "{status}");
    assert_eq!(std::fs::read(&backup).unwrap(), original);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_note_that_cannot_be_heard_does_not_interrupt_editing() {
    let (dir, file) = scratch_copy("note_lengths.gp", "silent");
    let mut harness = app_with(&file);
    // No output matches, so the first typed note cannot start it. Auditioning is a
    // convenience: the note is still entered, without a notice on every keystroke.
    harness
        .state_mut()
        .playback_mut()
        .choose_port(Some("no such port".to_owned()));
    type_char(&mut harness, "5", Modifiers::NONE);
    assert_eq!(harness.state().notice(), None);
    assert_eq!(fret_at_cursor(harness.state(), 1), Some(5));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn opening_another_file_opens_it_in_a_new_tab() {
    let (dir, file) = scratch_copy("note_lengths.gp", "tabs");
    let mut harness = app_with(&file);
    assert_eq!(harness.state().tab_count(), 1);
    type_char(&mut harness, "3", Modifiers::NONE);

    // Opening another file does not ask about unsaved changes: it opens in a new tab and
    // leaves the first one (with its unsaved edit) untouched.
    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .open(testdata("basic/steel_guitar_dadgad.gp"), &ctx);
    settle(&mut harness);
    assert!(!harness.state().has_dialog());
    assert_eq!(harness.state().tab_count(), 2);
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Steel Guitar DADGAD"
    );
    // The first tab still holds its unsaved change.
    assert!(harness.state().tab_document(0).unwrap().is_dirty());
    assert_eq!(
        harness.state().tab_document(0).unwrap().display_title(),
        "Note Lengths"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_edit_menu_undoes_and_shows_the_keys() {
    let (dir, file) = scratch_copy("note_lengths.gp", "menu");
    let mut harness = app_with(&file);
    type_char(&mut harness, "4", Modifiers::NONE);
    harness.get_by_label("Edit").click();
    harness.run();
    // The entry's label includes its keys from the keymap.
    harness.get_by_label_contains("Ctrl+Z");
    harness.get_by_label_contains("Undo Ctrl+Z").click();
    harness.run();
    assert_ne!(fret_at_cursor(harness.state(), 1), Some(4));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn shift_arrows_select_beats_and_end_a_grid_selection() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    // A measure selected in the grid first.
    harness
        .state_mut()
        .set_selection(Some(MeasureSelection::new(0)));
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Measures {
            anchor: MeasureIndex::new(0),
            focus: MeasureIndex::new(0),
            track: None,
        }));
    harness.run();

    for _ in 0..2 {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
        harness.run();
    }
    let selection = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document
            .editor()
            .selection()
            .map(|s| s.positions(document.song()).len())
    };
    assert_eq!(
        selection(&harness),
        Some(3),
        "the cursor's beat and two more"
    );
    assert!(
        harness.state().selection().is_none(),
        "the grid no longer shows a measure selection"
    );

    // A plain arrow ends the selection.
    press(&mut harness, Key::ArrowLeft);
    assert_eq!(selection(&harness), None);
}

#[test]
fn ctrl_a_selects_every_bar_in_the_score_and_the_grid() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    put_cursor(&mut harness, 1, 0, 1);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness.run();
    let measures = harness.state().document().unwrap().song().measure_count();
    let selection = harness.state().selection().expect("the grid shows it");
    assert_eq!((selection.start(), selection.end()), (0, measures - 1));
    assert_eq!(selection.track, None, "every track");
    assert!(matches!(
        harness.state().document().unwrap().editor().selection(),
        Some(gscore_edit::Selection::Measures { track: None, .. })
    ));
}

#[test]
fn shift_up_and_down_extend_the_selection_over_the_lines() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let rules = gscore_edit::parse_line("set_line_rules for=track1 bars=2");
    editor.execute_command(rules.unwrap().unwrap()).unwrap();
    harness.run();
    put_cursor(&mut harness, 0, 1, 1);
    harness.run();
    let layout = harness
        .state()
        .document()
        .unwrap()
        .shown_layout()
        .expect("the page was drawn");
    let places = layout.places_of(TrackIndex::new(0)).unwrap();
    assert!(places.systems.len() > 2, "the song needs a few lines");
    let system_of = |measure: MeasureIndex| places.measure(measure).unwrap().system;
    let focus = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        match document.editor().selection() {
            Some(gscore_edit::Selection::Beats { anchor, focus, .. }) => Some((anchor, focus)),
            _ => None,
        }
    };

    // The first press selects the cursor's whole beat and stays on its line.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    harness.run();
    let (anchor, beat) = focus(&harness).expect("a beat selection");
    assert_eq!(anchor, beat);
    assert_eq!(system_of(beat.measure), 0);
    // Down: from the first line onto the second, then the third; the anchor stays.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    harness.run();
    let (anchor, first) = focus(&harness).expect("a beat selection");
    assert_eq!(anchor.measure, MeasureIndex::new(0));
    assert_eq!(system_of(first.measure), 1, "{first:?}");
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowDown);
    harness.run();
    let (_, second) = focus(&harness).unwrap();
    assert_eq!(system_of(second.measure), 2, "{second:?}");
    // The cursor goes along, as with Shift+Right.
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .measure,
        second.measure
    );
    // The selection holds every beat in between, over the line breaks.
    let count = {
        let document = harness.state().document().unwrap();
        document
            .editor()
            .selection()
            .unwrap()
            .positions(document.song())
            .len()
    };
    assert!(count > 2, "{count} beats");

    // Up again, line by line, back to where it started.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run();
    assert_eq!(focus(&harness).unwrap().1, first);
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run();
    let (_, back) = focus(&harness).unwrap();
    assert_eq!(system_of(back.measure), 0);
    // Above the first line: on to the start of the track.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run();
    // That is a barline: the first bar, its only beat selected, is selected as one.
    let selection = harness.state().document().unwrap().editor().selection();
    let first = MeasureIndex::new(0);
    assert_eq!(
        selection,
        Some(gscore_edit::Selection::Measures {
            anchor: first,
            focus: first,
            track: Some(TrackIndex::new(0)),
        })
    );
}

#[test]
fn palette_keys_work_like_the_tiles() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    let note = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        let beat = document.song().beat(at).unwrap();
        let string = document.editor().cursor().string;
        let mut notes = beat.notes();
        let palm = notes.any(|n| n.is_palm_muted() && n.string().unwrap().get() == string);
        (palm, beat.note_value().unwrap().value())
    };
    assert!(!note(&harness).0);
    // "p" is palm mute, as the tile's tooltip says; pressing it again takes it off.
    type_char(&mut harness, "p", Modifiers::NONE);
    assert!(note(&harness).0);
    type_char(&mut harness, "p", Modifiers::NONE);
    assert!(!note(&harness).0);
    // Ctrl+4 is the eighth note.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Num4);
    harness.run();
    assert_eq!(note(&harness).1, 8);
}

#[test]
fn a_second_click_on_a_technique_removes_it_even_off_the_cursor_string() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    // A note on string 1; then the cursor moves to string 2, where the beat has no note.
    type_char(&mut harness, "5", Modifiers::NONE);
    press(&mut harness, Key::ArrowDown);
    let palm_muted = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        document
            .song()
            .beat(at)
            .unwrap()
            .notes()
            .next()
            .is_some_and(|n| n.is_palm_muted())
    };
    harness.get_by_label("Palm mute").click_accesskit();
    harness.run();
    assert!(palm_muted(&harness), "the first click applies it");
    harness.get_by_label("Palm mute").click_accesskit();
    harness.run();
    assert!(!palm_muted(&harness), "the second click removes it");
}

#[test]
fn the_advanced_effect_tiles_edit_the_note_and_beat() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).scroll_to_me();
        harness.run();
        harness.get_by_label(label).click_accesskit();
        harness.run();
    };
    let arpeggio = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        document.song().beat(at).unwrap().arpeggio()
    };
    let beat_flag = |harness: &Harness<'static, GuitarScoreApp>,
                     test: fn(&gscore_model::BeatView<'_>) -> bool| {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        test(&document.song().beat(at).unwrap())
    };
    let fade = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        document.song().beat(at).unwrap().fade()
    };
    let note_flag = |harness: &Harness<'static, GuitarScoreApp>,
                     test: fn(&NoteView<'_>) -> bool| {
        let document = harness.state().document().unwrap();
        let cursor = document.editor().cursor();
        let beat = document.song().beat(cursor.position()).unwrap();
        beat.notes()
            .find(|note| note.string().unwrap().get() == cursor.string)
            .is_some_and(|note| test(&note))
    };

    click(&mut harness, "Arpeggio down");
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(arpeggio(&harness), Some(StrokeDirection::Down));
    click(&mut harness, "Arpeggio down");
    harness.get_by_label("Remove").click();
    harness.run();
    assert_eq!(arpeggio(&harness), None, "Remove clears it");
    click(&mut harness, "Dead slapped");
    assert!(beat_flag(&harness, |beat| beat.is_dead_slapped()));
    let rasgueado = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        document.song().beat(at).unwrap().rasgueado()
    };
    click(&mut harness, "Rasgueado…");
    harness.get_by_label("amii").click();
    harness.run();
    assert_eq!(rasgueado(&harness), None, "nothing changes until OK");
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(rasgueado(&harness), Some(Rasgueado::Amii));
    // Listen changes nothing.
    let depth = harness.state().document().unwrap().editor().undo_depth();
    click(&mut harness, "Rasgueado…");
    harness.get_by_label("ii").click();
    harness.run();
    harness.get_by_label("Listen").click();
    harness.run();
    assert_eq!(rasgueado(&harness), Some(Rasgueado::Amii));
    let now = harness.state().document().unwrap().editor().undo_depth();
    assert_eq!(now, depth, "listening changes nothing");
    harness.get_by_label("Cancel").click();
    harness.run();
    click(&mut harness, "Rasgueado…");
    harness.get_by_label("Remove").click();
    harness.run();
    assert_eq!(rasgueado(&harness), None, "Remove clears it");
    use gscore_model::Wah;
    click(&mut harness, "Wah open");
    assert!(beat_flag(&harness, |beat| beat.wah() == Some(Wah::Open)));
    click(&mut harness, "Wah closed");
    assert!(beat_flag(&harness, |beat| beat.wah() == Some(Wah::Closed)));
    click(&mut harness, "Wah closed");
    assert!(beat_flag(&harness, |beat| beat.wah().is_none()));
    use gscore_model::{Barre, BeamJoin, Golpe, Ornament};
    click(&mut harness, "Golpe with a finger");
    assert!(beat_flag(&harness, |b| b.golpe() == Some(Golpe::Finger)));
    click(&mut harness, "Golpe with the thumb");
    assert!(beat_flag(&harness, |b| b.golpe() == Some(Golpe::Thumb)));
    click(&mut harness, "Golpe with the thumb");
    assert!(beat_flag(&harness, |b| b.golpe().is_none()));
    // The barre window starts at the beat's lowest fret.
    click(&mut harness, "Barre…");
    harness.get_by_label("Half barre").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert!(beat_flag(&harness, |b| {
        b.barre().is_some_and(|barre: Barre| barre.half)
    }));
    click(&mut harness, "Barre…");
    harness.get_by_label("Remove").click();
    harness.run();
    assert!(beat_flag(&harness, |b| b.barre().is_none()));
    click(&mut harness, "Stem up");
    assert!(beat_flag(&harness, |b| b.user_stem_up() == Some(true)));
    click(&mut harness, "Stem down");
    assert!(beat_flag(&harness, |b| b.user_stem_up() == Some(false)));
    click(&mut harness, "Stem down");
    assert!(beat_flag(&harness, |b| b.user_stem_up().is_none()));
    click(&mut harness, "Break beam");
    assert!(beat_flag(&harness, |b| b.beam_join() == BeamJoin::Split));
    click(&mut harness, "Join beam");
    assert!(beat_flag(&harness, |b| b.beam_join() == BeamJoin::Join));
    click(&mut harness, "Join beam");
    assert!(beat_flag(&harness, |b| b.beam_join() == BeamJoin::Auto));
    click(&mut harness, "Slash");
    assert!(beat_flag(&harness, |b| b.is_slashed()));
    click(&mut harness, "Slash");
    click(&mut harness, "Timer");
    assert!(beat_flag(&harness, |b| b.has_timer()));
    click(&mut harness, "Timer");
    assert!(beat_flag(&harness, |b| !b.has_timer()));
    let pedals = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let track = document.editor().cursor().track;
        document.song().pedal_spans(track).len()
    };
    click(&mut harness, "Sustain pedal");
    assert_eq!(pedals(&harness), 1);
    click(&mut harness, "Sustain pedal");
    assert_eq!(pedals(&harness), 0);
    // The first pitch the note can be written with another way, and back.
    let written = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let (song, cursor) = (document.song(), document.editor().cursor());
        let track = song.track(cursor.track).unwrap();
        let beat = song.beat(cursor.position()).unwrap();
        let mut notes = beat.notes();
        let note = notes.find(|note| note.string().unwrap().get() == cursor.string);
        track.spelling(&note.unwrap(), 0).unwrap()
    };
    let before = written(&harness);
    click(&mut harness, "Change accidental");
    assert_ne!(written(&harness).accidental, before.accidental);
    assert!(written(&harness).chosen);
    click(&mut harness, "Turn");
    assert!(note_flag(&harness, |n| n.ornament() == Some(Ornament::Turn)));
    click(&mut harness, "Upper mordent");
    assert!(note_flag(&harness, |n| {
        n.ornament() == Some(Ornament::UpperMordent)
    }));
    click(&mut harness, "Upper mordent");
    assert!(note_flag(&harness, |n| n.ornament().is_none()));
    click(&mut harness, "Left-hand tap");
    assert!(note_flag(&harness, |note| note.is_left_hand_tapped()));
    click(&mut harness, "String number");
    assert!(note_flag(&harness, |note| note.shows_string_number()));
    click(&mut harness, "Fade out");
    assert_eq!(fade(&harness), Some(Fade::Out));
    click(&mut harness, "Volume swell");
    assert_eq!(fade(&harness), Some(Fade::Swell));
    // The trill and tremolo tiles open their dialogs, like the bend and grace tiles.
    click(&mut harness, "Trill");
    click(&mut harness, "OK");
    assert!(note_flag(&harness, |note| note.trill().is_some()));
    click(&mut harness, "Tremolo picking");
    click(&mut harness, "OK");
    assert!(note_flag(&harness, |note| note.tremolo_speed().is_some()));
}

#[test]
fn the_tie_beat_text_and_fingering_tiles_work() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    press(&mut harness, Key::ArrowRight);
    type_char(&mut harness, "5", Modifiers::NONE);
    harness.run();

    let note_kind = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let cursor = document.editor().cursor();
        let beat = document.song().beat(cursor.position()).unwrap();
        beat.notes()
            .find(|note| note.string().unwrap().get() == cursor.string)
            .map(|note| note.kind())
            .unwrap()
    };
    harness.get_by_label("Tie beat").scroll_to_me();
    harness.run();
    harness.get_by_label("Tie beat").click_accesskit();
    harness.run();
    assert_eq!(note_kind(&harness), gscore_model::NoteKind::Tie);

    // The fingering tile opens a dialog; choosing a finger and OK sets it.
    let finger = |harness: &Harness<'static, GuitarScoreApp>, hand: Hand| {
        let document = harness.state().document().unwrap();
        let cursor = document.editor().cursor();
        let beat = document.song().beat(cursor.position()).unwrap();
        beat.notes()
            .find(|note| note.string().unwrap().get() == cursor.string)
            .and_then(|note| note.finger(hand))
    };
    harness.get_by_label("Left-hand fingering…").scroll_to_me();
    harness.run();
    harness
        .get_by_label("Left-hand fingering…")
        .click_accesskit();
    harness.run();
    // A click sets the finger at once; the window stays open, following the cursor.
    harness.get_by_label("Little").click_accesskit();
    harness.run();
    assert_eq!(finger(&harness, Hand::Left), Some(Finger::Little));
    // Keys: the arrows move to the previous note, a digit fingers it (not a fret).
    press(&mut harness, Key::ArrowLeft);
    assert_eq!(finger(&harness, Hand::Left), None);
    type_char(&mut harness, "2", Modifiers::NONE);
    harness.run();
    assert_eq!(finger(&harness, Hand::Left), Some(Finger::Middle));
    assert_eq!(
        fret_at_cursor(harness.state(), 1),
        Some(5),
        "the fret stays"
    );
    // The window shows the cursor note's finger.
    use egui_kittest::kittest::NodeT as _;
    assert!(
        harness.get_by_label("Middle").accesskit_node().toggled()
            == Some(egui::accesskit::Toggled::True)
    );
    press(&mut harness, Key::ArrowRight);
    assert!(
        harness.get_by_label("Little").accesskit_node().toggled()
            == Some(egui::accesskit::Toggled::True)
    );
    // Backspace takes the finger off; Escape closes the window.
    press(&mut harness, Key::Backspace);
    assert_eq!(finger(&harness, Hand::Left), None);
    press(&mut harness, Key::Escape);
    assert!(
        harness
            .query_by_label("Close Left-hand fingering")
            .is_none()
    );

    // The beat text tile opens its dialog; Cancel leaves the beat unchanged.
    harness.get_by_label("Beat text…").scroll_to_me();
    harness.run();
    harness.get_by_label("Beat text…").click_accesskit();
    harness.run();
    harness.get_by_label("Beat text");
    harness.get_by_label("Cancel").click_accesskit();
    harness.run();
    assert!(
        harness.query_by_label("Beat text").is_none(),
        "the dialog closed"
    );
}

#[test]
fn the_lyrics_and_chord_diagram_dialogs_create_them() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    harness.run();

    // Lyrics: the first line, starting at the cursor's bar.
    harness.get_by_label("Lyrics…").scroll_to_me();
    harness.run();
    harness.get_by_label("Lyrics…").click_accesskit();
    harness.run();
    harness.get_by_label("Lyric text").click();
    harness.run();
    harness.get_by_label("Lyric text").type_text("one two");
    harness.run();
    harness.get_by_label("Apply").click_accesskit();
    harness.run();
    let song = harness.state().document().unwrap().song();
    let lines = song.lyric_lines(song.lyric_track());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert_eq!(lines[0].text, "one two");
    assert_eq!(
        song.lyric_syllables(TrackIndex::new(0))
            .iter()
            .map(|syllable| syllable.text.as_str())
            .collect::<Vec<_>>(),
        ["one", "two"]
    );

    // Chord diagram: it starts from the beat's notes (fret 5 on the highest string), and
    // a click on the drawn grid adds a finger (its middle: the fourth string, fret 3).
    harness.get_by_label("Chord diagram…").scroll_to_me();
    harness.run();
    harness.get_by_label("Chord diagram…").click_accesskit();
    harness.run();
    harness.get_by_label("Chord diagram grid").click();
    harness.run();
    harness.get_by_label("Apply").click_accesskit();
    harness.run();
    let document = harness.state().document().unwrap();
    let cursor = document.editor().cursor();
    let chord = document
        .song()
        .beat(cursor.position())
        .and_then(|beat| beat.chord_diagram())
        .expect("the beat has a chord diagram");
    assert_eq!(chord.name, "Chord");
    assert_eq!(chord.frets.len(), 6, "the track's six strings");
    assert!(chord.frets.contains(&(5, 5)), "{:?}", chord.frets);
    assert!(chord.frets.contains(&(3, 3)), "{:?}", chord.frets);
}

#[test]
fn lyrics_show_in_the_score_while_typed_and_cancel_takes_them_back() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let syllables = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.lyric_syllables(TrackIndex::new(0))
            .iter()
            .map(|syllable| syllable.text.clone())
            .collect::<Vec<_>>()
    };
    let depth = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().undo_depth()
    };
    let before = depth(&harness);
    // Shift+L opens the dialog.
    type_char(&mut harness, "L", Modifiers::SHIFT);
    harness.get_by_label("Lyric text").click();
    harness.run();
    harness.get_by_label("Lyric text").type_text("one two");
    harness.run();
    // In the score before Apply, as one undo step.
    assert_eq!(syllables(&harness), ["one", "two"]);
    assert_eq!(depth(&harness), before + 1);
    harness.get_by_label("Lyric text").type_text(" three");
    harness.run();
    assert_eq!(syllables(&harness), ["one", "two", "three"]);
    assert_eq!(depth(&harness), before + 1);
    // Cancel takes it all back.
    harness.get_by_label("Cancel").click_accesskit();
    harness.run();
    assert!(syllables(&harness).is_empty());
    assert_eq!(depth(&harness), before);

    // Apply keeps it, in one step; a new dialog starts a new step.
    type_char(&mut harness, "L", Modifiers::SHIFT);
    harness.get_by_label("Lyric text").click();
    harness.run();
    harness.get_by_label("Lyric text").type_text("la");
    harness.run();
    harness.get_by_label("Apply").click_accesskit();
    harness.run();
    assert_eq!(syllables(&harness), ["la"]);
    assert_eq!(depth(&harness), before + 1);
}

/// A piano's fingers are 1 to 5.
#[test]
fn a_pianos_fingers_are_typed_as_1_to_5() {
    let _gpu = common::lock_gpu();
    let song = gscore_model::testing::song_with_two_staves().unwrap();
    let folder = std::env::temp_dir().join(format!("gscore-piano-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("piano.gp");
    let bytes = gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap();
    std::fs::write(&file, bytes).unwrap();
    let mut harness = app_with(&file);
    std::fs::remove_dir_all(&folder).unwrap();
    harness.get_by_label("Right-hand fingering…").scroll_to_me();
    harness.run();
    harness
        .get_by_label("Right-hand fingering…")
        .click_accesskit();
    harness.run();
    let finger = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let beat = document.song().beat(document.editor().cursor().position());
        let note = beat.unwrap().notes().next().unwrap();
        note.finger(Hand::Right)
    };
    type_char(&mut harness, "5", Modifiers::NONE);
    harness.run();
    assert_eq!(finger(&harness), Some(Finger::Little));
    type_char(&mut harness, "1", Modifiers::NONE);
    harness.run();
    assert_eq!(finger(&harness), Some(Finger::Thumb));
    harness.snapshot("finger_window_piano");
}

/// The page layout says where the lyrics are; the lyrics window says when they are hidden.
#[test]
fn the_lyrics_window_says_that_the_page_layout_hides_them() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "L", Modifiers::SHIFT);
    let hint = "The page layout hides the lyrics";
    assert!(harness.query_by_label_contains(hint).is_none());
    let mut setup = harness.state().document().unwrap().song().page_setup();
    setup.lyrics = gscore_model::LyricPlace::Hidden;
    let command = gscore_edit::Command::SetPageSetup { setup };
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(command)
        .unwrap();
    harness.run();
    assert!(harness.query_by_label_contains(hint).is_some());
}

#[test]
fn the_lyrics_dialog_writes_to_the_cursor_track() {
    let mut harness = app_with(&testdata("basic/multi_staff.gp"));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::ArrowDown);
    harness.run();
    let track = harness.state().document().unwrap().editor().cursor().track;
    assert_eq!(track, TrackIndex::new(1));
    type_char(&mut harness, "L", Modifiers::SHIFT);
    harness.get_by_label("Close Lyrics \u{00b7} Rhythm Guitar");
    harness.get_by_label("Lyric text").click();
    harness.run();
    harness.get_by_label("Lyric text").type_text("second track");
    harness.run();
    harness.get_by_label("Apply").click_accesskit();
    harness.run();
    let song = harness.state().document().unwrap().song();
    assert!(song.lyric_lines(TrackIndex::new(0)).is_empty());
    assert_eq!(
        song.lyric_lines(TrackIndex::new(1))
            .first()
            .map(|line| line.text.as_str()),
        Some("second track")
    );
}

#[test]
fn the_player_tells_whether_the_bar_is_full() {
    // A window wide enough for the whole readout (a narrow one shows the time only, so the
    // toolbar leaves the room to its own buttons).
    let file = testdata("basic/note_lengths.gp");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .with_max_steps(64)
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    settle(&mut harness);
    harness.run();
    harness.get_by_label("Bar full: 4 of 4 beats");
    // One more beat makes the bar too long.
    press(&mut harness, Key::Insert);
    harness.run();
    assert!(
        harness.query_by_label_contains("Bar too long:").is_some(),
        "the overfull bar is reported"
    );
}

/// The sounding pitch of the note on `string` at the cursor.
fn pitch_at_cursor(app: &GuitarScoreApp, string: u8) -> Option<u8> {
    let document = app.document()?;
    let cursor = document.editor().cursor();
    let track = document.song().track(cursor.track)?;
    let note = track
        .measure(cursor.measure)?
        .voice(cursor.voice)?
        .beat(cursor.beat)?
        .notes()
        .find(|note| note.string().ok() == StringNumber::new(string).ok())?;
    track.sounding_pitch(&note).ok().map(|pitch| pitch.get())
}

fn step_until(
    harness: &mut Harness<'static, GuitarScoreApp>,
    timeout: Duration,
    done: impl Fn(&GuitarScoreApp) -> bool,
) -> bool {
    let started = Instant::now();
    while !done(harness.state()) {
        if started.elapsed() > timeout {
            return false;
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

#[test]
fn an_entered_fret_is_heard_and_undo_is_not() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = std::env::temp_dir().join(format!("gscore-audition-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let font = dir.join("sine.sf2");
    std::fs::write(&font, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    harness.state_mut().playback_mut().use_soundfont(font);

    // The first fret starts the synthesizer; it is heard once the SoundFont is loaded. One
    // frame only: the loading's progress bar repaints until it is done, which under load
    // takes longer than `run` waits; `step_until` waits for it instead.
    type_one_frame(&mut harness, "5");
    let ready = step_until(&mut harness, Duration::from_secs(10), |app| {
        !app.playback().is_loading() || app.playback().error().is_some()
    });
    assert!(ready, "the synthesizer neither loaded nor failed");
    if let Some(error) = harness.state().playback().error() {
        eprintln!("skipped: no usable audio device ({error})");
        std::fs::remove_dir_all(dir).ok();
        return;
    }
    assert_eq!(harness.state().notice(), None);

    // A fret on another string sounds at that note's pitch, then stops.
    press(&mut harness, Key::ArrowDown);
    type_char(&mut harness, "7", Modifiers::NONE);
    let string = harness.state().document().unwrap().editor().cursor().string;
    let expected = pitch_at_cursor(harness.state(), string);
    assert!(expected.is_some());
    assert_eq!(harness.state().playback().auditioning(), expected);
    // On the modelled strings it is played as the song plays it (its string, its tone's
    // strike and the chain the track has now), with the beat's other note: the 5 typed
    // first on the string above sounds with it, and the rest of the chord it now is.
    let excerpt = harness.state().playback().preview_sequence().cloned();
    let excerpt = excerpt.expect("the note plays through the strings");
    assert!(matches!(
        excerpt.performance.tracks[0].engine,
        gscore_play::TrackEngine::Modelled(_)
    ));
    let mut keys: Vec<u8> = excerpt
        .performance
        .notes
        .iter()
        .map(|note| note.key)
        .collect();
    keys.sort_unstable();
    // Every note of the beat: the two typed and whatever it held already.
    let mut chord: Vec<u8> = (1..=6)
        .filter_map(|string| pitch_at_cursor(harness.state(), string))
        .collect();
    chord.sort_unstable();
    let above = pitch_at_cursor(harness.state(), string.saturating_sub(1));
    assert!(above.is_some_and(|key| chord.contains(&key)) && chord.len() >= 2);
    assert_eq!(keys, chord);
    let ended = step_until(&mut harness, Duration::from_secs(2), |app| {
        app.playback().auditioning().is_none()
    });
    assert!(ended, "the entered note kept sounding");

    // A 1 may still become 12: it is held back, and only the whole fret is heard (one
    // frame per key: `run` would wait out the digit window).
    press(&mut harness, Key::ArrowRight);
    type_one_frame(&mut harness, "1");
    assert_eq!(harness.state().playback().auditioning(), None);
    type_one_frame(&mut harness, "2");
    assert_eq!(fret_at_cursor(harness.state(), string), Some(12));
    assert_eq!(
        harness.state().playback().auditioning(),
        pitch_at_cursor(harness.state(), string)
    );
    step_until(&mut harness, Duration::from_secs(2), |app| {
        app.playback().auditioning().is_none()
    });
    // A 1 left alone is heard once its digit window has ended.
    press(&mut harness, Key::ArrowRight);
    type_one_frame(&mut harness, "1");
    assert_eq!(harness.state().playback().auditioning(), None);
    let heard = step_until(&mut harness, Duration::from_secs(3), |app| {
        app.playback().auditioning().is_some()
    });
    assert!(heard, "the held-back fret was never heard");
    assert_eq!(
        harness.state().playback().auditioning(),
        pitch_at_cursor(harness.state(), string)
    );
    step_until(&mut harness, Duration::from_secs(2), |app| {
        app.playback().auditioning().is_none()
    });

    // Undoing the fret is silent.
    type_char(&mut harness, "z", Modifiers::COMMAND);
    harness.run();
    assert_eq!(harness.state().playback().auditioning(), None);

    // With the setting off, nothing sounds.
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Editor").click();
    harness.run();
    harness
        .get_by_label("Play notes as they are entered")
        .click();
    harness.run();
    harness.get_by_label("Close Settings").click();
    harness.run();
    type_char(&mut harness, "3", Modifiers::NONE);
    assert_eq!(harness.state().playback().auditioning(), None);
    assert_eq!(fret_at_cursor(harness.state(), string), Some(3));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn an_effect_chosen_in_the_palette_plays_its_beat_and_play_still_plays_the_song() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = std::env::temp_dir().join(format!("gscore-preview-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let font = dir.join("sine.sf2");
    std::fs::write(&font, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    harness.state_mut().playback_mut().use_soundfont(font);
    // One frame: the loading's progress bar repaints until it is done (see above).
    type_one_frame(&mut harness, "5");
    let ready = step_until(&mut harness, Duration::from_secs(10), |app| {
        !app.playback().is_loading() || app.playback().error().is_some()
    });
    assert!(ready, "the synthesizer neither loaded nor failed");
    if let Some(error) = harness.state().playback().error() {
        eprintln!("skipped: no usable audio device ({error})");
        std::fs::remove_dir_all(dir).ok();
        return;
    }

    // The vibrato tile sets the effect and plays the beat with it; the song stays stopped.
    harness.get_by_label("Vibrato").scroll_to_me();
    harness.run();
    harness.get_by_label("Vibrato").click();
    harness.run();
    assert!(harness.state().playback().previewing());
    let excerpt = harness
        .state()
        .playback()
        .preview_sequence()
        .unwrap()
        .clone();
    for event in &excerpt.events {
        if matches!(
            event.event,
            gscore_play::MidiEvent::PitchBend { .. } | gscore_play::MidiEvent::NoteOn { .. }
        ) {
            eprintln!("excerpt {} {:?}", event.tick, event.event);
        }
    }
    let shaking = excerpt.events.iter().any(|event| {
        matches!(event.event, gscore_play::MidiEvent::PitchBend { value, .. } if value > 8192 + 200)
    });
    assert!(shaking, "the excerpt has no vibrato: {:?}", excerpt.events);
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Stopped
    );
    assert_eq!(harness.state().notice(), None);

    // Listen in the bend editor plays the drawn bend without applying it.
    let depth = harness.state().document().unwrap().editor().undo_depth();
    harness.get_by_label("Bend").click();
    harness.run();
    harness.get_by_label("Listen").click();
    harness.run();
    let excerpt = harness
        .state()
        .playback()
        .preview_sequence()
        .unwrap()
        .clone();
    let bent = excerpt.events.iter().any(|event| {
        matches!(event.event, gscore_play::MidiEvent::PitchBend { value, .. } if value > 8192 + 2000)
    });
    assert!(bent, "the excerpt bends");
    assert_eq!(
        harness.state().document().unwrap().editor().undo_depth(),
        depth,
        "listening changes nothing"
    );
    harness.get_by_label("Cancel").click();
    harness.run();

    // Play ends the excerpt and plays the song.
    harness.get_by_label("Play").click();
    harness.step();
    assert!(!harness.state().playback().previewing());
    let playing = step_until(&mut harness, Duration::from_secs(5), |app| {
        app.playback().state() == gscore_play::PlayState::Playing
    });
    assert!(playing, "the song did not start after the excerpt");
    // A paused song gives way to a heard beat.
    harness.step();
    harness.get_by_label("Pause").click();
    harness.step();
    harness.get_by_label("Vibrato").click();
    harness.run();
    assert!(
        harness.state().playback().previewing(),
        "heard while paused"
    );
    harness.get_by_label("Stop").click();
    harness.step();
    assert!(!harness.state().playback().previewing());

    // The dynamic the beat already has (mezzo-forte, the default) changes nothing but is
    // still heard.
    let depth = harness.state().document().unwrap().editor().undo_depth();
    harness.get_by_label("mf (mezzo-forte)").scroll_to_me();
    harness.run();
    harness.get_by_label("mf (mezzo-forte)").click();
    harness.run();
    assert!(harness.state().playback().previewing());
    assert_eq!(
        harness.state().document().unwrap().editor().undo_depth(),
        depth
    );
    harness.get_by_label("Stop").click();
    harness.step();

    // Undo is quiet.
    type_char(&mut harness, "z", Modifiers::COMMAND);
    harness.run();
    assert!(!harness.state().playback().previewing());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_rest_tile_enters_a_rest_of_the_chosen_length_in_an_empty_bar() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    harness.get_by_label("New song").click();
    settle(&mut harness);
    let at = |measure: usize| BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    let rest = |harness: &Harness<'static, GuitarScoreApp>, measure: usize| {
        let song = harness.state().document().unwrap().song();
        let beat = song.beat(at(measure)).unwrap();
        (beat.kind(), beat.duration().unwrap())
    };
    // Choose an eighth, then add a bar: it starts with a whole rest.
    harness.get_by_label("1/8").click();
    harness.run();
    harness.get_by_label("Bar").click();
    harness.run();
    harness.get_by_label("Insert bar after").click_accesskit();
    harness.run();
    let document = harness.state_mut().document_mut().unwrap();
    let mut cursor = document.editor().cursor();
    cursor.measure = MeasureIndex::new(1);
    cursor.beat = BeatIndex::new(0);
    document.editor_mut().set_cursor(cursor);
    harness.run();
    let whole = gscore_model::Duration::new(1, 1).unwrap();
    assert_eq!(rest(&harness, 1), (gscore_model::BeatKind::Rest, whole));
    // The rest tile makes it a rest of the chosen length.
    harness.get_by_label("Rest").click();
    harness.run();
    let eighth = gscore_model::Duration::new(1, 8).unwrap();
    assert_eq!(rest(&harness, 1), (gscore_model::BeatKind::Rest, eighth));
}

#[test]
fn the_rest_tile_respects_a_beat_selection_and_keeps_the_bar_length() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let cursor = harness.state().document().unwrap().editor().cursor();
    let measure = {
        let song = harness.state().document().unwrap().song();
        (0..song.measure_count())
            .find(|index| {
                song.staff(cursor.track, cursor.staff)
                    .and_then(|staff| staff.measure(MeasureIndex::new(*index)))
                    .and_then(|measure| measure.voice(cursor.voice))
                    .is_some_and(|voice| voice.beats().len() >= 2)
            })
            .expect("a bar with two beats")
    };
    let measure = MeasureIndex::new(measure);
    let before = {
        let song = harness.state().document().unwrap().song();
        song.staff(cursor.track, cursor.staff)
            .and_then(|staff| staff.measure(measure))
            .and_then(|measure| measure.voice(cursor.voice))
            .map_or(0, |voice| voice.beats().len())
    };
    let selection = gscore_edit::Selection::Beats {
        track: cursor.track,
        staff: cursor.staff,
        voice: cursor.voice,
        anchor: gscore_edit::BeatSpot {
            measure,
            beat: BeatIndex::new(0),
        },
        focus: gscore_edit::BeatSpot {
            measure,
            beat: BeatIndex::new(1),
        },
    };
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_selection(Some(selection));
    harness.run();
    harness.get_by_label("Rest").click();
    harness.run();
    let song = harness.state().document().unwrap().song();
    let voice = song
        .staff(cursor.track, cursor.staff)
        .and_then(|staff| staff.measure(measure))
        .and_then(|measure| measure.voice(cursor.voice))
        .expect("the selected voice");
    let beats: Vec<_> = voice.beats().collect();
    assert_eq!(beats.len(), before, "no rest was added at the end");
    assert_eq!(beats[0].kind(), gscore_model::BeatKind::Rest);
    assert_eq!(beats[1].kind(), gscore_model::BeatKind::Rest);
}

#[test]
fn a_second_click_on_the_rest_tile_brings_the_notes_back() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let at = harness
        .state()
        .document()
        .unwrap()
        .editor()
        .cursor()
        .position();
    let beat = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let beat = song.beat(at).unwrap();
        (beat.kind(), beat.duration().unwrap(), beat.notes().count())
    };
    let before = beat(&harness);
    assert_eq!(before.0, gscore_model::BeatKind::Normal);
    assert!(before.2 > 0, "the first beat has notes");
    harness.get_by_label("Rest").click();
    harness.run();
    assert_eq!(beat(&harness), (gscore_model::BeatKind::Rest, before.1, 0));
    // Not a rest twice as long: the notes as they were.
    harness.get_by_label("Rest").click();
    harness.run();
    assert_eq!(beat(&harness), before);
    // And a rest again.
    harness.get_by_label("Rest").click();
    harness.run();
    assert_eq!(beat(&harness), (gscore_model::BeatKind::Rest, before.1, 0));
}

#[test]
fn the_harmonic_tile_sets_an_artificial_harmonic_with_its_touch_point() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    harness.run();
    harness.get_by_label("Harmonic").scroll_to_me();
    harness.run();
    harness.get_by_label("Harmonic").click();
    harness.run();
    harness.get_by_label("Artificial").click();
    harness.run();
    harness.get_by_label("+12").click();
    harness.run();
    assert!(
        harness.query_by_label_contains("2nd partial").is_some(),
        "the editor names what the harmonic sounds"
    );
    harness.get_by_label("OK").click();
    harness.run();
    let document = harness.state().document().unwrap();
    let cursor = document.editor().cursor();
    let song = document.song();
    let beat = song.beat(cursor.position()).unwrap();
    let note = beat
        .notes()
        .find(|note| note.string().unwrap().get() == cursor.string)
        .unwrap();
    assert_eq!(
        note.harmonic(),
        Some(gscore_model::Harmonic {
            kind: gscore_model::HarmonicKind::Artificial,
            node: Some(17),
        })
    );
}

/// The cursor alone means its note, so a thumbed bass note stays plain under a harmonic; a
/// selected beat, and a string the chord does not use, mean the whole chord.
#[test]
fn an_effect_goes_on_the_cursors_note_and_on_the_whole_chord_of_a_selection() {
    /// The strings of the cursor's chord with a harmonic, and with any note.
    fn strings(harness: &Harness<'static, GuitarScoreApp>) -> (Vec<u8>, Vec<u8>) {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        let beat = document.song().beat(at).unwrap();
        let of = |harmonic: bool| {
            let notes = beat.notes();
            let notes = notes.filter(|note| !harmonic || note.harmonic().is_some());
            let mut strings: Vec<u8> = notes.map(|note| note.string().unwrap().get()).collect();
            strings.sort_unstable();
            strings
        };
        (of(true), of(false))
    }
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    harness.key_press(Key::ArrowDown);
    harness.run();
    type_char(&mut harness, "7", Modifiers::NONE);
    harness.run();
    let string = harness.state().document().unwrap().editor().cursor().string;
    let (_, chord) = strings(&harness);
    assert!(chord.len() > 1 && chord.contains(&string), "{chord:?}");
    // "n" is the natural harmonic; Shift+Up selects the beat.
    type_char(&mut harness, "n", Modifiers::NONE);
    assert_eq!(strings(&harness).0, [string]);
    type_char(&mut harness, "n", Modifiers::NONE);
    assert!(strings(&harness).0.is_empty());

    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run();
    type_char(&mut harness, "n", Modifiers::NONE);
    assert_eq!(strings(&harness).0, chord, "the selected beat");
    type_char(&mut harness, "n", Modifiers::NONE);
    assert!(strings(&harness).0.is_empty());

    harness.key_press(Key::Escape);
    harness.run();
    for _ in 0..6 {
        harness.key_press(Key::ArrowDown);
        harness.run();
        let cursor = harness.state().document().unwrap().editor().cursor();
        if !chord.contains(&cursor.string) {
            break;
        }
    }
    type_char(&mut harness, "n", Modifiers::NONE);
    assert_eq!(strings(&harness).0, chord, "from a string without a note");
}

#[test]
fn notes_go_into_the_third_and_fourth_voice() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    for (label, voice) in [("Voice 3", 2), ("Voice 4", 3)] {
        harness.get_by_label(label).scroll_to_me();
        harness.run();
        harness.get_by_label(label).click();
        harness.run();
        let cursor = harness.state().document().unwrap().editor().cursor();
        assert_eq!(cursor.voice.get(), voice);
        type_char(&mut harness, "7", Modifiers::NONE);
        harness.run();
        let document = harness.state().document().unwrap();
        let cursor = document.editor().cursor();
        let beat = document
            .song()
            .beat(cursor.position())
            .expect("the voice's beat");
        assert!(beat.notes().any(|note| note.fret().unwrap().get() == 7));
        assert_eq!(harness.state().notice(), None);
    }
    // The page still lays out with four voices.
    assert!(harness.render().is_ok());
}

/// On a note held through a tie over the barline, the bend editor bends the whole held
/// note, opened from either of its written notes: OK writes the bend in pieces, which
/// read back as the shape drawn.
#[test]
fn the_bend_editor_bends_a_note_held_over_the_barline() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    // The first bar's whole note on the low E, tied into the second bar.
    let low_e = StringNumber::new(6).unwrap();
    let tied = |harness: &Harness<'static, GuitarScoreApp>| {
        let mut at = harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .position();
        at.measure = MeasureIndex::new(1);
        at.beat = BeatIndex::new(0);
        at
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).scroll_to_me();
        harness.run();
        harness.get_by_label(label).click_accesskit();
        harness.run();
    };
    // As it is entered: the cursor on the low E in the second bar, and Tie.
    put_cursor(&mut harness, 1, 0, 6);
    harness.run();
    let at = tied(&harness);
    click(&mut harness, "Tie");
    click(&mut harness, "Bend");
    harness.get_by_label("Bend editor");
    click(&mut harness, "OK");
    let song = harness.state().document().unwrap().song();
    let held = song.held_note(at, low_e);
    assert_eq!(held.len(), 2, "the whole note and its tie");
    let points = song.held_bend(at, low_e).map(|shape| {
        shape
            .points
            .iter()
            .map(|p| (p.position, p.value))
            .collect::<Vec<_>>()
    });
    assert_eq!(points, Some(vec![(0, 0), (6, 4), (12, 4)]));
    // Both written notes carry their part: the struck one rises, and so on.
    let first = song
        .beat(held[0].at)
        .unwrap()
        .notes()
        .find(|note| note.string().ok() == Some(low_e))
        .and_then(|note| note.bend_shape());
    assert!(first.is_some(), "the struck note bends");
    // One undo takes the whole bend back.
    type_char(&mut harness, "z", Modifiers::COMMAND);
    harness.run();
    let song = harness.state().document().unwrap().song();
    assert_eq!(song.held_bend(at, low_e), None);
}

#[test]
fn the_bend_tile_opens_the_editor_on_a_full_step_bend() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    let bend = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        let beat = document.song().beat(at).unwrap();
        let string = document.editor().cursor().string;
        beat.notes()
            .find(|n| n.string().unwrap().get() == string)
            .and_then(|n| n.bend_shape())
            .map(|shape| {
                shape
                    .points
                    .iter()
                    .map(|p| (p.position, p.value))
                    .collect::<Vec<_>>()
            })
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click_accesskit();
        harness.run();
    };

    // The tile opens the editor; nothing changes until OK, and Cancel changes nothing.
    click(&mut harness, "Bend");
    harness.get_by_label("Bend editor");
    assert_eq!(bend(&harness), None, "opening adds no bend yet");
    click(&mut harness, "Cancel");
    assert!(harness.query_by_label("Bend editor").is_none());
    assert_eq!(bend(&harness), None, "Cancel adds no bend");

    // By default it is a full-step bend.
    click(&mut harness, "Bend");
    click(&mut harness, "OK");
    assert_eq!(bend(&harness), Some(vec![(0, 0), (6, 4), (12, 4)]));
    assert!(
        harness.query_by_label("Bend editor").is_none(),
        "OK closes the editor"
    );

    // Opened again, it shows the note's bend; a preset replaces it.
    click(&mut harness, "Bend");
    click(&mut harness, "Preset Pre-Bend");
    click(&mut harness, "OK");
    assert_eq!(bend(&harness), Some(vec![(0, 4), (12, 4)]));

    click(&mut harness, "Bend");
    click(&mut harness, "Remove");
    assert_eq!(bend(&harness), None, "Remove takes the bend off");
}

#[test]
fn the_whammy_tile_opens_the_editor_on_a_dip() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    let whammy = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let at = document.editor().cursor().position();
        document
            .song()
            .beat(at)
            .unwrap()
            .whammy_shape()
            .map(|shape| {
                shape
                    .points
                    .iter()
                    .map(|p| (p.position, p.value))
                    .collect::<Vec<_>>()
            })
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click_accesskit();
        harness.run();
    };

    click(&mut harness, "Whammy bar");
    harness.get_by_label("Whammy bar editor");
    click(&mut harness, "Cancel");
    assert_eq!(whammy(&harness), None, "Cancel adds no whammy");

    // By default it is a dip of two steps.
    click(&mut harness, "Whammy bar");
    click(&mut harness, "OK");
    assert_eq!(whammy(&harness), Some(vec![(0, 0), (6, -8), (12, 0)]));

    click(&mut harness, "Whammy bar");
    click(&mut harness, "Preset Release down");
    click(&mut harness, "OK");
    assert_eq!(whammy(&harness), Some(vec![(0, 8), (12, 0)]));

    click(&mut harness, "Whammy bar");
    click(&mut harness, "Remove");
    assert_eq!(whammy(&harness), None, "Remove takes the whammy off");
}

fn right_click_score(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2) {
    harness.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
    }
    harness.run();
}

#[test]
fn a_sound_automation_point_uses_the_clicked_beat_inside_a_selection() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    // The places clicked are those of the plain spacing.
    harness.state_mut().view_mut().note_spacing = gscore_layout::NoteSpacing::PLAIN;
    harness.run();
    let track = TrackIndex::new(0);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let _ = editor
        .execute_command(gscore_edit::Command::AddTrackSound {
            track,
            name: "Lead".to_owned(),
            program: None,
            path: None,
        })
        .unwrap();
    harness.run();
    let page = harness.get_by_label("Score page").rect();
    let pos = egui::pos2(page.left() + 450.0, page.top() + 300.0);
    click_page(&mut harness, pos, Modifiers::NONE);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let clicked = editor.cursor();
    assert!(clicked.beat.get() > 0, "{clicked:?}");
    editor.set_cursor(gscore_edit::Cursor {
        beat: BeatIndex::new(0),
        ..clicked
    });
    editor.set_selection(Some(gscore_edit::Selection::Measures {
        track: Some(track),
        anchor: clicked.measure,
        focus: clicked.measure,
    }));
    harness.run();
    right_click_score(&mut harness, pos);
    harness
        .get_by_label("Add automation point")
        .click_accesskit();
    harness.run();
    harness.get_by_label("2. Lead").click_accesskit();
    harness.run();
    let document = harness.state().document().unwrap();
    assert_eq!(document.editor().cursor().beat.get(), 0);
    let points = document.song().sound_switches(track, clicked.measure);
    assert_eq!(points.len(), 1);
    assert_eq!(points[0].sound, 1);
    // Two eighths and three sixteenths into a 4/4 bar, rounded to thousandths.
    assert!((points[0].position - 0.438).abs() < 0.0001, "{clicked:?}");
    right_click_score(&mut harness, pos);
    harness.get_by_label_contains("Edit sound automation");
    assert!(harness.query_by_label("Add automation point").is_none());
    harness.key_press(Key::Escape);
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .sound_switches(track, clicked.measure)
            .is_empty()
    );
}

#[test]
fn the_score_and_the_menu_bar_edit_bars_and_tracks() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let counts = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        (song.measure_count(), song.track_count())
    };
    let (measures, tracks) = counts(&harness);
    let menu = |harness: &mut Harness<'static, GuitarScoreApp>, path: &[&str]| {
        // Near the top of the page: the middle of the (tall) page can be scrolled away.
        let page = harness.get_by_label("Score page").rect();
        let at = egui::pos2(page.center().x, page.top() + 120.0);
        right_click_score(harness, at);
        // Entries with keys carry them in their name ("Delete bar Ctrl+Delete"). The menu
        // bar has buttons of the same names; the open popup's come last.
        for label in path {
            harness
                .query_all_by_label(label)
                .last()
                .unwrap_or_else(|| harness.get_by_label_contains(label))
                .click_accesskit();
            harness.run();
        }
    };

    menu(&mut harness, &["Bar", "Insert bar after"]);
    assert_eq!(counts(&harness), (measures + 1, tracks), "a bar is added");
    menu(&mut harness, &["Bar", "Delete bar"]);
    assert_eq!(counts(&harness), (measures, tracks), "and deleted again");

    menu(&mut harness, &["Track", "Duplicate track"]);
    assert_eq!(counts(&harness), (measures, tracks + 1), "a track is added");
    assert_eq!(harness.state().shown_track(), 1, "the copy is shown");
    menu(&mut harness, &["Track", "Move up"]);
    assert_eq!(
        harness.state().shown_track(),
        0,
        "the moved track stays shown"
    );
    menu(&mut harness, &["Track", "Delete track"]);
    assert_eq!(counts(&harness), (measures, tracks));

    // The menu bar has the same menus.
    harness.get_all_by_label("Bar").next().unwrap().click();
    harness.run();
    harness.get_by_label("Insert bar after").click_accesskit();
    harness.run();
    assert_eq!(
        counts(&harness),
        (measures + 1, tracks),
        "the menu bar adds a bar"
    );
}

/// B13: the bar menu's "New section…", "Edit section…" and "Remove section" drive the
/// existing section editor, each as one undoable command.
#[test]
fn the_bar_menu_sets_and_removes_a_section_through_the_editor() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = MeasureIndex::new(0);
        cursor.beat = BeatIndex::new(0);
        document.editor_mut().set_cursor(cursor);
    }
    harness.run();
    let title = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .section(MeasureIndex::new(0))
            .map(|section| section.title)
    };
    assert_eq!(title(&harness), None, "the bar starts without a section");
    let open_bar_menu = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness.get_all_by_label("Bar").next().unwrap().click();
        harness.run();
    };

    // New section… opens the editor; OK is one command.
    open_bar_menu(&mut harness);
    harness
        .get_by_label("New section… Shift+Insert")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Section title").click();
    harness.get_by_label("Section title").type_text("Chorus");
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(title(&harness).as_deref(), Some("Chorus"));

    // Undo takes the whole marker back.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(title(&harness), None, "the marker is one undo step");

    // Set it again from the editor, then remove it from the menu.
    open_bar_menu(&mut harness);
    harness
        .get_by_label("New section… Shift+Insert")
        .click_accesskit();
    harness.run();
    harness.get_by_label("Section title").click();
    harness.get_by_label("Section title").type_text("Verse");
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(title(&harness).as_deref(), Some("Verse"));
    open_bar_menu(&mut harness);
    harness.get_by_label("Remove section").click_accesskit();
    harness.run();
    assert_eq!(title(&harness), None, "removed");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        title(&harness).as_deref(),
        Some("Verse"),
        "undo brings the marker back"
    );
}

/// A new section needs no mouse after the menu: its title has the keyboard at once, and
/// Enter adds it.
#[test]
fn a_new_section_is_named_and_added_from_the_keyboard() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let section = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.section(MeasureIndex::new(0))
            .map(|section| section.title)
    };
    let notes = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().revision()
    };
    harness.get_all_by_label("Bar").next().unwrap().click();
    harness.run();
    harness
        .get_by_label("New section… Shift+Insert")
        .click_accesskit();
    harness.run();
    assert!(
        harness.get_by_label("Section title").is_focused(),
        "the title waits for the keyboard"
    );
    let before = notes(&harness);
    harness.event(Event::Text("Verse 1".to_owned()));
    harness.run();
    assert_eq!(notes(&harness), before, "the letters are not score keys");
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(section(&harness).as_deref(), Some("Verse 1"));
    assert!(
        harness.query_by_label("Section title").is_none(),
        "Enter closed the dialog"
    );

    // The shortcut opens it the same way.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Insert);
    harness.run();
    assert!(harness.get_by_label("Section title").is_focused());
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(
        section(&harness).as_deref(),
        Some("Verse 1"),
        "Escape keeps it"
    );
}

/// A new section puts a double barline before it, in the same undo step. Renaming one
/// leaves the barline as it is, and a repeat sign there is mark enough.
#[test]
fn a_new_section_gets_a_double_barline_before_it() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let bar = MeasureIndex::new;
    let double = |harness: &Harness<'static, GuitarScoreApp>, measure: usize| {
        let song = harness.state().document().unwrap().song();
        song.double_bar(bar(measure)).unwrap()
    };
    let name = |harness: &mut Harness<'static, GuitarScoreApp>, measure: usize, text: &str| {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        let mut cursor = editor.cursor();
        cursor.measure = bar(measure);
        cursor.beat = BeatIndex::new(0);
        editor.set_cursor(cursor);
        harness.run();
        harness.key_press_modifiers(Modifiers::SHIFT, Key::Insert);
        harness.run();
        harness.event(Event::Text(text.to_owned()));
        harness.run();
        harness.key_press(Key::Enter);
        harness.run();
        let song = harness.state().document().unwrap().song();
        assert_eq!(song.section(bar(measure)).unwrap().title, text);
    };
    assert!(!double(&harness, 1));
    name(&mut harness, 2, "Verse");
    assert!(double(&harness, 1), "the bar before ends double");
    assert!(!double(&harness, 2), "not the section's own bar");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert!(!double(&harness, 1), "one undo step");
    let song = harness.state().document().unwrap().song();
    assert!(song.section(bar(2)).is_none(), "one undo step");

    // Renamed after the barline was made single by hand: it stays single.
    name(&mut harness, 2, "Verse");
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor
        .execute_command(gscore_edit::Command::SetDoubleBar {
            measure: bar(1),
            double_bar: false,
        })
        .unwrap();
    name(&mut harness, 2, "Chorus");
    assert!(!double(&harness, 1), "a renamed section adds no barline");

    // Where a repeat ends, its sign is the barline; the first bar has none before it.
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor
        .execute_command(gscore_edit::Command::SetRepeat {
            measure: bar(3),
            repeat: gscore_model::Repeat {
                end_repeats: Some(1),
                ..gscore_model::Repeat::default()
            },
        })
        .unwrap();
    name(&mut harness, 4, "Solo");
    assert!(!double(&harness, 3));
    name(&mut harness, 0, "Intro");
}

#[test]
fn shift_insert_opens_the_section_editor_on_the_cursors_bar() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let title = |harness: &Harness<'static, GuitarScoreApp>, measure: MeasureIndex| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .section(measure)
            .map(|section| section.title)
    };
    // The second bar, so a first-bar fallback would show.
    {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = MeasureIndex::new(1);
        cursor.beat = BeatIndex::new(0);
        document.editor_mut().set_cursor(cursor);
    }
    harness.run();
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .section(MeasureIndex::new(1))
            .is_none()
    );

    // Guitar Pro's Edit Section: the editor opens blank on the cursor's bar.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Insert);
    harness.run();
    harness.get_by_label("Section title").click();
    harness.get_by_label("Section title").type_text("Chorus");
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(
        title(&harness, MeasureIndex::new(1)).as_deref(),
        Some("Chorus")
    );
    assert_eq!(
        title(&harness, MeasureIndex::new(0)),
        None,
        "not the first bar"
    );

    // Again it edits that section in place: the field starts with its title.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Insert);
    harness.run();
    harness.get_by_label("Section title").click();
    harness.get_by_label("Section title").type_text(" 2");
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(
        title(&harness, MeasureIndex::new(1)).as_deref(),
        Some("Chorus 2")
    );
}

#[test]
fn guitar_pros_staff_keys_open_their_dialogs_and_switch_tracks() {
    let mut harness = app_with(&testdata("basic/multi_staff.gp"));
    // Ctrl+K and Ctrl+T open the cursor bar's signature dialogs; F the fermata (free
    // outside step entry, where it is a note name).
    for (modifiers, key, close) in [
        (Modifiers::COMMAND, Key::K, "Close Key signature"),
        (Modifiers::COMMAND, Key::T, "Close Time signature"),
        (Modifiers::NONE, Key::F, "Close Fermata"),
    ] {
        harness.key_press_modifiers(modifiers, key);
        harness.run();
        // The dialog is open (its title bar has the close button); closing it is quick.
        harness.get_by_label(close).click();
        harness.run();
    }

    // Ctrl+Alt+D toggles design mode.
    let design = |harness: &Harness<'static, GuitarScoreApp>| harness.state().view().design_mode;
    assert!(!design(&harness), "off to start with");
    let design_keys = Modifiers {
        alt: true,
        ctrl: true,
        ..Modifiers::NONE
    };
    harness.key_press_modifiers(design_keys, Key::D);
    harness.run();
    assert!(design(&harness));
    harness.key_press_modifiers(design_keys, Key::D);
    harness.run();
    assert!(!design(&harness));

    // Ctrl+Down and Ctrl+Up show the next and previous track at the same bar.
    let track = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .track
            .get()
    };
    let start = track(&harness);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::ArrowDown);
    harness.run();
    assert_eq!(track(&harness), start + 1);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::ArrowUp);
    harness.run();
    assert_eq!(track(&harness), start);
}

#[test]
fn guitar_pros_keys_save_and_close_every_tab() {
    let (dir, file) = scratch_copy("note_lengths.gp", "gp-tab-keys");
    let other = dir.join("steel_guitar_dadgad.gp");
    std::fs::copy(testdata("basic/steel_guitar_dadgad.gp"), &other).unwrap();
    let mut harness = app_with(&file);
    let ctx = harness.ctx.clone();
    harness.state_mut().open(other.clone(), &ctx);
    settle(&mut harness);
    assert_eq!(harness.state().tab_count(), 2);
    assert_eq!(harness.state().active_tab(), Some(1));

    // Ctrl+Tab wraps to the other tab; Ctrl+Shift+Tab comes back.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Tab);
    harness.run();
    assert_eq!(harness.state().active_tab(), Some(0));
    harness.key_press_modifiers(
        Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        },
        Key::Tab,
    );
    harness.run();
    assert_eq!(harness.state().active_tab(), Some(1));

    // Shift+Space puts the cursor at the song's beginning (then plays, or tells why not).
    {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = MeasureIndex::new(3);
        cursor.beat = BeatIndex::new(0);
        document.editor_mut().set_cursor(cursor);
    }
    harness.key_press_modifiers(Modifiers::SHIFT, Key::Space);
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .measure,
        MeasureIndex::new(0)
    );

    // Ctrl+Alt+N opens the new-track dialog.
    let alt_ctrl = Modifiers {
        alt: true,
        ctrl: true,
        ..Modifiers::NONE
    };
    harness.key_press_modifiers(alt_ctrl, Key::N);
    harness.run();
    harness.get_by_label("Close New track");
    // Escape closes it (the title bar's × needs a press and a release in separate frames,
    // which a test sending both at once does not give it).
    harness.key_press(Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label("Close New track").is_none(),
        "Escape closes the New track dialog"
    );

    // Ctrl+Alt+S saves both tabs; Ctrl+Shift+W then closes them all.
    type_char(&mut harness, "3", Modifiers::NONE);
    harness.key_press_modifiers(alt_ctrl, Key::S);
    settle(&mut harness);
    assert!(
        !harness.state().tab_document(1).unwrap().is_dirty(),
        "saved"
    );
    harness.key_press_modifiers(
        Modifiers {
            ctrl: true,
            shift: true,
            ..Modifiers::NONE
        },
        Key::W,
    );
    settle(&mut harness);
    assert_eq!(harness.state().tab_count(), 0, "an empty workspace");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn f3_and_the_view_menu_switch_between_the_song_grid_and_the_mixer() {
    let mut harness = app_with(&testdata("basic/steel_guitar_dadgad.gp"));
    assert!(!harness.state().view().grid_mixer, "the measure grid first");
    // F3 shows the mixer, and F3 again goes back.
    harness.key_press(Key::F3);
    harness.run();
    assert!(harness.state().view().grid_mixer);
    harness.get_by_label("Volume Steel Guitar");
    harness.key_press(Key::F3);
    harness.run();
    assert!(!harness.state().view().grid_mixer);
    harness.get_by_label("Output activity Steel Guitar");

    // The View menu has the same switch, with F3 beside it (the label includes the key).
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Mixer F3").click();
    harness.run();
    assert!(harness.state().view().grid_mixer);
    assert!(
        harness.state().settings().grid_mixer,
        "remembered in the settings"
    );
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Mixer F3").click();
    harness.run();
    assert!(!harness.state().view().grid_mixer);
}

#[test]
fn the_view_menu_switches_between_the_five_score_views() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    assert_eq!(
        harness.state().view().score_view,
        gscore_app::ScoreView::PageVertical,
        "pages by default"
    );
    harness.get_by_label("Page 1 of 1");
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Screen view (vertical)").click();
    harness.run();
    assert_eq!(
        harness.state().view().score_view,
        gscore_app::ScoreView::ScreenVertical
    );
    assert!(harness.query_by_label("Page 1 of 1").is_none());
    // The screen fills the room between the panels exactly: it does not reach under the
    // track panel, so nothing scrolls sideways.
    let surface = harness.get_by_label("Score page").rect();
    let panel = harness.get_by_label("Tablature").rect();
    assert!(
        surface.right() < panel.left(),
        "the screen ({surface:?}) stays left of the track panel ({panel:?})"
    );
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Page grid").click();
    harness.run();
    assert_eq!(
        harness.state().view().score_view,
        gscore_app::ScoreView::PageGrid
    );
    assert_eq!(
        harness.state().settings().score_view,
        gscore_app::ScoreView::PageGrid,
        "remembered in the settings"
    );
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Screen view (horizontal)").click();
    harness.run();
    assert_eq!(
        harness.state().view().score_view,
        gscore_app::ScoreView::ScreenHorizontal
    );
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Page view (vertical)").click();
    harness.run();
    assert_eq!(
        harness.state().view().score_view,
        gscore_app::ScoreView::PageVertical
    );
}

#[test]
fn the_screen_view_uses_the_whole_window_and_shows_more_bars_when_it_is_wide() {
    // One staff space is six points on screen at zoom 100 %.
    const POINTS_PER_SPACE: f32 = 6.0;
    let measures_per_line = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().expect("a document");
        let layout = document.shown_layout().expect("a layout");
        let mut per = std::collections::BTreeMap::new();
        for place in &layout.places.measures {
            *per.entry(place.system).or_insert(0_usize) += 1;
        }
        per.into_values().collect::<Vec<_>>()
    };
    let line_points = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().expect("a document");
        let layout = document.shown_layout().expect("a layout");
        layout.pages.first().map_or(0.0, |page| page.width) * POINTS_PER_SPACE
    };
    // A window wide enough for a real desktop: the score area is wider than A4.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1920.0, 1080.0))
        .with_max_steps(64)
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/staff.gp5"))));
    settle(&mut harness);
    let page = measures_per_line(&harness);
    let page_bars = page.iter().copied().max().unwrap_or(0);
    assert_eq!(page_bars, 5, "the file's A4 line");

    harness.state_mut().view_mut().score_view = gscore_app::ScoreView::ScreenVertical;
    harness.run_steps(3);
    let screen = measures_per_line(&harness);
    let screen_bars = screen.iter().copied().max().unwrap_or(0);
    assert!(
        screen_bars > page_bars,
        "a wide screen fits more bars: {screen:?} against the page's {page:?}"
    );
    // No desk around it: the line is as wide as the visible score, so no point of the
    // window is left unused (the page view keeps its paper margins).
    let surface = harness.get_by_label("Score page").rect();
    let line = line_points(&harness);
    assert!(
        (line - surface.width()).abs() < 2.0,
        "the line ({line}) fills the visible width ({})",
        surface.width()
    );

    // A laptop-sized window is about as wide as A4 at this scale, so the count stays the
    // same or lower (and the view never scrolls sideways).
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1366.0, 768.0))
        .with_max_steps(64)
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/staff.gp5"))));
    settle(&mut harness);
    harness.state_mut().view_mut().score_view = gscore_app::ScoreView::ScreenVertical;
    harness.run_steps(3);
    let surface = harness.get_by_label("Score page").rect();
    let line = line_points(&harness);
    assert!(
        line <= surface.width() + 2.0,
        "nothing to scroll sideways: the line ({line}) fits {surface:?}"
    );
}

#[test]
fn a_fermata_goes_over_the_beat_the_cursor_is_on() {
    let mut harness = app_with(&testdata("basic/ornaments.gp"));
    // The last beat of the first bar with several.
    let beats_in = |song: &gscore_model::Song, bar: usize| {
        song.track(TrackIndex::new(0))
            .and_then(|track| track.measure(MeasureIndex::new(bar)))
            .and_then(|measure| measure.voice(VoiceIndex::new(0)))
            .map_or(0, |voice| voice.beats().len())
    };
    let (measure, beats) = {
        let song = harness.state().document().unwrap().song();
        let bar = (0..song.measure_count())
            .find(|&bar| beats_in(song, bar) > 1)
            .expect("a bar of several beats");
        (MeasureIndex::new(bar), beats_in(song, bar))
    };
    let last = {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = measure;
        cursor.beat = BeatIndex::new(beats - 1);
        document.editor_mut().set_cursor(cursor);
        document
            .song()
            .beat_onset(cursor.position())
            .unwrap()
            .unwrap()
    };
    assert!(last > gscore_model::Duration::ZERO);
    harness.run();
    harness.get_by_label("Fermata").scroll_to_me();
    harness.run();
    harness.get_by_label("Fermata").click();
    harness.run();
    harness.get_by_label("Long").click();
    harness.get_by_label("OK").click();
    harness.run();
    let song = harness.state().document().unwrap().song().clone();
    assert_eq!(
        song.fermatas(measure),
        [(gscore_model::Fermata::Long, last)],
        "over the last beat, not the first"
    );
    // The tile shows it there, and on the first beat there is none.
    assert_eq!(song.fermata_at(measure, gscore_model::Duration::ZERO), None);
}

#[test]
fn staff_tiles_open_dialogs_for_repeats_barlines_and_breaks() {
    let mut harness = app_with(&testdata("basic/ornaments.gp"));
    let measure = MeasureIndex::new(1);
    {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = measure;
        cursor.beat = BeatIndex::new(0);
        document.editor_mut().set_cursor(cursor);
    }
    harness.run();
    let song = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().clone()
    };
    let before_repeat = song(&harness).repeat(measure).unwrap_or_default();
    let before_double_bar = song(&harness).double_bar(measure);
    let before_break = song(&harness)
        .track(TrackIndex::new(0))
        .unwrap()
        .measure(measure)
        .unwrap()
        .system_break();
    let before_feel = song(&harness).feel(measure);
    let before_fermata = song(&harness).fermatas(measure);

    // Start repeat, end repeat and alternative endings have their own tiles.
    harness.get_by_label("Start repeat sign").scroll_to_me();
    harness.run();
    harness.get_by_label("Start repeat sign").click();
    harness.run();
    harness.get_by_label("Start repeat at this bar").click();
    harness.get_by_label("OK").click();
    harness.run();

    harness.get_by_label("End repeat sign").scroll_to_me();
    harness.run();
    harness.get_by_label("End repeat sign").click();
    harness.run();
    harness.get_by_label("End the repeat at this bar").click();
    harness
        .get_by_label("Repeat count")
        .set_value_accesskit(2.0);
    harness.get_by_label("OK").click();
    harness.run();

    harness.get_by_label("Alternative endings").scroll_to_me();
    harness.run();
    harness.get_by_label("Alternative endings").click();
    harness.run();
    harness.get_by_label("Ending 1").click();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(
        song(&harness).repeat(measure),
        Some(gscore_model::Repeat {
            start: true,
            end_repeats: Some(2),
            endings: 1,
        })
    );

    // Swing and fermata.
    harness.get_by_label("Swing feel").scroll_to_me();
    harness.run();
    harness.get_by_label("Swing feel").click();
    harness.run();
    harness.get_by_label("Triplet eighths (swing)").click();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(
        song(&harness).feel(measure),
        Some(gscore_model::Feel::Eighth)
    );

    harness.get_by_label("Fermata").scroll_to_me();
    harness.run();
    harness.get_by_label("Fermata").click();
    harness.run();
    harness.get_by_label("Long").click();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(
        song(&harness).fermatas(measure),
        [(gscore_model::Fermata::Long, gscore_model::Duration::ZERO)],
        "over the cursor's beat, the bar's first"
    );

    // A double barline.
    harness.get_by_label("Double barline").scroll_to_me();
    harness.run();
    harness.get_by_label("Double barline").click();
    harness.run();
    assert_eq!(song(&harness).double_bar(measure), Some(true));

    // A page break, from the staff tile.
    harness.get_by_label("Page break").scroll_to_me();
    harness.run();
    harness.get_by_label("Page break").click();
    harness.run();
    assert_eq!(
        song(&harness)
            .track(TrackIndex::new(0))
            .unwrap()
            .measure(measure)
            .unwrap()
            .system_break(),
        gscore_model::SystemBreak::Page
    );

    // Everything was one command per dialog, so each undo takes one back.
    for _ in 0..7 {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run();
    }
    assert_eq!(song(&harness).repeat(measure), Some(before_repeat));
    assert_eq!(song(&harness).double_bar(measure), before_double_bar);
    assert_eq!(song(&harness).feel(measure), before_feel);
    assert_eq!(song(&harness).fermatas(measure), before_fermata);
    assert_eq!(
        song(&harness)
            .track(TrackIndex::new(0))
            .unwrap()
            .measure(measure)
            .unwrap()
            .system_break(),
        before_break
    );
}

#[test]
fn page_breaks_the_layout_and_the_page_setup_are_edited_from_the_menus() {
    let mut harness = app_with(&testdata("basic/ornaments.gp"));
    let song = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().clone()
    };
    let track = TrackIndex::new(0);
    let break_at = |harness: &Harness<'static, GuitarScoreApp>, measure: usize| {
        song(harness)
            .track(track)
            .unwrap()
            .measures()
            .nth(measure)
            .unwrap()
            .system_break()
    };
    // Guitar Pro's three bars a line come in as line breaks.
    assert_eq!(break_at(&harness, 3), gscore_model::SystemBreak::Line);
    harness.get_by_label("Page 1 of 1");

    // A page break before bar 7, from the menu bar's Bar menu.
    {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = MeasureIndex::new(6);
        cursor.beat = BeatIndex::new(0);
        document.editor_mut().set_cursor(cursor);
    }
    harness.run();
    let menu = |harness: &mut Harness<'static, GuitarScoreApp>, title: &str, entry: &str| {
        harness.get_all_by_label(title).next().unwrap().click();
        harness.run();
        harness.get_by_label_contains(entry).click_accesskit();
        harness.run();
    };
    menu(&mut harness, "Bar", "Page break before this bar");
    assert_eq!(break_at(&harness, 6), gscore_model::SystemBreak::Page);
    harness.get_by_label("Page 2 of 2");
    // Ticked now: clicking again removes it.
    menu(&mut harness, "Bar", "Page break before this bar");
    assert_eq!(break_at(&harness, 6), gscore_model::SystemBreak::None);

    // Two bars a line: the Track menu opens the track's layout.
    menu(&mut harness, "Track", "Layout of this track…");
    harness.get_by_label("Whole song: bars per line").click();
    harness.run();
    harness.get_by_label("2").click_accesskit();
    harness.run();
    let rules = song(&harness).line_rules(gscore_model::LineScope::Track(track));
    let bars = rules.and_then(|rules| rules.bars);
    assert_eq!(bars, Some(gscore_model::LineBars::Number(2)));
    harness
        .get_by_label_contains("Close Views and layouts")
        .click();
    harness.run();

    // Landscape from the settings window's Page layout tab: one undo step.
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Page layout").click();
    harness.run();
    harness.get_by_label("Page preview");
    harness.get_by_label("Landscape").click();
    harness.run();
    assert!(song(&harness).page_setup().is_landscape());
    harness.get_by_label("Close Settings").click();
    harness.run();
    harness.get_by_label("Edit").click();
    harness.run();
    harness.get_by_label_contains("Undo Ctrl+Z").click();
    harness.run();
    assert!(
        !song(&harness).page_setup().is_landscape(),
        "undone in one step"
    );
}

/// Asks the window to close, as the window manager's close button does.
fn request_window_close(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness
        .input_mut()
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    harness.run();
}

// The failing save comes from a read-only folder, made with Unix permissions.
#[cfg(unix)]
#[test]
fn a_save_that_fails_while_closing_the_window_asks_again_on_the_next_close() {
    let (dir, file) = scratch_copy("note_lengths.gp", "close-fail");
    let mut harness = app_with(&file);
    type_char(&mut harness, "3", Modifiers::NONE);
    assert!(harness.state().document().unwrap().is_dirty());

    // Saving into a folder that cannot be written fails.
    let set_mode = |mode| {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(mode)).unwrap();
    };
    set_mode(0o555);
    if std::fs::write(dir.join("probe"), b"").is_ok() {
        // Running as root: the folder is writable anyway; nothing to test.
        set_mode(0o755);
        std::fs::remove_dir_all(&dir).unwrap();
        return;
    }

    request_window_close(&mut harness);
    assert!(
        harness.state().has_dialog(),
        "closing asks about the changes"
    );
    // The dialog's Save (the toolbar has a Save button too; the dialog is drawn last).
    harness.get_all_by_label("Save").last().unwrap().click();
    settle(&mut harness);
    assert!(harness.state().notice().unwrap().starts_with("Not saved"));
    assert!(harness.state().document().unwrap().is_dirty());
    assert!(!harness.state().has_dialog());

    // The window stayed open, and closing it again asks again (it must not just close and
    // throw the changes and their recovery journal away).
    request_window_close(&mut harness);
    assert!(harness.state().has_dialog(), "the next close asks again");

    set_mode(0o755);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn closing_the_window_remembers_the_tabs_whose_changes_were_saved_or_discarded() {
    let (dir, file) = scratch_copy("note_lengths.gp", "close-remember");
    let other = dir.join("steel_guitar_dadgad.gp");
    std::fs::copy(testdata("basic/steel_guitar_dadgad.gp"), &other).unwrap();
    let mut harness = app_with(&file);
    type_char(&mut harness, "3", Modifiers::NONE);
    let ctx = harness.ctx.clone();
    harness.state_mut().open(other.clone(), &ctx);
    settle(&mut harness);
    type_char(&mut harness, "3", Modifiers::NONE);
    assert_eq!(harness.state().tab_count(), 2);

    // The first tab's changes are saved, the second one's discarded.
    request_window_close(&mut harness);
    harness.get_all_by_label("Save").last().unwrap().click();
    settle(&mut harness);
    assert!(
        harness.state().has_dialog(),
        "the second tab is asked about"
    );
    harness.get_by_label("Discard changes").click();
    harness.run();
    assert!(!harness.state().has_dialog());
    assert!(
        !harness.state().tab_document(0).unwrap().is_dirty(),
        "saved"
    );

    // Both tabs are still remembered for the next start, the active one too.
    let settings = harness.state().settings();
    assert_eq!(settings.open_files, vec![file, other.clone()]);
    assert_eq!(settings.active_file, Some(other));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_chosen_while_another_opens_waits_its_turn() {
    let (dir, file) = scratch_copy("note_lengths.gp", "queue");
    std::fs::copy(
        testdata("basic/steel_guitar_dadgad.gp"),
        dir.join("steel_guitar_dadgad.gp"),
    )
    .unwrap();
    let mut harness = app_with(&file);
    let ctx = harness.ctx.clone();
    // Two opens in a row: the second waits for the first instead of racing it.
    harness
        .state_mut()
        .open(testdata("basic/steel_guitar_dadgad.gp"), &ctx);
    harness
        .state_mut()
        .open(dir.join("steel_guitar_dadgad.gp"), &ctx);
    // Asking for a waiting file again does not queue it twice.
    harness
        .state_mut()
        .open(dir.join("steel_guitar_dadgad.gp"), &ctx);
    settle(&mut harness);
    assert_eq!(harness.state().tab_count(), 3);
    assert_eq!(harness.state().active_tab(), Some(2));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn shift_g_opens_the_grace_note_dialog_and_ok_sets_the_chosen_speed() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    harness.run();
    type_char(&mut harness, "G", Modifiers::SHIFT);
    harness.run();
    harness.get_by_label("Slow").click();
    harness.run();
    harness.get_by_label("On the beat").click();
    harness.run();
    harness.get_by_label("2 below").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    let grace_at_cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let cursor = document.editor().cursor();
        let beat = document.song().beat(cursor.position()).unwrap();
        beat.notes()
            .find(|note| note.string().unwrap().get() == cursor.string)
            .unwrap()
            .grace()
    };
    assert_eq!(
        grace_at_cursor(&harness),
        Some(gscore_model::Grace {
            fret: gscore_model::Fret::new(3).unwrap(),
            speed: gscore_model::GraceSpeed::Slow,
            on_beat: true,
            dead: false,
            hammer: false,
        })
    );
    // The palette tile reopens the dialog on it; Remove takes the grace note off.
    harness.get_by_label("Grace note").scroll_to_me();
    harness.run();
    harness.get_by_label("Grace note").click();
    harness.run();
    harness.get_by_label("Remove").click();
    harness.run();
    assert_eq!(grace_at_cursor(&harness), None);
}

/// The length tiles show the cursor beat's length: on a triplet beat the triplet tile is
/// on, on a plain beat it is off again.
#[test]
fn the_length_tiles_show_the_cursor_beats_length() {
    use egui_kittest::kittest::NodeT as _;
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    harness.run();
    let on = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).accesskit_node().toggled()
            == Some(egui::accesskit::Toggled::True)
    };
    // The second beat becomes an eighth triplet.
    press(&mut harness, Key::ArrowRight);
    harness.run();
    harness.get_by_label("1/8").click();
    harness.run();
    harness.get_by_label("Triplet").click();
    harness.run();
    assert!(on(&harness, "Triplet"));
    // Back to the first beat, which is no triplet, and on again.
    press(&mut harness, Key::ArrowLeft);
    harness.run();
    assert!(!on(&harness, "Triplet"), "the first beat is no triplet");
    assert!(!on(&harness, "1/8"), "nor an eighth");
    press(&mut harness, Key::ArrowRight);
    harness.run();
    assert!(on(&harness, "Triplet"), "the triplet beat lights its tile");
    assert!(on(&harness, "1/8"));
}

#[test]
fn the_sextuplet_tile_and_the_tuplet_dialog_set_the_beats_tuplet() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    type_char(&mut harness, "5", Modifiers::NONE);
    harness.run();
    // An eighth note, so taking a tuplet off again must leave an eighth note: the tuplet
    // choice changes the tuplet only, not the written value.
    harness.get_by_label("1/8").click();
    harness.run();
    let value_at_cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let cursor = document.editor().cursor();
        let beat = document.song().beat(cursor.position()).unwrap();
        beat.note_value().unwrap().value()
    };
    assert_eq!(value_at_cursor(&harness), 8);
    let tuplet_at_cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let cursor = document.editor().cursor();
        let beat = document.song().beat(cursor.position()).unwrap();
        beat.note_value().unwrap().tuplet()
    };
    harness.get_by_label("Sextuplet").click();
    harness.run();
    assert_eq!(tuplet_at_cursor(&harness), Some((6, 4)));
    assert_eq!(value_at_cursor(&harness), 8, "the written value is kept");
    // The dialog opens on the current tuplet; a common one is a click away.
    harness.get_by_label("Tuplet…").click();
    harness.run();
    harness.get_by_label("Septuplet").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(tuplet_at_cursor(&harness), Some((7, 4)));
    // Steppers reach any tuplet: 7:4 becomes 8:4... and 9:4 is not a common one.
    harness.get_by_label("Tuplet…").click();
    harness.run();
    harness.get_by_label("More: Notes").click();
    harness.run();
    harness.get_by_label("More: Notes").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(tuplet_at_cursor(&harness), Some((9, 4)));
    // Remove takes the tuplet off.
    harness.get_by_label("Tuplet…").click();
    harness.run();
    harness.get_by_label("Remove").click();
    harness.run();
    assert_eq!(tuplet_at_cursor(&harness), None);
    assert_eq!(
        value_at_cursor(&harness),
        8,
        "removing the tuplet restores the original note value"
    );
}

#[test]
fn clefs_and_free_time_are_edited_from_the_staff_tiles() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let measure = MeasureIndex::new(0);
    {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = measure;
        document.editor_mut().set_cursor(cursor);
    }
    harness.run();

    harness.get_by_label("Clef").scroll_to_me();
    harness.run();
    harness.get_by_label("Clef").click();
    harness.run();
    harness.get_by_label("Bass clef").click();
    harness.get_by_label("OK").click();
    harness.run();
    let clef = || {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(TrackIndex::new(0))
            .unwrap()
            .measure(measure)
            .unwrap()
            .clef()
    };
    assert_eq!(clef(), Some(gscore_model::Clef::Bass));

    // Free time is a switch tile: one click, no dialog.
    harness.get_by_label("Free time").scroll_to_me();
    harness.run();
    harness.get_by_label("Free time").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .free_time(measure),
        Some(true)
    );

    // Both are ordinary undoable commands.
    let _ = harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .undo();
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .free_time(measure),
        Some(false)
    );
}

#[test]
fn bar_repetitions_are_switch_tiles() {
    use gscore_model::SimileMark;
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let move_to = |harness: &mut Harness<'static, GuitarScoreApp>, measure: usize| {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = MeasureIndex::new(measure);
        document.editor_mut().set_cursor(cursor);
        harness.run();
    };
    let simile = |harness: &Harness<'static, GuitarScoreApp>, measure: usize| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(TrackIndex::new(0))
            .unwrap()
            .measure(MeasureIndex::new(measure))
            .unwrap()
            .simile_mark()
    };
    let enabled = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        use egui_kittest::kittest::NodeT as _;
        !harness.get_by_label(label).accesskit_node().is_disabled()
    };

    // The first bar has nothing before it to repeat; the second has one bar, not two.
    move_to(&mut harness, 0);
    harness.get_by_label("Bar repeat").scroll_to_me();
    harness.run();
    assert!(!enabled(&harness, "Bar repeat"));
    assert!(!enabled(&harness, "Two-bar repeat"));
    move_to(&mut harness, 1);
    assert!(enabled(&harness, "Bar repeat"));
    assert!(!enabled(&harness, "Two-bar repeat"));

    move_to(&mut harness, 2);
    harness.get_by_label("Bar repeat").click();
    harness.run();
    assert_eq!(simile(&harness, 2), Some(SimileMark::Simple));
    harness.get_by_label("Bar repeat").click();
    harness.run();
    assert_eq!(simile(&harness, 2), None);

    harness.get_by_label("Two-bar repeat").click();
    harness.run();
    assert_eq!(simile(&harness, 2), Some(SimileMark::FirstOfDouble));
    assert_eq!(simile(&harness, 3), Some(SimileMark::SecondOfDouble));
    // A one-bar repeat on the pair's second half takes the whole pair's place.
    move_to(&mut harness, 3);
    harness.get_by_label("Bar repeat").click();
    harness.run();
    assert_eq!(simile(&harness, 2), None);
    assert_eq!(simile(&harness, 3), Some(SimileMark::Simple));
    // Clicking a pair's second half clears both halves.
    move_to(&mut harness, 2);
    harness.get_by_label("Two-bar repeat").click();
    harness.run();
    assert_eq!(simile(&harness, 3), Some(SimileMark::SecondOfDouble));
    move_to(&mut harness, 3);
    harness.get_by_label("Two-bar repeat").click();
    harness.run();
    assert_eq!(simile(&harness, 2), None);
    assert_eq!(simile(&harness, 3), None);
}

#[test]
fn a_selection_in_the_score_can_be_looped() {
    use egui_kittest::kittest::NodeT as _;
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let enabled = |harness: &Harness<'static, GuitarScoreApp>| {
        !harness
            .get_by_label("Loop selection")
            .accesskit_node()
            .is_disabled()
    };
    // With nothing selected, Loop repeats the whole song.
    assert!(enabled(&harness), "a song is enough to loop");
    // Select beats in the score until the selection reaches the next bar.
    for _ in 0..6 {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
        harness.run();
    }
    let selection = harness
        .state()
        .document()
        .unwrap()
        .editor()
        .selection()
        .expect("a selection");
    assert!(selection.last_measure() > selection.first_measure());
    assert!(enabled(&harness), "the score's selection can be looped");
    // A selection of several beats turns Loop on by itself.
    assert!(harness.state().playback().loop_selection());
    // Turned off, it stays off while the selection grows.
    harness.get_by_label("Loop selection").click();
    harness.run();
    assert!(!harness.state().playback().loop_selection());
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    harness.run();
    assert!(!harness.state().playback().loop_selection());
    // A new selection turns it on again.
    harness.key_press(Key::ArrowRight);
    harness.run();
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .selection()
            .is_none()
    );
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    harness.run();
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
    harness.run();
    assert!(harness.state().playback().loop_selection());
}

#[test]
fn shift_h_opens_the_history() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    assert!(harness.query_by_label("Close History").is_none());
    type_char(&mut harness, "H", Modifiers::SHIFT);
    harness.run();
    harness.get_by_label("Close History");
}

#[test]
fn ctrl_c_and_ctrl_v_copy_one_note_and_a_beat_selection() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    // A note with an effect: without a selection Copy takes the cursor's whole beat and
    // Paste writes the copy over the beat at the cursor.
    put_cursor(&mut harness, 0, 0, 1);
    type_char(&mut harness, "2", Modifiers::NONE);
    type_char(&mut harness, "p", Modifiers::NONE);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run();
    // Over the second beat of bar 2.
    let before = notes_at(&harness, 1, 0);
    let next = notes_at(&harness, 1, 2);
    put_cursor(&mut harness, 1, 1, 1);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::V);
    harness.run();
    assert_eq!(harness.state().notice(), None);
    assert_eq!(notes_at(&harness, 1, 1), notes_at(&harness, 0, 0));
    assert_eq!(notes_at(&harness, 1, 0), before, "the beat before stays");
    assert_eq!(notes_at(&harness, 1, 2), next, "the next beat stays");
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .beat(BeatPosition {
                staff: gscore_model::StaffIndex::new(0),
                track: TrackIndex::new(0),
                measure: MeasureIndex::new(1),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(1),
            })
            .unwrap()
            .notes()
            .find(|note| note.string().unwrap().get() == 1)
            .unwrap()
            .is_palm_muted(),
        "the copied effect came along"
    );

    // Two beats selected in the score: Copy, then Paste over as many beats replaces them.
    deselect(&mut harness);
    put_cursor(&mut harness, 1, 0, 1);
    for _ in 0..2 {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
        harness.run();
    }
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .selection()
            .is_some()
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run();
    put_cursor(&mut harness, 4, 0, 1);
    select_beats(&mut harness, 4, 0, 2);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::V);
    harness.run();
    assert_eq!(harness.state().notice(), None);
    assert_eq!(notes_at(&harness, 1, 0), notes_at(&harness, 4, 0));
    assert_eq!(notes_at(&harness, 1, 1), notes_at(&harness, 4, 1));
}

/// The text the last frame put on the system clipboard, if any.
fn copied_text(harness: &Harness<'static, GuitarScoreApp>) -> Option<String> {
    harness
        .output()
        .platform_output
        .commands
        .iter()
        .find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
}

/// Ctrl+C and Ctrl+V as a desktop delivers them: egui's window layer turns Ctrl+C into a
/// Copy event (no key press), and Ctrl+V into a Paste event only when the system
/// clipboard holds text, with that text.
#[test]
fn copy_and_paste_work_as_the_desktop_sends_them() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    put_cursor(&mut harness, 0, 0, 1);
    type_char(&mut harness, "2", Modifiers::NONE);
    harness.event(Event::Copy);
    harness.step();
    // The copy reaches the system clipboard, so the desktop sends the next Ctrl+V on.
    let text = copied_text(&harness).expect("Copy puts text on the system clipboard");
    assert_eq!(text, "GuitarScore: 1 beat");
    harness.run();
    // Pasted with only the cursor: over the cursor's beat.
    put_cursor(&mut harness, 1, 0, 3);
    harness.event(Event::Paste(text));
    harness.run();
    assert_eq!(harness.state().notice(), None);
    assert_eq!(notes_at(&harness, 1, 0), notes_at(&harness, 0, 0));

    // A beat selection the same way: Copy, then Paste with the clipboard's text.
    deselect(&mut harness);
    put_cursor(&mut harness, 1, 0, 1);
    for _ in 0..2 {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
        harness.run();
    }
    harness.event(Event::Copy);
    harness.step();
    let text = copied_text(&harness).expect("Copy puts text on the system clipboard");
    assert_eq!(text, "GuitarScore: 3 beats");
    harness.run();
    put_cursor(&mut harness, 4, 0, 1);
    select_beats(&mut harness, 4, 0, 2);
    harness.event(Event::Paste(text));
    harness.run();
    assert_eq!(harness.state().notice(), None);
    for beat in 0..3 {
        assert_eq!(notes_at(&harness, 1, beat), notes_at(&harness, 4, beat));
    }

    // Cut puts its text there too (a plain arrow ends the pasted selection first).
    press(&mut harness, Key::ArrowLeft);
    put_cursor(&mut harness, 1, 0, 3);
    harness.event(Event::Cut);
    harness.step();
    assert_eq!(
        copied_text(&harness).as_deref(),
        Some("GuitarScore: 1 beat")
    );
}

#[test]
fn the_edit_menu_copies_and_pastes_a_note_and_a_beat_selection() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    put_cursor(&mut harness, 0, 0, 1);
    type_char(&mut harness, "3", Modifiers::NONE);
    harness.get_by_label("Edit").click();
    harness.run();
    harness.get_by_label_contains("Copy Ctrl+C").click();
    harness.run();
    put_cursor(&mut harness, 1, 1, 1);
    harness.get_by_label("Edit").click();
    harness.run();
    harness.get_by_label_contains("Paste Ctrl+V").click();
    harness.run();
    // The cursor's beat, copied whole, is written over the beat at the cursor.
    assert_eq!(notes_at(&harness, 1, 1), notes_at(&harness, 0, 0));
    assert!(notes_at(&harness, 1, 1).contains(&(1, 3)));

    deselect(&mut harness);
    put_cursor(&mut harness, 1, 0, 1);
    for _ in 0..2 {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
        harness.run();
    }
    harness.get_by_label("Edit").click();
    harness.run();
    harness.get_by_label_contains("Copy Ctrl+C").click();
    harness.run();
    put_cursor(&mut harness, 4, 0, 1);
    select_beats(&mut harness, 4, 0, 2);
    harness.get_by_label("Edit").click();
    harness.run();
    harness.get_by_label_contains("Paste Ctrl+V").click();
    harness.run();
    assert_eq!(notes_at(&harness, 1, 0), notes_at(&harness, 4, 0));
    assert_eq!(notes_at(&harness, 1, 1), notes_at(&harness, 4, 1));
}

#[test]
fn a_paste_at_the_song_end_adds_the_bars_it_needs() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let document = harness.state_mut().document_mut().unwrap();
    document
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Beats {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            voice: VoiceIndex::new(0),
            anchor: gscore_edit::BeatSpot {
                measure: MeasureIndex::new(7),
                beat: BeatIndex::new(0),
            },
            focus: gscore_edit::BeatSpot {
                measure: MeasureIndex::new(8),
                beat: BeatIndex::new(0),
            },
        }));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::C);
    harness.run();
    let before = harness.state().document().unwrap().song().measure_count();
    let last = before.saturating_sub(1);
    deselect(&mut harness);
    put_cursor(&mut harness, last, 0, 1);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::V);
    harness.run();
    // A two-bar copy at the last bar grows the song by one bar instead of refusing.
    assert_eq!(
        harness.state().document().unwrap().song().measure_count(),
        before.saturating_add(1)
    );
    assert!(
        harness.state().notice().is_none_or(str::is_empty),
        "{:?}",
        harness.state().notice()
    );
}

#[test]
fn a_fret_typed_on_the_second_staff_lands_there_and_the_click_finds_it() {
    // A piano (a track with two staves) and a guitar, written as GP7 and opened again.
    let mut song = gscore_model::testing::song_with_two_staves().unwrap();
    let both = gscore_model::TrackStaves::NOTATION_AND_TAB;
    let _ = song.set_track_staves(TrackIndex::new(0), both).unwrap();
    let bytes = gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap();
    let dir = std::env::temp_dir().join(format!("gscore-app-staves-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("piano.gp");
    std::fs::write(&file, bytes).unwrap();
    let mut harness = app_with(&file);
    // The score shows the shown track's two staves (the page follows the cursor's track).
    let layout = harness
        .state()
        .document()
        .unwrap()
        .shown_layout()
        .expect("the page was drawn");
    let staves: Vec<usize> = layout
        .tracks
        .iter()
        .map(|places| places.staff.get())
        .collect();
    assert_eq!(staves, [0, 1], "the piano's treble and bass");
    // The cursor moves to the bass staff, and what is typed goes there.
    let document = harness.state_mut().document_mut().unwrap();
    let cursor = document.editor().cursor();
    document.editor_mut().set_cursor(gscore_edit::Cursor {
        staff: gscore_model::StaffIndex::new(1),
        string: 2,
        ..cursor
    });
    harness.run();
    type_char(&mut harness, "7", Modifiers::NONE);
    let app = harness.state();
    let document = app.document().unwrap();
    let at = document.editor().cursor().position();
    assert_eq!(at.staff, gscore_model::StaffIndex::new(1));
    let fret = |at: BeatPosition| -> Vec<(u8, u8)> {
        let Some(beat) = document.song().beat(at) else {
            return Vec::new();
        };
        beat.notes()
            .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
            .collect()
    };
    assert!(
        fret(at).contains(&(2, 7)),
        "the bass staff has the typed note: {:?}",
        fret(at)
    );
    // The treble staff's first beat keeps its open note.
    let treble = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        ..at
    };
    assert_eq!(fret(treble), [(1, 0)]);
    // A click on the bass staff's staves finds that staff.
    let layout = document.shown_layout().expect("the page was drawn again");
    let bass = layout
        .staff_places(TrackIndex::new(0), gscore_model::StaffIndex::new(1))
        .expect("the bass staff is drawn");
    let system = &bass.systems[0];
    let measure = &bass.measures[0];
    let hit = bass
        .hit(gscore_layout::Point::new(
            measure.content,
            (system.top + system.tab_bottom()) / 2.0,
        ))
        .expect("a click on the bass staff");
    assert_eq!(hit.staff, gscore_model::StaffIndex::new(1));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Left-clicks the score page at `at` with `modifiers` held.
fn click_page(
    harness: &mut Harness<'static, GuitarScoreApp>,
    at: egui::Pos2,
    modifiers: Modifiers,
) {
    harness.event(Event::ModifiersChanged(modifiers));
    harness.event(Event::PointerMoved(at));
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    harness.run();
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

/// Presses at `from`, moves to `to` with the button still down, then releases, each in its
/// own frame so egui sees a drag (a press and release in one frame is a click, not a drag).
fn drag_page(
    harness: &mut Harness<'static, GuitarScoreApp>,
    from: egui::Pos2,
    to: egui::Pos2,
    modifiers: Modifiers,
) {
    harness.event(Event::ModifiersChanged(modifiers));
    harness.event(Event::PointerMoved(from));
    harness.event(Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers,
    });
    harness.run();
    harness.event(Event::PointerMoved(to));
    harness.run();
    harness.event(Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers,
    });
    harness.run();
    harness.event(Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

/// A drag selects from the beat pressed: egui calls it a drag only once the pointer has
/// moved, and the beat under the pointer then (the next one, pressed near a beat's right
/// edge) must not be where the selection starts.
#[test]
fn a_drag_selects_from_the_beat_pressed() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let spot = |harness: &Harness<'static, GuitarScoreApp>| {
        let cursor = harness.state().document().unwrap().editor().cursor();
        (cursor.measure, cursor.beat)
    };
    let page = harness.get_by_label("Score page").rect();
    let at = |dx: f32| egui::pos2(page.left() + dx, page.top() + 300.0);
    click_page(&mut harness, at(250.0), Modifiers::NONE);
    let pressed = spot(&harness);
    click_page(&mut harness, at(450.0), Modifiers::NONE);
    let released = spot(&harness);
    assert!(released > pressed);
    // Clicked once, then pressed again and dragged right.
    click_page(&mut harness, at(250.0), Modifiers::NONE);
    drag_page(&mut harness, at(250.0), at(450.0), Modifiers::NONE);
    let Some(gscore_edit::Selection::Beats { anchor, focus, .. }) =
        harness.state().document().unwrap().editor().selection()
    else {
        panic!("a drag makes a beat selection");
    };
    assert_eq!(
        (anchor.measure, anchor.beat),
        pressed,
        "the beat pressed is in it"
    );
    assert_eq!((focus.measure, focus.beat), released);
}

/// Dragged over all beats of a bar they stay beats; once the pointer is at the barline they
/// are the bar, and beyond it beats again. Dragged to the left, and with a shift-click, too.
#[test]
fn a_drag_up_to_the_barline_selects_the_bar() {
    use gscore_edit::Selection;
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let page = harness.get_by_label("Score page").rect();
    let at = |dx: f32| egui::pos2(page.left() + dx, page.top() + 300.0);
    // On the screen, from the layout: the beats of bar 2 and the next one, and its barlines.
    let voice = VoiceIndex::new(0);
    let second = MeasureIndex::new(1);
    let (left, right, beats, next) = {
        let layout = harness.state().document().unwrap().shown_layout().unwrap();
        let places = layout.places_of(TrackIndex::new(0)).unwrap();
        let x_of = |bar: MeasureIndex| {
            let beats = places.measure(bar).unwrap().beats.iter();
            let own = beats.filter(|beat| beat.voice == voice);
            own.map(|beat| beat.x).collect::<Vec<f32>>()
        };
        let bar = places.measure(second).unwrap();
        (
            bar.left,
            bar.right,
            x_of(second),
            x_of(MeasureIndex::new(2)),
        )
    };
    assert!(beats.len() > 2 && next.len() > 1);
    // Where the layout's start is: a click goes to the other beat halfway between two.
    let scale = 6.0;
    let mut halfway = Vec::new();
    for dx in 190..270_u16 {
        click_page(&mut harness, at(f32::from(dx)), Modifiers::NONE);
        let cursor = harness.state().document().unwrap().editor().cursor();
        if cursor.measure == second && cursor.beat.get() == halfway.len() + 1 {
            halfway.push(f32::from(dx));
        }
    }
    let middle = |i: usize| (beats[i] + beats[i + 1]) / 2.0 * scale;
    let origin = halfway[0] - middle(0);
    assert!((halfway[1] - middle(1) - origin).abs() < 2.0, "the scale");
    let on = |x: f32| at(origin + x * scale);
    let selected = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().selection()
    };
    let bar = Some((second, second));
    let bars = |selection: Option<Selection>| match selection {
        Some(Selection::Measures { .. }) => {
            selection.map(|selection| (selection.first_measure(), selection.last_measure()))
        }
        _ => None,
    };
    let (first, last) = (beats[0], beats[beats.len() - 1]);
    for (from, to, expected) in [
        (first, last, None),
        (first, right - 3.0 / scale, bar),
        (first, right + 3.0 / scale, bar),
        (first, next[0], None),
        (beats[1], right - 3.0 / scale, None),
        (last, first, None),
        (last, left + 3.0 / scale, bar),
    ] {
        deselect(&mut harness);
        drag_page(&mut harness, on(from), on(to), Modifiers::NONE);
        let now = selected(&harness);
        assert!(now.is_some());
        assert_eq!(bars(now), expected, "from {from} to {to}: {now:?}");
        if expected.is_some() {
            harness.event(Event::Copy);
            harness.run();
            let editor = harness.state().document().unwrap().editor();
            assert_eq!(editor.clipboard_bars(), Some(1));
        }
    }
    for (to, expected) in [(last, None), (right - 3.0 / scale, bar)] {
        deselect(&mut harness);
        click_page(&mut harness, on(first), Modifiers::NONE);
        click_page(&mut harness, on(to), Modifiers::SHIFT);
        assert_eq!(bars(selected(&harness)), expected);
    }
}

/// B3: a shift-press that moves a few points — enough that egui (and the GTK window) call it
/// a drag — must grow the selection from the cursor, not start a free drag selection at the
/// beat pressed (which dropped everything selected before).
#[test]
fn a_shift_press_that_moves_a_little_grows_the_selection() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let spot = |harness: &Harness<'static, GuitarScoreApp>| {
        let cursor = harness.state().document().unwrap().editor().cursor();
        (cursor.measure, cursor.beat)
    };
    let selection = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().selection()
    };
    let page = harness.get_by_label("Score page").rect();
    let at = |dx: f32| egui::pos2(page.left() + dx, page.top() + 300.0);
    click_page(&mut harness, at(250.0), Modifiers::NONE);
    let from = spot(&harness);
    assert!(selection(&harness).is_none());
    // Where a click at 350 puts the cursor: the beat the shift-press must select.
    click_page(&mut harness, at(350.0), Modifiers::NONE);
    let pressed = spot(&harness);
    assert!(pressed > from, "the pressed beat is after the cursor's");
    click_page(&mut harness, at(250.0), Modifiers::NONE);
    assert!(selection(&harness).is_none());

    drag_page(&mut harness, at(350.0), at(450.0), Modifiers::SHIFT);
    let Some(gscore_edit::Selection::Beats { anchor, focus, .. }) = selection(&harness) else {
        panic!("a shift-press makes a beat selection");
    };
    assert_eq!(
        (anchor.measure, anchor.beat),
        from,
        "the cursor's beat stays the anchor"
    );
    assert_eq!(
        (focus.measure, focus.beat),
        pressed,
        "the pressed beat is the focus, not the beat the pointer was released on"
    );
}

#[test]
fn shift_click_extends_the_selection_from_the_cursor_to_the_beat_clicked() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    // The places clicked are those of the plain spacing.
    harness.state_mut().view_mut().note_spacing = gscore_layout::NoteSpacing::PLAIN;
    harness.run();
    let spot = |harness: &Harness<'static, GuitarScoreApp>| {
        let cursor = harness.state().document().unwrap().editor().cursor();
        (cursor.measure, cursor.beat)
    };
    let selection = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().selection()
    };
    let page = harness.get_by_label("Score page").rect();
    // On the first line of music, below the header.
    let at = |dx: f32| egui::pos2(page.left() + dx, page.top() + 300.0);
    click_page(&mut harness, at(250.0), Modifiers::NONE);
    let from = spot(&harness);
    assert_eq!(from, (MeasureIndex::new(1), BeatIndex::new(1)));
    assert!(selection(&harness).is_none());

    click_page(&mut harness, at(350.0), Modifiers::SHIFT);
    let to = spot(&harness);
    assert_eq!(
        to,
        (MeasureIndex::new(2), BeatIndex::new(0)),
        "the cursor moved"
    );
    let Some(gscore_edit::Selection::Beats { anchor, focus, .. }) = selection(&harness) else {
        panic!("a beat selection");
    };
    assert_eq!((anchor.measure, anchor.beat), from);
    assert_eq!((focus.measure, focus.beat), to);

    // A shift-click inside the selection changes nothing (as in the song grid).
    let before = selection(&harness);
    click_page(&mut harness, at(300.0), Modifiers::SHIFT);
    assert_eq!(selection(&harness), before, "inside: unchanged");
    // One before it grows it to that side; the far end stays, not the beat it started at.
    click_page(&mut harness, at(150.0), Modifiers::SHIFT);
    let Some(gscore_edit::Selection::Beats {
        anchor: kept,
        focus,
        ..
    }) = selection(&harness)
    else {
        panic!("still a beat selection");
    };
    assert_eq!((kept.measure, kept.beat), to, "the far end stays");
    assert!(
        (focus.measure, focus.beat) < from,
        "the selection grew before its start: {focus:?}"
    );

    // A plain click ends it.
    click_page(&mut harness, at(450.0), Modifiers::NONE);
    assert!(selection(&harness).is_none());
}

fn open_song_with_previous_notes(name: &str) -> Harness<'static, GuitarScoreApp> {
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
    for string in [1_u8, 2] {
        let position = BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(3),
        };
        let _ = song
            .set_note(
                position,
                StringNumber::new(string).unwrap(),
                gscore_model::Fret::new(string.saturating_add(2)).unwrap(),
            )
            .unwrap();
    }
    let bytes = gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap();
    let dir = std::env::temp_dir().join(format!("gscore-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("ties.gp");
    std::fs::write(&file, bytes).unwrap();
    app_with(&file)
}

fn kind_at(
    harness: &Harness<'static, GuitarScoreApp>,
    measure: usize,
    beat: usize,
    string: u8,
) -> Option<gscore_model::NoteKind> {
    let position = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    };
    harness
        .state()
        .document()
        .unwrap()
        .song()
        .beat(position)?
        .notes()
        .find(|note| note.string().ok().map(|s| s.get()) == Some(string))
        .map(|note| note.kind())
}

#[test]
fn a_tie_tile_in_an_empty_bar_creates_the_tied_note() {
    let mut harness = open_song_with_previous_notes("tie-note");
    put_cursor(&mut harness, 1, 0, 1);
    harness.run();
    harness.get_by_label("Tie").scroll_to_me();
    harness.run();
    harness.get_by_label("Tie").click_accesskit();
    harness.run();
    assert_eq!(
        kind_at(&harness, 1, 0, 1),
        Some(gscore_model::NoteKind::Tie)
    );
    assert_eq!(kind_at(&harness, 1, 0, 2), None, "only the cursor's string");
}

#[test]
fn a_tie_tile_reaches_back_across_rests_and_bars() {
    let mut harness = open_song_with_previous_notes("tie-across-rests");
    // The note is on the last beat of the bar before; the cursor a bar later, after a
    // rest, where the old rule found nothing to tie to.
    put_cursor(&mut harness, 1, 1, 1);
    harness.run();
    harness.get_by_label("Tie").scroll_to_me();
    harness.run();
    harness.get_by_label("Tie").click_accesskit();
    harness.run();
    assert_eq!(
        kind_at(&harness, 1, 1, 1),
        Some(gscore_model::NoteKind::Tie)
    );
    assert_eq!(kind_at(&harness, 1, 1, 2), None, "only the cursor's string");
}

#[test]
fn a_beat_tie_tile_in_an_empty_bar_ties_the_previous_chord() {
    let mut harness = open_song_with_previous_notes("tie-beat");
    put_cursor(&mut harness, 1, 0, 1);
    harness.run();
    harness.get_by_label("Tie beat").scroll_to_me();
    harness.run();
    harness.get_by_label("Tie beat").click_accesskit();
    harness.run();
    assert_eq!(
        kind_at(&harness, 1, 0, 1),
        Some(gscore_model::NoteKind::Tie)
    );
    assert_eq!(
        kind_at(&harness, 1, 0, 2),
        Some(gscore_model::NoteKind::Tie)
    );
}

#[test]
fn clicking_the_tie_tile_again_takes_the_artificial_note_back() {
    let mut harness = open_song_with_previous_notes("tie-toggle");
    put_cursor(&mut harness, 1, 0, 1);
    harness.run();
    harness.get_by_label("Tie").scroll_to_me();
    harness.run();
    harness.get_by_label("Tie").click_accesskit();
    harness.run();
    assert_eq!(
        kind_at(&harness, 1, 0, 1),
        Some(gscore_model::NoteKind::Tie)
    );
    harness.get_by_label("Tie").click_accesskit();
    harness.run();
    assert_eq!(
        kind_at(&harness, 1, 0, 1),
        None,
        "the note the tie created is gone again"
    );
}

#[test]
fn clicking_the_tie_beat_tile_again_takes_the_artificial_chord_back() {
    let mut harness = open_song_with_previous_notes("tie-beat-toggle");
    put_cursor(&mut harness, 1, 0, 1);
    harness.run();
    harness.get_by_label("Tie beat").scroll_to_me();
    harness.run();
    harness.get_by_label("Tie beat").click_accesskit();
    harness.run();
    harness.get_by_label("Tie beat").click_accesskit();
    harness.run();
    for string in [1, 2] {
        assert_eq!(
            kind_at(&harness, 1, 0, string),
            None,
            "the tied chord at string {string} is gone again"
        );
    }
}

/// The widths (content to barline) of `count` bars from `first` as the page drew them: a
/// multi-bar rest gives each of its bars an equal slice.
fn bar_widths(harness: &Harness<'static, GuitarScoreApp>, first: usize, count: usize) -> Vec<f32> {
    let layout = harness
        .state()
        .document()
        .unwrap()
        .shown_layout()
        .expect("the page was drawn");
    let places = layout.places_of(TrackIndex::new(0)).unwrap();
    (first..first + count)
        .map(|measure| {
            let place = places.measure(MeasureIndex::new(measure)).unwrap();
            place.right - place.content
        })
        .collect()
}

fn one_rest(widths: &[f32]) -> bool {
    let first = widths.first().copied().unwrap_or_default();
    widths.iter().all(|width| (width - first).abs() < 0.01)
}

#[test]
fn only_a_bar_just_added_steps_out_of_a_multi_bar_rest() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let bars = harness.state().document().unwrap().song().measure_count();
    let insert = |harness: &mut Harness<'static, GuitarScoreApp>, at: usize| {
        let document = harness.state_mut().document_mut().unwrap();
        document
            .editor_mut()
            .execute_command(gscore_edit::Command::InsertMeasure {
                measure: MeasureIndex::new(at),
            })
            .unwrap();
    };
    // Four empty bars after the song, the cursor back at its start: one multi-bar rest.
    for _ in 0..4 {
        insert(&mut harness, bars);
    }
    put_cursor(&mut harness, 0, 0, 1);
    harness.run();
    assert!(one_rest(&bar_widths(&harness, bars, 4)), "one rest");
    // Clicked into: the rest stays whole, the cursor in that bar's slice.
    put_cursor(&mut harness, bars + 2, 0, 1);
    harness.run();
    assert!(one_rest(&bar_widths(&harness, bars, 4)), "still one rest");
    // A bar inserted in the middle, the cursor on it: it steps out to be filled.
    insert(&mut harness, bars + 2);
    put_cursor(&mut harness, bars + 2, 0, 1);
    harness.run();
    assert!(
        !one_rest(&bar_widths(&harness, bars, 5)),
        "the new bar is shown"
    );
    // Once the cursor leaves it, still empty, it joins the rest again.
    put_cursor(&mut harness, 0, 0, 1);
    harness.run();
    assert!(one_rest(&bar_widths(&harness, bars, 5)), "joined again");
}

/// A multi-bar rest has a fixed width, so the design mode has no handles for its bars.
#[test]
fn the_design_mode_has_no_handles_in_a_multi_bar_rest() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let document = harness.state_mut().document_mut().unwrap();
    for _ in 0..2 {
        document
            .editor_mut()
            .execute_command(gscore_edit::Command::InsertMeasure {
                measure: MeasureIndex::new(1),
            })
            .unwrap();
    }
    put_cursor(&mut harness, 0, 0, 1);
    harness.state_mut().view_mut().design_mode = true;
    let mut handles = |multi_bar_rests: bool| {
        harness.state_mut().view_mut().multi_bar_rests = multi_bar_rests;
        harness.run();
        let shown = |bar: usize| {
            let barline = format!("Barline of measure {}", bar + 1);
            let beat = format!("Move beat 1 of measure {}", bar + 1);
            harness.query_by_label(&barline).is_some() && harness.query_by_label(&beat).is_some()
        };
        let hidden = |bar: usize| {
            let own = format!(" of measure {}", bar + 1);
            let ends = |start: &str| harness.query_by_label(&format!("{start}{own}")).is_none();
            ends("Barline") && ends("Move beat 1")
        };
        assert!(shown(0), "the first bar has notes");
        (1..3)
            .map(|bar| (shown(bar), hidden(bar)))
            .collect::<Vec<_>>()
    };
    assert_eq!(handles(false), [(true, false); 2], "bars of their own");
    assert_eq!(handles(true), [(false, true); 2], "one rest");
}

/// A slide over a run of selected notes joins each pair once; the last note on the string
/// starts no second slide (and a single note still slides on to the next one).
#[test]
fn a_slide_over_a_run_of_selected_notes_links_each_pair_once() {
    let high = [gscore_model::testing::TestNote::new(1, 5)];
    let middle = [gscore_model::testing::TestNote::new(1, 7)];
    let low = [gscore_model::testing::TestNote::new(1, 9)];
    let song =
        gscore_model::testing::song_with_notes(&[(4, &high), (4, &middle), (4, &low)]).unwrap();
    let dir = std::env::temp_dir().join(format!("gscore-slide-run-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("slide-run.gp");
    std::fs::write(
        &file,
        gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap(),
    )
    .unwrap();
    let mut harness = app_with(&file);
    let slides = |harness: &Harness<'static, GuitarScoreApp>, beat: usize| {
        let document = harness.state().document().unwrap();
        let at = BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: TrackIndex::new(0),
            measure: MeasureIndex::new(0),
            voice: VoiceIndex::new(0),
            beat: BeatIndex::new(beat),
        };
        document.song().beat(at).map_or_else(Vec::new, |beat| {
            beat.notes()
                .find(|note| note.string().ok() == StringNumber::new(1).ok())
                .map_or_else(Vec::new, |note| note.slides().collect())
        })
    };

    // Two notes selected: one slide, from the first to the second.
    select_beats(&mut harness, 0, 0, 1);
    harness.run();
    type_char(&mut harness, "s", Modifiers::NONE);
    assert_eq!(
        slides(&harness, 0),
        [gscore_model::SlideKind::ShiftSlideTo],
        "the first note starts one slide"
    );
    assert!(
        slides(&harness, 1).is_empty(),
        "the second note is its target, not another slide"
    );
    // The tile still reads as on, so pressing the key again takes the slide off.
    type_char(&mut harness, "s", Modifiers::NONE);
    assert!(slides(&harness, 0).is_empty(), "taken off again");

    // Three notes selected: two slides, not three.
    select_beats(&mut harness, 0, 0, 2);
    harness.run();
    type_char(&mut harness, "s", Modifiers::NONE);
    assert_eq!(slides(&harness, 0), [gscore_model::SlideKind::ShiftSlideTo]);
    assert_eq!(slides(&harness, 1), [gscore_model::SlideKind::ShiftSlideTo]);
    assert!(slides(&harness, 2).is_empty(), "the run's end is a target");

    // With only the cursor, the note slides on to the next note as before.
    deselect(&mut harness);
    put_cursor(&mut harness, 0, 2, 1);
    harness.run();
    type_char(&mut harness, "s", Modifiers::NONE);
    assert_eq!(slides(&harness, 2), [gscore_model::SlideKind::ShiftSlideTo]);
}

#[test]
fn a_note_moves_to_the_string_beside_it_and_the_cursor_follows() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document.editor().cursor()
    };
    // String and fret of the notes at the cursor's beat.
    let placed = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<(u8, u8)> {
        let document = harness.state().document().unwrap();
        let beat = document.song().beat(cursor(harness).position()).unwrap();
        beat.notes()
            .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
            .collect()
    };
    while cursor(&harness).string < 3 {
        press(&mut harness, Key::ArrowDown);
    }
    type_char(&mut harness, "7", Modifiers::NONE);
    harness.run();
    let before = placed(&harness);
    assert!(before.contains(&(3, 7)), "{before:?}");

    harness
        .get_by_label("Move to the higher string")
        .scroll_to_me();
    harness.run();
    harness
        .get_by_label("Move to the higher string")
        .click_accesskit();
    harness.run();
    assert!(placed(&harness).contains(&(2, 3)), "{:?}", placed(&harness));
    assert_eq!(cursor(&harness).string, 2);

    // Its third fret is too low for the string above: nothing changes, without a message.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowUp);
    harness.run();
    assert!(placed(&harness).contains(&(2, 3)));
    assert_eq!(cursor(&harness).string, 2);
    assert!(harness.state().notice().is_none());

    // Twice down by the key goes over the first string to the next one.
    for _ in 0..2 {
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowDown);
        harness.run();
    }
    assert!(
        placed(&harness).contains(&(4, 12)),
        "{:?}",
        placed(&harness)
    );
    assert_eq!(cursor(&harness).string, 4);
    for _ in 0..3 {
        harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
        harness.run();
    }
    assert_eq!(placed(&harness), before);
    assert_eq!(cursor(&harness).string, 3);
}

/// Clicks `times` times quickly at `at`, all in one frame (a test's frames are too far apart).
fn click_times(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2, times: usize) {
    harness.hover_at(at);
    harness.run();
    for _ in 0..times {
        for pressed in [true, false] {
            harness.input_mut().events.push(Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            });
        }
    }
    harness.run();
}

#[test]
fn a_double_click_selects_the_bar_and_a_triple_click_the_track() {
    let bars = |times: usize| {
        let mut harness = app_with(&testdata("basic/note_lengths.gp"));
        let page = harness.get_by_label("Score page").rect();
        click_times(&mut harness, page.min + egui::vec2(250.0, 300.0), times);
        let count = harness.state().document().unwrap().song().measure_count();
        let selection = harness.state().selection();
        (
            selection.map(|it| (it.track, it.anchor.abs_diff(it.focus) + 1)),
            count,
        )
    };
    assert_eq!(bars(1).0, None);
    let (Some((track, one)), _) = bars(2) else {
        panic!("a double click selects");
    };
    assert_eq!((track, one), (Some(0), 1));
    let (Some((track, all)), count) = bars(3) else {
        panic!("a triple click selects");
    };
    assert_eq!((track, all), (Some(0), count));
}

/// The bar that Shift and an arrow select at its barline is selected in the grid as well, and
/// no longer once they go on by beats.
#[test]
fn a_bar_selected_with_the_keys_shows_in_the_grid() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    put_cursor(&mut harness, 1, 0, 1);
    let press = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowRight);
        harness.run();
        harness.state().selection()
    };
    // Bar 2 has three beats.
    assert_eq!(press(&mut harness), None);
    assert_eq!(press(&mut harness), None);
    assert_eq!(press(&mut harness), Some(MeasureSelection::on(0, 1)));
    assert_eq!(press(&mut harness), None);
}

/// A bar selected with a double click is extended by Shift and the arrows, also a line down.
#[test]
fn shift_arrows_extend_a_double_clicked_bar() {
    use gscore_edit::Selection;
    for key in [Key::ArrowRight, Key::ArrowLeft, Key::ArrowDown] {
        let mut harness = app_with(&testdata("basic/note_lengths.gp"));
        let page = harness.get_by_label("Score page").rect();
        click_times(&mut harness, page.min + egui::vec2(250.0, 300.0), 2);
        let selected = |harness: &Harness<'static, GuitarScoreApp>| {
            let document = harness.state().document().unwrap();
            let selection = document.editor().selection().unwrap();
            (selection, selection.positions(document.song()))
        };
        let (bar, beats) = selected(&harness);
        assert!(matches!(bar, Selection::Measures { .. }));
        harness.key_press_modifiers(Modifiers::SHIFT, key);
        harness.run();
        let (_, more) = selected(&harness);
        assert!(more.len() > beats.len(), "{key:?}");
        assert!(beats.iter().all(|beat| more.contains(beat)), "{key:?}");
    }
}

/// The ends of a selection are dragged on their own: a beat selection by beats, a bar
/// selection by whole bars; the other end stays, also when dragged past it.
#[test]
fn the_ends_of_a_selection_are_dragged() {
    use gscore_edit::Selection;
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let selection = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .selection()
            .unwrap()
    };
    let spots = |harness: &Harness<'static, GuitarScoreApp>| match selection(harness) {
        Selection::Beats { anchor, focus, .. } => (anchor.min(focus), anchor.max(focus)),
        other => panic!("not a beat selection: {other:?}"),
    };
    let page = harness.get_by_label("Score page").rect();
    let at = |dx: f32| egui::pos2(page.left() + dx, page.top() + 300.0);
    drag_page(&mut harness, at(250.0), at(380.0), Modifiers::NONE);
    let (first, last) = spots(&harness);
    // Where its right end is: the last place a press there takes hold of.
    let held = |harness: &mut Harness<'static, GuitarScoreApp>, from: f32, to: f32| {
        let mut dx = from;
        while dx != to {
            harness.hover_at(at(dx));
            harness.run_steps(2);
            if harness.output().platform_output.cursor_icon == egui::CursorIcon::ResizeHorizontal {
                return dx;
            }
            dx += (to - from).signum();
        }
        panic!("no end to drag between {from} and {to}");
    };
    let right = held(&mut harness, 370.0, 430.0) + 2.0;
    drag_page(&mut harness, at(right), at(300.0), Modifiers::NONE);
    let (start, end) = spots(&harness);
    assert_eq!(start, first, "the other end stays");
    assert!(end < last, "shorter now");
    // The left end, dragged past the right one.
    let left = held(&mut harness, 260.0, 200.0) - 2.0;
    drag_page(&mut harness, at(left), at(380.0), Modifiers::NONE);
    assert_eq!(spots(&harness), (end, last));
    // Whole bars stay whole bars.
    let measure = |index| MeasureIndex::new(index);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor.set_selection(Some(Selection::Measures {
        anchor: first.measure,
        focus: first.measure,
        track: None,
    }));
    harness.run();
    let right = held(&mut harness, 270.0, page.width()) + 2.0;
    drag_page(&mut harness, at(right), at(right + 60.0), Modifiers::NONE);
    let bars = selection(&harness);
    assert!(matches!(bars, Selection::Measures { track: None, .. }));
    assert_eq!(bars.first_measure(), first.measure);
    assert_eq!(bars.last_measure(), measure(first.measure.get() + 1));
}

#[test]
fn a_clef_changes_every_selected_bar_and_else_holds_until_the_next_one() {
    use gscore_edit::Selection;
    use gscore_model::Clef::{Bass, Treble};
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let track = TrackIndex::new(0);
    let choose = |harness: &mut Harness<'_, GuitarScoreApp>, clef: &str| {
        harness.get_by_label("Clef").scroll_to_me();
        harness.run();
        harness.get_by_label("Clef").click();
        harness.run();
        harness.get_by_label(clef).click();
        harness.get_by_label("OK").click();
        harness.run();
        let song = harness.state().document().unwrap().song();
        let view = song.track(track).unwrap();
        (0..song.measure_count())
            .map(|bar| view.shown_clef(MeasureIndex::new(bar)).unwrap())
            .collect::<Vec<_>>()
    };
    let count = harness.state().document().unwrap().song().measure_count();
    assert!(count > 3);
    let select = |harness: &mut Harness<'_, GuitarScoreApp>, last: usize| {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor.set_selection(Some(Selection::Measures {
            anchor: MeasureIndex::new(0),
            focus: MeasureIndex::new(last),
            track: Some(track),
        }));
        harness.run();
    };
    select(&mut harness, count - 1);
    assert_eq!(choose(&mut harness, "Bass clef"), vec![Bass; count]);
    select(&mut harness, 1);
    let clefs = choose(&mut harness, "Treble clef");
    assert_eq!(clefs[..3], [Treble, Treble, Bass]);
    assert!(clefs[2..].iter().all(|clef| *clef == Bass));
}

#[test]
fn the_fermata_window_offers_one_and_takes_it_off_again() {
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let measure = harness
        .state()
        .document()
        .unwrap()
        .editor()
        .cursor()
        .measure;
    let steps = [
        ("OK", Some(gscore_model::Fermata::Medium)),
        // It shows the one that is there, and can take it off.
        ("OK", Some(gscore_model::Fermata::Medium)),
        ("Remove", None),
    ];
    for (button, expected) in steps {
        harness.get_by_label("Fermata").scroll_to_me();
        harness.run();
        harness.get_by_label("Fermata").click();
        harness.run();
        harness.get_by_label(button).click();
        harness.run();
        let song = harness.state().document().unwrap().song();
        let there = song.fermata_at(measure, gscore_model::Duration::ZERO);
        assert_eq!(there, expected);
    }
}

/// The selected bars are carried to others: they trade places, with Ctrl a copy goes there,
/// and Escape puts them back.
#[test]
fn the_selected_bars_are_dragged_onto_others() {
    let _gpu = common::lock_gpu();
    use gscore_edit::Selection;
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let track = TrackIndex::new(0);
    let bars = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<String> {
        let song = harness.state().document().unwrap().song();
        let staff = song.track(track).unwrap();
        let bar = |bar| {
            let bar = staff.measure(MeasureIndex::new(bar)).unwrap();
            let beats = bar.voices().next().unwrap().beats();
            let frets = beats.map(|beat| {
                let notes: Vec<u8> = beat.notes().map(|n| n.string().unwrap().get()).collect();
                format!("{:?}{notes:?}", beat.duration())
            });
            frets.collect::<Vec<_>>().join(" ")
        };
        (0..song.measure_count()).map(bar).collect()
    };
    let select = |harness: &mut Harness<'static, GuitarScoreApp>, bar: usize| {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor.set_selection(Some(Selection::Measures {
            anchor: MeasureIndex::new(bar),
            focus: MeasureIndex::new(bar),
            track: Some(track),
        }));
        harness.run();
    };
    let page = harness.get_by_label("Score page").rect();
    let at = |dx: f32| egui::pos2(page.left() + dx, page.top() + 300.0);
    let bar_at = |harness: &mut Harness<'static, GuitarScoreApp>, dx: f32| {
        click_page(harness, at(dx), Modifiers::NONE);
        let cursor = harness.state().document().unwrap().editor().cursor();
        cursor.measure.get()
    };
    let (from, to) = (at(110.0), at(210.0));
    let (first, second) = (bar_at(&mut harness, 110.0), bar_at(&mut harness, 210.0));
    assert_eq!((first, second), (0, 1));
    let before = bars(&harness);

    // Given up with Escape.
    select(&mut harness, first);
    harness.hover_at(from);
    harness.run();
    assert_eq!(
        harness.output().platform_output.cursor_icon,
        egui::CursorIcon::Grab
    );
    harness.drag_at(from);
    harness.step();
    harness.hover_at(to);
    harness.run();
    harness.snapshot("bars_carried_in_the_score");
    harness.key_press(Key::Escape);
    harness.run();
    harness.drop_at(to);
    harness.run();
    assert_eq!(bars(&harness), before);

    select(&mut harness, first);
    drag_page(&mut harness, from, to, Modifiers::NONE);
    let mut swapped = before.clone();
    swapped.swap(first, second);
    assert_eq!(bars(&harness), swapped);
    let there = harness.state().selection().unwrap();
    assert_eq!((there.start(), there.end()), (second, second));
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(bars(&harness), before);

    select(&mut harness, first);
    drag_page(&mut harness, from, to, Modifiers::COMMAND);
    let mut copied = before.clone();
    copied[second] = before[first].clone();
    assert_eq!(bars(&harness), copied);
    let editor = harness.state().document().unwrap().editor();
    assert!(!editor.has_several_cursors(), "no cursor was added");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();

    // With Shift too the copy goes in between: before the bar at its left half.
    select(&mut harness, first);
    let both = Modifiers::COMMAND | Modifiers::SHIFT;
    drag_page(&mut harness, from, at(165.0), both);
    let mut inserted = before.clone();
    inserted.insert(second, before[first].clone());
    assert_eq!(bars(&harness), inserted);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    select(&mut harness, first);
    harness.event(Event::ModifiersChanged(both));
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(at(250.0));
    harness.run();
    harness.snapshot("bars_put_in_between_in_the_score");
    harness.drop_at(at(250.0));
    harness.run();
    let mut inserted = before.clone();
    inserted.insert(second + 1, before[first].clone());
    assert_eq!(bars(&harness), inserted);
}

/// Every palette tile that opens a window is on while it is open, and closes it with a second
/// click, without a change to the song.
#[test]
fn a_palette_tile_shows_its_open_window_and_closes_it() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::NodeT;
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let tile = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        let node = harness.get_by_role_and_label(Role::Button, label);
        node.accesskit_node().toggled() == Some(Toggled::True)
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness
            .get_by_role_and_label(Role::Button, label)
            .click_accesskit();
        harness.run();
        harness.run();
    };
    let windows = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .query_all_by_role(Role::Button)
            .filter_map(|node| node.accesskit_node().label())
            .filter(|label| label.starts_with("Close "))
            .count()
    };
    let depth = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document.editor().undo_depth()
    };
    let (before, closed) = (depth(&harness), windows(&harness));
    for label in [
        "Views and layouts",
        "Clef",
        "Key signature",
        "Time signature",
        "Tempo",
        "Swing feel",
        "Section",
        "Beat text…",
        "Lyrics…",
        "Start repeat sign",
        "End repeat sign",
        "Alternative endings",
        "Jumps and codas",
        "Tuplet…",
        "Fermata",
        "Bend",
        "Whammy bar",
        "Harmonic",
        "Grace note",
        "Trill",
        "Tremolo picking",
        "Left-hand fingering…",
        "Right-hand fingering…",
        "Chord diagram…",
        "Barre…",
        "Rasgueado…",
        "Brush (strum) down",
        "Brush (strum) up",
        "Arpeggio down",
        "Arpeggio up",
    ] {
        let off = tile(&harness, label);
        click(&mut harness, label);
        assert!(tile(&harness, label), "{label} is on");
        assert_eq!(windows(&harness), closed + 1, "{label} opens one window");
        click(&mut harness, label);
        assert_eq!(tile(&harness, label), off, "{label} is as before");
        assert_eq!(windows(&harness), closed, "{label} closes it");
    }
    assert_eq!(depth(&harness), before, "nothing changed");
}

/// The tiles that open a menu are on while it is open; the lyrics tile takes back what was
/// typed, as the window's Cancel does.
#[test]
fn a_palette_tile_closes_its_menu_and_the_lyrics_as_cancel_does() {
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::kittest::NodeT;
    let mut harness = app_with(&testdata("basic/note_lengths.gp"));
    let on = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        let node = harness.get_by_role_and_label(Role::Button, label);
        node.accesskit_node().toggled() == Some(Toggled::True)
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness
            .get_by_role_and_label(Role::Button, label)
            .scroll_to_me();
        harness.run();
        harness.get_by_role_and_label(Role::Button, label).click();
        harness.run();
        harness.run();
    };
    for label in ["Highlight", "Swap two voices"] {
        assert!(!on(&harness, label), "{label}");
        click(&mut harness, label);
        assert!(on(&harness, label), "{label} is on with its menu");
        click(&mut harness, label);
        assert!(!on(&harness, label), "{label} closes it");
    }
    let lines = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.lyric_syllables(TrackIndex::new(0)).len()
    };
    let before = lines(&harness);
    click(&mut harness, "Lyrics…");
    harness.get_by_label("Lyric text").click();
    harness.run();
    harness.get_by_label("Lyric text").type_text("la");
    harness.run();
    harness.run();
    assert_ne!(lines(&harness), before, "typed into the score");
    click(&mut harness, "Lyrics…");
    assert_eq!(lines(&harness), before);
    assert!(!on(&harness, "Lyrics…"));
}
