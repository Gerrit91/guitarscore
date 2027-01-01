//! Finding the recovery folders a crash left behind, and restoring a document from one.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gscore_edit::{Command, Recorded, TabEditor};
use gscore_io::{FileFormat, detect_format, import_guitar_pro_from_bytes};
use gscore_model::{Song, TrackIndex};
use gscore_sound_state::state::for_editing;

use super::{
    BASE, FolderLock, JOURNAL, LOCK, MADE_FROM, MADE_FROM_NAMES, META, PLACE, PLACE_MAX, SAVED,
    SNAPSHOT_INFO, SNAPSHOT_SONG, checksum, journal_entries,
};

/// How old a recovery folder without its metadata must be to count as left half made by a
/// crash; a younger one is a journal still being created.
const HALF_MADE_STALE: Duration = Duration::from_secs(10 * 60);

/// A document that was not closed normally and has edits to recover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundSession {
    /// The recovery folder.
    pub dir: PathBuf,
    /// The file the document came from, if it had one.
    pub source: Option<PathBuf>,
    /// How many undo steps the document is away from where it was opened or last saved, as
    /// the user's own change history counts them. 0 when they are not known (a damaged
    /// journal), or when every change was undone again.
    pub changes: usize,
    /// When the journal was last written.
    pub modified: Option<SystemTime>,
}

/// A recovered document.
#[derive(Debug)]
pub struct Recovered {
    /// The editor with the song and its undo history (from the journal; only since the
    /// snapshot if the snapshot had to be used). Its applied commands are not taken yet:
    /// record them in the new document's journal.
    pub editor: TabEditor,
    /// The file the document came from, if it had one.
    pub source: Option<PathBuf>,
    /// The format of that file (decides whether Save writes in place).
    pub format: FileFormat,
    /// The bytes the editor's commands apply to: the new journal's base.
    pub base: Vec<u8>,
    /// Journal entries replayed.
    pub replayed: usize,
    /// Journal entries that could not be used (damaged at the end, or failing to replay).
    pub lost: usize,
    /// Whether the snapshot was the starting point (the undo history before it is gone).
    pub from_snapshot: bool,
    /// Where the user was, as the app recorded it ([`super::Journal::place`]), if it was
    /// recorded and is readable. The app checks it against the song: it may name a place
    /// the replayed song no longer has.
    pub place: Option<String>,
    /// The checksum of the source file as the document last read or saved it.
    pub(super) known_file: String,
}

impl Recovered {
    /// Whether the source file holds something else now than the document last read or
    /// saved there. An unreadable file counts as changed, a missing one does not. Reads the
    /// file: call it off the UI thread.
    pub fn file_changed(&self) -> bool {
        self.source
            .as_deref()
            .is_some_and(|path| match super::read_score(path) {
                Ok(bytes) => checksum(&bytes) != self.known_file,
                Err(crate::OpenError::Read { source, .. }) => {
                    source.kind() != std::io::ErrorKind::NotFound
                }
                Err(_) => true,
            })
    }
}

/// Recovery folders in `root` that no running GuitarScore holds and that have edits to
/// recover, newest first. Folders with nothing to recover (closed right after a save) are
/// removed; one whose journal cannot be read now is kept for a later start, and one whose
/// journal is damaged before the snapshot's entries is recovered from the snapshot. A
/// missing `root` has none.
pub fn find_sessions(root: &Path) -> Vec<FoundSession> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<FoundSession> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|dir| dir.is_dir())
        // A journal writes its metadata only once it holds the lock. Without it, the folder
        // may be a journal being created right now (a file opened at the app's start, while
        // this search runs): checking or taking its lock would race with it.
        .filter(|dir| dir.join(META).exists() || half_made_long_ago(dir))
        .filter_map(|dir| {
            // Held by a running GuitarScore (or unreadable): not ours to touch.
            let _lock = lock(&dir)?;
            let (entries, _) = match read_journal(&dir) {
                Ok(journal) => journal,
                Err(error) => {
                    // A disk or permission problem, maybe passing: the folder may hold the
                    // only copy of the work, so it stays for the next start.
                    log::warn!(
                        target: "gscore_session::recovery",
                        "cannot read the journal in {}, kept: {error}",
                        dir.display()
                    );
                    return None;
                }
            };
            let since_save = edits_since_save(&entries);
            // A missing journal or a cut exactly between entries also
            // leaves a valid prefix. Check the snapshot even in that case.
            let ahead = snapshot_info(&dir).is_some_and(|(covered, _)| covered > entries.len());
            let changes = if ahead {
                0
            } else {
                let first = entries.len().saturating_sub(since_save);
                undo_steps(entries.get(first..).unwrap_or_default())
            };
            // Not `changes`: with everything undone there is still something to redo.
            let restored =
                entries.is_empty() && dir.join(super::RESTORED).try_exists().unwrap_or(true);
            if since_save == 0 && !ahead && !restored {
                let _ = std::fs::remove_dir_all(&dir);
                return None;
            }
            let modified = std::fs::metadata(dir.join(JOURNAL))
                .and_then(|m| m.modified())
                .ok();
            Some(FoundSession {
                source: read_source(&dir),
                dir,
                changes,
                modified,
            })
        })
        .collect();
    found.sort_by_key(|session| std::cmp::Reverse(session.modified));
    log::info!(
        target: "gscore_session::recovery",
        "{} recoverable session(s) in {}",
        found.len(),
        root.display()
    );
    found
}

/// Restores the document of `session`: the journal replayed on the file as it was
/// opened, or, if that fails, on the last snapshot. Whichever recovers more is used.
pub fn recover(session: &FoundSession) -> Result<Recovered, String> {
    recover_with(session, for_editing)
}

/// As [`recover`], for an app that prepares a song it opened with `prepare` before it can
/// be edited: the edits are replayed on the same song they were made on.
pub fn recover_with(
    session: &FoundSession,
    prepare: impl Fn(Song) -> Song,
) -> Result<Recovered, String> {
    let dir = &session.dir;
    let _lock = lock(dir)
        .ok_or_else(|| format!("{} is in use by another GuitarScore window", dir.display()))?;
    let base = super::read_score(&dir.join(BASE))
        .map_err(|e| format!("cannot read the recovery base in {}: {e}", dir.display()));
    let source = read_source(dir);
    // The format decides whether Save writes in place. If the base is damaged, the file
    // name tells; failing that, a format that makes Save ask for a file (Save As).
    // The base of a MIDI or MusicXML file is the song made of it, which must not be saved
    // over that file.
    let made_from = read_meta(dir, MADE_FROM);
    let mut names = MADE_FROM_NAMES.iter();
    let made_from = names.find(|(_, name)| made_from.as_deref() == Some(*name));
    let format = made_from
        .map(|(format, _)| *format)
        .or_else(|| detect_format(base.as_ref().ok()?).ok())
        .or_else(|| source.as_deref().and_then(format_of_name))
        .unwrap_or(FileFormat::Gpx);
    let (entries, damaged) = read_journal(dir)
        .map_err(|e| format!("cannot read the journal in {}: {e}", dir.display()))?;
    let snapshot = read_snapshot(dir);
    let snapshot_ahead = snapshot
        .as_ref()
        .is_some_and(|(_, covered)| *covered > entries.len());
    let commands: Vec<&String> = entries.iter().filter(|e| e.as_str() != SAVED).collect();
    let damaged_count = usize::from(damaged);

    let known_file = read_meta(dir, "checksum=").unwrap_or_else(|| {
        base.as_ref()
            .map_or_else(|_| String::new(), |bytes| checksum(bytes))
    });
    let from_base = base.and_then(|bytes| {
        replay(&bytes, &prepare, &commands).map(|(editor, count)| (editor, count, bytes))
    });
    let from_snapshot = snapshot.map(|(bytes, covered)| {
        // Entries before the snapshot are in it; count only the commands after.
        let skip = entries
            .iter()
            .take(covered)
            .filter(|e| e.as_str() != SAVED)
            .count();
        let rest: Vec<&String> = commands.iter().skip(skip).copied().collect();
        (replay(&bytes, &prepare, &rest), bytes, skip)
    });

    let total = commands.len();
    let document = |editor, base, replayed: usize, from_snapshot| Recovered {
        editor,
        source: source.clone(),
        format,
        base,
        replayed,
        lost: total.saturating_sub(replayed).saturating_add(damaged_count),
        from_snapshot,
        place: read_place(dir),
        known_file: known_file.clone(),
    };
    let recovered = match (from_base, from_snapshot) {
        (Ok((editor, replayed, base)), _) if replayed == total && !snapshot_ahead => {
            Ok(document(editor, base, replayed, false))
        }
        (base_result, Some((Ok((editor, replayed)), bytes, skip)))
            if snapshot_ahead
                || base_result.as_ref().map_or(true, |(_, from_base, _)| {
                    skip.saturating_add(replayed) > *from_base
                }) =>
        {
            Ok(document(editor, bytes, skip.saturating_add(replayed), true))
        }
        (Ok((editor, replayed, base)), _) => Ok(document(editor, base, replayed, false)),
        (Err(error), _) => Err(error),
    };
    match &recovered {
        Ok(recovered) => log::info!(
            target: "gscore_session::recovery",
            "recovered {}: {} journal entry(s) replayed, {} lost, {}",
            recovered
                .source
                .as_ref()
                .map_or_else(|| "a new song".to_owned(), |path| path.display().to_string()),
            recovered.replayed,
            recovered.lost,
            if recovered.from_snapshot {
                "from the snapshot"
            } else {
                "from the base"
            }
        ),
        Err(error) => log::warn!(
            target: "gscore_session::recovery",
            "cannot recover {}: {error}",
            dir.display()
        ),
    }
    recovered
}

/// Removes the recovery folder of `session` (after it was recovered into a new journal,
/// or when the user does not want it). Refused while another GuitarScore holds it.
pub fn discard(session: &FoundSession) -> Result<(), String> {
    let lock = lock(&session.dir).ok_or_else(|| {
        format!(
            "{} is in use by another GuitarScore window",
            session.dir.display()
        )
    })?;
    drop(lock);
    std::fs::remove_dir_all(&session.dir).map_err(|e| {
        let problem = format!("cannot remove {}: {e}", session.dir.display());
        log::warn!(target: "gscore_session::recovery", "{problem}");
        problem
    })?;
    log::info!(
        target: "gscore_session::recovery",
        "discarded the recovery folder {}",
        session.dir.display()
    );
    Ok(())
}

/// Whether `dir` (without its metadata) was last changed long ago: left half made by a
/// crash while its journal was created. Unknown times count as recent.
fn half_made_long_ago(dir: &Path) -> bool {
    std::fs::metadata(dir)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.elapsed().ok())
        .is_some_and(|age| age >= HALF_MADE_STALE)
}

/// The folder's lock, if no running GuitarScore holds it. A folder without a lock file
/// (a crash before it was created) counts as free.
fn lock(dir: &Path) -> Option<Option<FolderLock>> {
    let path = dir.join(LOCK);
    let file = match File::options().read(true).write(true).open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(None),
        Err(_) => return None,
    };
    match file.try_lock() {
        Ok(()) => Some(Some(FolderLock(file))),
        Err(TryLockError::WouldBlock) => None,
        // A failed lock cannot tell us whether another writer is active.
        Err(TryLockError::Error(_)) => None,
    }
}

/// The journal's entries, and whether its end was damaged; an error when it cannot be read
/// (which is not the same as a journal with nothing in it). A missing journal has nothing.
fn read_journal(dir: &Path) -> std::io::Result<(Vec<String>, bool)> {
    match std::fs::read(dir.join(JOURNAL)) {
        Ok(bytes) => Ok(journal_entries(&String::from_utf8_lossy(&bytes))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok((Vec::new(), false)),
        Err(error) => Err(error),
    }
}

/// Commands after the last save.
fn edits_since_save(entries: &[String]) -> usize {
    entries
        .iter()
        .rev()
        .take_while(|entry| entry.as_str() != SAVED)
        .count()
}

/// How many undo steps lie between the song before `entries` and the song after them: the
/// steps undone there that were made before, and those made since that still stand. The parts
/// of one drag are one step.
fn undo_steps(entries: &[String]) -> usize {
    // Steps on the undo history more than before the entries, and the fewest there were when
    // something was edited: from there on it is another song.
    let (mut now, mut fork) = (0_i64, 0_i64);
    for entry in entries {
        match Recorded::parse(entry) {
            Ok(Some(entry)) => match entry.command {
                Command::Undo => now = now.saturating_sub(1),
                Command::Redo => now = now.saturating_add(1),
                // The rest of a drag; the first of these entries may be one, too.
                _ if entry.merged && now > fork => {}
                _ => {
                    fork = fork.min(now);
                    now = now.saturating_add(1);
                }
            },
            // Nothing after it is replayed either.
            _ => break,
        }
    }
    let common = fork.min(now);
    let steps = now.saturating_sub(common).saturating_sub(common);
    usize::try_from(steps).unwrap_or(0)
}

/// The recorded place, if there is one of a sane size in UTF-8.
fn read_place(dir: &Path) -> Option<String> {
    let bytes = std::fs::read(dir.join(PLACE)).ok()?;
    if bytes.len() > PLACE_MAX {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// The file the document came from, from the metadata.
fn read_source(dir: &Path) -> Option<PathBuf> {
    read_meta(dir, "source=").map(PathBuf::from)
}

/// What the metadata has under `key`, if anything.
fn read_meta(dir: &Path, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(META)).ok()?;
    text.lines()
        .find_map(|line| line.strip_prefix(key))
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

/// Discovery needs only the entry count, without reading every score.
fn snapshot_info(dir: &Path) -> Option<(usize, String)> {
    let info = std::fs::read_to_string(dir.join(SNAPSHOT_INFO)).ok()?;
    let value = |key: &str| {
        info.lines()
            .find_map(|line| line.strip_prefix(key))
            .map(str::to_owned)
    };
    let covered: usize = value("entries=")?.parse().ok()?;
    Some((covered, value("checksum=")?))
}

/// The snapshot's bytes and how many journal entries it includes, if it is whole.
fn read_snapshot(dir: &Path) -> Option<(Vec<u8>, usize)> {
    let (covered, expected) = snapshot_info(dir)?;
    let bytes = super::read_score(&dir.join(SNAPSHOT_SONG)).ok()?;
    (checksum(&bytes) == expected).then_some((bytes, covered))
}

/// An editor for the song in `bytes` with `commands` replayed, and how many replayed. A
/// command that does not parse or apply ends the replay (later ones depend on it).
fn replay(
    bytes: &[u8],
    prepare: impl Fn(Song) -> Song,
    commands: &[&String],
) -> Result<(TabEditor, usize), String> {
    let song = import_guitar_pro_from_bytes(bytes)
        .map_err(|e| format!("cannot read the recovery base: {e}"))?
        .song;
    let mut editor = TabEditor::new(prepare(song), TrackIndex::new(0));
    let mut replayed = 0_usize;
    for line in commands {
        let Ok(Some(entry)) = Recorded::parse(line) else {
            break;
        };
        if editor.replay(entry).is_err() {
            break;
        }
        replayed = replayed.saturating_add(1);
    }
    Ok((editor, replayed))
}

/// The format a file name's extension stands for.
fn format_of_name(path: &Path) -> Option<FileFormat> {
    let extension = path.extension()?.to_string_lossy().to_ascii_lowercase();
    [
        FileFormat::Gp,
        FileFormat::Gpx,
        FileFormat::Gp5,
        FileFormat::Gp4,
        FileFormat::Gp3,
    ]
    .into_iter()
    .find(|format| format.extension() == extension)
}

#[cfg(test)]
mod tests {
    use super::undo_steps;

    /// The number the user is told is the one of their change history: a drag is one change
    /// however many steps it was written in, and undone changes are none.
    #[test]
    fn a_drag_is_one_change_and_an_undone_one_none() {
        let count = |entries: &[&str]| {
            let entries: Vec<String> = entries.iter().map(|entry| (*entry).to_owned()).collect();
            undo_steps(&entries)
        };
        let (edit, part) = (
            "set_track_volume track=1 volume=20",
            "merge set_track_volume track=1 volume=21",
        );
        assert_eq!(count(&[]), 0);
        assert_eq!(count(&[edit]), 1);
        assert_eq!(count(&[edit, part, part, part, edit, part]), 2);
        assert_eq!(count(&[edit, edit, "undo"]), 1);
        assert_eq!(count(&[edit, edit, "undo", "redo"]), 2);
        assert_eq!(count(&[edit, "undo"]), 0);
        // What was undone was made before the last save.
        assert_eq!(count(&["undo", "undo"]), 2);
        assert_eq!(count(&["undo", "redo"]), 0);
        assert_eq!(count(&["undo", edit, part]), 2);
        assert_eq!(count(&["undo", "undo", edit, "undo"]), 2);
    }
}
