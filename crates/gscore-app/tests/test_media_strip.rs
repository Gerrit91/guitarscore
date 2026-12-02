//! The sync strip (M27): a song that links a recording shows it above the song grid, with
//! the waveform, the score's bars, the sync points and the playhead.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss
)]
#![allow(unused_crate_dependencies)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::GuitarScoreApp;
use gscore_edit::Command;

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

/// `note_lengths.gp` linked to a generated recording, bar 1 pinned at 0.5 s and bar 5 at
/// 8.5 s, decoded and shown.
fn linked(gpu: bool) -> (Harness<'static, GuitarScoreApp>, PathBuf) {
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
    let mut harness = builder.build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    let settle = |harness: &mut Harness<'static, GuitarScoreApp>| {
        let started = Instant::now();
        harness.run();
        while harness.state().is_busy() {
            assert!(started.elapsed() < Duration::from_secs(30), "timed out");
            harness.step();
            std::thread::sleep(Duration::from_millis(5));
        }
        harness.run();
    };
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

#[test]
fn a_linked_recording_shows_its_strip_and_clearing_unpins_it() {
    let (mut harness, dir) = linked(false);
    assert!(harness.query_by_label("Play along").is_some());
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
    harness.snapshot("media_strip");
    let _ = std::fs::remove_dir_all(dir);
}
