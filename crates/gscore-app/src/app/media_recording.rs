//! The open song's linked recording (M27): linking and unlinking a file, decoding it in
//! the background, and handing it to playback with its level.
//!
//! Every frame the open song's media state is compared with what playback was given (by
//! tab and editor revision, so an unchanged song costs nothing). A different file starts a
//! decode and cancels the one running; a decode that finishes for a file no longer wanted
//! is dropped. A recording that cannot be read is reported once and the song plays without
//! it: editing and the score's own playback are never held up by it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gscore_audio::Recording;
use gscore_edit::Command;

use super::GuitarScoreApp;
use super::alert::{AlertIcon, Answer, Reply, alert};
use super::files::Dialog;
use super::media::{Heard, MediaSource, MediaState, PathBase, heard_playable, relative_between};
use super::share_targets::human_size;
use super::tab::TabId;
use crate::chain_settings::ChainSetting;
use crate::playback::media::MediaProblem;

/// Why an automatic sync runs: right after linking a recording (it then says it did it), or
/// because the user pressed Sync Automatically (the strip shows its result, no notice).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SyncOrigin {
    Automatic,
    Manual,
}

/// An automatic sync at work, and the song as it was then. Its worker takes seconds, and
/// the person may go on editing or show another song meanwhile.
#[derive(Debug)]
struct RunningSync {
    cancel: Arc<AtomicBool>,
    tab: TabId,
    origin: SyncOrigin,
    media: Option<MediaState>,
    sequence: Result<gscore_play::Sequence, String>,
}

impl RunningSync {
    /// Whether `song` still has the bars, notes and placed markers the sync worked from.
    fn fits(&self, song: &gscore_model::Song) -> bool {
        let points = |media: &Option<MediaState>| {
            media
                .as_ref()
                .map(|media| (media.source.clone(), media.points.clone(), media.steady))
        };
        points(&self.media) == points(&MediaState::of_song(song))
            && self.sequence == sync_sequence(song)
    }
}

fn sync_sequence(song: &gscore_model::Song) -> Result<gscore_play::Sequence, String> {
    gscore_play::sync_sequence(song).map_err(|error| error.to_string())
}

/// What a sync did: `count` bars, `kept` of them placed by hand.
fn sync_summary(steady: bool, count: usize, kept: usize) -> String {
    match (steady, kept) {
        (true, 0) => format!(
            "Synced {count} bars by listening. Steady tempo needs bars placed by hand: \
             place the first and the last bar, then sync again."
        ),
        (true, 1) => format!(
            "Synced {count} bars at the recording's overall tempo from the one bar you \
             placed. For the exact tempo, place a second bar by hand far from it (the \
             last bar), then sync again."
        ),
        (true, _) => format!(
            "Synced {count} bars, spaced by the written tempo along the {kept} bars you \
             placed by hand."
        ),
        (false, 0) => format!("Synced {count} bars by listening."),
        (false, _) => format!("Synced {count} bars around the {kept} you placed by hand."),
    }
}

/// What the first sync of a recording just linked says, which nobody asked for.
fn first_sync_message(count: usize, kept: usize) -> String {
    if kept == 0 {
        format!(
            "The song follows the recording: {count} bars placed. Drag a marker to \
             correct one, then sync again: the bars you placed stay and guide it."
        )
    } else {
        format!(
            "The song follows the recording: {count} bars placed around the {kept} you \
             placed by hand."
        )
    }
}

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
    syncing: Option<RunningSync>,
    /// Why the wanted file could not be read (shown in the sync strip).
    pub(super) error: Option<String>,
    /// The linked local file was not on disk when the song was last looked at (the song
    /// came from another machine, or the file moved); the strip names its path.
    pub(super) missing: bool,
    /// How much the wanted file adds to the song's, or why it cannot be saved there; the
    /// inner `None` while that is being found out.
    size: Option<Option<Result<usize, String>>>,
    /// The sync strip's own state.
    pub(super) view: super::media_strip::StripView,
}

/// The folder a song's file lives in, when its path names one (an unsaved song has none).
fn song_folder(path: &Path) -> Option<PathBuf> {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

/// The local recording to read, and whether its file is missing: the song-relative path
/// when it is there (the song and the audio moved together), else the absolute fallback.
#[cfg(not(target_arch = "wasm32"))]
fn local_wanted(media: Option<&MediaState>, song_dir: Option<&Path>) -> (Option<PathBuf>, bool) {
    let Some((relative, absolute)) = media.and_then(|media| media.local_paths(song_dir)) else {
        return (None, false);
    };
    if let Some(path) = relative {
        if path.is_file() {
            return (Some(path), false);
        }
        if let Some(absolute) = absolute.filter(|path| path.is_file()) {
            return (Some(absolute), false);
        }
        return (Some(path), true);
    }
    match absolute {
        Some(path) => {
            let missing = !path.is_file();
            (Some(path), missing)
        }
        None => (None, false),
    }
}

/// The browser's recording is kept in the page's storage under its linked path, which is
/// never a file on disk.
#[cfg(target_arch = "wasm32")]
fn local_wanted(media: Option<&MediaState>, _song_dir: Option<&Path>) -> (Option<PathBuf>, bool) {
    let path = media
        .and_then(|media| media.source.as_ref())
        .and_then(|source| match source {
            MediaSource::Local { path, .. } if !path.is_empty() => Some(PathBuf::from(path)),
            _ => None,
        });
    (path, false)
}

/// The file of the recording linked to `tab`'s song.
pub(super) fn linked_file(tab: &super::tab::Tab) -> Option<PathBuf> {
    let media = MediaState::of_song(tab.document.song());
    local_wanted(media.as_ref(), song_folder(tab.document.path()).as_deref()).0
}

impl GuitarScoreApp {
    /// Whether Save puts the open song's recording into its file, and why that cannot be
    /// chosen, if it cannot.
    pub(super) fn recording_in_file(&self) -> (bool, Option<&'static str>) {
        let media = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()));
        match media {
            Some(media) if media.embedded() => (true, Some("The recording is the song file's own")),
            Some(media) if media.source.is_some() => (media.saved_in_file(), None),
            _ => (false, Some("No audio is linked")),
        }
    }

    /// What saving the recording in the file means, as a tip, with what it adds to the file.
    pub(super) fn in_file_tip(&self) -> String {
        // The linked file may be gone: a save keeps the copy the song has.
        let copy = || {
            let song = self.tabs.get(self.active)?.document.song();
            let media = MediaState::of_song(song).filter(MediaState::saved_in_file);
            media.and(song.embedded_audio())
        };
        let size = match (&self.recording.size, copy()) {
            (Some(Some(Ok(bytes))), _) => {
                format!("The audio adds {} to the file", human_size(*bytes))
            }
            (Some(Some(Err(_))), Some(copy)) => {
                format!(
                    "The audio adds {} to the file",
                    human_size(copy.bytes.len())
                )
            }
            (Some(Some(Err(why))), None) => format!("The audio cannot be saved: {why}"),
            _ => "The audio's size in the file is being worked out…".to_owned(),
        };
        format!(
            "The song plays with its recording on any computer, also in Guitar Pro 8. Share \
             links never hold the recording\n{size}"
        )
    }

    /// Why the recording cannot be taken into or out of the file (`why`), as a tip: a Guitar
    /// Pro 8 song's own recording with its size.
    pub(super) fn not_in_file_tip(&self, why: &str) -> String {
        let song = self.tabs.get(self.active).map(|tab| tab.document.song());
        match song.and_then(gscore_model::Song::embedded_audio) {
            Some(audio) => format!("{why} ({})", human_size(audio.bytes.len())),
            None => why.to_owned(),
        }
    }

    /// Finds out how much the linked recording adds to the song's file, once: the pointer is
    /// on a control whose tip says it.
    pub(super) fn size_recording(&mut self, ctx: &egui::Context) {
        if self.recording.size.is_some() {
            return;
        }
        let Some(path) = self.recording.path.clone() else {
            return;
        };
        self.recording.size = Some(None);
        if let Err(why) = self.tasks.size_recording(path, ctx) {
            self.recording.size = Some(Some(Err(why)));
        }
    }

    /// The size of the recording at `path` in a song's file is known.
    pub(super) fn recording_sized(&mut self, path: PathBuf, result: Result<usize, String>) {
        if self.recording.path.as_ref() == Some(&path) {
            self.recording.size = Some(Some(result));
        }
    }

    /// Has Save put the linked recording into the song's file, or not (one undo step).
    pub(super) fn save_recording_in_file(&mut self, on: bool) {
        let (now, off) = self.recording_in_file();
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let Some(mut state) = MediaState::of_song(tab.document.song()) else {
            return;
        };
        if off.is_some() || now == on {
            return;
        }
        state.in_file = Some(on);
        self.apply_command(
            Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            false,
        );
    }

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
        let replacing = state.source.is_some();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        // A recording beside the song (or in a folder beside its own) is stored relative to
        // it, so the two move together; its absolute path stays as the fallback. One
        // elsewhere is stored absolutely, where it is.
        let relative = song_folder(tab.document.path())
            .as_deref()
            .and_then(|folder| relative_between(folder, &path));
        let (stored, base) = match relative {
            Some(relative) => (relative, PathBase::Song),
            None => (path.to_string_lossy().into_owned(), PathBase::Absolute),
        };
        state.source_base = base;
        state.source_absolute = if base == PathBase::Song {
            path.to_string_lossy().into_owned()
        } else {
            String::new()
        };
        state.source = Some(MediaSource::Local { path: stored, name });
        // A newly linked recording is what the user wants to hear: only it, as its Audio
        // row solo would. Replacing a recording's file leaves the rows as they were.
        if !replacing {
            state.recording.muted = false;
            state.recording.soloed = true;
            state.video_level.muted = true;
            state.song_muted = false;
            state.song_soloed = false;
        }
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

    /// The effects of the open song's recording.
    pub(super) fn recording_chain(&self) -> ChainSetting {
        self.tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
            .and_then(|state| state.chain)
            .map(|chain| *chain)
            .unwrap_or_default()
    }

    /// Gives the open song's recording the effects `chain`; the steps of one drag are one
    /// undo step.
    pub(super) fn set_recording_chain(&mut self, chain: ChainSetting) {
        let Some(mut state) = self
            .tabs
            .get(self.active)
            .and_then(|tab| MediaState::of_song(tab.document.song()))
        else {
            return;
        };
        state.chain = (chain != ChainSetting::default()).then(|| Box::new(chain));
        let merge = self.sound_merge(true);
        self.apply_command(
            Command::SetSongMedia {
                state: Some(state.to_json()),
            },
            merge,
        );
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
        // The copy in the file goes too: left there, the song would open linked to it again.
        if state.in_file.is_some() || tab.document.song().embedded_audio().is_some() {
            state.in_file = Some(false);
        }
        state.source = None;
        state.chain = None;
        state.source_base = PathBase::Absolute;
        state.source_absolute.clear();
        state.points.clear();
        if self.recording.view.sync_mode == Some(tab.id) {
            self.recording.view.sync_mode = None;
            self.recording.view.sync_start_micros = None;
            self.recording.synced = None;
        }
        let state = if state.has_video() {
            Some(state)
        } else {
            state.without_media()
        };
        self.apply_command(
            Command::SetSongMedia {
                state: state.map(|state| state.to_json()),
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
        if !state.has_video() {
            return;
        }
        state.videos.clear();
        state.active_video = 0;
        let state = if state.source.is_some() || !state.points.is_empty() {
            Some(state)
        } else {
            state.without_media()
        };
        self.apply_command(
            Command::SetSongMedia {
                state: state.map(|state| state.to_json()),
            },
            false,
        );
    }

    /// What is actually heard of `media`: a recording that is linked but has not been read
    /// (a file from another computer, or one still decoding) and a video this build cannot
    /// play fall back to the score, so a song opened elsewhere is never silent. A Master
    /// mute is the user's own choice and stays.
    pub(super) fn heard_media(&self, media: &MediaState) -> Heard {
        heard_playable(
            media,
            self.recording.loaded.is_some(),
            self.video.available(),
        )
    }

    /// Whether the open song's recording can play, or soon can (it is being decoded).
    pub(super) fn recording_plays_or_decodes(&self) -> bool {
        self.recording.loaded.is_some() || self.recording.decoding.is_some()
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
        let (wanted, missing) = self.wanted_recording(media.as_ref());
        // The recording of the song shown before says nothing about this one's.
        if wanted != self.recording.path {
            self.recording.loaded = None;
        }
        let gain = state.as_ref().map_or(1.0, |state| state.recording.volume);
        self.playback.set_media_gain(gain);
        let pitch = state.as_ref().map_or(0.0, |state| state.pitch.total());
        self.playback.set_media_pitch(pitch);
        let chain = state.as_ref().and_then(|state| state.chain.as_deref());
        self.playback
            .set_recording_chain(chain.cloned().unwrap_or_default());
        // What is heard, with the media rows' levels already applied. A source that cannot
        // play (a recording from another computer, a video this build has no player for)
        // gives the score its own sound back.
        let mut heard = media
            .as_ref()
            .map_or(Heard::song(), |media| self.heard_media(media));
        // The alternative sync mode always listens to the recording; the score is silent.
        if sync_mode
            && self.recording.loaded.is_some()
            && state.as_ref().is_some_and(|state| state.source.is_some())
        {
            heard = Heard::recording();
        }
        self.playback.set_heard(heard);
        // Checked once per revision, not per frame: the strip names the path until the
        // file is found again (Find the File… links it and starts a decode).
        self.recording.missing = missing;
        if wanted == self.recording.path {
            return;
        }
        for cancel in [
            self.recording.decoding.take(),
            self.recording.syncing.take().map(|sync| sync.cancel),
        ]
        .into_iter()
        .flatten()
        {
            cancel.store(true, Ordering::Relaxed);
        }
        self.recording.path = wanted.clone();
        self.recording.loaded = None;
        self.recording.size = None;
        self.recording.error = None;
        self.playback.set_media_recording(None);
        // A linked file that is not on this machine (another computer, or it moved): the
        // score plays its own sound until the file is found again. No notification: the
        // sync strip says the file is not found, and offers to find it.
        if let Some(path) = wanted
            && !missing
        {
            self.start_decoding(path, ctx);
        }
    }

    /// The recording the open song (whose media are `media`) names, and whether its file is
    /// missing.
    fn wanted_recording(&self, media: Option<&MediaState>) -> (Option<PathBuf>, bool) {
        // A file is known by its path; a song's own backing track (a Guitar Pro 8 file's)
        // by the song's file and the asset's name (its bytes are read from the song). A
        // linked file that is not there (the song on another computer) plays from the copy
        // in the song, if it was saved with one; else it is reported, and the strip offers
        // to find it.
        let folder = self
            .tabs
            .get(self.active)
            .and_then(|tab| song_folder(tab.document.path()));
        // The source is read even while the audio is off, so the waveform stays drawn (dimmed)
        // and turning it on needs no second decode.
        let from_song = media.is_some_and(MediaState::embedded);
        if from_song {
            let key = self.tabs.get(self.active).map(|tab| {
                let name = tab
                    .document
                    .song()
                    .embedded_audio()
                    .and_then(|audio| audio.asset_path)
                    .unwrap_or("backing track")
                    .to_owned();
                PathBuf::from(format!("{}#{name}", tab.document.path().display()))
            });
            (key, false)
        } else {
            let (path, missing) = local_wanted(media, folder.as_deref());
            (path, missing && !self.holds_copy(media))
        }
    }

    /// Whether the open song, whose media are `media`, holds a copy of its linked recording.
    fn holds_copy(&self, media: Option<&MediaState>) -> bool {
        media.is_some_and(MediaState::saved_in_file)
            && self
                .tabs
                .get(self.active)
                .is_some_and(|tab| tab.document.song().embedded_audio().is_some())
    }

    /// Reads the open song's recording, known as `path`, in the background.
    fn start_decoding(&mut self, path: PathBuf, ctx: &egui::Context) {
        // The song's own recording is copied for the decode only now, when the source
        // changed: copying it at every look cost tens of MB a key.
        let embedded = self
            .tabs
            .get(self.active)
            .map(|tab| tab.document.song())
            .filter(|song| {
                // In the browser no path is a file: the page's storage is asked first there.
                MediaState::of_song(song).is_some_and(|media| {
                    media.embedded()
                        || media.saved_in_file()
                            && (cfg!(target_arch = "wasm32") || !path.is_file())
                })
            })
            .and_then(|song| {
                let audio = song.embedded_audio()?;
                let extension = audio
                    .asset_path
                    .and_then(|path| path.rsplit_once('.'))
                    .map(|(_, extension)| extension.to_owned());
                Some((audio.bytes.to_vec(), extension))
            });
        // A recording the page's storage may have: the song's copy plays only if it has not.
        #[cfg(target_arch = "wasm32")]
        if crate::recording_store::file_key(&path).is_some() {
            let cancel = Arc::new(AtomicBool::new(false));
            self.recording.decoding = Some(Arc::clone(&cancel));
            let copy = embedded.map(|(bytes, _)| bytes);
            self.tasks.decode_kept_recording(path, copy, cancel, ctx);
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.recording.decoding = Some(Arc::clone(&cancel));
        let started = match embedded {
            Some((bytes, extension)) => self
                .tasks
                .decode_embedded_recording(path, bytes, extension, cancel, ctx),
            #[cfg(not(target_arch = "wasm32"))]
            None => self.tasks.decode_recording(path, cancel, ctx),
            #[cfg(target_arch = "wasm32")]
            None => {
                self.tasks.decode_kept_recording(path, None, cancel, ctx);
                Ok(())
            }
        };
        if let Err(error) = started {
            self.notice = Some(error);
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
        // What is heard depends on whether the recording is there: look again, as the song
        // itself did not change.
        self.recording.synced = None;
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
                    self.sync_automatically(ctx, SyncOrigin::Automatic);
                }
            }
            Err(error) => {
                self.notice = Some(format!("{}: {error}", file_name(&path)));
                self.recording.error = Some(error);
            }
        }
    }

    /// Finds where the open song's bars lie in its recording, in the background (the
    /// result is one undo step). Only a sync right after linking the recording says it
    /// did it; a manual one shows its result on the strip.
    pub(super) fn sync_automatically(&mut self, ctx: &egui::Context, origin: SyncOrigin) {
        self.sync_tab(self.active, origin, ctx);
    }

    /// [`Self::sync_automatically`] for the tab at `index`, which plays along with the
    /// recording loaded now.
    fn sync_tab(&mut self, index: usize, origin: SyncOrigin, ctx: &egui::Context) {
        let (Some(recording), Some(tab)) = (self.recording.loaded.clone(), self.tabs.get(index))
        else {
            return;
        };
        if let Some(sync) = self.recording.syncing.take() {
            sync.cancel.store(true, Ordering::Relaxed);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let song = tab.document.song().clone();
        // The bars placed by hand (on their first beat) guide the search and stay.
        let state = MediaState::of_song(&song);
        self.recording.syncing = Some(RunningSync {
            cancel: Arc::clone(&cancel),
            tab: tab.id,
            origin,
            media: state.clone(),
            sequence: sync_sequence(&song),
        });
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
            crate::tasks::HandPlaced { guides, timing },
            cancel,
            ctx,
        ) {
            self.recording.syncing = None;
            self.notice = Some(error);
        }
    }

    /// Says why the open song's recording does not play along. That its sync points no longer
    /// fit is said once until it is synced again, however the editing goes on.
    pub(super) fn tell_media_problem(&mut self) {
        let text = match self.playback.take_media_problem() {
            None => return,
            Some(MediaProblem::Unheard) => {
                "The recording is not heard: playing along with it needs the built-in \
                 synthesizer (Settings › Audio I/O)."
            }
            Some(MediaProblem::Unsynced) => {
                let Some(tab) = self.tabs.get_mut(self.active) else {
                    return;
                };
                if std::mem::replace(&mut tab.sync_problem_told, true) {
                    return;
                }
                "The recording no longer matches the tab, so the score plays at its own \
                 tempo. Sync again when the tab is finished."
            }
        };
        self.notice = Some(text.to_owned());
    }

    /// Whether an automatic sync of the open song is running.
    pub(super) fn syncing(&self) -> bool {
        let shown = self.tabs.get(self.active).map(|tab| tab.id);
        let running = self.recording.syncing.as_ref().map(|sync| sync.tab);
        running.is_some() && running == shown
    }

    /// An automatic sync finished: its points replace those of the song it was started for
    /// (one undo step), also when another song is shown now. If that song changed so that
    /// the points may not fit, it is synced again: a bar placed by hand meanwhile guides
    /// it and stays.
    pub(super) fn auto_synced(
        &mut self,
        result: Result<Vec<(usize, usize, i64, bool)>, String>,
        ctx: &egui::Context,
    ) {
        let Some(sync) = self.recording.syncing.take() else {
            return;
        };
        // Closed meanwhile: nothing to place the points in.
        let Some(index) = self.tab_index(sync.tab) else {
            return;
        };
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        let Some(mut state) = MediaState::of_song(tab.document.song()) else {
            return;
        };
        if !sync.fits(tab.document.song()) {
            self.sync_tab(index, sync.origin, ctx);
            return;
        }
        let points = match result {
            Ok(points) => points,
            Err(error) => {
                self.notice = Some(format!("Not synced: {error}"));
                return;
            }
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
        // A bar the sync could not hear (nothing starts in it) still gets its marker,
        // placed between its neighbours.
        state.points = super::media_link::filled_in(state.points, tab.document.song());
        let command = Command::SetSongMedia {
            state: Some(state.to_json()),
        };
        let shown = index == self.active;
        if shown {
            self.apply_command(command, false);
        } else if let Some(tab) = self.tabs.get_mut(index)
            && let Err(error) = tab
                .document
                .editor_mut()
                .execute_command_merged(command, false)
        {
            self.notice = Some(error.to_string());
            return;
        }
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.sync_problem_told = false;
        }
        // Every sync says what it did (a sync again changes little on the strip); steady
        // timing without two bars placed by hand says what it needs.
        let steady = state.steady;
        let summary = sync_summary(steady, count, kept);
        if !shown {
            let title = self.tabs.get(index).map(super::tab::Tab::display_title);
            self.inform(format!("{}: {summary}", title.unwrap_or_default()));
            return;
        }
        self.status = Some(summary.clone());
        if steady && kept < 2 {
            self.inform(summary);
            return;
        }
        if sync.origin != SyncOrigin::Automatic || !first {
            return;
        }
        self.inform(first_sync_message(count, kept));
    }

    /// The open song's decoded recording, once read (for the sync strip's waveform).
    pub(super) fn loaded_recording(&self) -> Option<&Arc<Recording>> {
        self.recording.loaded.as_ref()
    }
}

fn file_name(path: &Path) -> String {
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

    /// As if an automatic sync of the open song had been started.
    fn started(app: &mut GuitarScoreApp, origin: SyncOrigin) {
        let tab = app.tabs.get(app.active).expect("a tab");
        let song = tab.document.song();
        app.recording.syncing = Some(RunningSync {
            cancel: Arc::new(AtomicBool::new(false)),
            tab: tab.id,
            origin,
            media: MediaState::of_song(song),
            sequence: sync_sequence(song),
        });
    }

    #[test]
    fn a_recording_linked_beside_the_song_is_stored_relative_to_it() {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "gscore-relative-link-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let audio_dir = dir.join("Audio");
        std::fs::create_dir_all(&audio_dir).expect("a folder");
        let audio = audio_dir.join("take.wav");
        std::fs::write(&audio, wav()).expect("written");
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
            dir.join("song.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        app.use_picked_recording(audio.clone());
        let state = MediaState::of_song(app.document().expect("a document").song())
            .expect("the recording is linked");
        assert_eq!(state.source_base, PathBase::Song);
        assert_eq!(state.source_absolute, audio.to_string_lossy());
        let Some(MediaSource::Local { path, .. }) = state.source else {
            panic!("a local recording");
        };
        assert_eq!(path, "Audio/take.wav");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_manual_sync_does_not_inform_but_the_first_automatic_one_does() {
        let (ctx, mut app) = app();
        let path = PathBuf::from("/x/take.wav");
        let linked = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            ..MediaState::default()
        };
        app.apply_command(
            Command::SetSongMedia {
                state: Some(linked.to_json()),
            },
            false,
        );
        app.recording.path = Some(path.clone());
        let count = |app: &GuitarScoreApp| app.inbox.messages().count();
        // The first sync, right after linking: it says what it did.
        started(&mut app, SyncOrigin::Automatic);
        let before = count(&app);
        app.auto_synced(Ok(vec![(0, 0, 1_000_000, true)]), &ctx);
        assert_eq!(count(&app), before + 1, "the first sync informs");
        // Syncing again by hand: the strip shows the result, no notice.
        started(&mut app, SyncOrigin::Manual);
        let before = count(&app);
        app.auto_synced(Ok(vec![(0, 0, 1_100_000, true)]), &ctx);
        assert_eq!(count(&app), before, "a manual sync stays quiet");
        assert_eq!(
            app.status.as_deref(),
            Some("Synced 1 bars by listening."),
            "but the status line says what it did"
        );
    }

    #[test]
    fn a_steady_sync_says_how_many_bars_it_needs_placed_by_hand() {
        let (ctx, mut app) = app();
        let path = PathBuf::from("/x/take.wav");
        let linked = MediaState {
            source: Some(MediaSource::Local {
                path: "/x/take.wav".to_owned(),
                name: "take.wav".to_owned(),
            }),
            steady: true,
            ..MediaState::default()
        };
        app.apply_command(
            Command::SetSongMedia {
                state: Some(linked.to_json()),
            },
            false,
        );
        app.recording.path = Some(path.clone());
        let last = |app: &GuitarScoreApp| app.inbox.messages().last().map(|m| m.text.clone());
        // One bar placed: a second one is asked for, even on a sync again.
        started(&mut app, SyncOrigin::Manual);
        app.auto_synced(
            Ok(vec![(0, 0, 1_000_000, false), (1, 0, 3_000_000, true)]),
            &ctx,
        );
        assert!(
            last(&app).is_some_and(|text| text.contains("place a second bar")),
            "{:?}",
            last(&app)
        );
        // Two: all is well, the status line says so.
        let before = app.inbox.messages().count();
        started(&mut app, SyncOrigin::Manual);
        app.auto_synced(
            Ok(vec![
                (0, 0, 1_000_000, false),
                (1, 0, 3_000_000, true),
                (2, 0, 5_000_000, false),
            ]),
            &ctx,
        );
        assert_eq!(app.inbox.messages().count(), before);
        assert!(
            app.status
                .as_deref()
                .is_some_and(|status| status.contains("along the 2 bars you placed")),
            "{:?}",
            app.status
        );
    }

    #[test]
    fn a_failed_sync_informs_whatever_started_it() {
        let (ctx, mut app) = app();
        app.use_picked_recording(PathBuf::from("/x/take.wav"));
        started(&mut app, SyncOrigin::Manual);
        app.auto_synced(Err("nothing matched".to_owned()), &ctx);
        assert!(
            app.notice()
                .is_some_and(|notice| notice.contains("nothing matched")),
            "{:?}",
            app.notice()
        );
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
            videos: vec![VideoLink {
                video: "aB3_dE5-gH7".to_owned(),
                title: String::new(),
                offset_micros: 0,
            }],
            active_video: 0,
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
        assert!(state.has_video());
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

    /// A song opened with its recording and sync points changes nothing more once the
    /// recording is read: it has to be heard all the same, also back from another song.
    #[test]
    fn a_recording_is_heard_as_soon_as_it_is_read() {
        let dir = std::env::temp_dir().join(format!("gscore-heard-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder");
        let file = dir.join("take.wav");
        std::fs::write(&file, wav()).expect("written");
        let recording = gscore_audio::decode_recording(&file, &|| false).expect("decodes");
        let recording = Arc::new(recording);
        let _ = std::fs::remove_dir_all(&dir);
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2);
        let point = gscore_model::EmbeddedSyncPoint {
            bar: 0,
            position: 0.0,
            bar_index: 0,
            bar_occurrence: 0,
            modified_tempo: None,
            original_tempo: None,
            frame_offset: Some(0),
        };
        let song = gscore_model::testing::with_backing_track(
            &song.expect("a song"),
            wav(),
            "Content/Assets/take.wav",
            true,
            0,
            &[point],
        );
        let (ctx, mut app) = app();
        for name in ["one.gp", "two.gp"] {
            app.push_tab(Document::new(
                dir.join(name),
                song.clone(),
                gscore_session::FileFormat::Gp,
            ));
            let state = crate::app::media_gp8::imported(&song).expect("linked");
            app.apply_command(
                Command::SetSongMedia {
                    state: Some(state.to_json()),
                },
                false,
            );
        }
        for shown in [app.active, app.active - 1, app.active] {
            app.active = shown;
            app.sync_recording(&ctx);
            assert_eq!(app.playback.heard(), Heard::song(), "not read yet");
            let path = app.recording.path.clone().expect("the song's recording");
            app.recording_decoded(path, Ok(Arc::clone(&recording)), &ctx);
            app.sync_recording(&ctx);
            assert_eq!(app.playback.heard(), Heard::recording_and_song());
        }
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
