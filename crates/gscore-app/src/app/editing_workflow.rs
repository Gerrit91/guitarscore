//! Drive keyboard edits through the UI and observe the sequence handed to the player.

use super::{Document, GuitarScoreApp, Keymap, Settings};
use egui::{Event, Key, Modifiers};
use gscore_edit::{BeatSpot, Selection};
use gscore_model::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, Song, StaffIndex, StringNumber, TrackIndex,
    VoiceIndex, differences, testing,
};
use gscore_play::{MidiEvent, PPQ};

fn at(track: usize, beat: usize) -> BeatPosition {
    BeatPosition {
        track: TrackIndex::new(track),
        staff: StaffIndex::new(0),
        measure: MeasureIndex::new(0),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(beat),
    }
}

fn set_fret(song: &mut Song, position: BeatPosition, fret: u8) {
    let _ = song
        .set_note(
            position,
            StringNumber::new(1).unwrap(),
            Fret::new(fret).unwrap(),
        )
        .unwrap();
}

fn select_second(app: &mut GuitarScoreApp) {
    let at = at(0, 1);
    let spot = BeatSpot {
        measure: at.measure,
        beat: at.beat,
    };
    let editor = app.document_mut().unwrap().editor_mut();
    // End the previous digit entry as a click on the beat would.
    editor.set_cursor(editor.cursor());
    editor.set_selection(Some(Selection::Beats {
        staff: at.staff,
        track: at.track,
        voice: at.voice,
        anchor: spot,
        focus: spot,
    }));
}

fn digit(harness: &mut egui_kittest::Harness<'static, GuitarScoreApp>, text: &str) {
    let key = Key::from_name(text).unwrap();
    harness.event(Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    harness.event(Event::Text(text.into()));
    harness.run();
}

#[test]
fn command_palette_runs_commands_with_values() {
    let mut song = testing::song(&[testing::GUITAR_6], 4).unwrap();
    let third_bar = BeatPosition {
        measure: MeasureIndex::new(2),
        ..at(0, 0)
    };
    set_fret(&mut song, third_bar, 4);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "edit.gp".into(),
                song.clone(),
                gscore_session::FileFormat::Gp,
            ));
            app
        });
    harness.run();
    let mut run = |line: &str| {
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        harness.run();
        harness.event(Event::Text(line.into()));
        harness.run();
        harness.key_press(Key::Enter);
        harness.run();
        let state = harness.state();
        assert!(state.command_palette.is_none(), "{line} did not run");
        assert_eq!(state.notice, None, "{line}");
        let document = state.document().unwrap();
        (document.song().clone(), document.editor().cursor())
    };
    let (_, cursor) = run("bar 3");
    assert_eq!(cursor.measure.get(), 2);
    let (bent, _) = run("bend full");
    assert_ne!(differences(&song, &bent), []);
    let (repeated, _) = run("repeat 10");
    let repeat = repeated.repeat(cursor.measure).unwrap();
    assert_eq!((repeat.start, repeat.end_repeats), (true, Some(9)));
    // Enter on a command without its value goes on in the field.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    harness.run();
    harness.event(Event::Text("bend by".into()));
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    // It asks for its value; Backspace in the empty field goes back to the search.
    harness.key_press(Key::Backspace);
    harness.run();
    for _ in 0.."bend by".len() {
        harness.key_press(Key::Backspace);
    }
    harness.run();
    harness.event(Event::Text("bar".into()));
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    harness.event(Event::Text("2".into()));
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert!(harness.state().command_palette.is_none());
    let cursor = harness.state().document().unwrap().editor().cursor();
    assert_eq!(cursor.measure.get(), 1);
}

#[test]
fn command_palette_goes_to_places_songs_and_windows() {
    let mut song = testing::song(&[testing::GUITAR_6, testing::BASS_4], 6).unwrap();
    set_fret(&mut song, at(0, 0), 4);
    let _ = gscore_edit::Command::SetSection {
        measure: MeasureIndex::new(3),
        title: "Chorus".into(),
        color: gscore_model::Section::DEFAULT_COLOR,
    }
    .apply(&mut song)
    .unwrap();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback.use_test_player();
            for name in ["other.gp", "edit.gp"] {
                app.push_tab(Document::new(
                    name.into(),
                    song.clone(),
                    gscore_session::FileFormat::Gp,
                ));
            }
            app
        });
    harness.run();
    type App = egui_kittest::Harness<'static, GuitarScoreApp>;
    let bar = |harness: &App| {
        let document = harness.state().document().unwrap();
        document.editor().cursor().measure.get()
    };
    let search = |harness: &mut App, text: &str| {
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        harness.run();
        harness.event(Event::Text(text.into()));
        harness.run();
    };
    let press = |harness: &mut App, key| {
        harness.key_press(key);
        harness.run();
    };
    // A place shows in the score while it is chosen; Escape goes back, Enter stays.
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor.toggle_cursor(gscore_edit::Cursor {
        string: 2,
        ..editor.cursor()
    });
    let cursors = editor.cursors();
    assert_eq!(cursors.len(), 2);
    editor
        .perform(
            gscore_edit::Action::Plain(gscore_edit::ActionId::SelectBeat),
            0,
        )
        .unwrap();
    assert!(editor.cursors_take_beats());
    search(&mut harness, "@chor");
    assert_eq!(bar(&harness), 3);
    press(&mut harness, Key::Escape);
    assert_eq!(bar(&harness), 0);
    assert_eq!(
        harness.state().document().unwrap().editor().cursors(),
        cursors
    );
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursors_take_beats()
    );
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .keep_one_cursor();
    for (typed, there) in [
        ("@chrs", 3),
        (":2", 1),
        (":+3", 4),
        (":-1", 3),
        ("go: bar 6", 3),
    ] {
        search(&mut harness, typed);
        if typed.starts_with("go") {
            // Not a value: the group's rows only.
            press(&mut harness, Key::Escape);
        } else {
            press(&mut harness, Key::Enter);
        }
        assert_eq!(bar(&harness), there, "{typed}");
    }
    let song_before = harness.state().document().unwrap().song().clone();
    assert_eq!(
        differences(&song, &song_before),
        [],
        "looking changes nothing"
    );
    // The bend's editor stands under its values.
    search(&mut harness, ":1");
    press(&mut harness, Key::Enter);
    search(&mut harness, "note effect: bend by");
    press(&mut harness, Key::Enter);
    press(&mut harness, Key::ArrowUp);
    press(&mut harness, Key::Enter);
    let editing = |harness: &App| {
        let app = harness.state();
        let tab = app.tabs.get(app.active).unwrap();
        tab.edit_palette.effects.is_editing()
    };
    assert!(editing(&harness), "the bend editor opened");
    press(&mut harness, Key::Escape);
    // "change tempo" sets one; removing one is not the first thing offered.
    search(&mut harness, "change tempo");
    press(&mut harness, Key::Enter);
    harness.event(Event::Text("90".into()));
    harness.run();
    press(&mut harness, Key::Enter);
    let song_now = harness.state().document().unwrap().song();
    assert_eq!(song_now.tempo(), 90);
    search(&mut harness, "tuner");
    press(&mut harness, Key::Enter);
    assert!(harness.state().tuner.is_some());
    harness.state_mut().tuner = None;
    harness.run();
    search(&mut harness, "transpose");
    press(&mut harness, Key::Enter);
    assert!(harness.state().transpose.is_some());
    harness.state_mut().transpose = None;
    harness.run();
    // This tab is found too, by its file's name; choosing it changes nothing.
    let tabs = |harness: &App| {
        use egui_kittest::kittest::Queryable as _;
        let rows = harness.query_all_by_label_contains("Go: ");
        rows.count()
    };
    search(&mut harness, "edit.gp");
    assert_eq!(tabs(&harness), 1, "the tab in front is found");
    press(&mut harness, Key::Enter);
    assert_eq!(harness.state().active, 1);
    // What ran is kept with the settings; places and songs are not.
    let recent = &harness.state().settings().recent_commands;
    assert_eq!(
        recent.first().map(String::as_str),
        Some("window Transpose…")
    );
    assert!(
        recent.iter().any(|saved| saved == "action toggle_bend"),
        "{recent:?}"
    );
    for saved in recent {
        let choice = super::command_palette::Choice::from_saved(saved).unwrap();
        assert_eq!(choice.saved().as_ref(), Some(saved));
    }
    // A song without a video says so; the menu's other switches are there too.
    let video = super::command_windows::Window::Video;
    let snapshot = {
        let song = harness.state().document().unwrap().song();
        super::edit_palette::PaletteSnapshot::of(
            song,
            gscore_edit::Cursor::start(TrackIndex::new(0)),
            None,
        )
    };
    let off = harness.state().window_off(video, Some(&snapshot));
    assert_eq!(off, Some("Link a video first"));
    search(&mut harness, "dark score");
    press(&mut harness, Key::Enter);
    assert_eq!(harness.state().view.theme, crate::state::ThemeChoice::Dark);
    // The toolbar's switches, and the track's.
    use super::command_windows::Window as Switch;
    for (typed, switch) in [
        ("return on stop", Switch::ReturnOnStop),
        ("metronome on", Switch::Metronome),
        ("count-in", Switch::CountIn),
        ("count-in always", Switch::CountInFourFour),
        ("mute track", Switch::Mute),
        ("solo track", Switch::Solo),
        ("volume automation", Switch::VolumeLane),
        ("tempo automation", Switch::TempoLane),
    ] {
        let before = harness.state().window_is_on(switch).unwrap();
        search(&mut harness, typed);
        press(&mut harness, Key::Enter);
        let now = harness.state().window_is_on(switch);
        assert_eq!(now, Some(!before), "{typed}");
    }
    // The shown track moves, and stays the shown one.
    let names = |harness: &App| -> Vec<String> {
        let song = harness.state().document().unwrap().song();
        song.tracks().map(|track| track.name().to_owned()).collect()
    };
    let before = names(&harness);
    search(&mut harness, "move track down");
    press(&mut harness, Key::Enter);
    assert_eq!(names(&harness), [before[1].clone(), before[0].clone()]);
    assert_eq!(harness.state().tabs[1].track, 1);
    search(&mut harness, "move track up");
    press(&mut harness, Key::Enter);
    assert_eq!(names(&harness), before);
    // A tone preset: by its name, or from the list of the command.
    let tone = |harness: &App| harness.state().sound_panel(0).unwrap().tone_name;
    let before = tone(&harness);
    search(&mut harness, "tone preset");
    press(&mut harness, Key::Enter);
    press(&mut harness, Key::ArrowDown);
    press(&mut harness, Key::ArrowDown);
    press(&mut harness, Key::Enter);
    assert!(harness.state().command_palette.is_none());
    assert_ne!(tone(&harness), before, "another tone plays the track");
    // The other tab, by its name.
    assert_eq!(harness.state().active, 1);
    search(&mut harness, "other.gp");
    press(&mut harness, Key::Enter);
    assert_eq!(harness.state().active, 0);
}

/// A value is shown in the score while it is chosen; only Enter makes the edit.
#[test]
fn command_values_show_in_the_score_before_they_are_chosen() {
    let mut song = testing::song(&[testing::GUITAR_6], 4).unwrap();
    set_fret(&mut song, at(0, 0), 4);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 900.0))
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "edit.gp".into(),
                song.clone(),
                gscore_session::FileFormat::Gp,
            ));
            app
        });
    harness.run();
    type App = egui_kittest::Harness<'static, GuitarScoreApp>;
    let search = |harness: &mut App, text: &str| {
        harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        harness.run();
        harness.event(Event::Text(text.into()));
        harness.run();
    };
    let tempo = |harness: &App| {
        let document = harness.state().document().unwrap();
        (document.shown_song().tempo(), document.song().tempo())
    };
    let before = song.tempo();
    // Opening the palette and commands without a value change nothing. Ctrl+Space opens it
    // too, without playing or typing a space.
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Space);
    harness.run();
    assert!(harness.state().command_palette.is_some());
    assert_ne!(
        harness.state().playback.state(),
        gscore_play::PlayState::Playing
    );
    assert!(!harness.state().document().unwrap().is_previewing());
    harness.event(Event::Text("volume 40".into()));
    harness.run();
    assert!(!harness.state().document().unwrap().is_previewing());
    harness.key_press(Key::Escape);
    harness.run();
    search(&mut harness, "tempo 90");
    assert_eq!(tempo(&harness), (90, before));
    harness.event(Event::Text("0".into()));
    harness.run();
    assert_eq!(tempo(&harness), (900, before), "it follows the typing");
    harness.key_press(Key::Escape);
    harness.run();
    let document = harness.state().document().unwrap();
    assert!(!document.is_previewing());
    assert_eq!(differences(&song, document.song()), []);
    assert_eq!(document.editor().undo_depth(), 0);
    assert_eq!(document.editor().revision(), 0);
    // An effect that is only on or off shows too, both ways, and commands that are no
    // effect do not.
    for on in [true, false] {
        search(&mut harness, "palm mute");
        let document = harness.state().document().unwrap();
        let shown = document.shown_song().clone();
        assert_ne!(differences(document.song(), &shown), [], "{on}");
        harness.key_press(Key::Enter);
        harness.run();
        let document = harness.state().document().unwrap();
        assert_eq!(differences(&shown, document.song()), []);
        assert_eq!(differences(&song, document.song()).is_empty(), !on);
    }
    for line in ["delete bar", "cut", "bend"] {
        search(&mut harness, line);
        let document = harness.state().document().unwrap();
        assert!(!document.is_previewing(), "{line}");
        assert!(!harness.state().tabs[0].edit_palette.effects.is_editing());
        harness.key_press(Key::Escape);
        harness.run();
    }
    // The arrow keys go through the values; the palette makes way for the bar at the top.
    harness.state_mut().view_mut().score_view = crate::state::ScoreView::ScreenVertical;
    harness.run();
    search(&mut harness, "bend by");
    harness.key_press(Key::Enter);
    harness.run();
    let first = harness.state().document().unwrap().shown_song().clone();
    harness.key_press(Key::ArrowDown);
    harness.run();
    let second = harness.state().document().unwrap().shown_song().clone();
    assert_ne!(differences(&song, &first), []);
    assert_ne!(differences(&first, &second), []);
    let palette = harness
        .ctx
        .memory(|memory| memory.area_rect(egui::Id::unique("command-palette")))
        .unwrap();
    let beat = harness.state().tabs[0].cursor_on_screen.unwrap();
    assert!(!palette.intersects(beat), "{palette:?} covers {beat:?}");
    harness.key_press(Key::Escape);
    harness.run();
    // Enter makes the edit shown, as one step.
    search(&mut harness, "bend 1/2");
    let document = harness.state().document().unwrap();
    let shown = document.shown_song().clone();
    assert_ne!(differences(&song, &shown), []);
    assert_eq!(differences(&song, document.song()), []);
    harness.key_press(Key::Enter);
    harness.run();
    let document = harness.state().document().unwrap();
    assert!(!document.is_previewing());
    assert_eq!(differences(&shown, document.song()), []);
    assert_eq!(document.editor().undo_depth(), 3);
}

/// Escape closes every window the menus, tiles and the palette open.
#[test]
fn command_windows_all_close_with_escape() {
    use super::command_windows::Window;
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    use gscore_edit::{Action, ActionId};
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    set_fret(&mut song, at(0, 0), 4);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "edit.gp".into(),
                song.clone(),
                gscore_session::FileFormat::Gp,
            ));
            app
        });
    harness.run_steps(3);
    type App = egui_kittest::Harness<'static, GuitarScoreApp>;
    // The close buttons of windows ("Close Tuner"); the app's own and the tab's are there
    // from the start.
    let buttons = |harness: &App| -> Vec<String> {
        let found = harness.query_all_by_label_contains("Close ");
        found
            .filter_map(|node| node.accesskit_node().label())
            .collect()
    };
    let own = buttons(&harness);
    let open = |harness: &App| -> Vec<String> {
        let mut found = buttons(harness);
        found.retain(|label| !own.contains(label));
        found
    };
    let mut opened = 0;
    let mut stuck = Vec::new();
    let mut check = |harness: &mut App, name: String| {
        harness.run_steps(3);
        if open(harness).is_empty() {
            return;
        }
        opened += 1;
        // A field may take the first one for itself.
        for _ in 0..2 {
            if !open(harness).is_empty() {
                harness.key_press(Key::Escape);
                harness.run_steps(3);
            }
        }
        if !open(harness).is_empty() {
            stuck.push(name);
            for label in open(harness) {
                harness.get_by_label(&label).click();
            }
            harness.run_steps(3);
        }
    };
    for window in Window::all() {
        // These ask the system for a file, or the network.
        if matches!(
            window,
            Window::ImportMidi
                | Window::ImportMusicXml
                | Window::ImportTuxGuitar
                | Window::Export(_)
                | Window::Compare
                | Window::LinkAudio
                | Window::Updates
                | Window::Monitor
                | Window::ShareLink
        ) {
            continue;
        }
        let ctx = harness.ctx.clone();
        let app = harness.state_mut();
        let snapshot = {
            let document = app.document().unwrap();
            let cursor = document.editor().cursor();
            super::edit_palette::PaletteSnapshot::of(document.song(), cursor, None)
        };
        if !app.has_window(window) || app.window_off(window, Some(&snapshot)).is_some() {
            continue;
        }
        app.open_window(window, Some(&snapshot), &ctx);
        check(&mut harness, format!("{window:?}"));
    }
    for id in [
        ActionId::ToggleBend,
        ActionId::ToggleWhammy,
        ActionId::GraceNote,
        ActionId::TrillOther,
        ActionId::TremoloOther,
        ActionId::EditBarre,
        ActionId::ToggleRasgueado,
        ActionId::EditLeftFinger,
        ActionId::EditRightFinger,
        ActionId::ToggleBrushDown,
        ActionId::ToggleArpeggioDown,
        ActionId::EditChordDiagram,
        ActionId::EditLyrics,
        ActionId::EditBeatText,
        ActionId::EditSection,
        ActionId::KeySignature,
        ActionId::TimeSignature,
        ActionId::Fermata,
        ActionId::TupletOther,
        ActionId::SoundAutomation,
        ActionId::AddTrack,
        ActionId::ShowHistory,
        ActionId::NewSong,
        ActionId::Print,
        ActionId::OpenSettings,
    ] {
        let ctx = harness.ctx.clone();
        harness.state_mut().perform_action(Action::Plain(id), &ctx);
        check(&mut harness, format!("{id:?}"));
    }
    assert!(opened > 30, "only {opened} windows opened");
    assert_eq!(stuck, Vec::<String>::new(), "Escape does not close these");
}

#[test]
fn command_palette_keeps_typing_out_of_the_score_and_dynamics_undo() {
    let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    set_fret(&mut song, at(0, 0), 4);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "edit.gp".into(),
                song.clone(),
                gscore_session::FileFormat::Gp,
            ));
            app
        });
    harness.run();
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    digit(&mut harness, "7");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(harness.state().command_palette.is_none());
    assert_eq!(
        differences(&song, harness.state().document().unwrap().song()),
        []
    );

    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    harness.run();
    harness.event(Event::Text("ff".into()));
    harness.run();
    harness.key_press(Key::Tab);
    harness.run();
    assert!(harness.state().command_palette.is_some());
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .dynamic_at(at(0, 0)),
        gscore_model::Dynamic::Ff
    );
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        differences(&song, harness.state().document().unwrap().song()),
        []
    );
    // The last choice comes first when the search is empty.
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .dynamic_at(at(0, 0)),
        gscore_model::Dynamic::Ff
    );
}

#[test]
fn the_selected_edit_reaches_playback_after_undo_and_redo() {
    let mut expected = testing::song(&[testing::GUITAR_6, testing::BASS_4], 1).unwrap();
    set_fret(&mut expected, at(1, 0), 4);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                None,
                Keymap::default(),
                None,
                Settings::default(),
                None,
            );
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "edit.gp".into(),
                expected.clone(),
                gscore_session::FileFormat::Gp,
            ));
            app
        });
    let check = |app: &GuitarScoreApp, expected: &Song| {
        assert_eq!(differences(expected, app.document().unwrap().song()), []);
    };
    harness.run();
    digit(&mut harness, "3");
    set_fret(&mut expected, at(0, 0), 3);
    check(harness.state(), &expected);
    harness.key_press(Key::ArrowRight);
    harness.step();
    digit(&mut harness, "5");
    set_fret(&mut expected, at(0, 1), 5);
    check(harness.state(), &expected);
    select_second(harness.state_mut());
    digit(&mut harness, "7");
    let mut edited = expected.clone();
    set_fret(&mut edited, at(0, 1), 7);
    check(harness.state(), &edited);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Z);
    harness.step();
    check(harness.state(), &expected);
    harness.key_press_modifiers(Modifiers::COMMAND, Key::Y);
    harness.step();
    check(harness.state(), &edited);

    // Keep the cursor on beat one to distinguish a selection start from a cursor start.
    let app = harness.state_mut();
    let editor = app.document_mut().unwrap().editor_mut();
    editor.set_cursor(gscore_edit::Cursor {
        beat: BeatIndex::new(0),
        ..editor.cursor()
    });
    select_second(app);
    app.set_loop_selection(true);
    harness.key_press(Key::Space);
    harness.step();
    let app = harness.state_mut();
    let tab = app.tabs.first_mut().unwrap();
    let timeline = tab.document.timeline().unwrap();
    let quarter = u64::from(PPQ);
    assert_eq!(
        tab.loop_range(tab.document.song(), &timeline),
        Some((quarter, 2 * quarter))
    );
    let (sequence, start) = app
        .playback
        .test_playing()
        .expect("playing through the test player");
    assert_eq!(start, quarter);
    let keys: Vec<_> = sequence
        .events
        .iter()
        .filter_map(|event| match event.event {
            MidiEvent::NoteOn { key, .. } if event.track == 0 && event.tick == start => Some(key),
            _ => None,
        })
        .collect();
    assert_eq!(keys, [71], "first string at fret seven");
}

#[test]
fn the_rasgueado_window_plays_a_pattern_and_takes_it_on_a_double_click() {
    use egui_kittest::kittest::Queryable;
    use gscore_edit::{Action, ActionId};
    let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    set_fret(&mut song, at(0, 0), 4);
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        // Short frames: the two clicks must land within egui's double-click window.
        .with_step_dt(1.0 / 120.0)
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "edit.gp".into(),
                song.clone(),
                gscore_session::FileFormat::Gp,
            ));
            app
        });
    harness.run();
    let ctx = harness.ctx.clone();
    let open = Action::Plain(ActionId::ToggleRasgueado);
    harness.state_mut().perform_action(open, &ctx);
    harness.run();
    for (pattern, strikes) in [("peami", 5), ("ii", 2)] {
        harness.get_by_label(pattern).click();
        harness.run();
        harness.get_by_label("Listen").click();
        harness.run();
        let excerpt = harness.state().playback.preview_sequence().unwrap();
        let events = excerpt.events.iter();
        let ons = events.filter(
            |event| matches!(event.event, MidiEvent::NoteOn { velocity, .. } if velocity > 0),
        );
        assert_eq!(ons.count(), strikes, "{pattern}");
    }
    let now = harness.state().document().unwrap().song();
    assert_eq!(differences(&song, now), [], "listening changes nothing");
    // The clicks before are long over: these two are no triple click.
    harness.run_steps(120);
    harness.get_by_label("peami").click();
    harness.get_by_label("peami").click();
    harness.run();
    let song = harness.state().document().unwrap().song();
    let pattern = song.beat(at(0, 0)).unwrap().rasgueado();
    assert_eq!(pattern, Some(gscore_model::Rasgueado::Peami));
    assert!(harness.query_by_label("peami").is_none(), "it is closed");
}

/// While the song plays, Left and Right move the playback a bar, in the order the bars are
/// played; the song is not edited. Stopped, they move the cursor.
#[test]
fn the_arrow_keys_move_the_playback_by_bars() {
    // Bars 1 and 2 are played twice: 1 2 1 2 3 4.
    let song = testing::song_with_repeats(4, &[(0, true, -1, 0), (1, false, 1, 0)]).unwrap();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                None,
                Keymap::default(),
                None,
                Settings::default(),
                None,
            );
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "bars.gp".into(),
                song.clone(),
                gscore_session::FileFormat::Gp,
            ));
            app
        });
    harness.run();
    harness.key_press(Key::ArrowRight);
    harness.step();
    let cursor = |app: &GuitarScoreApp| {
        let cursor = app.document().unwrap().editor().cursor();
        (cursor.measure.get(), cursor.beat.get())
    };
    assert_eq!(cursor(harness.state()), (0, 1), "stopped: the next beat");

    harness.key_press(Key::Space);
    harness.step();
    let bar = 4 * u64::from(PPQ);
    let at = |app: &GuitarScoreApp| app.playback.test_playing().expect("it plays").1;
    let mut press = |key: Key, wanted: u64, measure: usize| {
        harness.key_press(key);
        harness.step();
        assert_eq!(at(harness.state()), wanted * bar);
        assert_eq!(cursor(harness.state()), (measure, 0));
    };
    press(Key::ArrowRight, 1, 1);
    // On into the second pass, not back to the first one's bar 3.
    press(Key::ArrowRight, 2, 0);
    press(Key::ArrowRight, 3, 1);
    press(Key::ArrowRight, 4, 2);
    press(Key::ArrowLeft, 3, 1);
    press(Key::ArrowRight, 4, 2);
    press(Key::ArrowRight, 5, 3);
    // The last bar plays on.
    press(Key::ArrowRight, 5, 3);
    for left in (0..5).rev() {
        press(
            Key::ArrowLeft,
            left,
            [0, 1, 0, 1, 2][usize::try_from(left).unwrap()],
        );
    }
    press(Key::ArrowLeft, 0, 0);
    let after = harness.state().document().unwrap();
    assert_eq!(differences(&song, after.song()), [], "nothing was edited");
    // From within a bar, once the player has taken the last jump over.
    let app = harness.state_mut();
    app.bar_step = None;
    app.playback.test_advance(bar + bar / 2);
    harness.key_press(Key::ArrowRight);
    harness.step();
    assert_eq!(at(harness.state()), 2 * bar);
}

/// With other staves, or the page seen another way, everything is somewhere else: the view goes
/// to the cursor's line, the first in it.
#[test]
fn the_view_follows_the_cursor_to_other_staves() {
    use crate::state::ScoreView;
    use gscore_model::TrackStaves;
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/basic/staff.gp");
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1200.0, 700.0))
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(path.into())));
    let started = crate::Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed().as_secs() < 30, "opening timed out");
        harness.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let page = |harness: &egui_kittest::Harness<'static, GuitarScoreApp>| {
        egui_kittest::kittest::Queryable::get_by_label(harness, "Score page")
            .rect()
            .top()
    };
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let first = editor.cursor();
    let bars = editor.song().measure_count();
    let show = |harness: &mut egui_kittest::Harness<'static, GuitarScoreApp>, staves| {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        let track = first.track;
        editor
            .execute_command(gscore_edit::Command::SetTrackStaves { track, staves })
            .unwrap();
        harness.run_steps(40);
    };
    // Where the cursor's line is, in points.
    let line = |harness: &egui_kittest::Harness<'static, GuitarScoreApp>| {
        harness.state().tabs[0]
            .cursor_on_screen
            .expect("a cursor")
            .top()
    };
    harness.run_steps(40);
    // At the song's start the title stays in view.
    show(&mut harness, TrackStaves::TAB_ONLY);
    let before = page(&harness);
    show(&mut harness, TrackStaves::NOTATION_ONLY);
    let start = page(&harness);
    assert!(start >= before, "{before} {start}");
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_cursor(gscore_edit::Cursor {
            measure: MeasureIndex::new(bars / 2),
            ..first
        });
    harness.run_steps(40);
    for staves in [
        TrackStaves::NOTATION_AND_TAB,
        TrackStaves::TAB_ONLY,
        TrackStaves::NOTATION_ONLY,
    ] {
        // Scrolled away from it or not.
        harness.key_press(Key::PageUp);
        harness.run_steps(40);
        show(&mut harness, staves);
        let down = line(&harness) - start;
        assert!((0.0..80.0).contains(&down), "{staves:?}: {down}");
    }
    // Seen another way it is in view too; the song is too short there to have it at the top.
    harness.state_mut().view_mut().score_view = ScoreView::ScreenVertical;
    harness.run_steps(40);
    let down = line(&harness) - start;
    assert!((0.0..400.0).contains(&down), "{down}");
    // An edit alone leaves the view alone.
    let there = page(&harness);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor
        .execute_command(gscore_edit::Command::SetTempo { tempo: 77 })
        .unwrap();
    harness.run_steps(40);
    assert!((page(&harness) - there).abs() < 1.0);
}
