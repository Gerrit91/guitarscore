//! Check the backup destination before replacing a score. A score path may
//! intentionally be a link, but the generated backup name must never redirect a write.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::{Backup, SaveError, backup_path};

/// Keep the CLI's first copy or refresh the desktop's last foreign copy.
pub(super) fn prepare(path: &Path, policy: Backup) -> Result<Option<PathBuf>, SaveError> {
    if policy == Backup::Never {
        return Ok(None);
    }
    match fs::metadata(path) {
        Ok(meta) if !meta.is_file() => return Ok(None),
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(SaveError::Io {
                what: format!("cannot check {} before backing it up", path.display()),
                source,
            });
        }
    }
    let backup = backup_path(path)?;
    // The CLI can skip reading the score when its first backup already exists.
    if policy == Backup::FirstOverwrite && existing_backup(&backup)? {
        return Ok(None);
    }
    let bytes = read_to_back_up(path)?;
    if policy == Backup::OtherProgram {
        if gscore_io::written_by_guitarscore(&bytes) {
            return Ok(None);
        }
        existing_backup(&backup)?;
    }
    craft_atomic::atomic_write(&backup, &bytes).map_err(|source| SaveError::Io {
        what: format!("cannot back up {} to {}", path.display(), backup.display()),
        source,
    })?;
    Ok(Some(backup))
}

/// A directory cannot stand in for a backup. The atomic writer follows symlinks,
/// so reject those too, including a dangling link.
fn existing_backup(backup: &Path) -> Result<bool, SaveError> {
    match fs::symlink_metadata(backup) {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(SaveError::Io {
            what: format!(
                "{} must be a regular backup file. Move it aside or save under another name",
                backup.display()
            ),
            source: ErrorKind::InvalidInput.into(),
        }),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(source) => Err(SaveError::Io {
            what: format!("cannot check the backup {}", backup.display()),
            source,
        }),
    }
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
        source: ErrorKind::FileTooLarge.into(),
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
