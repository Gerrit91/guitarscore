//! Saving a song to a file without risking the user's work (AGENTS.md "Saving").
//!
//! The order matters:
//! 1. Only formats whose round trips pass may be written ([`SAVE_FORMATS`]).
//! 2. The song is serialized and read back in memory; anything the format would lose is
//!    refused unless the caller allows it ([`SaveOptions::allow_losses`]). Nothing has
//!    touched the disk yet.
//! 3. An existing file may be copied to `<name>.bak` first, by the caller's [`Backup`] rule:
//!    [`Backup::FirstOverwrite`] (the command-line tool) copies it the first time it is
//!    overwritten and keeps that backup as it is; [`Backup::OtherProgram`] (the desktop app)
//!    copies it only when GuitarScore did not write it last (its `.gp` archive has no
//!    GuitarScore mark: a Guitar Pro save, say), replacing an older backup, so the version
//!    the other program wrote can be opened there again. A file GuitarScore keeps gets no
//!    backup beside it. [`Backup::Never`] copies nothing (version control keeps the
//!    previous version).
//! 4. `craft-atomic` writes the bytes to a temporary file next to the target, flushes it,
//!    renames it over the target and flushes the directory. A Windows rename that a
//!    scanner or indexer holds is waited out; a symbolic link is written through, keeping
//!    the link; the file's permissions and (on macOS) its extended attributes are kept;
//!    macOS uses `F_FULLFSYNC`.
//! 5. The saved file is read back from disk and compared with the bytes written.
//!
//! A failure before the rename leaves the target untouched and removes the temporary file.

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use gscore_io::{FileFormat, IoError, export_to_bytes, import_guitar_pro_from_bytes};
use gscore_model::{Difference, Song, differences, gp7_format_losses, settings_differences};

/// Formats that can be saved. Others are refused until their round trips pass (see
/// `docs/gaps.md`).
pub const SAVE_FORMATS: &[FileFormat] = &[FileFormat::Gp];

/// How to save.
#[derive(Debug, Clone, Copy)]
pub struct SaveOptions {
    /// The format to write.
    pub format: FileFormat,
    /// Save even if the format cannot keep everything; the losses are reported.
    pub allow_losses: bool,
}

/// What a successful save did.
#[derive(Debug, Clone)]
pub struct SaveReport {
    /// The file that was written.
    pub path: PathBuf,
    /// The backup created by this save, if it was the first time `path` was overwritten.
    pub backup: Option<PathBuf>,
    /// What was knowingly accepted: the format's own limits, and (only with
    /// [`SaveOptions::allow_losses`]) any read-back differences the user chose to write
    /// anyway.
    pub losses: Vec<Difference>,
}

/// Why a save did not happen or could not be confirmed.
#[derive(Debug)]
pub enum SaveError {
    /// The format cannot be saved yet.
    UnsupportedFormat(FileFormat),
    /// Serializing the song failed.
    Export(IoError),
    /// The written bytes could not be read back.
    Reread(IoError),
    /// The format has no place for these details (a known limit of the format); nothing
    /// was written. What was written would read back differently is
    /// [`SaveError::ReadBackDifferences`].
    Losses(Vec<Difference>),
    /// The file written from the song would read back differently: a defect in the writer
    /// or the reader, not a limit of the format. Nothing was written.
    ReadBackDifferences(Vec<Difference>),
    /// A file system operation failed.
    Io {
        /// What was being done, with the path.
        what: String,
        /// The underlying error.
        source: std::io::Error,
    },
    /// The file on disk is not what was written. The target was already replaced; the
    /// backup (if any) still holds the previous version.
    Verification {
        /// The saved file.
        path: PathBuf,
        /// The backup of the previous version, if one exists.
        backup: Option<PathBuf>,
    },
}

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SaveError::UnsupportedFormat(format) => write!(
                f,
                "saving as {format} is not supported yet (supported: {})",
                SAVE_FORMATS
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            SaveError::Export(e) => write!(f, "the song could not be written: {e}"),
            SaveError::Reread(e) => write!(f, "the written song could not be read back: {e}"),
            SaveError::Losses(diffs) => write!(
                f,
                "the format cannot keep everything ({} difference(s)); nothing was written",
                diffs.len()
            ),
            SaveError::ReadBackDifferences(diffs) => write!(
                f,
                "the saved file would differ from the song ({} difference(s)); nothing was \
                 written",
                diffs.len()
            ),
            SaveError::Io { what, source } => write!(f, "{what}: {source}"),
            SaveError::Verification { path, backup } => {
                write!(
                    f,
                    "{} does not contain what was written; check the disk",
                    path.display()
                )?;
                match backup {
                    Some(backup) => write!(f, " (the previous version is in {})", backup.display()),
                    None => Ok(()),
                }
            }
        }
    }
}

impl std::error::Error for SaveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            SaveError::Export(e) | SaveError::Reread(e) => Some(e),
            SaveError::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// When a save copies the file it overwrites to `<name>.bak`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backup {
    /// The first time an existing file is overwritten; an existing backup is kept as it
    /// is, so it holds the original (the command-line tool).
    FirstOverwrite,
    /// Whenever the existing file was not written by GuitarScore (no GuitarScore mark in
    /// its archive), replacing an older backup: the backup holds the version another
    /// program wrote last, and a file GuitarScore keeps gets none (the desktop app).
    OtherProgram,
    /// Never: version control already keeps the previous version, and the file is a
    /// temporary one it hands over (`gscore-cli merge --no-backup` as git's merge driver),
    /// so a backup beside it would only be left behind in the working copy.
    Never,
}

/// Saves `song` to `path`, backing up an overwritten file the first time
/// ([`Backup::FirstOverwrite`]; see the module docs for the steps).
pub fn save(song: &Song, path: &Path, options: SaveOptions) -> Result<SaveReport, SaveError> {
    save_with_backup(song, path, options, Backup::FirstOverwrite)
}

/// Saves `song` to `path` with the `backup` rule (see the module docs for the steps).
pub fn save_with_backup(
    song: &Song,
    path: &Path,
    options: SaveOptions,
    backup: Backup,
) -> Result<SaveReport, SaveError> {
    log::info!(
        target: "gscore_session::save",
        "saving {} as {} ({} track(s), {} measure(s))",
        path.display(),
        options.format,
        song.track_count(),
        song.measure_count()
    );
    let (bytes, losses) = save_bytes(song, options)?;
    let backup = match backup {
        Backup::FirstOverwrite => back_up_once(path),
        Backup::OtherProgram => back_up_other_program(path),
        Backup::Never => Ok(None),
    }
    .inspect_err(|error| {
        log::warn!(
            target: "gscore_session::save",
            "cannot back up {}: {error}",
            path.display()
        );
    })?;
    if let Some(backup) = &backup {
        log::info!(
            target: "gscore_session::save",
            "kept the previous {} as {}",
            path.display(),
            backup.display()
        );
    }
    // The previous version is copied first, so a failure here still leaves everything as
    // it was (and a failed write only leaves a backup equal to the target).
    craft_atomic::atomic_write(path, &bytes).map_err(|source| {
        log::error!(
            target: "gscore_session::save",
            "cannot write {}: {source}",
            path.display()
        );
        SaveError::Io {
            what: "the file could not be written".to_owned(),
            source,
        }
    })?;

    let on_disk = fs::read(path).map_err(|source| {
        log::error!(
            target: "gscore_session::save",
            "cannot read back {}: {source}",
            path.display()
        );
        SaveError::Io {
            what: format!("cannot read back {}", path.display()),
            source,
        }
    })?;
    if on_disk != bytes {
        log::error!(
            target: "gscore_session::save",
            "{} does not contain what was written (backup: {})",
            path.display(),
            backup
                .as_ref()
                .map_or_else(|| "none".to_owned(), |path| path.display().to_string())
        );
        return Err(SaveError::Verification {
            path: path.to_path_buf(),
            backup,
        });
    }
    log::info!(
        target: "gscore_session::save",
        "saved {} ({} bytes)",
        path.display(),
        bytes.len()
    );
    Ok(SaveReport {
        path: path.to_path_buf(),
        backup,
        losses,
    })
}

/// The steps of a save that do not touch the disk: serialize, read back and compare, and
/// refuse or report losses. Returns the bytes to write (or download, in a browser) and what
/// the format could not keep.
pub fn save_bytes(
    song: &Song,
    options: SaveOptions,
) -> Result<(Vec<u8>, Vec<Difference>), SaveError> {
    if !SAVE_FORMATS.contains(&options.format) {
        log::warn!(
            target: "gscore_session::save",
            "{} cannot be written yet",
            options.format
        );
        return Err(SaveError::UnsupportedFormat(options.format));
    }
    let bytes = export_to_bytes(song, options.format).map_err(|error| {
        log::warn!(
            target: "gscore_session::save",
            "the song could not be written as {}: {error}",
            options.format
        );
        SaveError::Export(error)
    })?;
    let reread = import_guitar_pro_from_bytes(&bytes).map_err(|error| {
        log::warn!(
            target: "gscore_session::save",
            "the written song could not be read back: {error}"
        );
        SaveError::Reread(error)
    })?;
    let mut differing = differences(song, &reread.song);
    // Color, mute, solo, volume, pan and the program are not part of the musical
    // comparison; the format must keep them too, or the user is told before writing.
    differing.extend(settings_differences(song, &reread.song));
    // A format's own limits are not the writer's fault; everything else is a defect in
    // the write/read round trip (and the dialogs must not call it a format limit).
    let known = known_losses(song, options.format);
    let read_back: Vec<Difference> = differing
        .into_iter()
        .filter(|difference| !known.contains(difference))
        .collect();
    if !read_back.is_empty() && !options.allow_losses {
        log::warn!(
            target: "gscore_session::save",
            "{} would read back {} difference(s); nothing was written",
            options.format,
            read_back.len()
        );
        return Err(SaveError::ReadBackDifferences(read_back));
    }
    if !known.is_empty() && !options.allow_losses {
        log::warn!(
            target: "gscore_session::save",
            "{} cannot keep {} known difference(s); nothing was written",
            options.format,
            known.len()
        );
        return Err(SaveError::Losses(known));
    }
    let losses: Vec<Difference> = known.into_iter().chain(read_back).collect();
    if !losses.is_empty() {
        log::warn!(
            target: "gscore_session::save",
            "{} loses {} difference(s) of the song",
            options.format,
            losses.len()
        );
    }
    log::debug!(
        target: "gscore_session::save",
        "{}: {} bytes",
        options.format,
        bytes.len()
    );
    Ok((bytes, losses))
}

/// Details of `song` that `format` has no place for, whatever the writer does, as the
/// differences the save reads back with. Guitar Pro 7 keeps every field GuitarScore writes
/// (its own state travels in the song's notes) except what GP3-5 store per note and GP7
/// per beat ([`gp7_format_losses`]); any other difference after a save is a defect in the
/// write/read round trip, not a format limit.
fn known_losses(song: &Song, format: FileFormat) -> Vec<Difference> {
    match format {
        FileFormat::Gp => gp7_format_losses(song),
        _ => Vec::new(),
    }
}

/// The backup path of `path`: the file name with `.bak` appended (`song.gp.bak`).
pub fn backup_path(path: &Path) -> Result<PathBuf, SaveError> {
    sibling(path, |name| {
        let mut backup = name.to_os_string();
        backup.push(".bak");
        backup
    })
}

/// A file in the same directory as `path`, named by `rename` from `path`'s file name.
pub(crate) fn sibling(
    path: &Path,
    rename: impl FnOnce(&std::ffi::OsStr) -> OsString,
) -> Result<PathBuf, SaveError> {
    let name = path.file_name().ok_or_else(|| SaveError::Io {
        what: format!("{} is not a file path", path.display()),
        source: std::io::Error::from(std::io::ErrorKind::InvalidInput),
    })?;
    Ok(path.with_file_name(rename(name)))
}

/// Copies an existing `path` to its backup when GuitarScore did not write it last,
/// replacing an older backup. Returns the backup it wrote.
fn back_up_other_program(path: &Path) -> Result<Option<PathBuf>, SaveError> {
    if !path.is_file() {
        return Ok(None);
    }
    let bytes = read_to_back_up(path)?;
    if gscore_io::written_by_guitarscore(&bytes) {
        return Ok(None);
    }
    let backup = backup_path(path)?;
    craft_atomic::atomic_write(&backup, &bytes).map_err(|source| SaveError::Io {
        what: format!("cannot back up {} to {}", path.display(), backup.display()),
        source,
    })?;
    Ok(Some(backup))
}

/// The bytes of `path`, to back it up: at most [`gscore_io::MAX_INPUT_BYTES`] (the most
/// any song file may have), checked before and while reading, so a huge file (or one
/// growing meanwhile) is refused rather than read whole into memory. Nothing is
/// overwritten then: the file cannot be backed up.
fn read_to_back_up(path: &Path) -> Result<Vec<u8>, SaveError> {
    use std::io::Read as _;

    let limit = u64::try_from(gscore_io::MAX_INPUT_BYTES).unwrap_or(u64::MAX);
    let read_error = |source| SaveError::Io {
        what: format!("cannot read {} to back it up", path.display()),
        source,
    };
    let too_large = || SaveError::Io {
        what: format!(
            "{} is larger than a song file may be ({limit} bytes), so it cannot be backed \
             up before it is replaced; save under another name",
            path.display()
        ),
        source: std::io::Error::from(std::io::ErrorKind::FileTooLarge),
    };
    let file = fs::File::open(path).map_err(read_error)?;
    if file.metadata().map_err(read_error)?.len() > limit {
        return Err(too_large());
    }
    let mut bytes = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(read_error)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Copies an existing `path` to its backup, unless a backup already exists (the
/// command-line tool's rule). Returns the
/// backup it created.
fn back_up_once(path: &Path) -> Result<Option<PathBuf>, SaveError> {
    if !path.is_file() {
        return Ok(None);
    }
    let backup = backup_path(path)?;
    if backup.exists() {
        return Ok(None);
    }
    // Through the atomic writer (synced, then renamed), as the file itself: a plain copy
    // is not synced, so after a power cut the new file could be there and the backup's
    // data not.
    let bytes = read_to_back_up(path)?;
    craft_atomic::atomic_write(&backup, &bytes).map_err(|source| SaveError::Io {
        what: format!("cannot back up {} to {}", path.display(), backup.display()),
        source,
    })?;
    Ok(Some(backup))
}
