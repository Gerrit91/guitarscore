//! The app's diff view (M29 step 2), driven headlessly: opening a diff, the grid, the
//! read-only guard, change navigation, the sound panel and a snapshot.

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
use egui_kittest::kittest::{NodeT as _, Queryable};
use gscore_app::{GuitarScoreApp, Keymap, ThemeChoice};
use gscore_model::{
    BeatIndex, BeatPosition, Fret, MeasureIndex, Song, StaffIndex, StringNumber, SystemBreak,
    TrackIndex, VoiceIndex,
};
use gscore_sound_state::chain_settings::{BlockChoice, BlockSetting, ChainSetting, Tone};
use gscore_sound_state::settings::{PresetTone, StringSound};
use gscore_sound_state::state::{Buses, SongState, TrackIdentity, TrackSound, TrackState, encode};

mod common;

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
        "gscore-app-diff-{name}-{}-{nanos}-{n}",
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
    let bytes = gscore_io::export_to_bytes(song, gscore_session::FileFormat::Gp).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A test pair from `multi_staff.gp`: one changed bar, one inserted bar, one removed bar
/// and an Amp added to the new song's first track.
fn diff_pair(name: &str) -> (PathBuf, PathBuf, PathBuf) {
    let dir = temp_dir(name);
    let old_path = dir.join("old.gp");
    let new_path = dir.join("new.gp");
    let old = load(&testdata("basic/multi_staff.gp"));
    write_song(&old_path, &old);
    let mut new = old.clone();
    let _ = new
        .set_note(
            BeatPosition {
                staff: StaffIndex::new(0),
                track: TrackIndex::new(0),
                measure: MeasureIndex::new(2),
                voice: VoiceIndex::new(0),
                beat: BeatIndex::new(0),
            },
            StringNumber::new(1).unwrap(),
            Fret::new(5).unwrap(),
        )
        .unwrap();
    let _ = new.insert_measure(MeasureIndex::new(4)).unwrap();
    let _ = new.delete_measure(MeasureIndex::new(10)).unwrap();
    let mut amp = BlockSetting::of(BlockChoice::Amp);
    amp.drive = 0.6;
    let mut chain = ChainSetting::default();
    if let Some(first) = chain.blocks.first_mut() {
        *first = amp;
    }
    let tone = Tone {
        kind: gscore_play::StringKind::Steel,
        sound: StringSound::from(gscore_guitar::GuitarModel::Steel.strings()),
        chain,
    };
    let state = SongState::new(
        vec![TrackState {
            track: 0,
            identity: TrackIdentity::of(&new, 0),
            sound: TrackSound {
                tone: Some(PresetTone::of(25, &tone)),
                ..TrackSound::default()
            },
        }],
        Buses::default(),
        Vec::new(),
        None,
    )
    .unwrap();
    let notes: Vec<String> = new
        .notes()
        .filter(|line| !line.trim_start().starts_with("::GS"))
        .map(str::to_owned)
        .collect();
    let new = new.with_notes(encode(notes, Some(&state)));
    write_song(&new_path, &new);
    (old_path, new_path, dir)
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
            "waiting for the diff timed out"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    harness.run_steps(60);
}

fn diff_harness(
    old: PathBuf,
    new: PathBuf,
    labels: Option<(String, String)>,
    dark: bool,
    gpu: bool,
    keymap: Keymap,
) -> Harness<'static, GuitarScoreApp> {
    let builder = Harness::builder().with_size(egui::vec2(1200.0, 800.0));
    let builder = if gpu { builder.wgpu() } else { builder };
    let mut harness = builder.build_eframe(move |cc| {
        let mut app = GuitarScoreApp::with_keymap(&cc.egui_ctx, None, keymap);
        app.view_mut().theme = if dark {
            ThemeChoice::Dark
        } else {
            ThemeChoice::Light
        };
        app.open_diff(old.clone(), new.clone(), labels.clone(), &cc.egui_ctx);
        app
    });
    wait_until_idle(&mut harness);
    harness
}

#[test]
fn opening_a_diff_shows_the_grid_chosen_bar_and_sound_panel() {
    let (old, new, dir) = diff_pair("open");
    let mut harness = diff_harness(
        old,
        new,
        Some(("Before".to_owned(), "After".to_owned())),
        false,
        false,
        Keymap::default(),
    );
    assert!(harness.state().is_diff_tab());
    let info = harness.state().diff_info().unwrap();
    assert_eq!(info.title, "Diff: Before vs After");
    assert_eq!(info.labels, ("Before".to_owned(), "After".to_owned()));
    assert!(
        info.changed_bars >= 3,
        "changed bars: {}",
        info.changed_bars
    );
    assert!(info.summary.contains("bar"), "{}", info.summary);
    assert!(info.summary.contains("sound changed"), "{}", info.summary);
    // GitHub-style counts of the change lines: the changed bar's added note, the inserted
    // bar's lines, the removed bar's, the sound and track lines.
    assert_eq!(info.counts, "+12 \u{2212}3");
    assert!(!info.summary.contains("inserted"), "{}", info.summary);
    let document = harness.state().document().unwrap();
    assert!(document.is_read_only());
    assert!(!document.is_dirty());
    // The grid, the bar preview and the sound panel are on screen.
    harness.get_by_label("Diff grid");
    harness.get_by_label_contains("Old \u{2014} Before");
    harness.get_by_label_contains("New \u{2014} After");
    // The sound change is a row of the Changes panel; choosing it shows the chain old and
    // new, with the added Amp.
    harness.get_by_label_contains("Sound Track 1").click();
    harness.run();
    assert!(
        harness
            .query_all_by_label_contains("Place 1 \u{00b7} Amp added")
            .next()
            .is_some(),
        "the added Amp is in the sound view"
    );
    assert!(
        harness
            .query_all_by_label_contains("Changed")
            .next()
            .is_some()
            || harness
                .query_all_by_label_contains("changed")
                .next()
                .is_some(),
        "the changed bar is marked"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_diff_tab_is_read_only() {
    let (old, new, dir) = diff_pair("readonly");
    let mut harness = diff_harness(old, new, None, false, false, Keymap::default());
    let before = harness.state().document().unwrap().editor().revision();
    // Editing keys, undo, play and save do not touch a diff tab.
    for key in [
        egui::Key::Num5,
        egui::Key::Insert,
        egui::Key::Delete,
        egui::Key::Space,
    ] {
        harness.key_press(key);
        harness.run();
    }
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    harness.run();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    harness.run();
    let document = harness.state().document().unwrap();
    assert_eq!(document.editor().revision(), before);
    assert!(!document.is_dirty());
    assert!(document.is_read_only());
    assert!(harness.state().diff_info().is_some(), "still the diff tab");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn next_and_previous_change_follow_the_keymap() {
    let (old, new, dir) = diff_pair("step");
    let mut harness = diff_harness(
        old.clone(),
        new.clone(),
        None,
        false,
        false,
        Keymap::default(),
    );
    let start = harness.state().diff_info().unwrap();
    assert!(start.changed_bars >= 3);
    // F8 walks every row of the Changes panel: the three bars, the layout, the sound.
    let rows = 5;
    let mut seen = vec![start.chosen.clone()];
    for _ in 0..rows {
        harness.key_press(egui::Key::F8);
        harness.run();
        seen.push(harness.state().diff_info().unwrap().chosen);
    }
    // Every row was visited, and the walk wrapped back to where it started.
    assert_eq!(seen.last(), Some(&start.chosen));
    let mut unique = seen.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), rows, "{seen:?}");
    assert!(seen.iter().any(|row| row.starts_with("Sound")), "{seen:?}");
    // Shift+F8 goes back: from the first row to the last.
    harness.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::F8);
    harness.run();
    assert!(
        harness
            .state()
            .diff_info()
            .unwrap()
            .chosen
            .starts_with("Sound")
    );

    // The header's shortcuts come from the keymap: rebind and look again.
    let mut keymap = Keymap::default();
    keymap
        .bind(
            gscore_edit::ActionId::NextChange,
            gscore_edit::Chord::parse("F6").unwrap(),
        )
        .unwrap();
    let (old2, new2, dir2) = diff_pair("rebind");
    let harness = diff_harness(old2, new2, None, false, false, keymap);
    harness.get_by_label_contains("Next change F6");
    std::fs::remove_dir_all(dir).ok();
    std::fs::remove_dir_all(dir2).ok();
}

#[test]
fn a_bad_or_missing_file_shows_a_notice_and_opens_no_tab() {
    let dir = temp_dir("missing");
    let old = testdata("basic/ornaments.gp");
    let missing = dir.join("missing.gp");
    let harness = diff_harness(old, missing, None, false, false, Keymap::default());
    assert!(!harness.state().is_diff_tab());
    assert_eq!(harness.state().tab_count(), 0);
    let notice = harness.state().notice().unwrap_or("");
    assert!(notice.contains("The diff could not be opened"), "{notice}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn clicking_a_bar_and_track_row_chooses_them() {
    let (old, new, dir) = diff_pair("click");
    let mut harness = diff_harness(old, new, None, false, false, Keymap::default());
    let info = harness.state().diff_info().unwrap();
    let inserted = harness
        .query_all_by_label_contains(": inserted")
        .next()
        .expect("an inserted bar column");
    inserted.click();
    harness.run();
    let after = harness.state().diff_info().unwrap();
    assert_ne!(after.selected_bar, info.selected_bar);
    // The old/new track rows can be chosen.
    let rows = harness
        .query_all_by_label_contains("Diff track row")
        .count();
    assert_eq!(rows, 12, "six tracks, each with an old and a new row");
    let row = harness
        .query_all_by_label_contains("Diff track row 11 new")
        .next()
        .expect("the last track's new row");
    row.click();
    harness.run();
    assert_eq!(harness.state().diff_info().unwrap().selected_track, 5);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_change_list_navigates_to_bars_and_switches_notation() {
    let (old, new, dir) = diff_pair("changes");
    let mut harness = diff_harness(old, new, None, false, false, Keymap::default());
    let start = harness.state().diff_info().unwrap();
    harness.get_by_label_contains("Changes");
    // The inserted bar (bar 5, only additions) in the right-hand list jumps to it.
    let inserted = harness
        .query_all_by_label_contains("Bar 5")
        .next()
        .expect("the inserted bar in the change list");
    inserted.scroll_to_me();
    harness.run();
    harness
        .query_all_by_label_contains("Bar 5")
        .next()
        .expect("the inserted bar in the change list")
        .click();
    harness.run();
    let after = harness.state().diff_info().unwrap();
    assert_ne!(after.selected_bar, start.selected_bar);
    // The old side has context around the insertion instead of the missing bar.
    harness.get_by_label_contains("Selected bar is not in the old version");
    // The staves switch on and off like a track's, and the last one cannot go.
    assert_eq!(harness.state().diff_info().unwrap().notation, "Tablature");
    for (label, shown) in [
        ("Standard notation", "Standard notation + Tablature"),
        (
            "Slash notation",
            "Standard notation + Tablature + Slash notation",
        ),
        ("Tablature", "Standard notation + Slash notation"),
        ("Standard notation", "Slash notation"),
        ("Slash notation", "Slash notation"),
    ] {
        harness.get_by_label(label).click();
        harness.run();
        assert_eq!(harness.state().diff_info().unwrap().notation, shown);
        harness.get_by_label("Old bar preview");
        harness.get_by_label("New bar preview");
    }
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn compare_with_diffs_the_open_song_against_the_chosen_one_and_switches_sides() {
    let (old, new, dir) = diff_pair("compare-with");
    let opened = new.clone();
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1100.0, 800.0))
        .build_eframe(move |cc| GuitarScoreApp::new(&cc.egui_ctx, Some(opened.clone())));
    wait_until_idle(&mut harness);
    // The menu item asks for a file; the chosen one is handed over as the picker would.
    harness.get_by_label("File").click();
    harness.run();
    let item = harness
        .query_all_by_label("Compare with\u{2026}")
        .next()
        .expect("the menu entry");
    assert!(!item.accesskit_node().is_disabled());
    harness.key_press(egui::Key::Escape);
    harness.run();
    let ctx = harness.ctx.clone();
    harness.state_mut().compare_open_tab_with(old.clone(), &ctx);
    wait_until_idle(&mut harness);
    // The chosen file is the old side, the open song the new one.
    let info = harness.state().diff_info().unwrap();
    assert_eq!(info.labels, ("old.gp".to_owned(), "new.gp".to_owned()));
    assert_eq!(info.counts, "+12 \u{2212}3");

    // Switch sides: the same changes the other way round, in the same tab.
    let tabs = harness.state().tab_count();
    harness.get_by_label("Switch sides").click();
    harness.run();
    let info = harness.state().diff_info().unwrap();
    assert_eq!(info.labels, ("new.gp".to_owned(), "old.gp".to_owned()));
    assert_eq!(info.counts, "+3 \u{2212}12");
    assert_eq!(harness.state().tab_count(), tabs);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_diff_view_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let (old, new, dir) = diff_pair("snapshot");
    let mut harness = diff_harness(
        old,
        new,
        Some(("before".to_owned(), "after".to_owned())),
        false,
        true,
        Keymap::default(),
    );
    harness.snapshot("diff_view");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_chosen_bar_shows_its_own_changes_and_the_track_row_the_tracks() {
    let _gpu = common::lock_gpu();
    let dir = temp_dir("section");
    let (old_path, new_path) = (dir.join("old.gp"), dir.join("new.gp"));
    let old = load(&testdata("basic/multi_staff.gp"));
    write_song(&old_path, &old);
    let mut new = old.clone();
    let color = gscore_model::TrackColor::new(0x0012_3456);
    let _ = new
        .set_section(MeasureIndex::new(1), "Verse", color)
        .unwrap();
    let _ = new.set_double_bar(MeasureIndex::new(1), true).unwrap();
    let _ = new.set_track_color(TrackIndex::new(0), color).unwrap();
    write_song(&new_path, &new);
    let mut harness = diff_harness(
        old_path,
        new_path,
        Some(("before".to_owned(), "after".to_owned())),
        true,
        true,
        Keymap::default(),
    );
    assert_eq!(harness.state().diff_info().unwrap().chosen, "Bar 2");
    let shown = |harness: &Harness<'static, GuitarScoreApp>, text: &str| {
        harness.query_all_by_label_contains(text).next().is_some()
    };
    assert!(shown(&harness, "section: nothing -> Verse"));
    assert!(!shown(&harness, "#123456"), "the track's color is no bar's");
    // The grid marks the bar in its ruler, not in every track.
    // On the new side the section and the double bar are framed green.
    harness.hover_at(egui::pos2(400.0, 330.0));
    harness.input_mut().events.push(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -2000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: egui::Modifiers::NONE,
    });
    harness.run_steps(12);
    harness.snapshot("diff_section");
    harness.get_by_label_contains("Track 1 ").click();
    harness.run();
    assert!(shown(&harness, "#123456"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_layout_change_shows_the_first_page_old_and_new() {
    let _gpu = common::lock_gpu();
    let dir = temp_dir("layout-pages");
    let old_path = dir.join("old.gp");
    let new_path = dir.join("new.gp");
    let old = load(&testdata("basic/multi_staff.gp"));
    write_song(&old_path, &old);
    // The new version prints the score larger.
    let mut new = old.clone();
    let mut setup = new.page_setup();
    setup.scale_percent = setup.scale_percent.saturating_add(40);
    let _ = new.set_page_setup(setup).unwrap();
    write_song(&new_path, &new);
    let mut harness = diff_harness(
        old_path,
        new_path,
        Some(("before".to_owned(), "after".to_owned())),
        false,
        true,
        Keymap::default(),
    );
    harness.set_size(egui::vec2(1200.0, 1000.0));
    harness.run();
    harness.get_by_label_contains("Layout layout").click();
    harness.run_steps(6);
    assert!(
        harness
            .query_by(|node| node
                .label()
                .is_some_and(|label| label.starts_with("Old page ")))
            .is_some()
    );
    assert!(
        harness
            .query_by(|node| node
                .label()
                .is_some_and(|label| label.starts_with("New page ")))
            .is_some()
    );
    harness.snapshot("diff_layout_pages");
    // Zooming with the score's zoom reaches the page previews too.
    let before = harness.state().view().zoom();
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Equals);
    harness.run_steps(6);
    let after = harness.state().view().zoom();
    assert!(
        (after - before * 1.25).abs() < 1e-4,
        "zooming works in a diff: {before} -> {after}"
    );
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_tracks_own_line_layout_change_previews_that_track_at_its_break() {
    let dir = temp_dir("layout-track");
    let old_path = dir.join("old.gp");
    let new_path = dir.join("new.gp");
    let mut old = load(&testdata("basic/multi_staff.gp"));
    // Removing an earlier bar must not move the preview of the changed break to the
    // reflow it caused.
    let _ = old.delete_measure(MeasureIndex::new(1)).unwrap();
    write_song(&old_path, &old);
    let mut new = load(&testdata("basic/multi_staff.gp"));
    let _ = new.delete_measure(MeasureIndex::new(1)).unwrap();
    let _ = new
        .set_system_break(TrackIndex::new(2), MeasureIndex::new(4), SystemBreak::Line)
        .unwrap();
    write_song(&new_path, &new);
    let mut harness = diff_harness(
        old_path,
        new_path,
        Some(("before".to_owned(), "after".to_owned())),
        false,
        false,
        Keymap::default(),
    );
    harness.get_by_label_contains("Layout layout").click();
    harness.run_steps(6);
    // Only track 3's own layout changed: its pages are shown, named for the track.
    harness.get_by_label("Track 3: Crunch Guitar");
    harness.get_by_label_contains("Old page ");
    harness.get_by_label_contains("New page ");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_removed_bar_is_one_line_framed_whole() {
    let _gpu = common::lock_gpu();
    let (old, new, dir) = diff_pair("removed-bar");
    let mut harness = diff_harness(
        old,
        new,
        Some(("before".to_owned(), "after".to_owned())),
        false,
        true,
        Keymap::default(),
    );
    // The third bar row: bar 10 of the old song, removed.
    harness.get_by_label_contains("10 (old)").click();
    harness.run();
    harness.get_by_label("\u{2022} Bar removed");
    assert!(
        harness
            .query_all_by_label_contains("note removed")
            .next()
            .is_none(),
        "no line per removed note"
    );
    harness.snapshot("diff_removed_bar");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_merge_question_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let (old, new, dir) = diff_pair("merge-question");
    let mut harness = diff_harness(
        old,
        new,
        Some(("theirs.gp".to_owned(), "mine.gp".to_owned())),
        false,
        true,
        Keymap::default(),
    );
    harness.get_by_label("Merge\u{2026}").click();
    harness.run();
    harness.run();
    harness.snapshot("diff_merge_question");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_drum_kits_changes_are_shown_part_by_part() {
    let _gpu = common::lock_gpu();
    let dir = temp_dir("drum-kit");
    let (old_path, new_path) = (dir.join("old.gp"), dir.join("new.gp"));
    let old = load(&testdata("basic/multi_staff.gp"));
    write_song(&old_path, &old);
    let part = |id: &str, room: u8, blocks: Vec<BlockSetting>| {
        let mut chain = ChainSetting::default();
        for (place, block) in chain.blocks.iter_mut().zip(blocks) {
            *place = block;
        }
        gscore_sound_state::state::DrumPartSound {
            part: id.to_owned(),
            chain,
            level: 127,
            pan: 64,
            muted: false,
            room,
            soloed: false,
        }
    };
    let effect = |choice| vec![BlockSetting::of(choice)];
    let mut chain = ChainSetting::default();
    chain.blocks[0] = BlockSetting::of(BlockChoice::Compressor);
    let tone = Tone {
        kind: gscore_play::StringKind::Steel,
        sound: StringSound::from(gscore_guitar::GuitarModel::Steel.strings()),
        chain,
    };
    let state = SongState::new(
        vec![TrackState {
            track: 5,
            identity: TrackIdentity::of(&old, 5),
            sound: TrackSound {
                tone: Some(PresetTone::of(0, &tone)),
                drum_parts: vec![
                    part("kick", 0, effect(BlockChoice::Eq)),
                    part("snare", 34, Vec::new()),
                    part("toms", 0, Vec::new()),
                ],
                ..TrackSound::default()
            },
        }],
        Buses::default(),
        Vec::new(),
        None,
    )
    .unwrap();
    write_song(
        &new_path,
        &old.clone().with_notes(encode(Vec::new(), Some(&state))),
    );
    let labels = Some(("before".to_owned(), "after".to_owned()));
    let mut harness = diff_harness(old_path, new_path, labels, false, true, Keymap::default());
    harness.set_size(egui::vec2(1200.0, 1300.0));
    harness.run();
    harness.get_by_label_contains("Sound Track 6").click();
    harness.run();
    let shown = |harness: &Harness<'static, GuitarScoreApp>, text: &str| {
        harness.query_all_by_label(text).next().is_some()
    };
    assert!(!shown(&harness, "Steel guitar"), "a kit has no strings");
    assert!(shown(&harness, "Kick") && shown(&harness, "Snare"));
    assert!(!shown(&harness, "Toms"), "stored, but as it played before");
    assert!(shown(&harness, "Room send") && !shown(&harness, "Level"));
    harness.snapshot("diff_drum_kit");
    // The changed blocks' knobs are folded away until asked for.
    assert!(!shown(&harness, "Place 1 \u{00b7} EQ added"));
    harness.get_by_label("Kick knobs").click();
    harness.run_steps(12);
    assert!(shown(&harness, "Place 1 \u{00b7} EQ added"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_track_name_in_the_grid_shows_the_tracks_changes() {
    let (old_path, new_path, dir) = diff_pair("track_name");
    let mut new = load(&new_path);
    let color = gscore_model::TrackColor::new(0x0012_3456);
    let _ = new.set_track_color(TrackIndex::new(0), color).unwrap();
    write_song(&new_path, &new);
    let mut harness = diff_harness(old_path, new_path, None, false, false, Keymap::default());
    let mut click = |row: &str| {
        harness.get_by_label_contains(row).click();
        harness.run();
        let info = harness.state().diff_info().unwrap();
        (info.chosen, info.selected_track)
    };
    // The track's own changes, then its sound's, then the first again.
    let (chosen, _) = click("Diff track row 1 new");
    assert!(chosen.starts_with("Track"), "{chosen}");
    let (chosen, _) = click("Diff track row 1 new");
    assert!(chosen.starts_with("Sound"), "{chosen}");
    let (chosen, _) = click("Diff track row 0 old");
    assert!(chosen.starts_with("Track"), "{chosen}");
    // A track that did not change shows the bar.
    assert_eq!(click("Diff track row 11 new"), ("Bar 3".to_owned(), 5));
    // A closed group opens for it.
    let _ = click("Tracks (");
    let _ = click("Diff track row 1 new");
    harness.get_by_label_contains("Track 1 Clean Guitar");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_groups_of_the_changes_panel_close_and_open() {
    let (old, new, dir) = diff_pair("groups");
    let mut harness = diff_harness(old, new, None, false, false, Keymap::default());
    let shown = |harness: &Harness<'static, GuitarScoreApp>, text: &str| {
        harness.query_all_by_label_contains(text).next().is_some()
    };
    let chosen =
        |harness: &Harness<'static, GuitarScoreApp>| harness.state().diff_info().unwrap().chosen;
    assert!(shown(&harness, "Sound Track 1"));
    harness.get_by_label_contains("Sound (").click();
    harness.run();
    assert!(!shown(&harness, "Sound Track 1"));
    // The arrow keys pass over a closed group.
    for _ in 0..20 {
        harness.key_press(egui::Key::ArrowDown);
    }
    harness.run();
    assert!(!chosen(&harness).starts_with("Sound"));
    // Next change goes into it and opens it.
    harness.key_press(egui::Key::F8);
    harness.run();
    assert!(chosen(&harness).starts_with("Sound"));
    assert!(shown(&harness, "Sound Track 1"));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_arrow_keys_step_through_the_changes_panel() {
    let (old, new, dir) = diff_pair("arrows");
    let mut harness = diff_harness(old, new, None, false, false, Keymap::default());
    assert_eq!(harness.state().diff_info().unwrap().chosen, "Bar 3");
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    let info = harness.state().diff_info().unwrap();
    assert_eq!(info.chosen, "Bar 5");
    assert_eq!(
        info.selected_bar, 4,
        "a bar row also chooses the bar in the grid"
    );
    // Right unfolds the bar's details, Left folds them again; Space toggles them too.
    harness.key_press(egui::Key::ArrowRight);
    harness.run();
    harness.get_by_label("Hide the details");
    harness.key_press(egui::Key::ArrowLeft);
    harness.run();
    assert!(harness.query_by_label("Hide the details").is_none());
    harness.key_press(egui::Key::Space);
    harness.run();
    harness.get_by_label("Hide the details");
    harness.key_press(egui::Key::Space);
    harness.run();
    assert!(harness.query_by_label("Hide the details").is_none());
    // Past the bars come the other changes; Up at the first row stays there.
    for _ in 0..20 {
        harness.key_press(egui::Key::ArrowDown);
    }
    harness.run();
    assert!(
        harness
            .state()
            .diff_info()
            .unwrap()
            .chosen
            .starts_with("Sound"),
        "the last rows are the sound changes"
    );
    for _ in 0..30 {
        harness.key_press(egui::Key::ArrowUp);
    }
    harness.run();
    assert_eq!(harness.state().diff_info().unwrap().chosen, "Bar 3");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_sound_view_matches_its_snapshot() {
    let _gpu = common::lock_gpu();
    let (old, new, dir) = diff_pair("sound-snapshot");
    let mut harness = diff_harness(
        old,
        new,
        Some(("before".to_owned(), "after".to_owned())),
        false,
        true,
        Keymap::default(),
    );
    harness.get_by_label_contains("Sound Track 1").click();
    harness.run();
    harness.snapshot("diff_view_sound");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_diff_view_with_standard_notation_matches_its_snapshot() {
    // Standard notation above the tab: notes below the staff stay in the preview, and the
    // changed note is marked on its beat in the notation and on its string in the tab.
    let _gpu = common::lock_gpu();
    let (old, new, dir) = diff_pair("snapshot-notation");
    let mut harness = diff_harness(
        old,
        new,
        Some(("before".to_owned(), "after".to_owned())),
        false,
        true,
        Keymap::default(),
    );
    harness.get_by_label("Standard notation").click();
    harness.run();
    harness.snapshot("diff_view_notation");
    std::fs::remove_dir_all(dir).ok();
}

/// Sets string 1 of beat 1 of `measure` (zero-based) in track 1 to `fret`.
fn set_fret(song: &mut Song, measure: usize, fret: u8) {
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

fn plays_fret(song: &Song, measure: usize, fret: u8) -> bool {
    song.beat(BeatPosition {
        staff: StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    })
    .is_some_and(|beat| {
        beat.notes()
            .any(|note| note.fret().ok().map(|fret| fret.get()) == Some(fret))
    })
}

/// Old, new and original song files: the original is the test song, old changes bar 3,
/// new (mine) changes bar 1.
fn merge_sides_files(name: &str) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let dir = temp_dir(name);
    let original = dir.join("original.gp");
    let old_path = dir.join("old.gp");
    let new_path = dir.join("new.gp");
    let base = load(&testdata("basic/ornaments.gp"));
    write_song(&original, &base);
    let mut theirs = base.clone();
    set_fret(&mut theirs, 2, 7);
    write_song(&old_path, &theirs);
    let mut mine = base.clone();
    set_fret(&mut mine, 0, 5);
    write_song(&new_path, &mine);
    (dir, original, old_path, new_path)
}

fn plain_diff_harness(old: PathBuf, new: PathBuf) -> Harness<'static, GuitarScoreApp> {
    let mut harness = Harness::builder()
        .with_size(egui::vec2(1200.0, 800.0))
        .build_eframe(move |cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.open_diff(old.clone(), new.clone(), None, &cc.egui_ctx);
            app
        });
    wait_until_idle(&mut harness);
    assert!(harness.state().is_diff_tab());
    harness
}

#[test]
fn merge_asks_and_two_versions_make_every_difference_a_choice() {
    let (dir, _original, old_path, new_path) = merge_sides_files("merge-two");
    let mut harness = plain_diff_harness(old_path, new_path.clone());
    harness.get_by_label("Merge\u{2026}").click();
    harness.run();
    assert!(harness.state().has_dialog(), "Merge asks how");
    harness.get_by_label("Two versions only").click();
    wait_until_idle(&mut harness);
    let info = harness.state().merge_info().expect("a merge tab opened");
    assert!(info.two_way);
    assert_eq!(info.labels, ("new.gp".to_owned(), "old.gp".to_owned()));
    // Bar 1 and bar 3 differ: both are choices, mine kept until decided.
    assert_eq!(info.conflicts.len(), 2, "{:#?}", info.conflicts);
    let merged = harness.state().document().unwrap().song();
    assert!(plays_fret(merged, 0, 5), "mine's bar 1");
    assert!(
        !plays_fret(merged, 2, 7),
        "theirs' bar 3 not taken by itself"
    );
    // Where to save is chosen at the first save (Save as suggests mine's file).
    assert!(!info.output_chosen);
    assert_eq!(info.output_path, new_path);
    harness.get_by_label("Output: chosen when saving");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_two_way_merge_of_a_removed_bar_shows_it_removed_not_added() {
    let dir = temp_dir("merge-two-removed");
    let old_path = dir.join("old.gp");
    let new_path = dir.join("new.gp");
    let old = load(&testdata("basic/ornaments.gp"));
    write_song(&old_path, &old);
    let mut new = old.clone();
    let _ = new.delete_measure(MeasureIndex::new(2)).unwrap();
    write_song(&new_path, &new);
    let mut harness = plain_diff_harness(old_path, new_path);
    harness.get_by_label("Merge\u{2026}").click();
    harness.run();
    harness.get_by_label("Two versions only").click();
    wait_until_idle(&mut harness);
    let info = harness.state().merge_info().unwrap();
    assert!(info.two_way);
    let bar = info
        .conflicts
        .iter()
        .position(|conflict| conflict.kind == gscore_model::ConflictKind::BarStructure)
        .unwrap_or_else(|| panic!("a bar conflict: {:?}", info.conflicts));
    assert!(
        info.conflicts[bar].location.contains("removed in mine"),
        "{}",
        info.conflicts[bar].location
    );
    harness
        .query_by(|node| {
            node.label().is_some_and(|label| {
                label.to_lowercase().contains("bar 3") && label.ends_with("Open")
            })
        })
        .expect("the bar conflict row")
        .click();
    harness.run();
    harness.get_by_label("Show what differs").click();
    harness.run();
    harness.get_by_label_contains("Bar removed");
    assert!(harness.query_by_label_contains("Bar added").is_none());
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn merge_with_the_original_takes_one_sided_changes_by_themselves() {
    let (dir, original, old_path, new_path) = merge_sides_files("merge-original");
    let mut harness = plain_diff_harness(old_path, new_path);
    harness.get_by_label("Merge\u{2026}").click();
    harness.run();
    harness.get_by_label("With the original version\u{2026}");
    // What choosing the original in the file dialog does:
    harness.get_by_label("Cancel").click();
    harness.run();
    assert!(!harness.state().has_dialog());
    let ctx = harness.ctx.clone();
    harness.state_mut().merge_diff(Some(original), &ctx);
    wait_until_idle(&mut harness);
    let info = harness.state().merge_info().expect("a merge tab opened");
    assert!(!info.two_way);
    assert!(info.conflicts.is_empty(), "{:#?}", info.conflicts);
    assert!(!info.output_chosen);
    let merged = harness.state().document().unwrap().song();
    assert!(plays_fret(merged, 0, 5), "mine's change is kept");
    assert!(plays_fret(merged, 2, 7), "theirs' change is merged in");
    std::fs::remove_dir_all(dir).ok();
}

/// `song` with track 1 playing a steel tone whose palm mute is `palm_mute` and whose
/// chain has an amp with `drive`.
fn with_tone(song: &Song, palm_mute: f32, drive: f32) -> Song {
    let mut amp = BlockSetting::of(BlockChoice::Amp);
    amp.drive = drive;
    with_chain(song, palm_mute, vec![amp])
}

/// `song` with a steel-string tone: the palm mute knob and these chain blocks from place 1.
fn with_chain(song: &Song, palm_mute: f32, blocks: Vec<BlockSetting>) -> Song {
    let mut sound = StringSound::from(gscore_guitar::GuitarModel::Steel.strings());
    sound.palm_mute = palm_mute;
    with_sound(song, sound, blocks)
}

/// The steel strings with `change` made to their knobs.
fn steel(change: impl FnOnce(&mut StringSound)) -> StringSound {
    let mut sound = StringSound::from(gscore_guitar::GuitarModel::Steel.strings());
    change(&mut sound);
    sound
}

/// `song` with a steel-string tone of these strings and chain blocks from place 1.
fn with_sound(song: &Song, sound: StringSound, blocks: Vec<BlockSetting>) -> Song {
    let mut chain = ChainSetting::default();
    for (place, block) in chain.blocks.iter_mut().zip(blocks) {
        *place = block;
    }
    let tone = Tone {
        kind: gscore_play::StringKind::Steel,
        sound,
        chain,
    };
    let state = SongState::new(
        vec![TrackState {
            track: 0,
            identity: TrackIdentity::of(song, 0),
            sound: TrackSound {
                tone: Some(PresetTone::of(25, &tone)),
                ..TrackSound::default()
            },
        }],
        Buses::default(),
        Vec::new(),
        None,
    )
    .unwrap();
    let notes: Vec<String> = song
        .notes()
        .filter(|line| !line.trim_start().starts_with("::GS"))
        .map(str::to_owned)
        .collect();
    song.clone().with_notes(encode(notes, Some(&state)))
}

#[test]
fn a_turned_strings_knob_shows_old_and_new_in_the_sound_view() {
    let _gpu = common::lock_gpu();
    let dir = temp_dir("strings-knob");
    let old_path = dir.join("old.gp");
    let new_path = dir.join("new.gp");
    let base = load(&testdata("basic/multi_staff.gp"));
    // Two places change besides the strings: the Amp's drive and the Delay's mix.
    let chain = |drive: f32, mix: f32| {
        let mut amp = BlockSetting::of(BlockChoice::Amp);
        amp.drive = drive;
        let mut delay = BlockSetting::of(BlockChoice::Delay);
        delay.mix = mix;
        vec![amp, delay]
    };
    write_song(&old_path, &with_chain(&base, 0.3, chain(0.4, 0.2)));
    write_song(&new_path, &with_chain(&base, 0.7, chain(0.6, 0.5)));
    let mut harness = diff_harness(
        old_path,
        new_path,
        Some(("before".to_owned(), "after".to_owned())),
        false,
        true,
        Keymap::default(),
    );
    harness.set_size(egui::vec2(1200.0, 1500.0));
    harness.run();
    harness.get_by_label_contains("Sound Track 1").click();
    harness.run();
    harness.snapshot("diff_view_strings");
    // One group per place, in chain order: the strings' Strike tab (the palm mute), the
    // Amp, the Delay, each drawn old and new.
    harness.get_by_label_contains("Strings \u{00b7} Strike");
    harness.get_by_label("Place 1 \u{00b7} Amp changed");
    harness.get_by_label("Place 2 \u{00b7} Delay changed");
    std::fs::remove_dir_all(dir).ok();
}

/// The note-ons `excerpt` plays.
fn note_ons(excerpt: &gscore_play::Sequence) -> usize {
    excerpt
        .events
        .iter()
        .filter(|event| matches!(event.event, gscore_play::MidiEvent::NoteOn { .. }))
        .count()
}

/// A few frames over a fifth of a second, as a person clicks: the synthesizer's thread
/// takes the commands meanwhile.
fn settle(harness: &mut Harness<'static, GuitarScoreApp>) {
    for _ in 0..20 {
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Waits until a play pressed while the synthesizer loads has started (or failed).
fn wait_for_synth(harness: &mut Harness<'static, GuitarScoreApp>) -> bool {
    let started = Instant::now();
    while harness.state().playback().is_loading() && harness.state().playback().error().is_none() {
        if started.elapsed() > Duration::from_secs(10) {
            return false;
        }
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    harness.run_steps(4);
    true
}

#[test]
fn the_play_buttons_play_each_sides_shown_bars() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let _gpu = common::lock_gpu();
    let (old, new, dir) = diff_pair("play-bars");
    let font = dir.join("sine.sf2");
    std::fs::write(&font, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = diff_harness(old, new, None, false, false, Keymap::default());
    harness.state_mut().playback_mut().use_soundfont(font);
    harness.get_by_label("Play Old").click();
    harness.run_steps(2);
    assert!(
        wait_for_synth(&mut harness),
        "the synthesizer neither loaded nor failed"
    );
    if let Some(error) = harness.state().playback().error() {
        eprintln!("skipped: no usable audio device ({error})");
        std::fs::remove_dir_all(dir).ok();
        return;
    }

    // The old side: the shown track's bars 1-5 once (their closing repeat not taken), with
    // the old song's sound.
    let info = harness.state().diff_info().unwrap();
    assert_eq!(info.playing, Some(true));
    assert!(info.sound_from_old);
    let old_excerpt = harness
        .state()
        .playback()
        .preview_sequence()
        .unwrap()
        .clone();
    assert_eq!(old_excerpt.tracks.len(), 1, "only the shown track");
    assert_eq!(old_excerpt.measures.len(), 5, "bars 1-5, straight through");

    // Its button now stops it, and the sound is the new song's again.
    harness.get_by_label("Stop Old").click();
    settle(&mut harness);
    let info = harness.state().diff_info().unwrap();
    assert_eq!(info.playing, None);
    assert!(!info.sound_from_old);
    assert!(!harness.state().playback().previewing());

    // The new side has the note added in bar 3.
    harness.get_by_label("Play New").click();
    settle(&mut harness);
    assert_eq!(harness.state().diff_info().unwrap().playing, Some(false));
    let new_excerpt = harness
        .state()
        .playback()
        .preview_sequence()
        .unwrap()
        .clone();
    assert_eq!(note_ons(&new_excerpt), note_ons(&old_excerpt) + 1);

    // With the band, every track plays.
    harness.get_by_label("With band (New)").click();
    harness.run();
    harness.get_by_label("Stop New").click();
    settle(&mut harness);
    harness.get_by_label("Play New").click();
    settle(&mut harness);
    let band = harness
        .state()
        .playback()
        .preview_sequence()
        .unwrap()
        .clone();
    assert!(
        band.tracks.len() > 1,
        "the whole band: {}",
        band.tracks.len()
    );
    harness.get_by_label("Stop New").click();
    settle(&mut harness);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_decision_stays_with_its_conflict_when_a_bar_is_taken_before_it() {
    // Two versions: theirs (old) has an extra bar 2; bar 5 differs in both.
    let dir = temp_dir("merge-keys");
    let old_path = dir.join("old.gp");
    let new_path = dir.join("new.gp");
    let base = load(&testdata("basic/ornaments.gp"));
    let mut mine = base.clone();
    set_fret(&mut mine, 4, 5);
    write_song(&new_path, &mine);
    let mut theirs = base.clone();
    set_fret(&mut theirs, 4, 7);
    let _ = theirs.insert_measure(MeasureIndex::new(1)).unwrap();
    write_song(&old_path, &theirs);
    let mut harness = plain_diff_harness(old_path, new_path);
    let ctx = harness.ctx.clone();
    harness.state_mut().merge_diff(None, &ctx);
    wait_until_idle(&mut harness);
    let info = harness.state().merge_info().unwrap();
    let kinds: Vec<_> = info.conflicts.iter().map(|c| c.kind).collect();
    let beat = info
        .conflicts
        .iter()
        .position(|c| c.kind == gscore_model::ConflictKind::Beat)
        .unwrap_or_else(|| panic!("a beat conflict: {kinds:?}"));
    let bar = info
        .conflicts
        .iter()
        .position(|c| c.kind == gscore_model::ConflictKind::BarStructure)
        .unwrap_or_else(|| panic!("a bar conflict: {kinds:?}"));
    // Theirs for the beat in bar 5, then theirs' extra bar: bar 5 becomes bar 6 and keeps
    // its decision.
    let go_to = |harness: &mut Harness<'static, GuitarScoreApp>, row: usize| {
        while harness.state().merge_info().unwrap().chosen != row {
            harness.key_press(egui::Key::F8);
            harness.run();
        }
    };
    go_to(&mut harness, beat);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowRight);
    harness.run();
    assert!(harness.state().merge_info().unwrap().decided[beat]);
    go_to(&mut harness, bar);
    harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::ArrowRight);
    harness.run();
    let info = harness.state().merge_info().unwrap();
    let beat_now = info
        .conflicts
        .iter()
        .position(|c| c.kind == gscore_model::ConflictKind::Beat)
        .unwrap();
    assert_eq!(
        info.conflicts[beat_now].bar,
        Some(5),
        "bar 5 moved to bar 6"
    );
    assert!(info.decided[beat_now], "{:#?}", info);
    assert_eq!(info.choices[beat_now], gscore_model::Choice::Theirs);
    assert!(plays_fret(harness.state().document().unwrap().song(), 5, 7));
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_sound_conflict_is_one_chain_place_shown_on_both_boards() {
    let _gpu = common::lock_gpu();
    // The original's amp drive 0.3; mine turns it to 0.5, theirs to 0.8 and the palm
    // mute (the strings) too: the amp's place is the one conflict, the strings merge.
    let dir = temp_dir("merge-sound");
    let song = load(&testdata("basic/ornaments.gp"));
    let original = dir.join("original.gp");
    let old_path = dir.join("theirs.gp");
    let new_path = dir.join("mine.gp");
    write_song(&original, &with_tone(&song, 0.5, 0.3));
    write_song(&new_path, &with_tone(&song, 0.5, 0.5));
    write_song(&old_path, &with_tone(&song, 0.9, 0.8));
    let mut harness = diff_harness(old_path, new_path, None, false, true, Keymap::default());
    let ctx = harness.ctx.clone();
    harness.state_mut().merge_diff(Some(original), &ctx);
    wait_until_idle(&mut harness);
    let info = harness.state().merge_info().expect("a merge tab opened");
    assert_eq!(info.conflicts.len(), 1, "{:#?}", info.conflicts);
    let conflict = &info.conflicts[0];
    assert_eq!(gscore_sound_state::chain_place(conflict), Some(1));
    assert!(harness.query_all_by_label_contains("chain place 1").count() >= 1);
    // Both values with a box each; theirs taken.
    harness
        .get_by_label_contains("Theirs for conflict 0")
        .click();
    harness.run();
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.decided, [true]);
    let state = SongState::of_song(harness.state().document().unwrap().song())
        .unwrap()
        .unwrap();
    let tone = state.track(0).unwrap().sound.tone.clone().unwrap();
    assert_eq!(tone.chain.blocks[0].drive, 0.8, "theirs' amp");
    assert_eq!(
        tone.sound.palm_mute, 0.9,
        "theirs' strings, merged by themselves"
    );
    assert!(
        info.auto
            .iter()
            .any(|row| row.starts_with("Theirs Sound Jazz Guitar")),
        "{:?}",
        info.auto
    );
    harness.run();
    harness.snapshot("merge_sound");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_strings_conflict_shows_every_turned_knob_on_both_sides() {
    let _gpu = common::lock_gpu();
    // Mine turns the palm mute, theirs the pick noise: each side shows both knobs.
    let dir = temp_dir("merge-strings");
    let song = load(&testdata("basic/ornaments.gp"));
    let original = dir.join("original.gp");
    let old_path = dir.join("theirs.gp");
    let new_path = dir.join("mine.gp");
    write_song(&original, &with_sound(&song, steel(|_| {}), Vec::new()));
    write_song(
        &new_path,
        &with_sound(&song, steel(|sound| sound.palm_mute = 0.8), Vec::new()),
    );
    write_song(
        &old_path,
        &with_sound(&song, steel(|sound| sound.pick_noise = 0.1), Vec::new()),
    );
    let mut harness = diff_harness(old_path, new_path, None, false, true, Keymap::default());
    harness.set_size(egui::vec2(1200.0, 1400.0));
    let ctx = harness.ctx.clone();
    harness.state_mut().merge_diff(Some(original), &ctx);
    wait_until_idle(&mut harness);
    let info = harness.state().merge_info().expect("a merge tab opened");
    assert_eq!(info.conflicts.len(), 1, "{:#?}", info.conflicts);
    assert!(gscore_sound_state::is_strings(&info.conflicts[0]));
    harness.get_by_label_contains("Mine for conflict 0").click();
    harness.run();
    // The palm mute and the pick noise are on the Strike tab: shown for mine and theirs.
    assert_eq!(
        harness
            .query_all_by_label_contains("Strings \u{00b7} Strike")
            .count(),
        2
    );
    harness.snapshot("merge_strings");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn the_merge_play_buttons_play_each_sides_bars_with_its_sound() {
    // Plays a sine-wave SoundFont on the default audio device; skipped where there is none.
    let _gpu = common::lock_gpu();
    let dir = temp_dir("merge-play");
    let song = load(&testdata("basic/multi_staff.gp"));
    let original = dir.join("original.gp");
    let old_path = dir.join("theirs.gp");
    let new_path = dir.join("mine.gp");
    write_song(&original, &song);
    let mut mine = song.clone();
    set_fret(&mut mine, 1, 5);
    write_song(&new_path, &mine);
    let mut theirs = song.clone();
    set_fret(&mut theirs, 1, 9);
    write_song(&old_path, &theirs);
    let font = dir.join("sine.sf2");
    std::fs::write(&font, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
    let mut harness = diff_harness(old_path, new_path, None, false, false, Keymap::default());
    harness.state_mut().playback_mut().use_soundfont(font);
    let ctx = harness.ctx.clone();
    harness.state_mut().merge_diff(Some(original), &ctx);
    wait_until_idle(&mut harness);
    assert_eq!(harness.state().merge_info().unwrap().conflicts.len(), 1);
    harness.get_by_label("Play Theirs").click();
    harness.run_steps(2);
    assert!(
        wait_for_synth(&mut harness),
        "the synthesizer neither loaded nor failed"
    );
    if let Some(error) = harness.state().playback().error() {
        eprintln!("skipped: no usable audio device ({error})");
        std::fs::remove_dir_all(dir).ok();
        return;
    }
    // Theirs' bar with its neighbours, the shown track, with theirs' sound.
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.playing.as_deref(), Some("Theirs"));
    assert_eq!(info.heard, Some(false));
    let excerpt = harness
        .state()
        .playback()
        .preview_sequence()
        .unwrap()
        .clone();
    assert_eq!(excerpt.tracks.len(), 1, "only the shown track");
    assert_eq!(
        excerpt.measures.len(),
        3,
        "the conflict's bar and a bar either side"
    );
    harness.get_by_label("Stop Theirs").click();
    settle(&mut harness);
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.playing, None);
    assert_eq!(info.heard, None, "the result's sound again");

    // The result with the band: its bars with one either side, every track.
    harness.get_by_label("With band (Result)").click();
    harness.run();
    harness.get_by_label("Play Result").click();
    settle(&mut harness);
    let info = harness.state().merge_info().unwrap();
    assert_eq!(info.playing.as_deref(), Some("Result"));
    assert_eq!(info.heard, None);
    let band = harness
        .state()
        .playback()
        .preview_sequence()
        .unwrap()
        .clone();
    assert!(
        band.tracks.len() > 1,
        "the whole band: {}",
        band.tracks.len()
    );
    assert_eq!(band.measures.len(), 3, "bars 1-3");
    harness.get_by_label("Stop Result").click();
    settle(&mut harness);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_volume_change_within_the_song_is_in_the_changes_panel() {
    let dir = temp_dir("volume");
    let (old, new) = (dir.join("old.gp"), dir.join("new.gp"));
    let song = load(&testdata("basic/multi_staff.gp"));
    let with = |value: u8, gradual: bool| {
        let point = gscore_model::MixPoint {
            position: 0.5,
            target: gscore_model::MixTarget::Volume,
            value,
            gradual,
        };
        gscore_model::testing::with_mix_points(&song, &[(0, 2, point)])
    };
    write_song(&old, &with(80, false));
    write_song(&new, &with(40, true));
    let mut harness = diff_harness(old, new, None, false, false, Keymap::default());
    // Only the track changed: its row is the first below the bars.
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    let chosen = harness.state().diff_info().unwrap().chosen;
    assert!(chosen.starts_with("Track"), "{chosen}");
    for text in ["volume change, bar 3", "80", "40, gradual"] {
        harness.get_by_label(text);
    }
    std::fs::remove_dir_all(dir).ok();
}

/// `song` with these mixer buses and this master chain.
fn with_buses(song: &Song, buses: Buses) -> Song {
    let state = SongState::new(Vec::new(), buses, Vec::new(), None).unwrap();
    song.clone().with_notes(encode(Vec::new(), Some(&state)))
}

fn reverb_bus(level: u8, decay: f32) -> Option<gscore_sound_state::settings::ReverbBus> {
    let mut bus = gscore_sound_state::settings::ReverbBus::default();
    (bus.level, bus.block.decay) = (level, decay);
    Some(bus)
}

/// A master chain of a compressor with this input level and, with `eq`, an equalizer after it.
fn master_chain(input_db: f32, eq: bool) -> Option<ChainSetting> {
    let mut chain = ChainSetting::default();
    chain.blocks[0] = BlockSetting::of(BlockChoice::Compressor);
    chain.blocks[0].input_db = input_db;
    if eq {
        chain.blocks[1] = BlockSetting::of(BlockChoice::Eq);
    }
    Some(chain)
}

#[test]
fn mixer_buses_show_their_levels_and_knobs_old_and_new() {
    let _gpu = common::lock_gpu();
    let dir = temp_dir("diff-buses");
    let (old_path, new_path) = (dir.join("old.gp"), dir.join("new.gp"));
    let song = load(&testdata("basic/ornaments.gp"));
    let old = Buses {
        reverb: reverb_bus(127, 5.0),
        ..Buses::default()
    };
    let new = Buses {
        reverb: reverb_bus(90, 2.0),
        chorus: Some(gscore_sound_state::settings::ChorusBus::default()),
        ..Buses::default()
    };
    write_song(&old_path, &with_buses(&song, old));
    write_song(&new_path, &with_buses(&song, new));
    let labels = Some(("before".to_owned(), "after".to_owned()));
    let mut harness = diff_harness(old_path, new_path, labels, false, true, Keymap::default());
    harness.set_size(egui::vec2(1200.0, 1100.0));
    harness.run();
    // The row says which buses.
    harness
        .get_by_label_contains("Sound Reverb bus, Chorus bus")
        .click();
    harness.run();
    let count = |text: &str| harness.query_all_by_label_contains(text).count();
    assert!(count("Level") >= 1);
    assert_eq!(count("Follows the program's own setting."), 1);
    assert_eq!(count("Compressor bus"), 0, "it did not change");
    harness.snapshot("diff_buses");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn a_merge_asks_bus_by_bus_and_place_by_place_of_the_master_chain() {
    let _gpu = common::lock_gpu();
    let dir = temp_dir("merge-buses");
    let song = load(&testdata("basic/ornaments.gp"));
    let [original, old_path, new_path] =
        ["original.gp", "theirs.gp", "mine.gp"].map(|name| dir.join(name));
    let buses = |level, decay, input_db, eq, chorus: bool| Buses {
        reverb: reverb_bus(level, decay),
        chorus: chorus.then(gscore_sound_state::settings::ChorusBus::default),
        master: master_chain(input_db, eq),
        ..Buses::default()
    };
    write_song(
        &original,
        &with_buses(&song, buses(127, 5.0, 0.0, false, false)),
    );
    // Mine adds the chorus, theirs the equalizer: both are kept without a question.
    write_song(
        &new_path,
        &with_buses(&song, buses(90, 5.0, 4.0, false, true)),
    );
    write_song(
        &old_path,
        &with_buses(&song, buses(127, 2.0, 9.0, true, false)),
    );
    let mut harness = diff_harness(old_path, new_path, None, false, true, Keymap::default());
    harness.set_size(egui::vec2(1200.0, 1200.0));
    let ctx = harness.ctx.clone();
    harness.state_mut().merge_diff(Some(original), &ctx);
    wait_until_idle(&mut harness);
    let info = harness.state().merge_info().expect("a merge tab opened");
    let asked: Vec<&str> = (info.conflicts.iter())
        .map(|conflict| conflict.location.as_str())
        .collect();
    assert_eq!(asked, ["Reverb bus", "Master chain place 1"]);
    assert_eq!(info.auto.len(), 2, "{:?}", info.auto);
    harness.run();
    harness.snapshot("merge_bus");
    harness
        .get_by_label_contains("Theirs for conflict 0")
        .click();
    harness.run();
    let row = |harness: &Harness<'static, GuitarScoreApp>, text: &str| {
        let rows = harness.query_all_by_label_contains(text);
        rows.count()
    };
    assert!(row(&harness, "Master chain place 1") >= 1);
    harness.key_press(egui::Key::ArrowDown);
    harness.run();
    assert_eq!(harness.state().merge_info().unwrap().chosen, 1);
    harness.get_by_label_contains("Mine for conflict 1").click();
    harness.run();
    harness.snapshot("merge_master");
    // Theirs' reverb, mine's compressor, and what each side added.
    let merged = SongState::of_song(harness.state().document().unwrap().song());
    let merged = merged.unwrap().unwrap().buses;
    assert_eq!(
        merged.reverb.map(|bus| (bus.level, bus.block.decay)),
        Some((127, 2.0))
    );
    assert!(merged.chorus.is_some());
    let master = merged.master.unwrap();
    assert_eq!(master.blocks[0].input_db, 4.0);
    assert_eq!(master.blocks[1].choice, BlockChoice::Eq);
    // What merged by itself is drawn from the original on.
    for (chosen, name) in [(2, "merge_auto_first"), (3, "merge_auto_second")] {
        harness.key_press(egui::Key::ArrowDown);
        harness.run();
        assert_eq!(
            harness.state().merge_info().unwrap().chosen,
            chosen,
            "{name}"
        );
        if harness
            .query_all_by_label_contains("Original")
            .next()
            .is_some()
        {
            harness.snapshot("merge_auto_bus");
        }
    }
    std::fs::remove_dir_all(dir).ok();
}
