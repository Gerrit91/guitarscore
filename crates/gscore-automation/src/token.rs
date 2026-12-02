//! The shared secret of the control channel.
//!
//! The channel listens on loopback, but loopback is not a permission boundary: any process
//! of the same user (and, on some systems, any process at all) can connect. A token of at
//! least 16 characters is therefore always required, is written to the connection file with
//! mode 0600, and is compared in constant time.
//!
//! The generator hashes with [`std::collections::hash_map::RandomState`], whose SipHash
//! keys (128 bits) std seeds from the operating system's randomness once per thread and
//! then steps for every new state. Four states, each fed a different word, give four
//! 32-bit pieces of a 128-bit token that cannot be predicted without those keys. This is
//! not a general-purpose cryptographic RNG, but it is enough for a secret that never leaves
//! the machine and lives only as long as one app run.

use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher as _, Hasher as _};

/// The shortest token accepted: 16 hex characters (64 bits).
pub const MIN_LEN: usize = 16;
/// The longest token accepted; keeps the handshake line tiny.
pub const MAX_LEN: usize = 128;
/// The length of a generated token, in characters.
pub const GENERATED_LEN: usize = 32;

/// A new random token: 32 lowercase hex characters.
pub fn generate() -> String {
    let mut out = String::with_capacity(GENERATED_LEN);
    for round in 0..2_u32 {
        for word in 0..2_u32 {
            let state = RandomState::new();
            let mut hasher = state.build_hasher();
            hasher.write_u32(round);
            hasher.write_u32(word);
            hasher.write_u32(std::process::id());
            let value = hasher.finish();
            // Eight hex digits per word, four words: 32 characters.
            let text = format!("{value:016x}");
            out.push_str(text.get(8..).unwrap_or("00000000"));
        }
    }
    out
}

/// Whether `token` has the shape a token may have: 16 to 128 ASCII letters, digits, `-`
/// or `_`. A token with other characters is refused before any comparison, so the error
/// cannot echo it.
pub fn valid_shape(token: &str) -> bool {
    let length = token.len();
    (MIN_LEN..=MAX_LEN).contains(&length)
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// Whether `given` is `expected`, compared in constant time.
///
/// A missing expected token (`None`) accepts nothing: an app with no token does not open a
/// channel at all, so this only guards against a caller passing `None` by mistake.
pub fn matches(expected: Option<&str>, given: &str) -> bool {
    let Some(expected) = expected else {
        return false;
    };
    let (a, b) = (expected.as_bytes(), given.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    // Fold every byte so the loop's time does not depend on where they differ.
    let mut difference = 0_u8;
    for (left, right) in a.iter().zip(b.iter()) {
        difference |= left ^ right;
    }
    difference == 0
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    #[test]
    fn a_generated_token_has_the_expected_shape_and_varies() {
        let first = generate();
        let second = generate();
        assert_eq!(first.len(), GENERATED_LEN);
        assert!(valid_shape(&first), "{first}");
        assert_ne!(first, second);
    }

    #[test]
    fn a_token_must_look_like_one() {
        assert!(valid_shape("0123456789abcdef"));
        assert!(valid_shape("A-b_c-0123456789"));
        assert!(!valid_shape("short"));
        assert!(!valid_shape("0123456789abcde"));
        assert!(!valid_shape(&"a".repeat(MAX_LEN.saturating_add(1))));
        assert!(!valid_shape("0123456789abcde "));
        assert!(!valid_shape("0123456789abcdeé"));
    }

    #[test]
    fn only_the_expected_token_matches() {
        assert!(matches(Some("0123456789abcdef"), "0123456789abcdef"));
        assert!(!matches(Some("0123456789abcdef"), "0123456789abcdee"));
        assert!(!matches(Some("0123456789abcdef"), "0123456789abcde"));
        assert!(!matches(None, "0123456789abcdef"));
        assert!(!matches(Some("0123456789abcdef"), ""));
    }
}
