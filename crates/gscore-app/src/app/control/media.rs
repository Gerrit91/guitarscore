//! The channel's media requests: a screenshot of the window, and the audio of a bar range
//! rendered through the app's own sound. Both settle off the UI thread (the renderer's
//! screenshot callback and a worker thread) and answer through [`super::Completion`].

use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::time::Duration;

use gscore_automation::Reply;
use serde_json::{Value, json};

use super::super::GuitarScoreApp;
use super::{
    AUDIO_TAIL_SECONDS, Completion, MAX_INLINE_PNG, Pending, PendingKind, SCREENSHOT_TIMEOUT,
    number, text,
};

impl GuitarScoreApp {
    /// Asks the renderer for the next frame as a PNG.
    pub(super) fn start_control_screenshot(
        &mut self,
        id: u64,
        reply: Sender<Reply>,
        params: &Value,
        ctx: &egui::Context,
    ) {
        let path = match text(params, "path") {
            Ok(path) => path.map(PathBuf::from),
            Err(message) => {
                let _ = reply.send(Reply::failed(id, "bad-params", message));
                return;
            }
        };
        let Some(control) = self.control.as_mut() else {
            return;
        };
        control.pending.push(Pending {
            id,
            reply,
            deadline: crate::Instant::now()
                .checked_add(SCREENSHOT_TIMEOUT)
                .unwrap_or_else(crate::Instant::now),
            kind: PendingKind::Screenshot,
        });
        let completion = control.completion_tx.clone();
        ctx.request_screenshot(move |image| {
            let result = (|| -> Result<Value, String> {
                let png = gscore_automation::png::encode_rgba(
                    image.width(),
                    image.height(),
                    image.as_raw(),
                )?;
                let mut value = json!({
                    "width": png.width,
                    "height": png.height,
                    "bytes": png.bytes.len(),
                });
                match path {
                    Some(path) => {
                        write_file_private(&path, &png.bytes)?;
                        if let Some(object) = value.as_object_mut() {
                            object.insert("path".to_owned(), json!(path.to_string_lossy()));
                        }
                    }
                    None => {
                        if png.bytes.len() > MAX_INLINE_PNG {
                            return Err(format!(
                                "the screenshot is {} bytes, too large to send inline; \
                                 pass \"path\" to write it to a file",
                                png.bytes.len()
                            ));
                        }
                        if let Some(object) = value.as_object_mut() {
                            object.insert(
                                "png_base64".to_owned(),
                                json!(gscore_automation::png::encode_base64(&png.bytes)),
                            );
                        }
                    }
                }
                Ok(value)
            })();
            let _ = completion.send(Completion { id, result });
        });
    }

    /// Renders a bar range to a WAV file on a worker thread.
    pub(super) fn start_control_audio(&mut self, id: u64, reply: Sender<Reply>, params: &Value) {
        let bad = |message: String| {
            let _ = reply.send(Reply::failed(id, "bad-params", message));
        };
        let from = match number(params, "from_measure") {
            Ok(Some(value)) => value,
            Ok(None) => return bad("\"from_measure\" is required".to_owned()),
            Err(message) => return bad(message),
        };
        let to = match number(params, "to_measure") {
            Ok(value) => value.unwrap_or(from),
            Err(message) => return bad(message),
        };
        let path = match text(params, "path") {
            Ok(Some(path)) if !path.is_empty() => PathBuf::from(path),
            Ok(_) => return bad("\"path\" must be the WAV file to write".to_owned()),
            Err(message) => return bad(message),
        };
        let Some(tab) = self.tabs.get(self.active) else {
            let _ = reply.send(Reply::failed(id, "no-song", "no song is open"));
            return;
        };
        let measures = tab.document.song().measure_count();
        if from == 0 || from > measures || to == 0 || to > measures || to < from {
            return bad(format!(
                "the range {from}-{to} is not inside the song's {measures} bars"
            ));
        }
        let song = tab.document.song().clone();
        let audio = self.audio_export();
        let Some(control) = self.control.as_mut() else {
            return;
        };
        control.pending.push(Pending {
            id,
            reply,
            deadline: crate::Instant::now()
                .checked_add(Duration::from_secs(600))
                .unwrap_or_else(crate::Instant::now),
            kind: PendingKind::Audio,
        });
        let completion = control.completion_tx.clone();
        let spawned = std::thread::Builder::new()
            .name("gscore-control-audio".to_owned())
            .spawn(move || {
                let result = render_bars(&song, &audio, from, to, &path);
                let _ = completion.send(Completion { id, result });
            });
        if spawned.is_err()
            && let Some(control) = self.control.as_mut()
            && let Some(index) = control.pending.iter().position(|pending| pending.id == id)
        {
            let pending = control.pending.remove(index);
            let _ =
                pending
                    .reply
                    .send(Reply::failed(id, "failed", "cannot start the audio render"));
        }
    }
}

/// Renders `song`'s `from`..=`to` bars (1-based) to `path`, through the app's own sound.
fn render_bars(
    song: &gscore_model::Song,
    audio: &crate::tasks::AudioExport,
    from: usize,
    to: usize,
    path: &Path,
) -> Result<Value, String> {
    use gscore_play::Sequence;
    let sequence = Sequence::new(song, None).map_err(|e| e.to_string())?;
    let first = sequence
        .measures
        .iter()
        .position(|span| span.measure.get().saturating_add(1) == from)
        .ok_or_else(|| format!("bar {from} is never played (it lies behind a repeat ending)"))?;
    let last = sequence
        .measures
        .iter()
        .skip(first)
        .position(|span| span.measure.get().saturating_add(1) == to)
        .map(|offset| first.saturating_add(offset))
        .ok_or_else(|| format!("bar {to} is never played (it lies behind a repeat ending)"))?;
    let start_tick = sequence.measures.get(first).map_or(0, |span| span.start);
    // To the start of the next played bar, so a fermata's hold is included.
    let end_tick = sequence
        .measures
        .get(last.saturating_add(1))
        .map_or(sequence.end, |span| span.start);
    let start = micros_to_seconds(sequence.tempo.micros_at(start_tick));
    let end = micros_to_seconds(sequence.tempo.micros_at(end_tick));
    let (wav, rendered) = crate::tasks::render_wav(song, audio)?;
    let sliced =
        gscore_automation::wav::slice_16bit_pcm(&wav, start, Some(end), AUDIO_TAIL_SECONDS)?;
    write_file_private(path, &sliced)?;
    Ok(json!({
        "path": path.to_string_lossy(),
        "from_measure": from,
        "to_measure": to,
        "start_seconds": start,
        "end_seconds": end,
        "bytes": sliced.len(),
        "sample_rate": rendered.sample_rate,
    }))
}

/// Microseconds as seconds, without a NaN or infinity.
fn micros_to_seconds(micros: u64) -> f64 {
    #[allow(clippy::cast_precision_loss)]
    let micros = micros as f64;
    micros / 1_000_000.0
}

/// Writes `bytes` to `path` through a temporary file, so a failure never leaves half one.
fn write_file_private(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty())
        && !dir.is_dir()
    {
        return Err(format!("{} is not a folder", dir.display()));
    }
    let temporary = path.with_extension(format!(
        "{}.part",
        path.extension()
            .map_or_else(String::new, |extension| extension
                .to_string_lossy()
                .into_owned())
    ));
    let written = std::fs::File::create(&temporary)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| {
            if std::fs::rename(&temporary, path).is_err() {
                let _ = std::fs::remove_file(path);
                std::fs::rename(&temporary, path)?;
            }
            Ok(())
        });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temporary);
        return Err(format!("cannot write {}: {error}", path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::arithmetic_side_effects
    )]

    use super::*;

    #[test]
    fn a_rendered_file_is_written_through_a_temporary_one() {
        let dir = std::env::temp_dir().join(format!(
            "gscore-control-{}-{}",
            std::process::id(),
            crate::SystemTime::now()
                .duration_since(crate::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("shot.png");
        write_file_private(&path, b"png").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"png");
        // Overwriting works too, and no `.part` file is left behind.
        write_file_private(&path, b"png2").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"png2");
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert_eq!(left.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_bar_range_becomes_a_wav_file_of_that_range() {
        use gscore_model::testing::{GUITAR_6, song};
        let dir = std::env::temp_dir().join(format!(
            "gscore-control-audio-{}-{}",
            std::process::id(),
            crate::SystemTime::now()
                .duration_since(crate::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let soundfont = dir.join("sine.sf2");
        std::fs::write(&soundfont, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
        let song = song(&[GUITAR_6], 4).unwrap();
        let audio = crate::tasks::AudioExport {
            soundfont: Some(soundfont),
            ..crate::tasks::AudioExport::default()
        };
        let path = dir.join("bars.wav");
        let value = render_bars(&song, &audio, 2, 2, &path).unwrap();
        assert_eq!(value["from_measure"], 2);
        assert_eq!(value["to_measure"], 2);
        let bytes = std::fs::read(&path).unwrap();
        // A complete 16-bit stereo WAV with some audio in it.
        assert_eq!(bytes.get(0..4), Some(&b"RIFF"[..]));
        assert_eq!(bytes.get(8..12), Some(&b"WAVE"[..]));
        assert!(bytes.len() > 44, "the file has samples");
        let sliced = gscore_automation::wav::slice_16bit_pcm(&bytes, 0.0, None, 0.0).unwrap();
        assert_eq!(sliced.len(), bytes.len());

        // A bar that is not in the song fails before anything is written.
        let missing = dir.join("none.wav");
        assert!(render_bars(&song, &audio, 9, 9, &missing).is_err());
        assert!(!missing.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
