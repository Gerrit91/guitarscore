//! The app driven headlessly through its accessibility tree (as a user would click), plus
//! offscreen snapshots compared with `tests/snapshots/`.
//!
//! The snapshot test renders with wgpu and needs a GPU or a software Vulkan driver. If the
//! picture changes on purpose, regenerate with
//! `UPDATE_SNAPSHOTS=1 cargo test -p gscore-app --test test_app` and have a maintainer
//! review the new images before committing.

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
use egui_kittest::kittest::{NodeT as _, Queryable};
use gscore_app::{
    FilePosition, FileSelection, GuitarScoreApp, Keymap, MAX_RECENT_FILES, Output, Settings,
    ThemeChoice,
};

mod common;

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

/// The app with `file` opened (or failed to open), ready for interaction.
fn app_with(file: Option<PathBuf>) -> Harness<'static, GuitarScoreApp> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, file));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness
}

/// A window wide enough for the whole toolbar readout (a narrow one drops the position,
/// measure and tempo before it drops its own buttons).
fn wide_app_with(file: Option<PathBuf>) -> Harness<'static, GuitarScoreApp> {
    wide_app_with_settings(file, Settings::default())
}

/// [`wide_app_with`], with the app's settings set before it starts.
fn wide_app_with_settings(
    file: Option<PathBuf>,
    settings: Settings,
) -> Harness<'static, GuitarScoreApp> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                file,
                Keymap::default(),
                None,
                settings,
                None,
            )
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness
}

#[test]
fn a_file_given_at_start_opens_in_the_background() {
    let harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    let app = harness.state();
    assert_eq!(app.notice(), None);
    let document = app.document().expect("a document");
    assert_eq!(document.display_title(), "Steel Guitar DADGAD");
    harness.get_by_label("1 measure, 1 track");
}

#[test]
fn reopening_a_file_returns_to_the_cursor_and_selection_it_was_left_at() {
    let path = testdata("basic/steel_guitar_dadgad.gp");
    let settings = Settings {
        file_positions: vec![FilePosition {
            path: path.clone(),
            measure: 0,
            beat: 0,
            string: 2,
            selection: Some(FileSelection::Measures {
                anchor: 0,
                focus: 0,
                track: Some(0),
            }),
            ..FilePosition::default()
        }],
        ..Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                Some(path),
                Keymap::default(),
                None,
                settings.clone(),
                None,
            )
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    let editor = harness.state().document().expect("a document").editor();
    assert_eq!(editor.cursor().string, 2);
    assert!(editor.selection().is_some(), "the selection came back");
    assert!(harness.state().selection().is_some(), "the grid shows it");
}

#[test]
fn without_a_file_the_app_explains_how_to_open_one() {
    let harness = app_with(None);
    assert!(harness.state().document().is_none());
    harness.get_by_label("No file open");
}

#[test]
fn the_empty_workspace_offers_new_song_open_song_and_a_searchable_recent_list() {
    let settings = Settings {
        recent_files: vec![
            testdata("basic/note_lengths.gp"),
            testdata("basic/steel_guitar_dadgad.gp"),
        ],
        ..Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                None,
                Keymap::default(),
                None,
                settings.clone(),
                None,
            )
        });
    harness.run();
    // The two ways to start, with their keys, and both recent songs.
    harness.get_by_label("New song… Ctrl+N");
    harness.get_by_label("Open song… Ctrl+O");
    harness.get_by_label("note_lengths.gp");
    harness.get_by_label("steel_guitar_dadgad.gp");
    // The search narrows the table to what it matches.
    harness.get_by_label("Search recent songs").focus();
    harness
        .get_by_label("Search recent songs")
        .type_text("note");
    harness.run();
    assert!(harness.query_by_label("note_lengths.gp").is_some());
    assert!(
        harness.query_by_label("steel_guitar_dadgad.gp").is_none(),
        "the search hid the other song"
    );
    // Choosing a song prepares its first page next to the table.
    harness.get_by_label("note_lengths.gp").click();
    harness.step();
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the preview timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Recent song preview");
    // The chosen song opens from the workspace. The click is only queued until the next
    // frame, so `settle` steps first (and waits while the open runs).
    harness.get_by_label("Open selected song").click();
    settle(&mut harness);
    let Some(document) = harness.state().document() else {
        panic!(
            "the song did not open (notice: {:?})",
            harness.state().notice()
        );
    };
    assert_eq!(document.display_title(), "Note Lengths");
}

#[test]
fn command_palette_filters_and_runs_a_window_action_without_a_song() {
    let mut harness = app_with(None);
    harness.get_by_label("Tools").click();
    harness.run();
    harness
        .get_by_label("Command palette… Ctrl+Shift+P")
        .click();
    harness.run();
    harness.event(egui::Event::Text("palm-mute".into()));
    harness.run();
    // It needs a song: greyed, and Enter does nothing.
    harness.get_by_label("Note effect: Palm mute");
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.get_by_label("Note effect: Palm mute");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.event(egui::Event::Text("open_settings".into()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.get_by_label("Close Settings");
}

#[test]
fn svg_export_is_in_the_file_menu_and_the_command_palette() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Export").click();
    harness.run();
    harness.get_by_label("Images (SVG)");
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("Tools").click();
    harness.run();
    harness
        .get_by_label("Command palette… Ctrl+Shift+P")
        .click();
    harness.run();
    harness.event(egui::Event::Text("svg".into()));
    harness.run();
    harness.get_by_label("File: Export Images (SVG)…");
}

#[test]
fn transparent_images_are_a_switch_in_the_export_menu_and_the_palette() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    assert!(!harness.state().settings().transparent_images);
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Export").click();
    harness.run();
    harness.get_by_label("Transparent PNG images").click();
    harness.run();
    assert!(harness.state().settings().transparent_images);
    for _ in 0..2 {
        harness.key_press(egui::Key::Escape);
        harness.run();
    }
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::P,
    );
    harness.run();
    harness.event(egui::Event::Text("transparent png".into()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(!harness.state().settings().transparent_images);
}

#[test]
fn the_blink_on_the_beat_switch_is_kept_and_in_the_palette() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    assert!(harness.state().settings().blink_on_beat);
    harness.get_by_label("Count-in options").click();
    harness.run();
    harness.get_by_label("Blink on the beat").click();
    harness.run();
    assert!(!harness.state().settings().blink_on_beat);
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("Tools").click();
    harness.run();
    harness
        .get_by_label("Command palette… Ctrl+Shift+P")
        .click();
    harness.run();
    harness.event(egui::Event::Text("blink".into()));
    harness.run();
    assert!(
        harness
            .query_by_label_contains("Blink on the beat")
            .is_some(),
        "the switch is in the command palette"
    );
}

#[test]
fn a_recent_song_is_pinned_at_the_end_of_its_row() {
    let _gpu = common::lock_gpu();
    let songs = ["note_lengths", "steel_guitar_dadgad", "ornaments"];
    let settings = Settings {
        recent_files: songs
            .map(|name| testdata(&format!("basic/{name}.gp")))
            .to_vec(),
        ..Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .wgpu()
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                None,
                Keymap::default(),
                None,
                settings.clone(),
                None,
            )
        });
    harness.run();
    let hidden = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        harness.query_by_label(label).is_none()
    };
    // Its pin shows under the pointer only.
    assert!(hidden(&harness, "Pin ornaments.gp"));
    harness.get_by_label("ornaments.gp").hover();
    harness.run();
    assert!(hidden(&harness, "Pin note_lengths.gp"));
    let top = harness.get_by_label("note_lengths.gp").rect().top();
    harness.get_by_label("Pin ornaments.gp").click();
    harness.run();
    let pinned = harness.state().settings().pinned_recent_files;
    assert_eq!(pinned, [testdata("basic/ornaments.gp")]);
    assert_eq!(harness.get_by_label("ornaments.gp").rect().top(), top);
    // A pinned one always shows it, and a click lets it go.
    harness.get_by_label("Unpin ornaments.gp").hover();
    harness.run();
    harness.get_by_label("Unpin ornaments.gp").click();
    harness.run();
    assert!(harness.state().settings().pinned_recent_files.is_empty());
}

#[test]
fn the_empty_workspace_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let settings = Settings {
        recent_files: vec![
            testdata("basic/note_lengths.gp"),
            testdata("basic/steel_guitar_dadgad.gp"),
        ],
        ..Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .wgpu()
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                None,
                Keymap::default(),
                None,
                settings.clone(),
                None,
            )
        });
    harness.run();
    // Choose the first song so its first page shows next to the table.
    harness.get_by_label("note_lengths.gp").click();
    harness.step();
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the preview timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.snapshot("empty_workspace");
}

#[test]
fn a_new_empty_workspace_comes_from_the_tab_strip() {
    // Short frames: a double click must land within egui's 0.3 s window, and the default
    // frame is a quarter of a second long.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .with_step_dt(1.0 / 120.0)
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    assert!(harness.state().document().is_some());
    // The "+" after the tabs opens the empty workspace, without closing the tab.
    harness.get_by_label("New workspace").click();
    harness.run();
    assert!(harness.state().document().is_none(), "nothing active");
    harness.get_by_label_contains("Open a song");
    // The tab is still there, and clicking it brings the song back.
    let tab = harness
        .query_all_by_label_contains("Tab 1:")
        .next()
        .expect("the tab");
    tab.click();
    harness.run();
    assert!(harness.state().document().is_some(), "the tab came back");
    // The rest of the strip is there for the double click (egui's own detection, as on the
    // mixer's knobs); a physical double click cannot be replayed reliably here.
    harness.get_by_label_contains("Empty tab strip");
}

#[test]
fn the_grid_header_stays_while_the_tracks_scroll() {
    // A short panel, so the six tracks of the song do not fit.
    let settings = Settings {
        grid_height_chosen: Some(150.0),
        // The height was dragged for this song's six tracks; a song with another count
        // would open at its fitting height.
        grid_height_tracks: Some(6),
        ..Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                Some(testdata("basic/multi_staff.gp")),
                Keymap::default(),
                None,
                settings.clone(),
                None,
            )
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    let header = harness.get_by_label("Mixer view").rect();
    let track = harness.get_by_label("Track 1: Clean Guitar").rect();
    // Wheel down over the matrix: the rows move, the header stays.
    let grid = harness.get_by_label("Song grid").rect();
    harness.hover_at(grid.center());
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -220.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    let scrolled = harness.get_by_label("Track 1: Clean Guitar").rect();
    assert!(scrolled.top() < track.top(), "{scrolled:?} {track:?}");
    let still = harness.get_by_label("Mixer view").rect();
    assert!(
        (still.top() - header.top()).abs() < 0.5,
        "the header stayed: {still:?} {header:?}"
    );
}

#[test]
fn a_stored_panel_size_cannot_cover_the_window() {
    // A width saved while a bug grew the panel (or a hand-edited one) must not hide the
    // window: the panels keep room for the score.
    for width in [5000.0_f32, f32::INFINITY, f32::NAN] {
        let settings = Settings {
            track_panel_width: Some(width),
            edit_panel_width: Some(width),
            ..Settings::default()
        };
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .build_eframe(|cc| {
                GuitarScoreApp::with_settings(
                    &cc.egui_ctx,
                    Some(testdata("basic/note_lengths.gp")),
                    Keymap::default(),
                    None,
                    settings.clone(),
                    None,
                )
            });
        let started = Instant::now();
        while harness.state().is_busy() {
            assert!(started.elapsed() < Duration::from_secs(30), "timed out");
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run();
        // The track panel's first control is in the right half, and the palette's one in
        // the left half: the score has the middle.
        let track_panel = harness.get_by_label("Instrument").rect().left();
        assert!(
            track_panel > 500.0,
            "a stored width of {width} pushed the track panel to {track_panel}"
        );
        let palette = harness.get_by_label("Tie beat").rect().right();
        assert!(
            palette < 500.0,
            "a stored width of {width} pushed the edit palette to {palette}"
        );
    }
}

#[test]
fn the_track_panel_does_not_grow_by_itself() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    let panel = |harness: &Harness<'static, GuitarScoreApp>| {
        let rect = harness.get_by_label("Instrument").rect();
        (rect.left(), rect.top())
    };
    let before = panel(&harness);
    // A mouse move repaints the window; the panel must keep its size (a width that followed
    // the panel made it grow a little every frame).
    for step in 0..20 {
        harness.hover_at(egui::pos2(300.0 + 10.0 * step as f32, 300.0));
        harness.run();
    }
    let after = panel(&harness);
    assert!(
        (after.0 - before.0).abs() < 0.5 && (after.1 - before.1).abs() < 0.5,
        "the panel grew: {before:?} -> {after:?}"
    );
}

/// Drags the edge of a panel from `from_x` to `to_x` and lets go.
fn drag_panel_edge(harness: &mut Harness<'static, GuitarScoreApp>, from_x: f32, to_x: f32) {
    let y = 300.0;
    let from = egui::pos2(from_x, y);
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    // The drag starts once the mouse has moved with the button held.
    harness.hover_at(egui::pos2(from_x + (to_x - from_x) * 0.5, y));
    harness.step();
    harness.hover_at(egui::pos2(to_x, y));
    harness.step();
    harness.drop_at(egui::pos2(to_x, y));
    harness.run();
}

#[test]
fn a_panel_shrunk_by_dragging_can_be_made_wider_again() {
    // The remembered width sets where the panel starts, not how far it may be dragged:
    // shrinking it must not narrow its own maximum.
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let palette_width = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .settings()
            .edit_panel_width
            .expect("the palette's width")
    };
    let start = palette_width(&harness);
    // The palette is on the left: its right edge is the resize handle.
    drag_panel_edge(&mut harness, start - 2.0, start - 40.0);
    let narrow = palette_width(&harness);
    assert!(
        narrow < start - 20.0,
        "the palette shrank: {start} -> {narrow}"
    );
    // And back out again: the bug let it shrink but never grow.
    drag_panel_edge(&mut harness, narrow - 2.0, narrow + 120.0);
    let wide = palette_width(&harness);
    assert!(
        wide > narrow + 20.0,
        "the palette grew again: {narrow} -> {wide}"
    );
}

#[test]
fn the_track_panel_can_also_be_made_wider_after_shrinking() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    let panel_width = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .settings()
            .track_panel_width
            .expect("the track panel's width")
    };
    let start = panel_width(&harness);
    // The track panel is on the right (in a 1000 px window): its left edge is the handle.
    drag_panel_edge(&mut harness, 1000.0 - start + 2.0, 1000.0 - (start + 60.0));
    let narrow = panel_width(&harness);
    assert!(
        narrow > start + 20.0,
        "the track panel shrank: {start} -> {narrow}"
    );
    drag_panel_edge(
        &mut harness,
        1000.0 - narrow + 2.0,
        1000.0 - (narrow - 120.0),
    );
    let wide = panel_width(&harness);
    assert!(
        wide < narrow - 20.0,
        "the track panel grew again: {narrow} -> {wide}"
    );
}

/// The marks of the page open their editor on a click: the header's tempo and a bar's time
/// signature open the staff dialogs on that bar.
#[test]
fn a_click_on_the_tempo_or_the_time_signature_opens_its_dialog() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    cursor_to_measure(&mut harness, 2);
    harness.run();
    assert!(harness.query_by_label("Cancel").is_none());
    let tempo = harness
        .query_all_by_label("Edit the tempo of bar 1")
        .next()
        .expect("the header's tempo can be clicked");
    tempo.click();
    harness.run();
    // The tempo dialog is open, on the first bar (the cursor went there).
    harness.get_by_label("One beat per minute slower");
    let measure = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document.editor().cursor().measure.get()
    };
    assert_eq!(measure(&harness), 0);
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(harness.query_by_label("Cancel").is_none());

    harness
        .get_by_label("Edit the time signature of bar 1")
        .click();
    harness.run();
    assert!(
        harness.query_by_label("Cancel").is_some(),
        "the time signature dialog is open"
    );
    assert!(
        harness
            .query_by_label("One beat per minute slower")
            .is_none()
    );
}

/// A section name opens the section dialog of its bar, and a tuning in the header the
/// tuning dialog of its track.
#[test]
fn the_jumps_and_codas_dialog_sets_a_bars_signs() {
    let _gpu = common::lock_gpu();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 760.0))
        .wgpu()
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Jumps and codas").scroll_to_me();
    harness.run();
    harness.get_by_label("Jumps and codas").click();
    harness.run();
    harness.get_by_label("Segno").click();
    harness.run();
    harness.get_by_label("Dal segno al coda").click();
    harness.run();
    // One jump back per bar: D.C. replaces D.S. al coda, and back again.
    harness.get_by_label("Da capo (D.C.)").click();
    harness.run();
    harness.get_by_label("Dal segno al coda").click();
    harness.run();
    harness.snapshot("staff_directions_dialog");
    harness.get_by_label("OK").click();
    harness.run();
    let document = harness.state().document().unwrap();
    let measure = document.editor().cursor().measure;
    assert_eq!(
        document.song().directions(measure),
        [
            gscore_model::Direction::Segno,
            gscore_model::Direction::DaSegnoAlCoda
        ]
    );
    // The signs on the page open the dialog again, with the bar's signs chosen.
    let bar = measure.get() + 1;
    let mark = format!("Edit the jumps and codas of bar {bar}");
    // The segno at the bar's start and the jump at its end are each a click area.
    assert_eq!(harness.get_all_by_label(&mark).count(), 2);
    harness
        .get_all_by_label(&mark)
        .next()
        .unwrap()
        .scroll_to_me();
    harness.run();
    harness.get_all_by_label(&mark).next().unwrap().click();
    harness.run();
    harness.get_by_label("Segno").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    let document = harness.state().document().unwrap();
    assert_eq!(
        document.song().directions(measure),
        [gscore_model::Direction::DaSegnoAlCoda]
    );
}

#[test]
fn a_click_on_a_section_or_a_tuning_opens_its_dialog() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    harness
        .get_by_label("Edit the section of bar 5")
        .scroll_to_me();
    harness.run();
    harness.get_by_label("Edit the section of bar 5").click();
    harness.run();
    harness.get_by_label("Section title");
    let document = harness.state().document().unwrap();
    assert_eq!(document.editor().cursor().measure.get(), 4);
    harness.get_by_label("Cancel").click();
    harness.run();

    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    assert!(harness.query_by_label("Cancel").is_none());
    harness.get_by_label("Edit the tuning of track 1").click();
    harness.run();
    // The tuning dialog is open, with its strings.
    harness.get_by_label("String 1 note");
}

#[test]
fn a_click_on_the_score_title_edits_it_in_place() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let title = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .title()
            .to_owned()
    };
    assert_eq!(title(&harness), "Note Lengths");
    // The title on the page can be clicked to type a new one.
    harness.get_by_label("Edit title").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Score title").type_text("My Song");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(title(&harness), "My Song");
    assert!(harness.state().document().unwrap().is_dirty());
    // Escape drops what was typed.
    harness.get_by_label("Edit title").click();
    harness.run();
    harness.get_by_label("Score title").type_text("Nope");
    harness.run();
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert_eq!(title(&harness), "My Song", "Escape leaves the title alone");
    // The rename was one undo step.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(title(&harness), "Note Lengths");
}

#[test]
fn undo_and_redo_with_nothing_left_stay_quiet() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(
        harness.state().notice(),
        None,
        "nothing to undo is no notice"
    );
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    );
    harness.run();
    assert_eq!(
        harness.state().notice(),
        None,
        "nothing to redo is no notice"
    );
}

#[test]
fn files_that_cannot_be_opened_give_a_notice_not_a_crash() {
    for (file, expected) in [
        (testdata("basic/no_such_file.gp"), "cannot read"),
        (testdata("basic/README.md"), "cannot import"),
    ] {
        let harness = app_with(Some(file));
        let notice = harness.state().notice().expect("a notice");
        assert!(notice.contains(expected), "{notice}");
        assert!(harness.state().document().is_none());
        assert!(
            harness.state().messages_open(),
            "an error opens the messages"
        );
        harness.get_by_label("Close Notifications");
    }
}

#[test]
fn an_error_opens_the_messages_under_the_bell_and_stays_there() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness
        .state_mut()
        .set_notice("Not saved: the folder is read-only");
    harness.run();
    harness.state_mut().set_notice("Something went wrong");
    harness.run();
    assert!(harness.state().messages_open());
    harness.get_by_label_contains("Something went wrong");
    harness.snapshot("messages");
    harness.get_by_label("Close Notifications").click();
    harness.run();
    assert!(!harness.state().messages_open());
    assert_eq!(
        harness
            .query_all_by_label_contains("Something went wrong")
            .count(),
        0,
        "closed, the message is out of the way"
    );
    // The bell opens the list again; the message is still there.
    harness.get_by_label("Notifications").click();
    harness.run();
    harness.get_by_label_contains("Something went wrong");
    // Cleared, the window keeps its size and its footer, the buttons greyed out.
    harness.get_by_label("Clear all").click();
    harness.run();
    harness.get_by_label("No notifications");
    harness.snapshot("messages_empty");
}

#[test]
fn the_view_menu_switches_the_theme_and_the_toolbar_zooms() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Dark score").click();
    harness.run();
    assert_eq!(harness.state().view().theme, ThemeChoice::Dark);

    harness.get_by_label("Zoom in").click();
    harness.run();
    assert!((harness.state().view().zoom() - 1.25).abs() < 1e-4);
    // Back to 100 %, so the settings the other tests share are left as they were.
    harness.get_by_label("125 %").click();
    harness.run();
    assert!((harness.state().view().zoom() - 1.0).abs() < 1e-4);
    harness.state_mut().view_mut().theme = ThemeChoice::Light;
    harness.run();
}

#[test]
fn escape_closes_the_shared_windows() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    // About
    harness.get_by_label("Help").click();
    harness.run();
    harness.get_by_label("About GuitarScore").click();
    harness.run();
    harness.get_by_label("GuitarScore icon");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label("GuitarScore icon").is_none(),
        "Escape closes About"
    );

    // The application log
    harness.get_by_label("Help").click();
    harness.run();
    harness.get_by_label("Show app logs…").click();
    harness.run();
    harness.get_by_label("Refresh");
    harness.get_by_label("Close Application log");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label("Refresh").is_none(),
        "Escape closes the application log"
    );

    // Settings
    harness.get_by_label("Settings").click();
    harness.run();
    harness.get_by_label("Page layout");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label("Page layout").is_none(),
        "Escape closes Settings"
    );

    // History
    harness.get_by_label("History").click();
    harness.run();
    harness.get_by_label_contains("Newest first");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label_contains("Newest first").is_none(),
        "Escape closes History"
    );

    // New song (the song behind it stays)
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("New Ctrl+N").click();
    harness.run();
    harness.get_by_label("New song title");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label("New song title").is_none(),
        "Escape closes New song"
    );
    assert!(harness.state().document().is_some());
}

#[test]
fn help_about_shows_the_version() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("Help").click();
    harness.run();
    harness.get_by_label("About GuitarScore").click();
    harness.run();
    harness.get_by_label(&format!("Version {}", gscore_version::VERSION));
    harness.get_by_label("GuitarScore icon");
}

#[test]
fn the_page_matches_its_snapshot_in_both_themes() {
    let _gpu = common::lock_gpu();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .wgpu()
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.snapshot("steel_guitar_dadgad_light");
    harness.state_mut().view_mut().theme = ThemeChoice::Dark;
    harness.run();
    harness.snapshot("steel_guitar_dadgad_dark");
    harness.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::P,
    );
    harness.run();
    harness.event(egui::Event::Text("note".into()));
    harness.run();
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    harness.snapshot("command_palette");
    // Commands that take a value: what to type, and what one does before it runs.
    for (typed, enter, name) in [
        ("bend by", true, "command_palette_bend"),
        ("set_clef", true, "command_palette_edit"),
        // Nothing typed: the groups; then one of them, and a search with letters left out.
        ("", false, "command_palette_start"),
        ("go:", false, "command_palette_go"),
        ("note effect:", false, "command_palette_note_effect"),
        ("plm mt", false, "command_palette_forgiving"),
        // What cannot run now is greyed and says why.
        ("undo", false, "command_palette_greyed"),
        ("brush d-du -udu", false, "command_palette_pattern"),
        ("tone preset", true, "command_palette_tones"),
        // The score shows what the row would do; a long list ends above it.
        ("bend 1/2", false, "command_palette_preview"),
        ("ff", false, "command_palette_preview_list"),
    ] {
        harness.key_press(egui::Key::Escape);
        harness.run();
        harness.key_press_modifiers(
            egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
            egui::Key::P,
        );
        harness.run();
        harness.event(egui::Event::Text(typed.into()));
        harness.run();
        if enter {
            harness.key_press(egui::Key::Enter);
            harness.run();
        }
        harness.snapshot(name);
    }
}

#[test]
fn the_design_mode_overlay_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .wgpu()
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    // The design mode's guides, handles and buttons (a view mode, not part of the song).
    harness.state_mut().view_mut().design_mode = true;
    harness.run();
    harness.snapshot("design_mode");
    harness.state_mut().view_mut().theme = ThemeChoice::Dark;
    harness.run();
    harness.snapshot("design_mode_dark");
}

/// Marks are dragged to a place of their own in design mode: one undo step, a double-click
/// puts one back, and so do the line's reset and the whole song's.
#[test]
fn the_design_mode_moves_marks_by_hand() {
    // Short frames: the two clicks must land within egui's double-click window.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/ornaments.gp5")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    let moved = |harness: &Harness<'_, GuitarScoreApp>| {
        let song = harness
            .state()
            .document()
            .expect("a document")
            .song()
            .clone();
        song.staff_moved_marks(
            gscore_model::TrackIndex::new(0),
            gscore_model::StaffIndex::new(0),
        )
    };
    let label = "H or P of beat";
    assert!(harness.query_all_by_label_contains(label).next().is_none());
    harness.state_mut().view_mut().design_mode = true;
    harness.run();
    let center = |harness: &Harness<'_, GuitarScoreApp>| {
        let mark = harness.get_all_by_label_contains(label).next();
        mark.expect("a letter").rect().center()
    };
    let drag = |harness: &mut Harness<'_, GuitarScoreApp>, by: egui::Vec2| {
        let from = center(harness);
        harness.drag_at(from);
        harness.step();
        for part in [0.5, 1.0, 1.0] {
            harness.hover_at(from + by * part);
            harness.step();
        }
        harness.drop_at(from + by);
        harness.run();
        // It is where it was dropped.
        let off = center(harness) - (from + by);
        assert!(off.length() < 1.5, "{off:?}");
    };
    let start = center(&harness);
    drag(&mut harness, egui::vec2(30.0, -25.0));
    assert_eq!(moved(&harness).len(), 1);
    // Dragged on from there, then both drags undone, each one step.
    drag(&mut harness, egui::vec2(-10.0, 5.0));
    let twice = moved(&harness);
    for left in [1, 0] {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        harness.run();
        assert_eq!(moved(&harness).len(), left);
    }
    assert!((center(&harness) - start).length() < 0.5);
    drag(&mut harness, egui::vec2(30.0, -25.0));
    assert_ne!(moved(&harness), twice);
    // A double-click puts it back.
    let at = center(&harness);
    for _ in 0..2 {
        harness.drag_at(at);
        harness.drop_at(at);
    }
    harness.run();
    assert!(moved(&harness).is_empty());
    assert!((center(&harness) - start).length() < 0.5);
    // So does the menu of a right click.
    drag(&mut harness, egui::vec2(30.0, -25.0));
    let at = center(&harness);
    harness.hover_at(at);
    harness.run();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.run();
    harness.get_by_label("Reset to its usual place").click();
    harness.run();
    assert!(moved(&harness).is_empty());
    assert!((center(&harness) - start).length() < 0.5);
    // It stays in its bar however far the pointer goes, and can be taken again there.
    for (by, back) in [(900.0, -20.0), (-900.0, 20.0)] {
        let from = center(&harness);
        harness.drag_at(from);
        harness.step();
        for _ in 0..3 {
            harness.hover_at(from + egui::vec2(by, by));
            harness.step();
        }
        harness.drop_at(from + egui::vec2(by, by));
        harness.run();
        let off = center(&harness) - start;
        assert!(off.x.abs() > 1.0 && off.x.abs() < 700.0, "{off:?}");
        assert!(off.y.abs() > 20.0 && off.y.abs() < 130.0, "{off:?}");
        assert_eq!(off.x > 0.0, by > 0.0);
        drag(&mut harness, egui::vec2(0.0, back));
    }
    // The end of a slur is dragged on its own, and a double-click on it puts the slur back.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    let before = moved(&harness).len();
    let end = |harness: &Harness<'_, GuitarScoreApp>, name: &str| {
        let label = format!("{name}: Slur of beat");
        let dot = harness.get_all_by_label_contains(&label).next();
        dot.expect("an end").rect().center()
    };
    let (first, last) = (end(&harness, "Start"), end(&harness, "End"));
    let to = last + egui::vec2(4.0, -12.0);
    harness.drag_at(last);
    harness.step();
    for _ in 0..2 {
        harness.hover_at(to);
        harness.step();
    }
    harness.drop_at(to);
    harness.run();
    assert_eq!(moved(&harness).len(), before + 1);
    assert!((end(&harness, "End") - to).length() < 1.5);
    assert!((end(&harness, "Start") - first).length() < 0.5);
    for _ in 0..2 {
        harness.drag_at(to);
        harness.drop_at(to);
    }
    harness.run();
    assert_eq!(moved(&harness).len(), before);
    assert!((end(&harness, "End") - last).length() < 0.5);
    // The line's reset button puts it back too.
    drag(&mut harness, egui::vec2(5.0, 5.0));
    harness
        .get_all_by_label("Reset the line's layout")
        .rfind(|button| button.rect().center().y < start.y)
        .expect("the line's reset")
        .click();
    harness.run();
    assert!(moved(&harness).is_empty());
}

#[test]
fn the_arrow_keys_move_what_is_selected_in_the_design_mode() {
    let mut harness = wide_app_with(Some(testdata("basic/ornaments.gp5")));
    harness.state_mut().view_mut().design_mode = true;
    harness.run();
    let track = gscore_model::TrackIndex::new(0);
    let staff = gscore_model::StaffIndex::new(0);
    let bar = gscore_model::MeasureIndex::new(0);
    let song = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().clone()
    };
    let moved = |harness: &Harness<'static, GuitarScoreApp>| {
        song(harness).staff_moved_marks(track, staff).len()
    };
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().cursor()
    };
    let at = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        let mark = harness.get_all_by_label_contains(label).next();
        mark.expect("a mark").rect().center()
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, pos: egui::Pos2| {
        harness.drag_at(pos);
        harness.step();
        harness.drop_at(pos);
        harness.run();
    };
    let letter = "H or P of beat";
    let (start, before) = (at(&harness, letter), cursor(&harness));
    click(&mut harness, start);
    for _ in 0..3 {
        harness.key_press(egui::Key::ArrowRight);
        harness.step();
    }
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowUp);
    harness.run();
    let off = at(&harness, letter) - start;
    assert!((off - egui::vec2(3.0, -10.0)).length() < 0.6, "{off:?}");
    assert_eq!(cursor(&harness), before, "the score's cursor stays");
    // Pressed one after the other they are one step.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(moved(&harness), 0);
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    assert_eq!(moved(&harness), 1);
    // With Ctrl by five; with Alt it stays the mark's too.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowDown);
    harness.step();
    harness.key_press_modifiers(egui::Modifiers::ALT, egui::Key::ArrowUp);
    harness.run();
    let off = at(&harness, letter) - start;
    assert!((off - egui::vec2(0.0, 5.0)).length() < 0.6, "{off:?}");
    assert_eq!(cursor(&harness), before);
    // One end of a slur alone.
    let (first, last) = ("Start: Slur of beat", "End: Slur of beat");
    let (from, to) = (at(&harness, first), at(&harness, last));
    click(&mut harness, to);
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::ArrowUp);
    harness.run();
    assert!((at(&harness, first) - from).length() < 0.5);
    let off = at(&harness, last) - to;
    assert!((off - egui::vec2(0.0, -10.0)).length() < 0.6, "{off:?}");
    // A barline goes sideways, by the least there is at least.
    let line = at(&harness, "Barline of measure 1");
    click(&mut harness, line);
    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    assert!((song(&harness).measure_scale(track, staff, bar) - 1.0).abs() < 1e-6);
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    assert!(song(&harness).measure_scale(track, staff, bar) > 1.005);
    // After Escape, or without the mode, the keys are the cursor's.
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    assert_ne!(cursor(&harness), before);
    let here = at(&harness, letter);
    click(&mut harness, here);
    harness.state_mut().view_mut().design_mode = false;
    harness.run();
    let (places, before) = (moved(&harness), cursor(&harness));
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    assert_eq!(moved(&harness), places);
    assert_ne!(cursor(&harness), before);
}

#[test]
fn the_design_mode_reset_puts_a_lines_layout_back() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().view_mut().design_mode = true;
    harness.run();
    let scale = |harness: &Harness<'_, GuitarScoreApp>| -> f32 {
        harness
            .state()
            .document()
            .expect("a document")
            .song()
            .measure_scale(
                gscore_model::TrackIndex::new(0),
                gscore_model::StaffIndex::new(0),
                gscore_model::MeasureIndex::new(0),
            )
    };
    assert!((scale(&harness) - 1.0).abs() < 1e-6);
    // A barline drag sets a width; one undo puts it back (the Edit menu, as a user would).
    let from = harness.get_by_label("Barline of measure 1").rect().center();
    harness.drag_at(from);
    harness.step();
    let to = from + egui::vec2(50.0, 0.0);
    harness.hover_at(to);
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    assert!(scale(&harness) > 1.0, "{}", scale(&harness));
    harness.get_by_label("Edit").click();
    harness.run();
    harness.get_by_label_contains("Undo Ctrl+Z").click();
    harness.run();
    assert!((scale(&harness) - 1.0).abs() < 1e-6);
    // The reset button clears a line's widths and offsets in one step.
    let from = harness.get_by_label("Barline of measure 1").rect().center();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + egui::vec2(50.0, 0.0));
    harness.step();
    harness.hover_at(from + egui::vec2(50.0, 0.0));
    harness.step();
    harness.drop_at(from + egui::vec2(50.0, 0.0));
    harness.run();
    assert!(scale(&harness) > 1.0, "{}", scale(&harness));
    harness
        .get_all_by_label("Reset the line's layout")
        .next()
        .expect("a reset button")
        .click();
    harness.run();
    assert!((scale(&harness) - 1.0).abs() < 1e-6, "{}", scale(&harness));
}

#[test]
fn a_barline_dragged_in_the_design_mode_widens_the_bar() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.state_mut().view_mut().design_mode = true;
    harness.run();
    let from = harness.get_by_label("Barline of measure 1").rect().center();
    harness.drag_at(from);
    harness.step();
    let to = from + egui::vec2(60.0, 0.0);
    harness.hover_at(to);
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    let scale = harness
        .state()
        .document()
        .expect("a document")
        .song()
        .measure_scale(
            gscore_model::TrackIndex::new(0),
            gscore_model::StaffIndex::new(0),
            gscore_model::MeasureIndex::new(0),
        );
    assert!(scale > 1.05, "the drag widened the bar: {scale}");
    // A right click on a handle that changed something offers to put it back; on another not.
    let menu = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str, entry: &str| {
        let pos = harness.get_by_label(label).rect().center();
        harness.hover_at(pos);
        harness.run();
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
        harness.run();
        let there = harness.query_by_label(entry).map(|entry| entry.click());
        harness.run();
        there.is_some()
    };
    let song = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().clone()
    };
    let (bar, width) = ("Barline of measure 1", "Reset to its usual width");
    assert!(menu(&mut harness, bar, width));
    let first = gscore_model::MeasureIndex::new(0);
    let staff = gscore_model::StaffIndex::new(0);
    let track = gscore_model::TrackIndex::new(0);
    let scale = song(&harness).measure_scale(track, staff, first);
    assert!((scale - 1.0).abs() < 1e-6, "{scale}");
    // A dragged beat too.
    let (beat, place) = ("Move beat 2 of measure 1", "Reset to its usual place");
    assert!(!menu(&mut harness, beat, place));
    let from = harness.get_by_label(beat).rect().center();
    harness.drag_at(from);
    harness.step();
    for _ in 0..2 {
        harness.hover_at(from + egui::vec2(12.0, 0.0));
        harness.step();
    }
    harness.drop_at(from + egui::vec2(12.0, 0.0));
    harness.run();
    let at = gscore_model::BeatPosition {
        track,
        staff,
        measure: first,
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(1),
    };
    let spacing =
        |harness: &Harness<'static, GuitarScoreApp>| song(harness).beat(at).unwrap().spacing();
    assert!(spacing(&harness).is_some());
    assert!(menu(&mut harness, beat, place));
    assert_eq!(spacing(&harness), None);
}

#[test]
fn the_first_start_asks_about_updates_and_remembers_a_no() {
    let _gpu = common::lock_gpu();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .wgpu()
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.enable_automatic_update_check();
            app
        });
    harness.run();
    harness.snapshot("update_question");
    // "Don't check": nothing is sent, and the answer is kept.
    harness.get_by_label("Don't check").click();
    harness.run();
    assert_eq!(harness.state().settings().check_for_updates, Some(false));
    assert!(harness.query_by_label("Check daily").is_none());
}

#[test]
fn tuner_offsets_follow_the_string_across_modes_and_reset() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Tuner").click();
    harness.run();
    harness.get_by_label("String offsets").click();
    harness.run();
    let label = "String 6 offset in cents";
    harness.get_by_label(label).click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label(label).type_text("-2.5");
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.get_by_label("6: D2 -2.5¢").click();
    harness.run();
    harness.get_by_label("Play a tone").click();
    harness.run();
    harness.get_by_label("6: D2 -2.5¢");
    let reference = "Reference offset in cents";
    harness.get_by_label(reference).click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label(reference).type_text("10");
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.get_by_label("442.55 Hz");
    harness.get_by_label("Reset").click();
    harness.run();
    harness.get_by_label("440.00 Hz");
    assert!(harness.state().settings().tuner_references.is_empty());
    harness.get_by_label("6: D2 -2.5¢");
    harness.get_by_label("Listen").click();
    harness.run();
    harness.get_by_label("Reset offsets").click();
    harness.run();
    harness.get_by_label("6: D2");
    assert!(harness.state().settings().tuner_offsets.is_empty());
}

#[test]
fn collapsing_string_offsets_restores_the_tuner_height() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Tuner").click();
    harness.run();
    // Measure relative to the header because the window can move to fit the screen.
    let height = |h: &Harness<'_, GuitarScoreApp>| {
        h.get_by_label("Close").rect().top() - h.get_by_label("Listen").rect().top()
    };
    let initial = height(&harness);
    harness.get_by_label("String offsets").click();
    harness.run();
    assert!(height(&harness) > initial);
    harness.get_by_label("String offsets").click();
    harness.run();
    assert_eq!(height(&harness), initial);
}

#[test]
fn tuner_listening_offers_the_track_strings_and_input_settings() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Tuner").click();
    harness.run();
    harness.get_by_label("Chromatic");
    harness.get_by_label("Mute monitor").hover();
    harness.run_steps(45);
    harness.get_by_label_contains("monitored track");
    harness.get_by_label_contains("loud feedback");
    assert!(harness.query_by_label("Audio input device").is_none());
    harness.get_by_label("6: D2").click();
    harness.run();
    assert!(harness.query_by_label("Start listening").is_none());
    harness.get_by_label("Play a tone").click();
    harness.run();
    harness.get_by_label("Note to play");
    harness.get_by_label("Listen").click();
    harness.run();
    harness.get_by_label("Audio I/O…").click();
    common::settle(&mut harness);
    assert!(!harness.state().tuner_open());
    harness.get_by_label("Audio input channel");
}

#[test]
fn the_track_dialogs_match_their_snapshots() {
    let _gpu = common::lock_gpu();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .wgpu()
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Tuning: DADGAD…").click();
    harness.run();
    harness.snapshot("tuning_dialog");
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.get_by_label("Track properties").click();
    harness.run();
    harness.snapshot("rename_track_dialog");
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.get_by_label("Tuner").click();
    harness.run();
    harness.snapshot("tuner_listen_dialog");
    harness.get_by_label("Play a tone").click();
    harness.run();
    harness.snapshot("tuner_dialog");
    harness.get_by_label("Close").click();
    harness.run();
    harness.get_by_label("Instrument symbol").click();
    harness.run();
    harness.snapshot("symbol_picker");
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("Track color").click();
    harness.run();
    harness.snapshot("color_picker");
    harness.key_press(egui::Key::Escape);
    harness.run();
    // The Sound chain with an empty chain (the MIDI synth plays it), then the strings'
    // own dialog. The Sound section is last in the panel: bring it into view first.
    harness.get_by_label("MIDI synth").scroll_to_me();
    harness.run();
    harness.get_by_label("MIDI synth").click();
    harness.run();
    harness.get_by_label("Sound chain").click();
    harness.run();
    harness.run();
    // Forget a tone the song carries, so the chain starts from the default for the editors:
    // the program's OC-3, taken out here so the board starts empty.
    harness.get_by_label("Built-in tone").click();
    harness.run();
    harness.get_by_label("Block 1: Comp");
    // (The board's trash can and the track panel's list both offer it.)
    harness
        .query_all_by_label("Remove block 1")
        .next()
        .unwrap()
        .click();
    harness.run();
    harness.get_by_label("Block 1: +");
    harness.get_by_label("Block 2: +").click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run();
    harness.get_by_label("Block 2: Reverb");
    harness.snapshot("sound_chain_window");
    // An amp in the third place, switched to its lead voice.
    harness.get_by_label("Block 3: +").click();
    harness.run();
    harness.get_by_label("Amp").click();
    harness.run();
    harness.get_by_label("Lead").click();
    harness.run();
    harness.get_by_label("Block 3: Amp");
    harness.snapshot("sound_chain_amp");
    // A drive in front of it, and the reverb's knobs.
    harness.get_by_label("Block 1: +").click();
    harness.run();
    harness.get_by_label("Drive").click();
    harness.run();
    harness.get_by_label("Block 1: Drive");
    harness.snapshot("sound_chain_drive");
    // A compressor after the reverb, at its "All" ratio.
    harness.get_by_label("Block 4: +").click();
    harness.run();
    harness.get_by_label("Compressor").click();
    harness.run();
    harness.get_by_label("Block 4: Comp");
    harness.snapshot("sound_chain_compressor");
    // The 4-band EQ in the last place: its curve and columns have their own snapshot (the
    // window is taller than this small one).
    harness.get_by_label("Block 5: +").click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    harness.get_by_label("Block 5: EQ");
    harness.get_by_label("Block 2: Reverb").click();
    harness.run();
    // Park the mouse: the snapshot should not depend on whether the last click still
    // hovers the box.
    harness.hover_at(egui::pos2(600.0, 690.0));
    harness.run();
    harness.snapshot("sound_chain_reverb");
    // The strings' own window (their box opens it once PM synthesis plays the track).
    harness.get_by_label("Block 0: MIDI").click();
    harness.run();
    harness
        .query_all_by_label("PM Synthesis")
        .find(|node| node.rect().center().x < 700.0)
        .expect("the Sound chain window's source switch")
        .click();
    harness.run();
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    // The steel guitar played by modelled strings, to show its knobs beside the chain.
    harness
        .query_all_by_label_contains("Steel guitar")
        .last()
        .unwrap()
        .click();
    harness.run();
    // A track played by a hardware synthesizer: its port and channel, next to the two
    // internal sources.
    harness
        .query_all_by_label("MIDI out")
        .find(|node| node.rect().center().x < 700.0)
        .expect("the Sound chain window's source switch")
        .click();
    harness.run();
    harness.get_by_label("Block 0: MIDI out");
    harness.snapshot("sound_chain_midi_out");
    // A plugin instrument (M24): none chosen yet, so the box offers the installed
    // instruments (none in a test).
    harness
        .query_all_by_label("Plugin instrument")
        .find(|node| node.rect().center().x < 700.0)
        .expect("the Sound chain window's source switch")
        .click();
    harness.run();
    harness.get_by_label("Block 0: Plugin");
    harness.snapshot("sound_chain_plugin_instrument");
    assert!(
        harness
            .query_all_by_label_contains("Choose an instrument")
            .next()
            .is_some()
    );
}

#[test]
fn the_eq_curve_and_its_knob_columns_match_their_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 1000.0))
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("MIDI synth").click();
    harness.run();
    harness.get_by_label("Sound chain").click();
    harness.run();
    harness.run();
    harness.get_by_label("Built-in tone").click();
    harness.run();
    harness.get_by_label("Block 2: +").click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    harness.get_by_label("Block 2: EQ");
    // A bell lifted and another cut, so the curve shows its bands. The knobs type numbers
    // as the user does: the curve follows them and stays in step with the handles.
    let type_value = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str, value: &str| {
        harness.get_by_label(label).click();
        harness.run();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.get_by_label(label).type_text(value);
        harness.run();
        harness.key_press(egui::Key::Enter);
        harness.run();
    };
    type_value(&mut harness, "2 Gain value", "8.0");
    type_value(&mut harness, "2 Q value", "2.0");
    type_value(&mut harness, "3 Gain value", "-6.0");
    // Park the mouse off the knobs so no hover highlight depends on the last field.
    harness.hover_at(egui::pos2(600.0, 990.0));
    harness.run();
    // A curve (or needle) drawn anti-aliased differs a little between GPUs: on the CI
    // runner a few pixels are off by up to 1.5 (YIQ distance), none above 2.
    harness.snapshot_options("sound_chain_eq", &curve_tolerance());
}

#[test]
fn section_titles_sit_in_the_ruler() {
    let _gpu = common::lock_gpu();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .wgpu()
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Section").click();
    harness.run();
    harness.get_by_label("Section title").click();
    harness.get_by_label("Section title").type_text("Chorus");
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    harness.snapshot("grid_section_title");
}

#[test]
fn the_brush_dialog_sets_speed_and_timing() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Brush (strum) down").scroll_to_me();
    harness.run();
    harness.get_by_label("Brush (strum) down").click();
    harness.run();
    harness.snapshot("brush_dialog");
    harness.get_by_label("Spread over a 1/16 note").click();
    harness.run();
    harness.get_by_label("Ends on the beat").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    let document = harness.state().document().unwrap();
    let at = document.editor().cursor().position();
    let beat = document.song().beat(at).expect("the cursor is on a beat");
    assert_eq!(
        beat.stroke(gscore_model::StrokeKind::Brush),
        Some(gscore_model::Stroke {
            direction: gscore_model::StrokeDirection::Down,
            speed: 16,
            on_beat: false,
        })
    );
}

#[test]
fn the_staff_dialogs_match_their_snapshots() {
    let _gpu = common::lock_gpu();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .wgpu()
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Clef").click();
    harness.run();
    harness.snapshot("staff_clef_dialog");
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.get_by_label("Start repeat sign").click();
    harness.run();
    harness.snapshot("staff_repeats_dialog");
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.get_by_label("Swing feel").click();
    harness.run();
    harness.snapshot("staff_feel_dialog");
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.get_by_label("Fermata").click();
    harness.run();
    harness.snapshot("staff_fermata_dialog");
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.get_by_label("Key signature").click();
    harness.run();
    harness.snapshot("staff_key_dialog");
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.get_by_label("Tempo").click();
    harness.run();
    // The value has a small split pair beside it, as the transposition does.
    harness.get_by_label("One beat per minute slower");
    harness.get_by_label("One beat per minute faster");
    harness.snapshot("staff_tempo_dialog");
    harness.get_by_label("Cancel").click();
    harness.run();
    // The signs of every kind of window stand in the middle of their boxes.
    harness.key_press(egui::Key::Num5);
    harness.run();
    for (tile, name) in [
        ("Trill", "trill_dialog"),
        ("Tremolo picking", "tremolo_dialog"),
        ("Grace note", "grace_dialog"),
    ] {
        harness.get_by_label(tile).scroll_to_me();
        harness.run();
        harness.get_by_label(tile).click();
        harness.run();
        harness.snapshot(name);
        harness.get_by_label("Cancel").click();
        harness.run();
    }
}

#[test]
fn a_track_can_be_played_by_a_hardware_synthesizer() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("Sound chain").scroll_to_me();
    harness.run();
    harness.get_by_label("Sound chain").click();
    harness.run();
    harness.run();
    harness
        .query_all_by_label("MIDI out")
        .find(|node| node.rect().center().x < 700.0)
        .expect("the Sound chain window's source switch")
        .click();
    harness.run();
    {
        let playback = harness.state().playback();
        assert!(playback.track_is_midi_out(0));
        let routes = playback.midi_routes();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].0, 0, "the track's own route");
        assert_eq!(routes[0].1.port, None, "automatic until a port is chosen");
        assert_eq!(routes[0].1.channel, None, "automatic channel");
    }
    harness.get_by_label("Block 0: MIDI out");
    // Back to the internal synthesizer: the route is kept but no longer used.
    harness
        .query_all_by_label("MIDI synth")
        .find(|node| node.rect().center().x < 700.0)
        .expect("the Sound chain window's source switch")
        .click();
    harness.run();
    assert!(!harness.state().playback().track_is_midi_out(0));
}

#[test]
fn play_and_stop_drive_the_midi_output() {
    // Plays to ALSA's silent "Midi Through" port; skipped where there is none.
    const THROUGH: &str = "Midi Through";
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    if harness.state_mut().playback_mut().refresh_ports().is_err()
        || !harness
            .state()
            .playback()
            .ports()
            .iter()
            .any(|p| p.contains(THROUGH))
    {
        eprintln!("skipped: no \"{THROUGH}\" MIDI port");
        return;
    }
    let port = harness
        .state()
        .playback()
        .ports()
        .iter()
        .find(|p| p.contains(THROUGH))
        .cloned();
    harness.state_mut().playback_mut().choose_port(port);

    harness.get_by_label("Play").click();
    harness.step();
    let started = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Playing {
        assert!(started.elapsed() < Duration::from_secs(5), "did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(harness.state().notice(), None);
    harness.step();
    harness.get_by_label("Pause");
    harness.get_by_label("Measure 1");

    harness.get_by_label("Stop").click();
    harness.step();
    let stopping = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Stopped {
        assert!(stopping.elapsed() < Duration::from_secs(5), "did not stop");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gscore-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Steps the app until `done` or `seconds` have passed; false on timeout.
fn step_until(
    harness: &mut Harness<'static, GuitarScoreApp>,
    seconds: u64,
    done: impl Fn(&GuitarScoreApp) -> bool,
) -> bool {
    let started = Instant::now();
    while !done(harness.state()) {
        if started.elapsed() > Duration::from_secs(seconds) {
            return false;
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Waits until the built-in synthesizer plays (`None`), or returns why it cannot be
/// heard here, so the caller skips.
///
/// A runner may have no output device (an error), a device that never finishes opening
/// (a stuck ALSA plugin) or one that opens but never runs its callbacks. None of these
/// is a failure of the app, and all of them must skip rather than time out: the audio
/// tests check playback behaviour and cannot on such a machine.
fn wait_until_playing(harness: &mut Harness<'static, GuitarScoreApp>) -> Option<String> {
    step_until(harness, 10, |app| {
        app.playback().state() == gscore_play::PlayState::Playing
            || app.notice().is_some()
            || app.playback().error().is_some()
    });
    let playback = harness.state().playback();
    if playback.state() == gscore_play::PlayState::Playing {
        return None;
    }
    Some(
        harness
            .state()
            .notice()
            .map(str::to_owned)
            .or_else(|| playback.error())
            .unwrap_or_else(|| {
                if playback.is_loading() {
                    "the audio output was still opening after 10 s".to_owned()
                } else if playback.is_connected() {
                    "the audio output opened but never played".to_owned()
                } else {
                    "the audio output did not start".to_owned()
                }
            }),
    )
}

#[test]
fn outputs_are_chosen_and_labelled() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let playback = harness.state_mut().playback_mut();
    assert_eq!(*playback.output(), Output::Midi(None));
    assert_eq!(playback.output_label(), "MIDI (automatic)");
    assert_eq!(playback.soundfont(), None);

    let soundfont = PathBuf::from("/fonts/Piano.sf2");
    playback.use_soundfont(soundfont.clone());
    assert_eq!(*playback.output(), Output::Synth(soundfont.clone()));
    assert_eq!(playback.output_label(), "Synthesizer (Piano.sf2)");
    assert_eq!(playback.port(), None);

    // Switching to MIDI keeps the SoundFont on offer.
    playback.choose_port(Some("FLUID Synth".to_owned()));
    assert_eq!(playback.output_label(), "MIDI: FLUID Synth");
    assert_eq!(playback.port(), Some("FLUID Synth"));
    assert_eq!(playback.soundfont(), Some(soundfont.as_path()));
    harness.run();
}

#[test]
fn opening_a_song_starts_loading_the_synthesizer() {
    // A SoundFont is read on the player's own thread; no audio device is needed to start
    // it, so this also runs where playback cannot actually be heard.
    let dir = temp_dir("preload");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));

    // Choosing the synthesizer alone does not start it; a song opening does.
    harness.state_mut().playback_mut().use_soundfont(path);
    assert!(!harness.state().playback().is_connected());

    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .open(testdata("basic/note_lengths.gp"), &ctx);
    // Step (not `run`, which stops at a step limit while the loading spinner repaints)
    // until the file is open and the synthesizer is connected.
    assert!(
        step_until(&mut harness, 30, |app| {
            !app.is_busy()
                && app
                    .document()
                    .is_some_and(|document| document.display_title() == "Note Lengths")
        }),
        "the second file did not open"
    );
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Note Lengths"
    );
    assert!(
        harness.state().playback().is_connected(),
        "the synthesizer should load as soon as the song opens"
    );
}

#[test]
fn a_broken_soundfont_is_reported_and_editing_goes_on() {
    let dir = temp_dir("broken-sf2");
    let path = dir.join("broken.sf2");
    std::fs::write(&path, "not a soundfont").unwrap();
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    // The SoundFont must actually play the track (PM synthesis is the default for strings).
    harness.get_by_label("MIDI synth").scroll_to_me();
    harness.run();
    harness.get_by_label("MIDI synth").click();
    harness.run();
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.get_by_label("Play").click();
    assert!(
        step_until(&mut harness, 10, |app| app.notice().is_some()),
        "the problem is shown"
    );
    let notice = harness.state().notice().unwrap().to_owned();
    assert!(notice.contains("broken.sf2"), "{notice}");
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Stopped
    );
}

#[test]
fn play_and_stop_drive_the_built_in_synthesizer() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("synth");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);

    harness.get_by_label("Play").click();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    harness.step();
    harness.get_by_label("Pause");
    harness.get_by_label("Measure 1");
    assert_eq!(
        harness.state().playback().output_label(),
        "Synthesizer (sine.sf2)"
    );

    // A mixer slider goes straight to the player: playback keeps running and keeps
    // advancing instead of being stopped and rebuilt.
    let track = gscore_model::TrackIndex::new(0);
    let volume = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track_sound(track)
            .unwrap()
            .volume
    };
    let before = volume(&harness);
    let position = harness.state().playback().position();
    harness.get_by_label("Volume").decrement_accesskit();
    harness.run();
    assert_eq!(harness.state().notice(), None);
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Playing,
        "a mixer change must not stop playback"
    );
    assert!(
        step_until(&mut harness, 2, |app| app.playback().position() > position),
        "playback stopped advancing after a mixer change"
    );
    assert!(volume(&harness) < before);

    // Undo of a mixer change is live too (through the menu, because the slider may hold
    // the keyboard focus).
    harness.get_by_label("Edit").click();
    harness.step();
    harness.step();
    harness.get_by_label_contains("Undo Ctrl+Z").click();
    harness.run();
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Playing,
        "undoing a mixer change must not stop playback"
    );
    assert_eq!(volume(&harness), before);

    harness.get_by_label("Stop").click();
    assert!(
        step_until(&mut harness, 5, |app| app.playback().state()
            == gscore_play::PlayState::Stopped),
        "did not stop"
    );
}

/// Moves the cursor of the open document to `measure` (0-based), beat 1.
fn cursor_to_measure(harness: &mut Harness<'static, GuitarScoreApp>, measure: usize) {
    let document = harness.state_mut().document_mut().unwrap();
    let mut cursor = document.editor().cursor();
    cursor.measure = gscore_model::MeasureIndex::new(measure);
    cursor.beat = gscore_model::BeatIndex::new(0);
    document.editor_mut().set_cursor(cursor);
}

#[test]
fn playback_starts_at_the_cursor_and_resumes_where_it_paused() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("from-cursor");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    // With "return on stop" (the default) Space stops; pausing is what is tested here.
    harness.state_mut().set_return_on_stop(false);
    let playing = |app: &GuitarScoreApp| {
        app.playback().state() == gscore_play::PlayState::Playing || app.notice().is_some()
    };

    // Play from measure 3.
    cursor_to_measure(&mut harness, 2);
    harness.state_mut().play_pause();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    assert_eq!(harness.state().playback().current_measure(), Some(3));

    // Pause and play again without moving the cursor: it resumes where it paused (not
    // at the start of measure 3).
    std::thread::sleep(Duration::from_millis(200));
    harness.state_mut().play_pause();
    assert!(step_until(&mut harness, 5, |app| app.playback().state()
        == gscore_play::PlayState::Paused));
    let paused = harness.state().playback().position();
    harness.state_mut().play_pause();
    assert!(step_until(&mut harness, 5, playing));
    assert!(harness.state().playback().position() >= paused);
    assert_eq!(harness.state().playback().current_measure(), Some(3));

    // Pause, move the cursor to measure 1: playing starts there.
    harness.state_mut().play_pause();
    assert!(step_until(&mut harness, 5, |app| app.playback().state()
        == gscore_play::PlayState::Paused));
    cursor_to_measure(&mut harness, 0);
    harness.state_mut().play_pause();
    assert!(step_until(&mut harness, 5, |app| app
        .playback()
        .current_measure()
        == Some(1)
        && app.playback().state() == gscore_play::PlayState::Playing));

    // Stop, cursor to measure 2: Play starts at measure 2, not at the beginning.
    harness.state_mut().playback_mut().stop().unwrap();
    assert!(step_until(&mut harness, 5, |app| app.playback().state()
        == gscore_play::PlayState::Stopped));
    cursor_to_measure(&mut harness, 1);
    harness.state_mut().play_pause();
    assert!(step_until(&mut harness, 5, |app| app
        .playback()
        .current_measure()
        == Some(2)
        && app.playback().state() == gscore_play::PlayState::Playing));
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn stop_goes_back_to_where_playback_started_when_asked() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("return-on-stop");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.state_mut().set_return_on_stop(true);
    let measure = |app: &GuitarScoreApp| app.document().unwrap().editor().cursor().measure.get();

    cursor_to_measure(&mut harness, 1);
    // As the user does it: Space, then the toolbar's Stop. Once playing, the toolbar
    // repaints to move the position: a step, not `run` (which waits for the frames to
    // settle and gives up while the device starts).
    harness.key_press(egui::Key::Space);
    harness.step();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    // A bar at 120 bpm lasts two seconds: let the cursor follow into the next one.
    let moved = (0..60).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        harness.step();
        measure(harness.state()) >= 2
    });
    assert!(moved, "the cursor follows playback");
    harness.get_by_label("Stop").click();
    harness.step();
    // It stays back there, also while the audio thread catches up with the stop.
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
        assert_eq!(measure(harness.state()), 1);
    }
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Stopped
    );

    // Space while playing stops and goes back too (Return on Stop is on here).
    harness.key_press(egui::Key::Space);
    harness.step();
    assert!(step_until(&mut harness, 10, |app| app.playback().state()
        == gscore_play::PlayState::Playing));
    let moved = (0..60).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        harness.step();
        measure(harness.state()) >= 2
    });
    assert!(moved, "the cursor follows playback again");
    harness.key_press(egui::Key::Space);
    harness.run();
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
        assert_eq!(measure(harness.state()), 1);
    }
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Stopped
    );
}

#[test]
fn the_song_end_goes_back_to_where_playback_started() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("return-at-end");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.state_mut().playback_mut().set_loop_selection(false);
    let measure = |app: &GuitarScoreApp| app.document().unwrap().editor().cursor().measure.get();
    let last = harness.state().document().unwrap().song().measure_count() - 1;
    assert!(last >= 1);

    // The second-to-last bar: the cursor follows into the last one, and when the song
    // ends it goes back, as in Guitar Pro whatever Stop's setting says. Twice: Space again
    // plays from there (the player still stands at the end until the audio thread takes
    // the Play) and goes back again.
    cursor_to_measure(&mut harness, last - 1);
    for run in 0..2 {
        harness.state_mut().set_return_on_stop(run == 0);
        harness.key_press(egui::Key::Space);
        // One step, not `run`: once it plays, the meters keep the window repainting.
        harness.step();
        if let Some(why) = wait_until_playing(&mut harness) {
            eprintln!("skipped: no usable audio device ({why})");
            return;
        }
        let mut followed = false;
        let ended = (0..200).any(|_| {
            std::thread::sleep(Duration::from_millis(50));
            harness.step();
            followed |= measure(harness.state()) == last;
            harness.state().playback().state() == gscore_play::PlayState::Stopped
        });
        assert!(
            followed,
            "run {run}: the cursor follows playback into the last bar"
        );
        assert!(ended, "run {run}: the song did not end");
        for _ in 0..5 {
            std::thread::sleep(Duration::from_millis(20));
            harness.step();
            assert_eq!(measure(harness.state()), last - 1, "run {run}");
        }
    }
}

#[test]
fn a_jump_while_playing_is_where_stop_goes_back_to() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("return-after-jump");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.state_mut().set_return_on_stop(true);
    let measure = |app: &GuitarScoreApp| app.document().unwrap().editor().cursor().measure.get();

    cursor_to_measure(&mut harness, 0);
    harness.state_mut().play_pause();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    // Two bars on while playing: playback goes on from bar 3, and Stop goes back there,
    // not to bar 1 where it started.
    harness.state_mut().next_bar();
    harness.state_mut().next_bar();
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(50));
        harness.step();
    }
    harness.get_by_label("Stop").click();
    harness.step();
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
        assert_eq!(measure(harness.state()), 2);
    }
}

/// The first track of the open document.
fn first_track<'a>(harness: &'a Harness<'static, GuitarScoreApp>) -> gscore_model::TrackView<'a> {
    harness
        .state()
        .document()
        .unwrap()
        .song()
        .track(gscore_model::TrackIndex::new(0))
        .unwrap()
}

#[test]
fn the_track_grid_mixes_and_undoes_tracks() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Track 1: Steel Guitar");
    assert!(!first_track(&harness).is_muted());

    harness.get_by_label("M").click();
    harness.run();
    assert!(first_track(&harness).is_muted());
    harness.get_by_label("M").click();
    harness.run();
    assert!(!first_track(&harness).is_muted());

    harness.get_by_label("S").click();
    harness.run();
    assert!(first_track(&harness).is_soloed());
    harness.get_by_label("S").click();
    harness.run();
    assert!(!first_track(&harness).is_soloed());

    // The volume slider is reachable by assistive technology and moves the model.
    let before = harness
        .state()
        .document()
        .unwrap()
        .song()
        .track_sound(gscore_model::TrackIndex::new(0))
        .unwrap()
        .volume;
    harness.get_by_label("Volume").decrement_accesskit();
    harness.run();
    let after = harness
        .state()
        .document()
        .unwrap()
        .song()
        .track_sound(gscore_model::TrackIndex::new(0))
        .unwrap()
        .volume;
    assert!(
        after < before,
        "volume did not go down: {before} -> {after}"
    );

    // The dB readout is a click-to-type field here too, as in the mixer.
    harness.get_by_label("Volume in decibels").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Volume in decibels").type_text("-6.0");
    harness.key_press(egui::Key::Enter);
    harness.run();
    let typed = harness
        .state()
        .document()
        .unwrap()
        .song()
        .track_sound(gscore_model::TrackIndex::new(0))
        .unwrap()
        .volume;
    assert!(
        typed < after,
        "the typed level did not apply: {after} -> {typed}"
    );

    // A pan knob is exposed too (dragging it is covered by the model tests).
    harness.get_by_label("Pan");

    // The View menu hides and shows the panel again.
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Track grid").click();
    harness.run();
    assert!(harness.query_by_label("Song grid").is_none());
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Track grid").click();
    harness.run();
    harness.get_by_label("Song grid");
}

/// A double click on a track's fader resets it to 0 dB (its own short frame time: the
/// default 250 ms per step would put the two clicks beyond egui's double-click window).
#[test]
fn a_double_click_on_a_track_fader_resets_it_to_0_db() {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .with_step_dt(0.01)
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    let volume = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track_sound(gscore_model::TrackIndex::new(0))
            .unwrap()
            .volume
    };
    // Away from unity first, so the reset has something to do.
    harness.get_by_label("Volume").decrement_accesskit();
    harness.run();
    assert!(volume(&harness) < 127);
    for _ in 0..2 {
        harness.get_by_label("Volume").click();
        harness.step();
    }
    assert_eq!(volume(&harness), 127, "the fader did not go back to 0 dB");
}

/// A double click resets a mixer strip's fader to 0 dB too, the track's and the master's,
/// each as one undo step.
#[test]
fn a_double_click_on_a_mixer_fader_resets_it_to_0_db() {
    // Short frames: the two clicks of a double click must land inside egui's window.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .with_step_dt(1.0 / 120.0)
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/steel_guitar_dadgad.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Mixer view").click();
    harness.run();
    let track_volume = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track_sound(gscore_model::TrackIndex::new(0))
            .unwrap()
            .volume
    };
    let master_volume = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .master_mix()
            .volume
    };
    // Away from unity first, so the reset has something to do.
    {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor
            .execute_command(gscore_edit::Command::SetTrackVolume {
                track: gscore_model::TrackIndex::new(0),
                volume: 64,
            })
            .unwrap();
        editor
            .execute_command(gscore_edit::Command::SetMasterVolume { volume: 64 })
            .unwrap();
    }
    harness.run();
    assert_eq!(track_volume(&harness), 64);

    let track = harness.get_by_label("Volume Steel Guitar").rect();
    click_frames(&mut harness, track.center(), 2);
    assert_eq!(track_volume(&harness), 127, "the strip fader did not reset");

    // One undo step for the double click, back to where it started.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(gscore_edit::Command::Undo)
        .unwrap();
    harness.run();
    assert_eq!(
        track_volume(&harness),
        64,
        "one undo step for the double click"
    );

    let master = harness.get_by_label("Master volume").rect();
    click_frames(&mut harness, master.center(), 2);
    assert_eq!(
        master_volume(&harness),
        gscore_model::MASTER_UNITY,
        "the master strip's fader did not reset"
    );
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(gscore_edit::Command::Undo)
        .unwrap();
    harness.run();
    assert_eq!(
        master_volume(&harness),
        64,
        "one undo step for the double click"
    );
}

/// The sound of the first track.
fn first_sound(harness: &Harness<'static, GuitarScoreApp>) -> gscore_model::TrackSound {
    harness
        .state()
        .document()
        .unwrap()
        .song()
        .track_sound(gscore_model::TrackIndex::new(0))
        .unwrap()
}

/// One drum part's own tone in the drum track's sound payload (the sixth track).
#[derive(Debug)]
struct SongDrumPart {
    chain: gscore_app::chain_settings::ChainSetting,
    level: u8,
}

fn song_drum_part(harness: &Harness<'static, GuitarScoreApp>, id: &str) -> Option<SongDrumPart> {
    let document = harness.state().document()?;
    let json = document
        .song()
        .track(gscore_model::TrackIndex::new(5))?
        .sound_state()?;
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let part = value
        .get("drum_parts")?
        .as_array()?
        .iter()
        .find(|part| part.get("part").and_then(serde_json::Value::as_str) == Some(id))?;
    Some(SongDrumPart {
        chain: serde_json::from_value(part.get("chain")?.clone()).ok()?,
        level: part
            .get("level")
            .and_then(serde_json::Value::as_u64)
            .and_then(|level| u8::try_from(level).ok())
            .unwrap_or(127),
    })
}

#[test]
fn performer_and_name_are_edited_and_undone_together() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Track properties").click();
    harness.run();
    harness.get_by_label("Track name").click();
    harness.get_by_label("Track name").type_text(" Lead");
    harness.run();
    harness.get_by_label("Played by").click();
    harness.run();
    harness.get_by_label("Played by").type_text("Denis");
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(first_track(&harness).name(), "Steel Guitar Lead");
    harness.get_by_label("Denis");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(first_track(&harness).name(), "Steel Guitar");
    assert!(harness.query_by_label("Denis").is_none());
}

#[test]
fn the_track_panel_edits_the_shown_track() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    // The panel is open by default and shows the first track (on PM synthesis).
    harness.get_by_label("Instrument");

    // The General MIDI program changes and is undoable: the MIDI synth's table lists it.
    let before = first_sound(&harness).program;
    harness.get_by_label("MIDI synth").scroll_to_me();
    harness.run();
    harness.get_by_label("MIDI synth").click();
    harness.run();
    assert!(
        harness.query_by_label("24: Nylon Str Guitar").is_some(),
        "the program table did not show"
    );
    harness.get_by_label("24: Nylon Str Guitar").click();
    harness.run();
    assert_eq!(first_sound(&harness).program, 24);
    assert_ne!(before, 24);
    // Close the preset list first: keys go to the score only when no popup is open.
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(first_sound(&harness).program, before);

    // The drum-kit flag (the label text and the checkbox share the name; click the box).
    // It is in the Instrument section, above the Sound section the panel was scrolled to.
    harness
        .get_all_by_role_and_label(egui::Role::CheckBox, "Drum kit")
        .next()
        .unwrap()
        .scroll_to_me();
    harness.run();
    harness
        .get_all_by_role_and_label(egui::Role::CheckBox, "Drum kit")
        .next()
        .unwrap()
        .click();
    harness.run();
    assert!(first_track(&harness).is_percussion());
    harness
        .get_all_by_role_and_label(egui::Role::CheckBox, "Drum kit")
        .next()
        .unwrap()
        .click();
    harness.run();
    assert!(!first_track(&harness).is_percussion());

    // The instrument symbol is a grid of clickable symbols; one click chooses it.
    assert_eq!(first_track(&harness).symbol(), None);
    harness.get_by_label("Instrument symbol").click();
    harness.run();
    harness.get_by_label("Banjo").click();
    harness.run();
    assert_eq!(
        first_track(&harness).symbol(),
        Some(gscore_model::InstrumentSymbol::Banjo)
    );
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(first_track(&harness).symbol(), None);

    // The capo and the string count live in the tuning dialog.
    harness.get_by_label("Tuning: DADGAD…").click();
    harness.run();
    harness
        .get_all_by_role_and_label(egui::Role::SpinButton, "Capo")
        .next()
        .unwrap()
        .increment_accesskit();
    harness.run();
    harness
        .get_all_by_role_and_label(egui::Role::SpinButton, "Strings")
        .next()
        .unwrap()
        .increment_accesskit();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(first_track(&harness).capo().unwrap(), 1);
    assert_eq!(first_track(&harness).string_count(), 7);

    // A rename in place: click the name, type, Enter. One step too.
    let panel_right = |harness: &Harness<'_, GuitarScoreApp>| {
        harness.get_by_label_contains("Tuning:").rect().right()
    };
    let before = panel_right(&harness);
    harness.get_by_label("Edit track name").click();
    harness.run();
    harness.get_by_label("Name field").click();
    harness.get_by_label("Name field").type_text(" Lead");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(first_track(&harness).name(), "Steel Guitar Lead");
    // Escape leaves the name as it was.
    harness.get_by_label("Edit track name").click();
    harness.run();
    harness.get_by_label("Name field").type_text(" X");
    harness.run();
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert_eq!(first_track(&harness).name(), "Steel Guitar Lead");

    // The rename button is another way in, with the same window.
    harness.get_by_label("Track properties").click();
    harness.run();
    harness.get_by_label("Track name").click();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.get_by_label("Track name").type_text("Renamed");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(first_track(&harness).name(), "Renamed");
    // The same window sets the short name written before the staves; the name stays.
    harness.get_by_label("Track properties").click();
    harness.run();
    // It shows the file's own short name; typed over, it gets a new one.
    harness.get_by_label("Short name").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.get_by_label("Short name").type_text("st.gtr.");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(first_track(&harness).short_name(), "st.gtr.");
    assert_eq!(first_track(&harness).name(), "Renamed");

    // Neither editing a name nor a name too long for the header widens the panel (the
    // full-width tuning button keeps its right edge): the name is shortened instead.
    harness.get_by_label("Edit track name").click();
    harness.run();
    assert!(
        (panel_right(&harness) - before).abs() < 0.5,
        "while editing"
    );
    harness
        .get_by_label("Name field")
        .type_text(" with a name much longer than the header");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(first_track(&harness).name().ends_with("than the header"));
    assert!(
        (panel_right(&harness) - before).abs() < 0.5,
        "the panel grew from {before} to {}",
        panel_right(&harness)
    );
}

/// Runs frames until background jobs are done and the UI stops repainting. It steps first,
/// so a click that starts a background job is processed; while a job runs, the UI may
/// repaint for more frames than `Harness::run` allows (the "Opening…" bar, the player
/// measured again as its contents change), so those frames are stepped, not run. The
/// final `try_run` shows what the job produced.
fn settle(harness: &mut Harness<'static, GuitarScoreApp>) {
    let started = Instant::now();
    harness.step();
    while harness.state().is_busy() || harness.try_run().is_err() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_settings_window_edits_song_information_and_undoes_it() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();

    let texts = |harness: &Harness<'static, GuitarScoreApp>| {
        let info = harness.state().document().unwrap().song().info();
        (info.title, info.artist)
    };
    let before = texts(&harness);
    let write = |harness: &mut Harness<'static, GuitarScoreApp>, field: &str, text: &str| {
        harness.get_by_label(field).click();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        for letter in text.chars() {
            harness.get_by_label(field).type_text(&letter.to_string());
            harness.run();
        }
    };
    // The song has each letter as soon as it is typed.
    write(&mut harness, "Title field", "New Title");
    assert_eq!(texts(&harness), ("New Title".to_owned(), before.1.clone()));
    write(&mut harness, "Artist field", "New Artist");
    let after = ("New Title".to_owned(), "New Artist".to_owned());
    assert_eq!(texts(&harness), after);

    // Each field is one undo step, taken back with the window closed ...
    harness.get_by_label("Close Settings").click();
    harness.run();
    let undo = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        harness.run();
    };
    undo(&mut harness);
    assert_eq!(texts(&harness), ("New Title".to_owned(), before.1.clone()));
    // ... or open.
    harness.state_mut().open_settings();
    harness.run();
    undo(&mut harness);
    assert_eq!(texts(&harness), before);
    for _ in 0..2 {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
        harness.run();
    }
    assert_eq!(texts(&harness), after);
}

#[test]
fn the_settings_window_follows_the_song_in_front() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .open(testdata("basic/steel_guitar_dadgad.gp"), &ctx);
    settle(&mut harness);
    let title = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .title()
            .to_owned()
    };
    assert_eq!(title(&harness), "Steel Guitar DADGAD");
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    // A title typed for the second song stays with it when the first comes to the front.
    harness.get_by_label("Title field").click();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness
        .get_by_label("Title field")
        .type_text("Typed for the second");
    harness.run();
    harness.get_by_label_contains("Tab 1:").click();
    harness.run();
    assert_eq!(title(&harness), "Note Lengths");
    harness.get_by_label_contains("Tab 2:").click();
    harness.run();
    assert_eq!(title(&harness), "Typed for the second");
}

#[test]
fn recent_files_are_remembered_and_open_from_the_file_menu() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    assert!(
        harness
            .state()
            .settings()
            .recent_files
            .iter()
            .any(|path| path.ends_with("steel_guitar_dadgad.gp"))
    );
    // Open another file, then come back to the first through File > Open Recent.
    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .open(testdata("basic/note_lengths.gp"), &ctx);
    settle(&mut harness);
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Note Lengths"
    );
    assert!(
        harness
            .state()
            .settings()
            .recent_files
            .first()
            .is_some_and(|path| path.ends_with("note_lengths.gp"))
    );

    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Open Recent").click();
    harness.run();
    harness.get_by_label("steel_guitar_dadgad.gp").click();
    settle(&mut harness);
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Steel Guitar DADGAD"
    );
    assert!(
        harness
            .state()
            .settings()
            .recent_files
            .first()
            .is_some_and(|path| path.ends_with("steel_guitar_dadgad.gp"))
    );
}

/// The File menu lists the newest songs; the older ones are found by name.
#[test]
fn a_song_opened_long_ago_is_found_by_its_name() {
    let recent = (0..60)
        .map(|index| testdata("basic/note_lengths.gp").with_file_name(format!("song{index}.gp")))
        .collect();
    let mut harness = empty_workspace_at(800.0, recent);
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Open Recent").click();
    harness.run();
    // Each is in the list of the empty workspace too.
    assert_eq!(harness.query_all_by_label("song19.gp").count(), 2);
    assert_eq!(harness.query_all_by_label("song20.gp").count(), 1);
    harness.get_by_label("Search Recent Songs…").click();
    harness.run();
    harness.get_by_label("Go: song0.gp");
    harness.event(egui::Event::Text("song57".to_owned()));
    harness.run();
    harness.get_by_label("Go: song57.gp");
    assert!(harness.query_by_label("Go: song0.gp").is_none());
}

#[test]
fn the_empty_workspace_suggests_recent_files() {
    let settings = Settings {
        reopen_last_file: false,
        recent_files: vec![
            testdata("basic/note_lengths.gp"),
            testdata("basic/steel_guitar_dadgad.gp"),
        ],
        ..Settings::default()
    };
    let mut harness = app_with_settings(settings);
    assert!(harness.state().document().is_none());
    // The empty workspace lists the recent songs; choosing one previews its first page,
    // and the open button opens it.
    harness.get_by_label("Recent songs");
    harness.get_by_label("note_lengths.gp").click();
    settle(&mut harness);
    harness.get_by_label("Recent song preview");
    harness.get_by_label("Open selected song").click();
    settle(&mut harness);
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Note Lengths"
    );
}

/// The empty workspace in a window `height` tall, with `recent` songs remembered.
fn empty_workspace_at(height: f32, recent: Vec<PathBuf>) -> Harness<'static, GuitarScoreApp> {
    let settings = Settings {
        reopen_last_file: false,
        recent_files: recent,
        ..Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, height))
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                None,
                Keymap::default(),
                None,
                settings.clone(),
                None,
            )
        });
    harness.run();
    harness
}

#[test]
fn the_empty_workspace_without_a_recent_song_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = empty_workspace_at(800.0, Vec::new());
    // No song to preview: the page's placeholder is centered in it.
    harness.snapshot("empty_workspace_placeholder");
}

#[test]
fn the_empty_workspace_centers_its_content_vertically() {
    let recent = || vec![testdata("basic/note_lengths.gp")];
    let short = empty_workspace_at(800.0, recent());
    let tall = empty_workspace_at(1000.0, recent());
    let short_top = short.get_by_label("Open a song").rect().top();
    let tall_top = tall.get_by_label("Open a song").rect().top();
    // The extra room of the taller window is split above and below the block.
    assert!(
        (tall_top - short_top - 100.0).abs() < 2.0,
        "{short_top} -> {tall_top}"
    );
    // It does not sit at the top of the view, and starts with the logo.
    let logo = short.get_by_label("GuitarScore logo").rect();
    assert!(logo.top() > 100.0 && logo.bottom() < short_top, "{logo:?}");
}

#[test]
fn a_long_recent_list_scrolls_in_its_own_pane() {
    let recent = (0..MAX_RECENT_FILES)
        .map(|index| testdata("basic/note_lengths.gp").with_file_name(format!("song{index}.gp")))
        .collect();
    let mut harness = empty_workspace_at(800.0, recent);
    // The rows past the list's room are out of sight; the wheel over the list moves them.
    let first = harness.get_by_label("song0.gp").rect();
    let later = format!("song{}.gp", MAX_RECENT_FILES.saturating_sub(1));
    let before = harness.get_by_label(&later).rect().top();
    let heading = harness.get_by_label("Open a song").rect();
    // Point at the list but not at a row: a row's hover text would open a tooltip that
    // keeps repainting.
    harness.hover_at(egui::pos2(first.right() + 100.0, first.center().y));
    harness.run();
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -200.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    let after = harness.get_by_label(&later).rect().top();
    assert!(after < before - 50.0, "{before} -> {after}");
    // The page itself stayed where it was: only the list scrolled.
    let moved = harness.get_by_label("Open a song").rect();
    assert!(
        (moved.top() - heading.top()).abs() < 2.0,
        "the page moved with the list: {:?} -> {moved:?}",
        heading
    );
}

/// The player bar's "back to start" button switches the setting the Settings window has.
#[test]
fn the_player_bar_switches_going_back_to_the_start_on_stop() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let back = harness.state().settings().return_on_stop;
    harness.get_by_label("Return on Stop").click();
    harness.run();
    assert_eq!(harness.state().settings().return_on_stop, !back);
    harness.get_by_label("Return on Stop").click();
    harness.run();
    assert_eq!(harness.state().settings().return_on_stop, back);
}

#[test]
fn ctrl_equals_zooms_and_ctrl_zero_resets() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Equals);
    harness.run();
    assert!((harness.state().view().zoom() - 1.25).abs() < 1e-4);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num0);
    harness.run();
    assert!((harness.state().view().zoom() - 1.0).abs() < 1e-4);
}

#[test]
fn a_trackpad_pinch_over_the_score_zooms_it() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let before = harness.state().view().zoom();
    // The score fills the middle of the window between the two panels.
    harness.hover_at(egui::pos2(500.0, 300.0));
    harness.run();
    harness.input_mut().events.push(egui::Event::Zoom(1.5));
    harness.run();
    let zoomed_in = harness.state().view().zoom();
    assert!(
        (zoomed_in - before * 1.5).abs() < 1e-4,
        "{before} -> {zoomed_in}"
    );
    harness
        .input_mut()
        .events
        .push(egui::Event::Zoom(2.0 / 3.0));
    harness.run();
    assert!((harness.state().view().zoom() - before).abs() < 1e-4);

    // Ctrl + two-finger scroll (how a pinch arrives on desktops without a pinch event)
    // zooms the same way; egui smooths the wheel over a few frames.
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 80.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Trackpad,
        modifiers: egui::Modifiers::COMMAND,
    });
    harness.run_steps(20);
    let wheeled = harness.state().view().zoom();
    assert!(
        wheeled > before + 0.01,
        "Ctrl+scroll did not zoom: {wheeled}"
    );
}

/// Ctrl+wheel belongs to what is under the pointer: over a side panel it leaves the
/// score's zoom alone.
#[test]
fn ctrl_scroll_over_a_panel_does_not_zoom_the_score() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let before = harness.state().view().zoom();
    // The edit palette fills the left edge of the window.
    harness.hover_at(egui::pos2(60.0, 300.0));
    harness.run();
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 80.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Trackpad,
        modifiers: egui::Modifiers::COMMAND,
    });
    harness.run_steps(20);
    assert!((harness.state().view().zoom() - before).abs() < 1e-6);
}

#[test]
fn ctrl_zooms_the_score_and_ctrl_shift_the_interface() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let interface = |harness: &Harness<'static, GuitarScoreApp>| harness.ctx.zoom_factor();
    // Ctrl+- shrinks the score only (egui's own interface zoom is off).
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Minus);
    harness.run();
    assert!((harness.state().view().zoom() - 0.8).abs() < 1e-4);
    assert!(
        (interface(&harness) - 1.0).abs() < 1e-4,
        "the interface stays"
    );
    // Ctrl+Shift+- and Ctrl+Shift++ size the interface, not the score.
    let both = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    harness.key_press_modifiers(both, egui::Key::Minus);
    harness.run();
    assert!(interface(&harness) < 0.95, "{}", interface(&harness));
    assert!(
        (harness.state().view().zoom() - 0.8).abs() < 1e-4,
        "the score stays"
    );
    harness.key_press_modifiers(both, egui::Key::Plus);
    harness.key_press_modifiers(both, egui::Key::Plus);
    harness.run();
    assert!(interface(&harness) > 1.05, "{}", interface(&harness));
    assert!(
        (harness.state().settings().interface_zoom - interface(&harness)).abs() < 1e-4,
        "remembered in the settings"
    );
    // Ctrl+0 resets the score, Ctrl+Shift+0 the interface.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Num0);
    harness.run();
    assert!((harness.state().view().zoom() - 1.0).abs() < 1e-4);
    assert!(interface(&harness) > 1.05);
    harness.key_press_modifiers(both, egui::Key::Num0);
    harness.run();
    assert!((interface(&harness) - 1.0).abs() < 1e-4);
}

#[test]
fn the_edit_palette_sets_lengths_effects_and_the_measure_header() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));

    // A note length applies to the cursor's beat.
    harness.get_by_label("1/8").click();
    harness.run();
    let value = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document
            .song()
            .beat(document.editor().cursor().position())
            .unwrap()
            .note_value()
            .unwrap()
            .value()
    };
    assert_eq!(value(&harness), 8);

    // Enter a note on the cursor's string, then toggle an effect on it.
    harness.key_press(egui::Key::Num4);
    harness.run();
    harness.get_by_label("Palm mute").click_accesskit();
    harness.run();
    let palm_muted = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document
            .song()
            .beat(document.editor().cursor().position())
            .is_some_and(|beat| {
                let string = document.editor().cursor().string;
                let mut notes = beat.notes();
                // The cursor alone means its own note of the chord.
                notes.any(|n| n.is_palm_muted() && n.string().unwrap().get() == string)
            })
    };
    assert!(palm_muted(&harness));
    harness.get_by_label("Palm mute").click_accesskit();
    harness.run();
    assert!(!palm_muted(&harness));

    harness.get_by_label("Rest").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .beat(
                harness
                    .state()
                    .document()
                    .unwrap()
                    .editor()
                    .cursor()
                    .position()
            )
            .unwrap()
            .kind(),
        gscore_model::BeatKind::Rest
    );
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();

    // The measure tempo (measure 1 is the song's initial tempo too), in its dialog.
    harness.get_by_label("Tempo").scroll_to_me();
    harness.run();
    harness.get_by_label("Tempo").click();
    harness.run();
    harness
        .get_by_label("Tempo value")
        .set_value_accesskit(130.0);
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(harness.state().document().unwrap().song().tempo(), 130);
    // Undo puts the field back to the song's tempo, not the value last typed.
    let shown_tempo = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .get_by_label("Tempo value")
            .accesskit_node()
            .numeric_value()
    };
    let original = harness.state().document().unwrap().song().clone();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    let tempo = harness.state().document().unwrap().song().tempo();
    assert_ne!(tempo, original.tempo());
    harness.get_by_label("Tempo").click();
    harness.run();
    assert_eq!(shown_tempo(&harness), Some(f64::from(tempo)));
    harness.get_by_label("Cancel").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    harness.run();
    harness.get_by_label("Tempo").click();
    harness.run();
    assert_eq!(shown_tempo(&harness), Some(130.0));
    harness.get_by_label("Cancel").click();
    harness.run();

    // Voice 2.
    harness.get_by_label("Voice 2").scroll_to_me();
    harness.run();
    harness.get_by_label("Voice 2").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .voice
            .get(),
        1
    );
}

#[test]
fn a_measure_selection_is_shared_with_the_editor_for_copy_and_paste() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    // Select the first measure in the grid (a click only places the cursor; shift-click
    // selects from the cursor's bar).
    let rect = harness.get_by_label("Song grid").rect();
    // The matrix now starts under the pinned ruler: its rect is the first track row.
    let pos = rect.left_top() + egui::vec2(24.0 * 0.0 + 12.0, 12.0);
    click_with(&mut harness, pos, egui::Modifiers::SHIFT);
    assert!(matches!(
        harness.state().document().unwrap().editor().selection(),
        Some(gscore_edit::Selection::Measures { .. })
    ));
}

#[test]
fn the_view_menu_shows_the_track_panel() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Instrument");

    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Track panel").click();
    harness.run();
    assert!(harness.query_by_label("Instrument").is_none());

    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label("Track panel").click();
    harness.run();
    harness.get_by_label("Instrument");
}

#[test]
fn clicking_the_song_grid_puts_the_cursor_on_the_bar_without_selecting_it() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let rect = harness.get_by_label("Song grid").rect();
    // The third measure, first track: 24 px square cells (the ruler is a separate strip).
    let cell = |measure: usize| rect.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 12.0);
    // A selection first: the click drops it (and the loop it turned on).
    click_with(&mut harness, cell(1), egui::Modifiers::SHIFT);
    assert!(harness.state().selection().is_some());
    assert!(harness.state().playback().loop_selection());
    left_click_at(&mut harness, cell(2));
    let editor = harness.state().document().unwrap().editor();
    let cursor = editor.cursor();
    assert_eq!(cursor.measure, gscore_model::MeasureIndex::new(2));
    assert_eq!(cursor.beat, gscore_model::BeatIndex::new(0));
    assert_eq!(cursor.track, gscore_model::TrackIndex::new(0));
    assert!(editor.selection().is_none());
    assert!(harness.state().selection().is_none());
    assert!(!harness.state().playback().loop_selection());
    // Shift-click selects from the cursor's bar.
    click_with(&mut harness, cell(4), egui::Modifiers::SHIFT);
    let selected = harness.state().selection().unwrap();
    assert_eq!((selected.start(), selected.end()), (2, 4));
}

#[test]
fn shift_clicking_another_tracks_row_grows_the_selection_to_every_track() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    let rect = harness.get_by_label("Song grid").rect();
    let cell = |measure: usize, track: usize| {
        rect.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 24.0 * track as f32 + 12.0)
    };
    let selected = |harness: &Harness<'static, GuitarScoreApp>| {
        let selection = harness.state().selection().expect("a grid selection");
        (selection.start(), selection.end(), selection.track)
    };
    // Bars 2-4 of the second track.
    left_click_at(&mut harness, cell(1, 1));
    click_with(&mut harness, cell(3, 1), egui::Modifiers::SHIFT);
    assert_eq!(selected(&harness), (1, 3, Some(1)));
    // In the same row: still that track.
    click_with(&mut harness, cell(4, 1), egui::Modifiers::SHIFT);
    assert_eq!(selected(&harness), (1, 4, Some(1)));
    // In the row above, even inside the selected bars: every track.
    click_with(&mut harness, cell(2, 0), egui::Modifiers::SHIFT);
    assert_eq!(selected(&harness), (1, 4, None));
    // And it stays every track, growing as before.
    click_with(&mut harness, cell(5, 1), egui::Modifiers::SHIFT);
    assert_eq!(selected(&harness), (1, 5, None));

    // From a clicked tile (only the cursor, nothing selected yet): Shift-click in its row
    // selects that track, in the row above the same bar every track.
    left_click_at(&mut harness, cell(2, 1));
    assert!(harness.state().selection().is_none());
    click_with(&mut harness, cell(2, 0), egui::Modifiers::SHIFT);
    assert_eq!(selected(&harness), (2, 2, None));
    left_click_at(&mut harness, cell(2, 1));
    click_with(&mut harness, cell(4, 1), egui::Modifiers::SHIFT);
    assert_eq!(selected(&harness), (2, 4, Some(1)));
}

#[test]
fn dragging_in_the_song_grid_selects_one_track_or_all() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    let rect = harness.get_by_label("Song grid").rect();
    let cell = |measure: usize, track: usize| {
        rect.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 24.0 * track as f32 + 12.0)
    };
    let selection = |harness: &Harness<'static, GuitarScoreApp>| harness.state().selection();

    // Within the first track's row: bars of that track only.
    harness.hover_at(cell(1, 0));
    harness.drag_at(cell(1, 0));
    harness.run();
    // The first movement starts the drag; keep it inside the starting bar.
    harness.hover_at(cell(1, 0) + egui::vec2(4.0, 0.0));
    harness.run();
    harness.hover_at(cell(3, 0));
    harness.run();
    harness.drop_at(cell(3, 0));
    harness.run();
    let selected = selection(&harness).unwrap();
    assert_eq!(
        (selected.start(), selected.end(), selected.track),
        (1, 3, Some(0))
    );
    assert!(matches!(
        harness.state().document().unwrap().editor().selection(),
        Some(gscore_edit::Selection::Measures {
            track: Some(track),
            ..
        }) if track == gscore_model::TrackIndex::new(0)
    ));

    // Leaving the row on to another track makes it every track; coming back makes it one.
    // (A drag pressed on the selection moves its bars: a click drops the selection first.)
    left_click_at(&mut harness, cell(5, 0));
    harness.hover_at(cell(1, 0));
    harness.drag_at(cell(1, 0));
    harness.run();
    harness.hover_at(cell(1, 0) + egui::vec2(4.0, 0.0));
    harness.run();
    harness.hover_at(cell(1, 1));
    harness.run();
    assert_eq!(selection(&harness).unwrap().track, None);
    harness.hover_at(cell(1, 0));
    harness.run();
    assert_eq!(selection(&harness).unwrap().track, Some(0));
    harness.drop_at(cell(1, 0));
    harness.run();

    // A click on the ruler's measure numbers places the cursor; shift-click selects whole
    // bars across every track, from the cursor's bar. (Below the numbers are the sections.)
    left_click_at(&mut harness, cell(2, 0) - egui::vec2(0.0, 35.0));
    assert!(selection(&harness).is_none());
    click_with(
        &mut harness,
        cell(3, 0) - egui::vec2(0.0, 35.0),
        egui::Modifiers::SHIFT,
    );
    let selected = selection(&harness).unwrap();
    assert_eq!(
        (selected.start(), selected.end(), selected.track),
        (2, 3, None)
    );
}

#[test]
fn a_grid_drag_keeps_the_bar_it_was_pressed_on() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    let rect = harness.get_by_label("Song grid").rect();
    let cell = |measure: usize| rect.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 12.0);
    let selected = |harness: &Harness<'static, GuitarScoreApp>| {
        let selection = harness.state().selection().unwrap();
        (selection.start(), selection.end())
    };

    // Dragged to the left, bar by bar: the pressed bar stays selected.
    harness.hover_at(cell(6));
    harness.drag_at(cell(6));
    harness.run();
    for measure in (2..6).rev() {
        harness.hover_at(cell(measure));
        harness.run();
        assert_eq!(selected(&harness), (measure, 6), "dragged to bar {measure}");
    }
    harness.drop_at(cell(2));
    harness.run();
    assert_eq!(selected(&harness), (2, 6));

    // Pressed at a bar's right edge, the first movement crossing into the next bar: the
    // selection starts at the pressed bar. (A drag pressed on the selection moves its
    // bars: a click drops the selection first.)
    left_click_at(&mut harness, cell(8));
    let edge = cell(3) + egui::vec2(10.0, 0.0);
    harness.hover_at(edge);
    harness.drag_at(edge);
    harness.run();
    harness.hover_at(edge + egui::vec2(8.0, 0.0));
    harness.run();
    assert_eq!(selected(&harness), (3, 4));
    harness.drop_at(edge + egui::vec2(8.0, 0.0));
    harness.run();
    assert_eq!(selected(&harness), (3, 4));
}

#[test]
fn after_a_grid_click_shift_arrows_select_whole_bars_there() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    let rect = harness.get_by_label("Song grid").rect();
    let cell = |measure: usize, track: usize| {
        rect.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 24.0 * track as f32 + 12.0)
    };
    let shift = |harness: &mut Harness<'static, GuitarScoreApp>, key: egui::Key| {
        harness.key_press_modifiers(egui::Modifiers::SHIFT, key);
        harness.run();
    };
    let selected = |harness: &Harness<'static, GuitarScoreApp>| {
        let selection = harness.state().selection().expect("a grid selection");
        (selection.anchor, selection.focus, selection.track)
    };
    let last = harness.state().document().unwrap().song().measure_count() - 1;

    // From the clicked bar, in its track, a bar per key.
    left_click_at(&mut harness, cell(3, 1));
    shift(&mut harness, egui::Key::ArrowRight);
    shift(&mut harness, egui::Key::ArrowRight);
    assert_eq!(selected(&harness), (3, 5, Some(1)));
    assert!(matches!(
        harness.state().document().unwrap().editor().selection(),
        Some(gscore_edit::Selection::Measures { .. })
    ));
    for _ in 0..3 {
        shift(&mut harness, egui::Key::ArrowLeft);
    }
    assert_eq!(selected(&harness), (3, 2, Some(1)), "back over the start");
    shift(&mut harness, egui::Key::End);
    assert_eq!(selected(&harness), (3, last, Some(1)));
    shift(&mut harness, egui::Key::ArrowRight);
    assert_eq!(
        selected(&harness),
        (3, last, Some(1)),
        "not past the last bar"
    );
    shift(&mut harness, egui::Key::Home);
    assert_eq!(selected(&harness), (3, 0, Some(1)));
    // Up or down: every track, as a drag off the row; back again: the one track.
    shift(&mut harness, egui::Key::ArrowUp);
    assert_eq!(selected(&harness), (3, 0, None));
    shift(&mut harness, egui::Key::ArrowRight);
    assert_eq!(selected(&harness), (3, 1, None), "still every track");
    shift(&mut harness, egui::Key::ArrowDown);
    assert_eq!(selected(&harness), (3, 1, Some(1)), "back on its row");
    shift(&mut harness, egui::Key::ArrowDown);
    assert_eq!(selected(&harness), (3, 1, None));
    shift(&mut harness, egui::Key::ArrowUp);
    assert_eq!(selected(&harness), (3, 1, Some(1)));
    // Pressed again and again, one press the other way still comes back.
    for _ in 0..5 {
        shift(&mut harness, egui::Key::ArrowUp);
    }
    assert_eq!(selected(&harness), (3, 1, None));
    shift(&mut harness, egui::Key::ArrowDown);
    assert_eq!(selected(&harness), (3, 1, Some(1)), "one press back");
    left_click_at(&mut harness, cell(4, 0));
    shift(&mut harness, egui::Key::ArrowDown);
    assert_eq!(selected(&harness), (4, 4, None), "from the cursor's bar");
    shift(&mut harness, egui::Key::ArrowUp);
    assert_eq!(selected(&harness), (4, 4, Some(0)));

    // A drag's selection goes on the same way.
    harness.hover_at(cell(1, 0));
    harness.drag_at(cell(1, 0));
    harness.run();
    harness.hover_at(cell(2, 0));
    harness.run();
    harness.drop_at(cell(2, 0));
    harness.run();
    shift(&mut harness, egui::Key::ArrowRight);
    assert_eq!(selected(&harness), (1, 3, Some(0)));

    // After a click on the page, Shift+arrows select beats in the score again.
    let page = harness.get_by_label("Score page").rect();
    left_click_at(
        &mut harness,
        egui::pos2(page.left() + 250.0, page.top() + 300.0),
    );
    shift(&mut harness, egui::Key::ArrowRight);
    assert!(matches!(
        harness.state().document().unwrap().editor().selection(),
        Some(gscore_edit::Selection::Beats { .. })
    ));
    assert!(harness.state().selection().is_none());
}

#[test]
fn copy_and_delete_act_on_a_one_track_grid_selection() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    let notes = |harness: &Harness<'static, GuitarScoreApp>, track: usize, measure: usize| {
        let document = harness.state().document().unwrap();
        let at = gscore_model::BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: gscore_model::TrackIndex::new(track),
            measure: gscore_model::MeasureIndex::new(measure),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(0),
        };
        document.song().beat(at).map_or_else(Vec::new, |beat| {
            beat.notes()
                .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
                .collect()
        })
    };
    let rect = harness.get_by_label("Song grid").rect();
    // One bar of the first track: a click puts the cursor there, shift-click selects it.
    let select = |harness: &mut Harness<'static, GuitarScoreApp>, measure: usize| {
        let cell = rect.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 12.0);
        left_click_at(harness, cell);
        click_with(harness, cell, egui::Modifiers::SHIFT);
    };

    let source = notes(&harness, 0, 0);
    assert!(!source.is_empty(), "the first bar has notes");
    let other = notes(&harness, 1, 1);
    select(&mut harness, 0);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();
    select(&mut harness, 1);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::V);
    harness.run();
    assert_eq!(notes(&harness, 0, 1), source, "the copied track's bar");
    assert_eq!(
        notes(&harness, 1, 1),
        other,
        "the other track did not change"
    );

    // Delete clears the selected track's notes only.
    select(&mut harness, 1);
    harness.key_press(egui::Key::Delete);
    harness.run();
    assert!(notes(&harness, 0, 1).is_empty());
    assert_eq!(notes(&harness, 1, 1), other);
}

/// Right-clicks at `pos` (kittest's helpers only click the primary button).
fn right_click_at(harness: &mut Harness<'static, GuitarScoreApp>, pos: egui::Pos2) {
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();
}

/// Clicks at `pos` with the primary button.
fn left_click_at(harness: &mut Harness<'static, GuitarScoreApp>, pos: egui::Pos2) {
    click_with(harness, pos, egui::Modifiers::NONE);
}

/// Clicks `times` times at `pos` with the primary button, a frame per press and release
/// (short frames put the two clicks of a double click inside egui's window).
fn click_frames(harness: &mut Harness<'static, GuitarScoreApp>, pos: egui::Pos2, times: usize) {
    harness.hover_at(pos);
    for _ in 0..times {
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
    }
    harness.run();
}

/// Double-clicks at `pos` with the primary button, both clicks in one frame (as a quick
/// double click arrives).
fn double_click_at(harness: &mut Harness<'static, GuitarScoreApp>, pos: egui::Pos2) {
    harness.hover_at(pos);
    for _ in 0..2 {
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
    harness.run();
}

/// Left-clicks at `pos` with `modifiers` held.
fn click_with(
    harness: &mut Harness<'static, GuitarScoreApp>,
    pos: egui::Pos2,
    modifiers: egui::Modifiers,
) {
    harness
        .input_mut()
        .events
        .push(egui::Event::ModifiersChanged(modifiers));
    harness.hover_at(pos);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    harness.run();
    harness
        .input_mut()
        .events
        .push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
}

/// Right-clicks the name part of a track row (the controls are on the right).
fn right_click_track(harness: &mut Harness<'static, GuitarScoreApp>, label: &str) {
    let rect = harness.get_by_label(label).rect();
    right_click_at(harness, rect.left_center() + egui::vec2(60.0, 0.0));
}

/// The only track cannot be deleted, and the greyed entry says why.
#[test]
fn the_only_track_is_kept_and_the_menu_says_why() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    right_click_track(&mut harness, "Track 1: Steel Guitar");
    let delete = harness.get_by_label("Delete track");
    assert!(delete.accesskit_node().is_disabled());
    delete.hover();
    harness.run_steps(40);
    harness.get_by_label("A song has at least one track");
}

#[test]
fn a_track_row_offers_add_delete_duplicate_and_rename_with_undo() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    right_click_track(&mut harness, "Track 1: Steel Guitar");
    harness.get_by_label("Duplicate track").click();
    harness.run();
    assert_eq!(harness.state().document().unwrap().song().track_count(), 2);
    harness.get_by_label("Track 2: Steel Guitar 2");

    right_click_track(&mut harness, "Track 1: Steel Guitar");
    harness.get_by_label("Track properties…").click();
    harness.run();
    harness.get_by_label("Track name").click();
    harness.get_by_label("Track name").type_text(" 2");
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(first_track(&harness).name(), "Steel Guitar 2");

    right_click_track(&mut harness, "Track 1: Steel Guitar 2");
    harness.get_by_label("Delete track").click();
    harness.run();
    assert_eq!(harness.state().document().unwrap().song().track_count(), 1);
    assert!(harness.state().notice().is_none());
}

#[test]
fn a_single_click_on_a_track_name_in_the_grid_does_not_open_the_rename_window() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    let row = harness.get_by_label("Track 1: Steel Guitar").rect();
    // On the name, left of the eye, mute and solo.
    left_click_at(&mut harness, row.left_center() + egui::vec2(60.0, 0.0));
    harness.run();
    assert!(harness.query_by_label("Track name").is_none());
    // It shows the track, as before.
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .track
            .get(),
        0
    );
}

#[test]
fn a_double_click_on_a_track_name_in_the_grid_opens_the_rename_window() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    let row = harness.get_by_label("Track 1: Steel Guitar").rect();
    let name = row.left_center() + egui::vec2(60.0, 0.0);
    double_click_at(&mut harness, name);
    // The row's own rename window, at once on the name.
    harness.get_by_label("Track name").click();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness
        .get_by_label("Track name")
        .type_text("Renamed by click");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(first_track(&harness).name(), "Renamed by click");
}

/// The app built with `settings`, waiting until opening finishes.
fn app_with_settings(settings: Settings) -> Harness<'static, GuitarScoreApp> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                None,
                Keymap::default(),
                None,
                settings,
                None,
            )
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness
}

#[test]
fn the_last_file_reopens_at_startup() {
    // Settings written before tabs existed only know one file; it still reopens.
    let settings = Settings {
        reopen_last_file: true,
        last_file: Some(testdata("basic/note_lengths.gp")),
        ..Settings::default()
    };
    let harness = app_with_settings(settings);
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Note Lengths"
    );
}

#[test]
fn every_open_tab_is_restored_at_startup() {
    let settings = Settings {
        reopen_last_file: true,
        open_files: vec![
            testdata("basic/note_lengths.gp"),
            testdata("basic/steel_guitar_dadgad.gp"),
        ],
        active_file: Some(testdata("basic/note_lengths.gp")),
        ..Settings::default()
    };
    let harness = app_with_settings(settings);
    assert_eq!(harness.state().tab_count(), 2, "both tabs come back");
    assert_eq!(
        harness.state().tab_document(0).unwrap().display_title(),
        "Note Lengths"
    );
    assert_eq!(
        harness.state().tab_document(1).unwrap().display_title(),
        "Steel Guitar DADGAD"
    );
    // The tab that was active last time is active again.
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Note Lengths"
    );
}

#[test]
fn a_missing_tab_is_skipped_at_startup() {
    let settings = Settings {
        reopen_last_file: true,
        open_files: vec![
            testdata("basic/no_such_file.gp"),
            testdata("basic/note_lengths.gp"),
        ],
        active_file: Some(testdata("basic/note_lengths.gp")),
        ..Settings::default()
    };
    let harness = app_with_settings(settings);
    assert_eq!(harness.state().tab_count(), 1, "only the file that exists");
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Note Lengths"
    );
    assert_eq!(harness.state().notice(), None);
}

#[test]
fn closing_and_reopening_remembers_every_open_tab() {
    // Build the settings one app would write after opening two files, then start afresh
    // with them: both tabs must come back.
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .open(testdata("basic/steel_guitar_dadgad.gp"), &ctx);
    settle(&mut harness);
    assert_eq!(harness.state().tab_count(), 2);
    let saved = harness.state().settings();
    assert_eq!(saved.open_files.len(), 2);
    assert_eq!(
        saved.active_file.as_deref(),
        Some(testdata("basic/steel_guitar_dadgad.gp").as_path())
    );

    let harness = app_with_settings(saved);
    assert_eq!(harness.state().tab_count(), 2);
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Steel Guitar DADGAD"
    );
}

#[test]
fn the_same_file_is_never_open_in_two_tabs() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let ctx = harness.ctx.clone();
    assert_eq!(harness.state().tab_count(), 1);

    // Opening the file that is already open switches to its tab instead of adding another.
    harness
        .state_mut()
        .open(testdata("basic/note_lengths.gp"), &ctx);
    settle(&mut harness);
    assert_eq!(harness.state().tab_count(), 1);
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Note Lengths"
    );

    // Another file still opens in a new tab; reopening the first switches back to it.
    harness
        .state_mut()
        .open(testdata("basic/steel_guitar_dadgad.gp"), &ctx);
    settle(&mut harness);
    assert_eq!(harness.state().tab_count(), 2);
    harness
        .state_mut()
        .open(testdata("basic/note_lengths.gp"), &ctx);
    settle(&mut harness);
    assert_eq!(harness.state().tab_count(), 2);
    assert_eq!(
        harness.state().document().unwrap().display_title(),
        "Note Lengths"
    );
}

#[test]
fn a_missing_last_file_starts_without_a_song() {
    let settings = Settings {
        reopen_last_file: true,
        last_file: Some(testdata("basic/no_such_file.gp")),
        ..Settings::default()
    };
    let harness = app_with_settings(settings);
    assert!(harness.state().document().is_none());
    harness.get_by_label("No file open");
}

#[test]
fn the_last_file_stays_closed_when_reopening_is_off() {
    let settings = Settings {
        reopen_last_file: false,
        last_file: Some(testdata("basic/note_lengths.gp")),
        ..Settings::default()
    };
    let harness = app_with_settings(settings);
    assert!(harness.state().document().is_none());
}

#[test]
fn the_shown_track_changes_from_the_grid_during_playback() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("grid-track-switch");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    right_click_track(&mut harness, "Track 1: Steel Guitar");
    harness.get_by_label("Duplicate track").click();
    harness.run();
    harness.state_mut().playback_mut().use_soundfont(path);

    harness.get_by_label("Play").click();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }

    // Clicking the second track's row shows it; playback goes on and keeps advancing.
    let position = harness.state().playback().position();
    let row = harness.get_by_label("Track 2: Steel Guitar 2").rect();
    left_click_at(&mut harness, row.left_center() + egui::vec2(60.0, 0.0));
    assert_eq!(harness.state().shown_track(), 1);
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Playing,
        "switching tracks must not stop playback"
    );
    assert!(
        step_until(&mut harness, 2, |app| app.playback().position() > position),
        "playback stopped advancing after a track switch"
    );
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn a_count_in_plays_one_bar_then_the_song_and_the_metronome_stays_live() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("count-in");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.state_mut().set_count_in(true);
    cursor_to_measure(&mut harness, 2);

    harness.get_by_label("Play").click();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    // The count-in is running, but the readout already shows where the song will start
    // (measure 3: two 4/4 bars at 120 BPM, four seconds in) and not the clicks' position.
    assert!(harness.state().playback().count_in_pending());
    assert_eq!(harness.state().playback().current_measure(), Some(3));
    let bar = u64::from(gscore_play::PPQ).saturating_mul(4);
    assert_eq!(harness.state().playback().position(), bar.saturating_mul(2));

    // The count-in clicks without the metronome, and the mixer's metronome meter shows them.
    assert!(!harness.state().playback().metronome());
    assert!(
        step_until(&mut harness, 2, |app| app.playback().metronome_level()
            > 0.0),
        "the count-in's clicks show on the metronome's meter"
    );

    // Turning the metronome on while playing swaps the sequence without a stop.
    harness.state_mut().set_metronome(true);
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Playing,
        "the metronome must not stop playback"
    );

    // After the count-in bar the song starts at measure 3, with the metronome on.
    assert!(
        step_until(&mut harness, 10, |app| {
            app.playback().state() == gscore_play::PlayState::Playing
                && !app.playback().count_in_pending()
                && app.playback().current_measure().is_some()
        }),
        "the count-in did not lead into the song"
    );
    assert_eq!(harness.state().playback().current_measure(), Some(3));
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn an_interrupted_count_in_starts_again_where_the_cursor_is_now() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("count-in-again");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.state_mut().set_count_in(true);
    cursor_to_measure(&mut harness, 2);
    harness.get_by_label("Play").click();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    // Half way into the count-in: pause, move the cursor, play again.
    assert!(step_until(&mut harness, 5, |app| {
        app.playback().metronome_level() > 0.0
    }));
    std::thread::sleep(Duration::from_millis(1100));
    harness.step();
    assert!(harness.state().playback().count_in_pending());
    harness.get_by_label("Pause").click();
    harness.run();
    cursor_to_measure(&mut harness, 0);
    harness.get_by_label("Play").click();
    harness.run();
    // A whole new count-in for the new place, not the rest of the old one. The audio thread
    // takes the command a moment later.
    assert!(harness.state().playback().count_in_pending());
    assert!(step_until(&mut harness, 2, |app| {
        app.playback().current_measure().is_some()
    }));
    assert!(harness.state().playback().count_in_pending());
    assert_eq!(harness.state().playback().current_measure(), Some(1));
    assert!(
        step_until(&mut harness, 10, |app| {
            app.playback().state() == gscore_play::PlayState::Playing
                && !app.playback().count_in_pending()
        }),
        "the count-in did not lead into the song"
    );
    assert_eq!(harness.state().playback().current_measure(), Some(1));

    // A click on the score while the song plays counts in again, then plays from there.
    let song = harness.state().document().unwrap().song().clone();
    let at = gscore_model::BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: gscore_model::TrackIndex::new(0),
        measure: gscore_model::MeasureIndex::new(3),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(0),
    };
    harness
        .state_mut()
        .playback_mut()
        .jump_to(&song, at)
        .unwrap();
    harness.step();
    assert!(harness.state().playback().count_in_pending());
    assert_eq!(harness.state().playback().current_measure(), Some(4));
    assert!(
        step_until(&mut harness, 10, |app| !app.playback().count_in_pending()),
        "the second count-in did not lead into the song"
    );
    assert_eq!(harness.state().playback().current_measure(), Some(4));
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn previous_and_next_bar_during_a_count_in_count_in_again() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("count-in-navigate");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.state_mut().set_count_in(true);
    cursor_to_measure(&mut harness, 2);
    harness.get_by_label("Play").click();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    assert!(harness.state().playback().count_in_pending());
    assert_eq!(harness.state().playback().current_measure(), Some(3));

    // Next bar while the clicks run: a new count-in for the new bar, not a stop.
    harness.get_by_label("Next bar").click();
    harness.run();
    assert!(
        harness.state().playback().count_in_pending(),
        "playback stopped instead of counting in again"
    );
    assert_eq!(harness.state().playback().current_measure(), Some(4));
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Playing
    );

    // Previous bar: again a count-in, now for the bar before.
    harness.get_by_label("Previous bar").click();
    harness.run();
    assert!(harness.state().playback().count_in_pending());
    assert_eq!(harness.state().playback().current_measure(), Some(3));

    // The clicks lead into the song at the bar chosen last.
    assert!(
        step_until(&mut harness, 10, |app| {
            app.playback().state() == gscore_play::PlayState::Playing
                && !app.playback().count_in_pending()
        }),
        "the count-in did not lead into the song"
    );
    assert_eq!(harness.state().playback().current_measure(), Some(3));
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn the_player_moves_by_bar_and_to_the_score_ends() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let measure = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .measure
            .get()
    };
    assert_eq!(measure(&harness), 0);

    harness.get_by_label("Next bar").click();
    harness.run();
    assert_eq!(measure(&harness), 1);
    harness.get_by_label("Next bar").click();
    harness.run();
    assert_eq!(measure(&harness), 2);
    harness.get_by_label("Previous bar").click();
    harness.run();
    assert_eq!(measure(&harness), 1);
    harness.get_by_label("Go to end").click();
    harness.run();
    assert_eq!(measure(&harness), 8);
    harness.get_by_label("Go to start").click();
    harness.run();
    assert_eq!(measure(&harness), 0);
    // Already at the start: going back stays there.
    harness.get_by_label("Previous bar").click();
    harness.run();
    assert_eq!(measure(&harness), 0);
}

#[test]
fn looping_the_selected_measure_restarts_at_its_beginning() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("loop");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    let document = harness.state_mut().document_mut().unwrap();
    document
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Measures {
            anchor: gscore_model::MeasureIndex::new(0),
            focus: gscore_model::MeasureIndex::new(0),
            track: None,
        }));
    harness
        .state_mut()
        .set_selection(Some(gscore_app::MeasureSelection::new(0)));
    harness.state_mut().set_loop_selection(true);

    harness.get_by_label("Play").click();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    // Play through most of the first (2 s) bar, then see the loop take it back to the top.
    let bar = u64::from(gscore_play::PPQ).saturating_mul(4);
    assert!(
        step_until(&mut harness, 5, |app| app.playback().position()
            >= bar.saturating_mul(3) / 4),
        "the first bar did not play"
    );
    assert!(
        step_until(&mut harness, 5, |app| app.playback().position() < bar / 4),
        "playback did not loop back to the start of the selection"
    );
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn the_new_song_dialog_creates_a_one_measure_score_in_a_new_tab() {
    let mut harness = app_with(None);
    assert!(harness.state().document().is_none());
    harness.get_by_label("New song").click();
    harness.run();
    // The dialog appears first; no document exists yet.
    assert!(harness.state().document().is_none());
    harness.get_by_label("New song title");
    harness.get_by_label("Create").click();
    harness.run();
    let document = harness.state().document().expect("a new document");
    assert_eq!(document.song().measure_count(), 1);
    assert_eq!(document.song().track_count(), 1);
    assert_eq!(document.display_title(), "New Song");
    assert_eq!(document.song().tempo(), 120);
    harness.get_by_label("1 measure, 1 track");
}

#[test]
fn closing_a_changed_tab_asks_before_closing_it() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    // Make the single tab dirty.
    harness.key_press(egui::Key::Num3);
    harness.run();
    assert!(harness.state().document().unwrap().is_dirty());

    // The tab's close icon asks before closing; Cancel keeps the tab.
    harness.get_by_label("Close tab 1").click();
    harness.run();
    assert!(harness.state().has_dialog());
    assert_eq!(harness.state().tab_count(), 1);
    harness.get_by_label("Cancel").click();
    harness.run();
    assert_eq!(harness.state().tab_count(), 1);

    // Discard changes closes it, leaving an empty workspace.
    harness.get_by_label("Close tab 1").click();
    harness.run();
    harness.get_by_label("Discard changes").click();
    harness.run();
    assert!(harness.state().document().is_none());
    assert_eq!(harness.state().tab_count(), 0);
    harness.get_by_label("No file open");
}

#[test]
fn the_audio_tab_is_last_and_named_audio_io() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness
        .state_mut()
        .playback_mut()
        .use_soundfont(PathBuf::from("/fonts/Test.sf2"));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Audio I/O").click();
    common::settle(&mut harness);
    harness.get_by_label("SoundFont file");
    // Back from a MIDI port, the synthesizer starts again without a play.
    harness.get_by_label("MIDI port").click();
    harness.run_steps(3);
    assert!(!harness.state().playback().is_connected());
    harness.get_by_label("Synthesizer").click();
    harness.run_steps(3);
    assert!(harness.state().playback().is_connected());
    harness.get_by_label("Input").click();
    common::settle(&mut harness);
    harness.get_by_label("Audio input device");
    harness.get_by_label("Test input");
    assert!(harness.query_by_label("Refresh audio inputs").is_none());
    assert_eq!(harness.state().settings().audio_input.channel, 0);
    common::choose(&mut harness, "Audio input channel", "Channel 2");
    assert_eq!(harness.state().settings().audio_input.channel, 2);
    common::choose(&mut harness, "Input sample rate", "48 kHz");
    harness.get_by_label("Input buffer size").click();
    harness.run();
    harness.get_by_label("32 frames · 0.67 ms").click();
    harness.run();
    assert_eq!(
        harness.state().settings().audio_input.buffer_frames,
        Some(32)
    );
    harness.get_by_label("Shown while monitoring a track");
    harness.get_by_label("Monitor output buffer knob");
    harness.get_by_label("Monitor output buffer size").click();
    harness.run();
    harness.get_by_label("128 frames · 2.67 ms").click();
    harness.run();
    let input = harness.state().settings().audio_input;
    assert_eq!(input.monitor_buffer_frames, Some(128));
    assert_eq!(input.buffer_frames, Some(32));
    let knob = harness
        .get_by_label("Monitor output buffer knob")
        .rect()
        .center();
    harness.hover_at(knob);
    harness.step();
    harness.drag_at(knob);
    harness.step();
    let smaller = knob + egui::vec2(0.0, 28.0);
    harness.hover_at(smaller);
    harness.step();
    assert_eq!(
        harness.state().settings().audio_input.monitor_buffer_frames,
        Some(128)
    );
    harness.drop_at(smaller);
    harness.run_steps(3);
    assert_eq!(
        harness.state().settings().audio_input.monitor_buffer_frames,
        Some(64)
    );
    // The MIDI devices have a part of their own.
    harness.get_by_label("MIDI").click();
    harness.run_steps(4);
    harness.get_by_label("Refresh inputs");
    harness.get_by_label("Refresh devices");
    assert!(harness.query_by_label("Test input").is_none());
    harness.get_by_label("Output").click();
    harness.run();
    harness.get_by_label("SoundFont file");
}

#[test]
fn the_found_plugins_window_opens_from_the_settings() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Audio I/O").click();
    common::settle(&mut harness);
    harness.get_by_label("Found plugins…").click();
    // The window is drawn after the settings window's frame (the button opens it at the
    // end of that frame), and its table takes a few frames to settle.
    harness.run_steps(8);
    // The table's own controls, and its way back to the folders.
    harness.get_by_label("Rescan folders");
    harness.get_by_label("Plugin folders…");
    // Its title bar's close button closes it (no Close button of its own).
    harness.get_by_label("Close Plugins").click();
    harness.run_steps(4);
    assert!(
        harness.query_by_label("Rescan folders").is_none(),
        "the window closes"
    );
}

#[test]
fn the_song_grid_stripes_can_be_switched_on_in_the_settings() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    assert!(!harness.state().settings().grid_stripes, "off by default");
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Editor").click();
    harness.run();
    harness.get_by_label("Stripe every other track row").click();
    harness.run();
    assert!(
        harness.state().settings().grid_stripes,
        "kept for the next start"
    );
    harness.get_by_label("Close Settings").click();
    harness.run();
    // Anti-aliased edges differ a little between GPUs: on the CI runner a few pixels are
    // off by up to 1.5 (YIQ distance), none above 2.
    harness.snapshot_options("grid_with_stripes", &curve_tolerance());
}

#[test]
fn the_music_font_can_be_chosen_in_the_page_layout_settings() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    assert_eq!(harness.state().settings().music_font, "bravura", "default");
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Page layout").click();
    harness.run();
    harness.get_by_label("Spacing and font").click();
    harness.run();
    harness.get_by_label("Petaluma music font").scroll_to_me();
    harness.run();
    harness.get_by_label("Petaluma music font").click();
    harness.run();
    assert_eq!(
        harness.state().settings().music_font,
        "petaluma",
        "chosen and remembered in the settings"
    );
    harness.get_by_label("Close Settings").click();
    harness.run();
    assert_eq!(
        harness.state().settings().music_font,
        "petaluma",
        "still there after the window closes"
    );
}

#[test]
fn the_tabs_stems_can_be_shown_beside_standard_notation() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let shown = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document.song().page_setup().tab_rhythm
    };
    assert!(!shown(&harness));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Page layout").click();
    harness.run();
    harness.get_by_label("Score").click();
    harness.run();
    let stems = "Tablature stems with standard notation";
    harness.get_by_label(stems).scroll_to_me();
    harness.run();
    harness.get_by_label(stems).click();
    harness.run();
    assert!(shown(&harness));
}

#[test]
fn the_page_layout_tab_scrolls_instead_of_growing_the_settings_window() {
    // The page tab's fields, preview and music fonts are taller than the window's usual
    // size: they scroll, and the window keeps the size every other tab has.
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Song").click();
    harness.run();
    let window = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .get_by_role_and_label(egui::accesskit::Role::Window, "Settings")
            .rect()
    };
    let song_done = window(&harness);
    harness.get_by_label("Page layout").click();
    harness.run();
    let page_done = window(&harness);
    assert!(
        (page_done.bottom() - song_done.bottom()).abs() < 1.0,
        "the window grew on the page tab: {page_done:?}, on the Song tab {song_done:?}"
    );
    // Switching back and forth does not grow it either.
    harness.get_by_label("Song").click();
    harness.run();
    let again = window(&harness);
    assert!(
        (again.bottom() - song_done.bottom()).abs() < 1.0,
        "{again:?} {song_done:?}"
    );
}

#[test]
fn the_metronome_tab_sets_the_click_and_the_count_in() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    // The tab (the toolbar's metronome switch has the same name).
    harness
        .get_all_by_label("Metronome")
        .last()
        .unwrap()
        .click();
    harness.run();
    harness.get_by_label("Cowbell").click();
    harness.run();
    assert_eq!(
        harness.state().playback().click_sound(),
        gscore_play::ClickSound::Cowbell
    );
    harness
        .get_by_label("Count in before playback starts")
        .click();
    harness.run();
    assert!(harness.state().playback().count_in());
    harness.get_by_label("Count-in length").click();
    harness.run();
    harness.get_by_label("2 bars").click();
    harness.run();
    assert_eq!(
        harness.state().playback().count_in_kind().length,
        gscore_play::CountInLength::Bars(2)
    );
    harness.get_by_label("Every time a loop starts").click();
    harness.run();
    assert!(harness.state().playback().count_in_loops());
    // All of it is kept in the settings.
    let settings = harness.state().settings();
    assert_eq!(settings.click_sound, "cowbell");
    assert_eq!(settings.count_in_bars, 2);
    assert!(settings.count_in_loops);
}

#[test]
fn a_loop_is_counted_in_again_each_time_it_starts_over() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("count-in-loop");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.state_mut().set_count_in(true);
    harness.state_mut().playback_mut().set_count_in_loops(true);
    // Loop the second bar.
    let document = harness.state_mut().document_mut().unwrap();
    document
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Measures {
            anchor: gscore_model::MeasureIndex::new(1),
            focus: gscore_model::MeasureIndex::new(1),
            track: None,
        }));
    harness
        .state_mut()
        .set_selection(Some(gscore_app::MeasureSelection::new(1)));
    harness.state_mut().set_loop_selection(true);
    cursor_to_measure(&mut harness, 1);
    harness.get_by_label("Play").click();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    assert!(step_until(&mut harness, 5, |app| !app
        .playback()
        .count_in_pending()));
    assert_eq!(harness.state().playback().current_measure(), Some(2));
    // At the bar's end, a new count-in, then the bar again.
    assert!(
        step_until(&mut harness, 5, |app| app.playback().count_in_pending()),
        "the loop's next pass was not counted in"
    );
    assert_eq!(harness.state().playback().current_measure(), Some(2));
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn a_looped_note_selection_starts_at_its_first_note() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let dir = temp_dir("loop-notes");
    let path = dir.join("sine.sf2");
    std::fs::write(&path, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.state_mut().playback_mut().use_soundfont(path);
    harness.state_mut().set_count_in(true);
    // The second half of the second bar: a half note, then two quarter notes, looped from
    // the second quarter on (not from the bar's start).
    let spot = |beat: usize| gscore_edit::BeatSpot {
        measure: gscore_model::MeasureIndex::new(1),
        beat: gscore_model::BeatIndex::new(beat),
    };
    let document = harness.state_mut().document_mut().unwrap();
    document
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Beats {
            staff: gscore_model::StaffIndex::new(0),
            track: gscore_model::TrackIndex::new(0),
            voice: gscore_model::VoiceIndex::new(0),
            anchor: spot(1),
            focus: spot(2),
        }));
    harness.run();
    harness.state_mut().set_loop_selection(true);
    harness.get_by_label("Play").click();
    if let Some(why) = wait_until_playing(&mut harness) {
        eprintln!("skipped: no usable audio device ({why})");
        return;
    }
    // While counting in, the readout shows the first selected note, not the bar's start.
    let bar = u64::from(gscore_play::PPQ).saturating_mul(4);
    let quarter = u64::from(gscore_play::PPQ);
    assert!(harness.state().playback().count_in_pending());
    assert_eq!(
        harness.state().playback().position(),
        bar.saturating_add(quarter.saturating_mul(2))
    );
    assert_eq!(harness.state().playback().current_measure(), Some(2));
    harness.state_mut().playback_mut().stop().unwrap();
}

/// Clicks the Copy action's "Change" button in the shortcut editor: the filter "Copy"
/// also lists "Copy every track's bars", so the first row is the one.
fn click_change_for_copy(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness
        .query_all_by_label("Change")
        .next()
        .expect("the Copy row")
        .click();
    harness.run();
}

#[test]
fn shortcuts_can_be_changed_and_reverted_from_the_editor() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Editor").click();
    harness.run();
    harness.get_by_label("Edit shortcuts…").scroll_to_me();
    harness.run();
    harness.get_by_label("Edit shortcuts…").click();
    harness.run();
    harness.get_by_label("Filter shortcuts");

    harness.get_by_label("Filter shortcuts").click();
    harness.get_by_label("Filter shortcuts").type_text("Copy");
    harness.run();
    click_change_for_copy(&mut harness);
    // A free chord: Cmd+K is Key signature since the GP8 carry-over (2026-12-08).
    harness.key_press_modifiers(
        egui::Modifiers {
            alt: true,
            ctrl: true,
            ..egui::Modifiers::NONE
        },
        egui::Key::K,
    );
    harness.run();
    assert_eq!(
        harness
            .state()
            .keymap()
            .keys_for(gscore_edit::ActionId::Copy),
        [gscore_edit::Chord::parse("Cmd+Alt+K").unwrap()]
    );

    harness.get_by_label("Revert shortcut").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .keymap()
            .keys_for(gscore_edit::ActionId::Copy),
        Keymap::default().keys_for(gscore_edit::ActionId::Copy)
    );

    // A second key joins the one it has; Escape while it waits for one changes nothing.
    let copy_keys = |harness: &Harness<'static, GuitarScoreApp>| {
        let keymap = harness.state().keymap();
        keymap.keys_text(gscore_edit::ActionId::Copy)
    };
    for (key, keys) in [(egui::Key::Escape, "Ctrl+C"), (egui::Key::F6, "Ctrl+C, F6")] {
        let first = harness.get_all_by_label("Add key").next().unwrap();
        first.click();
        harness.run();
        harness.get_by_label_contains("Press another shortcut for");
        harness.key_press(key);
        harness.run();
        assert_eq!(copy_keys(&harness), keys);
    }
    harness.get_by_label("Revert shortcut").click();
    harness.run();
    assert_eq!(copy_keys(&harness), "Ctrl+C");

    // A key another action uses is reported and can replace it.
    click_change_for_copy(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::X);
    harness.run();
    harness.get_by_label_contains("is already used by");
    harness.get_by_label("Replace it").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .keymap()
            .keys_for(gscore_edit::ActionId::Copy),
        [gscore_edit::Chord::parse("Cmd+X").unwrap()]
    );
    assert!(
        harness
            .state()
            .keymap()
            .keys_for(gscore_edit::ActionId::Cut)
            .is_empty()
    );
}

#[test]
fn the_shortcut_table_spans_the_window() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Editor").click();
    harness.run();
    harness.get_by_label("Edit shortcuts…").scroll_to_me();
    harness.run();
    harness.get_by_label("Edit shortcuts…").click();
    harness.run();
    harness.run();
    // The buttons column ends at the window's right edge, not after the longest text.
    let window = harness.get_by_label("Close Shortcuts").rect();
    let last = harness
        .query_all_by_label("Add key")
        .next()
        .expect("an Add key button")
        .rect();
    assert!(
        window.right() - last.left() < 160.0,
        "the buttons start at {}, the window ends at {}",
        last.left(),
        window.right()
    );
    // Keys that need a second line stay in their own row.
    let labels: std::collections::BTreeSet<String> = {
        let keymap = harness.state().keymap();
        let bindings = keymap.bindings().into_iter();
        bindings.map(|(chord, _)| keymap.label(&chord)).collect()
    };
    let window = harness.get_by_label("Close Shortcuts").rect();
    let mut caps: Vec<(String, egui::Rect)> = Vec::new();
    for label in labels {
        for cap in harness.query_all_by_label(&label) {
            caps.push((label.clone(), cap.rect()));
        }
    }
    caps.retain(|(_, cap)| cap.right() < window.right() && cap.top() > window.bottom());
    assert!(caps.len() > 50, "{}", caps.len());
    for (index, (label, cap)) in caps.iter().enumerate() {
        for (other, under) in &caps[index + 1..] {
            assert!(
                !cap.intersects(*under),
                "{label} at {cap:?} covers {other} at {under:?}"
            );
        }
    }
    // Every key stands in a box; the row that waits for one more keeps its own.
    harness
        .get_all_by_label("Add key")
        .nth(1)
        .expect("a second row")
        .click();
    harness.run();
    harness.snapshot("shortcut_editor");
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("Filter shortcuts").click();
    harness.get_by_label("Filter shortcuts").type_text("chord");
    harness.run();
    harness.get_by_label("Alt+0–9");
    harness.snapshot("shortcut_editor_fixed_keys");
    // The rows whose keys take two lines, and one after them.
    harness.get_by_label("Filter shortcuts").click();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness
        .get_by_label("Filter shortcuts")
        .type_text("ctrl+shift");
    harness.run();
    harness.snapshot("shortcut_editor_two_lines");
}

#[test]
fn the_history_window_lists_changes_and_undoes_them() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("1/8").click();
    harness.run();
    harness.get_by_label("Rest").click();
    harness.run();
    let depth = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().undo_depth()
    };
    let before = depth(&harness);
    assert!(before >= 2);

    harness.get_by_label("Edit").click();
    harness.run();
    harness.get_by_label("History… Shift+H").click();
    harness.run();
    // The newest change is where the song is; the one before it is a step back.
    harness.get_by_label_contains("Current point, change 1:");
    harness.get_by_label_contains("Go to change 2:").click();
    harness.run();
    assert_eq!(depth(&harness), before.saturating_sub(1));
    // The undone change is still listed first and brings the song forward again.
    harness.get_by_label_contains("Current point, change 2:");
    harness.get_by_label_contains("Go to change 1:").click();
    harness.run();
    assert_eq!(depth(&harness), before);

    // The last row goes back to the song as it was opened.
    let start = before.saturating_add(1);
    harness
        .get_by_label_contains(&format!("Go to change {start}: Start"))
        .click();
    harness.run();
    assert_eq!(depth(&harness), 0);
    assert!(harness.state().document().unwrap().editor().can_redo());
}

#[test]
fn a_section_title_is_applied_in_place_with_enter() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("Section").scroll_to_me();
    harness.run();
    harness.get_by_label("Section").click();
    harness.run();
    harness.get_by_label("Section title").click();
    harness.run();
    harness.get_by_label("Section title").type_text("Verse");
    harness.key_press(egui::Key::Enter);
    harness.run();
    let section = harness
        .state()
        .document()
        .unwrap()
        .song()
        .section(gscore_model::MeasureIndex::new(0))
        .expect("a section");
    assert_eq!(section.title, "Verse");
}

#[test]
fn a_new_track_asks_for_name_color_and_symbol() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("New track").click();
    harness.run();
    let count = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().track_count()
    };
    assert_eq!(
        count(&harness),
        1,
        "the track is not created before the popup"
    );
    harness.get_by_label("Track name").click();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Track name").type_text("Bass 2");
    for label in ["Instruments: Bass", "Fingered bass", "Color", "Color Blue"] {
        harness.get_by_label(label).click();
        harness.run();
    }
    harness.get_by_label("Create track").click();
    harness.run();

    assert_eq!(count(&harness), 2);
    let song = harness.state().document().unwrap().song();
    let track = song
        .track(gscore_model::TrackIndex::new(1))
        .expect("the new track");
    assert_eq!(track.name(), "Bass 2");
    assert_eq!(track.color().rgb(), 0x1E_88E5);
    assert_eq!(
        song.track_sound(gscore_model::TrackIndex::new(1))
            .expect("a sound")
            .program,
        33
    );
    assert_eq!(harness.state().shown_track(), 1);
}

#[test]
fn a_new_track_and_its_properties_have_the_same_fields() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    let last_button = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness
            .get_all_by_role_and_label(egui::Role::Button, label)
            .last()
            .expect("the button")
            .click();
        harness.run();
    };
    let type_into = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str, text: &str| {
        harness.get_by_label(label).click();
        harness.run();
        harness.get_by_label(label).type_text(text);
        harness.run();
    };
    let track = gscore_model::TrackIndex::new(1);
    harness.get_by_label("New track").click();
    harness.run();
    // Drums have no written pitch; a trumpet does.
    let choose = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
    };
    choose(&mut harness, "Instruments: Drums");
    assert!(harness.query_by_label("Written pitch").is_none());
    choose(&mut harness, "Instruments: Brass");
    type_into(&mut harness, "Short name", "tpt.");
    type_into(&mut harness, "Played by", "Ada");
    harness.get_by_label("Written pitch").click();
    harness.run();
    harness
        .get_by(|node| {
            // The list has a muted trumpet, too.
            node.label()
                .is_some_and(|label| label.contains("trumpet") && label != "Muted trumpet")
        })
        .click();
    harness.run();
    harness.get_by_label("Create track").click();
    harness.run();
    let song = harness.state().document().unwrap().song();
    let view = song.track(track).expect("the new track");
    assert_eq!((view.name(), view.short_name()), ("Trumpet", "tpt."));
    assert_eq!(view.notation_transposition(), (-2, 0));
    assert_eq!(song.track_sound(track).expect("a sound").program, 56);
    harness.get_by_label("Ada");

    // The same window changes them later, as one undo step; the name stays.
    harness.get_by_label("Track properties").click();
    harness.run();
    assert!(harness.query_by_label("Create track").is_none());
    choose(&mut harness, "Symbol");
    last_button(&mut harness, "Flute");
    choose(&mut harness, "Color");
    last_button(&mut harness, "Color Teal");
    harness.get_by_label("OK").click();
    harness.run();
    let look = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let view = song.track(track).expect("the track");
        (view.name().to_owned(), view.symbol(), view.color().rgb())
    };
    let flute = Some(gscore_model::InstrumentSymbol::Flute);
    assert_eq!(look(&harness), ("Trumpet".to_owned(), flute, 0x00_897B));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    let before = look(&harness);
    assert_eq!(before.1, Some(gscore_model::InstrumentSymbol::Trumpet));
    assert_ne!(before.2, 0x00_897B);
}

#[test]
fn a_new_tracks_symbol_and_sound_name_it_until_a_name_is_typed() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("New track").click();
    harness.run();
    // A clean guitar at first, then a distorted sound from the list: the name follows the
    // sound.
    harness
        .get_by_role_and_label(egui::Role::ComboBox, "Sound")
        .click();
    harness.run();
    harness.get_by_label("30: Distortion Guitar").click();
    harness.run();
    harness.get_by_label("Create track").click();
    harness.run();
    let song = harness.state().document().unwrap().song();
    let track = gscore_model::TrackIndex::new(1);
    assert_eq!(
        song.track(track).expect("the new track").name(),
        "Distortion Guitar"
    );
    assert_eq!(song.track_sound(track).expect("a sound").program, 30);
}

#[test]
fn the_loop_button_works_without_a_selection() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    assert!(!harness.state().playback().loop_selection());
    // Nothing selected: Loop still turns on, and then the whole song repeats.
    harness.get_by_label("Loop selection").click();
    harness.run();
    assert!(
        harness.state().playback().loop_selection(),
        "looping the whole song"
    );
    harness.get_by_label("Loop selection").click();
    harness.run();
    assert!(!harness.state().playback().loop_selection());
    // With just one beat selected it works too.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Beats {
            staff: gscore_model::StaffIndex::new(0),
            track: gscore_model::TrackIndex::new(0),
            voice: gscore_model::VoiceIndex::new(0),
            anchor: gscore_edit::BeatSpot {
                measure: gscore_model::MeasureIndex::new(0),
                beat: gscore_model::BeatIndex::new(0),
            },
            focus: gscore_edit::BeatSpot {
                measure: gscore_model::MeasureIndex::new(0),
                beat: gscore_model::BeatIndex::new(0),
            },
        }));
    harness.run();
    harness.get_by_label("Loop selection").click();
    harness.run();
    assert!(harness.state().playback().loop_selection());
}

#[test]
fn the_mixer_makes_room_and_the_strip_and_video_come_back_with_the_grid() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.state_mut().view_mut().show_sync_strip = true;
    harness.run();
    assert!(harness.state().shows_media_strip());
    assert!(harness.state().video_shown(), "the video starts shown");
    harness.get_by_label("Mixer view").click();
    harness.run();
    assert!(!harness.state().shows_media_strip(), "the strip makes room");
    assert!(!harness.state().video_shown(), "the video makes room");
    // Back in the grid both are open again, as they were.
    harness.get_by_label("Grid view").click();
    harness.run();
    assert!(harness.state().shows_media_strip());
    assert!(harness.state().video_shown());
    // One closed before the mixer stays closed after it.
    harness.get_by_label("Sync strip").click();
    harness.get_by_label("Mixer view").click();
    harness.run();
    harness.get_by_label("Grid view").click();
    harness.run();
    assert!(!harness.state().shows_media_strip());
}

#[test]
fn the_grid_switches_to_a_mixer_view() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    assert!(
        harness.query_by_label("Metronome volume").is_none(),
        "the grid view has no metronome fader"
    );
    harness.get_by_label("Mixer view").click();
    harness.run();
    assert!(harness.state().view().grid_mixer);
    harness.get_by_label("Grid view");
    harness.get_by_label("Volume Steel Guitar");
    harness.get_by_label("Master volume");
    harness.get_by_label("Pan Steel Guitar");
    harness.get_by_label("Pan Master");
    harness.get_by_label("Mute Steel Guitar");
    harness.get_by_label("Solo Steel Guitar");
    // The metronome has its volume fader in the mixer, and only there.
    let fader = harness.get_by_label("Metronome volume");
    let start = fader.rect().center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(start + egui::vec2(0.0, 8.0 * step as f32));
        harness.run();
    }
    harness.drop_at(start + egui::vec2(0.0, 32.0));
    harness.run();
    assert!(
        harness.state().playback().metronome_volume() < 0.5,
        "the fader turns the click volume down"
    );

    // Mute and solo are live from the mixer too.
    let muted = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(gscore_model::TrackIndex::new(0))
            .unwrap()
            .is_muted()
    };
    harness.get_by_label("Mute Steel Guitar").click();
    harness.run();
    assert!(muted(&harness));
    harness.get_by_label("Mute Steel Guitar").click();
    harness.run();
    assert!(!muted(&harness));

    // The score's own mute/solo live in the master strip.
    let score_muted = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .media_state()
            .is_some_and(|json| json.contains("\"song_muted\":true"))
    };
    harness.get_by_label("Mute score").click();
    harness.run();
    assert!(score_muted(&harness));
    harness.get_by_label("Mute score").click();
    harness.run();
    assert!(!score_muted(&harness));
    harness.get_by_label("Solo score");

    // Clicking the level lets one type a value in decibels; the click selects the old
    // text, so typing replaces it without Ctrl+A.
    harness
        .get_by_label("Level Steel Guitar in decibels")
        .click();
    harness.run();
    harness
        .get_by_label("Level Steel Guitar in decibels")
        .type_text("-12");
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track_sound(gscore_model::TrackIndex::new(0))
            .unwrap()
            .volume,
        64,
        "-12 dB is (64/127)² of the amplitude"
    );

    harness.get_by_label("Grid view").click();
    harness.run();
    assert!(!harness.state().view().grid_mixer);
    harness.get_by_label("Song grid");
    harness.get_by_label("Output activity Steel Guitar");
    harness.get_by_label("Output activity master");
}

#[test]
fn the_toolbar_transposes_by_semitones_and_the_fork_bypasses_it() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let state = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        (song.transposition(), song.transpose_active())
    };
    assert_eq!(state(&harness), (Some(0), false), "nothing transposed yet");
    harness.get_by_label("Transpose up a semitone").click();
    harness.run();
    assert_eq!(state(&harness), (Some(1), true));
    assert_eq!(
        harness.state().status(),
        Some("Transposed up a semitone"),
        "the status bar says what happened"
    );
    harness.get_by_label_contains("Transposition: +1");
    // The tuning fork switches it off and on again (the written notes stay).
    harness.get_by_label("Transposition").click();
    harness.run();
    assert_eq!(
        state(&harness),
        (Some(1), false),
        "bypassed, the value kept"
    );
    harness.get_by_label("Transposition").click();
    harness.run();
    assert_eq!(state(&harness), (Some(1), true));
    // One step down is back to none.
    harness.get_by_label("Transpose down a semitone").click();
    harness.run();
    assert_eq!(state(&harness), (Some(0), true));
}

#[test]
fn the_transpose_window_moves_the_notes_when_the_fingerings_change() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    // The first note's string and fret before the edit.
    let first = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let note = song
            .track(gscore_model::TrackIndex::new(0))
            .unwrap()
            .measure(gscore_model::MeasureIndex::new(0))
            .unwrap()
            .voices()
            .next()
            .unwrap()
            .beats()
            .next()
            .unwrap()
            .notes()
            .next()
            .unwrap();
        (note.string().unwrap().get(), note.fret().unwrap().get())
    };
    let before = first(&harness);
    harness.get_by_label("Tools").click();
    harness.run();
    harness.get_by_label("Transpose…").click();
    harness.run();
    for _ in 0..2 {
        harness.get_by_label("A semitone higher").click();
        harness.run();
    }
    harness.get_by_label("Change the fingerings").click();
    harness.run();
    harness.get_by_label("Apply the transposition").click();
    harness.run();
    let after = first(&harness);
    assert_ne!(after, before, "the note moved on the fretboard");
    // Two semitones on the same string, when it can hold them.
    if after.0 == before.0 {
        assert_eq!(after.1, before.1.saturating_add(2));
    }
    // The window closed, and nothing was transposed in sound (the notes moved instead).
    assert!(harness.query_by_label("Change the fingerings").is_none());
    assert_eq!(
        harness.state().document().unwrap().song().transposition(),
        Some(0)
    );
}

/// Every note of track 1 as (string, palm muted).
fn palm_mutes_of_track_one(harness: &Harness<'static, GuitarScoreApp>) -> Vec<(u8, bool)> {
    let song = harness.state().document().unwrap().song();
    let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
    let mut notes = Vec::new();
    for index in 0..song.measure_count() {
        let measure = track
            .measure(gscore_model::MeasureIndex::new(index))
            .unwrap();
        for voice in measure.voices() {
            for beat in voice.beats() {
                for note in beat.notes() {
                    notes.push((note.string().unwrap().get(), note.is_palm_muted()));
                }
            }
        }
    }
    notes
}

#[test]
fn the_palm_mute_window_mutes_the_strings_ticked_in_one_undo_step() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let before = palm_mutes_of_track_one(&harness);
    assert!(before.iter().all(|(_, muted)| !muted));
    // The lowest string that has notes.
    let lowest = before.iter().map(|(string, _)| *string).max().unwrap();
    harness.get_by_label("Tools").click();
    harness.run();
    harness.get_by_label("Palm mutes and let ring…").click();
    harness.run();
    // Nothing selected: the whole track, the lowest string alone, the open strings.
    harness.get_by_label("Every fret").click();
    harness.run();
    harness.get_by_label_contains("get a palm mute");
    // The notes it would change are marked in the score and on the fretboard.
    harness.snapshot("palm_mute_window");
    harness.get_by_label("Apply the palm mutes").click();
    harness.run();
    // The window closed; the notes on that string are muted, no others.
    assert!(harness.query_by_label("Apply the palm mutes").is_none());
    let after = palm_mutes_of_track_one(&harness);
    assert!(after.iter().any(|(_, muted)| *muted));
    for (string, muted) in &after {
        assert_eq!(*muted, *string == lowest, "string {string}");
    }
    // One undo takes them all off again.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(palm_mutes_of_track_one(&harness), before);
    // With no string ticked, no note matches; the button stays, only disabled.
    harness.get_by_label("Tools").click();
    harness.run();
    harness.get_by_label("Palm mutes and let ring…").click();
    harness.run();
    harness.get_by_label("None").click();
    harness.run();
    assert!(
        harness
            .query_all_by_value("No notes match.")
            .next()
            .is_some()
    );
    assert!(harness.query_by_label("Apply the palm mutes").is_some());
    harness
        .get_by_label_contains(&format!("String {lowest} ("))
        .click();
    harness.run();
    assert!(
        harness
            .query_all_by_value("No notes match.")
            .next()
            .is_none()
    );
}

#[test]
fn the_same_window_lets_the_strings_ticked_ring() {
    let rings = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<bool> {
        let song = harness.state().document().unwrap().song();
        let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
        let mut rings = Vec::new();
        for measure in track.measures() {
            for beat in measure.voices().flat_map(|voice| voice.beats()) {
                rings.extend(beat.notes().map(|note| note.is_let_ring()));
            }
        }
        rings
    };
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let before = rings(&harness);
    assert!(before.iter().any(|on| !on));
    let muted = palm_mutes_of_track_one(&harness);
    harness.get_by_label("Tools").click();
    harness.run();
    harness.get_by_label("Palm mutes and let ring…").click();
    harness.run();
    // The window's, drawn after the edit palette's own.
    harness
        .query_all_by_label("Let ring")
        .last()
        .unwrap()
        .click();
    harness.run();
    harness.get_by_label("All").click();
    harness.get_by_label("Every fret").click();
    harness.run();
    harness.get_by_label("Apply let ring").click();
    harness.run();
    assert!(rings(&harness).iter().all(|on| *on));
    assert_eq!(palm_mutes_of_track_one(&harness), muted);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(rings(&harness), before);
}

#[test]
fn a_header_lines_text_and_place_change_as_they_are_set() {
    use gscore_model::{PageAlign, PageLineKind};
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let line = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.page_line(PageLineKind::Title)
    };
    let before = line(&harness);
    harness.state_mut().open_settings();
    harness.run();
    harness.get_by_label("Page layout").click();
    harness.run();
    harness.get_by_label("Header and footer").click();
    harness.run();
    harness.get_by_label("Title: text").focus();
    harness.run();
    // Typed letter by letter, a space at the end of a word included.
    for letter in "My %TITLE%".chars() {
        harness.event(egui::Event::Text(letter.to_string()));
        harness.run();
    }
    assert_eq!(line(&harness).text_as_gp7().as_deref(), Some("My %TITLE%"));
    harness.get_by_label("Title: right").scroll_to_me();
    harness.run();
    harness.get_by_label("Title: right").click();
    harness.run();
    assert_eq!(line(&harness).align, Some(PageAlign::Right));
    // The place is one step, the whole typing another.
    harness.get_by_label("Close Settings").click();
    harness.run();
    for _ in 0..2 {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        harness.run();
    }
    assert_eq!(line(&harness), before);
}

/// String and fret of every note of track one.
fn places_of_track_one(harness: &Harness<'static, GuitarScoreApp>) -> Vec<(u8, u8)> {
    places_in(harness.state().document().unwrap().song())
}

fn places_in(song: &gscore_model::Song) -> Vec<(u8, u8)> {
    let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
    let mut places = Vec::new();
    for measure in track.measures() {
        for voice in measure.voices() {
            for beat in voice.beats() {
                for note in beat.notes() {
                    places.push((note.string().unwrap().get(), note.fret().unwrap().get()));
                }
            }
        }
    }
    places
}

/// "Whole neck" alone finds the easiest fingering: a note far from the others at the same pitch
/// comes back to them.
#[test]
fn the_whole_neck_is_one_click_in_the_fingering_window() {
    let mut harness = wide_app_with(Some(testdata("basic/ornaments.gp")));
    let easy = places_of_track_one(&harness);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for line in [
        "clear_note measure=10 beat=4 string=1",
        "set_fret measure=10 beat=4 string=2 fret=10",
    ] {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        editor.execute_command(command).unwrap();
    }
    harness.run();
    let jumping = places_of_track_one(&harness);
    assert_ne!(jumping, easy);
    harness.get_by_label("Tools").click();
    harness.run();
    harness.get_by_label("Fingering…").click();
    harness.run();
    harness.get_by_label("Whole neck").click();
    harness.run();
    harness.get_by_label("Apply the fingering").click();
    harness.run();
    // The seven legato notes are on one string again.
    let legato = |places: &[(u8, u8)]| {
        let from = easy.windows(7).position(|run| {
            let frets: Vec<u8> = run.iter().map(|place| place.1).collect();
            frets == [2, 3, 4, 5, 4, 3, 2]
        });
        let from = from.unwrap();
        places[from..from + 7].to_vec()
    };
    let one_string = |run: &[(u8, u8)]| run.iter().all(|place| place.0 == run[0].0);
    assert!(!one_string(&legato(&jumping)));
    let found = legato(&places_of_track_one(&harness));
    assert!(one_string(&found), "{found:?}");
}

#[test]
fn the_fingering_window_shows_the_new_frets_and_applies_them_in_one_undo_step() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_app_with(Some(testdata("basic/ornaments.gp5")));
    let before = places_of_track_one(&harness);
    let previewing = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().is_previewing()
    };
    let open = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("Tools").click();
        harness.run();
        harness.get_by_label("Fingering…").click();
        harness.run();
    };
    open(&mut harness);
    // It opens with the frets as they are: nothing moves yet.
    assert!(!previewing(&harness));
    // A drag over the frets chooses others, and the score shows them at once.
    let board = harness
        .get_by_label("Fretboard with the strings and frets chosen")
        .rect();
    let spot = |board: egui::Rect, row: f32, fret: f32| {
        // The open strings and this track's 30 frets.
        let cell = (board.width() - 30.0) / 31.0;
        egui::pos2(
            board.left() + 30.0 + cell * (fret + 0.5),
            board.top() + 2.0 + 15.0 * (row + 0.5),
        )
    };
    let drag =
        |harness: &mut Harness<'static, GuitarScoreApp>, from: (f32, f32), to: (f32, f32)| {
            let board = harness.get_by_label("Fretboard with the strings and frets chosen");
            let board = board.rect();
            harness.drag_at(spot(board, from.0, from.1));
            harness.run();
            harness.hover_at(spot(board, to.0, to.1));
            harness.run();
            harness.drop_at(spot(board, to.0, to.1));
            harness.run();
        };
    drag(&mut harness, (0.0, 9.0), (5.0, 13.0));
    assert!(previewing(&harness));
    assert_eq!(places_of_track_one(&harness), before, "only shown");
    harness.snapshot("fingering_window");
    // Typed numbers: the 1 of the 15 does not pull the lowest fret down with it.
    let field = |harness: &Harness<'static, GuitarScoreApp>, name: &str| {
        harness.get_by_label(name).value().unwrap_or_default()
    };
    harness.get_by_label("Lowest fret").click();
    harness.run();
    harness.event(egui::Event::Text("11".to_owned()));
    harness.run();
    harness.key_press(egui::Key::Tab);
    harness.run();
    for digit in ["1", "5"] {
        harness.event(egui::Event::Text(digit.to_owned()));
        harness.run();
    }
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(field(&harness, "Lowest fret"), "11");
    assert_eq!(field(&harness, "Highest fret"), "15");
    // A drag over the strings' names chooses these strings.
    let name = |row: f32| egui::pos2(board.left() + 8.0, board.top() + 2.0 + 15.0 * (row + 0.5));
    harness.drag_at(name(2.0));
    harness.run();
    harness.hover_at(name(3.0));
    harness.run();
    harness.drop_at(name(3.0));
    harness.run();
    let window = harness.state().document().unwrap();
    assert!(window.is_previewing());
    harness.snapshot("fingering_window_strings");
    // A drag over the frets spans strings too, and a click switches one off and on.
    drag(&mut harness, (3.0, 5.0), (4.0, 20.0));
    assert_eq!(field(&harness, "Lowest fret"), "5");
    assert_eq!(field(&harness, "Highest fret"), "20");
    let both = places_in(harness.state().document().unwrap().shown_song());
    let click = spot(board, 3.0, 2.0);
    harness.drag_at(click);
    harness.drop_at(click);
    harness.run();
    let one = places_in(harness.state().document().unwrap().shown_song());
    assert_ne!(one, both);
    assert_eq!(
        field(&harness, "Lowest fret"),
        "5",
        "a click leaves the frets"
    );
    harness.drag_at(click);
    harness.drop_at(click);
    harness.run();
    let again = places_in(harness.state().document().unwrap().shown_song());
    assert_eq!(again, both);
    // Escape leaves the song as it was.
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(!previewing(&harness));
    assert_eq!(places_of_track_one(&harness), before);

    open(&mut harness);
    drag(&mut harness, (0.0, 9.0), (5.0, 13.0));
    harness.get_by_label("Apply the fingering").click();
    harness.run();
    assert!(harness.query_by_label("Apply the fingering").is_none());
    assert!(!previewing(&harness));
    let after = places_of_track_one(&harness);
    let inside = |places: &[(u8, u8)]| {
        let inside = places.iter().filter(|(_, fret)| (9..=13).contains(fret));
        inside.count()
    };
    assert!(inside(&after) > inside(&before), "{after:?}");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(places_of_track_one(&harness), before);
}

#[test]
fn the_palm_mute_and_fingering_fretboards_turn_with_the_left_handed_setting() {
    let mut harness = wide_app_with_settings(
        Some(testdata("basic/ornaments.gp5")),
        Settings {
            fretboard_left_handed: true,
            ..Settings::default()
        },
    );
    let field = |harness: &Harness<'static, GuitarScoreApp>, name: &str| {
        harness.get_by_label(name).value().unwrap_or_default()
    };
    let open = |harness: &mut Harness<'static, GuitarScoreApp>, entry: &str| {
        harness.get_by_label("Tools").click();
        harness.run();
        harness.get_by_label(entry).click();
        harness.run();
    };
    for entry in ["Palm mutes and let ring…", "Fingering…"] {
        open(&mut harness, entry);
        let board = harness
            .get_by_label("Fretboard with the strings and frets chosen")
            .rect();
        // The open strings and this track's 30 frets, mirrored: fret 0 at the right.
        let cell = (board.width() - 30.0) / 31.0;
        let spot = |row: f32, fret: f32| {
            egui::pos2(
                board.right() - cell * (fret + 0.5),
                board.top() + 2.0 + 15.0 * (row + 0.5),
            )
        };
        let (start, end) = (spot(0.0, 9.0), spot(5.0, 13.0));
        harness.drag_at(start);
        harness.run();
        harness.hover_at(end);
        harness.run();
        harness.drop_at(end);
        harness.run();
        assert_eq!(field(&harness, "Lowest fret"), "9", "{entry}");
        assert_eq!(field(&harness, "Highest fret"), "13", "{entry}");
        harness.key_press(egui::Key::Escape);
        harness.run();
    }
}

#[test]
fn the_transpose_window_moves_the_selected_bars_in_the_key() {
    let mut harness = wide_app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    let pitches = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<i32> {
        let song = harness.state().document().unwrap().song();
        let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
        let tuning = track.tuning().unwrap().unwrap();
        let measure = track.measure(gscore_model::MeasureIndex::new(0)).unwrap();
        let voice = measure.voices().next().unwrap();
        let notes = voice
            .beats()
            .flat_map(|beat| beat.notes().collect::<Vec<_>>());
        notes
            .map(|note| {
                let string = usize::from(note.string().unwrap().get()) - 1;
                i32::from(tuning[string].pitch.get()) + i32::from(note.fret().unwrap().get())
            })
            .collect()
    };
    let before = pitches(&harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.run();
    harness.get_by_label("Tools").click();
    harness.run();
    harness.get_by_label("Transpose…").click();
    harness.run();
    harness.get_by_label("Transpose in the key").click();
    harness.run();
    for _ in 0..2 {
        harness.get_by_label("A step higher").click();
        harness.run();
    }
    harness.get_by_label("Apply the transposition").click();
    harness.run();
    let after = pitches(&harness);
    assert_eq!(after.len(), before.len());
    let moved: Vec<i32> = before.iter().zip(&after).map(|(a, b)| b - a).collect();
    assert!(moved.iter().all(|by| matches!(by, 3 | 4)), "{moved:?}");
    assert!(moved.contains(&3) && moved.contains(&4), "{moved:?}");
    // One undo step.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(pitches(&harness), before);
}

#[test]
fn the_transpose_window_changes_the_tunings_by_default() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let tuning = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<u8> {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(gscore_model::TrackIndex::new(0))
            .unwrap()
            .tuning()
            .unwrap()
            .unwrap()
            .iter()
            .map(|string| string.pitch.get())
            .collect()
    };
    let first = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let note = song
            .track(gscore_model::TrackIndex::new(0))
            .unwrap()
            .measure(gscore_model::MeasureIndex::new(0))
            .unwrap()
            .voices()
            .next()
            .unwrap()
            .beats()
            .next()
            .unwrap()
            .notes()
            .next()
            .unwrap();
        (note.string().unwrap().get(), note.fret().unwrap().get())
    };
    let before = (tuning(&harness), first(&harness));
    harness.get_by_label("Tools").click();
    harness.run();
    harness.get_by_label("Transpose…").click();
    harness.run();
    harness.get_by_label("A semitone lower").click();
    harness.run();
    // The keyboard joins the lowest string's note to the new one; the tunings are shown.
    harness.snapshot("transpose_window");
    harness.get_by_label("Apply the transposition").click();
    harness.run();
    let (after_tuning, after_note) = (tuning(&harness), first(&harness));
    assert_eq!(after_note, before.1, "the fret numbers stay");
    assert_eq!(
        after_tuning,
        before
            .0
            .iter()
            .map(|pitch| pitch.saturating_sub(1))
            .collect::<Vec<_>>(),
        "every open string is a semitone lower"
    );
    assert_eq!(
        harness.state().status(),
        Some("Changed the song's tunings down a semitone")
    );
    assert!(harness.query_by_label("Change the tunings").is_none());
}

#[test]
fn the_bar_menu_makes_the_first_bar_a_pickup() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_app_with(Some(testdata("basic/ornaments.gp5")));
    let pickup = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document.song().pickup()
    };
    for on in [true, false] {
        harness.get_by_label("Bar").click();
        harness.run();
        if !on {
            harness.snapshot("bar_menu_pickup");
        }
        harness
            .get_by_label("First bar is a pickup (upbeat)")
            .click();
        harness.run();
        assert_eq!(pickup(&harness), on);
    }
}

#[test]
fn the_song_settings_have_the_pickup_bar() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let pickup = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document.song().pickup()
    };
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Song").click();
    harness.run();
    let switch = "First bar is a pickup (upbeat)";
    harness.get_by_label(switch).click();
    harness.run();
    assert!(pickup(&harness));
    harness.snapshot("settings_song_pickup");
    harness.get_by_label(switch).click();
    harness.run();
    assert!(!pickup(&harness));
}

#[test]
fn the_tuning_window_names_a_tuning_as_the_track_does() {
    use gscore_edit::Command;
    use gscore_model::{Pitch, StringNumber, TrackIndex};
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let track = TrackIndex::new(0);
    // Drop A is a common tuning; Drop G only has its name from its notes.
    for (lowest, name) in [(33, "Drop A"), (31, "Drop G")] {
        let top = [26, 21, 17, 12, 7, 0].map(|above| lowest + above);
        for (string, pitch) in (1..).zip(top) {
            let command = Command::SetTrackStringPitch {
                track,
                string: StringNumber::new(string).unwrap(),
                pitch: Pitch::new(pitch).unwrap(),
            };
            let document = harness.state_mut().document_mut().unwrap();
            document.editor_mut().execute_command(command).unwrap();
        }
        harness.run();
        harness.get_by_label(&format!("Tuning: {name}…")).click();
        harness.run();
        let list = harness.get_by_label("Tunings");
        assert_eq!(list.value().as_deref(), Some(name));
        harness.get_by_label("Cancel").click();
        harness.run();
    }
}

#[test]
fn a_tuning_of_ones_own_is_saved_chosen_and_deleted() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
    };
    let tuning = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
        let strings = track.tuning().unwrap().unwrap();
        let pitches: Vec<u8> = strings.iter().map(|string| string.pitch.get()).collect();
        (track.tuning_name().unwrap(), pitches)
    };
    let before = tuning(&harness);
    click(&mut harness, "Tuning: DADGAD…");
    click(&mut harness, "String 6 a semitone lower");
    click(&mut harness, "Save this tuning");
    let field = harness.get_by_label("Name of the tuning");
    field.type_text("Low & slow");
    harness.run();
    harness.snapshot("tuning_dialog_save");
    // Enter saves and leaves the window open.
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(harness.query_by_label("Name of the tuning").is_none());
    let saved = harness.state().settings().tunings.clone();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].pitches, [37, 45, 50, 55, 57, 62]);
    click(&mut harness, "Tunings");
    harness.snapshot("tuning_dialog_own");
    harness.key_press(egui::Key::Escape);
    harness.run();
    // A common one, then back to the saved one.
    if harness.query_by_label("Tunings").is_none() {
        click(&mut harness, "Tuning: DADGAD…");
    }
    click(&mut harness, "Tunings");
    click(&mut harness, "Drop D (6 strings)");
    click(&mut harness, "Tunings");
    click(&mut harness, "Low & slow");
    click(&mut harness, "OK");
    let own = (Some("Low & slow".to_owned()), vec![62, 57, 55, 50, 45, 37]);
    assert_eq!(tuning(&harness), own);
    // The song keeps the name when the saved tuning goes.
    click(&mut harness, "Tuning: Low & slow…");
    click(&mut harness, "Delete this tuning");
    assert!(harness.state().settings().tunings.is_empty());
    click(&mut harness, "OK");
    assert_eq!(tuning(&harness), own);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor.undo().unwrap();
    assert_eq!(tuning(&harness), before, "one undo step");
}

/// A 4-string bass retuned in the dialog stays a 4-string bass with the new tuning.
#[test]
fn retuning_a_four_string_bass_keeps_its_four_strings() {
    let dir = std::env::temp_dir().join(format!("gscore-bass-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("bass.gp");
    let song = gscore_model::testing::song(&[gscore_model::testing::BASS_4], 2).unwrap();
    std::fs::write(
        &file,
        gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap(),
    )
    .unwrap();
    let mut harness = app_with(Some(file));
    let strings = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
        let pitches: Vec<u8> = track
            .tuning()
            .unwrap()
            .unwrap_or_default()
            .iter()
            .map(|string| string.pitch.get())
            .collect();
        (track.string_count(), pitches)
    };
    assert_eq!(strings(&harness), (4, vec![43, 38, 33, 28]));
    harness.get_by_label_contains("Tuning:").click();
    harness.run();
    harness.get_by_label("String 4 a semitone lower").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(strings(&harness), (4, vec![43, 38, 33, 27]));

    // The common tunings offered are the 4-string ones: no guitar tuning turns it into a
    // 6-string, and a bass one keeps its strings.
    harness.get_by_label_contains("Tuning:").click();
    harness.run();
    harness.get_by_label("Tunings").click();
    harness.run();
    assert!(harness.query_by_label("Drop D (6 strings)").is_none());
    harness
        .get_by_label("E standard (bass) (4 strings)")
        .click();
    harness.run();
    // Every string a semitone lower at once: Eb standard.
    harness.get_by_label("All strings a semitone lower").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(strings(&harness), (4, vec![42, 37, 32, 27]));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_tuner_string_button_stops_the_tone_when_clicked_again() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Tuner").click();
    harness.run();
    harness.get_by_label("Play a tone").click();
    harness.run();
    let stops =
        |harness: &Harness<'static, GuitarScoreApp>| harness.query_all_by_label("Stop").count();
    let quiet = stops(&harness);
    // The open-string button starts the string's reference tone, whose wave animates.
    harness.get_by_label("6: D2").click();
    harness.run_steps(4);
    assert_eq!(stops(&harness), quiet + 1, "the tuner offers Stop");
    // Clicking the same string again stops it instead of retuning it.
    harness.get_by_label("6: D2").click();
    harness.run();
    assert_eq!(stops(&harness), quiet, "the tuner offers Play again");
    harness.get_by_label("Close").click();
    harness.run();
}

#[test]
fn the_tuning_dialog_plays_a_string_and_stops_it_again() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label_contains("Tuning:").click();
    harness.run();
    // A reference tone per string: the same button stops it (it rings until stopped).
    harness.get_by_label("Play string 1").click();
    harness.run();
    // Without an audio device the tone cannot start and says why; nothing hangs.
    let stopped = harness.query_by_label("Stop string 1").is_some();
    let failed = harness.query_all_by_label_contains("Play string 1").count() > 0;
    assert!(stopped || failed, "either it sounds or it says why not");
    if stopped {
        harness.get_by_label("Stop string 1").click();
        harness.run();
        harness.get_by_label("Play string 1");
    }
    harness.get_by_label("Cancel").click();
    harness.run();
}

#[test]
fn the_mixer_has_a_reverb_bus_the_tracks_send_into() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    harness.get_by_label("Mixer view").click();
    harness.run();
    harness.get_by_label("Reverb bus level");
    // Its fader turns the return down (the tracks' Reverb knobs are the sends).
    let fader = harness.get_by_label("Reverb bus level").rect();
    let start = fader.center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(start + egui::vec2(0.0, 8.0 * step as f32));
        harness.run();
    }
    harness.drop_at(start + egui::vec2(0.0, 32.0));
    harness.run();
    assert!(
        harness.state().playback().reverb_bus().level < 127,
        "the fader turned the return down"
    );
    // And its mute.
    harness.get_by_label("Mute reverb bus").click();
    harness.run();
    assert!(harness.state().playback().reverb_bus().muted);
}

#[test]
fn the_reverb_bus_window_chooses_the_reverb() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::BlockChoice;

    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    harness.get_by_label("Mixer view").click();
    harness.run();
    harness
        .get_by_label("Sound chain for the reverb bus")
        .click();
    harness.run();
    harness.snapshot("reverb_bus_window");
    // A computed reverb by default, with its knobs and no mix (the bus runs all wet).
    assert_eq!(
        harness.state().playback().reverb_bus().block.choice,
        BlockChoice::Reverb
    );
    for knob in ["Size", "Damping", "Width"] {
        assert!(harness.query_all_by_label(knob).next().is_some(), "{knob}");
    }
    assert!(
        harness.query_all_by_label("Mix").next().is_none(),
        "an all-wet bus has no mix"
    );
    // It can be turned off, and back on.
    harness.get_by_label("None").click();
    harness.run();
    assert_eq!(
        harness.state().playback().reverb_bus().block.choice,
        BlockChoice::Empty
    );
    harness.get_by_label("Computed").click();
    harness.run();
    assert_eq!(
        harness.state().playback().reverb_bus().block.choice,
        BlockChoice::Reverb
    );
    // A room is offered too: it starts on the built-in room, no file dialog.
    harness.get_by_label("Room").click();
    harness.run();
    let bus = harness.state().playback().reverb_bus().block.clone();
    assert_eq!(bus.choice, BlockChoice::Room);
    assert_eq!(bus.file, None);
    // Its dropdown offers the built-in room or a file.
    harness.get_by_label("Room response");
}

#[test]
fn every_change_in_a_bus_window_is_its_own_undo_step_and_a_drag_is_one() {
    use gscore_app::chain_settings::BlockChoice;

    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    harness.get_by_label("Mixer view").click();
    harness.run();
    harness
        .get_by_label("Sound chain for the reverb bus")
        .click();
    harness.run();
    let undo_depth = |harness: &Harness<'_, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().undo_depth()
    };
    let start = undo_depth(&harness);
    // Two clicks are two edits, not one merged step.
    harness.get_by_label("None").click();
    harness.run();
    harness.get_by_label("Computed").click();
    harness.run();
    assert_eq!(
        undo_depth(&harness),
        start + 2,
        "two clicks, two undo steps"
    );

    // Two drags of one knob are two steps; each drag is one.
    let drag = |harness: &mut Harness<'_, GuitarScoreApp>| {
        let from = harness.get_by_label("Size").rect().center();
        harness.hover_at(from);
        harness.drag_at(from);
        harness.run();
        // The knob turns with an upward drag.
        for step in 1..=4 {
            harness.hover_at(from + egui::vec2(0.0, -8.0 * step as f32));
            harness.run();
        }
        harness.drop_at(from + egui::vec2(0.0, -32.0));
        harness.run();
    };
    let size = |harness: &Harness<'_, GuitarScoreApp>| harness.state().playback().reverb_bus();
    let before = size(&harness);
    drag(&mut harness);
    let after_first = size(&harness);
    assert_ne!(after_first, before, "the drag turned the knob");
    assert_eq!(undo_depth(&harness), start + 3, "one drag, one undo step");
    drag(&mut harness);
    assert_ne!(
        size(&harness),
        after_first,
        "the second drag turned it further"
    );
    assert_eq!(
        undo_depth(&harness),
        start + 4,
        "another drag, another step"
    );

    // Undo goes back one drag at a time.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(size(&harness), after_first);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(size(&harness), before);
    assert_eq!(size(&harness).block.choice, BlockChoice::Reverb);
}

#[test]
fn the_compressor_bus_is_a_strip_and_a_window() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::{BlockChoice, CompModelSetting, CompRatioSetting};

    // A wide window, so the strips after the tracks (the two buses) are on screen.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1500.0, 700.0))
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/multi_staff.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Mixer view").click();
    harness.run();
    harness.get_by_label("Comp bus level");
    // Its fader turns the parallel sum down.
    let fader = harness.get_by_label("Comp bus level").rect();
    let start = fader.center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(start + egui::vec2(0.0, 8.0 * step as f32));
        harness.run();
    }
    harness.drop_at(start + egui::vec2(0.0, 32.0));
    harness.run();
    assert!(harness.state().playback().compressor_bus().level < 127);
    // And its mute.
    harness.get_by_label("Mute comp bus").click();
    harness.run();
    assert!(harness.state().playback().compressor_bus().muted);
    harness.get_by_label("Mute comp bus").click();
    harness.run();
    // Its window holds the CA-76: a default at 4:1 for a whole kit (not "All", which
    // pumps), with its knobs and its gain-reduction meter.
    harness.get_by_label("Sound chain for the comp bus").click();
    harness.run();
    // A curve (or needle) drawn anti-aliased differs a little between GPUs: on the CI
    // runner a few pixels are off by up to 1.5 (YIQ distance), none above 2.
    harness.snapshot_options("compressor_bus_window", &curve_tolerance());
    let bus = harness.state().playback().compressor_bus();
    assert_eq!(bus.block.choice, BlockChoice::Compressor);
    assert_eq!(bus.block.comp_ratio, CompRatioSetting::Four);
    assert!(bus.block.input_db > 0.0 && bus.block.input_db < 18.0);
    for knob in ["Input", "Output", "Attack", "Release", "Mix"] {
        assert!(harness.query_all_by_label(knob).next().is_some(), "{knob}");
    }
    // It can be turned off, and back on.
    harness.get_by_label("None").click();
    harness.run();
    assert_eq!(
        harness.state().playback().compressor_bus().block.choice,
        BlockChoice::Empty
    );
    harness.get_by_label("On").click();
    harness.run();
    assert_eq!(
        harness.state().playback().compressor_bus().block.choice,
        BlockChoice::Compressor
    );
    // A fresh CA-76 has its plain knobs; Default brings back the bus's built-in setting.
    assert_ne!(harness.state().playback().compressor_bus(), bus);
    harness.get_by_label("Default").click();
    harness.run();
    assert_eq!(harness.state().playback().compressor_bus().block, bus.block);
    // The compressor's type: each shows its own controls and is heard at once.
    for (model, label, knob) in [
        (CompModelSetting::Opto, "OC-3", "Peak Red."),
        (CompModelSetting::Bus, "GB-4", "Threshold"),
        (CompModelSetting::Fet, "CA-76", "Attack"),
    ] {
        harness.get_by_label(label).click();
        harness.run();
        assert_eq!(
            harness.state().playback().compressor_bus().block.comp_model,
            model
        );
        assert!(harness.query_all_by_label(knob).next().is_some(), "{knob}");
    }
    // Escape closes the window, as it does for the app's other windows.
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label("Input").is_none(),
        "Escape closed the compressor bus window"
    );
}

#[test]
fn the_mixer_has_a_chorus_bus_the_tracks_send_into() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::BlockChoice;

    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Mixer view").click();
    harness.run();
    harness.get_by_label("Chorus bus level");
    // Its fader turns the chorused signal down, and its mute silences it.
    let fader = harness.get_by_label("Chorus bus level").rect();
    let start = fader.center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(start + egui::vec2(0.0, 8.0 * step as f32));
        harness.run();
    }
    harness.drop_at(start + egui::vec2(0.0, 32.0));
    harness.run();
    assert!(harness.state().playback().chorus_bus().level < 127);
    harness.get_by_label("Mute chorus bus").click();
    harness.run();
    assert!(harness.state().playback().chorus_bus().muted);
    harness.get_by_label("Mute chorus bus").click();
    harness.run();
    // Its window holds the chorus, all wet (the tracks' Chorus knobs are the sends).
    harness
        .get_by_label("Sound chain for the chorus bus")
        .click();
    harness.run();
    harness.snapshot("chorus_bus_window");
    let bus = harness.state().playback().chorus_bus();
    assert_eq!(bus.block.choice, BlockChoice::Chorus);
    assert!((bus.block.mix - 1.0).abs() < 1e-6);
    for knob in ["Rate", "Depth"] {
        assert!(harness.query_all_by_label(knob).next().is_some(), "{knob}");
    }
    assert!(
        harness.query_all_by_label("Mix").next().is_none(),
        "an all-wet bus has no mix"
    );
    // It can be turned off, and back on.
    harness.get_by_label("None").click();
    harness.run();
    assert_eq!(
        harness.state().playback().chorus_bus().block.choice,
        BlockChoice::Empty
    );
    harness.get_by_label("Stereo chorus").click();
    harness.run();
    assert_eq!(
        harness.state().playback().chorus_bus().block.choice,
        BlockChoice::Chorus
    );
    harness.get_by_label("Close").click();
    harness.run();
}

#[test]
fn the_master_rows_mute_and_solo_line_up_with_the_tracks() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.run();
    let track_mute = harness.get_by_label("M").rect();
    let track_solo = harness.get_by_label("S").rect();
    let all_mute = harness.get_by_label("Mute score").rect();
    let all_solo = harness.get_by_label("Solo score").rect();
    assert!(
        (track_mute.center().x - all_mute.center().x).abs() < 0.5,
        "{track_mute:?} {all_mute:?}"
    );
    assert!(
        (track_solo.center().x - all_solo.center().x).abs() < 0.5,
        "{track_solo:?} {all_solo:?}"
    );
    assert!(
        all_mute.top() > track_mute.bottom(),
        "the master row is below"
    );
}

#[test]
fn the_player_never_covers_the_toolbar_groups() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.run();
    let panels = harness.get_by_label("Show track panel").rect();
    let start = harness.get_by_label("Go to start").rect();
    let history = harness.get_by_label("History").rect();
    let settings = harness.get_by_label("Settings").rect();
    assert!(
        start.left() >= panels.right(),
        "{start:?} overlaps {panels:?}"
    );
    assert!(history.left() > start.right());
    assert!(settings.left() > history.right());
}

#[test]
fn while_stopped_the_clock_shows_where_play_starts() {
    // Nine 4/4 bars at 120 BPM: two seconds each.
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.run();
    harness.get_by_label_contains("Time 00:00 of 00:18");
    let document = harness.state_mut().document_mut().unwrap();
    let cursor = document.editor().cursor();
    document.editor_mut().set_cursor(gscore_edit::Cursor {
        measure: gscore_model::MeasureIndex::new(2),
        beat: gscore_model::BeatIndex::new(0),
        ..cursor
    });
    harness.run();
    // The third bar starts four seconds in, and the measure readout agrees.
    harness.get_by_label_contains("Time 00:04 of 00:18");
    harness.get_by_label("Measure 3");
}

#[test]
fn the_mixer_sets_reverb_and_chorus_with_one_undo_per_drag() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.get_by_label("Mixer view").click();
    harness.run();
    let sends = |harness: &Harness<'static, GuitarScoreApp>| {
        let sound = first_sound(harness);
        (sound.reverb, sound.chorus)
    };
    assert_eq!(sends(&harness), (0, 0));
    // The master has a pan but no sends.
    harness.get_by_label("Pan Master");
    assert!(harness.query_by_label("Reverb Master").is_none());

    // Dragging up turns the send up (half a step per point), as one undo step.
    let depth = harness.state().document().unwrap().editor().undo_depth();
    let start = harness.get_by_label("Reverb Steel Guitar").rect().center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(start + egui::vec2(0.0, -10.0 * step as f32));
        harness.run();
    }
    harness.drop_at(start + egui::vec2(0.0, -40.0));
    harness.run();
    let (reverb, chorus) = sends(&harness);
    assert!(reverb >= 15, "reverb {reverb}");
    assert_eq!(chorus, 0);
    let editor = harness.state().document().unwrap().editor();
    assert_eq!(editor.undo_depth(), depth + 1, "one drag, one undo step");

    harness.get_by_label("Chorus Steel Guitar");

    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(sends(&harness), (0, 0));
}

#[test]
fn dismissing_an_open_error_shows_the_empty_workspace() {
    let mut harness = app_with(Some(testdata("basic/README.md")));
    assert!(harness.state().notice().is_some());
    harness.get_by_label("Close Notifications").click();
    settle(&mut harness);
    assert!(!harness.state().messages_open());
    harness.get_by_label("Open a song");
}

#[test]
fn the_speed_trainer_button_left_of_the_speed_opens_its_settings() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    assert!(!harness.state().playback().trainer().enabled);
    let button = harness.get_by_label("Speed trainer").rect();
    let speed = harness.get_by_label("Playback speed").rect();
    assert!(
        button.right() <= speed.left(),
        "the button sits left of the speed"
    );
    harness.get_by_label("Speed trainer").click();
    settle(&mut harness);
    harness
        .get_by_label("Raise the speed while a loop plays")
        .click();
    settle(&mut harness);
    assert!(harness.state().playback().trainer().enabled);
}

#[test]
fn choosing_a_speed_closes_its_menu() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("Speed steps").click();
    settle(&mut harness);
    harness.get_by_label("70 %").click();
    settle(&mut harness);
    assert!((harness.state().playback().speed() - 0.7).abs() < 1e-4);
    assert!(harness.query_by_label("60 BPM").is_none());
}

#[test]
fn the_speed_menu_sets_a_fixed_tempo_per_tab_without_an_edit() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let written = harness.state().document().unwrap().song().tempo();
    let undo = harness.state().document().unwrap().editor().undo_depth();
    harness.get_by_label("Speed steps").click();
    settle(&mut harness);
    harness.get_by_label("60 BPM").click();
    settle(&mut harness);
    assert_eq!(harness.state().playback().fixed_tempo(), Some(60));
    assert!(
        harness.query_by_label("60 BPM").is_none(),
        "the menu closes"
    );
    // Any other is typed, at once: nothing has to be switched on first.
    let type_into = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str, text: &str| {
        harness.get_by_label(label).click();
        harness.run();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        for letter in text.chars() {
            harness.event(egui::Event::Text(letter.into()));
            harness.run();
        }
        harness.key_press(egui::Key::Enter);
        settle(harness);
    };
    type_into(&mut harness, "Playback speed", "70%");
    assert_eq!(harness.state().playback().fixed_tempo(), None);
    assert!((harness.state().playback().speed() - 0.7).abs() < 1e-4);
    harness.get_by_label("Speed steps").click();
    settle(&mut harness);
    harness.get_by_label(&format!("{written} BPM"));
    type_into(&mut harness, "Fixed tempo in BPM", "104");
    assert_eq!(harness.state().playback().fixed_tempo(), Some(104));
    assert!((harness.state().playback().speed() - 1.0).abs() < 1e-4);
    assert!(
        harness.query_by_label("60 BPM").is_none(),
        "Enter closes it"
    );
    type_into(&mut harness, "Playback speed", "80 %");
    type_into(&mut harness, "Playback speed", "90 bpm");
    assert_eq!(harness.state().playback().fixed_tempo(), Some(90));
    assert!(!harness.state().document().unwrap().is_dirty());
    assert_eq!(
        harness.state().document().unwrap().editor().undo_depth(),
        undo
    );
    // The tempo readout shows what is heard, also where the speed trainer raised it.
    harness.state_mut().set_playback_speed(0.5);
    harness.run();
    harness.get_by_label("= 45");
    // Another tab has its own fixed tempo; switching back restores this one.
    let ctx = harness.ctx.clone();
    harness
        .state_mut()
        .open(testdata("basic/steel_guitar_dadgad.gp"), &ctx);
    settle(&mut harness);
    assert_eq!(harness.state().playback().fixed_tempo(), None);
    harness.get_by_label_contains("Tab 1:").click();
    settle(&mut harness);
    assert_eq!(harness.state().playback().fixed_tempo(), Some(90));
}

#[test]
fn the_arrow_beside_the_count_in_switch_sets_its_length_and_loops() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let switch = harness.get_by_label("Count-in").rect();
    let arrow = harness.get_by_label("Count-in options").rect();
    assert!(
        switch.right() <= arrow.left(),
        "the arrow sits right of the switch"
    );
    harness.get_by_label("Count-in options").click();
    settle(&mut harness);
    harness.get_by_label("3 bars").click();
    settle(&mut harness);
    assert_eq!(
        harness.state().playback().count_in_kind().length,
        gscore_play::CountInLength::Bars(3)
    );
    // The menu stays open for the next choice.
    harness.get_by_label("Every time a loop starts").click();
    settle(&mut harness);
    assert!(harness.state().playback().count_in_loops());
    // The arrow leaves the switch itself alone, and the choices are kept in the settings.
    assert!(!harness.state().playback().count_in());
    let settings = harness.state().settings();
    assert_eq!(settings.count_in_bars, 3);
    assert!(settings.count_in_loops);
}

#[test]
fn the_metronome_and_count_in_switches_are_kept_for_the_next_start() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("Metronome").click();
    harness.get_by_label("Count-in").click();
    settle(&mut harness);
    let settings = harness.state().settings();
    assert!(settings.metronome);
    assert!(settings.count_in);
    // The next start has them on again, before any song is opened.
    let harness = app_with_settings(settings);
    assert!(harness.state().playback().metronome());
    assert!(harness.state().playback().count_in());
    // Off by default.
    let harness = app_with_settings(Settings::default());
    assert!(!harness.state().playback().metronome());
    assert!(!harness.state().playback().count_in());
}

#[test]
fn the_note_tools_open_again_where_they_were_left() {
    let settings = Settings {
        note_tools: vec![gscore_app::NoteToolState {
            tool: "drums".to_owned(),
            open: true,
            x: Some(300.0),
            y: Some(200.0),
        }],
        ..Settings::default()
    };
    let mut harness = app_with_settings(settings);
    harness.run();
    // The drum map is open (no song: it says what it needs), the others are not.
    assert!(harness.query_by_label("Open a song to use this.").is_some());
    let kept = harness.state().settings().note_tools;
    let drums = kept.iter().find(|state| state.tool == "drums").unwrap();
    assert!(drums.open);
    assert_eq!((drums.x, drums.y), (Some(300.0), Some(200.0)));
    assert!(
        kept.iter()
            .filter(|state| state.tool != "drums")
            .all(|state| !state.open)
    );
    // Closed by default.
    let harness = app_with_settings(Settings::default());
    assert!(
        harness
            .state()
            .settings()
            .note_tools
            .iter()
            .all(|state| !state.open)
    );
}

#[test]
fn file_keys_work_in_the_empty_workspace() {
    let mut harness = app_with(None);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::N);
    harness.run();
    // Ctrl+N opens the new-song dialog.
    harness.get_by_label("Create");
}

#[test]
fn the_view_menu_shows_one_key_per_entry() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("View").click();
    harness.run();
    // The zoom is one row of controls, each named with its keys. Zoom in has two keys
    // (ctrl++ and ctrl+=); the name shows the first.
    harness.get_by_label("Zoom");
    harness.get_by_label("Zoom in (Ctrl++)");
    harness.get_by_label("Zoom out (Ctrl+-)");
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Quit Ctrl+Q");
}

#[test]
fn menus_show_every_key_from_the_keymap_and_follow_a_rebind() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    // The File menu: entries that only had a label carry their keys now.
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Save All Ctrl+Alt+S");
    harness.get_by_label("Close all tabs Ctrl+Shift+W");
    harness.key_press(egui::Key::Escape);
    harness.run();

    // Rebind Save All in the shortcut editor: the menu follows the keymap, it is not text.
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Editor").click();
    harness.run();
    harness.get_by_label("Edit shortcuts…").scroll_to_me();
    harness.run();
    harness.get_by_label("Edit shortcuts…").click();
    harness.run();
    harness.get_by_label("Filter shortcuts").click();
    harness
        .get_by_label("Filter shortcuts")
        .type_text("Save All");
    harness.run();
    harness
        .query_all_by_label("Change")
        .next()
        .expect("the Save All row")
        .click();
    harness.run();
    harness.key_press_modifiers(
        egui::Modifiers {
            alt: true,
            ctrl: true,
            ..egui::Modifiers::NONE
        },
        egui::Key::J,
    );
    harness.run();
    assert_eq!(
        harness
            .state()
            .keymap()
            .keys_for(gscore_edit::ActionId::SaveAll),
        [gscore_edit::Chord::parse("Cmd+Alt+J").unwrap()]
    );
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Save All Ctrl+Alt+J");
}

#[test]
fn a_songs_mixer_state_travels_in_its_notes() {
    // The comp sends and the tones a song plays are kept in the song's free-text notes
    // ("Notices" in Guitar Pro, which keeps that field): a saved and reopened song sounds
    // the same, even with default settings.
    let dir = std::env::temp_dir().join(format!("gscore-notes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("a temp dir");
    let path = dir.join("song.gp");
    std::fs::copy(testdata("basic/multi_staff.gp"), &path).expect("a copy of the song");

    // A tall window: the track panel's Sound section (the stomp box) is below the mixer.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(path.clone())));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Mixer view").click();
    harness.run();
    // A send into the compressor bus on the first track: the knob drags upwards.
    let knob = harness.get_by_label("Comp Clean Guitar").rect().center();
    harness.hover_at(knob);
    harness.run();
    harness.drag_at(knob);
    harness.run();
    for step in 1..=10 {
        harness.hover_at(knob + egui::vec2(0.0, -6.0 * step as f32));
        harness.run();
    }
    harness.drop_at(knob + egui::vec2(0.0, -60.0));
    harness.run();
    let send = harness
        .state()
        .playback()
        .comp_sends()
        .iter()
        .find(|(track, _)| *track == 0)
        .map(|&(_, value)| value)
        .expect("the send was set");
    assert!(send > 0, "{send}");
    // And the song's own reverb bus (muted here): a bus the song sets travels too.
    harness.get_by_label("Mute reverb bus").click();
    harness.run();
    assert!(harness.state().playback().reverb_bus().muted);
    // And a tone of its own for the track's preset (27: Clean Guitar). The Sound section
    // is below the panel's fold in this window: scroll it into view as a user would.
    harness.get_by_label("Sound chain").scroll_to_me();
    harness.run();
    harness.get_by_label("Sound chain").click();
    harness.run();
    harness.run();
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    // The picking hand's knobs are on the Strike tab (the palm's: the electric guitar's
    // recorded pick greys the others).
    harness.get_by_label("Strike").click();
    harness.run();
    harness.get_by_label("Palm mute value").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Palm mute value").type_text("0.4");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    harness.get_by_label("Close").click();
    harness.run();
    // Saved, the song carries both in its notes.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    // The key is handled on the next frame: only then is the save running, and waited for.
    harness.step();
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "saving timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    // The saved notice and the meters keep the interface repainting for a few frames.
    harness.run_steps(8);

    // A fresh app with default settings hears the same sound and sends.
    let reopened = app_with(Some(path));
    assert_eq!(
        reopened
            .state()
            .playback()
            .comp_sends()
            .iter()
            .find(|(track, _)| *track == 0)
            .map(|&(_, value)| value),
        Some(send)
    );
    let tone = reopened
        .state()
        .playback()
        .track_tones()
        .get(&0)
        .cloned()
        .expect("the song's tone came back");
    assert!((tone.sound.palm_mute - 0.4).abs() < 1e-6, "{tone:?}");
    // The song's own bus came back and plays (the fresh app's default bus is not muted).
    assert!(reopened.state().playback().reverb_bus().muted);
    // The notes the user sees are their own: our block is not shown.
    assert!(
        reopened
            .state()
            .document()
            .expect("the song")
            .song()
            .notes()
            .all(|note| !note.starts_with("[GuitarScore"))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_drum_tracks_window_edits_the_kits_parts() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::{BlockChoice, DrumPart};

    // A tall window: the track panel's Sound section (the stomp box) is below the mixer.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/multi_staff.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    // The drum track (the sixth) and its Sound chain.
    harness.state_mut().set_shown_track(5);
    harness.run();
    // The SoundFont's kit, which has no mix of its own.
    harness.get_by_label("MIDI synth").click();
    harness.run();
    harness.get_by_label("Sound chain").click();
    harness.run();
    harness.run();
    // The kit's own chain (the drum bus) is shown first: its compressor first, the
    // places after it free.
    harness.get_by_label("Part");
    harness.get_by_label("Block 1: Comp");
    harness.get_by_label("Block 2: +");
    // A part's board is empty too.
    harness.get_by_label("Kick").click();
    harness.run();
    harness.get_by_label("Block 1: +");
    // Anti-aliased edges differ a little between GPUs: on the CI runner a few pixels are
    // off by up to 1.5 (YIQ distance), none above 2.
    harness.snapshot_options("sound_chain_drum_kick", &curve_tolerance());
    // A block added to the kick is the kick's tone in the song from then on (an edit with
    // undo), and this machine's kit keeps its own.
    harness.get_by_label("Block 1: +").click();
    harness.run();
    harness.get_by_label("Compressor").click();
    harness.run();
    harness.get_by_label("Block 1: Comp").click();
    harness.run();
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("Input value").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Input value").type_text("12");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    let kick = song_drum_part(&harness, "kick").expect("the kick's tone is in the song");
    assert!(
        (kick.chain.blocks[0].input_db - 12.0).abs() < 1e-6,
        "{kick:?}"
    );
    assert_eq!(kick.chain.blocks[0].choice, BlockChoice::Compressor);
    assert_eq!(kick.level, 127);
    assert_ne!(
        harness
            .state()
            .playback()
            .track_drum_part_chain(5, 0, DrumPart::Kick),
        harness
            .state()
            .playback()
            .kit_drum_part_chain(DrumPart::Kick),
        "the track plays its own kick, not the machine's kit"
    );
    // Built-in forgets it again: the kit's setting (or the built-in tone) plays.
    harness.get_by_label("Built-in tone").click();
    harness.run();
    assert!(song_drum_part(&harness, "kick").is_none());
    assert_eq!(
        harness
            .state()
            .playback()
            .track_drum_part_chain(5, 0, DrumPart::Kick),
        harness
            .state()
            .playback()
            .kit_drum_part_chain(DrumPart::Kick),
        "back to the kit's kick"
    );
    // Back to the kit: the track's own chain, the drum bus (its compressor).
    harness.get_by_label("Kit").click();
    harness.run();
    harness.get_by_label("Block 1: Comp");
    harness.get_by_label("Close").click();
    harness.run();
}

/// The drum track's kit room in its sound payload (the sixth track).
fn song_room(
    harness: &Harness<'static, GuitarScoreApp>,
) -> Option<gscore_app::chain_settings::BlockSetting> {
    let document = harness.state().document()?;
    let json = document
        .song()
        .track(gscore_model::TrackIndex::new(5))?
        .sound_state()?;
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    serde_json::from_value(value.get("drum_room")?.clone()).ok()
}

#[test]
fn the_kits_room_is_edited_in_the_sound_chain_window_and_brought_back() {
    // A tall window: the track panel's Sound section (the stomp box) is below the mixer.
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 1100.0))
        .build_eframe(|cc| {
            GuitarScoreApp::new(&cc.egui_ctx, Some(testdata("basic/multi_staff.gp")))
        });
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.state_mut().set_shown_track(5);
    harness.run();
    harness.get_by_label("Sound chain").click();
    harness.run();
    harness.run();
    // The kit's room is the last of the parts row, in the same window.
    let height =
        |harness: &Harness<'static, GuitarScoreApp>| harness.get_by_label("Close").rect().bottom();
    let chain = height(&harness);
    harness.get_by_label("Kit room").click();
    harness.run();
    assert!(harness.query_by_label("Block 1: +").is_none(), "no board");
    assert!(
        (height(&harness) - chain).abs() < 1.0,
        "the window keeps its size"
    );
    let before = song_room(&harness);
    assert!(before.is_none(), "the kit room starts as the built-in one");
    let from = harness.get_by_label("Size").rect().center();
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(from + egui::vec2(0.0, -8.0 * step as f32));
        harness.run();
    }
    harness.drop_at(from + egui::vec2(0.0, -32.0));
    harness.run();
    let edited = song_room(&harness).expect("the song keeps the kit's room");
    assert!(
        (edited.size - 0.25).abs() > 1e-3,
        "the Size knob turned: {edited:?}"
    );
    harness.get_by_label("Built-in room").click();
    harness.run();
    let default = song_room(&harness).expect("the room is kept");
    assert!((default.size - 0.25).abs() < 1e-6, "{default:?}");
    assert!((default.decay - 0.6).abs() < 1e-6, "{default:?}");
    harness.get_by_label("Kick").click();
    harness.run();
    assert!(harness.query_by_label("Built-in room").is_none());
}

/// Snapshot options for a picture with anti-aliased curves, whose edge pixels vary a
/// little between GPUs and drivers: a colour tolerance of 2 (YIQ distance) per pixel
/// instead of 0.6, and still no pixel allowed past it (a moved line or border differs by
/// far more).
fn curve_tolerance() -> egui_kittest::SnapshotOptions {
    egui_kittest::SnapshotOptions::new().threshold(2.0)
}

#[test]
fn a_bar_clicked_in_the_song_grid_turns_the_score_to_its_line() {
    let mut harness = app_with(Some(testdata("basic/staff.gp")));
    // Lines enough to scroll.
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let rules = gscore_edit::parse_line("set_line_rules for=track1 bars=3");
    editor.execute_command(rules.unwrap().unwrap()).unwrap();
    harness.run();
    let grid = harness.get_by_label("Song grid").rect();
    let cell = |measure: usize| grid.left_top() + egui::vec2(24.0 * measure as f32 + 12.0, 12.0);
    let page_top = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("Score page").rect().top()
    };
    let start = page_top(&harness);
    let to_start = |harness: &mut Harness<'static, GuitarScoreApp>| {
        // The wheel goes to what the pointer was over in the frame before: the score, however
        // far it is moved sideways.
        harness.hover_at(egui::pos2(480.0, 300.0));
        harness.run();
        for _ in 0..20 {
            harness.input_mut().events.push(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 300.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Unknown,
                modifiers: egui::Modifiers::NONE,
            });
            // The wheel scrolls smoothly over a few frames.
            harness.run_steps(8);
        }
        assert!(page_top(harness) >= start, "back at the start");
    };

    // The cursor moved there otherwise (the keyboard): the view scrolls just enough, so
    // the bar's line ends up at the bottom.
    let bar = 10;
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let cursor = gscore_edit::Cursor {
        measure: gscore_model::MeasureIndex::new(bar),
        ..editor.cursor()
    };
    editor.set_cursor(cursor);
    harness.run();
    let crept = page_top(&harness);
    assert!(crept < start, "the view followed the cursor");

    // A click on the bar in the grid puts its line at the top instead.
    to_start(&mut harness);
    left_click_at(&mut harness, cell(bar));
    let turned = page_top(&harness);
    assert!(
        turned < crept - 100.0,
        "the line is at the top, not at the bottom: {turned} vs {crept}"
    );
    // Another bar of that line, already in view: the view stays.
    left_click_at(&mut harness, cell(bar + 1));
    assert_eq!(page_top(&harness), turned);
    left_click_at(&mut harness, cell(bar));
    assert_eq!(page_top(&harness), turned);

    // Scrolled away, a click on the cursor's own bar turns the view there again.
    to_start(&mut harness);
    left_click_at(&mut harness, cell(bar));
    assert_eq!(page_top(&harness), turned);
}

/// A song with its cursor far down and the view scrolled back to the top, and where the
/// page's top is then.
fn scrolled_away_from_the_cursor() -> (Harness<'static, GuitarScoreApp>, f32) {
    let mut harness = app_with(Some(testdata("basic/staff.gp")));
    let start = harness.get_by_label("Score page").rect().top();
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for (field, text) in [
        (gscore_model::SongTextField::Title, "First"),
        (gscore_model::SongTextField::Subtitle, "Second"),
    ] {
        let text = text.to_owned();
        editor
            .execute_command(gscore_edit::Command::SetSongText { field, text })
            .unwrap();
    }
    let cursor = gscore_edit::Cursor {
        measure: gscore_model::MeasureIndex::new(20),
        ..editor.cursor()
    };
    editor.set_cursor(cursor);
    harness.run_steps(30);
    let page_top = harness.get_by_label("Score page").rect().top();
    assert!(page_top < start - 100.0, "the view followed the cursor");
    for _ in 0..10 {
        harness.key_press(egui::Key::PageUp);
        harness.run_steps(30);
    }
    let page_top = harness.get_by_label("Score page").rect().top();
    assert!(
        page_top >= start,
        "back at the start: {page_top} vs {start}"
    );
    (harness, page_top)
}

/// Clicking from one header text into the next saves the first, which is an edit: the view
/// went back to the cursor, away from the text being typed.
#[test]
fn typing_the_header_texts_leaves_the_view_where_it_is() {
    let (mut harness, top) = scrolled_away_from_the_cursor();
    harness.get_by_label("Edit title").click();
    harness.run_steps(5);
    harness.get_by_label("Score title").type_text("!");
    harness.run_steps(5);
    harness.get_by_label("Edit subtitle").click();
    harness.run_steps(30);
    let song = harness.state().document().unwrap().song();
    assert!(song.title().contains('!'), "the title was kept");
    harness.get_by_label("Score subtitle");
    assert_eq!(harness.get_by_label("Score page").rect().top(), top);
}

/// Edits made elsewhere (the mixer, a track's name) and their undo leave a view that was
/// scrolled away alone; a note typed at the cursor brings the view back to it.
#[test]
fn only_an_edit_at_the_cursor_brings_the_view_back_to_it() {
    let (mut harness, top) = scrolled_away_from_the_cursor();
    let page_top = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("Score page").rect().top()
    };
    let track = gscore_model::TrackIndex::new(0);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor
        .execute_command(gscore_edit::Command::RenameTrack {
            track,
            name: "Lead".to_owned(),
        })
        .unwrap();
    harness.run_steps(30);
    assert_eq!(page_top(&harness), top, "a track's new name");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run_steps(30);
    assert_eq!(page_top(&harness), top, "its undo");
    harness.key_press(egui::Key::Num5);
    harness.run_steps(30);
    assert!(page_top(&harness) < top - 100.0, "a note at the cursor");
}

/// Undoing and redoing an edit of the design mode leaves cursor and view alone, wherever the
/// cursor was when it was made; only a change that is out of sight is brought into view.
#[test]
fn the_view_stays_when_a_layout_edit_is_undone() {
    use gscore_edit::Command;
    let mut harness = app_with(Some(testdata("basic/staff.gp")));
    // Lines enough to scroll.
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let rules = gscore_edit::parse_line("set_line_rules for=track1 bars=3");
    editor.execute_command(rules.unwrap().unwrap()).unwrap();
    harness.run();
    let page_top = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("Score page").rect().top()
    };
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().cursor()
    };
    let first = cursor(&harness);
    harness.key_press(egui::Key::PageDown);
    harness.run_steps(30);
    // A bar in the middle of what is seen now.
    let song = harness.state().document().unwrap().song().clone();
    let bar = (0..song.measure_count())
        .rev()
        .map(gscore_model::MeasureIndex::new)
        .find(|&measure| {
            let at = gscore_model::BeatPosition {
                measure,
                ..first.position()
            };
            song.beat(at).is_some()
        })
        .expect("a bar");
    let at = gscore_model::BeatPosition {
        measure: bar,
        ..first.position()
    };
    let text = gscore_model::BeatMark {
        kind: gscore_model::MarkKind::Text,
        string: None,
    };
    let edits = [
        Command::SetBeatText {
            at,
            text: "here".to_owned(),
        },
        Command::MoveMark {
            at,
            mark: text,
            place: gscore_edit::MarkMove::To(gscore_model::MarkPlace {
                x: 100,
                y: -500,
                line: gscore_model::StaffLine::TabTop,
                staves: gscore_model::TrackStaves::NOTATION_AND_TAB,
                ends: gscore_model::MarkEnds::default(),
            }),
        },
        Command::SetBeatSpacing {
            at,
            offset: Some(50),
        },
        Command::SetMeasureScale {
            track: None,
            staff: at.staff,
            measure: bar,
            percent: Some(110),
        },
    ];
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for edit in edits {
        editor.execute_command(edit).unwrap();
    }
    // Clicked somewhere else since: the cursor stays there too.
    editor.set_cursor(gscore_edit::Cursor {
        measure: gscore_model::MeasureIndex::new(1),
        ..first
    });
    harness.run_steps(30);
    let there = cursor(&harness);
    // The changed bar is out of sight: undoing shows it, and from then on nothing moves.
    let away = page_top(&harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run_steps(30);
    let top = page_top(&harness);
    assert!(away - top > 100.0, "the bar is shown");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    harness.run_steps(30);
    for (key, name) in [(egui::Key::Z, "undo"), (egui::Key::Y, "redo")] {
        for step in 0..3 {
            harness.key_press_modifiers(egui::Modifiers::COMMAND, key);
            harness.run_steps(30);
            assert_eq!(cursor(&harness), there, "{name} {step}");
            assert!((page_top(&harness) - top).abs() < 1.0, "{name} {step}");
        }
    }
}

#[test]
fn page_down_and_page_up_scroll_the_score_by_a_view_and_leave_the_cursor() {
    let mut harness = app_with(Some(testdata("basic/staff.gp")));
    let page_top = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("Score page").rect().top()
    };
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().cursor()
    };
    let (start, at) = (page_top(&harness), cursor(&harness));
    let press = |harness: &mut Harness<'static, GuitarScoreApp>, key: egui::Key| {
        harness.key_press(key);
        // The scroll animates over a few frames.
        harness.run_steps(30);
    };
    press(&mut harness, egui::Key::PageDown);
    let down = page_top(&harness);
    assert!(
        start - down > 200.0,
        "the page moved up by most of a view: {start} to {down}"
    );
    assert_eq!(cursor(&harness), at, "the cursor stays");
    press(&mut harness, egui::Key::PageUp);
    assert!(
        (page_top(&harness) - start).abs() < 1.0,
        "back at the start: {}",
        page_top(&harness)
    );
    assert_eq!(cursor(&harness), at);
}

/// Bars copied in one open song paste in another: each song's editor had a clipboard of
/// its own, so a paste in the other tab found nothing.
#[test]
fn bars_copied_in_one_tab_paste_in_another() {
    let mut harness = app_with(Some(testdata("basic/multi_staff.gp")));
    let ctx = harness.ctx.clone();
    let first_bar = |harness: &Harness<'static, GuitarScoreApp>| {
        let at = gscore_model::BeatPosition {
            staff: gscore_model::StaffIndex::new(0),
            track: gscore_model::TrackIndex::new(0),
            measure: gscore_model::MeasureIndex::new(0),
            voice: gscore_model::VoiceIndex::new(0),
            beat: gscore_model::BeatIndex::new(0),
        };
        let song = harness.state().document().unwrap().song();
        song.beat(at).map_or_else(Vec::new, |beat| {
            beat.notes()
                .map(|note| (note.string().unwrap().get(), note.fret().unwrap().get()))
                .collect::<Vec<_>>()
        })
    };
    let select_first_bar = |harness: &mut Harness<'static, GuitarScoreApp>| {
        let cell = harness.get_by_label("Song grid").rect().left_top() + egui::vec2(12.0, 12.0);
        left_click_at(harness, cell);
        click_with(harness, cell, egui::Modifiers::SHIFT);
    };
    let source = first_bar(&harness);
    assert!(!source.is_empty(), "the first bar has notes");
    select_first_bar(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::C);
    harness.run();

    harness
        .state_mut()
        .open(testdata("basic/note_lengths.gp"), &ctx);
    settle(&mut harness);
    assert_eq!(harness.state().tab_count(), 2);
    assert_ne!(first_bar(&harness), source);
    select_first_bar(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::V);
    harness.run();
    assert_eq!(first_bar(&harness), source, "pasted in the other song");
}

#[test]
fn the_song_tab_keeps_its_window_size_with_long_notes() {
    let mut harness = app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness.state_mut().open_settings();
    harness.run();
    harness.get_by_label("Notes field").click();
    harness.run();
    let long: String = (1..=40)
        .map(|line| format!("Line {line} of the notes\n"))
        .collect();
    harness.get_by_label("Notes field").type_text(&long);
    harness.run();
    // Frame after frame (a pointer resting on the notes repaints), nothing moves: the
    // window does not grow, and the notes stay inside it.
    let notes = harness.get_by_label("Notes field").rect();
    harness.hover_at(notes.center());
    for _ in 0..20 {
        harness.step();
    }
    assert_eq!(harness.get_by_label("Notes field").rect(), notes);
    assert!(notes.bottom() < 700.0, "in the window: {notes:?}");
}

#[test]
fn song_loudness_is_off_by_default_and_the_setting_levels_the_song() {
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let dir = std::env::temp_dir().join(format!("gscore-loudness-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let font = dir.join("sine.sf2");
    std::fs::write(&font, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    harness.state_mut().playback_mut().use_soundfont(font);
    harness.state_mut().measure_song_loudness_in_tests();
    // Off by default: the song plays as it is, nothing changes its gain.
    assert!(!harness.state().settings().auto_loudness);
    for _ in 0..10 {
        harness.step();
    }
    assert_eq!(harness.state().song_loudness_gain(), 0.0);
    // Turned on, it is measured in the background; the gain then plays.
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Audio I/O").click();
    common::settle(&mut harness);
    // The last setting of the tab: scrolled to first.
    harness
        .get_by_label("Even out song loudness")
        .scroll_to_me();
    harness.run();
    harness.get_by_label("Even out song loudness").click();
    harness.run();
    assert!(harness.state().settings().auto_loudness);
    let started = Instant::now();
    while harness.state().song_loudness_gain() == 0.0 {
        assert!(
            started.elapsed() < Duration::from_secs(180),
            "the measurement timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    let gain = harness.state().song_loudness_gain();
    let (low, high) = gscore_audio::LOUDNESS_RANGE_DB;
    assert!((low..=high).contains(&gain), "{gain}");
    // The setting says what was measured, and turning it off plays the song as it is.
    harness.run();
    harness.get_by_label_contains("This song measures");
    harness.get_by_label("Even out song loudness").click();
    harness.run();
    assert!(!harness.state().settings().auto_loudness);
    assert_eq!(harness.state().song_loudness_gain(), 0.0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_bar_lengths_window_goes_to_wrong_bars_and_fixes_them_in_one_undo_step() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_app_with(Some(testdata("basic/ornaments.gp5")));
    let run = |harness: &mut Harness<'static, GuitarScoreApp>, line: &str| {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        let app = harness.state_mut();
        let editor = app.document_mut().unwrap().editor_mut();
        editor.execute_command(command).unwrap();
    };
    let wrong = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.wrong_bars().len()
    };
    let before = wrong(&harness);
    // One bar too short, and one that a rest inside makes too long.
    run(
        &mut harness,
        "insert_beat track=1 measure=1 beat=1 duration=1/4",
    );
    run(
        &mut harness,
        "set_duration track=1 measure=2 beat=1 duration=1/16",
    );
    assert_eq!(wrong(&harness), before + 2);
    harness.get_by_label("Tools").click();
    harness.run();
    harness.get_by_label("Fill bars with rests…").click();
    harness.run();
    let row = harness
        .get_all_by_role(egui::accesskit::Role::Button)
        .find(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            label.starts_with("Bar 2,")
        });
    row.unwrap().click();
    harness.run();
    let cursor = harness.state().document().unwrap().editor().cursor();
    assert_eq!(cursor.measure.get(), 1);
    harness.snapshot("bar_lengths_window");
    let fix = harness
        .get_all_by_role(egui::accesskit::Role::Button)
        .find(|node| {
            let label = node.accesskit_node().label().unwrap_or_default();
            label == "Fill 1 bar" || label.starts_with("Fix ")
        });
    fix.unwrap().click();
    harness.run();
    assert!(wrong(&harness) < before + 2);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor.undo().unwrap();
    harness.run();
    assert_eq!(wrong(&harness), before + 2, "one undo step");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Bars in").is_none());
}

/// Bar numbers, dynamics and "sl." are switched in the page layout, for this song.
#[test]
fn the_page_layout_says_what_the_score_shows() {
    let mut harness = app_with(Some(testdata("basic/ornaments.gp")));
    let setup = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().page_setup()
    };
    let before = setup(&harness);
    // The file has Guitar Pro's switch to hide dynamics on.
    assert!(!before.dynamics && before.slide_text);
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Page layout").click();
    harness.run();
    harness.get_by_label("Score").click();
    harness.run();
    for label in [
        "Each line",
        "Above staff",
        "Dynamics in the score",
        "“sl.” at legato slides",
        "Voice 1 above",
        "Voice 3 below",
        "Read other tunings and capos as standard",
    ] {
        harness.get_by_label(label).scroll_to_me();
        harness.run();
        harness.get_by_label(label).click();
        harness.run();
    }
    let wanted = gscore_model::PageSetup {
        bar_numbers: gscore_model::BarNumbers::EachLine,
        lyrics: gscore_model::LyricPlace::Above,
        dynamics: true,
        slide_text: false,
        standard_reading: true,
        tab_voices: [
            gscore_model::TabRhythm::Above,
            gscore_model::TabRhythm::Below,
            gscore_model::TabRhythm::Below,
            gscore_model::TabRhythm::Hidden,
        ],
        ..before
    };
    assert_eq!(setup(&harness), wanted);
}

#[test]
fn a_song_saved_as_a_template_starts_new_songs() {
    let folder = std::env::temp_dir().join(format!("gscore-templates-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut harness = wide_app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    harness
        .state_mut()
        .set_templates_folder(Some(folder.clone()));
    let tuning = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let track = song.track(gscore_model::TrackIndex::new(0)).unwrap();
        track.tuning().unwrap()
    };
    let before = tuning(&harness);
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Save as template…").click();
    harness.run();
    harness.get_by_label("Save template").click();
    harness.run();
    assert!(folder.join("Steel Guitar DADGAD.gp").is_file());

    // A new song from it: the tuning is there, the notes and the title are not.
    let ctx = harness.ctx.clone();
    harness.state_mut().new_song(&ctx);
    harness.run();
    harness.get_by_label("Steel Guitar DADGAD").click();
    harness.run();
    harness.get_by_label("Create").click();
    harness.run();
    assert_eq!(tuning(&harness), before);
    let song = harness.state().document().unwrap().song();
    assert_eq!((song.title(), song.measure_count()), ("New Song", 1));
    assert!(places_in(song).is_empty());

    // And deleted again.
    harness.state_mut().new_song(&ctx);
    harness.run();
    harness
        .get_by_label("Delete template Steel Guitar DADGAD")
        .click();
    harness.run();
    assert!(!folder.join("Steel Guitar DADGAD.gp").exists());
    let _ = std::fs::remove_dir_all(&folder);
}

/// Beside each line's tablature the design mode has a button for the stems.
#[test]
fn the_design_mode_sets_where_the_tab_has_its_stems() {
    use gscore_model::TabRhythm;
    let mut harness = wide_app_with(Some(testdata("basic/steel_guitar_dadgad.gp")));
    let stems = |harness: &Harness<'_, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.page_setup().tab_voices
    };
    let below = "Voice 1's stems on every tablature: below";
    harness.state_mut().view_mut().design_mode = true;
    harness.run();
    assert!(
        harness.query_all_by_label(below).next().is_none(),
        "standard notation has the stems"
    );
    // The tablature has them too, from the page settings.
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label("Settings… Ctrl+,").click();
    harness.run();
    harness.get_by_label("Page layout").click();
    harness.run();
    harness.get_by_label("Score").click();
    harness.run();
    let switch = "Tablature stems with standard notation";
    harness.get_by_label(switch).scroll_to_me();
    harness.run();
    harness.get_by_label(switch).click();
    harness.run();
    harness.get_by_label("Close Settings").click();
    harness.run();
    // One button, however many lines: it is the whole song's.
    harness.get_by_label(below).click();
    harness.run();
    harness.get_by_label("Stems above every tablature").click();
    harness.run();
    assert_eq!(stems(&harness)[0], TabRhythm::Above);
    let above = "Voice 1's stems on every tablature: above";
    assert!(harness.query_all_by_label(above).next().is_some());
}

/// The palette's first section: the modes of the whole score, one at a time, and the layouts.
#[test]
fn the_palette_starts_with_the_modes_of_the_score() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let modes = |harness: &Harness<'static, GuitarScoreApp>| {
        let editor = harness.state().document().unwrap().editor();
        (editor.step_entry(), harness.state().view().design_mode)
    };
    for (label, on) in [
        ("Step entry", (true, false)),
        ("Design mode", (false, true)),
        ("Step entry", (true, false)),
        ("Step entry", (false, false)),
    ] {
        harness.get_by_label(label).click();
        harness.run();
        assert_eq!(modes(&harness), on, "{label}");
    }
    let first = harness.get_by_label("Step entry").rect().bottom();
    let clef = harness.get_by_label_contains("Clef").rect().top();
    assert!(
        first < clef,
        "above the first section that enters something"
    );
}

/// The palette's tile for the layouts opens the layout of what the score shows.
#[test]
fn the_layouts_tile_opens_the_views_and_layouts() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    harness.get_by_label("Views and layouts").click();
    harness.run();
    harness.get_by_label("Whole song: bars per line");
}

#[test]
fn a_track_is_based_on_the_layout_of_all_tracks_and_is_reset() {
    use gscore_edit::Command;
    use gscore_model::{LineBars, LineRules, LineScope, SystemBreak};
    let mut harness = wide_app_with(Some(testdata("basic/multi_staff.gp")));
    let track = LineScope::Track(gscore_model::TrackIndex::new(0));
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
        harness.run();
    };
    let bars = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.arranged_sections(track).first().unwrap().bars
    };
    let three = LineRules {
        bars: Some(LineBars::Number(3)),
        ..LineRules::default()
    };
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let commands = [
        Command::SetLineRules {
            scope: LineScope::Song,
            rules: Some(three),
        },
        Command::SetSystemBreak {
            track: gscore_model::TrackIndex::new(0),
            measure: gscore_model::MeasureIndex::new(1),
            kind: SystemBreak::Page,
        },
    ];
    for command in commands {
        editor.execute_command(command).unwrap();
    }
    harness.state_mut().open_score_views();
    harness.run();
    harness.run();
    assert_eq!(bars(&harness), None);
    let base_on = |harness: &mut Harness<'static, GuitarScoreApp>, base: &str| {
        click(harness, "Layout based on");
        // The list of views has one of the name, too.
        let offered = harness.get_all_by_label(base).last();
        offered.unwrap().click_accesskit();
        harness.run();
        harness.run();
    };
    base_on(&mut harness, "All tracks");
    assert_eq!(bars(&harness), Some(3));
    // A rule of its own comes first; the reset takes it out and the track is still based on them.
    let own = LineRules {
        bars: Some(LineBars::Number(2)),
        ..LineRules::default()
    };
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let rules = Some(own);
    let own = Command::SetLineRules {
        scope: track,
        rules,
    };
    editor.execute_command(own).unwrap();
    harness.run();
    assert_eq!(bars(&harness), Some(2));
    click(&mut harness, "Reset the layout of 1. Clean Guitar");
    assert_eq!(bars(&harness), Some(3));
    base_on(&mut harness, "Automatic");
    assert_eq!(bars(&harness), None);
    let song = harness.state().document().unwrap().song().clone();
    assert_eq!(song.line_rules(track), None);
    // The page break is among what was changed by hand, and goes from there.
    let list = harness
        .get_all_by_label_contains("Changed by hand in")
        .next();
    list.unwrap().click();
    harness.run();
    harness.run();
    click(&mut harness, "Remove the page break before bar 2");
    assert!(
        harness
            .query_by_label_contains("Changed by hand in")
            .is_none()
    );
}

/// A file of Guitar Pro tells the bars of every line: the bell says so once, the window takes
/// them over in one step, and single lines are given back to the layout.
#[test]
fn the_lines_from_guitar_pro_are_taken_over_and_given_back() {
    use gscore_model::LineScope;
    let mut harness = wide_app_with(Some(testdata("basic/advanced_ornaments.gp")));
    let track = LineScope::Track(gscore_model::TrackIndex::new(0));
    let song = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().clone()
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
        harness.run();
    };
    // Quietly: the list does not open by itself.
    assert!(!harness.state().messages_open());
    click(&mut harness, "Notifications");
    harness.get_by_label_contains("has a line layout from Guitar Pro");
    click(&mut harness, "Show");
    let take = "Use the lines from Guitar Pro";
    click(&mut harness, take);
    let taken = song(&harness);
    assert!(taken.line_rules(track).is_some());
    let hands = |song: &gscore_model::Song| -> usize {
        let bars = (0..song.measure_count()).map(gscore_model::MeasureIndex::new);
        bars.map(|at| song.hand_lines(track, at).len()).sum()
    };
    // They are those shown now, so there is nothing left to take over.
    assert!(harness.query_by_label(take).is_none());
    // The lines with another number than most have a row of their own.
    let before = hands(&song(&harness));
    assert!(before > 0);
    let list = harness
        .get_all_by_label_contains("Changed by hand in")
        .next();
    list.unwrap().click();
    harness.run();
    harness
        .get_all_by_label_contains("Reset line 2 of")
        .next()
        .unwrap()
        .click();
    harness.run();
    assert_eq!(hands(&song(&harness)) + 1, before);
    // The file's lines are offered again; undoing both steps ends as it began.
    harness.run();
    harness.get_by_label(take);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for _ in 0..2 {
        let _ = editor.undo().unwrap();
    }
    assert_eq!(song(&harness).line_rules(track), None);
    assert_eq!(hands(&song(&harness)), 0);
}

/// Three bars on every line are what Guitar Pro gives any new song: nobody chose them, so there
/// is nothing to tell or to take over.
#[test]
fn untouched_lines_from_guitar_pro_are_not_offered() {
    let mut harness = wide_app_with(Some(testdata("basic/ornaments.gp")));
    harness.state_mut().open_score_views();
    harness.run();
    harness.run();
    let take = "Use the lines from Guitar Pro";
    assert!(harness.query_by_label(take).is_none());
    harness.get_by_label("Notifications").click();
    harness.run();
    let told = harness.query_by_label_contains("has a line layout");
    assert!(told.is_none());
}

/// In the design mode a line gets one bar more or fewer, and its layout back.
#[test]
fn design_mode_gives_a_line_one_bar_more_or_fewer() {
    use gscore_model::LineScope;
    let mut harness = wide_app_with(Some(testdata("basic/ornaments.gp")));
    let track = LineScope::Track(gscore_model::TrackIndex::new(0));
    harness.get_by_label("Design mode").scroll_to_me();
    harness.run();
    harness.get_by_label("Design mode").click();
    harness.run();
    harness.run();
    let hand = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.hand_lines(track, gscore_model::MeasureIndex::new(0))
    };
    let press = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_all_by_label(label).next().unwrap().click();
        harness.run();
        harness.run();
    };
    press(&mut harness, "One bar fewer on this line");
    let fewer = hand(&harness);
    assert_eq!(fewer.len(), 1);
    press(&mut harness, "One bar more on this line");
    let more = hand(&harness);
    assert_eq!(more[0], (0, fewer[0].1 + 1));
    press(&mut harness, "Reset the line's layout");
    assert!(hand(&harness).is_empty());
}

#[test]
fn the_layout_arranger_sets_the_lines_of_a_section_at_once() {
    use gscore_model::{LineBars, LineScope};
    let mut harness = wide_app_with(Some(testdata("basic/ornaments.gp")));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for line in [
        "set_section measure=1 title=Verse color=4080C0",
        "set_section measure=3 title=Solo color=4080C0",
        "set_section measure=11 title=Verse color=4080C0",
    ] {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        editor.execute_command(command).unwrap();
    }
    harness.run();
    let song = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().song().clone()
    };
    let before = song(&harness);
    harness.get_by_label("Score view").click();
    harness.run();
    harness.get_by_label("Views and layouts…").click();
    harness.run();
    let choose = |harness: &mut Harness<'static, GuitarScoreApp>, list: &str, entry: &str| {
        harness.get_by_label(list).click();
        harness.run();
        harness.get_by_label(entry).click_accesskit();
        harness.run();
        harness.run();
    };
    let bars = |song: &gscore_model::Song| -> Vec<Option<u8>> {
        song.arranged_sections(LineScope::Song)
            .iter()
            .map(|own| own.bars)
            .collect()
    };
    // It opens on the view shown; all tracks have the layout of the song.
    harness.get_by_label("All tracks").click();
    harness.run();
    choose(&mut harness, "Whole song: bars per line", "3");
    let rules = song(&harness).line_rules(LineScope::Song).unwrap();
    assert_eq!(rules.bars, Some(LineBars::Number(3)));
    // Only sections that differ have a row.
    assert!(harness.query_by_label("Verse (bar 1)").is_none());
    choose(&mut harness, "Add a section", "Verse (bar 1)");
    choose(&mut harness, "Verse (bar 1): bars per line", "2");
    assert_eq!(bars(&song(&harness)), [Some(2), Some(3), Some(3)]);
    harness
        .get_by_label("Use the layout of Verse (bar 1) for all")
        .click();
    harness.run();
    assert_eq!(bars(&song(&harness)), [Some(2), Some(3), Some(2)]);
    assert!(
        harness
            .query_by_label_contains("Show crowded bar")
            .is_none()
    );
    // Notes that touch: the number is kept and the row says so.
    choose(&mut harness, "Add a section", "Solo (bar 3)");
    choose(&mut harness, "Solo (bar 3): bars per line", "8");
    choose(&mut harness, "Solo (bar 3): even grid", "On");
    harness.run();
    // The crowded bars are listed below, and a click shows one.
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document.editor().cursor().measure.get()
    };
    let bars_listed = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .query_all_by_label_contains("Show crowded bar")
            .count()
    };
    // Only the bar with the slides, not its whole line.
    let listed = bars_listed(&harness);
    assert!(listed >= 1);
    let first = cursor(&harness);
    let row = harness.query_by_label("Show crowded bar 5");
    // The list chosen from last is still closing: not a click with the pointer.
    row.unwrap().click_accesskit();
    harness.run();
    harness.run();
    assert!(cursor(&harness) > first);
    // One click gives the section as many bars as fit; undone, the list is back.
    let make = harness
        .get_all_by_label_contains("Make Solo (bar 3) fit")
        .next();
    make.unwrap().click();
    harness.run();
    harness.run();
    assert_eq!(bars_listed(&harness), 0);
    assert!(matches!(bars(&song(&harness))[1], Some(1..=7)));
    assert_eq!(cursor(&harness), 2);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let _ = editor.undo().unwrap();
    harness.run();
    harness.run();
    assert_eq!(bars_listed(&harness), listed);
    assert_eq!(bars(&song(&harness))[1], Some(8));
    // The score has the keys while the window is open: the cursor moves, and undoing each step
    // ends as it began.
    let at = cursor(&harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowRight);
    harness.run();
    assert_eq!(cursor(&harness), at + 1);
    for _ in 0..5 {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        harness.run();
    }
    harness.get_by_label("Whole song: bars per line");
    let after = song(&harness);
    assert_eq!(after.line_rules(LineScope::Song), None);
    for at in [0, 2, 10].map(gscore_model::MeasureIndex::new) {
        assert_eq!(
            after.section_line_rules(LineScope::Song, at),
            before.section_line_rules(LineScope::Song, at)
        );
    }
}

#[test]
fn one_view_has_lines_of_its_own_and_a_section_is_shown_with_a_click() {
    use gscore_model::{LineScope, TrackIndex};
    let mut harness = wide_app_with(Some(testdata("basic/multi_staff.gp")));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for line in [
        "set_section measure=1 title=Verse color=4080C0",
        "set_section measure=6 title=Solo color=4080C0",
        "set_line_rules bars=4",
    ] {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        editor.execute_command(command).unwrap();
    }
    harness.run();
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
        harness.run();
    };
    let song = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().clone()
    };
    click(&mut harness, "Score view");
    click(&mut harness, "Views and layouts…");
    // A track alone: the score shows it, and it can differ in one section.
    let list = harness.get_all_by_label_contains("5. ").next().unwrap();
    list.click();
    harness.run();
    let track = harness.state().document().unwrap().editor().cursor().track;
    assert_eq!(track, TrackIndex::new(4));
    // Nothing comes from all tracks: it starts as automatic.
    assert_eq!(song(&harness).line_rules(LineScope::Track(track)), None);
    click(&mut harness, "Add a section");
    click(&mut harness, "Solo (bar 6)");
    click(&mut harness, "Solo (bar 6): bars per line");
    harness.get_by_label("2").click_accesskit();
    harness.run();
    let after = song(&harness);
    let bars = |scope| -> Vec<Option<u8>> {
        let sections = after.arranged_sections(scope);
        sections.iter().map(|own| own.bars).collect()
    };
    // The song has a section of its own between the two.
    assert_eq!(bars(LineScope::Track(track)), [None, None, Some(2)]);
    assert_eq!(bars(LineScope::Song), [Some(4); 3]);
    // Adding it showed it in the score, as its name does.
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let cursor = harness.state().document().unwrap().editor().cursor();
        (cursor.track, cursor.measure.get())
    };
    assert_eq!(cursor(&harness), (track, 5));
    // Without the section it is automatic again.
    click(&mut harness, "Remove the layout of Solo (bar 6)");
    let own = |harness: &Harness<'static, GuitarScoreApp>| {
        song(harness).line_rules(LineScope::Track(track))
    };
    assert_eq!(own(&harness), None);
    // The window is made higher at its upper edge, and its lower one stays.
    let top = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        let found = harness.get_all_by_label(label);
        found.map(|own| own.rect().top()).fold(0.0, f32::max)
    };
    let (first, corner) = (
        top(&harness, "All tracks"),
        top(&harness, "Resize window bottom-right corner"),
    );
    let screen = harness.ctx.content_rect();
    let edge = egui::pos2(screen.center().x, screen.bottom() - 430.0);
    harness.drag_at(edge);
    harness.run();
    for step in 1..=5 {
        harness.hover_at(edge - egui::vec2(0.0, 20.0 * step as f32));
        harness.run();
    }
    harness.drop_at(edge - egui::vec2(0.0, 100.0));
    harness.run();
    harness.run();
    assert!((top(&harness, "All tracks") - first + 100.0).abs() < 4.0);
    let low = top(&harness, "Resize window bottom-right corner");
    assert!((low - corner).abs() < 4.0);
}

/// A copy of a view goes along with the layout of the view it copies, and keeps it when that one
/// is deleted.
#[test]
fn a_duplicated_view_is_based_on_its_original() {
    use gscore_model::{LineBase, LineScope, MeasureIndex};
    let mut harness = wide_app_with(Some(testdata("basic/multi_staff.gp")));
    let run = |harness: &mut Harness<'static, GuitarScoreApp>, line: &str| {
        let command = gscore_edit::parse_line(line).unwrap().unwrap();
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor.execute_command(command).unwrap();
        harness.run();
    };
    run(
        &mut harness,
        "set_score_view view=1 name=Band tracks=1:both,2:tab",
    );
    run(&mut harness, "set_line_rules for=view1 bars=3");
    run(
        &mut harness,
        "set_line_bars for=view1 measure=1 line=1 bars=2",
    );
    harness.state_mut().open_score_views();
    harness.run();
    harness.run();
    harness.get_by_label("Duplicate Band").click_accesskit();
    harness.run();
    harness.run();
    let song = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().song().clone()
    };
    let (one, two) = (LineScope::View(0), LineScope::View(1));
    let copied = song(&harness);
    assert_eq!(copied.line_base(two), LineBase::View(0));
    assert_eq!(copied.arranged_sections(two), copied.arranged_sections(one));
    assert_eq!(copied.hand_lines(two, MeasureIndex::new(0)), [(0, 2)]);
    run(&mut harness, "set_line_rules for=view1 bars=4");
    assert_eq!(song(&harness).arranged_sections(two)[0].bars, Some(4));
    harness.get_by_label("Delete Band").click_accesskit();
    harness.run();
    harness.run();
    let left = song(&harness);
    assert_eq!(left.arranged_sections(one)[0].bars, Some(4));
    assert_eq!(left.line_base(one), LineBase::Song);
}

/// A right-click on a section's name leads to its row in the views and layouts, and the
/// score's menu offers the selected bars as an image only while some are selected.
#[test]
fn a_sections_name_leads_to_its_layout() {
    let mut harness = wide_app_with(Some(testdata("basic/note_lengths.gp")));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let section = "set_section measure=2 title=Verse color=4080C0";
    editor
        .execute_command(gscore_edit::parse_line(section).unwrap().unwrap())
        .unwrap();
    settle(&mut harness);
    let menu = |harness: &mut Harness<'static, GuitarScoreApp>| {
        let page = harness.get_by_label("Score page").rect();
        let at = page.left_top() + egui::vec2(300.0, 300.0);
        harness.hover_at(at);
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        settle(harness);
        harness.get_by_label_contains("Paste Ctrl+V");
        let offered = harness
            .query_by_label("Save selected bars as image…")
            .is_some();
        harness.key_press(egui::Key::Escape);
        settle(harness);
        offered
    };
    assert!(!menu(&mut harness));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor.set_selection(Some(gscore_edit::Selection::Measures {
        anchor: gscore_model::MeasureIndex::new(0),
        focus: gscore_model::MeasureIndex::new(8),
        track: None,
    }));
    settle(&mut harness);
    assert!(menu(&mut harness));
    harness
        .get_by_label("Edit the section of bar 2")
        .click_secondary();
    settle(&mut harness);
    harness.get_by_label("Layout of this section…").click();
    settle(&mut harness);
    harness.get_by_label("Verse (bar 2)");
}

/// The note spacing is a slider in the page layout settings: the score follows it in every song,
/// track and score view, and the song itself stays as it is.
#[test]
fn the_note_spacing_is_a_slider_in_the_page_layout_settings() {
    use gscore_app::ScoreView;
    let _gpu = common::lock_gpu();
    let mut harness = wide_app_with(Some(testdata("basic/advanced_ornaments.gp")));
    // The bars of the first line and where its first one ends.
    let line = |harness: &Harness<'static, GuitarScoreApp>| {
        let layout = harness.state().document().unwrap().shown_layout().unwrap();
        let places = &layout.places.measures;
        let on_first = places.iter().filter(|place| place.system == 0).count();
        (on_first, places.first().unwrap().right)
    };
    let views = [
        ScoreView::PageVertical,
        ScoreView::ScreenVertical,
        ScoreView::ScreenHorizontal,
    ];
    let shown = |harness: &mut Harness<'static, GuitarScoreApp>| {
        views.map(|view| {
            harness.state_mut().view_mut().score_view = view;
            harness.run();
            harness.run();
            line(harness)
        })
    };
    assert_eq!(harness.state().settings().note_spacing, "normal");
    let usual = shown(&mut harness);
    let undo = |harness: &Harness<'static, GuitarScoreApp>| {
        let document = harness.state().document().unwrap();
        document.editor().undo_depth()
    };
    let before = undo(&harness);
    harness.state_mut().open_settings();
    harness.run();
    harness.get_by_label("Page layout").click();
    harness.run();
    harness.get_by_label("Spacing and font").click();
    harness.run();
    harness.get_by_label("Note spacing slider").scroll_to_me();
    harness.run();
    harness.run();
    let choose = |harness: &mut Harness<'static, GuitarScoreApp>, part: f32| {
        let slider = harness.get_by_label("Note spacing slider").rect();
        let at = slider.lerp_inside(egui::vec2(part, 0.5));
        harness.hover_at(at);
        harness.run();
        harness.drag_at(at);
        harness.run();
        harness.drop_at(at);
        harness.run();
    };
    choose(&mut harness, 0.98);
    assert_eq!(harness.state().settings().note_spacing, "very-wide");
    harness.get_by_label("Very wide");
    harness.snapshot("settings_note_spacing");
    let wide = shown(&mut harness);
    choose(&mut harness, 0.02);
    assert_eq!(harness.state().settings().note_spacing, "extremely-dense");
    let dense = shown(&mut harness);
    for (view, (usual, (dense, wide))) in
        views.iter().zip(usual.iter().zip(dense.iter().zip(&wide)))
    {
        assert!(
            wide.0 < dense.0 || wide.1 > dense.1,
            "{view:?}: {dense:?} {usual:?} {wide:?}"
        );
    }
    assert_eq!(undo(&harness), before, "nothing in the song changed");
    harness.get_by_label("Close Settings").click();
    harness.run();
    assert_eq!(harness.state().settings().note_spacing, "extremely-dense");
}

/// Half a bar needs an even number of beats where the song would start: else it is greyed
/// out, unless the count-in is always in 4/4.
#[test]
fn half_a_bar_is_counted_in_where_the_bar_has_a_half() {
    use gscore_play::CountInLength::{Bars, Half};
    let _gpu = common::lock_gpu();
    let mut harness = app_with(Some(testdata("basic/note_lengths.gp")));
    let signature = |harness: &mut Harness<'static, GuitarScoreApp>, over: u8| {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        let measure = editor.cursor().measure;
        let command = gscore_edit::Command::SetTimeSignature {
            measure,
            numerator: over,
            denominator: 4,
        };
        let _ = editor.execute_command_merged(command, false).unwrap();
        settle(harness);
    };
    let kind =
        |harness: &Harness<'static, GuitarScoreApp>| harness.state().playback().count_in_kind();
    harness.get_by_label("Count-in options").click();
    settle(&mut harness);
    signature(&mut harness, 3);
    harness.get_by_label("1/2 bar").click();
    settle(&mut harness);
    assert_eq!(kind(&harness).length, Bars(1), "greyed out in 3/4");
    harness.get_by_label("1/2 bar").hover();
    settle(&mut harness);
    harness.snapshot("count_in_menu");
    harness.get_by_label("Always in 4/4").click();
    settle(&mut harness);
    assert!(kind(&harness).four_four);
    harness.get_by_label("1/2 bar").click();
    settle(&mut harness);
    assert_eq!(kind(&harness).length, Half);
    harness.get_by_label("Always in 4/4").click();
    signature(&mut harness, 2);
    harness.get_by_label("2 bars").click();
    settle(&mut harness);
    harness.get_by_label("1/2 bar").click();
    settle(&mut harness);
    assert_eq!(
        (kind(&harness).length, kind(&harness).four_four),
        (Half, false)
    );
    // Kept for the next start.
    let settings = harness.state().settings();
    let harness = app_with_settings(settings);
    assert_eq!(kind(&harness).length, Half);
}
