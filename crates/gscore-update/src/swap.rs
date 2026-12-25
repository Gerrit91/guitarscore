//! Putting a staged update in place: a journalled swap with `.old` files, a rollback that
//! runs on the next start if the new build never confirms itself, and the helper handshake
//! that lets Windows replace a running executable.

use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::hold::Hold;
use crate::journal::{self, Journal, LayoutKind, Phase};

/// What a start found and did with an interrupted update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recovery {
    /// No journal: nothing was being updated.
    None,
    /// Another window is busy with the update: it is that window's to finish.
    InUse,
    /// Staging or old files were removed; the install is as it was.
    Cleaned,
    /// The new build is running for the first time; confirm it healthy after the window has
    /// stayed up for a short while.
    Probation {
        /// The journal to confirm.
        journal: PathBuf,
        /// Kept until then, so that another window's start is not taken for this one's
        /// second try.
        hold: Hold,
    },
    /// The previous version was restored.
    RolledBack,
    /// Windows cannot replace its running image; start the helper after this process exits.
    RollbackAfterExit {
        /// The journal the helper rolls back.
        journal: PathBuf,
    },
}

/// Moves the staged files into place and marks the journal installed. The window that
/// prepared the update must have let go of it ([`Hold`]).
pub fn apply(journal_path: &Path) -> Result<PathBuf> {
    let _hold = Hold::take_over(journal_path)?;
    let mut journal = journal::read(journal_path)?;
    if journal.phase == Phase::Swapping {
        // A previous apply died midway: put the old files back and forget the attempt.
        discard(journal_path)?;
        return Err(Error::Journal(
            "an earlier swap was interrupted and was rolled back; download the update again"
                .to_owned(),
        ));
    }
    if journal.phase != Phase::Staged {
        return Err(Error::Journal(format!(
            "the update journal is {:?}, not ready to install",
            journal.phase
        )));
    }
    // Before anything moves: a backup left by an earlier update would stop the swap
    // halfway, and the rollback could not tell it from this swap's own.
    no_leftover_backups(&journal)?;
    // And the staged files are still what was downloaded and checked: a copy interrupted
    // or damaged since must not become the new build (the swap removes the old one).
    verify_staged(&journal)?;
    journal.phase = Phase::Swapping;
    journal::write(journal_path, &journal)?;

    let swapped = match journal.layout {
        LayoutKind::Directory => swap_directory_files(&journal),
        LayoutKind::AppImage => swap_one(&journal.install, &journal.staging),
        LayoutKind::MacBundle => swap_one(&journal.install, &journal.staging),
    };
    if let Err(error) = swapped {
        let rollback = rollback_in_place(&journal);
        return Err(match rollback {
            Ok(()) => error,
            Err(rollback) => Error::Journal(format!(
                "{error}; the previous files could not all be restored ({rollback}). \
                 They are kept as .old files beside the install."
            )),
        });
    }
    journal.phase = Phase::Installed;
    journal.boots = 0;
    journal::write(journal_path, &journal)?;
    let _ = remove_staging(&journal);
    Ok(journal.entry)
}

/// Rolls a staged or half-swapped update back, then removes its journal and staging.
pub fn discard(journal_path: &Path) -> Result<()> {
    let journal = journal::read(journal_path)?;
    match journal.phase {
        Phase::Staged | Phase::Swapping | Phase::Installed => {
            rollback_in_place(&journal)?;
        }
        Phase::Healthy => {}
    }
    finish(journal_path, journal)
}

/// The update is over: its staging folder and its journal go. While something still runs
/// from the folder (the Windows helper) the journal stays, so a later start removes both.
fn finish(journal_path: &Path, mut journal: Journal) -> Result<()> {
    if remove_staging(&journal).is_ok() {
        return journal::remove(journal_path);
    }
    journal.phase = Phase::Healthy;
    journal::write(journal_path, &journal)
}

/// Rolls back after the process that owns the files has exited (the Windows helper).
pub fn rollback_after_exit(journal_path: &Path) -> Result<PathBuf> {
    let _hold = Hold::take_over(journal_path)?;
    let journal = journal::read(journal_path)?;
    rollback_in_place(&journal)?;
    let entry = journal.entry.clone();
    finish(journal_path, journal)?;
    Ok(entry)
}

/// What a start with an update journal does before the window opens.
pub fn recover_at_startup(journal_path: &Path, current_version: &str) -> Result<Recovery> {
    if !journal_path.exists() {
        return Ok(Recovery::None);
    }
    let Some(hold) = Hold::take(journal_path) else {
        return Ok(Recovery::InUse);
    };
    if !journal_path.exists() {
        // The window that had it finished in between.
        return Ok(Recovery::None);
    }
    let mut journal = match journal::read(journal_path) {
        Ok(journal) => journal,
        Err(error) => {
            // Keep it for a bug report but stop it blocking every start.
            let broken = journal_path.with_extension("broken");
            let _ = fs::rename(journal_path, &broken);
            return Err(error);
        }
    };
    // The phase decides first: a staged update and a half-finished swap are usually met by
    // the *old* build (the swap puts the main binary in last), so the version cannot tell
    // whether the journal still describes this copy. Only an installed swap is judged by
    // the version (below).
    match journal.phase {
        Phase::Installed if journal.to != current_version => {
            // A manual install or a downgrade over an installed update: the journal no
            // longer describes this copy, and the backups belong to a version long gone.
            cleanup(&journal)?;
            finish(journal_path, journal)?;
            Ok(Recovery::Cleaned)
        }
        Phase::Staged => {
            finish(journal_path, journal)?;
            Ok(Recovery::Cleaned)
        }
        Phase::Swapping => {
            if cfg!(windows) {
                Ok(Recovery::RollbackAfterExit {
                    journal: journal_path.to_path_buf(),
                })
            } else {
                rollback_in_place(&journal)?;
                finish(journal_path, journal)?;
                Ok(Recovery::RolledBack)
            }
        }
        Phase::Installed if journal.boots == 0 => {
            journal.boots = 1;
            journal::write(journal_path, &journal)?;
            Ok(Recovery::Probation {
                journal: journal_path.to_path_buf(),
                hold,
            })
        }
        Phase::Installed => {
            if cfg!(windows) {
                Ok(Recovery::RollbackAfterExit {
                    journal: journal_path.to_path_buf(),
                })
            } else {
                rollback_in_place(&journal)?;
                finish(journal_path, journal)?;
                Ok(Recovery::RolledBack)
            }
        }
        Phase::Healthy => {
            // What cannot go yet (an old window still runs from it) goes at a later start.
            if cleanup(&journal).is_ok() {
                finish(journal_path, journal)?;
            }
            Ok(Recovery::Cleaned)
        }
    }
}

/// The new build has stayed up: delete the old files and the journal.
pub fn confirm_healthy(journal_path: &Path) -> Result<()> {
    if !journal_path.exists() {
        return Ok(());
    }
    let mut journal = journal::read(journal_path)?;
    if journal.phase != Phase::Installed {
        return Ok(());
    }
    journal.phase = Phase::Healthy;
    journal.boots = journal.boots.saturating_add(1);
    journal::write(journal_path, &journal)?;
    cleanup(&journal)?;
    finish(journal_path, journal)
}

/// Fails when a `.old` backup of a file the update replaces is already there (an earlier
/// update that was never confirmed, or files copied by hand), naming one and the count.
/// Nothing is moved, so the install stays as it is.
pub(crate) fn no_leftover_backups(journal: &Journal) -> Result<()> {
    let backups: Vec<PathBuf> = match journal.layout {
        LayoutKind::Directory => journal
            .files
            .iter()
            .map(|file| with_old(&journal.install.join(Path::new(&file.name))))
            .collect::<Result<_>>()?,
        LayoutKind::AppImage | LayoutKind::MacBundle => vec![with_old(&journal.install)?],
    };
    let left: Vec<&PathBuf> = backups
        .iter()
        .filter(|backup| fs::symlink_metadata(backup).is_ok())
        .collect();
    let Some(first) = left.first() else {
        return Ok(());
    };
    let more = match left.len() {
        1 => String::new(),
        n => format!(" and {} more", n - 1),
    };
    Err(Error::Journal(format!(
        "the install folder still holds backups of an earlier update ({}{more}); remove \
         the .old files and try again",
        first.display()
    )))
}

/// Deletes the `.old` backups of the files `journal` would replace (left by an update that
/// is over). Only called when no journal exists.
pub(crate) fn remove_leftover_backups(journal: &Journal) -> Result<()> {
    match journal.layout {
        LayoutKind::Directory => {
            for file in &journal.files {
                remove_path(&with_old(&journal.install.join(Path::new(&file.name)))?)?;
            }
            Ok(())
        }
        LayoutKind::AppImage | LayoutKind::MacBundle => remove_path(&with_old(&journal.install)?),
    }
}

/// Hashes every staged file and compares it with the journal; the first that is missing
/// or differs refuses the update before anything moves.
pub(crate) fn verify_staged(journal: &Journal) -> Result<()> {
    for file in &journal.files {
        let staged = match journal.layout {
            LayoutKind::Directory | LayoutKind::MacBundle => {
                journal.staging.join(Path::new(&file.name))
            }
            // The staging path is the staged AppImage itself.
            LayoutKind::AppImage => journal.staging.clone(),
        };
        let actual = sha256_of_file(&staged)?;
        if !actual.eq_ignore_ascii_case(&file.sha256) {
            return Err(Error::Journal(format!(
                "the staged file {} changed after it was checked; download the update again",
                staged.display()
            )));
        }
    }
    Ok(())
}

/// The SHA-256 of the file at `path` as lowercase hex, read in pieces (an AppImage is
/// large).
fn sha256_of_file(path: &Path) -> Result<String> {
    use sha2::{Digest as _, Sha256};
    let mut file = fs::File::open(path)
        .map_err(|source| Error::io(format!("cannot read {}", path.display()), source))?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher)
        .map_err(|source| Error::io(format!("cannot read {}", path.display()), source))?;
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

fn swap_directory_files(journal: &Journal) -> Result<()> {
    // The main binary goes in last, so a half-finished tree still starts the old one.
    let mut files: Vec<&str> = journal
        .files
        .iter()
        .map(|file| file.name.as_str())
        .collect();
    files.sort_by_key(|name| is_main_binary(name));
    for name in files {
        let old = journal.install.join(Path::new(name));
        let staged = journal.staging.join(Path::new(name));
        swap_file(&old, &staged)?;
    }
    Ok(())
}

fn is_main_binary(name: &str) -> bool {
    name == "guitarscore" || name == "guitarscore.exe"
}

fn swap_one(install: &Path, staged: &Path) -> Result<()> {
    if !staged.exists() {
        return Err(Error::Journal(format!(
            "the staged copy {} is missing",
            staged.display()
        )));
    }
    let backup = with_old(install)?;
    if backup.exists() {
        return Err(Error::Journal(format!(
            "the previous backup {} already exists; move it away first",
            backup.display()
        )));
    }
    if install.exists() {
        rename(install, &backup)?;
    }
    if let Err(error) = rename(staged, install) {
        if backup.exists() {
            let _ = rename(&backup, install);
        }
        return Err(error);
    }
    Ok(())
}

fn swap_file(old: &Path, staged: &Path) -> Result<()> {
    if !staged.exists() {
        return Err(Error::Journal(format!(
            "the staged file {} is missing",
            staged.display()
        )));
    }
    let backup = with_old(old)?;
    if backup.exists() {
        return Err(Error::Journal(format!(
            "the previous backup {} already exists; move it away first",
            backup.display()
        )));
    }
    if let Some(parent) = old.parent() {
        fs::create_dir_all(parent)
            .map_err(|source| Error::io(format!("cannot create {}", parent.display()), source))?;
    }
    if old.exists() {
        rename(old, &backup)?;
    }
    if let Err(error) = rename(staged, old) {
        if backup.exists() {
            let _ = rename(&backup, old);
        }
        return Err(error);
    }
    Ok(())
}

/// Puts every backed-up file back; files that have no backup are left as they are (they may
/// be old files that were never moved).
fn rollback_in_place(journal: &Journal) -> Result<()> {
    match journal.layout {
        LayoutKind::Directory => {
            for file in &journal.files {
                let install = journal.install.join(Path::new(&file.name));
                let backup = with_old(&install)?;
                put_back(&backup, &install)?;
            }
            Ok(())
        }
        LayoutKind::AppImage | LayoutKind::MacBundle => {
            let backup = with_old(&journal.install)?;
            put_back(&backup, &journal.install)
        }
    }
}

/// Moves `backup`, if there is one, back over `install`. A file is replaced in one step, so
/// there is an app to start whenever the rollback is cut off.
fn put_back(backup: &Path, install: &Path) -> Result<()> {
    if !backup.exists() {
        return Ok(());
    }
    if backup.is_dir() || install.is_dir() {
        remove_path(install)?;
    }
    rename(backup, install)
}

fn cleanup(journal: &Journal) -> Result<()> {
    match journal.layout {
        LayoutKind::Directory => {
            for file in &journal.files {
                let backup = with_old(&journal.install.join(Path::new(&file.name)))?;
                remove_path(&backup)?;
            }
        }
        LayoutKind::AppImage | LayoutKind::MacBundle => {
            remove_path(&with_old(&journal.install)?)?;
        }
    }
    Ok(())
}

fn remove_staging(journal: &Journal) -> Result<()> {
    let Some(root) = staging_root(journal) else {
        return Ok(());
    };
    remove_path(&root)
}

fn staging_root(journal: &Journal) -> Option<PathBuf> {
    match journal.layout {
        // `staging` is `<staging>/new` or `<staging>/new/GuitarScore.app`; go one or two
        // folders up to the temporary folder itself.
        LayoutKind::Directory => journal.staging.parent().map(Path::to_path_buf),
        LayoutKind::MacBundle => journal.staging.parent()?.parent().map(Path::to_path_buf),
        LayoutKind::AppImage => journal.staging.parent().map(Path::to_path_buf),
    }
}

/// `path` with `.old` appended to its file name.
fn with_old(path: &Path) -> Result<PathBuf> {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .ok_or_else(|| Error::Journal(format!("{} has no file name", path.display())))?;
    name.push(".old");
    Ok(path.with_file_name(name))
}

fn remove_path(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path)
            .map_err(|source| Error::io(format!("cannot remove {}", path.display()), source)),
        Ok(_) => fs::remove_file(path)
            .map_err(|source| Error::io(format!("cannot remove {}", path.display()), source)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(Error::io(
            format!("cannot inspect {}", path.display()),
            source,
        )),
    }
}

/// A rename that waits out a scanner holding a file on Windows.
fn rename(from: &Path, to: &Path) -> Result<()> {
    let mut last = None;
    for attempt in 0..5 {
        match fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(error) => {
                last = Some(error);
                std::thread::sleep(std::time::Duration::from_millis(100 * (attempt + 1)));
            }
        }
    }
    Err(Error::io(
        format!("cannot move {} to {}", from.display(), to.display()),
        last.unwrap_or_else(|| std::io::Error::other("the rename failed")),
    ))
}

/// Starts the new build. The caller closes the old one after this. An update test's
/// [`crate::TEST_VERSION_VAR`] is not passed on: the new copy would offer the same release
/// again at once.
pub fn start_new(entry: &Path) -> Result<()> {
    std::process::Command::new(entry)
        .env_remove(crate::TEST_VERSION_VAR)
        .spawn()
        .map_err(|source| Error::io(format!("cannot start {}", entry.display()), source))?;
    Ok(())
}

/// Waits until the app's end closes the helper's stdin, then applies the update.
///
/// The helper is started by the app with a pipe on stdin; the pipe closes when the app
/// exits (or crashes), which is when Windows has released its executable.
pub fn apply_after_stdin_close(journal_path: &Path) -> Result<()> {
    wait_for_stdin_close()?;
    match apply(journal_path) {
        Ok(entry) => start_new(&entry),
        Err(error) => {
            // The app already exited, so a failed swap must still leave something
            // running: the journal's entry is the old binary after the rollback.
            if let Ok(journal) = journal::read(journal_path) {
                let _ = start_new(&journal.entry);
            }
            Err(error)
        }
    }
}

/// The rollback variant of [`apply_after_stdin_close`].
pub fn rollback_after_stdin_close(journal_path: &Path) -> Result<()> {
    wait_for_stdin_close()?;
    let entry = rollback_after_exit(journal_path)?;
    start_new(&entry)
}

fn wait_for_stdin_close() -> Result<()> {
    use std::io::Read as _;
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut stdin = std::io::stdin();
        // The app writes nothing; read and discard until the pipe closes.
        let mut buffer = [0_u8; 1024];
        loop {
            match stdin.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
        }
        let _ = sender.send(());
    });
    match receiver.recv_timeout(std::time::Duration::from_secs(60)) {
        Ok(()) => Ok(()),
        Err(_) => Err(Error::Journal(
            "the running copy did not exit within a minute; nothing was changed".to_owned(),
        )),
    }
}

/// Copies the old `gscore-cli` out of the install tree and starts it as the helper, with a
/// pipe the app holds until it exits. Windows only.
#[cfg(windows)]
pub fn spawn_helper(
    journal_path: &Path,
    current_cli: &Path,
    rollback: bool,
) -> Result<std::process::ChildStdin> {
    let journal = journal::read(journal_path)?;
    let staging = staging_root(&journal)
        .ok_or_else(|| Error::Journal("the journal has no staging folder".to_owned()))?;
    fs::create_dir_all(&staging)
        .map_err(|source| Error::io(format!("cannot create {}", staging.display()), source))?;
    let helper = staging.join("update-helper.exe");
    // A rollback uses the CLI being restored when it is still there: a new build too
    // broken to finish must not be the one asked to undo itself.
    let source = with_old(current_cli)
        .ok()
        .filter(|path| path.exists())
        .unwrap_or_else(|| current_cli.to_path_buf());
    fs::copy(&source, &helper).map_err(|source_error| {
        Error::io(
            format!("cannot copy {} to {}", source.display(), helper.display()),
            source_error,
        )
    })?;
    use std::os::windows::process::CommandExt as _;
    let mut child = std::process::Command::new(&helper)
        .arg("update")
        .arg(if rollback { "--rollback" } else { "--apply" })
        .arg("--wait-stdin")
        .arg(journal_path)
        .stdin(std::process::Stdio::piped())
        .creation_flags(0x0800_0000 | 0x0000_0008) // CREATE_NO_WINDOW | DETACHED_PROCESS
        .spawn()
        .map_err(|source| Error::io(format!("cannot start {}", helper.display()), source))?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| Error::Journal("the helper has no stdin".to_owned()))?;
    // The child handle is dropped; the process keeps running (detached) and waits on the
    // pipe we return.
    Ok(stdin)
}

/// The non-Windows platforms never need a helper: the running executable can be renamed.
#[cfg(not(windows))]
pub fn spawn_helper(
    _journal_path: &Path,
    _current_cli: &Path,
    _rollback: bool,
) -> Result<std::process::ChildStdin> {
    Err(Error::NotSupported(
        "this platform replaces itself without a helper".to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::detect::{DirectoryKind, Layout};
    use crate::journal::JournalFile;

    fn dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gscore-update-swap-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn journal(root: &Path, staging: &Path, phase: Phase, boots: u32) -> Journal {
        Journal {
            format: journal::FORMAT,
            phase,
            from: "v1".to_owned(),
            to: "v2".to_owned(),
            layout: LayoutKind::Directory,
            install: root.to_path_buf(),
            staging: staging.to_path_buf(),
            entry: root.join("guitarscore"),
            files: ["guitarscore", "gscore-cli"]
                .into_iter()
                .map(|name| JournalFile {
                    name: name.to_owned(),
                    sha256: staged_hash(staging, name),
                })
                .collect(),
            boots,
        }
    }

    /// The hash of the staged file `name`, as `prepare` journals it (a placeholder when
    /// nothing is staged).
    fn staged_hash(staging: &Path, name: &str) -> String {
        fs::read(staging.join(name))
            .map_or_else(|_| "a".repeat(64), |bytes| crate::sha256_hex(&bytes))
    }

    /// Review U-1: the journal's hashes were never checked, so a staged file damaged after
    /// it was verified was installed.
    #[test]
    fn a_staged_file_changed_after_checking_is_not_installed() {
        let dir = dir("changed");
        let root = dir.join("install");
        let staging = dir.join("staging/new");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(root.join("guitarscore"), b"old app").unwrap();
        fs::write(root.join("gscore-cli"), b"old cli").unwrap();
        fs::write(staging.join("guitarscore"), b"new app").unwrap();
        fs::write(staging.join("gscore-cli"), b"new cli").unwrap();
        let journal_path = root.join(".guitarscore-update.json");
        journal::write(&journal_path, &journal(&root, &staging, Phase::Staged, 0)).unwrap();
        // Damaged after `prepare` hashed it.
        fs::write(staging.join("gscore-cli"), b"new cl\0").unwrap();

        let error = apply(&journal_path).unwrap_err().to_string();
        assert!(error.contains("changed after it was checked"), "{error}");
        // Nothing moved, and the journal still says staged (not swapping).
        assert_eq!(fs::read(root.join("guitarscore")).unwrap(), b"old app");
        assert_eq!(fs::read(root.join("gscore-cli")).unwrap(), b"old cli");
        assert!(!root.join("guitarscore.old").exists());
        assert_eq!(journal::read(&journal_path).unwrap().phase, Phase::Staged);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn apply_moves_files_and_keeps_old_backups() {
        let dir = dir("apply");
        let root = dir.join("install");
        let staging = dir.join("staging/new");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(root.join("guitarscore"), b"old app").unwrap();
        fs::write(root.join("gscore-cli"), b"old cli").unwrap();
        fs::write(staging.join("guitarscore"), b"new app").unwrap();
        fs::write(staging.join("gscore-cli"), b"new cli").unwrap();
        let journal_path = root.join(".guitarscore-update.json");
        journal::write(&journal_path, &journal(&root, &staging, Phase::Staged, 0)).unwrap();

        let entry = apply(&journal_path).unwrap();
        assert_eq!(entry, root.join("guitarscore"));
        assert_eq!(fs::read(root.join("guitarscore")).unwrap(), b"new app");
        assert_eq!(fs::read(root.join("gscore-cli")).unwrap(), b"new cli");
        assert_eq!(fs::read(root.join("guitarscore.old")).unwrap(), b"old app");
        let after = journal::read(&journal_path).unwrap();
        assert_eq!(after.phase, Phase::Installed);
        assert!(!staging.exists(), "staging is removed");
        // The first start confirms, the old files go.
        assert!(matches!(
            recover_at_startup(&journal_path, "v2").unwrap(),
            Recovery::Probation { .. }
        ));
        confirm_healthy(&journal_path).unwrap();
        assert!(!root.join("guitarscore.old").exists());
        assert!(!journal_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// A backup left by an earlier update (here in a subfolder) stops the swap before any
    /// file moves, so the rollback never has to tell a stale backup from its own.
    #[test]
    fn a_leftover_backup_stops_the_swap_before_anything_moves() {
        let dir = dir("leftover");
        let root = dir.join("install");
        let staging = dir.join("staging/new");
        fs::create_dir_all(root.join("licenses")).unwrap();
        fs::create_dir_all(staging.join("licenses")).unwrap();
        fs::write(root.join("guitarscore"), b"old app").unwrap();
        fs::write(root.join("gscore-cli"), b"old cli").unwrap();
        fs::write(root.join("licenses/OFL.txt"), b"old licence").unwrap();
        fs::write(root.join("licenses/OFL.txt.old"), b"older licence").unwrap();
        fs::write(staging.join("guitarscore"), b"new app").unwrap();
        fs::write(staging.join("gscore-cli"), b"new cli").unwrap();
        fs::write(staging.join("licenses/OFL.txt"), b"new licence").unwrap();
        let mut staged = journal(&root, &staging, Phase::Staged, 0);
        staged.files.insert(
            0,
            JournalFile {
                name: "licenses/OFL.txt".to_owned(),
                sha256: "c".repeat(64),
            },
        );
        let error = no_leftover_backups(&staged).unwrap_err().to_string();
        assert!(error.contains("OFL.txt.old"), "{error}");
        let journal_path = root.join(".guitarscore-update.json");
        journal::write(&journal_path, &staged).unwrap();

        assert!(apply(&journal_path).is_err());
        // Nothing moved: every file is the old one, no backup of this attempt exists, and
        // the stale backup is untouched.
        assert_eq!(fs::read(root.join("guitarscore")).unwrap(), b"old app");
        assert_eq!(fs::read(root.join("gscore-cli")).unwrap(), b"old cli");
        assert_eq!(
            fs::read(root.join("licenses/OFL.txt")).unwrap(),
            b"old licence"
        );
        assert!(!root.join("guitarscore.old").exists());
        assert!(!root.join("gscore-cli.old").exists());
        assert_eq!(
            fs::read(root.join("licenses/OFL.txt.old")).unwrap(),
            b"older licence"
        );
        assert_eq!(journal::read(&journal_path).unwrap().phase, Phase::Staged);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stuck_swap_is_rolled_back_on_the_next_start() {
        let dir = dir("recover");
        let root = dir.join("install");
        let staging = dir.join("staging/new");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(root.join("guitarscore"), b"old app").unwrap();
        fs::write(root.join("gscore-cli"), b"old cli").unwrap();
        fs::write(staging.join("guitarscore"), b"new app").unwrap();
        fs::write(staging.join("gscore-cli"), b"new cli").unwrap();
        let journal_path = root.join(".guitarscore-update.json");
        journal::write(&journal_path, &journal(&root, &staging, Phase::Staged, 0)).unwrap();
        apply(&journal_path).unwrap();
        // The new build started once and never confirmed; the next start restores.
        assert!(matches!(
            recover_at_startup(&journal_path, "v2").unwrap(),
            Recovery::Probation { .. }
        ));
        assert_eq!(
            recover_at_startup(&journal_path, "v2").unwrap(),
            Recovery::RolledBack
        );
        assert_eq!(fs::read(root.join("guitarscore")).unwrap(), b"old app");
        assert_eq!(fs::read(root.join("gscore-cli")).unwrap(), b"old cli");
        assert!(!journal_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    /// An installed update whose staging folder could not go: on Windows its helper runs
    /// from there. Returns the folder, the journal and the staging folder.
    #[cfg(unix)]
    fn installed_with_a_helper(name: &str) -> (PathBuf, PathBuf, PathBuf) {
        let dir = dir(name);
        let root = dir.join("install");
        let staging = dir.join("staging/new");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&staging).unwrap();
        for name in ["guitarscore", "gscore-cli"] {
            fs::write(root.join(name), b"old").unwrap();
            fs::write(staging.join(name), b"new").unwrap();
        }
        let journal_path = root.join(".guitarscore-update.json");
        journal::write(&journal_path, &journal(&root, &staging, Phase::Staged, 0)).unwrap();
        apply(&journal_path).unwrap();
        let staging = dir.join("staging");
        fs::create_dir_all(&staging).unwrap();
        fs::write(staging.join("update-helper.exe"), b"helper").unwrap();
        (dir, journal_path, staging)
    }

    #[cfg(unix)]
    #[test]
    fn the_helpers_copy_goes_once_the_update_is_confirmed() {
        let (dir, journal_path, staging) = installed_with_a_helper("helper-confirm");
        let _probation = recover_at_startup(&journal_path, "v2").unwrap();
        confirm_healthy(&journal_path).unwrap();
        assert!(!staging.exists());
        assert!(!journal_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_helpers_copy_goes_at_a_start_after_a_rollback() {
        use std::os::unix::fs::PermissionsExt as _;
        let (dir, journal_path, staging) = installed_with_a_helper("helper-rollback");
        let removable = |yes: bool| {
            let mode = if yes { 0o755 } else { 0o555 };
            fs::set_permissions(&staging, fs::Permissions::from_mode(mode)).unwrap();
        };
        // The helper still runs, also when the restored copy starts.
        removable(false);
        let entry = rollback_after_exit(&journal_path).unwrap();
        assert_eq!(fs::read(&entry).unwrap(), b"old");
        assert_eq!(
            recover_at_startup(&journal_path, "v1").unwrap(),
            Recovery::Cleaned
        );
        assert_eq!(fs::read(&entry).unwrap(), b"old");
        removable(true);
        let _ = recover_at_startup(&journal_path, "v1").unwrap();
        assert!(!staging.exists());
        assert!(!journal_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_staged_update_the_user_did_not_install_is_removed() {
        let dir = dir("staged");
        let root = dir.join("install");
        let staging = dir.join("staging/new");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(root.join("guitarscore"), b"old").unwrap();
        fs::write(staging.join("guitarscore"), b"new").unwrap();
        let journal_path = root.join(".guitarscore-update.json");
        journal::write(&journal_path, &journal(&root, &staging, Phase::Staged, 0)).unwrap();
        // The old build is the one that starts next: the user never restarted.
        assert_eq!(
            recover_at_startup(&journal_path, "v1").unwrap(),
            Recovery::Cleaned
        );
        assert_eq!(fs::read(root.join("guitarscore")).unwrap(), b"old");
        assert!(!staging.exists());
        assert!(!journal_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    #[cfg(not(windows))]
    fn a_swap_cut_off_before_the_main_binary_is_undone_by_the_old_build() {
        let dir = dir("cut-off");
        let root = dir.join("install");
        let staging = dir.join("staging/new");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&staging).unwrap();
        // The process died after `gscore-cli` was swapped and before the main binary was:
        // the old app starts, beside the new command-line tool and its backup.
        fs::write(root.join("guitarscore"), b"old app").unwrap();
        fs::write(root.join("gscore-cli"), b"new cli").unwrap();
        fs::write(root.join("gscore-cli.old"), b"old cli").unwrap();
        fs::write(staging.join("guitarscore"), b"new app").unwrap();
        let journal_path = root.join(".guitarscore-update.json");
        journal::write(&journal_path, &journal(&root, &staging, Phase::Swapping, 0)).unwrap();
        assert_eq!(
            recover_at_startup(&journal_path, "v1").unwrap(),
            Recovery::RolledBack
        );
        assert_eq!(fs::read(root.join("guitarscore")).unwrap(), b"old app");
        assert_eq!(fs::read(root.join("gscore-cli")).unwrap(), b"old cli");
        assert!(!root.join("gscore-cli.old").exists());
        assert!(!dir.join("staging").exists());
        assert!(!journal_path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_journal_for_another_version_is_cleaned_not_applied() {
        let dir = dir("other-version");
        let root = dir.join("install");
        let staging = dir.join("staging/new");
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&staging).unwrap();
        fs::write(root.join("guitarscore"), b"old").unwrap();
        fs::write(staging.join("guitarscore"), b"new").unwrap();
        let journal_path = root.join(".guitarscore-update.json");
        journal::write(
            &journal_path,
            &journal(&root, &staging, Phase::Installed, 0),
        )
        .unwrap();
        assert_eq!(
            recover_at_startup(&journal_path, "v3").unwrap(),
            Recovery::Cleaned
        );
        assert_eq!(fs::read(root.join("guitarscore")).unwrap(), b"old");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_appimage_backup_is_restored() {
        let dir = dir("appimage");
        let install = dir.join("GuitarScore.AppImage");
        let staging = dir.join("staging/GuitarScore.AppImage");
        fs::create_dir_all(staging.parent().unwrap()).unwrap();
        fs::write(&install, b"old").unwrap();
        fs::write(&staging, b"new").unwrap();
        let mut journal = journal(&dir, &staging, Phase::Staged, 0);
        journal.layout = LayoutKind::AppImage;
        journal.install = install.clone();
        journal.entry = install.clone();
        journal.files.clear();
        let journal_path = dir.join("j.json");
        journal::write(&journal_path, &journal).unwrap();
        apply(&journal_path).unwrap();
        assert_eq!(fs::read(&install).unwrap(), b"new");
        rollback_after_exit(&journal_path).unwrap();
        assert_eq!(fs::read(&install).unwrap(), b"old");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_layout_lists_relative_paths() {
        let layout = Layout::Directory {
            root: PathBuf::from("/home/me/g"),
            kind: DirectoryKind::LinuxTarball,
        };
        assert!(layout.refusal().is_none());
    }
}
