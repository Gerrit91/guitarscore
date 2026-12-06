//! The open song's linked recording (M27): linking and unlinking a file, decoding it in
//! the background, and handing it to playback with its level.
//!
//! Every frame the open song's media state is compared with what playback was given (by
//! tab and editor revision, so an unchanged song costs nothing). A different file starts a
//! decode and cancels the one running; a decode that finishes for a file no longer wanted
//! is dropped. A recording that cannot be read is reported once and the song plays without
//! it: editing and the score's own playback are never held up by it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gscore_audio::Recording;
use gscore_edit::Command;

use super::GuitarScoreApp;
use super::alert::{AlertIcon, Answer, Reply, alert};
use super::files::Dialog;
use super::media::{Heard, MediaSource, MediaState};
use super::tab::TabId;

/// What playback was given of the open song's recording.
#[derive(Debug, Default)]
pub(super) struct RecordingLink {
    /// The tab and revision last looked at.
    pub(super) synced: Option<(TabId, u64)>,
    /// The file wanted (`None`: no recording), and what is known of it.
    path: Option<PathBuf>,
    loaded: Option<Arc<Recording>>,
    /// The running decode's cancel switch.
    decoding: Option<Arc<AtomicBool>>,
    /// The running automatic sync's cancel switch.
    pub(super) syncing: Option<Arc<AtomicBool>>,
    /// Why the wanted file could not be read (shown in the sync strip).
    pub(super) error: Option<String>,
    /// The linked local file was not on disk when the song was last looked at (the song
    /// came from another machine, or the file moved); the strip names its path.
    pub(super) missing: bool,
    /// The sync strip's own state.
    pub(super) view: super::media_strip::StripView,
}

impl GuitarScoreApp {
    /// Asks for a recording to link to the open song.
    pub(super) fn link_recording(&mut self, ctx: &egui::Context) {
        if self.document().is_none() {
            return;
        }
        if let Err(error) = self.tasks.pick_recording(ctx) {
            self.notice = Some(error);
        }
    }

    /// Links the picked recording to the open song (one undo step), keeping its sync
    /// points.
    pub(super) fn use_picked_recording(&mut self, path: PathBuf) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let mut state = MediaState::of_song(tab.document.song()).unwrap_or_default();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        state.source = Some(MediaSource::Local {
            path: path.to_string_lossy().into_owned(),
            name,
        });
        state.enabled = true;
        self.apply_command(
            Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
    }

    /// Asks before taking the recording and its sync points away.
    pub(super) fn ask_unlink_recording(&mut self) {
        if self.links_recording() {
            self.dialog = Some(Dialog::UnlinkAudio);
        }
    }

    /// The question shown before unlinking the audio.
    pub(super) fn unlink_recording_dialog(&mut self, ctx: &egui::Context) {
        let reply = alert(
            ctx,
            "Unlink the audio",
            AlertIcon::Warning,
            "Remove the recording and its sync points?",
            |ui| {
                ui.label(
                    "The recording's link and the sync points made against it are removed \
                     from the song. Undo brings them back. A linked YouTube video stays, \
                     but it loses the recording it was synced to.",
                );
            },
            &[
                Answer {
                    text: "Unlink",
                    main: true,
                },
                Answer {
                    text: "Cancel",
                    main: false,
                },
            ],
        );
        match reply {
            Reply::Answer(0) => {
                self.dialog = None;
                self.unlink_recording();
            }
            Reply::Answer(_) | Reply::Closed => self.dialog = None,
            Reply::Open => {}
        }
    }

    /// Takes the recording and its sync points away from the open song (one undo step),
    /// keeping a linked video. `None` is written when nothing is left.
    pub(super) fn unlink_recording(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(mut state) = MediaState::of_song(tab.document.song()) else {
            return;
        };
        if state.source.is_none() {
            return;
        }
        state.source = None;
        state.points.clear();
        if self.recording.view.sync_mode == Some(tab.id) {
            self.recording.view.sync_mode = None;
            self.recording.view.sync_start_micros = None;
            self.recording.synced = None;
        }
        let keep = state.video.is_some();
        self.apply_command(
            Command::SetSongMedia {
                state: keep.then(|| state.to_json()),
            },
            false,
        );
    }

    /// Whether the open song links a recording.
    pub(super) fn links_recording(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| {
            MediaState::of_song(tab.document.song()).is_some_and(|state| state.source.is_some())
        })
    }

    /// Takes the video away from the open song, keeping its recording and sync points (one
    /// undo step).
    pub(super) fn unlink_video(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(mut state) = MediaState::of_song(tab.document.song()) else {
            return;
        };
        if state.video.is_none() {
            return;
        }
        state.video = None;
        let keep = state.source.is_some() || !state.points.is_empty();
        self.apply_command(
            Command::SetSongMedia {
                state: keep.then(|| state.to_json()),
            },
            false,
        );
    }

    /// Hands the open song's recording and its level to playback when the song changed
    /// since the last look, starting a decode for a file not read yet. Call every frame.
    pub(super) fn sync_recording(&mut self, ctx: &egui::Context) {
        let key = self
            .tabs
            .get(self.active)
            .map(|tab| (tab.id, tab.document.editor().revision()));
        if key == self.recording.synced {
            return;
        }
        self.recording.synced = key;
        let sync_mode = self.recording.view.sync_mode == key.map(|(id, _)| id);
        let media = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()));
        let state = media.clone().filter(|state| state.enabled);
        // A file is known by its path; a song's own backing track (a Guitar Pro 8 file's)
        // by the song's file and the asset's name (its bytes are read from the song). A
        // linked file is never copied into the song: one that is not there (the song on
        // another computer) is reported, and the strip offers to find it.
        let song = self.tabs.get(self.active).map(|tab| tab.document.song());
        let from_song = state
            .as_ref()
            .is_some_and(|state| matches!(state.source, Some(MediaSource::Embedded { .. })));
        let wanted = state.as_ref().and_then(|state| match &state.source {
            _ if from_song => {
                let tab = self.tabs.get(self.active)?;
                let name = tab
                    .document
                    .song()
                    .embedded_audio()
                    .and_then(|audio| audio.asset_path)
                    .unwrap_or("backing track")
                    .to_owned();
                Some(PathBuf::from(format!(
                    "{}#{name}",
                    tab.document.path().display()
                )))
            }
            Some(MediaSource::Local { path, .. }) if !path.is_empty() => Some(PathBuf::from(path)),
            _ => None,
        });
        let embedded = song.filter(|_| from_song).and_then(|song| {
            let audio = song.embedded_audio()?;
            let extension = audio
                .asset_path
                .and_then(|path| path.rsplit_once('.'))
                .map(|(_, extension)| extension.to_owned());
            Some((audio.bytes.to_vec(), extension))
        });
        let gain = state
            .as_ref()
            .map_or(1.0, |state| if state.muted { 0.0 } else { state.volume });
        self.playback.set_media_gain(gain);
        // One source is heard at a time. A video that this build cannot play falls back to
        // the recording (or the song), so a song with a kept video link is never silent.
        let mut heard = state.as_ref().map_or(Heard::Song, MediaState::heard);
        if matches!(heard, Heard::Video | Heard::VideoSong) && !self.video.available() {
            let with_song = heard == Heard::VideoSong;
            let has_recording = state.as_ref().is_some_and(|state| state.source.is_some());
            heard = match (has_recording, with_song) {
                (true, true) => Heard::Both,
                (true, false) => Heard::Recording,
                (false, _) => Heard::Song,
            };
        }
        // The alternative sync mode always listens to the recording; the score is silent.
        if sync_mode && state.as_ref().is_some_and(|state| state.source.is_some()) {
            heard = Heard::Recording;
        }
        self.playback.set_heard(heard);
        // Checked once per revision, not per frame: the strip names the path until the
        // file is found again (Find the File… links it and starts a decode).
        #[cfg(not(target_arch = "wasm32"))]
        let missing = media.as_ref().is_some_and(|state| match &state.source {
            Some(MediaSource::Local { path, .. }) if !path.is_empty() => {
                !std::path::Path::new(path).exists()
            }
            _ => false,
        });
        #[cfg(target_arch = "wasm32")]
        let missing = false;
        self.recording.missing = missing;
        if wanted == self.recording.path {
            return;
        }
        for cancel in [
            self.recording.decoding.take(),
            self.recording.syncing.take(),
        ]
        .into_iter()
        .flatten()
        {
            cancel.store(true, Ordering::Relaxed);
        }
        self.recording.path = wanted.clone();
        self.recording.loaded = None;
        self.recording.error = None;
        self.playback.set_media_recording(None);
        if let Some(path) = wanted {
            let cancel = Arc::new(AtomicBool::new(false));
            self.recording.decoding = Some(Arc::clone(&cancel));
            let started = match embedded {
                Some((bytes, extension)) => self
                    .tasks
                    .decode_embedded_recording(path, bytes, extension, cancel, ctx),
                None => self.tasks.decode_recording(path, cancel, ctx),
            };
            if let Err(error) = started {
                self.notice = Some(error);
            }
        }
    }

    /// A decode finished: its recording plays if its file is still the one wanted.
    pub(super) fn recording_decoded(
        &mut self,
        path: PathBuf,
        result: Result<Arc<Recording>, String>,
        ctx: &egui::Context,
    ) {
        if self.recording.path.as_ref() != Some(&path) {
            return;
        }
        self.recording.decoding = None;
        match result {
            Ok(recording) => {
                self.playback
                    .set_media_recording(recording.clip().map(Arc::new));
                if recording.damaged() > 0 {
                    self.notice = Some(format!(
                        "{}: {} damaged part(s) of the recording play as silence.",
                        file_name(&path),
                        recording.damaged()
                    ));
                }
                self.recording.loaded = Some(recording);
                // A recording just linked syncs itself; one already synced keeps its points.
                let unsynced = self
                    .tabs
                    .get(self.active)
                    .and_then(|tab| MediaState::of_song(tab.document.song()))
                    .is_some_and(|state| state.points.is_empty());
                if unsynced {
                    self.sync_automatically(ctx);
                }
            }
            Err(error) => {
                self.notice = Some(format!("{}: {error}", file_name(&path)));
                self.recording.error = Some(error);
            }
        }
    }

    /// Finds where the open song's bars lie in its recording, in the background (the
    /// result is one undo step).
    pub(super) fn sync_automatically(&mut self, ctx: &egui::Context) {
        let (Some(recording), Some(path)) =
            (self.recording.loaded.clone(), self.recording.path.clone())
        else {
            return;
        };
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if let Some(cancel) = self.recording.syncing.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.recording.syncing = Some(Arc::clone(&cancel));
        let song = tab.document.song().clone();
        // The bars placed by hand (on their first beat) guide the search and stay.
        let state = MediaState::of_song(&song);
        let timing = if state.as_ref().is_some_and(|state| state.steady) {
            gscore_audio::Timing::Steady
        } else {
            gscore_audio::Timing::Free
        };
        let guides = state
            .map(|state| {
                state
                    .points
                    .iter()
                    .filter(|point| !point.auto && point.beat == 0)
                    .map(|point| (point.measure, point.occurrence, point.media_micros))
                    .collect()
            })
            .unwrap_or_default();
        if let Err(error) = self.tasks.auto_sync(
            song,
            recording,
            path,
            crate::tasks::HandPlaced { guides, timing },
            cancel,
            ctx,
        ) {
            self.recording.syncing = None;
            self.notice = Some(error);
        }
    }

    /// Whether an automatic sync is running.
    pub(super) fn syncing(&self) -> bool {
        self.recording.syncing.is_some()
    }

    /// An automatic sync finished: its points replace the song's (one undo step), if its
    /// recording is still the one linked.
    pub(super) fn auto_synced(
        &mut self,
        path: PathBuf,
        result: Result<Vec<(usize, usize, i64, bool)>, String>,
    ) {
        if self.recording.path.as_ref() != Some(&path) {
            return;
        }
        self.recording.syncing = None;
        let points = match result {
            Ok(points) => points,
            Err(error) => {
                self.notice = Some(format!("Not synced: {error}"));
                return;
            }
        };
        let Some(mut state) = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
        else {
            return;
        };
        let count = points.len();
        let kept = points.iter().filter(|point| !point.3).count();
        // Told only the first time (a recording just linked): syncing again while the
        // markers are being corrected shows its result on the strip.
        let first = state.points.is_empty();
        state.points = points
            .into_iter()
            .map(
                |(measure, occurrence, media_micros, auto)| super::media::MediaPoint {
                    measure,
                    beat: 0,
                    occurrence,
                    media_micros,
                    auto,
                },
            )
            .collect();
        self.apply_command(
            Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
        if !first {
            return;
        }
        self.inform(if kept == 0 {
            format!(
                "The song follows the recording: {count} bars placed. Drag a marker to \
                 correct one, then sync again: the bars you placed stay and guide it."
            )
        } else {
            format!(
                "The song follows the recording: {count} bars placed around the {kept} you \
                 placed by hand."
            )
        });
    }

    /// The open song's decoded recording, once read (for the sync strip's waveform).
    pub(super) fn loaded_recording(&self) -> Option<&Arc<Recording>> {
        self.recording.loaded.as_ref()
    }
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use gscore_edit::Keymap;

    use super::*;
    use crate::document::Document;
    use crate::settings::Settings;

    fn app() -> (egui::Context, GuitarScoreApp) {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).expect("a song");
        app.push_tab(Document::new(
            PathBuf::from("song.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        (ctx, app)
    }

    #[test]
    fn unlinking_audio_asks_first_and_keeps_the_video() {
        use super::super::media::{MediaPoint, VideoLink};

        let (_ctx, mut app) = app();
        let media = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            video: Some(VideoLink {
                video: "aB3_dE5-gH7".to_owned(),
                offset_micros: 0,
            }),
            points: vec![MediaPoint {
                measure: 0,
                beat: 0,
                occurrence: 0,
                media_micros: 500_000,
                auto: false,
            }],
            ..MediaState::default()
        };
        app.apply_command(
            Command::SetSongMedia {
                state: Some(media.to_json()),
            },
            false,
        );
        app.ask_unlink_recording();
        assert!(matches!(app.dialog, Some(Dialog::UnlinkAudio)));
        assert!(
            app.links_recording(),
            "nothing is removed before the answer"
        );

        app.unlink_recording();
        let state = MediaState::of_song(app.document().expect("a document").song())
            .expect("the video keeps the media state");
        assert!(state.source.is_none());
        assert!(state.points.is_empty());
        assert!(state.video.is_some());
    }

    /// A short mono 16-bit WAV file.
    fn wav() -> Vec<u8> {
        let data: Vec<u8> = (0..4_800_i16)
            .flat_map(|s| (s % 100).to_le_bytes())
            .collect();
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + data.len() as u32).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16_u32.to_le_bytes());
        out.extend(1_u16.to_le_bytes());
        out.extend(1_u16.to_le_bytes());
        out.extend(48_000_u32.to_le_bytes());
        out.extend(96_000_u32.to_le_bytes());
        out.extend(2_u16.to_le_bytes());
        out.extend(16_u16.to_le_bytes());
        out.extend(b"data");
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
        out
    }

    #[test]
    fn a_linked_recording_is_decoded_once_and_a_stale_one_dropped() {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "gscore-linked-recording-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("a folder");
        let file = dir.join("take.wav");
        std::fs::write(&file, wav()).expect("written");
        let (ctx, mut app) = app();
        assert!(!app.links_recording());
        app.use_picked_recording(file.clone());
        assert!(app.links_recording());
        app.sync_recording(&ctx);
        assert_eq!(app.recording.path.as_ref(), Some(&file));
        assert!(app.recording.decoding.is_some());
        // Nothing changed: no second decode.
        let first = app.recording.decoding.clone();
        app.sync_recording(&ctx);
        assert!(Arc::ptr_eq(
            first.as_ref().expect("decoding"),
            app.recording.decoding.as_ref().expect("still")
        ));

        // A decode of another file (a stale one) is dropped.
        let other = gscore_audio::decode_recording(&file, &|| false).expect("decodes");
        app.recording_decoded(dir.join("other.wav"), Ok(Arc::new(other.clone())), &ctx);
        assert!(app.loaded_recording().is_none());
        app.recording_decoded(file.clone(), Ok(Arc::new(other)), &ctx);
        assert!(app.loaded_recording().is_some());

        // Unlinking (one undo step) forgets it and cancels nothing that runs.
        app.unlink_recording();
        app.sync_recording(&ctx);
        assert!(app.recording.path.is_none() && app.loaded_recording().is_none());
        app.apply_command(Command::Undo, false);
        app.sync_recording(&ctx);
        assert_eq!(app.recording.path.as_ref(), Some(&file));

        // A file that cannot be read is said, and the song plays without it.
        app.recording_decoded(file.clone(), Err("not audio".to_owned()), &ctx);
        assert!(
            app.notice
                .as_deref()
                .is_some_and(|n| n.contains("take.wav"))
        );
        let _ = std::fs::remove_dir_all(dir);
    }
}
