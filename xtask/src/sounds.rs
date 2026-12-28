//! The recorded sounds that are too large for this repository: `assets/sounds.txt` pins each
//! file by its size and SHA-256, and `cargo xtask sounds` puts the missing ones into `assets/`
//! (git ignores them there). They are the layers of an OCI artifact in GitHub's registry,
//! made in guitarscore-sounds; a registry finds a layer by its SHA-256.

use std::path::Path;

use craft_xtask::fetch::sha256_hex;

use crate::{TaskResult, cmd};

/// The recorded drum kits, in the list.
pub(crate) const DRUM_KITS: &str = "drum-kits/";

/// The list, from the repository's root.
const LIST: &str = "assets/sounds.txt";
/// The registry, and the artifact in it.
const REGISTRY: &str = "https://ghcr.io";
const ARTIFACT: &str = "gerrit91/guitarscore-sounds";

/// A file of the list.
#[derive(Debug, PartialEq)]
struct Sound<'a> {
    /// Its place in `assets/`.
    path: &'a str,
    bytes: usize,
    sha256: &'a str,
}

impl<'a> Sound<'a> {
    fn read(line: &'a str) -> Option<Self> {
        let mut fields = line.split('|').map(str::trim);
        let sound = Sound {
            path: fields.next()?,
            bytes: fields.next()?.parse().ok()?,
            sha256: fields.next()?,
        };
        fields.next().is_none().then_some(sound)
    }

    /// The file's name without its folder.
    fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(self.path)
    }

    fn is(&self, bytes: &[u8]) -> bool {
        bytes.len() == self.bytes && sha256_hex(bytes) == self.sha256
    }
}

fn read_list(text: &str) -> Result<Vec<Sound<'_>>, String> {
    text.lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .map(|line| Sound::read(line).ok_or_else(|| format!("{LIST}: cannot read \"{line}\"")))
        .collect()
}

/// Puts the sounds of the list whose places start with one of `wanted` into `assets/`, those
/// that are not there yet or are another version: from the folder `from`, else downloaded.
pub(crate) fn install(root: &Path, wanted: &[&str], from: Option<&Path>) -> TaskResult {
    let list = root.join(LIST);
    let text = std::fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
    let sounds = read_list(&text)?;
    let named = |name: &str| sounds.iter().any(|sound| sound.path.starts_with(name));
    if let Some(unknown) = wanted.iter().find(|name| !named(name)) {
        return Err(format!("{LIST} has no {unknown}"));
    }
    let picked = |sound: &&Sound<'_>| wanted.iter().any(|name| sound.path.starts_with(name));
    for sound in sounds.iter().filter(picked) {
        let to = root.join("assets").join(sound.path);
        if std::fs::read(&to).is_ok_and(|bytes| sound.is(&bytes)) {
            continue;
        }
        let failed = |e: std::io::Error| format!("{}: {e}", to.display());
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        // Under another name until it is checked.
        let part = to.with_extension("part");
        match from {
            Some(folder) => {
                let own = folder.join(sound.name());
                std::fs::copy(&own, &part).map_err(|e| format!("{}: {e}", own.display()))?;
            }
            None => download(sound, &part)?,
        }
        let bytes = std::fs::read(&part).map_err(failed)?;
        if !sound.is(&bytes) {
            let _ = std::fs::remove_file(&part);
            return Err(format!(
                "{} is not the file {LIST} names: {} bytes, sha256 {}",
                sound.name(),
                bytes.len(),
                sha256_hex(&bytes)
            ));
        }
        std::fs::rename(&part, &to).map_err(failed)?;
        println!("sounds: {} ({} KiB)", sound.path, sound.bytes / 1024);
    }
    Ok(())
}

/// Downloads `sound` with a pass anyone gets, as the registry wants one for public files too.
fn download(sound: &Sound<'_>, to: &Path) -> TaskResult {
    println!("sounds: downloading {}", sound.path);
    let here = Path::new(".");
    let curl = "curl".into();
    let url = format!("{REGISTRY}/token?service=ghcr.io&scope=repository:{ARTIFACT}:pull");
    let answer = cmd::run_capture(&curl, &["-fsS", "--retry", "3", &url], here)
        .map_err(|e| format!("{ARTIFACT} is not public in {REGISTRY}, or not reached: {e}"))?;
    let pass = token(&answer).ok_or_else(|| format!("{REGISTRY} gave no token"))?;
    let pass = format!("Authorization: Bearer {pass}");
    let url = format!("{REGISTRY}/v2/{ARTIFACT}/blobs/sha256:{}", sound.sha256);
    let to = to.to_string_lossy();
    let args = ["-fsSL", "--retry", "3", "-H", &pass, "-o", &to, &url];
    // curl has written what went wrong; its command line with the token is not repeated.
    cmd::run_status(&curl, &args, here).map_err(|_| format!("cannot download {url}"))
}

/// The token in the registry's answer, `{"token":"..."}`.
fn token(answer: &str) -> Option<&str> {
    let (_, after) = answer.split_once("\"token\"")?;
    after.split('"').nth(1).filter(|token| !token.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_file_is_installed_and_an_older_one_replaced() {
        let folder = std::env::temp_dir().join(format!("gscore-sounds-{}", std::process::id()));
        let from = folder.join("from");
        std::fs::create_dir_all(&from).unwrap();
        std::fs::create_dir_all(folder.join("assets")).unwrap();
        let line = format!("# files\nkits/A.gsdk | 3 | {}\n", sha256_hex(b"kit"));
        std::fs::write(folder.join(LIST), line).unwrap();
        let installed = || std::fs::read(folder.join("assets/kits/A.gsdk")).ok();

        std::fs::write(from.join("A.gsdk"), b"bad").unwrap();
        assert!(install(&folder, &["kits"], Some(&from)).is_err());
        assert_eq!(installed(), None);
        assert!(!folder.join("assets/kits/A.part").exists());
        std::fs::write(from.join("A.gsdk"), b"kit").unwrap();
        install(&folder, &["kits"], Some(&from)).unwrap();
        assert_eq!(installed().unwrap(), b"kit");
        std::fs::write(folder.join("assets/kits/A.gsdk"), b"old").unwrap();
        install(&folder, &["kits"], Some(&from)).unwrap();
        assert_eq!(installed().unwrap(), b"kit");
        assert!(install(&folder, &["kit", "other"], Some(&from)).is_err());
        // There already: its source is not needed.
        std::fs::remove_file(from.join("A.gsdk")).unwrap();
        install(&folder, &["kits"], Some(&from)).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_repositorys_list_can_be_read() {
        let list = read_list(include_str!("../../assets/sounds.txt")).unwrap();
        assert!(!list.is_empty());
        for sound in list {
            assert_eq!(sound.sha256.len(), 64, "{sound:?}");
        }
        assert!(read_list("a | 3").is_err());
    }

    #[test]
    fn the_token_is_found_in_the_registrys_answer() {
        assert_eq!(token("{\"token\":\"ab==\"}\n"), Some("ab=="));
        assert_eq!(token("{ \"token\": \"ab\", \"x\": 1 }"), Some("ab"));
        assert_eq!(token("{\"errors\":[]}"), None);
    }
}
