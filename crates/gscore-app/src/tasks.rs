//! Work that must not block the UI thread (AGENTS.md rule 9): showing the file dialogs,
//! reading and importing a file, and saving one. Each job runs on its own thread and reports back through a
//! channel that the UI polls once per frame.

mod audio_progress;
mod recording;
pub(crate) use recording::HandPlaced;

#[cfg(target_arch = "wasm32")]
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, PoisonError};

pub(crate) use audio_progress::AudioProgress;
use gscore_model::{Difference, Song};
use gscore_play::{Sequence, to_smf};
use gscore_session::{
    FileFormat, FoundSession, Journal, Recovered, RecoveryOptions, SaveError, SaveOptions,
};

/// A finished background job.
#[derive(Debug)]
pub(crate) enum Event {
    /// The open dialog closed: the files chosen (none if it was cancelled), and why some
    /// of them could not be read (browser).
    Picked {
        files: Vec<Picked>,
        problem: Option<String>,
    },
    /// The SoundFont dialog closed; `None` if it was cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    PickedSoundFont(Option<Picked>),
    /// The save dialog closed; `None` if it was cancelled.
    PickedSave(Option<Picked>),
    /// The impulse response dialog closed (for place `place` of `track`'s chain as `kind`);
    /// `None` if it was cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    PickedImpulse {
        track: usize,
        kind: gscore_play::StringKind,
        place: usize,
        /// `Some(part)`: a drum part's chain; `None`: the track's tone.
        part: Option<usize>,
        path: Option<PathBuf>,
    },
    /// The impulse response dialog of the mixer's reverb bus closed; `None` if cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    PickedBusImpulse(Option<PathBuf>),
    /// The impulse response dialog of place `place` of the master's chain closed; `None`
    /// if cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    PickedMasterImpulse { place: usize, path: Option<PathBuf> },
    /// The dialog for a recording to play along with closed; `None` if cancelled.
    PickedRecording(Option<PathBuf>),
    /// File › Compare with…'s file picker closed: the song to compare the open tab with,
    /// `None` if cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
    PickedCompareFile(Option<Picked>),
    /// The picker for a merge's original version closed (`None` if cancelled), with the
    /// two songs to merge.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
    PickedMergeOriginal {
        picked: Option<Picked>,
        sides: Box<MergeSides>,
    },
    /// A recording was decoded, or why it could not be.
    DecodedRecording {
        /// The file.
        path: PathBuf,
        /// The recording, or why it cannot be played.
        result: Result<Arc<gscore_audio::Recording>, String>,
    },
    /// The score was matched with a recording: the sync points (measure, pass, time), or
    /// why there are none.
    AutoSynced {
        /// The recording's file.
        path: PathBuf,
        result: Result<Vec<(usize, usize, i64, bool)>, String>,
    },
    /// The export dialog closed; `None` if it was cancelled.
    PickedExport {
        /// The chosen export format.
        format: crate::export::ExportFormat,
        /// The file the user chose.
        picked: Option<Picked>,
    },
    /// The folder dialog for exporting stems closed; `None` if it was cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    PickedStemsFolder(Option<PathBuf>),
    /// The folder dialog for adding a plugin folder closed; `None` if cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    PickedPluginFolder(Option<PathBuf>),
    /// An export finished (a message for the status bar) or failed (why).
    Exported(Result<String, String>),
    /// An audio export (a song or its stems) is written; says what.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    AudioExported(String),
    /// The user stopped an audio export; says what is left of it.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    ExportCancelled(String),
    /// The printers this computer knows, for the print window `dialog`.
    Printers {
        dialog: u64,
        printers: Vec<crate::print::Printer>,
    },
    /// The score laid out as it is printed (or why it could not be), for the print window
    /// `dialog`.
    PrintPages {
        dialog: u64,
        pages: Result<Arc<gscore_layout::Layout>, String>,
    },
    /// A print job was handed over (a message for the status bar), or why not.
    Printed(Result<String, String>),
    /// A share link's payload was built, or why it could not be. `generation` says which
    /// build it is: the window's options may have changed while it ran.
    Shared {
        /// The generation the build was started for.
        generation: u64,
        /// The payload, or why there is none.
        result: Result<Vec<u8>, String>,
    },
    /// A tone file was written (its path) or not (why); `None` if the dialog was cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    ExportedTone(Option<Result<PathBuf, String>>),
    /// A tone file was read (its bytes) or not (why); `None` if the dialog was cancelled.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    PickedTone(Option<Result<Vec<u8>, String>>),
    /// A save finished or failed.
    Saved {
        /// The file.
        path: PathBuf,
        /// The editor revision that was saved.
        revision: u64,
        /// A message for the status bar, or why nothing was saved.
        result: Result<String, SaveFailure>,
        /// The file as the save left it.
        disk: Option<DiskStamp>,
    },
    /// A file was read and imported, or failed to.
    Opened {
        /// The file.
        path: PathBuf,
        /// Box the song and journal together so neither inflates every queued event.
        result: Result<Box<Opened>, String>,
    },
    /// Two songs were read and compared, or why they could not be.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
    Diffed {
        /// The two songs, their labels and both diffs.
        result: Result<Box<Diffed>, String>,
    },
    /// Three songs were read and merged, or why they could not be.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
    Merged {
        /// The merge result, or why it failed.
        result: Result<Box<MergedLoad>, String>,
    },
    /// A recent song's first page was laid out for the empty workspace's preview, or why
    /// it could not be.
    Previewed {
        /// The file.
        path: PathBuf,
        /// Its first page's layout, shared with the UI.
        result: Result<Arc<gscore_layout::Layout>, String>,
    },
    /// Documents a crash left behind, found at startup.
    FoundRecoverable(Vec<FoundSession>),
    /// A document was recovered (into a new journal), or could not be.
    Recovered {
        /// The recovery folder it came from (removed once recovered).
        session: Box<FoundSession>,
        /// The recovered document's parts, or why it failed.
        result: Result<Box<RecoveredDocument>, String>,
    },
    /// A job panicked (the panic hook wrote a crash report); the message says which.
    Failed(String),
}

impl Event {
    /// Whether this is the answer of a file or folder dialog (so no dialog is open any
    /// more).
    fn answers_dialog(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if matches!(self, Event::PickedRecording(_)) {
            return true;
        }
        matches!(
            self,
            Event::Picked { .. }
                | Event::PickedCompareFile(_)
                | Event::PickedMergeOriginal { .. }
                | Event::PickedSoundFont(_)
                | Event::PickedSave(_)
                | Event::PickedImpulse { .. }
                | Event::PickedBusImpulse(_)
                | Event::PickedMasterImpulse { .. }
                | Event::PickedExport { .. }
                | Event::PickedStemsFolder(_)
                | Event::PickedPluginFolder(_)
                | Event::ExportedTone(_)
                | Event::PickedTone(_)
        )
    }
}

/// A file the user picked. A browser hands the bytes over with the name (there is no
/// path), so they travel together; a native dialog gives only a path, and the open reads
/// the file in the background.
#[derive(Debug)]
pub(crate) struct Picked {
    /// The path (native) or file name (browser).
    pub(crate) path: PathBuf,
    /// The file's bytes, when the picker already read them (browser).
    #[cfg(target_arch = "wasm32")]
    pub(crate) bytes: Vec<u8>,
}

impl Picked {
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn from_path(path: PathBuf) -> Self {
        Picked { path }
    }
}

/// An opened file.
#[derive(Debug)]
pub(crate) struct Opened {
    /// The song.
    pub(crate) song: Song,
    /// Its format.
    pub(crate) format: FileFormat,
    /// Its recovery journal, or why there is none (`Ok(None)`: no recovery directory).
    pub(crate) journal: Result<Option<Journal>, String>,
    /// The file as it was before it was read (`None` in a browser).
    pub(crate) disk: Option<DiskStamp>,
}

/// Two songs compared in a diff tab.
#[derive(Debug)]
pub(crate) struct Diffed {
    /// The old song.
    pub(crate) old_song: Box<Song>,
    /// The new song.
    pub(crate) new_song: Box<Song>,
    /// The new song's format (for its read-only document).
    pub(crate) new_format: FileFormat,
    /// The new file's path.
    pub(crate) new_path: PathBuf,
    /// The labels shown for the old and new sides.
    pub(crate) labels: (String, String),
    /// The music diff.
    pub(crate) song_diff: gscore_model::SongDiff,
    /// The sound diff.
    pub(crate) sound_diff: gscore_sound_state::SoundDiff,
}

impl Diffed {
    /// Diffs the music and sound of `old_song` and `new_song`.
    pub(crate) fn of(
        old_song: Song,
        new_song: Song,
        new_format: FileFormat,
        new_path: PathBuf,
        labels: (String, String),
    ) -> Box<Self> {
        let song_diff = gscore_model::diff(&old_song, &new_song);
        let sound_diff =
            gscore_sound_state::sound_diff(&old_song, &new_song, &song_diff.track_pairings());
        Box::new(Diffed {
            old_song: Box::new(old_song),
            new_song: Box::new(new_song),
            new_format,
            new_path,
            labels,
            song_diff,
            sound_diff,
        })
    }
}

/// A merge loaded for the merge tab.
#[derive(Debug)]
pub(crate) struct MergedLoad {
    /// The common base song.
    pub(crate) base: Box<Song>,
    /// Mine song.
    pub(crate) mine: Box<Song>,
    /// Theirs song.
    pub(crate) theirs: Box<Song>,
    /// The initially merged song.
    pub(crate) song: Box<Song>,
    /// Model conflicts found in the initial merge.
    pub(crate) model_conflicts: Vec<gscore_model::MergeConflict>,
    /// Sound conflicts found in the initial merge.
    pub(crate) sound_conflicts: Vec<gscore_model::MergeConflict>,
    /// Where each merged bar and track came from on base, mine and theirs.
    pub(crate) bar_origins: Vec<gscore_model::BarOrigin>,
    pub(crate) track_origins: Vec<gscore_model::TrackOrigin>,
    /// The path the merged file is written to, or (not `output_chosen`) the one Save as
    /// suggests.
    pub(crate) output_path: PathBuf,
    /// Whether Save writes `output_path` without asking (a merge started by svn or the
    /// command line names its output; one started from a diff asks at the first save).
    pub(crate) output_chosen: bool,
    /// Name shown in messages ("song.gp").
    pub(crate) name: String,
    /// Mine's and theirs' names (file names or tab titles).
    pub(crate) labels: (String, String),
    /// Merged without the original version: every difference is a conflict.
    pub(crate) two_way: bool,
}

/// The two songs of a merge started from a diff: mine (the diff's new side) and theirs
/// (its old side), where Save as suggests saving and their names.
#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
pub(crate) struct MergeSides {
    pub(crate) mine: Song,
    pub(crate) theirs: Song,
    pub(crate) output: PathBuf,
    pub(crate) labels: (String, String),
}

/// Merges `mine` and `theirs` against `base` (without one, every difference is a
/// conflict) into what a merge tab shows.
#[cfg(not(target_arch = "wasm32"))]
fn merged_load(
    base: Option<Song>,
    mine: Song,
    theirs: Song,
    (output, output_chosen): (PathBuf, bool),
    labels: (String, String),
) -> Box<MergedLoad> {
    let two_way = base.is_none();
    let (model, sound, song) = match &base {
        Some(base) => gscore_sound_state::merge_all(base, &mine, &theirs, &[], &[]),
        None => gscore_sound_state::merge_all_two(&mine, &theirs, &[], &[]),
    };
    // Without an original, mine stands in for it (as the two-way merge does).
    let base = base.unwrap_or_else(|| mine.clone());
    let name = output.file_name().map_or_else(
        || output.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    Box::new(MergedLoad {
        base: Box::new(base),
        mine: Box::new(mine),
        theirs: Box::new(theirs),
        song: Box::new(song),
        model_conflicts: model.conflicts,
        sound_conflicts: sound.conflicts,
        bar_origins: model.bar_origins,
        track_origins: model.track_origins,
        output_path: output,
        output_chosen,
        name,
        labels,
        two_way,
    })
}

/// A file's name for a label, or its whole path when it has none.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))] // desktop only (file paths)
pub(crate) fn file_label(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// A recovered document, with the new journal it is recorded in.
#[derive(Debug)]
pub(crate) struct RecoveredDocument {
    /// The replayed editor and what came with it.
    pub(crate) recovered: Recovered,
    /// The new journal (already holding the replayed edits), or why there is none.
    pub(crate) journal: Result<Journal, String>,
}

/// Why a save did not happen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SaveFailure {
    /// The format has no place for these details (a known limit); nothing was written. The
    /// user may save anyway.
    Losses(Vec<String>),
    /// The file written from the song would read back differently: a defect, not a format
    /// limit. Nothing was written. The user may save anyway.
    ReadBackDifferences(Vec<String>),
    /// Anything else; nothing was written, or the result could not be confirmed.
    Other(String),
}

/// How far an open has got, shared with its worker thread.
#[derive(Debug, Clone, Default)]
pub(crate) struct OpenProgress {
    total: Arc<AtomicU64>,
    done: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
}

impl OpenProgress {
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    fn set(&self, done: u64, total: u64) {
        self.total.store(total, Ordering::Relaxed);
        self.done.store(done, Ordering::Relaxed);
    }

    /// The share of the file read, if its size is known.
    pub(crate) fn fraction(&self) -> Option<f32> {
        let total = self.total.load(Ordering::Relaxed);
        if total == 0 {
            return None;
        }
        let done = self.done.load(Ordering::Relaxed).min(total);
        Some(done as f32 / total as f32)
    }

    /// All bytes are read: the importer is working now (which cannot report progress).
    pub(crate) fn importing(&self) -> bool {
        let total = self.total.load(Ordering::Relaxed);
        total > 0 && self.done.load(Ordering::Relaxed) >= total
    }

    /// Asks the worker to stop at its next chance.
    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// A file as it was on disk (length, times and, on Unix, its inode), told apart without
/// reading it: taken before a file is read and after each save, compared before the next
/// save so a file another program changed meanwhile is not overwritten unasked.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) type DiskStamp = craft_platform::watch::FileStamp;
/// A browser has no files of its own to compare.
#[cfg(target_arch = "wasm32")]
pub(crate) type DiskStamp = ();

/// Whether the file at `path` differs from `stamp` in content (not only in its metadata,
/// which Finder tags or a permission change touch). A missing file does not: saving puts it
/// back.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn changed_on_disk(path: &std::path::Path, stamp: DiskStamp) -> bool {
    DiskStamp::at(path).is_some_and(|now| now != stamp && !stamp.metadata_only_change(now))
}

/// What to do with a dialog's answer: the chosen paths (none when it was cancelled) become
/// the event the app handles, as a job's result does.
#[cfg(not(target_arch = "wasm32"))]
type Then = Box<dyn FnOnce(Vec<PathBuf>) -> Event>;

/// The app's file dialogs (`craft-dialogs`): queued, shown at the end of the frame on the
/// main thread with the window as parent, answered on a later frame. Made with the first
/// dialog, which brings the context the answers wake.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct DialogQueue(Option<craft_dialogs::Dialogs<Then>>);

#[cfg(not(target_arch = "wasm32"))]
impl std::fmt::Debug for DialogQueue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DialogQueue")
            .field(
                "open",
                &self.0.as_ref().is_some_and(craft_dialogs::Dialogs::is_open),
            )
            .finish()
    }
}

/// Remembers the folder `path` is in (the folder itself for a folder dialog), so the next
/// dialog starts there.
#[cfg(not(target_arch = "wasm32"))]
fn remember_path(last: &Arc<Mutex<Option<PathBuf>>>, path: &std::path::Path) {
    let dir = if path.is_dir() {
        path.to_path_buf()
    } else {
        path.parent()
            .map_or_else(|| path.to_path_buf(), std::path::Path::to_path_buf)
    };
    *last.lock().unwrap_or_else(PoisonError::into_inner) = Some(dir);
}

/// Background jobs and the channel they report through.
///
/// Public so a desktop host ([`crate::DesktopHost::show_file_dialogs`]) can show the file
/// dialogs queued here; its other methods stay inside the crate.
#[derive(Debug)]
pub struct Tasks {
    sender: Sender<Event>,
    receiver: Receiver<Event>,
    /// Jobs started and not reported yet.
    running: usize,
    /// The open that is running, for its progress bar.
    open: Option<OpenProgress>,
    /// The audio exports that are running.
    audio_exports: Vec<AudioJob>,
    /// The last audio export's id.
    #[cfg(not(target_arch = "wasm32"))]
    next_audio_export: u64,
    /// The path of the file being opened, if one is (so it is not opened twice).
    open_path: Option<PathBuf>,
    /// The user cancelled the running open; its result is dropped.
    open_cancelled: bool,
    /// Browsers hand over a picked file's bytes with its name; they wait here until the
    /// open that `open` starts runs.
    #[cfg(target_arch = "wasm32")]
    picked_bytes: HashMap<PathBuf, Vec<u8>>,
    /// The folder the last file or folder dialog ended in, shared with the dialog threads.
    last_dir: Arc<Mutex<Option<PathBuf>>>,
    /// A file or folder dialog is open on its own thread: another one is not shown over
    /// it, and the app's own interface waits.
    dialog_open: bool,
    /// The file dialogs waiting, open or answered (see [`Tasks::show_dialogs`]).
    #[cfg(not(target_arch = "wasm32"))]
    dialogs: DialogQueue,
}

impl Default for Tasks {
    fn default() -> Self {
        let (sender, receiver) = mpsc::channel();
        Tasks {
            sender,
            receiver,
            running: 0,
            open: None,
            audio_exports: Vec::new(),
            #[cfg(not(target_arch = "wasm32"))]
            next_audio_export: 0,
            open_path: None,
            open_cancelled: false,
            #[cfg(target_arch = "wasm32")]
            picked_bytes: HashMap::new(),
            last_dir: Arc::new(Mutex::new(None)),
            dialog_open: false,
            #[cfg(not(target_arch = "wasm32"))]
            dialogs: DialogQueue::default(),
        }
    }
}

/// A running audio export, as the notifications list it (the browser build has none).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Debug)]
pub(crate) struct AudioJob {
    pub(crate) id: u64,
    pub(crate) title: String,
    /// The worker holds the other reference: when it is gone, the export is over (however
    /// it ended).
    pub(crate) progress: Arc<AudioProgress>,
}

/// File name extensions offered by the file dialog.
const SCORE_EXTENSIONS: &[&str] = &["gp", "gpx", "gp5", "gp4", "gp3"];
const MIDI_EXTENSIONS: &[&str] = &["mid", "midi"];
const TUXGUITAR_EXTENSIONS: &[&str] = &["tg"];

impl Tasks {
    /// The audio exports that are running, the oldest first.
    pub(crate) fn audio_exports(&self) -> &[AudioJob] {
        &self.audio_exports
    }

    /// Asks the audio export `id` to stop.
    pub(crate) fn cancel_audio_export(&self, id: u64) {
        if let Some(job) = self.audio_exports.iter().find(|job| job.id == id) {
            job.progress.cancel();
        }
    }

    /// Runs an audio export in the background and lists it as `title` while it lasts.
    #[cfg(not(target_arch = "wasm32"))]
    fn spawn_audio_export(
        &mut self,
        title: String,
        ctx: &egui::Context,
        job: impl FnOnce(&AudioProgress) -> Event + Send + 'static,
    ) -> Result<(), String> {
        let progress = Arc::new(AudioProgress::default());
        let shared = Arc::clone(&progress);
        self.spawn("audio export", ctx, move || job(&shared))?;
        self.next_audio_export = self.next_audio_export.wrapping_add(1);
        self.audio_exports.push(AudioJob {
            id: self.next_audio_export,
            title,
            progress,
        });
        Ok(())
    }

    /// Whether a job is still running.
    pub(crate) fn busy(&self) -> bool {
        self.running > 0
    }

    /// Whether a file or folder dialog is open (the app's interface waits for it then).
    pub(crate) fn dialog_open(&self) -> bool {
        self.dialog_open
    }

    /// Shows the dialog asked for, if one waits; call at the end of every frame on the main
    /// thread. `window` (the app's) is its parent: the desktop keeps it in front, and on
    /// macOS Save is a sheet of the window and Open a free-standing panel, never a modal
    /// loop inside the event handler (which aborted the app there). Without a window
    /// (tests), dialogs float on their own.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn show_dialogs<W>(&mut self, window: Option<&W>)
    where
        W: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle,
    {
        if let Some(dialogs) = &mut self.dialogs.0 {
            dialogs.show_pending(window);
        }
    }

    /// Asks for `dialog`, starting in the folder the last one ended in; `then` turns the
    /// chosen paths into the event the app handles. Not over a dialog already open.
    #[cfg(not(target_arch = "wasm32"))]
    fn ask(
        &mut self,
        ctx: &egui::Context,
        mut dialog: craft_dialogs::FileDialog,
        then: impl FnOnce(Vec<PathBuf>) -> Event + 'static,
    ) -> Result<(), String> {
        if !self.begin_dialog() {
            return Ok(());
        }
        if let Some(dir) = self.last_dir() {
            dialog = dialog.directory(dir);
        }
        let dialogs = self.dialogs.0.get_or_insert_with(|| {
            let ctx = ctx.clone();
            craft_dialogs::Dialogs::new(craft_dialogs::Wake::new(move || ctx.request_repaint()))
        });
        dialogs.ask(dialog, Box::new(then));
        ctx.request_repaint();
        Ok(())
    }

    /// The events of the dialogs answered since the last call. A dialog that could not be
    /// shown is a failure, never a Cancel.
    #[cfg(not(target_arch = "wasm32"))]
    fn dialog_answers(&mut self) -> Vec<Event> {
        use craft_dialogs::Answer;
        let Some(dialogs) = &mut self.dialogs.0 else {
            return Vec::new();
        };
        let answers = dialogs.take_answers();
        let mut events = Vec::with_capacity(answers.len());
        for (then, answer) in answers {
            self.dialog_open = false;
            let paths = match answer {
                Answer::Paths(paths) => paths,
                Answer::Saved { path, .. } => vec![path],
                Answer::Cancelled | Answer::Message(_) => Vec::new(),
                Answer::Unavailable(why) => {
                    events.push(Event::Failed(format!(
                        "the file dialog could not be shown: {why}"
                    )));
                    continue;
                }
            };
            if let Some(path) = paths.first() {
                remember_path(&self.last_dir, path);
            }
            events.push(then(paths));
        }
        events
    }

    /// Marks a dialog as open or closed without showing one (tests of the locked app).
    #[cfg(test)]
    pub(crate) fn pretend_dialog_open(&mut self, open: bool) {
        self.dialog_open = open;
    }

    /// The folder the last file or folder dialog ended in, if it is still there.
    pub(crate) fn last_dir(&self) -> Option<PathBuf> {
        #[cfg(target_arch = "wasm32")]
        {
            // A browser has no dialogs of its own and no file system to ask.
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let dir = self
                .last_dir
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone();
            dir.filter(|dir| dir.is_dir())
        }
    }

    /// Starts from `dir` at the next dialog (the settings' remembered place at start).
    pub(crate) fn set_last_dir(&self, dir: Option<PathBuf>) {
        *self.last_dir.lock().unwrap_or_else(PoisonError::into_inner) = dir;
    }

    /// Marks a dialog as open unless one already is. False while one is.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    fn begin_dialog(&mut self) -> bool {
        if self.dialog_open {
            return false;
        }
        self.dialog_open = true;
        true
    }

    /// Reads and imports `path` in the background.
    /// With `recovery`, the document's edits are journaled in that directory.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn open(
        &mut self,
        path: PathBuf,
        recovery: Option<PathBuf>,
        options: RecoveryOptions,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let progress = OpenProgress::default();
        self.open = Some(progress.clone());
        self.open_path = Some(path.clone());
        self.open_cancelled = false;
        let spawned = self.spawn("open", ctx, move || {
            let shared = progress.clone();
            // A panic still reports as this open's failure, so the open is known to be over
            // (and the next waiting one can start).
            // Before the read: a change while reading counts as a change too.
            let disk = DiskStamp::at(&path);
            let result = catch_unwind(AssertUnwindSafe(|| {
                gscore_session::open_with_progress(
                    &path,
                    |done, total| shared.set(done, total),
                    || shared.cancelled(),
                )
                .map(|(imported, bytes)| {
                    Box::new(Opened {
                        song: imported.song,
                        format: imported.format,
                        journal: recovery
                            .map(|root| {
                                Journal::start_with_options(&root, Some(&path), &bytes, options)
                            })
                            .transpose(),
                        disk,
                    })
                })
                .map_err(|e| e.to_string())
            }))
            .unwrap_or_else(|_| {
                Err("the open failed unexpectedly; a crash report was written".to_owned())
            });
            Event::Opened { path, result }
        });
        if spawned.is_err() {
            self.open = None;
            self.open_path = None;
        }
        spawned
    }

    /// Reads two songs in the background, diffs their music and sound, and reports back
    /// with [`Event::Diffed`].
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn diff(
        &mut self,
        old: PathBuf,
        new: PathBuf,
        labels: Option<(String, String)>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("diff", ctx, move || {
            let result = catch_unwind(AssertUnwindSafe(|| -> Result<Box<Diffed>, String> {
                let old_opened = gscore_session::open(&old)
                    .map_err(|error| format!("cannot read {}: {error}", old.display()))?;
                let new_opened = gscore_session::open(&new)
                    .map_err(|error| format!("cannot read {}: {error}", new.display()))?;
                let labels = labels.unwrap_or_else(|| (file_label(&old), file_label(&new)));
                Ok(Diffed::of(
                    old_opened.song,
                    new_opened.song,
                    new_opened.format,
                    new,
                    labels,
                ))
            }))
            .unwrap_or_else(|_| {
                Err("the diff failed unexpectedly; a crash report was written".to_owned())
            });
            Event::Diffed { result }
        })
    }

    /// Reads the song at `old` in the background and diffs `new` (a tab's song as it is)
    /// against it, reporting back with [`Event::Diffed`].
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn compare_with(
        &mut self,
        old: PathBuf,
        new: (Song, PathBuf, FileFormat),
        labels: (String, String),
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let (new_song, new_path, new_format) = new;
        self.spawn("diff", ctx, move || {
            let result = catch_unwind(AssertUnwindSafe(|| -> Result<Box<Diffed>, String> {
                let old_opened = gscore_session::open(&old)
                    .map_err(|error| format!("cannot read {}: {error}", old.display()))?;
                Ok(Diffed::of(
                    old_opened.song,
                    new_song,
                    new_format,
                    new_path,
                    labels,
                ))
            }))
            .unwrap_or_else(|_| {
                Err("the diff failed unexpectedly; a crash report was written".to_owned())
            });
            Event::Diffed { result }
        })
    }

    /// Reads three songs in the background, merges them, and reports back with
    /// [`Event::Merged`].
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn merge(
        &mut self,
        base: PathBuf,
        mine: PathBuf,
        theirs: PathBuf,
        output: PathBuf,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("merge", ctx, move || {
            let result = catch_unwind(AssertUnwindSafe(|| -> Result<Box<MergedLoad>, String> {
                let base_song = gscore_session::open(&base)
                    .map_err(|error| format!("cannot read {}: {error}", base.display()))?
                    .song;
                let mine_song = gscore_session::open(&mine)
                    .map_err(|error| format!("cannot read {}: {error}", mine.display()))?
                    .song;
                let theirs_song = gscore_session::open(&theirs)
                    .map_err(|error| format!("cannot read {}: {error}", theirs.display()))?
                    .song;
                let labels = (file_label(&mine), file_label(&theirs));
                Ok(merged_load(
                    Some(base_song),
                    mine_song,
                    theirs_song,
                    (output, true),
                    labels,
                ))
            }))
            .unwrap_or_else(|_| {
                Err("the merge failed unexpectedly; a crash report was written".to_owned())
            });
            Event::Merged { result }
        })
    }

    /// Merges a diff's two songs in the background: against the original version read
    /// from `original`, or, without one, every difference a choice. Reports back with
    /// [`Event::Merged`].
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn merge_sides(
        &mut self,
        original: Option<PathBuf>,
        sides: MergeSides,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("merge", ctx, move || {
            let result = catch_unwind(AssertUnwindSafe(|| -> Result<Box<MergedLoad>, String> {
                let base = match original {
                    Some(path) => Some(
                        gscore_session::open(&path)
                            .map_err(|error| format!("cannot read {}: {error}", path.display()))?
                            .song,
                    ),
                    None => None,
                };
                let MergeSides {
                    mine,
                    theirs,
                    output,
                    labels,
                } = sides;
                Ok(merged_load(base, mine, theirs, (output, false), labels))
            }))
            .unwrap_or_else(|_| {
                Err("the merge failed unexpectedly; a crash report was written".to_owned())
            });
            Event::Merged { result }
        })
    }

    /// Imports a file the browser already read. A wasm instance cannot block on a thread,
    /// so the import runs here; it is the one step that briefly holds the UI.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn open(
        &mut self,
        path: PathBuf,
        _recovery: Option<PathBuf>,
        _options: RecoveryOptions,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        // A picked file's bytes, or the copy the browser kept of a recent song.
        let bytes = self.picked_bytes.remove(&path).or_else(|| {
            path.file_name()
                .and_then(|name| crate::song_store::load(&name.to_string_lossy()))
        });
        let Some(bytes) = bytes else {
            return Err(format!(
                "cannot read {}: in the browser, choose the file again",
                path.display()
            ));
        };
        self.open_bytes(path, bytes, ctx)
    }

    /// Opens a song that was already imported (a share link), as a new unsaved tab. A
    /// Guitar Pro copy goes into the browser's song store so reopening it from the recent
    /// list works like a picked file.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn open_imported(
        &mut self,
        path: PathBuf,
        imported: gscore_io::Imported,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        if let Ok(bytes) = gscore_io::export_to_bytes(&imported.song, FileFormat::Gp) {
            keep_song(&path, &bytes);
        }
        self.deliver(
            Event::Opened {
                path,
                result: Ok(Box::new(Opened {
                    song: imported.song,
                    format: imported.format,
                    journal: Ok(None),
                    disk: None,
                })),
            },
            ctx,
        );
        Ok(())
    }

    /// Imports bytes read by a browser drop or picker.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn open_bytes(
        &mut self,
        path: PathBuf,
        bytes: Vec<u8>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let source = path.clone();
        keep_song(&path, &bytes);
        let result = catch_unwind(AssertUnwindSafe(|| {
            gscore_session::open_bytes(&source, bytes).map(|(imported, _)| {
                Box::new(Opened {
                    song: imported.song,
                    format: imported.format,
                    journal: Ok(None),
                    disk: None,
                })
            })
        }))
        .map(|result| result.map_err(|error| error.to_string()))
        .unwrap_or_else(|_| {
            Err("the open failed unexpectedly; a crash report was written".to_owned())
        });
        self.deliver(Event::Opened { path, result }, ctx);
        Ok(())
    }

    /// Reads and imports `path` and lays out the first page of its first track, for the
    /// empty workspace's preview. The empty workspace asks once per chosen song; a result
    /// for a row that is no longer chosen is dropped there.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn preview(
        &mut self,
        path: PathBuf,
        music: gscore_layout::MusicFontChoice,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("preview", ctx, move || {
            let result = first_page(
                || gscore_session::open(&path).map_err(|error| error.to_string()),
                music,
            );
            Event::Previewed { path, result }
        })
    }

    /// The browser build: the preview is made from the copy of the song the browser kept
    /// (the one a click on the row opens). A wasm instance cannot block on a thread, so the
    /// layout runs here, as an open's import does.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn preview(
        &mut self,
        path: PathBuf,
        music: gscore_layout::MusicFontChoice,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let bytes = self.picked_bytes.get(&path).cloned().or_else(|| {
            path.file_name()
                .and_then(|name| crate::song_store::load(&name.to_string_lossy()))
        });
        let Some(bytes) = bytes else {
            return Err(format!(
                "the browser kept no copy of {}: open the file again to see it",
                path.display()
            ));
        };
        let result = first_page(
            || {
                gscore_session::open_bytes(&path, bytes)
                    .map(|(imported, _)| imported)
                    .map_err(|error| error.to_string())
            },
            music,
        );
        self.deliver(Event::Previewed { path, result }, ctx);
        Ok(())
    }

    /// Remembers a picked file's bytes until the open starts (a browser picker always
    /// hands them over; native pickers give only a path) and returns its path.
    pub(crate) fn remember_picked(&mut self, picked: &Picked) -> PathBuf {
        #[cfg(target_arch = "wasm32")]
        {
            self.picked_bytes
                .insert(picked.path.clone(), picked.bytes.clone());
        }
        picked.path.clone()
    }

    /// Reads a dropped browser file and opens it.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn open_dropped(
        &mut self,
        file: egui::DroppedFileHandle,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let path = file.path().to_path_buf();
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let event = match file.bytes_async().await {
                Ok(bytes) => match catch_unwind(AssertUnwindSafe(|| {
                    keep_song(&path, &bytes);
                    gscore_session::open_bytes(&path, bytes).map(|(imported, _)| {
                        Box::new(Opened {
                            song: imported.song,
                            format: imported.format,
                            journal: Ok(None),
                            disk: None,
                        })
                    })
                })) {
                    Ok(Ok(opened)) => Event::Opened {
                        path,
                        result: Ok(opened),
                    },
                    Ok(Err(error)) => Event::Opened {
                        path,
                        result: Err(error.to_string()),
                    },
                    Err(_) => Event::Failed(
                        "the open failed unexpectedly; a crash report was written".to_owned(),
                    ),
                },
                Err(error) => Event::Opened {
                    path,
                    result: Err(error),
                },
            };
            let _ = sender.send(event);
            ctx.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }

    /// Hands an event to the UI as if a background job had finished.
    #[cfg(target_arch = "wasm32")]
    fn deliver(&mut self, event: Event, ctx: &egui::Context) {
        let _ = self.sender.send(event);
        self.running = self.running.saturating_add(1);
        ctx.request_repaint();
    }

    /// The open that is running, for its progress bar.
    pub(crate) fn open_progress(&self) -> Option<&OpenProgress> {
        self.open.as_ref()
    }

    /// The path of the file being opened, if one is.
    pub(crate) fn opening_path(&self) -> Option<&std::path::Path> {
        self.open_path.as_deref()
    }

    /// Cancels the running open: its result will be dropped when it finishes.
    pub(crate) fn cancel_open(&mut self) {
        if let Some(progress) = &self.open {
            progress.cancel();
            self.open_cancelled = true;
        }
    }

    /// Looks for documents a crash left behind in `recovery`.
    pub(crate) fn find_recoverable(
        &mut self,
        recovery: PathBuf,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("recovery search", ctx, move || {
            Event::FoundRecoverable(gscore_session::find_sessions(&recovery))
        })
    }

    /// Recovers `session` into a new journal in `recovery`, then removes the old folder.
    pub(crate) fn recover(
        &mut self,
        session: FoundSession,
        recovery: PathBuf,
        options: RecoveryOptions,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("recovery", ctx, move || {
            let result = gscore_session::recover(&session).map(|mut recovered| {
                // The replayed edits start the new journal, so a second crash loses
                // nothing either; only then does the old folder go.
                let journal = Journal::start_with_options(
                    &recovery,
                    recovered.source.as_deref(),
                    &recovered.base,
                    options,
                )
                .map(|mut journal| {
                    let applied = recovered.editor.take_applied();
                    journal.record(&applied, recovered.editor.song());
                    (journal, applied.len())
                })
                .and_then(|(journal, count)| {
                    // Wait (on this background thread) until the new journal has every
                    // edit on disk before the old copy goes.
                    let started = crate::Instant::now();
                    while journal.written() < count && journal.error().is_none() {
                        if started.elapsed() > std::time::Duration::from_secs(10) {
                            return Err("the new recovery journal is not written".to_owned());
                        }
                        std::thread::sleep(std::time::Duration::from_millis(5));
                    }
                    journal.error().map_or(Ok(journal), Err)
                });
                if journal.is_ok() {
                    let _ = gscore_session::discard(&session);
                }
                Box::new(RecoveredDocument { recovered, journal })
            });
            Event::Recovered {
                session: Box::new(session),
                result,
            }
        })
    }

    /// Shows the file dialog in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_file(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(ctx, "Open Guitar Pro files", "Guitar Pro", SCORE_EXTENSIONS)
    }

    /// Shows the Compare with dialog's picker for the old or new song.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_compare_file(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose the song to compare the open song with")
            .filter("Guitar Pro", SCORE_EXTENSIONS);
        self.ask(ctx, dialog, |paths| {
            Event::PickedCompareFile(paths.into_iter().next().map(Picked::from_path))
        })
    }

    /// Asks for the original version of a merge's two songs (the one both started from).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_merge_original(
        &mut self,
        sides: MergeSides,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose the original version both songs started from")
            .filter("Guitar Pro", SCORE_EXTENSIONS);
        self.ask(ctx, dialog, move |paths| Event::PickedMergeOriginal {
            picked: paths.into_iter().next().map(Picked::from_path),
            sides: Box::new(sides),
        })
    }

    /// Opens only MIDI files (File › Import › MIDI).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_midi(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(
            ctx,
            "Import a MIDI file",
            "Standard MIDI File",
            MIDI_EXTENSIONS,
        )
    }

    /// Opens only TuxGuitar files (File › Import › TuxGuitar).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_tuxguitar(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(
            ctx,
            "Import a TuxGuitar file",
            "TuxGuitar",
            TUXGUITAR_EXTENSIONS,
        )
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn pick_files(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        filter: &str,
        extensions: &'static [&'static str],
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open_many()
            .title(title)
            .filter(filter, extensions);
        self.ask(ctx, dialog, |paths| Event::Picked {
            files: paths.into_iter().map(Picked::from_path).collect(),
            problem: None,
        })
    }

    /// Shows the dialog choosing a SoundFont for the synthesizer in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_soundfont(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose a SoundFont for the built-in synthesizer")
            .filter("SoundFont 2", &["sf2"]);
        self.ask(ctx, dialog, |paths| {
            Event::PickedSoundFont(paths.into_iter().next().map(Picked::from_path))
        })
    }

    /// Shows the dialog for an impulse response (a WAV file) for place `place` of `kind`'s
    /// chain, in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_impulse(
        &mut self,
        track: usize,
        kind: gscore_play::StringKind,
        place: usize,
        part: Option<usize>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose an impulse response (WAV)")
            .filter("WAV audio", &["wav"]);
        self.ask(ctx, dialog, move |paths| Event::PickedImpulse {
            track,
            kind,
            place,
            part,
            path: paths.into_iter().next(),
        })
    }

    /// Shows the save dialog for a tone file, suggesting `name`, and writes `bytes` there.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn export_tone(
        &mut self,
        name: String,
        bytes: Vec<u8>,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let extension = crate::tone_file::EXTENSION;
        let dialog = craft_dialogs::FileDialog::save()
            .title("Export the tone")
            .filter("GuitarScore tone (JSON)", &[extension])
            .file_name(format!("{name}.{extension}"));
        self.ask(ctx, dialog, move |paths| {
            let Some(path) = paths.into_iter().next() else {
                return Event::ExportedTone(None);
            };
            let path = if path
                .extension()
                .is_some_and(|given| given.eq_ignore_ascii_case(extension))
            {
                path
            } else {
                path.with_extension(extension)
            };
            Event::ExportedTone(Some(
                std::fs::write(&path, bytes)
                    .map(|()| path.clone())
                    .map_err(|error| format!("cannot write {}: {error}", path.display())),
            ))
        })
    }

    /// Shows the open dialog for a tone file and reads it.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn import_tone(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Import a tone")
            .filter("GuitarScore tone (JSON)", &[crate::tone_file::EXTENSION]);
        self.ask(ctx, dialog, |paths| {
            let Some(path) = paths.into_iter().next() else {
                return Event::PickedTone(None);
            };
            let read = std::fs::metadata(&path)
                .map_err(|error| error.to_string())
                .and_then(|metadata| {
                    if metadata.len() > crate::tone_file::MAX_BYTES {
                        Err("the file is too large for a tone".to_owned())
                    } else {
                        std::fs::read(&path).map_err(|error| error.to_string())
                    }
                })
                .map_err(|error| format!("cannot read {}: {error}", path.display()));
            Event::PickedTone(Some(read))
        })
    }

    /// Tone files cannot be exported in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn export_tone(
        &mut self,
        _name: String,
        _bytes: Vec<u8>,
        _ctx: &egui::Context,
    ) -> Result<(), String> {
        Err("exporting a tone is not available in the browser build yet".to_owned())
    }

    /// Tone files cannot be imported in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn import_tone(&mut self, _ctx: &egui::Context) -> Result<(), String> {
        Err("importing a tone is not available in the browser build yet".to_owned())
    }

    /// Shows the impulse response dialog for the mixer's reverb bus.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_bus_impulse(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose a room's impulse response (WAV)")
            .filter("WAV audio", &["wav"]);
        self.ask(ctx, dialog, |paths| {
            Event::PickedBusImpulse(paths.into_iter().next())
        })
    }

    /// The reverb bus's impulse response cannot be chosen in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_bus_impulse(&mut self, _ctx: &egui::Context) -> Result<(), String> {
        Err("loading impulse responses is not available in the browser build yet".to_owned())
    }

    /// Shows the impulse response dialog for place `place` of the master's chain.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_master_impulse(
        &mut self,
        place: usize,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::open()
            .title("Choose an impulse response (WAV)")
            .filter("WAV audio", &["wav"]);
        self.ask(ctx, dialog, move |paths| Event::PickedMasterImpulse {
            place,
            path: paths.into_iter().next(),
        })
    }

    /// The master's impulse response cannot be chosen in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_master_impulse(
        &mut self,
        _place: usize,
        _ctx: &egui::Context,
    ) -> Result<(), String> {
        Err("loading impulse responses is not available in the browser build yet".to_owned())
    }

    /// Choosing an impulse response is not available in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_impulse(
        &mut self,
        _track: usize,
        _kind: gscore_play::StringKind,
        _place: usize,
        _part: Option<usize>,
        _ctx: &egui::Context,
    ) -> Result<(), String> {
        Err("loading impulse responses is not available in the browser build yet".to_owned())
    }

    /// Shows the save dialog in the background, suggesting `name`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_save_file(
        &mut self,
        name: String,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::save()
            .title("Save as Guitar Pro 7 (.gp)")
            .filter("Guitar Pro 7", &["gp"])
            .file_name(name);
        self.ask(ctx, dialog, |paths| {
            Event::PickedSave(paths.into_iter().next().map(Picked::from_path))
        })
    }

    /// Shows the export dialog in the background, suggesting `name` and offering
    /// `format`'s file type.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_export_file(
        &mut self,
        format: crate::export::ExportFormat,
        name: String,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::save()
            .title(format!("Export as {}", format.label()))
            .filter(format.label(), &[format.extension()])
            .file_name(name);
        self.ask(ctx, dialog, move |paths| Event::PickedExport {
            format,
            picked: paths.into_iter().next().map(Picked::from_path),
        })
    }

    /// The browser's open dialog. The bytes arrive with the picker's answer, so the open
    /// does not have to read anything later.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_file(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(ctx, "Open Guitar Pro files", "Guitar Pro", SCORE_EXTENSIONS)
    }

    /// Opens only MIDI files (File › Import › MIDI).
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_midi(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(
            ctx,
            "Import a MIDI file",
            "Standard MIDI File",
            MIDI_EXTENSIONS,
        )
    }

    /// Opens only TuxGuitar files (File › Import › TuxGuitar).
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_tuxguitar(&mut self, ctx: &egui::Context) -> Result<(), String> {
        self.pick_files(
            ctx,
            "Import a TuxGuitar file",
            "TuxGuitar",
            TUXGUITAR_EXTENSIONS,
        )
    }

    #[cfg(target_arch = "wasm32")]
    fn pick_files(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        filter: &str,
        extensions: &'static [&'static str],
    ) -> Result<(), String> {
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        let title = title.to_owned();
        let filter = filter.to_owned();
        wasm_bindgen_futures::spawn_local(async move {
            let handles = rfd::AsyncFileDialog::new()
                .set_title(title)
                .add_filter(filter, extensions)
                .pick_files()
                .await
                .unwrap_or_default();
            let mut files = Vec::new();
            let mut problems = Vec::new();
            for handle in handles {
                let name = handle.file_name();
                match read_web_file(&handle).await {
                    Ok(bytes) => files.push(Picked {
                        path: PathBuf::from(name),
                        bytes,
                    }),
                    Err(error) => problems.push(format!("cannot read {name}: {error}")),
                }
            }
            let problem = (!problems.is_empty()).then(|| problems.join("; "));
            let _ = sender.send(Event::Picked { files, problem });
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }

    /// The browser's SoundFont dialog (the site ships its own, so it is not offered).
    #[cfg(target_arch = "wasm32")]
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(crate) fn pick_soundfont(&mut self, _ctx: &egui::Context) -> Result<(), String> {
        Err("choosing a SoundFont is not available in the browser build yet".to_owned())
    }

    /// Asks where to save the song. In a browser with the File System Access API this is a
    /// real save dialog, shown while the person's gesture is active, whose file is kept for
    /// the save that follows (and for later saves); elsewhere, or when the browser refuses
    /// the dialog, the save downloads the file under the suggested name.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_save_file(
        &mut self,
        name: String,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let Some(promise) = crate::browser_save::ask(&name, "gp", "GuitarScore file") else {
            self.deliver(
                Event::PickedSave(Some(Picked {
                    path: PathBuf::from(name),
                    bytes: Vec::new(),
                })),
                ctx,
            );
            return Ok(());
        };
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let picked = match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(handle) => {
                    let file =
                        crate::browser_save::file_name(&handle).unwrap_or_else(|| name.clone());
                    let path = PathBuf::from(file);
                    crate::browser_save::keep(&path, &handle);
                    Some(Picked {
                        path,
                        bytes: Vec::new(),
                    })
                }
                Err(error) if crate::browser_save::cancelled(&error) => None,
                // Refused (not cancelled): save by downloading, as in other browsers.
                Err(_) => Some(Picked {
                    path: PathBuf::from(name.clone()),
                    bytes: Vec::new(),
                }),
            };
            let _ = sender.send(Event::PickedSave(picked));
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }

    /// Asks where to put an export, as Save does: in a browser with the File System Access
    /// API a save dialog, shown while the gesture is active, whose file the export writes
    /// once its bytes are ready; elsewhere, or when the browser refuses the dialog, the
    /// export downloads under the suggested name. A cancelled dialog exports nothing.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_export_file(
        &mut self,
        format: crate::export::ExportFormat,
        name: String,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        let download = |name: &str| {
            Some(Picked {
                path: PathBuf::from(name),
                bytes: Vec::new(),
            })
        };
        let Some(promise) = crate::browser_save::ask(&name, format.extension(), format.label())
        else {
            self.deliver(
                Event::PickedExport {
                    format,
                    picked: download(&name),
                },
                ctx,
            );
            return Ok(());
        };
        let sender = self.sender.clone();
        let repaint = ctx.clone();
        wasm_bindgen_futures::spawn_local(async move {
            let picked = match wasm_bindgen_futures::JsFuture::from(promise).await {
                Ok(handle) => {
                    let file =
                        crate::browser_save::file_name(&handle).unwrap_or_else(|| name.clone());
                    // Kept under the name the export will write (the app adds a missing
                    // extension), so the export finds the file.
                    let path = crate::export::with_extension(PathBuf::from(file), format);
                    crate::browser_save::keep(&path, &handle);
                    Some(Picked {
                        path,
                        bytes: Vec::new(),
                    })
                }
                Err(error) if crate::browser_save::cancelled(&error) => None,
                // Refused (not cancelled): export by downloading, as in other browsers.
                Err(_) => download(&name),
            };
            let _ = sender.send(Event::PickedExport { format, picked });
            repaint.request_repaint();
        });
        self.running = self.running.saturating_add(1);
        Ok(())
    }

    /// Lays out `tracks` of `song` together (one track, or several stacked in every
    /// system) on pages with `options` and writes them to `path` as PDF, in the background
    /// (see [`write_export`]).
    pub(crate) fn export_pdf(
        &mut self,
        song: Song,
        score: PrintedScore,
        path: PathBuf,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("PDF export", ctx, move || {
            Event::Exported(export_pdf(&song, &score, &path))
        })
    }

    /// Asks `system` for its printers in the background, for the print window `dialog`.
    pub(crate) fn find_printers(
        &mut self,
        system: Arc<dyn crate::print::PrintSystem>,
        dialog: u64,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("search for printers", ctx, move || Event::Printers {
            dialog,
            printers: system.printers(),
        })
    }

    /// Lays out `score` in the background, for the preview of the print window `dialog`.
    pub(crate) fn lay_out_print(
        &mut self,
        song: Song,
        score: PrintedScore,
        dialog: u64,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("print preview", ctx, move || Event::PrintPages {
            dialog,
            pages: printed_layout(&song, &score).map(Arc::new),
        })
    }

    /// Prints `pages` of `score` through `system`, in the background.
    pub(crate) fn print(
        &mut self,
        system: Arc<dyn crate::print::PrintSystem>,
        song: Song,
        score: PrintedScore,
        pages: PrintedPages,
        job: crate::print::PrintJob,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("print job", ctx, move || {
            Event::Printed(
                printed_pdf(&song, &score, &pages)
                    .and_then(|(pdf, count)| system.print(&pdf, &job, count)),
            )
        })
    }

    /// Converts `song` to a Guitar Pro file of `format` at `path`, in the background.
    pub(crate) fn export_score(
        &mut self,
        song: Song,
        format: FileFormat,
        path: PathBuf,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("score export", ctx, move || {
            Event::Exported(export_score(&song, format, &path))
        })
    }

    /// Writes every track of `song` as a Standard MIDI File at `path`, in the background.
    pub(crate) fn export_midi(
        &mut self,
        song: Song,
        path: PathBuf,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("MIDI export", ctx, move || {
            Event::Exported(export_midi(&song, &path))
        })
    }

    /// Writes the string tracks of `song` as ASCII tablature at `path`, in the background.
    pub(crate) fn export_ascii(
        &mut self,
        song: Song,
        path: PathBuf,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("ASCII export", ctx, move || {
            Event::Exported(export_ascii(&song, &path))
        })
    }

    /// Asks for a folder to write the stems of `song` (one WAV per track and per bus) into,
    /// in the background.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_stems_folder(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::folder().title("Export stems into");
        self.ask(ctx, dialog, |paths| {
            Event::PickedStemsFolder(paths.into_iter().next())
        })
    }

    /// The stems folder cannot be chosen in the browser build yet.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn pick_stems_folder(&mut self, _ctx: &egui::Context) -> Result<(), String> {
        Err("exporting audio is not available in the browser build yet".to_owned())
    }

    /// Asks for a folder to look for plugins in (Settings › Audio I/O).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn pick_plugin_folder(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let dialog = craft_dialogs::FileDialog::folder().title("Add a plugin folder");
        self.ask(ctx, dialog, |paths| {
            Event::PickedPluginFolder(paths.into_iter().next())
        })
    }

    /// Writes one WAV per track and one per mixer bus of `song` into `folder`, named
    /// `<base> - <track>.wav` and `<base> - <bus>.wav`, as `audio` says, in the background.
    pub(crate) fn export_stems(
        &mut self,
        song: Song,
        base: String,
        folder: PathBuf,
        audio: AudioExport,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (song, base, folder, audio, ctx);
            Err("exporting audio is not available in the browser build yet".to_owned())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let title = format!("Exporting the stems of {base}");
            self.spawn_audio_export(title, ctx, move |progress| {
                export_stems(&song, &base, &folder, &audio, progress)
            })
        }
    }

    /// Renders every track of `song` to an audio file in `format` at `path` as `audio`
    /// says, in the background.
    pub(crate) fn export_audio(
        &mut self,
        song: Song,
        path: PathBuf,
        format: gscore_audio::AudioFileFormat,
        audio: AudioExport,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        #[cfg(target_arch = "wasm32")]
        {
            let _ = (song, path, format, audio, ctx);
            Err("exporting audio is not available in the browser build yet".to_owned())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let title = format!("Exporting {}", exported_name(&path, format));
            self.spawn_audio_export(title, ctx, move |progress| {
                match export_audio(&song, &path, format, &audio, progress) {
                    Err(_) if progress.cancelled() => Event::ExportCancelled(
                        "The audio export was cancelled; no file was written.".to_owned(),
                    ),
                    Ok(message) => Event::AudioExported(message),
                    Err(error) => Event::Exported(Err(error)),
                }
            })
        }
    }

    /// Builds a share link's payload for `song` in the background, for the Share Link
    /// window's build `generation`.
    pub(crate) fn share(
        &mut self,
        song: Song,
        generation: u64,
        ctx: &egui::Context,
    ) -> Result<(), String> {
        self.spawn("share link", ctx, move || Event::Shared {
            generation,
            result: gscore_io::share_bytes(&song).map_err(|error| error.to_string()),
        })
    }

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
        self.spawn("save", ctx, move || {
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

    /// The events of jobs that finished since the last call. A cancelled open's result is
    /// dropped here.
    pub(crate) fn poll(&mut self) -> Vec<Event> {
        #[cfg(not(target_arch = "wasm32"))]
        let mut events = self.dialog_answers();
        #[cfg(target_arch = "wasm32")]
        let mut events = Vec::new();
        // Empty or disconnected both mean: nothing more for now.
        while let Ok(event) = self.receiver.try_recv() {
            self.running = self.running.saturating_sub(1);
            if event.answers_dialog() {
                self.dialog_open = false;
            }
            events.push(event);
        }
        self.audio_exports
            .retain(|job| Arc::strong_count(&job.progress) > 1);
        let opened = events
            .iter()
            .any(|event| matches!(event, Event::Opened { .. }));
        if opened {
            self.open = None;
            self.open_path = None;
            if self.open_cancelled {
                self.open_cancelled = false;
                events.retain(|event| !matches!(event, Event::Opened { .. }));
            }
        }
        events
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn spawn(
        &mut self,
        name: &str,
        ctx: &egui::Context,
        job: impl FnOnce() -> Event + Send + 'static,
    ) -> Result<(), String> {
        let sender = self.sender.clone();
        let ctx = ctx.clone();
        let failed = format!("the {name} failed unexpectedly; a crash report was written");
        std::thread::Builder::new()
            .name(format!("gscore-{name}"))
            .spawn(move || {
                // A panic must still report back, or the UI would wait forever.
                let event = catch_unwind(AssertUnwindSafe(job)).unwrap_or(Event::Failed(failed));
                // The UI may be gone already when the app closes; nothing to do then.
                let _ = sender.send(event);
                ctx.request_repaint();
            })
            .map_err(|e| format!("cannot start the {name}: {e}"))?;
        self.running = self.running.saturating_add(1);
        Ok(())
    }

    /// A wasm instance has no threads: the job runs here and reports through the same
    /// channel on the next poll. The browser build uses it for exports (PDF, MIDI, Guitar
    /// Pro), which hold the page while they run.
    #[cfg(target_arch = "wasm32")]
    fn spawn(
        &mut self,
        name: &str,
        ctx: &egui::Context,
        job: impl FnOnce() -> Event + 'static,
    ) -> Result<(), String> {
        let failed = format!("the {name} failed unexpectedly; a crash report was written");
        let event = catch_unwind(AssertUnwindSafe(job)).unwrap_or(Event::Failed(failed));
        self.deliver(event, ctx);
        Ok(())
    }
}

/// The first page of the first track of the song `import` reads, for the empty
/// workspace's preview. A panic reports as the preview's failure, so the row stops waiting.
fn first_page(
    import: impl FnOnce() -> Result<gscore_io::Imported, String>,
    music: gscore_layout::MusicFontChoice,
) -> Result<Arc<gscore_layout::Layout>, String> {
    catch_unwind(AssertUnwindSafe(
        || -> Result<Arc<gscore_layout::Layout>, String> {
            let song = import()?.song;
            let fonts =
                gscore_layout::Fonts::with_music(music).map_err(|error| error.to_string())?;
            let options = gscore_layout::LayoutOptions::default()
                .with_page_setup(&song.page_setup())
                .on_pages();
            let layout = gscore_layout::LayoutCache::default()
                .layout(&song, gscore_model::TrackIndex::new(0), &options, &fonts)
                .map_err(|error| error.to_string())?;
            Ok(Arc::new(layout))
        },
    ))
    .unwrap_or_else(|_| Err("the preview failed unexpectedly".to_owned()))
}

/// Keeps a browser copy of the song opened from `path` (its file name), for the recent
/// songs (`song_store`).
#[cfg(target_arch = "wasm32")]
fn keep_song(path: &std::path::Path, bytes: &[u8]) {
    if let Some(name) = path.file_name() {
        crate::song_store::keep(&name.to_string_lossy(), bytes);
    }
}

/// Hands `bytes` to the browser as a download named `name`. (rfd's web save shows its own
/// "click here to download" overlay and reports success even when it is cancelled, so the
/// app would mark an undownloaded song as saved.)
#[cfg(target_arch = "wasm32")]
pub(crate) fn download(name: &str, bytes: &[u8]) -> Result<(), String> {
    use wasm_bindgen::JsCast;
    let fail = |what: &str| format!("the browser {what}");
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type("application/octet-stream");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|_| fail("could not prepare the file"))?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)
        .map_err(|_| fail("could not prepare the file"))?;
    let window = web_sys::window().ok_or_else(|| fail("window is missing"))?;
    let anchor = window
        .document()
        .and_then(|document| document.create_element("a").ok())
        .and_then(|element| element.dyn_into::<web_sys::HtmlAnchorElement>().ok())
        .ok_or_else(|| fail("could not start the download"))?;
    anchor.set_href(&url);
    anchor.set_download(name);
    anchor.click();
    // The download has started from the URL; free it a moment later (revoking at once can
    // cancel it in some browsers).
    let revoke = wasm_bindgen::closure::Closure::once_into_js(move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    let _ = window
        .set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 10_000);
    Ok(())
}

/// Reads a file the browser's picker returned, without the panic on I/O that rfd's own
/// `FileHandle::read` has.
#[cfg(target_arch = "wasm32")]
async fn read_web_file(handle: &rfd::FileHandle) -> Result<Vec<u8>, String> {
    let promise = handle.inner().array_buffer();
    let buffer = wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|_| "the browser could not read the file".to_owned())?;
    let array = js_sys::Uint8Array::new(&buffer);
    let mut bytes = vec![0_u8; array.length() as usize];
    array.copy_to(&mut bytes);
    Ok(bytes)
}

/// `path`'s file name, or `fallback` without one.
fn file_name(path: &std::path::Path, fallback: &str) -> String {
    path.file_name().map_or_else(
        || fallback.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// Writes an exported file's `bytes` to `path` atomically (`craft-atomic`), so a failed
/// export never leaves half a file.
#[cfg(not(target_arch = "wasm32"))]
fn write_export(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    craft_atomic::atomic_write(path, bytes).map_err(|e| e.to_string())
}

/// Writes an exported file's `bytes` to the file picked in the browser's save dialog, or
/// hands them over as a download named after `path` where none was picked. The picked file
/// is written in the background (the browser's API is asynchronous); should that fail, the
/// file downloads instead, so the export still arrives.
#[cfg(target_arch = "wasm32")]
fn write_export(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    let name = file_name(path, "export");
    if let Some(handle) = crate::browser_save::take(path) {
        let bytes = bytes.to_vec();
        wasm_bindgen_futures::spawn_local(async move {
            if crate::browser_save::write(&handle, &bytes).await.is_err() {
                let _ = download(&name, &bytes);
            }
        });
        return Ok(());
    }
    download(&name, bytes).map_err(|error| format!("cannot download {name}: {error}"))
}

/// A song's score as it is printed or exported as PDF: the tracks stacked in every system,
/// the pages' options and the music font.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PrintedScore {
    pub(crate) tracks: Vec<usize>,
    pub(crate) options: gscore_layout::LayoutOptions,
    pub(crate) music: gscore_layout::MusicFontChoice,
}

/// Which pages are printed, and how many share a side of paper.
#[derive(Debug, Clone, Default)]
pub(crate) struct PrintedPages {
    /// The pages, counted from 0 (cut to the pages there are); `None`: all.
    pub(crate) range: Option<std::ops::Range<usize>>,
    pub(crate) per_sheet: gscore_layout::PagesPerSheet,
}

impl PrintedPages {
    /// The sheets these pages of `layout` fill.
    pub(crate) fn sheets(&self, layout: &gscore_layout::Layout) -> Vec<gscore_layout::Sheet> {
        let range = self.range.clone().unwrap_or(0..layout.pages.len());
        gscore_layout::sheets(&layout.pages, range, self.per_sheet)
    }
}

/// `song` laid out on pages as `score` says.
fn printed_layout(song: &Song, score: &PrintedScore) -> Result<gscore_layout::Layout, String> {
    let fonts = gscore_layout::Fonts::with_music(score.music).map_err(|e| e.to_string())?;
    let indices: Vec<gscore_model::TrackIndex> = score
        .tracks
        .iter()
        .copied()
        .map(gscore_model::TrackIndex::new)
        .collect();
    let first = *indices
        .first()
        .ok_or_else(|| "there is no track to show".to_owned())?;
    gscore_layout::layout_tracks(song, &indices, first, &score.options, &fonts)
        .map_err(|e| e.to_string())
}

/// `pages` of `score` as a PDF, and how many of the score's pages it holds.
fn printed_pdf(
    song: &Song,
    score: &PrintedScore,
    pages: &PrintedPages,
) -> Result<(Vec<u8>, usize), String> {
    let layout = printed_layout(song, score)?;
    let sheets = pages.sheets(&layout);
    let count = sheets.iter().map(|sheet| sheet.pages.len()).sum();
    if count == 0 {
        let total = layout.pages.len();
        return Err(format!(
            "the score has only {total} page{}",
            if total == 1 { "" } else { "s" }
        ));
    }
    let pdf = gscore_layout::to_pdf_sheets(
        &layout,
        &gscore_layout::Theme::LIGHT,
        score.options.staff_space_mm,
        &gscore_layout::PdfFonts::with_music(score.music),
        song.title(),
        &sheets,
    )
    .map_err(|e| e.to_string())?;
    Ok((pdf, count))
}

/// The work of [`Tasks::export_pdf`]: the status message, or why it failed.
fn export_pdf(song: &Song, score: &PrintedScore, path: &std::path::Path) -> Result<String, String> {
    let (pdf, pages) = printed_pdf(song, score, &PrintedPages::default())?;
    let name = file_name(path, "export.pdf");
    write_export(path, &pdf)?;
    Ok(format!(
        "Exported {name} ({pages} page{})",
        if pages == 1 { "" } else { "s" }
    ))
}

/// The work of [`Tasks::export_score`]: the status message, or why it failed.
fn export_score(song: &Song, format: FileFormat, path: &std::path::Path) -> Result<String, String> {
    let (bytes, losses) = gscore_session::export_bytes(song, format).map_err(|e| e.to_string())?;
    let name = file_name(path, "export");
    write_export(path, &bytes)?;
    Ok(match losses.len() {
        0 => format!("Exported {name}"),
        count => format!(
            "Exported {name}; {count} detail{} of the song {} not kept by this format",
            if count == 1 { "" } else { "s" },
            if count == 1 { "was" } else { "were" }
        ),
    })
}

/// The work of [`Tasks::export_ascii`]: the status message, or why it failed.
fn export_ascii(song: &Song, path: &std::path::Path) -> Result<String, String> {
    let text = gscore_layout::ascii_tab::render(song, None, 80).map_err(|e| e.to_string())?;
    let name = file_name(path, "export.txt");
    write_export(path, text.as_bytes())?;
    let string_tracks = (0..song.track_count())
        .filter_map(|index| song.track(gscore_model::TrackIndex::new(index)))
        .filter(|track| track.instrument_kind() == gscore_model::InstrumentKind::Strings)
        .count();
    Ok(format!(
        "Exported {name} ({string_tracks} string track{})",
        if string_tracks == 1 { "" } else { "s" }
    ))
}

/// The work of [`Tasks::export_midi`]: the status message, or why it failed.
fn export_midi(song: &Song, path: &std::path::Path) -> Result<String, String> {
    // Every track goes into the file: muting and soloing are for listening in the app, and
    // a sequence would leave muted (or unsoloed) tracks out.
    let mut song = song.clone();
    for index in 0..song.track_count() {
        let track = gscore_model::TrackIndex::new(index);
        let _ = song
            .set_track_mute(track, false)
            .map_err(|e| e.to_string())?;
        let _ = song
            .set_track_solo(track, false)
            .map_err(|e| e.to_string())?;
    }
    let sequence = Sequence::new(&song, None).map_err(|e| e.to_string())?;
    let bytes = to_smf(&sequence, song.title()).map_err(|e| e.to_string())?;
    let name = file_name(path, "export.mid");
    write_export(path, &bytes)?;
    Ok(format!(
        "Exported {name} ({} track{}, {} measure{})",
        sequence.tracks.len(),
        if sequence.tracks.len() == 1 { "" } else { "s" },
        sequence.measures.len(),
        if sequence.measures.len() == 1 {
            ""
        } else {
            "s"
        }
    ))
}

/// How audio is exported: the SoundFont (or one found on disk), whether guitars and basses
/// play on the modelled strings and how those sound, and the sample rate (`None`: the
/// WAV default).
// Desktop only: the browser build has no audio export, MIDI out or tone tool.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Debug, Clone, Default)]
pub(crate) struct AudioExport {
    pub(crate) soundfont: Option<PathBuf>,
    pub(crate) modelled: bool,
    pub(crate) sample_rate: Option<u32>,
    /// Each kind's default string model.
    pub(crate) models: Vec<(gscore_play::StringKind, gscore_guitar::StringModel)>,
    /// What the user chose to play each track (by track index), as in playback.
    pub(crate) engines: Vec<(usize, gscore_play::TrackEngine)>,
    /// The tracks' own tones, the programs' built-in ones and each kind's plain strings.
    pub(crate) tones: crate::playback::ExportTones,
    /// Each track's input trim before its chain, in dB (only the tracks that have one).
    pub(crate) trims: Vec<(usize, f32)>,
    /// Each drum kit's room, its knobs and the kit's own send.
    pub(crate) rooms: Vec<gscore_audio::RoomChoice>,
    /// The drum parts' chains (the built-in part tones).
    pub(crate) parts: Vec<gscore_audio::PartChoice>,
    /// The mixer's buses (reverb and compressor), rendered as they are set.
    pub(crate) buses: gscore_audio::BusChoices,
}

/// The work of [`Tasks::export_stems`]. Cancelled, the stems already finished stay (each is
/// a whole file, and may have replaced an older one).
#[cfg(not(target_arch = "wasm32"))]
fn export_stems(
    song: &Song,
    base: &str,
    folder: &std::path::Path,
    audio: &AudioExport,
    progress: &AudioProgress,
) -> Event {
    let written = std::sync::atomic::AtomicUsize::new(0);
    let result = write_stems(song, base, folder, audio, progress, &written);
    let written = written.into_inner();
    match result {
        Ok(()) => {
            Event::AudioExported(format!("Wrote {written} stem(s) into {}", folder.display()))
        }
        Err(_) if progress.cancelled() => Event::ExportCancelled(match written {
            0 => "The stem export was cancelled; no file was written.".to_owned(),
            _ => format!(
                "The stem export was cancelled; {written} finished stem(s) are in {}.",
                folder.display()
            ),
        }),
        Err(error) => Event::Exported(Err(error)),
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl AudioExport {
    /// What to render with, for tracks with these models and chains, through `buses`.
    fn choices<'a>(
        &'a self,
        track_models: &'a [(usize, gscore_guitar::StringModel)],
        chains: &'a [gscore_audio::ChainChoice],
        buses: &'a gscore_audio::BusChoices,
    ) -> gscore_audio::RenderChoices<'a> {
        gscore_audio::RenderChoices {
            models: &self.models,
            track_models,
            chains,
            trims: &self.trims,
            rooms: &self.rooms,
            parts: &self.parts,
            buses,
        }
    }
}

/// Writes the stems, several at once, counting the finished ones in `written`.
#[cfg(not(target_arch = "wasm32"))]
fn write_stems(
    song: &Song,
    base: &str,
    folder: &std::path::Path,
    audio: &AudioExport,
    progress: &AudioProgress,
    written: &std::sync::atomic::AtomicUsize,
) -> Result<(), String> {
    let soundfont = audio
        .soundfont
        .clone()
        .or_else(gscore_audio::find_soundfont)
        .ok_or_else(|| "no SoundFont found; choose one in Settings › Audio I/O".to_owned())?;
    let bank = gscore_audio::SoundBank::open(&soundfont).map_err(|e| e.to_string())?;
    let rate = audio.sample_rate.unwrap_or(gscore_audio::WAV_SAMPLE_RATE);
    // Every track goes into its stem, as in the mix and the MIDI export.
    let mut song = song.clone();
    for index in 0..song.track_count() {
        let track = gscore_model::TrackIndex::new(index);
        let _ = song
            .set_track_mute(track, false)
            .map_err(|e| e.to_string())?;
        let _ = song
            .set_track_solo(track, false)
            .map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(folder)
        .map_err(|e| format!("cannot make {}: {e}", folder.display()))?;

    let whole = crate::playback::with_engines(
        Sequence::new(&song, None).map_err(|e| e.to_string())?,
        audio.modelled,
        &audio.engines,
    );
    let names = gscore_audio::stem_names(
        &song
            .tracks()
            .map(|track| track.name().to_owned())
            .collect::<Vec<_>>(),
    );
    let [reverb, compressor, chorus] = gscore_audio::BUS_STEM_NAMES;
    let buses: Vec<&str> = [
        (reverb, audio.buses.reverb.is_some()),
        (compressor, audio.buses.compressor.is_some()),
        (chorus, audio.buses.chorus.is_some()),
    ]
    .into_iter()
    .filter(|(_, used)| *used)
    .map(|(name, _)| name)
    .collect();
    progress.start(buses.len().saturating_add(names.len()));
    // Renders with plugins take turns: each starts its own copies of them, and several copies
    // of a sampled instrument at once could fill the memory.
    let plugins = Mutex::new(());
    let turn = |chains: &[gscore_audio::ChainChoice], own: &gscore_audio::BusChoices| {
        uses_plugins(chains, &audio.parts, own)
            .then(|| plugins.lock().unwrap_or_else(PoisonError::into_inner))
    };
    let path = |name: &str| folder.join(format!("{base} - {name}.wav"));
    // The buses first: they hear every track, the longest of the renders. One pass over the
    // tracks does for all of them.
    let first = usize::from(!buses.is_empty());
    gscore_audio::side_by_side(names.len().saturating_add(first), |job| {
        let Some(track) = job.checked_sub(first) else {
            let (track_models, chains) = audio.tones.resolve(&whole);
            let _turn = turn(&chains, &audio.buses);
            let own: Vec<_> = buses
                .iter()
                .map(|name| stem_buses(&audio.buses, Stem::Bus(name)))
                .collect();
            let choices: Vec<_> = own
                .iter()
                .map(|own| audio.choices(&track_models, &chains, own))
                .collect();
            let paths: Vec<PathBuf> = buses.iter().map(|name| path(name)).collect();
            write_whole_files(&paths, |writers| {
                gscore_audio::write_wav_bus_stems(
                    writers,
                    &whole,
                    &bank,
                    rate,
                    &choices,
                    &mut |step| {
                        // They are rendered together, so they are all as far.
                        for file in 0..buses.len() {
                            progress.step(file, step)?;
                        }
                        std::ops::ControlFlow::Continue(())
                    },
                )
            })?;
            for file in 0..buses.len() {
                progress.finish(file);
            }
            written.fetch_add(buses.len(), Ordering::Relaxed);
            return Ok(());
        };
        let Some(name) = names.get(track) else {
            return Ok(());
        };
        let mut track_song = song.clone();
        for other in 0..track_song.track_count() {
            if other != track {
                let at = gscore_model::TrackIndex::new(other);
                let _ = track_song.set_track_mute(at, true);
            }
        }
        let sequence = crate::playback::with_engines(
            Sequence::new(&track_song, None).map_err(|e| e.to_string())?,
            audio.modelled,
            &audio.engines,
        );
        let (track_models, chains) = audio.tones.resolve(&sequence);
        let own = stem_buses(&audio.buses, Stem::Track);
        let _turn = turn(&chains, &own);
        let file = buses.len().saturating_add(track);
        write_whole_files(&[path(name)], |writers| {
            let Some(writer) = writers.first_mut() else {
                return Ok(());
            };
            gscore_audio::write_audio_file(
                gscore_audio::AudioFileFormat::Wav,
                writer,
                &sequence,
                &bank,
                rate,
                &audio.choices(&track_models, &chains, &own),
                gscore_audio::StemPart::Tracks,
                &mut |step| progress.step(file, step),
            )
            .map(|_info| ())
        })?;
        progress.finish(file);
        written.fetch_add(1, Ordering::Relaxed);
        Ok(())
    })
}

/// One file of a stem export.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy)]
enum Stem<'a> {
    /// The tracks' sends through one of the mixer's buses (by its stem's name), without the
    /// dry tracks.
    Bus(&'a str),
    /// One track's own sound through its chain, fader and pan, without the mixer's buses
    /// (the bus stems carry those) and without the master chain (the mix does).
    Track,
}

/// What `stem` takes of the mixer's `buses`. The song's loudness gain goes into every stem,
/// so that they add up to the mix; a track a plugin instrument plays is played by it in its
/// stem too.
#[cfg(not(target_arch = "wasm32"))]
fn stem_buses(buses: &gscore_audio::BusChoices, stem: Stem<'_>) -> gscore_audio::BusChoices {
    let mut own = gscore_audio::BusChoices {
        loudness_db: buses.loudness_db,
        instruments: buses.instruments.clone(),
        ..gscore_audio::BusChoices::default()
    };
    if let Stem::Bus(name) = stem {
        own.comp_sends = buses.comp_sends.clone();
        let [reverb, compressor, _] = gscore_audio::BUS_STEM_NAMES;
        if name == reverb {
            own.reverb = buses.reverb.clone();
        } else if name == compressor {
            own.compressor = buses.compressor.clone();
        } else {
            own.chorus = buses.chorus.clone();
        }
    }
    own
}

/// Whether a render with these chains, drum parts and buses starts a plugin.
#[cfg(not(target_arch = "wasm32"))]
fn uses_plugins(
    chains: &[gscore_audio::ChainChoice],
    parts: &[gscore_audio::PartChoice],
    buses: &gscore_audio::BusChoices,
) -> bool {
    let external = |spec: &gscore_guitar::ChainSpec| {
        spec.blocks
            .iter()
            .flatten()
            .any(|block| matches!(block, gscore_guitar::BlockKind::External(_)))
    };
    !buses.instruments.is_empty()
        || chains.iter().any(|(_, spec, _)| external(spec))
        || parts.iter().any(|(.., spec, _)| external(spec))
        || [&buses.reverb, &buses.compressor, &buses.chorus]
            .into_iter()
            .flatten()
            .any(|bus| external(&bus.spec))
}

/// Has `write` write the files at `paths` (through temporary files, so a failure leaves no
/// half ones).
#[cfg(not(target_arch = "wasm32"))]
fn write_whole_files(
    paths: &[PathBuf],
    write: impl FnOnce(&mut [&mut dyn std::io::Write]) -> Result<(), gscore_play::PlayError>,
) -> Result<(), String> {
    let temps: Vec<PathBuf> = paths
        .iter()
        .map(|path| path.with_extension("wav.part"))
        .collect();
    let written = (|| {
        let mut files = temps
            .iter()
            .map(|temp| {
                std::fs::File::create(temp)
                    .map(std::io::BufWriter::new)
                    .map_err(|e| format!("cannot write {}: {e}", temp.display()))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut writers: Vec<&mut dyn std::io::Write> = files
            .iter_mut()
            .map(|file| file as &mut dyn std::io::Write)
            .collect();
        write(&mut writers).map_err(|e| e.to_string())?;
        for file in &mut files {
            std::io::Write::flush(file).map_err(|e| format!("cannot write the WAV file: {e}"))?;
        }
        for (temp, path) in temps.iter().zip(paths) {
            std::fs::rename(temp, path)
                .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
        Ok(())
    })();
    if written.is_err() {
        for temp in &temps {
            let _ = std::fs::remove_file(temp);
        }
    }
    written
}

/// What [`render_wav_to`] rendered: the sample rate, the frames and the tracks.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RenderedWav {
    pub(crate) sample_rate: u32,
    pub(crate) frames: u64,
    pub(crate) tracks: usize,
}

/// Renders `song` to `writer` as 16-bit stereo WAV audio, offline, with `audio`'s settings:
/// the tracks' own sound and the mixer's buses, as `export_audio` writes them.
///
/// A failure says what the user can do about it (choose a SoundFont, for example).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn render_wav_to(
    writer: impl std::io::Write,
    song: &Song,
    audio: &AudioExport,
) -> Result<RenderedWav, String> {
    render_audio_to(
        writer,
        song,
        gscore_audio::AudioFileFormat::Wav,
        audio,
        &AudioProgress::default(),
    )
}

/// Like [`render_wav_to`] in `format`, telling `progress` how far it is.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn render_audio_to(
    writer: impl std::io::Write,
    song: &Song,
    format: gscore_audio::AudioFileFormat,
    audio: &AudioExport,
    progress: &AudioProgress,
) -> Result<RenderedWav, String> {
    let soundfont = audio
        .soundfont
        .clone()
        .or_else(gscore_audio::find_soundfont)
        .ok_or_else(|| "no SoundFont found; choose one in Settings › Audio I/O".to_owned())?;
    let bank = gscore_audio::SoundBank::open(&soundfont).map_err(|e| e.to_string())?;
    // Every track goes into the file, as in the MIDI export.
    let mut song = song.clone();
    for index in 0..song.track_count() {
        let track = gscore_model::TrackIndex::new(index);
        let _ = song
            .set_track_mute(track, false)
            .map_err(|e| e.to_string())?;
        let _ = song
            .set_track_solo(track, false)
            .map_err(|e| e.to_string())?;
    }
    let sequence = crate::playback::with_engines(
        Sequence::new(&song, None).map_err(|e| e.to_string())?,
        audio.modelled,
        &audio.engines,
    );
    let (track_models, chains) = audio.tones.resolve(&sequence);
    let rate = audio.sample_rate.unwrap_or(gscore_audio::WAV_SAMPLE_RATE);
    let choices = audio.choices(&track_models, &chains, &audio.buses);
    progress.start(1);
    let info = gscore_audio::write_audio_file(
        format,
        writer,
        &sequence,
        &bank,
        rate,
        &choices,
        gscore_audio::StemPart::Tracks,
        &mut |step| progress.step(0, step),
    )
    .map_err(|e| e.to_string())?;
    Ok(RenderedWav {
        sample_rate: info.sample_rate,
        frames: info.frames,
        tracks: sequence.tracks.len(),
    })
}

/// The name of the audio file at `path`, for messages.
#[cfg(not(target_arch = "wasm32"))]
fn exported_name(path: &std::path::Path, format: gscore_audio::AudioFileFormat) -> String {
    path.file_name().map_or_else(
        || format!("export.{}", format.extension()),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The work of [`Tasks::export_audio`]: the status message, or why it failed.
#[cfg(not(target_arch = "wasm32"))]
fn export_audio(
    song: &Song,
    path: &std::path::Path,
    format: gscore_audio::AudioFileFormat,
    audio: &AudioExport,
    progress: &AudioProgress,
) -> Result<String, String> {
    let temp = path.with_extension(format!("{}.part", format.extension()));
    let rendered = (|| -> Result<RenderedWav, String> {
        use std::io::Write as _;
        let file = std::fs::File::create(&temp)
            .map_err(|e| format!("cannot write {}: {e}", temp.display()))?;
        let mut writer = std::io::BufWriter::new(file);
        let rendered = render_audio_to(&mut writer, song, format, audio, progress)?;
        writer
            .flush()
            .and_then(|()| writer.get_ref().sync_all())
            .map_err(|e| format!("cannot write {}: {e}", temp.display()))?;
        Ok(rendered)
    })();
    let rendered = match rendered {
        Ok(rendered) => rendered,
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
    };
    if let Err(error) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(format!("cannot write {}: {error}", path.display()));
    }
    let name = exported_name(path, format);
    let seconds = rendered.frames / u64::from(rendered.sample_rate.max(1));
    Ok(format!(
        "Exported {name} ({}:{:02}, {} track{})",
        seconds / 60,
        seconds % 60,
        rendered.tracks,
        if rendered.tracks == 1 { "" } else { "s" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_export_writes_pages_or_fails_without_leaving_a_file() {
        let dir = std::env::temp_dir().join(format!("gscore-pdf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 80).unwrap();
        let options = gscore_layout::LayoutOptions::default()
            .with_page_setup(&song.page_setup())
            .on_pages();
        let path = dir.join("song.pdf");
        let score = |tracks: &[usize]| PrintedScore {
            tracks: tracks.to_vec(),
            options: options.clone(),
            music: gscore_layout::MusicFontChoice::Bravura,
        };
        let message = export_pdf(&song, &score(&[0]), &path).unwrap();
        assert!(message.contains("pages"), "{message}");
        assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"));

        let missing = dir.join("no such folder").join("song.pdf");
        assert!(export_pdf(&song, &score(&[0]), &missing).is_err());
        assert!(export_pdf(&song, &score(&[]), &dir.join("none.pdf")).is_err());
        assert!(
            export_pdf(&song, &score(&[9]), &dir.join("other.pdf")).is_err(),
            "no track 10"
        );
        let left: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
        assert_eq!(left.len(), 1, "only the exported file, no temporary one");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_midi_export_keeps_muted_and_unsoloed_tracks() {
        use gscore_model::testing::{BASS_4, GUITAR_6, song};
        let dir = std::env::temp_dir().join(format!("gscore-midi-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut song = song(&[GUITAR_6, BASS_4, GUITAR_6], 2).unwrap();
        let _ = song
            .set_track_mute(gscore_model::TrackIndex::new(0), true)
            .unwrap();
        let _ = song
            .set_track_solo(gscore_model::TrackIndex::new(1), true)
            .unwrap();
        let path = dir.join("song.mid");
        let message = export_midi(&song, &path).unwrap();
        assert!(message.contains("3 tracks"), "{message}");
        let bytes = std::fs::read(&path).unwrap();
        // The header counts the conductor track and the three tracks.
        assert_eq!(bytes.get(10..12), Some(&[0, 4][..]));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_wav_export_renders_the_song_or_leaves_no_partial_file() {
        use gscore_model::testing::{TestNote, song_with_notes};
        let dir = std::env::temp_dir().join(format!("gscore-wav-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let soundfont = dir.join("sine.sf2");
        std::fs::write(&soundfont, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
        let song =
            song_with_notes(&[(4, &[TestNote::new(1, 5)]), (4, &[]), (4, &[]), (4, &[])]).unwrap();
        let path = dir.join("song.wav");
        let message = export_audio(
            &song,
            &path,
            gscore_audio::AudioFileFormat::Wav,
            &AudioExport {
                soundfont: Some(soundfont.clone()),
                ..AudioExport::default()
            },
            &AudioProgress::default(),
        )
        .unwrap();
        assert!(message.contains("song.wav"), "{message}");
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(bytes.get(0..4), Some(&b"RIFF"[..]));
        assert_eq!(bytes.get(8..12), Some(&b"WAVE"[..]));

        // The other formats go through craft-audio's encoders: an MP3 decodes again.
        let mp3 = dir.join("song.mp3");
        let message = export_audio(
            &song,
            &mp3,
            gscore_audio::AudioFileFormat::Mp3,
            &AudioExport {
                soundfont: Some(soundfont.clone()),
                ..AudioExport::default()
            },
            &AudioProgress::default(),
        )
        .unwrap();
        assert!(message.contains("song.mp3"), "{message}");
        let recording = gscore_audio::decode_recording(&mp3, &|| false).unwrap();
        assert_eq!(recording.channels(), 2);
        // Two seconds of song and the two-second tail, as the WAV.
        assert!(
            recording.duration_micros() >= 4_000_000,
            "{}",
            recording.duration_micros()
        );

        // A SoundFont that is not there fails without leaving a file behind.
        let missing = dir.join("missing.wav");
        assert!(
            export_audio(
                &song,
                &missing,
                gscore_audio::AudioFileFormat::Wav,
                &AudioExport {
                    soundfont: Some(dir.join("none.sf2")),
                    ..AudioExport::default()
                },
                &AudioProgress::default(),
            )
            .is_err()
        );
        assert!(!missing.exists());

        // Cancelled, an export leaves the file that was there before as it is.
        let audio = AudioExport {
            soundfont: Some(soundfont.clone()),
            ..AudioExport::default()
        };
        let before = std::fs::read(&path).unwrap();
        let cancelled = AudioProgress::default();
        cancelled.cancel();
        for (file, format) in [
            (&path, gscore_audio::AudioFileFormat::Wav),
            (&mp3, gscore_audio::AudioFileFormat::Mp3),
        ] {
            assert!(export_audio(&song, file, format, &audio, &cancelled).is_err());
        }
        assert_eq!(std::fs::read(&path).unwrap(), before);

        // Stems: every file counts; cancelled, it says nothing was written.
        let stems = dir.join("stems");
        let done = AudioProgress::default();
        let event = export_stems(&song, "song", &stems, &audio, &done);
        assert!(matches!(event, Event::AudioExported(_)), "{event:?}");
        assert!(done.fraction().is_some_and(|share| share > 0.9));
        let event = export_stems(&song, "song", &stems, &audio, &cancelled);
        assert!(
            matches!(&event, Event::ExportCancelled(text) if text.contains("no file")),
            "{event:?}"
        );
        let temp_files = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|entry| entry.ok())
            .filter(|entry| entry.path().extension().is_some_and(|e| e == "part"))
            .count();
        assert_eq!(temp_files, 0, "no temporary file was left behind");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_running_audio_export_is_listed_until_it_ends_and_can_be_cancelled() {
        use gscore_model::testing::{TestNote, song_with_notes};
        let dir = std::env::temp_dir().join(format!("gscore-cancel-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let soundfont = dir.join("sine.sf2");
        std::fs::write(&soundfont, gscore_audio::testing::sine_soundfont("Sine")).unwrap();
        let audio = AudioExport {
            soundfont: Some(soundfont),
            ..AudioExport::default()
        };
        let song = song_with_notes(&[(1, &[TestNote::new(1, 5)])]).unwrap();
        let ctx = egui::Context::default();
        let format = gscore_audio::AudioFileFormat::Wav;
        let mut tasks = Tasks::default();
        for cancel in [false, true] {
            let path = dir.join(format!("{cancel}.wav"));
            if cancel {
                // Held at its first step until the cancel is in, however fast the machine.
                let (go, wait) = mpsc::channel::<()>();
                let (song, audio, to) = (song.clone(), audio.clone(), path.clone());
                tasks
                    .spawn_audio_export("Exporting".to_owned(), &ctx, move |progress| {
                        let _ = wait.recv();
                        match export_audio(&song, &to, format, &audio, progress) {
                            Err(_) if progress.cancelled() => Event::ExportCancelled(String::new()),
                            result => Event::Exported(result),
                        }
                    })
                    .unwrap();
                let id = tasks.audio_exports()[0].id;
                tasks.cancel_audio_export(id);
                go.send(()).unwrap();
            } else {
                tasks
                    .export_audio(song.clone(), path.clone(), format, audio.clone(), &ctx)
                    .unwrap();
                assert_eq!(tasks.audio_exports()[0].title, "Exporting false.wav");
            }
            let events = loop {
                let events = tasks.poll();
                if !events.is_empty() {
                    break events;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            match events.as_slice() {
                [Event::AudioExported(_)] => assert!(!cancel),
                [Event::ExportCancelled(_)] => assert!(cancel),
                other => panic!("{other:?}"),
            }
            assert_eq!(path.exists(), !cancel);
            assert!(
                tasks.audio_exports().is_empty(),
                "it is not listed any more"
            );
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_one_dialog_is_open_at_a_time() {
        let mut tasks = Tasks::default();
        assert!(!tasks.dialog_open());
        assert!(tasks.begin_dialog());
        assert!(tasks.dialog_open());
        assert!(!tasks.begin_dialog(), "a second dialog would not open");
        // The answer of the first clears it (as `poll` does).
        tasks.dialog_open = false;
        assert!(tasks.begin_dialog());
    }

    #[test]
    fn a_dialog_remembers_where_the_last_one_ended() {
        let tasks = Tasks::default();
        let dir = std::env::temp_dir();
        assert_eq!(tasks.last_dir(), None, "nothing remembered yet");
        #[cfg(not(target_arch = "wasm32"))]
        {
            remember_path(&tasks.last_dir, &dir.join("song.gp"));
            assert_eq!(tasks.last_dir(), Some(dir.clone()));
            // A folder dialog remembers the folder itself.
            remember_path(&tasks.last_dir, &dir);
            assert_eq!(tasks.last_dir(), Some(dir));
        }
        tasks.set_last_dir(Some(PathBuf::from("/no/such/folder/here")));
        assert_eq!(tasks.last_dir(), None, "a folder that is gone is not used");
    }

    /// Answers the next dialogs with `answer` in place of a native dialog.
    #[cfg(not(target_arch = "wasm32"))]
    fn answer_dialogs(tasks: &mut Tasks, answer: craft_dialogs::Answer) {
        if let Some(dialogs) = &mut tasks.dialogs.0 {
            dialogs.set_override(Some(Box::new(move |_| answer.clone())));
        }
        tasks.show_dialogs(None::<&eframe::Frame>);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn dialog_answers_come_back_as_events_and_unlock() {
        let ctx = egui::Context::default();
        let mut tasks = Tasks::default();
        let dir = std::env::temp_dir();
        let song = dir.join("song.gp");
        tasks.pick_save_file("song.gp".to_owned(), &ctx).unwrap();
        assert!(tasks.dialog_open());
        // Asked again while one is open: nothing more is queued.
        tasks.pick_save_file("other.gp".to_owned(), &ctx).unwrap();
        answer_dialogs(
            &mut tasks,
            craft_dialogs::Answer::Saved {
                path: song.clone(),
                filter: None,
            },
        );
        let events = tasks.poll();
        assert!(
            matches!(events.as_slice(), [Event::PickedSave(Some(picked))] if picked.path == song),
            "{events:?}"
        );
        assert!(!tasks.dialog_open());
        assert_eq!(tasks.last_dir(), Some(dir));

        // Cancel answers with nothing picked.
        tasks.pick_soundfont(&ctx).unwrap();
        answer_dialogs(&mut tasks, craft_dialogs::Answer::Cancelled);
        assert!(matches!(
            tasks.poll().as_slice(),
            [Event::PickedSoundFont(None)]
        ));

        // A dialog that could not be shown is an error, not a Cancel, and unlocks too.
        tasks.pick_plugin_folder(&ctx).unwrap();
        answer_dialogs(
            &mut tasks,
            craft_dialogs::Answer::Unavailable("no portal".to_owned()),
        );
        let events = tasks.poll();
        assert!(
            matches!(events.as_slice(), [Event::Failed(why)] if why.contains("no portal")),
            "{events:?}"
        );
        assert!(!tasks.dialog_open());
    }
}
