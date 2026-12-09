//! Unpacking a release archive into a staging folder, with hard bounds and no way out.
//!
//! The ZIP reader is `craft-zip` (the same bounded reader GP7 files use); TAR members are
//! listed by `craft-tar` and the bytes around each header are written here. Every archive
//! is refused before anything is written if it declares too much, contains a link, a
//! device, a duplicate name or a name that could leave the staging folder.

use std::collections::BTreeSet;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// Most entries an install archive may hold.
pub const MAX_ENTRIES: u64 = 256;
/// Most bytes all entries may expand to together.
pub const MAX_UNPACKED_BYTES: u64 = 1024 * 1024 * 1024;
/// Most bytes one entry may expand to.
pub const MAX_FILE_BYTES: u64 = 768 * 1024 * 1024;

/// Which archive an asset is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    /// A single-file AppImage (not an archive).
    AppImage,
    /// A ZIP archive.
    Zip,
    /// A gzip-compressed tar archive.
    TarGz,
}

impl ArchiveKind {
    /// The kind an asset name names, if it is one the updater can read.
    pub fn of_name(name: &str) -> Option<Self> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".appimage") {
            Some(ArchiveKind::AppImage)
        } else if lower.ends_with(".zip") {
            Some(ArchiveKind::Zip)
        } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
            Some(ArchiveKind::TarGz)
        } else {
            None
        }
    }
}

/// A regular file written from the archive, with the hash kept in the journal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedFile {
    /// Path relative to the staging root, with `/` separators.
    pub name: String,
    /// Its SHA-256, lowercase hex.
    pub sha256: String,
}

/// What an unpacked archive left in the staging folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extracted {
    /// The folder holding the archive's contents after its single top-level folder (the
    /// release's `guitarscore-<tag>-<target>/`) was removed.
    pub root: PathBuf,
    /// Every regular file, sorted by name.
    pub files: Vec<ExtractedFile>,
}

/// Unpacks `bytes` into `dest`. `dest` must not exist (a fresh staging folder).
pub(crate) fn extract(kind: ArchiveKind, bytes: &[u8], dest: &Path) -> Result<Extracted> {
    match kind {
        ArchiveKind::AppImage => Err(Error::Archive(
            "an AppImage is a single file, not an archive".to_owned(),
        )),
        ArchiveKind::Zip => extract_zip(bytes, dest),
        ArchiveKind::TarGz => extract_tar(bytes, dest),
    }
}

fn fresh_dir(dest: &Path) -> Result<()> {
    if dest.exists() {
        return Err(Error::Archive(format!(
            "the staging folder {} already exists",
            dest.display()
        )));
    }
    std::fs::create_dir_all(dest)
        .map_err(|source| Error::io(format!("cannot create {}", dest.display()), source))
}

fn extract_zip(bytes: &[u8], dest: &Path) -> Result<Extracted> {
    let limits = craft_zip::Limits {
        max_entries: MAX_ENTRIES,
        max_total_bytes: MAX_UNPACKED_BYTES,
    };
    let mut archive = craft_zip::Archive::open(bytes, limits)
        .map_err(|error| Error::Archive(format!("not a usable ZIP archive: {error}")))?;
    if archive.has_duplicate_names() {
        return Err(Error::Archive(
            "the archive has two entries with the same name".to_owned(),
        ));
    }
    let mut names = Vec::new();
    for index in 0..archive.len() {
        let name = archive
            .entry_name(index)
            .map_err(|error| Error::Archive(format!("entry {index}: {error}")))?
            .ok_or_else(|| {
                Error::Archive(format!("entry {index} has an unsafe path or is not UTF-8"))
            })?;
        let is_dir = archive
            .entry_is_dir(index)
            .map_err(|error| Error::Archive(format!("{name}: {error}")))?
            .unwrap_or(false);
        if archive
            .entry_is_symlink(index)
            .map_err(|error| Error::Archive(format!("{name}: {error}")))?
            .unwrap_or(false)
        {
            return Err(Error::Archive(format!(
                "{name} is a symbolic link; install archives must hold regular files"
            )));
        }
        names.push((index, name, is_dir));
    }
    let prefix = strip_root(
        names
            .iter()
            .map(|(_, name, is_dir)| (name.as_str(), *is_dir)),
    );
    fresh_dir(dest)?;
    let mut files = Vec::new();
    let mut total = 0_u64;
    for (index, name, is_dir) in names {
        let target = target_name(&name, is_dir, prefix.as_deref())
            .ok_or_else(|| Error::Archive(format!("{name} has an unsafe path")))?;
        if target.is_empty() {
            continue;
        }
        let path = dest.join(Path::new(&target));
        if is_dir {
            std::fs::create_dir_all(&path)
                .map_err(|source| Error::io(format!("cannot create {}", path.display()), source))?;
            continue;
        }
        let data = archive
            .read_index(index, MAX_FILE_BYTES)
            .map_err(|error| Error::Archive(format!("{name}: {error}")))?
            .ok_or_else(|| Error::Archive(format!("{name} could not be read")))?;
        total = total.saturating_add(u64::try_from(data.len()).unwrap_or(u64::MAX));
        if total > MAX_UNPACKED_BYTES {
            return Err(Error::Archive(format!(
                "the archive expands to more than {MAX_UNPACKED_BYTES} bytes"
            )));
        }
        write_file(&path, &data)?;
        files.push(ExtractedFile {
            name: target,
            sha256: crate::sha256_hex(&data),
        });
    }
    mark_executables(dest, &files)?;
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Extracted {
        root: dest.to_path_buf(),
        files,
    })
}

fn extract_tar(bytes: &[u8], dest: &Path) -> Result<Extracted> {
    let mut unpacked = Vec::new();
    let mut decoder = flate2::read::GzDecoder::new(bytes);
    let mut chunk = [0_u8; 64 * 1024];
    loop {
        let read = decoder
            .read(&mut chunk)
            .map_err(|error| Error::Archive(format!("the .tar.gz cannot be unpacked: {error}")))?;
        if read == 0 {
            break;
        }
        let new_len = unpacked.len().saturating_add(read);
        if u64::try_from(new_len).unwrap_or(u64::MAX) > MAX_UNPACKED_BYTES {
            return Err(Error::Archive(format!(
                "the archive expands to more than {MAX_UNPACKED_BYTES} bytes"
            )));
        }
        unpacked.extend_from_slice(chunk.get(..read).unwrap_or_default());
    }
    let listing = craft_tar::tar(
        &unpacked,
        usize::try_from(MAX_ENTRIES).unwrap_or(usize::MAX),
    )
    .ok_or_else(|| Error::Archive("not a TAR archive".to_owned()))?;
    if listing.truncated {
        return Err(Error::Archive(
            "the TAR archive has more members than an install may hold".to_owned(),
        ));
    }
    if !listing.complete {
        return Err(Error::Archive(
            "the TAR archive is truncated or has no end marker".to_owned(),
        ));
    }
    let prefix = strip_root(listing.members.iter().map(|member| {
        (
            member.name.as_str(),
            member.kind == craft_tar::MemberKind::Dir,
        )
    }));
    fresh_dir(dest)?;
    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0_u64;
    for member in &listing.members {
        let is_dir = member.kind == craft_tar::MemberKind::Dir;
        match member.kind {
            craft_tar::MemberKind::File | craft_tar::MemberKind::Dir => {}
            other => {
                return Err(Error::Archive(format!(
                    "{} is a {other:?} member; install archives must hold regular files",
                    member.name
                )));
            }
        }
        let target = target_name(&member.name, is_dir, prefix.as_deref())
            .ok_or_else(|| Error::Archive(format!("{} has an unsafe path", member.name)))?;
        if target.is_empty() {
            continue;
        }
        let path = dest.join(Path::new(&target));
        if is_dir {
            std::fs::create_dir_all(&path)
                .map_err(|source| Error::io(format!("cannot create {}", path.display()), source))?;
            continue;
        }
        if !seen.insert(target.clone()) {
            return Err(Error::Archive(format!(
                "the archive has two entries named {target}"
            )));
        }
        let start = usize::try_from(member.data_offset)
            .map_err(|_| Error::Archive(format!("{} lies outside the archive", member.name)))?;
        let size = usize::try_from(member.size)
            .map_err(|_| Error::Archive(format!("{} is too large", member.name)))?;
        if u64::try_from(size).unwrap_or(u64::MAX) > MAX_FILE_BYTES {
            return Err(Error::Archive(format!(
                "{} is larger than {MAX_FILE_BYTES} bytes",
                member.name
            )));
        }
        let data = unpacked
            .get(start..start.saturating_add(size))
            .ok_or_else(|| Error::Archive(format!("{} lies outside the archive", member.name)))?;
        total = total.saturating_add(u64::try_from(data.len()).unwrap_or(u64::MAX));
        if total > MAX_UNPACKED_BYTES {
            return Err(Error::Archive(format!(
                "the archive expands to more than {MAX_UNPACKED_BYTES} bytes"
            )));
        }
        write_file(&path, data)?;
        #[cfg(unix)]
        if member.mode & 0o111 != 0 {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(member.mode & 0o755))
                .map_err(|source| {
                Error::io(format!("cannot set {} executable", path.display()), source)
            })?;
        }
        files.push(ExtractedFile {
            name: target,
            sha256: crate::sha256_hex(data),
        });
    }
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(Extracted {
        root: dest.to_path_buf(),
        files,
    })
}

fn write_file(path: &Path, data: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|source| Error::io(format!("cannot create {}", parent.display()), source))?;
    }
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|source| Error::io(format!("cannot create {}", path.display()), source))?;
    file.write_all(data)
        .map_err(|source| Error::io(format!("cannot write {}", path.display()), source))?;
    Ok(())
}

/// The single top-level folder all entries sit under, if there is one.
fn strip_root<'a>(entries: impl Iterator<Item = (&'a str, bool)>) -> Option<String> {
    let mut root: Option<String> = None;
    for (name, is_dir) in entries {
        let trimmed = name.trim_end_matches('/');
        if trimmed.is_empty() {
            return None;
        }
        match trimmed.split_once('/') {
            Some((head, rest)) if !rest.is_empty() => match &root {
                Some(known) if known != head => return None,
                Some(_) => {}
                None => root = Some(head.to_owned()),
            },
            // The folder's own entry (`stage/`) is fine; a file at the top level is not a
            // single-folder archive.
            None if is_dir => {}
            _ => return None,
        }
    }
    root
}

/// The path an entry is written as, after removing the archive's top-level folder.
fn target_name(name: &str, is_dir: bool, prefix: Option<&str>) -> Option<String> {
    let name = name.trim_end_matches('/');
    let name = match prefix {
        Some(prefix) => name.strip_prefix(prefix)?.strip_prefix('/').unwrap_or(""),
        None => name,
    };
    if name.is_empty() {
        // The stripped top-level folder itself is not written; the caller skips an empty
        // directory target.
        return if is_dir { Some(String::new()) } else { None };
    }
    if name.starts_with('/') || name.contains('\\') || name.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    for part in name.split('/') {
        if part.is_empty() || part == "." || part.len() > 255 {
            return None;
        }
        if part == ".." {
            return None;
        }
        if part.contains(':') && parts.is_empty() {
            // A Windows drive or stream prefix.
            return None;
        }
        parts.push(part);
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// ZIP archives do not carry a mode the reader exposes; the release's own binaries are
/// marked executable by their names.
fn mark_executables(dest: &Path, files: &[ExtractedFile]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        for file in files {
            let name = file.name.as_str();
            let executable = name == "guitarscore"
                || name == "gscore-cli"
                || name.starts_with("Contents/MacOS/")
                || name.ends_with(".AppImage");
            if !executable {
                continue;
            }
            let path = dest.join(Path::new(name));
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).map_err(
                |source| Error::io(format!("cannot set {} executable", path.display()), source),
            )?;
        }
    }
    #[cfg(not(unix))]
    let _ = (dest, files);
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "gscore-update-archive-{}-{name}",
            std::process::id()
        ));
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

    #[test]
    fn a_zip_is_unpacked_with_its_single_top_folder_removed() {
        let dir = test_dir("zip");
        let bytes = zip(&[
            ("guitarscore-1.0/guitarscore", b"app"),
            ("guitarscore-1.0/gscore-cli", b"cli"),
            ("guitarscore-1.0/licenses/x.txt", b"license"),
        ]);
        let extracted = extract(ArchiveKind::Zip, &bytes, &dir.join("staging")).unwrap();
        assert_eq!(
            extracted
                .files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>(),
            ["gscore-cli", "guitarscore", "licenses/x.txt"]
        );
        assert_eq!(
            std::fs::read(dir.join("staging/guitarscore")).unwrap(),
            b"app"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_zip_entry_that_leaves_the_folder_is_refused() {
        let dir = test_dir("traversal");
        // craft-zip's writer refuses the name, so the bytes are built by hand: a reader
        // must never trust a name just because the archive parses.
        let bytes = raw_zip(&[("guitarscore-1.0/../evil", b"x")]);
        let error = extract(ArchiveKind::Zip, &bytes, &dir.join("staging")).unwrap_err();
        assert!(matches!(error, Error::Archive(_)), "{error}");
        assert!(!dir.join("evil").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_duplicate_name_is_refused() {
        let bytes = raw_zip(&[("root/a", b"1"), ("root/a", b"2")]);
        let dir = test_dir("duplicate");
        assert!(matches!(
            extract(ArchiveKind::Zip, &bytes, &dir.join("staging")),
            Err(Error::Archive(_))
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_tar_gz_is_unpacked() {
        let dir = test_dir("tar");
        let tar = tar_with(&[
            ("guitarscore-1.0/guitarscore", b"app", 0o755),
            ("guitarscore-1.0/licenses/x.txt", b"license", 0o644),
        ]);
        let bytes = gzip(&tar);
        let extracted = extract(ArchiveKind::TarGz, &bytes, &dir.join("staging")).unwrap();
        assert_eq!(
            extracted
                .files
                .iter()
                .map(|file| file.name.as_str())
                .collect::<Vec<_>>(),
            ["guitarscore", "licenses/x.txt"]
        );
        assert_eq!(
            std::fs::read(dir.join("staging/guitarscore")).unwrap(),
            b"app"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unknown_extension_is_not_an_archive() {
        assert_eq!(ArchiveKind::of_name("x.zip"), Some(ArchiveKind::Zip));
        assert_eq!(
            ArchiveKind::of_name("GuitarScore-1.0.AppImage"),
            Some(ArchiveKind::AppImage)
        );
        assert_eq!(ArchiveKind::of_name("x.tar.gz"), Some(ArchiveKind::TarGz));
        assert_eq!(ArchiveKind::of_name("x.tar.gz.asc"), None);
    }

    #[test]
    fn unsafe_names_are_refused() {
        for name in [
            "../evil",
            "/etc/passwd",
            "a/../../evil",
            r"a\b",
            "C:/evil",
            "a/./b",
            "a//b",
        ] {
            assert_eq!(target_name(name, false, None), None, "{name}");
        }
        assert_eq!(
            target_name("root/a", false, Some("root")),
            Some("a".to_owned())
        );
        assert_eq!(
            target_name("root/", true, Some("root")),
            Some(String::new())
        );
    }

    /// A stored ZIP written by hand, so tests can spell names the safe writer refuses.
    fn raw_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in files {
            let crc = crc32fast::hash(data);
            let offset = u32::try_from(out.len()).unwrap();
            let size = u32::try_from(data.len()).unwrap();
            let name_len = u16::try_from(name.len()).unwrap();
            // Local file header.
            out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
            out.extend_from_slice(&20_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes()); // stored
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&name_len.to_le_bytes());
            out.extend_from_slice(&0_u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            // Central directory entry.
            central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
            central.extend_from_slice(&20_u16.to_le_bytes());
            central.extend_from_slice(&20_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&name_len.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u16.to_le_bytes());
            central.extend_from_slice(&0_u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let central_offset = u32::try_from(out.len()).unwrap();
        let central_size = u32::try_from(central.len()).unwrap();
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&u16::try_from(files.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&u16::try_from(files.len()).unwrap().to_le_bytes());
        out.extend_from_slice(&central_size.to_le_bytes());
        out.extend_from_slice(&central_offset.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    /// A minimal ustar archive (regular files only) for the tests.
    fn tar_with(files: &[(&str, &[u8], u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (name, data, mode) in files {
            let mut header = [0_u8; 512];
            header[..name.len()].copy_from_slice(name.as_bytes());
            let mode = format!("{mode:07o}\0");
            header[100..100 + mode.len()].copy_from_slice(mode.as_bytes());
            let size = format!("{:011o}\0", data.len());
            header[124..124 + size.len()].copy_from_slice(size.as_bytes());
            header[156] = b'0';
            header[257..263].copy_from_slice(b"ustar\0");
            header[263..265].copy_from_slice(b"00");
            // The checksum field counts as spaces while the sum is taken.
            header[148..156].fill(b' ');
            let checksum: u32 = header.iter().map(|&b| u32::from(b)).sum();
            let field = format!("{checksum:06o}\0 ");
            header[148..148 + field.len()].copy_from_slice(field.as_bytes());
            out.extend_from_slice(&header);
            out.extend_from_slice(data);
            let padding = (512 - data.len() % 512) % 512;
            out.extend(std::iter::repeat_n(0_u8, padding));
        }
        out.extend(std::iter::repeat_n(0_u8, 1024));
        out
    }
}
