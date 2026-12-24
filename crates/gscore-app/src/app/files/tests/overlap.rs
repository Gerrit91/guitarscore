//! Deliver save completion only after a competing action, without a real disk or timer.

use super::*;
use crate::tasks::Event;
use gscore_edit::Action;

fn begin(app: &mut GuitarScoreApp) -> Event {
    let tab = &mut app.tabs[0];
    assert!(app.save_close.begin(tab.id, None));
    Event::Saved {
        path: tab.document.path().to_path_buf(),
        revision: tab.document.save_started(),
        result: Ok("Saved".to_owned()),
        disk: None,
    }
}

fn finish(app: &mut GuitarScoreApp, result: Event) {
    let ctx = egui::Context::default();
    app.tasks.deliver(result, &ctx);
    app.handle_events(&ctx);
    assert_eq!(app.save_close.saving_tab(), None);
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn a_failed_save_releases_the_slot_and_cancels_the_close() {
    let mut app = app_with_tabs(1);
    let tab = &mut app.tabs[0];
    tab.document
        .editor_mut()
        .perform(Action::Digit(2), 0)
        .unwrap();
    assert!(app.save_close.begin(tab.id, Some(Then::CloseTab)));
    finish(&mut app, Event::SaveFailed("save failed".to_owned()));
    assert!(app.tabs[0].document.is_dirty());
    assert_eq!(app.notice.as_deref(), Some("save failed"));
    let retry = begin(&mut app);
    finish(&mut app, retry);
    assert!(!app.tabs[0].document.is_dirty());
    assert!(!app.save_close.may_close());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_busy_file_picker_cannot_leave_save_as_waiting_forever() {
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(1);
    app.tasks.pretend_dialog_open(true);
    app.save_as_active(&ctx);
    assert_eq!(app.save_close.saving_tab(), None);
    assert!(app.tasks.dialog_open());
}

#[test]
fn an_unrelated_failure_cannot_release_another_tabs_save_slot() {
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(2);
    for tab in &mut app.tabs {
        tab.document
            .editor_mut()
            .perform(Action::Digit(2), 0)
            .unwrap();
    }
    let result = begin(&mut app);
    app.active = 1;
    app.tasks
        .deliver(Event::Failed("preview failed".to_owned()), &ctx);
    app.handle_events(&ctx);
    assert_eq!(app.notice.as_deref(), Some("preview failed"));
    assert!(!app.save_close.begin(app.tabs[1].id, None));
    finish(&mut app, result);
    assert!(!app.tabs[0].document.is_dirty());
    assert!(app.tabs[1].document.is_dirty());
    assert_eq!(app.tabs[1].document.path(), Path::new("song-1.gp"));
}

#[test]
fn an_edit_after_save_started_stays_dirty_until_undone() {
    let mut app = app_with_tabs(2);
    app.tabs[0]
        .document
        .editor_mut()
        .perform(Action::Digit(2), 0)
        .unwrap();
    let result = begin(&mut app);
    app.tabs[0]
        .document
        .editor_mut()
        .perform(Action::Digit(3), 1000)
        .unwrap();
    app.active = 1;
    finish(&mut app, result);
    assert!(!app.tabs[1].document.is_dirty());
    assert!(app.tabs[0].document.is_dirty());
    app.tabs[0].document.editor_mut().undo().unwrap();
    assert!(!app.tabs[0].document.is_dirty());
}

#[test]
fn undo_during_save_holds_the_window_close_request() {
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(1);
    app.tabs[0]
        .document
        .editor_mut()
        .perform(Action::Digit(2), 0)
        .unwrap();
    let result = begin(&mut app);
    app.tabs[0].document.editor_mut().undo().unwrap();
    let mut input = egui::RawInput::default();
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .events
        .push(egui::ViewportEvent::Close);
    let mut output = ctx.run_ui(input, |ui| app.handle_close_request(ui.ctx()));
    output.textures_delta.clear();
    assert!(
        output.viewport_output[&egui::ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::CancelClose)
    );
    assert!(!app.save_close.may_close());
    finish(&mut app, result);
    app.request_close(&ctx);
    assert_eq!(app.dialog, Some(Dialog::Unsaved(app.tabs[0].id)));
}

#[test]
fn undo_during_save_cannot_silently_close_the_tab() {
    let ctx = egui::Context::default();
    for all in [false, true] {
        let mut app = app_with_tabs(1);
        let id = app.tabs[0].id;
        app.tabs[0]
            .document
            .editor_mut()
            .perform(Action::Digit(2), 0)
            .unwrap();
        let result = begin(&mut app);
        app.tabs[0].document.editor_mut().undo().unwrap();
        // Matches the old file, but the worker is writing the edited version.
        assert!(!app.tabs[0].document.is_dirty());
        if all {
            app.close_all(&ctx);
        } else {
            app.close_tab(0);
        }
        assert_eq!(app.tabs.len(), 1, "close all: {all}");
        finish(&mut app, result);
        assert!(app.tabs[0].document.is_dirty());
        app.close_tab(0);
        assert_eq!(app.dialog, Some(Dialog::Unsaved(id)));
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn changing_a_merge_choice_during_save_keeps_the_new_result_dirty() {
    use crate::app::merge::MergeAction;
    use gscore_model::{Choice, Song};

    let mut app = app_with_tabs(0);
    let mine = Song::new_score().unwrap();
    let mut theirs = mine.clone();
    let _ = theirs.set_tempo(177).unwrap();
    app.push_merge_tab(*crate::tasks::merged_load(
        None,
        mine,
        theirs,
        ("merge.gp".into(), true),
        ("Mine".into(), "Theirs".into()),
    ));
    let choose = |choice| MergeAction::Choose {
        conflict: 0,
        choice,
    };
    app.apply_merge_action(choose(Choice::Mine));
    assert_ne!(app.tabs[0].document.song().tempo(), 177);
    let result = begin(&mut app);
    app.apply_merge_action(choose(Choice::Theirs));
    finish(&mut app, result);
    assert_eq!(app.tabs[0].document.song().tempo(), 177);
    assert!(app.tabs[0].document.is_dirty());
    let result = begin(&mut app);
    finish(&mut app, result);
    assert!(!app.tabs[0].document.is_dirty());
}

#[test]
fn a_save_refused_while_closing_the_window_lets_the_next_close_ask_again() {
    let ctx = egui::Context::default();
    let mut app = app_with_tabs(2);
    for tab in &mut app.tabs {
        tab.document
            .editor_mut()
            .perform(Action::Digit(2), 0)
            .unwrap();
    }
    let ids = [app.tabs[0].id, app.tabs[1].id];
    app.request_close(&ctx);
    assert_eq!(app.dialog.take(), Some(Dialog::Unsaved(ids[0])));
    // Another save got in before the answer, so this one is refused.
    assert!(app.save_close.begin(ids[1], None));
    app.save_tab(ids[0], Some(Then::CloseTab), &ctx);
    app.continue_after_save(&ctx);
    app.request_close(&ctx);
    assert_eq!(app.dialog, Some(Dialog::Unsaved(ids[0])));
}
