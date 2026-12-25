//! GuitarScore's self-updater, native only: how this copy was installed, a bounded download
//! of the release asset, a safe unpack into a staging folder beside it, a journalled swap
//! with `.old` files, and one probation start that either confirms the new build or
//! restores the previous one.
//!
//! The app drives this from a background thread; `gscore-cli update --apply` is the
//! Windows helper that waits for the app to exit and finishes the swap. Nothing here knows
//! about the window, and every input (GitHub's answer, the archive, its names) is treated
//! as hostile.

mod archive;
mod detect;
mod download;
mod error;
mod hold;
mod journal;
mod prepare;
mod release;
mod signature;
mod swap;

pub use archive::{
    ArchiveKind, Extracted, ExtractedFile, MAX_ENTRIES, MAX_FILE_BYTES, MAX_UNPACKED_BYTES,
};
pub use detect::{
    DirectoryKind, Env, Layout, Probe, RealProbe, Target, confirm_writable, detect, detect_current,
};
pub use download::{MAX_CHECKSUMS_BYTES, fetch as download, fetch_text as download_text};
pub use error::{Error, Result};
pub use hold::Hold;
pub use journal::{Journal, JournalFile, LayoutKind, Phase, journal_path};
pub use prepare::{InstallRequest, MAX_ARCHIVE_BYTES, Prepared, Progress, confirm_helper, prepare};
pub use release::{CHECKSUMS_NAME, ReleaseAsset, checksum_for, checksums_asset, pick_asset};
pub use signature::{RELEASE_KEYS, SIGNATURE_SUFFIX, release_keys, verify_checksums};
pub use swap::{
    Recovery, apply, apply_after_stdin_close, confirm_healthy, discard, recover_at_startup,
    rollback_after_exit, rollback_after_stdin_close, spawn_helper, start_new,
};

/// The environment variable that makes the app's update check take an older version
/// (`v0.5.1`) as its own, to try an update by installing the current release over itself.
/// The copy an update starts never inherits it ([`start_new`]).
pub const TEST_VERSION_VAR: &str = "GSCORE_UPDATE_TEST_VERSION";

/// The lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    let digest = Sha256::digest(bytes);
    let mut text = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        // Writing to a String cannot fail; the result is ignored only because the formatter
        // API insists.
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn sha256_matches_the_published_test_vector() {
        assert_eq!(
            super::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            super::sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
