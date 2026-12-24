//! Questions about unsaved edits, external changes and potential save losses.

use super::{Dialog, GuitarScoreApp, PathBuf, TabId, Then};
use crate::app::alert::{AlertIcon, Answer, Reply, alert};

/// How many lost details a dialog lists before "and N more".
const SHOWN_LOSSES: usize = 8;

impl GuitarScoreApp {
    /// Shows the pending question, if any, as a modal window.
    pub(in crate::app) fn show_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        match dialog {
            Dialog::Unsaved(id) => self.unsaved_dialog(ctx, id),
            Dialog::Losses { path, details } => self.losses_dialog(ctx, path, &details),
            Dialog::ReadBack { path, details } => self.read_back_dialog(ctx, path, &details),
            #[cfg(not(target_arch = "wasm32"))]
            Dialog::ChangedOnDisk { path } => self.changed_on_disk_dialog(ctx, path),
            Dialog::UnlinkAudio => self.unlink_recording_dialog(ctx),
            Dialog::MergeHow => self.merge_how_dialog(ctx),
            Dialog::Recover(session) => self.recover_dialog(ctx, *session),
            #[cfg(target_arch = "wasm32")]
            Dialog::RecoverCopy(copy) => self.recover_copy_dialog(ctx, copy),
        }
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context, id: TabId) {
        let title = self
            .tab_index(id)
            .and_then(|index| self.tabs.get(index))
            .map_or_else(String::new, |tab| tab.display_title());
        let reply = alert(
            ctx,
            "Unsaved changes",
            AlertIcon::Warning,
            &format!("Save the changes to “{title}”?"),
            |ui| {
                ui.label("Your changes are lost if you go on without saving them.");
            },
            &[
                Answer {
                    text: "Discard changes",
                    main: false,
                },
                Answer {
                    text: "Cancel",
                    main: false,
                },
                Answer {
                    text: "Save",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(2) => {
                self.dialog = None;
                self.save_tab(id, Some(Then::CloseTab), ctx);
            }
            Reply::Answer(0) => {
                self.dialog = None;
                self.discard_changes(id, ctx);
            }
            Reply::Answer(_) | Reply::Closed => {
                self.dialog = None;
                // A cancelled or dismissed question about closing the window leaves it open;
                // a fresh close asks again.
                self.save_close.cancel_close();
                #[cfg(not(target_arch = "wasm32"))]
                self.cancel_pending_update();
            }
            Reply::Open => {}
        }
    }

    /// The file changed on disk since it was opened or saved here: replace it, save the
    /// song elsewhere, or leave both alone.
    #[cfg(not(target_arch = "wasm32"))]
    fn changed_on_disk_dialog(&mut self, ctx: &egui::Context, path: PathBuf) {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        let reply = alert(
            ctx,
            "File changed on disk",
            AlertIcon::Warning,
            &format!("“{name}” was changed by another program"),
            |ui| {
                ui.label(
                    "It changed after you opened or last saved it here. Saving replaces \
                     those changes with this song.",
                );
            },
            &[
                Answer {
                    text: "Cancel",
                    main: false,
                },
                Answer {
                    text: "Replace",
                    main: false,
                },
                Answer {
                    text: "Save as…",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(1) => {
                self.dialog = None;
                self.start_save(path, false, ctx);
            }
            Reply::Answer(2) => {
                self.dialog = None;
                self.save_as(ctx);
            }
            Reply::Answer(_) | Reply::Closed => {
                self.dialog = None;
                self.abandon_save();
            }
            Reply::Open => {}
        }
    }

    /// Guitar Pro 7 has no place for some details: a limit of the format, stated plainly.
    fn losses_dialog(&mut self, ctx: &egui::Context, path: PathBuf, details: &[String]) {
        let reply = alert(
            ctx,
            "Save as Guitar Pro 7",
            AlertIcon::Warning,
            "Guitar Pro 7 cannot keep these details",
            |ui| {
                ui.label("The file can still be saved, with these details changed:");
                for detail in details.iter().take(SHOWN_LOSSES) {
                    ui.label(format!("• {detail}"));
                }
                if details.len() > SHOWN_LOSSES {
                    ui.label(
                        egui::RichText::new(format!(
                            "and {} more",
                            details.len().saturating_sub(SHOWN_LOSSES)
                        ))
                        .weak(),
                    );
                }
            },
            &[
                Answer {
                    text: "Cancel",
                    main: false,
                },
                Answer {
                    text: "Save anyway",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(1) => {
                self.dialog = None;
                self.start_save(path, true, ctx);
            }
            Reply::Answer(_) | Reply::Closed => {
                self.dialog = None;
                self.abandon_save();
            }
            Reply::Open => {}
        }
    }

    /// The file would read back differently from the song: a defect in GuitarScore, not a
    /// format limit. The user may still write it.
    fn read_back_dialog(&mut self, ctx: &egui::Context, path: PathBuf, details: &[String]) {
        let reply = alert(
            ctx,
            "Save as Guitar Pro 7",
            AlertIcon::Warning,
            "The saved file would differ from the song",
            |ui| {
                ui.label(
                    "This is a problem in GuitarScore, not a limit of Guitar Pro 7: the \
                     file written now would read back differently.",
                );
                ui.add_space(2.0);
                for detail in details.iter().take(SHOWN_LOSSES) {
                    ui.label(format!("• {detail}"));
                }
                if details.len() > SHOWN_LOSSES {
                    ui.label(
                        egui::RichText::new(format!(
                            "and {} more",
                            details.len().saturating_sub(SHOWN_LOSSES)
                        ))
                        .weak(),
                    );
                }
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(
                        "Saving anyway keeps the file as GuitarScore reads it back. Please \
                         report this with Help › Report a Problem.",
                    )
                    .small()
                    .weak(),
                );
            },
            &[
                Answer {
                    text: "Save anyway",
                    main: false,
                },
                Answer {
                    text: "Cancel",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(0) => {
                self.dialog = None;
                self.start_save(path, true, ctx);
            }
            Reply::Answer(_) | Reply::Closed => {
                self.dialog = None;
                self.abandon_save();
            }
            Reply::Open => {}
        }
    }
}
