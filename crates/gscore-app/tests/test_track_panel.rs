//! The track panel (preset colors, the staves choice, note-name tuning), the song grid's
//! action bar (add, move, mute all, solo all) and master row, and jumping during playback
//! from the page or the grid.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects
)]
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use gscore_app::GuitarScoreApp;
use gscore_model::{MasterMix, Song, TrackIndex, TrackStaves};

mod common;

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

fn app_with(file: &str) -> Harness<'static, GuitarScoreApp> {
    let file = testdata(file);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 1100.0))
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

/// The name of the saved tone [`app_with_saved_tone`] brings.
const SAVED_TONE: &str = "My Lead";

/// The app with `file` open and one saved tone ([`SAVED_TONE`], electric strings with an
/// amp) in its settings, so the pickers have a tone to choose whatever the built-in
/// library holds.
fn app_with_saved_tone(file: PathBuf) -> Harness<'static, GuitarScoreApp> {
    app_with_saved_tones(
        file,
        serde_json::json!([{
            "name": SAVED_TONE,
            "kind": "electric",
            "sound": { "level": 0.3, "pick_position": 0.33 },
            "chain": { "blocks": [{ "choice": "amp" }, {}, {}, {}, {}] },
            "engine": "electric",
        }]),
    )
}

/// The app with `file` open and `presets` (a JSON list) as its saved tones.
fn app_with_saved_tones(
    file: PathBuf,
    presets: serde_json::Value,
) -> Harness<'static, GuitarScoreApp> {
    let count = presets.as_array().map_or(0, Vec::len);
    let settings: gscore_app::Settings =
        serde_json::from_value(serde_json::json!({ "string_presets": presets }))
            .expect("the settings");
    assert_eq!(settings.string_presets.len(), count);
    app_with_settings(file, settings)
}

/// The app with `file` open and `settings`.
fn app_with_settings(
    file: PathBuf,
    settings: gscore_app::Settings,
) -> Harness<'static, GuitarScoreApp> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 1100.0))
        .build_eframe(|cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                Some(file),
                gscore_app::Keymap::default(),
                None,
                settings,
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
    harness
}

fn song(harness: &Harness<'static, GuitarScoreApp>) -> Song {
    harness.state().document().unwrap().song().clone()
}

fn undo(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
}

#[test]
fn a_preset_color_and_the_staves_are_one_click_each() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let track = TrackIndex::new(0);
    let before = song(&harness).track(track).unwrap().color();

    harness.get_by_label("Track color").click();
    harness.run();
    harness.get_by_label("Color Blue").click();
    harness.run();
    assert_eq!(
        song(&harness).track(track).unwrap().color().rgb(),
        0x1E_88E5
    );
    undo(&mut harness);
    assert_eq!(song(&harness).track(track).unwrap().color(), before);

    harness.get_by_label("Tablature").click();
    harness.run();
    assert_eq!(
        song(&harness).track(track).unwrap().staves(),
        TrackStaves::NOTATION_ONLY
    );
    harness.get_by_label("Slash notation").click();
    harness.run();
    assert_eq!(
        song(&harness).track(track).unwrap().staves(),
        TrackStaves::NOTATION_AND_SLASH
    );
    harness.get_by_label("Standard notation").click();
    harness.run();
    assert_eq!(
        song(&harness).track(track).unwrap().staves(),
        TrackStaves::SLASH_ONLY
    );
}

/// Every track with standard notation is put on a grand staff with one click and back with
/// another: a guitar by mistake, too.
#[test]
fn every_track_is_put_on_a_grand_staff_and_back() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let track = TrackIndex::new(0);
    let staves = |harness: &Harness<'static, GuitarScoreApp>| {
        song(harness).track(track).unwrap().staff_count()
    };
    let before = song(&harness);
    harness.get_by_label("Grand staff").click();
    harness.run();
    assert_eq!(staves(&harness), 2);
    // Each staff shows what the track did: here standard notation and a tab.
    harness.snapshot("track_panel_grand_staff");
    let shown =
        |harness: &Harness<'static, GuitarScoreApp>| song(harness).track(track).unwrap().staves();
    assert_eq!(shown(&harness), before.track(track).unwrap().staves());
    // The screen view has no paper margin: the brace still fits.
    let page = harness.state().view().score_view;
    harness.state_mut().view_mut().score_view = gscore_app::ScoreView::ScreenVertical;
    harness.run();
    harness.snapshot("grand_staff_screen_view");
    harness.state_mut().view_mut().score_view = page;
    harness.run();
    harness.get_by_label("Tablature").click();
    harness.run();
    assert_eq!(shown(&harness), TrackStaves::NOTATION_ONLY);
    undo(&mut harness);
    // The one that is on stays on.
    harness.get_by_label("Grand staff").click();
    harness.run();
    assert_eq!(staves(&harness), 2);
    undo(&mut harness);
    assert_eq!(staves(&harness), 1);
    harness.get_by_label("Grand staff").click();
    harness.run();
    harness.get_by_label("Single staff").click();
    harness.run();
    assert_eq!(staves(&harness), 1);
    let after = song(&harness);
    assert_eq!(gscore_model::differences(&before, &after), Vec::new());
}

#[test]
fn drums_and_tabs_alone_have_no_grand_staff() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let off = |harness: &Harness<'static, GuitarScoreApp>| {
        ["Single staff", "Grand staff"].map(|label| {
            let tile = harness.get_by_label(label);
            tile.accesskit_node().is_disabled()
        })
    };
    assert_eq!(off(&harness), [false; 2]);
    harness.get_by_label("Standard notation").click();
    harness.run();
    assert_eq!(off(&harness), [true; 2], "tablature alone");
    harness.get_by_label("Grand staff").click();
    harness.run();
    let staves = song(&harness)
        .track(TrackIndex::new(0))
        .unwrap()
        .staff_count();
    assert_eq!(staves, 1);
    harness.get_by_label("Standard notation").click();
    harness.run();
    assert_eq!(off(&harness), [false; 2]);
    let command = gscore_edit::parse_line("set_track_drums track=1 drums=true");
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let _ = editor.execute_command(command.unwrap().unwrap()).unwrap();
    harness.run();
    assert_eq!(off(&harness), [true; 2], "drums");
}

/// A tab's stems always hang below it, as in Guitar Pro.
#[test]
fn stems_are_turned_only_where_standard_notation_shows_them() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let off = |harness: &Harness<'static, GuitarScoreApp>, label| {
        harness.get_by_label(label).accesskit_node().is_disabled()
    };
    assert!(!off(&harness, "Stem up"));
    // Tablature alone is left.
    harness.get_by_label("Standard notation").click();
    harness.run();
    assert_eq!(
        song(&harness).track(TrackIndex::new(0)).unwrap().staves(),
        TrackStaves::TAB_ONLY
    );
    assert!(off(&harness, "Stem up") && off(&harness, "Stem down"));
    assert!(!off(&harness, "Break beam"));
    harness.get_by_label("Standard notation").click();
    harness.run();
    assert!(!off(&harness, "Stem down"));
}

#[test]
fn strings_are_tuned_by_note_name() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let pitch = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = song(harness);
        let tuning = song
            .track(TrackIndex::new(0))
            .unwrap()
            .tuning()
            .unwrap()
            .unwrap();
        tuning[0].pitch.to_string()
    };
    // DADGAD: string 1 is D4, shown by its name.
    assert_eq!(pitch(&harness), "D4");
    harness.get_by_label("Tuning: DADGAD…").click();
    harness.run();
    harness.get_by_label("String 1 note");
    // String 1's step-up button (the toolbar's small split pair is used here too).
    harness.get_by_label("String 1 a semitone higher").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(pitch(&harness), "D#4");
    // No common tuning any more: shown by its notes, lowest string first.
    harness.get_by_label("Tuning: D A D G A D#…");
}

#[test]
fn the_action_bar_adds_moves_mutes_and_solos_tracks() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    harness.get_by_label("New track").click();
    harness.run();
    assert_eq!(song(&harness).track_count(), 1, "the popup comes first");
    // An instrument gives the track its name.
    harness.get_by_label("Instruments: Bass").click();
    harness.run();
    harness.get_by_label("Create track").click();
    harness.run();
    assert_eq!(song(&harness).track_count(), 2);
    assert_eq!(harness.state().shown_track(), 1, "the new track is shown");

    let name = |harness: &Harness<'static, GuitarScoreApp>, index| {
        song(harness)
            .track(TrackIndex::new(index))
            .unwrap()
            .name()
            .to_owned()
    };
    let new_name = name(&harness, 1);
    harness.get_by_label("Move track up").click();
    harness.run();
    assert_eq!(name(&harness, 0), new_name);
    assert_eq!(
        harness.state().shown_track(),
        0,
        "the moved track stays shown"
    );

    // The Master row is the score's source: its mute silences the score's notes without
    // touching the tracks' own mute and solo, and one undo step brings it back.
    let score_muted = |harness: &Harness<'static, GuitarScoreApp>| {
        song(harness)
            .media_state()
            .is_some_and(|json| json.contains("\"song_muted\":true"))
    };
    harness.get_by_label("Mute score").click();
    harness.run();
    assert!(score_muted(&harness));
    assert!(
        song(&harness).tracks().all(|track| !track.is_muted()),
        "the tracks keep their own mute state"
    );
    harness.get_by_label("Mute score").click();
    harness.run();
    assert!(!score_muted(&harness));
    undo(&mut harness);
    assert!(score_muted(&harness), "one undo step for the score's mute");

    // The score's solo has nothing to silence without media, so it is greyed.
    harness.get_by_label("Solo score");
}

#[test]
fn the_master_row_sets_the_volume_of_all_tracks() {
    let mut harness = app_with("basic/note_lengths.gp");
    // The file has Guitar Pro's default master, which leaves every track as it is.
    let before = song(&harness).master_mix();
    assert_eq!(before, MasterMix::default());
    harness
        .get_by_label("Master volume")
        .set_value_accesskit(64.0);
    harness.run();
    assert_eq!(song(&harness).master_mix().volume, 64);
    let played = song(&harness).played_sound(TrackIndex::new(0)).unwrap();
    let own = song(&harness).track_sound(TrackIndex::new(0)).unwrap();
    assert_eq!(
        u16::from(played.volume),
        u16::from(own.volume) * 64 / u16::from(gscore_model::MASTER_UNITY)
    );
    undo(&mut harness);
    assert_eq!(song(&harness).master_mix(), before);
    assert_eq!(
        harness
            .get_by_label("Master volume")
            .accesskit_node()
            .numeric_value(),
        Some(f64::from(gscore_model::MASTER_UNITY))
    );
}

/// Starts playback to ALSA's silent "Midi Through" port; false (test skipped) without one.
fn start_playing(harness: &mut Harness<'static, GuitarScoreApp>) -> bool {
    const THROUGH: &str = "Midi Through";
    let playback = harness.state_mut().playback_mut();
    let port = playback.refresh_ports().ok().and_then(|()| {
        playback
            .ports()
            .iter()
            .find(|p| p.contains(THROUGH))
            .cloned()
    });
    let Some(port) = port else {
        eprintln!("skipped: no \"{THROUGH}\" MIDI port");
        return false;
    };
    harness.state_mut().playback_mut().choose_port(Some(port));
    harness.get_by_label("Play").click();
    harness.step();
    let started = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Playing {
        assert!(started.elapsed() < Duration::from_secs(5), "did not start");
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// The first beat of `measure` in track 1.
fn measure_start(measure: usize) -> gscore_model::BeatPosition {
    gscore_model::BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: gscore_model::MeasureIndex::new(measure),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(0),
    }
}

/// Waits until playback has reached `at` (the player seeks on its own thread).
fn wait_for_position(harness: &Harness<'static, GuitarScoreApp>, at: gscore_model::BeatPosition) {
    let song = song(harness);
    let tick = harness
        .state()
        .playback()
        .sequence()
        .unwrap()
        .tick_of(&song, at)
        .unwrap();
    let jumped = Instant::now();
    while harness.state().playback().position() < tick {
        assert!(jumped.elapsed() < Duration::from_secs(5), "did not jump");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Playing,
        "it plays on from there"
    );
}

#[test]
fn jumping_while_playing_moves_the_playback_position() {
    let mut harness = app_with("basic/note_lengths.gp");
    if !start_playing(&mut harness) {
        return;
    }
    let song = song(&harness);
    let target = measure_start(song.measure_count() - 1);
    harness
        .state_mut()
        .playback_mut()
        .jump_to(&song, target)
        .unwrap();
    wait_for_position(&harness, target);
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn a_click_in_the_song_grid_while_playing_jumps_there() {
    let mut harness = app_with("basic/note_lengths.gp");
    if !start_playing(&mut harness) {
        return;
    }
    // The third measure, first track: 24 px square cells under a 26 px ruler.
    let rect = harness.get_by_label("Song grid").rect();
    let pos = rect.left_top() + egui::vec2(24.0 * 2.0 + 12.0, 12.0);
    harness.hover_at(pos);
    harness.drag_at(pos);
    harness.drop_at(pos);
    harness.step();
    wait_for_position(&harness, measure_start(2));
    harness.state_mut().playback_mut().stop().unwrap();
}

#[test]
fn the_eq_curve_handles_move_the_bands() {
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    // The knobs stand in columns, low cut, the four bands, high cut.
    for label in [
        "Low cut", "1 Freq", "1 Gain", "2 Freq", "2 Gain", "2 Q", "4 Freq", "4 Gain", "High cut",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "{label}"
        );
    }
    let block_index = first.saturating_sub(1);
    let chain_block = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .tone(0, 26, StringKind::Electric)
            .chain
            .blocks
            .get(block_index)
            .cloned()
    };
    let before = chain_block(&harness).expect("the EQ block");
    // Band 2's handle, dragged right and up: its frequency and gain both move.
    let handle = harness.get_by_label("Band 2 handle").rect().center();
    harness.hover_at(handle);
    harness.run();
    harness.drag_at(handle);
    harness.step();
    harness.hover_at(handle + egui::vec2(40.0, -20.0));
    harness.step();
    harness.drop_at(handle + egui::vec2(40.0, -20.0));
    harness.run();
    let after = chain_block(&harness).expect("the EQ block");
    assert!(
        after.eq_band_freq[1] > before.eq_band_freq[1] * 1.1,
        "the frequency moved: {} against {}",
        after.eq_band_freq[1],
        before.eq_band_freq[1]
    );
    assert!(
        after.eq_band_gain[1] > before.eq_band_gain[1] + 2.0,
        "the gain moved: {} against {}",
        after.eq_band_gain[1],
        before.eq_band_gain[1]
    );
}

#[test]
fn the_outer_bands_switch_between_shelf_and_bell() {
    use gscore_app::chain_settings::BandShapeSetting;
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    let block_index = first.saturating_sub(1);
    let shapes = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .tone(0, 26, StringKind::Electric)
            .chain
            .blocks
            .get(block_index)
            .map(|block| block.eq_band_shape)
            .expect("the EQ block")
    };
    assert_eq!(shapes(&harness)[0], BandShapeSetting::LowShelf);
    assert_eq!(shapes(&harness)[3], BandShapeSetting::HighShelf);
    // A shelf has no width; a bell brings its Q knob.
    assert!(harness.query_all_by_label("1 Q").next().is_none());
    // Band 1's buttons come first on the board.
    harness
        .query_all_by_label("Bell")
        .next()
        .expect("band 1's Bell button")
        .click();
    harness.run();
    assert_eq!(shapes(&harness)[0], BandShapeSetting::Bell);
    assert!(
        harness.query_all_by_label("1 Q").next().is_some(),
        "the bell's width"
    );
    harness
        .query_all_by_label("Shelf")
        .next()
        .expect("band 1's Shelf button")
        .click();
    harness.run();
    assert_eq!(shapes(&harness)[0], BandShapeSetting::LowShelf);
    assert!(harness.query_all_by_label("1 Q").next().is_none());
    // Band 4's are the second pair.
    harness
        .query_all_by_label("Bell")
        .nth(1)
        .expect("band 4's Bell button")
        .click();
    harness.run();
    assert_eq!(shapes(&harness)[3], BandShapeSetting::Bell);
    assert!(harness.query_all_by_label("4 Q").next().is_some());
    harness
        .query_all_by_label("Shelf")
        .nth(1)
        .expect("band 4's Shelf button")
        .click();
    harness.run();
    assert_eq!(shapes(&harness)[3], BandShapeSetting::HighShelf);
    assert!(harness.query_all_by_label("4 Q").next().is_none());
}

/// Ctrl+Z and Ctrl+Y work while the Sound chain window is in front, also right after a
/// click in it.
#[test]
fn the_undo_keys_work_in_the_sound_chain_window() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run();
    let reverb = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .query_by_label(&format!("Block {first}: Reverb"))
            .is_some()
    };
    assert!(reverb(&harness));
    // Adding the effect selected it. Its next click must open the picker.
    harness
        .get_by_label(&format!("Block {first}: Reverb"))
        .click();
    harness.run();
    harness.get_by_label("Replace Reverb with");
    harness.key_press(egui::Key::Escape);
    harness.run();
    undo(&mut harness);
    harness.run();
    assert!(!reverb(&harness), "Ctrl+Z takes the block out");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    harness.run();
    assert!(reverb(&harness), "Ctrl+Y puts it back");
}

#[test]
fn a_chain_change_is_an_undo_step_and_marks_the_song_modified() {
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // The track starts from its program's default, with no song tone.
    harness.get_by_label("Built-in tone").click();
    harness.run();
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run();
    let block_index = first.saturating_sub(1);
    // The edit became the song's own tone.
    let own = harness
        .state()
        .document()
        .unwrap()
        .song()
        .track(TrackIndex::new(0))
        .and_then(|track| track.sound_state().map(str::to_owned))
        .expect("the chain is kept with the song");
    assert!(own.contains("\"tone\""), "{own}");

    let chain_mix = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .tone(0, 26, StringKind::Electric)
            .chain
            .blocks
            .get(block_index)
            .map(|block| block.mix)
            .expect("the Reverb block")
    };
    let before = chain_mix(&harness);
    let undo_depth = harness.state().document().unwrap().editor().undo_depth();
    // One drag of the Reverb's Mix knob is one undo step.
    let knob = harness
        .query_all_by_label("Mix")
        .find(|node| node.rect().center().x < 700.0)
        .expect("the Reverb's Mix knob")
        .rect()
        .center();
    harness.hover_at(knob);
    harness.run();
    harness.drag_at(knob);
    harness.step();
    for step in 1..=10 {
        harness.hover_at(knob + egui::vec2(0.0, -6.0 * step as f32));
        harness.step();
    }
    harness.drop_at(knob + egui::vec2(0.0, -60.0));
    harness.run();
    let after = chain_mix(&harness);
    assert!((after - before).abs() > 0.01, "{before} to {after}");
    assert_eq!(
        harness.state().document().unwrap().editor().undo_depth(),
        undo_depth.saturating_add(1),
        "one undo step for the whole drag"
    );
    assert!(
        harness.state().document().unwrap().is_dirty(),
        "the chain change marks the song modified"
    );

    // Undo takes the knob back, redo moves it again.
    let undo = |harness: &mut Harness<'static, GuitarScoreApp>| {
        harness
            .state_mut()
            .document_mut()
            .unwrap()
            .editor_mut()
            .undo()
            .expect("undo");
    };
    undo(&mut harness);
    harness.run();
    assert!((chain_mix(&harness) - before).abs() < 1e-6);
    assert!(
        harness.state().document().unwrap().is_dirty(),
        "the block added before the drag is still an unsaved edit"
    );
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .redo()
        .expect("redo");
    harness.run();
    assert!((chain_mix(&harness) - after).abs() < 1e-6);
}

#[test]
fn a_block_and_a_chain_are_copied_between_tracks_and_a_drum_part() {
    use gscore_app::chain_settings::{BlockChoice, ChainSetting};
    use gscore_play::StringKind;

    let mut harness = app_with("basic/multi_staff.gp");
    // Track 0: an EQ in its first empty place, with a lifted bell so the copy is visible.
    open_sound_chain(&mut harness);
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    harness.get_by_label("2 Gain value").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("2 Gain value").type_text("7.0");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    context_click(&mut harness, &format!("Block {first}: EQ"));
    harness.get_by_label("Copy block").click();
    harness.run();

    // Another track pastes the block into its first empty place.
    harness.state_mut().set_shown_track(2);
    harness.run();
    open_sound_chain(&mut harness);
    let second = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {second}: +")).click();
    harness.run();
    harness.get_by_label("Paste block").click();
    harness.run();
    let pasted = harness
        .state()
        .playback()
        .tone(2, 30, StringKind::Electric)
        .chain
        .blocks
        .get(second.saturating_sub(1))
        .cloned()
        .expect("the pasted place");
    assert_eq!(pasted.choice, BlockChoice::Eq);
    assert!((pasted.eq_band_gain[1] - 7.0).abs() < 1e-6);
    assert!(
        harness.state().document().unwrap().is_dirty(),
        "pasting a block marks the song modified"
    );

    // Copy the whole chain of this track (the header's copy menu), and paste it into a drum
    // part (the header's paste puts in what was copied).
    harness.get_by_label("Copy").click();
    harness.run();
    harness.get_by_label("Copy chain").click();
    harness.run();
    let copied_chain: ChainSetting = harness
        .state()
        .playback()
        .tone(2, 30, StringKind::Electric)
        .chain;
    harness.state_mut().set_shown_track(5);
    harness.run();
    open_sound_chain(&mut harness);
    harness.get_by_label("Kick").click();
    harness.run();
    harness.get_by_label("Paste").click();
    harness.run();
    let kick = drum_part_chain(&harness, "kick").expect("the Kick's chain");
    assert_eq!(kick, copied_chain, "the whole chain came over");

    // Undo takes the part's chain back to empty.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .undo()
        .expect("undo");
    harness.run();
    assert!(drum_part_chain(&harness, "kick").is_none_or(|chain| {
        chain
            .blocks
            .iter()
            .all(|block| block.choice == BlockChoice::Empty)
    }));
}

/// The Sound chain window's Tone dropdown.
fn tone_combo<'a>(harness: &'a Harness<'_, GuitarScoreApp>) -> egui_kittest::Node<'a> {
    harness
        .query_all_by_label("Tone")
        .find(|node| node.accesskit_node().role() == egui::accesskit::Role::ComboBox)
        .expect("the tone dropdown")
}

/// Right-clicks the node with `label`, opening its context menu.
fn context_click(harness: &mut Harness<'static, GuitarScoreApp>, label: &str) {
    let rect = harness.get_by_label(label).rect();
    harness.hover_at(rect.center());
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: rect.center(),
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();
}

#[test]
fn clicking_the_selected_effect_offers_replacements_and_right_click_keeps_its_actions() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let amp = "Block 1: Amp";
    harness.get_by_label("Block 2: Cab").click();
    harness.run();
    harness.get_by_label(amp).click();
    harness.run();
    assert!(harness.query_by_label("Replace Amp with").is_none());
    harness.get_by_label(amp).click();
    harness.run();
    harness.get_by_label("Replace Amp with");
    harness.get_by_label("EQ");
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label(amp);
    harness.get_by_label(amp).click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    harness.get_by_label("Block 1: EQ");
    // The replacement is already selected, so a single click opens its picker too.
    harness.get_by_label("Block 1: EQ").click();
    harness.run();
    harness.get_by_label("Replace EQ with");
    harness.key_press(egui::Key::Escape);
    harness.run();
    undo(&mut harness);
    harness.run();
    harness.get_by_label(amp);
    context_click(&mut harness, amp);
    harness.get_by_label("Copy block");
    harness.get_by_label("Bypass").click();
    harness.run();
    assert!(harness.query_all_by_label("Copy block").next().is_none());
    context_click(&mut harness, amp);
    harness.get_by_label("Hear it again").click();
    harness.run();
    context_click(&mut harness, amp);
    harness.get_by_label("Bypass");
}

#[test]
fn an_empty_block_pastes_from_its_context_menu() {
    let mut harness = app_with("basic/multi_staff.gp");
    open_sound_chain(&mut harness);
    // Copy a block from the first empty place.
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    context_click(&mut harness, &format!("Block {first}: EQ"));
    harness.get_by_label("Copy block").click();
    harness.run();
    // A right-click on the next empty place offers the copied block, as a filled block's
    // own menu does.
    let next = empty_block_index(&harness);
    assert_ne!(next, first);
    context_click(&mut harness, &format!("Block {next}: +"));
    harness.get_by_label("Paste block").click();
    harness.run();
    harness.get_by_label(&format!("Block {next}: EQ"));
}

/// Presses and releases the primary button `times` times at `at`, all in one frame (as a
/// quick double click arrives).
fn click_at(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2, times: usize) {
    harness.hover_at(at);
    for _ in 0..times {
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }
    harness.run();
}

/// The mixing level of the Kick in the drum track's sound payload (the sixth track of
/// `multi_staff.gp`); a level left out of the payload is unity.
fn kick_level(harness: &Harness<'static, GuitarScoreApp>) -> u8 {
    let json = harness
        .state()
        .document()
        .unwrap()
        .song()
        .track(TrackIndex::new(5))
        .and_then(|track| track.sound_state())
        .expect("the drum track's sound");
    let value: serde_json::Value = serde_json::from_str(json).unwrap();
    value
        .get("drum_parts")
        .and_then(serde_json::Value::as_array)
        .and_then(|parts| {
            parts
                .iter()
                .find(|part| part.get("part").and_then(serde_json::Value::as_str) == Some("kick"))
        })
        .and_then(|kick| kick.get("level").and_then(serde_json::Value::as_u64))
        .map_or(127, |level| u8::try_from(level).unwrap_or(127))
}

/// A double click resets a drum part's fader to 0 dB too, as one undo step.
#[test]
fn a_double_click_on_a_drum_parts_fader_resets_it_to_0_db() {
    let mut harness = app_with("basic/multi_staff.gp");
    harness.state_mut().set_shown_track(5);
    harness.get_by_label("Mixer view").click();
    harness.run();
    harness.get_by_label("Show the drum parts").click();
    harness.run();
    let fader = harness.get_by_label("Kick level").rect();
    // A single click well below unity, then past the double-click window.
    click_at(&mut harness, fader.center(), 1);
    harness.run_steps(2);
    let lowered = kick_level(&harness);
    assert!(lowered < 127, "the click turned the Kick down ({lowered})");

    click_at(&mut harness, fader.center(), 2);
    assert_eq!(kick_level(&harness), 127, "the Kick's fader did not reset");

    // One undo step for the double click, back to where it started.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .undo()
        .expect("undo");
    harness.run();
    assert_eq!(
        kick_level(&harness),
        lowered,
        "one undo step for the double click"
    );
}

/// A drum part's own chain in the drum track's sound payload (the sixth track of
/// `multi_staff.gp`).
fn drum_part_chain(
    harness: &Harness<'static, GuitarScoreApp>,
    id: &str,
) -> Option<gscore_app::chain_settings::ChainSetting> {
    let document = harness.state().document()?;
    let json = document.song().track(TrackIndex::new(5))?.sound_state()?;
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let part = value
        .get("drum_parts")?
        .as_array()?
        .iter()
        .find(|part| part.get("part").and_then(serde_json::Value::as_str) == Some(id))?;
    serde_json::from_value(part.get("chain")?.clone()).ok()
}

#[test]
fn a_block_is_dragged_onto_another_tracks_mixer_strip() {
    let mut harness = app_with("basic/multi_staff.gp");
    open_sound_chain(&mut harness);
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    let source = harness
        .get_by_label(&format!("Block {first}: EQ"))
        .rect()
        .center();
    // The other track's strip is in the mixer; the floating chain window leaves it visible.
    harness.get_by_label("Mixer view").click();
    harness.run();
    let target = harness
        .get_by_label("Track 2: Rhythm Guitar")
        .rect()
        .center();
    let state = |harness: &Harness<'static, GuitarScoreApp>, track: usize| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(TrackIndex::new(track))
            .and_then(|track| track.sound_state().map(str::to_owned))
    };
    let before = state(&harness, 1);
    harness.hover_at(source);
    harness.run();
    harness.drag_at(source);
    harness.step();
    harness.hover_at(source + egui::vec2(24.0, 0.0));
    harness.step();
    harness.hover_at(target);
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: target,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    let dropped = state(&harness, 1).expect("the track has a chain now");
    assert!(dropped.contains("\"choice\":\"eq\""), "{dropped}");
    assert!(
        state(&harness, 0).is_some_and(|state| state.contains("\"choice\":\"eq\"")),
        "the source block stays (the drag copies it)"
    );
    // The drop is one undoable edit.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .undo()
        .expect("undo");
    harness.run();
    assert_eq!(state(&harness, 1), before);
}

#[test]
fn a_block_is_dragged_from_one_drum_part_to_another() {
    use gscore_app::chain_settings::BlockChoice;

    let mut harness = app_with("basic/multi_staff.gp");
    harness.state_mut().set_shown_track(5);
    harness.run();
    // The SoundFont's kit: its parts start without effects.
    harness.get_by_label("MIDI synth").click();
    harness.run();
    open_sound_chain(&mut harness);
    harness.get_by_label("Kick").click();
    harness.run();
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run();
    let source = harness
        .get_by_label(&format!("Block {first}: EQ"))
        .rect()
        .center();
    let target = harness.get_by_label("Snare").rect().center();
    harness.hover_at(source);
    harness.run();
    harness.drag_at(source);
    harness.step();
    harness.hover_at(source + egui::vec2(24.0, 0.0));
    harness.step();
    harness.hover_at(target);
    harness.step();
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: target,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
    let snare = drum_part_chain(&harness, "snare").expect("the Snare's chain");
    assert_eq!(
        snare
            .blocks
            .get(first.saturating_sub(1))
            .map(|block| block.choice),
        Some(BlockChoice::Eq),
        "the block went into the Snare's first free place"
    );
    assert!(
        drum_part_chain(&harness, "kick").is_some_and(|kick| kick
            .blocks
            .iter()
            .any(|block| block.choice == BlockChoice::Eq)),
        "the Kick keeps its block (the drag copies it)"
    );
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .undo()
        .expect("undo");
    harness.run();
    assert!(
        drum_part_chain(&harness, "snare").is_none_or(|snare| snare
            .blocks
            .iter()
            .all(|block| block.choice != BlockChoice::Eq)),
        "the drop is one undoable edit"
    );
}

#[test]
fn strike_and_tone_knobs_grey_while_recorded_plucks_play() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    let disabled = |harness: &Harness<'_, GuitarScoreApp>, label: &str| {
        // The knob (a slider), not a menu or a heading of the same name.
        harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() == egui::accesskit::Role::Slider)
            .unwrap_or_else(|| panic!("no {label} knob"))
            .accesskit_node()
            .is_disabled()
    };
    // The electric guitar plays its recorded pick: the picking knobs do nothing for picked
    // notes, the palm's still work.
    click_in_chain(&harness, "Strike");
    harness.run();
    harness.get_by_label_contains("Recorded plucks play the picked notes");
    for knob in [
        "Pick position",
        "Hardness",
        "Roundness",
        "Pick noise",
        "Attack pitch",
    ] {
        assert!(disabled(&harness, knob), "{knob}");
    }
    for knob in ["Palm mute", "Palm bridge"] {
        assert!(!disabled(&harness, knob), "{knob}");
    }
    harness.snapshot("sound_chain_strike_recorded");
    click_in_chain(&harness, "Output");
    harness.run();
    harness.get_by_label_contains("Recorded plucks bring their own tone");
    for knob in ["Low cut", "Tone", "Resonance"] {
        assert!(disabled(&harness, knob), "{knob}");
    }
    for knob in ["Bridge", "Level"] {
        assert!(!disabled(&harness, knob), "{knob}");
    }
    // The computed strike: every knob counts again.
    click_in_chain(&harness, "Kind");
    harness.run();
    harness.get_by_label("Computed").click();
    harness.run();
    click_in_chain(&harness, "Strike");
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Recorded plucks")
            .next()
            .is_none()
    );
    for knob in ["Pick position", "Hardness", "Palm mute"] {
        assert!(!disabled(&harness, knob), "{knob}");
    }
}

#[test]
fn the_sound_section_opens_the_sound_chain_and_the_strings_sound() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/note_lengths.gp");
    // The track panel's Sound section opens the Sound chain with its stomp box.
    open_sound_chain(&mut harness);
    // The first box is what plays the track; PM synthesis is the default for strings.
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    harness
        .query_all_by_label("MIDI synth")
        .next()
        .expect("the sound source switch");
    // Physical modelling shows its tabs: the kind of string first, then the knobs, one
    // group per tab.
    harness.snapshot("sound_chain_strings");
    for kind in ["Nylon guitar", "Steel guitar", "Electric guitar", "Bass"] {
        assert!(harness.query_all_by_label(kind).next().is_some(), "{kind}");
    }
    for (tab, knobs) in [
        ("String", &["Brilliance", "Second vibration"][..]),
        ("Output", &["Bridge"][..]),
        ("Pickup", &["Humbucker"][..]),
        (
            "Strike",
            &[
                "Pick position",
                "Roundness",
                "Palm mute",
                "Pick noise",
                "Attack pitch",
            ][..],
        ),
    ] {
        click_in_chain(&harness, tab);
        harness.run();
        for knob in knobs {
            assert!(
                harness.query_all_by_label(knob).next().is_some(),
                "{tab}: {knob}"
            );
        }
        // Only the chosen tab's knobs are shown.
        if tab != "Strike" {
            assert!(
                harness.query_all_by_label("Pick position").next().is_none(),
                "{tab}"
            );
        }
    }
    click_in_chain(&harness, "Kind");
    harness.run();
    // The Kind tab lists the strikes of the chosen kind only: its recorded plucks and the
    // computed strike.
    let shown = |harness: &Harness<'_, GuitarScoreApp>, label: &str| {
        harness.query_all_by_label(label).next().is_some()
    };
    assert!(shown(&harness, "Electric guitar \u{b7} pick"));
    assert!(shown(&harness, "Computed"));
    // Every variant shows without scrolling: the last row ends above the window's buttons.
    let fits = |harness: &Harness<'_, GuitarScoreApp>| {
        let last = harness.get_by_label("Computed").rect();
        let listen = harness.get_by_label("Listen").rect();
        assert!(
            last.bottom() < listen.top() - 8.0,
            "the last variant ends at {}, the buttons start at {}",
            last.bottom(),
            listen.top()
        );
    };
    fits(&harness);
    assert!(!shown(&harness, "Bass \u{b7} fingers"));
    harness.get_by_label("Bass").click();
    harness.run();
    assert!(shown(&harness, "Bass \u{b7} fingers") && shown(&harness, "Bass \u{b7} pick"));
    assert!(!shown(&harness, "Electric guitar \u{b7} pick"));
    fits(&harness);
    harness.snapshot("sound_chain_strike_bass");
    harness.get_by_label("Bass \u{b7} pick").scroll_to_me();
    harness.run();
    harness.get_by_label("Bass \u{b7} pick").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .playback()
            .tone(0, 26, gscore_play::StringKind::Bass)
            .sound
            .pluck
            .map(|pluck| pluck.style()),
        Some(gscore_guitar::PluckStyle::Pick),
        "the chosen strike is the tone's"
    );
    harness.get_by_label("Nylon guitar").click();
    harness.run();
    // The nylon plays its recorded finger plucks (fitted 2026-12-01); the computed strike
    // is chosen to reach the Strike tab's knobs.
    assert!(shown(&harness, "Nylon guitar \u{b7} fingers") && shown(&harness, "Computed"));
    assert!(!shown(&harness, "Bass \u{b7} pick"));
    harness.get_by_label("Computed").click();
    harness.run();
    // Clicking a knob's value lets one type a number.
    // The picking hand's knobs are on the Strike tab.
    harness.get_by_label("Strike").click();
    harness.run();
    harness.get_by_label("Pick position value").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Pick position value").type_text("0.4");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(
        (harness
            .state()
            .playback()
            .tone(0, 26, gscore_play::StringKind::Nylon)
            .sound
            .pick_position
            - 0.4)
            .abs()
            < 1e-6,
        "the typed value is taken"
    );
    // The chain's output level is a narrow block of its own, after every block.
    harness.get_by_label("Block out: chain output").click();
    harness.run();
    harness.get_by_label("Chain output value").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Chain output value").type_text("6.0");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert!(
        (harness
            .state()
            .playback()
            .tone(0, 26, gscore_play::StringKind::Nylon)
            .chain
            .output_db
            - 6.0)
            .abs()
            < 1e-4,
        "the chain's output level is taken"
    );
    // Back to the MIDI synth: the knobs go.
    harness
        .query_all_by_label("MIDI synth")
        .next()
        .unwrap()
        .click();
    harness.run();
    assert!(harness.query_all_by_label("Brilliance").next().is_none());
}

#[test]
fn the_sound_section_lists_the_chain_blocks_and_opens_one() {
    use gscore_app::chain_settings::BlockChoice;
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    let blocks = harness
        .state()
        .playback()
        .tone(0, 26, StringKind::Electric)
        .chain
        .blocks;
    let first = blocks
        .iter()
        .position(|block| block.choice != BlockChoice::Empty)
        .expect("a block in the tone's chain");
    let title = blocks
        .get(first)
        .map(|block| block.choice.label())
        .expect("the first block");
    // The Sound section has the block as a row, and the tone table has its own section.
    let row = format!("Chain block {}: {title}", first.saturating_add(1));
    harness.get_by_label(&row);
    assert!(
        harness
            .query_all_by_label_contains("TONE PRESETS")
            .next()
            .is_some(),
        "the tone table moved to its own section"
    );
    // Clicking the row opens the Sound chain window at that block, its editor showing.
    harness.get_by_label(&row).click();
    harness.run();
    harness.run();
    assert!(
        harness.query_all_by_label(title).next().is_some(),
        "the block's editor is shown"
    );
}

#[test]
fn a_click_on_a_sound_cards_chain_opens_the_sound_chain_window_at_that_block() {
    use gscore_app::chain_settings::BlockChoice;
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    let blocks = harness
        .state()
        .playback()
        .tone(0, 26, StringKind::Electric)
        .chain
        .blocks;
    let title = blocks
        .iter()
        .find(|block| block.choice != BlockChoice::Empty)
        .map(|block| block.choice.label())
        .expect("a block in the tone's chain");
    assert!(
        harness.query_all_by_label(title).next().is_none(),
        "no block editor before the click"
    );
    harness
        .query_all_by_label(&format!("{title}: open the Sound chain window"))
        .next()
        .expect("the card's chain shows the block")
        .click();
    harness.run();
    harness.run();
    assert!(
        harness.query_all_by_label(title).next().is_some(),
        "the block's editor is shown"
    );
}

#[test]
fn a_chain_block_is_muted_removed_and_added_from_the_sound_section() {
    use gscore_app::chain_settings::BlockChoice;
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    let chain = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .tone(0, 26, StringKind::Electric)
            .chain
    };
    let blocks = chain(&harness).blocks;
    let first = blocks
        .iter()
        .position(|block| block.choice != BlockChoice::Empty)
        .expect("a block in the tone's chain");
    let second = blocks
        .iter()
        .enumerate()
        .skip(first.saturating_add(1))
        .find(|(_, block)| block.choice != BlockChoice::Empty)
        .map(|(place, block)| (place, block.choice))
        .expect("a second block");
    // The mute bypasses the block, and undo puts it back.
    harness
        .get_by_label(&format!("Mute block {}", first.saturating_add(1)))
        .click();
    harness.run();
    assert!(chain(&harness).blocks.get(first).is_some_and(|b| b.bypass));
    undo(&mut harness);
    assert!(chain(&harness).blocks.get(first).is_some_and(|b| !b.bypass));

    // The trash can empties the block's place, undoably.
    harness
        .get_by_label(&format!("Remove block {}", second.0.saturating_add(1)))
        .click();
    harness.run();
    assert_eq!(
        chain(&harness).blocks.get(second.0).map(|b| b.choice),
        Some(BlockChoice::Empty)
    );
    undo(&mut harness);
    assert_eq!(
        chain(&harness).blocks.get(second.0).map(|b| b.choice),
        Some(second.1)
    );

    // "+" adds a block in the first free place and opens it in the Sound chain window.
    let free = chain(&harness)
        .blocks
        .iter()
        .position(|block| block.choice == BlockChoice::Empty)
        .expect("a free place");
    harness.get_by_label("Add a sound chain block").click();
    harness.run();
    harness.get_by_label("Reverb").click();
    // The popup closes and the window opens; a few frames settle both.
    harness.run_steps(8);
    assert_eq!(chain(&harness).blocks[free].choice, BlockChoice::Reverb);
    assert!(
        harness.query_all_by_label("Decay").next().is_some(),
        "the new block's knobs show in the Sound chain window"
    );
}

/// The MIDI synth's track has no chain until the song gives it one: a block added from the
/// Sound section is then the only one (the program's default tone, which is the modelled
/// strings', does not come along).
#[test]
fn a_block_added_to_a_midi_synth_track_is_its_only_block() {
    use gscore_app::chain_settings::BlockChoice;
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    harness.get_by_label("MIDI synth").scroll_to_me();
    harness.run();
    harness.get_by_label("MIDI synth").click();
    harness.run();
    // The MIDI synth's chain starts as its program's built-in one: the OC-3 alone, none
    // of the modelled guitar's blocks.
    assert_eq!(
        harness.query_all_by_label_contains("Chain block").count(),
        1,
        "the MIDI synth's chain starts with its program's compressor"
    );
    harness
        .get_by_label("Add a sound chain block")
        .scroll_to_me();
    harness.run();
    harness.get_by_label("Add a sound chain block").click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run_steps(8);
    let blocks: Vec<BlockChoice> = harness
        .state()
        .playback()
        .tone(0, 26, StringKind::Electric)
        .chain
        .blocks
        .iter()
        .map(|block| block.choice)
        .filter(|choice| *choice != BlockChoice::Empty)
        .collect();
    assert_eq!(blocks, [BlockChoice::Compressor, BlockChoice::Reverb]);
}

/// The compressor's editor carries the track's live spectrum; another block's does not.
#[test]
fn the_compressor_shows_the_tracks_live_spectrum() {
    let mut harness = app_with("basic/note_lengths.gp");
    harness.get_by_label("MIDI synth").scroll_to_me();
    harness.run();
    harness.get_by_label("MIDI synth").click();
    harness.run();
    open_sound_chain(&mut harness);
    // The program's built-in chain has its compressor in the first place.
    harness.get_by_label("Block 1: Comp").click();
    harness.run();
    assert!(
        harness.query_all_by_label("Live spectrum").next().is_some(),
        "the compressor's editor has the spectrum"
    );
    // The source's editor has no graph.
    harness.get_by_label("Block 0: MIDI").click();
    harness.run_steps(2);
    assert!(
        harness.query_all_by_label("Live spectrum").next().is_none(),
        "only the compressor shows the spectrum"
    );
}

/// A Spectrum block can sit anywhere in the chain; its editor carries the graph of the
/// signal reaching it and changes nothing in the sound.
#[test]
fn a_spectrum_block_shows_the_signal_reaching_it() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let place = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {place}: +")).click();
    harness.run();
    harness.get_by_label("Spectrum").click();
    harness.run_steps(2);
    harness
        .get_by_label(&format!("Block {place}: Spec"))
        .click();
    harness.run();
    assert!(
        harness.query_all_by_label("Live spectrum").next().is_some(),
        "the Spectrum block's editor has the graph"
    );
}

#[test]
fn a_sends_block_can_override_one_bus_and_undo_back_to_the_track() {
    use gscore_app::chain_settings::BlockChoice;
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let place = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {place}: +")).click();
    harness.run();
    harness.get_by_label("Send").click();
    harness.run();
    let sends = |h: &Harness<'static, GuitarScoreApp>| {
        h.state()
            .playback()
            .tone(0, 26, gscore_play::StringKind::Electric)
            .chain
            .blocks
            .into_iter()
            .find(|b| b.choice == BlockChoice::Sends)
            .unwrap()
            .sends
    };
    assert_eq!(sends(&harness), [None; 3]);
    harness
        .get_by_label(&format!("Block {place}: Send"))
        .click();
    harness.run();
    assert_eq!(harness.query_all_by_label("Follow track").count(), 3);
    harness
        .query_all_by_label("Follow track")
        .next()
        .unwrap()
        .click();
    harness.run();
    let inherited = song(&harness)
        .track_sound(TrackIndex::new(0))
        .unwrap()
        .reverb;
    assert_eq!(sends(&harness), [Some(inherited), None, None]);
    undo(&mut harness);
    assert_eq!(sends(&harness), [None; 3]);
}

/// The EQ draws the same live spectrum behind its curve, of the signal reaching its place
/// in the chain (so the blocks before it are in the picture, those after it are not).
/// The Send block of `track`'s chain.
fn send_block(
    harness: &Harness<'_, GuitarScoreApp>,
    track: usize,
) -> gscore_app::chain_settings::BlockSetting {
    harness
        .state()
        .playback()
        .tone(track, 26, gscore_play::StringKind::Electric)
        .chain
        .blocks
        .into_iter()
        .find(|b| b.choice == gscore_app::chain_settings::BlockChoice::Sends)
        .expect("the Send block")
}

/// A Send block on the first track, its External tab chosen, on an interface with four
/// outputs and two inputs.
fn external_send() -> (Harness<'static, GuitarScoreApp>, usize) {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let place = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {place}: +")).click();
    harness.run();
    harness.get_by_label("Send").click();
    harness.run();
    harness
        .get_by_label(&format!("Block {place}: Send"))
        .click();
    harness.run();
    harness.get_by_label("External").click();
    harness.run();
    harness
        .state_mut()
        .pretend_interface(gscore_app::InterfaceView::Found {
            id: "test:box".to_owned(),
            name: "Studio Box".to_owned(),
            outputs: 4,
            inputs: 2,
        });
    harness.run();
    (harness, place)
}

#[test]
fn the_tab_of_a_send_block_chooses_what_runs_and_keeps_the_other_side() {
    use gscore_app::chain_settings::ExternalMode;
    let (mut harness, _) = external_send();
    let first = send_block(&harness, 0);
    assert!(first.is_external());
    assert!(
        harness.query_by_label("Follow track").is_none(),
        "the buses' levels are on the other tab"
    );
    harness.get_by_label("Parallel").click();
    harness.run();
    let parallel = send_block(&harness, 0);
    assert_eq!(
        parallel.external.as_ref().map(|send| send.mode),
        Some(ExternalMode::Parallel)
    );
    harness.get_by_label("Mix value");
    harness.get_by_label("Internal").click();
    harness.run();
    let internal = send_block(&harness, 0);
    assert!(!internal.is_external());
    assert_eq!(harness.query_all_by_label("Follow track").count(), 3);
    harness.get_by_label("External").click();
    harness.run();
    assert_eq!(send_block(&harness, 0), parallel, "the same loop as before");
}

#[test]
fn the_channels_of_a_send_stay_on_this_computer() {
    let (mut harness, _) = external_send();
    let block = send_block(&harness, 0);
    let id = block.external.as_ref().expect("external").id.clone();
    harness.get_by_label("Output channels").click();
    harness.run();
    assert!(
        harness.query_by_label("1–2 stereo").is_none(),
        "the main mix's outputs"
    );
    harness.get_by_label("3–4 stereo").click();
    harness.run();
    harness.get_by_label("Input channels").click();
    harness.run();
    harness.get_by_label("1–2 stereo").click();
    harness.run();
    let settings = harness.state().settings();
    let kept = settings
        .hardware_loops
        .get(&id)
        .expect("the loop's channels");
    assert_eq!(
        (kept.send.as_slice(), kept.back.as_slice()),
        (&[3, 4][..], &[1, 2][..])
    );
    assert_eq!(kept.device.as_deref(), Some("test:box"));
    assert_eq!(send_block(&harness, 0), block, "the song did not change");
    // Only a send: no input is asked for.
    harness.get_by_label("Send only").click();
    harness.run();
    assert!(harness.query_by_label("Input channels").is_none());
}

#[test]
fn the_delay_of_a_return_is_set_by_hand_and_stays_on_this_computer() {
    let (mut harness, _) = external_send();
    let block = send_block(&harness, 0);
    let id = block.external.as_ref().expect("external").id.clone();
    assert!(
        harness
            .query_by_label_contains("Choose the effect's channels")
            .is_some()
    );
    harness.get_by_label("Measure").click();
    harness.run();
    assert!(
        !harness.state().settings().hardware_loops.contains_key(&id),
        "nothing to measure"
    );
    for (list, channel) in [
        ("Output channels", "3–4 stereo"),
        ("Input channels", "1–2 stereo"),
    ] {
        harness.get_by_label(list).click();
        harness.run();
        harness.get_by_label(channel).click();
        harness.run();
    }
    assert!(harness.query_by_label_contains("Not compensated").is_some());
    harness.get_by_label("Delay value").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Delay value").type_text("70.6");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    let settings = harness.state().settings();
    let kept = settings
        .hardware_loops
        .get(&id)
        .expect("the loop's settings");
    assert!((kept.delay_ms - 70.6).abs() < 0.01, "{kept:?}");
    assert!(harness.query_by_label_contains("Not compensated").is_none());
    assert_eq!(send_block(&harness, 0), block, "the song did not change");
    harness.get_by_label("Send only").click();
    harness.run();
    assert!(
        harness.query_by_label("Measure").is_none(),
        "nothing comes back"
    );
}

#[test]
fn an_external_send_is_undone_in_one_step() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let place = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {place}: +")).click();
    harness.run();
    harness.get_by_label("Send").click();
    harness.run();
    harness
        .get_by_label(&format!("Block {place}: Send"))
        .click();
    harness.run();
    harness.get_by_label("External").click();
    harness.run();
    assert!(send_block(&harness, 0).is_external());
    undo(&mut harness);
    harness.run();
    assert!(!send_block(&harness, 0).is_external());
}

#[test]
fn a_drum_kit_has_a_send_block_and_its_parts_have_none() {
    let mut harness = app_with("basic/multi_staff.gp");
    harness.state_mut().set_shown_track(5);
    harness.run();
    // The SoundFont's kit: its parts start without effects.
    harness.get_by_label("MIDI synth").click();
    harness.run();
    open_sound_chain(&mut harness);
    let place = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {place}: +")).click();
    harness.run();
    harness.get_by_label("Send").click();
    harness.run();
    harness
        .get_by_label(&format!("Block {place}: Send"))
        .click();
    harness.run();
    assert_eq!(harness.query_all_by_label("Follow track").count(), 3);
    assert!(harness.query_by_label("This Send is inactive. The track's sounds share one stream. Choose modelled strings or a plugin instrument for them.").is_none());
    click_in_chain(&harness, "Kick");
    harness.run();
    let place = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {place}: +")).click();
    harness.run();
    assert!(harness.query_by_label("EQ").is_some());
    // It is listed, greyed out.
    let send = harness.get_by_label("Send");
    assert!(send.accesskit_node().is_disabled());
}

#[test]
fn the_eq_shows_the_live_spectrum_behind_its_curve() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let place = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {place}: +")).click();
    harness.run();
    harness.get_by_label("EQ").click();
    harness.run_steps(2);
    harness.get_by_label(&format!("Block {place}: EQ")).click();
    harness.run();
    assert!(
        harness.query_all_by_label("Live spectrum").next().is_some(),
        "the EQ's editor has the live spectrum behind its curve"
    );
}

#[test]
fn the_first_box_chooses_the_instrument_the_midi_synth_plays() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    // The window's own switch (the track panel has one too, under the window).
    harness
        .query_all_by_label("MIDI synth")
        .last()
        .expect("the sound source switch")
        .click();
    harness.run();
    harness.run();
    // The box stays selected and lists the instruments beside the switch; a row in the
    // window (not the track panel's list) sets the track's program.
    let window = harness.get_by_label("Block 0: MIDI").rect();
    let row = harness
        .query_all_by_label_contains("28: ")
        .find(|node| {
            let center = node.rect().center();
            center.x > window.left() && center.x < window.left() + 700.0
        })
        .expect("the instrument list in the first box");
    row.click();
    harness.run();
    let program = harness
        .state()
        .document()
        .unwrap()
        .song()
        .track_sound(TrackIndex::new(0))
        .map(|sound| sound.program);
    assert_eq!(program, Some(28));
}

#[test]
fn the_track_panel_names_the_tone_and_marks_a_change() {
    let mut harness = app_with("basic/note_lengths.gp");
    // The row is a label, which the label queries do not match by its own name.
    let tone_name = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .query_all_by_role(egui::accesskit::Role::Label)
            .find(|node| node.accesskit_node().label().as_deref() == Some("Track tone"))
            .and_then(|node| node.accesskit_node().value())
            .expect("the track panel's tone row")
            .to_string()
    };
    // The Sound section, scrolled into view.
    harness
        .get_by_label("Add a sound chain block")
        .scroll_to_me();
    harness.run();
    // The program's built-in tone, by its name.
    let built_in = tone_name(&harness);
    assert!(
        !built_in.is_empty() && !built_in.contains("changed"),
        "{built_in}"
    );
    // A block added: the tone it was dialed in from, changed; the window says the same.
    harness.get_by_label("Add a sound chain block").click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run();
    harness.run();
    assert_eq!(tone_name(&harness), format!("{built_in} (changed)"));
    // Its window is open already, at the new block.
    assert_eq!(preset_shown(&harness), format!("{built_in} (changed)"));
}

#[test]
fn a_saved_tone_is_renamed_beside_the_save_buttons() {
    let mut harness = app_with_saved_tone(testdata("basic/note_lengths.gp"));
    open_sound_chain(&mut harness);
    // Loaded from the tone menu, its rename sits beside the save buttons.
    tone_combo(&harness).click();
    harness.run();
    // The menu's row (drawn last: the track panel lists the tone too).
    harness
        .query_all_by_label(SAVED_TONE)
        .last()
        .expect("the saved tone in the menu")
        .click();
    harness.run();
    harness.get_by_label("Rename tone").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness
        .get_by_role(egui::accesskit::Role::TextInput)
        .type_text("Renamed Lead");
    harness.run();
    harness.get_by_label("Rename").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .settings()
            .string_presets
            .first()
            .map(|preset| preset.name.as_str()),
        Some("Renamed Lead")
    );
}

#[test]
fn a_saved_tone_chosen_in_the_track_panel_has_its_rename_and_delete_in_the_window() {
    let mut harness = app_with_saved_tone(testdata("basic/note_lengths.gp"));
    // Chosen in the track panel's tone table, before the window opens.
    harness.get_by_label(SAVED_TONE).scroll_to_me();
    harness.run();
    harness.get_by_label(SAVED_TONE).click();
    harness.run();
    harness.run();
    open_sound_chain(&mut harness);
    assert!(harness.query_all_by_label("Rename tone").next().is_some());
    assert!(harness.query_all_by_label("Delete tone").next().is_some());
    // Changed since: still the saved tone it was dialed in from.
    harness.get_by_label("Block 3: +").click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run();
    harness.run();
    assert!(harness.query_all_by_label("Rename tone").next().is_some());
    // A built-in tone has nothing to rename or delete.
    tone_combo(&harness).click();
    harness.run();
    harness
        .query_all_by_label("Built-in")
        .last()
        .expect("the menu's Built-in entry")
        .click();
    harness.run();
    harness.run();
    assert!(harness.query_all_by_label("Rename tone").next().is_none());
}

#[test]
fn a_saved_tone_is_deleted_beside_the_save_buttons_after_confirming() {
    let mut harness = app_with_saved_tone(testdata("basic/note_lengths.gp"));
    open_sound_chain(&mut harness);
    tone_combo(&harness).click();
    harness.run();
    // The menu's row (drawn last: the track panel lists the tone too).
    harness
        .query_all_by_label(SAVED_TONE)
        .last()
        .expect("the saved tone in the menu")
        .click();
    harness.run();
    harness.get_by_label("Delete tone").click();
    harness.run();
    harness.get_by_label("Delete").click();
    harness.run();
    assert!(harness.state().settings().string_presets.is_empty());
}

#[test]
fn a_saved_tone_is_deleted_from_the_tone_table_after_confirming() {
    let mut harness = app_with_saved_tone(testdata("basic/note_lengths.gp"));
    harness.run();
    // Filter the table down to the saved tone's row.
    harness.get_by_label("Filter the tone presets").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness
        .get_by_label("Filter tone presets")
        .type_text(SAVED_TONE);
    harness.run();
    // Its context menu offers deleting it, but asks first.
    context_click(&mut harness, SAVED_TONE);
    harness
        .get_by_label(&format!("Delete \"{SAVED_TONE}\"…"))
        .click();
    harness.run();
    harness.get_by_label("Delete").click();
    harness.run();
    assert!(
        harness.state().settings().string_presets.is_empty(),
        "the saved tone is gone"
    );
}

#[test]
fn a_saved_tone_clicked_in_the_track_panel_is_the_current_one() {
    // The saved tone leaves out most knobs, as one saved by an older version does.
    let mut harness = app_with_saved_tone(testdata("basic/note_lengths.gp"));
    pick_in_track_panel(&mut harness, SAVED_TONE, SAVED_TONE);
    let tone_name = harness
        .query_all_by_role(egui::accesskit::Role::Label)
        .find(|node| node.accesskit_node().label().as_deref() == Some("Track tone"))
        .and_then(|node| node.accesskit_node().value())
        .expect("the track panel's tone row")
        .to_string();
    assert_eq!(tone_name, SAVED_TONE);
    open_sound_chain(&mut harness);
    assert_eq!(preset_shown(&harness), SAVED_TONE);
}

#[test]
fn a_saved_tone_clicked_on_a_bass_track_plays_and_is_the_current_one() {
    use gscore_play::StringKind;
    // Two bass tones that differ only in their chain, as a dry and an amped one do.
    let tone = |name: &str, first: &str| {
        serde_json::json!({
            "name": name,
            "kind": "bass",
            "sound": { "level": 0.27, "pick_position": 0.215 },
            "chain": { "blocks": [{ "choice": first }, {}, {}, {}, {}] },
            "engine": "bass",
        })
    };
    let presets = serde_json::json!([tone("Dry Bass", "empty"), tone("Amped Bass", "amp")]);
    let mut harness = app_with_saved_tones(testdata("basic/multi_staff.gp"), presets);
    // Track 4 is the song's bass (program 33).
    harness.state_mut().set_shown_track(4);
    harness.run();
    harness.get_by_label("PM Synthesis").click();
    harness.run();
    let first_block = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .tone(4, 33, StringKind::Bass)
            .chain
            .blocks[0]
            .choice
    };
    let tone_name = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .query_all_by_role(egui::accesskit::Role::Label)
            .find(|node| node.accesskit_node().label().as_deref() == Some("Track tone"))
            .and_then(|node| node.accesskit_node().value())
            .expect("the track panel's tone row")
            .to_string()
    };
    for (name, block) in [
        ("Amped Bass", gscore_app::chain_settings::BlockChoice::Amp),
        ("Dry Bass", gscore_app::chain_settings::BlockChoice::Empty),
    ] {
        close_notifications(&mut harness);
        // The filter stays open after the first pick.
        if harness.query_by_label("Filter tone presets").is_none() {
            harness.get_by_label("Filter the tone presets").click();
            harness.run();
        }
        harness.get_by_label("Filter tone presets").focus();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.get_by_label("Filter tone presets").type_text(name);
        harness.run();
        harness.get_by_label(name).click();
        harness.run();
        assert_eq!(tone_name(&harness), name);
        assert_eq!(first_block(&harness), block, "{name} plays");
    }
}

#[test]
fn the_board_takes_the_arrows_delete_and_m_after_a_click() {
    use gscore_app::chain_settings::BlockChoice;
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let blocks = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .tone(0, 26, StringKind::Electric)
            .chain
            .blocks
            .iter()
            .map(|block| (block.choice, block.bypass))
            .collect::<Vec<_>>()
    };
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().cursor()
    };
    let start = blocks(&harness);
    assert_eq!(start.first(), Some(&(BlockChoice::Amp, false)), "{start:?}");
    assert_eq!(
        start.get(1),
        Some(&(BlockChoice::Cabinet, false)),
        "{start:?}"
    );
    let before = cursor(&harness);

    // A click on the Amp gives the board the keyboard; Right goes on to the Cab, M mutes
    // it, and the score's cursor stays where it was.
    harness.get_by_label("Block 1: Amp").click();
    harness.run();
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    harness.key_press(egui::Key::M);
    harness.run();
    harness.run();
    assert_eq!(blocks(&harness).get(1), Some(&(BlockChoice::Cabinet, true)));
    assert_eq!(cursor(&harness), before, "the arrows stayed on the board");

    // Left back to the Amp, Delete empties its place.
    harness.key_press(egui::Key::ArrowLeft);
    harness.run();
    harness.key_press(egui::Key::Delete);
    harness.run();
    harness.run();
    assert_eq!(blocks(&harness).first(), Some(&(BlockChoice::Empty, false)));
    assert_eq!(cursor(&harness), before);

    // A click outside the window (on the page above it) gives the keyboard back to the
    // score.
    let window = harness.get_by_label("Block 0: Strings").rect();
    let page = harness.get_by_label("Score page").rect();
    let outside = egui::pos2(page.center().x, (page.top() + window.top()) / 2.0 - 60.0);
    assert!(page.contains(outside), "{outside:?} on {page:?}");
    harness.hover_at(outside);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: outside,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();
    let clicked = cursor(&harness);
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    assert_ne!(cursor(&harness), clicked, "the score has the arrows again");
}

#[test]
fn an_imported_tone_file_is_saved_and_plays_on_the_track() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // What Export tone writes: the format's name and version, and the tone.
    let file = serde_json::json!({
        "format": "guitarscore-tone",
        "version": 1,
        "tone": {
            "name": "Friend's Lead",
            "kind": "electric",
            "sound": { "level": 0.4, "pick_position": 0.2 },
            "chain": { "blocks": [{ "choice": "drive" }, { "choice": "amp" }, {}, {}, {}] },
            "engine": "electric",
        },
    });
    let bytes = serde_json::to_vec(&file).expect("the file");
    harness.state_mut().import_tone_file(&bytes);
    harness.run();
    harness.run();
    let saved: Vec<String> = harness
        .state()
        .settings()
        .string_presets
        .iter()
        .map(|preset| preset.name.clone())
        .collect();
    assert_eq!(saved, ["Friend's Lead"]);
    assert_eq!(preset_shown(&harness), "Friend's Lead");
    harness.get_by_label("Block 1: Drive");
    harness.get_by_label("Block 2: Amp");

    // The same file again is the same tone; another tone of that name gets a number.
    harness.state_mut().import_tone_file(&bytes);
    harness.run();
    assert_eq!(harness.state().settings().string_presets.len(), 1);
    let mut other = file;
    other["tone"]["chain"]["blocks"][0]["choice"] = serde_json::json!("reverb");
    harness
        .state_mut()
        .import_tone_file(&serde_json::to_vec(&other).expect("the file"));
    harness.run();
    harness.run();
    assert_eq!(preset_shown(&harness), "Friend's Lead (2)");
    harness.get_by_label("Block 1: Reverb");

    // Not a tone file: nothing is imported, and the user is told.
    harness.state_mut().import_tone_file(b"{}");
    harness.run();
    assert_eq!(harness.state().settings().string_presets.len(), 2);
    assert!(
        harness
            .state()
            .notice()
            .is_some_and(|notice| notice.contains("Not imported"))
    );
}

#[test]
fn the_batch_converter_window_converts_a_folder_from_its_labels() {
    let dir = std::env::temp_dir().join(format!("gscore-batch-window-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let input = dir.join("in");
    let output = dir.join("out");
    std::fs::create_dir_all(&input).unwrap();
    std::fs::copy(testdata("basic/note_lengths.gp5"), input.join("a.gp5")).unwrap();
    std::fs::copy(testdata("corrupt/example.gp5"), input.join("broken.gp5")).unwrap();
    let mut harness = app_with("basic/note_lengths.gp");
    harness.state_mut().open_batch_convert();
    harness.run();
    assert!(
        harness
            .get_by_label("Convert")
            .accesskit_node()
            .is_disabled(),
        "Convert is off until both folders are chosen"
    );
    harness
        .state_mut()
        .set_batch_convert_folders(input.clone(), output.clone());
    harness.run();
    harness.get_by_label("Include subfolders");
    harness.get_by_label("Convert even when the format cannot keep everything");
    assert!(
        !harness
            .get_by_label("Convert")
            .accesskit_node()
            .is_disabled(),
        "both folders are chosen"
    );
    harness.get_by_label("Convert").click();
    harness.run_steps(2);
    let started = Instant::now();
    while harness
        .query_by_label("Converted 1, skipped 0, failed 1.")
        .is_none()
    {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        std::thread::sleep(Duration::from_millis(5));
        harness.step();
    }
    assert!(output.join("a.gp").is_file());
    assert!(!output.join("broken.gp").exists());
    assert!(
        harness.query_by_label_contains("broken.gp5").is_some(),
        "the failed file and its reason are in the list"
    );
    assert!(
        harness.query_by_label_contains("Failed ").is_some(),
        "the reason is shown"
    );
    harness.key_press(egui::Key::Escape);
    harness.run_steps(2);
    assert!(
        harness.query_by_label("Folder to read…").is_none(),
        "Escape closed the window"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

/// An empty place's "+" menu lists the blocks with their symbols, as the board shows them.
#[test]
fn the_add_menu_shows_each_blocks_symbol() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("Reverb");
    harness.snapshot("sound_chain_add_menu");
}

/// A Room block starts on the built-in room, as a Cab starts on its built-in cabinet: no
/// file dialog opens, and a file is an option in its dropdown.
#[test]
fn a_room_block_starts_on_the_built_in_room() {
    use gscore_app::chain_settings::BlockChoice;
    use gscore_play::StringKind;

    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("Room").click();
    harness.run();
    harness.run();
    let room = harness
        .state()
        .playback()
        .tone(0, 26, StringKind::Electric)
        .chain
        .blocks
        .into_iter()
        .find(|block| block.choice == BlockChoice::Room)
        .expect("the room");
    assert_eq!(room.file, None, "no file needed");
    harness.get_by_label(&format!("Block {first}: Room"));
    harness.get_by_label("Room response").click();
    harness.run();
    harness.get_by_label("Built-in room");
    harness.get_by_label("Load file…");
    harness.snapshot("sound_chain_room");
}

/// The header's copy menu copies the selected block; its paste puts the block into the
/// selected place, or the first free one when no place is selected.
#[test]
fn the_header_copies_the_selected_block_and_pastes_what_was_copied() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // Nothing on the clipboard yet: nothing to paste.
    assert!(harness.get_by_label("Paste").accesskit_node().is_disabled());
    harness.get_by_label("Block 1: Amp").click();
    harness.run();
    harness.get_by_label("Copy").click();
    harness.run();
    harness.get_by_label("Copy block").click();
    harness.run();
    // The input trim's box is no place: the block goes into the first free one.
    let first = empty_block_index(&harness);
    harness.get_by_label("Block in: input trim").click();
    harness.run();
    harness.get_by_label("Paste").click();
    harness.run();
    harness.run();
    harness.get_by_label(&format!("Block {first}: Amp"));
}

#[test]
fn escape_closes_the_sound_chain_window() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    harness.get_by_label("Block 0: Strings");
    harness.key_press(egui::Key::Escape);
    harness.run();
    assert!(
        harness.query_by_label("Block 0: Strings").is_none(),
        "Escape closed the Sound chain window"
    );
}

#[test]
fn the_tone_presets_show_the_source_that_plays_the_track() {
    let mut harness = app_with("basic/note_lengths.gp");
    // PM by default: the built-in and saved tones.
    harness.get_by_label("Filter the tone presets");
    assert!(harness.query_by_label("Filter the programs").is_none());

    // The MIDI synth: the Tone presets table becomes the General MIDI programs, while the
    // Sound section keeps the empty chain with its add row.
    harness.get_by_label("MIDI synth").scroll_to_me();
    harness.run();
    harness.get_by_label("MIDI synth").click();
    harness.run();
    assert!(harness.query_by_label("Filter the programs").is_some());
    assert!(harness.query_by_label("Filter the tone presets").is_none());
    assert!(
        harness
            .query_all_by_label_contains("Warm Jazz")
            .next()
            .is_none(),
        "the tone library is not shown for the MIDI synth"
    );
    assert!(harness.query_by_label("Add a sound chain block").is_some());

    // A hardware synthesizer: the programs stay in Tone presets, the Sound section has
    // only the port and channel (no chain, no add row, no stomp box).
    harness.get_by_label("MIDI out").scroll_to_me();
    harness.run();
    harness.get_by_label("MIDI out").click();
    harness.run();
    assert!(harness.query_by_label("Filter the programs").is_some());
    assert!(harness.query_by_label("Port").is_some());
    assert!(harness.query_by_label("Channel").is_some());
    assert!(harness.query_by_label("Add a sound chain block").is_none());
    assert!(
        harness.query_by_label("Sound chain").is_none(),
        "no sound chain for a hardware synthesizer"
    );
}

#[test]
fn the_tone_table_folds_its_groups() {
    let mut harness = app_with_saved_tone(testdata("basic/steel_guitar_dadgad.gp"));
    // The track plays the saved tone, so the table shows its group (the first one)
    // whatever the built-in library holds; then the filter is emptied again.
    pick_in_track_panel(&mut harness, SAVED_TONE, SAVED_TONE);
    harness.query_all_by_label("×").last().unwrap().click();
    harness.run();
    // The filter field lies over the first header: close it.
    harness.key_press(egui::Key::Escape);
    harness.run();
    // The tone's name above the table is the saved tone's too: count the row beside it.
    let shown =
        |harness: &Harness<'static, GuitarScoreApp>| harness.query_all_by_label(SAVED_TONE).count();
    let open = shown(&harness);
    assert!(open >= 1);
    harness.get_by_label("Group: Saved").click();
    harness.run();
    assert_eq!(
        shown(&harness),
        open - 1,
        "the group's rows are folded away"
    );
    harness.get_by_label("Group: Saved").click();
    harness.run();
    assert_eq!(shown(&harness), open);
}

#[test]
fn a_preset_brings_its_kind_of_string_back() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // A steel sound dialed in with a reverb behind it, saved.
    harness.get_by_label("Steel guitar").click();
    harness.run();
    let block = empty_block(&harness);
    harness.get_by_label(&block).click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run();
    harness.get_by_label("Save tone as").click();
    harness.run();
    harness.get_by_label("Tone name").focus();
    harness
        .get_by_label("Tone name")
        .type_text("Natural Steel 1");
    harness.run();
    harness.query_all_by_label("Save").last().unwrap().click();
    harness.run();
    assert_eq!(preset_shown(&harness), "Natural Steel 1");

    // Another kind of string (electric): no longer the saved steel tone.
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    harness.get_by_label("Electric guitar").click();
    harness.run();
    assert_ne!(preset_shown(&harness), "Natural Steel 1");

    // Choosing the steel preset brings back the steel strings and their chain, not just
    // values on the electric ones.
    choose_chain_tone(&mut harness, "Natural Steel 1");
    assert!(
        harness
            .query_all_by_label_contains("Reverb")
            .next()
            .is_some()
    );
    assert_eq!(preset_shown(&harness), "Natural Steel 1");
}

#[test]
fn a_preset_can_be_saved_over_and_deleted_while_active() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // A block, saved under a name.
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run();
    harness.get_by_label("Save tone as").click();
    harness.run();
    harness.get_by_label("Tone name").focus();
    harness.get_by_label("Tone name").type_text("Room 1");
    harness.run();
    harness.query_all_by_label("Save").last().unwrap().click();
    harness.run();
    assert_eq!(preset_shown(&harness), "Room 1");

    // Add a second block: the preset is still the one being worked on, now changed.
    let second = empty_block(&harness);
    harness.get_by_label(&second).click();
    harness.run();
    // The menu's entry (the selected block's header says Reverb too).
    harness
        .query_all_by_label("Reverb")
        .find(|node| node.accesskit_node().role() == egui::accesskit::Role::Button)
        .unwrap()
        .click();
    harness.run();
    assert_eq!(preset_shown(&harness), "Room 1 (changed)");

    // Save over it: one preset of that name, with the chain as it is now.
    harness.get_by_label("Save tone").click();
    harness.run();
    assert_eq!(preset_shown(&harness), "Room 1");
    let presets = harness.state().settings().string_presets.clone();
    assert_eq!(
        presets
            .iter()
            .filter(|preset| preset.name == "Room 1")
            .count(),
        1
    );
    assert_eq!(
        presets
            .first()
            .and_then(|preset| preset.chain.blocks.get(first.saturating_sub(1)))
            .map(|block| block.choice),
        Some(gscore_app::chain_settings::BlockChoice::Reverb),
        "the saved chain took the block added after it was saved"
    );

    // And delete it while it is the active one (asked first).
    harness.get_by_label("Delete tone").click();
    harness.run();
    harness.get_by_label("Delete").click();
    harness.run();
    assert!(
        harness.state().settings().string_presets.is_empty(),
        "the preset is gone"
    );
    assert_eq!(preset_shown(&harness), "Unsaved tone");
}

/// What the Sound chain window's Tone row shows.
fn preset_shown(harness: &Harness<'_, GuitarScoreApp>) -> String {
    // The Tone dropdown reports the tone's name as its value.
    harness
        .query_all_by_label("Tone")
        .last()
        .and_then(|node| node.accesskit_node().value())
        .unwrap_or_default()
}

/// The first empty place on the board (1-based), a built-in tone fills some places.
fn empty_block_index(harness: &Harness<'_, GuitarScoreApp>) -> usize {
    for index in 1..=gscore_guitar::BLOCKS {
        if harness
            .query_by_label(&format!("Block {index}: +"))
            .is_some()
        {
            return index;
        }
    }
    panic!("the board has no empty place")
}

/// The label of the first empty place on the board.
fn empty_block(harness: &Harness<'_, GuitarScoreApp>) -> String {
    format!("Block {}: +", empty_block_index(harness))
}

/// Opens the Sound chain window and lets it settle (its first frame is laid out before the
/// window has its final position, so a click on a box needs a second frame).
fn open_sound_chain(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.get_by_label("Sound chain").click();
    harness.run();
    harness.run();
}

/// Clicks a label inside the Sound chain window (the track panel shows some of the same
/// labels, such as the source switch and the picker's saved tones).
fn click_in_chain(harness: &Harness<'_, GuitarScoreApp>, label: &str) {
    harness
        .query_all_by_label(label)
        .find(|node| node.rect().center().x < 700.0)
        .unwrap_or_else(|| {
            let all: Vec<_> = harness
                .query_all_by_label(label)
                .map(|node| node.rect())
                .collect();
            panic!("no {label} in the Sound chain window: {all:?}")
        })
        .click();
}

/// Chooses a tone in the Sound chain window's Tone list (the combo, then the row).
fn choose_chain_tone(harness: &mut Harness<'static, GuitarScoreApp>, name: &str) {
    click_in_chain(harness, "Tone");
    harness.run();
    click_in_chain(harness, name);
    harness.run();
}

/// What a user did: the strings' Stiffness strength turned with slow, small movements
/// (a knob in steps once never left its step that way), then A/B switched on and off.
#[test]
fn a_b_switches_to_the_tone_as_it_was_and_back() {
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // Nothing changed yet: nothing to compare.
    assert!(
        harness
            .get_by_label("Compare with the tone as it was")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    click_in_chain(&harness, "String");
    harness.run();
    let knob = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .get_by_label("Stiffness strength")
            .accesskit_node()
            .numeric_value()
            .expect("the knob's value")
    };
    let heard = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .track_tones()
            .get(&0)
            .map(|tone| tone.sound.stiffness_stages)
    };
    let before = knob(&harness);
    assert!(before < 4.0, "{before}");

    // A slow drag to the right, two pixels a frame, goes through every step to the top
    // (240 pixels cover the range).
    let centre = harness.get_by_label("Stiffness strength").rect().center();
    harness.hover_at(centre);
    harness.run();
    harness.drag_at(centre);
    harness.step();
    for step in 1..=130 {
        harness.hover_at(centre + egui::vec2(0.0, -2.0 * step as f32));
        harness.step();
    }
    harness.drop_at(centre + egui::vec2(0.0, -260.0));
    harness.run();
    assert_eq!(knob(&harness), 4.0, "the slow drag reached the end");
    assert_eq!(heard(&harness), Some(4));
    let revision = harness.state().document().unwrap().editor().revision();

    // A/B on: the tone as the window found it is heard and shown; the song keeps its
    // change.
    harness
        .get_by_label("Compare with the tone as it was")
        .click();
    harness.run();
    harness.run();
    // The track had no tone of its own when the window opened: A/B gives it back its
    // built-in tone, as playback levels it.
    assert_eq!(heard(&harness), None, "A/B plays the tone as it was");
    assert_eq!(knob(&harness), before, "and shows it");
    assert_eq!(
        harness.state().document().unwrap().editor().revision(),
        revision,
        "comparing is not an edit"
    );

    // A/B off: the tone as it is now again.
    harness
        .get_by_label("Compare with the tone as it was")
        .click();
    harness.run();
    harness.run();
    assert_eq!(heard(&harness), Some(4));
    assert_eq!(knob(&harness), 4.0);
}

#[test]
fn a_saved_chain_preset_brings_back_the_whole_chain() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::BlockChoice;

    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // A computed reverb in the first empty place.
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("Reverb").click();
    harness.run();
    harness.get_by_label(&format!("Block {first}: Reverb"));
    // Save the chain (with the string sound it was dialed in with) under a name.
    harness.get_by_label("Save tone as").click();
    harness.run();
    harness.get_by_label("Tone name").focus();
    harness.get_by_label("Tone name").type_text("Hall 1");
    harness.run();
    // The preset's Save (the toolbar has a Save too).
    harness.query_all_by_label("Save").last().unwrap().click();
    harness.run();
    assert_eq!(preset_shown(&harness), "Hall 1");
    let preset = harness
        .state()
        .settings()
        .string_presets
        .iter()
        .find(|preset| preset.name == "Hall 1")
        .cloned()
        .expect("the preset is kept");
    assert_eq!(
        preset
            .chain
            .blocks
            .get(first.saturating_sub(1))
            .map(|block| block.choice),
        Some(BlockChoice::Reverb),
        "the chain is part of the preset"
    );

    // Remove the block from its context menu: the preset no longer matches.
    let block = harness
        .get_by_label(&format!("Block {first}: Reverb"))
        .rect();
    harness.hover_at(block.center());
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos: block.center(),
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    harness.run();
    harness.get_by_label("Remove").click();
    harness.run();
    harness.get_by_label(&format!("Block {first}: +"));
    assert_ne!(preset_shown(&harness), "Hall 1");
    // Choosing the preset brings the block back.
    choose_chain_tone(&mut harness, "Hall 1");
    harness.get_by_label(&format!("Block {first}: Reverb"));
    assert_eq!(preset_shown(&harness), "Hall 1");

    // Every preset is listed, whatever kind of string it was saved for: switch the track
    // to another kind and the preset is still there, and choosing it comes back to its own.
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    harness.get_by_label("Nylon guitar").click();
    harness.run();
    empty_block(&harness);
    // The preset of the other kind is in the list, and brings its chain and kind back.
    choose_chain_tone(&mut harness, "Hall 1");
    harness.get_by_label(&format!("Block {first}: Reverb"));
    assert_eq!(preset_shown(&harness), "Hall 1");
}

/// Drags a block from the box labelled `from` to the box labelled `to`, as the mouse does:
/// press, move far enough that egui sees a drag and not a click, then let go over `to`.
/// With `shot`, the frame while the block hangs at the mouse is snapshotted.
fn drag_box(
    harness: &mut Harness<'static, GuitarScoreApp>,
    from: &str,
    to: &str,
    shot: Option<&str>,
) {
    let from = harness.get_by_label(from).rect().center();
    let to = harness.get_by_label(to).rect().center();
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    // The drag only starts once the mouse has moved a little with the button down.
    harness.hover_at(from + egui::vec2(24.0, 0.0));
    harness.step();
    harness.hover_at(to);
    harness.step();
    if let Some(name) = shot {
        harness.snapshot(name);
    }
    // Released over the target, without taking the cursor away first: the drop is what
    // egui is asked about on this frame.
    harness.input_mut().events.push(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run();
}

#[test]
fn a_block_is_dragged_to_another_place_and_the_chain_follows() {
    // `drag_box` takes a snapshot.
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::BlockChoice;
    use gscore_play::StringKind;

    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // An amp in the first empty place and a drive in the next one.
    let first = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {first}: +")).click();
    harness.run();
    harness.get_by_label("Amp").click();
    harness.run();
    let second = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {second}: +")).click();
    harness.run();
    harness.get_by_label("Drive").click();
    harness.run();
    harness.get_by_label(&format!("Block {first}: Amp"));
    harness.get_by_label(&format!("Block {second}: Drive"));
    // The chain that took the blocks (the kind of string the track's preset stands for).
    let kind = [
        StringKind::Nylon,
        StringKind::Steel,
        StringKind::Electric,
        StringKind::Bass,
    ]
    .into_iter()
    .find(|kind| {
        harness
            .state()
            .playback()
            .tone(0, 26, *kind)
            .chain
            .blocks
            .get(first.saturating_sub(1))
            .is_some_and(|block| block.choice == BlockChoice::Amp)
    })
    .expect("the blocks went into one chain");

    // The amp, dragged onto the drive: the drive slides back into the amp's place.
    drag_box(
        &mut harness,
        &format!("Block {first}: Amp"),
        &format!("Block {second}: Drive"),
        Some("sound_chain_dragging"),
    );
    harness.get_by_label(&format!("Block {second}: Amp"));
    let blocks = harness
        .state()
        .playback()
        .tone(0, 26, kind)
        .chain
        .blocks
        .clone();
    assert_eq!(
        blocks[first.saturating_sub(1)].choice,
        BlockChoice::Drive,
        "the drive slid back"
    );
    assert_eq!(
        blocks[second.saturating_sub(1)].choice,
        BlockChoice::Amp,
        "the amp is where it was let go"
    );

    // And back toward the strings: the other block slides the other way.
    drag_box(
        &mut harness,
        &format!("Block {second}: Amp"),
        &format!("Block {first}: Drive"),
        None,
    );
    harness.get_by_label(&format!("Block {first}: Amp"));
    let blocks = harness
        .state()
        .playback()
        .tone(0, 26, kind)
        .chain
        .blocks
        .clone();
    assert_eq!(blocks[first.saturating_sub(1)].choice, BlockChoice::Amp);
    assert_eq!(blocks[second.saturating_sub(1)].choice, BlockChoice::Drive);
}

#[test]
fn a_dialed_tone_belongs_to_the_track() {
    let _gpu = common::lock_gpu();
    // Changing a track's sound in the Sound chain window makes it the song's own tone: it
    // is kept with the track, undoable, and another track or preset keeps its own.
    use gscore_play::StringKind;

    let mut harness = app_with("basic/multi_staff.gp");
    // Dial the palm mute of the tone the shown track plays.
    let dial = |harness: &mut Harness<'static, GuitarScoreApp>, track: usize, value: &str| {
        harness.state_mut().set_shown_track(track);
        harness.run();
        open_sound_chain(harness);
        // Forget a tone the song brought so the knobs start from the program's default.
        harness.get_by_label("Built-in tone").click();
        harness.run();
        // Played by the strings (if it is not yet), their box selected.
        if harness.query_by_label("Block 0: MIDI").is_some() {
            harness.get_by_label("Block 0: MIDI").click();
            harness.run();
            click_in_chain(harness, "PM Synthesis");
            harness.run();
        } else {
            harness.get_by_label("Block 0: Strings").click();
            harness.run();
        }
        // The palm mute is on the Strike tab (the picking knobs are greyed for recorded plucks).
        harness.get_by_label("Strike").click();
        harness.run();
        harness.get_by_label("Palm mute value").click();
        harness.run();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.get_by_label("Palm mute value").type_text(value);
        harness.run();
        harness.key_press(egui::Key::Enter);
        harness.run();
        harness.get_by_label("Close").click();
        harness.run();
    };
    // The track whose preset is `program` (0, 2 and 4 in this song).
    let pick = |harness: &Harness<'static, GuitarScoreApp>, track: usize, program: u8, kind| {
        harness
            .state()
            .playback()
            .tone(track, program, kind)
            .sound
            .palm_mute
    };
    let keeps_own_tone = |harness: &Harness<'static, GuitarScoreApp>, track: usize| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(TrackIndex::new(track))
            .and_then(|track| track.sound_state().map(str::to_owned))
            .is_some_and(|state| state.contains("\"tone\""))
    };
    let bass = harness
        .state()
        .playback()
        .tone(4, 33, StringKind::Bass)
        .sound;
    // An electric guitar's strings with their pickup, moved to the neck.
    let pickup = harness
        .state()
        .playback()
        .tone(0, 27, StringKind::Electric)
        .sound
        .model()
        .pickup;
    open_sound_chain(&mut harness);
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    click_in_chain(&harness, "Pickup");
    harness.run();
    harness.snapshot("sound_chain_pickup");
    harness.get_by_label("Neck").click();
    harness.run();
    let neck = harness
        .state()
        .playback()
        .tone(0, 27, StringKind::Electric)
        .sound;
    assert_eq!(neck.model().pickup, pickup, "the same pickup, elsewhere");
    assert_eq!(neck.pickup_position, gscore_guitar::pickup_positions::NECK);
    harness.get_by_label("Close").click();
    harness.run();

    // The first guitar gets a tone of its own on the track, not on its preset.
    dial(&mut harness, 0, "0.4");
    assert!(
        (pick(&harness, 0, 27, StringKind::Electric) - 0.4).abs() < 1e-6,
        "{}",
        pick(&harness, 0, 27, StringKind::Electric)
    );
    assert!(
        keeps_own_tone(&harness, 0),
        "kept with the track in the song"
    );
    // Another preset is not touched: the bass (33) keeps its own tone.
    assert_eq!(
        harness
            .state()
            .playback()
            .tone(4, 33, StringKind::Bass)
            .sound,
        bass
    );

    // A guitar on another preset (30) gets its own tone, and 27's stays as it was.
    harness.state_mut().set_shown_track(2);
    harness.run();
    harness.get_by_label("MIDI synth").click();
    harness.run();
    harness.get_by_label("Filter the programs").click();
    harness.run();
    harness.get_by_label("Filter programs").focus();
    harness
        .get_by_label("Filter programs")
        .type_text("Distortion Guitar");
    harness.run();
    harness.get_by_label("30: Distortion Guitar").click();
    harness.run();
    dial(&mut harness, 2, "0.2");
    assert!((pick(&harness, 2, 30, StringKind::Electric) - 0.2).abs() < 1e-6);
    assert!(
        (pick(&harness, 0, 27, StringKind::Electric) - 0.4).abs() < 1e-6,
        "the first track keeps its tone"
    );
    assert!(keeps_own_tone(&harness, 2));
}

#[test]
fn a_songs_edited_tone_survives_with_default_settings() {
    // A tone edited in the Sound chain window is the song's own from the start. When the
    // song is saved, another machine (with its own default settings) hears the same.
    use gscore_play::StringKind;

    let dir = std::env::temp_dir().join(format!("gscore-preset-tone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temp dir");
    let path = dir.join("song.gp");
    std::fs::copy(testdata("basic/multi_staff.gp"), &path).expect("a copy of the song");

    let open = |path: &std::path::Path| {
        let path = path.to_path_buf();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1200.0, 1100.0))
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
        harness
    };
    let mut harness = open(&path);
    // Dial the palm mute of the tone the first track's preset (27) plays.
    open_sound_chain(&mut harness);
    // Built-in removes a tone the song carries, so the knobs start from the default.
    harness.get_by_label("Built-in tone").click();
    harness.run();
    if harness.query_by_label("Block 0: MIDI").is_some() {
        harness.get_by_label("Block 0: MIDI").click();
        harness.run();
        harness.get_by_label("PM Synthesis").click();
        harness.run();
    } else {
        harness.get_by_label("Block 0: Strings").click();
        harness.run();
    }
    // The palm mute is on the Strike tab (the picking knobs are greyed for recorded plucks).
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
    // The tone is the track's own (kept with the song), not a machine setting.
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(TrackIndex::new(0))
            .and_then(|track| track.sound_state().map(str::to_owned))
            .is_some_and(|state| state.contains("\"tone\"")),
        "the song keeps the tone"
    );
    // Saved, the song carries the tone it plays.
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
    harness.run_steps(8);
    drop(harness);

    // A fresh app with default settings hears the tone.
    let reopened = open(&path);
    let tone = reopened
        .state()
        .playback()
        .tone(0, 27, StringKind::Electric);
    assert!(
        (tone.sound.palm_mute - 0.4).abs() < 1e-6,
        "{:?}",
        tone.sound.palm_mute
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_built_in_entry_forgets_a_tracks_tone() {
    // Switching back to Built-in drops the track's own (the song's) tone: the built-in
    // tone plays again.
    use gscore_play::StringKind;

    let mut harness = app_with("basic/multi_staff.gp");
    let built_in = harness
        .state()
        .playback()
        .default_tone_for(27, StringKind::Electric)
        .sound;
    open_sound_chain(&mut harness);
    harness.get_by_label("Block 0: Strings").click();
    harness.run();
    // The palm mute is on the Strike tab (the picking knobs are greyed for recorded plucks).
    harness.get_by_label("Strike").click();
    harness.run();
    harness.get_by_label("Palm mute value").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Palm mute value").type_text("0.4");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    let changed = harness
        .state()
        .playback()
        .tone(0, 27, StringKind::Electric)
        .sound;
    assert_ne!(changed, built_in, "the track has a tone of its own now");
    // The tone row offers Built-in: the track's own tone is forgotten.
    harness.get_by_label("Built-in tone").click();
    harness.run();
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(TrackIndex::new(0))
            .and_then(|track| track.sound_state().map(str::to_owned))
            .is_none_or(|state| !state.contains("\"tone\"")),
        "the track's own tone is gone"
    );
    assert_eq!(
        harness
            .state()
            .playback()
            .tone(0, 27, StringKind::Electric)
            .sound,
        built_in,
        "the built-in tone plays again"
    );
}

/// Types `text` into the track panel's picker filter and clicks the row `row`.
/// Closes the Notifications window if a warning opened it (here: the modelled strings need
/// the built-in synthesizer, which the tests do not start); it lies over the track panel.
fn close_notifications(harness: &mut Harness<'static, GuitarScoreApp>) {
    if harness.state().messages_open() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
}

fn pick_in_track_panel(harness: &mut Harness<'static, GuitarScoreApp>, text: &str, row: &str) {
    close_notifications(harness);
    harness.get_by_label("Filter the tone presets").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Filter tone presets").type_text(text);
    harness.run();
    harness.get_by_label(row).click();
    harness.run();
    close_notifications(harness);
}

/// Types `text` into the track panel's General MIDI program filter and clicks the row `row`.
fn pick_program_in_track_panel(
    harness: &mut Harness<'static, GuitarScoreApp>,
    text: &str,
    row: &str,
) {
    harness.get_by_label("Filter the programs").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.get_by_label("Filter programs").type_text(text);
    harness.run();
    harness.get_by_label(row).click();
    harness.run();
}

#[test]
fn a_tone_clicked_in_the_track_panel_belongs_to_that_track_and_survives_saving() {
    let dir = std::env::temp_dir().join(format!("gscore-tone-picker-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a temp dir");
    let path = dir.join("song.gp");
    std::fs::copy(testdata("basic/multi_staff.gp"), &path).expect("a copy of the song");

    let open = |path: &std::path::Path| {
        let path = path.to_path_buf();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1200.0, 1100.0))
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
        harness
    };
    let mut harness = app_with_saved_tone(path.clone());
    // Only the shown track's choice may change.
    let before = harness.state().playback().track_tones().clone();
    // Choose a tone from the picker for the shown (first) track.
    pick_in_track_panel(&mut harness, SAVED_TONE, SAVED_TONE);
    let chosen = harness
        .state()
        .playback()
        .track_tones()
        .get(&0)
        .cloned()
        .expect("the track has the tone");
    let after = harness.state().playback().track_tones().clone();
    assert_eq!(after.get(&1), before.get(&1), "only that track got it");
    // It travels in the song: a fresh app with default settings hears the same tone.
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
    harness.run_steps(8);
    drop(harness);
    let reopened = open(&path);
    assert_eq!(
        reopened.state().playback().track_tones().get(&0),
        Some(&chosen),
        "the saved song carries the tone"
    );
    assert!(
        !reopened.state().playback().track_tones().contains_key(&1)
            || reopened.state().playback().track_tones().get(&1) == before.get(&1)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn switching_the_source_keeps_the_program_and_the_tone() {
    let mut harness = app_with_saved_tone(testdata("basic/note_lengths.gp"));
    // A modelled tone of the track's own.
    pick_in_track_panel(&mut harness, SAVED_TONE, SAVED_TONE);
    let chosen = harness
        .state()
        .playback()
        .track_tones()
        .get(&0)
        .cloned()
        .expect("the tone");
    // To the MIDI synth and another General MIDI program.
    harness.get_by_label("MIDI synth").click();
    harness.run();
    pick_program_in_track_panel(&mut harness, "24: Nylon", "24: Nylon Str Guitar");
    let program = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .and_then(|document| {
                document
                    .song()
                    .track_sound(TrackIndex::new(0))
                    .map(|sound| sound.program)
            })
            .expect("the track")
    };
    assert_eq!(program(&harness), 24, "the MIDI synth's program changed");
    // And back: the modelled tone is still the one chosen, not the program's default.
    harness.get_by_label("PM Synthesis").click();
    harness.run();
    assert_eq!(
        harness.state().playback().track_tones().get(&0),
        Some(&chosen)
    );
    assert_eq!(program(&harness), 24, "the program is kept too");
    // The Sound chain window shows the same source.
    open_sound_chain(&mut harness);
    harness.get_by_label("Block 0: Strings");
}

/// The recorded kit the drum track (the sixth) plays, and the name its panel shows for it.
fn drums_played(harness: &Harness<'static, GuitarScoreApp>) -> Option<gscore_play::RecordedKit> {
    let kits = harness.state().playback().export_kits();
    kits.into_iter()
        .find(|(sound, _)| *sound == (5, 0))
        .and_then(|(_, drums)| drums.kit)
}

#[test]
fn a_drum_track_is_played_by_samples_or_the_midi_kits_each_with_its_own_table() {
    use gscore_app::chain_settings::{BlockChoice, DrumPart};
    use gscore_play::RecordedKit;
    let mut harness = app_with("basic/multi_staff.gp");
    harness.state_mut().set_shown_track(5);
    harness.run();
    let kick = |harness: &Harness<'static, GuitarScoreApp>| {
        let playback = harness.state().playback();
        playback.track_drum_part_chain(5, 0, DrumPart::Kick)
    };
    // The standard kit is a recorded one from the start, with its own mix, and the song is
    // not changed by it.
    assert_eq!(drums_played(&harness), Some(RecordedKit::Muldjord));
    assert!(!harness.state().document().unwrap().is_dirty());
    let rock = kick(&harness);
    assert_eq!(rock.blocks[0].choice, BlockChoice::Eq);
    harness.get_by_label("Group: MuldjordKit by DrumGizmo");
    assert!(harness.query_by_label("0: Standard").is_none());
    assert!(
        harness.query_by_label("PM Synthesis").is_none(),
        "no strings to model on a drum kit"
    );
    // Another preset brings its own mix, in one step.
    harness.get_by_label("Tight Metal Kit").click();
    harness.run();
    assert_ne!(kick(&harness), rock);
    // The SoundFont's kits have a table of their own, and none of the samples' mix.
    harness.get_by_label("MIDI synth").click();
    harness.run();
    assert_eq!(drums_played(&harness), None);
    assert_eq!(kick(&harness).blocks[0].choice, BlockChoice::Empty);
    assert!(harness.query_by_label("Tight Metal Kit").is_none());
    harness.get_by_label("Group: Drum kits");
    harness.get_by_label("8: Room").click();
    harness.run();
    assert_eq!(drums_played(&harness), None, "a MIDI kit chosen stays one");
    harness.get_by_label("Recorded drum kits").click();
    harness.run();
    assert_eq!(drums_played(&harness), Some(RecordedKit::Muldjord));
    // Undo goes back over each choice.
    for _ in 0..4 {
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        harness.run();
    }
    assert_eq!(kick(&harness), rock);
}

#[test]
fn the_humanize_knobs_are_for_every_drum_kit_and_leave_its_mix_alone() {
    use gscore_play::Humanize;
    let mut harness = app_with("basic/multi_staff.gp");
    harness.state_mut().set_shown_track(5);
    harness.run();
    let humanized = |harness: &Harness<'static, GuitarScoreApp>| {
        let kits = harness.state().playback().export_kits();
        kits.first().map(|(_, drums)| drums.humanize)
    };
    let as_written = Humanize::default();
    assert_eq!(humanized(&harness), Some(as_written));
    harness.get_by_label("Sound chain").click();
    harness.run();
    harness.run();
    for knob in ["Timing", "Hands"] {
        // In the track panel's own section and in the window, which is drawn last.
        let knobs: Vec<_> = harness.query_all_by_label(knob).collect();
        assert_eq!(knobs.len(), 2);
        let from = knobs[1].rect().center();
        drop(knobs);
        harness.hover_at(from);
        harness.drag_at(from);
        harness.run();
        for step in 1..=4 {
            harness.hover_at(from + egui::vec2(0.0, -8.0 * step as f32));
            harness.run();
        }
        harness.drop_at(from + egui::vec2(0.0, -32.0));
        harness.run();
    }
    let turned = humanized(&harness).unwrap();
    assert!(turned.timing > 0 && turned.hands > 0, "{turned:?}");
    assert_eq!(turned.strength, 0);
    // Still the preset, as the hits are no part of the mix.
    assert!(harness.query_by_label_contains("Kit (changed)").is_none());
    assert!(drum_part_chain(&harness, "kick").is_none());
    // The command palette sets each too, and leaves the others.
    let command_shift = egui::Modifiers::COMMAND | egui::Modifiers::SHIFT;
    harness.key_press_modifiers(command_shift, egui::Key::P);
    harness.run();
    harness.event(egui::Event::Text("humanize strength 75".into()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    let strength = 75;
    assert_eq!(humanized(&harness), Some(Humanize { strength, ..turned }));
    // The SoundFont's drums have it as well, a hardware synthesizer's not.
    let choose = |harness: &mut Harness<'static, GuitarScoreApp>, source: &str| {
        let switches: Vec<_> = harness.query_all_by_label(source).collect();
        switches.last().unwrap().click();
        harness.run();
    };
    choose(&mut harness, "MIDI synth");
    let kits = harness.state().playback().export_kits();
    assert_eq!(kits.len(), 1);
    assert_eq!(kits[0].1.kit, None);
    assert_eq!(humanized(&harness), Some(Humanize { strength, ..turned }));
    assert_eq!(harness.query_all_by_label("Timing").count(), 2);
    choose(&mut harness, "MIDI out");
    assert_eq!(harness.query_all_by_label("Timing").count(), 0);
    assert_eq!(humanized(&harness), None);
}

#[test]
fn each_sound_of_a_drum_track_has_a_kit_and_a_mix() {
    use gscore_edit::Command;
    use gscore_play::RecordedKit;
    let mut harness = app_with("basic/multi_staff.gp");
    let track = TrackIndex::new(5);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let sound = Command::AddTrackSound {
        track,
        name: "Jazz".to_owned(),
        program: Some(32),
        path: None,
    };
    let switch = Command::SetSoundSwitch {
        track,
        measure: gscore_model::MeasureIndex::new(1),
        position: 0,
        sound: 2,
        value: None,
    };
    for command in [sound, switch] {
        editor.execute_command(command).unwrap();
    }
    harness.state_mut().set_shown_track(5);
    harness.run();
    harness.get_by_label("Rename sound 1");
    harness.get_by_label("Add a sound");
    let kits = |harness: &Harness<'static, GuitarScoreApp>| {
        let kits = harness.state().playback().export_kits().into_iter();
        kits.map(|(sound, drums)| (sound, drums.kit))
            .collect::<Vec<_>>()
    };
    let both = [
        ((5, 0), Some(RecordedKit::Muldjord)),
        ((5, 1), Some(RecordedKit::Virtuosity)),
    ];
    assert_eq!(kits(&harness), both);
    let kick = |harness: &Harness<'static, GuitarScoreApp>, sound: usize| {
        let playback = harness.state().playback();
        playback.track_drum_part_chain(5, sound, gscore_app::chain_settings::DrumPart::Kick)
    };
    assert_ne!(kick(&harness, 0), kick(&harness, 1), "each its own mix");
    // The second one chosen: the first keeps playing what it did.
    let first = kick(&harness, 0);
    harness.get_by_label("Rename sound 2").scroll_to_me();
    harness.run();
    let card = harness.get_by_label("Rename sound 2").rect().left_center();
    harness.hover_at(card - egui::vec2(8.0, 0.0));
    harness.drag_at(card - egui::vec2(8.0, 0.0));
    harness.drop_at(card - egui::vec2(8.0, 0.0));
    harness.run();
    assert_eq!(kits(&harness), both);
    assert_eq!(kick(&harness, 0), first);
}

#[test]
fn a_drum_mix_is_saved_as_a_preset_and_played_again() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::{BlockChoice, DrumPart};
    let mut harness = app_with("basic/multi_staff.gp");
    harness.state_mut().set_shown_track(5);
    harness.run();
    let snare = |harness: &Harness<'static, GuitarScoreApp>| {
        let playback = harness.state().playback();
        playback.track_drum_part(5, 0, DrumPart::Snare)
    };
    let started = snare(&harness);
    open_sound_chain(&mut harness);
    assert_eq!(preset_shown(&harness), "Punchy Rock Kit");
    // The first box: the source and its presets, as in the track panel.
    click_in_chain(&harness, "Block 0: Drum kit");
    harness.run();
    harness.hover_at(egui::pos2(600.0, 1090.0));
    harness.run();
    harness.snapshot("sound_chain_drum_samples");
    // A block more on the snare: the rest of the mix stays, now as the song's own.
    click_in_chain(&harness, "Snare");
    harness.run();
    let place = empty_block_index(&harness);
    harness.get_by_label(&format!("Block {place}: +")).click();
    harness.run();
    harness.get_by_label("Gate").click();
    harness.run();
    let changed = snare(&harness);
    assert_eq!(changed.chain.blocks[place - 1].choice, BlockChoice::Gate);
    assert_eq!((changed.level, changed.room), (started.level, started.room));
    click_in_chain(&harness, "Kit");
    harness.run();
    assert_eq!(preset_shown(&harness), "Punchy Rock Kit (changed)");
    click_in_chain(&harness, "Save tone as");
    harness.run_steps(3);
    harness.get_by_label("Tone name").type_text("My kit");
    harness.run_steps(3);
    // Enter, not "Save": the toolbar's button, which saves the song, has that name too.
    harness.key_press(egui::Key::Enter);
    harness.run_steps(3);
    assert_eq!(preset_shown(&harness), "My kit");
    harness.get_by_label("Close").click();
    harness.run();
    // Away from it and back, from the track panel's table.
    harness.get_by_label_contains("Punchy Rock Kit").click();
    harness.run();
    assert_eq!(snare(&harness), started);
    harness.get_by_label("My kit").click();
    harness.run();
    assert_eq!(snare(&harness), changed);
    // The SoundFont's table does not offer a mix of samples.
    harness.get_by_label("MIDI synth").click();
    harness.run();
    assert!(harness.query_by_label("My kit").is_none());
}

#[test]
fn a_drum_preset_file_is_imported_and_the_wrong_kind_changes_nothing() {
    let mut harness = app_with("basic/multi_staff.gp");
    harness.state_mut().set_shown_track(5);
    harness.run();
    open_sound_chain(&mut harness);
    assert!(
        harness.query_by_label("Import tone").is_some(),
        "the drum preset list has the same import entry"
    );
    assert!(
        harness.query_by_label("Export tone").is_some(),
        "the drum preset list has the same export entry"
    );

    let tone_file = serde_json::json!({
        "format": "guitarscore-tone",
        "version": 1,
        "tone": {
            "name": "A Guitar Tone",
            "kind": "electric",
            "chain": { "blocks": [{ "choice": "amp" }, {}, {}, {}, {}] },
            "engine": "electric",
        },
    });
    harness
        .state_mut()
        .import_tone_file(&serde_json::to_vec(&tone_file).expect("json"));
    harness.run();
    assert!(harness.state().settings().string_presets.is_empty());
    assert!(harness.state().settings().drum_presets.is_empty());
    assert!(
        harness
            .state()
            .notice()
            .is_some_and(|notice| notice.contains("This is a tone; open it on a guitar track")),
        "{:?}",
        harness.state().notice()
    );

    let drum_file = serde_json::json!({
        "format": "guitarscore-tone",
        "version": 1,
        "kind": "drum",
        "drum": { "name": "Friend's Kit", "kit": "soundfont", "program": 0 },
    });
    let bytes = serde_json::to_vec(&drum_file).expect("json");
    harness.state_mut().import_tone_file(&bytes);
    harness.run();
    harness.run();
    assert_eq!(harness.state().settings().drum_presets.len(), 1);
    assert_eq!(
        harness.state().settings().drum_presets[0].name,
        "Friend's Kit"
    );
    assert_eq!(preset_shown(&harness), "Friend's Kit");
    // The same file again is the same preset.
    harness.state_mut().import_tone_file(&bytes);
    harness.run();
    assert_eq!(harness.state().settings().drum_presets.len(), 1);

    let future_file = serde_json::json!({
        "format": "guitarscore-tone",
        "version": 1,
        "kind": "drum",
        "drum": { "name": "Friend's Kit", "kit": "future-kit", "program": 0 },
    });
    harness
        .state_mut()
        .import_tone_file(&serde_json::to_vec(&future_file).expect("json"));
    harness.run();
    let saved = &harness.state().settings().drum_presets;
    assert_eq!(saved.len(), 2, "a taken name gets a number");
    assert_eq!(saved[1].name, "Friend's Kit (2)");
    assert_eq!(saved[1].kit, "future-kit");
    assert!(
        harness
            .state()
            .notice()
            .is_some_and(|notice| notice.contains("future-kit") && notice.contains("not known")),
        "{:?}",
        harness.state().notice()
    );

    // A drum preset opened on a guitar track changes nothing.
    let mut guitar = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut guitar);
    let before = preset_shown(&guitar);
    guitar.state_mut().import_tone_file(&bytes);
    guitar.run();
    assert_eq!(preset_shown(&guitar), before);
    assert!(guitar.state().settings().drum_presets.is_empty());
    assert!(guitar.state().settings().string_presets.is_empty());
    assert!(
        guitar
            .state()
            .notice()
            .is_some_and(|notice| notice.contains("This is a drum preset; open it on a drum track")),
        "{:?}",
        guitar.state().notice()
    );
}

#[test]
fn an_external_synth_offers_a_port_a_channel_and_the_programs() {
    let mut harness = app_with("basic/note_lengths.gp");
    harness.get_by_label("MIDI out").click();
    harness.run();
    harness.get_by_label("Port");
    harness.get_by_label("Channel");
    assert!(
        harness.query_by_label("24: Nylon Str Guitar").is_some(),
        "the hardware synth gets the program table too"
    );
}

#[test]
fn a_wah_block_follows_the_signs_and_shows_the_knobs_of_its_mode() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::{BlockChoice, WahModeSetting};
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // The jazz tone's board: strings, EQ, comp, then three empty places.
    click_in_chain(&harness, "Block 3: +");
    harness.run();
    click_in_chain(&harness, "Wah");
    harness.run();
    let wah = |harness: &Harness<'static, GuitarScoreApp>| {
        let tone = harness
            .state()
            .playback()
            .tone(0, 26, gscore_play::StringKind::Electric);
        let block = tone.chain.blocks[2].clone();
        assert_eq!(block.choice, BlockChoice::Wah);
        block.wah.unwrap_or_default()
    };
    let shows = |harness: &Harness<'static, GuitarScoreApp>, knob: &str| {
        let value = format!("{knob} value");
        harness.query_all_by_label(&value).next().is_some()
    };
    // No signs in this song: it rocks with the tempo.
    assert_eq!(wah(&harness).mode, WahModeSetting::Tempo);
    click_in_chain(&harness, "Fixed");
    harness.run();
    assert!(shows(&harness, "Pedal") && !shows(&harness, "Range"));
    harness.hover_at(egui::pos2(600.0, 1090.0));
    harness.run();
    harness.snapshot("sound_chain_wah");
    click_in_chain(&harness, "Touch");
    harness.run();
    assert!(shows(&harness, "Range") && shows(&harness, "Sensitivity"));
    click_in_chain(&harness, "Signs");
    harness.run();
    assert_eq!(wah(&harness).mode, WahModeSetting::Signs);
    assert!(shows(&harness, "Range") && !shows(&harness, "Sensitivity"));
    // (The edit palette has a tempo tile too, left of the window.)
    let tempo = harness
        .query_all_by_label("Tempo")
        .find(|node| (240.0..700.0).contains(&node.rect().center().x))
        .expect("the wah's tempo mode");
    tempo.click();
    harness.run();
    assert!(shows(&harness, "Time"));
    harness.hover_at(egui::pos2(600.0, 1090.0));
    harness.run();
    harness.snapshot("sound_chain_wah_tempo");
}

#[test]
fn a_pitch_block_shifts_by_semitones_and_cents() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::BlockChoice;
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    click_in_chain(&harness, "Block 3: +");
    harness.run();
    click_in_chain(&harness, "Pitch");
    harness.run();
    let shift = |harness: &Harness<'static, GuitarScoreApp>| {
        let tone = harness
            .state()
            .playback()
            .tone(0, 26, gscore_play::StringKind::Electric);
        let block = tone.chain.blocks[2].clone();
        assert_eq!(block.choice, BlockChoice::Pitch);
        block.pitch.unwrap_or_default()
    };
    // A new one shifts nothing until a knob is turned.
    assert_eq!(
        (shift(&harness).semitones, shift(&harness).cents),
        (0.0, 0.0)
    );
    for knob in ["Semitones value", "Cents value", "Mix value"] {
        assert!(harness.query_all_by_label(knob).next().is_some(), "{knob}");
    }
    harness.hover_at(egui::pos2(600.0, 1090.0));
    harness.run();
    harness.snapshot("sound_chain_pitch");
    // The quick way of shifting, for playing through.
    assert!(!shift(&harness).live);
    click_in_chain(&harness, "Live");
    harness.run();
    assert!(shift(&harness).live);
}

#[test]
fn a_delay_block_syncs_to_a_note_value_or_runs_free() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::{BlockChoice, DelayNoteSetting};
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    // The jazz tone's board: strings, EQ, comp, then three empty places.
    click_in_chain(&harness, "Block 3: +");
    harness.run();
    click_in_chain(&harness, "Delay");
    harness.run();
    let delay = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .tone(0, 26, gscore_play::StringKind::Electric)
            .chain
            .blocks[2]
            .clone()
    };
    let block = delay(&harness);
    assert_eq!(block.choice, BlockChoice::Delay);
    assert!(block.delay_sync, "synced by default");
    // One time for both sides, on one knob: a dotted eighth, the lead player's classic, typed.
    let type_time = |harness: &mut Harness<'static, GuitarScoreApp>, knob: &str, text: &str| {
        click_in_chain(harness, &format!("{knob} value"));
        harness.run();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.event(egui::Event::Text(text.to_owned()));
        harness.run();
        harness.key_press(egui::Key::Enter);
        harness.run();
    };
    type_time(&mut harness, "Time", "1/8.");
    harness.get_by_label("Block 3: Delay");
    harness.hover_at(egui::pos2(600.0, 1090.0));
    harness.run();
    harness.snapshot("sound_chain_delay");
    assert_eq!(delay(&harness).delay_note, DelayNoteSetting::DottedEighth);
    assert_eq!(delay(&harness).delay_right, None, "mono by default");
    // In stereo the right side starts at the same time and turns by itself.
    click_in_chain(&harness, "Stereo");
    harness.run();
    let right = |harness: &Harness<'static, GuitarScoreApp>| {
        delay(harness).delay_right.map(|right| right.note)
    };
    assert_eq!(right(&harness), Some(DelayNoteSetting::DottedEighth));
    type_time(&mut harness, "Time right", "1/4t");
    assert_eq!(right(&harness), Some(DelayNoteSetting::QuarterTriplet));
    assert_eq!(delay(&harness).delay_note, DelayNoteSetting::DottedEighth);
    harness.hover_at(egui::pos2(600.0, 1090.0));
    harness.run();
    harness.snapshot("sound_chain_delay_dual");
    // Free: milliseconds instead of the note values, on both sides.
    click_in_chain(&harness, "Free");
    harness.run();
    assert!(!delay(&harness).delay_sync);
    assert!(harness.query_all_by_label("Time left").next().is_some());
    // In mono again, both have the left's time.
    click_in_chain(&harness, "Mono");
    harness.run();
    assert_eq!(right(&harness), None);
    assert!(harness.query_all_by_label("Time").next().is_some());
}

#[test]
fn a_cab_starts_on_its_built_in_response_and_offers_the_others_in_a_dropdown() {
    let _gpu = common::lock_gpu();
    use gscore_app::chain_settings::{BlockChoice, CabinetSetting};
    let mut harness = app_with("basic/note_lengths.gp");
    open_sound_chain(&mut harness);
    click_in_chain(&harness, "Block 3: +");
    harness.run();
    click_in_chain(&harness, "Cab");
    harness.run();
    // No file dialog: the cab plays its built-in Rock response at once.
    assert!(!harness.state().is_busy(), "no file dialog");
    let cab = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .playback()
            .tone(0, 26, gscore_play::StringKind::Electric)
            .chain
            .blocks[2]
            .clone()
    };
    let block = cab(&harness);
    assert_eq!(block.choice, BlockChoice::Cabinet);
    assert_eq!(
        (block.cabinet, block.file.is_none()),
        (CabinetSetting::Rock, true)
    );
    harness.get_by_label("Block 3: Cab");
    // The dropdown offers the acoustic bodies and loading a file.
    harness.get_by_label("Cab response").click();
    harness.run();
    assert!(harness.query_all_by_label("Load file…").next().is_some());
    harness.get_by_label("Acoustic").click();
    harness.run();
    assert_eq!(cab(&harness).cabinet, CabinetSetting::Acoustic);
    harness.hover_at(egui::pos2(600.0, 1090.0));
    harness.run();
    harness.snapshot("sound_chain_cab");
}

#[test]
fn the_sound_automation_window_opens_with_the_a_key() {
    let mut harness = app_with("basic/note_lengths.gp");
    harness.key_press(egui::Key::A);
    harness.run();
    // The window's table is drawn with its row that adds a change.
    harness.get_by_label("Add a sound change");
}

/// A track with one sound: what its sound sends from the start, and a change that only
/// sends MIDI messages.
#[test]
fn a_track_with_one_sound_sends_midi_messages() {
    let _gpu = common::lock_gpu();
    use gscore_model::{MeasureIndex, MidiAction, MidiMessage};
    let mut harness = app_with("basic/note_lengths.gp");
    let track = TrackIndex::new(0);
    let bar = MeasureIndex::new(2);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor.set_cursor(gscore_edit::Cursor {
        measure: bar,
        ..editor.cursor()
    });
    harness.key_press(egui::Key::A);
    harness.run();
    harness.get_by_label("Add a sound change").click();
    harness.run();
    let points = song(&harness).midi_points(track, bar).to_vec();
    assert_eq!(points.len(), 1);
    assert_eq!(points[0].messages, []);
    // The file's own change at the start is number 1.
    harness.get_by_label("MIDI messages of change 2").click();
    harness.run();
    harness.get_by_label("+ Add a message").click();
    harness.run();
    // The lists open over the editor, which stays open.
    for (field, value) in [
        ("Channel of message 1", "3"),
        ("Type of message 1", "PC (program change)"),
    ] {
        harness.get_by_label(field).click();
        harness.run();
        harness.get_by_label(value).click();
        harness.run();
    }
    // The next one is for the same channel.
    harness.get_by_label("+ Add a message").click();
    harness.run();
    let messages = song(&harness).midi_points(track, bar)[0].messages.clone();
    let on_three = |action| MidiMessage::new(3, action);
    let both = [
        on_three(MidiAction::Program(0)),
        on_three(MidiAction::Control(0, 127)),
    ];
    assert_eq!(messages, both);
    harness.snapshot("sound_automation_midi");
    harness.get_by_label("Delete message 1").click();
    harness.run();
    assert_eq!(
        song(&harness).midi_points(track, bar)[0].messages,
        both[1..]
    );
    harness.key_press(egui::Key::Escape);
    harness.run();
    harness.get_by_label("Delete change 2").click();
    harness.run();
    assert!(song(&harness).midi_points(track, bar).is_empty());
    // Without a change at the start, the track's own sound has its row there.
    harness.get_by_label("Delete change 1").click();
    harness.run();
    harness.get_by_label("MIDI messages at the start").click();
    harness.run();
    harness.get_by_label("+ Add a message").click();
    harness.run();
    let state = song(&harness)
        .track(track)
        .unwrap()
        .sound_state()
        .unwrap()
        .to_owned();
    assert!(state.contains("CC 0=127 ch 1"), "{state}");
}

/// The status bar's MIDI lights and audio load: always there, also unused, and the lights
/// lead to their settings.
#[test]
fn the_midi_lights_are_always_shown() {
    let _gpu = common::lock_gpu();
    let harness = app_with("basic/note_lengths.gp");
    for name in ["MIDI in light", "MIDI out light", "Audio CPU"] {
        harness.get_by_label(name);
    }
    let settings = gscore_app::Settings {
        // No input: a machine without MIDI, as the CI's, would say so over the picture.
        midi_device_port: Some("No such device".to_owned()),
        ..gscore_app::Settings::default()
    };
    let mut harness = app_with_settings(testdata("basic/note_lengths.gp"), settings);
    harness.run_steps(3);
    harness.get_by_label("MIDI in light");
    harness.snapshot("midi_lights");
    harness.get_by_label("MIDI out light").click();
    harness.run_steps(6);
    harness.get_by_label("MIDI device");
    harness.get_by_label("MIDI in light").click();
    harness.run_steps(6);
    harness.get_by_label("Refresh inputs");
    harness.snapshot("settings_midi");
}

/// "MIDI only" turns a change of sound into one that leaves the sound alone, and back.
#[test]
fn a_sound_change_becomes_midi_only_and_back() {
    use gscore_model::MeasureIndex;
    let mut harness = app_with("basic/note_lengths.gp");
    let track = TrackIndex::new(0);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let _ = editor
        .execute_command(gscore_edit::Command::AddTrackSound {
            track,
            name: "Lead".into(),
            program: None,
            path: None,
        })
        .unwrap();
    let bar = MeasureIndex::new(3);
    let _ = editor
        .execute_command(gscore_edit::Command::SetSoundSwitch {
            track,
            measure: bar,
            position: 500,
            sound: 2,
            value: None,
        })
        .unwrap();
    harness.key_press(egui::Key::A);
    harness.run();
    let changes = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = song(harness);
        let sounds = song.sound_switches(track, bar).len();
        (sounds, song.midi_points(track, bar).len())
    };
    for (choice, expected) in [("MIDI only", (0, 1)), ("2. Lead", (1, 0))] {
        harness.get_by_label("Sound of change 2").click();
        harness.run();
        harness.get_by_label(choice).click();
        harness.run();
        assert_eq!(changes(&harness), expected, "{choice}");
    }
}

#[test]
fn a_sound_change_uses_the_cursor_even_with_an_existing_change() {
    use gscore_model::{BeatIndex, MeasureIndex};
    let mut harness = app_with("basic/note_lengths.gp");
    let track = TrackIndex::new(0);
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let _ = editor
        .execute_command(gscore_edit::Command::AddTrackSound {
            track,
            name: "Lead".into(),
            program: None,
            path: None,
        })
        .unwrap();
    // A later point should not push the proposed change to the end of the list.
    let _ = editor
        .execute_command(gscore_edit::Command::SetSoundSwitch {
            track,
            measure: MeasureIndex::new(5),
            position: 0,
            sound: 2,
            value: None,
        })
        .unwrap();
    let measure = MeasureIndex::new(2);
    editor.set_cursor(gscore_edit::Cursor {
        measure,
        beat: BeatIndex::new(5),
        ..editor.cursor()
    });
    harness.key_press(egui::Key::A);
    harness.run();
    harness.get_by_label("Add a sound change").click();
    harness.run();
    let song = song(&harness);
    assert!(song.sound_switches(track, MeasureIndex::new(1)).is_empty());
    let changes = song.sound_switches(track, measure);
    assert_eq!(changes.len(), 1);
    assert!((changes[0].position - 0.438).abs() < 0.0001);
    // The same spot is taken now. Keep it and use the next bar start.
    harness.get_by_label("Add a sound change").click();
    harness.run();
    let updated = harness.state().document().unwrap().song();
    assert_eq!(updated.sound_switches(track, measure), changes);
    assert_eq!(updated.sound_switches(track, MeasureIndex::new(3)).len(), 1);
}

#[test]
fn a_sound_change_goes_at_the_selected_bar_and_its_number_shows_its_bar() {
    use gscore_edit::{Command, Selection};
    use gscore_model::MeasureIndex;

    let mut harness = app_with("basic/note_lengths.gp");
    let _ = harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::AddTrackSound {
            track: TrackIndex::new(0),
            name: "Lead".to_owned(),
            program: None,
            path: None,
        })
        .unwrap();
    harness.key_press(egui::Key::A);
    harness.run();
    // The title names the track.
    let track = harness
        .state()
        .document()
        .unwrap()
        .song()
        .track(TrackIndex::new(0))
        .unwrap()
        .name()
        .to_owned();
    assert!(
        harness
            .query_all_by_label_contains(&format!("Sound automation – {track}"))
            .next()
            .is_some(),
        "the title bar names the track"
    );
    // With bar 5 selected, the new change goes at its start.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_selection(Some(Selection::Measures {
            anchor: MeasureIndex::new(4),
            focus: MeasureIndex::new(5),
            track: None,
        }));
    harness.get_by_label("Add a sound change").click();
    harness.run();
    let song = harness.state().document().unwrap().song();
    assert_eq!(
        song.sound_switches(TrackIndex::new(0), MeasureIndex::new(4))
            .len(),
        1,
        "the change is in the selected bar"
    );
    // A click on its number (2: adding a sound put change 1 in bar 1) takes the cursor,
    // and the page, to that bar.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .set_selection(None);
    harness.get_by_label("Go to change 2").click();
    harness.run();
    assert_eq!(
        harness
            .state()
            .document()
            .unwrap()
            .editor()
            .cursor()
            .measure
            .get(),
        4
    );
}

#[test]
fn a_transposing_instrument_is_chosen_by_its_c_and_concert_tone_with_the_key() {
    let mut harness = app_with("basic/multi_staff.gp");
    let track = TrackIndex::new(0);
    let written = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = song(harness);
        let concert = song.page_setup().concert_tone;
        (song.track(track).unwrap().notation_transposition(), concert)
    };
    let before = song(&harness);
    let (_, octave) = written(&harness).0;
    // A guitar's panel has nothing about it; the track's properties do.
    assert!(harness.query_by_label("Written pitch").is_none());
    harness.get_by_label("Track properties").click();
    harness.run();
    harness.get_by_label("Written pitch").click();
    harness.run();
    let trumpet = |label: &str| label.contains("trumpet");
    harness
        .get_by(|node| node.label().is_some_and(|label| trumpet(&label)))
        .click();
    harness.run();
    harness.get_by_label("Sounds an octave higher").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(written(&harness), ((-2, octave + 1), false));

    // The key window's switch goes with its key as one step.
    harness.get_by_label("Key signature").click();
    harness.run();
    harness.get_by_label("Concert tone").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(written(&harness), ((-2, octave + 1), true));
    undo(&mut harness);
    assert_eq!(written(&harness), ((-2, octave + 1), false));
    // The panel's button opens the properties too.
    harness.get_by_label("Written pitch").click();
    harness.run();
    harness.get_by_label("Close Track properties");
    harness.get_by_label("Cancel").click();
    harness.run();
    undo(&mut harness);
    assert!(gscore_model::differences(&before, &song(&harness)).is_empty());

    // A tab alone says where to play: nothing to choose.
    harness.get_by_label("Standard notation").scroll_to_me();
    harness.run();
    let staves = song(&harness).track(track).unwrap().staves();
    assert!(staves.notation());
    if !staves.tablature() {
        harness.get_by_label("Tablature").click();
        harness.run();
    }
    harness.get_by_label("Standard notation").click();
    harness.run();
    assert!(harness.query_by_label("Written pitch").is_none());
}

/// A gradient over all tracks is one undo step, and Cancel leaves the colors alone.
#[test]
fn a_gradient_colors_all_tracks_in_one_step() {
    let mut harness = app_with("basic/multi_staff.gp");
    let colors = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<u32> {
        song(harness)
            .tracks()
            .map(|track| track.color().rgb())
            .collect()
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
    };
    let before = colors(&harness);
    for end in ["Cancel", "OK"] {
        harness.get_by_label("Tools").click();
        harness.run();
        click(&mut harness, "Track colors\u{2026}");
        click(&mut harness, "Sunset");
        assert_eq!(colors(&harness), before, "only shown until OK");
        click(&mut harness, end);
        if end == "Cancel" {
            assert_eq!(colors(&harness), before);
        }
    }
    let after = colors(&harness);
    assert_eq!((after[0], after[after.len() - 1]), (0xFF_D166, 0x5B_2A86));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(colors(&harness), before);
}

/// The master row has a color of its own: from its strip in the grid, or as a step of the
/// gradient once it is ticked. It is kept in the file.
#[test]
fn the_master_row_has_a_color_too() {
    let mut harness = app_with("basic/multi_staff.gp");
    let media = |harness: &Harness<'static, GuitarScoreApp>| {
        song(harness).media_state().unwrap_or_default().to_owned()
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label(label).click();
        harness.run();
    };
    click(&mut harness, "Master color");
    click(&mut harness, "Color Blue");
    assert!(media(&harness).contains(&format!("\"master\":{}", 0x1E_88E5)));
    let first = song(&harness).tracks().next().unwrap().color();
    harness.get_by_label("Tools").click();
    harness.run();
    click(&mut harness, "Track colors\u{2026}");
    click(&mut harness, "Sunset");
    harness.get_by_label("Color row: Master").scroll_to_me();
    harness.run();
    click(&mut harness, "Color row: Master");
    click(&mut harness, "OK");
    // The last step is the master's.
    assert!(media(&harness).contains(&format!("\"master\":{}", 0x5B_2A86)));
    assert_ne!(song(&harness).tracks().next().unwrap().color(), first);
    undo(&mut harness);
    assert!(media(&harness).contains(&format!("\"master\":{}", 0x1E_88E5)));
    assert_eq!(
        song(&harness).tracks().next().unwrap().color(),
        first,
        "one step"
    );
    click(&mut harness, "Master color");
    click(&mut harness, "No color");
    assert!(!media(&harness).contains("master"));
}

/// What plays a new track is chosen in its window, and undone with the track.
#[test]
fn a_new_tracks_sound_source_is_chosen_in_its_window() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let tracks = |harness: &Harness<'static, GuitarScoreApp>| song(harness).track_count();
    assert_eq!(tracks(&harness), 1);
    harness.state_mut().open_new_track();
    harness.run();
    harness.get_by_label("Instruments: Drums").click();
    harness.run();
    // The window is drawn after the track panel, which has the same switch.
    let switch = harness.query_all_by_label("MIDI synth").last();
    switch.unwrap().click();
    harness.run();
    harness.get_by_label("Create track").click();
    harness.run();
    assert_eq!(tracks(&harness), 2);
    // The panel shows the SoundFont's kits, not the recorded ones a kit starts on.
    harness.get_by_label("Group: Drum kits");
    assert!(harness.query_by_label("Tight Metal Kit").is_none());
    undo(&mut harness);
    assert_eq!(tracks(&harness), 1, "one step");
}

/// A new piano is on a grand staff, unless that is switched off in its window.
#[test]
fn a_new_piano_has_a_grand_staff() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    for (track, staves) in [(1, 2), (2, 1)] {
        harness.state_mut().open_new_track();
        harness.run();
        harness.get_by_label("Instruments: Keyboards").click();
        harness.run();
        if staves == 2 {
            harness.snapshot("new_track_piano");
        } else {
            harness
                .get_by_label("Single staff of the new track")
                .click();
            harness.run();
        }
        harness.get_by_label("Create track").click();
        harness.run();
        let own = song(&harness);
        let view = own.track(TrackIndex::new(track)).unwrap();
        assert_eq!(view.staff_count(), staves);
        let lower = view.all_staves().last().unwrap();
        let clef = lower.measures().next().unwrap().clef();
        let bass = clef == Some(gscore_model::Clef::Bass);
        assert_eq!(bass, staves == 2);
    }
    undo(&mut harness);
    assert_eq!(song(&harness).track_count(), 2, "one step");
}

/// A MIDI sound far down the list becomes a track, and its properties open where it is.
#[test]
fn an_exotic_instrument_is_chosen_and_found_again() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    harness.state_mut().open_new_track();
    harness.run();
    choose_instrument(&mut harness, "Synth sounds", "Square wave");
    harness.get_by_label("Sci-fi").scroll_to_me();
    harness.run();
    harness.get_by_label("Sci-fi").click();
    harness.run();
    harness.get_by_label("Create track").click();
    harness.run();
    let track = TrackIndex::new(1);
    let own = song(&harness);
    assert_eq!(own.track_sound(track).unwrap().program, 103);
    let symbol = own.track(track).unwrap().symbol();
    assert_eq!(symbol, Some(gscore_model::InstrumentSymbol::SciFi));

    // The list is longer than the window: it opens at the track's instrument.
    open_properties(&mut harness);
    let groups = harness.get_by_label("Instruments: Electric guitar").rect();
    let buttons = harness.get_by_label("OK").rect();
    let row = harness.get_by_label("Sci-fi").rect();
    assert!(row.top() >= groups.top() && row.bottom() < buttons.top());
    harness.snapshot("track_properties_exotic");
}

/// A piano has no strings, tuning, capo and, until it exists, no tablature.
#[test]
fn a_new_piano_has_no_strings_and_can_show_a_tablature_later() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    harness.state_mut().open_new_track();
    harness.run();
    let off = |harness: &Harness<'static, GuitarScoreApp>, name: &str| {
        harness.get_by_label(name).accesskit_node().is_disabled()
    };
    let strings = ["More strings", "Tuning of the track", "Capo"];
    for name in strings {
        assert!(!off(&harness, name), "{name}");
    }
    choose_instrument(&mut harness, "Keyboards", "Piano");
    for name in strings {
        assert!(off(&harness, name), "{name}");
    }
    assert!(off(&harness, "Tablature of the new track"));
    harness.get_by_label("Create track").click();
    harness.run();
    let track = TrackIndex::new(1);
    let own = song(&harness);
    let view = own.track(track).unwrap();
    assert_eq!(view.instrument_kind(), gscore_model::InstrumentKind::Other);
    assert_eq!(view.staff_count(), 2);

    open_properties(&mut harness);
    assert!(off(&harness, "Capo"));
    harness.get_by_label("Tablature in the properties").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    let own = song(&harness);
    assert!(own.track(track).unwrap().staves().tablature());
}

/// A guitar with a capo keeps its pitches as a piano, and as a guitar again.
#[test]
fn a_guitar_becomes_a_piano_and_a_guitar_again() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    // On a grand staff the lower notes are on the lower staff.
    let all = |harness: &Harness<'static, GuitarScoreApp>| {
        let own = song(harness);
        let track = own.track(TrackIndex::new(0)).unwrap();
        let mut found = Vec::new();
        for staff in track.all_staves().map(|staff| staff.view()) {
            let voices = staff.measures().flat_map(|bar| bar.voices());
            let notes = voices.flat_map(|voice| voice.beats().flat_map(|beat| beat.notes()));
            found.extend(notes.map(|note| staff.written_pitch(&note).unwrap().get()));
        }
        found.sort_unstable();
        found
    };
    let before = all(&harness);
    let kind = |harness: &Harness<'static, GuitarScoreApp>| {
        let own = song(harness);
        let track = own.track(TrackIndex::new(0)).unwrap();
        (track.instrument_kind(), track.capo().unwrap())
    };
    for (group, name, now) in [
        ("Keyboards", "Piano", gscore_model::InstrumentKind::Other),
        ("Woodwinds", "Bassoon", gscore_model::InstrumentKind::Other),
        ("Woodwinds", "Alto sax", gscore_model::InstrumentKind::Other),
        (
            "Acoustic guitar",
            "Steel guitar",
            gscore_model::InstrumentKind::Strings,
        ),
    ] {
        open_properties(&mut harness);
        choose_instrument(&mut harness, group, name);
        harness.get_by_label("OK").click();
        harness.run();
        assert_eq!(kind(&harness), (now, 0), "{name}");
        assert_eq!(all(&harness), before, "{name}");
        if name == "Bassoon" {
            let own = song(&harness);
            let track = own.track(TrackIndex::new(0)).unwrap();
            let bass =
                |bar: gscore_model::MeasureView<'_>| bar.clef() == Some(gscore_model::Clef::Bass);
            assert!(track.measures().all(bass), "every bar is in bass clef");
        }
    }
}

/// Opens the properties of the first track.
fn open_properties(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.get_by_label("Track properties").click();
    harness.run();
}

fn choose_instrument(harness: &mut Harness<'static, GuitarScoreApp>, group: &str, name: &str) {
    harness
        .get_by_label(&format!("Instruments: {group}"))
        .click();
    harness.run();
    harness.get_by_label(name).click();
    harness.run();
}

/// The pitches of the first track's notes, in order.
fn pitches(song: &Song) -> Vec<u8> {
    let track = song.track(TrackIndex::new(0)).unwrap();
    let voices = track.measures().flat_map(|bar| bar.voices());
    let notes = voices.flat_map(|voice| voice.beats().flat_map(|beat| beat.notes()));
    let pitches = notes.filter_map(|note| track.written_pitch(&note).ok());
    pitches.map(|pitch| pitch.get()).collect()
}

/// The properties show all a new track is asked for, and change nothing by themselves.
#[test]
fn the_properties_have_every_field_and_change_nothing_by_themselves() {
    let _gpu = common::lock_gpu();
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let before = song(&harness);
    open_properties(&mut harness);
    harness.snapshot("track_properties");
    harness.get_by_label("OK").click();
    harness.run();
    assert!(gscore_model::differences(&before, &song(&harness)).is_empty());
    assert!(!harness.state().document().unwrap().is_dirty());
    // Another instrument and back to its own is no change either.
    open_properties(&mut harness);
    choose_instrument(&mut harness, "Bass", "Fingered bass");
    choose_instrument(&mut harness, "Acoustic guitar", "Steel guitar");
    harness.get_by_label("OK").click();
    harness.run();
    assert!(!harness.state().document().unwrap().is_dirty());
}

/// Another instrument keeps the pitch of the notes, and the tuning when it has the same strings.
#[test]
fn another_instrument_keeps_the_notes() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let before = song(&harness);
    let first = TrackIndex::new(0);
    let tuning = |song: &Song| song.track(first).unwrap().tuning().unwrap();
    open_properties(&mut harness);
    choose_instrument(&mut harness, "Acoustic guitar", "Nylon guitar");
    harness.get_by_label("OK").click();
    harness.run();
    let nylon = song(&harness);
    assert_eq!(nylon.track_sound(first).unwrap().program, 24);
    assert_eq!(tuning(&nylon), tuning(&before), "still DADGAD");
    undo(&mut harness);
    assert!(gscore_model::differences(&before, &song(&harness)).is_empty());

    open_properties(&mut harness);
    choose_instrument(&mut harness, "Bass", "Fingered bass");
    harness.get_by_label("OK").click();
    harness.run();
    let bass = song(&harness);
    assert_eq!(bass.track(first).unwrap().string_count(), 4);
    assert_eq!(pitches(&bass), pitches(&before));
    assert_eq!(bass.track(first).unwrap().name(), "Steel Guitar");
    undo(&mut harness);
    assert!(gscore_model::differences(&before, &song(&harness)).is_empty());

    // A piano comes with its two staves.
    open_properties(&mut harness);
    choose_instrument(&mut harness, "Keyboards", "Piano");
    harness.get_by_label("OK").click();
    harness.run();
    assert_eq!(song(&harness).track(first).unwrap().staff_count(), 2);
    undo(&mut harness);
    assert!(
        gscore_model::differences(&before, &song(&harness)).is_empty(),
        "one step"
    );
}

/// The switch for a track that rings throughout: one step to undo, and not for drums.
#[test]
fn the_properties_let_a_track_ring_throughout() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let rings = |harness: &Harness<'static, GuitarScoreApp>| {
        song(harness).track(TrackIndex::new(0)).unwrap().lets_ring()
    };
    open_properties(&mut harness);
    harness.get_by_label("Let ring throughout").click();
    harness.run();
    harness.get_by_label("OK").click();
    harness.run();
    assert!(rings(&harness));
    undo(&mut harness);
    assert!(!rings(&harness));
}

/// Of a track with several sounds, the window changes the first.
#[test]
fn the_properties_change_the_first_sound_alone() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let first = TrackIndex::new(0);
    let command = gscore_edit::parse_line("add_track_sound track=1 name=Lead program=30");
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let _ = editor.execute_command(command.unwrap().unwrap()).unwrap();
    harness.run();
    open_properties(&mut harness);
    choose_instrument(&mut harness, "Acoustic guitar", "Nylon guitar");
    harness.get_by_label("OK").click();
    harness.run();
    let song = song(&harness);
    let program = |sound| song.track_sound_at(first, sound).unwrap().program;
    assert_eq!((program(0), program(1)), (24, 30));
}

/// What the song does not take cannot be applied, and the button says why.
#[test]
fn properties_the_song_refuses_cannot_be_applied() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    open_properties(&mut harness);
    let off = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.get_by_label("OK").accesskit_node().is_disabled()
    };
    assert!(!off(&harness));
    // Its notes are on the strings that would go.
    for _ in 0..4 {
        harness.get_by_label("Fewer strings").click();
        harness.run();
    }
    assert!(off(&harness));
    harness.get_by_label("OK").hover();
    harness.run_steps(40);
    assert!(
        harness
            .query_by_label_contains("on the strings that would be removed")
            .is_some()
    );
}

/// The picker for any other color is in the menu of the track panel; a drag in it is one undo
/// step.
#[test]
fn any_color_can_be_picked_in_the_track_panel() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let color = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = song(harness);
        song.track(TrackIndex::new(0)).unwrap().color().rgb()
    };
    let before = color(&harness);
    harness.get_by_label("Track color").click();
    harness.run();
    let presets = harness.get_by_label("Color Black").rect();
    let from = egui::pos2(
        harness.get_by_label("Color Red").rect().left() + 60.0,
        presets.bottom() + 90.0,
    );
    harness.hover_at(from);
    harness.drag_at(from);
    harness.run();
    let first = color(&harness);
    for step in 1..=4 {
        harness.hover_at(from + egui::vec2(20.0 * step as f32, 5.0));
        harness.run();
    }
    let last = color(&harness);
    harness.drop_at(from + egui::vec2(80.0, 5.0));
    harness.run();
    assert!(
        first != before && last != first,
        "{before:x} {first:x} {last:x}"
    );
    harness.get_by_label("Color Red");
    harness.key_press(egui::Key::Escape);
    harness.run();
    undo(&mut harness);
    assert_eq!(color(&harness), before, "one step");
}

/// A track that is not ticked keeps its color, and the gradient runs over the others.
#[test]
fn a_gradient_leaves_out_the_tracks_not_ticked() {
    let mut harness = app_with("basic/multi_staff.gp");
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    for _ in 0..2 {
        let track = TrackIndex::new(0);
        editor
            .execute_command(gscore_edit::Command::DuplicateTrack { track })
            .unwrap();
    }
    harness.run();
    let colors = |harness: &Harness<'static, GuitarScoreApp>| -> Vec<u32> {
        let song = song(harness);
        let colors = song.tracks().map(|track| track.color().rgb());
        colors.collect()
    };
    let click = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        harness.get_by_label_contains(label).click();
        harness.run();
    };
    let before = colors(&harness);
    assert!(before.len() >= 3);
    harness.get_by_label("Tools").click();
    harness.run();
    click(&mut harness, "Track colors\u{2026}");
    click(&mut harness, "Color track 1:");
    click(&mut harness, "Sunset");
    harness.get_by_label("OK").click();
    harness.run();
    let after = colors(&harness);
    assert_eq!(after[0], before[0], "left out");
    assert_eq!((after[1], after[after.len() - 1]), (0xFF_D166, 0x5B_2A86));
}

/// The instruments say what they are, so only the symbols have a tooltip; a row without one
/// shows no empty box.
#[test]
fn only_what_has_a_hint_shows_a_tooltip() {
    let mut harness = app_with("basic/steel_guitar_dadgad.gp");
    let tooltip = |harness: &mut Harness<'static, GuitarScoreApp>| {
        // It shows once the mouse has rested.
        for _ in 0..60 {
            harness.step();
        }
        harness.ctx.memory(|memory| {
            let layers = memory.areas().visible_layer_ids();
            layers
                .iter()
                .any(|layer| layer.order == egui::Order::Tooltip)
        })
    };
    harness.state_mut().open_new_track();
    harness.run();
    harness.get_by_label("Overdriven guitar").hover();
    assert!(!tooltip(&mut harness));
    harness.get_by_label("Symbol").click();
    harness.run();
    let symbol = harness.get_all_by_label("Muted guitar").last();
    symbol.unwrap().hover();
    assert!(tooltip(&mut harness));
}
