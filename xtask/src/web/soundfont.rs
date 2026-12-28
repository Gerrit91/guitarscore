//! The browser build's bundled SoundFont: takes GeneralUser GS as `crate::sounds` downloaded
//! and checked it, compresses its samples (SF3, see `sf3.rs`; about 5.5 MB instead of 30.8),
//! puts that into the site with the license, and writes the manifest the page uses to find
//! it.
//!
//! Source: <https://github.com/mrbumpy409/GeneralUser-GS> v2.0.3 (2026-02-23), at commit
//! `97049183643d5fc5a9322a69c5b09efb667c6c3a`. The author asks for a copy of one's own instead
//! of links to those files, so the site and guitarscore-sounds each have one.

use std::path::{Path, PathBuf};

use craft_xtask::fetch::sha256_hex;

use crate::TaskResult;

/// The file in `assets/sounds.txt`.
pub(crate) const LISTED: &str = "soundfonts/GeneralUser-GS-2.0.3.sf2";
/// The site's file name before its content hash: `GeneralUser-GS-2.0.3-1a2b3c4d.sf3`. The
/// hash makes a differently encoded file (another ffmpeg) a new URL, so no browser keeps a
/// cached copy that does not match the manifest.
const SITE_STEM: &str = "GeneralUser-GS-2.0.3";
/// The display name in the manifest and the app.
pub(crate) const NAME: &str = "GeneralUser GS 2.0.3";
/// The license in the upstream repository at the same commit.
pub(crate) const LICENSE_FILE: &str = "GeneralUser-GS-LICENSE.txt";
/// The smallest file accepted from `--soundfont` (a real GM SoundFont is far larger).
const MIN_LOCAL_BYTES: u64 = 1_000_000;

/// Which SoundFont the site gets.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    /// GeneralUser GS from `assets/`, where `crate::sounds` put it.
    Bundled,
    /// Use a local file; its size and RIFF header are checked, not its hash.
    Local(PathBuf),
    /// No SoundFont: playback is silent, and the build says so.
    None,
}

/// Puts the SoundFont, its license and `soundfont.json` into `out/assets/soundfonts`.
pub(crate) fn install(root: &Path, out: &Path, source: &Source) -> TaskResult {
    let dir = out.join("assets").join("soundfonts");
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let (file_name, display_name, bytes) = match source {
        Source::None => {
            println!("web: --no-soundfont: the site has no SoundFont and playback is silent");
            return Ok(());
        }
        Source::Local(path) => local(path, &dir)?,
        Source::Bundled => bundled(root, &dir)?,
    };
    let hash = sha256_hex(&bytes);
    let manifest = manifest_json(&file_name, &display_name, bytes.len(), &hash);
    std::fs::write(dir.join("soundfont.json"), manifest)
        .map_err(|e| format!("cannot write the SoundFont manifest: {e}"))?;
    println!(
        "web: SoundFont {file_name}: {} (sha256 {hash})",
        human(u64::try_from(bytes.len()).unwrap_or(u64::MAX))
    );
    Ok(())
}

/// Reports the SoundFont's size in the site (raw and gzip), for the release notes.
pub(crate) fn report_size(out: &Path) {
    let dir = out.join("assets").join("soundfonts");
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        let is_font = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("sf2") || ext.eq_ignore_ascii_case("sf3"));
        let Ok(meta) = std::fs::metadata(&path) else {
            continue;
        };
        if !is_font {
            continue;
        }
        let gzip = crate::web::compressed_size("gzip", &["-9", "-c"], &path).unwrap_or(0);
        println!(
            "web: assets/soundfonts/{}: {} raw, {} gzip",
            path.file_name().unwrap_or_default().to_string_lossy(),
            human(meta.len()),
            human(gzip)
        );
    }
}

/// A local file the user chose.
fn local(path: &Path, dir: &Path) -> Result<(String, String, Vec<u8>), String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("cannot read the SoundFont {}: {e}", path.display()))?;
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    if size < MIN_LOCAL_BYTES {
        return Err(format!(
            "{} is {size} bytes, too small for a SoundFont",
            path.display()
        ));
    }
    if !looks_like_soundfont(&bytes) {
        return Err(format!(
            "{} does not start with a SoundFont header (RIFF/sfbk)",
            path.display()
        ));
    }
    let name = path
        .file_name()
        .map(|name| sanitize(&name.to_string_lossy()))
        .unwrap_or_else(|| "SoundFont.sf2".to_owned());
    let display = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "SoundFont".to_owned());
    std::fs::write(dir.join(&name), &bytes)
        .map_err(|e| format!("cannot write the SoundFont into the site: {e}"))?;
    // Not GeneralUser GS's license: whoever chose this file brings its own terms.
    println!(
        "web: {} is not the bundled font: add its license to the site yourself",
        path.display()
    );
    Ok((name, display, bytes))
}

/// GeneralUser GS, compressed.
fn bundled(root: &Path, dir: &Path) -> Result<(String, String, Vec<u8>), String> {
    let cache_dir = root.join("target").join("web-soundfont");
    std::fs::create_dir_all(&cache_dir)
        .map_err(|e| format!("cannot create {}: {e}", cache_dir.display()))?;
    let from = root.join("assets").join(LISTED);
    let bytes = std::fs::read(&from)
        .map_err(|e| format!("cannot read the SoundFont {}: {e}", from.display()))?;
    let compressed = compressed(&cache_dir, &bytes)?;
    let name = format!("{SITE_STEM}-{}.sf3", &sha256_hex(&compressed)[..8]);
    std::fs::write(dir.join(&name), &compressed)
        .map_err(|e| format!("cannot write the SoundFont into the site: {e}"))?;
    copy_license(root, dir)?;
    Ok((name, NAME.to_owned(), compressed))
}

/// The SF3 of the checked `sf2`, from the cache or compressed once (a few seconds).
fn compressed(cache_dir: &Path, sf2: &[u8]) -> Result<Vec<u8>, String> {
    let cached = cache_dir.join(format!("{SITE_STEM}-q{}-packed.sf3", super::sf3::QUALITY));
    if !super::sf3::is_compressed(&cached) {
        println!(
            "web: compressing the SoundFont's samples (Ogg Vorbis q{})",
            super::sf3::QUALITY
        );
        let bytes = super::sf3::compress(sf2)?;
        let temporary = cached.with_extension("part");
        std::fs::write(&temporary, &bytes)
            .and_then(|()| std::fs::rename(&temporary, &cached))
            .map_err(|e| format!("cannot keep the compressed SoundFont: {e}"))?;
    }
    std::fs::read(&cached).map_err(|e| format!("cannot read {}: {e}", cached.display()))
}

/// Copies the license committed next to the other SoundFont licenses.
fn copy_license(root: &Path, dir: &Path) -> TaskResult {
    let from = root.join("assets").join("soundfonts").join(LICENSE_FILE);
    let to = dir.join(LICENSE_FILE);
    std::fs::copy(&from, &to).map_err(|e| {
        format!(
            "cannot copy the SoundFont license {} to {}: {e}",
            from.display(),
            to.display()
        )
    })?;
    Ok(())
}

/// The manifest the page reads before fetching the font. The name carries the version, so
/// a new font gets a new URL and the service worker can drop the old cache entry.
pub(crate) fn manifest_json(file: &str, name: &str, bytes: usize, sha256: &str) -> String {
    format!(
        "{{\n  \"url\": \"{}\",\n  \"name\": \"{}\",\n  \"bytes\": {},\n  \"sha256\": \"{}\"\n}}\n",
        escape(file),
        escape(name),
        bytes,
        escape(sha256)
    )
}

/// Whether the first bytes are a SoundFont 2 RIFF container.
pub(crate) fn looks_like_soundfont(bytes: &[u8]) -> bool {
    bytes.get(..4) == Some(b"RIFF") && bytes.get(8..12) == Some(b"sfbk")
}

/// A file name safe for a URL and the filesystem.
fn sanitize(name: &str) -> String {
    let mut out: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.is_empty() || out.starts_with('.') {
        out.insert(0, '_');
    }
    out
}

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn human(bytes: u64) -> String {
    let bytes = u32::try_from(bytes).map(f64::from).unwrap_or(f64::MAX);
    if bytes >= 1024.0 * 1024.0 {
        format!("{:.2} MiB", bytes / (1024.0 * 1024.0))
    } else if bytes >= 1024.0 {
        format!("{:.0} KiB", bytes / 1024.0)
    } else {
        format!("{bytes:.0} B")
    }
}

/// The first program found on `PATH`.
pub(crate) fn which(names: &[&str]) -> Option<std::ffi::OsString> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate.into_os_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_manifest_is_the_json_the_page_reads() {
        let text = manifest_json("GeneralUser-GS-2.0.3.sf2", "GeneralUser GS 2.0.3", 12, "ab");
        assert!(text.contains("\"url\": \"GeneralUser-GS-2.0.3.sf2\""));
        assert!(text.contains("\"name\": \"GeneralUser GS 2.0.3\""));
        assert!(text.contains("\"bytes\": 12"));
        assert!(text.contains("\"sha256\": \"ab\""));
        // A quote in a name cannot break the JSON.
        let text = manifest_json("a.sf2", "a \"quoted\" font", 1, "00");
        assert!(text.contains("a \\\"quoted\\\" font"));
    }

    #[test]
    fn the_soundfont_header_and_local_names_are_checked() {
        let mut bytes = vec![0_u8; 16];
        bytes[..4].copy_from_slice(b"RIFF");
        bytes[8..12].copy_from_slice(b"sfbk");
        assert!(looks_like_soundfont(&bytes));
        bytes[8] = b'x';
        assert!(!looks_like_soundfont(&bytes));
        assert!(!looks_like_soundfont(b"RIFF"));
        assert_eq!(sanitize("My Font 1.2.sf2"), "My_Font_1.2.sf2");
        assert_eq!(sanitize("../x"), "_.._x");
    }
}
