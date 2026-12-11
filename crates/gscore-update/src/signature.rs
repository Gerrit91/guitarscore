//! The release's signature: `SHA256SUMS.minisig`, a minisign (Ed25519) signature of the
//! release's `SHA256SUMS`, made by the release workflow with the project's secret key
//! (`cargo xtask sign`). The app verifies it with the public keys built into it before it
//! trusts a single checksum, so a release whose assets were swapped (or a checksum file
//! not made by the project) is refused before anything is downloaded.

use crate::error::{Error, Result};

/// The public keys release signatures are made with (minisign's base64 form, the second
/// line of a `.pub` file; `cargo xtask release-key` prints a new one). More than one may be
/// listed while a new key is phased in.
pub const RELEASE_KEYS: &[&str] = &[
    // Made 2026-12-11 (`cargo xtask release-key`); its secret is the release workflow's
    // GSCORE_RELEASE_KEY.
    "RWTivxP9VL61cJAfUSEdC7IlVeDgkbx1Y1pU3jwF7ejk1VAmh71OwdV5",
];

/// The signature's file name beside the checksum file.
pub const SIGNATURE_SUFFIX: &str = ".minisig";

/// Checks that `signature` (a `.minisig` file's text) signs `checksums` with one of
/// `keys`.
pub fn verify_checksums(checksums: &str, signature: &str, keys: &[String]) -> Result<()> {
    let unsigned = |why: &str| {
        Error::Signature(format!(
            "the release's checksum file is not signed by GuitarScore's release key ({why}); \
             download the new version from the release page instead"
        ))
    };
    if keys.is_empty() {
        return Err(unsigned("this build has no release key to check it with"));
    }
    let signature = minisign_verify::Signature::decode(signature)
        .map_err(|_| unsigned("the signature file is not a minisign signature"))?;
    for key in keys {
        let Ok(key) = minisign_verify::PublicKey::from_base64(key.trim()) else {
            continue;
        };
        // Only pre-hashed signatures (what minisign makes since 0.10, and `xtask sign`).
        if key.verify(checksums.as_bytes(), &signature, false).is_ok() {
            return Ok(());
        }
    }
    Err(unsigned("the signature does not match"))
}

/// The built-in [`RELEASE_KEYS`], as an [`crate::InstallRequest`] takes them.
pub fn release_keys() -> Vec<String> {
    RELEASE_KEYS.iter().map(|key| (*key).to_owned()).collect()
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// A fresh key pair: the public key (base64) and a signer.
    pub(crate) fn key_pair() -> (String, minisign::SecretKey) {
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519)
            .unwrap();
        (pair.pk.to_base64(), pair.sk)
    }

    /// `text` signed with `secret`, as a `.minisig` file.
    pub(crate) fn sign(secret: &minisign::SecretKey, text: &str) -> String {
        minisign::sign(None, secret, text.as_bytes(), Some("test"), None)
            .unwrap()
            .into_string()
    }

    #[test]
    fn every_built_in_key_is_a_minisign_ed25519_public_key() {
        assert!(
            !RELEASE_KEYS.is_empty(),
            "a build without a key refuses every update"
        );
        for key in RELEASE_KEYS {
            assert!(
                key.starts_with("RW"),
                "Ed25519 (`Ed` + key id + key): {key}"
            );
            minisign_verify::PublicKey::from_base64(key)
                .unwrap_or_else(|e| panic!("{key} is not a public key: {e}"));
        }
    }

    #[test]
    fn only_a_signature_by_a_listed_key_over_these_checksums_passes() {
        let (key, secret) = key_pair();
        let (other_key, other_secret) = key_pair();
        let sums = "abc  guitarscore-v2.zip\n";
        let signature = sign(&secret, sums);
        assert!(verify_checksums(sums, &signature, std::slice::from_ref(&key)).is_ok());
        // Either of two keys (one being phased in).
        assert!(verify_checksums(sums, &signature, &[other_key.clone(), key.clone()]).is_ok());
        // Changed checksums, another key's signature, no key, junk.
        let refused = |result: Result<()>| {
            let error = result.unwrap_err().to_string();
            assert!(error.contains("not signed"), "{error}");
        };
        refused(verify_checksums(
            "abd  guitarscore-v2.zip\n",
            &signature,
            std::slice::from_ref(&key),
        ));
        refused(verify_checksums(sums, &sign(&other_secret, sums), &[key]));
        refused(verify_checksums(sums, &signature, &[]));
        refused(verify_checksums(sums, "not a signature", &[other_key]));
    }
}
