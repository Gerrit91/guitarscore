//! The song grid's scroll bars: a song wider than the grid shows its horizontal scroll bar
//! at the bottom of the panel, whatever the number of tracks, without the pointer having to
//! be over the grid first, and the bar scrolls the measures.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::GuitarScoreApp;
use gscore_edit::Command;
use gscore_model::{MeasureIndex, TrackIndex};

mod common;

const WINDOW: egui::Vec2 = egui::vec2(1000.0, 700.0);

/// `note_lengths.gp` grown to `tracks` tracks and 60 measures: far wider than the grid,
/// and (beyond eight tracks) taller than the panel opens.
fn wide_song(tracks: usize) -> Harness<'static, GuitarScoreApp> {
    wide_song_at(tracks, None)
}

/// [`wide_song`] with a chosen frame length; a double click must land inside egui's window,
/// so a test that clicks twice wants short frames.
fn wide_song_at(tracks: usize, step_dt: Option<f32>) -> Harness<'static, GuitarScoreApp> {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let builder = Harness::builder().with_size(WINDOW).with_max_steps(64);
    let builder = match step_dt {
        Some(dt) => builder.with_step_dt(dt),
        None => builder,
    };
    let mut harness = builder.build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    harness.step();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        for _ in 1..tracks {
            editor
                .execute_command(Command::DuplicateTrack {
                    track: TrackIndex::new(0),
                })
                .unwrap();
        }
        while editor.song().measure_count() < 60 {
            editor
                .execute_command(Command::InsertMeasure {
                    measure: MeasureIndex::new(0),
                })
                .unwrap();
        }
    }
    harness.run();
    harness
}

fn song_grid(harness: &Harness<'static, GuitarScoreApp>) -> egui::Rect {
    harness.get_by_label("Song grid").rect()
}

#[test]
fn every_track_row_has_the_sound_chain_stomp_box_before_mute_and_solo() {
    let harness = wide_song(2);
    let names: Vec<String> = {
        let song = harness.state().document().unwrap().song();
        song.tracks().map(|track| track.name().to_owned()).collect()
    };
    for (index, name) in names.iter().enumerate() {
        let row = harness
            .query_by_label(&format!("Track {}: {name}", index.saturating_add(1)))
            .unwrap_or_else(|| panic!("no row for {name}"))
            .rect();
        let stomp = harness
            .query_by_label(&format!("Sound chain for {name}"))
            .unwrap_or_else(|| panic!("no stomp box for {name}"))
            .rect();
        assert!(
            stomp.width() >= 14.0 && stomp.height() >= 14.0,
            "the stomp box of {name} is too small to tap"
        );
        assert!(
            row.contains_rect(stomp),
            "the stomp box of {name} is outside its row"
        );
    }
}

/// The song grid's horizontal scroll bar: a wide scroll bar below the grid's top, across
/// its columns.
fn horizontal_bar(harness: &Harness<'static, GuitarScoreApp>) -> egui::Rect {
    let grid = song_grid(harness);
    harness
        .query_all_by_role(Role::ScrollBar)
        .map(|node| node.rect())
        .find(|bar| {
            bar.width() > bar.height() && bar.top() > grid.top() && bar.left() >= grid.left() - 1.0
        })
        .expect("the song grid has a horizontal scroll bar")
}

fn park_pointer(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.hover_at(egui::pos2(500.0, 100.0));
    harness.run();
}

fn bar_is_on_screen_and_scrolls(tracks: usize) {
    let mut harness = wide_song(tracks);
    park_pointer(&mut harness);
    let bar = horizontal_bar(&harness);
    assert!(
        bar.bottom() <= WINDOW.y && bar.top() >= 0.0,
        "with {tracks} tracks the bar is at {bar:?}, outside the {WINDOW:?} window"
    );
    // Dragging the bar's handle (at the left, the grid being at its start) to the right
    // scrolls the measures left.
    let before = song_grid(&harness).left();
    let from = egui::pos2(bar.left() + 8.0, bar.center().y);
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + egui::vec2(200.0, 0.0));
    harness.step();
    harness.drop_at(from + egui::vec2(200.0, 0.0));
    harness.run();
    let after = song_grid(&harness).left();
    assert!(
        after < before - 100.0,
        "with {tracks} tracks dragging the bar moved the grid from {before} to {after}"
    );
}

#[test]
fn the_horizontal_bar_scrolls_a_song_with_few_tracks() {
    bar_is_on_screen_and_scrolls(2);
}

/// More tracks than the panel shows: the bar stays at the panel's bottom instead of below
/// the last track, out of sight until the tracks are scrolled down.
#[test]
fn the_horizontal_bar_stays_in_sight_with_many_tracks() {
    bar_is_on_screen_and_scrolls(14);
}

/// The bar is drawn while the pointer is elsewhere: its handle (at the left) looks different
/// from the bar's empty end (at the right).
#[test]
fn the_horizontal_bar_shows_without_hovering() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song(2);
    park_pointer(&mut harness);
    let bar = horizontal_bar(&harness);
    let image = harness.render().expect("rendered");
    let ppp = harness.ctx.pixels_per_point();
    let pixel = |x: f32| {
        let px = (x * ppp) as u32;
        let py = (bar.center().y * ppp) as u32;
        *image.get_pixel(px, py)
    };
    let handle = pixel(bar.left() + 4.0);
    let end = pixel(bar.right() - 4.0);
    assert_ne!(
        handle, end,
        "the bar's handle and its empty end look the same: the bar is not drawn"
    );
}

fn wheel(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2, down: f32) {
    harness.hover_at(at);
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -down),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
}

/// How far the last track's row in the track column is from its row in the matrix.
fn last_row_offset(harness: &Harness<'static, GuitarScoreApp>, tracks: usize) -> f32 {
    let row = harness
        .query_by_label_contains(&format!("Track {tracks}: "))
        .expect("the last track's row")
        .rect();
    let in_matrix = song_grid(harness).top() + (tracks - 1) as f32 * 24.0;
    row.top() - in_matrix
}

/// The track column has no scroll bar of its own: it scrolls with the matrix, from a
/// wheel over either, and its rows stay beside theirs in the matrix, down to the last.
#[test]
fn the_track_column_scrolls_with_the_matrix() {
    let tracks = 14;
    let mut harness = wide_song(tracks);
    park_pointer(&mut harness);
    let top = song_grid(&harness).top();
    assert!(last_row_offset(&harness, tracks).abs() < 0.5);
    let column = harness
        .query_by_label_contains("Track 1: ")
        .unwrap()
        .rect()
        .center();
    for at in [
        song_grid(&harness).left_top() + egui::vec2(40.0, 40.0),
        column,
    ] {
        wheel(&mut harness, at, 1000.0);
        assert!(song_grid(&harness).top() < top - 100.0, "scrolled down");
        let offset = last_row_offset(&harness, tracks);
        assert!(
            offset.abs() < 0.5,
            "the rows are {offset} px off the matrix"
        );
        // Scrolled to the end, the last row is above the horizontal bar.
        let row = harness
            .query_by_label_contains(&format!("Track {tracks}: "))
            .unwrap()
            .rect();
        assert!(row.bottom() <= horizontal_bar(&harness).top() - 24.0 + 0.5);
        wheel(&mut harness, at, -1000.0);
        assert!(
            (song_grid(&harness).top() - top).abs() < 0.5,
            "back at the top"
        );
    }
}

/// The ruler ends with the matrix, before its vertical scroll bar, not above the bar.
#[test]
fn the_ruler_ends_at_the_vertical_bar() {
    let mut harness = wide_song(14);
    park_pointer(&mut harness);
    let grid = song_grid(&harness);
    let vertical = harness
        .query_all_by_role(Role::ScrollBar)
        .map(|node| node.rect())
        .find(|bar| {
            bar.height() > bar.width() && bar.left() > grid.left() && bar.top() >= grid.top()
        })
        .expect("the song grid has a vertical scroll bar");
    // The matrix ends 4 px (the solid bar's inner margin) before its bar; so does the ruler.
    let ruler = harness.get_by_label("Measure ruler").rect();
    assert!(
        ruler.right() <= vertical.left() && ruler.right() >= vertical.left() - 4.5,
        "the ruler ends at {}, the bar starts at {}",
        ruler.right(),
        vertical.left()
    );
}

/// A section lasts until the next one starts, so with the grid scrolled right it may begin
/// left of the view: the measures of it that are on screen still show its line in the
/// ruler, and its title begins at the view's edge instead of being missing.
#[test]
fn a_section_scrolled_off_the_left_edge_still_marks_the_ruler() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song(1);
    // Magenta: nothing else in the grid is (the theme's backgrounds are dark grey, the
    // selection yellowish and the playing measure amber).
    let section_color = gscore_model::TrackColor::new(0x00FF_00FF);
    {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor
            .execute_command(Command::SetSection {
                measure: MeasureIndex::new(10),
                title: "Verse".to_owned(),
                color: section_color,
            })
            .unwrap();
    }
    harness.run();
    let start = song_grid(&harness).left();
    let bar = horizontal_bar(&harness);
    let from = egui::pos2(bar.left() + 8.0, bar.center().y);
    let to = egui::pos2(bar.right() - 4.0, bar.center().y);
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    for step in 1..=8 {
        harness.hover_at(from + (to - from) * (step as f32 / 8.0));
        harness.step();
    }
    harness.drop_at(to);
    harness.run();
    let grid = song_grid(&harness);
    // The first measure in view is well past the section's start.
    let first = (start - grid.left()) / 24.0;
    assert!(
        first > 12.0,
        "the grid shows measure {first}, not one past the section's start"
    );
    // The ruler begins where the matrix's visible part does (it follows its scroll).
    let view = harness.get_by_label("Measure ruler").rect();
    let left = view.left().max(grid.left());

    park_pointer(&mut harness);
    let image = harness.render().expect("rendered");
    let ppp = harness.ctx.pixels_per_point();
    let pixel = |at: egui::Pos2| *image.get_pixel((at.x * ppp) as u32, (at.y * ppp) as u32);
    let sectionish = |pixel: image::Rgba<u8>| {
        i32::from(pixel.0[0]) > 120 && i32::from(pixel.0[2]) > 120 && i32::from(pixel.0[1]) < 120
    };
    // The sections sit in the ruler under the measure numbers; the line runs along its
    // bottom.
    let band_top = view.top() + 12.0;
    for x in [60.0, 250.0, 450.0] {
        let at = egui::pos2(left + x, view.bottom() - 2.0);
        assert!(
            sectionish(pixel(at)),
            "no section line at {at:?} ({:?})",
            pixel(at)
        );
    }
    // The title is drawn at the view's left edge, in the band's middle.
    let title = (2..80)
        .flat_map(|dx| (1..15).map(move |dy| egui::pos2(left + dx as f32, band_top + dy as f32)))
        .filter(|&at| sectionish(pixel(at)))
        .count();
    assert!(
        title >= 10,
        "the section's title is missing ({title} pixels)"
    );
}

/// The cursor's bar has its border also on a track's colored square (a bar with notes),
/// and on a bar that starts at a strong bar line (every fourth): the squares and the lines
/// are drawn before it.
#[test]
fn the_cursor_bar_border_shows_on_a_bar_with_notes() {
    let _gpu = common::lock_gpu();
    // The song as it is: every bar of its one track has notes.
    let mut harness = wide_song(1);
    {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        while editor.song().measure_count() > 9 {
            editor
                .execute_command(Command::DeleteMeasure {
                    measure: MeasureIndex::new(0),
                })
                .unwrap();
        }
    }
    harness.run();
    let grid = song_grid(&harness);
    let image_of = |harness: &mut Harness<'static, GuitarScoreApp>| {
        park_pointer(harness);
        harness.render().expect("rendered")
    };
    let ppp = harness.ctx.pixels_per_point();
    for bar in [1, 4] {
        // 24 px square cells, the track's row at the top.
        let cell = egui::Rect::from_min_size(
            grid.left_top() + egui::vec2(24.0 * bar as f32, 0.0),
            egui::vec2(24.0, 24.0),
        );
        harness.hover_at(cell.center());
        harness.drag_at(cell.center());
        harness.drop_at(cell.center());
        harness.run();
        let cursor = harness.state().document().unwrap().editor().cursor();
        assert_eq!(cursor.measure, MeasureIndex::new(bar));
        let image = image_of(&mut harness);
        let pixel = |at: egui::Pos2| *image.get_pixel((at.x * ppp) as u32, (at.y * ppp) as u32);
        let inside = pixel(cell.center());
        for (edge, at) in [
            ("left", egui::pos2(cell.left() + 0.75, cell.center().y)),
            ("right", egui::pos2(cell.right() - 0.75, cell.center().y)),
            ("top", egui::pos2(cell.center().x, cell.top() + 0.75)),
            ("bottom", egui::pos2(cell.center().x, cell.bottom() - 0.75)),
        ] {
            assert_ne!(pixel(at), inside, "no border at the {edge} of bar {bar}");
        }
    }
}

/// Inside a grid selection the cursor's bar (its first) has no border of its own: only the
/// selection's outline marks the bars.
#[test]
fn a_grid_selection_hides_the_cursor_bar_border() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song(1);
    let grid = song_grid(&harness);
    let cell = |measure: usize| {
        egui::Rect::from_min_size(
            grid.left_top() + egui::vec2(24.0 * measure as f32, 0.0),
            egui::vec2(24.0, 24.0),
        )
    };
    harness.hover_at(cell(1).center());
    harness.drag_at(cell(1).center());
    harness.run();
    harness.hover_at(cell(3).center());
    harness.run();
    harness.drop_at(cell(3).center());
    harness.run();
    let selection = harness.state().selection().unwrap();
    assert_eq!((selection.start(), selection.end()), (1, 3));
    park_pointer(&mut harness);
    let image = harness.render().expect("rendered");
    let ppp = harness.ctx.pixels_per_point();
    let pixel = |at: egui::Pos2| *image.get_pixel((at.x * ppp) as u32, (at.y * ppp) as u32);
    // The first bar's right edge, inside the selection: like its middle.
    let first = cell(1);
    assert_eq!(
        pixel(egui::pos2(first.right() - 0.75, first.center().y)),
        pixel(first.center()),
        "the first selected bar has a border of its own"
    );
}

/// Presses and releases the primary button `times` times at `at`; twice is a double click
/// inside egui's window (the caller uses short frames).
fn click_at(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2, times: usize) {
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    for _ in 0..times {
        for pressed in [true, false] {
            harness.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.step();
        }
    }
    harness.run_steps(3);
}

/// The grid's track rows show each track's volume as a fader; a double click on its handle
/// puts it back at 0 dB, as the master row's does.
#[test]
fn double_clicking_a_tracks_volume_handle_resets_it_to_0_db() {
    // Short frames: the two clicks must land within egui's double-click window.
    let mut harness = wide_song_at(2, Some(1.0 / 120.0));
    park_pointer(&mut harness);
    let volume = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track_sound(TrackIndex::new(0))
            .map_or(0, |sound| sound.volume)
    };
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetTrackVolume {
            track: TrackIndex::new(0),
            volume: 64,
        })
        .unwrap();
    harness.run();
    assert_eq!(volume(&harness), 64);

    let rect = harness
        .query_all_by_label("Volume")
        .next()
        .expect("the first track's volume fader")
        .rect();
    let handle = egui::pos2(rect.left() + rect.width() * 64.0 / 127.0, rect.center().y);
    click_at(&mut harness, handle, 2);
    assert_eq!(
        volume(&harness),
        127,
        "a double click on the handle leaves the fader at 0 dB"
    );
    // One undo step for the double click, back to where it started.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::Undo)
        .unwrap();
    harness.run_steps(3);
    assert_eq!(volume(&harness), 64, "one undo step for the double click");
    // A single click moves the fader to where it lands and does not reset it.
    click_at(
        &mut harness,
        egui::pos2(rect.left() + 10.0, rect.center().y),
        1,
    );
    let moved = volume(&harness);
    assert!(
        moved < 127,
        "a single click must set the fader where it lands, not reset it (got {moved})"
    );
}

/// The master row's fader, below the tracks, resets on a double click too.
#[test]
fn double_clicking_the_master_volume_handle_resets_it_to_0_db() {
    // Short frames: the two clicks must land within egui's double-click window.
    let mut harness = wide_song_at(2, Some(1.0 / 120.0));
    park_pointer(&mut harness);
    let volume = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .master_mix()
            .volume
    };
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetMasterVolume { volume: 64 })
        .unwrap();
    harness.run();
    assert_eq!(volume(&harness), 64);

    let rect = harness.get_by_label("Master volume").rect();
    click_at(
        &mut harness,
        egui::pos2(rect.left() + rect.width() * 64.0 / 127.0, rect.center().y),
        2,
    );
    assert_eq!(
        volume(&harness),
        gscore_model::MASTER_UNITY,
        "a double click on the handle leaves the master fader at 0 dB"
    );
    // One undo step for the double click, back to where it started.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::Undo)
        .unwrap();
    harness.run_steps(3);
    assert_eq!(volume(&harness), 64, "one undo step for the double click");
}
