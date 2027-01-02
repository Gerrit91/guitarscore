//! Apply finished file and export jobs to the app on the UI thread.

use super::{Dialog, Document, GuitarScoreApp, with_song_state_told};
use crate::tasks::{Event, SaveFailure};
use std::sync::atomic::Ordering;

/// What `document`, read from an older format, loses with its first save as a `.gp` file. A
/// song in that format already has nothing left to lose.
fn not_kept_note(document: &Document) -> Option<String> {
    if document.format() == gscore_session::FileFormat::Gp {
        return None;
    }
    let lost = document.song().lost_in_gp7();
    (!lost.is_empty()).then(|| format!("Not kept: {}", lost.join(", ")))
}

impl GuitarScoreApp {
    /// Handles finished background jobs.
    pub(in crate::app) fn handle_events(&mut self, ctx: &egui::Context) {
        let was_opening = self.tasks.open_progress().is_some();
        for event in self.tasks.poll() {
            match event {
                Event::Picked { files, problem } => {
                    // Each in its own tab, one after the other (`open` queues them).
                    for picked in &files {
                        let path = self.tasks.remember_picked(picked);
                        self.open(path, ctx);
                    }
                    if let Some(problem) = problem {
                        self.notice = Some(problem);
                    }
                }
                Event::MidiRead { path, read } => self.ask_midi_import(path, read),
                Event::Opened { path, result } => match result {
                    Ok(opened) => {
                        let recent = path.clone();
                        // A crash recovery may have restored this path into a tab while
                        // this open ran (the last session reopens the same file): never
                        // two tabs for one path.
                        if self.find_open_tab(&recent).is_some() {
                            // The open made a journal of its own: close it, or its folder
                            // would be offered as a crashed document at the next start.
                            if let Ok(Some(journal)) = opened.journal {
                                journal.close();
                            }
                            self.settings.add_recent(recent);
                            self.save_settings();
                        } else {
                            let (song, moved) = with_song_state_told(opened.song);
                            let (document, problem) = match opened.journal {
                                Ok(Some(journal)) => (
                                    Document::with_journal(path, song, opened.format, journal),
                                    None,
                                ),
                                Ok(None) => (Document::new(path, song, opened.format), None),
                                Err(error) => (
                                    Document::new(path, song, opened.format),
                                    Some(format!(
                                        "{error}. Edits are not protected against a crash; save \
                                         often."
                                    )),
                                ),
                            };
                            self.push_tab(document);
                            if let Some(tab) = self.tabs.last_mut() {
                                tab.disk = opened.disk;
                                tab.foreign_lines = opened.foreign;
                            }
                            // Back to where the file was left last time (its cursor and
                            // selection), if the settings remember it.
                            self.restore_position(&recent);
                            self.notice = problem.or(moved);
                            self.status = None;
                            self.settings.add_recent(recent);
                            self.save_settings();
                        }
                    }
                    Err(error) => self.notice = Some(error),
                },
                #[cfg(not(target_arch = "wasm32"))]
                Event::PickedCompareFile(picked) => {
                    if let Some(picked) = picked {
                        self.compare_open_tab_with(picked.path, ctx);
                    }
                }
                #[cfg(target_arch = "wasm32")]
                Event::PickedCompareFile(_) => {}
                #[cfg(not(target_arch = "wasm32"))]
                Event::PickedMergeOriginal { picked, sides } => {
                    if let Some(picked) = picked
                        && let Err(error) = self.tasks.merge_sides(Some(picked.path), *sides, ctx)
                    {
                        self.notice = Some(error);
                    }
                }
                #[cfg(target_arch = "wasm32")]
                Event::PickedMergeOriginal { .. } => {}
                Event::Diffed { result } => match result {
                    Ok(diffed) => self.push_diff_tab(*diffed),
                    Err(error) => {
                        self.notice = Some(format!("The diff could not be opened: {error}"));
                    }
                },
                Event::Merged { result } => match result {
                    Ok(loaded) => self.push_merge_tab(*loaded),
                    Err(error) => {
                        self.notice = Some(format!("The merge could not be opened: {error}"));
                    }
                },
                Event::FoundRecoverable(sessions) => self.found_recoverable(sessions),
                Event::Previewed { path, result } => self.recent.previewed(&path, result),
                Event::Recovered { session, result } => self.recovered(&session, result),
                Event::PickedSave(Some(picked)) => {
                    let path = if picked.path.extension().is_some_and(|e| e == "gp") {
                        picked.path
                    } else {
                        picked.path.with_extension("gp")
                    };
                    self.start_save(path, false, ctx);
                }
                Event::PickedStemsFolder(Some(folder)) => {
                    self.start_stems_export(folder, ctx);
                }
                Event::PickedStemsFolder(None) => {}
                Event::PickedPluginFolder(Some(folder)) => self.add_plugin_folder(folder),
                Event::PickedPluginFolder(None) => {}
                Event::PickedSoundFont(Some(picked)) => {
                    self.playback.use_soundfont(picked.path);
                    if self.document().is_some() {
                        self.playback.preload_synth();
                    }
                }
                Event::PickedSoundFont(None) => {}
                Event::PickedImpulse {
                    track,
                    kind,
                    place,
                    part,
                    path: Some(path),
                } => self.use_impulse(track, kind, place, part, path),
                Event::PickedImpulse { path: None, .. } => {}
                Event::PickedRecording(Some(path)) => self.use_picked_recording(path),
                Event::PickedRecording(None) => {}
                // A job given up may still answer, whatever was started after it.
                Event::DecodedRecording { cancel, .. } | Event::AutoSynced { cancel, .. }
                    if cancel.load(Ordering::Relaxed) => {}
                Event::DecodedRecording { path, result, .. } => {
                    self.recording_decoded(path, result, ctx)
                }
                Event::SizedRecording { path, result } => self.recording_sized(path, result),
                Event::AutoSynced { result, .. } => self.auto_synced(result, ctx),
                Event::PickedBusImpulse(Some(path)) => self.use_bus_impulse(path),
                Event::PickedBusImpulse(None) => {}
                Event::PickedMixImpulse {
                    of,
                    place,
                    path: Some(path),
                } => self.use_mix_impulse(of, place, path),
                Event::PickedMixImpulse { path: None, .. } => {}
                // Cancelled: whatever was waiting for the save does not happen.
                Event::PickedSave(None) => self.abandon_save(),
                Event::PickedExport { format, picked } => {
                    if let Some(picked) = picked {
                        let path = crate::export::with_extension(picked.path, format);
                        self.start_export(format, path, ctx);
                    }
                }
                Event::Exported(Ok(message)) => self.status = Some(message),
                Event::AudioExported(message) => {
                    // In the list too, where its progress was.
                    self.inform(message.clone());
                    self.status = Some(message);
                }
                #[cfg(not(target_arch = "wasm32"))]
                Event::AudioExportedWithout(message) => self.notice = Some(message),
                Event::ExportCancelled(message) => self.inform(message),
                Event::Exported(Err(error)) => {
                    self.notice = Some(format!("Not exported: {error}"));
                }
                Event::Printers { dialog, printers } => self.printers_found(dialog, printers),
                Event::PrintPages { dialog, pages } => self.print_laid_out(dialog, pages),
                Event::Printed(Ok(message)) => self.status = Some(message),
                Event::Printed(Err(error)) => {
                    self.notice = Some(format!("Not printed: {error}"));
                }
                Event::Shared { generation, result } => {
                    self.share_link_built(generation, result, ctx);
                }
                Event::ExportedTone(Some(Ok(path))) => {
                    self.status = Some(format!("Exported the tone to {}", path.display()));
                }
                Event::ExportedTone(Some(Err(error))) => {
                    self.notice = Some(format!("Not exported: {error}"));
                }
                Event::PickedTone(Some(Ok(bytes))) => self.import_tone_file(&bytes),
                Event::PickedTone(Some(Err(error))) => {
                    self.notice = Some(format!("Not imported: {error}"));
                }
                Event::ExportedTone(None) | Event::PickedTone(None) => {}
                Event::PickedBatchFolder { input, path } => {
                    if let (Some(window), Some(path)) = (self.batch_convert.as_mut(), path) {
                        if input {
                            window.input = Some(path);
                        } else {
                            window.output = Some(path);
                        }
                        window.report = None;
                        window.error = None;
                    }
                }
                Event::BatchConverted { id, result } => self.batch_converted(id, result),
                Event::Saved {
                    path,
                    revision,
                    result,
                    disk,
                } => match result {
                    Ok(message) => {
                        self.settings.last_file = Some(path.clone());
                        let mut not_kept = None;
                        if let Some(index) = self
                            .save_close
                            .saving_tab()
                            .and_then(|id| self.tab_index(id))
                            && let Some(tab) = self.tabs.get_mut(index)
                        {
                            not_kept = not_kept_note(&tab.document);
                            tab.document.mark_saved(path.clone(), revision);
                            tab.disk = disk;
                            tab.overtaken = false;
                        }
                        // A conflict merged for version control still has to be marked
                        // resolved there: that step is the person's.
                        let resolve = self
                            .tabs
                            .iter()
                            .find(|tab| tab.document.path() == path)
                            .and_then(|tab| tab.merge.as_deref())
                            .filter(|merge| merge.from_tool)
                            .map(|_| {
                                let name = crate::tasks::file_label(&path);
                                format!(
                                    ". Now mark it resolved: svn resolve --accept=working \
                                     {name}, or git add {name}"
                                )
                            })
                            .unwrap_or_default();
                        self.status = Some(if self.auto_saving.saving.take().is_some() {
                            format!("{message} automatically")
                        } else {
                            let note = not_kept.as_ref();
                            let note = note.map(|note| format!(". {note}"));
                            format!("{message}{resolve}{}", note.unwrap_or_default())
                        });
                        // In the list too: the status line soon shows something else.
                        if let Some(note) = not_kept {
                            let name = crate::tasks::file_label(&path);
                            self.inform(format!("{name}: {note}"));
                        }
                        self.continue_after_save(ctx);
                    }
                    Err(SaveFailure::Losses(_)) if self.auto_saving.saving.is_some() => {
                        self.auto_save_skipped("has details Guitar Pro 7 cannot store as they are");
                    }
                    Err(SaveFailure::Losses(details)) => {
                        self.dialog = Some(Dialog::Losses { path, details });
                    }
                    Err(SaveFailure::ReadBackDifferences(details)) => {
                        // A defect: the file we write does not read back as the song. It is
                        // logged here (not only shown) so it is found in a report.
                        log::error!(
                            target: "gscore_app::save",
                            "{} would read back differently from the song: {}",
                            path.display(),
                            details.join("; ")
                        );
                        if self.auto_saving.saving.is_some() {
                            self.auto_save_skipped("would not read back exactly as it is");
                        } else {
                            self.dialog = Some(Dialog::ReadBack { path, details });
                        }
                    }
                    Err(SaveFailure::Other(error)) => {
                        self.notice = Some(format!("Not saved: {error}"));
                        self.abandon_save();
                    }
                },
                #[cfg(not(target_arch = "wasm32"))]
                Event::SaveFailed(error) => {
                    self.notice = Some(error);
                    self.abandon_save();
                }
                Event::Failed(error) => {
                    // A preview that panicked stops waiting for its page.
                    self.recent.stop_waiting();
                    self.notice = Some(error);
                }
            }
        }
        self.inbox.exports = self
            .tasks
            .audio_exports()
            .iter()
            .map(|job| {
                let activity = crate::app::messages::Activity {
                    title: job.title.clone(),
                    detail: job.progress.detail(),
                    fraction: job.progress.fraction(),
                    cancelling: job.progress.cancelled(),
                };
                (job.id, activity)
            })
            .collect();
        // The running open is done (opened, failed or cancelled): the next waiting one
        // starts.
        if was_opening && self.tasks.open_progress().is_none() {
            self.open_next_pending(ctx);
        }
    }
}
