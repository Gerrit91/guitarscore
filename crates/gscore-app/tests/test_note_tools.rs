//! The note tools (fretboard, keyboard, drum map) driven headlessly: they open from the
//! toolbar and the Tools menu, show the cursor's beat and enter notes on a click.
//!
//! The snapshot needs a GPU or a software Vulkan driver; regenerate it with
//! `UPDATE_SNAPSHOTS=1 cargo test -p gscore-app --test test_note_tools`.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::GuitarScoreApp;

mod common;

/// The app with a test file opened, in a window with room for the three tools.
fn app_with(file: &str) -> Harness<'static, GuitarScoreApp> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(file);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_max_steps(64)
        .wgpu()
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness
}

/// The notes of the cursor's beat: each note's string and fret.
fn beat_notes(harness: &Harness<'static, GuitarScoreApp>) -> Vec<(u8, u8)> {
    let document = harness.state().document().unwrap();
    let cursor = document.editor().cursor();
    let beat = document
        .song()
        .measure_at(cursor.position())
        .and_then(|measure| measure.voice(cursor.voice))
        .and_then(|voice| voice.beat(cursor.beat));
    let mut notes: Vec<(u8, u8)> = beat
        .map(|beat| {
            beat.notes()
                .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
                .collect()
        })
        .unwrap_or_default();
    notes.sort_unstable();
    notes
}

fn undo(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
}

#[test]
fn the_fretboard_shows_the_beat_and_a_click_enters_a_note() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    assert_eq!(beat_notes(&harness), [(6, 0)]);
    harness.get_by_label("Fretboard").click();
    harness.run();
    // The beat's note is on the board: the open sixth string, a D.
    let board = harness.get_by_label("Fretboard: D on string 6 fret 0");
    // A click in the middle of the board puts a note there (the fourth string of six).
    board.click();
    harness.run();
    let notes = beat_notes(&harness);
    assert_eq!(notes.len(), 2, "{notes:?}");
    let (string, fret) = notes[0];
    assert_eq!(string, 4);
    assert!(fret > 0, "the middle of the neck is not the open string");
    assert!(
        harness
            .query_all_by_label_contains(&format!("on string 4 fret {fret}"))
            .next()
            .is_some(),
        "the new note is marked"
    );
    // The same click takes the note out again, and each click is one undo step.
    harness.get_by_label_contains("Fretboard: ").click();
    harness.run();
    assert_eq!(beat_notes(&harness), [(6, 0)]);
    undo(&mut harness);
    assert_eq!(beat_notes(&harness).len(), 2);
    undo(&mut harness);
    assert_eq!(beat_notes(&harness), [(6, 0)]);
    // The toolbar button closes the window again.
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Fretboard")
        .click();
    harness.run();
    assert!(harness.query_by_label_contains("Fretboard: ").is_none());
}

/// A note entered with a tool is heard like a typed fret; taking it out is silent.
#[test]
fn a_note_entered_on_the_fretboard_is_heard() {
    let _gpu = common::lock_gpu();
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = std::env::temp_dir().join(format!("gscore-note-tools-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let font = dir.join("sine.sf2");
    std::fs::write(&font, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    harness.state_mut().playback_mut().use_soundfont(font);
    harness.get_by_label("Fretboard").click();
    harness.run();
    // The first note starts the synthesizer; notes are heard once the SoundFont is loaded.
    harness.get_by_label_contains("Fretboard: ").click();
    // One frame: the loading's progress bar repaints until it is done, which under load
    // takes longer than `run` waits; the loop below waits for it instead.
    harness.step();
    let started = Instant::now();
    while harness.state().playback().is_loading() && harness.state().playback().error().is_none() {
        assert!(started.elapsed() < Duration::from_secs(10), "never loaded");
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    if let Some(error) = harness.state().playback().error() {
        eprintln!("skipped: no usable audio device ({error})");
        std::fs::remove_dir_all(dir).ok();
        return;
    }
    // Let the first note end, then take it out (silent) and put it in again (heard).
    let started = Instant::now();
    while harness.state().playback().auditioning().is_some() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "the note kept sounding"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    harness.get_by_label_contains("Fretboard: ").click();
    harness.run();
    assert_eq!(beat_notes(&harness), [(6, 0)]);
    assert_eq!(harness.state().playback().auditioning(), None);
    harness.get_by_label_contains("Fretboard: ").click();
    harness.run();
    assert_eq!(beat_notes(&harness).len(), 2);
    assert!(
        harness.state().playback().auditioning().is_some(),
        "the entered note is heard"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_keyboard_shows_the_beat_and_a_click_enters_a_note() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    harness.get_by_label("Keyboard").click();
    harness.run();
    let keys = harness.get_by_label("Keyboard: D");
    // A key in the middle of the keyboard goes onto a free string.
    keys.click();
    harness.run();
    let notes = beat_notes(&harness);
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes.contains(&(6, 0)));
    // The same key again takes it out.
    harness.get_by_label_contains("Keyboard: ").click();
    harness.run();
    assert_eq!(beat_notes(&harness), [(6, 0)]);
    // Escape closes the window.
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.query_by_label_contains("Keyboard: ").is_none());
}

#[test]
fn the_drum_map_lists_the_kit_and_enters_drums_on_a_drum_track() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/multi_staff.gp");
    // From the Tools menu.
    harness.get_by_label("Tools").click();
    harness.run();
    harness
        .get_by_role_and_label(egui::accesskit::Role::CheckBox, "Drum map")
        .click();
    harness.run();
    harness.run();
    // On a guitar track the map is only shown.
    harness.get_by_label("Bass drum 1");
    harness.get_by_label("Closed hi-hat");
    assert!(harness.query_all_by_label("Kick").count() >= 2);
    let before = beat_notes(&harness);
    // On the drum track (the sixth) a click on a drum puts it into the beat.
    harness.state_mut().set_shown_track(5);
    harness.run();
    harness.run();
    let on_drums = beat_notes(&harness);
    assert_ne!(before, on_drums, "the cursor is on the drum track");
    let cowbell = 56_u8;
    assert!(!on_drums.iter().any(|(_, key)| *key == cowbell));
    harness.get_by_label("Cowbell").scroll_to_me();
    harness.run();
    harness.get_by_label("Cowbell").click();
    harness.run();
    assert!(beat_notes(&harness).iter().any(|(_, key)| *key == cowbell));
    harness.get_by_label("Cowbell").click();
    harness.run();
    assert_eq!(beat_notes(&harness), on_drums);
}

#[test]
fn the_note_tools_match_their_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    for tool in ["Fretboard", "Keyboard", "Drum map"] {
        harness.get_by_label(tool).click();
        harness.run();
    }
    harness.snapshot("note_tools");
}

/// A drum track's Appearance section has the drum tab's switch: it turns the track's
/// tablature on (the MIDI drum notes below the percussion staff), as one undo step.
#[test]
fn the_track_panel_switches_a_drum_tracks_tablature() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/multi_staff.gp");
    harness.state_mut().set_shown_track(5);
    harness.run();
    harness.run();
    let tablature = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let track = document
            .song()
            .track(gscore_model::TrackIndex::new(5))
            .unwrap();
        assert!(track.is_percussion());
        track.staves().tablature()
    };
    assert!(!tablature(&harness), "the file's kit has no tab");
    harness.get_by_label("Drum tablature").click();
    harness.run();
    assert!(tablature(&harness));
    assert_eq!(harness.state().notice(), None, "the score lays out");
    harness.snapshot("drum_tablature");
    harness.get_by_label("Drum tablature").click();
    harness.run();
    assert!(!tablature(&harness));
    undo(&mut harness);
    assert!(tablature(&harness));
}

/// A note entered with a tool in a bar without a beat (an empty Guitar Pro 7 bar) goes in
/// like a typed one: the note's beat is made first, as one undo step with the note.
#[test]
fn the_tools_enter_a_note_in_a_bar_without_beats() {
    let _gpu = common::lock_gpu();
    use gscore_edit::Command;
    use gscore_model::TrackIndex;

    let mut harness = app_with("basic/multi_staff.gp");
    // The clean guitar rests from bar 5 on: bar 7 has no beat stored.
    let to_bar_7 = |harness: &mut Harness<'static, GuitarScoreApp>| {
        let document = harness.state_mut().document_mut().unwrap();
        let mut cursor = document.editor().cursor();
        cursor.measure = gscore_model::MeasureIndex::new(6);
        cursor.beat = gscore_model::BeatIndex::new(0);
        document.editor_mut().set_cursor(cursor);
    };
    let beatless = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document
            .song()
            .beat(document.editor().cursor().position())
            .is_none()
    };
    to_bar_7(&mut harness);
    harness.run();
    assert!(beatless(&harness), "the bar has no beat");
    // On the fretboard.
    harness.get_by_label("Fretboard").click();
    harness.run();
    harness.get_by_label_contains("Fretboard: ").click();
    harness.run();
    assert_eq!(harness.state().notice(), None);
    assert_eq!(beat_notes(&harness).len(), 1);
    undo(&mut harness);
    assert!(
        beatless(&harness),
        "the beat and its note are one undo step"
    );

    // On the drum map, with the track made a kit.
    {
        let document = harness.state_mut().document_mut().unwrap();
        document
            .editor_mut()
            .execute_command(Command::SetTrackDrums {
                track: TrackIndex::new(0),
                drums: true,
            })
            .unwrap();
    }
    to_bar_7(&mut harness);
    harness.run();
    assert!(beatless(&harness));
    harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Drum map")
        .click();
    harness.run();
    harness.get_by_label("Bass drum 1").click();
    harness.run();
    assert_eq!(harness.state().notice(), None);
    let notes = beat_notes(&harness);
    assert_eq!(notes.len(), 1, "{notes:?}");
    assert_eq!(notes[0].1, 36);
}

#[test]
fn the_rasgueado_window_draws_every_pattern() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    harness.get_by_label("Rasgueado…").scroll_to_me();
    harness.run();
    harness.get_by_label("Rasgueado…").click();
    harness.run();
    for pattern in gscore_model::Rasgueado::PATTERNS {
        assert!(harness.query_by_label(&pattern.label()).is_some());
    }
    harness.snapshot("rasgueado_window");
}

#[test]
fn a_chord_of_the_track_is_used_again_and_changed_everywhere() {
    use gscore_edit::Command;
    use gscore_model::{BeatPosition, ChordDiagram, TrackIndex};
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/note_lengths.gp");
    let place = |harness: &Harness<'static, GuitarScoreApp>| -> BeatPosition {
        let editor = harness.state().document().unwrap().editor();
        editor.cursor().position()
    };
    let chords = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<(String, usize)> {
        let document = harness.state().document().unwrap();
        let used = document.song().chords_used(TrackIndex::new(0));
        let count = |chord: gscore_model::UsedChord| (chord.diagram.name, chord.places.len());
        used.into_iter().map(count).collect()
    };
    let open = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("Chord diagram…").scroll_to_me();
        harness.run();
        harness.get_by_label("Chord diagram…").click();
        harness.run();
    };
    let put = |harness: &mut Harness<'static, GuitarScoreApp>, name: &str, shape: &[i8]| {
        let command = Command::SetChordDiagram {
            at: place(harness),
            diagram: Some(ChordDiagram::of_shape(name, shape)),
        };
        let document = harness.state_mut().document_mut().unwrap();
        document.editor_mut().execute_command(command).unwrap();
        harness.key_press(egui::Key::ArrowRight);
        harness.run();
    };
    put(&mut harness, "Am", &[-1, 0, 2, 2, 1, 0]);
    put(&mut harness, "F", &[1, 3, 3, 2, 1, 1]);
    put(&mut harness, "G7", &[3, 5, 3, 4, 3, 3]);
    // One click puts a chord on the beat.
    open(&mut harness);
    harness.snapshot("chord_window_used");
    // Folded away, also the next time.
    harness.get_by_label("Chords of this track").click();
    harness.run();
    assert!(harness.query_by_label("Use Am x02210").is_none());
    assert!(harness.state().settings().chords_folded);
    // The same window, only narrower: another one would fade in anew.
    let field = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("Chord name").rect().left()
    };
    let before = field(&harness);
    harness.snapshot("chord_window_folded");
    harness.get_by_label("Chords of this track").click();
    harness.run();
    assert!((field(&harness) - before).abs() < 0.5);
    harness.get_by_label("Use Am x02210").click();
    harness.run();
    assert!(
        harness.query_by_label("Apply").is_none(),
        "the window closed"
    );
    let named = |name: &str, count: usize| (name.to_owned(), count);
    let three = [named("Am", 2), named("F", 1), named("G7", 1)];
    assert_eq!(chords(&harness), three);
    // Applying a change is for this beat; the button is for both, and one step back.
    open(&mut harness);
    harness.get_by_label("Shape 577555").click();
    harness.run();
    harness.get_by_label("Change all 2 places").click();
    harness.run();
    assert_eq!(chords(&harness), three);
    let shape = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let used = document.song().chords_used(TrackIndex::new(0));
        used[0].diagram.shape()
    };
    assert_eq!(shape(&harness), [5, 7, 7, 5, 5, 5]);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(shape(&harness), [-1, 0, 2, 2, 1, 0]);
    assert_eq!(chords(&harness), three);
    // All of them at the top of the score.
    let command = {
        let document = harness.state().document().unwrap();
        let mut setup = document.song().page_setup();
        setup.chord_list = true;
        Command::SetPageSetup { setup }
    };
    let document = harness.state_mut().document_mut().unwrap();
    document.editor_mut().execute_command(command).unwrap();
    harness.run();
    harness.snapshot("chord_list");
}

#[test]
fn a_chord_is_named_and_a_shape_chosen() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/note_lengths.gp");
    // On to a rest.
    for _ in 0..200 {
        if beat_notes(&harness).is_empty() {
            break;
        }
        harness.key_press(egui::Key::ArrowRight);
        harness.run();
    }
    assert!(beat_notes(&harness).is_empty());
    let open = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("Chord diagram…").scroll_to_me();
        harness.run();
        harness.get_by_label("Chord diagram…").click();
        harness.run();
    };
    open(&mut harness);
    // The name has the keyboard, and Enter takes the easiest shape with its notes.
    harness.get_by_label("Chord name").type_text("Am7");
    harness.run();
    harness.get_by_label("Shape 575555").click();
    harness.run();
    harness.snapshot("chord_window");
    // Listen plays the chord and leaves the score alone.
    harness.get_by_label("Listen").click();
    harness.run();
    let state = harness.state();
    let heard = state.playback().previewing()
        // Where there is no sound device, it says so.
        || state.status().is_some_and(|status| {
            status.starts_with("Loading") || status.starts_with("Cannot listen")
        });
    assert!(heard, "{:?} {:?}", state.status(), state.notice());
    assert!(beat_notes(&harness).is_empty());
    harness.get_by_label("Shape x02010").click();
    harness.run();
    harness.get_by_label("Apply").click();
    harness.run();
    let am7 = vec![(1, 0), (2, 1), (3, 0), (4, 2), (5, 0)];
    let sorted = |harness: &Harness<'static, GuitarScoreApp>| {
        let mut notes = beat_notes(harness);
        notes.sort_unstable();
        notes
    };
    assert_eq!(sorted(&harness), am7);
    let diagram = |harness: &Harness<'static, GuitarScoreApp>| {
        let editor = harness.state().document().unwrap().editor();
        let beat = editor.song().beat(editor.cursor().position()).unwrap();
        beat.chord_diagram().map(|diagram| diagram.name)
    };
    assert_eq!(diagram(&harness).as_deref(), Some("Am7"));

    // A beat with notes keeps them, unless they are to be written.
    open(&mut harness);
    harness.get_by_label("Shape 575555").click();
    harness.run();
    harness.get_by_label("Apply").click();
    harness.run();
    assert_eq!(sorted(&harness), am7);
    open(&mut harness);
    harness
        .get_by_label("Change the notes in the tab, too")
        .click();
    harness.run();
    harness.get_by_label("Apply").click();
    harness.run();
    let barre = vec![(1, 5), (2, 5), (3, 5), (4, 5), (5, 7), (6, 5)];
    assert_eq!(sorted(&harness), barre);
    // One step back each.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(sorted(&harness), am7);

    // The diagram is a barre chord now, and the notes are not: the window says so, and a click
    // on the diagram opens it.
    open(&mut harness);
    harness.get_by_label("Shape 575555").click();
    harness.run();
    harness.get_by_label("Apply").click();
    harness.run();
    harness
        .get_by_label_contains("Edit the chord diagram")
        .click();
    harness.run();
    assert!(
        harness
            .query_by_label("The tab plays x02010 here.")
            .is_some()
    );
    harness.snapshot("chord_window_differs");
    harness.get_by_label("Take the notes of the tab").click();
    harness.run();
    // The fingers in the dots, one of them changed.
    harness.get_by_label("Fingers").click();
    harness.run();
    let grid = harness.get_by_label("Chord diagram grid").rect();
    let dot = grid.min + egui::vec2(34.0 + 2.0 * 30.0, 26.0 + 1.5 * 34.0);
    harness.hover_at(dot);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: dot,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();
    harness.snapshot("chord_window_fingers");
    harness.get_by_label("Functions").click();
    harness.run();
    assert!(
        harness
            .query_by_label("The tab plays x02010 here.")
            .is_none()
    );

    // A chord note by note, of which shapes without the root are wanted.
    harness.get_by_label("Note b9").click();
    harness.run();
    harness
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Voicing")
        .click();
    harness.run();
    harness.get_by_label("Rootless").click();
    harness.run();
    assert!(
        harness
            .query_by_label_contains("shapes for Am7(b9)")
            .is_some()
    );
    harness.snapshot("chord_window_rootless");
}

#[test]
fn selected_single_notes_are_put_together_into_a_chord() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/note_lengths.gp");
    let press = |harness: &mut Harness<'static, GuitarScoreApp>, key: egui::Key, times: usize| {
        for _ in 0..times {
            harness.key_press(key);
            harness.run();
        }
    };
    for _ in 0..200 {
        if beat_notes(&harness).is_empty() {
            break;
        }
        press(&mut harness, egui::Key::ArrowRight, 1);
    }
    // A, E and C on three strings, one after the other, in three empty bars.
    let first = harness.state().document().unwrap().editor().cursor();
    press(&mut harness, egui::Key::ArrowDown, 4);
    press(&mut harness, egui::Key::Num0, 1);
    press(&mut harness, egui::Key::ArrowRight, 1);
    press(&mut harness, egui::Key::ArrowUp, 1);
    press(&mut harness, egui::Key::Num2, 1);
    press(&mut harness, egui::Key::ArrowRight, 1);
    press(&mut harness, egui::Key::ArrowUp, 2);
    press(&mut harness, egui::Key::Num1, 1);
    assert_eq!(beat_notes(&harness), [(2, 1)]);
    for _ in 0..2 {
        harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowLeft);
        harness.run();
    }
    harness.get_by_label("Chord diagram…").scroll_to_me();
    harness.run();
    harness.get_by_label("Chord diagram…").click();
    harness.run();
    // Read as a C chord, then as it was found.
    harness.get_by_label("Read as C6/A").click();
    harness.run();
    harness.get_by_label("Jazz symbols").click();
    harness.run();
    // Over the open string's circle.
    let grid = harness.get_by_label("Chord diagram grid").rect();
    harness.hover_at(grid.min + egui::vec2(64.0, 11.0));
    harness.run();
    harness.snapshot("chord_window_arpeggio");
    harness.get_by_label("Jazz symbols").click();
    harness.run();
    // Any root can be chosen.
    harness
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Root")
        .click();
    harness.run();
    harness.get_by_label("Bb").click();
    harness.run();
    assert!(harness.query_by_label_contains("Read as Bb").is_some());
    harness.get_by_label("Read as Am").click();
    harness.run();
    // The other tab has the same chord and diagram.
    harness.get_by_label("Build it").click();
    harness.run();
    assert!(harness.query_by_label_contains("shapes for Am").is_some());
    harness.get_by_label("Apply").click();
    harness.run();
    let editor = harness.state().document().unwrap().editor();
    let beat = editor.song().beat(first.position()).unwrap();
    let diagram = beat.chord_diagram().unwrap();
    assert_eq!(diagram.name, "Am");
    let frets: Vec<i8> = diagram.frets.iter().map(|(_, fret)| *fret).collect();
    assert_eq!(frets, [-1, 0, 2, -1, 1, -1]);
    assert_eq!(beat.notes().count(), 1, "the arpeggio stays as it is");
}

/// Colors behind the notes: the note under the cursor alone, a selection's beats whole. The
/// same color again and the crossed-out tile take them away, the switch hides them.
#[test]
fn notes_and_selected_bars_are_highlighted() {
    use gscore_model::{Highlight, MeasureIndex};
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).scroll_to_me();
        harness.run();
        harness.get_by_label(label).click();
        harness.run();
    };
    // A color is in the list that the palette opens.
    let choose = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        click(harness, "Highlight");
        harness.get_by_label(label).click();
        harness.run();
    };
    // The colors of the first bar's beats, and of the cursor's note.
    let beats = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<Option<Highlight>> {
        let document = harness.state().document().unwrap();
        let cursor = document.editor().cursor();
        let bar = document.song().measure_at(cursor.position()).unwrap();
        let voice = bar.voice(cursor.voice).unwrap();
        voice.beats().map(|beat| beat.highlight()).collect()
    };
    let note = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        let beat = document.song().beat(document.editor().cursor().position());
        beat.unwrap().notes().next().unwrap().highlight()
    };
    let select = |harness: &mut Harness<'static, GuitarScoreApp>, on: bool| {
        let bar = MeasureIndex::new(0);
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        let track = Some(editor.cursor().track);
        editor.set_selection(on.then_some(gscore_edit::Selection::Measures {
            anchor: bar,
            focus: bar,
            track,
        }));
        harness.run();
    };

    // The cursor goes to the beat's note, on the lowest string.
    for _ in 0..5 {
        harness.key_press(egui::Key::ArrowDown);
        harness.run();
    }
    choose(&mut harness, "Highlight red");
    assert_eq!(note(&harness), Some(Highlight::Red));
    assert!(beats(&harness).iter().all(Option::is_none));
    choose(&mut harness, "Highlight red");
    assert_eq!(note(&harness), None, "the same color takes it away");
    choose(&mut harness, "Highlight red");

    select(&mut harness, true);
    choose(&mut harness, "Highlight yellow");
    assert!(
        beats(&harness)
            .iter()
            .all(|own| *own == Some(Highlight::Yellow))
    );
    assert_eq!(note(&harness), Some(Highlight::Red), "its own color stays");
    select(&mut harness, false);
    harness.snapshot("highlights");

    click(&mut harness, "Highlight");
    harness.snapshot("highlight_menu");
    harness.key_press(egui::Key::Escape);
    harness.run();
    // The switch hides them; a new color shows them again.
    choose(&mut harness, "Show highlights");
    harness.snapshot("highlights_hidden");
    select(&mut harness, true);
    choose(&mut harness, "Highlight green");
    assert!(
        beats(&harness)
            .iter()
            .all(|own| *own == Some(Highlight::Green))
    );
    select(&mut harness, false);
    harness.snapshot("highlights_shown_again");
    select(&mut harness, true);
    choose(&mut harness, "Remove highlight");
    assert!(beats(&harness).iter().all(Option::is_none));
    assert_eq!(note(&harness), None);
    undo(&mut harness);
    assert_eq!(note(&harness), Some(Highlight::Red), "one undo step");
}
