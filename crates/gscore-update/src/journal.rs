//! The small file beside an install that says what a swap was doing, so the next start can
//! finish it, roll it back, or confirm the new build healthy.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::detect::Layout;
use crate::error::{Error, Result};

/// The journal version this build writes and reads.
pub(crate) const FORMAT: u32 = 1;
/// The most a journal may be (it lists files, not their bytes).
const MAX_JOURNAL_BYTES: u64 = 4 * 1024 * 1024;

/// Where a swap had got to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Staged and verified, not moved into place yet.
    Staged,
    /// The journal was written for the swap; the process may have died midway.
    Swapping,
    /// The new files are in place, waiting for the new build's first healthy start.
    Installed,
    /// The new build has run long enough; the old files may go.
    Healthy,
}

/// The install layout, in the journal's own words (independent of the code's enum shape).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutKind {
    /// An extracted folder.
    Directory,
    /// A single AppImage file.
    AppImage,
    /// A macOS `.app` bundle.
    MacBundle,
}

/// One file replaced by the update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalFile {
    /// Path relative to the install root (`guitarscore`, `licenses/…`).
    pub name: String,
    /// Its SHA-256 as staged, lowercase hex.
    pub sha256: String,
}

/// What a swap is doing, kept beside the install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Journal {
    /// [`FORMAT`].
    pub format: u32,
    /// Where the swap is.
    pub phase: Phase,
    /// The version being replaced.
    pub from: String,
    /// The version going in.
    pub to: String,
    /// Which kind of install.
    pub layout: LayoutKind,
    /// The folder or file being replaced.
    pub install: PathBuf,
    /// The folder holding the staged files (or the staged AppImage file).
    pub staging: PathBuf,
    /// The executable the new copy starts.
    pub entry: PathBuf,
    /// The files moved into place (for a bundle: every file in it).
    pub files: Vec<JournalFile>,
    /// How many times the new build has started without confirming itself healthy.
    pub boots: u32,
}

impl Journal {
    /// A new journal for `layout`, about to swap `from` for `to`.
    pub fn new(
        layout: &Layout,
        from: impl Into<String>,
        to: impl Into<String>,
        install: PathBuf,
        staging: PathBuf,
        entry: PathBuf,
        files: Vec<JournalFile>,
    ) -> Option<Self> {
        let layout = match layout {
            Layout::Directory { .. } => LayoutKind::Directory,
            Layout::AppImage { .. } => LayoutKind::AppImage,
            Layout::MacBundle { .. } => LayoutKind::MacBundle,
            Layout::PackageManaged { .. }
            | Layout::ReadOnly { .. }
            | Layout::SourceCheckout
            | Layout::NoHelper { .. }
            | Layout::Unknown => return None,
        };
        Some(Journal {
            format: FORMAT,
            phase: Phase::Staged,
            from: from.into(),
            to: to.into(),
            layout,
            install,
            staging,
            entry,
            files,
            boots: 0,
        })
    }
}

/// The journal's path for `layout`, beside the thing it replaces.
pub fn journal_path(layout: &Layout) -> Option<PathBuf> {
    match layout {
        Layout::Directory { root, .. } => Some(root.join(".guitarscore-update.json")),
        Layout::AppImage { file } => Some(sibling_with_suffix(file, ".update-journal.json")),
        Layout::MacBundle { bundle } => Some(sibling_with_suffix(bundle, ".update-journal.json")),
        Layout::PackageManaged { .. }
        | Layout::ReadOnly { .. }
        | Layout::SourceCheckout
        | Layout::NoHelper { .. }
        | Layout::Unknown => None,
    }
}

/// `path` with `suffix` appended to its file name (`GuitarScore.AppImage` →
/// `GuitarScore.AppImage.update-journal.json`).
fn sibling_with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(suffix);
    path.with_file_name(name)
}

/// Writes the journal atomically (a half-written one must never be read).
pub(crate) fn write(path: &Path, journal: &Journal) -> Result<()> {
    let json = serde_json::to_vec_pretty(journal).map_err(|error| {
        Error::Journal(format!("the update journal cannot be written: {error}"))
    })?;
    craft_atomic::atomic_write(path, &json)
        .map_err(|source| Error::io(format!("cannot write {}", path.display()), source))
}

/// Reads the journal, bounded and with a version check.
pub(crate) fn read(path: &Path) -> Result<Journal> {
    let bytes = std::fs::read(path)
        .map_err(|source| Error::io(format!("cannot read {}", path.display()), source))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_JOURNAL_BYTES {
        return Err(Error::Journal(format!(
            "{} is larger than an update journal can be",
            path.display()
        )));
    }
    let journal: Journal = serde_json::from_slice(&bytes).map_err(|error| {
        Error::Journal(format!(
            "{} is not an update journal: {error}",
            path.display()
        ))
    })?;
    if journal.format != FORMAT {
        return Err(Error::Journal(format!(
            "{} was written by another update format ({})",
            path.display(),
            journal.format
        )));
    }
    validate(&journal)?;
    Ok(journal)
}

/// Refuses a journal that could move a file outside the install tree or name an entry
/// somewhere else. The journal is local, but a swapped file must still be exactly the
/// file the release carries.
fn validate(journal: &Journal) -> Result<()> {
    if !journal.install.is_absolute() || !journal.staging.is_absolute() {
        return Err(Error::Journal(
            "the update journal does not name absolute paths".to_owned(),
        ));
    }
    let Some(parent) = journal.install.parent() else {
        return Err(Error::Journal(
            "the update journal's install has no folder".to_owned(),
        ));
    };
    if !journal.staging.starts_with(parent) {
        return Err(Error::Journal(
            "the staged update is not beside the install".to_owned(),
        ));
    }
    let entry_ok = match journal.layout {
        LayoutKind::AppImage => journal.entry == journal.install,
        LayoutKind::Directory | LayoutKind::MacBundle => {
            journal.entry.starts_with(&journal.install)
        }
    };
    if !entry_ok {
        return Err(Error::Journal(
            "the update journal starts something outside the install".to_owned(),
        ));
    }
    for file in &journal.files {
        if !safe_relative(&file.name) {
            return Err(Error::Journal(format!(
                "the update journal names an unsafe file: {}",
                file.name
            )));
        }
    }
    Ok(())
}

/// A `/`-separated relative path with no empty, `.` or `..` component.
fn safe_relative(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\\')
        && !name.contains('\0')
        && name.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !(part.contains(':') && part == name.split('/').next().unwrap_or_default())
        })
}

/// Removes the journal (missing is fine).
pub(crate) fn remove(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::io(
            format!("cannot remove {}", path.display()),
            source,
        )),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_journal_round_trips() {
        let layout = Layout::Directory {
            root: PathBuf::from("/home/me/guitarscore"),
            kind: crate::detect::DirectoryKind::LinuxTarball,
        };
        let journal = Journal::new(
            &layout,
            "v1",
            "v2",
            PathBuf::from("/home/me/guitarscore"),
            PathBuf::from("/home/me/.guitarscore-update"),
            PathBuf::from("/home/me/guitarscore/guitarscore"),
            vec![JournalFile {
                name: "guitarscore".to_owned(),
                sha256: "a".repeat(64),
            }],
        )
        .unwrap();
        let dir = std::env::temp_dir().join(format!("gscore-journal-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("journal.json");
        write(&path, &journal).unwrap();
        assert_eq!(read(&path).unwrap(), journal);
        remove(&path).unwrap();
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_source_build_has_no_journal() {
        let layout = Layout::SourceCheckout;
        assert!(
            Journal::new(
                &layout,
                "v1",
                "v2",
                PathBuf::new(),
                PathBuf::new(),
                PathBuf::new(),
                Vec::new()
            )
            .is_none()
        );
        assert!(journal_path(&layout).is_none());
    }

    #[test]
    fn a_journal_is_written_beside_the_thing_it_replaces() {
        let dir = PathBuf::from("/home/me/guitarscore");
        let layout = Layout::Directory {
            root: dir.clone(),
            kind: crate::detect::DirectoryKind::LinuxTarball,
        };
        assert_eq!(
            journal_path(&layout),
            Some(dir.join(".guitarscore-update.json"))
        );
        let appimage = Layout::AppImage {
            file: PathBuf::from("/home/me/GuitarScore.AppImage"),
        };
        assert_eq!(
            journal_path(&appimage),
            Some(PathBuf::from(
                "/home/me/GuitarScore.AppImage.update-journal.json"
            ))
        );
    }

    #[test]
    fn a_journal_that_names_a_file_outside_the_install_is_refused() {
        let dir = std::env::temp_dir().join(format!("gscore-journal-evil-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("install")).unwrap();
        let layout = Layout::Directory {
            root: dir.join("install"),
            kind: crate::detect::DirectoryKind::LinuxTarball,
        };
        let mut journal = Journal::new(
            &layout,
            "v1",
            "v2",
            dir.join("install"),
            dir.join(".guitarscore-update/new"),
            dir.join("install/guitarscore"),
            vec![JournalFile {
                name: "../evil".to_owned(),
                sha256: "a".repeat(64),
            }],
        )
        .unwrap();
        let path = dir.join("journal.json");
        write(&path, &journal).unwrap();
        assert!(read(&path).is_err());
        journal.files[0].name = "guitarscore".to_owned();
        write(&path, &journal).unwrap();
        assert!(read(&path).is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_journal_is_an_error_not_a_panic() {
        let dir = std::env::temp_dir().join(format!("gscore-journal-bad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("journal.json");
        std::fs::write(&path, b"{not json").unwrap();
        assert!(read(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
