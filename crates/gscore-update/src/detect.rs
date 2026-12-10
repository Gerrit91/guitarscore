//! How this copy of GuitarScore was installed, from the executable path, a few environment
//! variables and a handful of file checks. Pure over [`Probe`], so every layout the app
//! ships (and the ones it must refuse) is testable without a real install.

use std::path::{Path, PathBuf};

use crate::archive::ArchiveKind;

/// The target the running copy was built for. Kept as data so the Windows and macOS rules
/// can be tested on the Linux CI runner too.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Linux and other Unixes.
    Linux,
    /// Windows.
    Windows,
    /// macOS.
    MacOs,
    /// Anything else.
    Other,
}

impl Target {
    /// The target this build runs on.
    pub const fn current() -> Self {
        if cfg!(target_os = "macos") {
            Target::MacOs
        } else if cfg!(windows) {
            Target::Windows
        } else if cfg!(target_os = "linux") {
            Target::Linux
        } else {
            Target::Other
        }
    }
}

/// The environment variables that tell how the copy was started.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Env {
    /// `$APPIMAGE`: the AppImage file (not the temporary mount's binary).
    pub appimage: Option<PathBuf>,
    /// `$SNAP`: the snap's mounted root.
    pub snap: Option<PathBuf>,
    /// `$FLATPAK_ID`, when set.
    pub flatpak_id: Option<String>,
}

impl Env {
    /// This process's environment.
    pub fn current() -> Self {
        let path = |name: &str| std::env::var_os(name).map(PathBuf::from);
        Env {
            appimage: path("APPIMAGE"),
            snap: path("SNAP"),
            flatpak_id: std::env::var("FLATPAK_ID").ok().filter(|id| !id.is_empty()),
        }
    }
}

/// The file checks detection needs. Every method must be safe on an unreadable path and
/// must not write anything (a probe file must never be created in a possibly read-only
/// install folder).
pub trait Probe {
    /// Whether the path exists (a file or a directory).
    fn exists(&self, path: &Path) -> bool;
    /// Whether it is a regular file.
    fn is_file(&self, path: &Path) -> bool;
    /// Whether it is a directory.
    fn is_dir(&self, path: &Path) -> bool;
    /// The path with symbolic links resolved, if it can be resolved.
    fn canonicalize(&self, path: &Path) -> Option<PathBuf>;
    /// Whether a file could be created in `path` (a heuristic: at least one write bit).
    fn writable_dir(&self, path: &Path) -> bool;
}

/// The real file system.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealProbe;

impl Probe for RealProbe {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn is_dir(&self, path: &Path) -> bool {
        path.is_dir()
    }

    fn canonicalize(&self, path: &Path) -> Option<PathBuf> {
        std::fs::canonicalize(path).ok()
    }

    fn writable_dir(&self, path: &Path) -> bool {
        let Ok(metadata) = std::fs::metadata(path) else {
            return false;
        };
        if !metadata.is_dir() {
            return false;
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            metadata.permissions().mode() & 0o222 != 0
        }
        #[cfg(not(unix))]
        {
            !metadata.permissions().readonly()
        }
    }
}

/// How this copy is installed, and therefore how (or whether) it may replace itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Layout {
    /// A single-file AppImage; replace that file.
    AppImage {
        /// The `.AppImage` file named by `$APPIMAGE`.
        file: PathBuf,
    },
    /// An extracted folder holding the app and `gscore-cli`; replace the files in it.
    Directory {
        /// The folder with the binaries.
        root: PathBuf,
        /// Which release archive put it there.
        kind: DirectoryKind,
    },
    /// A macOS bundle; replace the whole `.app`.
    MacBundle {
        /// The `GuitarScore.app` folder.
        bundle: PathBuf,
    },
    /// The package manager owns the files.
    PackageManaged {
        /// What owns it, for the window ("Snap", "Flatpak", "Debian", ...).
        what: String,
    },
    /// The install folder cannot be written without elevated rights.
    ReadOnly {
        /// The folder (or file) that would need writing.
        path: PathBuf,
        /// What could not be written, for the message.
        what: String,
    },
    /// A build from a source checkout must never replace itself.
    SourceCheckout,
    /// A Windows folder whose `gscore-cli.exe`, which swaps the files in after the app has
    /// closed, does not start (see [`confirm_helper`]).
    NoHelper {
        /// The `gscore-cli.exe` that was tried.
        path: PathBuf,
        /// What went wrong, for the window.
        reason: String,
    },
    /// Not recognised; offer the release page only.
    Unknown,
}

/// Which extracted-folder layout the copy came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectoryKind {
    /// The Linux `.tar.gz` archive.
    LinuxTarball,
    /// The Windows `.zip` archive.
    WindowsZip,
}

impl Layout {
    /// The folder or file the update replaces, when it can replace anything.
    pub fn install_root(&self) -> Option<&Path> {
        match self {
            Layout::AppImage { file } => Some(file),
            Layout::Directory { root, .. } => Some(root),
            Layout::MacBundle { bundle } => Some(bundle),
            Layout::PackageManaged { .. }
            | Layout::ReadOnly { .. }
            | Layout::SourceCheckout
            | Layout::NoHelper { .. }
            | Layout::Unknown => None,
        }
    }

    /// The executable that starts the updated copy.
    pub fn entry(&self) -> Option<PathBuf> {
        match self {
            Layout::AppImage { file } => Some(file.clone()),
            Layout::Directory { root, kind } => Some(root.join(match kind {
                DirectoryKind::LinuxTarball => "guitarscore",
                DirectoryKind::WindowsZip => "guitarscore.exe",
            })),
            Layout::MacBundle { bundle } => {
                Some(bundle.join("Contents").join("MacOS").join("guitarscore"))
            }
            Layout::PackageManaged { .. }
            | Layout::ReadOnly { .. }
            | Layout::SourceCheckout
            | Layout::NoHelper { .. }
            | Layout::Unknown => None,
        }
    }

    /// The archive kind the app should download for this layout.
    pub fn archive_kind(&self) -> Option<ArchiveKind> {
        match self {
            Layout::AppImage { .. } => Some(ArchiveKind::AppImage),
            Layout::Directory {
                kind: DirectoryKind::LinuxTarball,
                ..
            } => Some(ArchiveKind::TarGz),
            Layout::Directory {
                kind: DirectoryKind::WindowsZip,
                ..
            } => Some(ArchiveKind::Zip),
            Layout::MacBundle { .. } => Some(ArchiveKind::Zip),
            Layout::PackageManaged { .. }
            | Layout::ReadOnly { .. }
            | Layout::SourceCheckout
            | Layout::NoHelper { .. }
            | Layout::Unknown => None,
        }
    }

    /// A sentence for the window about why this layout cannot be replaced here.
    pub fn refusal(&self) -> Option<String> {
        match self {
            Layout::PackageManaged { what } => Some(format!(
                "This copy was installed by {what}. Update it there; the release page has the files."
            )),
            Layout::ReadOnly { path, what } => Some(format!(
                "{what} ({}) is not writable by you, so it cannot be replaced here. \
                 Download the release and replace it by hand, or move the app to a folder \
                 you own.",
                path.display()
            )),
            Layout::SourceCheckout => Some(
                "This is a build from source, so it does not replace itself. Build the new \
                 tag from its source, or download a release."
                    .to_owned(),
            ),
            Layout::NoHelper { path, reason } => Some(format!(
                "This copy cannot replace itself: {} installs the update after the app \
                 closes, and it does not start ({reason}). Download the release and replace \
                 it by hand.",
                path.display()
            )),
            Layout::Unknown => Some(
                "This copy was not recognised as an AppImage, an extracted folder or a macOS \
                 app, so it cannot be replaced here. Download the release and replace it by \
                 hand."
                    .to_owned(),
            ),
            Layout::AppImage { .. } | Layout::Directory { .. } | Layout::MacBundle { .. } => None,
        }
    }
}

/// Detects how `exe` was installed.
///
/// `release` is [`gscore_version::RELEASE`]: a source build is never updated. The path is
/// resolved through symbolic links first, so `/usr/bin/guitarscore` pointing into `/opt`
/// is judged by where it really lives.
pub fn detect(exe: &Path, env: &Env, target: Target, release: bool, probe: &dyn Probe) -> Layout {
    if !release {
        return Layout::SourceCheckout;
    }
    let exe = probe.canonicalize(exe).unwrap_or_else(|| exe.to_path_buf());

    // A macOS bundle is recognised by its path on any host: the test suite builds fake
    // bundles on Linux.
    if target == Target::MacOs
        && let Some(bundle) = mac_bundle(&exe)
    {
        let parent = bundle.parent().unwrap_or(Path::new("/"));
        if probe.writable_dir(parent) {
            return Layout::MacBundle { bundle };
        }
        return Layout::ReadOnly {
            path: parent.to_path_buf(),
            what: "the folder holding the app bundle".to_owned(),
        };
    }

    // An AppImage names itself through `$APPIMAGE`: the running executable is inside a
    // temporary mount, so its own path says nothing about where the file is.
    if let Some(appimage) = &env.appimage
        && appimage.is_absolute()
        && probe.is_file(appimage)
    {
        let parent = appimage.parent().unwrap_or(Path::new("/"));
        if probe.writable_dir(parent) {
            return Layout::AppImage {
                file: appimage.clone(),
            };
        }
        return Layout::ReadOnly {
            path: appimage.clone(),
            what: "the AppImage file".to_owned(),
        };
    }

    if target == Target::Linux {
        if let Some(snap) = &env.snap
            && exe.starts_with(snap)
        {
            return Layout::PackageManaged {
                what: "Snap".to_owned(),
            };
        }
        if env.flatpak_id.is_some() || probe.exists(Path::new("/.flatpak-info")) {
            return Layout::PackageManaged {
                what: "Flatpak".to_owned(),
            };
        }
        if exe.starts_with("/usr/") || exe == Path::new("/usr") {
            return Layout::PackageManaged {
                what: "your package manager".to_owned(),
            };
        }
    }

    let Some(root) = exe.parent() else {
        return Layout::Unknown;
    };
    let (cli, kind) = match target {
        Target::Windows => ("gscore-cli.exe", DirectoryKind::WindowsZip),
        Target::Linux => ("gscore-cli", DirectoryKind::LinuxTarball),
        // A macOS copy that is not inside an `.app` is not one of our archives.
        Target::MacOs | Target::Other => return Layout::Unknown,
    };
    if !probe.is_file(&root.join(cli)) {
        return Layout::Unknown;
    }
    if probe.writable_dir(root) {
        Layout::Directory {
            root: root.to_path_buf(),
            kind,
        }
    } else {
        Layout::ReadOnly {
            path: root.to_path_buf(),
            what: "the install folder".to_owned(),
        }
    }
}

/// Checks a replaceable `layout` by writing: an empty folder is created and removed again
/// in every folder the update writes to (the folder beside the install that holds the
/// staging copy, and for an extracted folder the install folder itself). Only that answers
/// "may *this user* write here" on every system: write bits and the read-only flag ignore
/// the owner, Windows ACLs and read-only mounts.
///
/// Call it when an update is offered, never at startup. A layout that fails becomes
/// [`Layout::ReadOnly`]; the others are returned unchanged.
pub fn confirm_writable(layout: Layout) -> Layout {
    let (folders, what): (Vec<&Path>, &str) = match &layout {
        Layout::AppImage { file } => (
            file.parent().into_iter().collect(),
            "the folder holding the AppImage",
        ),
        Layout::Directory { root, .. } => (
            std::iter::once(root.as_path())
                .chain(root.parent())
                .collect(),
            "the install folder or the folder holding it",
        ),
        Layout::MacBundle { bundle } => (
            bundle.parent().into_iter().collect(),
            "the folder holding the app bundle",
        ),
        Layout::PackageManaged { .. }
        | Layout::ReadOnly { .. }
        | Layout::SourceCheckout
        | Layout::NoHelper { .. }
        | Layout::Unknown => return layout,
    };
    match folders.iter().find(|folder| !can_create_in(folder)) {
        Some(folder) => Layout::ReadOnly {
            path: folder.to_path_buf(),
            what: what.to_owned(),
        },
        None if folders.is_empty() => Layout::Unknown,
        None => layout,
    }
}

/// Whether an empty folder can be created (and is removed again) in `folder`.
fn can_create_in(folder: &Path) -> bool {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    let probe = folder.join(format!(
        ".guitarscore-write-test-{}-{nanos}",
        std::process::id()
    ));
    match std::fs::create_dir(&probe) {
        Ok(()) => {
            let _ = std::fs::remove_dir(&probe);
            true
        }
        Err(_) => false,
    }
}

/// This process's layout.
pub fn detect_current(release: bool, probe: &dyn Probe) -> Layout {
    let exe = std::env::current_exe().unwrap_or_default();
    detect(&exe, &Env::current(), Target::current(), release, probe)
}

/// The first ancestor of `exe` named `*.app` that holds `Contents/MacOS`.
fn mac_bundle(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|ancestor| {
            ancestor
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("app"))
        })
        .map(Path::to_path_buf)
        .filter(|bundle| {
            exe.starts_with(bundle.join("Contents").join("MacOS")) || exe.starts_with(bundle)
        })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::collections::BTreeSet;

    use super::*;

    /// A probe over a fixed set of files and writable folders.
    #[derive(Default)]
    struct FakeProbe {
        files: BTreeSet<PathBuf>,
        dirs: BTreeSet<PathBuf>,
        writable: BTreeSet<PathBuf>,
    }

    impl FakeProbe {
        fn file(mut self, path: &str) -> Self {
            self.files.insert(PathBuf::from(path));
            self.dirs
                .insert(PathBuf::from(path).parent().unwrap().to_path_buf());
            self
        }
        fn writable(mut self, path: &str) -> Self {
            self.writable.insert(PathBuf::from(path));
            self
        }
        fn dir(mut self, path: &str) -> Self {
            self.dirs.insert(PathBuf::from(path));
            self
        }
    }

    impl Probe for FakeProbe {
        fn exists(&self, path: &Path) -> bool {
            self.files.contains(path) || self.dirs.contains(path)
        }
        fn is_file(&self, path: &Path) -> bool {
            self.files.contains(path)
        }
        fn is_dir(&self, path: &Path) -> bool {
            self.dirs.contains(path)
        }
        fn canonicalize(&self, path: &Path) -> Option<PathBuf> {
            Some(path.to_path_buf())
        }
        fn writable_dir(&self, path: &Path) -> bool {
            self.writable.contains(path)
        }
    }

    #[test]
    fn a_source_build_is_never_updated() {
        let probe = FakeProbe::default()
            .file("/home/me/guitarscore/target/release/guitarscore")
            .writable("/home/me/guitarscore/target/release");
        assert_eq!(
            detect(
                Path::new("/home/me/guitarscore/target/release/guitarscore"),
                &Env::default(),
                Target::Linux,
                false,
                &probe
            ),
            Layout::SourceCheckout
        );
    }

    #[test]
    fn an_appimage_names_the_file_to_replace() {
        let probe = FakeProbe::default()
            .file("/home/me/Applications/GuitarScore-1.0.AppImage")
            .writable("/home/me/Applications");
        let env = Env {
            appimage: Some(PathBuf::from(
                "/home/me/Applications/GuitarScore-1.0.AppImage",
            )),
            ..Env::default()
        };
        assert_eq!(
            detect(
                Path::new("/tmp/.mount_abc/usr/bin/guitarscore"),
                &env,
                Target::Linux,
                true,
                &probe
            ),
            Layout::AppImage {
                file: PathBuf::from("/home/me/Applications/GuitarScore-1.0.AppImage")
            }
        );
    }

    #[test]
    fn an_unwritable_appimage_is_refused() {
        let probe = FakeProbe::default().file("/opt/GuitarScore.AppImage");
        let env = Env {
            appimage: Some(PathBuf::from("/opt/GuitarScore.AppImage")),
            ..Env::default()
        };
        assert!(matches!(
            detect(
                Path::new("/tmp/.mount/usr/bin/guitarscore"),
                &env,
                Target::Linux,
                true,
                &probe
            ),
            Layout::ReadOnly { .. }
        ));
    }

    #[test]
    fn a_tarball_folder_is_a_directory_install() {
        let probe = FakeProbe::default()
            .file("/home/me/.local/guitarscore/guitarscore")
            .file("/home/me/.local/guitarscore/gscore-cli")
            .writable("/home/me/.local/guitarscore");
        assert_eq!(
            detect(
                Path::new("/home/me/.local/guitarscore/guitarscore"),
                &Env::default(),
                Target::Linux,
                true,
                &probe
            ),
            Layout::Directory {
                root: PathBuf::from("/home/me/.local/guitarscore"),
                kind: DirectoryKind::LinuxTarball
            }
        );
    }

    #[test]
    fn a_windows_zip_folder_is_a_directory_install() {
        let probe = FakeProbe::default()
            .file(r"C:/Users/me/Programs/GuitarScore/guitarscore.exe")
            .file(r"C:/Users/me/Programs/GuitarScore/gscore-cli.exe")
            .writable(r"C:/Users/me/Programs/GuitarScore");
        assert_eq!(
            detect(
                Path::new(r"C:/Users/me/Programs/GuitarScore/guitarscore.exe"),
                &Env::default(),
                Target::Windows,
                true,
                &probe
            ),
            Layout::Directory {
                root: PathBuf::from(r"C:/Users/me/Programs/GuitarScore"),
                kind: DirectoryKind::WindowsZip
            }
        );
    }

    #[test]
    fn a_read_only_install_is_refused() {
        let probe = FakeProbe::default()
            .file("/opt/guitarscore/guitarscore")
            .file("/opt/guitarscore/gscore-cli");
        assert!(matches!(
            detect(
                Path::new("/opt/guitarscore/guitarscore"),
                &Env::default(),
                Target::Linux,
                true,
                &probe
            ),
            Layout::ReadOnly { .. }
        ));
    }

    #[test]
    fn package_managers_own_their_copies() {
        let probe = FakeProbe::default().file("/usr/bin/guitarscore");
        assert_eq!(
            detect(
                Path::new("/usr/bin/guitarscore"),
                &Env::default(),
                Target::Linux,
                true,
                &probe
            ),
            Layout::PackageManaged {
                what: "your package manager".to_owned()
            }
        );

        let probe = FakeProbe::default().file("/snap/guitarscore/1/bin/guitarscore");
        let env = Env {
            snap: Some(PathBuf::from("/snap/guitarscore/1")),
            ..Env::default()
        };
        assert_eq!(
            detect(
                Path::new("/snap/guitarscore/1/bin/guitarscore"),
                &env,
                Target::Linux,
                true,
                &probe
            ),
            Layout::PackageManaged {
                what: "Snap".to_owned()
            }
        );

        let probe = FakeProbe::default()
            .file("/app/bin/guitarscore")
            .dir("/.flatpak-info");
        assert_eq!(
            detect(
                Path::new("/app/bin/guitarscore"),
                &Env::default(),
                Target::Linux,
                true,
                &probe
            ),
            Layout::PackageManaged {
                what: "Flatpak".to_owned()
            }
        );
    }

    #[test]
    fn a_mac_bundle_is_replaced_whole() {
        let probe = FakeProbe::default()
            .file("/Users/me/Applications/GuitarScore.app/Contents/MacOS/guitarscore")
            .writable("/Users/me/Applications");
        assert_eq!(
            detect(
                Path::new("/Users/me/Applications/GuitarScore.app/Contents/MacOS/guitarscore"),
                &Env::default(),
                Target::MacOs,
                true,
                &probe
            ),
            Layout::MacBundle {
                bundle: PathBuf::from("/Users/me/Applications/GuitarScore.app")
            }
        );
    }

    #[test]
    fn an_unknown_folder_points_at_the_release_page() {
        let probe = FakeProbe::default()
            .file("/home/me/bin/guitarscore")
            .writable("/home/me/bin");
        assert_eq!(
            detect(
                Path::new("/home/me/bin/guitarscore"),
                &Env::default(),
                Target::Linux,
                true,
                &probe
            ),
            Layout::Unknown
        );
    }

    #[test]
    fn an_entry_and_install_root_come_from_the_layout() {
        let layout = Layout::Directory {
            root: PathBuf::from("/home/me/g"),
            kind: DirectoryKind::LinuxTarball,
        };
        assert_eq!(layout.install_root(), Some(Path::new("/home/me/g")));
        assert_eq!(
            layout.entry(),
            Some(PathBuf::from("/home/me/g/guitarscore"))
        );
        assert_eq!(layout.refusal(), None);
        assert!(Layout::SourceCheckout.refusal().is_some());
    }

    #[test]
    fn a_copy_is_offered_only_where_a_folder_can_really_be_created() {
        let dir =
            std::env::temp_dir().join(format!("gscore-update-writable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("guitarscore");
        std::fs::create_dir_all(&root).unwrap();
        let layout = Layout::Directory {
            root: root.clone(),
            kind: DirectoryKind::LinuxTarball,
        };
        assert_eq!(confirm_writable(layout.clone()), layout);
        // The test folders are removed again.
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);

        // A folder that cannot hold a new one (here: it does not exist) is refused.
        let gone = Layout::AppImage {
            file: dir.join("missing").join("GuitarScore.AppImage"),
        };
        assert!(matches!(
            confirm_writable(gone),
            Layout::ReadOnly { path, .. } if path == dir.join("missing")
        ));
        // Layouts that never replace themselves pass through untouched.
        assert_eq!(confirm_writable(Layout::Unknown), Layout::Unknown);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
