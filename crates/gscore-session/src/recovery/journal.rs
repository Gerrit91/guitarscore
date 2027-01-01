//! [`Journal`]: the recovery folder of one open document, written on a thread of its own.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gscore_edit::Recorded;
use gscore_io::{FileFormat, export_to_bytes};
use gscore_model::Song;
use gscore_sound_state::state::for_saving;

use super::restore::Recovered;
use super::{
    BASE, FolderLock, JOURNAL, LOCK, MADE_FROM, MADE_FROM_NAMES, META, PLACE, PLACE_EVERY,
    PLACE_MAX, SAVED, SNAPSHOT_EVERY, SNAPSHOT_INFO, SNAPSHOT_INTERVAL, SNAPSHOT_SONG, checksum,
    journal_line,
};

/// Jobs queued before entries wait in the journal's own buffer.
const QUEUE: usize = 256;
/// Limit the backlog if the disk stops accepting writes.
const MAX_PENDING: usize = 16 * 1024 * 1024;

/// Distinguishes folders created in the same second by the same process.
static NEXT_FOLDER: AtomicU64 = AtomicU64::new(0);

/// How often the journal writes a full snapshot next to the command lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryOptions {
    /// After this many entries.
    pub snapshot_every: usize,
    /// Or after this much time; `Duration::ZERO` disables the time check.
    pub snapshot_interval: Duration,
}

impl Default for RecoveryOptions {
    fn default() -> Self {
        RecoveryOptions {
            snapshot_every: SNAPSHOT_EVERY,
            snapshot_interval: SNAPSHOT_INTERVAL,
        }
    }
}

/// Work for the writer thread.
enum Job {
    /// Journal lines to append.
    Append(String),
    /// A snapshot of the song after this many journal entries.
    Snapshot { song: Box<Song>, entries: usize },
    /// The document now belongs to this file (after Save As).
    Source(PathBuf),
    /// Where the user is now (written at most every [`PLACE_EVERY`]).
    Place(String),
    /// The document was closed normally: remove the folder.
    Close,
}

/// The recovery journal of one open document. Recording never waits: entries go to a
/// background thread, and if its queue is full they wait in a buffer for the next call.
/// Dropping the journal without [`Journal::close`] keeps the folder, so the document can
/// be recovered (that is what a crash does).
#[derive(Debug)]
pub struct Journal {
    dir: PathBuf,
    /// `None` once closed or dropped.
    jobs: Option<SyncSender<JobBox>>,
    thread: Option<JoinHandle<()>>,
    error: Arc<Mutex<Option<String>>>,
    /// Lines not yet handed to the thread (its queue was full).
    pending: String,
    pending_source: Option<PathBuf>,
    /// Once an edit is missing, later commands cannot safely replay on that prefix.
    overflowed: bool,
    /// Entries the thread has written and synced to disk.
    written: Arc<AtomicUsize>,
    entries: usize,
    snapshot_entries: usize,
    last_snapshot: Instant,
    options: RecoveryOptions,
    /// The place last handed to the writer, so an unchanged one is not sent every frame.
    place: String,
}

/// `Job` is not `Debug` (it holds a song); this wrapper keeps the channel type printable.
struct JobBox(Job);

impl std::fmt::Debug for JobBox {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Job")
    }
}

impl Journal {
    /// Creates a recovery folder in `root` for a document read from `source` (`None` for a
    /// new one) whose bytes as opened are `base`, and locks it. This writes files: call it
    /// off the UI thread (for example where the file is opened).
    pub fn start(root: &Path, source: Option<&Path>, base: &[u8]) -> Result<Self, String> {
        Journal::start_with_options(root, source, base, RecoveryOptions::default())
    }

    /// [`Journal::start`] with the interval at which full snapshots are written (the
    /// settings window's autosave interval).
    pub fn start_with_options(
        root: &Path,
        source: Option<&Path>,
        base: &[u8],
        options: RecoveryOptions,
    ) -> Result<Self, String> {
        Self::start_from(root, source, base, &checksum(base), None, options)
    }

    /// The journal that goes on for `recovered`. It remembers the file as the crashed
    /// document knew it, so a second crash still tells whether another program changed it.
    pub fn start_recovered(
        root: &Path,
        recovered: &Recovered,
        options: RecoveryOptions,
    ) -> Result<Self, String> {
        let source = recovered.source.as_deref();
        let journal = Self::start_from(
            root,
            source,
            &recovered.base,
            &recovered.known_file,
            Some(recovered.format),
            options,
        )?;
        // A snapshot may have absorbed every edit. Mark this base before
        // the caller discards the old session, even with no edits to replay.
        write_atomic(&journal.dir, super::RESTORED, b"")
            .map_err(|e| format!("cannot mark the restored document: {e}"))?;
        Ok(journal)
    }

    /// The journal of `song`, which the user chose how to make of `file` at `source`, a MIDI
    /// or MusicXML file (`format`): the base is the song itself, as the file alone would give another one. This
    /// writes files, as [`Journal::start`].
    pub fn start_chosen(
        root: &Path,
        source: &Path,
        file: &[u8],
        format: FileFormat,
        song: &Song,
        options: RecoveryOptions,
    ) -> Result<Self, String> {
        let base = export_to_bytes(song, FileFormat::Gp)
            .map_err(|error| format!("cannot prepare the recovery score: {error}"))?;
        Self::start_from(
            root,
            Some(source),
            &base,
            &checksum(file),
            Some(format),
            options,
        )
    }

    fn start_from(
        root: &Path,
        source: Option<&Path>,
        base: &[u8],
        known_file: &str,
        made_from: Option<FileFormat>,
        options: RecoveryOptions,
    ) -> Result<Self, String> {
        let dir = Self::folder(root);
        let files = Self::initialize(&dir, source, base, known_file, made_from)?;
        Self::spawn(dir, options, move |_| Ok(files))
    }

    /// Starts recording immediately. The writer serializes the untouched new score
    /// and creates its recovery files before consuming the first queued edit.
    pub fn start_new(root: &Path, song: Song, options: RecoveryOptions) -> Result<Self, String> {
        Self::spawn(Self::folder(root), options, move |dir| {
            let bytes = export_to_bytes(&song, FileFormat::Gp)
                .map_err(|error| format!("cannot prepare the recovery score: {error}"))?;
            Self::initialize(dir, None, &bytes, &checksum(&bytes), None)
        })
    }

    fn folder(root: &Path) -> PathBuf {
        let seconds = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let folder = format!(
            "{seconds}-{}-{}",
            std::process::id(),
            NEXT_FOLDER.fetch_add(1, Ordering::Relaxed)
        );
        root.join(folder)
    }

    fn initialize(
        dir: &Path,
        source: Option<&Path>,
        base: &[u8],
        known_file: &str,
        made_from: Option<FileFormat>,
    ) -> Result<(FolderLock, File), String> {
        let failed = |what: &str, e: std::io::Error| format!("recovery journal: {what}: {e}");
        std::fs::create_dir_all(dir).map_err(|e| failed("cannot create the folder", e))?;
        let lock = File::create(dir.join(LOCK)).map_err(|e| failed("cannot create the lock", e))?;
        lock.try_lock()
            .map_err(|e| format!("recovery journal: cannot lock {}: {e}", dir.display()))?;
        let lock = FolderLock(lock);
        let mut meta = meta_text(source, known_file);
        if let Some((_, name)) = MADE_FROM_NAMES
            .iter()
            .find(|(own, _)| Some(*own) == made_from)
        {
            meta.push_str(&format!("{MADE_FROM}{name}\n"));
        }
        write_atomic(dir, META, meta.as_bytes())
            .map_err(|e| failed("cannot write the metadata", e))?;
        write_atomic(dir, BASE, base).map_err(|e| failed("cannot write the base", e))?;
        let journal = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(JOURNAL))
            .map_err(|e| failed("cannot create the journal", e))?;

        log::info!(
            target: "gscore_session::recovery",
            "journaling {} in {}",
            source.map_or_else(|| "a new song".to_owned(), |path| path.display().to_string()),
            dir.display()
        );
        Ok((lock, journal))
    }

    fn spawn(
        dir: PathBuf,
        options: RecoveryOptions,
        initialize: impl FnOnce(&Path) -> Result<(FolderLock, File), String> + Send + 'static,
    ) -> Result<Self, String> {
        let (jobs, receiver) = mpsc::sync_channel(QUEUE);
        let error = Arc::new(Mutex::new(None));
        let thread_error = Arc::clone(&error);
        let thread_dir = dir.clone();
        let written = Arc::new(AtomicUsize::new(0));
        let thread_written = Arc::clone(&written);
        let thread = std::thread::Builder::new()
            .name("gscore-journal".to_owned())
            .spawn(move || {
                let writer = Writer {
                    dir: &thread_dir,
                    error: &thread_error,
                    written: &thread_written,
                };
                match initialize(&thread_dir) {
                    Ok((lock, journal)) => writer.run(lock, journal, &receiver),
                    Err(error) => writer.report(error),
                }
            })
            .map_err(|e| format!("recovery journal: cannot start the writer: {e}"))?;
        Ok(Journal {
            dir,
            jobs: Some(jobs),
            thread: Some(thread),
            error,
            pending: String::new(),
            pending_source: None,
            overflowed: false,
            written,
            entries: 0,
            snapshot_entries: 0,
            last_snapshot: Instant::now(),
            options,
            place: String::new(),
        })
    }

    /// The recovery folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// How many entries are on disk (written and synced): a crash now loses none of them.
    /// Recording returns before this; the writer catches up within milliseconds.
    pub fn written(&self) -> usize {
        self.written.load(Ordering::Acquire)
    }

    /// Why the journal could not be written, if it could not (the document is then not
    /// protected; the app should say so).
    pub fn error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Records `commands` (as [`gscore_edit::TabEditor::take_applied`] returns them); `song`
    /// is the song after them, for the periodic snapshot.
    pub fn record(&mut self, commands: &[Recorded], song: &Song) {
        self.flush();
        if commands.is_empty() || self.overflowed {
            return;
        }
        for entry in commands {
            if !self.append(&journal_line(&entry.to_line())) {
                self.flush();
                return;
            }
        }
        self.flush();
        let since = self.entries.saturating_sub(self.snapshot_entries);
        let every = self.options.snapshot_every.max(1);
        let time_due = !self.options.snapshot_interval.is_zero()
            && self.last_snapshot.elapsed() >= self.options.snapshot_interval;
        if since >= every || time_due {
            self.snapshot(song);
        }
    }

    /// Records that the document was saved to `path`: there is nothing to recover until
    /// the next edit.
    pub fn saved(&mut self, path: &Path) {
        if !self.append(&journal_line(SAVED)) {
            return;
        }
        self.update_source(path);
    }

    /// Records a Save As destination even if newer edits still need recovery.
    pub fn update_source(&mut self, path: &Path) {
        self.pending_source = Some(path.to_path_buf());
        self.flush();
    }

    /// Records where the user is (`text`: the app's own description, at most 4 KiB), so a
    /// recovered document opens there. Cheap to call every frame: an unchanged place is
    /// not sent, and the writer writes at most every [`PLACE_EVERY`].
    pub fn place(&mut self, text: &str) {
        if text == self.place || text.len() > PLACE_MAX {
            return;
        }
        let Some(jobs) = &self.jobs else {
            return;
        };
        match jobs.try_send(JobBox(Job::Place(text.to_owned()))) {
            Ok(()) => text.clone_into(&mut self.place),
            // Sent again on the next call, while it still differs.
            Err(TrySendError::Full(_)) => {}
            Err(TrySendError::Disconnected(_)) => self.report("the writer stopped".to_owned()),
        }
    }

    /// Writes a snapshot of `song` now (for example after a contained panic).
    pub fn snapshot(&mut self, song: &Song) {
        self.flush();
        if self.overflowed || !self.pending.is_empty() {
            return;
        }
        self.snapshot_entries = self.entries;
        self.last_snapshot = Instant::now();
        self.send(Job::Snapshot {
            song: Box::new(song.clone()),
            entries: self.entries,
        });
    }

    /// The document was closed normally (saved, or its changes discarded): the folder is
    /// removed. Waits for the writer to finish.
    pub fn close(mut self) {
        self.flush();
        // Blocking is fine here: closing a document is not a frame of editing.
        if let Some(jobs) = self.jobs.take() {
            if !self.pending.is_empty() {
                let lines = std::mem::take(&mut self.pending);
                let _ = jobs.send(JobBox(Job::Append(lines)));
            }
            let _ = jobs.send(JobBox(Job::Close));
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        log::info!(
            target: "gscore_session::recovery",
            "closed the journal {} ({} entries)",
            self.dir.display(),
            self.entries
        );
    }

    /// Whether a later frame should retry handing edits to the writer.
    pub fn needs_flush(&self) -> bool {
        !self.pending.is_empty() || self.pending_source.is_some()
    }

    fn append(&mut self, line: &str) -> bool {
        if self.overflowed {
            return false;
        }
        if self.pending.len().saturating_add(line.len()) > MAX_PENDING {
            self.overflowed = true;
            self.report(
                "Recovery buffer full. Save the song and reopen it to restart recovery".to_owned(),
            );
            return false;
        }
        self.pending.push_str(line);
        self.entries = self.entries.saturating_add(1);
        true
    }

    /// Hands buffered lines to the thread, unless its queue is full.
    fn flush(&mut self) {
        let Some(jobs) = &self.jobs else {
            return;
        };
        if !self.pending.is_empty() {
            let lines = std::mem::take(&mut self.pending);
            match jobs.try_send(JobBox(Job::Append(lines))) {
                Ok(()) => {}
                Err(TrySendError::Full(JobBox(Job::Append(lines)))) => {
                    self.pending = lines;
                    return;
                }
                Err(_) => self.report("the writer stopped".to_owned()),
            }
        }
        if let Some(path) = self.pending_source.take() {
            match jobs.try_send(JobBox(Job::Source(path))) {
                Ok(()) => {}
                Err(TrySendError::Full(JobBox(Job::Source(path)))) => {
                    self.pending_source = Some(path)
                }
                Err(_) => self.report("the writer stopped".to_owned()),
            }
        }
    }

    /// Queues `job` (a snapshot or metadata; skipped while the queue is full).
    fn send(&mut self, job: Job) {
        let disconnected = self.jobs.as_ref().is_none_or(|jobs| {
            matches!(
                jobs.try_send(JobBox(job)),
                Err(TrySendError::Disconnected(_))
            )
        });
        if disconnected {
            self.report("the writer stopped".to_owned());
        }
    }

    fn report(&self, error: String) {
        *self.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(error);
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        // Not closed: keep the folder for recovery, but write what is buffered first and
        // let the writer finish (a crash does not get here; what was written stays).
        if let Some(jobs) = self.jobs.take() {
            if !self.pending.is_empty() {
                let lines = std::mem::take(&mut self.pending);
                let _ = jobs.send(JobBox(Job::Append(lines)));
            }
            if let Some(path) = self.pending_source.take() {
                let _ = jobs.send(JobBox(Job::Source(path)));
            }
            drop(jobs);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The metadata file's text: the file's path, and its checksum as last read or saved here.
fn meta_text(source: Option<&Path>, known_file: &str) -> String {
    // A path with a line break cannot be stored on one line; such a document recovers
    // without its file name.
    source
        .map(|p| p.to_string_lossy().into_owned())
        .filter(|p| !p.contains('\n'))
        .map_or_else(String::new, |p| {
            format!("source={p}\nchecksum={known_file}\n")
        })
}

/// Writes `bytes` to `dir/name` through a temporary file and a rename, so the file is
/// either the old or the new one, never half written.
fn write_atomic(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    let temporary = dir.join(format!("{name}.tmp"));
    let mut file = File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&temporary, dir.join(name))
}

/// What the writer thread reports to.
struct Writer<'a> {
    dir: &'a Path,
    error: &'a Mutex<Option<String>>,
    written: &'a AtomicUsize,
}

impl Writer<'_> {
    fn report(&self, message: String) {
        *self.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(message);
    }

    /// The writer thread. It holds the folder's lock until it ends.
    fn run(&self, lock: FolderLock, mut journal: File, jobs: &Receiver<JobBox>) {
        // A place waiting for its turn, and when one was last written.
        let mut place: Option<String> = None;
        let mut place_written: Option<Instant> = None;
        loop {
            let job = if place.is_some() {
                let since = place_written.map_or(PLACE_EVERY, |at| at.elapsed());
                match jobs.recv_timeout(PLACE_EVERY.saturating_sub(since)) {
                    Ok(JobBox(job)) => Some(job),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        // Not closed: the folder stays for recovery, with the last place.
                        self.write_place(place.as_deref());
                        return;
                    }
                }
            } else {
                match jobs.recv() {
                    Ok(JobBox(job)) => Some(job),
                    Err(_) => return,
                }
            };
            match job {
                Some(Job::Place(text)) => place = Some(text),
                Some(Job::Close) => {
                    // The files are closed before the folder goes (Windows cannot remove a
                    // folder with open files).
                    drop(journal);
                    drop(lock);
                    if let Err(e) = std::fs::remove_dir_all(self.dir) {
                        self.report(format!("cannot remove {}: {e}", self.dir.display()));
                    }
                    return;
                }
                Some(job) => self.handle(job, &mut journal),
                None => {}
            }
            let due = place_written.is_none_or(|at| at.elapsed() >= PLACE_EVERY);
            if due && let Some(text) = place.take() {
                self.write_place(Some(&text));
                place_written = Some(Instant::now());
            }
        }
    }

    /// Writes the place file.
    fn write_place(&self, text: Option<&str>) {
        if let Some(text) = text
            && let Err(e) = write_atomic(self.dir, PLACE, text.as_bytes())
        {
            self.report(format!("recovery journal: cannot write the place: {e}"));
        }
    }

    /// Carries out `job` (anything but a place or the close, which [`Writer::run`] does).
    fn handle(&self, job: Job, journal: &mut File) {
        match job {
            Job::Append(lines) => {
                let written = journal
                    .write_all(lines.as_bytes())
                    .and_then(|()| journal.sync_data());
                match written {
                    Ok(()) => {
                        let count = lines.matches('\n').count();
                        self.written.fetch_add(count, Ordering::Release);
                    }
                    Err(e) => self.report(format!("recovery journal: cannot write: {e}")),
                }
            }
            Job::Snapshot { song, entries } => {
                if let Err(e) = write_snapshot(self.dir, &song, entries) {
                    self.report(format!("recovery snapshot: {e}"));
                }
            }
            Job::Source(path) => {
                // Just saved there: what the file holds now is this document's.
                let known_file = super::read_score(&path)
                    .map_or_else(|_| String::new(), |bytes| checksum(&bytes));
                let meta = meta_text(Some(&path), &known_file);
                if let Err(e) = write_atomic(self.dir, META, meta.as_bytes()) {
                    self.report(format!("recovery journal: cannot write the metadata: {e}"));
                }
            }
            Job::Place(_) | Job::Close => {}
        }
    }
}

/// Writes the snapshot song, then the file saying how many entries it includes and its
/// checksum (so a snapshot from before a crash between the two renames is detected).
fn write_snapshot(dir: &Path, song: &Song, entries: usize) -> Result<(), String> {
    // With its sounds, mixer and linked media, which lie beside Guitar Pro's data.
    let (song, _) = for_saving(song.clone());
    let bytes = export_to_bytes(&song, FileFormat::Gp).map_err(|e| e.to_string())?;
    write_atomic(dir, SNAPSHOT_SONG, &bytes).map_err(|e| e.to_string())?;
    let info = format!("entries={entries}\nchecksum={}\n", checksum(&bytes));
    write_atomic(dir, SNAPSHOT_INFO, info.as_bytes()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stalled_writer() -> (Journal, Receiver<JobBox>) {
        let (jobs, receiver) = mpsc::sync_channel(1);
        let journal = Journal {
            dir: PathBuf::new(),
            jobs: Some(jobs),
            thread: None,
            error: Arc::default(),
            pending: String::new(),
            pending_source: None,
            overflowed: false,
            written: Arc::default(),
            entries: 0,
            snapshot_entries: 0,
            last_snapshot: Instant::now(),
            options: RecoveryOptions::default(),
            place: String::new(),
        };
        (journal, receiver)
    }

    #[test]
    fn overflow_reports_the_gap_and_preserves_a_replayable_prefix() {
        let (mut journal, _receiver) = stalled_writer();
        assert!(journal.append("first\n"));
        assert!(!journal.append(&"x".repeat(MAX_PENDING)));
        assert!(journal.error().is_some());
        assert!(!journal.append("later\n"));
        assert_eq!(journal.pending, "first\n");
    }

    #[test]
    fn the_last_edit_recovers_after_a_full_queue_and_an_idle_frame() {
        use gscore_edit::{Command, TabEditor};
        use gscore_model::TrackIndex;

        let root = Journal::folder(&std::env::temp_dir());
        let mut editor = TabEditor::new(Song::new_score().unwrap(), TrackIndex::new(0));
        let bytes = export_to_bytes(editor.song(), FileFormat::Gp).unwrap();
        let (mut journal, receiver) = stalled_writer();
        journal.dir = Journal::folder(&root);
        let (lock, mut file) = Journal::initialize(&journal.dir, None, &bytes, "", None).unwrap();
        let mut write_next = |journal: &Journal| {
            let writer = Writer {
                dir: &journal.dir,
                error: &journal.error,
                written: &journal.written,
            };
            writer.handle(receiver.try_recv().unwrap().0, &mut file);
        };
        // The first edit fills the single slot. The second must wait for an idle flush.
        for tempo in [137, 151] {
            editor.replay(Command::SetTempo { tempo }).unwrap();
            journal.record(&editor.take_applied(), editor.song());
        }
        assert!(journal.needs_flush());
        write_next(&journal);
        journal.record(&[], editor.song());
        assert!(!journal.needs_flush());
        write_next(&journal);
        assert_eq!(journal.written(), 2);
        assert!(journal.error().is_none());
        drop(file);
        drop(lock);
        drop(journal);

        let sessions = crate::find_sessions(&root);
        assert_eq!(sessions.len(), 1);
        let mut restored = crate::recover(sessions.first().unwrap()).unwrap();
        assert_eq!((restored.replayed, restored.lost), (2, 0));
        assert_eq!(restored.editor.song().tempo(), 151);
        restored.editor.undo().unwrap();
        assert_eq!(restored.editor.song().tempo(), 137);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn idle_record_retries_the_last_batch_in_order() {
        let (mut journal, receiver) = stalled_writer();
        let song = Song::new_score().unwrap();
        journal.place("busy");
        journal.saved(Path::new("new.gp"));
        assert!(journal.needs_flush());
        assert!(matches!(receiver.try_recv(), Ok(JobBox(Job::Place(_)))));
        journal.record(&[], &song);
        assert!(matches!(receiver.try_recv(), Ok(JobBox(Job::Append(_)))));
        journal.record(&[], &song);
        assert!(matches!(receiver.try_recv(), Ok(JobBox(Job::Source(_)))));
        assert!(!journal.needs_flush());
    }
}
