//! App-level file workflows, including delayed saves and window close requests.
#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use super::*;
use crate::Keymap;
use crate::Settings;
use crate::app::save_close::Step;
use crate::settings::{FilePosition, FileScore, FileSelection};

mod overlap;

#[test]
fn new_songs_recover_edits_before_and_after_first_save() {
    for (saved, during) in [(false, false), (true, false), (true, true)] {
        let root = std::env::temp_dir().join(format!(
            "gscore-new-{}-{saved}-{during}",
            std::process::id()
        ));
        let mut app = app_with_tabs(0);
        app.recovery_dir = Some(root.clone());
        app.create_new_song("First draft".to_owned(), 137, None);
        let document = &mut app.tabs[0].document;
        assert!(document.is_journaled());
        assert!(!document.saves_in_place());
        let path = root.join("first.gp");
        let revision = saved.then(|| document.save_started());
        if let Some(revision) = revision
            && !during
        {
            document.mark_saved(path.clone(), revision);
        }
        document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(5), 0)
            .unwrap();
        if let Some(revision) = revision
            && during
        {
            document.mark_saved(path.clone(), revision);
        }
        assert!(document.record_changes().is_none());
        let edited = document.song().clone();
        // Drop without closing, as on an unclean exit.
        drop(app);
        let sessions = gscore_session::find_sessions(&root);
        assert_eq!(sessions.len(), 1);
        let restored = gscore_session::recover(&sessions[0]).unwrap();
        assert_eq!(restored.source, saved.then_some(path));
        assert_eq!(restored.editor.song().title(), "First draft");
        assert_eq!(restored.editor.song().tempo(), 137);
        assert_eq!((restored.replayed, restored.lost), (1, 0));
        assert!(gscore_model::differences(&edited, restored.editor.song()).is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Waits for the work in the background.
fn settle(app: &mut GuitarScoreApp, ctx: &egui::Context) {
    let started = crate::Instant::now();
    app.handle_events(ctx);
    while app.is_busy() {
        assert!(started.elapsed().as_secs() < 60, "timed out");
        std::thread::sleep(std::time::Duration::from_millis(2));
        app.handle_events(ctx);
    }
}

/// Several songs open in a crash, new ones that never had a file among them: every one with
/// unsaved work comes back in a tab of its own, and nothing is left to offer again.
#[test]
fn every_song_open_in_a_crash_comes_back_in_its_own_tab() {
    let ctx = egui::Context::default();
    let root = std::env::temp_dir().join(format!("gscore-several-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let mut app = app_with_tabs(0);
    app.recovery_dir = Some(root.clone());
    for (title, tempo) in [("First", 101), ("Second", 102), ("Third", 103)] {
        app.create_new_song(title.to_owned(), tempo, None);
        let document = &mut app.tabs.last_mut().unwrap().document;
        let _ = document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(5), 0)
            .unwrap();
        assert!(document.record_changes().is_none());
    }
    // One was saved: it has nothing to bring back.
    let document = &mut app.tabs[1].document;
    let revision = document.save_started();
    document.mark_saved(root.join("second.gp"), revision);
    drop(app);

    let mut app = app_with_tabs(0);
    app.recovery_dir = Some(root.clone());
    let sessions = gscore_session::find_sessions(&root);
    assert_eq!(sessions.len(), 2);
    for session in sessions {
        app.start_recovery(session, &ctx);
        settle(&mut app, &ctx);
        assert_eq!(app.notice, None);
    }
    let mut titles: Vec<&str> = app
        .tabs
        .iter()
        .map(|tab| tab.document.song().title())
        .collect();
    titles.sort_unstable();
    assert_eq!(titles, ["First", "Third"]);
    // Still protected: a second crash brings both back again.
    drop(app);
    assert_eq!(gscore_session::find_sessions(&root).len(), 2);
    std::fs::remove_dir_all(root).unwrap();
}

/// A file edited in two sessions that both crashed (the first answered with Later): both
/// restored, neither takes the other's edits away.
#[test]
fn two_crashes_of_one_file_are_both_kept_when_restored() {
    let ctx = egui::Context::default();
    let root = std::env::temp_dir().join(format!("gscore-twice-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("song.gp");
    let recovery = root.join("recovery");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    std::fs::copy(source, &path).unwrap();
    for title in ["Monday", "Tuesday"] {
        let mut app = app_with_tabs(0);
        app.recovery_dir = Some(recovery.clone());
        app.open(path.clone(), &ctx);
        settle(&mut app, &ctx);
        let line = format!("set_song_text field=title text={title}");
        let command = gscore_edit::parse_line(&line).unwrap().unwrap();
        app.apply_command(command, false);
        assert_eq!(app.notice, None);
        assert!(app.tabs[0].document.record_changes().is_none());
        assert!(app.tabs[0].document.is_dirty());
    }

    let mut app = app_with_tabs(0);
    app.recovery_dir = Some(recovery.clone());
    let sessions = gscore_session::find_sessions(&recovery);
    assert_eq!(sessions.len(), 2);
    for session in sessions {
        app.start_recovery(session, &ctx);
        settle(&mut app, &ctx);
    }
    let mut titles: Vec<&str> = app
        .tabs
        .iter()
        .map(|tab| tab.document.song().title())
        .collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Monday", "Tuesday"]);
    // Only one of them is the file: saving the other asks for a name.
    let in_place = |tab: &&Tab| tab.document.saves_in_place();
    assert_eq!(app.tabs.iter().filter(in_place).count(), 1);
    drop(app);
    assert_eq!(gscore_session::find_sessions(&recovery).len(), 2);
    std::fs::remove_dir_all(root).unwrap();
}

/// The test song as `name` in the folder `root`.
fn song_file(root: &Path, name: &str) -> PathBuf {
    std::fs::create_dir_all(root).unwrap();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    let path = root.join(name);
    std::fs::write(&path, std::fs::read(source).unwrap()).unwrap();
    path
}

/// Gives the active song the title `title`.
fn retitle(app: &mut GuitarScoreApp, title: &str) {
    let line = format!("set_song_text field=title text={title}");
    let command = gscore_edit::parse_line(&line).unwrap().unwrap();
    app.apply_command(command, false);
    assert_eq!(app.notice, None);
}

fn title_of(path: &Path) -> String {
    gscore_session::open(path).unwrap().song.title().to_owned()
}

/// After a crash another program saved the file: the restored song must not overwrite that
/// without asking, even after a second crash. A file nobody else touched, also one saved
/// here before the crash, is saved at once.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_restored_song_asks_before_it_overwrites_a_newer_file() {
    let ctx = egui::Context::default();
    for (saved, changed) in [(false, false), (true, false), (false, true), (true, true)] {
        let root = std::env::temp_dir().join(format!(
            "gscore-newer-{}-{saved}-{changed}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let path = song_file(&root, "song.gp");
        let recovery = root.join("recovery");
        let mut app = app_with_tabs(0);
        app.recovery_dir = Some(recovery.clone());
        app.open(path.clone(), &ctx);
        settle(&mut app, &ctx);
        if saved {
            retitle(&mut app, "Saved");
            app.save_song(&ctx);
            settle(&mut app, &ctx);
            assert_eq!(title_of(&path), "Saved");
        }
        retitle(&mut app, "Mine");
        assert!(app.tabs[0].document.record_changes().is_none());
        drop(app);
        if changed {
            std::thread::sleep(std::time::Duration::from_millis(50));
            let mut other = app_with_tabs(0);
            other.open(path.clone(), &ctx);
            settle(&mut other, &ctx);
            retitle(&mut other, "Theirs");
            other.save_song(&ctx);
            settle(&mut other, &ctx);
            assert_eq!(title_of(&path), "Theirs");
        }

        let restored = || {
            let mut app = app_with_tabs(0);
            app.recovery_dir = Some(recovery.clone());
            let session = gscore_session::find_sessions(&recovery).remove(0);
            app.start_recovery(session, &ctx);
            settle(&mut app, &ctx);
            app
        };
        // Crashed again right after it was restored.
        drop(restored());
        let mut app = restored();
        app.save_song(&ctx);
        settle(&mut app, &ctx);
        if changed {
            assert!(matches!(app.dialog, Some(Dialog::ChangedOnDisk { .. })));
            assert_eq!(title_of(&path), "Theirs");
        } else {
            assert_eq!(app.dialog, None);
            assert_eq!(title_of(&path), "Mine");
        }
        drop(app);
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Closing the window with three changed songs, two saved and one discarded: each file has
/// what was answered for it, and nothing is offered for recovery.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn closing_with_several_changed_songs_does_what_was_answered_for_each() {
    let ctx = egui::Context::default();
    let root = std::env::temp_dir().join(format!("gscore-closing-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let recovery = root.join("recovery");
    let mut app = app_with_tabs(0);
    app.recovery_dir = Some(recovery.clone());
    let paths = ["one", "two", "three"].map(|name| song_file(&root, &format!("{name}.gp")));
    let before = title_of(&paths[1]);
    for (path, title) in paths.iter().zip(["One", "Two", "Three"]) {
        app.open(path.clone(), &ctx);
        settle(&mut app, &ctx);
        retitle(&mut app, title);
        assert!(app.tabs[app.active].document.record_changes().is_none());
    }
    let ids: Vec<TabId> = app.tabs.iter().map(|tab| tab.id).collect();
    app.request_close(&ctx);
    for (id, keep) in ids.into_iter().zip([true, false, true]) {
        assert!(!app.save_close.may_close());
        assert_eq!(app.dialog.take(), Some(Dialog::Unsaved(id)));
        if keep {
            app.save_tab(id, Some(Then::CloseTab), &ctx);
            settle(&mut app, &ctx);
        } else {
            app.discard_changes(id, &ctx);
        }
    }
    assert!(
        app.save_close.may_close(),
        "{:?} {:?}",
        app.dialog,
        app.notice
    );
    app.shutdown();
    drop(app);
    assert_eq!(
        paths.map(|path| title_of(&path)),
        ["One".to_owned(), before, "Three".to_owned()]
    );
    assert_eq!(gscore_session::find_sessions(&recovery).len(), 0);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_late_save_cannot_mark_a_replacement_merge_clean() {
    let song = gscore_model::Song::new_score().unwrap();
    let mut document = Document::merge_result("merge.gp".into(), song.clone(), true);
    let revision = document.save_started();
    let mut replacement = song;
    let _ = replacement.set_tempo(177).unwrap();
    document.replace_read_only_song(replacement);
    assert_eq!(document.editor().revision(), revision);
    document.mark_saved("merge.gp".into(), revision);
    assert!(document.is_dirty());
    let revision = document.save_started();
    document.mark_saved("merge.gp".into(), revision);
    assert!(!document.is_dirty());
}

#[test]
fn an_edit_during_save_asks_again_before_closing() {
    let ctx = egui::Context::default();
    for window in [false, true] {
        let mut app = app_with_tabs(1);
        if window {
            assert_eq!(
                app.save_close.request_window(Some(app.tabs[0].id), false),
                Step::Ask(app.tabs[0].id)
            );
        }
        let tab = &mut app.tabs[0];
        let id = tab.id;
        assert!(app.save_close.begin(id, Some(Then::CloseTab)));
        tab.document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(2), 0)
            .unwrap();
        let revision = tab.document.save_started();
        tab.document
            .editor_mut()
            .perform(gscore_edit::Action::Digit(3), 1000)
            .unwrap();
        tab.document.mark_saved("song.gp".into(), revision);
        app.continue_after_save(&ctx);
        assert!(matches!(app.dialog, Some(Dialog::Unsaved(asked)) if asked == id));
        assert!(app.tabs[0].document.is_dirty());
        assert!(!app.save_close.may_close());
    }
}

#[test]
fn window_close_rechecks_saved_tabs_and_forgets_discards_on_cancel() {
    let ctx = egui::Context::default();
    for discard in [false, true] {
        let mut app = app_with_tabs(2);
        for tab in &mut app.tabs {
            tab.document
                .editor_mut()
                .perform(gscore_edit::Action::Digit(2), 0)
                .unwrap();
        }
        let first = app.tabs[0].id;
        let second = app.tabs[1].id;
        app.request_close(&ctx);
        assert_eq!(app.dialog.take(), Some(Dialog::Unsaved(first)));
        if discard {
            app.discard_changes(first, &ctx);
        } else {
            let revision = app.tabs[0].document.save_started();
            assert!(app.save_close.begin(first, Some(Then::CloseTab)));
            app.tabs[0].document.mark_saved("one.gp".into(), revision);
            app.continue_after_save(&ctx);
        }
        assert_eq!(app.dialog.take(), Some(Dialog::Unsaved(second)));
        assert!(app.save_close.begin(second, Some(Then::CloseTab)));
        let revision = app.tabs[1].document.save_started();
        if discard {
            // A failed second save cancels this attempt, including the discard.
            app.abandon_save();
            app.request_close(&ctx);
        } else {
            app.tabs[0]
                .document
                .editor_mut()
                .perform(gscore_edit::Action::Digit(3), 1000)
                .unwrap();
            app.tabs[1].document.mark_saved("two.gp".into(), revision);
            app.continue_after_save(&ctx);
        }
        assert_eq!(app.dialog, Some(Dialog::Unsaved(first)));
        assert_eq!(app.tabs.len(), 2);
        assert!(!app.save_close.may_close());
    }
}

/// Save All takes exactly the tabs with unsaved changes, in tab order.
#[test]
fn save_all_takes_only_the_tabs_with_changes() {
    let mut app = app_with_tabs(3);
    assert!(app.dirty_tab_ids().is_empty());
    app.tabs[1]
        .document
        .editor_mut()
        .execute_command_merged(
            gscore_edit::Command::SetTrackVolume {
                track: gscore_model::TrackIndex::new(0),
                volume: 40,
            },
            false,
        )
        .expect("a volume change");
    assert!(app.tabs[1].document.is_dirty());
    assert_eq!(app.dirty_tab_ids(), vec![app.tabs[1].id]);
}

/// A Close All whose first question is answered with Save and then cancelled (the
/// Save As dialog, or the format-loss question) is called off whole: a later close of
/// one tab must not go on to close the tabs Close All had queued.
#[test]
fn a_cancelled_save_calls_off_the_rest_of_a_multi_tab_close() {
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(3);
    app.tabs[0]
        .document
        .editor_mut()
        .perform(gscore_edit::Action::Digit(5), 0)
        .unwrap();
    let first = app.tabs[0].id;
    app.close_all(&ctx);
    assert!(matches!(app.dialog, Some(Dialog::Unsaved(id)) if id == first));
    assert_eq!(app.save_close.pending_close.len(), 2);
    // Save was chosen, and its save was cancelled.
    app.dialog = None;
    assert!(app.save_close.begin(first, Some(Then::CloseTab)));
    app.abandon_save();
    assert!(app.save_close.pending_close.is_empty());
    // Completing a subsequent ordinary save cannot resume Close All.
    assert!(app.save_close.begin(app.tabs[1].id, None));
    app.continue_after_save(&ctx);
    assert_eq!(app.tabs.len(), 3);
    // Later the changed tab alone is closed (Don't Save): only it goes.
    app.discard_changes(first, &ctx);
    assert_eq!(app.tabs.len(), 2);
}

fn app_with_tabs(count: usize) -> GuitarScoreApp {
    let ctx = egui::Context::default();
    let mut app = GuitarScoreApp::with_settings(
        &ctx,
        None,
        Keymap::default(),
        None,
        Settings::default(),
        None,
    );
    for index in 0..count {
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("song");
        app.push_tab(Document::new(
            PathBuf::from(format!("song-{index}.gp")),
            song,
            gscore_session::FileFormat::Gp,
        ));
    }
    app
}

#[test]
fn save_as_asks_for_the_active_tabs_path_when_nothing_is_being_saved() {
    let app = app_with_tabs(2);
    assert_eq!(app.save_close.saving_tab(), None);
    // The bug this guards against: with no save running, "Save As" had no tab to save
    // and did nothing. It must use the active tab.
    assert_eq!(
        app.save_as_target(),
        app.tabs.get(app.active).map(|tab| tab.id)
    );
    // When a save is being prepared, that tab stays the one Save As asks for.
    let mut app = app;
    let id = app.tabs.first().unwrap().id;
    assert!(app.save_close.begin(id, None));
    assert_eq!(app.save_as_target(), Some(id));
    // Without an open tab there is nothing to save.
    let app = app_with_tabs(0);
    assert_eq!(app.save_as_target(), None);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn saving_over_a_file_another_program_changed_asks_first() {
    let ctx = egui::Context::default();
    let dir = std::env::temp_dir().join(format!("gscore-changed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("song.gp");
    std::fs::write(&path, b"as opened").unwrap();
    let mut app = app_with_tabs(0);
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).unwrap();
    app.push_tab(Document::new(
        path.clone(),
        song,
        gscore_session::FileFormat::Gp,
    ));
    app.tabs.last_mut().unwrap().disk = crate::tasks::DiskStamp::at(&path);

    // Unchanged: the save starts at once.
    app.save_song(&ctx);
    assert!(app.dialog.is_none());
    assert!(app.tasks.busy());
    while app.tasks.busy() {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.handle_events(&ctx);
    }
    assert_eq!(app.save_close.saving_tab(), None);
    let saved = app.tabs.last().unwrap().disk;
    assert_eq!(
        saved,
        crate::tasks::DiskStamp::at(&path),
        "the save's stamp is kept"
    );

    // Another program writes the file: Save asks and writes nothing yet.
    std::fs::write(&path, b"changed elsewhere, longer").unwrap();
    app.save_song(&ctx);
    assert!(matches!(app.dialog, Some(Dialog::ChangedOnDisk { .. })));
    assert!(!app.tasks.busy());
    assert_eq!(std::fs::read(&path).unwrap(), b"changed elsewhere, longer");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_close_with_unsaved_changes_is_held_and_shows_the_window() {
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(1);
    app.tabs[0]
        .document
        .editor_mut()
        .perform(gscore_edit::Action::Digit(5), 0)
        .unwrap();
    assert!(app.tabs[0].document.is_dirty());
    let mut input = egui::RawInput::default();
    let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
    root.events.push(egui::ViewportEvent::Close);
    root.minimized = Some(true);
    let mut output = ctx.run_ui(input, |ui| app.handle_close_request(ui.ctx()));
    output.textures_delta.clear();
    assert!(matches!(app.dialog, Some(Dialog::Unsaved(_))));
    assert!(!app.save_close.may_close());
    let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
    for wanted in [
        egui::ViewportCommand::CancelClose,
        egui::ViewportCommand::Minimized(false),
        egui::ViewportCommand::Focus,
    ] {
        assert!(commands.contains(&wanted), "{wanted:?} in {commands:?}");
    }
}

#[test]
fn the_apps_own_quit_and_close_ask_before_closing() {
    // The bug this guards against: the app's close button and Quit sent
    // `ViewportCommand::Close` at once, and a window backend (GTK) closed on it without
    // the questions; only the window manager's own close request was held.
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(1);
    app.tabs[0]
        .document
        .editor_mut()
        .perform(gscore_edit::Action::Digit(5), 0)
        .unwrap();
    assert!(app.tabs[0].document.is_dirty());
    app.request_close(&ctx);
    assert!(matches!(app.dialog, Some(Dialog::Unsaved(_))));
    assert!(!app.save_close.may_close());
    assert_eq!(
        app.save_close.request_window(Some(app.tabs[0].id), false),
        Step::Wait
    );

    // Without changes it closes at once (not on macOS, where closing goes through
    // `NSApplication terminate:` and would end the test process).
    #[cfg(not(target_os = "macos"))]
    {
        let mut app = app_with_tabs(1);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.request_close(ui.ctx()));
        output.textures_delta.clear();
        assert!(app.save_close.may_close());
        let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
        assert!(
            commands.contains(&egui::ViewportCommand::Close),
            "closing at once: {commands:?}"
        );
    }
}

#[test]
fn the_format_loss_and_read_back_dialogs_are_told_apart_and_readable() {
    use egui_kittest::kittest::Queryable as _;

    let _gpu = crate::test_support::lock_gpu();
    let mut harness = egui_kittest::Harness::builder()
        .with_size(egui::vec2(1000.0, 700.0))
        .wgpu()
        .build_eframe(|cc| {
            let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
            app.dialog = Some(Dialog::Losses {
                path: PathBuf::from("Band Song.gp"),
                details: vec![
                    "Track 1, measure 27, voice 1, beat 2, string 4 — tremolo picking: \
                     nothing became Sixteenth"
                        .to_owned(),
                    "Track 1, measure 27, voice 1, beat 2, string 5 — tremolo picking: \
                     nothing became Sixteenth"
                        .to_owned(),
                ],
            });
            app
        });
    harness.run();
    harness.get_by_label("Guitar Pro 7 cannot keep these details");
    harness.snapshot("save_format_losses");

    // The same details, but as a read-back defect: different words, and the dialog
    // makes clear it is not a limit of Guitar Pro.
    harness.state_mut().dialog = Some(Dialog::ReadBack {
        path: PathBuf::from("Band Song.gp"),
        details: vec![
            "Track 3 — stereo position: 64 became 105".to_owned(),
            "Track 3 — reverb send: 43 became 11".to_owned(),
        ],
    });
    harness.run();
    harness.get_by_label("The saved file would differ from the song");
    harness.get_by_label("Cancel");
    harness.get_by_label("Save anyway");
    harness.snapshot("save_read_back_differences");
}

#[test]
fn the_exit_work_runs_once_and_keeps_the_open_files() {
    let mut app = app_with_tabs(2);
    app.shutdown();
    assert_eq!(app.settings.open_files.len(), 2);
    // A second run (on macOS `on_exit` after the quit's own) finds no tabs left and
    // must not save that as "nothing open".
    app.shutdown();
    assert_eq!(app.settings.open_files.len(), 2);
}

#[test]
fn save_as_does_not_start_while_another_save_is_running() {
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(2);
    let saving = app.tabs.first().unwrap().id;
    assert!(app.save_close.begin(saving, None));
    app.active = 1;
    app.status = None;
    // No dialog may start here: the other save's result could not be told apart.
    app.save_as_active(&ctx);
    assert_eq!(app.save_close.saving_tab(), Some(saving));
    assert!(
        app.status
            .as_deref()
            .is_some_and(|s| s.contains("still running")),
        "{:?}",
        app.status
    );
}

#[test]
fn a_video_link_is_kept_when_it_is_opened() {
    let song = |media: &str| {
        let mut song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("song");
        let _ = song.set_media_state(Some(media.to_owned()));
        song
    };
    let video =
        r#"{"video":{"video":"aB3_dE5-gH7"},"points":[{"measure":0,"media_micros":500000}]}"#;
    assert!(with_song_state(song(video)).media_state().is_some());
    let recording = r#"{"source":{"kind":"local","path":"/x/take.wav","name":"take.wav"}}"#;
    assert!(with_song_state(song(recording)).media_state().is_some());
}

#[test]
fn a_recording_path_and_video_link_survive_a_save_and_open() {
    use super::super::media::{MediaPoint, MediaSource, MediaState, VideoLink};

    let mut app = app_with_song("song.gp", 4);
    let state = MediaState {
        source: Some(MediaSource::Local {
            path: "/music/take.wav".to_owned(),
            name: "take.wav".to_owned(),
        }),
        videos: vec![VideoLink {
            video: "aB3_dE5-gH7".to_owned(),
            title: String::new(),
            offset_micros: -1_500_000,
        }],
        points: vec![MediaPoint {
            measure: 0,
            beat: 0,
            occurrence: 0,
            media_micros: 500_000,
            auto: false,
        }],
        ..MediaState::default()
    };
    app.apply_command(
        gscore_edit::Command::SetSongMedia {
            state: Some(state.to_json()),
        },
        false,
    );
    let tab = app.tabs.first().expect("a tab");
    let song = app.song_with_state(tab);
    let bytes = gscore_io::export_to_bytes(&song, gscore_io::FileFormat::Gp).expect("save");
    let imported = gscore_io::import_guitar_pro_from_bytes(&bytes).expect("open");
    let opened = with_song_state(imported.song);
    assert_eq!(MediaState::of_song(&opened), Some(state));
}

#[test]
fn a_share_link_brings_the_sync_points_also_as_gp8_automations() {
    use super::super::media::{MediaPoint, MediaSource, MediaState, VideoLink};

    let mut app = app_with_song("song.gp", 4);
    let state = MediaState {
        source: Some(MediaSource::Local {
            path: "/x/take.wav".to_owned(),
            name: "take.wav".to_owned(),
        }),
        videos: vec![VideoLink {
            video: "aB3_dE5-gH7".to_owned(),
            title: String::new(),
            offset_micros: 1_500_000,
        }],
        points: vec![
            MediaPoint {
                measure: 0,
                beat: 0,
                occurrence: 0,
                media_micros: 500_000,
                auto: false,
            },
            MediaPoint {
                measure: 2,
                beat: 0,
                occurrence: 0,
                media_micros: 5_000_000,
                auto: true,
            },
        ],
        ..MediaState::default()
    };
    app.apply_command(
        gscore_edit::Command::SetSongMedia {
            state: Some(state.to_json()),
        },
        false,
    );
    let tab = app.tabs.first().expect("a tab");
    let options = super::super::share_song::ShareOptions::all(1, 1);
    let shared = app.song_to_share(tab, &options).expect("shared");
    // The link sends the points once, in the state...
    assert_eq!(shared.embedded_sync_points().count(), 0);
    let payload = gscore_io::share_bytes(&shared).expect("shared");
    let read = gscore_io::import_shared_bytes(&payload).expect("read").song;
    // ...and the recipient makes the GP8 automations from it, for a file saved later.
    let opened = with_link_sync_points(read);
    let gp8: Vec<_> = opened.embedded_sync_points().collect();
    assert_eq!(gp8.len(), 2);
    assert_eq!(gp8.first().map(|point| point.bar), Some(0));
    assert!(
        gp8.first()
            .is_some_and(|point| point.frame_offset.is_some())
    );
    // The video and offset come in the notes, without the recording.
    let read = opened;
    // A shared song opens through the notes state, as Open does.
    let opened = with_song_state(read.clone());
    let media = MediaState::of_song(&opened).expect("media");
    assert_eq!(media.source, None);
    assert_eq!(media.videos, state.videos);
    assert_eq!(media.points, state.points);
    assert_eq!(read.embedded_sync_points().count(), 2);
}

/// Lets the Share Link window's background build report.
fn share_link_of(app: &mut GuitarScoreApp, ctx: &egui::Context) -> Option<String> {
    use super::super::share_dialog::{ShareBuild, ShareDialog};
    while app.tasks.busy() {
        std::thread::sleep(std::time::Duration::from_millis(5));
        app.handle_events(ctx);
    }
    match &app.share_dialog {
        Some(ShareDialog::Make(make)) => match &make.build {
            ShareBuild::Ready { url, .. } => Some(url.clone()),
            _ => None,
        },
        _ => None,
    }
}

#[test]
fn the_share_window_builds_again_for_new_options_and_a_changed_song() {
    use super::super::share_dialog::ShareDialog;

    let ctx = egui::Context::default();
    let mut app = app_with_song("song.gp", 4);
    app.apply_command(
        gscore_edit::Command::InsertTrack {
            at: gscore_model::TrackIndex::new(1),
        },
        false,
    );
    // A note on the first track, so the links of each track differ.
    app.tabs[0]
        .document
        .editor_mut()
        .perform(gscore_edit::Action::Digit(5), 0)
        .expect("a note");
    app.share_link_active(&ctx);
    let both = share_link_of(&mut app, &ctx).expect("a link of both tracks");

    let Some(ShareDialog::Make(make)) = &mut app.share_dialog else {
        panic!("the make window");
    };
    assert_eq!(make.tracks.len(), 2);
    make.options.tracks = vec![true, false];
    app.share_options_changed(&ctx);
    let one = share_link_of(&mut app, &ctx).expect("a link of one track");
    assert!(one.len() < both.len(), "{} < {}", one.len(), both.len());

    // A track deleted while the window is open: the checkboxes are read again rather
    // than pointing at the wrong tracks, and the link is built again.
    app.apply_command(
        gscore_edit::Command::DeleteTrack {
            track: gscore_model::TrackIndex::new(0),
        },
        false,
    );
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.show_share_dialog(ui.ctx());
    });
    output.textures_delta.clear();
    let Some(ShareDialog::Make(make)) = &app.share_dialog else {
        panic!("the make window stays");
    };
    assert!(make.tracks_changed);
    assert_eq!(make.options.tracks, vec![true]);
    // Only the second track (empty, unticked before) is left, and the link is its.
    let after = share_link_of(&mut app, &ctx).expect("a link of the remaining track");
    assert_ne!(after, one);
}

/// A tab with `measures` empty 4/4 bars on a six-string guitar, opened from `path`.
fn app_with_song(path: &str, measures: usize) -> GuitarScoreApp {
    let ctx = egui::Context::default();
    let mut app = GuitarScoreApp::with_settings(
        &ctx,
        None,
        Keymap::default(),
        None,
        Settings::default(),
        None,
    );
    let song =
        gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], measures).expect("song");
    app.push_tab(Document::new(
        PathBuf::from(path),
        song,
        gscore_session::FileFormat::Gp,
    ));
    app
}

/// Puts the active tab's cursor at `measure`/`beat`/`string` (all exist in the test songs).
fn move_cursor(app: &mut GuitarScoreApp, measure: usize, beat: usize, string: u8) {
    let mut cursor = gscore_edit::Cursor::start(gscore_model::TrackIndex::new(0));
    cursor.measure = gscore_model::MeasureIndex::new(measure);
    cursor.beat = gscore_model::BeatIndex::new(beat);
    cursor.string = string;
    app.document_mut()
        .expect("document")
        .editor_mut()
        .set_cursor(cursor);
}

#[test]
fn opening_a_file_returns_to_the_cursor_and_selection_it_was_left_at() {
    let path = PathBuf::from("remembered.gp");
    let mut settings = Settings::default();
    settings.remember_position(FilePosition {
        path: path.clone(),
        track: 0,
        staff: 0,
        measure: 2,
        voice: 0,
        beat: 1,
        string: 3,
        shown_track: 0,
        score: FileScore::One,
        selection: Some(FileSelection::Beats {
            track: 0,
            staff: 0,
            voice: 0,
            anchor_measure: 1,
            anchor_beat: 0,
            focus_measure: 2,
            focus_beat: 1,
        }),
    });
    let ctx = egui::Context::default();
    let mut app =
        GuitarScoreApp::with_settings(&ctx, None, Keymap::default(), None, settings, None);
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 4).expect("song");
    app.push_tab(Document::new(
        path.clone(),
        song,
        gscore_session::FileFormat::Gp,
    ));
    app.restore_position(&path);
    let editor = app.document().expect("document").editor();
    assert_eq!(editor.cursor().measure.get(), 2);
    assert_eq!(editor.cursor().beat.get(), 1);
    assert_eq!(editor.cursor().string, 3);
    let selection = editor.selection().expect("the selection came back");
    assert_eq!(selection.first_measure().get(), 1);
    assert_eq!(selection.last_measure().get(), 2);
}

#[test]
fn a_measure_selection_comes_back_to_the_grid_too() {
    let path = PathBuf::from("bars.gp");
    let mut settings = Settings::default();
    settings.remember_position(FilePosition {
        path: path.clone(),
        measure: 1,
        selection: Some(FileSelection::Measures {
            anchor: 1,
            focus: 2,
            track: None,
        }),
        ..FilePosition::default()
    });
    let ctx = egui::Context::default();
    let mut app =
        GuitarScoreApp::with_settings(&ctx, None, Keymap::default(), None, settings, None);
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 3).expect("song");
    app.push_tab(Document::new(
        path.clone(),
        song,
        gscore_session::FileFormat::Gp,
    ));
    app.restore_position(&path);
    let selection = app.selection().expect("the grid shows the selection");
    assert_eq!(selection.anchor, 1);
    assert_eq!(selection.focus, 2);
    assert_eq!(selection.track, None);
}

#[test]
fn a_stored_place_that_no_longer_exists_is_clamped_or_dropped() {
    let path = PathBuf::from("shorter.gp");
    let mut settings = Settings::default();
    settings.remember_position(FilePosition {
        path: path.clone(),
        measure: 99,
        beat: 99,
        selection: Some(FileSelection::Beats {
            track: 0,
            staff: 0,
            voice: 0,
            anchor_measure: 99,
            anchor_beat: 99,
            focus_measure: 99,
            focus_beat: 99,
        }),
        ..FilePosition::default()
    });
    let ctx = egui::Context::default();
    let mut app =
        GuitarScoreApp::with_settings(&ctx, None, Keymap::default(), None, settings, None);
    let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("song");
    app.push_tab(Document::new(
        path.clone(),
        song,
        gscore_session::FileFormat::Gp,
    ));
    app.restore_position(&path);
    let editor = app.document().expect("document").editor();
    assert_eq!(editor.cursor().measure.get(), 1);
    assert!(editor.selection().is_none());
}

#[test]
fn the_settings_remember_where_each_open_tab_is() {
    let mut app = app_with_song("place.gp", 4);
    move_cursor(&mut app, 2, 1, 4);
    let document = app.document_mut().expect("document");
    document
        .editor_mut()
        .set_selection(Some(gscore_edit::Selection::Measures {
            anchor: gscore_model::MeasureIndex::new(1),
            focus: gscore_model::MeasureIndex::new(2),
            track: None,
        }));
    let settings = app.settings();
    let stored = settings
        .position_for(Path::new("place.gp"))
        .expect("the place is remembered");
    assert_eq!(stored.measure, 2);
    assert_eq!(stored.beat, 1);
    assert_eq!(stored.string, 4);
    assert_eq!(
        stored.selection,
        Some(FileSelection::Measures {
            anchor: 1,
            focus: 2,
            track: None,
        })
    );
}

/// A song of three tracks with the score views `views`, each of the last two tracks.
fn song_with_views(views: &[&str]) -> gscore_model::Song {
    let tunings = [gscore_model::testing::GUITAR_6; 3];
    let mut song = gscore_model::testing::song(&tunings, 2).expect("song");
    let views: Vec<_> = views
        .iter()
        .map(|name| gscore_model::ScoreView {
            name: (*name).to_owned(),
            tracks: [1, 2]
                .map(|track| gscore_model::ViewTrack {
                    track: gscore_model::TrackIndex::new(track),
                    staves: gscore_model::TrackStaves::TAB_ONLY,
                })
                .to_vec(),
            hide_empty_staves: false,
        })
        .collect();
    let _change = song.set_score_views(&views).expect("views");
    song
}

/// The tracks a score shows come back when its file is opened again, a score view by
/// its name; all tracks when that view is gone.
#[test]
fn opening_a_file_shows_the_tracks_it_was_left_with() {
    use super::super::score_view::ScoreTracks;
    let path = PathBuf::from("band.gp");
    let left = ["Rhythm", "Solo"];
    for (shown, views, back) in [
        (ScoreTracks::Cursor, left.as_slice(), ScoreTracks::Cursor),
        (ScoreTracks::All, left.as_slice(), ScoreTracks::All),
        (ScoreTracks::View(1), left.as_slice(), ScoreTracks::View(1)),
        // Moved to the front meanwhile, then gone.
        (
            ScoreTracks::View(1),
            ["Solo", "Rhythm"].as_slice(),
            ScoreTracks::View(0),
        ),
        (
            ScoreTracks::View(1),
            ["Rhythm"].as_slice(),
            ScoreTracks::All,
        ),
    ] {
        let mut app = app_with_song("unused.gp", 1);
        app.remove_tab(0);
        let open = |app: &mut GuitarScoreApp, views: &[&str]| {
            app.push_tab(Document::new(
                path.clone(),
                song_with_views(views),
                gscore_session::FileFormat::Gp,
            ));
            app.restore_position(&path);
        };
        open(&mut app, &left);
        assert_eq!(app.tabs[0].score, ScoreTracks::Cursor, "a new file");
        app.choose_score_tracks(shown);
        app.remove_tab(0);
        open(&mut app, views);
        assert_eq!(app.tabs[0].score, back, "left with {shown:?}");
    }
}

#[test]
fn closing_a_tab_keeps_its_place_for_the_next_open() {
    let mut app = app_with_song("closed.gp", 4);
    move_cursor(&mut app, 2, 1, 4);
    app.remove_tab(0);
    assert_eq!(app.tab_count(), 0);
    let settings = app.settings();
    let stored = settings
        .position_for(Path::new("closed.gp"))
        .expect("the closed tab's place stays");
    assert_eq!(stored.measure, 2);
}

/// Marks moved by hand come back with a saved file and a share link, and a song changed in
/// another program says which bars lost theirs.
#[test]
fn moved_marks_travel_with_the_file_and_the_link() {
    use gscore_model::{MeasureIndex, Song, TrackIndex};
    use gscore_session::FileFormat;
    let mut song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 3).unwrap();
    let at = |measure: usize| gscore_model::BeatPosition {
        track: TrackIndex::new(0),
        staff: gscore_model::StaffIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: gscore_model::VoiceIndex::new(0),
        beat: gscore_model::BeatIndex::new(0),
    };
    let string = |number: u8| gscore_model::StringNumber::new(number).unwrap();
    let fret = |number: u8| gscore_model::Fret::new(number).unwrap();
    let mark = gscore_model::BeatMark {
        kind: gscore_model::MarkKind::Dynamic,
        string: None,
    };
    let place = gscore_model::MarkPlace {
        x: 25,
        y: 300,
        line: gscore_model::StaffLine::TabTop,
        staves: gscore_model::TrackStaves::NOTATION_AND_TAB,
        ends: gscore_model::MarkEnds::default(),
    };
    for measure in [0, 2] {
        let _ = song.set_note(at(measure), string(2), fret(3)).unwrap();
        let _ = song.set_mark_place(at(measure), mark, Some(place)).unwrap();
    }
    let mut app = app_with_tabs(0);
    app.push_tab(Document::unsaved("song.gp".into(), song, FileFormat::Gp));
    let tab = app.tabs.first().unwrap();
    let moved = |song: &Song| {
        [0, 2]
            .map(|bar| song.mark_place(at(bar), mark, gscore_model::TrackStaves::NOTATION_AND_TAB))
    };

    let options = super::super::share_song::ShareOptions::all(1, 0);
    let shared = app.song_to_share(tab, &options).unwrap();
    let bytes = gscore_io::share_bytes(&shared).unwrap();
    let read = gscore_io::import_shared_bytes(&bytes).unwrap().song;
    let (opened, told) = with_song_state_told(read);
    assert_eq!((moved(&opened), told), ([Some(place); 2], None));

    let saved = app.song_with_state(tab);
    let bytes = gscore_io::export_to_bytes(&saved, FileFormat::Gp).unwrap();
    let mut read = gscore_io::import_guitar_pro_from_bytes(&bytes)
        .unwrap()
        .song;
    let (opened, told) = with_song_state_told(read.clone());
    assert_eq!((moved(&opened), told), ([Some(place); 2], None));

    let _ = read.set_note(at(2), string(3), fret(5)).unwrap();
    let (opened, told) = with_song_state_told(read);
    assert_eq!(moved(&opened), [Some(place), None]);
    assert_eq!(
        told.as_deref(),
        Some("Moved marks in bar 3 were put back, because the notes there have changed.")
    );
}

/// Songs that later starts hand over become tabs, one that is open already is shown.
#[test]
fn files_of_later_starts_open_as_tabs() {
    use crate::single_window::{Folder, Listener, hand_over_at};
    let dir = Folder::new();
    let at = dir.0.join("window.json");
    let songs = ["one.gp", "two.gp"].map(|name| dir.0.join(name));
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    for song in &songs {
        std::fs::copy(&data, song).unwrap();
    }
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(0);
    app.later_starts = Some(Listener::at(&at, "v1", Box::new(|_| {})).unwrap());
    // Two at once, as when two files are opened from the file manager.
    for song in &songs {
        assert!(hand_over_at(&at, "v1", Some(song), None).is_some());
    }
    app.open_from_later_starts(&ctx);
    let started = crate::Instant::now();
    while app.tabs.len() < 2 && started.elapsed().as_secs() < 20 {
        settle(&mut app, &ctx);
    }
    let open = |app: &GuitarScoreApp, tab: usize| {
        app.tabs[tab].document.reopen_path().map(Path::to_path_buf)
    };
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(open(&app, app.active).as_ref(), Some(&songs[1]));
    assert!(hand_over_at(&at, "v1", Some(&songs[0]), None).is_some());
    app.open_from_later_starts(&ctx);
    assert_eq!(app.tabs.len(), 2);
    assert_eq!(open(&app, app.active).as_ref(), Some(&songs[0]));
    // Only brought forward: nothing opens. Once the window closes, starts are on their own.
    assert!(hand_over_at(&at, "v1", None, None).is_some());
    app.open_from_later_starts(&ctx);
    assert_eq!(app.tabs.len(), 2);
    app.shutdown();
    assert!(hand_over_at(&at, "v1", None, None).is_none());
}

/// A recording saved in the file plays where its own file is missing, stays when the song is
/// saved there, never goes into a share link, and leaves the file when it is unlinked.
#[test]
fn a_recording_saved_in_the_file_goes_with_the_song() {
    use crate::app::media::{MediaPoint, MediaSource, MediaState};
    let dir = crate::single_window::Folder::new();
    let (path, wav) = (dir.0.join("song.gp"), dir.0.join("take.wav"));
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/basic/note_lengths.gp");
    std::fs::copy(data, &path).unwrap();
    // Twelve seconds of a tone, 16 bits mono at 8 kHz.
    let samples = (0..96_000_i32).map(|i| ((f64::from(i) * 0.3).sin() * 9_000.0) as i16);
    let sound: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + sound.len() as u32).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend([8_000_u32.to_le_bytes(), 16_000_u32.to_le_bytes()].concat());
    bytes.extend(b"\x02\0\x10\0data");
    bytes.extend((sound.len() as u32).to_le_bytes());
    bytes.extend(sound);
    std::fs::write(&wav, bytes).unwrap();

    let ctx = egui::Context::default();
    let open = || {
        let mut app = app_with_tabs(0);
        app.open(path.clone(), &ctx);
        settle(&mut app, &ctx);
        app.sync_recording(&ctx);
        settle(&mut app, &ctx);
        app
    };
    let save = |app: &mut GuitarScoreApp| {
        app.save_song(&ctx);
        settle(app, &ctx);
        assert!(!app.tabs[0].document.is_dirty(), "{:?}", app.notice);
        gscore_session::open(&path).unwrap().song
    };
    let mut app = open();
    assert_eq!(app.recording_in_file(), (false, Some("No audio is linked")));
    let point = |measure, media_micros| MediaPoint {
        measure,
        beat: 0,
        occurrence: 0,
        media_micros,
        auto: false,
    };
    let state = MediaState {
        source: Some(MediaSource::Local {
            path: wav.to_string_lossy().into_owned(),
            name: "take.wav".to_owned(),
        }),
        points: vec![point(0, 500_000), point(4, 8_500_000)],
        ..MediaState::default()
    };
    app.apply_command(
        gscore_edit::Command::SetSongMedia {
            state: Some(state.to_json()),
        },
        false,
    );
    assert!(save(&mut app).embedded_audio().is_none(), "only the link");
    app.save_recording_in_file(true);
    assert_eq!(app.recording_in_file(), (true, None));
    let saved = save(&mut app);
    let audio = saved.embedded_audio().expect("the take is in the file");
    assert!(audio.asset_path.unwrap().ends_with(".ogg"));
    assert!(audio.bytes.len() < 100_000, "{}", audio.bytes.len());
    // As Guitar Pro 8 counts: from where bar 1 is pinned.
    assert_eq!(audio.frame_padding, -22_050);
    let frames = |song: &gscore_model::Song| -> Vec<Option<i64>> {
        song.embedded_sync_points()
            .map(|point| point.frame_offset)
            .collect()
    };
    assert_eq!(frames(&saved), [Some(0), Some(352_800)]);

    // Another computer: no take.
    std::fs::remove_file(&wav).unwrap();
    let mut app = open();
    assert!(app.recording_plays_or_decodes() && !app.recording.missing);
    assert!(app.recording.error.is_none(), "{:?}", app.recording.error);
    let mut moved = MediaState::of_song(app.tabs[0].document.song()).unwrap();
    assert_eq!(moved.points, state.points);
    moved.points[1].media_micros = 9_500_000;
    app.apply_command(
        gscore_edit::Command::SetSongMedia {
            state: Some(moved.to_json()),
        },
        false,
    );
    let saved = save(&mut app);
    assert_eq!(saved.embedded_audio().unwrap().frame_padding, -22_050);
    assert_eq!(frames(&saved), [Some(0), Some(396_900)]);

    // A share link holds neither the audio nor its name.
    let options = super::super::share_song::ShareOptions::all(1, 0);
    let shared = app.song_to_share(&app.tabs[0], &options).unwrap();
    let link = gscore_io::share_bytes(&shared).unwrap();
    let arrived = gscore_io::import_shared_bytes(&link).unwrap().song;
    assert!(shared.embedded_audio().is_none() && arrived.embedded_audio().is_none());
    assert!(!format!("{arrived:?}{shared:?}").contains("take.wav"));
    assert!(link.len() < 20_000, "{}", link.len());

    app.unlink_recording();
    assert!(save(&mut app).embedded_audio().is_none());
    let app = open();
    assert!(!app.links_recording(), "it does not come back");
}

/// The recording's effects are the song's: one undo step per change, heard at once, gone
/// with the recording.
#[test]
fn the_recordings_effects_follow_the_song() {
    use crate::app::media::{MediaSource, MediaState};
    use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting};
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(1);
    app.open_recording_chain_window();
    assert!(app.recording_chain_window.is_none(), "no recording yet");
    let state = MediaState {
        source: Some(MediaSource::Local {
            path: "/nowhere/take.ogg".to_owned(),
            name: "take.ogg".to_owned(),
        }),
        ..MediaState::default()
    };
    let state = Some(state.to_json());
    app.apply_command(gscore_edit::Command::SetSongMedia { state }, false);
    app.toggle_recording_chain_window();
    assert!(app.recording_chain_window.is_some());

    let mut chain = ChainSetting::default();
    chain.blocks[0] = BlockSetting::of(BlockChoice::Eq);
    app.set_recording_chain(chain.clone());
    app.sync_recording(&ctx);
    assert_eq!(app.playback.recording_chain(), &chain);
    app.apply_command(gscore_edit::Command::Undo, false);
    app.sync_recording(&ctx);
    assert_eq!(app.playback.recording_chain(), &ChainSetting::default());
    app.apply_command(gscore_edit::Command::Redo, false);
    app.sync_recording(&ctx);
    assert_eq!(app.recording_chain(), chain);

    app.unlink_recording();
    app.sync_recording(&ctx);
    assert_eq!(app.recording_chain(), ChainSetting::default());
    assert_eq!(app.playback.recording_chain(), &ChainSetting::default());
}
