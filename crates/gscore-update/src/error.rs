//! What can go wrong on the way from a release asset to a replaced install.

/// A failed update step. The app turns these into one actionable sentence; the variants
/// keep the machine-readable reason (a checksum mismatch is not a network error).
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// An HTTP request failed, was refused, or sent too much.
    #[error("{0}")]
    Network(String),
    /// The download was cancelled (the window's Cancel, or the app quitting).
    #[error("the update was cancelled")]
    Cancelled,
    /// The asset is larger than the caller allows.
    #[error("the download is larger than {limit} bytes")]
    TooLarge {
        /// The cap.
        limit: u64,
    },
    /// The checksum in `SHA256SUMS` does not match the downloaded bytes.
    #[error("the downloaded archive is corrupt: it has SHA-256 {actual}, expected {expected}")]
    Checksum {
        /// The value published in `SHA256SUMS`.
        expected: String,
        /// What the bytes actually hash to.
        actual: String,
    },
    /// The release's checksum file is not signed by a release key.
    #[error("{0}")]
    Signature(String),
    /// The archive is malformed or unsafe (traversal, link, duplicate, too large).
    #[error("{0}")]
    Archive(String),
    /// The staged build is missing something or cannot run.
    #[error("{0}")]
    Preflight(String),
    /// The install layout cannot be updated by the app.
    #[error("{0}")]
    NotSupported(String),
    /// A file system operation failed.
    #[error("{what}: {source}")]
    Io {
        /// What was being done, with the path.
        what: String,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The update journal is unreadable, or the swap is not in a state it can continue from.
    #[error("{0}")]
    Journal(String),
}

impl Error {
    /// An I/O failure with `what` naming the operation and path.
    pub fn io(what: impl Into<String>, source: std::io::Error) -> Self {
        Error::Io {
            what: what.into(),
            source,
        }
    }
}

/// The crate's result type.
pub type Result<T> = std::result::Result<T, Error>;
