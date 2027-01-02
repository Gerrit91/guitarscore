//! Write a score on the desktop or in the browser and report the saved revision.

#[cfg(not(target_arch = "wasm32"))]
use super::DiskStamp;
#[cfg(target_arch = "wasm32")]
use super::download;
use super::{Event, SaveFailure, Tasks};
use gscore_model::{Difference, Song};
use gscore_session::{FileFormat, SaveError, SaveOptions};
use std::path::PathBuf;

use crate::app::ToEmbed;

/// The largest recording a save puts into a file: the file must stay under the size that
/// opens again (`gscore_io::MAX_INPUT_BYTES`).
const MAX_EMBEDDED_BYTES: usize = 48 * 1024 * 1024;

/// `song` holding `recording`, its audio being `read` (the bytes and what they are), and what
/// the save's message adds. Without the audio the song keeps the copy it had, if any.
fn embedded(
    song: Song,
    recording: ToEmbed,
    read: Result<(Vec<u8>, String), String>,
) -> (Song, String) {
    let read = read.and_then(|(audio, extension)| {
        fits_in_file(audio.len())?;
        Ok((audio, extension))
    });
    match read {
        Ok((audio, extension)) => {
            let message = format!(" with its recording ({:.1} MB)", audio.len() as f64 / 1e6);
            let track = gscore_model::NewBackingTrack {
                audio,
                name: recording.name,
                extension,
                enabled: recording.enabled,
                muted: recording.level.muted,
                soloed: recording.level.soloed,
                frame_padding: recording.padding,
            };
            let song = song.with_new_backing_track(track, &recording.points);
            (song, message)
        }
        Err(why) if song.embedded_audio().is_some() => (
            song,
            format!("; the file keeps the copy of the recording it had ({why})"),
        ),
        Err(why) => (song, format!("; the recording is not in the file: {why}")),
    }
}

/// `bytes` of audio, if a song file can hold that much.
fn fits_in_file(bytes: usize) -> Result<usize, String> {
    if bytes > MAX_EMBEDDED_BYTES {
        return Err(format!(
            "its {} MB are more than a song file can hold",
            bytes / 1_000_000
        ));
    }
    Ok(bytes)
}

/// The extension of the file called `name`.
fn extension_of(name: &str) -> String {
    let extension = std::path::Path::new(name).extension();
    extension.map_or_else(String::new, |extension| {
        extension.to_string_lossy().into_owned()
    })
}

/// A recording as it goes into a file, and the file it was made from.
#[cfg(not(target_arch = "wasm32"))]
type Prepared = (PathBuf, DiskStamp, (Vec<u8>, String));

/// The recording at `path` as it goes into a file: what is compressed already as it is, the
/// rest as Ogg. The last one is kept, so that saving again does not compress it again.
#[cfg(not(target_arch = "wasm32"))]
fn prepared(path: &std::path::Path) -> Result<(Vec<u8>, String), String> {
    static LAST: std::sync::Mutex<Option<Prepared>> = std::sync::Mutex::new(None);
    let stamp = DiskStamp::at(path);
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((from, at, made)) = last.as_ref()
        && from == path
        && Some(at) == stamp.as_ref()
    {
        return Ok(made.clone());
    }
    let size = std::fs::metadata(path)
        .map_err(|error| error.to_string())?
        .len();
    gscore_audio::check_recording_size(size).map_err(|error| error.to_string())?;
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    let extension = extension_of(&path.to_string_lossy());
    let Some(compressed) = gscore_audio::compressed_recording(&bytes, &extension) else {
        return Ok((bytes, extension));
    };
    let made = (compressed?, "ogg".to_owned());
    *last = stamp.map(|stamp| (path.to_path_buf(), stamp, made.clone()));
    Ok(made)
}

impl Tasks {
    /// Finds out in the background how large the recording at `path` is in a song's file, by
    /// making it ready for one: a save after this has it at once.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn size_recording(
        &mut self,
        path: PathBuf,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let wanted = path.clone();
        let failure = move |why| Event::SizedRecording {
            path: wanted,
            result: Err(why),
        };
        self.spawn_with_failure("recording size", ctx, failure, move || {
            let result = prepared(&path).and_then(|(audio, _)| fits_in_file(audio.len()));
            Event::SizedRecording { path, result }
        })
    }

    /// How large the recording linked as `path` is in a song's file: the browser puts it in
    /// as it is, and its size is part of its name.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn size_recording(
        &mut self,
        path: PathBuf,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let result = crate::recording_store::linked_size(&path)
            .ok_or_else(|| "it is on another computer".to_owned())
            .and_then(fits_in_file);
        self.deliver(Event::SizedRecording { path, result }, ctx);
        Ok(())
    }

    /// Saves `song` (editor `revision`) to `path` as `.gp` in the background, with the
    /// safe-save procedure of `gscore-session`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn save(
        &mut self,
        song: Song,
        recording: Option<ToEmbed>,
        path: PathBuf,
        revision: u64,
        allow_losses: bool,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn_with_failure("save", ctx, Event::SaveFailed, move || {
            let (song, about_recording) = match recording {
                Some(recording) => {
                    let read = prepared(&recording.path);
                    embedded(song, recording, read)
                }
                None => (song, String::new()),
            };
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
                    let mut message = format!("Saved {name}{about_recording}");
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
        recording: Option<ToEmbed>,
        path: PathBuf,
        revision: u64,
        allow_losses: bool,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            // The browser has no encoder: a recording goes in as it is.
            let (song, about_recording) = match recording {
                Some(recording) => {
                    let read = match crate::recording_store::file_key(&recording.path) {
                        Some(key) => crate::recording_store::load(&key).await,
                        None => Err("it is on another computer".to_owned()),
                    };
                    let read = read.map(|bytes| (bytes, extension_of(&recording.name)));
                    embedded(song, recording, read)
                }
                None => (song, String::new()),
            };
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
                            let mut message = format!("Saved {name}{about_recording}");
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
