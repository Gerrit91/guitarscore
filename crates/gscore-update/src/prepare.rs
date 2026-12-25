//! Downloading, verifying and unpacking a release into a staging folder beside the install,
//! running the staged command-line tool once, and writing the journal the swap reads.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::archive::{self, ArchiveKind};
use crate::detect::{DirectoryKind, Layout};
use crate::download;
use crate::error::{Error, Result};
use crate::hold::Hold;
use crate::journal::{self, Journal, JournalFile};
use crate::release::ReleaseAsset;

/// Most bytes an update archive may have (the SoundFont is the largest part).
pub const MAX_ARCHIVE_BYTES: u64 = 800 * 1024 * 1024;
/// How long the staged command-line tool may take to answer `--version`.
const PREFLIGHT_TIMEOUT: Duration = Duration::from_secs(20);

/// What to install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallRequest {
    /// How this copy is installed (and where the new files go).
    pub layout: Layout,
    /// The version going in (`v0.3.0`).
    pub tag: String,
    /// The version being replaced.
    pub from_version: String,
    /// The release asset's file name.
    pub asset: ReleaseAsset,
    /// The release's `SHA256SUMS` link; its signature is beside it
    /// (`SHA256SUMS.minisig`).
    pub checksums_url: String,
    /// The public keys the checksum file's signature must be made with (the app gives
    /// [`crate::release_keys`]).
    pub release_keys: Vec<String>,
}

/// What the window may show while preparing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// The release's checksum file is being read.
    Checksums,
    /// Bytes downloaded so far.
    Downloading(u64),
    /// The checksum is being compared.
    Verifying,
    /// The archive is being unpacked.
    Extracting,
    /// The staged `gscore-cli --version` is running.
    Preflight,
    /// Staged, verified and journalled; ready to swap.
    Ready,
}

/// A prepared update: the journal to apply, and the executable it starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// The journal written beside the install.
    pub journal: PathBuf,
    /// The new executable (inside the staging folder until the swap).
    pub entry: PathBuf,
    /// The SHA-256 the archive matched (shown in the window).
    pub sha256: String,
    /// Kept while the update waits for its restart; [`crate::apply`] needs it dropped.
    pub hold: Hold,
}

/// Downloads, verifies, unpacks and preflights `request`, then writes its journal.
pub fn prepare(
    request: &InstallRequest,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Prepared> {
    let kind = ArchiveKind::of_name(&request.asset.name).ok_or_else(|| {
        Error::NotSupported(format!(
            "{} is not an archive this updater can read",
            request.asset.name
        ))
    })?;
    if request.asset.size > MAX_ARCHIVE_BYTES {
        return Err(Error::TooLarge {
            limit: MAX_ARCHIVE_BYTES,
        });
    }
    let staging = staging_dir(&request.layout, &request.tag)?;
    let journal_path = journal::journal_path(&request.layout)
        .ok_or_else(|| Error::NotSupported("this copy has no place for a journal".to_owned()))?;
    let hold = Hold::take(&journal_path).ok_or_else(crate::hold::busy)?;
    if staging.exists() {
        std::fs::remove_dir_all(&staging).map_err(|source| {
            Error::io(
                format!("cannot clear the old staging folder {}", staging.display()),
                source,
            )
        })?;
    }
    std::fs::create_dir_all(&staging)
        .map_err(|source| Error::io(format!("cannot create {}", staging.display()), source))?;

    let result = prepare_into(request, kind, &staging, hold, cancel, progress);
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    result
}

/// Says that `next` begins, unless the update was cancelled.
fn step(cancel: &AtomicBool, progress: &mut dyn FnMut(Progress), next: Progress) -> Result<()> {
    progress(next);
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    Ok(())
}

fn prepare_into(
    request: &InstallRequest,
    kind: ArchiveKind,
    staging: &Path,
    hold: Hold,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Prepared> {
    step(cancel, progress, Progress::Checksums)?;
    let checksums = download::fetch_text(&request.checksums_url)?;
    // No checksum is trusted before the file is known to come from the project.
    let signature = download::fetch_text(&format!(
        "{}{}",
        request.checksums_url,
        crate::SIGNATURE_SUFFIX
    ))
    .map_err(|error| {
        Error::Signature(format!(
            "the release's signature could not be read ({error}); download the new version \
             from the release page instead"
        ))
    })?;
    crate::verify_checksums(&checksums, &signature, &request.release_keys)?;
    let expected = crate::release::checksum_for(&checksums, &request.asset.name)?;
    step(cancel, progress, Progress::Downloading(0))?;
    let bytes = download::fetch(
        &request.asset.url,
        MAX_ARCHIVE_BYTES,
        cancel,
        &mut |total| {
            progress(Progress::Downloading(total));
        },
    )?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX)
        > request.asset.size.saturating_add(1024 * 1024)
    {
        return Err(Error::TooLarge {
            limit: request.asset.size,
        });
    }
    step(cancel, progress, Progress::Verifying)?;
    let actual = crate::sha256_hex(&bytes);
    if actual != expected {
        return Err(Error::Checksum { expected, actual });
    }

    let install = request
        .layout
        .install_root()
        .ok_or_else(|| {
            Error::NotSupported(
                request
                    .layout
                    .refusal()
                    .unwrap_or_else(|| "this copy cannot replace itself".to_owned()),
            )
        })?
        .to_path_buf();
    let entry = request
        .layout
        .entry()
        .ok_or_else(|| Error::NotSupported("the new executable has no place".to_owned()))?;
    let files;
    let staged_entry;
    match kind {
        ArchiveKind::AppImage => {
            let file = staging.join("GuitarScore.AppImage");
            std::fs::write(&file, &bytes)
                .map_err(|source| Error::io(format!("cannot write {}", file.display()), source))?;
            executable(&file)?;
            staged_entry = file.clone();
            files = vec![JournalFile {
                name: install
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "GuitarScore.AppImage".to_owned()),
                sha256: actual.clone(),
            }];
        }
        ArchiveKind::Zip | ArchiveKind::TarGz => {
            step(cancel, progress, Progress::Extracting)?;
            let new = staging.join("new");
            let extracted = archive::extract(kind, &bytes, &new)?;
            let (root, prefix) = match &request.layout {
                Layout::MacBundle { .. } => {
                    let bundle = extracted.root.join("GuitarScore.app");
                    if !bundle.is_dir() {
                        return Err(Error::Preflight(
                            "the archive has no GuitarScore.app".to_owned(),
                        ));
                    }
                    (bundle, "GuitarScore.app/".to_owned())
                }
                Layout::Directory { .. } => (extracted.root.clone(), String::new()),
                _ => {
                    return Err(Error::NotSupported(
                        "this copy cannot replace itself".to_owned(),
                    ));
                }
            };
            check_expected(&request.layout, &root)?;
            let cli = cli_binary(&request.layout, &root)?;
            staged_entry = match entry.strip_prefix(&install) {
                Ok(relative) => root.join(relative),
                Err(_) => root.join("guitarscore"),
            };
            step(cancel, progress, Progress::Preflight)?;
            preflight(&cli, staging)?;
            // The app too: the rollback runs in it, so one that cannot start (a library
            // this system lacks) could never be undone.
            preflight(&staged_entry, staging)?;
            files = extracted
                .files
                .iter()
                .filter_map(|file| {
                    let name = file.name.strip_prefix(&prefix).unwrap_or(&file.name);
                    (!name.is_empty()).then(|| JournalFile {
                        name: name.to_owned(),
                        sha256: file.sha256.clone(),
                    })
                })
                .collect();
        }
    }
    if kind == ArchiveKind::AppImage {
        step(cancel, progress, Progress::Preflight)?;
        preflight(&staged_entry, staging)?;
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    let journal = Journal::new(
        &request.layout,
        request.from_version.clone(),
        request.tag.clone(),
        install.clone(),
        match kind {
            ArchiveKind::AppImage => staged_entry.clone(),
            ArchiveKind::Zip | ArchiveKind::TarGz => match &request.layout {
                Layout::MacBundle { .. } => staging.join("new").join("GuitarScore.app"),
                _ => staging.join("new"),
            },
        },
        entry.clone(),
        files,
    )
    .ok_or_else(|| Error::NotSupported("this copy cannot replace itself".to_owned()))?;
    let journal_path = journal::journal_path(&request.layout)
        .ok_or_else(|| Error::NotSupported("this copy has no place for a journal".to_owned()))?;
    // Backups of an update that is over (no journal left: a release without the updater
    // never cleaned up, or files were copied by hand) are removed; while a journal exists
    // they may be the way back, so they stay and the update is refused, said now rather
    // than when the swap starts.
    if !journal_path.exists() {
        crate::swap::remove_leftover_backups(&journal)?;
    }
    crate::swap::no_leftover_backups(&journal)?;
    journal::write(&journal_path, &journal)?;
    progress(Progress::Ready);
    Ok(Prepared {
        journal: journal_path,
        entry: staged_entry,
        sha256: actual,
        hold,
    })
}

/// The folder the new files are unpacked into, on the install's own file system.
fn staging_dir(layout: &Layout, tag: &str) -> Result<PathBuf> {
    let tag = sanitize_tag(tag);
    match layout {
        Layout::Directory { root, .. } => {
            let parent = root.parent().ok_or_else(|| {
                Error::NotSupported("the install folder has no parent".to_owned())
            })?;
            Ok(parent.join(format!(".guitarscore-update-{tag}")))
        }
        Layout::AppImage { file } => {
            let parent = file
                .parent()
                .ok_or_else(|| Error::NotSupported("the AppImage has no folder".to_owned()))?;
            Ok(parent.join(format!(".guitarscore-update-{tag}.AppImage")))
        }
        Layout::MacBundle { bundle } => {
            let parent = bundle
                .parent()
                .ok_or_else(|| Error::NotSupported("the app bundle has no parent".to_owned()))?;
            Ok(parent.join(format!(".guitarscore-update-{tag}.app")))
        }
        Layout::PackageManaged { .. }
        | Layout::ReadOnly { .. }
        | Layout::SourceCheckout
        | Layout::NoHelper { .. }
        | Layout::Unknown => {
            Err(Error::NotSupported(layout.refusal().unwrap_or_else(|| {
                "this copy cannot replace itself".to_owned()
            })))
        }
    }
}

fn sanitize_tag(tag: &str) -> String {
    let mut out: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .take(40)
        .collect();
    if out.is_empty() {
        out.push_str("new");
    }
    out
}

/// The files an archive must hold, per layout.
fn check_expected(layout: &Layout, root: &Path) -> Result<()> {
    let names: &[&str] = match layout {
        Layout::Directory {
            kind: DirectoryKind::LinuxTarball,
            ..
        } => &["guitarscore", "gscore-cli"],
        Layout::Directory {
            kind: DirectoryKind::WindowsZip,
            ..
        } => &["guitarscore.exe", "gscore-cli.exe"],
        Layout::MacBundle { .. } => &["Contents/MacOS/guitarscore", "Contents/MacOS/gscore-cli"],
        _ => {
            return Err(Error::NotSupported(
                "this copy cannot replace itself".to_owned(),
            ));
        }
    };
    for name in names {
        if !root.join(name).is_file() {
            return Err(Error::Preflight(format!(
                "the archive has no {name}; it is not a GuitarScore update"
            )));
        }
    }
    Ok(())
}

fn cli_binary(layout: &Layout, root: &Path) -> Result<PathBuf> {
    match layout {
        Layout::Directory {
            kind: DirectoryKind::LinuxTarball,
            ..
        } => Ok(root.join("gscore-cli")),
        Layout::Directory {
            kind: DirectoryKind::WindowsZip,
            ..
        } => Ok(root.join("gscore-cli.exe")),
        Layout::MacBundle { .. } => Ok(root.join("Contents/MacOS/gscore-cli")),
        _ => Err(Error::NotSupported(
            "this copy cannot replace itself".to_owned(),
        )),
    }
}

/// Runs `exe --version` with a temporary config folder, bounded in time and output.
fn preflight(exe: &Path, staging: &Path) -> Result<()> {
    executable(exe)?;
    answers_version(exe, &staging.join("config")).map_err(|reason| {
        Error::Preflight(format!("the new build's {reason}; the update was refused"))
    })
}

/// Runs `exe --version` with its settings in `config` (never the user's), waiting at most
/// [`PREFLIGHT_TIMEOUT`]. The error begins with the program's name.
fn answers_version(exe: &Path, config: &Path) -> std::result::Result<(), String> {
    let name = exe.file_stem().unwrap_or_default().to_string_lossy();
    let mut command = Command::new(exe);
    command
        .arg("--version")
        .env("GUITARSCORE_CONFIG_DIR", config)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if cfg!(target_os = "linux") && exe.extension().is_some_and(|e| e == "AppImage") {
        // An AppImage mounts itself through FUSE; the runtime can extract instead where
        // FUSE is not available (a test runner, a container).
        command.env("APPIMAGE_EXTRACT_AND_RUN", "1");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        // No console window flashes up for the check.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|source| format!("{name} cannot start: {source}"))?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("{name} failed ({status})")),
            Ok(None) if started.elapsed() >= PREFLIGHT_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "{name} did not answer within {} s",
                    PREFLIGHT_TIMEOUT.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(source) => return Err(format!("{name} could not be watched: {source}")),
        }
    }
}

/// Checks the helper of a Windows folder before an update is offered: its installed
/// `gscore-cli.exe` swaps the files in after the app has closed, so it must start. A copy
/// whose helper does not becomes [`Layout::NoHelper`] (the window then only links to the
/// release page, before anything is downloaded). Every other layout is returned as it is.
/// Slow at worst ([`PREFLIGHT_TIMEOUT`]): call it off the UI thread.
pub fn confirm_helper(layout: Layout) -> Layout {
    let Layout::Directory {
        root,
        kind: DirectoryKind::WindowsZip,
    } = &layout
    else {
        return layout;
    };
    let cli = root.join("gscore-cli.exe");
    let config =
        std::env::temp_dir().join(format!("guitarscore-helper-check-{}", std::process::id()));
    let answered = answers_version(&cli, &config);
    let _ = std::fs::remove_dir_all(&config);
    match answered {
        Ok(()) => layout,
        Err(reason) => Layout::NoHelper { path: cli, reason },
    }
}

fn executable(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let metadata = std::fs::metadata(path)
            .map_err(|source| Error::io(format!("cannot read {}", path.display()), source))?;
        if metadata.permissions().mode() & 0o111 == 0 {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).map_err(
                |source| Error::io(format!("cannot make {} executable", path.display()), source),
            )?;
        }
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_tag_becomes_a_safe_folder_name() {
        assert_eq!(sanitize_tag("v0.3.0"), "v0.3.0");
        assert_eq!(sanitize_tag("v0.3.0/../../x"), "v0.3.0_.._.._x");
        assert_eq!(sanitize_tag(""), "new");
        assert_eq!(sanitize_tag(&"a".repeat(80)).len(), 40);
    }
}

#[cfg(all(test, unix))]
mod end_to_end {
    #![allow(clippy::unwrap_used)]

    use std::io::{Read as _, Write as _};
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;

    use super::*;
    use crate::detect::{DirectoryKind, Layout};

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gscore-update-e2e-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut writer = craft_zip::Writer::new();
        for (name, bytes) in files {
            writer
                .add(name, bytes, craft_zip::Compression::Deflated)
                .unwrap();
        }
        writer.finish().unwrap()
    }

    /// Serves `paths` in order on one loopback port.
    fn serve(bodies: Vec<(&'static str, Vec<u8>)>) -> (String, std::thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            for (path, body) in bodies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = [0_u8; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(request.get(..read).unwrap_or_default());
                if !request.contains(path) {
                    let _ =
                        stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
                    continue;
                }
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            }
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    /// Serves `sums`, their signature by a fresh key and `asset`, in the order `prepare`
    /// asks for them; returns the key the signature checks with.
    fn serve_signed(
        sums: Vec<u8>,
        asset: Vec<u8>,
    ) -> (String, std::thread::JoinHandle<()>, Vec<String>) {
        let (key, secret) = crate::signature::tests::key_pair();
        let signature = crate::signature::tests::sign(&secret, std::str::from_utf8(&sums).unwrap());
        let (base, server) = serve(vec![
            ("/SHA256SUMS", sums),
            ("/SHA256SUMS.minisig", signature.into_bytes()),
            ("/asset.zip", asset),
        ]);
        (base, server, vec![key])
    }

    /// Review X-2: a checksum file not signed by a release key is refused before the
    /// archive is downloaded, and the install is left alone.
    #[test]
    fn checksums_not_signed_by_a_release_key_are_refused_before_downloading() {
        let dir = temp("unsigned");
        let install = dir.join("install");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("guitarscore"), b"old app").unwrap();
        let (mut request, server) = served_release(&install);
        // Another key than the one the release was signed with.
        request.release_keys = vec![crate::signature::tests::key_pair().0];
        let mut phases = Vec::new();
        let result = prepare(&request, &AtomicBool::new(false), &mut |phase| {
            phases.push(phase);
        });
        assert!(matches!(result, Err(Error::Signature(_))), "{result:?}");
        assert!(
            !phases
                .iter()
                .any(|phase| matches!(phase, Progress::Downloading(_))),
            "nothing downloaded: {phases:?}"
        );
        assert_eq!(
            std::fs::read(install.join("guitarscore")).unwrap(),
            b"old app"
        );
        drop(server); // still waiting for the asset request that never came
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_fake_release_is_downloaded_installed_and_confirmed() {
        let dir = temp("full");
        let install = dir.join("install");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("guitarscore"), b"old app").unwrap();
        std::fs::write(install.join("gscore-cli"), b"old cli").unwrap();

        let app = b"#!/bin/sh\nexit 0\n";
        let cli = b"#!/bin/sh\nexit 0\n";
        let archive = zip(&[
            ("guitarscore-v2-x86_64-unknown-linux-gnu/guitarscore", app),
            ("guitarscore-v2-x86_64-unknown-linux-gnu/gscore-cli", cli),
        ]);
        let hash = crate::sha256_hex(&archive);
        let name = "guitarscore-v2-x86_64-unknown-linux-gnu.zip";
        let sums = format!("{hash}  {name}\n").into_bytes();
        let (base, server, keys) = serve_signed(sums, archive.clone());

        let request = InstallRequest {
            layout: Layout::Directory {
                root: install.clone(),
                kind: DirectoryKind::LinuxTarball,
            },
            tag: "v2".to_owned(),
            from_version: "v1".to_owned(),
            asset: ReleaseAsset {
                name: name.to_owned(),
                url: format!("{base}/asset.zip"),
                size: u64::try_from(archive.len()).unwrap(),
            },
            checksums_url: format!("{base}/SHA256SUMS"),
            release_keys: keys,
        };
        let mut phases = Vec::new();
        let prepared = prepare(&request, &AtomicBool::new(false), &mut |phase| {
            phases.push(phase);
        })
        .unwrap();
        server.join().unwrap();
        assert!(phases.contains(&Progress::Preflight));
        assert_eq!(prepared.sha256, hash);
        assert!(install.join("guitarscore").exists());

        let journal = prepared.journal.clone();
        drop(prepared);
        let entry = crate::apply(&journal).unwrap();
        assert_eq!(entry, install.join("guitarscore"));
        assert_eq!(std::fs::read(install.join("guitarscore")).unwrap(), app);
        assert_eq!(std::fs::read(install.join("gscore-cli")).unwrap(), cli);
        assert_eq!(
            std::fs::read(install.join("guitarscore.old")).unwrap(),
            b"old app"
        );

        assert!(matches!(
            crate::recover_at_startup(&journal, "v2").unwrap(),
            crate::Recovery::Probation { .. }
        ));
        crate::confirm_healthy(&journal).unwrap();
        assert!(!install.join("guitarscore.old").exists());
        assert!(!journal.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A release of `guitarscore` and `gscore-cli` for `install`, served once.
    fn served_release(install: &Path) -> (InstallRequest, std::thread::JoinHandle<()>) {
        served_release_of(install, b"#!/bin/sh\nexit 0\n")
    }

    /// The same with `app` as its `guitarscore`.
    fn served_release_of(
        install: &Path,
        app: &[u8],
    ) -> (InstallRequest, std::thread::JoinHandle<()>) {
        let script = b"#!/bin/sh\nexit 0\n";
        let archive = zip(&[
            ("guitarscore-v2-x86_64-unknown-linux-gnu/guitarscore", app),
            ("guitarscore-v2-x86_64-unknown-linux-gnu/gscore-cli", script),
        ]);
        let name = "guitarscore-v2-x86_64-unknown-linux-gnu.zip";
        let sums = format!("{}  {name}\n", crate::sha256_hex(&archive)).into_bytes();
        let size = u64::try_from(archive.len()).unwrap();
        let (base, server, keys) = serve_signed(sums, archive);
        let request = InstallRequest {
            layout: Layout::Directory {
                root: install.to_path_buf(),
                kind: DirectoryKind::LinuxTarball,
            },
            tag: "v2".to_owned(),
            from_version: "v1".to_owned(),
            asset: ReleaseAsset {
                name: name.to_owned(),
                url: format!("{base}/asset.zip"),
                size,
            },
            checksums_url: format!("{base}/SHA256SUMS"),
            release_keys: keys,
        };
        (request, server)
    }

    /// An installed "v1" in `dir`, and the update to "v2" prepared by its open window.
    fn installed_and_prepared(dir: &Path) -> (PathBuf, Prepared) {
        let install = dir.join("install");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("guitarscore"), b"old app").unwrap();
        std::fs::write(install.join("gscore-cli"), b"old cli").unwrap();
        let (request, server) = served_release(&install);
        let prepared = prepare(&request, &AtomicBool::new(false), &mut |_| {}).unwrap();
        server.join().unwrap();
        (install, prepared)
    }

    /// A song opened from the file manager starts a second copy while the first window's
    /// update waits for its restart: the update stays.
    #[test]
    fn a_second_window_leaves_an_update_that_waits() {
        let dir = temp("second-window");
        let (install, prepared) = installed_and_prepared(&dir);
        let journal = prepared.journal.clone();
        let _second = crate::recover_at_startup(&journal, "v1").unwrap();
        assert!(journal.exists(), "the second window removed the update");
        drop(prepared);
        crate::apply(&journal).unwrap();
        assert_ne!(
            std::fs::read(install.join("guitarscore")).unwrap(),
            b"old app"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The same right after the update, while the new build proves itself: a second window
    /// is no failed first start. A crash of the first still is.
    #[test]
    fn a_second_window_does_not_roll_a_running_update_back() {
        let dir = temp("second-start");
        let (install, prepared) = installed_and_prepared(&dir);
        let journal = prepared.journal.clone();
        drop(prepared);
        crate::apply(&journal).unwrap();
        let app = || std::fs::read(install.join("guitarscore")).unwrap();
        let first = crate::recover_at_startup(&journal, "v2").unwrap();
        let _second = crate::recover_at_startup(&journal, "v2").unwrap();
        assert_ne!(app(), b"old app", "rolled back under the running window");
        // The first window crashes before it confirmed: the next start goes back.
        drop(first);
        assert_eq!(
            crate::recover_at_startup(&journal, "v2").unwrap(),
            crate::Recovery::RolledBack
        );
        assert_eq!(app(), b"old app");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Cancel is heard after the download too, and leaves nothing behind.
    #[test]
    fn a_cancel_while_unpacking_stops_the_update() {
        for at in [
            Progress::Verifying,
            Progress::Extracting,
            Progress::Preflight,
        ] {
            let dir = temp("cancel");
            let install = dir.join("install");
            std::fs::create_dir_all(&install).unwrap();
            let (request, server) = served_release(&install);
            let cancel = AtomicBool::new(false);
            let result = prepare(&request, &cancel, &mut |step| {
                if step == at {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
            server.join().unwrap();
            assert!(
                matches!(result, Err(Error::Cancelled)),
                "{at:?}: {result:?}"
            );
            let left: Vec<_> = std::fs::read_dir(&install).unwrap().collect();
            assert!(left.is_empty(), "{at:?}: {left:?}");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "{at:?}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The rollback runs in the new app, so an app that cannot start at all (a library the
    /// system lacks) could never undo itself: it is refused before the swap.
    #[test]
    fn a_new_app_that_cannot_start_is_refused() {
        let dir = temp("no-start");
        let install = dir.join("install");
        std::fs::create_dir_all(&install).unwrap();
        let (request, server) = served_release_of(&install, b"#!/bin/sh\nexit 127\n");
        let result = prepare(&request, &AtomicBool::new(false), &mut |_| {});
        server.join().unwrap();
        assert!(
            matches!(&result, Err(Error::Preflight(why)) if why.contains("guitarscore")),
            "{result:?}"
        );
        assert_eq!(std::fs::read_dir(&install).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Backups of an update that is over are removed by the next one; another `.old`
    /// file in the folder is not the updater's and stays.
    #[test]
    fn backups_of_a_finished_update_are_removed_before_the_next() {
        let dir = temp("leftovers");
        let install = dir.join("install");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("guitarscore"), b"old app").unwrap();
        std::fs::write(install.join("gscore-cli"), b"old cli").unwrap();
        std::fs::write(install.join("gscore-cli.old"), b"older cli").unwrap();
        std::fs::write(install.join("notes.old"), b"the user's").unwrap();

        let (request, server) = served_release(&install);
        let prepared = prepare(&request, &AtomicBool::new(false), &mut |_| {}).unwrap();
        server.join().unwrap();
        assert!(!install.join("gscore-cli.old").exists());
        assert_eq!(
            std::fs::read(install.join("notes.old")).unwrap(),
            b"the user's"
        );
        let journal = prepared.journal.clone();
        drop(prepared);
        crate::apply(&journal).unwrap();
        assert_eq!(
            std::fs::read(install.join("gscore-cli.old")).unwrap(),
            b"old cli"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// While a journal exists the backups may be the way back: they stay, and the update
    /// is refused before "Restart now" is offered.
    #[test]
    fn backups_of_an_update_in_progress_are_kept() {
        let dir = temp("in-progress");
        let install = dir.join("install");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("guitarscore"), b"new app").unwrap();
        std::fs::write(install.join("gscore-cli"), b"new cli").unwrap();
        std::fs::write(install.join("guitarscore.old"), b"previous app").unwrap();
        let journal_path = install.join(".guitarscore-update.json");
        std::fs::write(&journal_path, b"{}").unwrap();

        let (request, server) = served_release(&install);
        let error = prepare(&request, &AtomicBool::new(false), &mut |_| {})
            .unwrap_err()
            .to_string();
        server.join().unwrap();
        assert!(error.contains("guitarscore.old"), "{error}");
        assert_eq!(
            std::fs::read(install.join("guitarscore.old")).unwrap(),
            b"previous app"
        );
        assert_eq!(
            std::fs::read(install.join("guitarscore")).unwrap(),
            b"new app"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A Windows folder is offered the update only when its installed helper starts: a
    /// missing or failing `gscore-cli.exe` is said before anything is downloaded.
    #[cfg(unix)]
    #[test]
    fn a_windows_folder_needs_a_helper_that_starts() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = temp("helper");
        let layout = Layout::Directory {
            root: dir.clone(),
            kind: DirectoryKind::WindowsZip,
        };
        let cli = dir.join("gscore-cli.exe");
        let write_cli = |script: &[u8]| {
            std::fs::write(&cli, script).unwrap();
            std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        };

        // Missing.
        let missing = confirm_helper(layout.clone());
        assert!(
            matches!(&missing, Layout::NoHelper { reason, .. } if reason.contains("cannot start")),
            "{missing:?}"
        );
        assert!(missing.refusal().unwrap().contains("gscore-cli.exe"));
        assert!(missing.archive_kind().is_none());
        // Starts but fails (as a blocked or broken one would).
        write_cli(b"#!/bin/sh\nexit 3\n");
        assert!(matches!(
            confirm_helper(layout.clone()),
            Layout::NoHelper { reason, .. } if reason.contains("failed")
        ));
        // Answers.
        write_cli(b"#!/bin/sh\nexit 0\n");
        assert_eq!(confirm_helper(layout.clone()), layout);
        // Other layouts are not touched (a Linux folder swaps in the app itself).
        let linux = Layout::Directory {
            root: dir.join("nowhere"),
            kind: DirectoryKind::LinuxTarball,
        };
        assert_eq!(confirm_helper(linux.clone()), linux);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wrong_checksum_leaves_the_install_alone() {
        let dir = temp("checksum");
        let install = dir.join("install");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::write(install.join("guitarscore"), b"old app").unwrap();
        std::fs::write(install.join("gscore-cli"), b"old cli").unwrap();
        let archive = zip(&[
            (
                "guitarscore-v2-x86_64-unknown-linux-gnu/guitarscore",
                b"#!/bin/sh\nexit 0\n",
            ),
            (
                "guitarscore-v2-x86_64-unknown-linux-gnu/gscore-cli",
                b"#!/bin/sh\nexit 0\n",
            ),
        ]);
        let name = "guitarscore-v2-x86_64-unknown-linux-gnu.zip";
        let sums = format!("{}  {name}\n", "0".repeat(64)).into_bytes();
        let (base, server, keys) = serve_signed(sums, archive.clone());
        let request = InstallRequest {
            layout: Layout::Directory {
                root: install.clone(),
                kind: DirectoryKind::LinuxTarball,
            },
            tag: "v2".to_owned(),
            from_version: "v1".to_owned(),
            asset: ReleaseAsset {
                name: name.to_owned(),
                url: format!("{base}/asset.zip"),
                size: u64::try_from(archive.len()).unwrap(),
            },
            checksums_url: format!("{base}/SHA256SUMS"),
            release_keys: keys,
        };
        assert!(matches!(
            prepare(&request, &AtomicBool::new(false), &mut |_| {}),
            Err(Error::Checksum { .. })
        ));
        server.join().unwrap();
        assert_eq!(
            std::fs::read(install.join("guitarscore")).unwrap(),
            b"old app"
        );
        assert!(!crate::journal_path(&request.layout).unwrap().exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
