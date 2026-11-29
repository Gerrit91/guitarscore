//! Where plugin libraries are installed, and finding them there. Only file names are
//! looked at: no library is opened here.

use std::path::{Path, PathBuf};

/// How deep to look below a plugin folder (vendors nest their plugins in folders).
const MAX_DEPTH: usize = 6;
/// At most this many libraries are listed (a folder full of links must not run away).
const MAX_BUNDLES: usize = 10_000;

/// The folders plugins are installed in on this system: the user's own standard folders,
/// then the system's. Both formats are searched in every folder, so the one folder list in
/// Settings covers CLAP and VST3 alike.
pub fn default_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    // CLAP's own `CLAP_PATH` comes first (CLAP's specification).
    if let Some(paths) = std::env::var_os("CLAP_PATH") {
        dirs.extend(std::env::split_paths(&paths));
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if cfg!(target_os = "macos") {
        if let Some(home) = &home {
            dirs.push(home.join("Library/Audio/Plug-Ins/CLAP"));
            dirs.push(home.join("Library/Audio/Plug-Ins/VST3"));
        }
        dirs.push(PathBuf::from("/Library/Audio/Plug-Ins/CLAP"));
        dirs.push(PathBuf::from("/Library/Audio/Plug-Ins/VST3"));
    } else if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(PathBuf::from(local).join("Programs\\Common\\CLAP"));
        }
        if let Some(common) = std::env::var_os("COMMONPROGRAMFILES") {
            let common = PathBuf::from(common);
            dirs.push(common.join("CLAP"));
            dirs.push(common.join("VST3"));
        }
    } else {
        if let Some(home) = &home {
            dirs.push(home.join(".clap"));
            dirs.push(home.join(".vst3"));
        }
        dirs.push(PathBuf::from("/usr/lib/clap"));
        dirs.push(PathBuf::from("/usr/lib/vst3"));
        dirs.push(PathBuf::from("/usr/local/lib/clap"));
        dirs.push(PathBuf::from("/usr/local/lib/vst3"));
    }
    dirs
}

/// The plugin libraries (`.clap` files, `.vst3` bundles, or bundles on macOS) in `dirs` and
/// below, sorted, each once. Folders that cannot be read are skipped.
pub fn bundles_in(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in dirs {
        if is_bundle(dir) {
            found.push(dir.clone());
        } else {
            walk(dir, 0, &mut found);
        }
    }
    found.sort();
    found.dedup();
    found
}

fn walk(dir: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    if depth > MAX_DEPTH || found.len() >= MAX_BUNDLES {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if found.len() >= MAX_BUNDLES {
            return;
        }
        let path = entry.path();
        if is_bundle(&path) {
            found.push(path);
        } else if path.is_dir() {
            walk(&path, depth.saturating_add(1), found);
        }
    }
}

/// A `.clap` or `.vst3` by its name: a file, or a bundle folder (macOS for CLAP, all
/// systems for VST3, and a single `.vst3` file on Windows).
fn is_bundle(path: &Path) -> bool {
    let Some(extension) = path.extension() else {
        return false;
    };
    let clap = extension.eq_ignore_ascii_case("clap");
    let vst3 = extension.eq_ignore_ascii_case("vst3");
    (clap || vst3) && (path.is_file() || path.is_dir())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("gscore-plugin-scan-{name}-{}", std::process::id()))
    }

    #[test]
    fn finds_libraries_in_nested_folders_once() {
        let root = root("nested");
        let nested = root.join("Vendor").join("Deeper");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(root.join("a.clap"), b"").unwrap();
        std::fs::write(nested.join("b.CLAP"), b"").unwrap();
        std::fs::write(nested.join("readme.txt"), b"").unwrap();
        let found = bundles_in(&[root.clone(), root.clone(), root.join("missing")]);
        assert_eq!(
            found,
            vec![root.join("Vendor/Deeper/b.CLAP"), root.join("a.clap")]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn finds_vst3_bundles_and_never_walks_into_them() {
        let root = root("vst3");
        let bundle = root.join("Vendor").join("Reverb.vst3");
        let contents = bundle.join("Contents").join("x86_64-linux");
        std::fs::create_dir_all(&contents).unwrap();
        std::fs::write(contents.join("Reverb.so"), b"").unwrap();
        let found = bundles_in(std::slice::from_ref(&root));
        assert_eq!(found, vec![bundle]);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_system_folders_are_listed() {
        assert!(!default_dirs().is_empty());
    }
}
