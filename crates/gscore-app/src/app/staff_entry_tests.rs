//! Notes entered on the page: clicks on the standard notation and the tablature with step
//! entry on and off, the note under the pointer, Enter and the arrow keys.

use egui::{Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use egui_kittest::kittest::Queryable as _;
use gscore_edit::Cursor;
use gscore_model::testing::{self, GUITAR_6};
use gscore_model::{BeatIndex, TrackIndex, TrackStaves};

use super::{Document, GuitarScoreApp};

type App = egui_kittest::Harness<'static, GuitarScoreApp>;

/// The line of the B in the middle of a treble staff, and the D above it.
const B4: i32 = 34;
const D5: i32 = B4 + 2;

fn app(staves: TrackStaves) -> App {
    let mut song = testing::song(&[GUITAR_6], 4).unwrap();
    let _ = song.set_track_staves(TrackIndex::new(0), staves).unwrap();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(vec2(1200.0, 700.0))
        // As on a screen: a double click's two clicks are close.
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.playback.use_test_player();
            app.push_tab(Document::new(
                "entry.gp".into(),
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

fn beat(beat: usize) -> Cursor {
    Cursor {
        beat: BeatIndex::new(beat),
        ..Cursor::start(TrackIndex::new(0))
    }
}

/// The column of a beat on the screen and the size of a staff space, with the cursor there.
fn column(harness: &mut App, at: usize) -> (Rect, f32) {
    let document = harness.state_mut().document_mut().unwrap();
    document.editor_mut().set_cursor(beat(at));
    harness.run();
    let column = harness.state().tabs[0].cursor_on_screen.unwrap();
    (column, column.width() / 1.8)
}

/// Where the line `step` of a beat is.
fn on_line(harness: &mut App, at: usize, step: i32) -> Pos2 {
    let (column, space) = column(harness, at);
    // The column starts a space above the staff, whose middle line is B4.
    let y = column.top() + (3.0 - (step - B4) as f32 * 0.5) * space;
    Pos2::new(column.center().x, y)
}

/// Where a string of a beat is (the column ends a space below the tablature).
fn on_string(harness: &mut App, at: usize, string: u8) -> Pos2 {
    let spacing = 1.5;
    let (column, space) = column(harness, at);
    let up = 1.0 + f32::from(6 - string) * spacing;
    Pos2::new(column.center().x, column.bottom() - up * space)
}

fn click(harness: &mut App, at: Pos2, times: usize) {
    harness.hover_at(at);
    for pressed in [true, false].repeat(times) {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        // Not all in one frame, but quickly.
        harness.step();
    }
    harness.run();
    // The next click is not this one's second.
    harness.run_steps(40);
}

/// The lines of a beat's notes.
fn lines(harness: &App, at: usize) -> Vec<i32> {
    let song = editor(harness).song();
    let track = song.track(TrackIndex::new(0)).unwrap();
    let notes = song.beat(beat(at).position()).unwrap();
    let octave = song.octave_at(beat(at).position());
    let mut lines: Vec<_> = notes
        .notes()
        .filter_map(|note| track.written_step(&note, 0, octave))
        .collect();
    lines.sort_unstable();
    lines
}

fn step_entry(harness: &mut App) {
    let document = harness.state_mut().document_mut().unwrap();
    document.editor_mut().set_step_entry(true);
    harness.run();
}

#[test]
fn a_click_on_the_staff_only_goes_there_without_step_entry() {
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    let at = on_line(&mut harness, 0, D5);
    click(&mut harness, at, 1);
    assert_eq!(editor(&harness).staff_cursor().unwrap().step, D5);
    assert!(lines(&harness, 0).is_empty());
    assert!(harness.query_by_label_contains("note D5").is_some());
    harness.key_press(Key::Enter);
    harness.run();
    assert_eq!(lines(&harness, 0), [D5]);
    // The note goes up; with the other keys the cursor goes alone.
    harness.key_press(Key::ArrowUp);
    harness.run();
    assert_eq!(lines(&harness, 0), [D5 + 1]);
    harness.key_press_modifiers(Modifiers::COMMAND | Modifiers::ALT, Key::ArrowDown);
    harness.run();
    assert_eq!(lines(&harness, 0), [D5 + 1]);
    assert_eq!(editor(&harness).staff_cursor().unwrap().step, D5);
    // A click right beside a note means the note.
    let at = on_line(&mut harness, 0, D5 + 2);
    click(&mut harness, at, 1);
    assert_eq!(editor(&harness).staff_cursor().unwrap().step, D5 + 1);
    // Space still plays.
    harness.key_press(Key::Space);
    harness.run_steps(2);
    assert!(harness.state().playback.test_playing().is_some());
}

#[test]
fn step_entry_writes_where_the_staff_is_clicked() {
    for staves in [TrackStaves::NOTATION_AND_TAB, TrackStaves::NOTATION_ONLY] {
        let mut harness = app(staves);
        step_entry(&mut harness);
        // High above the staff too, on ledger lines. The second click of a double click
        // writes nothing more and takes nothing out.
        for (at, (step, times)) in [(B4, 1), (D5, 2), (B4 + 8, 1)].into_iter().enumerate() {
            let pos = on_line(&mut harness, at, step);
            click(&mut harness, pos, times);
            assert_eq!(lines(&harness, at), [step]);
            assert_eq!(editor(&harness).cursor().position(), beat(at).position());
        }
        // One more for the chord, and out again.
        let pos = on_line(&mut harness, 0, D5);
        click(&mut harness, pos, 1);
        assert_eq!(lines(&harness, 0), [B4, D5]);
        click(&mut harness, pos, 1);
        assert_eq!(lines(&harness, 0), [B4]);
    }
}

#[test]
fn step_entry_writes_the_typed_fret_where_the_tab_is_clicked() {
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    step_entry(&mut harness);
    let pos = on_string(&mut harness, 0, 5);
    click(&mut harness, pos, 1);
    assert_eq!(editor(&harness).cursor().string, 5);
    // Nothing typed yet: the open string. A click on it takes it out again.
    assert_eq!(frets(&harness, 0), [(5, 0)]);
    click(&mut harness, pos, 1);
    assert_eq!(frets(&harness, 0), []);
    harness.key_press(Key::Num7);
    harness.run_steps(60);
    let pos = on_string(&mut harness, 1, 3);
    click(&mut harness, pos, 1);
    assert_eq!(frets(&harness, 0), [(5, 7)]);
    assert_eq!(frets(&harness, 1), [(3, 7)]);
}

#[test]
fn the_note_under_the_pointer_shows_what_a_click_writes() {
    let _gpu = crate::test_support::lock_gpu();
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    let view = harness.state_mut().view_mut();
    view.multi_bar_rests = false;
    view.set_zoom(2.0);
    step_entry(&mut harness);
    harness.key_press(Key::Num7);
    harness.run_steps(60);
    let pos = on_line(&mut harness, 2, B4 + 8);
    harness.hover_at(pos);
    harness.run();
    harness.snapshot("step_entry_note_under_pointer");
    let pos = on_string(&mut harness, 2, 4);
    harness.hover_at(pos);
    harness.run();
    harness.snapshot("step_entry_fret_under_pointer");
}

/// A beat's notes as (string, fret).
fn frets(harness: &App, at: usize) -> Vec<(u8, u8)> {
    let notes = editor(harness).song().beat(beat(at).position()).unwrap();
    let place = |note: gscore_model::NoteView<'_>| {
        Some((note.string().ok()?.get(), note.fret().ok()?.get()))
    };
    let mut frets: Vec<_> = notes.notes().filter_map(place).collect();
    frets.sort_unstable();
    frets
}

fn button(harness: &mut App, pos: Pos2, pressed: bool) {
    harness.event(egui::Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    harness.step();
}

/// Presses at `from` and moves by the steps of `way`, one frame each; the button stays down.
fn drag(harness: &mut App, from: Pos2, way: &[egui::Vec2]) -> Pos2 {
    harness.hover_at(from);
    button(harness, from, true);
    let mut pos = from;
    for step in way {
        pos += *step;
        harness.hover_at(pos);
        harness.step();
    }
    pos
}

#[test]
fn dragging_up_or_down_on_the_tab_chooses_the_fret() {
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    step_entry(&mut harness);
    let up = [vec2(0.0, -4.0); 30];
    let from = on_string(&mut harness, 0, 5);
    let end = drag(&mut harness, from, &up);
    assert_eq!(frets(&harness, 0), [], "written when it is let go");
    button(&mut harness, end, false);
    harness.run_steps(40);
    assert_eq!(frets(&harness, 0), [(5, 12)]);
    assert_eq!(editor(&harness).undo_depth(), 1);
    assert_eq!(editor(&harness).cursor().position(), beat(0).position());
    assert!(editor(&harness).selection().is_none());
    // The number there goes down, and the next click writes the same.
    // The note made the line of music taller, so the string is elsewhere now.
    let from = on_string(&mut harness, 0, 5);
    let end = drag(&mut harness, from, &[vec2(0.0, 5.0); 6]);
    button(&mut harness, end, false);
    harness.run_steps(40);
    assert_eq!(frets(&harness, 0), [(5, 9)]);
    let next = on_string(&mut harness, 1, 4);
    click(&mut harness, next, 1);
    assert_eq!(frets(&harness, 1), [(4, 9)]);
    // Far below the open string and back a little: the way back counts at once.
    let mut way = vec![vec2(0.0, 10.0); 15];
    way.push(vec2(0.0, -20.0));
    let from = on_string(&mut harness, 2, 1);
    let end = drag(&mut harness, from, &way);
    button(&mut harness, end, false);
    harness.run_steps(40);
    assert_eq!(frets(&harness, 2), [(1, 2)]);
}

#[test]
fn escape_gives_the_dragged_fret_up() {
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    step_entry(&mut harness);
    let from = on_string(&mut harness, 0, 5);
    let end = drag(&mut harness, from, &[vec2(0.0, -8.0); 8]);
    harness.key_press(Key::Escape);
    harness.step();
    button(&mut harness, end, false);
    harness.run_steps(40);
    assert_eq!(frets(&harness, 0), []);
    assert_eq!(editor(&harness).undo_depth(), 0);
    assert!(editor(&harness).step_entry(), "the mode stays on");
    harness.key_press(Key::Escape);
    harness.run();
    assert!(!editor(&harness).step_entry(), "without a drag it ends");
}

#[test]
fn the_dragged_fret_is_shown_larger() {
    let _gpu = crate::test_support::lock_gpu();
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    let view = harness.state_mut().view_mut();
    view.multi_bar_rests = false;
    view.set_zoom(2.0);
    step_entry(&mut harness);
    let from = on_string(&mut harness, 1, 4);
    drag(&mut harness, from, &[vec2(0.0, -4.0); 30]);
    harness.snapshot("step_entry_dragged_fret");
}

/// On its way over the beats the pointer would flicker if a note hid it at once.
#[test]
fn the_pointer_hides_only_once_it_rests_on_the_note() {
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    step_entry(&mut harness);
    let hidden =
        |harness: &App| harness.output().platform_output.cursor_icon == egui::CursorIcon::None;
    for at in 0..4 {
        let pos = on_line(&mut harness, at, D5);
        harness.hover_at(pos);
        harness.run_steps(30);
        assert!(!hidden(&harness), "half a second on beat {at}");
    }
    harness.run_steps(40);
    assert!(hidden(&harness));
    let pos = on_line(&mut harness, 3, D5);
    harness.hover_at(pos + vec2(1.0, 0.0));
    harness.step();
    assert!(!hidden(&harness), "it moves again");
}

/// A press that slips before it is let go is still the click it began as.
#[test]
fn a_drag_in_step_entry_writes_the_note_pressed_and_selects_nothing() {
    let sideways = [vec2(12.0, 0.0); 10];
    let across = [vec2(9.0, 7.0); 10];
    for way in [sideways, across] {
        let mut harness = app(TrackStaves::NOTATION_AND_TAB);
        step_entry(&mut harness);
        let from = on_line(&mut harness, 0, D5);
        let end = drag(&mut harness, from, &way);
        assert!(editor(&harness).selection().is_none());
        button(&mut harness, end, false);
        harness.run_steps(40);
        assert_eq!(lines(&harness, 0), [D5]);
        assert_eq!(editor(&harness).undo_depth(), 1);
        assert_eq!(editor(&harness).cursor().position(), beat(0).position());
        assert!(editor(&harness).selection().is_none());
        // Escape gives it up.
        let from = on_line(&mut harness, 1, D5);
        let end = drag(&mut harness, from, &way);
        harness.key_press(Key::Escape);
        harness.step();
        button(&mut harness, end, false);
        harness.run_steps(40);
        assert!(lines(&harness, 1).is_empty());
        assert!(editor(&harness).step_entry(), "the mode stays on");
    }
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    step_entry(&mut harness);
    let from = on_string(&mut harness, 0, 5);
    let end = drag(&mut harness, from, &sideways);
    button(&mut harness, end, false);
    harness.run_steps(40);
    assert_eq!(frets(&harness, 0), [(5, 0)], "sideways is no other fret");
    assert!(editor(&harness).selection().is_none());
    // Outside step entry a drag selects, as ever.
    let mut harness = app(TrackStaves::NOTATION_AND_TAB);
    let from = on_line(&mut harness, 0, D5);
    let end = drag(&mut harness, from, &sideways);
    button(&mut harness, end, false);
    assert!(editor(&harness).selection().is_some());
    assert_eq!(editor(&harness).undo_depth(), 0);
}
