//! Crash recovery in the app: at the start, documents a crash left in the recovery
//! directory are offered one by one (Restore, Discard, Later); a restored document opens
//! with its edits and undo history, unsaved.

use std::path::{Path, PathBuf};

use gscore_session::FoundSession;

use super::GuitarScoreApp;
use super::alert::{AlertIcon, Answer, Reply, alert};
use super::files::Dialog;
use crate::document::Document;
use crate::tasks::RecoveredDocument;

impl GuitarScoreApp {
    /// Looks for crashed documents once, in the background.
    pub(super) fn search_recoverable(&mut self, ctx: &egui::Context) {
        if self.recovery_searched {
            return;
        }
        self.recovery_searched = true;
        if let Some(dir) = self.recovery_dir.clone()
            && let Err(error) = self.tasks.find_recoverable(dir, ctx)
        {
            self.notice = Some(error);
        }
    }

    /// The search finished: ask about the first one.
    pub(super) fn found_recoverable(&mut self, mut sessions: Vec<FoundSession>) {
        // The last session's tabs must not reopen as well: the recovered document takes
        // that tab (or replaces it if the file is already open). Skipping them here also
        // saves reading every file twice; an open that is already running is caught by
        // `Event::Opened`'s one-tab-per-path check.
        let recovered: Vec<PathBuf> = sessions
            .iter()
            .filter_map(|session| session.source.clone())
            .collect();
        self.pending_opens.retain(|path| {
            !recovered
                .iter()
                .any(|source| crate::settings::same_file(source, path))
        });
        // Asked newest first; `pop` takes from the end.
        sessions.reverse();
        self.recoverable = sessions;
        self.ask_next_recovery();
    }

    /// Asks about the next crashed document, unless another question is open.
    fn ask_next_recovery(&mut self) {
        if self.dialog.is_none()
            && let Some(session) = self.recoverable.pop()
        {
            self.dialog = Some(Dialog::Recover(Box::new(session)));
        }
    }

    /// Restores `session` in the background.
    pub(super) fn start_recovery(&mut self, session: FoundSession, ctx: &egui::Context) {
        let Some(dir) = self.recovery_dir.clone() else {
            return;
        };
        let options = self.settings.recovery_options();
        if let Err(error) = self.tasks.recover(session, dir, options, ctx) {
            self.notice = Some(error);
        }
    }

    /// A recovery finished: open the document, or say why not (the folder stays).
    pub(super) fn recovered(
        &mut self,
        session: &FoundSession,
        result: Result<Box<RecoveredDocument>, String>,
    ) {
        match result {
            Ok(document) => {
                let RecoveredDocument {
                    recovered,
                    journal,
                    disk,
                    file_changed,
                } = *document;
                let (journal, problem) = match journal {
                    Ok(journal) => (Some(journal), None),
                    Err(error) => (
                        None,
                        Some(format!(
                            "{error}. The recovered song is not protected against another \
                             crash; save it soon."
                        )),
                    ),
                };
                // The file may already be open: the last session reopens it while the
                // crash recovery asks about the same path. Restore into that tab, never
                // into a second one for the same file. But a tab with unsaved work (of an
                // earlier crash of this file, or edited meanwhile) keeps it: this one then
                // opens beside it as a song of its own.
                let open = recovered
                    .source
                    .as_deref()
                    .and_then(|path| self.find_open_tab(path));
                let taken = open
                    .and_then(|index| self.tabs.get(index))
                    .is_some_and(|tab| tab.document.is_dirty());
                // Where the user was when it crashed, checked against the song below.
                let place = recovered
                    .place
                    .as_deref()
                    .and_then(super::file_position::recorded_place);
                // Without a file name, a format other than `.gp` makes Save ask for one. A
                // recovered document with a source file can be reopened next time.
                let reopenable = recovered.source.is_some() && !taken;
                let (path, format) = match &recovered.source {
                    Some(path) if taken => (beside(path), gscore_session::FileFormat::Gpx),
                    Some(path) => (path.clone(), recovered.format),
                    None => (
                        PathBuf::from("Recovered.gp"),
                        gscore_session::FileFormat::Gpx,
                    ),
                };
                // How many of them came back is not known when some did not.
                let known = if recovered.lost > 0 {
                    0
                } else {
                    session.changes
                };
                let mut status = format!("Recovered {}, not saved yet", changes(known, ""));
                if recovered.lost > 0 {
                    status.push_str("; the last ones could not be recovered");
                }
                if recovered.from_snapshot {
                    status.push_str("; undo starts at the last snapshot");
                }
                if taken {
                    status.push_str("; opened as a copy, as the file is open with other edits");
                }
                let document =
                    Document::recovered(path, recovered.editor, format, journal, reopenable);
                match open.filter(|_| !taken) {
                    Some(index) => {
                        let id = self.tabs.get(index).map(|tab| tab.id);
                        if let (Some(id), Some(tab)) = (id, self.tabs.get_mut(index)) {
                            let replacement = super::tab::Tab::replacing(id, document);
                            let previous = std::mem::replace(tab, replacement);
                            // The file-open tab's own journal has no edits to recover;
                            // close it, or its folder is offered at the next start.
                            previous.document.close(false);
                            self.active = index;
                            self.playback.song_changed();
                            self.playback.preload_synth();
                        }
                    }
                    None => self.push_tab(document),
                }
                // A copy is no file yet: its Save asks where.
                if !taken && let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.disk = disk;
                    tab.overtaken = file_changed;
                }
                if let Some(place) = place {
                    self.apply_position(&place);
                }
                self.status = Some(status);
                self.notice = problem;
            }
            Err(error) => {
                self.notice = Some(format!(
                    "Could not recover {}: {error}. The recovery files stay in {}.",
                    describe(session),
                    session.dir.display()
                ));
            }
        }
        self.ask_next_recovery();
    }

    /// The question about one crashed document.
    pub(super) fn recover_dialog(&mut self, ctx: &egui::Context, session: FoundSession) {
        let text = format!(
            "GuitarScore did not close normally while {} had {}. {} can be brought back.",
            describe(&session),
            changes(session.changes, "unsaved "),
            if session.changes == 1 { "It" } else { "They" }
        );
        let reply = alert(
            ctx,
            "Recovery",
            AlertIcon::Restore,
            "Recover unsaved changes?",
            |ui| {
                ui.label(text);
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new("Later keeps them for the next start.")
                        .small()
                        .weak(),
                );
            },
            &[
                Answer {
                    text: "Discard",
                    main: false,
                },
                Answer {
                    text: "Later",
                    main: false,
                },
                Answer {
                    text: "Restore",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(2) => {
                self.dialog = None;
                self.start_recovery(session, ctx);
            }
            Reply::Answer(0) => {
                self.dialog = None;
                // File work off the UI thread; if it fails, the folder is offered again.
                let _ = std::thread::Builder::new()
                    .name("gscore-discard".to_owned())
                    .spawn(move || gscore_session::discard(&session));
                self.ask_next_recovery();
            }
            Reply::Answer(_) | Reply::Closed => {
                // Kept for the next start.
                self.dialog = None;
                self.ask_next_recovery();
            }
            Reply::Open => {}
        }
    }
}

/// The name of a recovered copy of `path`, whose own tab has other edits.
fn beside(path: &Path) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    path.with_file_name(format!("{name} (recovered).gp"))
}

/// "7 unsaved changes" (`kind` is "unsaved "), without a number when it is not known.
fn changes(count: usize, kind: &str) -> String {
    match count {
        0 => format!("{kind}changes"),
        1 => format!("1 {kind}change"),
        count => format!("{count} {kind}changes"),
    }
}

/// The document's file name, for the question.
fn describe(session: &FoundSession) -> String {
    session
        .source
        .as_deref()
        .and_then(|path| path.file_name())
        .map_or_else(
            || "a new song".to_owned(),
            |name| format!("“{}”", name.to_string_lossy()),
        )
}
