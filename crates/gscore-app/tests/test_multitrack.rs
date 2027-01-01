//! Several tracks in one score (M21): the View menu's choice of tracks, and the keyboard
//! moving the cursor from one track's staves to the next.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
// Integration tests are separate crates and see all of the library's dependencies.
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::Key;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::GuitarScoreApp;

mod common;

fn app_with_multi_staff() -> Harness<'static, GuitarScoreApp> {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .with_max_steps(64)
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    harness.step();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness
}

/// Parks the pointer outside the window, so a snapshot does not show the fake cursor where
/// the last click left it (a menu entry moving would otherwise change the picture).
fn park_pointer(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.hover_at(egui::pos2(700.0, 884.0));
    harness.run();
}

fn view_menu(harness: &mut Harness<'static, GuitarScoreApp>, item: &str) {
    harness.get_by_label("View").click();
    harness.run();
    harness.get_by_label(item).click();
    harness.run();
}

fn cursor(harness: &Harness<'static, GuitarScoreApp>) -> (usize, u8) {
    let cursor = harness.state().document().unwrap().editor().cursor();
    (cursor.track.get(), cursor.string)
}

fn press(harness: &mut Harness<'static, GuitarScoreApp>, key: Key, times: usize) {
    for _ in 0..times {
        harness.key_press(key);
        harness.run();
    }
}

#[test]
fn the_view_menu_shows_all_tracks_and_one_again() {
    let mut harness = app_with_multi_staff();
    assert_eq!(harness.state().score_tracks(), [0]);
    view_menu(&mut harness, "All tracks");
    assert_eq!(harness.state().score_tracks(), [0, 1, 2, 3, 4, 5]);
    assert_eq!(harness.state().notice(), None, "the score lays out");
    view_menu(&mut harness, "One track");
    assert_eq!(harness.state().score_tracks(), [0]);
}

#[test]
fn up_and_down_past_the_outer_strings_move_between_tracks() {
    let mut harness = app_with_multi_staff();
    // With one track shown, the cursor stays on the bottom string.
    press(&mut harness, Key::ArrowDown, 8);
    assert_eq!(cursor(&harness), (0, 6));
    view_menu(&mut harness, "All tracks");
    // Down past the clean guitar's bottom string: the rhythm guitar's top string.
    press(&mut harness, Key::ArrowDown, 1);
    assert_eq!(cursor(&harness), (1, 1));
    assert_eq!(harness.state().shown_track(), 1, "the track picker follows");
    // Up again: back onto the clean guitar's bottom string.
    press(&mut harness, Key::ArrowUp, 1);
    assert_eq!(cursor(&harness), (0, 6));
    // Above the top track there is nowhere to go.
    press(&mut harness, Key::ArrowUp, 7);
    assert_eq!(cursor(&harness), (0, 1));
    // Down through every track to the drums, the last one.
    press(&mut harness, Key::ArrowDown, 40);
    assert_eq!(cursor(&harness).0, 5);
}

#[test]
fn all_tracks_match_their_snapshot() {
    let _gpu = common::lock_gpu();
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .wgpu()
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    view_menu(&mut harness, "All tracks");
    // The cursor on the bass, two tracks below the top: drawn on the bass's staff.
    press(&mut harness, Key::ArrowDown, 1);
    harness.state_mut().set_shown_track(4);
    if let Some(document) = harness.state_mut().document_mut() {
        let mut cursor = document.editor().cursor();
        cursor.track = gscore_model::TrackIndex::new(4);
        cursor.string = 2;
        document.editor_mut().set_cursor(cursor);
    }
    harness.run();
    park_pointer(&mut harness);
    harness.snapshot("multi_staff_all_tracks");
}

#[test]
fn empty_staves_are_hidden_unless_switched_off_in_the_view_menu() {
    let mut harness = app_with_multi_staff();
    view_menu(&mut harness, "All tracks");
    assert!(harness.state().view().hide_empty_staves, "on by default");
    view_menu(&mut harness, "Hide empty staves");
    assert!(!harness.state().view().hide_empty_staves);
    assert!(
        !harness.state().settings().hide_empty_staves,
        "remembered in the settings"
    );
    view_menu(&mut harness, "Hide empty staves");
    assert!(harness.state().view().hide_empty_staves);
    assert_eq!(harness.state().notice(), None, "the score lays out");
    // The cursor's track stays reachable: moving it down to a bar where the clean guitar
    // has nothing still works.
    press(&mut harness, Key::ArrowRight, 40);
    assert_eq!(cursor(&harness).0, 0);
}

#[test]
fn the_mixer_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view();
    // The tracks, the master (a waveform for all tracks) and the metronome's fader.
    harness.snapshot_options("mixer_view", &meter_tolerance());
}

#[test]
fn the_mixer_shows_what_plays_and_what_does_not() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view();
    // A muted track and, while another one is soloed, a track that a solo silences: both
    // recede, their mute buttons red and the solo button amber.
    harness.get_by_label("Mute Clean Guitar").click();
    harness.run();
    harness.get_by_label("Solo Rhythm Guitar").click();
    harness.run();
    harness.snapshot_options("mixer_mute_solo", &meter_tolerance());
    // The same in the song grid: the muted and the unsoloed rows' squares and names dim.
    harness.get_by_label("Grid view").click();
    harness.run();
    harness.snapshot("grid_mute_solo");
}

#[test]
fn mixer_speaker_uses_the_track_monitor_action() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view();
    harness
        .get_by_label("Hear your input through Clean Guitar")
        .click();
    harness.run();
    assert!(
        harness
            .state()
            .notice()
            .is_some_and(|text| text.contains("Choose an audio input"))
    );
}

#[test]
fn every_mixer_strip_opens_its_sound_chain_from_the_stomp_box() {
    let _gpu = common::lock_gpu();
    // A track's stomp box opens the Sound chain window.
    let mut harness = app_with_mixer_view();
    harness.get_by_label("Sound chain for Clean Guitar").click();
    harness.run();
    harness.snapshot_options("mixer_stomp_track", &meter_tolerance());
}

#[test]
fn a_bus_strip_opens_its_window_from_the_stomp_box() {
    let _gpu = common::lock_gpu();
    // The reverb bus's strip opens the bus window (what it runs and its knobs).
    let mut harness = app_with_mixer_view();
    harness
        .get_by_label("Sound chain for the reverb bus")
        .click();
    harness.run();
    harness.snapshot_options("mixer_stomp_reverb_bus", &meter_tolerance());
}

#[test]
fn the_master_strip_opens_its_sound_chain() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view_at(1900.0);
    harness.get_by_label("Sound chain for the master").click();
    harness.run();
    harness.snapshot_options("mixer_stomp_master", &meter_tolerance());
}

/// Every stomp box of the mixer is on while its window is open and closes it again.
#[test]
fn a_mixer_strips_stomp_box_shows_its_open_window_and_closes_it() {
    use egui::accesskit::Toggled;
    use egui_kittest::kittest::NodeT;
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view_at(1900.0);
    harness.get_by_label("Show the drum parts").click();
    harness.run();
    let on = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<String> {
        harness
            .query_all_by_label_contains("Sound chain for ")
            .filter(|node| node.accesskit_node().toggled() == Some(Toggled::True))
            .filter_map(|node| node.accesskit_node().label())
            .collect()
    };
    let drums = {
        let song = harness.state().document().unwrap().song();
        let mut tracks = song.tracks();
        let drums = tracks.find(|track| track.is_percussion()).unwrap();
        format!("Sound chain for {}", drums.name())
    };
    let kick = "Sound chain for the kick part".to_owned();
    for (label, expected) in [
        ("Sound chain for Clean Guitar", None),
        ("Sound chain for the reverb bus", None),
        ("Sound chain for the comp bus", None),
        ("Sound chain for the chorus bus", None),
        ("Sound chain for the master", None),
        // A part belongs to its track, whose stomp box is on with it.
        (kick.as_str(), Some(vec![drums, kick.clone()])),
    ] {
        harness.get_by_label(label).click_accesskit();
        harness.run();
        harness.run();
        let expected = expected.unwrap_or_else(|| vec![label.to_owned()]);
        assert_eq!(on(&harness), expected, "{label} is on");
        harness.get_by_label(label).click_accesskit();
        harness.run();
        harness.run();
        assert!(on(&harness).is_empty(), "{label} closes its window");
    }
}

#[test]
fn a_drum_tracks_parts_open_and_close_beside_its_strip() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view_at(1900.0);
    // The arrow opens the kit's parts as narrower strips right beside the drum track.
    harness.get_by_label("Show the drum parts").click();
    harness.run();
    harness.snapshot_options("mixer_drum_parts", &meter_tolerance());
    assert!(harness.query_by_label("Kick level").is_some());
    assert!(harness.query_by_label("Mute Kick").is_some());
    // The same arrow closes them again.
    harness.get_by_label("Hide the drum parts").click();
    harness.run();
    assert!(harness.query_by_label("Kick level").is_none());
}

/// The app showing [multi_staff.gp](../../../testdata/basic/multi_staff.gp) in the mixer
/// view, at the snapshot size.
fn app_with_mixer_view() -> Harness<'static, GuitarScoreApp> {
    app_with_mixer_view_at(1400.0)
}

/// The same, wide enough to reach the drum track and the master strip.
fn app_with_mixer_view_at(width: f32) -> Harness<'static, GuitarScoreApp> {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .wgpu()
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("Mixer view").click();
    harness.run();
    harness
}

#[test]
fn the_screen_view_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .wgpu()
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    view_menu(&mut harness, "Screen view (vertical)");
    // Paper from edge to edge, as wide as the room between the panels and no wider.
    park_pointer(&mut harness);
    harness.snapshot("screen_view");
    // With all tracks, their names stand clear of the paper's edge.
    view_menu(&mut harness, "All tracks");
    park_pointer(&mut harness);
    harness.snapshot("screen_view_all_tracks");
}

#[test]
fn a_click_on_a_strip_selects_its_track() {
    let _gpu = common::lock_gpu();
    // The mixer strips behave like the track rows of the song grid: clicking the
    // background selects the track (the cursor goes there and the panel shows it).
    let mut harness = app_with_multi_staff();
    harness.get_by_label("Mixer view").click();
    harness.run();
    assert_eq!(harness.state().shown_track(), 0);
    // The background beside the fader (the centre of a strip is its fader).
    let strip = harness.get_by_label("Track 3: Crunch Guitar").rect();
    let at = egui::pos2(strip.left() + 6.0, strip.center().y);
    harness.hover_at(at);
    harness.run();
    harness.drag_at(at);
    harness.run();
    harness.drop_at(at);
    harness.run();
    assert_eq!(harness.state().shown_track(), 2);
    let cursor = harness
        .state()
        .document()
        .expect("the song")
        .editor()
        .cursor();
    assert_eq!(cursor.track.get(), 2);
    // The strip now carries the selection's background (the snapshot shows it).
    harness.snapshot_options("mixer_selected_track", &meter_tolerance());
    // A click on the first strip's background goes back.
    let strip = harness.get_by_label("Track 1: Clean Guitar").rect();
    let at = egui::pos2(strip.left() + 6.0, strip.center().y);
    harness.hover_at(at);
    harness.run();
    harness.drag_at(at);
    harness.run();
    harness.drop_at(at);
    harness.run();
    assert_eq!(harness.state().shown_track(), 0);
}

#[test]
fn a_selection_looks_the_same_in_the_score_and_on_top_of_the_grid() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view();
    harness.get_by_label("Grid view").click();
    harness.run();
    // Beats selected in the score, over a bar line: the grid marks the bars they span in
    // that track's row, over the colored squares, in the score's selection color.
    for _ in 0..6 {
        harness.key_press_modifiers(egui::Modifiers::SHIFT, Key::ArrowRight);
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
    harness.snapshot("grid_score_selection");

    // Bars of the shown track selected in the grid: the same look in both places.
    press(&mut harness, Key::ArrowLeft, 1);
    harness
        .state_mut()
        .set_selection(Some(gscore_app::MeasureSelection::on(0, 1).to(2)));
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Measures {
            anchor: gscore_model::MeasureIndex::new(1),
            focus: gscore_model::MeasureIndex::new(2),
            track: Some(gscore_model::TrackIndex::new(0)),
        }));
    harness.run();
    harness.snapshot("grid_track_selection");
}

#[test]
fn a_drum_parts_pan_knob_moves_it_in_the_kit_as_one_undo_step() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::DrumPart;
    let mut harness = app_with_mixer_view_at(1900.0);
    harness.get_by_label("Show the drum parts").click();
    harness.run();
    // The drum kit is the sixth track of the file.
    let pan = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .track_drum_part_mix(5, 0, DrumPart::HiHat)
            .1
    };
    assert_eq!(pan(&harness), 64, "in the middle");
    let depth = harness.state().document().unwrap().editor().undo_depth();
    let start = harness.get_by_label("Pan Hi-hat").rect().center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(start + egui::vec2(0.0, 10.0 * step as f32));
        harness.run();
    }
    harness.drop_at(start + egui::vec2(0.0, 40.0));
    harness.run();
    assert!(pan(&harness) < 50, "turned to the left: {}", pan(&harness));
    let editor = harness.state().document().unwrap().editor();
    assert_eq!(editor.undo_depth(), depth + 1, "one drag, one undo step");
    // The other parts stay in the middle.
    assert_eq!(
        harness
            .state()
            .playback()
            .track_drum_part_mix(5, 0, DrumPart::Snare)
            .1,
        64
    );
}

#[test]
fn a_drum_parts_room_knob_sends_it_into_the_kits_room_as_one_undo_step() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::DrumPart;
    let mut harness = app_with_mixer_view_at(1900.0);
    harness.get_by_label("Show the drum parts").click();
    harness.run();
    // The drum kit is the sixth track of the file.
    let room = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .track_drum_part_mix(5, 0, DrumPart::HiHat)
            .4
    };
    assert_eq!(room(&harness), 0, "dry to begin with");
    let snare = harness
        .state()
        .playback()
        .track_drum_part_mix(5, 0, DrumPart::Snare)
        .4;
    let depth = harness.state().document().unwrap().editor().undo_depth();
    let start = harness.get_by_label("Room Hi-hat").rect().center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(start + egui::vec2(0.0, -8.0 * step as f32));
        harness.run();
    }
    harness.drop_at(start + egui::vec2(0.0, -32.0));
    harness.run();
    assert!(room(&harness) > 0, "sent into the room");
    let editor = harness.state().document().unwrap().editor();
    assert_eq!(editor.undo_depth(), depth + 1, "one drag, one undo step");
    // The kit's other parts stay as they were.
    assert_eq!(
        harness
            .state()
            .playback()
            .track_drum_part_mix(5, 0, DrumPart::Snare)
            .4,
        snare
    );
}

/// The drum kit's own Room send in the sixth track's sound payload (`0` when it has none).
fn song_room_send(harness: &Harness<'static, GuitarScoreApp>) -> u8 {
    let document = harness.state().document().unwrap();
    let Some(json) = document
        .song()
        .track(gscore_model::TrackIndex::new(5))
        .and_then(|track| track.sound_state())
    else {
        return 0;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return 0;
    };
    value
        .get("drum_room_send")
        .and_then(serde_json::Value::as_u64)
        .and_then(|value| u8::try_from(value).ok())
        .unwrap_or(0)
}

/// Whether the drum kit's track (the sixth) is soloed.
fn drum_track_soloed(harness: &Harness<'static, GuitarScoreApp>) -> bool {
    harness
        .state()
        .document()
        .unwrap()
        .song()
        .track(gscore_model::TrackIndex::new(5))
        .unwrap()
        .is_soloed()
}

#[test]
fn a_drum_parts_solo_also_solos_its_track() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view_at(1900.0);
    harness.get_by_label("Show the drum parts").click();
    harness.run();
    assert!(!drum_track_soloed(&harness));
    // Soloing a part is hearing that kit: the rest of the song falls silent with it.
    harness.get_by_label("Solo Kick").click();
    harness.run();
    assert!(drum_track_soloed(&harness), "the kit's track is soloed");
    // Another part's solo keeps it; the last one un-soloed brings the song back.
    harness.get_by_label("Solo Snare").click();
    harness.run();
    assert!(drum_track_soloed(&harness));
    harness.get_by_label("Solo Kick").click();
    harness.run();
    assert!(
        drum_track_soloed(&harness),
        "the snare is still soloed, so the kit is"
    );
    harness.get_by_label("Solo Snare").click();
    harness.run();
    assert!(!drum_track_soloed(&harness), "the song plays again");
}

#[test]
fn a_drum_kits_room_knob_sends_the_whole_kit_as_one_undo_step() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_mixer_view_at(1900.0);
    assert_eq!(song_room_send(&harness), 0, "dry to begin with");
    let depth = harness.state().document().unwrap().editor().undo_depth();
    let start = harness.get_by_label("Room Drumkit").rect().center();
    harness.hover_at(start);
    harness.drag_at(start);
    harness.run();
    for step in 1..=4 {
        harness.hover_at(start + egui::vec2(0.0, -8.0 * step as f32));
        harness.run();
    }
    harness.drop_at(start + egui::vec2(0.0, -32.0));
    harness.run();
    assert!(song_room_send(&harness) > 0, "the whole kit is sent");
    let editor = harness.state().document().unwrap().editor();
    assert_eq!(editor.undo_depth(), depth + 1, "one drag, one undo step");
}

#[test]
fn the_grid_header_deletes_the_shown_track_and_zooms_the_song() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_multi_staff();
    // The grid starts at 100 %; a step smaller is a step the whole song can use.
    assert!((harness.state().view().grid_zoom - 1.0).abs() < 1e-6);
    harness.get_by_label("Zoom the grid out").click();
    harness.run();
    let zoom = harness.state().view().grid_zoom;
    assert!(zoom < 1.0, "{zoom}");
    harness.snapshot("grid_zoomed_out");
    // The value button is the way back to 100 %.
    let label = format!("Grid zoom: {:.0} %", zoom * 100.0);
    harness.get_by_label(&label).click();
    harness.run();
    assert!((harness.state().view().grid_zoom - 1.0).abs() < 1e-6);
    // The trash can in the header deletes the shown track.
    let before = harness.state().document().unwrap().song().track_count();
    harness.get_by_label("Delete the shown track").click();
    harness.run();
    assert_eq!(
        harness.state().document().unwrap().song().track_count(),
        before.saturating_sub(1)
    );
}

#[test]
fn the_mixer_header_deletes_the_shown_track_and_undo_brings_it_back() {
    let mut harness = app_with_multi_staff();
    let before = harness.state().document().unwrap().song().track_count();
    harness.get_by_label("Mixer view").click();
    harness.run();
    // The same header, with the same trash can beside the "+", in the mixer view.
    harness.get_by_label("Delete the shown track").click();
    harness.run();
    assert_eq!(
        harness.state().document().unwrap().song().track_count(),
        before.saturating_sub(1)
    );
    // The history makes deleting safe: undo puts the track back.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::Z);
    harness.run();
    assert_eq!(
        harness.state().document().unwrap().song().track_count(),
        before
    );
}

/// Snapshot options for a mixer: many thin meters and needles, whose edge pixels the GitHub
/// runner's software GPU anti-aliases a little differently (11 to 13 pixels past the 0.6
/// threshold, none past 1.5, measured on the master, drum-parts, plain, mute/solo and bus
/// snapshots): a colour tolerance of 2 (YIQ distance) per pixel, as for the EQ curve in
/// `test_app.rs`. A moved strip or border differs by far more.
fn meter_tolerance() -> egui_kittest::SnapshotOptions {
    egui_kittest::SnapshotOptions::new().threshold(2.0)
}

#[test]
fn only_a_track_the_modelled_strings_play_starts_with_a_lower_trim() {
    // The modelled strings' plucks are hot, so their track starts 6 dB lower before its
    // chain; a SoundFont track (the drum kit always) is already at its level.
    let mut harness = app_with_multi_staff();
    let (guitar, drums) = {
        let song = harness.state().document().unwrap().song();
        let guitar = song
            .tracks()
            .position(|track| {
                !track.is_percussion()
                    && track.instrument_kind() == gscore_model::InstrumentKind::Strings
            })
            .unwrap();
        let drums = song
            .tracks()
            .position(|track| track.is_percussion())
            .unwrap();
        (guitar, drums)
    };
    let trim = |harness: &Harness<'static, GuitarScoreApp>, track: usize| {
        harness
            .state()
            .playback()
            .trims()
            .iter()
            .find(|(sound, _)| *sound == (track, 0))
            .map(|&(_, db)| db)
            .unwrap()
    };
    harness.state_mut().set_modelled_guitars(true);
    harness.run();
    assert_eq!(trim(&harness, guitar), -6.0);
    assert_eq!(trim(&harness, drums), 0.0);
    // The SoundFont plays the guitar now: it starts at 0 dB too.
    harness.state_mut().set_modelled_guitars(false);
    harness.run();
    assert_eq!(trim(&harness, guitar), 0.0);
    assert_eq!(trim(&harness, drums), 0.0);
}

/// The tracks of the song's score views, as indices.
fn view_tracks(harness: &Harness<'static, GuitarScoreApp>) -> Vec<Vec<usize>> {
    harness
        .state()
        .document()
        .unwrap()
        .song()
        .score_views()
        .iter()
        .map(|view| view.tracks.iter().map(|entry| entry.track.get()).collect())
        .collect()
}

fn click(harness: &mut Harness<'static, GuitarScoreApp>, label: &str) {
    harness.get_by_label(label).click();
    harness.run();
}

/// Clicks a track's box in the score views window; the list beside it has its name too.
fn tick(harness: &mut Harness<'static, GuitarScoreApp>, label: &str) {
    harness
        .get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        // Also where the list has to be scrolled.
        .click_accesskit();
    harness.run();
}

#[test]
fn a_score_view_is_built_in_its_dialog_and_shown() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_multi_staff();
    view_menu(&mut harness, "All tracks");
    view_menu(&mut harness, "Views and layouts…");
    // A new view starts as the score shows now, and is shown.
    click(&mut harness, "Add a view");
    assert_eq!(view_tracks(&harness), [vec![0, 1, 2, 3, 4, 5]]);
    // Its name is selected: typing replaces it at once.
    harness.run();
    harness.get_by_label("Name").type_text("Band");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let song = harness.state().document().unwrap().song().clone();
    assert_eq!(song.score_views()[0].name, "Band");
    // Three guitars out, the drums above the bass: the score follows each step.
    tick(&mut harness, "2. Rhythm Guitar");
    tick(&mut harness, "3. Crunch Guitar");
    tick(&mut harness, "4. Crunch Guitar");
    assert_eq!(view_tracks(&harness), [vec![0, 4, 5]]);
    click(&mut harness, "Move 6. Drumkit up");
    assert_eq!(view_tracks(&harness), [vec![0, 5, 4]]);
    assert_eq!(harness.state().score_tracks(), [0, 5, 4]);
    // Named as typed, when the field is left.
    harness.get_by_label("Name").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    harness.get_by_label("Name").type_text("Rhythm section");
    harness.run();
    harness.key_press(Key::Enter);
    harness.run();
    let song = harness.state().document().unwrap().song().clone();
    assert_eq!(song.score_views()[0].name, "Rhythm section");
    park_pointer(&mut harness);
    harness.snapshot("score_views_dialog");
    // A button that is switched off says what it does and why it is off.
    let at = harness
        .get_by_label("Move 1. Clean Guitar up")
        .rect()
        .center();
    harness.hover_at(at);
    harness.run_steps(4);
    let why = "Move the track up in this view\nIt is the first one";
    assert!(harness.query_by_label(why).is_some());
    park_pointer(&mut harness);
    // Its row copies it, and deletes it while another view is chosen.
    let names = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<String> {
        let views = harness.state().document().unwrap().song().score_views();
        views.into_iter().map(|view| view.name).collect()
    };
    click(&mut harness, "Duplicate Rhythm section");
    assert_eq!(names(&harness), ["Rhythm section", "Rhythm section copy"]);
    click(&mut harness, "Delete Rhythm section");
    assert_eq!(names(&harness), ["Rhythm section copy"]);
    assert_eq!(harness.state().score_tracks(), [0, 5, 4]);
    click(&mut harness, "Delete Rhythm section copy");
    assert_eq!(harness.state().score_tracks(), [0, 1, 2, 3, 4, 5]);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for _ in 0..3 {
        let _ = editor.undo().unwrap();
    }
    harness.run();
    // Its row is below those in sight.
    harness.get_by_label("Rhythm section").scroll_to_me();
    harness.run_steps(8);
    click(&mut harness, "Rhythm section");
    // Each change is one undo step.
    click(&mut harness, "Edit");
    harness.get_by_label_contains("Undo Ctrl+Z").click();
    harness.run();
    assert_eq!(
        harness.state().document().unwrap().song().score_views()[0].name,
        "Band"
    );
    assert_eq!(view_tracks(&harness), [vec![0, 5, 4]]);

    // All tracks is Guitar Pro's view: switching a track off there hides it from it.
    harness
        .get_all_by_label("All tracks")
        .next()
        .expect("the dialog's entry")
        .click_accesskit();
    harness.run();
    harness.run();
    tick(&mut harness, "6. Drumkit");
    let shown: Vec<bool> = harness
        .state()
        .document()
        .unwrap()
        .song()
        .tracks()
        .map(|track| track.is_visible())
        .collect();
    assert_eq!(shown, [true, true, true, true, true, false]);
    assert_eq!(harness.state().score_tracks(), [0, 1, 2, 3, 4]);
}

/// The tab bar's choice of view: an eye before the view's name; the views, then what the
/// score leaves out (empty staves, runs of rests), then the views dialog.
#[test]
fn the_view_choice_holds_the_views_and_the_score_switches() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_multi_staff();
    click(&mut harness, "Score view");
    park_pointer(&mut harness);
    harness.snapshot("score_view_choice");
    use egui::accesskit::Role;
    // The tracks are one choice, the switches each their own.
    for (role, label) in [
        (Role::RadioButton, "One track"),
        (Role::RadioButton, "All tracks"),
        (Role::CheckBox, "Hide empty staves"),
        (Role::CheckBox, "Multi-bar rests"),
    ] {
        assert!(harness.query_by_role_and_label(role, label).is_some());
    }
    assert!(harness.state().view().multi_bar_rests, "on by default");
    click(&mut harness, "Multi-bar rests");
    assert!(!harness.state().view().multi_bar_rests);
    assert!(!harness.state().settings().multi_bar_rests, "remembered");
    click(&mut harness, "Multi-bar rests");
    assert!(harness.state().view().multi_bar_rests);
    click(&mut harness, "All tracks");
    assert_eq!(harness.state().score_tracks(), [0, 1, 2, 3, 4, 5]);
}

/// The song grid's eyes act on the score's view: with all tracks, Guitar Pro's eye (saved
/// in the file); with one track, the track shown.
#[test]
fn the_grids_eyes_act_on_the_current_view() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_multi_staff();
    view_menu(&mut harness, "All tracks");
    click(&mut harness, "Show Drumkit in the score view");
    let visible: Vec<bool> = harness
        .state()
        .document()
        .unwrap()
        .song()
        .tracks()
        .map(|track| track.is_visible())
        .collect();
    assert_eq!(visible, [true, true, true, true, true, false]);
    assert_eq!(harness.state().score_tracks(), [0, 1, 2, 3, 4]);
    park_pointer(&mut harness);
    harness.snapshot("grid_eyes");
    // Back on: the drums are shown again.
    click(&mut harness, "Show Drumkit in the score view");
    assert_eq!(harness.state().score_tracks(), [0, 1, 2, 3, 4, 5]);
    // With one track, an eye shows that track.
    view_menu(&mut harness, "One track");
    click(&mut harness, "Show Electric Bass in the score view");
    assert_eq!(harness.state().score_tracks(), [4]);
}

/// The song grid's track column is wider by default and follows its edge when dragged; the
/// width is kept in the settings.
#[test]
fn the_track_column_is_dragged_wider_at_its_edge() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with_multi_staff();
    let before = harness.state().view().grid_track_column();
    assert!((before - 460.0).abs() < 0.5, "{before}");
    let from = harness.get_by_label("Track column width").rect().center();
    harness.drag_at(from);
    harness.step();
    let to = from + egui::vec2(100.0, 0.0);
    harness.hover_at(to);
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    let after = harness.state().view().grid_track_column();
    assert!((after - 560.0).abs() < 2.0, "{after}");
    assert!((harness.state().settings().grid_track_column - after).abs() < 0.5);
    park_pointer(&mut harness);
    harness.snapshot("grid_wide_track_column");
}

#[test]
fn the_menus_open_their_pages_in_the_same_panel() {
    let _gpu = common::lock_gpu();
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .wgpu()
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run();
    harness.get_by_label("File").click();
    harness.run();
    park_pointer(&mut harness);
    harness.snapshot("menu_file");
    harness.get_by_label("Export").click();
    harness.run();
    park_pointer(&mut harness);
    harness.snapshot("menu_file_export");
    assert!(
        harness.query_by_label("Share Link…").is_some(),
        "the Export page"
    );
    harness.get_by_label("Back from Export").click();
    harness.run();
    assert!(
        harness.query_by_label("Save All Ctrl+Alt+S").is_some(),
        "back on File"
    );
    harness.key_press(Key::Escape);
    harness.run();
    harness.get_by_label("View").click();
    harness.run();
    park_pointer(&mut harness);
    harness.snapshot("menu_view");
    harness.key_press(Key::Escape);
    harness.run();
    harness.get_by_label("File").click();
    harness.run();
    harness.get_by_label_contains("Settings…").click();
    harness.run();
    park_pointer(&mut harness);
    harness.snapshot("settings_window");
}
