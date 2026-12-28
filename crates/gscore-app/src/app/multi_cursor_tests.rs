//! Several cursors on the page: Ctrl+click, what the keys and the palette then change, and
//! the ways back to one cursor.

use egui::{Key, Modifiers, PointerButton, Pos2, vec2};
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use gscore_edit::{Cursor, Selection};
use gscore_model::testing::{self, TestNote};
use gscore_model::{BeatIndex, TrackIndex, TrackStaves, VoiceIndex};

use super::{Document, GuitarScoreApp};

type App = egui_kittest::Harness<'static, GuitarScoreApp>;

/// A bar of four chords on strings 1, 2 and 6, shown as a tab.
fn app() -> App {
    let chord = [
        TestNote::new(6, 3),
        TestNote::new(1, 5),
        TestNote::new(2, 6),
    ];
    let bar = [(4, chord.as_slice()); 4];
    let mut song = testing::song_with_notes(&bar).unwrap();
    let _ = song
        .set_track_staves(TrackIndex::new(0), TrackStaves::NOTATION_AND_TAB)
        .unwrap();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(vec2(1200.0, 700.0))
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "cursors.gp".into(),
                song.clone(),
                gscore_session::FileFormat::Gp,
            ));
            app
        });
    harness.run_steps(3);
    harness
}

fn editor(harness: &App) -> &gscore_edit::TabEditor {
    harness.state().document().unwrap().editor()
}

/// Where a beat's string is on the screen; ends any other cursors.
fn place(harness: &mut App, beat: usize, string: u8) -> Pos2 {
    let there = Cursor {
        beat: BeatIndex::new(beat),
        string,
        ..Cursor::start(TrackIndex::new(0))
    };
    let document = harness.state_mut().document_mut().unwrap();
    document.editor_mut().set_cursor(there);
    harness.run();
    let column = harness.state().tabs[0].cursor_on_screen.unwrap();
    Pos2::new(
        column.center().x,
        column.bottom() - 6.0 - f32::from(6 - string) * 9.0,
    )
}

fn click(harness: &mut App, at: Pos2, modifiers: Modifiers, moved: f32) {
    harness.hover_at(at);
    harness.event(egui::Event::ModifiersChanged(modifiers));
    for (pressed, pos) in [(true, at), (false, at + vec2(moved, 0.0))] {
        if !pressed && moved > 0.0 {
            harness.event(egui::Event::PointerMoved(pos));
            harness.run_steps(2);
        }
        harness.event(egui::Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    harness.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    harness.run();
}

/// The cursors as (beat, string), in order.
fn cursors(harness: &App) -> Vec<(usize, u8)> {
    let mut places: Vec<_> = editor(harness)
        .cursors()
        .iter()
        .map(|cursor| (cursor.beat.get(), cursor.string))
        .collect();
    places.sort_unstable();
    places
}

/// The app with cursors at `places`, set with the mouse.
fn at(places: &[(usize, u8)]) -> App {
    let mut harness = app();
    let points: Vec<_> = places
        .iter()
        .map(|&(beat, string)| place(&mut harness, beat, string))
        .collect();
    for (index, point) in points.into_iter().enumerate() {
        let keys = if index == 0 {
            Modifiers::NONE
        } else {
            Modifiers::COMMAND
        };
        click(&mut harness, point, keys, 0.0);
    }
    harness
}

/// The notes with palm mute, as (beat, string).
fn muted(harness: &App) -> Vec<(usize, u8)> {
    let mut found = Vec::new();
    for beat in 0..4 {
        let at = Cursor {
            beat: BeatIndex::new(beat),
            voice: VoiceIndex::new(0),
            ..Cursor::start(TrackIndex::new(0))
        };
        let view = editor(harness).song().beat(at.position()).unwrap();
        for note in view.notes().filter(|note| note.is_palm_muted()) {
            found.push((beat, note.string().unwrap().get()));
        }
    }
    found.sort_unstable();
    found
}

#[test]
fn ctrl_click_adds_a_cursor_and_takes_it_away() {
    let mut harness = at(&[(0, 1), (2, 6), (3, 3)]);
    assert_eq!(cursors(&harness), [(0, 1), (2, 6), (3, 3)]);
    let points = [(2, 6), (1, 2)].map(|(beat, string)| {
        let mut other = app();
        place(&mut other, beat, string)
    });
    click(&mut harness, points[0], Modifiers::COMMAND, 0.0);
    assert_eq!(cursors(&harness), [(0, 1), (3, 3)]);
    // A click that moves a little is still one, not a selection.
    click(&mut harness, points[0], Modifiers::COMMAND, 8.0);
    assert_eq!(cursors(&harness), [(0, 1), (2, 6), (3, 3)]);
    assert_eq!(editor(&harness).selection(), None);
    // Escape, or a plain click, is one cursor again.
    harness.key_press(Key::Escape);
    harness.run();
    assert_eq!(cursors(&harness), [(2, 6)]);
    click(&mut harness, points[1], Modifiers::COMMAND, 0.0);
    assert_eq!(cursors(&harness).len(), 2);
    click(&mut harness, points[1], Modifiers::NONE, 0.0);
    assert_eq!(cursors(&harness), [(1, 2)]);
}

#[test]
fn keys_and_tiles_change_the_notes_picked_alone() {
    let mut harness = at(&[(0, 1), (1, 1), (3, 6)]);
    let ctx = harness.ctx.clone();
    let run = |harness: &mut App, id| {
        let action = gscore_edit::Action::Plain(id);
        harness.state_mut().perform_action(action, &ctx);
        harness.run();
    };
    run(&mut harness, gscore_edit::ActionId::TogglePalmMute);
    assert_eq!(muted(&harness), [(0, 1), (1, 1), (3, 6)]);
    assert_eq!(cursors(&harness).len(), 3, "an effect keeps the cursors");
    run(&mut harness, gscore_edit::ActionId::TogglePalmMute);
    assert_eq!(muted(&harness), []);
    // The palette's tile moves the notes of all cursors to another voice, as the key does.
    let before = editor(&harness).song().clone();
    let depth = editor(&harness).undo_depth();
    let tile = harness.get_by_label("Move to another voice");
    tile.scroll_to_me();
    harness.run();
    harness.get_by_label("Move to another voice").click();
    harness.run();
    let entry = harness
        .get_all_by_role(egui::accesskit::Role::Button)
        .find(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            label.contains("voice 2") && label.starts_with("Move")
        });
    entry.unwrap().click();
    harness.run();
    assert_eq!(editor(&harness).undo_depth(), depth + 1);
    let second = |song: &gscore_model::Song| {
        let track = song.track(TrackIndex::new(0)).unwrap();
        let voice = VoiceIndex::new(1);
        let bars: Vec<_> = track.measures().collect();
        let voices = bars.iter().filter_map(|bar| bar.voice(voice));
        voices
            .flat_map(|voice| {
                voice
                    .beats()
                    .map(|beat| beat.notes().len())
                    .collect::<Vec<_>>()
            })
            .sum::<usize>()
    };
    assert_eq!(second(editor(&harness).song()), 3);
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .undo()
        .unwrap();
    harness.run();
    assert!(gscore_model::differences(&before, editor(&harness).song()).is_empty());
    assert_eq!(cursors(&harness).len(), 3);

    // Shift+Up takes the whole beats: the effect goes on all their notes.
    harness.key_press_modifiers(Modifiers::SHIFT, Key::ArrowUp);
    harness.run();
    assert!(editor(&harness).cursors_take_beats());
    run(&mut harness, gscore_edit::ActionId::TogglePalmMute);
    assert_eq!(muted(&harness).len(), 9);
    // Cleared and written anew with the keyboard, each a single undo step.
    let depth = editor(&harness).undo_depth();
    harness.key_press(Key::Delete);
    harness.run();
    harness.event(egui::Event::Text("7".to_owned()));
    harness.key_press(Key::Num7);
    harness.run();
    assert_eq!(editor(&harness).undo_depth(), depth + 2);
    for cursor in editor(&harness).cursors() {
        let beat = editor(&harness).song().beat(cursor.position()).unwrap();
        let notes: Vec<_> = beat
            .notes()
            .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
            .collect();
        assert_eq!(notes, [(cursor.string, 7)]);
    }
}

#[test]
fn a_drag_or_playback_is_about_one_place_again() {
    let mut harness = at(&[(0, 1), (2, 1)]);
    let start = {
        let mut other = app();
        place(&mut other, 0, 2)
    };
    click(&mut harness, start, Modifiers::NONE, 60.0);
    assert!(matches!(
        editor(&harness).selection(),
        Some(Selection::Beats { .. })
    ));
    assert_eq!(cursors(&harness).len(), 1);
    // While it plays, the cursor is the playback's.
    let mut harness = at(&[(0, 1), (2, 1)]);
    harness.state_mut().play_pause();
    harness.run_steps(3);
    assert_eq!(cursors(&harness).len(), 1);
    let playing = {
        let mut other = app();
        place(&mut other, 1, 1)
    };
    click_steps(&mut harness, playing);
    assert_eq!(cursors(&harness).len(), 1);
    let state = harness.state().playback.state();
    assert_eq!(state, gscore_play::PlayState::Playing);
}

fn click_steps(harness: &mut App, at: Pos2) {
    harness.hover_at(at);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::COMMAND,
        });
    }
    harness.run_steps(4);
}

#[test]
fn ctrl_shift_and_the_arrows_move_every_note_at_its_pitch() {
    // String 3 is free; string 6 is the lowest.
    let mut harness = at(&[(0, 2), (2, 2)]);
    let before = editor(&harness).song().clone();
    let depth = editor(&harness).undo_depth();
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowDown);
    harness.run();
    assert_eq!(
        cursors(&harness),
        [(0, 3), (2, 3)],
        "along with their notes"
    );
    assert_eq!(editor(&harness).undo_depth(), depth + 1);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowUp);
    harness.run();
    assert_eq!(cursors(&harness), [(0, 2), (2, 2)]);
    assert!(gscore_model::differences(&before, editor(&harness).song()).is_empty());
    // One is on the last string: it waits there while the other goes on.
    let mut harness = at(&[(0, 2), (3, 6)]);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowDown);
    harness.run();
    assert!(harness.state().notice().is_none());
    assert_eq!(cursors(&harness), [(0, 3), (3, 6)]);
}

#[test]
fn alt_and_the_arrows_move_the_notes_on_their_fret() {
    // The bass (fret 3 of string 6) is too low to be played on string 5.
    let mut harness = at(&[(0, 6), (3, 6)]);
    let before = editor(&harness).song().clone();
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowUp);
    harness.run();
    assert_eq!(cursors(&harness), [(0, 6), (3, 6)]);
    let keys = Modifiers::ALT;
    harness.key_press_modifiers(keys, Key::ArrowUp);
    harness.run();
    assert_eq!(cursors(&harness), [(0, 5), (3, 5)]);
    for cursor in editor(&harness).cursors() {
        let beat = editor(&harness).song().beat(cursor.position()).unwrap();
        let mut notes = beat.notes();
        assert!(
            notes.any(|note| {
                (note.string().unwrap().get(), note.fret().unwrap().get()) == (5, 3)
            })
        );
    }
    harness.key_press_modifiers(keys, Key::ArrowDown);
    harness.run();
    assert_eq!(cursors(&harness), [(0, 6), (3, 6)]);
    assert!(gscore_model::differences(&before, editor(&harness).song()).is_empty());
    // With one cursor it is the same key; on the last string it does nothing.
    harness.key_press(Key::Escape);
    harness.key_press_modifiers(keys, Key::ArrowDown);
    harness.run();
    assert_eq!(cursors(&harness), [(3, 6)]);
    assert!(gscore_model::differences(&before, editor(&harness).song()).is_empty());
    harness.key_press_modifiers(keys, Key::ArrowUp);
    harness.run();
    assert_eq!(cursors(&harness), [(3, 5)]);
}

#[test]
fn a_note_on_the_last_string_stays_without_a_message() {
    for (string, key) in [(1, Key::ArrowUp), (6, Key::ArrowDown)] {
        for keys in [Modifiers::ALT, Modifiers::COMMAND | Modifiers::SHIFT] {
            let mut harness = at(&[(1, string)]);
            harness.key_press_modifiers(keys, key);
            harness.run();
            assert!(harness.state().notice().is_none(), "{key:?} {keys:?}");
            assert_eq!(cursors(&harness), [(1, string)]);
        }
    }
}

/// Palm-muted notes under two cursors go to two others, and into another song.
#[test]
fn copy_and_paste_with_several_cursors() {
    let mut harness = at(&[(0, 1), (1, 2)]);
    let ctx = harness.ctx.clone();
    let mute = gscore_edit::Action::Plain(gscore_edit::ActionId::TogglePalmMute);
    harness.state_mut().perform_action(mute, &ctx);
    harness.run();
    assert_eq!(muted(&harness), [(0, 1), (1, 2)]);
    harness.event(egui::Event::Copy);
    harness.run();
    assert_eq!(cursors(&harness), [(0, 1), (1, 2)]);
    for (beat, string, keys) in [(2, 1, Modifiers::NONE), (3, 2, Modifiers::COMMAND)] {
        let kept: Vec<_> = editor(&harness).cursors();
        let point = place(&mut harness, beat, string);
        if beat == 3 {
            let document = harness.state_mut().document_mut().unwrap();
            document.editor_mut().set_cursor(kept[0]);
        }
        click(&mut harness, point, keys, 0.0);
    }
    harness.event(egui::Event::Paste("GuitarScore: 2 notes".to_owned()));
    harness.run();
    assert_eq!(muted(&harness), [(0, 1), (1, 2), (2, 1), (3, 2)]);
    assert_eq!(cursors(&harness), [(2, 1), (3, 2)]);
    assert_eq!(harness.state().notice, None);
    let low = [TestNote::new(6, 3)];
    let song = testing::song_with_notes(&[(4, &low[..]); 4]).unwrap();
    harness.state_mut().push_tab(Document::new(
        "other.gp".into(),
        song,
        gscore_session::FileFormat::Gp,
    ));
    harness.run();
    harness.event(egui::Event::Paste("GuitarScore: 2 notes".to_owned()));
    harness.run();
    assert_eq!(muted(&harness), [(0, 1), (1, 2)]);
}
