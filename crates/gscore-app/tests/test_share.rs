//! The Share Link window: what a link carries, its size and the messengers it fits.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::GuitarScoreApp;

mod common;

/// `multi_staff.gp` (with a drum kit) open, rendered offscreen when `gpu`.
fn open_song(gpu: bool) -> Harness<'static, GuitarScoreApp> {
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let builder = Harness::builder().with_size(egui::vec2(1000.0, 760.0));
    let builder = if gpu { builder.wgpu() } else { builder };
    let mut harness = builder.build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file)));
    settle(&mut harness);
    harness
}

/// Runs frames until the app's background work (opening, building the link) is done.
fn settle(harness: &mut Harness<'static, GuitarScoreApp>) {
    // Stepped, not run: the window's spinner repaints while a link is made.
    let started = Instant::now();
    harness.run_steps(2);
    while harness.state().is_busy() {
        assert!(started.elapsed() < Duration::from_secs(30), "timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(3);
}

/// Opens File › Export › Share Link… and waits for the link.
fn open_share_window(harness: &mut Harness<'static, GuitarScoreApp>) {
    harness.get_by_label("File").click();
    harness.run_steps(2);
    harness.get_by_label("Export").hover();
    harness.run_steps(2);
    harness.get_by_label("Share Link…").click();
    settle(harness);
}

#[test]
fn the_quick_choices_tick_the_track_rows_and_the_link_is_made_again() {
    let mut harness = open_song(false);
    open_share_window(&mut harness);
    assert!(
        harness.query_by_label_contains("Include track ").is_none(),
        "every track at first"
    );
    harness.get_by_label("No drums").click();
    settle(&mut harness);
    assert!(
        harness.query_by_label_contains("Include track ").is_some(),
        "the drum kit's row is left out"
    );
    harness.get_by_label("All").click();
    settle(&mut harness);
    assert!(harness.query_by_label_contains("Include track ").is_none());
    assert!(harness.query_by_label("Copy the link").is_some());
}

#[test]
fn the_share_window_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let mut harness = open_song(true);
    open_share_window(&mut harness);
    harness.snapshot("share_link");
}
