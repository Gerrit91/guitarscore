//! The Share Link window: what a link carries, its size and the messengers it fits.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{self, Queryable};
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
    // Export opens its page in the File menu's panel.
    harness.get_by_label("Export").click();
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
    let payload = "Example-link_0123456789".repeat(14);
    let url = format!("https://gerrit91.github.io/guitarscore/#s={payload}");
    harness.state_mut().show_made_link(&url);
    harness.run_steps(2);
    harness.snapshot("share_link");
}

/// The README's example link opens `multi_staff.gp`: a share format or dictionary change
/// that would break it fails here first.
#[test]
fn the_readme_example_link_opens_the_example_song() {
    let readme =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../README.md"))
            .expect("the README");
    let links: Vec<&str> = readme
        .split(['"', '(', ')'])
        .filter(|part| part.starts_with("https://gerrit91.github.io/guitarscore/#s="))
        .collect();
    assert!(links.len() >= 2, "{links:?}");
    let file =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/multi_staff.gp");
    let example = gscore_io::import_guitar_pro_from_bytes(&std::fs::read(file).unwrap())
        .unwrap()
        .song;
    for link in links {
        let payload = link.split("#s=").nth(1).unwrap();
        let bytes = base64_url(payload).expect("base64");
        let song = gscore_io::import_shared_bytes(&bytes)
            .expect("it opens")
            .song;
        assert_eq!(song.title(), example.title());
        assert_eq!(song.track_count(), example.track_count());
        assert_eq!(song.measure_count(), example.measure_count());
    }
}

/// `text` decoded from unpadded URL-safe base64; `None` for a character outside it.
fn base64_url(text: &str) -> Option<Vec<u8>> {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut bits = 0_u32;
    let mut count = 0;
    let mut bytes = Vec::new();
    for character in text.bytes() {
        let value = ALPHABET.iter().position(|&a| a == character)? as u32;
        bits = (bits << 6) | value;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(bytes)
}

/// Gives the open song two linked videos, the second one played.
#[allow(clippy::unwrap_used, clippy::expect_used)] // A test helper.
fn link_two_videos(harness: &mut Harness<'static, GuitarScoreApp>) {
    let state = serde_json::json!({
        "rows": true,
        "videos": [
            {"video": "aB3_dE5-gH7", "title": "Studio version"},
            {"video": "zY9_xW8-vU6", "title": "Live", "offset_micros": 2_000_000},
        ],
        "active_video": 1,
        "points": [{"measure": 0, "beat": 0, "media_micros": 1_000_000}],
    });
    harness
        .state_mut()
        .document_mut()
        .unwrap()
        .editor_mut()
        .execute_command(gscore_edit::Command::SetSongMedia {
            state: Some(state.to_string()),
        })
        .unwrap();
    settle(harness);
}

#[test]
fn each_video_can_be_left_out_of_the_link() {
    let mut harness = open_song(false);
    link_two_videos(&mut harness);
    open_share_window(&mut harness);
    let both = link_characters(&harness);
    harness.get_by_label("2. Live").click();
    settle(&mut harness);
    let studio = link_characters(&harness);
    assert!(studio < both, "{studio} < {both}");
    harness.get_by_label("1. Studio version").click();
    settle(&mut harness);
    let none = link_characters(&harness);
    assert!(none < studio, "{none} < {studio}: no video, no sync points");
}

/// The length of the link the window shows.
#[allow(clippy::unwrap_used, clippy::expect_used)] // A test helper.
fn link_characters(harness: &Harness<'static, GuitarScoreApp>) -> usize {
    let label = harness
        .query_all_by(|node| {
            [node.label(), node.value()]
                .into_iter()
                .flatten()
                .any(|text| text.ends_with(" characters"))
        })
        .find_map(|node| {
            let node = kittest::NodeT::accesskit_node(&node);
            [node.label(), node.value()]
                .into_iter()
                .flatten()
                .find(|text| text.ends_with(" characters"))
        })
        .expect("the link's length");
    label
        .split_whitespace()
        .next()
        .and_then(|count| {
            count
                .replace([',', '.', '\u{202f}', '\u{a0}'], "")
                .parse()
                .ok()
        })
        .expect("a count")
}
