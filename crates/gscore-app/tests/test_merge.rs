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

use gscore_model::testing;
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
    // A queued click only starts its background job on the next frame: process it first,
    // then wait for the job to finish, rather than racing a fixed number of frames.
    loop {
        harness.step();
        if !harness.state().is_busy() {
            break;
        }
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "waiting for the merge timed out"
        );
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
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowLeft);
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
fn the_bare_arrow_keys_fold_a_conflict_and_decide_nothing() {
    let (base, mine, theirs, out, dir) = merge_files("fold-keys", true);
    let mut harness = merge_harness(base, mine, theirs, out);
    let hides = |harness: &Harness<'static, GuitarScoreApp>| {
        harness
            .query_by_label("Hide what each side changed")
            .is_some()
    };
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    assert!(hides(&harness));
    harness.key_press(egui::Key::ArrowLeft);
    harness.run();
    assert!(!hides(&harness));
    harness.get_by_label_contains("1 conflict to decide");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_beats_of_a_bar_are_one_row_that_one_key_decides() {
    let _gpu = common::lock_gpu();
    let dir = temp_dir("beat-row");
    let [base_path, mine_path, theirs_path, out] =
        ["base.gp", "mine.gp", "theirs.gp", "out.gp"].map(|name| dir.join(name));
    let base = load(&testdata("basic/multi_staff.gp"));
    let with = |fret: u8| {
        let mut song = base.clone();
        for beat in [0, 1, 2, 5] {
            let _ = song
                .set_note(
                    BeatPosition {
                        staff: StaffIndex::new(0),
                        track: TrackIndex::new(0),
                        measure: MeasureIndex::new(1),
                        voice: VoiceIndex::new(0),
                        beat: BeatIndex::new(beat),
                    },
                    StringNumber::new(1).unwrap(),
                    Fret::new(fret).unwrap(),
                )
                .unwrap();
        }
        song
    };
    write_song(&base_path, &base);
    write_song(&mine_path, &with(7));
    write_song(&theirs_path, &with(9));
    write_song(&out, &base);
    let mut harness = merge_harness(base_path, mine_path, theirs_path, out);
    let decided =
        |harness: &Harness<'static, GuitarScoreApp>| harness.state().merge_info().unwrap().decided;
    assert_eq!(harness.state().merge_info().unwrap().conflicts.len(), 4);
    harness.get_by_label("1 conflict to decide");
    harness.get_by_label_contains("beats 1-3, 6 Open");
    // One key takes the whole row.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowRight);
    harness.run();
    assert_eq!(decided(&harness), [true; 4]);
    harness.get_by_label_contains("beats 1-3, 6 Theirs");
    harness.snapshot("merge_beats");
    // One step takes it all back.
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    assert_eq!(decided(&harness), [false; 4]);
    std::fs::remove_dir_all(dir).ok();
}

/// `song` with the kick of its drum kit (track 6) sent into the room by `room`, with an EQ.
fn with_kick(song: &Song, room: u8) -> Song {
    use gscore_sound_state::chain_settings::{BlockChoice, BlockSetting, ChainSetting};
    use gscore_sound_state::state::{
        Buses, DrumPartSound, SongState, TrackIdentity, TrackSound, TrackState, encode,
    };
    let mut chain = ChainSetting::default();
    chain.blocks[0] = BlockSetting::of(BlockChoice::Eq);
    let kick = DrumPartSound {
        part: "kick".to_owned(),
        chain,
        level: 127,
        pan: 64,
        muted: false,
        room,
        soloed: false,
    };
    let track = TrackState {
        track: 5,
        identity: TrackIdentity::of(song, 5),
        sound: TrackSound {
            drum_parts: vec![kick],
            ..TrackSound::default()
        },
    };
    let state = SongState::new(vec![track], Buses::default(), Vec::new(), None).unwrap();
    song.clone().with_notes(encode(Vec::new(), Some(&state)))
}

#[test]
fn a_merge_lists_its_rows_in_groups_and_shows_signs_and_drums() {
    let _gpu = common::lock_gpu();
    let dir = temp_dir("groups");
    let [base_path, mine_path, theirs_path, out] =
        ["base.gp", "mine.gp", "theirs.gp", "out.gp"].map(|name| dir.join(name));
    let base = load(&testdata("basic/multi_staff.gp"));
    let color = gscore_model::TrackColor::new(0x0012_3456);
    let with = |section: &str, room: u8| {
        let mut song = with_kick(&base, room);
        let _ = song
            .set_section(MeasureIndex::new(1), section, color)
            .unwrap();
        song
    };
    write_song(&base_path, &base);
    let mut mine = with("Verse", 10);
    // Merged by itself: only mine has it.
    let _ = mine.set_double_bar(MeasureIndex::new(2), true).unwrap();
    write_song(&mine_path, &mine);
    write_song(&theirs_path, &with("Chorus", 40));
    write_song(&out, &base);
    let mut harness = merge_harness(base_path, mine_path, theirs_path, out);
    let shown = |harness: &Harness<'static, GuitarScoreApp>, text: &str| {
        harness.query_all_by_label_contains(text).next().is_some()
    };
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.conflicts.len(), 2, "{:?}", info.conflicts);
    harness.set_size(egui::vec2(1300.0, 1100.0));
    harness.run();
    harness.snapshot("merge_section");

    // The drum kit's settings, part by part.
    harness
        .get_by_label_contains("Merge track row 6")
        .scroll_to_me();
    harness.run_steps(12);
    harness.get_by_label_contains("Merge track row 6").click();
    harness.run();
    assert!(shown(&harness, "Kick") && shown(&harness, "Room send"));
    harness.snapshot("merge_drum_kit");

    // A closed group is passed over by the arrow keys and opened by F8.
    let sound = harness.state().merge_info().unwrap().chosen;
    harness.get_by_label_contains("Sound (1)").click();
    harness.run();
    assert!(!shown(&harness, "sound settings Open"));
    harness.key_press(egui::Key::ArrowUp);
    harness.run();
    assert_ne!(harness.state().merge_info().unwrap().chosen, sound);
    harness.key_press(egui::Key::F8);
    harness.run();
    assert_eq!(harness.state().merge_info().unwrap().chosen, sound);
    assert!(shown(&harness, "sound settings Open"));

    // The double bar merged by itself is framed on mine's side.
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    assert!(shown(&harness, "Taken from mine"));
    harness.snapshot("merge_auto_sign");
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

    // Down chooses the next conflict (and its bar); Ctrl+Right takes theirs there.
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!((info.chosen, info.selected_bar), (1, 2));
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowRight);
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
    // The banner owns Save and Discard: no tab strip and no track panel (song title,
    // track sounds) while a bar of the merge is edited.
    assert!(
        harness
            .query_by(|node| node
                .label()
                .is_some_and(|label| label.starts_with("Tab 1:")))
            .is_none(),
        "no tab strip in a merge bar edit"
    );
    assert!(
        harness.query_by_label("Song tab").is_none()
            && harness.query_by_label("Track tab").is_none(),
        "no track panel in a merge bar edit"
    );
    harness.get_by_label("Discard").click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert!(!info.editing);
    assert_eq!(info.own, [false]);
    assert!(has_fret(harness.state().document().unwrap().song(), 0, 5));
    assert!(
        harness
            .query_by(|node| node
                .label()
                .is_some_and(|label| label.starts_with("Tab 1:")))
            .is_some(),
        "the tab strip is back in the merge view"
    );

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
fn a_removed_bar_conflict_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let (base, mine, theirs, out, dir) = merge_files("removed-snapshot", false);
    let mut mine_song = load(&mine);
    let _ = mine_song.delete_measure(MeasureIndex::new(2)).unwrap();
    write_song(&mine, &mine_song);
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
    harness.snapshot("merge_removed_bar");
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
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowRight);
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

#[test]
fn a_bar_one_side_removed_shows_as_removed() {
    // Theirs changes bar 3; mine removes it.
    let (base, mine, theirs, out, dir) = merge_files("removed-bar", false);
    let mut mine_song = load(&mine);
    let _ = mine_song.delete_measure(MeasureIndex::new(2)).unwrap();
    write_song(&mine, &mine_song);
    let mut harness = merge_harness(base, mine, theirs, out);
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.conflicts.len(), 1, "{:?}", info.conflicts);
    // Where mine's bar would be, it says mine removed it.
    harness.get_by_label("Mine removed this bar");
    // Folded out under the conflict: what each side did to the bar.
    harness.get_by_label("Show what each side changed").click();
    harness.run();
    harness.get_by_label_contains("Bar removed");
    assert!(
        harness
            .query_all_by_label_contains("note added: string 1 fret 7")
            .next()
            .is_some()
            || harness
                .query_all_by_label_contains("fret 7")
                .next()
                .is_some(),
        "theirs' change is listed"
    );
    assert!(harness.query_by_label("No change in this bar").is_none());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_row_of_beats_folds_out_only_its_own_changes_and_stays_open() {
    let dir = temp_dir("beat-fold");
    let base_path = dir.join("base.gp");
    let mine_path = dir.join("mine.gp");
    let theirs_path = dir.join("theirs.gp");
    let out = dir.join("merged.gp");
    let base = load(&testdata("basic/multi_staff.gp"));
    write_song(&base_path, &base);
    let set_fret = |song: &mut Song, measure: usize, beat: usize, fret: u8| {
        let _ = song
            .set_note(
                BeatPosition {
                    staff: StaffIndex::new(0),
                    track: TrackIndex::new(0),
                    measure: MeasureIndex::new(measure),
                    voice: VoiceIndex::new(0),
                    beat: BeatIndex::new(beat),
                },
                StringNumber::new(1).unwrap(),
                Fret::new(fret).unwrap(),
            )
            .unwrap();
    };
    let mut mine = base.clone();
    for (at, fret) in [(0, 6), (1, 7)] {
        set_fret(&mut mine, at, at, fret);
    }
    write_song(&mine_path, &mine);
    let mut theirs = base.clone();
    for (at, fret) in [(0, 8), (1, 9)] {
        set_fret(&mut theirs, at, at, fret);
    }
    write_song(&theirs_path, &theirs);
    let mut harness = merge_harness(base_path, mine_path, theirs_path, out);
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.conflicts.len(), 2, "{:?}", info.conflicts);
    // The arrow opens the details beneath the first row: only its own bar.
    harness
        .query_all_by_label("Show what each side changed")
        .next()
        .expect("the fold arrow")
        .click();
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Mine Beat 1")
            .next()
            .is_some(),
        "the folded changes are shown"
    );
    assert!(
        harness
            .query_all_by_label_contains("Mine Beat 2")
            .next()
            .is_none(),
        "beat 2's changes are not repeated under beat 1"
    );
    // Moving the choice down keeps the unfolded row open and the table in place.
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.chosen, 1);
    assert!(
        harness
            .query_all_by_label_contains("Mine Beat 1")
            .next()
            .is_some(),
        "the unfolded row stays open"
    );
    assert!(
        harness
            .query_by_label("Show what each side changed")
            .is_some()
    );
    // Space opens the chosen row too, and the first row stays open with beat 2 added.
    harness.key_press(egui::Key::Space);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Mine Beat 2")
            .next()
            .is_some(),
        "Space opened the chosen row"
    );
    harness.key_press(egui::Key::Space);
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Mine Beat 2")
            .next()
            .is_none(),
        "Space closed it again"
    );
    assert!(
        harness
            .query_all_by_label_contains("Mine Beat 1")
            .next()
            .is_some(),
        "the first row remains open"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_section_a_side_added_is_listed_with_its_bar() {
    // Both change bar 1's note (a conflict); mine also starts a section there.
    let (base, mine, theirs, out, dir) = merge_files("section", true);
    let mut mine_song = load(&mine);
    let _ = mine_song
        .set_section(
            MeasureIndex::new(0),
            "Chorus",
            gscore_model::TrackColor::new(0xE0_40_40),
        )
        .unwrap();
    write_song(&mine, &mine_song);
    let harness = merge_harness(base, mine, theirs, out);
    let info = harness.state().merge_info().unwrap();
    assert!(
        info.auto
            .iter()
            .any(|row| row.contains("Bar 1") && row.contains("section")),
        "{:?}",
        info.auto
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn conflicting_lyrics_show_each_sides_lines() {
    // Bar 1's note is a conflict too (merge_files); the lyrics differ on both sides.
    let (base, mine, theirs, out, dir) = merge_files("lyrics", true);
    for (path, text) in [(&mine, "Mine sings this"), (&theirs, "Theirs sings that")] {
        let mut song = load(path);
        let _ = song
            .set_lyric_line(song.lyric_track(), 0, MeasureIndex::new(0), text)
            .unwrap();
        write_song(path, &song);
    }
    let mut harness = merge_harness(base, mine, theirs, out);
    let info = harness.state().merge_info().unwrap();
    let lyrics = info
        .conflicts
        .iter()
        .position(|conflict| conflict.location.ends_with("lyrics"))
        .unwrap_or_else(|| panic!("a lyrics conflict: {:?}", info.conflicts));
    // Its row in the Conflicts panel.
    harness
        .query_by(|node| {
            node.label().is_some_and(|label| {
                label.to_lowercase().contains("lyrics") && label.ends_with("Open")
            })
        })
        .expect("the lyrics row")
        .click();
    harness.run();
    // Both sides' lines, each under its box, above each side's bar at the first bar
    // where the syllables differ.
    harness.get_by_label_contains("Mine sings this");
    harness.get_by_label_contains("Theirs sings that");
    harness.get_by_label("Mine bar preview");
    harness.get_by_label("Theirs bar preview");
    harness.get_by_label("Result bar preview");
    harness
        .get_by_label_contains(&format!("Theirs for conflict {lyrics}"))
        .click();
    harness.run();
    assert!(harness.state().merge_info().unwrap().decided[lyrics]);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn layout_changes_are_listed_among_merge_changes_by_themselves() {
    let (base, mine, theirs, out, dir) = merge_files("layout-auto", false);
    let mut mine_song = load(&mine);
    let mut setup = mine_song.page_setup();
    setup.width_mm = 216;
    setup.height_mm = 279;
    let _ = mine_song.set_page_setup(setup).unwrap();
    write_song(&mine, &mine_song);
    let mut theirs_song = load(&theirs);
    let _ = theirs_song
        .set_bars_per_system(TrackIndex::new(0), Some(2))
        .unwrap();
    write_song(&theirs, &theirs_song);
    let harness = merge_harness(base, mine, theirs, out);
    let info = harness.state().merge_info().unwrap();
    assert!(
        info.auto
            .iter()
            .any(|row| row.starts_with("Mine Layout Layout")),
        "{:?}",
        info.auto
    );
    assert!(
        info.auto
            .iter()
            .any(|row| row.starts_with("Theirs Layout Layout")),
        "{:?}",
        info.auto
    );
    let merged = harness.state().document().unwrap().song();
    assert_eq!(merged.page_setup().width_mm, 216);
    assert_eq!(merged.page_setup().height_mm, 279);
    assert_eq!(
        merged
            .track(TrackIndex::new(0))
            .map(|track| track.bars_per_system()),
        Some(Some(2))
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_conflict_without_a_track_always_shows_the_first_track() {
    let dir = temp_dir("stable-track");
    let base = dir.join("base.gp");
    let mine = dir.join("mine.gp");
    let theirs = dir.join("theirs.gp");
    let out = dir.join("merged.gp");
    std::fs::copy(testdata("basic/multi_staff.gp"), &base).unwrap();
    let base_song = load(&base);
    for (path, tempo) in [(&mine, 140), (&theirs, 160)] {
        let mut side = base_song.clone();
        let _ = side.set_measure_tempo(MeasureIndex::new(1), tempo).unwrap();
        write_song(path, &side);
    }
    std::fs::copy(&base, &out).unwrap();
    let mut harness = merge_harness(base, mine, theirs, out);
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.conflicts.len(), 1, "{:?}", info.conflicts);
    assert_eq!(info.conflicts[0].track, None);
    harness
        .get_by_label("Merge track row 2: Rhythm Guitar")
        .click();
    harness.run();
    assert_eq!(harness.state().merge_info().unwrap().selected_track, 1);
    // Choosing the conflict again brings the first track back (the next row at the end
    // stays on it and selects it anew).
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.selected_track, 0);
    assert_eq!(info.selected_bar, 1);
    harness.get_by_label("Mine bar preview");
    harness.get_by_label("Theirs bar preview");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_conflict_without_a_track_previews_the_first_track_with_notes_in_that_bar() {
    let dir = temp_dir("notes-track");
    let base_path = dir.join("base.gp");
    let mine_path = dir.join("mine.gp");
    let theirs_path = dir.join("theirs.gp");
    let out = dir.join("merged.gp");
    let mut base = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 2).unwrap();
    let _ = base
        .set_note(
            BeatPosition {
                staff: StaffIndex::new(0),
                track: TrackIndex::new(1),
                measure: MeasureIndex::new(1),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            },
            StringNumber::new(1).unwrap(),
            Fret::new(5).unwrap(),
        )
        .unwrap();
    write_song(&base_path, &base);
    for (path, tempo) in [(&mine_path, 140), (&theirs_path, 160)] {
        let mut side = base.clone();
        let _ = side.set_measure_tempo(MeasureIndex::new(1), tempo).unwrap();
        write_song(path, &side);
    }
    let harness = merge_harness(base_path, mine_path, theirs_path, out);
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.conflicts.len(), 1, "{:?}", info.conflicts);
    assert_eq!(info.conflicts[0].track, None);
    assert_eq!(
        info.selected_track, 1,
        "track 1 rests in that bar; track 2 has the note"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_line_layout_conflict_shows_each_sides_lines_and_first_page() {
    let (base, mine, theirs, out, dir) = merge_files("line-layout", true);
    for (path, bars) in [(&mine, 4), (&theirs, 2)] {
        let mut song = load(path);
        let _ = song
            .set_bars_per_system(TrackIndex::new(0), Some(bars))
            .unwrap();
        write_song(path, &song);
    }
    let mut harness = merge_harness(base, mine, theirs, out);
    harness
        .query_by(|node| {
            node.label().is_some_and(|label| {
                label.to_lowercase().contains("bars per line") && label.ends_with("Open")
            })
        })
        .expect("the bars per line row")
        .click();
    harness.run();
    harness.get_by_label("at most 4 bars per line");
    harness.get_by_label("at most 2 bars per line");
    assert!(
        harness
            .query_by(|node| node.label().is_some_and(|label| {
                label.starts_with("Layout ") && label.contains("bars per line")
            }))
            .is_some(),
        "the conflict row says Layout"
    );
    // Both start their first line alike: the page shown is where the lines part.
    harness.get_by_label("Mine page 1");
    harness.get_by_label("Theirs page 1");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_line_break_conflict_shows_the_page_with_its_bar_not_bars() {
    let _gpu = common::lock_gpu();
    let (base, mine, theirs, out, dir) = merge_files("line-break", false);
    // Enough bars for several pages; mine and theirs break differently at bar 230.
    let mut song = load(&base);
    while song.measure_count() < 240 {
        let _ = song
            .insert_measure(MeasureIndex::new(song.measure_count()))
            .unwrap();
    }
    write_song(&base, &song);
    std::fs::copy(&base, &out).unwrap();
    for (path, kind) in [
        (&mine, gscore_model::SystemBreak::Line),
        (&theirs, gscore_model::SystemBreak::Page),
    ] {
        let mut side = song.clone();
        let _ = side
            .set_system_break(TrackIndex::new(0), MeasureIndex::new(229), kind)
            .unwrap();
        write_song(path, &side);
    }
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 900.0))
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
    harness
        .query_by(|node| {
            node.label().is_some_and(|label| {
                label.to_lowercase().contains("line break") && label.ends_with("Open")
            })
        })
        .expect("the line break row")
        .click();
    harness.run();
    harness.get_by_label("a new line starts at this bar");
    harness.get_by_label("a new page starts at this bar");
    // Layout changes are marked Layout in the merge view as in the diff view.
    assert!(
        harness
            .query_by(|node| node.label().is_some_and(|label| {
                label.starts_with("Layout ") && label.contains("line break")
            }))
            .is_some(),
        "the conflict row says Layout"
    );
    // The page with bar 230 on each side, not the first page.
    for side in ["Mine", "Theirs"] {
        assert!(
            harness
                .query_by(|node| node
                    .label()
                    .is_some_and(|label| label.starts_with(&format!("{side} page "))))
                .is_some()
        );
        assert!(harness.query_by_label(&format!("{side} page 1")).is_none());
    }
    // No bars side by side: they would look alike.
    assert!(harness.query_by_label("Result bar preview").is_none());
    harness.snapshot("merge_line_break");
    std::fs::remove_dir_all(dir).ok();
}
