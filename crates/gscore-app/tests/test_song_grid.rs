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

/// A track's stomp box is on while its Sound chain window is open, which says whose window it
/// is; another track's takes the window over, and a second click closes it.
#[test]
fn the_stomp_box_shows_whose_sound_chain_is_open_and_closes_it() {
    use egui::accesskit::Toggled;
    use egui_kittest::kittest::NodeT;
    let mut harness = wide_song(2);
    let labels: Vec<String> = {
        let song = harness.state().document().unwrap().song();
        song.tracks()
            .map(|track| format!("Sound chain for {}", track.name()))
            .collect()
    };
    let on = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<bool> {
        let toggled = |label: &String| {
            let node = harness.get_by_label(label);
            node.accesskit_node().toggled() == Some(Toggled::True)
        };
        labels.iter().map(toggled).collect()
    };
    let panel = |harness: &Harness<'static, GuitarScoreApp>| {
        let node = harness.get_by_label("Sound chain");
        node.accesskit_node().toggled() == Some(Toggled::True)
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click_accesskit();
        harness.run();
        harness.run();
    };
    assert_eq!(on(&harness), [false, false]);
    click(&mut harness, &labels[0]);
    assert_eq!(on(&harness), [true, false]);
    assert!(panel(&harness), "the track panel shows the first track");
    click(&mut harness, &labels[1]);
    assert_eq!(on(&harness), [false, true]);
    assert!(!panel(&harness), "the window is another track's now");
    click(&mut harness, &labels[1]);
    assert_eq!(on(&harness), [false, false]);
    // The track panel's button does the same.
    click(&mut harness, "Sound chain");
    assert_eq!(on(&harness), [true, false]);
    click(&mut harness, "Sound chain");
    assert_eq!(on(&harness), [false, false]);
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

fn volume_points(harness: &Harness<'static, GuitarScoreApp>) -> Vec<(usize, f32, u8, bool)> {
    let song = harness.state().document().unwrap().song();
    (0..song.measure_count())
        .flat_map(|bar| {
            song.mix_points(TrackIndex::new(1), MeasureIndex::new(bar))
                .into_iter()
                .map(move |point| (bar, point.position, point.value, point.gradual))
        })
        .collect()
}

/// The lane below a track's row: the rows below make room, a click goes to the bar, the
/// menu adds a point on a beat, a drag moves it as one undo step and puts it beside another
/// one, a double click opens its values, and its menu makes it gradual and deletes it.
#[test]
fn volume_changes_are_set_in_the_lane_below_a_track() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(3, Some(1.0 / 60.0));
    let name = |track: usize| format!("Track {}: ", track + 1);
    let top = |harness: &Harness<'static, GuitarScoreApp>, track: usize| {
        harness.get_by_label_contains(&name(track)).rect().top()
    };
    let gap = top(&harness, 2) - top(&harness, 1);
    let menu = |harness: &mut Harness<'static, GuitarScoreApp>, entry: &str| {
        // On the name: the row's buttons and slider take their own clicks.
        let row = harness.get_by_label_contains(&name(1)).rect();
        let at = row.left_center() + egui::vec2(60.0, 0.0);
        harness.hover_at(at);
        harness.run();
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Secondary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run();
        }
        harness.get_by_label(entry).click();
        harness.run();
    };
    menu(&mut harness, "Add volume automation");
    assert_eq!(top(&harness, 2) - top(&harness, 1), gap + 96.0);

    let lane = harness.get_by_label_contains("Volume automation of").rect();
    let column = 24.0;
    // Bar 4, a little off its third beat; a third of the way up.
    let at = |bar: f32, height: f32| {
        egui::pos2(
            lane.left() + bar * column,
            lane.bottom() - 6.0 - height * (lane.height() - 12.0),
        )
    };
    click_at(&mut harness, at(5.2, 0.3), 1);
    harness.run();
    assert!(volume_points(&harness).is_empty(), "a click adds nothing");
    let now = harness.state().document().unwrap().editor().cursor();
    assert_eq!((now.track.get(), now.measure.get()), (1, 5));
    let cursor = now;
    right_click(&mut harness, at(3.54, 0.3), "Add a point here");
    let set = volume_points(&harness);
    assert_eq!(set.len(), 1);
    assert_eq!((set[0].0, set[0].1, set[0].3), (3, 0.5, false));
    assert!(set[0].2.abs_diff(38) <= 2, "{set:?}");

    harness.drag_at(at(3.5, 0.3));
    harness.run();
    harness.hover_at(at(5.0, 0.6));
    harness.run();
    harness.hover_at(at(8.0, 0.8));
    harness.run();
    harness.drop_at(at(8.0, 0.8));
    harness.run();
    let moved = volume_points(&harness);
    assert_eq!(moved.len(), 1, "{moved:?}");
    assert_eq!((moved[0].0, moved[0].1), (8, 0.0));
    let editor = harness.state().document().unwrap().editor();
    assert_eq!(editor.cursor(), cursor, "the lane moved the grid's cursor");

    let point = harness
        .get_by_label_contains("Bar 9, beat 1:")
        .rect()
        .center();
    harness
        .get_by_label_contains("Bar 9, beat 1:")
        .click_secondary();
    harness.run();
    harness
        .get_by_label("Moves gradually to the next point")
        .click();
    harness.run();
    assert!(volume_points(&harness)[0].3);
    // A second point on its beat: the volume jumps there, and one undo takes it back.
    right_click(&mut harness, at(8.0, 0.2), "Add a point here");
    let jump = volume_points(&harness);
    assert_eq!(jump.len(), 2, "{jump:?}");
    assert_eq!((jump[0].0, jump[1].0, jump[1].1), (7, 8, 0.0));
    assert!(jump[0].1 > 0.99 && jump[0].2 > jump[1].2 + 50 && jump[1].3);
    let _ = harness.get_by_label_contains("Bar 9, beat 1, before the jump:");
    press(&mut harness, egui::Key::Z);
    assert_eq!(volume_points(&harness).len(), 1);
    // A double click opens its values (a while after the last click, or it is a triple one).
    harness.run_steps(40);
    click_at(&mut harness, point, 2);
    harness.run();
    let _ = harness.get_by_label("Point volume");
    harness.key_press(egui::Key::Escape);
    harness.run();
    right_click(&mut harness, at(14.0, 0.2), "Add a point here");
    right_click(&mut harness, at(20.0, 0.95), "Add a point here");
    // The pan has a lane of its own below; a bar of the next track is still under its row.
    menu(&mut harness, "Add pan automation");
    // The one edited before folds to a row.
    assert_eq!(top(&harness, 2) - top(&harness, 1), gap + 24.0 + 96.0);
    let grid = song_grid(&harness);
    let third = egui::pos2(
        grid.left() + 2.5 * column,
        harness.get_by_label_contains(&name(2)).rect().center().y,
    );
    click_at(&mut harness, third, 1);
    harness.run();
    let now = harness.state().document().unwrap().editor().cursor();
    assert_eq!((now.track.get(), now.measure.get()), (2, 2));
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        harness.render().unwrap().save(path).unwrap();
    }
    assert_eq!(volume_points(&harness).len(), 3);
    let edit = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        let at = harness.get_by_label(label).rect().center();
        click_at(harness, at, 1);
        harness.run();
    };
    edit(&mut harness, "Edit the volume automation");
    harness.hover_at(point);
    harness
        .get_by_label_contains("Bar 9, beat 1:")
        .click_secondary();
    harness.run();
    harness.get_by_label("Delete the point").click();
    harness.run();
    assert_eq!(volume_points(&harness).len(), 2);

    // Delete, two clicks, gradual, then the move: each one step.
    let undo = |harness: &mut Harness<'static, GuitarScoreApp>| {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor.undo().unwrap();
    };
    for _ in 0..5 {
        undo(&mut harness);
    }
    assert_eq!(volume_points(&harness), set);

    edit(&mut harness, "Edit the pan automation");
    // Folded, the volume only shows: a click sets nothing, a double click unfolds it.
    let folded = harness.get_by_label_contains("Volume automation of").rect();
    assert_eq!(folded.height(), 24.0);
    click_at(
        &mut harness,
        folded.left_center() + egui::vec2(300.0, 0.0),
        1,
    );
    harness.run();
    assert_eq!(volume_points(&harness), set);
    std::thread::sleep(Duration::from_millis(400));
    harness.run_steps(30);
    click_at(
        &mut harness,
        folded.left_center() + egui::vec2(300.0, 0.0),
        2,
    );
    harness.run();
    let unfolded = harness.get_by_label_contains("Volume automation of").rect();
    assert_eq!(unfolded.height(), 96.0);
    assert_eq!(volume_points(&harness), set);

    // Hidden, the points stay, and the menu says so.
    menu(&mut harness, "Hide volume automation");
    let hide = harness.get_by_label("Hide the pan lane").rect().center();
    click_at(&mut harness, hide, 1);
    harness.run();
    assert_eq!(top(&harness, 2) - top(&harness, 1), gap);
    assert_eq!(volume_points(&harness), set);
    menu(&mut harness, "Show volume automation");

    // Switched off, the points stay and the mixer's value holds.
    let plays = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        song.mix_points_play(TrackIndex::new(1), gscore_model::MixTarget::Volume)
    };
    let press = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        let at = harness.get_by_label(label).rect().center();
        click_at(harness, at, 1);
        harness.run();
    };
    press(&mut harness, "The volume automation is heard");
    assert!(!plays(&harness));
    assert_eq!(volume_points(&harness), set);
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        // Beside an open lane, one that is hidden.
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        for (measure, value, gradual) in [(4, 30, true), (12, 120, false)] {
            editor
                .execute_command(Command::SetMixPoint {
                    track: TrackIndex::new(0),
                    measure: MeasureIndex::new(measure),
                    position: 0,
                    target: gscore_model::MixTarget::Volume,
                    value,
                    gradual,
                })
                .unwrap();
        }
        harness.run();
        harness
            .render()
            .unwrap()
            .save(path.clone() + ".off.png")
            .unwrap();
        let over = song_grid(&harness).left_top() + egui::vec2(200.0, 10.0);
        harness.hover_at(over);
        harness.input_mut().events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(-5000.0, 0.0),
            source: egui::MouseWheelSource::Unknown,
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
        harness.render().unwrap().save(path + ".notes.png").unwrap();
        for _ in 0..2 {
            undo(&mut harness);
        }
        harness.run();
    }
    // The trash can deletes them all and the lane goes; one step back brings them again.
    press(&mut harness, "Delete the volume automation");
    assert!(volume_points(&harness).is_empty());
    assert!(plays(&harness), "a new point would not be heard");
    assert_eq!(top(&harness, 2) - top(&harness, 1), gap);
    undo(&mut harness);
    assert_eq!(volume_points(&harness), set);
    assert!(!plays(&harness));
}

fn press_right(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2) {
    harness.hover_at(at);
    harness.run();
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
    }
}

fn right_click(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2, entry: &str) {
    press_right(harness, at);
    // An entry's label ends with its keys, when it has any.
    let keys = format!("{entry} Ctrl+");
    let with_keys = harness.query_all_by_label_contains(&keys).last();
    let plain = || harness.get_all_by_label(entry).last();
    with_keys.or_else(plain).unwrap().click();
    harness.run();
}

/// Undoes (Ctrl+Z) or redoes (Ctrl+Y).
fn press(harness: &mut Harness<'static, GuitarScoreApp>, key: egui::Key) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, key);
    harness.run();
}

fn type_point(harness: &mut Harness<'static, GuitarScoreApp>, fields: [(&str, &str); 3]) {
    for (name, text) in fields {
        let label = format!("Point {name}");
        let at = harness.get_by_label(&label).rect().center();
        // Three clicks take the whole field.
        click_at(harness, at, 3);
        harness.get_by_label(&label).type_text(text);
        harness.run();
    }
}

/// The master's lanes open from its own row; points are clicked, or typed at any place and
/// with any value.
#[test]
fn the_tempo_and_master_volume_are_set_in_lanes_below_the_master_row() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(3, Some(1.0 / 60.0));
    let tempos = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let changes = song.tempo_changes().into_iter();
        changes
            .map(|c| (c.measure.get(), c.place, c.tempo, c.gradual))
            .filter(|&(bar, place, ..)| (bar, place) != (0, 0) && bar < 50)
            .collect::<Vec<_>>()
    };
    let start = harness.state().document().unwrap().song().tempo();
    let master = harness.get_by_label("Master row").rect().left_center() + egui::vec2(20.0, 0.0);
    // The song only writes its own tempo again further on, which is no automation.
    right_click(&mut harness, master, "Add tempo automation");
    let lane = harness.get_by_label("Tempo automation of Master").rect();
    assert_eq!(lane.height(), 96.0);
    let master = harness.get_by_label("Master row").rect();
    assert_eq!(lane.top(), master.bottom());

    // Typed: off the beats, and to the exact tempo.
    let at = lane.left_center() + egui::vec2(24.0 * 4.1, 20.0);
    right_click(&mut harness, at, "Enter a point\u{2026}");
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".typed.png").unwrap();
    }
    type_point(
        &mut harness,
        [("bar", "6"), ("beat", "2.5"), ("tempo", "137")],
    );
    harness
        .get_by_label("Moves gradually to the next point")
        .click();
    harness.run();
    harness.get_by_label("Add").click();
    harness.run();
    assert_eq!(tempos(&harness), [(5, 375, 137, true)]);

    // A wrong one is said and not taken.
    right_click(&mut harness, at, "Enter a point\u{2026}");
    type_point(
        &mut harness,
        [("bar", "600"), ("beat", "1"), ("tempo", "90")],
    );
    harness.get_by_label_contains("The bar is a number from 1 to");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert_eq!(tempos(&harness).len(), 1);

    // An existing point, from its own menu; the song's start as well.
    let point = harness
        .get_by_label("Bar 6, beat 2.5: 137 BPM")
        .rect()
        .center();
    right_click(&mut harness, point, "Edit the point\u{2026}");
    type_point(
        &mut harness,
        [("bar", "7"), ("beat", "1"), ("tempo", "150")],
    );
    // What the score writes there is typed with it, and stays when the point moves.
    let field = harness.get_by_label("Point label");
    field.focus();
    field.type_text("rit.");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(tempos(&harness), [(6, 0, 150, true)]);
    let written = |harness: &Harness<'static, GuitarScoreApp>, bar: usize| {
        let song = harness.state().document().unwrap().song();
        let mut changes = song.tempo_changes().into_iter();
        let change = changes.find(|change| change.measure.get() == bar).unwrap();
        (change.label, change.hidden)
    };
    assert_eq!(written(&harness, 6), ("rit.".to_owned(), false));
    let point = harness.get_by_label("Bar 7, beat 1: 150 BPM").rect();
    right_click(&mut harness, point.center(), "Edit the point\u{2026}");
    type_point(
        &mut harness,
        [("bar", "8"), ("beat", "1"), ("tempo", "150")],
    );
    harness.get_by_label("Hidden in the score").click();
    harness.run();
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".label.png").unwrap();
    }
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(tempos(&harness), [(7, 0, 150, true)]);
    assert_eq!(written(&harness, 7), ("rit.".to_owned(), true));

    // Two tempos on one bar line: the song slows down to the first and goes on in the second,
    // which alone is written.
    let point = harness.get_by_label("Bar 8, beat 1: 150 BPM").rect();
    right_click(
        &mut harness,
        point.center(),
        "Jump to another value here\u{2026}",
    );
    type_point(&mut harness, [("bar", "8"), ("beat", "1"), ("tempo", "90")]);
    let _ = harness.get_by_label("Jumps here from the point on this beat");
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(tempos(&harness), [(6, 998, 150, true), (7, 0, 90, true)]);
    assert!(written(&harness, 6).1);
    let point = harness.get_by_label("Bar 8, beat 1: 90 BPM").rect();
    right_click(&mut harness, point.center(), "Delete the point");
    assert_eq!(tempos(&harness), [(7, 0, 150, true)]);
    for _ in 0..2 {
        press(&mut harness, egui::Key::Z);
    }
    assert_eq!(tempos(&harness), [(7, 0, 150, true)]);
    assert_eq!(written(&harness, 7), ("rit.".to_owned(), true));

    let volume = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let points = song.master_points(gscore_model::MixTarget::Volume);
        points
            .iter()
            .map(|(bar, p)| (bar.get(), p.value))
            .collect::<Vec<_>>()
    };
    let master = harness.get_by_label("Master row").rect().left_center() + egui::vec2(20.0, 0.0);
    right_click(&mut harness, master, "Add volume automation");
    let lane = harness.get_by_label("Volume automation of Master").rect();
    let at = lane.left_center() + egui::vec2(24.0 * 9.0, 0.0);
    right_click(&mut harness, at, "Add a point here");
    assert_eq!(volume(&harness).len(), 1);
    assert_eq!(volume(&harness)[0].0, 9);
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".master.png").unwrap();
    }
    // The lane's own menu, on its name as on its line. The tempo has its switch too.
    let name = harness.get_by_label("Hide the volume lane").rect().center();
    let name = name - egui::vec2(120.0, 0.0);
    right_click(&mut harness, name, "Switch the volume automation off");
    assert!(volume(&harness).is_empty());
    press(&mut harness, egui::Key::Z);
    assert_eq!(volume(&harness).len(), 1);
    assert!(
        harness
            .query_by_label("The tempo automation is heard")
            .is_some()
    );
    let tempo = harness.get_by_label("Tempo automation of Master").rect();
    let at = tempo.left_center() + egui::vec2(30.0, 0.0);
    right_click(&mut harness, at, "Delete the tempo automation");
    assert!(tempos(&harness).is_empty());
    assert!(
        harness
            .query_by_label("Tempo automation of Master")
            .is_none()
    );
    press(&mut harness, egui::Key::Z);
    assert_eq!(tempos(&harness), [(7, 0, 150, true)]);
    assert_eq!(harness.state().document().unwrap().song().tempo(), start);
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".hidden.png").unwrap();
    }
}

/// The volume and pan of a muted track, or of a muted score, are not heard and look so; the
/// changes stay on, and the tempo still counts.
#[test]
fn the_lanes_of_what_is_muted_are_grey() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(2, Some(1.0 / 60.0));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for track in 0..2 {
        editor
            .execute_command(Command::SetMixPoint {
                track: TrackIndex::new(track),
                measure: MeasureIndex::new(4),
                position: 0,
                target: gscore_model::MixTarget::Volume,
                value: 30,
                gradual: false,
            })
            .unwrap();
    }
    harness.run();
    let master = harness.get_by_label("Master row").rect().left_center() + egui::vec2(20.0, 0.0);
    right_click(&mut harness, master, "Show all automations");
    let master = harness.get_by_label("Master row").rect().left_center() + egui::vec2(20.0, 0.0);
    right_click(&mut harness, master, "Add tempo automation");
    let muted = |harness: &Harness<'static, GuitarScoreApp>| {
        let lanes = harness.query_all_by_label_contains("Volume automation of ");
        lanes
            .map(|lane| format!("{lane:?}").contains(", muted"))
            .collect::<Vec<_>>()
    };
    assert_eq!(muted(&harness), [false, false]);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor
        .execute_command(Command::SetTrackMute {
            track: TrackIndex::new(1),
            mute: true,
        })
        .unwrap();
    harness.run();
    assert_eq!(muted(&harness), [false, true]);
    harness.get_by_label("Mute score").click();
    harness.run();
    assert_eq!(muted(&harness), [true, true]);
    harness.get_by_label("Tempo automation of Master");
    let song = harness.state().document().unwrap().song();
    assert!(song.mix_points_play(TrackIndex::new(0), gscore_model::MixTarget::Volume));
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".muted.png").unwrap();
    }
}

/// The tempo's lane has the switch the other lanes have; one undo brings the changes back.
#[test]
fn the_tempo_changes_can_be_switched_off() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(2, Some(1.0 / 60.0));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor
        .execute_command(Command::SetTempoPoint {
            measure: MeasureIndex::new(3),
            position: 0,
            tempo: 60,
            gradual: false,
        })
        .unwrap();
    harness.run();
    let master = harness.get_by_label("Master row").rect().left_center() + egui::vec2(20.0, 0.0);
    right_click(&mut harness, master, "Show tempo automation");
    let off = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let kept = song.tempo_changes().into_iter();
        assert!(kept.map(|change| change.tempo).any(|tempo| tempo == 60));
        let state = song.media_state().unwrap_or_default();
        state.contains("\"tempo_off\":true")
    };
    assert!(!off(&harness));
    harness
        .get_by_label("The tempo automation is heard")
        .click();
    harness.run();
    assert!(off(&harness));
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".tempo_off.png").unwrap();
    }
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let _ = editor.undo().unwrap();
    harness.run();
    assert!(!off(&harness));
}

/// A lane stays below its track when the track moves, also back again, and goes with it.
#[test]
fn an_open_lane_follows_its_track() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(3, Some(1.0 / 60.0));
    let name = |harness: &Harness<'static, GuitarScoreApp>, track: usize| {
        harness
            .get_by_label_contains(&format!("Track {}: ", track + 1))
            .rect()
    };
    // The track the lane is below; none when there is no lane.
    let below = |harness: &Harness<'static, GuitarScoreApp>| {
        let lane = harness
            .query_by_label_contains("Volume automation of")?
            .rect();
        let count = harness.state().document().unwrap().song().track_count();
        (0..count)
            .rev()
            .find(|&track| name(harness, track).top() < lane.top())
    };
    let at = |harness: &Harness<'static, GuitarScoreApp>, track: usize| {
        name(harness, track).left_center() + egui::vec2(60.0, 0.0)
    };
    let first = at(&harness, 0);
    right_click(&mut harness, first, "Add volume automation");
    assert_eq!(below(&harness), Some(0));
    let first = at(&harness, 0);
    right_click(&mut harness, first, "Move down");
    assert_eq!(below(&harness), Some(1));
    press(&mut harness, egui::Key::Z);
    assert_eq!(below(&harness), Some(0));
    press(&mut harness, egui::Key::Y);
    assert_eq!(below(&harness), Some(1));
    let first = at(&harness, 0);
    right_click(&mut harness, first, "Duplicate track");
    assert_eq!(below(&harness), Some(2));
    let second = at(&harness, 1);
    right_click(&mut harness, second, "Delete track");
    assert_eq!(below(&harness), Some(1));
    let own = at(&harness, 1);
    right_click(&mut harness, own, "Delete track");
    assert_eq!(below(&harness), None);
}

/// Every lane of the song opens and closes at once, from a track's, the master's and a lane's
/// menu; an entry that would do nothing is not there.
#[test]
fn all_lanes_open_and_close_together() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(3, Some(1.0 / 60.0));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for (track, target) in [
        (0, gscore_model::MixTarget::Volume),
        (0, gscore_model::MixTarget::Pan),
        (2, gscore_model::MixTarget::Volume),
    ] {
        editor
            .execute_command(Command::SetMixPoint {
                track: TrackIndex::new(track),
                measure: MeasureIndex::new(4),
                position: 0,
                target,
                value: 30,
                gradual: false,
            })
            .unwrap();
    }
    harness.run();
    let lanes = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .query_all_by_label_contains(" automation of ")
            .count()
    };
    let track = |harness: &Harness<'static, GuitarScoreApp>| {
        let row = harness.get_by_label_contains("Track 2: ").rect();
        row.left_center() + egui::vec2(60.0, 0.0)
    };
    let before = volume_points(&harness);
    assert_eq!(lanes(&harness), 0);
    let at = track(&harness);
    right_click(&mut harness, at, "Show all automations");
    // The three set here; the song's tempo is only written again further on.
    assert_eq!(lanes(&harness), 3);
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".all.png").unwrap();
    }
    let at = track(&harness);
    harness.hover_at(at);
    harness.run();
    right_click(&mut harness, at, "Hide all automations");
    assert_eq!(lanes(&harness), 0);

    let master = harness.get_by_label("Master row").rect().left_center() + egui::vec2(20.0, 0.0);
    right_click(&mut harness, master, "Show all automations");
    assert_eq!(lanes(&harness), 3);
    let lane = harness
        .get_all_by_label_contains("Pan automation of")
        .next();
    let lane = lane.unwrap().rect().left_center() + egui::vec2(30.0, 0.0);
    right_click(&mut harness, lane, "Hide all automations");
    assert_eq!(lanes(&harness), 0);
    assert_eq!(volume_points(&harness), before);
}

/// A click on the master's row puts the cursor on the bar, in the track it was in.
#[test]
fn a_click_on_the_master_row_moves_the_cursor_within_its_track() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(3, Some(1.0 / 60.0));
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let at = harness.state().document().unwrap().editor().cursor();
        (at.track.get(), at.measure.get())
    };
    let bar = |harness: &Harness<'static, GuitarScoreApp>, row: &str, bar: f32| {
        let row = harness.get_by_label_contains(row).rect().center().y;
        egui::pos2(song_grid(harness).left() + (bar + 0.5) * 24.0, row)
    };
    let at = bar(&harness, "Track 2: ", 3.0);
    click_at(&mut harness, at, 1);
    harness.run();
    assert_eq!(cursor(&harness), (1, 3));
    let at = bar(&harness, "Master row", 8.0);
    click_at(&mut harness, at, 1);
    harness.run();
    assert_eq!(cursor(&harness), (1, 8));
    assert_eq!(harness.state().selection(), None);
}

/// The menu of a bar in the grid: the cursor goes to the bar clicked, a selection around it
/// stays, and the bar is copied whole.
#[test]
fn a_right_click_on_a_bar_of_the_grid_opens_its_menu() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(3, Some(1.0 / 60.0));
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        let at = harness.state().document().unwrap().editor().cursor();
        (at.track.get(), at.measure.get())
    };
    let bar = |harness: &Harness<'static, GuitarScoreApp>, row: &str, bar: f32| {
        let row = harness.get_by_label_contains(row).rect().center().y;
        egui::pos2(song_grid(harness).left() + (bar + 0.5) * 24.0, row)
    };
    let copied = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .clipboard_bars()
    };
    let at = bar(&harness, "Track 3: ", 5.0);
    right_click(&mut harness, at, "Copy bar");
    assert_eq!(cursor(&harness), (2, 5));
    assert_eq!(copied(&harness), Some(1));
    let selection = harness.state().selection().unwrap();
    assert_eq!(selection.track, Some(2));

    // In a selection, all of it is meant.
    let (from, to) = (
        bar(&harness, "Track 2: ", 2.0),
        bar(&harness, "Track 2: ", 4.0),
    );
    drag_between(&mut harness, from, to);
    let selection = harness.state().selection().unwrap();
    assert_eq!((selection.anchor, selection.focus), (2, 4));
    let at = bar(&harness, "Track 2: ", 3.0);
    right_click(&mut harness, at, "Copy");
    assert_eq!(copied(&harness), Some(3));
    assert_eq!(harness.state().selection(), Some(selection));

    let at = bar(&harness, "Track 1: ", 7.0);
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        press_right(&mut harness, at);
        let picture = harness.render().unwrap();
        picture.save(path + ".menu.png").unwrap();
        harness.key_press(egui::Key::Escape);
        harness.run();
    }
    right_click(&mut harness, at, "Add pan automation");
    assert_eq!(cursor(&harness), (0, 7));
    assert_eq!(harness.state().selection(), None);
    harness.get_by_label_contains("Pan automation of");
    // The master's has no bar or track entries, and leaves the cursor.
    let at = bar(&harness, "Master row", 9.0);
    press_right(&mut harness, at);
    assert!(harness.query_by_label("Copy bar").is_none());
    harness.get_by_label("Add tempo automation").click();
    harness.run();
    assert_eq!(cursor(&harness), (0, 7));
    harness.get_by_label("Tempo automation of Master");
}

fn drag_between(harness: &mut Harness<'static, GuitarScoreApp>, from: egui::Pos2, to: egui::Pos2) {
    harness.drag_at(from);
    harness.run();
    harness.hover_at(from.lerp(to, 0.5));
    harness.run();
    harness.hover_at(to);
    harness.run();
    harness.drop_at(to);
    harness.run();
}

/// The table of a lane's points: a point is added at the cursor and typed cell by cell, a
/// second one on its beat makes a jump, and a row's buttons change and delete it.
#[test]
fn points_are_typed_in_a_table() {
    let _gpu = common::lock_gpu();
    let mut harness = wide_song_at(3, Some(1.0 / 60.0));
    let tempos = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let changes = song.tempo_changes().into_iter();
        changes
            .map(|c| (c.measure.get(), c.place, c.tempo, c.gradual))
            .filter(|&(bar, place, ..)| (bar, place) != (0, 0) && bar < 50)
            .collect::<Vec<_>>()
    };
    // Types into the cell that has the keyboard and goes on with `key`.
    let typed = |harness: &mut Harness<'static, GuitarScoreApp>, text: &str, key| {
        harness.run_steps(2);
        harness.event(egui::Event::Text(text.to_owned()));
        harness.run_steps(2);
        harness.key_press(key);
        harness.run_steps(4);
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run_steps(4);
    };
    let master = harness.get_by_label("Master row").rect().left_center() + egui::vec2(20.0, 0.0);
    right_click(&mut harness, master, "Add tempo automation");
    let lane = harness.get_by_label("Tempo automation of Master").rect();
    let at = lane.left_center() + egui::vec2(24.0 * 4.1, 20.0);
    right_click(&mut harness, at, "Edit the points in a table\u{2026}");
    // The cursor is on the song's start, which has a point: the next bar is free.
    click(&mut harness, "Add a point");
    assert_eq!(tempos(&harness).len(), 1);
    typed(&mut harness, "8", egui::Key::Tab);
    typed(&mut harness, "2.5", egui::Key::Tab);
    typed(&mut harness, "150", egui::Key::Enter);
    assert_eq!(tempos(&harness), [(7, 375, 150, false)]);

    // The second one, typed onto the first one's beat from an earlier bar, is before the jump.
    click(&mut harness, "Add a point");
    typed(&mut harness, "3", egui::Key::Tab);
    typed(&mut harness, "2.5", egui::Key::Tab);
    typed(&mut harness, "60", egui::Key::Enter);
    click(&mut harness, "Bar of point 2: 3");
    typed(&mut harness, "8", egui::Key::Tab);
    assert_eq!(
        tempos(&harness),
        [(7, 373, 60, false), (7, 375, 150, false)]
    );
    // Tab went on in its own row.
    typed(&mut harness, "4", egui::Key::Tab);
    assert_eq!(
        tempos(&harness),
        [(7, 375, 150, false), (7, 750, 60, false)]
    );
    typed(&mut harness, "0", egui::Key::Enter);
    assert_eq!(tempos(&harness)[1].2, 60, "a wrong value is not taken");

    click(&mut harness, "Point 2: Stays until the next point");
    assert!(tempos(&harness)[0].3);
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".table.png").unwrap();
    }
    click(&mut harness, "Delete point 3");
    assert_eq!(tempos(&harness), [(7, 375, 150, true)]);
    // The start has a value and no place of its own to type.
    assert!(harness.query_by_label("Bar of point 1: 1").is_none());
    assert!(harness.query_by_label("Delete point 1").is_none());
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(harness.query_by_label("Add a point").is_none());
}

/// Names the bars `at` as sections of their own.
fn name_sections(harness: &mut Harness<'static, GuitarScoreApp>, at: &[usize]) {
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for &measure in at {
        editor
            .execute_command(Command::SetSection {
                measure: MeasureIndex::new(measure),
                title: format!("Part {measure}"),
                color: gscore_model::Section::DEFAULT_COLOR,
            })
            .unwrap();
    }
    harness.run();
}

/// The first bar in view, by how far the matrix is scrolled sideways.
fn first_bar(harness: &Harness<'static, GuitarScoreApp>) -> f32 {
    let ruler = harness.get_by_label("Measure ruler").rect();
    (ruler.left() - song_grid(harness).left()) / 24.0
}

#[test]
fn a_wheel_over_the_bars_and_sections_scrolls_the_grid_sideways() {
    let mut harness = wide_song(14);
    name_sections(&mut harness, &[0, 10]);
    let top = song_grid(&harness).top();
    let ruler = harness.get_by_label("Measure ruler").rect();
    // Over the bar numbers and over the sections below them, with a plain wheel.
    for (y, bars) in [(5.0, 4.0), (21.0, 8.0)] {
        wheel(&mut harness, ruler.left_top() + egui::vec2(60.0, y), 96.0);
        assert!(
            (first_bar(&harness) - bars).abs() < 0.1,
            "{}",
            first_bar(&harness)
        );
    }
    assert_eq!(
        song_grid(&harness).top(),
        top,
        "the tracks stay where they are"
    );
    // It stops at both ends.
    wheel(&mut harness, ruler.center(), 100_000.0);
    harness.run();
    let end = first_bar(&harness);
    assert!(song_grid(&harness).right() >= ruler.right() - 1.0);
    wheel(&mut harness, ruler.center(), 500.0);
    assert!((first_bar(&harness) - end).abs() < 0.1);
    wheel(&mut harness, ruler.center(), -100_000.0);
    assert!(first_bar(&harness).abs() < 0.1);
    // Over the tracks the wheel goes up and down, as before.
    let over = song_grid(&harness).left_top() + egui::vec2(40.0, 40.0);
    wheel(&mut harness, over, 48.0);
    assert!(first_bar(&harness).abs() < 0.1);
    assert!(song_grid(&harness).top() < top - 20.0);
}

#[test]
fn the_grid_jumps_from_section_to_section_and_the_cursor_stays() {
    use egui_kittest::kittest::NodeT;
    let mut harness = wide_song(1);
    let (back, on) = (
        "Scroll to the previous section",
        "Scroll to the next section",
    );
    let off = |harness: &Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).accesskit_node().is_disabled()
    };
    assert!(off(&harness, back) && off(&harness, on), "no sections yet");
    name_sections(&mut harness, &[2, 7, 12]);
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().cursor()
    };
    let before = cursor(&harness);
    assert!(off(&harness, back), "the song's start is in view");
    for bar in [2.0, 7.0, 12.0] {
        harness.get_by_label(on).click();
        harness.run();
        assert!(
            (first_bar(&harness) - bar).abs() < 0.1,
            "{}",
            first_bar(&harness)
        );
    }
    assert!(off(&harness, on), "there is no fourth");
    // Before the first section, the song's start.
    for bar in [7.0, 2.0, 0.0] {
        harness.get_by_label(back).click();
        harness.run();
        assert!(
            (first_bar(&harness) - bar).abs() < 0.1,
            "{}",
            first_bar(&harness)
        );
    }
    assert_eq!(cursor(&harness), before);
}
