//! Write a score on the desktop or in the browser and report the saved revision.

#[cfg(not(target_arch = "wasm32"))]
use super::DiskStamp;
#[cfg(target_arch = "wasm32")]
use super::download;
use super::{Event, SaveFailure, Tasks};
use gscore_model::{Difference, Song};
use gscore_session::{FileFormat, SaveError, SaveOptions};
use std::path::PathBuf;

impl Tasks {
    /// Saves `song` (editor `revision`) to `path` as `.gp` in the background, with the
    /// safe-save procedure of `gscore-session`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn save(
        &mut self,
        song: Song,
        path: PathBuf,
        revision: u64,
        allow_losses: bool,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn_with_failure("save", ctx, Event::SaveFailed, move || {
            let options = SaveOptions {
                format: FileFormat::Gp,
                allow_losses,
            };
            // A `.bak` only of a file another program wrote last (a Guitar Pro save),
            // never of one GuitarScore keeps: songs do not collect backups beside them.
            let result = match gscore_session::save_with_backup(
                &song,
                &path,
                options,
                gscore_session::Backup::OtherProgram,
            ) {
                Ok(report) => {
                    let name = path.file_name().map_or_else(
                        || path.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    let mut message = format!("Saved {name}");
                    if let Some(backup) = &report.backup {
                        message.push_str(&format!(
                            " (the version written by another program is kept as {})",
                            backup.file_name().map_or_else(
                                || backup.display().to_string(),
                                |n| n.to_string_lossy().into_owned()
                            )
                        ));
                    }
                    if !report.losses.is_empty() {
                        message.push_str(&format!(
                            "; {} detail(s) could not be kept",
                            report.losses.len()
                        ));
                    }
                    Ok(message)
                }
                Err(SaveError::Losses(losses)) => Err(SaveFailure::Losses(
                    // What becomes of each detail ("nothing became Sixteenth"): a format
                    // limit may add as well as drop (GP7's tremolo picking is per beat).
                    losses.iter().map(Difference::readable).collect(),
                )),
                Err(SaveError::ReadBackDifferences(losses)) => {
                    Err(SaveFailure::ReadBackDifferences(
                        losses.iter().map(Difference::readable).collect(),
                    ))
                }
                Err(error) => Err(SaveFailure::Other(error.to_string())),
            };
            let disk = DiskStamp::at(&path);
            Event::Saved {
                path,
                revision,
                result,
                disk,
            }
        })
    }

    /// Saves `song` by downloading it: the bytes are built in memory (the same read-back
    /// and loss check as a file save), then written to the browser's save handle.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn save(
        &mut self,
        song: Song,
        path: PathBuf,
        revision: u64,
        allow_losses: bool,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let options = SaveOptions {
                format: FileFormat::Gp,
                allow_losses,
            };
            let name = path.file_name().map_or_else(
                || "song.gp".to_owned(),
                |name| name.to_string_lossy().into_owned(),
            );
            let result = match gscore_session::save_bytes(&song, options) {
                Ok((bytes, losses)) => {
                    // The file the person picked in the save dialog, or a download.
                    let written = match crate::browser_save::handle(&path) {
                        Some(handle) => crate::browser_save::write(&handle, &bytes)
                            .await
                            .map_err(|error| format!("cannot write {name}: {error}")),
                        None => download(&name, &bytes)
                            .map_err(|error| format!("cannot download {name}: {error}")),
                    };
                    match written {
                        Ok(()) => {
                            // The recent songs open what was saved last.
                            crate::song_store::keep(&name, &bytes);
                            let mut message = format!("Saved {name}");
                            if !losses.is_empty() {
                                message.push_str(&format!(
                                    "; {} detail(s) could not be kept",
                                    losses.len()
                                ));
                            }
                            Ok(message)
                        }
                        Err(error) => Err(SaveFailure::Other(error)),
                    }
                }
                Err(SaveError::Losses(losses)) => Err(SaveFailure::Losses(
                    // What becomes of each detail ("nothing became Sixteenth"): a format
                    // limit may add as well as drop (GP7's tremolo picking is per beat).
                    losses.iter().map(Difference::readable).collect(),
                )),
                Err(SaveError::ReadBackDifferences(losses)) => {
                    Err(SaveFailure::ReadBackDifferences(
                        losses.iter().map(Difference::readable).collect(),
                    ))
                }
                Err(error) => Err(SaveFailure::Other(error.to_string())),
            };
            let _ = sender.send(Event::Saved {
                path,
                revision,
                result,
                disk: None,
            });
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }
}
