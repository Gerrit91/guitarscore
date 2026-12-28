//! The browser build's recorded drum kits: each file under a name with its content's hash,
//! and the list the page finds it by. A page fetches a kit when a song first plays with it.

use std::path::Path;

use craft_xtask::fetch::sha256_hex;

use crate::TaskResult;

/// Where the kits are in the repository, with their licenses.
pub(crate) const FOLDER: &str = "assets/drum-kits";
/// The list: `{"MuldjordKit.gsdk": "MuldjordKit-1a2b3c4d.gsdk"}`.
const MANIFEST: &str = "drum-kits.json";

/// Puts the kits of the folder `from`, and the texts beside them, into the site `out`.
pub(crate) fn install(from: &Path, out: &Path) -> TaskResult {
    let dir = out.join(FOLDER);
    let failed = |what: &Path, e: std::io::Error| format!("drum kits: {}: {e}", what.display());
    std::fs::create_dir_all(&dir).map_err(|e| failed(&dir, e))?;
    let mut files: Vec<_> = std::fs::read_dir(from)
        .map(|entries| entries.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    files.sort();
    let mut kits = Vec::new();
    for path in files.iter().filter(|path| path.is_file()) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let bytes = std::fs::read(path).map_err(|e| failed(path, e))?;
        let to = match name.strip_suffix(".gsdk") {
            Some(stem) => {
                let versioned = format!("{stem}-{}.gsdk", &sha256_hex(&bytes)[..8]);
                kits.push(format!("  \"{name}\": \"{versioned}\""));
                println!("web: drum kit {versioned}: {} KiB", bytes.len() / 1024);
                dir.join(versioned)
            }
            None => dir.join(&*name),
        };
        std::fs::write(&to, bytes).map_err(|e| failed(&to, e))?;
    }
    if kits.is_empty() {
        println!(
            "web: no drum kits in {}: the SoundFont plays",
            from.display()
        );
    }
    // Written without kits too: the service worker's install needs it.
    let list = dir.join(MANIFEST);
    let text = format!("{{\n{}\n}}\n", kits.join(",\n"));
    std::fs::write(&list, text).map_err(|e| failed(&list, e))
}

/// Whether the site `out` has a kit.
pub(crate) fn installed(out: &Path) -> bool {
    std::fs::read_to_string(out.join(FOLDER).join(MANIFEST))
        .is_ok_and(|list| list.contains(".gsdk"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_kit_gets_a_versioned_name_and_the_list_names_it() {
        let folder = std::env::temp_dir().join(format!("gscore-kits-{}", std::process::id()));
        let (from, out) = (folder.join("from"), folder.join("out"));
        std::fs::create_dir_all(&from).unwrap();
        install(&from, &out).unwrap();
        assert!(!installed(&out));
        std::fs::write(from.join("A.gsdk"), b"kit").unwrap();
        std::fs::write(from.join("A-LICENSE.txt"), b"terms").unwrap();
        install(&from, &out).unwrap();
        assert!(installed(&out));
        let list = std::fs::read_to_string(out.join(FOLDER).join(MANIFEST)).unwrap();
        let versioned = format!("A-{}.gsdk", &sha256_hex(b"kit")[..8]);
        assert!(list.contains(&versioned), "{list}");
        assert!(out.join(FOLDER).join(versioned).is_file());
        assert!(out.join(FOLDER).join("A-LICENSE.txt").is_file());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
