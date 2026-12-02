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

    /// Finds where `song`'s bars lie in `recording` (the file at `path`) in the background;
    /// setting `cancel` gives it up.
    pub(crate) fn auto_sync(
        &mut self,
        song: gscore_model::Song,
        recording: Arc<gscore_audio::Recording>,
        path: PathBuf,
        cancel: Arc<AtomicBool>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("recording sync", ctx, move || {
            let result = auto_sync_points(&song, &recording, &|| cancel.load(Ordering::Relaxed));
            Event::AutoSynced { path, result }
        })
    }
}

/// The sync points that put `song`'s bars where they lie in `recording`: (measure, which
/// time it is played, time in the recording).
fn auto_sync_points(
    song: &gscore_model::Song,
    recording: &gscore_audio::Recording,
    cancel: &dyn Fn() -> bool,
) -> Result<Vec<(usize, usize, u64)>, String> {
    let sequence = gscore_play::Sequence::new(song, None).map_err(|error| error.to_string())?;
    let found = gscore_audio::align_recording(
        &sequence,
        recording.samples(),
        recording.channels(),
        recording.sample_rate(),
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
            Some((span.measure.get(), occurrence, micros))
        })
        .collect())
}
