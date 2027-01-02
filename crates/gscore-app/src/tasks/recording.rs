//! The recording played along with (M27): its file dialog, and decoding it on a worker
//! thread (never the UI's or the audio's).
//!
//! In the browser the picked file is kept in the site's storage (`recording_store`) and
//! decoded by the browser's own decoder, which works off the page's thread; only the
//! automatic sync holds the page while it runs (a wasm instance has no threads).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use super::{Event, Tasks};

#[cfg(not(target_arch = "wasm32"))]
impl Tasks {
    /// Shows the dialog for a recording to play along with, in the background.
    pub(crate) fn pick_recording(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Link a recording to play along with")
            .filter("Audio", gscore_audio::RECORDING_EXTENSIONS);
        self.ask(ctx, dialog, |paths| {
            Event::PickedRecording(paths.into_iter().next())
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
        let failure = decode_failed(&path, &cancel);
        self.spawn_with_failure("recording decode", ctx, failure, move || {
            let result = gscore_audio::decode_recording(&path, &|| cancel.load(Ordering::Relaxed))
                .map(Arc::new)
                .map_err(|error| error.to_string());
            Event::DecodedRecording {
                path,
                result,
                cancel,
            }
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
        let failure = decode_failed(&key, &cancel);
        self.spawn_with_failure("recording decode", ctx, failure, move || {
            let result =
                gscore_audio::decode_recording_bytes(&bytes, extension.as_deref(), &|| {
                    cancel.load(Ordering::Relaxed)
                })
                .map(Arc::new)
                .map_err(|error| error.to_string());
            Event::DecodedRecording {
                path: key,
                result,
                cancel,
            }
        })
    }
}

/// What a decode that panicked answers: the app stops waiting for it.
#[cfg(not(target_arch = "wasm32"))]
fn decode_failed(
    path: &std::path::Path,
    cancel: &Arc<AtomicBool>,
) -> impl FnOnce(String) -> Event + Send + 'static {
    let (path, cancel) = (path.to_path_buf(), Arc::clone(cancel));
    move |why| Event::DecodedRecording {
        path,
        result: Err(why),
        cancel,
    }
}

/// The sample rate the browser decodes recordings at (it resamples to it).
#[cfg(target_arch = "wasm32")]
const BROWSER_DECODE_RATE: f32 = 48_000.0;

#[cfg(target_arch = "wasm32")]
impl Tasks {
    /// The browser's dialog for a recording: the file is kept in the site's storage and
    /// linked by its size and name.
    pub(crate) fn pick_recording(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let handle = rfd::AsyncFileDialog::new()
                .set_title("Link a recording to play along with")
                .add_filter("Audio", gscore_audio::RECORDING_EXTENSIONS)
                .pick_file()
                .await;
            let event = match handle {
                None => Event::PickedRecording(None),
                Some(handle) => {
                    let name = handle.file_name();
                    match keep_picked(&handle, &name).await {
                        Ok((path, kept)) => {
                            if let Err(why) = kept {
                                let _ = sender.send(Event::Exported(Err(format!(
                                    "{name} plays, but will not be there after a reload: {why}."
                                ))));
                            }
                            Event::PickedRecording(Some(path))
                        }
                        Err(error) => Event::Exported(Err(format!("{name}: {error}"))),
                    }
                }
            };
            let _ = sender.send(event);
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }

    /// Decodes the recording linked as `path` (kept in the site's storage, else `copy`, the
    /// one in the song's file) with the browser's decoder; setting `cancel` drops the result.
    pub(crate) fn decode_kept_recording(
        &mut self,
        path: PathBuf,
        copy: Option<Vec<u8>>,
        cancel: Arc<AtomicBool>,
        ctx: &egui::Context,
    ) {
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = async {
                let key = crate::recording_store::file_key(&path).ok_or_else(|| {
                    "it was linked on a computer: link it again in the browser".to_owned()
                })?;
                let bytes = match (crate::recording_store::load(&key).await, copy) {
                    (Err(_), Some(copy)) => copy,
                    (kept, _) => kept?,
                };
                decode_in_browser(bytes, &cancel).await
            }
            .await;
            let _ = sender.send(Event::DecodedRecording {
                path,
                result,
                cancel,
            });
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
    }

    /// Decodes a song's own backing track (`bytes`) with the browser's decoder, reported
    /// under `key` as a file would be.
    pub(crate) fn decode_embedded_recording(
        &mut self,
        key: PathBuf,
        bytes: Vec<u8>,
        _extension: Option<String>,
        cancel: Arc<AtomicBool>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let result = decode_in_browser(bytes, &cancel).await;
            let _ = sender.send(Event::DecodedRecording {
                path: key,
                result,
                cancel,
            });
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }
}

/// Reads the picked file and keeps it in the site's storage: the path it is linked by, and
/// whether it was kept (or why it lives only in this page).
#[cfg(target_arch = "wasm32")]
async fn keep_picked(
    handle: &rfd::FileHandle,
    name: &str,
) -> Result<(PathBuf, Result<(), String>), String> {
    // The file's size before reading it, so a huge one is refused without the memory.
    let announced = handle.inner().size();
    if !announced.is_finite() || announced > gscore_audio::MAX_RECORDING_BYTES as f64 {
        gscore_audio::check_recording_size(u64::MAX).map_err(|error| error.to_string())?;
    }
    let bytes = super::read_web_file(handle).await?;
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let path = crate::recording_store::link_path(size, name);
    let key = crate::recording_store::file_key(&path)
        .ok_or_else(|| "its name cannot be kept".to_owned())?;
    let kept = crate::recording_store::keep(&key, bytes).await;
    Ok((path, kept))
}

/// Decodes `bytes` with the browser's own decoder (at [`BROWSER_DECODE_RATE`]) into a
/// recording.
#[cfg(target_arch = "wasm32")]
async fn decode_in_browser(
    bytes: Vec<u8>,
    cancel: &AtomicBool,
) -> Result<Arc<gscore_audio::Recording>, String> {
    use wasm_bindgen::JsCast;
    gscore_audio::check_recording_size(u64::try_from(bytes.len()).unwrap_or(u64::MAX))
        .map_err(|error| error.to_string())?;
    let context =
        web_sys::OfflineAudioContext::new_with_number_of_channels_and_length_and_sample_rate(
            1,
            1,
            BROWSER_DECODE_RATE,
        )
        .map_err(|_| "the browser cannot decode audio".to_owned())?;
    let buffer = js_sys::Uint8Array::from(&bytes[..]).buffer();
    drop(bytes);
    let promise = context
        .decode_audio_data(&buffer)
        .map_err(|_| "the browser cannot decode audio".to_owned())?;
    let decoded = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|_| {
            "the browser cannot play this recording's format (WAV, MP3 and M4A play \
             everywhere)"
                .to_owned()
        })?
        .dyn_into::<web_sys::AudioBuffer>()
        .map_err(|_| "the browser answered no audio".to_owned())?;
    if cancel.load(Ordering::Relaxed) {
        return Err(gscore_audio::RecordingError::Cancelled.to_string());
    }
    let planar: Vec<Vec<f32>> = (0..decoded.number_of_channels().min(3))
        .filter_map(|channel| decoded.get_channel_data(channel).ok())
        .collect();
    let rate = decoded.sample_rate();
    // A browser decodes at the context's rate; a sane one is whole hertz.
    let rate = if rate.is_finite() && rate >= 1.0 {
        rate.round().min(u32::MAX as f32) as u32
    } else {
        0
    };
    gscore_audio::recording_from_channels(rate, &planar)
        .map(Arc::new)
        .map_err(|error| error.to_string())
}

impl Tasks {
    /// Finds where `song`'s bars lie in `recording` in the background,
    /// near the bars placed by hand (`placed`); setting `cancel` gives it up.
    pub(crate) fn auto_sync(
        &mut self,
        song: gscore_model::Song,
        recording: Arc<gscore_audio::Recording>,
        placed: HandPlaced,
        cancel: Arc<AtomicBool>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let switch = Arc::clone(&cancel);
        let failure = move |why| Event::AutoSynced {
            result: Err(why),
            cancel: switch,
        };
        self.spawn_with_failure("recording sync", ctx, failure, move || {
            let result =
                auto_sync_points(&song, &recording, &placed.guides, placed.timing, &|| {
                    cancel.load(Ordering::Relaxed)
                });
            Event::AutoSynced { result, cancel }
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
