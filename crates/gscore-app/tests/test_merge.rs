//! The app's merge view (M29 step 3), driven headlessly: opening `--merge`/`--merge-tool`,
//! conflict markers and choices, Take my bar, read-only guard and saving with a backup.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::arithmetic_side_effects,
    unused_crate_dependencies
)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::GuitarScoreApp;
mod common;

use gscore_model::{
    BeatIndex, BeatPosition, Choice, Fret, MeasureIndex, Song, StaffIndex, StringNumber,
    TrackIndex, VoiceIndex,
};

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

fn temp_dir(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let dir = std::env::temp_dir().join(format!(
        "gscore-app-merge-{name}-{}-{nanos}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn load(path: &PathBuf) -> Song {
    let bytes = std::fs::read(path).unwrap();
    gscore_io::import_guitar_pro_from_bytes(&bytes)
        .unwrap()
        .song
}

fn write_song(path: &PathBuf, song: &Song) {
    let bytes = gscore_io::export_to_bytes(song, gscore_io::FileFormat::Gp).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn edit_fret(song: &mut Song, measure: usize, fret: u8) {
    let _ = song
        .set_note(
            BeatPosition {
                staff: StaffIndex::new(0),
                track: TrackIndex::new(0),
                measure: MeasureIndex::new(measure),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            },
            StringNumber::new(1).unwrap(),
            Fret::new(fret).unwrap(),
        )
        .unwrap();
}

fn has_fret(song: &Song, measure: usize, fret: u8) -> bool {
    let Some(track) = song.track(TrackIndex::new(0)) else {
        return false;
    };
    let Some(measure) = track.measure(MeasureIndex::new(measure)) else {
        return false;
    };
    measure.voices().any(|voice| {
        voice.beats().any(|beat| {
            beat.notes()
                .any(|note| note.fret().map(Fret::get) == Ok(fret))
        })
    })
}

/// Base, mine and theirs files, and an output path that already holds the base (so a
/// backup is expected when saving).
fn merge_files(name: &str, conflict: bool) -> (PathBuf, PathBuf, PathBuf, PathBuf, PathBuf) {
    let dir = temp_dir(name);
    let base_path = dir.join("base.gp");
    let mine_path = dir.join("mine.gp");
    let theirs_path = dir.join("theirs.gp");
    let out_path = dir.join("merged.gp");
    std::fs::copy(testdata("basic/ornaments.gp"), &base_path).unwrap();
    let base = load(&base_path);
    let mut mine = base.clone();
    edit_fret(&mut mine, 0, 5);
    write_song(&mine_path, &mine);
    let mut theirs = base.clone();
    if conflict {
        edit_fret(&mut theirs, 0, 9);
    } else {
        edit_fret(&mut theirs, 2, 7);
    }
    write_song(&theirs_path, &theirs);
    std::fs::copy(&base_path, &out_path).unwrap();
    (base_path, mine_path, theirs_path, out_path, dir)
}

fn wait_until_idle(harness: &mut Harness<'static, GuitarScoreApp>) {
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "opening the merge timed out"
        );
        harness.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(60);
}

fn merge_harness(
    base: PathBuf,
    mine: PathBuf,
    theirs: PathBuf,
    out: PathBuf,
) -> Harness<'static, GuitarScoreApp> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .build_eframe(move |cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.open_merge(
                base.clone(),
                mine.clone(),
                theirs.clone(),
                out.clone(),
                &cc.egui_ctx,
            );
            app
        });
    wait_until_idle(&mut harness);
    harness
}

#[test]
fn a_clean_merge_opens_shows_both_changes_and_saves() {
    let (base, mine, theirs, out, dir) = merge_files("clean", false);
    let mut harness = merge_harness(base, mine, theirs, out.clone());
    assert!(harness.state().is_merge_tab());
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.title, "Merge: merged.gp");
    assert!(info.conflicts.is_empty());
    harness.get_by_label("Merge grid");
    harness.get_by_label("Merge bar preview");
    assert!(
        harness
            .query_all_by_label_contains("No conflicts")
            .next()
            .is_some()
    );
    assert!(
        harness
            .query_all_by_label_contains("Conflicts")
            .next()
            .is_some()
    );
    // Nothing of the merge is saved yet.
    assert!(harness.state().document().unwrap().is_dirty());
    harness.get_by_label_contains("Save merged file").click();
    wait_until_idle(&mut harness);
    assert!(
        harness
            .state()
            .status()
            .is_some_and(|status| status.starts_with("Saved merged.gp")),
        "status: {:?}",
        harness.state().status()
    );
    assert!(!harness.state().document().unwrap().is_dirty());
    let song = load(&out);
    assert!(has_fret(&song, 0, 5));
    assert!(has_fret(&song, 2, 7));
    // The output held a file another program wrote (the test file): it was backed up.
    assert!(dir.join("merged.gp.bak").exists());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_conflict_can_be_resolved_to_theirs_take_my_bar_and_saved() {
    let (base, mine, theirs, out, dir) = merge_files("conflict", true);
    let mut harness = merge_harness(base, mine, theirs, out.clone());
    assert!(harness.state().is_merge_tab());
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.conflicts.len(), 1);
    assert_eq!(info.conflicts[0].kind, gscore_model::ConflictKind::Beat);
    assert_eq!(info.choices, [Choice::Mine]);
    harness.get_by_label("Merge bar 1: 1 conflict(s)");
    harness.get_by_label("Merge bar preview");
    // Choose Theirs for the conflict: the merged song changes and saving writes it.
    harness
        .get_by_label_contains("Theirs for conflict 0")
        .click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.choices, [Choice::Theirs]);
    let song = harness.state().document().unwrap().song();
    assert!(
        has_fret(song, 0, 9),
        "theirs' fret is now in the merged song"
    );
    // Take my bar returns to mine's version.
    let take_mine = harness
        .query_all_by_label("Take my bar")
        .next()
        .expect("Take my bar");
    take_mine.click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.choices, [Choice::Mine]);
    let song = harness.state().document().unwrap().song();
    assert!(has_fret(song, 0, 5), "mine's fret is back");
    // Choose Theirs again and save; the old output is backed up.
    harness
        .get_by_label_contains("Theirs for conflict 0")
        .click();
    harness.run();
    harness.get_by_label_contains("Save merged file").click();
    wait_until_idle(&mut harness);
    let saved = load(&out);
    assert!(has_fret(&saved, 0, 9));
    let backup = dir.join("merged.gp.bak");
    assert!(backup.exists());
    assert_eq!(
        std::fs::read(&backup).unwrap(),
        std::fs::read(testdata("basic/ornaments.gp")).unwrap(),
        "the backup holds the file replaced by the save"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn closing_an_unsaved_merge_asks_first() {
    let (base, mine, theirs, out, dir) = merge_files("close", true);
    let mut harness = merge_harness(base, mine, theirs, out.clone());
    // A fresh merge is not saved anywhere yet: closing asks, Cancel keeps it.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    harness.run();
    assert!(harness.state().has_dialog());
    harness.get_by_label("Cancel").click();
    harness.run();
    assert_eq!(harness.state().tab_count(), 1);

    // Saved, it closes without a question ...
    harness.get_by_label_contains("Save merged file").click();
    wait_until_idle(&mut harness);
    assert!(!harness.state().document().unwrap().is_dirty());
    // ... until a new choice changes the merged song again.
    harness
        .get_by_label_contains("Theirs for conflict 0")
        .click();
    harness.run();
    assert!(harness.state().document().unwrap().is_dirty());
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    harness.run();
    assert!(harness.state().has_dialog());

    // Saving from the question writes the choice, then closes the tab.
    harness.get_by_label("Save").click();
    wait_until_idle(&mut harness);
    assert_eq!(harness.state().tab_count(), 0);
    assert!(has_fret(&load(&out), 0, 9));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_merge_view_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let (base, mine, theirs, out, dir) = merge_files("snapshot", true);
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .wgpu()
        .build_eframe(move |cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.open_merge(
                base.clone(),
                mine.clone(),
                theirs.clone(),
                out.clone(),
                &cc.egui_ctx,
            );
            app
        });
    wait_until_idle(&mut harness);
    harness.snapshot("merge_view");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_merge_tab_is_read_only_for_editing_keys() {
    let (base, mine, theirs, out, dir) = merge_files("readonly", false);
    let mut harness = merge_harness(base, mine, theirs, out);
    let before = harness.state().document().unwrap().editor().revision();
    for key in [
        egui::Key::Num5,
        egui::Key::Insert,
        egui::Key::Delete,
        egui::Key::Space,
    ] {
        harness.key_press(key);
        harness.run();
    }
    let document = harness.state().document().unwrap();
    assert_eq!(document.editor().revision(), before);
    assert!(document.is_read_only());
    assert!(harness.state().is_merge_tab());
    std::fs::remove_dir_all(dir).ok();
}
