//! The practice view's drawer, driven through its accessibility tree: what it holds, and
//! how its tiles that open windows behave.

#![allow(unused_crate_dependencies)]

mod common;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use gscore_app::{GuitarScoreApp, PracticeChoice};

/// The practice view at `size` with a song open and the drawer pulled up.
fn practice(size: egui::Vec2) -> Harness<'static, GuitarScoreApp> {
    practice_stepping(size, 0.25)
}

/// [`practice`], each frame `step` seconds after the last.
fn practice_stepping(size: egui::Vec2, step: f32) -> Harness<'static, GuitarScoreApp> {
    practice_stepping_file(size, step, "basic/multi_staff.gp")
}

fn practice_stepping_file(
    size: egui::Vec2,
    step: f32,
    file: &str,
) -> Harness<'static, GuitarScoreApp> {
    practice_scaled(size, step, file, 1.0)
}

/// [`practice_stepping_file`] with `scale` pixels to a point, as a phone's screen has.
fn practice_scaled(
    size: egui::Vec2,
    step: f32,
    file: &str,
    scale: f32,
) -> Harness<'static, GuitarScoreApp> {
    let file = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(file);
    let mut harness = Harness::builder()
        .with_size(size)
        .with_step_dt(step)
        .with_pixels_per_point(scale)
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.state_mut().set_practice_view(PracticeChoice::On);
    harness.run_steps(4);
    harness.get_by_label("More controls").click();
    harness.run_steps(4);
    harness
}

/// Taps a row of the drawer's cards, scrolled to as a finger would.
#[allow(clippy::expect_used)] // a test's step
fn tap_row(harness: &mut Harness<'static, GuitarScoreApp>, label: &str) {
    let row = |harness: &Harness<'static, GuitarScoreApp>| {
        let mut rows = harness
            .query_all_by_label(label)
            .filter(|node| matches!(node.accesskit_node().role(), Role::Button | Role::Switch));
        rows.next().expect("the row").rect()
    };
    let node = harness.query_all_by_label(label).next().expect("the row");
    node.scroll_to_me();
    harness.run_steps(8);
    let at = row(harness).center();
    harness.hover_at(at);
    harness.drag_at(at);
    harness.drop_at(at);
    harness.run_steps(4);
}

#[test]
fn the_player_and_everything_else_are_in_the_drawer() {
    for size in [egui::vec2(1180.0, 820.0), egui::vec2(390.0, 760.0)] {
        let harness = practice(size);
        for label in ["Previous bar", "Play", "Next bar"] {
            assert!(
                harness.query_by_label(label).is_some(),
                "{label} at {size:?}"
            );
        }
        for label in [
            "Loop",
            "Speed trainer",
            "Count-in",
            "Metronome",
            "Faster",
            "Save as PDF",
            "Full interface",
        ] {
            assert!(
                harness.query_by_label(label).is_some(),
                "{label} at {size:?}"
            );
        }
        assert!(harness.query_by_label("Fewer controls").is_some());
        assert!(
            harness.query_by_label("Menu").is_none(),
            "no menu in the corner at {size:?}"
        );
    }
}

#[test]
fn the_full_interface_tile_leaves_the_practice_view() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    tap_row(&mut harness, "Full interface");
    assert_eq!(harness.state().settings().practice_view, "off");
}

#[test]
fn the_dark_score_tile_switches_the_page_dark_and_back() {
    use gscore_app::ThemeChoice;
    for size in [egui::vec2(1180.0, 820.0), egui::vec2(390.0, 760.0)] {
        let mut harness = practice(size);
        assert_eq!(harness.state().view().theme, ThemeChoice::Light);
        tap_row(&mut harness, "Dark score");
        assert_eq!(harness.state().view().theme, ThemeChoice::Dark, "{size:?}");
        tap_row(&mut harness, "Dark score");
        assert_eq!(harness.state().view().theme, ThemeChoice::Light, "{size:?}");
    }
}

#[test]
fn the_count_in_is_switched_on_and_off_in_the_drawer() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    let before = harness.state().playback().count_in();
    for expected in [!before, before] {
        harness.get_by_label("Count-in").click();
        harness.run_steps(4);
        // Its settings are a page of the drawer, in place of the tiles.
        assert!(
            harness.query_by_label("Loop").is_none(),
            "the tiles make way"
        );
        harness.get_by_label("Count in before playing").click();
        harness.run_steps(4);
        assert_eq!(harness.state().playback().count_in(), expected);
        harness.get_by_label("Back").click();
        harness.run_steps(4);
        assert!(
            harness.query_by_label("Loop").is_some(),
            "back to the tiles"
        );
    }
}

#[test]
fn the_tuner_is_a_drawer_page_that_stops_when_left() {
    let _gpu = common::lock_gpu();
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    tap_row(&mut harness, "Tuner");
    // As the window, it opens listening (the browser: on the tone, until the
    // microphone is allowed), without a Close of its own.
    assert!(
        harness
            .query_all_by_label("No input selected")
            .next()
            .is_some(),
        "the tuner listens on the page"
    );
    assert!(harness.query_by_label("Close").is_none(), "no Close");
    harness.snapshot("practice_tuner_listen");
    harness.get_by_label("Play a tone").click();
    harness.run_steps(4);
    assert!(
        harness.query_by_label("440.00 Hz").is_some(),
        "the tone is on the page"
    );
    assert!(
        harness.query_by_label("Close Tuner").is_none(),
        "no window of its own"
    );
    assert!(
        harness.query_by_label("Fewer controls").is_some(),
        "the drawer stays"
    );
    harness.get_by_label("Back").click();
    harness.run_steps(4);
    assert!(harness.query_by_label("440.00 Hz").is_none());
    assert!(
        !harness.state().tuner_open(),
        "leaving the page ends the tuner"
    );
}

#[test]
fn a_phones_tuner_page_fits_listening() {
    let _gpu = common::lock_gpu();
    let mut harness = practice(egui::vec2(390.0, 760.0));
    tap_row(&mut harness, "Tuner");
    harness.snapshot("practice_tuner_listen_phone");
}

#[test]
fn the_settings_page_has_the_click_and_opens_every_setting_as_a_sheet() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    tap_row(&mut harness, "Settings");
    assert!(harness.query_all_by_label("Click volume").next().is_some());
    harness.get_by_label("All settings…").click();
    harness.run_steps(4);
    let close = harness.get_by_label("Close Settings").rect();
    assert!(
        close.right() > 1100.0,
        "the sheet is as wide as the screen: {close:?}"
    );
    // It reaches the screen's bottom, as the Sound chain does: the floating drawer lies
    // over it, and the score does not show below it.
    let sheet = harness
        .get_by_role_and_label(Role::Window, "Settings")
        .rect();
    assert!(
        sheet.bottom() > 812.0,
        "the sheet reaches the screen's bottom: {sheet:?}"
    );
    let notes = harness.get_by_label("Notes field").rect();
    let drawer = harness.get_by_label("More controls").rect();
    assert!(
        notes.bottom() < drawer.top(),
        "the fields stay above the drawer: {notes:?} {drawer:?}"
    );
    assert!(
        harness.query_by_label("More controls").is_some(),
        "the drawer is put away"
    );
}

#[test]
fn the_songs_tile_shows_the_start_over_the_song_and_back_returns() {
    let mut harness = practice(egui::vec2(390.0, 844.0));
    if harness.query_by_label("More controls").is_some() {
        harness.get_by_label("More controls").click();
        harness.run_steps(4);
    }
    tap_row(&mut harness, "Songs");
    assert!(harness.query_by_label("Recent songs").is_some());
    assert!(
        harness.query_by_label("Play").is_none(),
        "no player over the start"
    );
    assert_eq!(harness.state().tab_count(), 1, "the song stays open");
    harness.get_by_label_contains("Back to multi_staff").click();
    harness.run_steps(4);
    assert!(harness.query_by_label("Recent songs").is_none());
    assert!(harness.query_by_label("Play").is_some());
}

/// The start begins at its top each time, where the way back to the open song is, however far
/// down the songs were scrolled when one of them was chosen.
#[test]
fn the_songs_start_at_their_top_each_time() {
    let mut harness = practice(egui::vec2(390.0, 420.0));
    tap_row(&mut harness, "Songs");
    let back = |harness: &Harness<'static, GuitarScoreApp>| {
        let row = harness.get_by_label_contains("Back to multi_staff");
        row.rect().top()
    };
    let top = back(&harness);
    assert!(top > 0.0, "{top}");
    let last = harness.get_by_label("Full interface (editing)");
    last.scroll_to_me();
    harness.run_steps(8);
    let down = back(&harness);
    assert!(down < top - 40.0, "scrolled down: {down} from {top}");
    harness.get_by_label("multi_staff.gp").click();
    harness.run_steps(4);
    assert!(harness.query_by_label("Recent songs").is_none());
    harness.get_by_label("More controls").click();
    harness.run_steps(4);
    tap_row(&mut harness, "Songs");
    assert_eq!(back(&harness), top);
}

#[test]
fn the_speed_tile_changes_the_playback_speed() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    let before = harness.state().playback().speed();
    harness.get_by_label("Faster").click();
    harness.run_steps(4);
    assert!(harness.state().playback().speed() > before);
}

#[test]
fn the_player_sits_in_the_drawer_under_its_tiles_with_the_drawers_button() {
    for size in [
        egui::vec2(1180.0, 820.0),
        egui::vec2(820.0, 1180.0),
        egui::vec2(390.0, 760.0),
        egui::vec2(360.0, 740.0),
        egui::vec2(844.0, 390.0),
    ] {
        let mut harness = practice(size);
        for open in [true, false] {
            let handle = harness
                .get_by_label(if open {
                    "Fewer controls"
                } else {
                    "More controls"
                })
                .rect();
            let play = harness.get_by_role_and_label(Role::Button, "Play").rect();
            // The drawer's button is in the player's row, at its left end.
            assert!(
                (play.center().y - handle.center().y).abs() < 1.0,
                "the drawer's button beside play at {size:?}: {play:?} {handle:?}"
            );
            let previous = harness.get_by_label("Previous bar").rect();
            assert!(
                handle.right() < previous.left(),
                "nothing overlaps at {size:?}"
            );
            if open {
                let tile = harness.get_by_label("Return on Stop").rect();
                assert!(tile.top() > 0.0, "all tiles on the screen at {size:?}");
                assert!(play.top() > tile.bottom(), "play under the tiles");
                harness.get_by_label("Fewer controls").click();
                harness.run_steps(4);
            }
        }
    }
}

#[test]
fn the_sound_chain_covers_all_but_the_drawer() {
    // Every window of the practice view is a sheet, on a tablet too.
    for size in [
        egui::vec2(390.0, 844.0),
        egui::vec2(844.0, 390.0),
        egui::vec2(1180.0, 820.0),
    ] {
        let mut harness = practice(size);
        if harness.query_by_label("More controls").is_some() {
            harness.get_by_label("More controls").click();
            harness.run_steps(4);
        }
        // The Sound tile's page, then its way to the whole chain.
        tap_row(&mut harness, "Sound");
        harness
            .query_all_by_label_contains("Sound chain of")
            .next()
            .expect("the Sound page's Sound chain button")
            .click();
        harness.run_steps(6);
        // The sheet starts at the top left corner, under the desktop's title bar.
        let source = harness
            .query_all_by_label_contains("Block 0:")
            .next()
            .expect("the board's source")
            .rect();
        // (On a wide screen the board is centred in the sheet, its margin at most 120.)
        assert!(source.left() < 160.0, "{size:?}: {source:?}");
        assert!(source.top() < 200.0, "{size:?}: {source:?}");
        // The drawer and its player are still there, and open again over it.
        assert!(harness.query_by_label("Play").is_some());
        harness.get_by_label("More controls").click();
        harness.run_steps(4);
        assert!(harness.query_by_label("Fewer controls").is_some());
        assert!(harness.query_by_label("Loop").is_some());
    }
}

#[test]
fn the_floating_drawer_is_as_wide_shut_as_open() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    let open = harness.get_by_label("Fewer controls").rect();
    harness.get_by_label("Fewer controls").click();
    harness.run_steps(4);
    let shut = harness.get_by_label("More controls").rect();
    assert!((open.width() - shut.width()).abs() < 1.0);
    assert!((open.right() - shut.right()).abs() < 1.0);
}

#[test]
fn the_zoom_keys_size_the_practice_views_score_and_leave_the_full_interfaces() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    // The drawer's popups and windows do not take the keys: put it away first.
    harness.get_by_label("Fewer controls").click();
    harness.run_steps(4);
    let full = harness.state().view().zoom();
    let start = harness.state().settings().practice_zoom;
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Equals);
    harness.run_steps(4);
    assert!(harness.state().settings().practice_zoom > start);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Minus);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Minus);
    harness.run_steps(4);
    assert!(harness.state().settings().practice_zoom < start);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num0);
    harness.run_steps(4);
    assert!((harness.state().settings().practice_zoom - 1.0).abs() < 1e-4);
    assert!(
        (harness.state().view().zoom() - full).abs() < 1e-4,
        "the full interface keeps its zoom"
    );
}

#[test]
fn the_staves_tile_switches_the_shown_tracks_staves_as_an_edit() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    let staves = |harness: &Harness<'static, GuitarScoreApp>| {
        let state = harness.state();
        let document = state.document().expect("a song");
        let track = gscore_model::TrackIndex::new(document.editor().cursor().track.get());
        document
            .song()
            .track(track)
            .expect("the shown track")
            .staves()
    };
    let before = staves(&harness);
    tap_row(&mut harness, "Staves");
    harness.get_by_label("Slash notation").click();
    harness.run_steps(4);
    assert_eq!(staves(&harness).slash(), !before.slash());
    // Undone like any edit.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run_steps(4);
    assert_eq!(staves(&harness), before);
}

/// A finger on the score at `from`, held `hold` seconds, then moved to `to` in steps and
/// lifted: the touch events with the pointer events a browser sends with them.
fn finger(
    harness: &mut Harness<'static, GuitarScoreApp>,
    from: egui::Pos2,
    to: egui::Pos2,
    hold: f64,
) {
    let touch = |phase, pos| egui::Event::Touch {
        device_id: egui::TouchDeviceId(1),
        id: egui::TouchId(1),
        phase,
        pos,
        force: None,
    };
    harness.event(touch(egui::TouchPhase::Start, from));
    harness.event(egui::Event::PointerMoved(from));
    harness.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    // Held: time passes with the finger still (the harness steps at 60 frames a second).
    for _ in 0..(hold * 60.0).ceil() as usize {
        harness.step();
    }
    for step in 1..=10 {
        let pos = from + (to - from) * (step as f32 / 10.0);
        harness.event(touch(egui::TouchPhase::Move, pos));
        harness.event(egui::Event::PointerMoved(pos));
        harness.step();
    }
    harness.event(touch(egui::TouchPhase::End, to));
    harness.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.event(egui::Event::PointerGone);
    harness.run_steps(4);
}

#[test]
fn a_swipe_scrolls_the_score_and_a_long_press_then_a_drag_loops_bars() {
    // A longer score than the ten-bar `multi_staff.gp`: the screen view now packs more
    // bars into a phone's line, so this one still needs scrolling at 100 %.
    let mut harness =
        practice_stepping_file(egui::vec2(390.0, 844.0), 1.0 / 60.0, "basic/staff.gp");
    harness.get_by_label("Fewer controls").click();
    harness.run_steps(4);
    let page = harness.get_by_label("Score page").rect();
    // A quick swipe up moves the score up and selects nothing.
    let from = egui::pos2(200.0, 600.0);
    finger(&mut harness, from, from - egui::vec2(0.0, 300.0), 0.0);
    let moved = harness.get_by_label("Score page").rect();
    assert!(moved.top() < page.top() - 100.0, "{page:?} → {moved:?}");
    assert_eq!(harness.state().selection(), None);
    assert!(!harness.state().playback().loop_selection());
    // Back to the top, then a finger held on the first bar and dragged on selects bars.
    let from = egui::pos2(200.0, 200.0);
    finger(&mut harness, from, from + egui::vec2(0.0, 400.0), 0.0);
    let top = harness.get_by_label("Score page").rect();
    // Below the heading with its list of chords.
    let bar = top.left_top() + egui::vec2(150.0, 320.0);
    // Across the line, so the drag leaves the first bar whatever its width.
    finger(&mut harness, bar, bar + egui::vec2(180.0, 0.0), 1.0);
    let selection = harness
        .state()
        .selection()
        .expect("the bars dragged across");
    assert!(selection.end() > selection.start(), "{selection:?}");
    assert!(harness.state().playback().loop_selection());
}

#[test]
fn the_desktops_title_bar_leads_back_to_the_full_interface() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    let back = harness.get_by_label("Back to the full interface").rect();
    let close = harness.get_by_label("Close window").rect();
    assert!(back.left() < 100.0, "on the bar's left: {back:?}");
    assert!(
        (back.center().y - close.center().y).abs() < 1.0,
        "in the title bar"
    );
    harness.get_by_label("Back to the full interface").click();
    harness.run_steps(4);
    assert_eq!(harness.state().settings().practice_view, "off");
}

#[test]
fn the_mixer_is_a_page_with_volume_mute_and_solo() {
    let _gpu = common::lock_gpu();
    let mut harness = practice(egui::vec2(390.0, 760.0));
    harness.get_by_label("Mixer").click();
    harness.run_steps(6);
    assert!(harness.query_by_label("Mute Rhythm Guitar").is_some());
    assert!(harness.query_by_label("Solo Rhythm Guitar").is_some());
    assert!(harness.query_by_label("Pan Rhythm Guitar").is_none());
    // The click and the master follow the tracks.
    assert!(harness.query_by_label("Mute the click").is_some());
    assert!(harness.query_by_label("Volume Master").is_some());
    assert!(harness.query_by_label("Reverb Rhythm Guitar").is_none());
    harness.get_by_label("Mute Rhythm Guitar").click();
    harness.run_steps(4);
    assert!(
        harness
            .state()
            .document()
            .and_then(|document| document
                .song()
                .tracks()
                .find(|track| track.name() == "Rhythm Guitar"))
            .is_some_and(|track| track.is_muted()),
        "the row's mute mutes the track"
    );
    harness.remove_cursor();
    harness.snapshot("practice_mixer_phone");
    harness.get_by_label("Back").click();
    harness.run_steps(4);
    assert!(
        harness.query_by_label("Loop").is_some(),
        "back to the tiles"
    );
    // The same page on a wide screen, and by its key from anywhere.
    let mut wide = practice(egui::vec2(1180.0, 820.0));
    wide.get_by_label("Fewer controls").click();
    wide.run_steps(4);
    wide.key_press(egui::Key::F3);
    wide.run_steps(6);
    assert!(wide.query_by_label("Mute Rhythm Guitar").is_some());
    wide.key_press(egui::Key::F3);
    wide.run_steps(6);
    assert!(wide.query_by_label("Mute Rhythm Guitar").is_none());
}

/// Nothing pops up over the practice view when something goes wrong: the message waits,
/// unread, for the full interface's notifications.
#[test]
fn a_message_does_not_pop_up_over_the_practice_view() {
    let mut harness = practice(egui::vec2(390.0, 760.0));
    let text = "The shared link could not be opened: test";
    harness.state_mut().set_notice(text);
    harness.run_steps(4);
    assert!(harness.query_by_label_contains(text).is_none());
    assert!(harness.query_by_label("Close Notifications").is_none());

    harness.state_mut().set_practice_view(PracticeChoice::Off);
    harness.run_steps(4);
    harness.get_by_label_contains("Notifications").click();
    harness.run_steps(4);
    assert!(harness.query_by_label_contains(text).is_some());
}

#[test]
fn the_practice_buttons_name_themselves_on_hover() {
    let mut harness = practice(egui::vec2(1180.0, 820.0));
    // The player's buttons give their keys from the keymap; a tile its name.
    for (button, tip) in [
        ("Next bar", "Next bar ("),
        ("Play", "Play ("),
        ("Metronome", "Metronome"),
    ] {
        let at = harness.get_by_label(button).rect().center();
        harness.hover_at(at);
        harness.run_steps(4);
        let shown = harness
            .query_all_by(|node| {
                node.role() == Role::Label
                    && [node.label(), node.value()]
                        .into_iter()
                        .flatten()
                        .any(|text| text.starts_with(tip))
            })
            .next()
            .is_some();
        assert!(shown, "no tooltip starting {tip:?} over {button}");
    }
}

/// The practice view (a phone) of `note_lengths.gp`, nine bars, with sections at bars 1, 3
/// and 6, and the drawer pulled up.
#[allow(clippy::expect_used)] // a test's setup
fn practice_with_sections() -> Harness<'static, GuitarScoreApp> {
    let mut harness =
        practice_stepping_file(egui::vec2(390.0, 760.0), 0.25, "basic/note_lengths.gp");
    {
        let editor = harness
            .state_mut()
            .document_mut()
            .expect("a document")
            .editor_mut();
        for (measure, title) in [(0, "Intro"), (2, "Verse"), (5, "Chorus")] {
            editor
                .execute_command(gscore_edit::Command::SetSection {
                    measure: gscore_model::MeasureIndex::new(measure),
                    title: title.to_owned(),
                    color: gscore_model::Section::DEFAULT_COLOR,
                })
                .expect("the section is set");
        }
    }
    harness.run_steps(4);
    harness
}

#[test]
fn the_sections_tile_goes_to_a_section_and_selects_it() {
    let mut harness = practice_with_sections();
    tap_row(&mut harness, "Sections");
    assert!(
        harness.query_by_label("Loop").is_none(),
        "a page of its own"
    );
    harness.get_by_label("Verse").click();
    harness.run_steps(4);
    // Its bars are selected in every track and the cursor is at its start, as a click in
    // the Song panel's list does; the drawer is back at its tiles.
    let selection = harness.state().selection().expect("a selection");
    assert_eq!(
        (selection.start(), selection.end(), selection.track),
        (2, 4, None)
    );
    let cursor = harness
        .state()
        .document()
        .expect("a song")
        .editor()
        .cursor();
    assert_eq!(cursor.measure.get(), 2);
    assert!(
        harness.query_by_label("Loop").is_some(),
        "back to the tiles"
    );
}

#[test]
fn a_song_without_sections_has_no_sections_tile() {
    // Nine bars, no section.
    let harness = practice_stepping_file(egui::vec2(390.0, 760.0), 0.25, "basic/note_lengths.gp");
    assert!(harness.query_by_label("Sections").is_none());
    assert!(harness.query_by_label("Return on Stop").is_some());
}

#[test]
fn the_return_on_stop_tile_switches_it() {
    let mut harness = practice(egui::vec2(390.0, 760.0));
    let before = harness.state().settings().return_on_stop;
    for expected in [!before, before] {
        harness.get_by_label("Return on Stop").click();
        harness.run_steps(4);
        assert_eq!(harness.state().settings().return_on_stop, expected);
    }
}

#[test]
fn the_songs_start_opens_a_link_in_the_window_to_paste_it_into() {
    let mut harness = practice(egui::vec2(390.0, 760.0));
    if harness.query_by_label("More controls").is_some() {
        harness.get_by_label("More controls").click();
        harness.run_steps(4);
    }
    assert!(
        harness.query_by_label("Open a link").is_none(),
        "no tile of its own"
    );
    tap_row(&mut harness, "Songs");
    harness.get_by_label("Open a link…").click();
    harness.run_steps(4);
    assert!(harness.query_by_label("Share Link").is_some());
}

/// A staff switch that cannot be used says why.
#[test]
fn greyed_staff_switches_say_why() {
    let says = |harness: &mut Harness<'static, GuitarScoreApp>, switch: &str, why: &str| {
        let row = harness.get_by_label(switch);
        assert!(row.accesskit_node().is_disabled(), "{switch}: {why}");
        row.hover();
        harness.run_steps(8);
        assert!(harness.query_by_label(why).is_some(), "{switch}: {why}");
    };
    let run = |harness: &mut Harness<'static, GuitarScoreApp>, line: &str| {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        let _ = editor.execute_command(command).unwrap();
        harness.run_steps(4);
    };
    let mut harness = practice(egui::vec2(390.0, 760.0));
    tap_row(&mut harness, "Staves");
    run(&mut harness, "set_track_staves track=1 staves=tab");
    says(&mut harness, "Tablature", "At least one staff must stay on");
}

/// The start as a phone shows it: the logo, the song that is open, the ways to open
/// another, and the recent songs.
#[test]
fn a_phones_start_has_its_rows_in_cards() {
    let _gpu = common::lock_gpu();
    let mut harness = practice_scaled(egui::vec2(390.0, 760.0), 0.25, "basic/multi_staff.gp", 2.0);
    let testdata = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic");
    for file in ["note_lengths.gp", "steel_guitar_dadgad.gp"] {
        let ctx = harness.ctx.clone();
        harness.state_mut().open(testdata.join(file), &ctx);
        while harness.state().is_busy() {
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run_steps(4);
    }
    if harness.query_by_label("Songs").is_none() {
        harness.get_by_label("More controls").click();
        harness.run_steps(4);
    }
    tap_row(&mut harness, "Songs");
    let _ = harness.get_by_label("GuitarScore logo");
    for row in [
        "Open a song\u{2026}",
        "Open a link\u{2026}",
        "multi_staff.gp",
    ] {
        let rect = harness.get_by_label(row).rect();
        assert!(rect.height() >= 44.0, "{row}: a finger's height");
    }
    harness.remove_cursor();
    harness.run_steps(4);
    harness.snapshot("practice_start_phone");
    // A recent song opens from its row.
    harness.get_by_label("multi_staff.gp").click();
    harness.run_steps(8);
    assert!(harness.query_by_label("Recent songs").is_none());
}

/// On a wide screen the start's cards stay a column in the middle.
#[test]
fn the_starts_cards_stay_in_the_middle_of_a_wide_screen() {
    let mut harness = practice(egui::vec2(1400.0, 800.0));
    tap_row(&mut harness, "Songs");
    let row = harness.get_by_label("Open a song\u{2026}").rect();
    assert_eq!((row.center().x, row.width()), (700.0, 560.0));
}

/// The drawer as a phone shows it: full rows of tiles, then the cards, which scroll.
#[test]
fn a_phones_drawer_has_tiles_for_playing_and_cards_for_the_rest() {
    let _gpu = common::lock_gpu();
    let mut harness = practice_scaled(egui::vec2(390.0, 760.0), 0.25, "basic/multi_staff.gp", 2.0);
    harness.remove_cursor();
    harness.run_steps(4);
    harness.snapshot("practice_drawer_phone");
    let loops = harness.get_by_label("Loop").rect();
    assert!(loops.top() > 200.0, "the score stays to be seen: {loops:?}");
    let last = harness.get_by_label("Full interface");
    last.scroll_to_me();
    harness.run_steps(8);
    harness.snapshot("practice_drawer_phone_end");
}

/// The floating drawer on a screen of `size`: beside the score, all its tiles on the screen.
fn floating_drawer(size: egui::Vec2, name: &str) {
    let mut harness = practice(size);
    harness.remove_cursor();
    harness.run_steps(4);
    let top = harness.get_by_label("Loop").rect().top();
    assert!(top > 0.0, "{size:?}: {top}");
    harness.snapshot(name);
}

#[test]
fn a_phone_held_sideways_has_every_tile_on_the_screen() {
    let _gpu = common::lock_gpu();
    floating_drawer(egui::vec2(844.0, 390.0), "practice_drawer_sideways");
}

#[test]
fn a_tablets_drawer_stays_clear_of_the_tracks_chip() {
    let _gpu = common::lock_gpu();
    floating_drawer(egui::vec2(1180.0, 820.0), "practice_drawer_tablet");
}

/// The practice view has a note spacing of its own: dense on a phone (two bars a line, held
/// upright or sideways), normal on a larger screen, until the drawer's slider chooses one. The
/// full interface keeps its own.
#[test]
fn the_practice_view_has_its_own_note_spacing() {
    let _gpu = common::lock_gpu();
    use gscore_layout::NoteSpacing;
    let first_line = |harness: &Harness<'static, GuitarScoreApp>| {
        let layout = harness.state().document().unwrap().shown_layout().unwrap();
        let places = &layout.places.measures;
        let bars = places.iter().filter(|place| place.system == 0).count();
        (bars, places.first().unwrap().right)
    };
    let mut harness = practice(egui::vec2(390.0, 760.0));
    assert_eq!(first_line(&harness).0, 2, "dense on a phone");
    tap_row(&mut harness, "Size and spacing");
    harness.run_steps(4);
    let slider = harness.get_by_label("Note spacing slider").rect();
    assert!(slider.height() >= 40.0, "a finger's height: {slider:?}");
    harness.snapshot("practice_size_phone");
    let end = slider.right_center() - egui::vec2(2.0, 0.0);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerMoved(end));
        harness.event(egui::Event::PointerButton {
            pos: end,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(3);
    }
    assert_eq!(
        harness.state().settings().practice_note_spacing,
        NoteSpacing::VeryWide.id()
    );
    assert_eq!(first_line(&harness).0, 1, "the score follows at once");
    assert_eq!(harness.state().view().note_spacing, NoteSpacing::Normal);

    // The full interface's spacing changes nothing here.
    let chosen = first_line(&harness);
    harness.state_mut().view_mut().note_spacing = NoteSpacing::ExtremelyDense;
    harness.run_steps(6);
    assert_eq!(first_line(&harness), chosen);
}

/// Every page behind the drawer's rows fits a phone, upright and sideways: it makes the drawer
/// no wider (the player stays where it is), and its way back is on the screen.
#[test]
fn the_drawers_pages_fit_a_phone() {
    let _gpu = common::lock_gpu();
    for size in [egui::vec2(390.0, 760.0), egui::vec2(844.0, 390.0)] {
        for (row, name) in PAGES {
            let mut harness = practice(size);
            let place = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
                harness.get_by_label(label).rect()
            };
            let (play, drawer) = (place(&harness, "Play"), place(&harness, "Fewer controls"));
            tap_row(&mut harness, row);
            harness.run_steps(6);
            harness.remove_cursor();
            harness.run_steps(2);
            if let Ok(folder) = std::env::var("GSCORE_SAVE_PRACTICE_PAGES") {
                let file = format!("{folder}/{name}_{}.png", size.x);
                harness.render().unwrap().save(file).unwrap();
            }
            // (The Tuner's page has a Play of its own only while it plays a tone.)
            assert_eq!(place(&harness, "Play"), play, "{row} at {size:?}");
            assert_eq!(place(&harness, "Fewer controls"), drawer, "{row}");
            let back = place(&harness, "Back");
            assert!(back.top() >= 40.0, "{row} at {size:?}: {back:?}");
        }
    }
}

#[test]
fn a_phones_sound_page_has_its_sources_and_tones() {
    let _gpu = common::lock_gpu();
    let mut harness = practice(egui::vec2(390.0, 760.0));
    tap_row(&mut harness, "Sound");
    harness.run_steps(4);
    harness.snapshot("practice_sound_phone");
    harness.get_by_label("MIDI synth").click();
    harness.run_steps(6);
    assert!(
        harness.query_by_label("Warm Jazz").is_none(),
        "the General MIDI programs instead of the tones"
    );
}

#[test]
fn a_phones_settings_page_chooses_the_click() {
    let _gpu = common::lock_gpu();
    let mut harness = practice(egui::vec2(390.0, 760.0));
    tap_row(&mut harness, "Settings");
    harness.run_steps(4);
    harness.get_by_label("Cowbell").click();
    harness.run_steps(4);
    assert_eq!(harness.state().settings().click_sound, "cowbell");
    harness.snapshot("practice_settings_phone");
}

const PAGES: [(&str, &str); 8] = [
    ("Sections", "practice_page_sections"),
    ("Tuner", "practice_page_tuner"),
    ("Transpose", "practice_page_transpose"),
    ("Sound", "practice_page_sound"),
    ("Staves", "practice_page_staves"),
    ("Settings", "practice_page_settings"),
    ("Size and spacing", "practice_page_size"),
    ("Mixer", "practice_page_mixer"),
];

#[test]
fn a_phones_count_in_page_has_half_a_bar_and_four_four() {
    let _gpu = common::lock_gpu();
    use gscore_play::CountInLength::{Bars, Half};
    let mut harness = practice(egui::vec2(390.0, 760.0));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let command = gscore_edit::Command::SetTimeSignature {
        measure: editor.cursor().measure,
        numerator: 3,
        denominator: 4,
    };
    let _ = editor.execute_command_merged(command, false).unwrap();
    harness.get_by_label("Count-in").click();
    harness.run_steps(4);
    if !harness.state().playback().count_in() {
        harness.get_by_label("Count in before playing").click();
        harness.run_steps(4);
    }
    let length = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().playback().count_in_kind().length
    };
    harness.get_by_label("Half a bar of count-in").click();
    harness.run_steps(4);
    assert_eq!(length(&harness), Bars(1), "three beats have no half");
    harness.snapshot("practice_count_in_phone");
    harness.get_by_label("Always in 4/4").click();
    harness.run_steps(4);
    harness.get_by_label("Half a bar of count-in").click();
    harness.run_steps(4);
    assert_eq!(length(&harness), Half);
}
