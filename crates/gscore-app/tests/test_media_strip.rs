//! The sync strip (M27): a song that links a recording shows it above the song grid, with
//! the waveform, the score's bars, the sync points and the playhead.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::indexing_slicing
)]
#![allow(unused_crate_dependencies)]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use gscore_app::{GuitarScoreApp, VideoPlayer, VideoStatus};
use gscore_edit::Command;
use gscore_model::{BeatIndex, MeasureIndex};

mod common;

/// Twenty seconds of mono 16-bit WAV at 22.05 kHz: a decaying low tone on every half
/// second, louder on every second (a beat and its downbeats, synthetic).
fn beats_wav(path: &Path) {
    let rate = 22_050_u32;
    let samples: Vec<i16> = (0..rate * 20)
        .map(|i| {
            let t = f64::from(i) / f64::from(rate);
            let beat = t % 0.5;
            let loud = if (t % 2.0) < 0.5 { 0.8 } else { 0.45 };
            let level = loud * (-beat * 9.0).exp();
            (level * (t * 2.0 * std::f64::consts::PI * 110.0).sin() * 32_000.0) as i16
        })
        .collect();
    mono_wav(path, rate, &samples);
}

/// How tall the title bar of the app's windows is.
const TITLE_BAR: f32 = 34.0;

/// Writes `samples` as a mono 16-bit WAV file.
fn mono_wav(path: &Path, rate: u32, samples: &[i16]) {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data.len() as u32).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(1_u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend(2_u16.to_le_bytes());
    out.extend(16_u16.to_le_bytes());
    out.extend(b"data");
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(data);
    std::fs::write(path, out).unwrap();
}

/// The strip starts hidden; these tests show it as the grid's icon or the View menu does.
fn show_strip(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.state_mut().view_mut().show_sync_strip = true;
}

/// Runs frames until background jobs are done and nothing moves any more, however long that
/// takes on a busy machine.
fn settle(harness: &mut Harness<'static, GuitarScoreApp>) {
    let started = Instant::now();
    harness.step();
    while harness.state().is_busy() || harness.try_run().is_err() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// `note_lengths.gp` in a window, with no recording linked.
fn open_song() -> Harness<'static, GuitarScoreApp> {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 720.0))
        .build_eframe(move |cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    settle(&mut harness);
    harness
}

/// `note_lengths.gp` linked to a generated recording, bar 1 pinned at 0.5 s and bar 5 at
/// 8.5 s, decoded and shown.
fn linked(gpu: bool) -> (Harness<'static, GuitarScoreApp>, PathBuf) {
    linked_with(gpu, None)
}

/// As `linked`, with frames `step_dt` seconds long.
fn linked_with(gpu: bool, step_dt: Option<f32>) -> (Harness<'static, GuitarScoreApp>, PathBuf) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "gscore-media-strip-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("take.wav");
    beats_wav(&wav);
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let builder = Harness::builder().with_size(egui::vec2(1100.0, 720.0));
    let builder = if gpu { builder.wgpu() } else { builder };
    let builder = match step_dt {
        Some(dt) => builder.with_step_dt(dt),
        None => builder,
    };
    let mut harness = builder.build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    show_strip(&mut harness);
    settle(&mut harness);
    let state = serde_json::json!({
        "source": {"kind": "local", "path": wav.to_string_lossy(), "name": "take.wav"},
        "points": [
            {"measure": 0, "media_micros": 500_000},
            {"measure": 4, "media_micros": 8_500_000},
        ],
    });
    harness
        .state_mut()
        .document_mut()
        .expect("a document")
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .expect("media is set");
    settle(&mut harness);
    (harness, dir)
}

/// A double click resets a media strip's fader to 0 dB as well, as one undo step.
#[test]
fn double_clicking_a_media_strips_fader_resets_it_to_0_db() {
    let (mut harness, dir) = linked_with(false, Some(1.0 / 120.0));
    harness.get_by_label("Mixer view").click();
    harness.run_steps(3);
    let recording = |harness: &Harness<'static, GuitarScoreApp>| -> f64 {
        let media = harness
            .state()
            .document()
            .unwrap()
            .song()
            .media_state()
            .unwrap()
            .to_owned();
        let media: serde_json::Value = serde_json::from_str(&media).unwrap();
        // The level at unity is left out of the stored state.
        media["recording"]["volume"].as_f64().unwrap_or(1.0)
    };
    // Away from unity first, so the reset has something to do.
    let mut state: serde_json::Value = serde_json::from_str(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .media_state()
            .unwrap(),
    )
    .unwrap();
    state["recording"]["volume"] = serde_json::json!(0.5);
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(3);
    assert!((recording(&harness) - 0.5).abs() < 0.01);

    let fader = harness.get_by_label("Audio volume").rect();
    click(&mut harness, fader.center(), 2);
    assert!(
        (recording(&harness) - 1.0).abs() < 0.01,
        "the media strip's fader did not reset (at {})",
        recording(&harness)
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
    assert!(
        (recording(&harness) - 0.5).abs() < 0.01,
        "one undo step for the double click (at {})",
        recording(&harness)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_recording_path_hides_while_the_pointer_is_on_the_waveform() {
    let (mut harness, dir) = linked(false);
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let media: serde_json::Value = serde_json::from_str(&media).unwrap();
    let path = media["source"]["path"].as_str().unwrap().to_owned();
    assert!(
        harness.query_by_label(&path).is_some(),
        "the path is shown at rest"
    );
    // Into the waveform, between two markers and below their flags.
    harness.hover_at(egui::pos2(390.0, wave_y(&harness)));
    harness.run();
    assert!(
        harness.query_by_label(&path).is_none(),
        "the path stayed over the waveform"
    );
    // Out of it: back with the bar numbers beside it.
    harness.event(egui::Event::PointerGone);
    harness.run();
    assert!(
        harness.query_by_label(&path).is_some(),
        "the path did not come back"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn steady_tempo_is_kept_with_the_song() {
    let (mut harness, _dir) = linked(false);
    let media = |harness: &Harness<'_, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .media_state()
            .unwrap()
            .to_owned()
    };
    assert!(!media(&harness).contains("steady"), "{}", media(&harness));
    harness.get_by_label("Steady tempo").click();
    harness.run();
    assert!(
        media(&harness).contains("\"steady\":true"),
        "{}",
        media(&harness)
    );
}

#[test]
fn a_linked_recording_shows_its_strip_and_clearing_unpins_it() {
    let (mut harness, dir) = linked(false);
    assert!(harness.query_by_label("Enable").is_some());
    harness.get_by_label("Clear Sync Points").click();
    harness.run();
    let song = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap();
    assert!(!song.contains("media_micros"), "{song}");
    // One undo brings the points back.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::Undo)
        .unwrap();
    harness.run();
    let song = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap();
    assert!(song.contains("8500000"), "{song}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_strip_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let (mut harness, dir) = linked(true);
    // A stable path in the strip: the unique test directory has the process id in it, which
    // changed the file name and its dark label in every run. Copy the recording to a fixed
    // place and point the song at it (the waveform is the same).
    let stable = std::env::temp_dir().join("gscore-media-strip-snapshot");
    std::fs::create_dir_all(&stable).unwrap();
    let wav = stable.join("take.wav");
    std::fs::copy(dir.join("take.wav"), &wav).unwrap();
    let current = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let mut state: serde_json::Value = serde_json::from_str(&current).unwrap();
    state["source"] = serde_json::json!({
        "kind": "local",
        "path": wav.to_string_lossy(),
        "name": "take.wav",
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(4);
    // The test host has no audio output, so opening the recording leaves a notification
    // ("just now" becomes "1 minute ago"): close it, or the snapshot would drift.
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    // The presets scroll to the one that is used.
    common::settle(&mut harness);
    harness.snapshot("media_strip");
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(stable);
}

#[test]
fn the_grid_icon_opens_the_strip_without_a_recording() {
    let mut harness = open_song();
    harness.state_mut().view_mut().show_sync_strip = false;
    harness.run();
    assert!(!harness.state().view().show_sync_strip, "hidden at first");
    // The grid header's waveform icon is enabled for a song, recording or not.
    harness.get_by_label("Sync strip").click();
    harness.run();
    assert!(harness.state().view().show_sync_strip, "the icon opened it");
    assert!(
        harness.query_by_label("Link a Recording…").is_some(),
        "it offers the recording picker"
    );
}

/// What the grid header's waveform button says of the song's audio when pointed at.
fn audio_button_says(harness: &mut Harness<'static, GuitarScoreApp>) -> &'static str {
    let at = harness.get_by_label("Sync strip").rect().center();
    harness.hover_at(at);
    harness.run_steps(60);
    let says = [
        ("Audio is linked, but not loaded", "linked, but not loaded"),
        ("No audio is linked", "not linked"),
        ("Audio is linked", "linked"),
    ];
    let said = says
        .into_iter()
        .find(|(text, _)| harness.query_by_label_contains(text).is_some());
    said.map_or("nothing", |(_, short)| short)
}

#[test]
fn the_grid_icon_tells_whether_the_song_has_audio() {
    let mut harness = open_song();
    assert_eq!(audio_button_says(&mut harness), "not linked");
    let (mut harness, dir) = linked(true);
    assert_eq!(audio_button_says(&mut harness), "linked");
    let _ = std::fs::remove_dir_all(dir);
}

/// A recording of the song itself (rendered with a test SoundFont) starting 2 s in and
/// played 10 % slower is synced by itself once linked: bar 1 lands at 2 s.
#[test]
fn a_linked_recording_of_the_song_syncs_itself() {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 720.0))
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    show_strip(&mut harness);
    let settle = |harness: &mut Harness<'static, GuitarScoreApp>| {
        let started = Instant::now();
        harness.run_steps(4);
        while harness.state().is_busy() {
            assert!(started.elapsed() < Duration::from_secs(60), "timed out");
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run_steps(4);
    };
    settle(&mut harness);

    // The recording.
    let song = harness.state().document().unwrap().song().clone();
    let sequence = gscore_play::Sequence::new(&song, None).unwrap();
    let last = sequence.measures.last().unwrap().start;
    let at = |seconds: f64| (seconds * 1e6) as u64;
    let written = sequence.tempo.micros_at(last) as f64 / 1e6;
    // Rendering starts at the first note; the intro is added below.
    let anchors = [
        gscore_play::TickAnchor {
            tick: 0,
            media_micros: 0,
        },
        gscore_play::TickAnchor {
            tick: last,
            media_micros: at(written * 1.1),
        },
    ];
    let played = gscore_play::MediaSync::from_ticks(&sequence, &anchors)
        .unwrap()
        .synchronize(&sequence);
    let bank = gscore_audio::SoundBank::from_bytes(&gscore_audio::testing::sine_soundfont("Sine"))
        .unwrap();
    let mut wav = Vec::new();
    gscore_audio::write_wav_at(&mut wav, &played, &bank, 22_050).unwrap();
    // Stereo 16-bit after a 44-byte header: mono, behind two seconds of silence.
    let mut samples = vec![0_i16; 2 * 22_050];
    samples.extend(wav[44..].as_chunks::<4>().0.iter().map(|frame| {
        let left = i16::from_le_bytes([frame[0], frame[1]]);
        let right = i16::from_le_bytes([frame[2], frame[3]]);
        ((i32::from(left) + i32::from(right)) / 2) as i16
    }));
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "gscore-auto-sync-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.wav");
    mono_wav(&path, 22_050, &samples);

    // Linked without sync points: decoded, then synced.
    let state = serde_json::json!({
        "source": {"kind": "local", "path": path.to_string_lossy(), "name": "song.wav"},
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    settle(&mut harness);
    settle(&mut harness);
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let parsed: serde_json::Value = serde_json::from_str(&media).unwrap();
    let points = parsed["points"]
        .as_array()
        .expect("points were placed")
        .clone();
    assert!(points.len() >= 5, "{media}");
    let first = &points[0];
    assert_eq!(first["measure"], 0, "{media}");
    let micros = first["media_micros"].as_u64().unwrap();
    assert!(micros.abs_diff(2_000_000) < 30_000, "bar 1 at {micros} µs");
    for point in &points {
        let index = sequence
            .measures
            .iter()
            .position(|span| span.measure.get() == point["measure"].as_u64().unwrap() as usize)
            .unwrap();
        let expected = 2_000_000 + played.tempo.micros_at(sequence.measures[index].start);
        let got = point["media_micros"].as_u64().unwrap();
        assert!(
            got.abs_diff(expected) < 40_000,
            "{point}: expected {expected}"
        );
        assert_eq!(point["auto"], true, "{point}");
    }

    // Bar 3 dragged 50 ms late by hand, then synced again: it stays a point placed by
    // hand, snaps back onto its notes, and the others are found around it.
    let mut state = parsed.clone();
    let third = state["points"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|point| point["measure"] == 2)
        .expect("bar 3 was placed");
    let placed = third["media_micros"].as_u64().unwrap();
    third["media_micros"] = serde_json::json!(placed + 50_000);
    third.as_object_mut().unwrap().remove("auto");
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    settle(&mut harness);
    harness.get_by_label("Sync Automatically").click();
    settle(&mut harness);
    settle(&mut harness);
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let parsed: serde_json::Value = serde_json::from_str(&media).unwrap();
    let points = parsed["points"].as_array().unwrap();
    assert!(points.len() >= 5, "{media}");
    for point in points {
        let measure = point["measure"].as_u64().unwrap() as usize;
        let index = sequence
            .measures
            .iter()
            .position(|span| span.measure.get() == measure)
            .unwrap();
        let expected = 2_000_000 + played.tempo.micros_at(sequence.measures[index].start);
        let got = point["media_micros"].as_u64().unwrap();
        assert!(
            got.abs_diff(expected) < 40_000,
            "{point}: expected {expected}"
        );
        assert_eq!(point.get("auto").is_none(), measure == 2, "{point}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// Presses at `from`, moves to `to` in steps, releases.
fn drag(harness: &mut Harness<'static, GuitarScoreApp>, from: egui::Pos2, to: egui::Pos2) {
    harness.event(egui::Event::PointerMoved(from));
    harness.step();
    harness.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    for step in 1..=10 {
        let pos = from + (to - from) * (step as f32 / 10.0);
        harness.event(egui::Event::PointerMoved(pos));
        harness.step();
    }
    harness.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.event(egui::Event::PointerGone);
    harness.run_steps(4);
}

/// The time of the sync point on `measure` (zero-based).
fn point_micros(harness: &Harness<'static, GuitarScoreApp>, measure: u64) -> i64 {
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let parsed: serde_json::Value = serde_json::from_str(&media).unwrap();
    parsed["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|point| point["measure"] == measure)
        .and_then(|point| point["media_micros"].as_i64())
        .unwrap_or_else(|| panic!("no point on bar {}: {media}", measure + 1))
}

/// Points per second at the fitting zoom: the strip (from x 8, 1084 points wide) shows the
/// 20 s take and the 2 s before it.
const FIT: f32 = 1084.0 / 22.0;

/// The x of `seconds` into the take at `scale` points a second.
fn x_at(seconds: f32, scale: f32) -> f32 {
    8.0 + (seconds + 2.0) * scale
}

/// The y of the waveform's middle, wherever the rest of the window places the strip.
fn wave_y(harness: &Harness<'static, GuitarScoreApp>) -> f32 {
    harness.get_by_label("Sync waveform").rect().center().y
}

#[test]
fn the_first_marker_drags_before_the_recordings_start() {
    let (mut harness, dir) = linked(false);
    // Bar 1 at 0.5 s of the take goes to a second before it starts (a pickup's rests).
    let y = wave_y(&harness);
    drag(
        &mut harness,
        egui::pos2(x_at(0.5, FIT) + 1.0, y),
        egui::pos2(x_at(-1.0, FIT), y),
    );
    let micros = point_micros(&harness, 0);
    assert!((micros + 1_000_000).abs() < 60_000, "bar 1 at {micros} µs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_automatic_marker_can_be_dragged_too() {
    let (mut harness, dir) = linked(false);
    let state = serde_json::json!({
        "source": {"kind": "local", "path": dir.join("take.wav").to_string_lossy(), "name": "take.wav"},
        "points": [
            {"measure": 0, "media_micros": 500_000, "auto": true},
            {"measure": 4, "media_micros": 8_500_000, "auto": true},
        ],
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(3);
    let y = wave_y(&harness);
    drag(
        &mut harness,
        egui::pos2(x_at(0.5, FIT) + 1.0, y),
        egui::pos2(x_at(1.5, FIT), y),
    );
    let micros = point_micros(&harness, 0);
    assert!((micros - 1_500_000).abs() < 60_000, "bar 1 at {micros} µs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hand_marker_drags_past_nearby_automatic_points() {
    let (mut harness, dir) = linked(false);
    // A hand-set bar 1 and an automatic point at each of the next two bars.
    let state = serde_json::json!({
        "source": {"kind": "local", "path": dir.join("take.wav").to_string_lossy(), "name": "take.wav"},
        "points": [
            {"measure": 0, "media_micros": 500_000},
            {"measure": 1, "media_micros": 1_500_000, "auto": true},
            {"measure": 2, "media_micros": 2_500_000, "auto": true},
        ],
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(3);
    let y = wave_y(&harness);
    drag(
        &mut harness,
        egui::pos2(x_at(0.5, FIT) + 1.0, y),
        egui::pos2(x_at(2.0, FIT), y),
    );
    let micros = point_micros(&harness, 0);
    assert!((micros - 2_000_000).abs() < 60_000, "bar 1 at {micros} µs");
    // The automatic points after it followed, keeping their spacing.
    let second = point_micros(&harness, 1);
    let third = point_micros(&harness, 2);
    assert!((second - 3_000_000).abs() < 60_000, "bar 2 at {second} µs");
    assert!((third - 4_000_000).abs() < 60_000, "bar 3 at {third} µs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hand_markers_flag_drags_like_its_line() {
    let (mut harness, dir) = linked(false);
    let top = harness.get_by_label("Sync waveform").rect().top() + 4.0;
    drag(
        &mut harness,
        egui::pos2(x_at(0.5, FIT) + 10.0, top),
        egui::pos2(x_at(1.5, FIT) + 10.0, top),
    );
    let micros = point_micros(&harness, 0);
    assert!((micros - 1_500_000).abs() < 60_000, "bar 1 at {micros} µs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_marker_held_at_the_edge_scrolls_the_zoomed_waveform() {
    let (mut harness, dir) = linked(false);
    // Zoomed in about five seconds to the view: bar 5 (8.5 s) is out of sight. The zoom
    // goes around the playhead on bar 1, which stays where it was on screen.
    for _ in 0..3 {
        harness.get_by_label("Zoom the waveform in").click();
        harness.run_steps(2);
    }
    let y = wave_y(&harness);
    let from = egui::pos2(x_at(0.5, FIT), y);
    let edge = egui::pos2(1085.0, y);
    harness.event(egui::Event::PointerMoved(from));
    harness.step();
    harness.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    harness.step();
    for step in 1..=10 {
        harness.event(egui::Event::PointerMoved(
            from + (edge - from) * (step as f32 / 10.0),
        ));
        harness.step();
    }
    // Held there: the view scrolls and the marker goes on, up to its neighbour.
    for _ in 0..120 {
        harness.event(egui::Event::PointerMoved(edge));
        harness.step();
    }
    harness.event(egui::Event::PointerButton {
        pos: edge,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.event(egui::Event::PointerGone);
    harness.run_steps(4);
    let micros = point_micros(&harness, 0);
    assert!(micros > 7_000_000, "bar 1 at {micros} µs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_pinch_on_a_take_that_fits_wider_than_the_closest_zoom_does_not_panic() {
    let (mut harness, dir) = linked(false);
    // A take of a fifth of a second: with the 2 s before it the strip shows about 490 points
    // a second, more than the closest zoom (400).
    let short = dir.join("short.wav");
    mono_wav(&short, 22_050, &vec![1000_i16; 22_050 / 5]);
    let state = serde_json::json!({
        "source": {"kind": "local", "path": short.to_string_lossy(), "name": "short.wav"},
        "points": [{"measure": 0, "media_micros": 0}],
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    settle(&mut harness);
    let wave = harness.get_by_label("Sync waveform").rect().center();
    for zoom in [1.5, 0.5, 2.0] {
        harness.event(egui::Event::PointerMoved(wave));
        harness.event(egui::Event::Zoom(zoom));
        harness.run_steps(2);
    }
    // Still drawn, nothing panicked.
    harness.get_by_label("Sync waveform");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn zooming_in_goes_to_the_playhead() {
    let (mut harness, dir) = linked(false);
    // The cursor on bar 5, pinned at 8.5 s of the take: the playhead is there.
    {
        let tab = harness.state_mut().document_mut().unwrap();
        let mut cursor = tab.editor().cursor();
        cursor.measure = MeasureIndex::new(4);
        cursor.beat = BeatIndex::new(0);
        tab.editor_mut().set_cursor(cursor);
    }
    harness.run_steps(2);
    let fitted = x_at(8.5, FIT);
    let scale = FIT * 1.6_f32.powi(3);
    for _ in 0..3 {
        harness.get_by_label("Zoom the waveform in").click();
        // The very next frame shows the zoom around the playhead: no scrolling after it.
        harness.step();
        harness.step();
    }
    harness.run();
    // Bar 5's marker stayed where it was on screen (at the fitting zoom it was far past
    // the right edge of the zoomed view's start): dragging it from there moves it.
    let y = wave_y(&harness);
    drag(
        &mut harness,
        egui::pos2(fitted + 1.0, y),
        egui::pos2(fitted + 0.5 * scale, y),
    );
    let micros = point_micros(&harness, 4);
    assert!((micros - 9_000_000).abs() < 60_000, "bar 5 at {micros} µs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_the_waveform_while_playing_is_where_stop_goes_back_to() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let (mut harness, dir) = linked(false);
    let soundfont = dir.join("sine.sf2");
    std::fs::write(&soundfont, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    harness.state_mut().playback_mut().use_soundfont(soundfont);
    harness.state_mut().set_return_on_stop(true);
    let measure = |app: &GuitarScoreApp| app.document().unwrap().editor().cursor().measure.get();
    harness.state_mut().play_pause();
    let started = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Playing {
        if started.elapsed() > Duration::from_secs(10)
            || harness.state().playback().error().is_some()
        {
            eprintln!("skipped: no usable audio device");
            let _ = std::fs::remove_dir_all(dir);
            return;
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    // Bar 1 is at 0.5 s and bar 5 at 8.5 s of the take: 6.6 s is in bar 4.
    let at = egui::pos2(x_at(6.6, FIT), wave_y(&harness));
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.event(egui::Event::PointerGone);
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(30));
        harness.step();
    }
    harness.get_by_label("Stop").click();
    harness.step();
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(20));
        harness.step();
        assert_eq!(measure(harness.state()), 3, "Stop goes back to bar 4");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_click_on_the_stopped_waveform_plays_from_exactly_there() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let (mut harness, dir) = linked(false);
    let soundfont = dir.join("sine.sf2");
    std::fs::write(&soundfont, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    harness.state_mut().playback_mut().use_soundfont(soundfont);
    // 6.83 s of the take: in bar 4 (6.5 s to 8.5 s), between its beats.
    let spot = 6.83_f32;
    let at = egui::pos2(x_at(spot, FIT), wave_y(&harness));
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.event(egui::Event::PointerGone);
    harness.step();
    let cursor = harness.state().document().unwrap().editor().cursor();
    assert_eq!(
        cursor.measure.get(),
        3,
        "the cursor goes to the nearest beat"
    );
    harness.state_mut().play_pause();
    let started = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Playing {
        if started.elapsed() > Duration::from_secs(10)
            || harness.state().playback().error().is_some()
        {
            eprintln!("skipped: no usable audio device");
            let _ = std::fs::remove_dir_all(dir);
            return;
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    let playback = harness.state().playback();
    let sequence = playback.sequence().unwrap();
    // The synchronized sequence's clock is the take's (no bar before it here).
    let seconds = sequence.tempo.micros_at(playback.display_position()) as f32 / 1e6;
    let since = started.elapsed().as_secs_f32();
    assert!(
        seconds >= spot - 0.03 && seconds <= spot + since + 0.1,
        "playing from {seconds} s, clicked {spot} s"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Presses and releases `key` with `modifiers`.
fn press(
    harness: &mut Harness<'static, GuitarScoreApp>,
    key: egui::Key,
    modifiers: egui::Modifiers,
) {
    for pressed in [true, false] {
        harness.event(egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        });
        harness.step();
    }
    harness.run_steps(3);
}

/// Clicks (twice: a double-click) at `at`.
fn click(harness: &mut Harness<'static, GuitarScoreApp>, at: egui::Pos2, times: usize) {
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
    harness.event(egui::Event::PointerGone);
    harness.run_steps(3);
}

/// The sync points' bars (zero-based).
fn pinned_bars(harness: &Harness<'static, GuitarScoreApp>) -> Vec<u64> {
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let parsed: serde_json::Value = serde_json::from_str(&media).unwrap();
    parsed["points"]
        .as_array()
        .map(|points| {
            points
                .iter()
                .map(|point| point["measure"].as_u64().unwrap())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn markers_are_chosen_moved_and_pinned_with_the_keyboard() {
    // Short frames: a double-click must land within egui's 0.3 s window.
    let (mut harness, dir) = linked_with(false, Some(1.0 / 120.0));
    let y = wave_y(&harness);
    let cursor = |harness: &Harness<'static, GuitarScoreApp>| {
        harness.state().document().unwrap().editor().cursor()
    };
    // A click on bar 1's sync point chooses it; Alt + → twice moves it 20 ms later.
    click(&mut harness, egui::pos2(x_at(0.5, FIT), y), 1);
    let before = cursor(&harness);
    press(&mut harness, egui::Key::ArrowRight, egui::Modifiers::ALT);
    press(&mut harness, egui::Key::ArrowRight, egui::Modifiers::ALT);
    assert_eq!(point_micros(&harness, 0), 520_000);
    // With Shift 100 ms.
    press(
        &mut harness,
        egui::Key::ArrowLeft,
        egui::Modifiers::ALT | egui::Modifiers::SHIFT,
    );
    assert_eq!(point_micros(&harness, 0), 420_000);
    // One undo step for the moves of one marker.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::Undo)
        .unwrap();
    harness.run_steps(3);
    assert_eq!(point_micros(&harness, 0), 500_000);

    // → chooses bar 2 (the arrows are the strip's, the score's cursor stays); Enter pins it
    // where it plays (2.5 s), Enter again unpins it.
    press(&mut harness, egui::Key::ArrowRight, egui::Modifiers::NONE);
    assert_eq!(cursor(&harness), before);
    press(&mut harness, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(pinned_bars(&harness), vec![0, 1, 4]);
    assert!((point_micros(&harness, 1) - 2_500_000).abs() < 2_000);
    press(&mut harness, egui::Key::Enter, egui::Modifiers::NONE);
    assert_eq!(pinned_bars(&harness), vec![0, 4]);
    // A double-click on bar 3's marker (4.5 s) pins it, another unpins it.
    let bar3 = egui::pos2(x_at(4.5, FIT), y);
    click(&mut harness, bar3, 2);
    assert_eq!(pinned_bars(&harness), vec![0, 2, 4]);
    // Half a second later (sooner it would be a triple-click).
    harness.run_steps(60);
    click(&mut harness, bar3, 2);
    assert_eq!(pinned_bars(&harness), vec![0, 4]);

    // Shift + → goes to the next sync point (bar 5, from bar 3); Delete unpins it.
    press(&mut harness, egui::Key::ArrowRight, egui::Modifiers::SHIFT);
    press(&mut harness, egui::Key::Delete, egui::Modifiers::NONE);
    assert_eq!(pinned_bars(&harness), vec![0]);

    // Escape gives the keys back to the score.
    press(&mut harness, egui::Key::Escape, egui::Modifiers::NONE);
    let before = cursor(&harness);
    press(&mut harness, egui::Key::ArrowRight, egui::Modifiers::NONE);
    assert_ne!(cursor(&harness), before);
    let _ = std::fs::remove_dir_all(dir);
}

/// A GP8 sync point on `bar` at `seconds` into the backing track.
fn gp8_point(bar: i32, seconds: f64) -> gscore_model::EmbeddedSyncPoint {
    gscore_model::EmbeddedSyncPoint {
        bar,
        position: 0.0,
        bar_index: bar,
        bar_occurrence: 0,
        modified_tempo: None,
        original_tempo: None,
        frame_offset: Some((seconds * 44_100.0).round() as i64),
    }
}

/// The song's GP8 sync points as (bar, seconds).
fn gp8_times(song: &gscore_model::Song) -> Vec<(i32, f64)> {
    song.embedded_sync_points()
        .map(|point| {
            (
                point.bar_index,
                point.frame_offset.unwrap() as f64 / 44_100.0,
            )
        })
        .collect()
}

#[test]
fn a_gp8_backing_track_plays_along_and_its_edited_sync_is_saved_for_guitar_pro() {
    // A GP8 file: note_lengths.gp with the take embedded, bar 1 at 0.5 s and bar 5 at 8.5 s.
    let dir = std::env::temp_dir().join(format!("gscore-gp8-sync-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("take.wav");
    beats_wav(&wav);
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let song = gscore_session::open(&source).unwrap().song;
    let song = gscore_model::testing::with_backing_track(
        &song,
        std::fs::read(&wav).unwrap(),
        "Content/Assets/take.wav",
        true,
        0,
        &[gp8_point(0, 0.5), gp8_point(4, 8.5)],
    );
    let path = dir.join("song.gp");
    gscore_session::save(
        &song,
        &path,
        gscore_session::SaveOptions {
            format: gscore_session::FileFormat::Gp,
            allow_losses: true,
        },
    )
    .unwrap();

    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 720.0))
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(path.clone())));
    show_strip(&mut harness);
    let settle = |harness: &mut Harness<'static, GuitarScoreApp>| {
        let started = Instant::now();
        harness.run_steps(4);
        while harness.state().is_busy() {
            assert!(started.elapsed() < Duration::from_secs(30), "timed out");
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run_steps(4);
    };
    settle(&mut harness);
    // Opened linked to its own backing track with its points, nothing to save.
    assert!(
        harness
            .query_by_label_contains("the file's backing track")
            .is_some()
    );
    assert!(!harness.state().document().unwrap().is_dirty());
    assert_eq!(point_micros(&harness, 0), 500_000);
    assert_eq!(point_micros(&harness, 4), 8_500_000);
    // The track is decoded from the file: no "Find the File…".
    assert!(harness.query_by_label("Find the File…").is_none());

    // Bar 5 moved to 8.6 s here, then saved.
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let moved = media.replace("8500000", "8600000");
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia { state: Some(moved) })
        .unwrap();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    harness.step();
    settle(&mut harness);
    assert!(!harness.state().document().unwrap().is_dirty());

    // Guitar Pro 8 reads the moved point from its own sync points, the audio still there.
    let saved = gscore_session::open(&path).unwrap().song;
    assert!(saved.embedded_audio().is_some());
    let times = gp8_times(&saved);
    assert_eq!(times.len(), 2, "{times:?}");
    assert_eq!(times[0].0, 0);
    assert!((times[0].1 - 0.5).abs() < 1e-4, "{times:?}");
    assert_eq!(times[1].0, 4);
    assert!((times[1].1 - 8.6).abs() < 1e-4, "{times:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_linked_recording_is_saved_as_a_link_only_and_shown_missing_in_the_strip() {
    let dir = std::env::temp_dir().join(format!("gscore-embed-take-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("take.wav");
    beats_wav(&wav);
    let path = dir.join("song.gp");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp"),
        &path,
    )
    .unwrap();
    let settle = |harness: &mut Harness<'static, GuitarScoreApp>| {
        let started = Instant::now();
        harness.run_steps(4);
        while harness.state().is_busy() {
            assert!(started.elapsed() < Duration::from_secs(30), "timed out");
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run_steps(4);
    };
    let open = |path: &PathBuf| {
        let path = path.clone();
        Harness::builder()
            .with_size(egui::vec2(1100.0, 720.0))
            .build_eframe(move |cc| GuitarScoreApp::new(&cc.egui_ctx, Some(path)))
    };
    let mut harness = open(&path);
    show_strip(&mut harness);
    settle(&mut harness);
    // The take linked, bar 1 at 0.5 s and bar 5 at 8.5 s, then saved.
    let state = serde_json::json!({
        "source": {"kind": "local", "path": wav.to_string_lossy(), "name": "take.wav"},
        "points": [
            {"measure": 0, "media_micros": 500_000},
            {"measure": 4, "media_micros": 8_500_000},
        ],
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    settle(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    harness.step();
    settle(&mut harness);
    assert!(!harness.state().document().unwrap().is_dirty());
    drop(harness);

    // The file holds the link only (in the state block, read below): no audio goes into a
    // saved song.
    let saved = gscore_session::open(&path).unwrap().song;
    assert!(
        saved.embedded_audio().is_none(),
        "the take is not in the file"
    );

    // Without the take on disk (another computer): no notification, the strip says so and
    // offers to find the file; the sync points stay.
    std::fs::remove_file(&wav).unwrap();
    let mut harness = open(&path);
    show_strip(&mut harness);
    settle(&mut harness);
    settle(&mut harness);
    assert!(
        !harness.state().messages_open(),
        "a missing recording must not open the notification list as an error"
    );
    assert!(
        harness.state().notice().is_none(),
        "a missing recording is not announced: {:?}",
        harness.state().notice()
    );
    // Named in the strip, which says the file is missing.
    assert!(harness.query_all_by_label_contains("take.wav").count() >= 1);
    assert!(
        harness.query_by_label_contains("File not found").is_some(),
        "the strip names the missing file"
    );
    assert!(harness.query_by_label("Find the File…").is_some());
    assert_eq!(point_micros(&harness, 4), 8_500_000);
    assert_eq!(audio_button_says(&mut harness), "linked, but not loaded");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_marker_drags_in_a_tall_strip_with_the_owner_layout() {
    // The owner's strip is 164 points tall in a 1280x800 window. The existing drag tests
    // use the 1100x720 default and a 104-point strip; this one keeps the taller geometry
    // so a layout-dependent hit test cannot hide.
    let dir = std::env::temp_dir().join(format!("gscore-tall-strip-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("take.wav");
    beats_wav(&wav);
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let settings = gscore_app::Settings {
        show_sync_strip: true,
        sync_strip_height_chosen: Some(163.742_19),
        ..gscore_app::Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .build_eframe(move |cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                Some(file),
                gscore_edit::Keymap::default(),
                None,
                settings,
                None,
            )
        });
    settle(&mut harness);
    let state = serde_json::json!({
        "source": {"kind": "local", "path": wav.to_string_lossy(), "name": "take.wav"},
        "points": [
            {"measure": 0, "media_micros": 500_000},
            {"measure": 4, "media_micros": 8_500_000},
        ],
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    settle(&mut harness);
    let rect = harness
        .state()
        .sync_strip_rect()
        .expect("the strip is drawn");
    let x = rect.left() + 2.5 * (rect.width() / 22.0) + 7.0;
    let y = rect.top() + 40.0;
    let before = point_micros(&harness, 0);
    drag(&mut harness, egui::pos2(x, y), egui::pos2(x + 60.0, y));
    let after = point_micros(&harness, 0);
    assert!(after > before + 500_000, "{before} -> {after}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_strip_border_drags_its_height_with_audio_linked() {
    // The border works with the audio strip as well as the empty one, and the height it
    // sets is kept when the drag is released (not reset to the old one).
    let (mut harness, dir) = linked(false);
    let before = harness
        .state()
        .settings()
        .sync_strip_height_chosen
        .unwrap_or(104.0);
    let border = harness.get_by_label("Resize the sync strip").rect();
    let from = border.center();
    let to = from + egui::vec2(0.0, -50.0);
    harness.hover_at(from);
    harness.run();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(from + (to - from) * 0.5);
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    let after = harness
        .state()
        .settings()
        .sync_strip_height_chosen
        .expect("the border drag set the strip's height");
    assert!(after > before + 20.0, "{before} -> {after}");
    // Several frames after the release: the panel keeps the new height.
    harness.run();
    harness.run();
    let later = harness
        .state()
        .settings()
        .sync_strip_height_chosen
        .expect("the height is still stored");
    assert!(
        (later - after).abs() < 1.0,
        "the height reset after the drag: {after} -> {later}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A video player for tests: it reports a position and playing state the test sets, and
/// records every seek/play/pause the app asks for.
#[derive(Debug, Clone)]
struct FakeVideo {
    state: Arc<Mutex<FakeState>>,
}

#[derive(Debug)]
struct FakeState {
    status: VideoStatus,
    calls: Vec<String>,
    /// The picture rect the app last asked the player to show.
    picture: Option<egui::Rect>,
    /// Whether the last call was `show` (true) or `hide` (false).
    shown: bool,
    /// How often the app took the video away entirely.
    removed: usize,
}

impl FakeVideo {
    fn new(micros: i64) -> Self {
        Self {
            state: Arc::new(Mutex::new(FakeState {
                status: VideoStatus {
                    ready: true,
                    state: "paused".to_owned(),
                    micros,
                    ..VideoStatus::default()
                },
                calls: Vec::new(),
                picture: None,
                shown: false,
                removed: 0,
            })),
        }
    }
}

impl VideoPlayer for FakeVideo {
    fn available(&self) -> bool {
        true
    }

    fn show(&mut self, _id: &str, rect: egui::Rect, _zoom: f32) {
        let mut state = self.state.lock().unwrap();
        state.picture = Some(rect);
        state.shown = true;
    }

    fn hide(&mut self) {
        self.state.lock().unwrap().shown = false;
    }

    fn remove(&mut self) {
        let mut state = self.state.lock().unwrap();
        state.removed += 1;
        state.shown = false;
        state.picture = None;
    }

    fn seek(&mut self, micros: i64) {
        let mut state = self.state.lock().unwrap();
        state.status.micros = micros;
        state.calls.push(format!("seek:{micros}"));
    }

    fn call(&mut self, name: &str, args: &[f64]) {
        let mut state = self.state.lock().unwrap();
        state.calls.push(format!("{name}:{args:?}"));
        match name {
            "play" => state.status.state = "playing".to_owned(),
            "pause" => state.status.state = "paused".to_owned(),
            _ => {}
        }
    }

    fn status(&mut self) -> VideoStatus {
        self.state.lock().unwrap().status.clone()
    }
}

/// Adds a video link to the song in `harness` (which must already link a recording).
fn link_video(harness: &mut Harness<'static, GuitarScoreApp>) {
    let current = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let mut state: serde_json::Value = serde_json::from_str(&current).unwrap();
    if let Some(object) = state.as_object_mut() {
        object.remove("recording");
        object.remove("hear");
        object.remove("video");
        object.remove("mute");
    }
    state["videos"] = serde_json::json!([{"video": "dQw4w9WgXcQ", "offset_micros": 0}]);
    // Linking a video hears only it: the recording's row is muted, the video is soloed.
    state["mute"] = serde_json::json!(true);
    state["video_level"] = serde_json::json!({"muted": false, "soloed": true});
    state["song_muted"] = serde_json::json!(false);
    state["rows"] = serde_json::json!(true);
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run();
    harness.run();
}

#[test]
fn the_video_dock_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let (mut harness, dir) = linked(true);
    // A stable recording path: the unique test directory has the process id in it, which
    // would change the strip's path label in every run.
    let stable = std::env::temp_dir().join("gscore-video-dock-snapshot");
    std::fs::create_dir_all(&stable).unwrap();
    let wav = stable.join("take.wav");
    std::fs::copy(dir.join("take.wav"), &wav).unwrap();
    let current = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let mut state: serde_json::Value = serde_json::from_str(&current).unwrap();
    state["source"] = serde_json::json!({
        "kind": "local",
        "path": wav.to_string_lossy(),
        "name": "take.wav",
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    harness.run_steps(4);
    // As in the strip snapshot: the test host has no audio output, so the recording's
    // notification would otherwise age between runs.
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    harness.snapshot("video_dock");
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(stable);
}

#[test]
fn the_video_docks_beside_the_grid_and_can_be_hidden() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);

    // One set of controls, in the grid panel's right side (bottom right of the window),
    // not a floating Video window with its own copy.
    let at = harness.get_by_label("Sync Video Here").rect().center();
    assert!(
        at.x > 550.0 && at.y > 360.0,
        "the video did not dock at the grid's right: {at:?}"
    );
    assert_eq!(
        harness.query_all_by_label("Sync Video Here").count(),
        1,
        "the video controls are drawn twice"
    );

    harness.get_by_label("Video").click();
    harness.run();
    harness.run();
    assert!(
        harness.query_by_label("Sync Video Here").is_none(),
        "the strip's eye did not hide the dock"
    );
    harness.get_by_label("Video").click();
    harness.run();
    harness.run();
    assert!(
        harness.query_by_label("Sync Video Here").is_some(),
        "the strip's eye did not bring the dock back"
    );

    // Undock: the floating window offers Dock; docking returns it to the grid.
    harness.get_by_label("Float the video").click();
    harness.run();
    harness.run();
    assert!(
        harness.query_by_label("Dock the video").is_some(),
        "the video did not float"
    );
    harness.get_by_label("Dock the video").click();
    harness.run();
    harness.run();
    assert!(
        harness.query_by_label("Float the video").is_some(),
        "the video did not dock again"
    );

    // The split drags the pane wider: its left edge, and the picture in it, move left.
    let before = harness
        .state()
        .video_picture()
        .expect("the docked picture")
        .center()
        .x;
    let split = harness.get_by_label("Video pane width").rect().center();
    let to = split - egui::vec2(40.0, 0.0);
    harness.hover_at(split);
    harness.run();
    harness.drag_at(split);
    harness.step();
    harness.hover_at(split + (to - split) * 0.5);
    harness.step();
    harness.hover_at(to);
    harness.step();
    harness.drop_at(to);
    harness.run();
    let after = harness
        .state()
        .video_picture()
        .expect("the docked picture")
        .center()
        .x;
    assert!(
        after < before - 10.0,
        "the splitter did not widen the pane: {before} -> {after}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Shrinking the floating Video window gives the picture less room: it stays above the
/// control row and inside the window, never over the icons or the border.
#[test]
fn the_floating_video_window_keeps_its_controls_inside_when_shrunk() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let fake_state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    harness.get_by_label("Float the video").click();
    harness.run_steps(3);

    // Move it away from the screen's edge, so the corner can be dragged inward.
    let window = harness
        .get_by_role_and_label(egui::accesskit::Role::Window, "Video")
        .rect();
    drag(
        &mut harness,
        egui::pos2(window.center().x, window.top() + 12.0),
        egui::pos2(400.0, 200.0),
    );
    harness.run_steps(3);

    // The floated window opens at its smallest height: pull its corner out first, so
    // there is room to shrink.
    let opened = harness
        .get_by_role_and_label(egui::accesskit::Role::Window, "Video")
        .rect();
    let grip = egui::pos2(opened.right() - 5.0, opened.bottom() - 5.0);
    drag(&mut harness, grip, grip + egui::vec2(60.0, 120.0));
    harness.run_steps(3);

    let before = harness
        .get_by_role_and_label(egui::accesskit::Role::Window, "Video")
        .rect();
    let before_picture = fake_state
        .lock()
        .unwrap()
        .picture
        .expect("the picture is shown");
    let controls = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Dock the video")
        .rect();
    assert!(
        before_picture.bottom() <= controls.top() + 0.5,
        "the picture already covers the controls: {before_picture:?} vs {controls:?}"
    );

    // The bottom-right corner handle. The window cannot get narrower than its control
    // row, but it can shrink in height, which is where the picture overgrew.
    let corner = egui::pos2(before.right() - 5.0, before.bottom() - 5.0);
    drag(&mut harness, corner, corner - egui::vec2(120.0, 160.0));
    harness.run_steps(3);

    let after = harness
        .get_by_role_and_label(egui::accesskit::Role::Window, "Video")
        .rect();
    let after_picture = fake_state
        .lock()
        .unwrap()
        .picture
        .expect("the picture is still shown");
    let controls = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Dock the video")
        .rect();
    assert!(
        after.height() < before.height() - 10.0,
        "the window did not shrink: {before:?} -> {after:?}"
    );
    assert!(
        after_picture.height() < before_picture.height(),
        "the picture did not give way: {before_picture:?} -> {after_picture:?}"
    );
    assert!(
        after_picture.bottom() <= controls.top() + 0.5,
        "the picture covers the controls: {after_picture:?} vs {controls:?}"
    );
    assert!(
        after_picture.top() >= after.top() - 0.5
            && after_picture.bottom() <= after.bottom() + 0.5
            && after_picture.left() >= after.left() - 0.5
            && after_picture.right() <= after.right() + 0.5,
        "the picture spills past the window: {after_picture:?} vs {after:?}"
    );
    assert!(
        controls.bottom() <= after.bottom() + 0.5,
        "the controls spill past the window: {controls:?} vs {after:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// egui draws tooltips in the GL area, under the native video view. A tooltip that opens
/// over the picture must not be hidden by the video, so the view steps aside until it closes.
#[test]
fn a_tooltip_over_the_picture_steps_the_native_view_aside() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let fake_state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    if let Some(close) = harness.query_by_label("Close Notifications") {
        close.click();
        harness.run();
    }
    harness.get_by_label("Float the video").click();
    harness.run_steps(3);
    assert!(fake_state.lock().unwrap().shown, "the picture is not shown");

    // The window floats at the bottom: the control row's tooltip does not fit below the
    // screen and opens over the picture.
    let dock = harness
        .get_by_role_and_label(egui::accesskit::Role::Button, "Dock the video")
        .rect()
        .center();
    harness.hover_at(dock);
    harness.run_steps(40);
    assert!(
        !fake_state.lock().unwrap().shown,
        "the native view still covers the tooltip"
    );

    // Moving away closes the tooltip and the video comes back.
    harness.hover_at(egui::pos2(200.0, 200.0));
    harness.run_steps(5);
    assert!(
        fake_state.lock().unwrap().shown,
        "the video did not come back after the tooltip closed"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_video_searched_while_the_score_is_stopped_is_left_alone() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let fake_state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    fake_state.lock().unwrap().calls.clear();

    // The score is stopped; a video the user started is left alone (not paused).
    fake_state.lock().unwrap().status.state = "playing".to_owned();
    harness.run();
    harness.run();
    let calls = fake_state.lock().unwrap().calls.clone();
    assert!(
        !calls.iter().any(|call| call.starts_with("pause")),
        "the stopped score paused the video: {calls:?}"
    );

    // The score is stopped, so the video is the user's: the frame buttons move it and the
    // score stays still.
    fake_state.lock().unwrap().calls.clear();
    harness.get_by_label("Next frame").click();
    harness.run();
    let calls = fake_state.lock().unwrap().calls.clone();
    let seek = calls
        .iter()
        .find_map(|call| call.strip_prefix("seek:"))
        .and_then(|micros| micros.parse::<i64>().ok())
        .expect("the next-frame button sought the video");
    assert!(
        (seek - (5_000_000 + 1_000_000 / 30)).abs() <= 2_000,
        "next frame from 5 s: {seek}"
    );
    assert!(
        !calls.iter().any(|call| call.starts_with("pause")),
        "searching paused the video: {calls:?}"
    );
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Stopped,
        "the video window's controls started the score"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// A song with a linked video, played and then paused (`Paused` still shows Play, so it
/// reads as "the score is stopped"). The fake video's calls are cleared. `None` (with the
/// files removed) where playback cannot start: the test skips itself there.
fn paused_with_video() -> Option<(
    Harness<'static, GuitarScoreApp>,
    PathBuf,
    Arc<Mutex<FakeState>>,
)> {
    let (mut harness, dir) = linked(false);
    let soundfont = dir.join("sine.sf2");
    std::fs::write(&soundfont, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    harness.state_mut().playback_mut().use_soundfont(soundfont);
    // The paused-search path needs Space to pause: with Return on Stop off it pauses in
    // place; with it on Space would stop and reset, as it does on main.
    harness.state_mut().set_return_on_stop(false);
    let fake = FakeVideo::new(5_000_000);
    let fake_state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    // The fixture raises an alert, which opens the notifications list over the Video
    // window: close it so its controls can be clicked.
    if let Some(close) = harness.query_by_label("Close Notifications") {
        close.click();
        harness.run();
    }
    harness.state_mut().play_pause();
    let started = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Playing {
        if started.elapsed() > Duration::from_secs(10)
            || harness.state().playback().error().is_some()
        {
            eprintln!("skipped: no usable audio device");
            let _ = std::fs::remove_dir_all(&dir);
            return None;
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    harness.state_mut().play_pause();
    let paused = Instant::now();
    while harness.state().playback().state() != gscore_play::PlayState::Paused {
        assert!(
            paused.elapsed() < Duration::from_secs(10),
            "the score did not pause"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    harness.run();
    fake_state.lock().unwrap().calls.clear();
    Some((harness, dir, fake_state))
}

#[test]
fn a_video_started_while_the_score_is_paused_searches_instead_of_stopping() {
    let Some((mut harness, dir, fake_state)) = paused_with_video() else {
        return;
    };

    // The user starts the video in YouTube's own player (the fake reports playing).
    fake_state.lock().unwrap().status.state = "playing".to_owned();
    for _ in 0..3 {
        harness.step();
    }
    let calls = fake_state.lock().unwrap().calls.clone();
    assert!(
        !calls.iter().any(|call| call.starts_with("pause")),
        "the paused score stopped the video: {calls:?}"
    );
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Paused,
        "starting the video moved or started the score"
    );
    // It is in search mode: the frame buttons move it and the score stays paused.
    fake_state.lock().unwrap().calls.clear();
    harness.get_by_label("Next frame").click();
    harness.run();
    let calls = fake_state.lock().unwrap().calls.clone();
    assert!(
        calls.iter().any(|call| call.starts_with("seek:")),
        "the frame button did not search the video: {calls:?}"
    );
    assert!(
        !calls.iter().any(|call| call.starts_with("pause")),
        "searching paused the video: {calls:?}"
    );
    // Pinning the frame sets the offset and leaves the playing video exactly there: the
    // paused score neither pauses it nor seeks it back to the old offset's place.
    fake_state.lock().unwrap().calls.clear();
    harness.get_by_label("Sync Video Here").click();
    harness.run();
    let calls = fake_state.lock().unwrap().calls.clone();
    assert!(
        !calls
            .iter()
            .any(|call| call.starts_with("seek:") || call.starts_with("pause")),
        "pinning moved the searched video: {calls:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_video_windows_play_starts_the_video_and_not_the_paused_score() {
    let Some((mut harness, dir, fake_state)) = paused_with_video() else {
        return;
    };
    // The toolbar's Play sits on the left; the Video window's is the rightmost one.
    let at = {
        let play = harness
            .query_all_by_label("Play")
            .max_by(|a, b| a.rect().center().x.total_cmp(&b.rect().center().x))
            .expect("a Play button");
        play.rect().center()
    };
    harness.event(egui::Event::PointerMoved(at));
    harness.step();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.step();
    }
    harness.run();
    let calls = fake_state.lock().unwrap().calls.clone();
    assert!(
        calls.iter().any(|call| call == "play:[]"),
        "the window's Play did not start the video: {calls:?}"
    );
    assert!(
        !calls.iter().any(|call| call.starts_with("pause")),
        "the window's Play paused the video: {calls:?}"
    );
    assert_eq!(
        harness.state().playback().state(),
        gscore_play::PlayState::Paused,
        "the window's Play started or moved the score"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn syncing_the_video_from_a_bar_uses_the_score_place() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let fake_state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);

    // Bar 5, stopped: the video's 5 s frame is the one to pin there. The linked fixture
    // pins bar 5 at 8.5 s in the recording, so the offset is 5 s - 8.5 s.
    let current = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let current: serde_json::Value = serde_json::from_str(&current).unwrap();
    let bar_five = current["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|point| point["measure"].as_u64() == Some(4))
        .expect("bar 5 is pinned in the fixture");
    let recording = bar_five["media_micros"].as_i64().unwrap();
    let expected = 5_000_000 - recording;
    {
        let tab = harness.state_mut().document_mut().unwrap();
        let mut cursor = tab.editor().cursor();
        cursor.measure = MeasureIndex::new(4);
        cursor.beat = BeatIndex::new(0);
        tab.editor_mut().set_cursor(cursor);
    }
    fake_state.lock().unwrap().calls.clear();

    harness.get_by_label("Sync Video Here").click();
    harness.run();
    harness.run();

    let json = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap();
    let state: serde_json::Value = serde_json::from_str(json).unwrap();
    let offset = state["videos"][0]["offset_micros"].as_i64().unwrap();
    assert_eq!(offset, expected, "the video offset");
    // Pinning sets the offset and leaves the video exactly where the user put it: the
    // score may not pause it or seek it back to the old offset's place.
    let calls = fake_state.lock().unwrap().calls.clone();
    assert!(
        !calls.iter().any(|call| call.starts_with("pause")),
        "pinning paused the searched video: {calls:?}"
    );
    let seeks: Vec<i64> = calls
        .iter()
        .filter_map(|call| call.strip_prefix("seek:"))
        .filter_map(|micros| micros.parse().ok())
        .collect();
    assert!(
        seeks
            .iter()
            .all(|micros| (*micros - 5_000_000).abs() <= 100_000),
        "the pinned frame moved: {seeks:?}"
    );

    let _ = std::fs::remove_dir_all(dir);
}

/// In Sync mode the transport's bar and start/end buttons move the audio cursor and leave
/// the score cursor where it is.
#[test]
fn in_sync_mode_the_transport_moves_the_audio_not_the_score() {
    let (mut harness, dir) = linked(false);
    let cursor = harness.state().document().unwrap().editor().cursor();
    harness.get_by_label("Coupled").click();
    harness.run();
    assert!(
        harness.query_by_label_contains("Audio cursor").is_some(),
        "the strip shows the audio cursor in Sync mode"
    );

    let audio_at = |harness: &Harness<'_, GuitarScoreApp>, time: &str| {
        harness
            .query_by_label_contains(&format!("Audio cursor {time} of"))
            .is_some()
    };
    harness.state_mut().go_to_start();
    harness.run();
    assert!(
        audio_at(&harness, "00:00"),
        "Top of score seeks the audio to its start"
    );

    // The recording is 20 s; bar 1 is pinned at 0.5 s and bar 5 at 8.5 s, so the second
    // bar starts two seconds in.
    harness.state_mut().next_bar();
    harness.state_mut().next_bar();
    harness.run();
    assert!(
        audio_at(&harness, "00:02"),
        "Next bar moves the audio one bar on"
    );

    harness.state_mut().previous_bar();
    harness.run();
    assert!(
        audio_at(&harness, "00:00"),
        "Previous bar moves the audio a bar back"
    );

    harness.state_mut().go_to_end();
    harness.run();
    assert!(
        audio_at(&harness, "00:20"),
        "End of the score seeks the audio to its end"
    );

    assert_eq!(
        harness.state().document().unwrap().editor().cursor(),
        cursor,
        "the score cursor stays where the user left it"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Floating the video must not make its window creep taller frame after frame: the
/// bottom-up control row once hung below the window's content, and the window grew to hold
/// it, over and over.
#[test]
fn the_floating_video_window_does_not_grow_after_it_opens() {
    let (mut harness, dir) = linked(false);
    harness
        .state_mut()
        .set_video_player(Some(Box::new(FakeVideo::new(5_000_000))));
    link_video(&mut harness);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    harness.get_by_label("Float the video").click();
    harness.run_steps(4);
    let window = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .get_by_role_and_label(egui::accesskit::Role::Window, "Video")
            .rect()
    };
    let settled = window(&harness);
    harness.run_steps(40);
    let later = window(&harness);
    assert!(
        (later.height() - settled.height()).abs() < 0.5
            && (later.top() - settled.top()).abs() < 0.5,
        "the floating window kept resizing: {settled:?} -> {later:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The native picture is not clipped by egui, so on every frame it is shown it must lie
/// inside the app and inside the floating window or the dock's pane, also on the first
/// frames after floating and after docking again.
#[test]
fn the_native_picture_never_leaves_the_window_or_the_app() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let fake_state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1100.0, 720.0));
    let check = |harness: &Harness<'static, GuitarScoreApp>, what: &str, frame: usize| {
        let state = fake_state.lock().unwrap();
        let Some(picture) = state.picture.filter(|_| state.shown) else {
            return;
        };
        assert!(
            screen.expand(0.5).contains_rect(picture),
            "{what}, frame {frame}: the picture is outside the app: {picture:?}"
        );
        if let Some(window) = harness
            .query_by_role_and_label(egui::accesskit::Role::Window, "Video")
            .map(|node| node.rect())
        {
            assert!(
                window.expand(0.5).contains_rect(picture),
                "{what}, frame {frame}: the picture is outside its window: {picture:?} vs {window:?}"
            );
            // The window's title bar stays free: it moves and closes the window.
            assert!(
                picture.top() >= window.top() + TITLE_BAR - 0.5,
                "{what}, frame {frame}: the picture covers the title bar: {picture:?} vs {window:?}"
            );
        }
    };
    harness.get_by_label("Float the video").click();
    for frame in 0..8 {
        harness.step();
        check(&harness, "floating", frame);
    }
    assert!(
        fake_state.lock().unwrap().shown,
        "the picture never came back"
    );
    harness.get_by_label("Dock the video").click();
    for frame in 0..8 {
        harness.step();
        check(&harness, "docking", frame);
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// A diff compares two songs and plays none of their linked media: it opens without the
/// Video window, and with only a sync marker moved it opens on that change, not on a bar
/// whose staves are equal.
#[test]
fn a_diff_of_a_moved_sync_marker_opens_on_it_without_the_video() {
    let dir = std::env::temp_dir().join(format!("gscore-video-diff-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let saved = |name: &str, micros: i64| {
        let state = serde_json::json!({
            "source": {"kind": "local", "path": "take.wav", "name": "take.wav"},
            "rows": true,
            "videos": [{"video": "dQw4w9WgXcQ", "offset_micros": 0}],
            "video_level": {"muted": false, "soloed": true},
            "points": [
                {"measure": 0, "media_micros": 500_000},
                {"measure": 4, "media_micros": micros},
            ],
        });
        let song = gscore_io::import_guitar_pro_from_bytes(&std::fs::read(&source).unwrap())
            .unwrap()
            .song;
        let mut editor = gscore_edit::Editor::new(song);
        editor
            .execute(Command::SetSongMedia {
                state: Some(state.to_string()),
            })
            .unwrap();
        // Saved as the app does.
        let (song, _) = gscore_sound_state::state::for_saving(editor.song().clone());
        let path = dir.join(name);
        let bytes = gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).unwrap();
        std::fs::write(&path, bytes).unwrap();
        path
    };
    let old = saved("old.gp", 8_500_000);
    let new = saved("new.gp", 9_000_000);
    let start = |diff: bool| {
        let (old, new) = (old.clone(), new.clone());
        let fake = FakeVideo::new(0);
        let state = fake.state.clone();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1100.0, 720.0))
            .build_eframe(move |cc| {
                let file = (!diff).then(|| new.clone());
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, file);
                app.set_video_player(Some(Box::new(fake)));
                if diff {
                    app.open_diff(old, new, None, &cc.egui_ctx);
                }
                app
            });
        settle(&mut harness);
        harness.run_steps(6);
        (harness, state)
    };
    // The song itself opens with its video, which is heard.
    let (_song, state) = start(false);
    assert!(state.lock().unwrap().shown, "the song shows its video");

    let (harness, state) = start(true);
    let info = harness.state().diff_info().expect("a diff tab");
    assert_eq!(info.changed_bars, 0);
    assert_eq!(info.chosen, "Media sync markers");
    assert!(
        harness
            .query_by_role_and_label(egui::accesskit::Role::Window, "Video")
            .is_none(),
        "the diff opened the Video window"
    );
    let state = state.lock().unwrap();
    assert!(!state.shown && state.picture.is_none(), "{state:?}");
    let _ = std::fs::remove_dir_all(dir);
}

/// A song that links only a video (the browser has no recordings) keeps the whole strip:
/// its volume and mute stay reachable, and the waveform's place offers to link audio.
#[test]
fn a_song_with_only_a_video_keeps_the_whole_strip() {
    let (mut harness, dir) = linked(false);
    harness
        .state_mut()
        .set_video_player(Some(Box::new(FakeVideo::new(5_000_000))));
    let state = serde_json::json!({
        "video": {"video": "dQw4w9WgXcQ", "offset_micros": 0},
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(4);
    for label in ["Volume", "Video source", "Enable"] {
        assert!(
            harness.query_all_by_label(label).count() > 0,
            "the strip lost its {label} button without a recording"
        );
    }
    assert!(
        harness.query_by_label("No audio linked").is_some(),
        "the waveform's place does not say there is no audio"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_recording_is_transposed_on_its_own_from_the_strip() {
    let _gpu = common::lock_gpu();
    let (mut harness, dir) = linked(true);
    let saved = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let json: serde_json::Value = serde_json::from_str(song.media_state().unwrap()).unwrap();
        assert_eq!(song.transposition(), Some(0), "the score keeps its pitch");
        json["pitch"].clone()
    };
    harness
        .get_by_label("Transpose the audio down a semitone")
        .click();
    harness.run();
    assert_eq!(saved(&harness), serde_json::json!({"semitones": -1}));
    harness.get_by_label("Audio cents").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness.event(egui::Event::Text("+15 ct".to_owned()));
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run();
    assert_eq!(
        saved(&harness),
        serde_json::json!({"semitones": -1, "cents": 15})
    );
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    harness.hover_at(egui::pos2(600.0, 400.0));
    harness.run();
    if let Ok(path) = std::env::var("PITCH_PICTURE") {
        harness.render().unwrap().save(path).unwrap();
    }
    // The fork switches it off and on again, the value kept.
    harness.get_by_label("Transpose the audio").click();
    harness.run();
    assert_eq!(
        saved(&harness),
        serde_json::json!({"semitones": -1, "cents": 15, "off": true})
    );
    let _ = harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .undo();
    harness.run();
    // One step back at a time.
    let _ = harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .undo();
    harness.run();
    assert_eq!(saved(&harness), serde_json::json!({"semitones": -1}));
    let _ = std::fs::remove_dir_all(dir);
}

/// The sync points as they are saved: measure, media time, and whether automatic.
fn points_now(harness: &Harness<'static, GuitarScoreApp>) -> Vec<serde_json::Value> {
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let parsed: serde_json::Value = serde_json::from_str(&media).unwrap();
    parsed["points"].as_array().cloned().unwrap_or_default()
}

/// Replaces the song's sync points with `points` (keeping its recording and video).
fn set_points(harness: &mut Harness<'static, GuitarScoreApp>, points: serde_json::Value) {
    let current = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let mut state: serde_json::Value = serde_json::from_str(&current).unwrap();
    state["points"] = points;
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(3);
}

/// The point on `measure` that is placed by hand (or `None`).
fn hand_point(harness: &Harness<'static, GuitarScoreApp>, measure: u64) -> Option<i64> {
    points_now(harness)
        .iter()
        .find(|point| {
            point["measure"] == measure
                && point.get("auto").and_then(serde_json::Value::as_bool) != Some(true)
        })
        .and_then(|point| point["media_micros"].as_i64())
}

/// The point on `measure` found by the automatic sync (or `None`).
fn auto_point(harness: &Harness<'static, GuitarScoreApp>, measure: u64) -> Option<i64> {
    points_now(harness)
        .iter()
        .find(|point| point["measure"] == measure && point["auto"] == true)
        .and_then(|point| point["media_micros"].as_i64())
}

/// Right-clicks at `pos`.
fn right_click(harness: &mut Harness<'static, GuitarScoreApp>, pos: egui::Pos2) {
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

#[test]
fn a_hand_point_drags_even_when_an_auto_point_shares_its_time() {
    let (mut harness, dir) = linked(false);
    set_points(
        &mut harness,
        serde_json::json!([
            {"measure": 0, "media_micros": 500_000, "auto": true},
            {"measure": 0, "media_micros": 500_000},
        ]),
    );
    let y = wave_y(&harness);
    drag(
        &mut harness,
        egui::pos2(x_at(0.5, FIT) + 1.0, y),
        egui::pos2(x_at(1.5, FIT), y),
    );
    let hand = hand_point(&harness, 0).expect("the hand point");
    assert!(
        (hand - 1_500_000).abs() < 60_000,
        "the hand marker stayed: it is at {hand} µs, the automatic one at {:?}",
        auto_point(&harness, 0)
    );
    assert_eq!(
        auto_point(&harness, 0),
        Some(500_000),
        "the automatic point moved instead of the hand one"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dragging_a_hand_point_pushes_automatic_points_both_ways() {
    let (mut harness, dir) = linked(false);
    let original = serde_json::json!([
        {"measure": 1, "media_micros": 2_000_000, "auto": true},
        {"measure": 2, "media_micros": 3_000_000},
        {"measure": 3, "media_micros": 4_000_000, "auto": true},
    ]);
    set_points(&mut harness, original.clone());
    let y = wave_y(&harness);
    // Right: bar 3's hand marker crosses bar 4's automatic point.
    drag(
        &mut harness,
        egui::pos2(x_at(3.0, FIT), y),
        egui::pos2(x_at(5.0, FIT), y),
    );
    let hand = hand_point(&harness, 2).expect("the hand point");
    assert!((hand - 5_000_000).abs() < 60_000, "bar 3 at {hand} µs");
    assert_eq!(
        auto_point(&harness, 3),
        Some(4_000_000 + (hand - 3_000_000)),
        "pushed later by the same amount"
    );
    assert_eq!(auto_point(&harness, 1), Some(2_000_000), "not crossed");
    // One undo step: the drag (and its push) is one change.
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::Undo)
        .unwrap();
    harness.run_steps(3);
    let back: Vec<i64> = points_now(&harness)
        .iter()
        .map(|point| point["media_micros"].as_i64().unwrap())
        .collect();
    assert_eq!(back, vec![2_000_000, 3_000_000, 4_000_000]);
    // Left: the same marker crosses bar 2's automatic point.
    drag(
        &mut harness,
        egui::pos2(x_at(3.0, FIT), y),
        egui::pos2(x_at(1.0, FIT), y),
    );
    let hand = hand_point(&harness, 2).expect("the hand point");
    assert!((hand - 1_000_000).abs() < 60_000, "bar 3 at {hand} µs");
    assert_eq!(
        auto_point(&harness, 1),
        Some(2_000_000 + (hand - 3_000_000)),
        "pushed earlier by the same amount"
    );
    assert_eq!(auto_point(&harness, 3), Some(4_000_000), "not crossed");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_hand_point_stops_at_another_hand_point() {
    let (mut harness, dir) = linked(false);
    set_points(
        &mut harness,
        serde_json::json!([
            {"measure": 0, "media_micros": 1_000_000},
            {"measure": 4, "media_micros": 5_000_000},
        ]),
    );
    let y = wave_y(&harness);
    drag(
        &mut harness,
        egui::pos2(x_at(1.0, FIT), y),
        egui::pos2(x_at(8.0, FIT), y),
    );
    let moved = hand_point(&harness, 0).expect("the first hand point");
    assert!(
        moved > 4_000_000 && moved <= 5_000_000 - 9_000,
        "the first hand point went to {moved} µs, past the one on bar 5"
    );
    assert_eq!(hand_point(&harness, 4), Some(5_000_000));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_sync_marker_dialogue_defaults_to_the_cursor_bar_and_the_playhead() {
    let (mut harness, dir) = linked(false);
    if let Some(tab) = harness.state_mut().document_mut() {
        let mut cursor = tab.editor().cursor();
        cursor.measure = MeasureIndex::new(1);
        cursor.beat = BeatIndex::new(0);
        tab.editor_mut().set_cursor(cursor);
    }
    harness.run_steps(3);
    harness.get_by_label("Add sync point").click();
    harness.run_steps(3);
    let bar = harness.get_by_label("Bar to pin").accesskit_node().value();
    assert_eq!(bar.as_deref(), Some("2"), "the cursor's bar");
    let time = harness
        .get_by_label("Time in the recording: M:SS.mmm, or seconds")
        .accesskit_node()
        .value();
    assert!(
        time.as_deref().is_some_and(|time| time.contains(':')),
        "the playhead's time: {time:?}"
    );
    harness.get_by_label("Pin the bar here").click();
    harness.run_steps(4);
    let micros = hand_point(&harness, 1).expect("bar 2 is pinned");
    // Bar 1 at 0.5 s and bar 5 at 8.5 s: bar 2 plays at 2.5 s.
    assert!((micros - 2_500_000).abs() < 80_000, "bar 2 at {micros} µs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn pinning_from_the_dialogue_is_one_undo_step() {
    let (mut harness, dir) = linked(false);
    let before = points_now(&harness);
    if let Some(tab) = harness.state_mut().document_mut() {
        let mut cursor = tab.editor().cursor();
        cursor.measure = MeasureIndex::new(2);
        cursor.beat = BeatIndex::new(0);
        tab.editor_mut().set_cursor(cursor);
    }
    harness.run_steps(3);
    harness.get_by_label("Add sync point").click();
    harness.run_steps(3);
    harness.get_by_label("Pin the bar here").click();
    harness.run_steps(4);
    assert!(hand_point(&harness, 2).is_some(), "bar 3 is pinned");
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::Undo)
        .unwrap();
    harness.run_steps(3);
    assert_eq!(points_now(&harness), before);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_context_menu_opens_the_dialogue_at_the_clicked_time() {
    let (mut harness, dir) = linked(false);
    let y = wave_y(&harness);
    right_click(&mut harness, egui::pos2(x_at(6.0, FIT), y));
    harness.get_by_label_contains("Pin Bar 1 Here").click();
    harness.run_steps(3);
    let time = harness
        .get_by_label("Time in the recording: M:SS.mmm, or seconds")
        .accesskit_node()
        .value();
    assert!(
        time.as_deref().is_some_and(|time| time.starts_with("0:06")),
        "the clicked time: {time:?}"
    );
    harness.get_by_label("Pin the bar here").click();
    harness.run_steps(4);
    let micros = hand_point(&harness, 0).expect("bar 1 is pinned");
    assert!((micros - 6_000_000).abs() < 40_000, "bar 1 at {micros} µs");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_sync_marker_dialogue_defaults_to_the_audio_cursor_when_decoupled() {
    let (mut harness, dir) = linked(false);
    harness.get_by_label("Coupled").click();
    harness.run_steps(3);
    // In Sync mode a click moves the audio cursor only.
    let y = wave_y(&harness);
    click(&mut harness, egui::pos2(x_at(3.2, FIT), y), 1);
    harness.run_steps(3);
    harness.get_by_label("Add sync point").click();
    harness.run_steps(3);
    let time = harness
        .get_by_label("Time in the recording: M:SS.mmm, or seconds")
        .accesskit_node()
        .value();
    assert!(
        time.as_deref()
            .is_some_and(|time| time.starts_with("0:03.2") || time.starts_with("0:03.1")),
        "the audio cursor's time: {time:?}"
    );
    // The de-coupled dialogue offers the audio cursor's place as well.
    assert!(harness.query_by_label("Use the audio cursor").is_some());
    harness.get_by_label("Pin the bar here").click();
    harness.run_steps(4);
    let micros = hand_point(&harness, 0).expect("bar 1 is pinned");
    assert!((micros - 3_200_000).abs() < 80_000, "bar 1 at {micros} µs");
    let _ = std::fs::remove_dir_all(dir);
}

/// Opening a window over the video must not interrupt it (B6): a window that does not
/// cover the picture leaves it alone, and one that does makes only the picture step aside.
/// The page stays loaded and playing (no `remove`, no `seek`), so its sound has no gap.
#[test]
fn a_window_over_the_video_does_not_interrupt_it() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let fake_state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run_steps(2);
    }
    {
        let mut state = fake_state.lock().unwrap();
        state.status.state = "playing".to_owned();
        state.calls.clear();
    }
    let removed_before = fake_state.lock().unwrap().removed;
    let position = harness.state().playback().position();

    // The notifications hang at the window's top right; the video is docked at its bottom
    // right, so the list does not cover the picture and nothing steps aside.
    harness.state_mut().set_notice("A message");
    harness.run_steps(4);
    assert!(harness.state().messages_open());
    assert!(
        fake_state.lock().unwrap().shown,
        "the notifications hid a docked video they do not cover"
    );
    harness.get_by_label("Close Notifications").click();
    harness.run_steps(3);

    // Floated and moved under the list, the picture is covered: it steps aside while the
    // page keeps playing and is neither seeked nor removed.
    harness.get_by_label("Float the video").click();
    harness.run_steps(3);
    let window = harness
        .get_by_role_and_label(egui::accesskit::Role::Window, "Video")
        .rect();
    drag(
        &mut harness,
        egui::pos2(window.center().x, window.top() + 12.0),
        egui::pos2(window.center().x, 140.0),
    );
    harness.run_steps(3);
    harness.state_mut().set_notice("Another message");
    harness.run_steps(4);
    assert!(harness.state().messages_open());
    assert!(
        !fake_state.lock().unwrap().shown,
        "the picture did not step aside under the notifications: {:?}",
        harness.state().video_picture()
    );
    // Closing the list brings the picture back, still without a seek: it never stopped.
    harness.get_by_label("Close Notifications").click();
    harness.run_steps(4);
    assert!(
        fake_state.lock().unwrap().shown,
        "the picture did not come back after the notifications closed"
    );
    let state = fake_state.lock().unwrap();
    assert!(
        !state.calls.iter().any(|call| call.starts_with("seek:")),
        "a dialog seeked the video: {:?}",
        state.calls
    );
    assert!(
        !state.calls.iter().any(|call| call.starts_with("pause")),
        "a dialog paused the video: {:?}",
        state.calls
    );
    assert_eq!(state.status.state, "playing", "the video stopped playing");
    assert_eq!(state.removed, removed_before, "the page was unloaded");
    drop(state);
    assert_eq!(
        harness.state().playback().position(),
        position,
        "the score moved"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_grid_header_hides_and_shows_the_video() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    let strip = harness.state().sync_strip_rect().expect("the strip");
    let eye = harness.get_by_label("Video").rect();
    assert!(
        eye.center().y > strip.bottom(),
        "the eye is not in the grid header: {eye:?} vs {strip:?}"
    );
    assert!(!harness.state().video_hidden());
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    assert!(harness.state().video_hidden(), "the header's eye hid it");
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    assert!(!harness.state().video_hidden(), "and showed it again");
    let _ = std::fs::remove_dir_all(dir);
}

/// Whether the score follows the sync points now.
fn follows(harness: &Harness<'static, GuitarScoreApp>) -> bool {
    harness.state().playback().follows_media()
}

/// Changes the open song's media state, as an edit.
fn change_media(
    harness: &mut Harness<'static, GuitarScoreApp>,
    change: impl FnOnce(&mut serde_json::Value),
) {
    let song = harness.state().document().unwrap().song();
    let mut state: serde_json::Value = serde_json::from_str(song.media_state().unwrap()).unwrap();
    change(&mut state);
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(4);
}

/// Opens the tempo lane from the Master row's menu.
fn open_tempo_lane(harness: &mut Harness<'static, GuitarScoreApp>) {
    let master = harness.get_by_label("Master row").rect().left_center();
    let pos = master + egui::vec2(20.0, 0.0);
    harness.hover_at(pos);
    harness.run_steps(2);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
    }
    harness.get_by_label("Add tempo automation").click();
    harness.run_steps(4);
}

/// The score keeps its written tempo while only its own sound plays; the recording's
/// sound, the video's sound or the open Video window brings the sync points.
#[test]
fn the_score_follows_the_sync_points_only_while_media_plays_along() {
    let _gpu = common::lock_gpu();
    let (mut harness, dir) = linked(false);
    assert!(follows(&harness), "the recording is heard");
    open_tempo_lane(&mut harness);
    let synced = "Tempo automation of Master, not heard: the sync sets the tempo";
    harness.get_by_label(synced);
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".synced.png").unwrap();
    }
    change_media(&mut harness, |state| {
        state["rows"] = serde_json::json!(true);
        state["recording"] = serde_json::json!({"volume": 1.0, "muted": true});
    });
    assert!(!follows(&harness), "the recording is muted");
    assert!(harness.query_by_label(synced).is_none());
    // The sync is still on: the lane stays grey and says that nothing plays along.
    let waits = "Tempo automation of Master, the sync is on and nothing plays along";
    harness.get_by_label(waits);
    if let Ok(path) = std::env::var("GSCORE_LANE_PICTURE") {
        let picture = harness.render().unwrap();
        picture.save(path + ".waits.png").unwrap();
    }
    change_media(&mut harness, |state| {
        state["enabled"] = serde_json::json!(false);
    });
    harness.get_by_label("Tempo automation of Master");
    change_media(&mut harness, |state| {
        state["enabled"] = serde_json::json!(true);
    });
    harness.get_by_label(waits);

    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    assert!(follows(&harness), "the video is heard");
    change_media(&mut harness, |state| {
        state["video_level"] = serde_json::json!({"muted": true, "soloed": false});
    });
    assert!(follows(&harness), "the muted video still shows");
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    assert!(harness.state().video_hidden());
    assert!(!follows(&harness), "the muted video is hidden");
    let _ = std::fs::remove_dir_all(dir);
}

/// A song saved with its video muted opens for practice: the window is hidden and the
/// score has its written tempo, until the video is shown or its sound is turned on.
#[test]
fn a_song_saved_with_a_muted_video_opens_with_the_score_alone() {
    let dir = std::env::temp_dir().join(format!("gscore-muted-video-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("practice.gp");
    std::fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp"),
        &path,
    )
    .unwrap();
    let start = || {
        let path = path.clone();
        let mut harness = Harness::builder()
            .with_size(egui::vec2(1100.0, 720.0))
            .build_eframe(move |cc| GuitarScoreApp::new(&cc.egui_ctx, Some(path)));
        harness
            .state_mut()
            .set_video_player(Some(Box::new(FakeVideo::new(0))));
        settle(&mut harness);
        harness
    };
    let mut harness = start();
    // The recording is not on this machine, as for the one who gets the file.
    let state = serde_json::json!({
        "source": {"kind": "local", "path": dir.join("take.wav").to_string_lossy(), "name": "take.wav"},
        "rows": true,
        "videos": [{"video": "dQw4w9WgXcQ", "offset_micros": 0}],
        "video_level": {"muted": true, "soloed": false},
        "points": [
            {"measure": 0, "media_micros": 500_000},
            {"measure": 4, "media_micros": 8_500_000},
        ],
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    settle(&mut harness);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    harness.step();
    settle(&mut harness);
    assert!(!harness.state().document().unwrap().is_dirty());
    drop(harness);

    let open = || {
        let harness = start();
        assert!(
            harness.state().playback().media_linked(),
            "the points came along"
        );
        assert!(
            harness.state().video_hidden(),
            "the window opened by itself"
        );
        assert!(
            !follows(&harness),
            "the score is bent with nothing to follow"
        );
        harness
    };
    let mut harness = open();
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    assert!(!harness.state().video_hidden());
    assert!(follows(&harness), "the video shows");

    // The video's sound needs its page, so turning it on shows the window.
    let mut harness = open();
    change_media(&mut harness, |state| {
        state["video_level"] = serde_json::json!({"muted": false, "soloed": false});
    });
    assert!(!harness.state().video_hidden());
    assert!(follows(&harness), "the video is heard");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_waveform_menu_syncs_the_video_only_with_one_linked() {
    let (mut harness, dir) = linked(false);
    let y = wave_y(&harness);
    right_click(&mut harness, egui::pos2(x_at(3.0, FIT), y));
    let item = harness
        .query_all_by_label("Sync Video Here")
        .next()
        .expect("the menu entry");
    assert!(
        item.accesskit_node().is_disabled(),
        "it can be used without a video"
    );
    harness.key_press(egui::Key::Escape);
    harness.run();

    // With a video (its frame at 5 s), a right-click at 2 s makes the offset 3 s.
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    let at = egui::pos2(x_at(2.0, FIT), wave_y(&harness));
    right_click(&mut harness, at);
    // The dock has its own button; the menu's entry is the one at the click.
    let entry = harness
        .query_all_by_label("Sync Video Here")
        .min_by(|a, b| {
            (a.rect().center().y - at.y)
                .abs()
                .total_cmp(&(b.rect().center().y - at.y).abs())
        })
        .expect("the menu entry");
    entry.click();
    harness.run_steps(3);
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let parsed: serde_json::Value = serde_json::from_str(&media).unwrap();
    let offset = parsed["videos"][0]["offset_micros"].as_i64();
    assert!(
        offset.is_some_and(|offset| (offset - 3_000_000).abs() < 40_000),
        "the video's offset: {offset:?} ({media})"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_disabled_waveform_is_drawn_but_writes_nothing() {
    let (mut harness, dir) = linked(false);
    harness.get_by_label("Enable").click();
    harness.run_steps(4);
    let media = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .media_state()
            .unwrap()
            .to_owned()
    };
    let disabled = media(&harness);
    assert!(disabled.contains("\"enabled\":false"), "{disabled}");
    // The waveform's place is not the "no audio" placeholder, and hovering says why.
    assert!(harness.query_by_label("No audio linked").is_none());
    harness.hover_at(egui::pos2(x_at(3.0, FIT), wave_y(&harness)));
    harness.run_steps(40);
    assert!(
        harness.query_all_by_label_contains("Audio is off").count() > 0,
        "the disabled waveform does not say the audio is off"
    );
    // Every waveform interaction is inert.
    let y = wave_y(&harness);
    click(&mut harness, egui::pos2(x_at(6.6, FIT), y), 1);
    drag(
        &mut harness,
        egui::pos2(x_at(0.5, FIT), y),
        egui::pos2(x_at(2.0, FIT), y),
    );
    right_click(&mut harness, egui::pos2(x_at(3.0, FIT), y));
    assert!(
        harness.query_by_label_contains("Pin Bar").is_none(),
        "the disabled waveform opened its menu"
    );
    press(&mut harness, egui::Key::ArrowRight, egui::Modifiers::ALT);
    press(&mut harness, egui::Key::T, egui::Modifiers::NONE);
    assert_eq!(
        media(&harness),
        disabled,
        "the disabled waveform wrote a change"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_strip_matches_its_snapshot_when_audio_is_off() {
    let _gpu = common::lock_gpu();
    let (mut harness, dir) = linked(true);
    let stable = std::env::temp_dir().join("gscore-media-strip-off-snapshot");
    std::fs::create_dir_all(&stable).unwrap();
    let wav = stable.join("take.wav");
    std::fs::copy(dir.join("take.wav"), &wav).unwrap();
    let current = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let mut state: serde_json::Value = serde_json::from_str(&current).unwrap();
    state["source"] = serde_json::json!({
        "kind": "local",
        "path": wav.to_string_lossy(),
        "name": "take.wav",
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(4);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    harness.get_by_label("Enable").click();
    common::settle(&mut harness);
    harness.snapshot("media_strip_off");
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(stable);
}

/// The song's media state as the app saved it.
fn media_json(harness: &Harness<'static, GuitarScoreApp>) -> serde_json::Value {
    let media = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    serde_json::from_str(&media).unwrap()
}

/// A click on a media row (the Audio or Video row) is not a click on a song track: the
/// shown track and the cursor stay where they were.
#[test]
fn a_click_on_a_media_row_never_shows_a_track() {
    let (mut harness, dir) = linked(false);
    {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        editor
            .execute_command(Command::DuplicateTrack {
                track: gscore_model::TrackIndex::new(0),
            })
            .unwrap();
    }
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    harness.state_mut().set_shown_track(0);
    harness.run();
    let before = harness.state().shown_track();
    let cursor = harness
        .state()
        .document()
        .unwrap()
        .editor()
        .cursor()
        .track
        .get();
    for label in ["Mute Audio", "Mute Video"] {
        let mute = harness.get_by_label(label).rect();
        click(
            &mut harness,
            egui::pos2((mute.left() - 120.0).max(5.0), mute.center().y),
            1,
        );
        assert_eq!(
            harness.state().shown_track(),
            before,
            "clicking {label} showed another track"
        );
        assert_eq!(
            harness
                .state()
                .document()
                .unwrap()
                .editor()
                .cursor()
                .track
                .get(),
            cursor,
            "clicking {label} moved the cursor to another track"
        );
    }
    let _ = std::fs::remove_dir_all(dir);
}

/// The strip's button for the audio in the file is the song's own switch: one undo step.
#[test]
fn the_strip_has_the_audio_saved_in_the_file() {
    let (mut harness, dir) = linked(false);
    let button = "Save the audio in the file";
    // Its tip says how much larger the file gets: the recording as it is saved.
    harness.get_by_label(button).hover();
    settle(&mut harness);
    harness.run_steps(60);
    let wav = std::fs::read(dir.join("take.wav")).unwrap();
    let saved = gscore_audio::compressed_recording(&wav, "wav").unwrap();
    let size = format!("The audio adds {:.1} KB", saved.unwrap().len() as f64 / 1e3);
    harness.get_by_label_contains(&size);
    harness.get_by_label(button).click();
    harness.run();
    assert_eq!(media_json(&harness)["in_file"], true);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert!(media_json(&harness).get("in_file").is_none());
    let _ = std::fs::remove_dir_all(dir);
}

/// The Audio row's stomp box opens the recording's own effects, and closes them again.
#[test]
fn the_audio_row_opens_the_recordings_effects() {
    use egui::accesskit::Toggled;
    use egui_kittest::kittest::NodeT;
    let _gpu = common::lock_gpu();
    let (mut harness, dir) = linked(true);
    let mut media = media_json(&harness);
    media["chain"] = serde_json::json!({"blocks": [
        {"choice": "eq"}, {"choice": "compressor"}, {}, {}, {}
    ]});
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    let state = Some(media.to_string());
    editor
        .execute_command(Command::SetSongMedia { state })
        .unwrap();
    // The strip names the recording's folder, another in every run.
    harness.state_mut().view_mut().show_sync_strip = false;
    harness.run();
    let label = "Sound chain for the audio";
    harness.get_by_label(label).click();
    harness.run();
    harness.run();
    harness.snapshot("recording_chain");
    // What does not work on a recording is listed, greyed out.
    harness.get_by_label("Block 3: +").click();
    harness.run();
    let disabled = |label: &str| harness.get_by_label(label).accesskit_node().is_disabled();
    assert!(disabled("Send") && !disabled("Wah"));
    harness.snapshot("recording_chain_menu");
    harness.get_by_label("Wah").click();
    harness.run();
    harness.get_by_label("Block 3: Wah").click();
    harness.run();
    let disabled = |label: &str| harness.get_by_label(label).accesskit_node().is_disabled();
    assert!(disabled("Signs") && !disabled("Touch"));
    let node = harness.get_by_label(label);
    assert_eq!(node.accesskit_node().toggled(), Some(Toggled::True));
    node.click_accesskit();
    harness.run();
    harness.run();
    let node = harness.get_by_label(label);
    assert_eq!(node.accesskit_node().toggled(), Some(Toggled::False));
    let _ = std::fs::remove_dir_all(dir);
}

/// The media rows' mute and level are one `SetSongMedia` command each, so Undo puts the
/// level back.
#[test]
fn the_media_rows_levels_are_undoable() {
    let (mut harness, dir) = linked(false);
    // Mute the recording from its grid row.
    harness.get_by_label("Mute Audio").click();
    harness.run();
    assert_eq!(media_json(&harness)["mute"], true);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert!(
        media_json(&harness).get("mute").is_none(),
        "the undo kept the recording muted: {}",
        media_json(&harness)
    );
    // Type a level into the Audio row's decibel field, then undo it.
    harness.get_by_label("Audio volume in decibels").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness
        .get_by_label("Audio volume in decibels")
        .type_text("-6.0");
    harness.key_press(egui::Key::Enter);
    harness.run();
    let lowered = media_json(&harness)["volume"].as_f64().unwrap();
    assert!(lowered < 1.0, "the typed level did not apply: {lowered}");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    let restored = media_json(&harness);
    let volume = restored["volume"].as_f64().unwrap_or(1.0);
    assert_eq!(
        volume, 1.0,
        "the undo did not restore the recording's level"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The recording and the video can both be heard, and each row's mute and level act on
/// its own source.
#[test]
fn the_video_row_names_the_linked_video() {
    let (mut harness, dir) = linked(false);
    link_video(&mut harness);
    let current = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let mut state: serde_json::Value = serde_json::from_str(&current).unwrap();
    state["videos"][0]["title"] = serde_json::json!("Backing Track");
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run();
    let json = media_json(&harness);
    assert_eq!(
        json["videos"][0]["title"].as_str(),
        Some("Backing Track"),
        "the title did not stay on the link"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_strip_source_toggles_mirror_the_rows() {
    let (mut harness, dir) = linked(false);
    link_video(&mut harness);
    // Linking a video hears only it; the disc toggle adds the recording and ends the solo.
    harness.get_by_label("Recording").click();
    harness.run();
    let both = media_json(&harness);
    assert!(both.get("mute").is_none(), "{both}");
    assert_ne!(
        both["video_level"]["soloed"].as_bool(),
        Some(true),
        "{both}"
    );
    assert_ne!(both["song_muted"].as_bool(), Some(true), "{both}");
    // The score toggle mutes and unmutes the score alone.
    harness.get_by_label("Score").click();
    harness.run();
    assert_eq!(media_json(&harness)["song_muted"].as_bool(), Some(true));
    harness.get_by_label("Score").click();
    harness.run();
    assert_ne!(media_json(&harness)["song_muted"].as_bool(), Some(true));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn both_media_sources_can_sound_and_be_mixed_apart() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    // Linking a video hears only it: the recording's row is muted and the video is soloed.
    let linked = media_json(&harness);
    assert_eq!(linked["mute"].as_bool(), Some(true), "{linked}");
    assert_eq!(
        linked["video_level"]["soloed"].as_bool(),
        Some(true),
        "{linked}"
    );
    // The disc toggle adds the recording and ends the solo: both media and the score.
    harness.get_by_label("Mute Audio").click();
    harness.run();
    harness.get_by_label("Solo Video").click();
    harness.run();
    let both = media_json(&harness);
    assert!(
        both.get("mute").is_none(),
        "the recording's row stayed muted: {both}"
    );
    assert_ne!(both["video_level"]["muted"].as_bool(), Some(true), "{both}");
    assert_ne!(
        both["video_level"]["soloed"].as_bool(),
        Some(true),
        "{both}"
    );
    // Muting one leaves the other's level alone; unmuting brings it back.
    harness.get_by_label("Mute Video").click();
    harness.run();
    let muted = media_json(&harness);
    assert!(
        muted["video_level"]["muted"].as_bool() == Some(true),
        "{muted}"
    );
    assert!(muted.get("mute").is_none(), "the recording is not muted");
    // The video's own volume field changes only the video.
    harness.get_by_label("Video volume in decibels").click();
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    harness
        .get_by_label("Video volume in decibels")
        .type_text("-12.0");
    harness.key_press(egui::Key::Enter);
    harness.run();
    let mixed = media_json(&harness);
    assert_eq!(mixed["volume"].as_f64(), Some(1.0), "{mixed}");
    let video = mixed["video_level"]["volume"].as_f64().unwrap();
    assert!(video < 0.6, "the video's level did not lower: {video}");
    let _ = std::fs::remove_dir_all(dir);
}

/// Muting both media rows brings the score back, and its controls stay live: a muted solo
/// must not keep the score silent.
#[test]
fn muting_both_media_rows_brings_the_score_back() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    // Linking a video soloed it and muted the recording: the score is silent.
    harness.get_by_label("Mute Video").click();
    harness.run();
    let state = media_json(&harness);
    assert_eq!(
        state["video_level"]["muted"].as_bool(),
        Some(true),
        "{state}"
    );
    assert_ne!(
        state["video_level"]["soloed"].as_bool(),
        Some(true),
        "muting a row ended its solo: {state}"
    );
    assert_eq!(state["mute"].as_bool(), Some(true), "{state}");
    // Both media are silent, so the score is heard and its track controls work.
    harness.get_by_label("M").click();
    harness.run();
    assert!(
        harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(gscore_model::TrackIndex::new(0))
            .unwrap()
            .is_muted(),
        "the track's mute stayed disabled with both media muted"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The Master row is the score's own source: its solo silences both media rows, and its
/// mute silences the score (ending a solo) without touching the tracks' own mute.
#[test]
fn the_master_row_mutes_and_solos_the_score() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    // Solo the score: the Audio and Video rows go silent.
    harness.get_by_label("Solo score").click();
    harness.run();
    let soloed = media_json(&harness);
    assert_eq!(soloed["song_soloed"].as_bool(), Some(true), "{soloed}");
    // Mute the score: the stale solo ends and the media come back.
    harness.get_by_label("Mute score").click();
    harness.run();
    let muted = media_json(&harness);
    assert_eq!(muted["song_muted"].as_bool(), Some(true), "{muted}");
    assert_ne!(muted["song_soloed"].as_bool(), Some(true), "{muted}");
    // The tracks keep their own mute state.
    assert!(
        !harness
            .state()
            .document()
            .unwrap()
            .song()
            .track(gscore_model::TrackIndex::new(0))
            .unwrap()
            .is_muted(),
        "the Master mute changed a track's own mute"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// An app showing `file` with a linked recording and video, `tracks` tracks, at the given
/// size, ready for a snapshot. The recording is a generated take, decoded.
fn app_with_media(
    file: PathBuf,
    tracks: usize,
    width: f32,
    grid_height: Option<f32>,
) -> (Harness<'static, GuitarScoreApp>, PathBuf) {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "gscore-media-rows-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let wav = dir.join("take.wav");
    beats_wav(&wav);
    let settings = gscore_app::Settings {
        grid_height_chosen: grid_height,
        grid_height_tracks: grid_height.map(|_| tracks),
        ..gscore_app::Settings::default()
    };
    let mut harness = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .with_max_steps(64)
        .wgpu()
        .build_eframe(move |cc| {
            GuitarScoreApp::with_settings(
                &cc.egui_ctx,
                Some(file),
                gscore_app::Keymap::default(),
                None,
                settings.clone(),
                None,
            )
        });
    settle(&mut harness);
    if tracks > 1 {
        let editor = harness.state_mut().document_mut().unwrap().editor_mut();
        while editor.song().track_count() < tracks {
            editor
                .execute_command(Command::DuplicateTrack {
                    track: gscore_model::TrackIndex::new(0),
                })
                .unwrap();
        }
    }
    let state = serde_json::json!({
        "source": {"kind": "local", "path": wav.to_string_lossy(), "name": "take.wav"},
        "video": {"video": "dQw4w9WgXcQ", "title": "Backing Track", "offset_micros": 1_500_000},
        "points": [
            {"measure": 0, "media_micros": 500_000},
            {"measure": 4, "media_micros": 8_500_000},
        ],
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    settle(&mut harness);
    settle(&mut harness);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    (harness, dir)
}

/// The media rows and strips with one track.
#[test]
fn the_media_rows_match_their_snapshot_with_one_track() {
    let _gpu = common::lock_gpu();
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let (mut harness, dir) = app_with_media(file, 1, 1900.0, Some(420.0));
    harness.snapshot("media_rows_grid_one");
    harness.get_by_label("Mixer view").click();
    harness.run_steps(3);
    harness.snapshot("media_rows_mixer_one");
    let _ = std::fs::remove_dir_all(dir);
}

/// The media rows and strips with many tracks.
#[test]
fn the_media_rows_match_their_snapshot_with_many_tracks() {
    let _gpu = common::lock_gpu();
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let (mut harness, dir) = app_with_media(file, 6, 2400.0, Some(420.0));
    harness.snapshot("media_rows_grid_many");
    harness.get_by_label("Mixer view").click();
    harness.run_steps(3);
    harness.snapshot("media_rows_mixer_many");
    let _ = std::fs::remove_dir_all(dir);
}

/// The media rows and strips with a drum kit.
#[test]
fn the_media_rows_match_their_snapshot_with_drums() {
    let _gpu = common::lock_gpu();
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let (mut harness, dir) = app_with_media(file, 6, 2400.0, Some(420.0));
    harness.snapshot("media_rows_grid_drums");
    harness.get_by_label("Mixer view").click();
    harness.run_steps(3);
    harness.snapshot("media_rows_mixer_drums");
    let _ = std::fs::remove_dir_all(dir);
}

/// The link dialogue lists the song's videos: one can be chosen (the score's sync stays) and
/// another removed.
#[test]
fn the_link_dialogue_lists_chooses_and_removes_the_songs_videos() {
    let (mut harness, dir) = linked(false);
    let mut state = media_json(&harness);
    let points = state["points"].clone();
    if let Some(object) = state.as_object_mut() {
        object.remove("video");
    }
    state["videos"] = serde_json::json!([
        {"video": "dQw4w9WgXcQ", "offset_micros": 0},
        {"video": "aB3_dE5-gH7", "offset_micros": 1_500_000},
    ]);
    state["active_video"] = serde_json::json!(0);
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(3);

    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    harness.run();
    harness.get_by_label("Link a video…").click();
    harness.run_steps(2);
    harness.get_by_label("Use video 2").click();
    harness.run_steps(3);
    let chosen = media_json(&harness);
    assert_eq!(chosen["active_video"], 1, "{chosen}");
    assert_eq!(chosen["videos"].as_array().unwrap().len(), 2, "{chosen}");
    let chosen_points: Vec<(u64, i64)> = chosen["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|point| {
            (
                point["measure"].as_u64().unwrap(),
                point["media_micros"].as_i64().unwrap(),
            )
        })
        .collect();
    let before: Vec<(u64, i64)> = points
        .as_array()
        .unwrap()
        .iter()
        .map(|point| {
            (
                point["measure"].as_u64().unwrap(),
                point["media_micros"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(chosen_points, before, "choosing moved the score's sync");

    harness.get_by_label("Remove video 2").click();
    harness.run_steps(3);
    let removed = media_json(&harness);
    assert_eq!(removed["videos"].as_array().unwrap().len(), 1, "{removed}");
    assert_eq!(
        removed["active_video"].as_u64().unwrap_or(0),
        0,
        "{removed}"
    );
    assert_eq!(removed["videos"][0]["video"], "dQw4w9WgXcQ", "{removed}");
    let _ = std::fs::remove_dir_all(dir);
}

/// The practice view on a phone: the video is only a small picture inside the screen (a
/// picture reaching past the edge is never shown), with no controls of its own. The
/// drawer chooses what is heard, the video's original sound or the score, and its Video
/// tile minimizes the picture and brings it back.
#[test]
fn the_practice_view_shows_a_small_video_driven_from_the_drawer() {
    let _gpu = common::lock_gpu();
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    let screen = egui::vec2(390.0, 760.0);
    harness.set_size(screen);
    harness
        .state_mut()
        .set_practice_view(gscore_app::PracticeChoice::On);
    harness.run_steps(6);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run_steps(2);
    }

    let picture = state.lock().unwrap().picture.expect("the video is shown");
    assert!(state.lock().unwrap().shown);
    assert!(
        egui::Rect::from_min_size(egui::Pos2::ZERO, screen).contains_rect(picture),
        "the picture lies outside the screen: {picture:?}"
    );
    assert!(picture.width() <= 320.0, "not small: {picture:?}");
    for label in [
        "Sync Video Here",
        "Forward 10 seconds",
        "Minimize the video",
    ] {
        assert!(harness.query_by_label(label).is_none(), "{label}");
    }

    harness.get_by_label("More controls").click();
    harness.run_steps(3);
    if let Ok(path) = std::env::var("GSCORE_SAVE_PRACTICE_VIDEO") {
        harness.render().unwrap().save(path).unwrap();
    }
    let heard = |harness: &Harness<'static, GuitarScoreApp>| {
        let json = harness
            .state()
            .document()
            .unwrap()
            .song()
            .media_state()
            .unwrap()
            .to_owned();
        let state: serde_json::Value = serde_json::from_str(&json).unwrap();
        (
            state["video_level"]["muted"].as_bool().unwrap_or(false),
            state["song_muted"].as_bool().unwrap_or(false),
        )
    };
    harness.get_by_label("Score").click();
    harness.run_steps(2);
    assert_eq!(heard(&harness), (true, false), "only the score is heard");
    harness.get_by_label("YouTube").click();
    harness.run_steps(2);
    assert_eq!(heard(&harness), (false, true), "only the video is heard");

    // Minimized, the video is silent: the score takes over, and the video's sound comes
    // back with its picture.
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    assert!(harness.state().video_hidden());
    assert!(!state.lock().unwrap().shown);
    assert_eq!(heard(&harness), (true, false), "the score took over");
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    assert!(!harness.state().video_hidden());
    assert!(state.lock().unwrap().shown);
    assert_eq!(heard(&harness), (false, true), "the video's sound is back");
    // Choosing the original sound shows a minimized video.
    harness.get_by_label("Score").click();
    harness.run_steps(2);
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    assert_eq!(heard(&harness), (true, false), "the score stays");
    harness.get_by_label("YouTube").click();
    harness.run_steps(3);
    assert!(!harness.state().video_hidden());
    assert_eq!(heard(&harness), (false, true));
    let _ = std::fs::remove_dir_all(dir);
}

/// The practice view's Songs tile shows the start over the song: the video's picture
/// steps aside (no floating window over the list) and comes back with the song.
#[test]
fn the_practice_video_hides_behind_the_songs_start() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    harness.set_size(egui::vec2(390.0, 760.0));
    harness
        .state_mut()
        .set_practice_view(gscore_app::PracticeChoice::On);
    harness.run_steps(6);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run_steps(2);
    }
    assert!(state.lock().unwrap().shown, "the video shows over the song");
    if harness.query_by_label("More controls").is_some() {
        harness.get_by_label("More controls").click();
        harness.run_steps(3);
    }
    // A row in the drawer's cards: scrolled to first.
    harness.get_by_label("Songs").scroll_to_me();
    harness.run_steps(8);
    harness.get_by_label("Songs").click();
    harness.run_steps(4);
    assert!(
        !state.lock().unwrap().shown,
        "the video stays behind the start"
    );
    assert!(
        harness.query_by_label("Sync Video Here").is_none(),
        "no video window"
    );
    harness.get_by_label("Back to note_lengths.gp").click();
    harness.run_steps(4);
    assert!(
        state.lock().unwrap().shown,
        "the video is back with the song"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// On a wider screen the practice view's video sits in the bottom right corner too (above
/// the floating drawer), and its grip moves it.
#[test]
fn the_practice_video_sits_bottom_right_and_its_grip_moves_it() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    let screen = egui::vec2(1024.0, 768.0);
    harness.set_size(screen);
    harness
        .state_mut()
        .set_practice_view(gscore_app::PracticeChoice::On);
    harness.run_steps(6);
    let picture = state.lock().unwrap().picture.expect("the video is shown");
    assert!(
        picture.center().x > screen.x / 2.0 && picture.center().y > screen.y / 2.0,
        "not in the bottom right corner: {picture:?}"
    );

    let grip = harness.get_by_label("Move the video").rect().center();
    drag(&mut harness, grip, grip - egui::vec2(500.0, 300.0));
    harness.run_steps(4);
    let moved = state.lock().unwrap().picture.expect("the video is shown");
    assert!(
        (picture.center() - moved.center() - egui::vec2(500.0, 300.0)).length() < 2.0,
        "{picture:?} -> {moved:?}"
    );
    assert!(state.lock().unwrap().shown);
    let _ = std::fs::remove_dir_all(dir);
}

/// The drawer's tuner stays usable: the practice view's video, wherever it was dragged,
/// steps aside while the page is open (on a phone and on a wider screen) and is back in
/// its place when the drawer is put away.
#[test]
fn the_practice_video_steps_aside_for_the_tuner_and_returns() {
    for screen in [egui::vec2(390.0, 760.0), egui::vec2(1024.0, 768.0)] {
        let (mut harness, dir) = linked(false);
        let fake = FakeVideo::new(5_000_000);
        let state = fake.state.clone();
        harness.state_mut().set_video_player(Some(Box::new(fake)));
        link_video(&mut harness);
        harness.set_size(screen);
        harness
            .state_mut()
            .set_practice_view(gscore_app::PracticeChoice::On);
        harness.run_steps(6);
        if harness.query_by_label("Fewer controls").is_some() {
            harness.get_by_label("Fewer controls").click();
            harness.run_steps(6);
        }
        // Dragged down over where the tuner opens.
        let grip = harness.get_by_label("Move the video").rect().center();
        drag(&mut harness, grip, grip - egui::vec2(30.0, 10.0));
        harness.run_steps(4);
        let before = state.lock().unwrap().picture.expect("the video is shown");

        harness.get_by_label("More controls").click();
        harness.run_steps(6);
        harness
            .get_by_role_and_label(egui::accesskit::Role::Button, "Tuner")
            .click();
        harness.run_steps(6);
        let back = harness.get_by_label("Back").rect();
        let tone = harness.get_by_label("Play a tone").rect();
        {
            let state = state.lock().unwrap();
            let picture = state.picture.expect("the video has a place");
            assert!(state.shown, "{screen:?}: there is room for the video");
            assert!(
                picture.bottom() < back.top() || picture.right() < back.left().min(tone.left()),
                "{screen:?}: {picture:?} lies over the tuner ({back:?}, {tone:?})"
            );
        }

        harness.get_by_label("Fewer controls").click();
        harness.run_steps(6);
        let after = state.lock().unwrap().picture.expect("the video is shown");
        assert!(
            (after.min - before.min).length() < 1.0,
            "{screen:?}: not back in its place: {before:?} -> {after:?}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The practice view's video grows and shrinks by its edges and corners, keeping 16:9,
/// with the corner across from the one dragged staying put.
#[test]
fn the_practice_video_resizes_by_its_edges() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    harness.set_size(egui::vec2(1024.0, 768.0));
    harness
        .state_mut()
        .set_practice_view(gscore_app::PracticeChoice::On);
    harness.run_steps(6);
    let before = state.lock().unwrap().picture.expect("the video is shown");

    // The top left corner, dragged up and left: wider and taller, the bottom right stays.
    let corner = harness
        .get_by_label("Resize the video from its top left corner")
        .rect()
        .center();
    drag(&mut harness, corner, corner - egui::vec2(160.0, 90.0));
    harness.run_steps(4);
    let grown = state.lock().unwrap().picture.expect("the video is shown");
    assert!(
        (grown.width() - before.width() - 160.0).abs() < 2.0,
        "{before:?} -> {grown:?}"
    );
    assert!(
        (grown.width() / grown.height() - 16.0 / 9.0).abs() < 0.02,
        "not 16:9: {grown:?}"
    );
    assert!(
        (grown.max - before.max).length() < 2.0,
        "the bottom right moved: {before:?} -> {grown:?}"
    );

    // The right edge, dragged left: narrower again, the left side stays.
    let edge = harness
        .get_by_label("Resize the video from its right edge")
        .rect()
        .center();
    drag(&mut harness, edge, edge - egui::vec2(100.0, 0.0));
    harness.run_steps(4);
    let shrunk = state.lock().unwrap().picture.expect("the video is shown");
    assert!(
        (grown.width() - shrunk.width() - 100.0).abs() < 2.0,
        "{grown:?} -> {shrunk:?}"
    );
    assert!(
        (shrunk.left() - grown.left()).abs() < 2.0,
        "the left side moved: {grown:?} -> {shrunk:?}"
    );
    assert!(state.lock().unwrap().shown);
    let _ = std::fs::remove_dir_all(dir);
}

/// Back from the practice view in a short window (a phone on its side): the grid panel
/// keeps to the room it has, its drag border on screen and the docked video inside it.
#[test]
fn the_grid_panel_fits_a_short_window_after_the_practice_view() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    let screen = egui::vec2(844.0, 390.0);
    harness
        .state_mut()
        .set_practice_view(gscore_app::PracticeChoice::On);
    harness.set_size(screen);
    harness.run_steps(4);
    harness
        .state_mut()
        .set_practice_view(gscore_app::PracticeChoice::Off);
    harness.run_steps(6);
    let picture = state.lock().unwrap().picture.expect("the video is docked");
    assert!(
        egui::Rect::from_min_size(egui::Pos2::ZERO, screen).contains_rect(picture),
        "the video lies outside the window: {picture:?}"
    );
    // The strip above the grid leaves the score its room: the strip's tool row (its
    // first button) sits well below the top bars.
    let strip_top = harness.get_by_label("Link a video…").rect().top();
    assert!(
        strip_top > 200.0,
        "the score has no room left: the strip starts at {strip_top}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The video's offset in the open song.
fn video_offset(harness: &Harness<'static, GuitarScoreApp>, index: usize) -> i64 {
    let json = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap();
    let state: serde_json::Value = serde_json::from_str(json).unwrap();
    state["videos"][index]["offset_micros"]
        .as_i64()
        .unwrap_or(0)
}

/// Opens the Sync Video window from the dock (the notification closed first).
fn open_sync_video(harness: &mut Harness<'static, GuitarScoreApp>) {
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    harness.get_by_label("Sync Video").click();
    harness.run_steps(3);
}

#[test]
fn the_sync_video_window_takes_the_picture_and_steps_the_video() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    let fake_state = fake.state.clone();
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    let docked = fake_state
        .lock()
        .unwrap()
        .picture
        .expect("the docked picture");
    open_sync_video(&mut harness);
    // The picture moved into the window, large.
    let picture = fake_state.lock().unwrap().picture.expect("the picture");
    assert!(picture.width() >= 500.0, "{picture:?}");
    assert_ne!(picture, docked);
    let frame = 1_000_000 / 30;
    let step = |harness: &mut Harness<'static, GuitarScoreApp>, label: &str| {
        fake_state.lock().unwrap().calls.clear();
        harness.get_by_label(label).click();
        harness.run();
        // What moved the video (the level and rate are sent every frame).
        fake_state
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|call| !call.starts_with("volume:") && !call.starts_with("rate:"))
            .cloned()
            .collect::<Vec<_>>()
    };
    assert_eq!(
        step(&mut harness, "Forward five frames"),
        vec![format!("seek:{}", 5_000_000 + 5 * frame)]
    );
    assert_eq!(
        step(&mut harness, "Back one second"),
        vec![format!("seek:{}", 4_000_000 + 5 * frame)]
    );
    assert_eq!(
        step(&mut harness, "Back one frame"),
        vec![format!("seek:{}", 4_000_000 + 4 * frame)]
    );
    // Play, the video runs on, Pause: it is back where Play started it.
    let start = 4_000_000 + 4 * frame;
    assert_eq!(
        step(&mut harness, "Play the video"),
        vec!["play:[]".to_owned()]
    );
    fake_state.lock().unwrap().status.micros = 6_200_000;
    assert_eq!(
        step(&mut harness, "Pause the video"),
        vec!["pause:[]".to_owned(), format!("seek:{start}")]
    );
    // Without Back on pause, Pause leaves it where it is.
    harness.get_by_label("Back on pause").click();
    harness.run();
    step(&mut harness, "Play the video");
    fake_state.lock().unwrap().status.micros = 6_200_000;
    assert_eq!(
        step(&mut harness, "Pause the video"),
        vec!["pause:[]".to_owned()]
    );
    // Closed, the picture goes back to the dock.
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    assert!(harness.query_by_label("Back on pause").is_none());
    assert_eq!(fake_state.lock().unwrap().picture, Some(docked));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_sync_video_window_puts_the_frame_at_the_bar_and_beat() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    // The fixture pins bar 1 at 0.5 s and bar 5 at 8.5 s: two seconds a bar.
    {
        let tab = harness.state_mut().document_mut().unwrap();
        let mut cursor = tab.editor().cursor();
        cursor.measure = MeasureIndex::new(4);
        cursor.beat = BeatIndex::new(0);
        tab.editor_mut().set_cursor(cursor);
    }
    open_sync_video(&mut harness);
    // The window starts at the cursor's bar, on its first beat.
    harness
        .get_by_label("Sync the video to this bar and beat")
        .click();
    harness.run_steps(2);
    assert_eq!(video_offset(&harness, 0), 5_000_000 - 8_500_000);
    // Beat 3 of bar 5 (4/4): a second later in the recording.
    harness.get_by_label("Beat").click();
    harness.run();
    harness.key_press(egui::Key::A);
    harness.run();
    let beat = harness.get_by_label("Beat");
    beat.type_text("3");
    harness.run();
    harness.key_press(egui::Key::Enter);
    harness.run_steps(2);
    harness
        .get_by_label("Sync the video to this bar and beat")
        .click();
    harness.run_steps(2);
    assert_eq!(video_offset(&harness, 0), 5_000_000 - 9_500_000);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_video_is_chosen_beside_its_picture_too() {
    let (mut harness, dir) = linked(false);
    let fake = FakeVideo::new(5_000_000);
    harness.state_mut().set_video_player(Some(Box::new(fake)));
    link_video(&mut harness);
    // A second upload of the take.
    let json = harness
        .state()
        .document()
        .unwrap()
        .song()
        .media_state()
        .unwrap()
        .to_owned();
    let mut state: serde_json::Value = serde_json::from_str(&json).unwrap();
    state["videos"] = serde_json::json!([
        {"video": "dQw4w9WgXcQ", "offset_micros": 0},
        {"video": "aB3_dE5-gH7", "title": "Live take", "offset_micros": 1_000_000},
    ]);
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    harness.run_steps(2);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run();
    }
    let active = |harness: &Harness<'static, GuitarScoreApp>| {
        let json = harness
            .state()
            .document()
            .unwrap()
            .song()
            .media_state()
            .unwrap();
        serde_json::from_str::<serde_json::Value>(json).unwrap()["active_video"]
            .as_u64()
            .unwrap_or(0)
    };
    // The dock's menu.
    harness.get_by_label("Choose the video").click();
    harness.run();
    harness.get_by_label("2. Live take").click();
    harness.run_steps(2);
    assert_eq!(active(&harness), 1);
    // The Sync Video window's list.
    open_sync_video(&mut harness);
    let list = harness
        .query_all_by_label("Choose the video")
        .max_by(|a, b| a.rect().width().total_cmp(&b.rect().width()))
        .expect("the window's list");
    list.click();
    harness.run();
    harness.get_by_label("1. youtu.be/dQw4w9WgXcQ").click();
    harness.run_steps(2);
    assert_eq!(active(&harness), 0);
    let _ = std::fs::remove_dir_all(dir);
}

/// Unmuting a video opens its window and muting it closes that window again: the song is
/// back in its own tempo, as when it was opened. A window opened by hand stays.
#[test]
fn muting_the_video_closes_the_window_its_sound_opened() {
    let (mut harness, dir) = linked(false);
    harness
        .state_mut()
        .set_video_player(Some(Box::new(FakeVideo::new(5_000_000))));
    link_video(&mut harness);
    let mute = |harness: &mut Harness<'static, GuitarScoreApp>, muted: bool| {
        change_media(harness, |state| {
            state["video_level"] = serde_json::json!({"muted": muted, "soloed": false});
        });
    };
    mute(&mut harness, true);
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    // A video not loaded yet, as in a song just opened.
    change_media(&mut harness, |state| {
        state["videos"] = serde_json::json!([{"video": "aqz-KE-bpKQ", "offset_micros": 0}]);
    });
    assert!(harness.state().video_hidden());
    assert!(!follows(&harness));
    for _ in 0..2 {
        mute(&mut harness, false);
        assert!(
            !harness.state().video_hidden(),
            "its sound opens the window"
        );
        assert!(follows(&harness));
        mute(&mut harness, true);
        assert!(harness.state().video_hidden(), "silent, it closes again");
        assert!(!follows(&harness), "the song has its own tempo back");
    }
    harness.get_by_label("Video").click();
    harness.run_steps(3);
    mute(&mut harness, false);
    mute(&mut harness, true);
    assert!(!harness.state().video_hidden(), "opened by hand, it stays");
    assert!(follows(&harness));
    let _ = std::fs::remove_dir_all(dir);
}

/// The Audio row belongs to no track: a click there moves the cursor to the bar in its own
/// track, and a right click, on its name too, opens and closes the lanes of the whole song.
#[test]
fn a_click_on_the_audio_row_moves_the_cursor() {
    let (mut harness, dir) = linked(false);
    open_tempo_lane(&mut harness);
    let name = harness.get_by_label_contains("Audio row: ").rect();
    let row = name.center().y;
    let grid = harness.get_by_label("Song grid").rect();
    let pos = egui::pos2(grid.left() + 24.0 * 5.5, row);
    for button in [egui::PointerButton::Primary, egui::PointerButton::Secondary] {
        harness.hover_at(pos);
        harness.run_steps(2);
        for pressed in [true, false] {
            harness.input_mut().events.push(egui::Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            harness.run_steps(2);
        }
        let cursor = harness.state().document().unwrap().editor().cursor();
        assert_eq!((cursor.track.get(), cursor.measure.get()), (0, 5));
    }
    assert!(harness.query_by_label("Copy bar").is_none());
    assert!(harness.query_by_label("Add tempo automation").is_none());
    harness.get_by_label("Hide all automations").click();
    harness.run_steps(4);
    let lane = |harness: &Harness<'static, GuitarScoreApp>| {
        let mut lanes = harness.query_all_by_label_contains("Tempo automation of Master");
        lanes.next().is_some()
    };
    assert!(!lane(&harness));
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor
        .execute_command(Command::SetTempoPoint {
            measure: MeasureIndex::new(3),
            position: 0,
            tempo: 63,
            gradual: false,
        })
        .unwrap();
    harness.run_steps(4);
    let name = harness.get_by_label_contains("Audio row: ").rect();
    let pos = name.left_center() + egui::vec2(20.0, 0.0);
    harness.hover_at(pos);
    harness.run_steps(2);
    for pressed in [true, false] {
        harness.input_mut().events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
    }
    harness.get_by_label("Show all automations").click();
    harness.run_steps(4);
    assert!(lane(&harness));
    let _ = std::fs::remove_dir_all(dir);
}

/// The speed menu says why no fixed tempo can be chosen while the recording sets it, and what
/// changes that.
#[test]
fn a_fixed_tempo_waits_for_the_recording_to_be_muted() {
    let (mut harness, dir) = linked(true);
    let why = "The recording or video sets the tempo. Mute it to choose a fixed one.";
    harness.get_by_label("Speed steps").click();
    settle(&mut harness);
    harness.get_by_label(why);
    harness.get_by_label("60 BPM").click();
    settle(&mut harness);
    assert_eq!(harness.state().playback().fixed_tempo(), None);
    harness.key_press(egui::Key::Escape);
    settle(&mut harness);
    let media = harness.state().document().unwrap().song().media_state();
    let mut state: serde_json::Value = serde_json::from_str(media.unwrap()).unwrap();
    state["recording"]["muted"] = serde_json::json!(true);
    let mute = Command::SetSongMedia {
        state: Some(state.to_string()),
    };
    let editor = harness.state_mut().document_mut().unwrap().editor_mut();
    editor.execute_command(mute).unwrap();
    settle(&mut harness);
    harness.get_by_label("Speed steps").click();
    settle(&mut harness);
    assert!(harness.query_by_label(why).is_none());
    harness.get_by_label("60 BPM").click();
    settle(&mut harness);
    assert_eq!(harness.state().playback().fixed_tempo(), Some(60));
    let _ = std::fs::remove_dir_all(dir);
}

/// A song with a recording alone, in the practice view: the drawer changes between the
/// score's own sound and the recording; with a video too, only the one chosen is heard.
#[test]
fn the_practice_drawer_changes_between_score_audio_and_video() {
    let _gpu = common::lock_gpu();
    let heard = |harness: &Harness<'static, GuitarScoreApp>| {
        let song = harness.state().document().unwrap().song();
        let state: serde_json::Value = serde_json::from_str(song.media_state().unwrap()).unwrap();
        (
            !state["song_muted"].as_bool().unwrap_or(false),
            !state["mute"].as_bool().unwrap_or(false),
            !state["video_level"]["muted"].as_bool().unwrap_or(false),
        )
    };
    let (mut harness, dir) = linked(false);
    harness.set_size(egui::vec2(390.0, 760.0));
    harness
        .state_mut()
        .set_practice_view(gscore_app::PracticeChoice::On);
    harness.run_steps(6);
    if harness.query_by_label("Close Notifications").is_some() {
        harness.get_by_label("Close Notifications").click();
        harness.run_steps(2);
    }
    harness.get_by_label("More controls").click();
    harness.run_steps(6);
    assert!(harness.query_by_label("YouTube").is_none(), "no video");
    for (label, expected) in [("Score", (true, false)), ("Audio", (false, true))] {
        harness.get_by_label(label).click();
        harness.run_steps(4);
        let (song, recording, video) = heard(&harness);
        assert_eq!((song, recording), expected, "{label}");
        assert!(video, "a video linked later is not silent");
    }
    harness.snapshot("practice_hear_audio");

    harness
        .state_mut()
        .set_video_player(Some(Box::new(FakeVideo::new(5_000_000))));
    link_video(&mut harness);
    harness.run_steps(6);
    for (label, expected) in [
        ("YouTube", (false, false, true)),
        ("Audio", (false, true, false)),
        ("Score", (true, false, false)),
    ] {
        harness.get_by_label(label).click();
        harness.run_steps(4);
        assert_eq!(heard(&harness), expected, "{label}");
    }
    harness.snapshot("practice_hear_video");
    let _ = std::fs::remove_dir_all(dir);
}
