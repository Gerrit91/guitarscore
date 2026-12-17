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

/// A primary click at `pos`, the pointer staying there (as a person's click).
fn click_at(harness: &mut Harness<'static, GuitarScoreApp>, pos: egui::Pos2) {
    harness.hover_at(pos);
    harness.run();
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run();
    }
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
    harness.get_by_label_contains("No conflicts");
    harness.get_by_label("Conflicts (0)");
    // Both changes are listed as merged by themselves, each from its side.
    harness.get_by_label("Merged by themselves (2)");
    let auto = &info.auto;
    assert_eq!(auto.len(), 2, "{auto:?}");
    assert!(auto[0].starts_with("Mine Notes Bar 1"), "{auto:?}");
    assert!(auto[1].starts_with("Theirs Notes Bar 3"), "{auto:?}");
    // Choosing one shows its bar and where it came from.
    harness.get_by_label_contains("Notes Bar 3").click();
    harness.run();
    harness.get_by_label_contains("Taken from theirs");
    harness.get_by_label("Result bar preview");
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
fn a_conflict_is_taken_from_either_side_and_saved() {
    let (base, mine, theirs, out, dir) = merge_files("conflict", true);
    let mut harness = merge_harness(base, mine, theirs, out.clone());
    assert!(harness.state().is_merge_tab());
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.conflicts.len(), 1);
    assert_eq!(info.conflicts[0].kind, gscore_model::ConflictKind::Beat);
    assert_eq!(info.choices, [Choice::Mine]);
    harness.get_by_label("Merge bar 1: 1 conflict(s)");
    harness.get_by_label("Result bar preview");
    // A click on the framed beat in theirs' bar takes theirs: the merged song changes.
    let theirs = harness.get_by_label("Theirs bar preview").rect();
    let mut x = theirs.left() + 4.0;
    while x < theirs.right() && harness.state().merge_info().unwrap().choices == [Choice::Mine] {
        click_at(&mut harness, egui::pos2(x, theirs.center().y));
        x += 4.0;
    }
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.choices, [Choice::Theirs]);
    let song = harness.state().document().unwrap().song();
    assert!(
        has_fret(song, 0, 9),
        "theirs' fret is now in the merged song"
    );
    // The Left key takes mine again (mine is drawn on the left).
    harness.key_press(egui::Key::ArrowLeft);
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

    // Save waits until the conflict is decided ...
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    wait_until_idle(&mut harness);
    assert!(
        harness.state().document().unwrap().is_dirty(),
        "not saved yet"
    );
    assert_eq!(harness.state().merge_info().unwrap().decided, [false]);
    harness.get_by_label_contains("Mine for conflict 0").click();
    harness.run();
    assert_eq!(harness.state().merge_info().unwrap().decided, [true]);
    // ... and once saved, it closes without a question ...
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
fn a_change_merged_by_itself_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    // A conflict in bar 1, and theirs alone changed bar 3.
    let (base, mine, theirs, out, dir) = merge_files("auto-snapshot", true);
    let mut theirs_song = load(&theirs);
    edit_fret(&mut theirs_song, 2, 7);
    write_song(&theirs, &theirs_song);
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
    // F8 steps on from the conflict to the change.
    harness.key_press(egui::Key::F8);
    wait_until_idle(&mut harness);
    harness.get_by_label_contains("Taken from theirs");
    harness.snapshot("merge_auto");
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

#[test]
fn the_keys_step_through_the_conflicts_and_take_a_side() {
    // Two conflicting bars: bar 1 and bar 3 changed differently on both sides.
    let (base, mine, theirs, out, dir) = merge_files("keys", true);
    let mut mine_song = load(&mine);
    edit_fret(&mut mine_song, 2, 4);
    write_song(&mine, &mine_song);
    let mut theirs_song = load(&theirs);
    edit_fret(&mut theirs_song, 2, 8);
    write_song(&theirs, &theirs_song);
    let mut harness = merge_harness(base, mine, theirs, out);
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.conflicts.len(), 2);
    assert_eq!((info.chosen, info.selected_bar), (0, 0));
    harness.get_by_label_contains("Beat Bar 1");
    harness.get_by_label_contains("Beat Bar 3");

    // Down chooses the next conflict (and its bar); Right takes theirs there.
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!((info.chosen, info.selected_bar), (1, 2));
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.choices, [Choice::Mine, Choice::Theirs]);
    assert!(has_fret(harness.state().document().unwrap().song(), 2, 8));

    // Down at the last row stays; F8 goes round to the first.
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    assert_eq!(harness.state().merge_info().unwrap().chosen, 1);
    harness.key_press(egui::Key::F8);
    harness.run();
    assert_eq!(harness.state().merge_info().unwrap().chosen, 0);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_grid_scrolls_to_the_chosen_conflict_in_a_long_song() {
    // A song of 90 bars, both sides changing bar 80 differently.
    let dir = temp_dir("long");
    let paths: Vec<PathBuf> = ["base.gp", "mine.gp", "theirs.gp", "merged.gp"]
        .iter()
        .map(|name| dir.join(name))
        .collect();
    let mut base = load(&testdata("basic/ornaments.gp"));
    while base.measure_count() < 90 {
        let end = MeasureIndex::new(base.measure_count());
        let _ = base.insert_measure(end).unwrap();
    }
    write_song(&paths[0], &base);
    let mut mine = base.clone();
    edit_fret(&mut mine, 79, 5);
    write_song(&paths[1], &mine);
    let mut theirs = base.clone();
    edit_fret(&mut theirs, 79, 9);
    write_song(&paths[2], &theirs);
    let mut harness = merge_harness(
        paths[0].clone(),
        paths[1].clone(),
        paths[2].clone(),
        paths[3].clone(),
    );
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.selected_bar, 79);
    // Bar 80's column (200 points of track names, then 30 per bar) is on screen: the
    // grid scrolled to it.
    let column = 200.0 + 79.0 * 30.0 - info.grid_scroll;
    assert!(
        column > 200.0 && column + 30.0 < 1200.0,
        "bar 80 at x {column} (scrolled {})",
        info.grid_scroll
    );
    std::fs::remove_dir_all(dir).ok();
}

/// Types `text` as a keyboard does: the key, then the text.
fn type_text(harness: &mut Harness<'static, GuitarScoreApp>, text: &str) {
    harness.event(egui::Event::Key {
        key: egui::Key::from_name(text).expect("a key for the character"),
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    });
    harness.event(egui::Event::Text(text.to_owned()));
    harness.run();
}

#[test]
fn a_conflicting_bar_can_be_edited_into_an_own_version() {
    let (base, mine, theirs, out, dir) = merge_files("own", true);
    let mut harness = merge_harness(base, mine, theirs, out);

    // Edit bar opens the bar alone, editable, under the banner; Discard changes nothing.
    harness.get_by_label("Edit bar").click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert!(info.editing);
    let document = harness.state().document().unwrap();
    assert!(!document.is_read_only());
    assert_eq!(document.song().measure_count(), 1);
    assert_eq!(document.song().track_count(), 1);
    harness.get_by_label("Discard").click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert!(!info.editing);
    assert_eq!(info.own, [false]);
    assert!(has_fret(harness.state().document().unwrap().song(), 0, 5));

    // An edit saved with the Save key becomes the conflict's own version.
    harness.get_by_label("Edit bar").click();
    harness.run();
    type_text(&mut harness, "7");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert!(!info.editing, "back in the merge view");
    assert_eq!(info.own, [true]);
    let song = harness.state().document().unwrap().song();
    assert!(has_fret(song, 0, 7), "the own version is in the result");
    assert!(
        harness.state().document().unwrap().is_merge_result(),
        "the merged file was not written by that Save"
    );
    harness.get_by_label("Own version");

    // Taking a side drops it again.
    harness
        .get_by_label_contains("Theirs for conflict 0")
        .click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.own, [false]);
    assert!(has_fret(harness.state().document().unwrap().song(), 0, 9));

    // Closing the tab during an edit keeps the edit and asks about the merge.
    harness.get_by_label("Edit bar").click();
    harness.run();
    type_text(&mut harness, "3");
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::W);
    harness.run();
    assert!(harness.state().has_dialog());
    harness.get_by_label("Cancel").click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert!(!info.editing);
    assert_eq!(info.own, [true]);
    assert!(has_fret(harness.state().document().unwrap().song(), 0, 3));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn editing_a_bar_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let (base, mine, theirs, out, dir) = merge_files("edit-snapshot", true);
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
    harness.get_by_label("Edit bar").click();
    harness.run();
    wait_until_idle(&mut harness);
    harness.snapshot("merge_edit");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn conflicts_start_open_and_decisions_can_be_undone() {
    // Two conflicting bars: bar 1 and bar 3.
    let (base, mine, theirs, out, dir) = merge_files("decide", true);
    let mut mine_song = load(&mine);
    edit_fret(&mut mine_song, 2, 4);
    write_song(&mine, &mine_song);
    let mut theirs_song = load(&theirs);
    edit_fret(&mut theirs_song, 2, 8);
    write_song(&theirs, &theirs_song);
    let mut harness = merge_harness(base, mine, theirs, out);
    let decided =
        |harness: &Harness<'static, GuitarScoreApp>| harness.state().merge_info().unwrap().decided;
    assert_eq!(decided(&harness), [false, false]);
    harness.get_by_label("2 conflicts to decide");

    // The first taken from theirs, the rest from mine.
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    assert_eq!(decided(&harness), [true, false]);
    harness.get_by_label("Mine for the rest").click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.decided, [true, true]);
    assert_eq!(info.choices, [Choice::Theirs, Choice::Mine]);
    harness.get_by_label("All 2 conflicts decided: ready to save");

    // Undo goes back a decision at a time; Redo does it again.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(decided(&harness), [true, false]);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(decided(&harness), [false, false]);
    assert!(has_fret(harness.state().document().unwrap().song(), 0, 5));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.decided, [true, false]);
    assert!(has_fret(harness.state().document().unwrap().song(), 0, 9));
    std::fs::remove_dir_all(dir).ok();
}
