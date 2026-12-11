//! The release signature's keys: `release-key` makes a key pair, `sign` signs a release's
//! `SHA256SUMS` with the secret key the release workflow has in its `GSCORE_RELEASE_KEY`
//! secret (minisign's format, Ed25519, so any minisign can check it too). The app verifies
//! the signature with the public keys in `crates/gscore-update/src/signature.rs` before it
//! installs an update.

use std::path::Path;

use super::TaskResult;

/// The environment variable `sign` reads the secret key from (the whole key file's text).
const SECRET_VAR: &str = "GSCORE_RELEASE_KEY";

/// Where the app's public keys are listed.
const KEYS_FILE: &str = "crates/gscore-update/src/signature.rs";

/// Makes a key pair: the secret key goes to `out` (never overwritten), the public key is
/// printed with what to do next.
pub(crate) fn release_key(out: &Path) -> TaskResult {
    if out.exists() {
        return Err(format!(
            "{} already exists; a new key would not replace it (move it away first)",
            out.display()
        ));
    }
    let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
        .map_err(|e| format!("cannot make a key pair: {e}"))?;
    let secret = pair
        .sk
        .to_box(Some("GuitarScore release key"))
        .map_err(|e| format!("cannot write the secret key: {e}"))?
        .into_string();
    write_private(out, &secret)?;
    let public = pair.pk.to_base64();
    println!("The secret key is in {}.", out.display());
    println!();
    println!("1. In GitHub: Settings > Secrets and variables > Actions > New repository secret,");
    println!("   name {SECRET_VAR}, value: the whole content of that file.");
    println!("2. Keep a copy of the file somewhere safe (a password manager), then delete it");
    println!("   here. Without it, no later update can be signed for the copies out there.");
    println!("3. The public key, for the app ({KEYS_FILE}):");
    println!();
    println!("   {public}");
    Ok(())
}

/// Writes `text` to `path`, readable by its owner only.
fn write_private(path: &Path, text: &str) -> TaskResult {
    use std::io::Write as _;

    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Signs `file` into `<file>.minisig` with the secret key in [`SECRET_VAR`]. Refuses a key
/// whose public half the app does not list: its signatures would make every update fail.
pub(crate) fn sign(root: &Path, file: &Path) -> TaskResult {
    let secret = std::env::var(SECRET_VAR)
        .map_err(|_| format!("{SECRET_VAR} is not set (the release workflow's secret)"))?;
    let keys = std::fs::read_to_string(root.join(KEYS_FILE))
        .map_err(|e| format!("cannot read {KEYS_FILE}: {e}"))?;
    let signature = sign_with(&secret, file, &keys)?;
    let mut out = file.as_os_str().to_owned();
    out.push(".minisig");
    std::fs::write(&out, signature)
        .map_err(|e| format!("cannot write {}: {e}", Path::new(&out).display()))?;
    println!(
        "signed {} into {}",
        file.display(),
        Path::new(&out).display()
    );
    Ok(())
}

/// The `.minisig` text of `file` signed with the key file text `secret`, after checking
/// that the key's public half is in `keys` (the app's key list source).
fn sign_with(secret: &str, file: &Path, keys: &str) -> Result<String, String> {
    let secret = minisign::SecretKeyBox::from_string(secret.trim())
        .and_then(minisign::SecretKeyBox::into_unencrypted_secret_key)
        .map_err(|e| format!("{SECRET_VAR} is not an unencrypted minisign secret key: {e}"))?;
    let public = minisign::PublicKey::from_secret_key(&secret)
        .map_err(|e| format!("cannot derive the public key: {e}"))?
        .to_base64();
    if !keys.contains(&format!("\"{public}\"")) {
        return Err(format!(
            "the key in {SECRET_VAR} (public key {public}) is not in {KEYS_FILE}: the app \
             would refuse every update signed with it"
        ));
    }
    let data = std::fs::read(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
    let name = file
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    let trusted = format!("file:{name}");
    minisign::sign(None, &secret, data.as_slice(), Some(&trusted), None)
        .map(minisign::SignatureBox::into_string)
        .map_err(|e| format!("cannot sign {}: {e}", file.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_made_key_signs_and_only_a_listed_key_may() {
        let dir = std::env::temp_dir().join(format!("xtask-release-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = dir.join("release.key");
        release_key(&key).unwrap();
        assert!(
            release_key(&key).is_err(),
            "an existing key is never replaced"
        );
        let secret = std::fs::read_to_string(&key).unwrap();
        let public = minisign::PublicKey::from_secret_key(
            &minisign::SecretKeyBox::from_string(&secret)
                .unwrap()
                .into_unencrypted_secret_key()
                .unwrap(),
        )
        .unwrap()
        .to_base64();
        let sums = dir.join("SHA256SUMS");
        std::fs::write(&sums, "abc  guitarscore.zip\n").unwrap();

        let listed = format!("pub const RELEASE_KEYS: &[&str] = &[\"{public}\"];");
        let signature = sign_with(&secret, &sums, &listed).unwrap();
        // What the app checks it with.
        let checked = minisign_verify::Signature::decode(&signature).unwrap();
        minisign_verify::PublicKey::from_base64(&public)
            .unwrap()
            .verify(b"abc  guitarscore.zip\n", &checked, false)
            .unwrap();
        let error =
            sign_with(&secret, &sums, "pub const RELEASE_KEYS: &[&str] = &[];").unwrap_err();
        assert!(error.contains("not in"), "{error}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
