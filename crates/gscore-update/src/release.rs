//! Choosing the release asset for this install, and reading its published checksum.

use crate::detect::Layout;
use crate::error::{Error, Result};

/// One file on the release page, as GitHub's answer describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseAsset {
    /// Its file name (`guitarscore-v0.3.0-x86_64-unknown-linux-gnu.zip`).
    pub name: String,
    /// The HTTPS link GitHub gives it.
    pub url: String,
    /// Its size in bytes, as GitHub claims. Checked against the download anyway.
    pub size: u64,
}

/// The checksum file every release carries.
pub const CHECKSUMS_NAME: &str = "SHA256SUMS";

/// The asset that updates `layout`, if the release has one.
///
/// A Linux folder gets the `.zip` when the release has one (the bounded reader the updater
/// already ships) and the `.tar.gz` otherwise. The AppImage is a single file, and macOS
/// always gets the universal bundle zip.
pub fn pick_asset<'a>(assets: &'a [ReleaseAsset], layout: &Layout) -> Result<&'a ReleaseAsset> {
    // In order of preference: a Linux folder prefers the zip (the reader the updater
    // already ships) and falls back to the tarball only when the release has no zip.
    let suffixes: &[&str] = match layout {
        Layout::AppImage { .. } => &["x86_64.AppImage"],
        Layout::Directory {
            kind: crate::detect::DirectoryKind::LinuxTarball,
            ..
        } => &[
            "x86_64-unknown-linux-gnu.zip",
            "x86_64-unknown-linux-gnu.tar.gz",
        ],
        Layout::Directory {
            kind: crate::detect::DirectoryKind::WindowsZip,
            ..
        } => &["x86_64-pc-windows-msvc.zip"],
        Layout::MacBundle { .. } => &["universal-apple-darwin.zip"],
        Layout::PackageManaged { .. }
        | Layout::ReadOnly { .. }
        | Layout::SourceCheckout
        | Layout::Unknown => {
            return Err(Error::NotSupported(
                layout
                    .refusal()
                    .unwrap_or_else(|| "this copy cannot replace itself".to_owned()),
            ));
        }
    };
    for suffix in suffixes {
        if let Some(asset) = assets
            .iter()
            .find(|asset| asset.name.ends_with(suffix) && asset.size > 0)
        {
            return Ok(asset);
        }
    }
    Err(Error::NotSupported(
        "the release has no archive for this copy".to_owned(),
    ))
}

/// The `SHA256SUMS` asset, which every release carries.
pub fn checksums_asset(assets: &[ReleaseAsset]) -> Option<&ReleaseAsset> {
    assets.iter().find(|asset| asset.name == CHECKSUMS_NAME)
}

/// The hash `SHA256SUMS` gives `name`, or an error naming what is missing.
///
/// Lines are `sha256  name` (two spaces, as `sha256sum` writes them) or
/// `sha256 *name` (binary mode). A malformed line is ignored; a well-formed line for the
/// wanted name wins.
pub fn checksum_for(text: &str, name: &str) -> Result<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((hash, rest)) = line.split_once(char::is_whitespace) else {
            continue;
        };
        let rest = rest.trim_start_matches([' ', '*']);
        if rest != name {
            continue;
        }
        let hash = hash.to_ascii_lowercase();
        if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(hash);
        }
        return Err(Error::Archive(format!(
            "the checksum for {name} in {CHECKSUMS_NAME} is not a SHA-256"
        )));
    }
    Err(Error::Archive(format!(
        "{CHECKSUMS_NAME} has no checksum for {name}"
    )))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::detect::{DirectoryKind, Layout};
    use std::path::PathBuf;

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_owned(),
            url: format!("https://github.com/Gerrit91/guitarscore/releases/download/v1/{name}"),
            size: 42,
        }
    }

    #[test]
    fn each_layout_gets_its_own_asset() {
        let assets = vec![
            asset("GuitarScore-v1-x86_64.AppImage"),
            asset("guitarscore-v1-x86_64-unknown-linux-gnu.zip"),
            asset("guitarscore-v1-x86_64-unknown-linux-gnu.tar.gz"),
            asset("guitarscore-v1-x86_64-pc-windows-msvc.zip"),
            asset("guitarscore-v1-universal-apple-darwin.zip"),
        ];
        let appimage = Layout::AppImage {
            file: PathBuf::from("/home/me/GuitarScore.AppImage"),
        };
        assert_eq!(
            pick_asset(&assets, &appimage).unwrap().name,
            "GuitarScore-v1-x86_64.AppImage"
        );
        let linux = Layout::Directory {
            root: PathBuf::from("/home/me/guitarscore"),
            kind: DirectoryKind::LinuxTarball,
        };
        assert_eq!(
            pick_asset(&assets, &linux).unwrap().name,
            "guitarscore-v1-x86_64-unknown-linux-gnu.zip"
        );
        let windows = Layout::Directory {
            root: PathBuf::from(r"C:\GuitarScore"),
            kind: DirectoryKind::WindowsZip,
        };
        assert_eq!(
            pick_asset(&assets, &windows).unwrap().name,
            "guitarscore-v1-x86_64-pc-windows-msvc.zip"
        );
        let mac = Layout::MacBundle {
            bundle: PathBuf::from("/Applications/GuitarScore.app"),
        };
        assert_eq!(
            pick_asset(&assets, &mac).unwrap().name,
            "guitarscore-v1-universal-apple-darwin.zip"
        );
    }

    #[test]
    fn a_linux_folder_takes_the_tarball_when_there_is_no_zip() {
        let assets = vec![
            asset("guitarscore-v1-x86_64-unknown-linux-gnu.tar.gz"),
            asset("GuitarScore-v1-x86_64.AppImage"),
        ];
        let linux = Layout::Directory {
            root: PathBuf::from("/home/me/guitarscore"),
            kind: DirectoryKind::LinuxTarball,
        };
        assert_eq!(
            pick_asset(&assets, &linux).unwrap().name,
            "guitarscore-v1-x86_64-unknown-linux-gnu.tar.gz"
        );
    }

    #[test]
    fn a_copy_that_cannot_update_is_refused() {
        for layout in [
            Layout::SourceCheckout,
            Layout::Unknown,
            Layout::PackageManaged {
                what: "Snap".to_owned(),
            },
            Layout::ReadOnly {
                path: PathBuf::from("/opt"),
                what: "the install folder".to_owned(),
            },
        ] {
            assert!(pick_asset(&[], &layout).is_err());
        }
    }

    #[test]
    fn checksums_are_read_in_both_sha256sum_spellings() {
        let hash = "a".repeat(64);
        let text = format!(
            "{hash}  guitarscore-v1-x86_64-unknown-linux-gnu.zip\n\
             {hash} *other.zip\n"
        );
        assert_eq!(
            checksum_for(&text, "guitarscore-v1-x86_64-unknown-linux-gnu.zip").unwrap(),
            hash
        );
        assert!(checksum_for(&text, "missing.zip").is_err());
        assert!(checksum_for("not a hash  x.zip", "x.zip").is_err());
        assert!(checksum_for("", "x.zip").is_err());
    }

    #[test]
    fn the_checksums_asset_is_found_by_its_name() {
        let assets = vec![asset(CHECKSUMS_NAME), asset("x.zip")];
        assert_eq!(checksums_asset(&assets).unwrap().name, CHECKSUMS_NAME);
        assert!(checksums_asset(&assets[1..]).is_none());
    }
}
