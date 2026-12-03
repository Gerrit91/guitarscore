//! The recording played along with (M27): its file dialog, and decoding it on a worker
//! thread (never the UI's or the audio's).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Event, Tasks, file_dialog, remember_path};

impl Tasks {
    /// Shows the dialog for a recording to play along with, in the background.
    pub(crate) fn pick_recording(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let (base, last) = (self.dialog_base.clone(), Arc::clone(&self.last_dir));
        self.spawn_dialog("recording dialog", ctx, move || {
            let path = file_dialog(&base, &last, "Link a recording to play along with")
                .add_filter("Audio", gscore_audio::RECORDING_EXTENSIONS)
                .pick_file();
            if let Some(path) = &path {
                remember_path(&last, path);
            }
            Event::PickedRecording(path)
        })
    }

    /// Decodes the recording at `path` in the background; setting `cancel` gives it up
    /// (another recording is wanted now).
    pub(crate) fn decode_recording(
        &mut self,
        path: PathBuf,
        cancel: Arc<AtomicBool>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("recording decode", ctx, move || {
            let result = gscore_audio::decode_recording(&path, &|| cancel.load(Ordering::Relaxed))
                .map(Arc::new)
                .map_err(|error| error.to_string());
            Event::DecodedRecording { path, result }
        })
    }

    /// Decodes a song's own backing track (`bytes`, a file of `extension`) in the
    /// background, reported under `key` as a file would be.
    pub(crate) fn decode_embedded_recording(
        &mut self,
        key: PathBuf,
        bytes: Vec<u8>,
        extension: Option<String>,
        cancel: Arc<AtomicBool>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("recording decode", ctx, move || {
            let result =
                gscore_audio::decode_recording_bytes(&bytes, extension.as_deref(), &|| {
                    cancel.load(Ordering::Relaxed)
                })
                .map(Arc::new)
                .map_err(|error| error.to_string());
            Event::DecodedRecording { path: key, result }
        })
    }

    /// Finds where `song`'s bars lie in `recording` (the file at `path`) in the background,
    /// near the bars placed by hand (`placed`); setting `cancel` gives it up.
    pub(crate) fn auto_sync(
        &mut self,
        song: gscore_model::Song,
        recording: Arc<gscore_audio::Recording>,
        path: PathBuf,
        placed: HandPlaced,
        cancel: Arc<AtomicBool>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("recording sync", ctx, move || {
            let result =
                auto_sync_points(&song, &recording, &placed.guides, placed.timing, &|| {
                    cancel.load(Ordering::Relaxed)
                });
            Event::AutoSynced { path, result }
        })
    }
}

/// The bars placed by hand, for an automatic sync.
pub(crate) struct HandPlaced {
    /// (measure, which time it is played, time in the recording).
    pub guides: Vec<(usize, usize, i64)>,
    /// How the bars between them are placed.
    pub timing: gscore_audio::Timing,
}

/// The sync points that put `song`'s bars where they lie in `recording`, near `guides`:
/// (measure, which time it is played, time in the recording, whether found rather than a
/// guide).
fn auto_sync_points(
    song: &gscore_model::Song,
    recording: &gscore_audio::Recording,
    guides: &[(usize, usize, i64)],
    timing: gscore_audio::Timing,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<(usize, usize, i64, bool)>, String> {
    let sequence = gscore_play::sync_sequence(song).map_err(|error| error.to_string())?;
    // Each guide's played bar: its measure's pass.
    let guides: Vec<(usize, i64)> = guides
        .iter()
        .filter_map(|&(measure, occurrence, micros)| {
            let index = sequence
                .measures
                .iter()
                .enumerate()
                .filter(|(_, span)| span.measure.get() == measure)
                .nth(occurrence)?
                .0;
            Some((index, micros))
        })
        .collect();
    let found = gscore_audio::align_recording_near(
        &sequence,
        recording.samples(),
        recording.channels(),
        recording.sample_rate(),
        &guides,
        timing,
        cancel,
    )
    .map_err(|error| error.to_string())?;
    Ok(found
        .bars
        .iter()
        .filter_map(|&(index, micros)| {
            let span = sequence.measures.get(index)?;
            let occurrence = sequence
                .measures
                .iter()
                .take(index)
                .filter(|other| other.measure == span.measure)
                .count();
            let auto = !guides.iter().any(|guide| guide.0 == index);
            Some((span.measure.get(), occurrence, micros, auto))
        })
        .collect())
}
